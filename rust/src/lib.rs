// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! SMPTE (Society of Motion Picture and Television Engineers) ST 2138 (Catena) for the Tap: a provider of each Tap module, and a consumer and tester of any provider.
//!
//! Why: the user asked for it (user, 2026-12-12: "https://github.com/SMPTE/st2138-a.git like the ember and the IS-12 I
//! would like a SMPTE ST2138 transmitter of all the devices, and I would like a thing to do that").
//!
//! This file holds the API (Application Programming Interface), the events, the devices list and the start of the provider. Other files:
//! - server.rs: the ST 2138-A REST server (the routes, the CONTROL gate, /connect).
//! - model.rs: the device model of each Tap module.
//! - tap.rs: the Tap as the provider's source of modules, values and routes.
//! - consumer.rs: the consumer and the tester.
//! - bonjour.rs: the `_st2138._tcp` announcement and the providers heard.
//! - store.rs: the settings and the slots in st2138.json.
//! - plugin.rs: the plugin that connects the crate to the Tap host.
//!
//! Transmitter: the ST 2138-A REST API on :9015 (WBS_ST2138_PORT) at /st2138-api/v1. Each Tap module is a device in a
//! slot of its own (kept in st2138.json). A device has its product structure, a parameter for each parameter that the
//! module declares in the Tap's registry, a parameter for each GET endpoint, and a command for each POST endpoint and each action.
//! /connect pushes the value changes. Writes operate only while CONTROL is on (on by default; a saved choice wins). Bonjour announces it as
//! `_st2138._tcp` while the install profile announces (ST 2138 names no discovery: this is how Taps find each other).
//! Else it serves this machine only (127.0.0.1).
//!
//! Receiver: a viewer of any ST 2138 REST provider (heard, this Tap's, or added by hand as host:port or a URL (Uniform Resource Locator)): its
//! slots, a slot's model, a value set, a command run. The tester checks a provider against ST 2138-A.
//!
//! API:
//! - GET  /api/st2138[?open=<host:port>&slot=<n>]: {transmit, receive: {providers, manual, open}, test, events}
//! - POST /api/st2138: `{"control": true or false}` | `{"advertise": true or false}` | `{"add": "host:port"}`
//!   | `{"remove": "host:port"}` | `{"test": "host:port", "full"?: true or false}` | `{"set": {addr, slot, oid, value}}`
//!   | `{"command": {addr, slot, oid, value?}}` | `{"get": {addr, slot, oid}}` (`addr`: the provider's host:port)
//! - GET  /ST2138 (or /st2138; ?embed in the Tap's own page): the ST 2138 test tool, one page (web/st2138.html, built in)
//!
//! The Tap keeps the settings in st2138.json beside the log.

mod bonjour;
pub mod consumer;
pub mod model;
pub mod plugin;
pub mod server;
mod store;
pub mod tap;
mod tester;
pub use plugin::plug;
pub(crate) use store::{slot_of, state};

use bonjour::{announce, browse, heard, ANNOUNCED};
use serde_json::{json, Map, Value};
use std::sync::{Arc, OnceLock};
use store::save;
use wbs_common::bind::Binding;
use wbs_common::now_seconds;

/// The maximum number of events in the list. Why: the face shows the last events only.
const EVENTS: usize = 100;
/// The test tool's page (GET /ST2138). Only /api/st2138 drives it.
///
/// Why: the tool must run from the Tap alone, as the CBC (Canadian Broadcasting Corporation) test set's /CBC does.
pub const TOOL_HTML: &str = include_str!("../../web/st2138.html");
/// The Bonjour service type of an ST 2138 provider. Why: the announcement and the browse use the same type.
pub const SERVICE: &str = "_st2138._tcp.local.";

/// Gives the provider's port: WBS_ST2138_PORT, else 9015. Why: the server, Bonjour and the status use it.
pub fn port() -> u16 {
    std::env::var("WBS_ST2138_PORT").ok().and_then(|setting| setting.trim().parse().ok()).unwrap_or(9015)
}

/// Tells if the provider must announce nothing and serve this machine only: the install profile announces nothing,
/// or a dry run (WBS_ST2138_LIVE=1 announces in all cases).
///
/// Why: a test or a private install must not show on the network.
pub fn quiet() -> bool {
    !wbs_common::profile::announce_with(Some("WBS_ST2138_LIVE"))
}


/// Adds an event to the list and to the log. Keeps the last EVENTS.
///
/// Why: the face and the test tool show what changed: CONTROL, the providers, the test results.
pub(crate) fn event(message: String) {
    wbs_log::information("ST 2138", &message);
    let mut st = state();
    st.events.push_back((now_seconds(), message));
    while st.events.len() > EVENTS {
        st.events.pop_front();
    }
}

