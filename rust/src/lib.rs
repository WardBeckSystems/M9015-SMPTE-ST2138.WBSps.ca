// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! SMPTE ST 2138 (Catena), the Tap's (user, 2026-12-12: "https://github.com/SMPTE/st2138-a.git like the ember and the
//! IS-12 I would like a SMPTE ST2138 transmitter of all the devices, and I would like a thing to do that").
//!
//! Transmitter (server.rs, model.rs, tap.rs): the ST 2138-A REST API on :9015 (WBS_ST2138_PORT) at /st2138-api/v1,
//! every Tap module a device in a slot of its own (kept in st2138.json): its product struct, a param per parameter it
//! declares in the Tap's registry, a param per GET endpoint, a command per POST endpoint and per action; value
//! changes pushed on /connect. Writes only while CONTROL is on (off by default). Announced as `_st2138._tcp`
//! (Bonjour; ST 2138 names no discovery: this is how Taps find each other) while the install profile announces;
//! else served on this machine only (127.0.0.1).
//!
//! Receiver (consumer.rs): a viewer of any ST 2138 REST provider (heard, this Tap's, added by hand as host:port or a
//! URL): its slots, a slot's model, a value set, a command run. Tester: a provider checked against ST 2138-A.
//!
//! GET  /api/st2138[?open=<host:port>&slot=<n>]   {transmit, receive: {providers, manual, open}, test, events}
//! POST /api/st2138 {"control": bool} | {"advertise": bool} | {"add": "host:port"} | {"remove": "host:port"}
//!                  | {"test": "host:port", "full"?: bool} | {"set": {addr, slot, oid, value}} | {"command": {addr, slot, oid, value?}}
//!                  | {"get": {addr, slot, oid}}
//! GET  /ST2138 (or /st2138; ?embed in the Tap's own page): the ST 2138 test tool, one page (web/st2138.html, built in)
//! Saved in st2138.json beside the log.

pub mod consumer;
pub mod model;
pub mod plugin;
pub mod server;
pub mod tap;
pub use plugin::plug;

use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use wbs_common::now_f64;

const EVENTS: usize = 100;
/// The test tool's page (GET /ST2138), driven only by /api/st2138.
pub const TOOL_HTML: &str = include_str!("../../web/st2138.html");
pub const SERVICE: &str = "_st2138._tcp.local.";

pub fn port() -> u16 {
    std::env::var("WBS_ST2138_PORT").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(9015)
}

/// Announce nothing, and serve this machine only: the install profile announces nothing, or a dry run
/// (WBS_ST2138_LIVE=1 announces anyway).
pub fn quiet() -> bool {
    !wbs_common::profile::announce_with(Some("WBS_ST2138_LIVE"))
}

pub(crate) struct State {
    pub control: bool,
    pub advertise: bool,
    pub manual: Vec<String>,
    /// module → its slot, kept: a controller's slot 7 stays the same module
    pub slots: BTreeMap<String, u16>,
    pub events: VecDeque<(f64, String)>,
}

fn save_path() -> std::path::PathBuf {
    std::env::var("WBS_ST2138_FILE").map(Into::into).unwrap_or_else(|_| wbs_log::log_path().with_file_name("st2138.json"))
}

pub(crate) fn state() -> MutexGuard<'static, State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        let v: Value = std::fs::read_to_string(save_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        Mutex::new(State {
            control: v["control"].as_bool().unwrap_or(false),
            advertise: v["advertise"].as_bool().unwrap_or(true),
            manual: v["manual"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            slots: v["slots"].as_object().map(|m| m.iter().filter_map(|(k, n)| Some((k.clone(), n.as_u64()? as u16))).collect()).unwrap_or_default(),
            events: VecDeque::new(),
        })
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

fn save(st: &State) {
    let v = json!({"control": st.control, "advertise": st.advertise, "manual": st.manual, "slots": st.slots});
    if let Err(e) = std::fs::write(save_path(), serde_json::to_string_pretty(&v).unwrap_or_default()) {
        wbs_log::warn("ST 2138", &format!("save {}: {e}", save_path().display()));
    }
}

/// A module's slot: its own, or the next free one (1 up), kept.
pub(crate) fn slot_of(module: &str) -> u16 {
    let mut st = state();
    if let Some(n) = st.slots.get(module) {
        return *n;
    }
    let n = (1..=u16::MAX).find(|n| !st.slots.values().any(|x| x == n)).unwrap_or(u16::MAX);
    st.slots.insert(module.to_string(), n);
    save(&st);
    n
}

