// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The ST 2138 tester: it walks a whole provider and checks it against ST 2138-A.
//!
//! It checks /health, /devices and the model of each slot: the slot, the access scopes and the default scope, the
//! mandatory product structure, each oid a simple oid, each value of its parameter's type and in its constraint, the
//! constraint references, and the response flag of the commands. Then it checks each parameter as `/param` and
//! `/param-info` answer it, each value as /value answers it, /languages, and /connect as an event stream.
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
    address: String,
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

/// Gives the test state, locked. Why: the test thread and the API (Application Programming Interface) share it.
fn test() -> MutexGuard<'static, Test> {
    static TEST: OnceLock<Mutex<Test>> = OnceLock::new();
    TEST.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Gives the last test as JSON (JavaScript Object Notation), or null when no test ran. Why: the `test` part of GET /api/st2138.
pub fn test_status() -> Value {
    let last = test().clone();
    if last.address.is_empty() {
        return Value::Null;
    }
    json!({"addr": last.address, "running": last.running, "started": last.started, "pass": last.pass, "fail": last.fail.len(),
           "failures": last.fail.iter().take(200).collect::<Vec<_>>(), "notes": last.notes.iter().take(60).collect::<Vec<_>>(), "slots": last.slots,
           "params": last.params, "full": last.full, "finished": last.finished,
           "by_slot": last.by_slot.iter().map(|(slot, passed, failed)| json!({"slot": slot, "pass": passed, "fail": failed})).collect::<Vec<_>>()})
}

/// Tests a provider on a thread of its own. `full`: each parameter of each slot, not the first 12 of each.
/// Refuses a second test while one runs.
///
/// Why: POST /api/st2138 {"test"} (RUN and FULL on the face and the test tool).
pub fn start_test(address: &str, full: bool) -> Result<(), String> {
    {
        let mut state = test();
        if state.running {
            return Err(format!("testing {} already", state.address));
        }
        *state = Test { address: address.to_string(), running: true, started: wbs_common::now_seconds(), full, ..Default::default() };
    }
    let address = address.to_string();
    std::thread::Builder::new()
        .name("st2138-test".into())
        .spawn(move || {
            let mut report = Report { full, ..Default::default() };
            run_test(&base_of(&address), &mut report);
            let mut state = test();
            state.pass = report.pass;
            state.fail = report.fail;
            state.notes = report.notes;
            state.slots = report.slots;
            state.params = report.params;
            state.by_slot = report.by_slot;
            state.finished = wbs_common::now_seconds();
            state.running = false;
            drop(state);
            crate::event(format!("tested {address}: {} pass, {} fail", report.pass, test().fail.len()));
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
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
    /// Each parameter of each slot (else the first 12 of each).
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
            self.failed(what());
        }
    }

    /// Records a failure, cut to LONGEST_LINE; no more than MOST_LINES are kept.
    ///
    /// Why: the report repeats what the other side answered, and the page keeps the report.
    fn failed(&mut self, text: String) {
        if self.fail.len() < MOST_LINES {
            self.fail.push(cut(&text));
        }
    }

    /// Records a note, as `failed` does. Why: see there.
    fn noted(&mut self, text: String) {
        if self.notes.len() < MOST_LINES {
            self.notes.push(cut(&text));
        }
    }
}

/// The most slots that a test reads. Why: a provider can list slots without end, and each one is many requests.
const MOST_SLOTS: usize = 64;

/// The most failures, and the most notes, of one report.
const MOST_LINES: usize = 2000;

/// The most characters of one line of a report.
const LONGEST_LINE: usize = 300;

/// Gives the first LONGEST_LINE characters of `text`. Why: a reply can have ten megabytes.
fn cut(text: &str) -> String {
    text.chars().take(LONGEST_LINE).collect()
}

/// Gives a reply that was not wanted as a short text. Why: each failure shows it.
fn short(reply: &Result<(u16, Value), String>) -> String {
    match reply {
        Ok((status, body)) => cut(&format!("HTTP {status} {body}")),
        Err(error) => cut(error),
    }
}

/// The ST 2138-A parameter types by name. Why: the tester checks that each type is one of them.
const TYPES: [&str; 14] = ["UNDEFINED", "EMPTY", "INT32", "FLOAT32", "STRING", "STRUCT", "STRUCT_VARIANT", "INT32_ARRAY", "FLOAT32_ARRAY", "STRING_ARRAY", "BINARY", "STRUCT_ARRAY", "STRUCT_VARIANT_ARRAY", "DATA"];

