// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The tests of the crate: the provider on a port of its own, over a fixture source, checked by the tester. They also
//! check the writes, the CONTROL gate, multi-set, the commands and the /connect push stream.
//!
//! Why a separate file: the tests need a fixture source and a real socket, apart from each file's unit tests. Used by
//! lib.rs (`#[cfg(test)] mod tests`).

use crate::consumer::{self, Report};
use crate::model::{Device, Module};
use crate::server::{self, Source};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use wbs_plugin::params::{Entry, Param};

/// A source with two modules (faders, timer) and fixed values. Why: the server runs with no Tap.
struct Fixture {
    values: Mutex<BTreeMap<String, (Value, u64)>>,
    rev: Mutex<u64>,
    control: AtomicBool,
    posts: Mutex<Vec<(String, String)>>,
}

/// Gives the fixture's parameters: one of each kind. Why: each Catena type and constraint gets a test.
fn params() -> Vec<Param> {
    vec![
        Param::number("faders", "faders/3/level", "FADERS 3 · LEVEL", -90.0, 10.0, "dB", 0.5).write("/api/faders", "{\"level\": $v}"),
        Param::boolean("faders", "faders/3/on", "FADERS 3 · ON").write("/api/faders", "{\"on\": $v}").on_air(),
        Param::number("faders", "faders/bank", "BANK", 1.0, 4.0, "", 1.0),
        Param::options("faders", "faders/mode", "MODE", &["VCA", "DCA"]).write("/api/faders", "{\"mode\": $v}"),
        Param::text("faders", "faders/name", "NAME").write("/api/faders", "{\"name\": $v}"),
        Param::action("faders", "faders/reset", "RESET").write("/api/faders", "{\"reset\": true}"),
        Param::boolean("timer", "timer/a/run", "TIMER A · RUN").write("/api/timer", "{\"run\": $v}"),
    ]
}

impl Fixture {
    /// Gives the fixture with its first values. CONTROL is off.
    fn new() -> Fixture {
        let v = [("faders/3/level", json!(-6.5)), ("faders/3/on", json!(true)), ("faders/bank", json!(2)), ("faders/mode", json!("VCA")), ("faders/name", json!("HOST")), ("timer/a/run", json!(false))];
        Fixture {
            values: Mutex::new(v.into_iter().map(|(k, x)| (k.to_string(), (x, 1))).collect()),
            rev: Mutex::new(1),
            control: AtomicBool::new(false),
            posts: Mutex::new(Vec::new()),
        }
    }
    /// Gives the registry entries of a module, with their values now.
    fn entries(&self, module: &str) -> Vec<Entry> {
        let v = self.values.lock().unwrap();
        params().into_iter().filter(|p| p.module == module).map(|p| {
            let (value, rev) = v.get(&p.path).cloned().unwrap_or((Value::Null, 0));
            Entry { param: p, value, rev }
        }).collect()
    }
}

impl Source for Fixture {
    fn devices(&self) -> Vec<Device> {
        let m = |name: &str, slot: u16, eps: Vec<(&str, bool, bool)>| {
            Device::new(slot, Module { name: name.into(), host: "test".into(), version: "1.0.0".into(), endpoints: eps.into_iter().map(|(p, g, po)| (p.to_string(), g, po)).collect(), params: self.entries(name) })
        };
        vec![
            m("faders", 1, vec![("/api/faders", true, true), ("/api/faders/ch/", false, true)]),
            m("timer", 4, vec![("/api/timer", true, true)]),
        ]
    }
    fn get(&self, path: &str) -> Result<Value, String> {
        Ok(json!({"path": path, "ok": true}))
    }
    fn post(&self, path: &str, body: &str) -> Result<Value, String> {
        self.posts.lock().unwrap().push((path.into(), body.into()));
        Ok(json!({"posted": path}))
    }
    fn set(&self, path: &str, value: &Value) -> Result<Value, String> {
        let mut r = self.rev.lock().unwrap();
        *r += 1;
        self.values.lock().unwrap().insert(path.to_string(), (value.clone(), *r));
        Ok(json!({"ok": true}))
    }
    fn value(&self, path: &str) -> Value {
        self.values.lock().unwrap().get(path).map(|x| x.0.clone()).unwrap_or(Value::Null)
    }
    fn since(&self, rev: u64) -> (u64, Vec<Entry>) {
        let now = *self.rev.lock().unwrap();
        let mut all = self.entries("faders");
        all.extend(self.entries("timer"));
        (now, all.into_iter().filter(|e| e.rev > rev).collect())
    }
    fn control(&self) -> bool {
        self.control.load(Ordering::Relaxed)
    }
}