pub(crate) fn event(msg: String) {
    wbs_log::info("ST 2138", &msg);
    let mut st = state();
    st.events.push_back((now_f64(), msg));
    while st.events.len() > EVENTS {
        st.events.pop_front();
    }
}

// ---- serving and Bonjour ----

static SERVING: OnceLock<Option<(u16, bool)>> = OnceLock::new();

/// (port, this machine only) while served.
pub fn serving() -> Option<(u16, bool)> {
    SERVING.get().copied().flatten()
}

fn mdns() -> Option<&'static mdns_sd::ServiceDaemon> {
    static D: OnceLock<Option<mdns_sd::ServiceDaemon>> = OnceLock::new();
    D.get_or_init(|| match mdns_sd::ServiceDaemon::new() {
        Ok(d) => Some(d),
        Err(e) => {
            wbs_log::warn("ST 2138", &format!("Bonjour off: {e}"));
            None
        }
    })
    .as_ref()
}

static ANNOUNCED: Mutex<Option<String>> = Mutex::new(None);

/// Providers heard on Bonjour: full name → (host:port, name).
fn heard() -> MutexGuard<'static, BTreeMap<String, (String, String)>> {
    static H: OnceLock<Mutex<BTreeMap<String, (String, String)>>> = OnceLock::new();
    H.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn announce() {
    let want = state().advertise && !quiet() && serving().is_some_and(|(_, local)| !local);
    let mut a = ANNOUNCED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(d) = mdns() else { return };
    if want && a.is_none() {
        let name = format!("WBS ST 2138 {}", wbs_sdp::host_name());
        let props = [("path", server::BASE), ("api", "st2138-a"), ("ver", model::SPEC)];
        if let Ok(info) = mdns_sd::ServiceInfo::new(SERVICE, &name, &wbs_sdp::mdns_host(), wbs_net::host_v4().to_string(), port(), &props[..]) {
            let full = info.get_fullname().to_string();
            if d.register(info).is_ok() {
                *a = Some(full);
            }
        }
    } else if !want {
        if let Some(full) = a.take() {
            if let Ok(rx) = d.unregister(&full) {
                let _ = rx.recv_timeout(Duration::from_millis(500));
            }
        }
    }
}

fn browse() {
    let Some(d) = mdns() else { return };
    let Ok(rx) = d.browse(SERVICE) else { return };
    while let Ok(ev) = rx.recv() {
        match ev {
            mdns_sd::ServiceEvent::ServiceResolved(info) => {
                let addrs = info.get_addresses_v4();
                let Some(ip) = addrs.iter().find(|a| !a.is_loopback()).or(addrs.iter().next()) else { continue };
                let full = info.get_fullname().to_string();
                let name = full.split("._").next().unwrap_or(&full).replace("\\032", " ");
                heard().insert(full, (format!("{ip}:{}", info.get_port()), name));
            }
            mdns_sd::ServiceEvent::ServiceRemoved(_, full) => {
                heard().remove(&full);
            }
            _ => {}
        }
    }
}

pub fn start() {
    let p = port();
    let local = quiet();
    let bind = if local { ("127.0.0.1", p) } else { ("0.0.0.0", p) };
    let served = match std::net::TcpListener::bind(bind) {
        Ok(l) => {
            std::thread::Builder::new().name("st2138-provider".into()).spawn(move || server::serve(l, &tap::TapSource)).ok();
            wbs_log::info("ST 2138", &format!("ST 2138 REST on {}:{p}{}", if local { "127.0.0.1" } else { "every interface" }, server::BASE));
            Some((p, local))
        }
        Err(e) => {
            wbs_log::warn("ST 2138", &format!("ST 2138 off: :{p}: {e}"));
            None
        }
    };
    let _ = SERVING.set(served);
    announce();
    std::thread::Builder::new().name("st2138-find".into()).spawn(browse).ok();
}

// ---- the API ----

