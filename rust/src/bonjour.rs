// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Bonjour for ST 2138: the announcement of this Tap's provider as `_st2138._tcp`, and the providers heard.
//!
//! Why a separate file: ST 2138 names no discovery of its own, and Bonjour is how Taps find each other. That is one
//! job, apart from the REST API. Used by lib.rs (start, the status and the API).

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use crate::{model, port, quiet, server, serving, state, SERVICE};

/// Gives the mDNS daemon, made once, or None when it cannot start (the log says why).
///
/// Why: the announcement and the browse share one daemon.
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

/// The full name of the announcement while announced. Why: a withdrawal must unregister the same name.
pub(crate) static ANNOUNCED: Mutex<Option<String>> = Mutex::new(None);

/// Gives the providers heard on Bonjour: full name → (host:port, name).
///
/// Why: the PROVIDER list of the face and the test tool shows them.
pub(crate) fn heard() -> MutexGuard<'static, BTreeMap<String, (String, String)>> {
    static H: OnceLock<Mutex<BTreeMap<String, (String, String)>>> = OnceLock::new();
    H.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Announces the provider, or withdraws it. It announces only when advertise is on, the install profile announces,
/// and the provider serves on each interface.
///
/// Why: start and a change of advertise call it.
pub(crate) fn announce() {
    let want = state().advertise && !quiet() && serving().is_some_and(|(_, local)| !local);
    let mut a = ANNOUNCED.lock().unwrap_or_else(|e| e.into_inner());
    // Nothing to announce and nothing to withdraw: no Bonjour daemon (it joins 224.0.0.251; Tap #9 local only).
    if !want && a.is_none() {
        return;
    }
    let Some(d) = mdns() else { return };
    if want && a.is_none() {
        let name = format!("WBS ST 2138 {}", wbs_sdp::host_name());
        let props = [("path", server::BASE), ("api", "st2138-a"), ("ver", model::SPECIFICATION)];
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

/// Listens for `_st2138._tcp` providers, and keeps the list of providers heard. Runs for the life of the Tap.
///
/// Why: the consumer and the tester pick providers from this list.
pub(crate) fn browse() {
    // Local only (Tap #9): no Bonjour browse.
    if !wbs_common::profile::receive() {
        return;
    }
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
