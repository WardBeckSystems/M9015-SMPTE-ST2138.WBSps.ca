// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The ST 2138 REST (Representational State Transfer) provider: SMPTE (Society of Motion Picture and Television
//! Engineers) ST 2138-A's OpenAPI (interface/openapi/openapi.yaml), served at
//! http://<host>:9015/st2138-api/v1. There is one device for each Tap module, each in its own slot.
//!
//! Why a separate file: the HTTP (Hypertext Transfer Protocol) server and its routes are one job. It reads the Tap only through the Source trait,
//! so that the tests can serve a fixture. Used by lib.rs (start, the counts), tap.rs (Source), consumer.rs (BASE)
//! and tests.rs.
//!
//!   GET  /health                           200
//!   GET  /devices                          {"slots": [..]}
//!   GET  /{slot}                           the device model (Detail-Level header: FULL, MINIMAL, COMMANDS, NONE …)
//!   GET  /{slot}/stream                    the same as device components, one SSE (server-sent event) each
//!   GET  /{slot}/param/{fqoid}             `{oid, param}`
//!   GET  /{slot}/param-info/{fqoid}        `{info: {oid, type, name}}`; …/stream the parameter and its children;
//!   GET  /{slot}/param-info/stream         every top-level parameter
//!   GET  /{slot}/value/{fqoid}             its value ({"float32_value": -6.5} …)
//!   PUT  /{slot}/value/{fqoid}             set it (204)
//!   PUT  /{slot}/values                    {"values": [{fqoid, value} …]}: every one checked first, then set
//!   POST /{slot}/command/{fqoid}[?respond=true]   a command ({"response": value} | {"exception": …})
//!   GET  /{slot}/languages                 ["en"]
//!   GET  /connect                          SSE: push updates (a parameter's value changed: {"slot", "value": {oid, value}})
//!
//! Writes (PUT, POST) operate only while CONTROL is on (on by default). While it is off they answer 403, as for a client
//! without a write scope. While `WBS_CONTROL_PEERS` is set, a caller that it does not allow gets 403 too. There is no OAuth: each read is open. The access scopes are declared, so that a client can
//! show them.

use crate::model::{self, Device, Item};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use wbs_common::limit::{ConnectionLimit, MAXIMUM_CONNECTIONS};
use wbs_common::response::Response;
use wbs_common::guard;
use wbs_common::request::{self, HeadError};
use wbs_plugin::params::Entry;

/// The base path of the API (Application Programming Interface). Why: the server, Bonjour (the `path` of its text record) and the consumer use it.
pub const BASE: &str = "/st2138-api/v1";

/// What the provider serves: the Tap (tap.rs), or a fixture in the tests.
///
/// Why: the server must run in the tests without a Tap.
pub trait Source: Send + Sync {
    /// Gives each device, by slot.
    fn devices(&self) -> Vec<Device>;
    /// Sends GET to a Tap path, and gives its JSON (JavaScript Object Notation).
    fn get(&self, path: &str) -> Result<Value, String>;
    /// Sends POST to a Tap path.
    fn post(&self, path: &str, body: &str) -> Result<Value, String>;
    /// Sets a registry parameter.
    fn set(&self, path: &str, value: &Value) -> Result<Value, String>;
    /// Gives a registry parameter's value now (Null: not read yet).
    fn value(&self, path: &str) -> Value;
    /// Gives the registry's revision and what changed after `revision`.
    fn since(&self, revision: u64) -> (u64, Vec<Entry>);
    /// Tells if writes are allowed (CONTROL).
    fn control(&self) -> bool;
    /// Tells the source that a client listens, so that it reads the values at the quick rate.
    fn want(&self) {}
    /// Records what a client did (for the log and the face).
    fn event(&self, _message: String) {}
}

/// The number of requests answered. Why: the PROVIDER shows it.
static CLIENTS: AtomicUsize = AtomicUsize::new(0);
/// The number of push streams open. Why: the PROVIDER shows it.
static STREAMS: AtomicUsize = AtomicUsize::new(0);

/// Gives (requests answered, push streams open). Why: the status and the devices list show them.
pub fn counts() -> (usize, usize) {
    (CLIENTS.load(Ordering::Relaxed), STREAMS.load(Ordering::Relaxed))
}