// ---- Serving ----

/// The provider's port, bound at the start or tried again each 30 seconds while taken (Tap #74).
static SERVING: OnceLock<Arc<Binding>> = OnceLock::new();

/// Gives (port, this machine only) while the provider serves. Why: the status, Bonjour and the devices list need it.
pub fn serving() -> Option<(u16, bool)> {
    SERVING.get().and_then(|binding| binding.served())
}

/// True while the port is taken by another program. Why: the face says PORT TAKEN.
pub fn port_taken() -> bool {
    SERVING.get().is_some_and(|binding| binding.port_taken())
}

/// Starts the provider on its port (127.0.0.1 only when quiet), announces it and starts the Bonjour browse. A port
/// taken now is tried again each 30 seconds, and announced once served (Tap #74).
///
/// Why: the plugin calls it once when the Tap starts.
pub fn start() {
    // every interface only where the profile's firewall opens :9015 (linux/tap-ports.tsv, Tap #83)
    let local = !wbs_common::profile::lan("st2138", Some("WBS_ST2138_LIVE"));
    let _ = SERVING.set(listen(port(), local, wbs_common::bind::RETRY, &tap::TapSource));
    announce();
    std::thread::Builder::new().name("st2138-find".into()).spawn(browse).ok();
}

/// Binds `port_number` (this machine only when `local`), each `every` until free, serves `source` on it and announces
/// it.
///
/// Why: start() and the test of a taken port.
pub(crate) fn listen(port_number: u16, local: bool, every: std::time::Duration, source: &'static dyn server::Source) -> Arc<Binding> {
    let ip = if local { "127.0.0.1" } else { "0.0.0.0" };
    wbs_common::bind::keep_bound_every(every, "ST 2138", "ST 2138", port_number, local, move || std::net::TcpListener::bind((ip, port_number)), move |listener| {
        std::thread::Builder::new().name("st2138-provider".into()).spawn(move || server::serve(listener, source)).ok();
        wbs_log::information("ST 2138", &format!("ST 2138 REST on {}:{port_number}{}", if local { "127.0.0.1" } else { "every interface" }, server::BASE));
        // a late bind: announce now (at the start, SERVING is not set yet, and start() announces)
        announce();
    })
}

// ---- The API ----

/// Gives the plugin's devices for GET /api/plugins: the provider and the consumer. It reads only counts.
///
/// Why: the Tap's plugin list and the NMOS (Networked Media Open Specifications) modules show each device of each plugin.
pub fn devices() -> Vec<wbs_plugin::Device> {
    let (control, advertise, slots) = {
        let st = state();
        (st.control, st.advertise, st.slots.len())
    };
    let (requests, streams) = server::counts();
    let (open, known) = consumer::facts();
    vec![
        wbs_plugin::Device {
            id: "provider".into(),
            label: "ST 2138 PROVIDER".into(),
            kind: "st2138-provider".into(),
            on: serving().is_some(),
            endpoints: vec!["/api/st2138#control".into(), "/api/st2138#advertise".into()],
            extra: json!({"port": serving().map(|served| served.0).unwrap_or_else(port), "local_only": serving().map(|served| served.1), "port_taken": port_taken(), "slots": slots,
                          "requests": requests, "streams": streams, "control": control, "advertise": advertise}),
            ..Default::default()
        },
        wbs_plugin::Device {
            id: "consumer".into(),
            label: "ST 2138 CONSUMER".into(),
            kind: "st2138-consumer".into(),
            on: open,
            endpoints: vec!["/api/st2138#open".into(), "/api/st2138#test".into()],
            extra: json!({"params": known}),
            ..Default::default()
        },
    ]
}

/// Gives the providers to pick from: this Tap's, the ones heard and the ones added by hand.
///
/// Why: the TARGET list of the test tool and the face.
fn providers() -> Vec<Value> {
    let mut providers = Vec::new();
    if let Some((served_port, _)) = serving() {
        providers.push(json!({"addr": format!("127.0.0.1:{served_port}"), "name": "THIS TAP", "mine": true}));
    }
    let me = wbs_net::host_ip_version_4().to_string();
    for (address, name) in heard().values() {
        if !(address.starts_with(&format!("{me}:")) && serving().is_some_and(|(served_port, _)| address.ends_with(&format!(":{served_port}")))) {
            providers.push(json!({"addr": address, "name": name, "heard": true}));
        }
    }
    for manual in state().manual.iter() {
        providers.push(json!({"addr": manual, "name": manual, "manual": true}));
    }
    providers
}

