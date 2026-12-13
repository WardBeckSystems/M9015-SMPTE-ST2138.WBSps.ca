// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The ST 2138 tester: it walks a whole provider and checks it against ST 2138-A.
//!
//! It checks /health, /devices and the model of each slot: the slot, the access scopes and the default scope, the
//! mandatory product struct, each oid a simple oid, each value of its param's type and in its constraint, the
//! constraint references, and the response flag of the commands. Then it checks each param as /param and /param-info
//! answer it, each value as /value answers it, /languages, and /connect as an event stream.
//!
//! Why a separate file: the tester is one job, apart from the viewer (consumer.rs). Used by lib.rs (through the
//! re-exports in consumer.rs: start_test, test_status) and tests.rs (run_test, Report).

use crate::consumer::{base_of, call};
use crate::model;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

/// The last test and its results. Why: the face polls them while a test runs.
#[derive(Default, Clone)]
struct Test {
    addr: String,
    running: bool,
    started: f64,
    pass: usize,
    fail: Vec<String>,
    notes: Vec<String>,
    slots: usize,
    params: usize,
    full: bool,
    by_slot: Vec<(u16, usize, usize)>,
    finished: f64,
}

/// Gives the test state, locked. Why: the test thread and the API share it.
fn test() -> MutexGuard<'static, Test> {
    static T: OnceLock<Mutex<Test>> = OnceLock::new();
    T.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Gives the last test as JSON, or null when no test ran. Why: the `test` part of GET /api/st2138.
pub fn test_status() -> Value {
    let t = test().clone();
    if t.addr.is_empty() {
        return Value::Null;
    }
    json!({"addr": t.addr, "running": t.running, "started": t.started, "pass": t.pass, "fail": t.fail.len(),
           "failures": t.fail.iter().take(200).collect::<Vec<_>>(), "notes": t.notes.iter().take(60).collect::<Vec<_>>(), "slots": t.slots,
           "params": t.params, "full": t.full, "finished": t.finished,
           "by_slot": t.by_slot.iter().map(|(s, p, f)| json!({"slot": s, "pass": p, "fail": f})).collect::<Vec<_>>()})
}

