// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The ST 2138 client: the HTTP (Hypertext Transfer Protocol) calls, and a viewer of any provider (this Tap's, heard
//! on Bonjour, added by hand).
//!
//! The viewer reads the provider and slot that the face asks for, once a second, while asked (until 20 seconds after
//! the last ask): its slots, and the slot's device model (FULL). It sets a value (PUT …/value/{oid}) and runs a command
//! (POST …/command/{oid}).
//!
//! Why a separate file: the consumer is one job, apart from the provider. The tester is in tester.rs, and this file
//! re-exports it, so that the paths consumer::run_test … stay. Used by lib.rs (the API (Application Programming
//! Interface)), tester.rs (call, base_of) and tests.rs.

use serde_json::{json, Value};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Gives the API's base URL (Uniform Resource Locator, http://host:port/st2138-api/v1) of "host:port" or a URL.
///
/// Only the host and the port are kept: what stands after them (a path, a question mark) is left out.
///
/// Why: the user can type an address in any of these forms. The Tap makes the call, so an address must not choose
/// another path of that host (or of the Tap itself).
pub fn base_of(address: &str) -> String {
    let host_port = address.trim().trim_end_matches('/');
    let host_port = host_port.strip_prefix("http://").unwrap_or(host_port);
    let host_port = host_port.split(['/', '?', '#', '\\']).next().unwrap_or(host_port);
    format!("http://{host_port}{}", crate::server::BASE)
}

/// Gives the URL of `what` ("value", "command") of the object `oid` in a slot, or the reason why `oid` is not one.
///
/// Why: an identifier comes from the caller, and "..", a question mark or an escape in it would make another path.
fn object_address(address: &str, slot: u16, what: &str, oid: &str) -> Result<String, String> {
    let named = |part: &str| !part.is_empty() && part != "." && part != ".." && part.chars().all(|character| character.is_alphanumeric() || "_-.:~ ".contains(character));
    if !oid.trim_start_matches('/').split('/').all(named) {
        return Err(format!("{oid:?} is not the identifier of an object"));
    }
    Ok(format!("{}/{slot}/{what}/{oid}", base_of(address)))
}

/// Gives an HTTP agent with a 4 second timeout that follows no redirect. Why: a provider that does not answer must not
/// block the face, and it must not send the call to another host.
fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(4)).redirects(0).build()
}

/// Sends a request and gives (status, JSON (JavaScript Object Notation) or null). An HTTP error status is a result, not
/// an error.
///
/// Why: the viewer and the tester must see the status of each answer.
pub fn call(method: &str, url: &str, body: Option<&Value>) -> Result<(u16, Value), String> {
    let request = agent().request(method, url).set("Accept", "application/json");
    let result = match body {
        Some(body) => request.set("Content-Type", "application/json").send_string(&body.to_string()),
        None => request.call(),
    };
    let response = match result {
        Ok(response) => response,
        Err(ureq::Error::Status(_, response)) => response,
        Err(error) => return Err(error.to_string()),
    };
    let status = response.status();
    let text = response.into_string().map_err(|error| error.to_string())?;
    Ok((status, if text.trim().is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(json!(text)) }))
}

// ---- The viewer ----