/// Gives the name of a parameter type, given as a name or as its number. Why: a model can give the type in either form.
fn type_name(type_value: &Value) -> Option<String> {
    const NUMBERED: [(i64, &str); 14] = [(0, "UNDEFINED"), (1, "EMPTY"), (4, "INT32"), (6, "FLOAT32"), (7, "STRING"), (10, "STRUCT"), (11, "STRUCT_VARIANT"), (14, "INT32_ARRAY"), (16, "FLOAT32_ARRAY"), (17, "STRING_ARRAY"), (18, "BINARY"), (32, "STRUCT_ARRAY"), (33, "STRUCT_VARIANT_ARRAY"), (50, "DATA")];
    match type_value {
        Value::String(name) if TYPES.contains(&name.as_str()) => Some(name.clone()),
        Value::Number(number) => NUMBERED.iter().find(|pair| Some(pair.0) == number.as_i64()).map(|pair| pair.1.to_string()),
        _ => None,
    }
}

/// Checks that a value is in its parameter's constraint (it finds a shared constraint by its reference).
///
/// Why: ST 2138-A requires each value to obey its constraint.
fn in_constraint(constraint: &Value, shared: &Value, value: &Value) -> Result<(), String> {
    let constraint = match constraint.get("ref_oid").and_then(|reference| reference.as_str()) {
        Some(reference) => shared.get(reference).ok_or_else(|| format!("constraint {reference} is not in the device's constraints"))?,
        None => constraint,
    };
    let number = value.get("int32_value").and_then(|field| field.as_f64()).or_else(|| value.get("float32_value").and_then(|field| field.as_f64()));
    let text = value.get("string_value").and_then(|field| field.as_str());
    let kind = constraint["type"].as_str().unwrap_or("");
    let in_range = |range: &Value, number: f64| {
        range["min_value"].as_f64().is_some_and(|minimum| number >= minimum) && range["max_value"].as_f64().is_some_and(|maximum| number <= maximum)
    };
    match (kind, number, text) {
        ("INT_RANGE", Some(number), _) => in_range(&constraint["int32_range"], number).then_some(()).ok_or(format!("{number} outside INT_RANGE")),
        ("FLOAT_RANGE", Some(number), _) => in_range(&constraint["float_range"], number).then_some(()).ok_or(format!("{number} outside FLOAT_RANGE")),
        ("INT_CHOICE", Some(number), _) => constraint["int32_choice"]["choices"]
            .as_array()
            .is_some_and(|choices| choices.iter().any(|choice| choice["value"].as_f64() == Some(number)))
            .then_some(())
            .ok_or(format!("{number} not an INT_CHOICE")),
        ("STRING_CHOICE", _, Some(text)) => {
            let strict = constraint["string_choice"]["strict"].as_bool().unwrap_or(false);
            (!strict || constraint["string_choice"]["choices"].as_array().is_some_and(|choices| choices.iter().any(|choice| choice == text)))
                .then_some(())
                .ok_or(format!("{text:?} not a STRING_CHOICE"))
        }
        _ => Ok(()),
    }
}

