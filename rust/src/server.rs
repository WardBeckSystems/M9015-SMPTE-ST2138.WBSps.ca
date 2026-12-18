// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The ST 2138 REST provider: SMPTE ST 2138-A's OpenAPI (interface/openapi/openapi.yaml), served at
//! http://<host>:9015/st2138-api/v1. There is one device for each Tap module, each in its own slot.
//!
//! Why a separate file: the HTTP server and its routes are one job. It reads the Tap only through the Source trait,
//! so that the tests can serve a fixture. Used by lib.rs (start, the counts), tap.rs (Source), consumer.rs (BASE)
//! and tests.rs.
//!
//!   GET  /health                           200
//!   GET  /devices                          {"slots": [..]}
//!   GET  /{slot}                           the device model (Detail-Level header: FULL, MINIMAL, COMMANDS, NONE …)
//!   GET  /{slot}/stream                    the same as device components, one SSE each
//!   GET  /{slot}/param/{fqoid}             {oid, param}
//!   GET  /{slot}/param-info/{fqoid}        {info: {oid, type, name}}; …/stream the param and its children;
//!   GET  /{slot}/param-info/stream         every top-level param
//!   GET  /{slot}/value/{fqoid}             its value ({"float32_value": -6.5} …)
//!   PUT  /{slot}/value/{fqoid}             set it (204)
//!   PUT  /{slot}/values                    {"values": [{fqoid, value} …]}: every one checked first, then set
//!   POST /{slot}/command/{fqoid}[?respond=true]   a command ({"response": value} | {"exception": …})
//!   GET  /{slot}/languages                 ["en"]
//!   GET  /connect                          SSE: push updates (a parameter's value changed: {"slot", "value": {oid, value}})
//!
//! Writes (PUT, POST) operate only while CONTROL is on (off by default). Until then they answer 403, as for a client
//! without a write scope. There is no OAuth: each read is open. The access scopes are declared, so that a client can
//! show them.

use crate::model::{self, Device, Item};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use wbs_common::guard;
use wbs_common::request::{self, HeadError};
use wbs_plugin::params::Entry;

/// The base path of the API. Why: the server, Bonjour (TXT path) and the consumer use it.
pub const BASE: &str = "/st2138-api/v1";

/// What the provider serves: the Tap (tap.rs), or a fixture in the tests.
///
/// Why: the server must run in the tests without a Tap.
pub trait Source: Send + Sync {
    /// Gives each device, by slot.
    fn devices(&self) -> Vec<Device>;
    /// Sends GET to a Tap path, and gives its JSON.
    fn get(&self, path: &str) -> Result<Value, String>;
    /// Sends POST to a Tap path.
    fn post(&self, path: &str, body: &str) -> Result<Value, String>;
    /// Sets a registry parameter.
    fn set(&self, path: &str, value: &Value) -> Result<Value, String>;
    /// Gives a registry parameter's value now (Null: not read yet).
    fn value(&self, path: &str) -> Value;
    /// Gives the registry's revision and what changed after `rev`.
    fn since(&self, rev: u64) -> (u64, Vec<Entry>);
    /// Tells if writes are allowed (CONTROL).
    fn control(&self) -> bool;
    /// Tells the source that a client listens, so that it reads the values at the quick rate.
    fn want(&self) {}
    /// Records what a client did (for the log and the face).
    fn event(&self, _msg: String) {}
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
}

/// Why a request was not read: the peer closed or sent a bad one, or its head is over 64 KiB (answer 431).
enum Unread {
    Bad,
    TooLarge,
}