/// Gives the devices that this Tap serves, in short: slot, module, counts. Why: the PROVIDER shows its slots.
fn mine() -> Vec<Value> {
    tap::devices()
        .iter()
        .map(|device| json!({"slot": device.slot, "module": device.module.name, "params": device.params.len() + 1, "commands": device.commands.len()}))
        .collect()
}

/// Gives the reply of GET /api/st2138. With `open`, it also opens that provider (and slot) in the consumer.
///
/// Why: the face and the test tool poll it.
pub fn status(query: &str) -> Value {
    let query_value = |key: &str| wbs_plugin::reply::query_value(query, key).filter(|value| !value.trim().is_empty());
    let open = query_value("open");
    if let Some(address) = &open {
        consumer::want(address, query_value("slot").and_then(|slot| slot.parse().ok()));
    }
    let (control, advertise, manual, events) = {
        let st = state();
        (st.control, st.advertise, st.manual.clone(), st.events.iter().map(|(time, message)| json!({"t": time, "msg": message})).collect::<Vec<_>>())
    };
    let (requests, streams) = server::counts();
    json!({
        "transmit": {
            "port": serving().map(|served| served.0), "serving": serving().is_some(), "port_taken": port_taken(), "local_only": serving().map(|served| served.1), "base": server::BASE, "spec": model::SPECIFICATION,
            "control": control, "advertise": advertise, "announced": ANNOUNCED.lock().map(|announced| announced.is_some()).unwrap_or(false),
            "requests": requests, "streams": streams,
            "devices": if serving().is_some() { mine() } else { Vec::new() },
        },
        "receive": {"providers": providers(), "manual": manual, "open": consumer::status(open.as_deref())},
        "test": consumer::test_status(),
        "events": events,
        "announce": !quiet(),
    })
}

/// Gives (address, slot, oid) of a set, command or get body. Why: the three requests name their target the same way.
fn target(object: &Map<String, Value>) -> Result<(String, u16, String), String> {
    let address = object.get("addr").and_then(|field| field.as_str()).ok_or("needs addr")?;
    let slot = object.get("slot").and_then(|field| field.as_u64()).ok_or("needs slot")? as u16;
    let oid = object.get("oid").and_then(|field| field.as_str()).ok_or("needs oid")?;
    Ok((address.to_string(), slot, oid.to_string()))
}

/// Applies POST /api/st2138: CONTROL, advertise, a manual provider, a test, or a set, command or get on a provider.
///
/// Why: the face and the test tool change the plugin and drive the consumer through it.
pub fn control(body: &Map<String, Value>) -> Result<Value, String> {
    let flag = |key: &str| body.get(key).and_then(|field| field.as_bool());
    let object = |key: &str| body.get(key).and_then(|field| field.as_object());
    if let Some(on) = flag("control") {
        let mut st = state();
        st.control = on;
        save(&st);
        drop(st);
        event(format!("control from consumers {}", if on { "ON: they may set values and run commands" } else { "off (read only)" }));
    } else if let Some(on) = flag("advertise") {
        let mut st = state();
        st.advertise = on;
        save(&st);
        drop(st);
        announce();
        event(format!("ST 2138 provider {}", if on { "announced" } else { "withdrawn" }));
    } else if let Some(added) = body.get("add").and_then(|field| field.as_str()) {
        let address = added.trim().trim_start_matches("http://").split("/st2138-api").next().unwrap_or("").trim_end_matches('/').to_string();
        if address.is_empty() || address.contains(char::is_whitespace) || !address.contains(':') {
            return Err("host:port".into());
        }
        let mut st = state();
        if !st.manual.contains(&address) {
            st.manual.push(address.clone());
            save(&st);
        }
        drop(st);
        event(format!("added {address}"));
    } else if let Some(removed) = body.get("remove").and_then(|field| field.as_str()) {
        let mut st = state();
        st.manual.retain(|manual| manual != removed);
        save(&st);
    } else if let Some(address) = body.get("test").and_then(|field| field.as_str()) {
        consumer::start_test(address, flag("full").unwrap_or(false))?;
    } else if let Some(request) = object("set") {
        let (address, slot, oid) = target(request)?;
        return consumer::set(&address, slot, &oid, request.get("value").ok_or("set needs value")?);
    } else if let Some(request) = object("command") {
        let (address, slot, oid) = target(request)?;
        return consumer::command(&address, slot, &oid, request.get("value"));
    } else if let Some(request) = object("get") {
        let (address, slot, oid) = target(request)?;
        return consumer::value(&address, slot, &oid);
    } else {
        return Err("expected control, advertise, add, remove, test, set, command or get".into());
    }
    Ok(status(""))
}

#[cfg(test)]
mod tests;