/// Checks one device model with no requests: the rules of ST 2138-A's schema and its semantic checks.
///
/// Why: the test of each slot starts with it, and the tests check the fixture models with it.
pub fn check_model(model_json: &Value, slot: u16, report: &mut Report) {
    let at = |what: &str| format!("slot {slot}: {what}");
    report.check(model_json["slot"].as_u64() == Some(slot as u64), || at("model's slot is not its slot"));
    let scopes: BTreeSet<String> = model_json["access_scopes"].as_array().map(|list| list.iter().filter_map(|scope| scope.as_str().map(String::from)).collect()).unwrap_or_default();
    report.check(!scopes.is_empty(), || at("no access_scopes"));
    let default_scope = model_json["default_scope"].as_str().unwrap_or("");
    report.check(scopes.contains(default_scope), || at(&format!("default_scope {default_scope:?} not in access_scopes")));
    // The mandatory product structure.
    let product = &model_json["params"]["product"];
    report.check(product["type"] == "STRUCT", || at("product is not a STRUCT"));
    report.check(product["read_only"] == true, || at("product is not read_only"));
    for field in ["name", "vendor", "version", "serial_number", "st2138_sdk", "st2138_sdk_version"] {
        report.check(product["params"][field]["type"] == "STRING", || at(&format!("product/{field} is not a STRING")));
        let scope = product["params"][field]["access_scope"].as_str().or(product["access_scope"].as_str()).unwrap_or(default_scope);
        report.check(scope == "st2138:mon", || at(&format!("product/{field} scope {scope} (st2138:mon wanted)")));
        report.check(product["value"]["struct_value"]["fields"][field]["string_value"].is_string(), || at(&format!("product/{field} has no value")));
    }
    let shared = &model_json["constraints"];
    let walk = |map: &Map<String, Value>, what: &str, report: &mut Report| {
        for (oid, descriptor) in map {
            let problem = |text: &str| at(&format!("{what} {oid}: {text}"));
            report.check(model::is_simple_oid(oid), || problem("not a simple oid"));
            let type_found = type_name(&descriptor["type"]);
            report.check(type_found.is_some(), || problem("no type, or not a ST 2138 type"));
            if let Some(scope) = descriptor["access_scope"].as_str() {
                report.check(scopes.contains(scope), || problem(&format!("scope {scope} not declared")));
            }
            if what == "command" {
                report.check(descriptor["response"].is_boolean(), || problem("no response flag"));
            }
            if let Some(value) = descriptor.get("value") {
                let value_type = model::value_type(value);
                report.check(value_type.is_some() && value_type.map(String::from) == type_found, || problem(&format!("value {value} is not a {}", type_found.clone().unwrap_or_default())));
                if let Some(constraint) = descriptor.get("constraint") {
                    if let Err(error) = in_constraint(constraint, shared, value) {
                        report.failed(problem(&error));
                    } else {
                        report.pass += 1;
                    }
                }
            } else if let Some(reference) = descriptor.get("constraint").and_then(|constraint| constraint.get("ref_oid")).and_then(|field| field.as_str()) {
                report.check(shared.get(reference).is_some(), || problem(&format!("constraint {reference} not shared")));
            }
            if type_found.as_deref() == Some("STRING") && descriptor.get("precision").is_some() {
                report.failed(problem("precision on a STRING"));
            }
        }
    };
    if let Some(parameters) = model_json["params"].as_object() {
        report.params += parameters.len();
        walk(parameters, "param", report);
    }
    if let Some(commands) = model_json["commands"].as_object() {
        walk(commands, "command", report);
    }
}

/// Tells if /connect answers as an event stream. Why: ST 2138-A push updates need it.
fn event_stream_ok(base: &str) -> Result<(), String> {
    let host_port = base.strip_prefix("http://").and_then(|rest| rest.split('/').next()).ok_or("not http")?;
    let address = host_port.to_socket_addrs().map_err(|error| error.to_string())?.next().ok_or("no address")?;
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(3)).map_err(|error| error.to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok();
    write!(stream, "GET {}/connect HTTP/1.1\r\nHost: {host_port}\r\nAccept: text/event-stream\r\n\r\n", crate::server::BASE).map_err(|error| error.to_string())?;
    let mut buffer = [0u8; 1024];
    let length = stream.read(&mut buffer).map_err(|error| error.to_string())?;
    let head = String::from_utf8_lossy(&buffer[..length]).to_ascii_lowercase();
    (head.starts_with("http/1.1 200") && head.contains("text/event-stream")).then_some(()).ok_or_else(|| head.lines().next().unwrap_or("").to_string())
}