/// Reads one HTTP/1.1 request: the head with wbs_common's bounded reader (64 KiB, Tap #76), the body by Content-Length.
///
/// Why: the server has no HTTP library. It needs only this much of HTTP.
fn read_request(s: &TcpStream) -> Result<Request, Unread> {
    let mut r = BufReader::new(s.try_clone().map_err(|_| Unread::Bad)?);
    let head = match request::read_head(&mut r) {
        Ok(h) => h,
        Err(HeadError::TooLarge) => return Err(Unread::TooLarge),
        Err(HeadError::Closed) => return Err(Unread::Bad),
    };
    if head.method.is_empty() {
        return Err(Unread::Bad);
    }
    let len = head.content_length();
    if len > 4 << 20 {
        return Err(Unread::Bad);
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).map_err(|_| Unread::Bad)?;
    let (path, query) = head.path_query();
    let query = query.to_string();
    let headers: BTreeMap<String, String> = head.headers.into_iter().collect();
    Ok(Request { method: head.method, path, query, headers, body })
}

/// The answer to one request: a status and an optional JSON body. Why: answer() gives it, and the tests check it.
pub struct Answer {
    pub status: u16,
    pub body: Option<Value>,
}

/// Gives 200 with a body. Why: a short form for answer().
fn ok(v: Value) -> Answer {
    Answer { status: 200, body: Some(v) }
}
/// Gives a status with no body. Why: a short form for answer().
fn status(s: u16) -> Answer {
    Answer { status: s, body: None }
}
/// Gives an error status with {"error": msg}. Why: a short form for answer().
fn err(s: u16, msg: impl Into<String>) -> Answer {
    Answer { status: s, body: Some(json!({"code": s, "message": msg.into()})) }
}

/// Gives the HTTP reason phrase of a status. Why: the status line needs it.
fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

/// The CORS headers for a request: none for a program or an unknown web page, else the page's own origin.
///
/// Why: the test tool and the XTM are pages of another origin that read the API. ST 2138-A requires no CORS, and a value
/// here holds the answer of a Tap GET, so an unknown page must not read it (wbs_common::guard, "The node ports").
fn cors(r: &Request) -> String {
    match r.headers.get("origin") {
        Some(o) if guard::origin_allowed(o, guard::policy()) => format!("Vary: Origin\r\nAccess-Control-Allow-Origin: {o}\r\n{CORS}"),
        _ => "Vary: Origin\r\n".into(),
    }
}

/// The methods and headers that `cors` allows. Why: the preflight of a PUT, and of a GET with a Detail-Level.
const CORS: &str = "Access-Control-Allow-Methods: GET, PUT, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, Detail-Level, Language-Code, Request-Start\r\n";

/// Writes an answer as HTTP/1.1 and closes the connection. Why: each request has one answer.
fn write_answer(s: &mut TcpStream, cors: &str, a: &Answer) {
    let body = a.body.as_ref().map(|v| v.to_string()).unwrap_or_default();
    let ctype = if a.body.is_some() { "Content-Type: application/json\r\n" } else { "" };
    let _ = write!(s, "HTTP/1.1 {} {}\r\n{ctype}Content-Length: {}\r\n{cors}Connection: close\r\n\r\n{body}", a.status, reason(a.status), body.len());
}

/// Gives the detail level ("FULL" …) from a Detail-Level header (a name or its number). FULL when there is none.
///
/// Why: GET /{slot} and /connect answer by the detail level.
pub fn detail(h: Option<&String>) -> &'static str {
    const L: [&str; 6] = ["FULL", "MINIMAL", "SUBSCRIPTIONS", "COMMANDS", "NONE", "UNSET"];
    let Some(h) = h else { return "FULL" };
    let h = h.trim().to_ascii_uppercase();
    let l = h.parse::<usize>().ok().and_then(|n| L.get(n).copied()).or_else(|| L.iter().copied().find(|x| *x == h)).unwrap_or("FULL");
    if l == "UNSET" {
        "FULL"
    } else {
        l
    }
}

/// Gives the index of the device in a slot. Why: each slot route finds its device.
fn find(devs: &[Device], slot: &str) -> Option<usize> {
    let n: u16 = slot.parse().ok()?;
    devs.iter().position(|d| d.slot == n)
}

