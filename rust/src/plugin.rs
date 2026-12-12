// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! ST 2138 plugs in /api/st2138 and its test tool's page (/ST2138), and starts the provider (:9015) and its Bonjour finder.

use wbs_plugin::reply::loads_obj;
use wbs_plugin::{json_reply, Plugin, RouteResult};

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
        // the test tool's page, as the CBC test set's (/CBC)
        if matches!(path.trim_end_matches('/'), "/ST2138" | "/st2138") {
            return Some(Ok(wbs_plugin::Reply::Html(crate::TOOL_HTML)));
        }
        (path == "/api/st2138").then(|| Ok(json_reply(&crate::status(query))))
    }
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        (path == "/api/st2138").then(|| loads_obj(body).and_then(|d| crate::control(&d)).map(|v| json_reply(&v)))
    }
}

/// Plug ST 2138 into the host.
pub fn plug() {
    wbs_plugin::register(&St2138);
}