/// Runs the whole test of one provider: /health, /devices, each slot, an empty slot, /connect.
///
/// Why: start_test runs it on a thread, and the tests run it against a fixture.
pub fn run_test(base: &str, report: &mut Report) {
    match call("GET", &format!("{base}/health"), None) {
        Ok((status, _)) => report.check(status == 200, || format!("/health: HTTP {status}")),
        Err(error) => {
            report.failed(format!("/health: {error}"));
            return;
        }
    }
    let slots: Vec<u16> = match call("GET", &format!("{base}/devices"), None) {
        Ok((200, devices)) => {
            let slots: Vec<u16> = devices["slots"].as_array().map(|list| list.iter().filter_map(|slot| slot.as_u64().and_then(|number| u16::try_from(number).ok())).collect()).unwrap_or_default();
            report.check(devices.as_object().is_some_and(|object| object.len() == 1) && !slots.is_empty(), || "/devices: not {\"slots\": [..]}".into());
            report.check(slots.iter().collect::<BTreeSet<_>>().len() == slots.len(), || "/devices: a slot twice".into());
            slots
        }
        other => {
            report.failed(format!("/devices: {}", short(&other)));
            return;
        }
    };
    report.slots = slots.len();
    if slots.len() > MOST_SLOTS {
        report.noted(format!("{} slots: only the first {MOST_SLOTS} are tested", slots.len()));
    }
    for &slot in slots.iter().take(MOST_SLOTS) {
        let (passes_before, failures_before) = (report.pass, report.fail.len());
        test_slot(base, slot, report);
        report.by_slot.push((slot, report.pass - passes_before, report.fail.len() - failures_before));
    }
    let unknown = slots.iter().max().map(|highest| highest.saturating_add(1)).unwrap_or(1);
    if let Ok((status, _)) = call("GET", &format!("{base}/{unknown}"), None) {
        report.check(status == 404, || format!("an empty slot answered {status}, not 404"));
    }
    match event_stream_ok(base) {
        Ok(()) => report.pass += 1,
        Err(error) => report.failed(format!("/connect: {error}")),
    }
}

/// Tests one slot: its model, its parameters (12, or all when full), /languages and a refused write.
///
/// Why: run_test calls it for each slot.
fn test_slot(base: &str, slot: u16, report: &mut Report) {
    {
        let model_json = match call("GET", &format!("{base}/{slot}"), None) {
            Ok((200, model_json)) => model_json,
            other => {
                report.failed(format!("slot {slot}: {}", short(&other)));
                return;
            }
        };
        check_model(&model_json, slot, report);
        // Check each parameter as `/param`, `/param-info` and /value answer it. Check only a few for each slot, so that the
        // provider does not get too many requests.
        let params = model_json["params"].as_object().cloned().unwrap_or_default();
        let how_many = if report.full { usize::MAX } else { 12 };
        for (oid, descriptor) in params.iter().take(how_many) {
            match call("GET", &format!("{base}/{slot}/param/{oid}"), None) {
                Ok((200, reply)) => report.check(reply["oid"] == *oid && reply["param"]["type"] == descriptor["type"], || format!("slot {slot}: /param/{oid} differs from the model")),
                other => report.failed(format!("slot {slot}: /param/{oid}: {}", short(&other))),
            }
            match call("GET", &format!("{base}/{slot}/param-info/{oid}"), None) {
                Ok((200, reply)) => report.check(reply["info"]["oid"] == *oid && reply["info"]["type"] == descriptor["type"], || format!("slot {slot}: /param-info/{oid} differs")),
                other => report.failed(format!("slot {slot}: /param-info/{oid}: {}", short(&other))),
            }
            if !oid.starts_with("get_") {
                match call("GET", &format!("{base}/{slot}/value/{oid}"), None) {
                    Ok((200, value)) => report.check(model::value_type(&value).map(String::from) == type_name(&descriptor["type"]), || format!("slot {slot}: /value/{oid} {value} is not its type")),
                    Ok((503, _)) => report.noted(format!("slot {slot}: {oid} not read yet")),
                    other => report.failed(format!("slot {slot}: /value/{oid}: {}", short(&other))),
                }
            }
        }
        match call("GET", &format!("{base}/{slot}/languages"), None) {
            Ok((200, languages)) => report.check(languages.is_array(), || format!("slot {slot}: /languages is not a list")),
            other => report.failed(format!("slot {slot}: /languages: {}", short(&other))),
        }
        // A read-only parameter refuses a write (403), whatever the CONTROL setting is.
        if let Ok((status, _)) = call("PUT", &format!("{base}/{slot}/value/product"), Some(&json!({"string_value": "x"}))) {
            report.check(status == 403 || status == 401, || format!("slot {slot}: PUT product answered {status}, not 403"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A provider that answers with long texts, again and again, does not make a report without end.
    #[test]
    fn a_report_has_a_limit() {
        let mut report = Report::default();
        for _ in 0..MOST_LINES + 10 {
            report.check(false, || "é".repeat(LONGEST_LINE * 3));
            report.noted("é".repeat(LONGEST_LINE * 3));
        }
        assert_eq!((report.fail.len(), report.notes.len()), (MOST_LINES, MOST_LINES));
        assert!(report.fail.iter().chain(&report.notes).all(|line| line.chars().count() == LONGEST_LINE));
    }
}