/// Gives a param's value now: a registry parameter as last read, a GET endpoint read now, or the product's fields.
///
/// Why: GET /value and the tester read values through it.
pub fn value_of(src: &dyn Source, d: &Device, fqoid: &str) -> Result<Value, Answer> {
    let mut parts = fqoid.split('/');
    let top = parts.next().unwrap_or("");
    let rest: Vec<&str> = parts.collect();
    if top == "product" {
        let v = d.product_value();
        return match rest.as_slice() {
            [] => Ok(v),
            [f] => v["struct_value"]["fields"].get(*f).cloned().ok_or_else(|| err(404, format!("no product/{f}"))),
            _ => Err(err(404, "no such oid")),
        };
    }
    if !rest.is_empty() {
        return Err(err(404, "no such oid"));
    }
    match d.params.get(top) {
        Some(Item::Param(e)) => {
            // The registry's value, at the quick rate while asked.
            src.want();
            let v = src.value(&e.param.path);
            model::to_catena(&e.param.kind, &v).ok_or_else(|| err(503, "not read yet"))
        }
        Some(Item::Get(path)) => match src.get(path) {
            Ok(v) => Ok(json!({"string_value": v.to_string()})),
            Err(e) => Err(err(500, e)),
        },
        _ => Err(err(404, format!("no param {fqoid}"))),
    }
}

/// Gives (oid, descriptor) of a param or a command, or a field of the product struct. Why: /param and /param-info use it.
fn param_of(d: &Device, fqoid: &str) -> Option<(String, Value)> {
    let mut parts = fqoid.split('/');
    let top = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    let p = d.param(top, true)?;
    match rest.as_slice() {
        [] => Some((top.to_string(), p)),
        [f] => Some((f.to_string(), p["params"].get(*f)?.clone())),
        _ => None,
    }
}

/// Gives the short info of a param: oid, type, name. Why: /param-info answers with it.
fn info(oid: &str, p: &Value) -> Value {
    json!({"info": {"oid": oid, "type": p["type"], "name": p["name"]}})
}

/// Checks a value for a param, and gives it as the Tap takes it: (registry path, Tap value).
///
/// Why: PUT /value and PUT /values check each value before any write.
fn check_set(d: &Device, fqoid: &str, v: &Value) -> Result<(String, Value), Answer> {
    match d.params.get(fqoid) {
        Some(Item::Param(e)) => {
            if e.param.set.is_none() {
                return Err(err(403, format!("{fqoid} is read only")));
            }
            model::from_catena(&e.param.kind, v).map(|x| (e.param.path.clone(), x)).map_err(|m| err(400, format!("{fqoid}: {m}")))
        }
        Some(_) => Err(err(403, format!("{fqoid} is read only"))),
        None if fqoid == "product" || fqoid.starts_with("product/") => Err(err(403, "product is read only")),
        None => Err(err(404, format!("no param {fqoid}"))),
    }
}