/// One HTTP request, read. Why: answer() takes it, so that the tests can call answer() without a socket.
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
    /// The address of the caller's socket. Why: `WBS_CONTROL_PEERS` decides by it who can write.
    pub peer: Option<IpAddr>,
}

/// Why a request was not read: the peer closed or sent a bad one, or its head is over 64 KiB (answer 431).
enum Unread {
    Bad,
    TooLarge,
}

/// Reads one HTTP/1.1 request: the head with wbs_common's bounded reader (64 KiB, Tap #76), the body by Content-Length.
///
/// Why: the server has no HTTP library. It needs only this much of HTTP.
fn read_request(stream: &TcpStream) -> Result<Request, Unread> {
    let mut reader = BufReader::new(stream.try_clone().map_err(|_| Unread::Bad)?);
    let head = match request::read_head(&mut reader) {
        Ok(head) => head,
        Err(HeadError::TooLarge) => return Err(Unread::TooLarge),
        Err(HeadError::Closed) => return Err(Unread::Bad),
    };
    if head.method.is_empty() {
        return Err(Unread::Bad);
    }
    let content_length = head.content_length();
    if content_length > 4 << 20 {
        return Err(Unread::Bad);
    }
    let mut body = vec![0u8; content_length];
    reader.read_exact(&mut body).map_err(|_| Unread::Bad)?;
    let (path, query) = head.path_query();
    let query = query.to_string();
    let headers: BTreeMap<String, String> = head.headers.into_iter().collect();
    let peer = stream.peer_addr().ok().map(|address| address.ip());
    Ok(Request { method: head.method, path, query, headers, body, peer })
}

/// The answer to one request: a status and an optional JSON body. Why: answer() gives it, and the tests check it.
pub struct Answer {
    pub status: u16,
    pub body: Option<Value>,
}

/// Gives 200 with a body. Why: a short form for answer().
fn ok(body: Value) -> Answer {
    Answer { status: 200, body: Some(body) }
}
/// Gives a status with no body. Why: a short form for answer().
fn status(code: u16) -> Answer {
    Answer { status: code, body: None }
}
/// Gives an error status with `{"code": code, "message": message}`. Why: a short form for answer().
fn error_answer(code: u16, message: impl Into<String>) -> Answer {
    Answer { status: code, body: Some(json!({"code": code, "message": message.into()})) }
}

/// Gives the HTTP reason phrase of a status. Why: the status line needs it.
/// The CORS (Cross-Origin Resource Sharing) headers for a request: none for a program or an unknown web page, else the page's own origin.
///
/// Why: the test tool and the XTM (Ward-Beck XTM console) are pages of another origin that read the API. ST 2138-A requires no CORS, and a value
/// here holds the answer of a Tap GET, so an unknown page must not read it (wbs_common::guard, "The node ports").
fn cors(request: &Request) -> String {
    match request.headers.get("origin") {
        Some(origin) if guard::origin_allowed(origin, guard::policy()) => format!("Vary: Origin\r\nAccess-Control-Allow-Origin: {origin}\r\n{CORS}"),
        _ => "Vary: Origin\r\n".into(),
    }
}

/// The methods and headers that `cors` allows. Why: the preflight of a PUT, and of a GET with a Detail-Level.
const CORS: &str = "Access-Control-Allow-Methods: GET, PUT, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, Detail-Level, Language-Code, Request-Start\r\n";

/// Writes an answer as HTTP/1.1 and closes the connection. Why: each request has one answer.
fn write_answer(stream: &mut TcpStream, cors: &str, answer: &Answer) {
    let body = answer.body.as_ref().map(|body| body.to_string()).unwrap_or_default();
    let content_type = if answer.body.is_some() { "Content-Type: application/json\r\n" } else { "" };
    Response::new(answer.status).lines(content_type).header("Content-Length", body.len()).lines(cors).header("Connection", "close").send(stream, body.as_bytes());
}

/// Gives the detail level ("FULL" …) from a Detail-Level header (a name or its number). FULL when there is none.
///
/// Why: GET /{slot} and /connect answer by the detail level.
pub fn detail(header: Option<&String>) -> &'static str {
    const LEVELS: [&str; 6] = ["FULL", "MINIMAL", "SUBSCRIPTIONS", "COMMANDS", "NONE", "UNSET"];
    let Some(header) = header else { return "FULL" };
    let header = header.trim().to_ascii_uppercase();
    let level = header
        .parse::<usize>()
        .ok()
        .and_then(|number| LEVELS.get(number).copied())
        .or_else(|| LEVELS.iter().copied().find(|name| *name == header))
        .unwrap_or("FULL");
    if level == "UNSET" {
        "FULL"
    } else {
        level
    }
}