/// The provider and slot that the face opened, and what was read. Why: the face polls it through GET /api/st2138.
#[derive(Default)]
struct View {
    address: String,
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
    static VIEW: OnceLock<Mutex<View>> = OnceLock::new();
    VIEW.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Opens this provider (and slot) for the face, and starts the reader thread on the first call.
///
/// Why: GET /api/st2138?open= calls it on each poll. That is the ask that keeps the reader going.
pub fn want(address: &str, slot: Option<u16>) {
    static STARTED: OnceLock<()> = OnceLock::new();
    let mut viewed = view();
    if viewed.address != address || viewed.slot != slot {
        let same_provider = viewed.address == address;
        viewed.address = address.to_string();
        viewed.slot = slot;
        viewed.device = Value::Null;
        if !same_provider {
            viewed.slots.clear();
        }
        viewed.error = None;
        viewed.at = 0.0;
    }
    viewed.asked = Some(Instant::now());
    drop(viewed);
    STARTED.get_or_init(|| {
        std::thread::Builder::new().name("st2138-view".into()).spawn(reader).ok();
    });
}

/// Reads the open provider and slot once a second while asked (20 seconds after the last ask).
///
/// Why: the face shows the provider's slots and the slot's live model.
fn reader() {
    loop {
        let (address, slot) = {
            let viewed = view();
            match viewed.asked {
                Some(asked) if asked.elapsed() < Duration::from_secs(20) && !viewed.address.is_empty() => (viewed.address.clone(), viewed.slot),
                _ => {
                    drop(viewed);
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }
        };
        let base = base_of(&address);
        let got = call("GET", &format!("{base}/devices"), None).and_then(|(status, devices)| {
            if status != 200 {
                return Err(format!("/devices: HTTP {status}"));
            }
            let slots: Vec<u16> = devices["slots"]
                .as_array()
                .map(|list| list.iter().filter_map(|slot| slot.as_u64().map(|number| number as u16)).collect())
                .unwrap_or_default();
            let pick = slot.filter(|wanted| slots.contains(wanted)).or(slots.first().copied());
            let device = match pick {
                Some(picked) => match call("GET", &format!("{base}/{picked}"), None)? {
                    (200, model) => model,
                    (status, _) => return Err(format!("/{picked}: HTTP {status}")),
                },
                None => Value::Null,
            };
            Ok((slots, device))
        });
        {
            let mut viewed = view();
            if viewed.address == address && viewed.slot == slot {
                match got {
                    Ok((slots, device)) => {
                        viewed.slots = slots;
                        viewed.device = device;
                        viewed.error = None;
                    }
                    Err(error) => viewed.error = Some(error),
                }
                viewed.at = wbs_common::now_seconds();
            }
        }
        std::thread::sleep(Duration::from_millis(1000));
    }
}

/// Gives the open provider, as the face shows it. Why: the `receive.open` part of GET /api/st2138.
pub fn status(open: Option<&str>) -> Value {
    let viewed = view();
    if open.is_none_or(|address| address != viewed.address) {
        return Value::Null;
    }
    json!({"addr": viewed.address, "slot": viewed.device.get("slot").cloned().unwrap_or(json!(viewed.slot)), "slots": viewed.slots,
           "device": viewed.device, "error": viewed.error, "at": viewed.at, "last": viewed.last})
}

/// Gives (open now, parameters known). Why: the plugin's devices list shows them.
pub fn facts() -> (bool, usize) {
    let viewed = view();
    let open = viewed.asked.is_some_and(|asked| asked.elapsed() < Duration::from_secs(20)) && !viewed.address.is_empty();
    (open, viewed.device["params"].as_object().map(|params| params.len()).unwrap_or(0))
}

/// Gives the result of a set, a command or a get as JSON, and keeps it as the last action. Why: the face shows it.
fn done(what: String, result: Result<(u16, Value), String>) -> Result<Value, String> {
    let out = match result {
        Ok((status, body)) if status < 300 => json!({"ok": true, "status": status, "what": what, "answer": body}),
        Ok((status, body)) => {
            json!({"ok": false, "status": status, "what": what, "error": body["message"].as_str().map(String::from).unwrap_or_else(|| format!("HTTP {status}"))})
        }
        Err(error) => json!({"ok": false, "what": what, "error": error}),
    };
    view().last = Some(out.clone());
    Ok(out)
}

/// Sets a value on a provider (PUT …/value/{oid}). Why: POST /api/st2138 {"set"}.
pub fn set(address: &str, slot: u16, oid: &str, value: &Value) -> Result<Value, String> {
    done(format!("{slot}/{oid} = {value}"), object_address(address, slot, "value", oid).and_then(|url| call("PUT", &url, Some(value))))
}

/// Runs a command on a provider (POST …/command/{oid}?respond=true). Why: POST /api/st2138 {"command"}.
pub fn command(address: &str, slot: u16, oid: &str, value: Option<&Value>) -> Result<Value, String> {
    let url = object_address(address, slot, "command", oid);
    done(format!("{slot}/{oid}"), url.and_then(|url| call("POST", &format!("{url}?respond=true"), value)))
}

/// Gets one value now (GET …/value/{oid}). Why: POST /api/st2138 {"get"}.
pub fn value(address: &str, slot: u16, oid: &str) -> Result<Value, String> {
    done(format!("{slot}/{oid}"), object_address(address, slot, "value", oid).and_then(|url| call("GET", &url, None)))
}

/// The tester's API, re-exported. Why: the paths consumer::run_test … stayed the same after the tester moved.
pub use crate::tester::{check_model, run_test, start_test, test_status, Report};