/// Its devices for GET /api/plugins: the provider and the consumer. Counters only.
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
            extra: json!({"port": serving().map(|s| s.0).unwrap_or_else(port), "local_only": serving().map(|s| s.1), "slots": slots,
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

/// The providers to pick from: this Tap's, those heard, those added by hand.
fn providers() -> Vec<Value> {
    let mut v = Vec::new();
    if let Some((p, _)) = serving() {
        v.push(json!({"addr": format!("127.0.0.1:{p}"), "name": "THIS TAP", "mine": true}));
    }
    let me = wbs_net::host_v4().to_string();
    for (addr, name) in heard().values() {
        if !(addr.starts_with(&format!("{me}:")) && serving().is_some_and(|(p, _)| addr.ends_with(&format!(":{p}")))) {
            v.push(json!({"addr": addr, "name": name, "heard": true}));
        }
    }
    for m in state().manual.iter() {
        v.push(json!({"addr": m, "name": m, "manual": true}));
    }
    v
}

/// The devices this Tap serves, short: slot, module, counts.
fn mine() -> Vec<Value> {
    tap::devices()
        .iter()
        .map(|d| json!({"slot": d.slot, "module": d.module.name, "params": d.params.len() + 1, "commands": d.commands.len()}))
        .collect()
}

/// GET /api/st2138
pub fn status(query: &str) -> Value {
    let q = |k: &str| wbs_plugin::reply::qs_first(query, k).filter(|a| !a.trim().is_empty());
    let open = q("open");
    if let Some(a) = &open {
        consumer::want(a, q("slot").and_then(|s| s.parse().ok()));
    }
    let (control, advertise, manual, events) = {
        let st = state();
        (st.control, st.advertise, st.manual.clone(), st.events.iter().map(|(t, m)| json!({"t": t, "msg": m})).collect::<Vec<_>>())
    };
    let (requests, streams) = server::counts();
    json!({
        "transmit": {
            "port": serving().map(|s| s.0), "local_only": serving().map(|s| s.1), "base": server::BASE, "spec": model::SPEC,
            "control": control, "advertise": advertise, "announced": ANNOUNCED.lock().map(|a| a.is_some()).unwrap_or(false),
            "requests": requests, "streams": streams,
            "devices": if serving().is_some() { mine() } else { Vec::new() },
        },
        "receive": {"providers": providers(), "manual": manual, "open": consumer::status(open.as_deref())},
        "test": consumer::test_status(),
        "events": events,
        "announce": !quiet(),
    })
}

fn target(o: &Map<String, Value>) -> Result<(String, u16, String), String> {
    let addr = o.get("addr").and_then(|v| v.as_str()).ok_or("needs addr")?;
    let slot = o.get("slot").and_then(|v| v.as_u64()).ok_or("needs slot")? as u16;
    let oid = o.get("oid").and_then(|v| v.as_str()).ok_or("needs oid")?;
    Ok((addr.to_string(), slot, oid.to_string()))
}

/// POST /api/st2138
pub fn control(body: &Map<String, Value>) -> Result<Value, String> {
    let b = |k: &str| body.get(k).and_then(|v| v.as_bool());
    let obj = |k: &str| body.get(k).and_then(|v| v.as_object());
    if let Some(on) = b("control") {
        let mut st = state();
        st.control = on;
        save(&st);
        drop(st);
        event(format!("control from consumers {}", if on { "ON: they may set values and run commands" } else { "off (read only)" }));
    } else if let Some(on) = b("advertise") {
        let mut st = state();
        st.advertise = on;
        save(&st);
        drop(st);
        announce();
        event(format!("ST 2138 provider {}", if on { "announced" } else { "withdrawn" }));
    } else if let Some(a) = body.get("add").and_then(|v| v.as_str()) {
        let a = a.trim().trim_start_matches("http://").split("/st2138-api").next().unwrap_or("").trim_end_matches('/').to_string();
        if a.is_empty() || a.contains(char::is_whitespace) || !a.contains(':') {
            return Err("host:port".into());
        }
        let mut st = state();
        if !st.manual.contains(&a) {
            st.manual.push(a.clone());
            save(&st);
        }
        drop(st);
        event(format!("added {a}"));
    } else if let Some(a) = body.get("remove").and_then(|v| v.as_str()) {
        let mut st = state();
        st.manual.retain(|x| x != a);
        save(&st);
    } else if let Some(a) = body.get("test").and_then(|v| v.as_str()) {
        consumer::start_test(a, b("full").unwrap_or(false))?;
    } else if let Some(o) = obj("set") {
        let (a, s, oid) = target(o)?;
        return consumer::set(&a, s, &oid, o.get("value").ok_or("set needs value")?);
    } else if let Some(o) = obj("command") {
        let (a, s, oid) = target(o)?;
        return consumer::command(&a, s, &oid, o.get("value"));
    } else if let Some(o) = obj("get") {
        let (a, s, oid) = target(o)?;
        return consumer::value(&a, s, &oid);
    } else {
        return Err("expected control, advertise, add, remove, test, set, command or get".into());
    }
    Ok(status(""))
}

#[cfg(test)]
mod tests;