/// Answers one request (all routes but the streams).
///
/// Why: conn() calls it, and the tests call it with no socket.
pub fn answer(src: &dyn Source, devs: &[Device], r: &Request) -> Answer {
    let Some(rest) = r.path.strip_prefix(BASE) else { return err(404, format!("the API is at {BASE}")) };
    let segs: Vec<&str> = rest.trim_matches('/').split('/').filter(|s| !s.is_empty()).collect();
    let m = r.method.as_str();
    let json_body = || serde_json::from_slice::<Value>(&r.body).map_err(|e| err(400, format!("body: {e}")));
    let page_ok = guard::node_may_write(r.headers.get("origin").map(String::as_str), r.headers.get("host").map(String::as_str), guard::policy());
    let write = || match (page_ok, src.control()) {
        (false, _) => Err(err(403, "this web page may not write (WBS_ALLOW_ORIGINS)")),
        (_, false) => Err(err(403, "read only: CONTROL is off on this Tap")),
        _ => Ok(()),
    };
    match (m, segs.as_slice()) {
        ("GET" | "HEAD", ["health"]) => status(200),
        ("GET", ["devices"]) => ok(json!({"slots": devs.iter().map(|d| d.slot).collect::<Vec<_>>()})),
        (_, [slot, ..]) if *slot != "connect" && find(devs, slot).is_none() => err(404, format!("no device in slot {slot}")),
        ("GET", [slot]) => ok(devs[find(devs, slot).unwrap()].json(detail(r.headers.get("detail-level")))),
        ("GET", [_, "languages"]) => ok(json!(["en"])),
        ("GET", [_, "language-pack", _]) => err(404, "the names are English only"),
        ("GET", [slot, "param", oid @ ..]) => {
            let d = &devs[find(devs, slot).unwrap()];
            match param_of(d, &oid.join("/")) {
                Some((o, p)) => ok(json!({"oid": o, "param": p})),
                None => err(404, format!("no param {}", oid.join("/"))),
            }
        }
        ("GET", [slot, "param-info", oid @ ..]) => {
            let d = &devs[find(devs, slot).unwrap()];
            match param_of(d, &oid.join("/")) {
                Some((_, p)) => {
                    let mut i = info(&oid.join("/"), &p);
                    i["info"].as_object_mut().unwrap().retain(|_, v| !v.is_null());
                    ok(i)
                }
                None => err(404, format!("no param {}", oid.join("/"))),
            }
        }
        ("GET", [slot, "value", oid @ ..]) => {
            let d = &devs[find(devs, slot).unwrap()];
            match value_of(src, d, &oid.join("/")) {
                Ok(v) => ok(v),
                Err(a) => a,
            }
        }
        ("PUT", [slot, "value", oid @ ..]) => {
            let d = &devs[find(devs, slot).unwrap()];
            let fq = oid.join("/");
            let run = || -> Result<Answer, Answer> {
                write()?;
                let (path, v) = check_set(d, &fq, &json_body()?)?;
                src.set(&path, &v).map_err(|e| err(500, e))?;
                src.event(format!("slot {} {}: {fq} = {v}", d.slot, d.module.name));
                Ok(status(204))
            };
            run().unwrap_or_else(|a| a)
        }
        ("PUT", [slot, "values"]) => {
            let d = &devs[find(devs, slot).unwrap()];
            let run = || -> Result<Answer, Answer> {
                write()?;
                let b = json_body()?;
                let list = b["values"].as_array().ok_or_else(|| err(400, "{\"values\": [{fqoid, value}]}"))?;
                // Check each value before any is set.
                let sets = list
                    .iter()
                    .map(|x| check_set(d, x["fqoid"].as_str().unwrap_or(""), &x["value"]))
                    .collect::<Result<Vec<_>, _>>()?;
                for (path, v) in &sets {
                    src.set(path, v).map_err(|e| err(500, e))?;
                }
                src.event(format!("slot {} {}: {} values set", d.slot, d.module.name, sets.len()));
                Ok(status(204))
            };
            run().unwrap_or_else(|a| a)
        }
        ("POST", [slot, "command", oid @ ..]) => {
            let d = &devs[find(devs, slot).unwrap()];
            let fq = oid.join("/");
            let respond = r.query.split('&').any(|kv| kv == "respond=true");
            let run = || -> Result<Answer, Answer> {
                write()?;
                let item = d.commands.get(&fq).ok_or_else(|| err(404, format!("no command {fq}")))?;
                let out = match item {
                    Item::Post(path) => {
                        let body = if r.body.is_empty() {
                            "{}".to_string()
                        } else {
                            let v = json_body()?;
                            v["string_value"].as_str().map(String::from).ok_or_else(|| err(400, "a STRING: {\"string_value\": \"{JSON body}\"}"))?
                        };
                        src.post(path, if body.trim().is_empty() { "{}" } else { &body }).map(|v| json!({"string_value": v.to_string()}))
                    }
                    Item::Action(e) => src.set(&e.param.path, &Value::Null).map(|_| json!({"empty_value": {}})),
                    _ => return Err(err(404, format!("no command {fq}"))),
                };
                src.event(format!("slot {} {}: command {fq}{}", d.slot, d.module.name, if out.is_err() { " failed" } else { "" }));
                Ok(match (out, respond) {
                    (Ok(v), true) => ok(json!({"response": v})),
                    (Err(e), true) => ok(json!({"exception": {"type": "TAP", "error_message": {"display_strings": {"en": e}}}})),
                    (Ok(_), false) => status(200),
                    (Err(e), false) => err(500, e),
                })
            };
            run().unwrap_or_else(|a| a)
        }
        ("GET", _) => err(404, "not found"),
        _ => err(405, format!("{m} not here")),
    }
}

