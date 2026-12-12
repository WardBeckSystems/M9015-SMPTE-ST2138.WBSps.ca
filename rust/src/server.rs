// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The ST 2138 REST provider: SMPTE ST 2138-A's OpenAPI (interface/openapi/openapi.yaml), served at
//! http://<host>:9015/st2138-api/v1. One device per Tap module, each in its own slot.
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
//! Writes (PUT, POST) only while CONTROL is on (off by default): 403 until then, as a client without a write scope.
//! No OAuth: every read is open (the access scopes are declared, for a client to show).

use crate::model::{self, Device, Item};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use wbs_plugin::params::Entry;

pub const BASE: &str = "/st2138-api/v1";

/// What the provider serves: the Tap (tap.rs), or a fixture in the tests.
pub trait Source: Send + Sync {
    /// every device, by slot
    fn devices(&self) -> Vec<Device>;
    /// GET a Tap path: its JSON
    fn get(&self, path: &str) -> Result<Value, String>;
    /// POST a Tap path
    fn post(&self, path: &str, body: &str) -> Result<Value, String>;
    /// set a registry parameter
    fn set(&self, path: &str, value: &Value) -> Result<Value, String>;
    /// a registry parameter's value now (Null: not read yet)
    fn value(&self, path: &str) -> Value;
    /// the registry's revision and what changed after `rev`
    fn since(&self, rev: u64) -> (u64, Vec<Entry>);
    /// writes allowed
    fn control(&self) -> bool;
    /// someone listens: read the values at the quick rate
    fn want(&self) {}
    /// a client did something (for the log and the face)
    fn event(&self, _msg: String) {}
}

static CLIENTS: AtomicUsize = AtomicUsize::new(0);
static STREAMS: AtomicUsize = AtomicUsize::new(0);

/// (requests answered, push streams open)
pub fn counts() -> (usize, usize) {
    (CLIENTS.load(Ordering::Relaxed), STREAMS.load(Ordering::Relaxed))
}

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

