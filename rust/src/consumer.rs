// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The ST 2138 client: the HTTP calls, and a viewer of any provider (this Tap's, heard on Bonjour, added by hand).
//!
//! The viewer reads the provider and slot that the face asks for, once a second, while asked (until 20 s after the
//! last ask): its slots, and the slot's device model (FULL). It sets a value (PUT …/value/{oid}) and runs a command
//! (POST …/command/{oid}).
//!
//! Why a separate file: the consumer is one job, apart from the provider. The tester is in tester.rs, and this file
//! re-exports it, so that the paths consumer::run_test … stay. Used by lib.rs (the API), tester.rs (call, base_of)
//! and tests.rs.

use serde_json::{json, Value};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Gives the API's base URL (http://host:port/st2138-api/v1) of "host:port" or a URL.
///
/// Why: the user can type an address in any of these forms.
pub fn base_of(addr: &str) -> String {
    let a = addr.trim().trim_end_matches('/');
    let a = a.strip_prefix("http://").unwrap_or(a);
    let a = a.split("/st2138-api").next().unwrap_or(a);
    format!("http://{a}{}", crate::server::BASE)
}

/// Gives an HTTP agent with a 4 s timeout. Why: a provider that does not answer must not block the face.
fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(4)).build()
}

/// Sends a request and gives (status, JSON or null). An HTTP error status is a result, not an error.
///
/// Why: the viewer and the tester must see the status of each answer.
pub fn call(method: &str, url: &str, body: Option<&Value>) -> Result<(u16, Value), String> {
    let req = agent().request(method, url).set("Accept", "application/json");
    let r = match body {
        Some(b) => req.set("Content-Type", "application/json").send_string(&b.to_string()),
        None => req.call(),
    };
    let resp = match r {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(e) => return Err(e.to_string()),
    };
    let s = resp.status();
    let text = resp.into_string().map_err(|e| e.to_string())?;
    Ok((s, if text.trim().is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(json!(text)) }))
}

// ---- The viewer ----

/// The provider and slot that the face opened, and what was read. Why: the face polls it through GET /api/st2138.
#[derive(Default)]
struct View {
    addr: String,
    slot: Option<u16>,
    asked: Option<Instant>,
    slots: Vec<u16>,
    device: Value,
    error: Option<String>,
    at: f64,
    last: Option<Value>,
}

/// Gives the viewer's state, locked. Why: the reader thread and the API share it.
fn view() -> MutexGuard<'static, View> {
    static V: OnceLock<Mutex<View>> = OnceLock::new();
    V.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Opens this provider (and slot) for the face, and starts the reader thread on the first call.
///
/// Why: GET /api/st2138?open= calls it on each poll. That is the ask that keeps the reader going.
pub fn want(addr: &str, slot: Option<u16>) {
    static STARTED: OnceLock<()> = OnceLock::new();
    let mut v = view();
    if v.addr != addr || v.slot != slot {
        let was = v.addr == addr;
        v.addr = addr.to_string();
        v.slot = slot;
        v.device = Value::Null;
        if !was {
            v.slots.clear();
        }
        v.error = None;
        v.at = 0.0;
    }
    v.asked = Some(Instant::now());
    drop(v);
    STARTED.get_or_init(|| {
        std::thread::Builder::new().name("st2138-view".into()).spawn(reader).ok();
    });
}

/// Reads the open provider and slot once a second while asked (20 s after the last ask).
///
/// Why: the face shows the provider's slots and the slot's live model.
fn reader() {
    loop {
        let (addr, slot) = {
            let v = view();
            match v.asked {
                Some(t) if t.elapsed() < Duration::from_secs(20) && !v.addr.is_empty() => (v.addr.clone(), v.slot),
                _ => {
                    drop(v);
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }
        };
        let base = base_of(&addr);
        let got = call("GET", &format!("{base}/devices"), None).and_then(|(s, d)| {
            if s != 200 {
                return Err(format!("/devices: HTTP {s}"));
            }
            let slots: Vec<u16> = d["slots"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n as u16)).collect()).unwrap_or_default();
            let pick = slot.filter(|s| slots.contains(s)).or(slots.first().copied());
            let dev = match pick {
                Some(p) => match call("GET", &format!("{base}/{p}"), None)? {
                    (200, m) => m,
                    (s, _) => return Err(format!("/{p}: HTTP {s}")),
                },
                None => Value::Null,
            };
            Ok((slots, dev))
        });
        {
            let mut v = view();
            if v.addr == addr && v.slot == slot {
                match got {
                    Ok((slots, dev)) => {
                        v.slots = slots;
                        v.device = dev;
                        v.error = None;
                    }
                    Err(e) => v.error = Some(e),
                }
                v.at = wbs_common::now_f64();
            }
        }
        std::thread::sleep(Duration::from_millis(1000));
    }
}

/// Gives the open provider, as the face shows it. Why: the `receive.open` part of GET /api/st2138.
pub fn status(open: Option<&str>) -> Value {
    let v = view();
    if open.is_none_or(|a| a != v.addr) {
        return Value::Null;
    }
    json!({"addr": v.addr, "slot": v.device.get("slot").cloned().unwrap_or(json!(v.slot)), "slots": v.slots, "device": v.device,
           "error": v.error, "at": v.at, "last": v.last})
}

/// Gives (open now, params known). Why: the plugin's devices list shows them.
pub fn facts() -> (bool, usize) {
    let v = view();
    let open = v.asked.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) && !v.addr.is_empty();
    (open, v.device["params"].as_object().map(|m| m.len()).unwrap_or(0))
}

/// Gives the result of a set, a command or a get as JSON, and keeps it as the last action. Why: the face shows it.
fn done(what: String, r: Result<(u16, Value), String>) -> Result<Value, String> {
    let out = match r {
        Ok((s, b)) if s < 300 => json!({"ok": true, "status": s, "what": what, "answer": b}),
        Ok((s, b)) => json!({"ok": false, "status": s, "what": what, "error": b["message"].as_str().map(String::from).unwrap_or_else(|| format!("HTTP {s}"))}),
        Err(e) => json!({"ok": false, "what": what, "error": e}),
    };
    view().last = Some(out.clone());
    Ok(out)
}

/// Sets a value on a provider (PUT …/value/{oid}). Why: POST /api/st2138 {"set"}.
pub fn set(addr: &str, slot: u16, oid: &str, value: &Value) -> Result<Value, String> {
    done(format!("{slot}/{oid} = {value}"), call("PUT", &format!("{}/{slot}/value/{oid}", base_of(addr)), Some(value)))
}

/// Runs a command on a provider (POST …/command/{oid}?respond=true). Why: POST /api/st2138 {"command"}.
pub fn command(addr: &str, slot: u16, oid: &str, value: Option<&Value>) -> Result<Value, String> {
    let url = format!("{}/{slot}/command/{oid}?respond=true", base_of(addr));
    done(format!("{slot}/{oid}"), call("POST", &url, value))
}

/// Gets one value now (GET …/value/{oid}). Why: POST /api/st2138 {"get"}.
pub fn value(addr: &str, slot: u16, oid: &str) -> Result<Value, String> {
    done(format!("{slot}/{oid}"), call("GET", &format!("{}/{slot}/value/{oid}", base_of(addr)), None))
}

/// The tester's API, re-exported. Why: the paths consumer::run_test … stayed the same after the tester moved.
pub use crate::tester::{check_model, run_test, start_test, test_status, Report};