// ---- The streams (server-sent events) ----

/// Writes the head of a server-sent event stream. False when the client is gone. Why: each stream starts with it.
fn sse_head(s: &mut TcpStream, cors: &str) -> bool {
    write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n{cors}Connection: close\r\n\r\n").is_ok()
}

/// Writes one event. False when the client is gone. Why: each stream sends its events with it.
fn sse(s: &mut TcpStream, v: &Value) -> bool {
    write!(s, "data: {v}\n\n").and_then(|_| s.flush()).is_ok()
}

/// Sends a finite stream: its events, then the end. Why: the /stream routes of ST 2138-A.
fn stream_list(s: &mut TcpStream, cors: &str, list: Vec<Value>) {
    if sse_head(s, cors) {
        for v in list {
            if !sse(s, &v) {
                return;
            }
        }
    }
}

/// Sends /connect: each value change while it is open, as push updates.
///
/// Why: ST 2138 clients subscribe to the changes and do not poll.
fn connect(src: &dyn Source, s: &mut TcpStream, cors: &str, detail: &str) {
    if !sse_head(s, cors) {
        return;
    }
    STREAMS.fetch_add(1, Ordering::Relaxed);
    let (mut rev, _) = src.since(u64::MAX);
    let mut devs = src.devices();
    let mut built = Instant::now();
    let mut beat = Instant::now();
    let quiet = matches!(detail, "NONE" | "MINIMAL" | "COMMANDS");
    loop {
        src.want();
        std::thread::sleep(Duration::from_millis(250));
        if built.elapsed() > Duration::from_secs(10) {
            devs = src.devices();
            built = Instant::now();
        }
        let (now, changed) = src.since(rev);
        rev = now;
        if !quiet {
            for e in changed {
                let Some(d) = devs.iter().find(|d| d.module.name == e.param.module) else { continue };
                let (Some(oid), Some(v)) = (d.by_path.get(&e.param.path), model::to_catena(&e.param.kind, &e.value)) else { continue };
                if d.commands.contains_key(oid) {
                    continue;
                }
                if !sse(s, &json!({"slot": d.slot, "value": {"oid": oid, "value": v}})) {
                    STREAMS.fetch_sub(1, Ordering::Relaxed);
                    return;
                }
                beat = Instant::now();
            }
        }
        // Send a comment line at intervals. The client then knows that the stream lives, and the server finds a client
        // that has gone.
        if beat.elapsed() > Duration::from_secs(10) {
            if write!(s, ": keep-alive\n\n").and_then(|_| s.flush()).is_err() {
                STREAMS.fetch_sub(1, Ordering::Relaxed);
                return;
            }
            beat = Instant::now();
        }
    }
}

