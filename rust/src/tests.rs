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
use wbs_plugin::params::{Entry, Parameter};

/// A source with two modules (faders, timer) and fixed values. Why: the server runs with no Tap.
struct Fixture {
    values: Mutex<BTreeMap<String, (Value, u64)>>,
    rev: Mutex<u64>,
    control: AtomicBool,
    posts: Mutex<Vec<(String, String)>>,
}

/// Gives the fixture's parameters: one of each kind. Why: each Catena type and constraint gets a test.
fn params() -> Vec<Parameter> {
    vec![
        Parameter::number("faders", "faders/3/level", "FADERS 3 · LEVEL", -90.0, 10.0, "dB", 0.5).write("/api/faders", "{\"level\": $v}"),
        Parameter::boolean("faders", "faders/3/on", "FADERS 3 · ON").write("/api/faders", "{\"on\": $v}").on_air(),
        Parameter::number("faders", "faders/bank", "BANK", 1.0, 4.0, "", 1.0),
        Parameter::options("faders", "faders/mode", "MODE", &["VCA", "DCA"]).write("/api/faders", "{\"mode\": $v}"),
        Parameter::text("faders", "faders/name", "NAME").write("/api/faders", "{\"name\": $v}"),
        Parameter::action("faders", "faders/reset", "RESET").write("/api/faders", "{\"reset\": true}"),
        Parameter::boolean("timer", "timer/a/run", "TIMER A · RUN").write("/api/timer", "{\"run\": $v}"),
    ]
}

impl Fixture {
    /// Gives the fixture with its first values. CONTROL is off.
    fn new() -> Fixture {
        let first_values = [("faders/3/level", json!(-6.5)), ("faders/3/on", json!(true)), ("faders/bank", json!(2)), ("faders/mode", json!("VCA")), ("faders/name", json!("HOST")), ("timer/a/run", json!(false))];
        Fixture {
            values: Mutex::new(first_values.into_iter().map(|(path, value)| (path.to_string(), (value, 1))).collect()),
            rev: Mutex::new(1),
            control: AtomicBool::new(false),
            posts: Mutex::new(Vec::new()),
        }
    }
    /// Gives the registry entries of a module, with their values now.
    fn entries(&self, module: &str) -> Vec<Entry> {
        let values = self.values.lock().unwrap();
        params().into_iter().filter(|parameter| parameter.module == module).map(|parameter| {
            let (value, rev) = values.get(&parameter.path).cloned().unwrap_or((Value::Null, 0));
            Entry { param: parameter, value, rev }
        }).collect()
    }
}

/// The endpoints of a fixture module: (path, GET, POST).
type Endpoints<'path> = Vec<(&'path str, bool, bool)>;