/// Tests a provider on a thread of its own. `full`: each param of each slot, not the first 12 of each.
/// Refuses a second test while one runs.
///
/// Why: POST /api/st2138 {"test"} (RUN and FULL on the face and the test tool).
pub fn start_test(addr: &str, full: bool) -> Result<(), String> {
    {
        let mut t = test();
        if t.running {
            return Err(format!("testing {} already", t.addr));
        }
        *t = Test { addr: addr.to_string(), running: true, started: wbs_common::now_f64(), full, ..Default::default() };
    }
    let a = addr.to_string();
    std::thread::Builder::new()
        .name("st2138-test".into())
        .spawn(move || {
            let mut r = Report { full, ..Default::default() };
            run_test(&base_of(&a), &mut r);
            let mut t = test();
            t.pass = r.pass;
            t.fail = r.fail;
            t.notes = r.notes;
            t.slots = r.slots;
            t.params = r.params;
            t.by_slot = r.by_slot;
            t.finished = wbs_common::now_f64();
            t.running = false;
            drop(t);
            crate::event(format!("tested {a}: {} pass, {} fail", r.pass, test().fail.len()));
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The result of a test: the checks that passed, the failures, the notes and the counts.
///
/// Why: run_test fills it, and the tests check it.
#[derive(Default)]
pub struct Report {
    pub pass: usize,
    pub fail: Vec<String>,
    pub notes: Vec<String>,
    pub slots: usize,
    pub params: usize,
    /// Each param of each slot (else the first 12 of each).
    pub full: bool,
    /// (slot, pass, fail).
    pub by_slot: Vec<(u16, usize, usize)>,
}

impl Report {
    /// Counts a pass, or records the failure text. Why: each check of the tester uses it.
    fn check(&mut self, ok: bool, what: impl FnOnce() -> String) {
        if ok {
            self.pass += 1;
        } else {
            self.fail.push(what());
        }
    }
}

/// The ST 2138-A param types by name. Why: the tester checks that each type is one of them.
const TYPES: [&str; 14] = ["UNDEFINED", "EMPTY", "INT32", "FLOAT32", "STRING", "STRUCT", "STRUCT_VARIANT", "INT32_ARRAY", "FLOAT32_ARRAY", "STRING_ARRAY", "BINARY", "STRUCT_ARRAY", "STRUCT_VARIANT_ARRAY", "DATA"];

/// Gives the name of a param type, given as a name or as its number. Why: a model can give the type in either form.
fn type_name(t: &Value) -> Option<String> {
    const NUM: [(i64, &str); 14] = [(0, "UNDEFINED"), (1, "EMPTY"), (4, "INT32"), (6, "FLOAT32"), (7, "STRING"), (10, "STRUCT"), (11, "STRUCT_VARIANT"), (14, "INT32_ARRAY"), (16, "FLOAT32_ARRAY"), (17, "STRING_ARRAY"), (18, "BINARY"), (32, "STRUCT_ARRAY"), (33, "STRUCT_VARIANT_ARRAY"), (50, "DATA")];
    match t {
        Value::String(s) if TYPES.contains(&s.as_str()) => Some(s.clone()),
        Value::Number(n) => NUM.iter().find(|x| Some(x.0) == n.as_i64()).map(|x| x.1.to_string()),
        _ => None,
    }
}

/// Checks that a value is in its param's constraint (it finds a shared constraint by its reference).
///
/// Why: ST 2138-A requires each value to obey its constraint.
fn in_constraint(c: &Value, shared: &Value, v: &Value) -> Result<(), String> {
    let c = match c.get("ref_oid").and_then(|r| r.as_str()) {
        Some(r) => shared.get(r).ok_or_else(|| format!("constraint {r} is not in the device's constraints"))?,
        None => c,
    };
    let n = v.get("int32_value").and_then(|x| x.as_f64()).or_else(|| v.get("float32_value").and_then(|x| x.as_f64()));
    let s = v.get("string_value").and_then(|x| x.as_str());
    let t = c["type"].as_str().unwrap_or("");
    match (t, n, s) {
        ("INT_RANGE", Some(n), _) => {
            let r = &c["int32_range"];
            (r["min_value"].as_f64().is_some_and(|m| n >= m) && r["max_value"].as_f64().is_some_and(|m| n <= m)).then_some(()).ok_or(format!("{n} outside INT_RANGE"))
        }
        ("FLOAT_RANGE", Some(n), _) => {
            let r = &c["float_range"];
            (r["min_value"].as_f64().is_some_and(|m| n >= m) && r["max_value"].as_f64().is_some_and(|m| n <= m)).then_some(()).ok_or(format!("{n} outside FLOAT_RANGE"))
        }
        ("INT_CHOICE", Some(n), _) => c["int32_choice"]["choices"].as_array().is_some_and(|a| a.iter().any(|x| x["value"].as_f64() == Some(n))).then_some(()).ok_or(format!("{n} not an INT_CHOICE")),
        ("STRING_CHOICE", _, Some(s)) => {
            let strict = c["string_choice"]["strict"].as_bool().unwrap_or(false);
            (!strict || c["string_choice"]["choices"].as_array().is_some_and(|a| a.iter().any(|x| x == s))).then_some(()).ok_or(format!("{s:?} not a STRING_CHOICE"))
        }
        _ => Ok(()),
    }
}

/// Checks one device model with no requests: the rules of ST 2138-A's schema and its semantic checks.
///
/// Why: the test of each slot starts with it, and the tests check the fixture models with it.
pub fn check_model(m: &Value, slot: u16, r: &mut Report) {
    let at = |w: &str| format!("slot {slot}: {w}");
    r.check(m["slot"].as_u64() == Some(slot as u64), || at("model's slot is not its slot"));
    let scopes: BTreeSet<String> = m["access_scopes"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    r.check(!scopes.is_empty(), || at("no access_scopes"));
    let def = m["default_scope"].as_str().unwrap_or("");
    r.check(scopes.contains(def), || at(&format!("default_scope {def:?} not in access_scopes")));
    // The mandatory product struct.
    let p = &m["params"]["product"];
    r.check(p["type"] == "STRUCT", || at("product is not a STRUCT"));
    r.check(p["read_only"] == true, || at("product is not read_only"));
    for k in ["name", "vendor", "version", "serial_number", "st2138_sdk", "st2138_sdk_version"] {
        r.check(p["params"][k]["type"] == "STRING", || at(&format!("product/{k} is not a STRING")));
        let scope = p["params"][k]["access_scope"].as_str().or(p["access_scope"].as_str()).unwrap_or(def);
        r.check(scope == "st2138:mon", || at(&format!("product/{k} scope {scope} (st2138:mon wanted)")));
        r.check(p["value"]["struct_value"]["fields"][k]["string_value"].is_string(), || at(&format!("product/{k} has no value")));
    }
    let shared = &m["constraints"];
    let walk = |map: &Map<String, Value>, what: &str, r: &mut Report| {
        for (oid, d) in map {
            let w = |x: &str| at(&format!("{what} {oid}: {x}"));
            r.check(model::is_simple_oid(oid), || w("not a simple oid"));
            let t = type_name(&d["type"]);
            r.check(t.is_some(), || w("no type, or not a ST 2138 type"));
            if let Some(s) = d["access_scope"].as_str() {
                r.check(scopes.contains(s), || w(&format!("scope {s} not declared")));
            }
            if what == "command" {
                r.check(d["response"].is_boolean(), || w("no response flag"));
            }
            if let Some(v) = d.get("value") {
                let vt = model::value_type(v);
                r.check(vt.is_some() && vt.map(String::from) == t, || w(&format!("value {v} is not a {}", t.clone().unwrap_or_default())));
                if let Some(c) = d.get("constraint") {
                    if let Err(e) = in_constraint(c, shared, v) {
                        r.fail.push(w(&e));
                    } else {
                        r.pass += 1;
                    }
                }
            } else if let Some(c) = d.get("constraint").and_then(|c| c.get("ref_oid")).and_then(|x| x.as_str()) {
                r.check(shared.get(c).is_some(), || w(&format!("constraint {c} not shared")));
            }
            if t.as_deref() == Some("STRING") && d.get("precision").is_some() {
                r.fail.push(w("precision on a STRING"));
            }
        }
    };
    if let Some(ps) = m["params"].as_object() {
        r.params += ps.len();
        walk(ps, "param", r);
    }
    if let Some(cs) = m["commands"].as_object() {
        walk(cs, "command", r);
    }
}

/// Tells if /connect answers as an event stream. Why: ST 2138-A push updates need it.
fn sse_ok(base: &str) -> Result<(), String> {
    let hp = base.strip_prefix("http://").and_then(|x| x.split('/').next()).ok_or("not http")?;
    let a = hp.to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("no address")?;
    let mut s = TcpStream::connect_timeout(&a, Duration::from_secs(3)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok();
    write!(s, "GET {}/connect HTTP/1.1\r\nHost: {hp}\r\nAccept: text/event-stream\r\n\r\n", crate::server::BASE).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 1024];
    let n = s.read(&mut buf).map_err(|e| e.to_string())?;
    let head = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
    (head.starts_with("http/1.1 200") && head.contains("text/event-stream")).then_some(()).ok_or_else(|| head.lines().next().unwrap_or("").to_string())
}

/// Runs the whole test of one provider: /health, /devices, each slot, an empty slot, /connect.
///
/// Why: start_test runs it on a thread, and the tests run it against a fixture.
pub fn run_test(base: &str, r: &mut Report) {
    match call("GET", &format!("{base}/health"), None) {
        Ok((s, _)) => r.check(s == 200, || format!("/health: HTTP {s}")),
        Err(e) => {
            r.fail.push(format!("/health: {e}"));
            return;
        }
    }
    let slots: Vec<u16> = match call("GET", &format!("{base}/devices"), None) {
        Ok((200, d)) => {
            let s: Vec<u16> = d["slots"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n as u16)).collect()).unwrap_or_default();
            r.check(d.as_object().is_some_and(|o| o.len() == 1) && !s.is_empty(), || "/devices: not {\"slots\": [..]}".into());
            r.check(s.iter().collect::<BTreeSet<_>>().len() == s.len(), || "/devices: a slot twice".into());
            s
        }
        other => {
            r.fail.push(format!("/devices: {other:?}"));
            return;
        }
    };
    r.slots = slots.len();
    for &slot in &slots {
        let (p0, f0) = (r.pass, r.fail.len());
        test_slot(base, slot, r);
        r.by_slot.push((slot, r.pass - p0, r.fail.len() - f0));
    }
    let unknown = slots.iter().max().map(|m| m.saturating_add(1)).unwrap_or(1);
    if let Ok((s, _)) = call("GET", &format!("{base}/{unknown}"), None) {
        r.check(s == 404, || format!("an empty slot answered {s}, not 404"));
    }
    match sse_ok(base) {
        Ok(()) => r.pass += 1,
        Err(e) => r.fail.push(format!("/connect: {e}")),
    }
}

/// Tests one slot: its model, its params (12, or all when full), /languages and a refused write.
///
/// Why: run_test calls it for each slot.
fn test_slot(base: &str, slot: u16, r: &mut Report) {
    {
        let m = match call("GET", &format!("{base}/{slot}"), None) {
            Ok((200, m)) => m,
            other => {
                r.fail.push(format!("slot {slot}: {other:?}"));
                return;
            }
        };
        check_model(&m, slot, r);
        // Check each param as /param, /param-info and /value answer it. Check only a few for each slot, so that the
        // provider does not get too many requests.
        let params = m["params"].as_object().cloned().unwrap_or_default();
        let n = if r.full { usize::MAX } else { 12 };
        for (oid, d) in params.iter().take(n) {
            match call("GET", &format!("{base}/{slot}/param/{oid}"), None) {
                Ok((200, p)) => r.check(p["oid"] == *oid && p["param"]["type"] == d["type"], || format!("slot {slot}: /param/{oid} differs from the model")),
                other => r.fail.push(format!("slot {slot}: /param/{oid}: {other:?}")),
            }
            match call("GET", &format!("{base}/{slot}/param-info/{oid}"), None) {
                Ok((200, p)) => r.check(p["info"]["oid"] == *oid && p["info"]["type"] == d["type"], || format!("slot {slot}: /param-info/{oid} differs")),
                other => r.fail.push(format!("slot {slot}: /param-info/{oid}: {other:?}")),
            }
            if !oid.starts_with("get_") {
                match call("GET", &format!("{base}/{slot}/value/{oid}"), None) {
                    Ok((200, v)) => r.check(model::value_type(&v).map(String::from) == type_name(&d["type"]), || format!("slot {slot}: /value/{oid} {v} is not its type")),
                    Ok((503, _)) => r.notes.push(format!("slot {slot}: {oid} not read yet")),
                    other => r.fail.push(format!("slot {slot}: /value/{oid}: {other:?}")),
                }
            }
        }
        match call("GET", &format!("{base}/{slot}/languages"), None) {
            Ok((200, l)) => r.check(l.is_array(), || format!("slot {slot}: /languages is not a list")),
            other => r.fail.push(format!("slot {slot}: /languages: {other:?}")),
        }
        // A read-only param refuses a write (403), whatever the CONTROL setting is.
        if let Ok((s, _)) = call("PUT", &format!("{base}/{slot}/value/product"), Some(&json!({"string_value": "x"}))) {
            r.check(s == 403 || s == 401, || format!("slot {slot}: PUT product answered {s}, not 403"));
        }
    }
}