/// Gives the index of the device in a slot. Why: each slot route finds its device.
fn find(devices: &[Device], slot: &str) -> Option<usize> {
    let slot_number: u16 = slot.parse().ok()?;
    devices.iter().position(|device| device.slot == slot_number)
}

/// Gives a parameter's value now: a registry parameter as last read, a GET endpoint read now, or the product's fields.
///
/// Why: GET /value and the tester read values through it.
pub fn value_of(source: &dyn Source, device: &Device, fqoid: &str) -> Result<Value, Answer> {
    let mut parts = fqoid.split('/');
    let top = parts.next().unwrap_or("");
    let rest: Vec<&str> = parts.collect();
    if top == "product" {
        let product = device.product_value();
        return match rest.as_slice() {
            [] => Ok(product),
            [field] => product["struct_value"]["fields"].get(*field).cloned().ok_or_else(|| error_answer(404, format!("no product/{field}"))),
            _ => Err(error_answer(404, "no such oid")),
        };
    }
    if !rest.is_empty() {
        return Err(error_answer(404, "no such oid"));
    }
    match device.params.get(top) {
        Some(Item::Param(entry)) => {
            // The registry's value, at the quick rate while asked.
            source.want();
            let value = source.value(&entry.param.path);
            model::to_catena(&entry.param.kind, &value).ok_or_else(|| error_answer(503, "not read yet"))
        }
        Some(Item::Get(path)) => match source.get(path) {
            Ok(reply) => Ok(json!({"string_value": reply.to_string()})),
            Err(error) => Err(error_answer(500, error)),
        },
        _ => Err(error_answer(404, format!("no param {fqoid}"))),
    }
}

/// Gives (oid, descriptor) of a parameter or a command, or a field of the product structure. Why: /param and /param-info
/// use it.
fn parameter_of(device: &Device, fqoid: &str) -> Option<(String, Value)> {
    let mut parts = fqoid.split('/');
    let top = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    let descriptor = device.parameter(top, true)?;
    match rest.as_slice() {
        [] => Some((top.to_string(), descriptor)),
        [field] => Some((field.to_string(), descriptor["params"].get(*field)?.clone())),
        _ => None,
    }
}

/// Gives the short information of a parameter: oid, type, name. Why: /param-info answers with it.
fn information(oid: &str, descriptor: &Value) -> Value {
    json!({"info": {"oid": oid, "type": descriptor["type"], "name": descriptor["name"]}})
}

/// Checks a value for a parameter, and gives it as the Tap takes it: (registry path, Tap value).
///
/// Why: PUT /value and PUT /values check each value before any write.
fn check_set(device: &Device, fqoid: &str, value: &Value) -> Result<(String, Value), Answer> {
    match device.params.get(fqoid) {
        Some(Item::Param(entry)) => {
            if entry.param.set.is_none() {
                return Err(error_answer(403, format!("{fqoid} is read only")));
            }
            model::from_catena(&entry.param.kind, value)
                .map(|tap_value| (entry.param.path.clone(), tap_value))
                .map_err(|problem| error_answer(400, format!("{fqoid}: {problem}")))
        }
        Some(_) => Err(error_answer(403, format!("{fqoid} is read only"))),
        None if fqoid == "product" || fqoid.starts_with("product/") => Err(error_answer(403, "product is read only")),
        None => Err(error_answer(404, format!("no param {fqoid}"))),
    }
}

