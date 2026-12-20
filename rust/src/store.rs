// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The provider's settings and slots in st2138.json, beside the Tap's log.
//!
//! Why a separate file: the saved state is one job, apart from the API (Application Programming Interface) and Bonjour. Used by lib.rs (the API and the
//! events), bonjour.rs (advertise, manual) and tap.rs (slot_of, control).

use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// The settings, the slots and the events of the plugin.
///
/// Why: the API, the provider, the tester and Bonjour share this state through one mutex.
pub(crate) struct State {
    pub control: bool,
    pub advertise: bool,
    pub manual: Vec<String>,
    /// Module → its slot. The slot stays, so that a controller's slot 7 is always the same module.
    pub slots: BTreeMap<String, u16>,
    pub events: VecDeque<(f64, String)>,
}

/// Gives the path of the settings file: WBS_ST2138_FILE, else st2138.json beside the Tap's log.
///
/// Why: the save and the load use the same file. A test can point it elsewhere.
fn save_path() -> std::path::PathBuf {
    std::env::var("WBS_ST2138_FILE").map(Into::into).unwrap_or_else(|_| wbs_log::log_path().with_file_name("st2138.json"))
}

/// Gives the state, locked. On the first call, it loads the saved settings (CONTROL on and advertise on by default; a saved choice wins).
///
/// Why: each reader and writer of the settings goes through this lock.
pub(crate) fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        let saved: Value = std::fs::read_to_string(save_path()).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Value::Null);
        Mutex::new(State {
            control: saved["control"].as_bool().unwrap_or(true),
            advertise: saved["advertise"].as_bool().unwrap_or(true),
            manual: saved["manual"].as_array().map(|list| list.iter().filter_map(|address| address.as_str().map(String::from)).collect()).unwrap_or_default(),
            slots: saved["slots"]
                .as_object()
                .map(|map| map.iter().filter_map(|(module, slot)| Some((module.clone(), slot.as_u64()? as u16))).collect())
                .unwrap_or_default(),
            events: VecDeque::new(),
        })
    })
    .lock()
    .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Writes CONTROL, advertise, the manual providers and the slots. A failure goes to the log.
///
/// Why: the settings and the slots must stay after the Tap restarts.
pub(crate) fn save(st: &State) {
    let saved = json!({"control": st.control, "advertise": st.advertise, "manual": st.manual, "slots": st.slots});
    if let Err(error) = std::fs::write(save_path(), serde_json::to_string_pretty(&saved).unwrap_or_default()) {
        wbs_log::warn("ST 2138", &format!("save {}: {error}", save_path().display()));
    }
}

/// Gives a module's slot: its own, or the next free slot (from 1 up). A new slot is saved.
///
/// Why: a controller must find the same module in the same slot after a restart.
pub(crate) fn slot_of(module: &str) -> u16 {
    let mut st = state();
    if let Some(slot) = st.slots.get(module) {
        return *slot;
    }
    let slot = (1..=u16::MAX).find(|free| !st.slots.values().any(|taken| taken == free)).unwrap_or(u16::MAX);
    st.slots.insert(module.to_string(), slot);
    save(&st);
    slot
}