/// Handles one connection: a request, and its answer or its stream. Why: serve() runs it in a thread for each client.
pub fn conn(src: &dyn Source, mut s: TcpStream) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let r = match read_request(&s) {
        Ok(r) => r,
        Err(Unread::TooLarge) => return request::refuse_too_large(&mut s),
        Err(Unread::Bad) => return,
    };
    CLIENTS.fetch_add(1, Ordering::Relaxed);
    // DNS rebinding: every request, read or write, must name this machine as its Host (Tap #72).
    let local = s.local_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    if !guard::host_allowed_at(r.headers.get("host").map(String::as_str), &local) {
        let peer = s.peer_addr().map(|a| a.ip().to_string()).unwrap_or_default();
        guard::log_refusal(&format!("host {}", r.headers.get("host").map(String::as_str).unwrap_or("")), &r.method, &format!("{} on the ST 2138 port", r.path), &peer);
        return write_answer(&mut s, "Vary: Origin\r\n", &err(403, "this host name is not this machine (WBS_ALLOW_HOSTS)"));
    }
    let cors = cors(&r);
    if r.method == "OPTIONS" {
        write_answer(&mut s, &cors, &status(204));
        return;
    }
    let segs: Vec<String> = r.path.strip_prefix(BASE).unwrap_or("").trim_matches('/').split('/').map(String::from).collect();
    let segs: Vec<&str> = segs.iter().map(|x| x.as_str()).collect();
    if r.method == "GET" && segs.last() == Some(&"stream") || segs == ["connect"] {
        let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
        let devs = src.devices();
        let det = detail(r.headers.get("detail-level"));
        if segs == ["connect"] {
            return connect(src, &mut s, &cors, det);
        }
        let Some(i) = find(&devs, segs[0]) else { return write_answer(&mut s, &cors, &err(404, format!("no device in slot {}", segs[0]))) };
        let d = &devs[i];
        match &segs[1..] {
            // The device model as components: the device's own fields, each param, each command.
            ["stream"] => {
                let mut whole = d.json(det);
                let params = whole.as_object_mut().unwrap().remove("params");
                let commands = whole.as_object_mut().unwrap().remove("commands");
                let mut list = vec![json!({"device": whole})];
                for (oid, p) in params.and_then(|p| p.as_object().cloned()).unwrap_or_default() {
                    list.push(json!({"param": {"oid": oid, "param": p}}));
                }
                for (oid, c) in commands.and_then(|p| p.as_object().cloned()).unwrap_or_default() {
                    list.push(json!({"command": {"oid": oid, "command": c}}));
                }
                stream_list(&mut s, &cors, list);
            }
            ["param-info", "stream"] => {
                let list = d.param_oids().iter().filter_map(|o| Some(info(o, &d.param(o, false)?))).collect();
                stream_list(&mut s, &cors, list);
            }
            ["param-info", oid @ .., "stream"] => {
                let fq = oid.join("/");
                match param_of(d, &fq) {
                    Some((_, p)) => {
                        let mut list = vec![info(&fq, &p)];
                        for (k, c) in p["params"].as_object().cloned().unwrap_or_default() {
                            list.push(info(&format!("{fq}/{k}"), &c));
                        }
                        stream_list(&mut s, &cors, list);
                    }
                    None => write_answer(&mut s, &cors, &err(404, format!("no param {fq}"))),
                }
            }
            _ => write_answer(&mut s, &cors, &err(404, "no such stream")),
        }
        return;
    }
    let devs = src.devices();
    let a = answer(src, &devs, &r);
    if r.method == "HEAD" {
        let _ = write!(s, "HTTP/1.1 {} {}\r\n{cors}Connection: close\r\n\r\n", a.status, reason(a.status));
        return;
    }
    write_answer(&mut s, &cors, &a);
}

/// Serves on `l` for the life of the Tap, one thread for each connection. Why: lib.rs start() and the tests call it.
pub fn serve(l: TcpListener, src: &'static dyn Source) {
    for c in l.incoming().flatten() {
        std::thread::Builder::new().name("st2138-conn".into()).spawn(move || conn(src, c)).ok();
    }
}