/// Answers one request (all routes but the streams).
///
/// Why: connection() calls it, and the tests call it with no socket.
pub fn answer(source: &dyn Source, devices: &[Device], request: &Request) -> Answer {
    let Some(rest) = request.path.strip_prefix(BASE) else { return error_answer(404, format!("the API is at {BASE}")) };
    let segments: Vec<&str> = rest.trim_matches('/').split('/').filter(|segment| !segment.is_empty()).collect();
    let method = request.method.as_str();
    let json_body = || serde_json::from_slice::<Value>(&request.body).map_err(|error| error_answer(400, format!("body: {error}")));
    let page_ok = guard::node_may_write(request.headers.get("origin").map(String::as_str), request.headers.get("host").map(String::as_str), guard::policy());
    let peer_ok = guard::control_write_allowed(request.peer, request.headers.get("authorization").map(String::as_str));
    let write = || match (peer_ok, page_ok, source.control()) {
        (false, _, _) => Err(error_answer(403, guard::CONTROL_PEER_REFUSAL)),
        (_, false, _) => Err(error_answer(403, "this web page may not write (WBS_ALLOW_ORIGINS)")),
        (_, _, false) => Err(error_answer(403, "read only: CONTROL is off on this Tap")),
        _ => Ok(()),
    };
    match (method, segments.as_slice()) {
        ("GET" | "HEAD", ["health"]) => status(200),
        ("GET", ["devices"]) => ok(json!({"slots": devices.iter().map(|device| device.slot).collect::<Vec<_>>()})),
        // `GET /connect` is a stream; connection() serves it
        (_, ["connect"]) => error_answer(405, format!("{method} not here")),
        (_, [slot, ..]) if find(devices, slot).is_none() => error_answer(404, format!("no device in slot {slot}")),
        ("GET", [slot]) => ok(devices[find(devices, slot).unwrap()].json(detail(request.headers.get("detail-level")))),
        ("GET", [_, "languages"]) => ok(json!(["en"])),
        ("GET", [_, "language-pack", _]) => error_answer(404, "the names are English only"),
        ("GET", [slot, "param", oid @ ..]) => {
            let device = &devices[find(devices, slot).unwrap()];
            match parameter_of(device, &oid.join("/")) {
                Some((found_oid, descriptor)) => ok(json!({"oid": found_oid, "param": descriptor})),
                None => error_answer(404, format!("no param {}", oid.join("/"))),
            }
        }
        ("GET", [slot, "param-info", oid @ ..]) => {
            let device = &devices[find(devices, slot).unwrap()];
            match parameter_of(device, &oid.join("/")) {
                Some((_, descriptor)) => {
                    let mut short = information(&oid.join("/"), &descriptor);
                    short["info"].as_object_mut().unwrap().retain(|_, field| !field.is_null());
                    ok(short)
                }
                None => error_answer(404, format!("no param {}", oid.join("/"))),
            }
        }
        ("GET", [slot, "value", oid @ ..]) => {
            let device = &devices[find(devices, slot).unwrap()];
            match value_of(source, device, &oid.join("/")) {
                Ok(value) => ok(value),
                Err(refusal) => refusal,
            }
        }
        ("PUT", [slot, "value", oid @ ..]) => {
            let device = &devices[find(devices, slot).unwrap()];
            let fully_qualified = oid.join("/");
            let run = || -> Result<Answer, Answer> {
                write()?;
                let (path, value) = check_set(device, &fully_qualified, &json_body()?)?;
                source.set(&path, &value).map_err(|error| error_answer(500, error))?;
                source.event(format!("slot {} {}: {fully_qualified} = {value}", device.slot, device.module.name));
                Ok(status(204))
            };
            run().unwrap_or_else(|refusal| refusal)
        }
        ("PUT", [slot, "values"]) => {
            let device = &devices[find(devices, slot).unwrap()];
            let run = || -> Result<Answer, Answer> {
                write()?;
                let body = json_body()?;
                let list = body["values"].as_array().ok_or_else(|| error_answer(400, "{\"values\": [{fqoid, value}]}"))?;
                // Check each value before any is set.
                let sets = list
                    .iter()
                    .map(|entry| check_set(device, entry["fqoid"].as_str().unwrap_or(""), &entry["value"]))
                    .collect::<Result<Vec<_>, _>>()?;
                for (path, value) in &sets {
                    source.set(path, value).map_err(|error| error_answer(500, error))?;
                }
                source.event(format!("slot {} {}: {} values set", device.slot, device.module.name, sets.len()));
                Ok(status(204))
            };
            run().unwrap_or_else(|refusal| refusal)
        }
        ("POST", [slot, "command", oid @ ..]) => {
            let device = &devices[find(devices, slot).unwrap()];
            let fully_qualified = oid.join("/");
            let respond = request.query.split('&').any(|pair| pair == "respond=true");
            let run = || -> Result<Answer, Answer> {
                write()?;
                let item = device.commands.get(&fully_qualified).ok_or_else(|| error_answer(404, format!("no command {fully_qualified}")))?;
                let out = match item {
                    Item::Post(path) => {
                        let body = if request.body.is_empty() {
                            "{}".to_string()
                        } else {
                            let command_body = json_body()?;
                            command_body["string_value"].as_str().map(String::from).ok_or_else(|| error_answer(400, "a STRING: {\"string_value\": \"{JSON body}\"}"))?
                        };
                        source.post(path, if body.trim().is_empty() { "{}" } else { &body }).map(|reply| json!({"string_value": reply.to_string()}))
                    }
                    Item::Action(entry) => source.set(&entry.param.path, &Value::Null).map(|_| json!({"empty_value": {}})),
                    _ => return Err(error_answer(404, format!("no command {fully_qualified}"))),
                };
                source.event(format!("slot {} {}: command {fully_qualified}{}", device.slot, device.module.name, if out.is_err() { " failed" } else { "" }));
                Ok(match (out, respond) {
                    (Ok(reply), true) => ok(json!({"response": reply})),
                    (Err(error), true) => ok(json!({"exception": {"type": "TAP", "error_message": {"display_strings": {"en": error}}}})),
                    (Ok(_), false) => status(200),
                    (Err(error), false) => error_answer(500, error),
                })
            };
            run().unwrap_or_else(|refusal| refusal)
        }
        ("GET", _) => error_answer(404, "not found"),
        _ => error_answer(405, format!("{method} not here")),
    }
}

