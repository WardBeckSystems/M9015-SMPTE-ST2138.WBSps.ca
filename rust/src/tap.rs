// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The Tap as the provider's source: each plugged-in plugin is a device (its endpoint catalogue and the parameters
//! that it declares in the registry). Its routes go through the plugin API. A module keeps its slot (st2138.json).
//!
//! Why a separate file: the link to the Tap is one job. The server sees the Tap only through the Source trait, so
//! that the tests can use a fixture. Used by lib.rs (start, the status).

use crate::model::{Device, Module};
use crate::server::Source;
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use wbs_plugin::params::Entry;
use wbs_plugin::Reply;

/// The Tap as an ST 2138 source. Why: lib.rs start() gives it to the server.
pub struct TapSource;

/// Gives a plugin reply as JSON. A status of 400 or more is an error with its message.
///
/// Why: the get_ params and the post_ commands answer with the JSON of the Tap path.
fn reply_json(r: Result<Reply, String>) -> Result<Value, String> {
    match r? {
        Reply::Json(s, b) => {
            let v: Value = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
            if s >= 400 {
                Err(v["error"].as_str().map(String::from).unwrap_or_else(|| format!("HTTP {s}")))
            } else {
                Ok(v)
            }
        }
        Reply::Empty(s) => Ok(json!({"status": s})),
        Reply::Html(_) => Ok(json!("text/html")),
        Reply::Raw(s, _, b) => Ok(json!({"status": s, "bytes": b.len()})),
    }
}

/// Gives the modules that are devices: each plugin with a clean name (not the registry itself).
///
/// Why: each Tap module must be an ST 2138 device (user, 2026-12-12: "a SMPTE ST2138 transmitter of all the devices").
fn modules() -> Vec<Module> {
    let host = wbs_sdp::host_name();
    let params = wbs_plugin::params::all();
    wbs_plugin::plugins()
        .into_iter()
        .filter(|p| wbs_plugin::device_served(p.name())) // just the modules: never a protocol, never what other devices said
        .map(|p| {
            let name = p.name();
            Module {
                name: name.to_string(),
                host: host.clone(),
                version: env!("CARGO_PKG_VERSION").into(),
                endpoints: if wbs_plugin::endpoints_served(name) { p.endpoints().into_iter().map(|e| (e.path, e.get, e.post)).collect() } else { Vec::new() },
                params: params.iter().filter(|e| e.param.module == name).cloned().collect(),
            }
        })
        .collect()
}

/// Gives each device, in its slot. It builds the list max. once each 2 s (the registry's values change, the catalogue
/// does not).
///
/// Why: each request needs the list, and a build for each request costs too much.
pub fn devices() -> Vec<Device> {
    static C: OnceLock<Mutex<Option<(Instant, Vec<Device>)>>> = OnceLock::new();
    let mut c = C.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, d)) = c.as_ref() {
        if t.elapsed() < Duration::from_secs(2) {
            return d.clone();
        }
    }
    let list: Vec<Device> = modules().into_iter().map(|m| Device::new(crate::slot_of(&m.name), m)).collect();
    *c = Some((Instant::now(), list.clone()));
    list
}

impl Source for TapSource {
    fn devices(&self) -> Vec<Device> {
        devices()
    }
    fn get(&self, path: &str) -> Result<Value, String> {
        wbs_plugin::route_get(path, "").map(reply_json).unwrap_or_else(|| Err(format!("{path}: nobody answers")))
    }
    fn post(&self, path: &str, body: &str) -> Result<Value, String> {
        wbs_plugin::route_post(path, body).map(reply_json).unwrap_or_else(|| Err(format!("{path}: nobody answers")))
    }
    fn set(&self, path: &str, value: &Value) -> Result<Value, String> {
        wbs_plugin::params::set(path, value)
    }
    fn value(&self, path: &str) -> Value {
        wbs_plugin::params::value(path)
    }
    fn since(&self, rev: u64) -> (u64, Vec<Entry>) {
        wbs_plugin::params::since(rev)
    }
    fn control(&self) -> bool {
        crate::state().control
    }
    fn want(&self) {
        wbs_plugin::params::want();
    }
    fn event(&self, msg: String) {
        crate::event(msg);
    }
}
