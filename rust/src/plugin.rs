// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The plugin that connects ST 2138 to the Tap host: /api/st2138, the test tool's page (/ST2138), the devices, and
//! the start of the provider (:9015) and its Bonjour browse.
//!
//! Why a separate file: the host contract (wbs_plugin::Plugin) is one job. Used by lib.rs (plug() is re-exported) and
//! by the Tap host, which calls plug().

use wbs_plugin::reply::loads_object;
use wbs_plugin::{json_reply, Plugin, RouteResult};

/// The ST 2138 plugin. Why: the host calls its methods for each request and at the start.
struct St2138;

impl Plugin for St2138 {
    wbs_plugin::endpoints!();
    fn name(&self) -> &'static str {
        "st2138"
    }
    fn devices(&self) -> Vec<wbs_plugin::Device> {
        crate::devices()
    }
    fn start(&self) {
        crate::start();
    }
    fn get(&self, path: &str, query: &str) -> Option<RouteResult> {
        // The test tool's page, the same as the CBC (Canadian Broadcasting Corporation) test set's page (/CBC).
        if matches!(path.trim_end_matches('/'), "/ST2138" | "/st2138") {
            return Some(Ok(wbs_plugin::Reply::Html(crate::TOOL_HTML)));
        }
        (path == "/api/st2138").then(|| Ok(json_reply(&crate::status(query))))
    }
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        (path == "/api/st2138").then(|| loads_object(body).and_then(|body| crate::control(&body)).map(|reply| json_reply(&reply)))
    }
}

/// Registers the ST 2138 plugin. Why: the Tap host calls it once at the start.
pub fn plug() {
    wbs_plugin::register(&St2138);
}