/// Serves a fixture on a free port of 127.0.0.1. Gives the fixture and its address. Why: each test has its own server.
fn serve() -> (&'static Fixture, String) {
    let f: &'static Fixture = Box::leak(Box::new(Fixture::new()));
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || server::serve(l, f));
    (f, addr)
}

#[test]
fn the_tester_passes_the_provider() {
    let (_, addr) = serve();
    let mut r = Report::default();
    consumer::run_test(&consumer::base_of(&addr), &mut r);
    assert!(r.fail.is_empty(), "{:#?}", r.fail);
    assert_eq!(r.slots, 2);
    assert!(r.pass > 60, "{} checks", r.pass);
}

#[test]
fn reads_and_writes() {
    let (f, addr) = serve();
    let base = consumer::base_of(&addr);
    let c = |m: &str, p: &str, b: Option<Value>| consumer::call(m, &format!("{base}{p}"), b.as_ref()).unwrap();
    assert_eq!(c("GET", "/devices", None), (200, json!({"slots": [1, 4]})));
    assert_eq!(c("GET", "/1/value/faders_3_level", None), (200, json!({"float32_value": -6.5})));
    assert_eq!(c("GET", "/1/value/product/vendor", None), (200, json!({"string_value": "Ward-Beck Systems"})));
    let got = c("GET", "/1/value/get_faders", None).1;
    assert_eq!(serde_json::from_str::<Value>(got["string_value"].as_str().unwrap()).unwrap(), json!({"ok": true, "path": "/api/faders"}));
    // CONTROL off: read only.
    assert_eq!(c("PUT", "/1/value/faders_3_level", Some(json!({"float32_value": -3.0}))).0, 403);
    f.control.store(true, Ordering::Relaxed);
    assert_eq!(c("PUT", "/1/value/faders_3_level", Some(json!({"float32_value": -3.0}))).0, 204);
    assert_eq!(f.value("faders/3/level"), json!(-3.0));
    assert_eq!(c("PUT", "/1/value/faders_3_level", Some(json!({"float32_value": 30.0}))).0, 400, "outside its range");
    assert_eq!(c("PUT", "/1/value/faders_bank", Some(json!({"int32_value": 3}))).0, 403, "read only");
    assert_eq!(c("PUT", "/1/value/faders_mode", Some(json!({"string_value": "XYZ"}))).0, 400);
    // Multi-set: all or none.
    let bad = json!({"values": [{"fqoid": "faders_3_on", "value": {"int32_value": 0}}, {"fqoid": "faders_mode", "value": {"string_value": "XYZ"}}]});
    assert_eq!(c("PUT", "/1/values", Some(bad)).0, 400);
    assert_eq!(f.value("faders/3/on"), json!(true), "nothing set when one is wrong");
    let good = json!({"values": [{"fqoid": "faders_3_on", "value": {"int32_value": 0}}, {"fqoid": "faders_mode", "value": {"string_value": "DCA"}}]});
    assert_eq!(c("PUT", "/1/values", Some(good)).0, 204);
    assert_eq!((f.value("faders/3/on"), f.value("faders/mode")), (json!(false), json!("DCA")));
    // Commands.
    let (s, r) = c("POST", "/1/command/post_faders?respond=true", Some(json!({"string_value": "{\"bank\": 2}"})));
    assert_eq!((s, &r["response"]["string_value"]), (200, &json!("{\"posted\":\"/api/faders\"}")));
    assert_eq!(f.posts.lock().unwrap().last().unwrap(), &("/api/faders".to_string(), "{\"bank\": 2}".to_string()));
    assert_eq!(c("POST", "/1/command/faders_reset?respond=true", None), (200, json!({"response": {"empty_value": {}}})));
    assert_eq!(c("GET", "/9", None).0, 404);
}

