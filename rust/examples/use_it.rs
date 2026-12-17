// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! A device model with no Tap and no socket: make one module a device in slot 7, then check it against ST 2138-A.

use wbs_st2138::consumer::{check_model, Report};
use wbs_st2138::model::{Device, Module};

fn main() {
    let module = Module { name: "demo".into(), version: "1.0.0".into(), endpoints: vec![("/api/demo".into(), true, true)], ..Default::default() };
    let device = Device::new(7, module);
    let mut report = Report::default();
    check_model(&device.json("FULL"), 7, &mut report);
    assert!(report.fail.is_empty(), "{:?}", report.fail);
    println!("{} checks passed. Commands: {:?}", report.pass, device.commands.keys());
}
