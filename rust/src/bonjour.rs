// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Bonjour for ST 2138: the announcement of this Tap's provider as `_st2138._tcp`, and the providers heard.
//!
//! Why a separate file: ST 2138 names no discovery of its own, and Bonjour is how Taps find each other. That is one
//! job, apart from the REST (Representational State Transfer) API (Application Programming Interface). Used by lib.rs (start, the status and the API).

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use crate::{model, port, quiet, server, serving, state, SERVICE};

/// Gives the mDNS (multicast Domain Name System) daemon, made once, or None when it cannot start (the log says why).
///
/// Why: the announcement and the browse share one daemon.
fn mdns() -> Option<&'static mdns_sd::ServiceDaemon> {
    static DAEMON: OnceLock<Option<mdns_sd::ServiceDaemon>> = OnceLock::new();
    DAEMON.get_or_init(|| match mdns_sd::ServiceDaemon::new() {
        Ok(daemon) => Some(daemon),
        Err(error) => {
            wbs_log::warn("ST 2138", &format!("Bonjour off: {error}"));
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
    static HEARD: OnceLock<Mutex<BTreeMap<String, (String, String)>>> = OnceLock::new();
    HEARD.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Announces the provider, or withdraws it. It announces only when advertise is on, the install profile announces,
/// and the provider serves on each interface.
///
/// Why: start and a change of advertise call it.
pub(crate) fn announce() {
    let want = state().advertise && !quiet() && serving().is_some_and(|(_, local)| !local);
    let mut announced = ANNOUNCED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Nothing to announce and nothing to withdraw: no Bonjour daemon (it joins 224.0.0.251; Tap #9 local only).
    if !want && announced.is_none() {
        return;
    }
    let Some(daemon) = mdns() else { return };
    if want && announced.is_none() {
        let name = format!("WBS ST 2138 {}", wbs_sdp::host_name());
        let properties = [("path", server::BASE), ("api", "st2138-a"), ("ver", model::SPECIFICATION)];
        if let Ok(service) = mdns_sd::ServiceInfo::new(SERVICE, &name, &wbs_sdp::mdns_host(), wbs_net::host_ip_version_4().to_string(), port(), &properties[..]) {
            let full = service.get_fullname().to_string();
            if daemon.register(service).is_ok() {
                *announced = Some(full);
            }
        }
    } else if !want {
        if let Some(full) = announced.take() {
            if let Ok(receiver) = daemon.unregister(&full) {
                let _ = receiver.recv_timeout(Duration::from_millis(500));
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
    let Some(daemon) = mdns() else { return };
    let Ok(receiver) = daemon.browse(SERVICE) else { return };
    while let Ok(event) = receiver.recv() {
        match event {
            mdns_sd::ServiceEvent::ServiceResolved(service) => {
                let addresses = service.get_addresses_v4();
                let Some(ip) = addresses.iter().find(|address| !address.is_loopback()).or(addresses.iter().next()) else { continue };
                let full = service.get_fullname().to_string();
                let name = full.split("._").next().unwrap_or(&full).replace("\\032", " ");
                heard().insert(full, (format!("{ip}:{}", service.get_port()), name));
            }
            mdns_sd::ServiceEvent::ServiceRemoved(_, full) => {
                heard().remove(&full);
            }
            _ => {}
        }
    }
}