impl Source for Fixture {
    fn devices(&self) -> Vec<Device> {
        let device = |name: &str, slot: u16, endpoints: Endpoints| {
            let endpoints = endpoints.into_iter().map(|(path, get, post)| (path.to_string(), get, post)).collect();
            Device::new(slot, Module { name: name.into(), host: "test".into(), version: "1.0.0".into(), endpoints, params: self.entries(name) })
        };
        vec![
            device("faders", 1, vec![("/api/faders", true, true), ("/api/faders/ch/", false, true)]),
            device("timer", 4, vec![("/api/timer", true, true)]),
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
        let mut revision = self.rev.lock().unwrap();
        *revision += 1;
        self.values.lock().unwrap().insert(path.to_string(), (value.clone(), *revision));
        Ok(json!({"ok": true}))
    }
    fn value(&self, path: &str) -> Value {
        self.values.lock().unwrap().get(path).map(|stored| stored.0.clone()).unwrap_or(Value::Null)
    }
    fn since(&self, revision: u64) -> (u64, Vec<Entry>) {
        let now = *self.rev.lock().unwrap();
        let mut all = self.entries("faders");
        all.extend(self.entries("timer"));
        (now, all.into_iter().filter(|entry| entry.rev > revision).collect())
    }
    fn control(&self) -> bool {
        self.control.load(Ordering::Relaxed)
    }
}

/// Serves a fixture on a free port of 127.0.0.1. Gives the fixture and its address. Why: each test has its own server.
fn serve() -> (&'static Fixture, String) {
    let fixture: &'static Fixture = Box::leak(Box::new(Fixture::new()));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || server::serve(listener, fixture));
    (fixture, address)
}

#[test]
fn the_tester_passes_the_provider() {
    let (_, address) = serve();
    let mut report = Report::default();
    consumer::run_test(&consumer::base_of(&address), &mut report);
    assert!(report.fail.is_empty(), "{:#?}", report.fail);
    assert_eq!(report.slots, 2);
    assert!(report.pass > 60, "{} checks", report.pass);
}

#[test]
fn reads_and_writes() {
    let (fixture, address) = serve();
    let base = consumer::base_of(&address);
    let call = |method: &str, path: &str, body: Option<Value>| consumer::call(method, &format!("{base}{path}"), body.as_ref()).unwrap();
    assert_eq!(call("GET", "/devices", None), (200, json!({"slots": [1, 4]})));
    assert_eq!(call("GET", "/1/value/faders_3_level", None), (200, json!({"float32_value": -6.5})));
    assert_eq!(call("GET", "/1/value/product/vendor", None), (200, json!({"string_value": "Ward-Beck Systems"})));
    let got = call("GET", "/1/value/get_faders", None).1;
    assert_eq!(serde_json::from_str::<Value>(got["string_value"].as_str().unwrap()).unwrap(), json!({"ok": true, "path": "/api/faders"}));
    // CONTROL off: read only.
    assert_eq!(call("PUT", "/1/value/faders_3_level", Some(json!({"float32_value": -3.0}))).0, 403);
    fixture.control.store(true, Ordering::Relaxed);
    assert_eq!(call("PUT", "/1/value/faders_3_level", Some(json!({"float32_value": -3.0}))).0, 204);
    assert_eq!(fixture.value("faders/3/level"), json!(-3.0));
    assert_eq!(call("PUT", "/1/value/faders_3_level", Some(json!({"float32_value": 30.0}))).0, 400, "outside its range");
    assert_eq!(call("PUT", "/1/value/faders_bank", Some(json!({"int32_value": 3}))).0, 403, "read only");
    assert_eq!(call("PUT", "/1/value/faders_mode", Some(json!({"string_value": "XYZ"}))).0, 400);
    // Multi-set: all or none.
    let bad = json!({"values": [{"fqoid": "faders_3_on", "value": {"int32_value": 0}}, {"fqoid": "faders_mode", "value": {"string_value": "XYZ"}}]});
    assert_eq!(call("PUT", "/1/values", Some(bad)).0, 400);
    assert_eq!(fixture.value("faders/3/on"), json!(true), "nothing set when one is wrong");
    let good = json!({"values": [{"fqoid": "faders_3_on", "value": {"int32_value": 0}}, {"fqoid": "faders_mode", "value": {"string_value": "DCA"}}]});
    assert_eq!(call("PUT", "/1/values", Some(good)).0, 204);
    assert_eq!((fixture.value("faders/3/on"), fixture.value("faders/mode")), (json!(false), json!("DCA")));
    // Commands.
    let (status, reply) = call("POST", "/1/command/post_faders?respond=true", Some(json!({"string_value": "{\"bank\": 2}"})));
    assert_eq!((status, &reply["response"]["string_value"]), (200, &json!("{\"posted\":\"/api/faders\"}")));
    assert_eq!(fixture.posts.lock().unwrap().last().unwrap(), &("/api/faders".to_string(), "{\"bank\": 2}".to_string()));
    assert_eq!(call("POST", "/1/command/faders_reset?respond=true", None), (200, json!({"response": {"empty_value": {}}})));
    assert_eq!(call("GET", "/9", None).0, 404);
}

/// A web page that is not known reads nothing (no CORS (Cross-Origin Resource Sharing) headers) and writes nothing, also with CONTROL on; a program and a
/// Ward-Beck page do.
#[test]
fn a_foreign_page_reads_and_writes_nothing() {
    let (fixture, address) = serve();
    fixture.control.store(true, Ordering::Relaxed);
    let ask = |method: &str, path: &str, origin: Option<&str>, body: &str| -> String {
        let mut stream = TcpStream::connect(&address).unwrap();
        let origin_header = origin.map(|origin| format!("Origin: {origin}\r\n")).unwrap_or_default();
        write!(stream, "{method} /st2138-api/v1{path} HTTP/1.1\r\nHost: {address}\r\n{origin_header}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut stream, &mut text);
        text
    };
    let (evil, xtm, off) = (Some("https://evil.example"), Some("https://xtm.wbsps.ca"), r#"{"int32_value": 0}"#);
    for (method, path) in [("OPTIONS", "/1/value/faders_3_on"), ("GET", "/devices"), ("GET", "/1/stream")] {
        assert!(!ask(method, path, evil, "").contains("Access-Control"), "{method} {path}");
        assert!(ask(method, path, xtm, "").contains("Access-Control-Allow-Origin: https://xtm.wbsps.ca\r\n"), "{method} {path}");
    }
    assert!(ask("PUT", "/1/value/faders_3_on", evil, off).starts_with("HTTP/1.1 403"));
    assert!(ask("POST", "/1/command/faders_reset", evil, "").starts_with("HTTP/1.1 403"));
    assert_eq!(fixture.value("faders/3/on"), json!(true));
    for origin in [None, xtm] {
        assert!(ask("PUT", "/1/value/faders_3_on", origin, off).starts_with("HTTP/1.1 204"), "{origin:?}");
    }
    assert_eq!(fixture.value("faders/3/on"), json!(false));
}

#[test]
fn values_are_pushed() {
    let (fixture, address) = serve();
    let mut stream = TcpStream::connect(&address).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(stream, "GET /st2138-api/v1/connect HTTP/1.1\r\nHost: {address}\r\n\r\n").unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    while line != "\r\n" {
        line.clear();
        reader.read_line(&mut line).unwrap();
    }
    std::thread::sleep(Duration::from_millis(400));
    fixture.set("timer/a/run", &json!(true)).unwrap();
    loop {
        line.clear();
        reader.read_line(&mut line).unwrap();
        if let Some(data) = line.strip_prefix("data: ") {
            let event: Value = serde_json::from_str(data.trim()).unwrap();
            assert_eq!(event, json!({"slot": 4, "value": {"oid": "timer_a_run", "value": {"int32_value": 1}}}));
            break;
        }
    }
}

#[test]
fn device_stream_is_components() {
    let (_, address) = serve();
    let mut stream = TcpStream::connect(&address).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(stream, "GET /st2138-api/v1/1/stream HTTP/1.1\r\nHost: {address}\r\n\r\n").unwrap();
    let mut text = String::new();
    let _ = std::io::Read::read_to_string(&mut stream, &mut text);
    let events: Vec<Value> = text.lines().filter_map(|line| line.strip_prefix("data: ")).map(|data| serde_json::from_str(data).unwrap()).collect();
    assert!(events[0]["device"]["slot"] == 1 && events[0]["device"].get("params").is_none());
    assert!(events.iter().any(|event| event["param"]["oid"] == "product"));
    assert!(events.iter().any(|event| event["command"]["oid"] == "post_faders"));
}

/// Sends raw bytes to a server and gives the whole answer. Why: the tests of bad requests.
fn raw(address: &str, request: &[u8]) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let _ = stream.write_all(request);
    let mut out = Vec::new();
    let _ = std::io::Read::read_to_end(&mut stream, &mut out);
    String::from_utf8_lossy(&out).into_owned()
}

/// DNS (Domain Name System) rebinding: a hostile Host reads nothing, with or without an Origin; this machine's address reads (Tap #72).
#[test]
fn a_rebound_host_reads_nothing() {
    let (_, address) = serve();
    let port = address.rsplit(':').next().unwrap();
    for host in ["rebound.example".to_string(), format!("rebound.example:{port}")] {
        let answer = raw(&address, format!("GET /st2138-api/v1/1 HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes());
        assert!(answer.starts_with("HTTP/1.1 403") && !answer.contains("\"slot\""), "{host}: {answer}");
    }
    let answer = raw(&address, format!("GET /st2138-api/v1/1 HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes());
    assert!(answer.starts_with("HTTP/1.1 200") && answer.contains("\"slot\":1"), "{answer}");
    let answer = raw(&address, b"GET /st2138-api/v1/1 HTTP/1.0\r\n\r\n");
    assert!(answer.starts_with("HTTP/1.1 200"), "no Host (a script): {answer}");
}

/// `connect` is the name of the push stream, not a slot: a value asked of it is a 404, and the request is answered.
#[test]
fn the_push_stream_is_no_slot() {
    let (_, address) = serve();
    for path in ["connect/value/product", "connect/languages", "connect/param/product"] {
        let answer = raw(&address, format!("GET /st2138-api/v1/{path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes());
        assert!(answer.starts_with("HTTP/1.1 404"), "{path}: {answer}");
    }
}

/// A split UTF-8 escape is a 404, not a panic; a 1 MiB header line gets 431 or a close (Tap #76).
#[test]
fn bad_requests_do_not_hurt() {
    let (_, address) = serve();
    let answer = raw(&address, "GET /%aé HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n".as_bytes());
    assert!(answer.starts_with("HTTP/1.1 404"), "{answer}");
    let answer = raw(&address, "GET /st2138-api/v1/1/value/%aé HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n".as_bytes());
    assert!(answer.starts_with("HTTP/1.1 404"), "{answer}");
    let mut big = b"GET /st2138-api/v1/devices HTTP/1.1\r\nX-Big: ".to_vec();
    big.extend(std::iter::repeat_n(b'a', 1 << 20));
    let answer = raw(&address, &big);
    assert!(answer.is_empty() || answer.starts_with("HTTP/1.1 431"), "{answer}");
    let answer = raw(&address, b"GET /st2138-api/v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
}

/// A port taken at the start serves soon after it is freed (Tap #74).
#[test]
fn a_taken_port_serves_when_freed() {
    let fixture: &'static Fixture = Box::leak(Box::new(Fixture::new()));
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let binding = crate::listen(port, true, Duration::from_millis(50), fixture);
    assert!(!binding.serving() && binding.port_taken());
    drop(held);
    let started = std::time::Instant::now();
    while !binding.serving() && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(binding.served(), Some((port, true)));
    let answer = raw(&format!("127.0.0.1:{port}"), b"GET /st2138-api/v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(answer.starts_with("HTTP/1.1 200") && answer.contains("\"slots\":[1,4]"), "{answer}");
}

/// WBS_ST2138_DUMP=<folder>: writes each fixture model there, for SMPTE's (Society of Motion Picture and Television
/// Engineers) own validator (`st2138 validate <file>`).
#[test]
fn dump_models() {
    let Ok(folder) = std::env::var("WBS_ST2138_DUMP") else { return };
    for device in Fixture::new().devices() {
        std::fs::write(format!("{folder}/device.{}.json", device.module.name), serde_json::to_string_pretty(&device.json("FULL")).unwrap()).unwrap();
    }
}

/// With WBS_CONTROL_PEERS set, a PUT of a value or of several, and a command, from an address that is not listed get 403
/// and reach no module; a GET still answers.
#[test]
fn an_unlisted_address_reads_and_does_not_write() {
    let fixture = Fixture::new();
    fixture.control.store(true, Ordering::SeqCst);
    let devices = fixture.devices();
    wbs_common::guard::set_control_peers(Some("192.0.2.10"));
    let ask = |method: &str, path: &str, body: &str, peer: &str| {
        let request = server::Request { method: method.into(), path: format!("{}{path}", server::BASE), query: String::new(), headers: BTreeMap::new(), body: body.as_bytes().to_vec(), peer: Some(peer.parse().unwrap()) };
        server::answer(&fixture, &devices, &request)
    };
    let writes = [
        ("PUT", "/1/value/faders_3_level", r#"{"float32_value": -3.0}"#),
        ("PUT", "/1/values", r#"{"values": []}"#),
        ("POST", "/1/command/faders_reset", ""),
    ];
    for (method, path, body) in writes {
        let refused = ask(method, path, body, "192.0.2.99");
        assert_eq!(refused.status, 403, "{method} {path}");
        assert!(refused.body.unwrap()["message"].as_str().unwrap().contains("WBS_CONTROL_PEERS"));
        for allowed in ["192.0.2.10", "127.0.0.1"] {
            let message = ask(method, path, body, allowed).body.map(|body| body.to_string()).unwrap_or_default();
            assert!(!message.contains("WBS_CONTROL_PEERS"), "{allowed} {method} {path}: {message}");
        }
    }
    assert_eq!(ask("GET", "/1/value/faders_bank", "", "192.0.2.99").status, 200);
    wbs_common::guard::set_control_peers(None);
}

/// A caller chooses a host and an object, never another path of that host.
#[test]
fn an_address_and_an_identifier_choose_no_other_path() {
    let good = "http://10.0.0.5:9090/st2138-api/v1";
    for address in ["10.0.0.5:9090", "http://10.0.0.5:9090/", "http://10.0.0.5:9090/st2138-api/v1", "10.0.0.5:9090/api/other?", "10.0.0.5:9090?x=", "10.0.0.5:9090#x"] {
        assert_eq!(consumer::base_of(address), good, "{address}");
    }
    // A listener that counts its callers: a refused identifier makes no call.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap().to_string();
    for oid in ["../../../../api/other", "level?x=1", "level#", "a/%2e%2e/b", "a\\b", "", "a//b"] {
        for answer in [consumer::command(&address, 0, oid, None), consumer::set(&address, 0, oid, &json!(1)), consumer::value(&address, 0, oid)] {
            assert!(answer.unwrap()["error"].as_str().unwrap().contains("not the identifier"), "{oid}");
        }
    }
    assert!(listener.accept().is_err(), "a call was made");
}
