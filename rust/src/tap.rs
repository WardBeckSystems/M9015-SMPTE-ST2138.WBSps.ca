// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The Tap as the provider's source: each plugged-in plugin is a device (its endpoint catalogue and the parameters
//! that it declares in the registry). Its routes go through the plugin API (Application Programming Interface). A module keeps its slot (st2138.json).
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

/// Gives a plugin reply as JSON (JavaScript Object Notation). A status of 400 or more is an error with its message.
///
/// Why: the `get_` parameters and the `post_` commands answer with the JSON of the Tap path.
fn reply_json(result: Result<Reply, String>) -> Result<Value, String> {
    match result? {
        Reply::Json(status, bytes) => {
            let reply: Value = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
            if status >= 400 {
                Err(reply["error"].as_str().map(String::from).unwrap_or_else(|| format!("HTTP {status}")))
            } else {
                Ok(reply)
            }
        }
        Reply::Empty(status) => Ok(json!({"status": status})),
        Reply::Html(_) => Ok(json!("text/html")),
        Reply::Raw(status, _, bytes) => Ok(json!({"status": status, "bytes": bytes.len()})),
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
        .filter(|plugin| wbs_plugin::device_served(plugin.name())) // just the modules: never a protocol, never what other devices said
        .map(|plugin| {
            let name = plugin.name();
            Module {
                name: name.to_string(),
                host: host.clone(),
                version: env!("CARGO_PKG_VERSION").into(),
                endpoints: if wbs_plugin::endpoints_served(name) {
                    plugin.endpoints().into_iter().map(|endpoint| (endpoint.path, endpoint.get, endpoint.post)).collect()
                } else {
                    Vec::new()
                },
                params: params.iter().filter(|entry| entry.param.module == name).cloned().collect(),
            }
        })
        .collect()
}

/// Gives each device, in its slot. It builds the list at most once each 2 seconds (the registry's values change, the
/// catalogue does not).
///
/// Why: each request needs the list, and a build for each request costs too much.
pub fn devices() -> Vec<Device> {
    static CACHE: OnceLock<Mutex<Option<(Instant, Vec<Device>)>>> = OnceLock::new();
    let mut cached = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((built, devices)) = cached.as_ref() {
        if built.elapsed() < Duration::from_secs(2) {
            return devices.clone();
        }
    }
    let list: Vec<Device> = modules().into_iter().map(|module| Device::new(crate::slot_of(&module.name), module)).collect();
    *cached = Some((Instant::now(), list.clone()));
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
    fn since(&self, revision: u64) -> (u64, Vec<Entry>) {
        wbs_plugin::params::since(revision)
    }
    fn control(&self) -> bool {
        crate::state().control
    }
    fn want(&self) {
        wbs_plugin::params::want();
    }
    fn event(&self, message: String) {
        crate::event(message);
    }
}