// ---- The streams (server-sent events) ----

/// Writes the head of a server-sent event stream. False when the client is gone. Why: each stream starts with it.
fn event_stream_head(stream: &mut TcpStream, cors: &str) -> bool {
    Response::new(200).header("Content-Type", "text/event-stream").header("Cache-Control", "no-cache").lines(cors).header("Connection", "close").send(stream, b"")
}

/// Writes one event. False when the client is gone. Why: each stream sends its events with it.
fn send_event(stream: &mut TcpStream, event: &Value) -> bool {
    write!(stream, "data: {event}\n\n").and_then(|_| stream.flush()).is_ok()
}

/// Sends a finite stream: its events, then the end. Why: the /stream routes of ST 2138-A.
fn stream_list(stream: &mut TcpStream, cors: &str, list: Vec<Value>) {
    if event_stream_head(stream, cors) {
        for event in list {
            if !send_event(stream, &event) {
                return;
            }
        }
    }
}

/// Sends /connect: each value change while it is open, as push updates.
///
/// Why: ST 2138 clients subscribe to the changes and do not poll.
fn connect(source: &dyn Source, stream: &mut TcpStream, cors: &str, detail: &str) {
    if !event_stream_head(stream, cors) {
        return;
    }
    STREAMS.fetch_add(1, Ordering::Relaxed);
    let (mut revision, _) = source.since(u64::MAX);
    let mut devices = source.devices();
    let mut built = Instant::now();
    let mut beat = Instant::now();
    let quiet = matches!(detail, "NONE" | "MINIMAL" | "COMMANDS");
    loop {
        source.want();
        std::thread::sleep(Duration::from_millis(250));
        if built.elapsed() > Duration::from_secs(10) {
            devices = source.devices();
            built = Instant::now();
        }
        let (now, changed) = source.since(revision);
        revision = now;
        if !quiet {
            for entry in changed {
                let Some(device) = devices.iter().find(|device| device.module.name == entry.param.module) else { continue };
                let (Some(oid), Some(value)) = (device.by_path.get(&entry.param.path), model::to_catena(&entry.param.kind, &entry.value)) else { continue };
                if device.commands.contains_key(oid) {
                    continue;
                }
                if !send_event(stream, &json!({"slot": device.slot, "value": {"oid": oid, "value": value}})) {
                    STREAMS.fetch_sub(1, Ordering::Relaxed);
                    return;
                }
                beat = Instant::now();
            }
        }
        // Send a comment line at intervals. The client then knows that the stream lives, and the server finds a client
        // that has gone.
        if beat.elapsed() > Duration::from_secs(10) {
            if write!(stream, ": keep-alive\n\n").and_then(|_| stream.flush()).is_err() {
                STREAMS.fetch_sub(1, Ordering::Relaxed);
                return;
            }
            beat = Instant::now();
        }
    }
}