fn read_request(s: &TcpStream) -> Option<Request> {
    let mut r = BufReader::new(s.try_clone().ok()?);
    let mut first = String::new();
    r.read_line(&mut first).ok()?;
    let mut w = first.split_whitespace();
    let (method, target) = (w.next()?.to_string(), w.next()?.to_string());
    let mut headers = BTreeMap::new();
    loop {
        let mut l = String::new();
        if r.read_line(&mut l).ok()? == 0 {
            break;
        }
        let l = l.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if len > 4 << 20 {
        return None;
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).ok()?;
    let (path, query) = target.split_once('?').map(|(p, q)| (p.to_string(), q.to_string())).unwrap_or((target, String::new()));
    Some(Request { method, path: pct_decode(&path), query, headers, body })
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(n) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(n);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub struct Answer {
    pub status: u16,
    pub body: Option<Value>,
}

fn ok(v: Value) -> Answer {
    Answer { status: 200, body: Some(v) }
}
fn status(s: u16) -> Answer {
    Answer { status: s, body: None }
}
fn err(s: u16, msg: impl Into<String>) -> Answer {
    Answer { status: s, body: Some(json!({"code": s, "message": msg.into()})) }
}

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

const CORS: &str = "Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, PUT, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, Detail-Level, Language-Code, Request-Start\r\n";

fn write_answer(s: &mut TcpStream, a: &Answer) {
    let body = a.body.as_ref().map(|v| v.to_string()).unwrap_or_default();
    let ctype = if a.body.is_some() { "Content-Type: application/json\r\n" } else { "" };
    let _ = write!(s, "HTTP/1.1 {} {}\r\n{ctype}Content-Length: {}\r\n{CORS}Connection: close\r\n\r\n{body}", a.status, reason(a.status), body.len());
}

/// "FULL" … from a Detail-Level header (a name or its number).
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

fn find(devs: &[Device], slot: &str) -> Option<usize> {
    let n: u16 = slot.parse().ok()?;
    devs.iter().position(|d| d.slot == n)
}

/// A param's value now: a registry parameter as last read, a GET endpoint read now, product's fields.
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
            // the registry's value, at the quick rate while asked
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

fn info(oid: &str, p: &Value) -> Value {
    json!({"info": {"oid": oid, "type": p["type"], "name": p["name"]}})
}

/// Check a value for a param, as the Tap takes it: (registry path, Tap value).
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

/// Answer one request (everything but the streams).
pub fn answer(src: &dyn Source, devs: &[Device], r: &Request) -> Answer {
    let Some(rest) = r.path.strip_prefix(BASE) else { return err(404, format!("the API is at {BASE}")) };
    let segs: Vec<&str> = rest.trim_matches('/').split('/').filter(|s| !s.is_empty()).collect();
    let m = r.method.as_str();
    let json_body = || serde_json::from_slice::<Value>(&r.body).map_err(|e| err(400, format!("body: {e}")));
    let write = || if src.control() { Ok(()) } else { Err(err(403, "read only: CONTROL is off on this Tap")) };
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
                // every one checked before any is set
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

// ---- the streams (server-sent events) ----

fn sse_head(s: &mut TcpStream) -> bool {
    write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n{CORS}Connection: close\r\n\r\n").is_ok()
}

fn sse(s: &mut TcpStream, v: &Value) -> bool {
    write!(s, "data: {v}\n\n").and_then(|_| s.flush()).is_ok()
}

/// A finite stream: its events, then the end.
fn stream_list(s: &mut TcpStream, list: Vec<Value>) {
    if sse_head(s) {
        for v in list {
            if !sse(s, &v) {
                return;
            }
        }
    }
}

/// /connect: every value change while it is open, as push updates.
fn connect(src: &dyn Source, s: &mut TcpStream, detail: &str) {
    if !sse_head(s) {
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
        // a comment line now and then: the client knows the stream lives, a gone client is found
        if beat.elapsed() > Duration::from_secs(10) {
            if write!(s, ": keep-alive\n\n").and_then(|_| s.flush()).is_err() {
                STREAMS.fetch_sub(1, Ordering::Relaxed);
                return;
            }
            beat = Instant::now();
        }
    }
}

/// One connection: a request, its answer (or a stream).
pub fn conn(src: &dyn Source, mut s: TcpStream) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let Some(r) = read_request(&s) else { return };
    CLIENTS.fetch_add(1, Ordering::Relaxed);
    if r.method == "OPTIONS" {
        write_answer(&mut s, &status(204));
        return;
    }
    let segs: Vec<String> = r.path.strip_prefix(BASE).unwrap_or("").trim_matches('/').split('/').map(String::from).collect();
    let segs: Vec<&str> = segs.iter().map(|x| x.as_str()).collect();
    if r.method == "GET" && segs.last() == Some(&"stream") || segs == ["connect"] {
        let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
        let devs = src.devices();
        let det = detail(r.headers.get("detail-level"));
        if segs == ["connect"] {
            return connect(src, &mut s, det);
        }
        let Some(i) = find(&devs, segs[0]) else { return write_answer(&mut s, &err(404, format!("no device in slot {}", segs[0]))) };
        let d = &devs[i];
        match &segs[1..] {
            // the device model as components: the device's own fields, each param, each command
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
                stream_list(&mut s, list);
            }
            ["param-info", "stream"] => {
                let list = d.param_oids().iter().filter_map(|o| Some(info(o, &d.param(o, false)?))).collect();
                stream_list(&mut s, list);
            }
            ["param-info", oid @ .., "stream"] => {
                let fq = oid.join("/");
                match param_of(d, &fq) {
                    Some((_, p)) => {
                        let mut list = vec![info(&fq, &p)];
                        for (k, c) in p["params"].as_object().cloned().unwrap_or_default() {
                            list.push(info(&format!("{fq}/{k}"), &c));
                        }
                        stream_list(&mut s, list);
                    }
                    None => write_answer(&mut s, &err(404, format!("no param {fq}"))),
                }
            }
            _ => write_answer(&mut s, &err(404, "no such stream")),
        }
        return;
    }
    let devs = src.devices();
    let a = answer(src, &devs, &r);
    if r.method == "HEAD" {
        let _ = write!(s, "HTTP/1.1 {} {}\r\n{CORS}Connection: close\r\n\r\n", a.status, reason(a.status));
        return;
    }
    write_answer(&mut s, &a);
}

/// Serve forever on `l`.
pub fn serve(l: TcpListener, src: &'static dyn Source) {
    for c in l.incoming().flatten() {
        std::thread::Builder::new().name("st2138-conn".into()).spawn(move || conn(src, c)).ok();
    }
}