/// A web page that is not known reads nothing (no CORS headers) and writes nothing, also with CONTROL on; a program and a
/// Ward-Beck page do.
#[test]
fn a_foreign_page_reads_and_writes_nothing() {
    let (f, addr) = serve();
    f.control.store(true, Ordering::Relaxed);
    let ask = |method: &str, path: &str, origin: Option<&str>, body: &str| -> String {
        let mut s = TcpStream::connect(&addr).unwrap();
        let o = origin.map(|o| format!("Origin: {o}\r\n")).unwrap_or_default();
        write!(s, "{method} /st2138-api/v1{path} HTTP/1.1\r\nHost: {addr}\r\n{o}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut t = String::new();
        let _ = std::io::Read::read_to_string(&mut s, &mut t);
        t
    };
    let (evil, xtm, off) = (Some("https://evil.example"), Some("https://xtm.wbsps.ca"), r#"{"int32_value": 0}"#);
    for (m, p) in [("OPTIONS", "/1/value/faders_3_on"), ("GET", "/devices"), ("GET", "/1/stream")] {
        assert!(!ask(m, p, evil, "").contains("Access-Control"), "{m} {p}");
        assert!(ask(m, p, xtm, "").contains("Access-Control-Allow-Origin: https://xtm.wbsps.ca\r\n"), "{m} {p}");
    }
    assert!(ask("PUT", "/1/value/faders_3_on", evil, off).starts_with("HTTP/1.1 403"));
    assert!(ask("POST", "/1/command/faders_reset", evil, "").starts_with("HTTP/1.1 403"));
    assert_eq!(f.value("faders/3/on"), json!(true));
    for o in [None, xtm] {
        assert!(ask("PUT", "/1/value/faders_3_on", o, off).starts_with("HTTP/1.1 204"), "{o:?}");
    }
    assert_eq!(f.value("faders/3/on"), json!(false));
}

#[test]
fn values_are_pushed() {
    let (f, addr) = serve();
    let mut s = TcpStream::connect(&addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(s, "GET /st2138-api/v1/connect HTTP/1.1\r\nHost: {addr}\r\n\r\n").unwrap();
    let mut r = BufReader::new(s);
    let mut line = String::new();
    while line != "\r\n" {
        line.clear();
        r.read_line(&mut line).unwrap();
    }
    std::thread::sleep(Duration::from_millis(400));
    f.set("timer/a/run", &json!(true)).unwrap();
    loop {
        line.clear();
        r.read_line(&mut line).unwrap();
        if let Some(d) = line.strip_prefix("data: ") {
            let v: Value = serde_json::from_str(d.trim()).unwrap();
            assert_eq!(v, json!({"slot": 4, "value": {"oid": "timer_a_run", "value": {"int32_value": 1}}}));
            break;
        }
    }
}

#[test]
fn device_stream_is_components() {
    let (_, addr) = serve();
    let mut s = TcpStream::connect(&addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(s, "GET /st2138-api/v1/1/stream HTTP/1.1\r\nHost: {addr}\r\n\r\n").unwrap();
    let mut text = String::new();
    let _ = std::io::Read::read_to_string(&mut s, &mut text);
    let events: Vec<Value> = text.lines().filter_map(|l| l.strip_prefix("data: ")).map(|d| serde_json::from_str(d).unwrap()).collect();
    assert!(events[0]["device"]["slot"] == 1 && events[0]["device"].get("params").is_none());
    assert!(events.iter().any(|e| e["param"]["oid"] == "product"));
    assert!(events.iter().any(|e| e["command"]["oid"] == "post_faders"));
}

/// Sends raw bytes to a server and gives the whole answer. Why: the tests of bad requests.
fn raw(addr: &str, req: &[u8]) -> String {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let _ = s.write_all(req);
    let mut out = Vec::new();
    let _ = std::io::Read::read_to_end(&mut s, &mut out);
    String::from_utf8_lossy(&out).into_owned()
}

/// DNS rebinding: a hostile Host reads nothing, with or without an Origin; this machine's address reads (Tap #72).
#[test]
fn a_rebound_host_reads_nothing() {
    let (_, addr) = serve();
    let port = addr.rsplit(':').next().unwrap();
    for h in ["rebound.example".to_string(), format!("rebound.example:{port}")] {
        let a = raw(&addr, format!("GET /st2138-api/v1/1 HTTP/1.1\r\nHost: {h}\r\n\r\n").as_bytes());
        assert!(a.starts_with("HTTP/1.1 403") && !a.contains("\"slot\""), "{h}: {a}");
    }
    let a = raw(&addr, format!("GET /st2138-api/v1/1 HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes());
    assert!(a.starts_with("HTTP/1.1 200") && a.contains("\"slot\":1"), "{a}");
    let a = raw(&addr, b"GET /st2138-api/v1/1 HTTP/1.0\r\n\r\n");
    assert!(a.starts_with("HTTP/1.1 200"), "no Host (a script): {a}");
}

/// A split UTF-8 escape is a 404, not a panic; a 1 MiB header line gets 431 or a close (Tap #76).
#[test]
fn bad_requests_do_not_hurt() {
    let (_, addr) = serve();
    let a = raw(&addr, "GET /%aé HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n".as_bytes());
    assert!(a.starts_with("HTTP/1.1 404"), "{a}");
    let a = raw(&addr, "GET /st2138-api/v1/1/value/%aé HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n".as_bytes());
    assert!(a.starts_with("HTTP/1.1 404"), "{a}");
    let mut big = b"GET /st2138-api/v1/devices HTTP/1.1\r\nX-Big: ".to_vec();
    big.extend(std::iter::repeat_n(b'a', 1 << 20));
    let a = raw(&addr, &big);
    assert!(a.is_empty() || a.starts_with("HTTP/1.1 431"), "{a}");
    let a = raw(&addr, b"GET /st2138-api/v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(a.starts_with("HTTP/1.1 200"), "{a}");
}

/// A port taken at the start serves soon after it is freed (Tap #74).
#[test]
fn a_taken_port_serves_when_freed() {
    let f: &'static Fixture = Box::leak(Box::new(Fixture::new()));
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let p = held.local_addr().unwrap().port();
    let b = crate::listen(p, true, Duration::from_millis(50), f);
    assert!(!b.serving() && b.port_taken());
    drop(held);
    let t = std::time::Instant::now();
    while !b.serving() && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(b.served(), Some((p, true)));
    let a = raw(&format!("127.0.0.1:{p}"), b"GET /st2138-api/v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(a.starts_with("HTTP/1.1 200") && a.contains("\"slots\":[1,4]"), "{a}");
}

/// WBS_ST2138_DUMP=<dir>: writes each fixture model there, for SMPTE's own validator (st2138 validate <file>).
#[test]
fn dump_models() {
    let Ok(dir) = std::env::var("WBS_ST2138_DUMP") else { return };
    for d in Fixture::new().devices() {
        std::fs::write(format!("{dir}/device.{}.json", d.module.name), serde_json::to_string_pretty(&d.json("FULL")).unwrap()).unwrap();
    }
}