/// Handles one connection: a request, and its answer or its stream. Why: serve() runs it in a thread for each client.
pub fn connection(source: &dyn Source, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    // A caller that asks for a long answer and never reads it must not hold its place.
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let request = match read_request(&stream) {
        Ok(request) => request,
        Err(Unread::TooLarge) => return request::refuse_too_large(&mut stream),
        Err(Unread::Bad) => return,
    };
    CLIENTS.fetch_add(1, Ordering::Relaxed);
    // DNS (Domain Name System) rebinding: every request, read or write, must name this machine as its Host (Tap #72).
    let local = stream.local_addr().map(|address| address.ip().to_string()).unwrap_or_default();
    if !guard::host_allowed_at(request.headers.get("host").map(String::as_str), &local) {
        let peer = stream.peer_addr().map(|address| address.ip().to_string()).unwrap_or_default();
        let host = format!("host {}", request.headers.get("host").map(String::as_str).unwrap_or(""));
        guard::log_refusal(&host, &request.method, &format!("{} on the ST 2138 port", request.path), &peer);
        return write_answer(&mut stream, "Vary: Origin\r\n", &error_answer(403, "this host name is not this machine (WBS_ALLOW_HOSTS)"));
    }
    let cors = cors(&request);
    if request.method == "OPTIONS" {
        write_answer(&mut stream, &cors, &status(204));
        return;
    }
    let segments: Vec<String> = request.path.strip_prefix(BASE).unwrap_or("").trim_matches('/').split('/').map(String::from).collect();
    let segments: Vec<&str> = segments.iter().map(|segment| segment.as_str()).collect();
    if request.method == "GET" && segments.last() == Some(&"stream") || segments == ["connect"] {
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        let devices = source.devices();
        let detail_level = detail(request.headers.get("detail-level"));
        if segments == ["connect"] {
            return connect(source, &mut stream, &cors, detail_level);
        }
        let Some(device_index) = find(&devices, segments[0]) else {
            return write_answer(&mut stream, &cors, &error_answer(404, format!("no device in slot {}", segments[0])));
        };
        let device = &devices[device_index];
        match &segments[1..] {
            // The device model as components: the device's own fields, each parameter, each command.
            ["stream"] => {
                let mut whole = device.json(detail_level);
                let params = whole.as_object_mut().unwrap().remove("params");
                let commands = whole.as_object_mut().unwrap().remove("commands");
                let mut list = vec![json!({"device": whole})];
                for (oid, descriptor) in params.and_then(|params| params.as_object().cloned()).unwrap_or_default() {
                    list.push(json!({"param": {"oid": oid, "param": descriptor}}));
                }
                for (oid, command) in commands.and_then(|commands| commands.as_object().cloned()).unwrap_or_default() {
                    list.push(json!({"command": {"oid": oid, "command": command}}));
                }
                stream_list(&mut stream, &cors, list);
            }
            ["param-info", "stream"] => {
                let list = device.parameter_oids().iter().filter_map(|oid| Some(information(oid, &device.parameter(oid, false)?))).collect();
                stream_list(&mut stream, &cors, list);
            }
            ["param-info", oid @ .., "stream"] => {
                let fully_qualified = oid.join("/");
                match parameter_of(device, &fully_qualified) {
                    Some((_, descriptor)) => {
                        let mut list = vec![information(&fully_qualified, &descriptor)];
                        for (key, child) in descriptor["params"].as_object().cloned().unwrap_or_default() {
                            list.push(information(&format!("{fully_qualified}/{key}"), &child));
                        }
                        stream_list(&mut stream, &cors, list);
                    }
                    None => write_answer(&mut stream, &cors, &error_answer(404, format!("no param {fully_qualified}"))),
                }
            }
            _ => write_answer(&mut stream, &cors, &error_answer(404, "no such stream")),
        }
        return;
    }
    let devices = source.devices();
    let reply = answer(source, &devices, &request);
    if request.method == "HEAD" {
        Response::new(reply.status).lines(&cors).header("Connection", "close").send(&mut stream, b"");
        return;
    }
    write_answer(&mut stream, &cors, &reply);
}

/// Serves on `listener` for the life of the Tap, one thread for each connection, at most
/// MAXIMUM_CONNECTIONS (a /connect stream holds its place while it is open). Why: lib.rs start() and the tests call it.
pub fn serve(listener: TcpListener, source: &'static dyn Source) {
    ConnectionLimit::new("ST 2138", MAXIMUM_CONNECTIONS).serve(listener, "st2138-conn", move |stream| connection(source, stream));
}
