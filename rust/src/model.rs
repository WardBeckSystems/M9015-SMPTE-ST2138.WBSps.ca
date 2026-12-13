// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! A Tap module as an ST 2138 (Catena) device model. No I/O.
//!
//! There is one device for each module, in its own slot. Its params:
//! - product: STRUCT, read only, minimal set: name, vendor, version, serial_number, st2138_sdk, st2138_sdk_version
//!   (the six that ST 2138-A requires), all STRING.
//! - <parameter>: one for each parameter that the module declares in the Tap's registry (wbs_plugin::params). A bool is
//!   an INT32 with the shared on_off INT_CHOICE. A number is an INT32 (INT_RANGE, whole steps) or a FLOAT32
//!   (FLOAT_RANGE). An enum is a STRING with a strict STRING_CHOICE. Text is a STRING. It is read only when the module
//!   gives it no POST. client_hints: wbs_path (the registry path), unit, on_air.
//! - get_<path>: one for each GET endpoint of the module: a read-only STRING, the GET reply as JSON text. It is read
//!   only when asked, never in the device model (a read of each endpoint is not a description).
//!
//! Its commands:
//! - post_<path>: one for each POST endpoint: a STRING (a JSON body) to the path. The response is the reply of the path.
//! - <action>: one for each action parameter (a key that does something): EMPTY, no response.
//!
//! The oids are the registry paths and the endpoint paths, made into simple oids (^[A-Za-z][A-Za-z0-9_]{0,30}$):
//! "faders/3/level" → faders_3_level, "/api/faders" → get_faders / post_faders. A long oid is cut, with a hash.
//!
//! Why a separate file: the model is one job with no I/O, so that the tests and SMPTE's validator can check it.
//! Used by server.rs (the routes), tap.rs (the modules), consumer.rs (the tester's checks) and lib.rs (SPEC).

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use wbs_plugin::params::{Entry, Kind};

/// The four ST 2138-A access scopes. Why: each device declares them, so that a client can show them.
pub const SCOPES: [&str; 4] = ["st2138:mon", "st2138:op", "st2138:cfg", "st2138:adm"];
/// The default access scope (monitor). Why: the product struct and the reads use it.
pub const DEFAULT_SCOPE: &str = "st2138:mon";
/// The ST 2138-A release that this crate follows (SMPTE/st2138-a VERSION). Why: the product struct and Bonjour give it.
pub const SPEC: &str = "v1.2.1-pre-fcd";
/// The SDK name in the product struct. Why: ST 2138-A requires st2138_sdk.
pub const SDK: &str = "WBS ST 2138 (wbs-st2138)";

/// One Tap module, as the provider sees it. Why: Device::new makes a device model from it.
#[derive(Clone, Debug, Default)]
pub struct Module {
    pub name: String,
    pub host: String,
    pub version: String,
    /// (path, GET, POST).
    pub endpoints: Vec<(String, bool, bool)>,
    pub params: Vec<Entry>,
}

/// What an oid stands for. Why: the server routes a value, a set or a command by its kind.
#[derive(Clone, Debug)]
pub enum Item {
    /// A registry parameter (a param).
    Param(Entry),
    /// A GET endpoint (a read-only STRING param).
    Get(String),
    /// A POST endpoint (a command).
    Post(String),
    /// An action parameter (a command).
    Action(Entry),
}

/// The device of one slot: its oids. Why: the server answers each slot from it.
#[derive(Clone, Debug)]
pub struct Device {
    pub slot: u16,
    pub module: Module,
    pub params: BTreeMap<String, Item>,
    pub commands: BTreeMap<String, Item>,
    /// Registry path → oid (for the push updates).
    pub by_path: BTreeMap<String, String>,
}

/// Gives the FNV-1a hash of a text. Why: a cut oid keeps a short hash, so that two long names stay different.
fn hash(s: &str) -> u32 {
    // FNV-1a: the same on each build and each machine.
    s.bytes().fold(0x811c9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x01000193))
}

/// Gives a simple oid from any text: letters, digits, underscores, a letter first, max. 31 characters.
///
/// Why: ST 2138-A allows only simple oids, and the Tap's paths have '/' and '-'.
pub fn simple_oid(text: &str) -> String {
    let mut s: String = text.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    while s.contains("__") {
        s = s.replace("__", "_");
    }
    let mut s = s.trim_matches('_').to_string();
    if !s.starts_with(|c: char| c.is_ascii_alphabetic()) {
        s = format!("n{s}");
    }
    if s.len() > 31 {
        let tail = format!("_{:06x}", hash(text) & 0xffffff);
        s.truncate(31 - tail.len());
        s = format!("{}{tail}", s.trim_end_matches('_'));
    }
    s
}

/// Tells if a text is a simple oid. Why: the tester checks each oid of a model.
pub fn is_simple_oid(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b.len() <= 31 && b[0].is_ascii_alphabetic() && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

/// Gives the name of an endpoint ("/api/faders/meters" → "faders_meters"), or None for a prefix (it needs an id).
///
/// Why: get_<name> and post_<name> are made from it.
fn endpoint_name(path: &str) -> Option<String> {
    if path.ends_with('/') {
        return None;
    }
    Some(path.trim_start_matches('/').trim_start_matches("api/").to_string())
}

/// Gives `want`, or `want` with a number, so that it is in neither map. Why: two paths can make the same oid.
fn unique(map: &BTreeMap<String, Item>, other: &BTreeMap<String, Item>, want: String) -> String {
    if !map.contains_key(&want) && !other.contains_key(&want) && want != "product" {
        return want;
    }
    (2..).map(|n| simple_oid(&format!("{want}_{n}"))).find(|o| !map.contains_key(o) && !other.contains_key(o)).unwrap()
}

impl Device {
    /// Makes the device of a module in a slot: its params, commands and path map.
    ///
    /// Why: tap.rs makes one for each module, each 2 s at most.
    pub fn new(slot: u16, module: Module) -> Device {
        let mut params = BTreeMap::new();
        let mut commands = BTreeMap::new();
        let mut by_path = BTreeMap::new();
        for e in &module.params {
            let want = simple_oid(&e.param.path);
            if e.param.kind == Kind::Action {
                let oid = unique(&commands, &params, want);
                by_path.insert(e.param.path.clone(), oid.clone());
                commands.insert(oid, Item::Action(e.clone()));
            } else {
                let oid = unique(&params, &commands, want);
                by_path.insert(e.param.path.clone(), oid.clone());
                params.insert(oid, Item::Param(e.clone()));
            }
        }
        for (path, get, post) in &module.endpoints {
            let Some(name) = endpoint_name(path) else { continue };
            if *get {
                let oid = unique(&params, &commands, simple_oid(&format!("get_{name}")));
                params.insert(oid, Item::Get(path.clone()));
            }
            if *post {
                let oid = unique(&commands, &params, simple_oid(&format!("post_{name}")));
                commands.insert(oid, Item::Post(path.clone()));
            }
        }
        Device { slot, module, params, commands, by_path }
    }

    /// Gives the number of endpoints that are prefixes (they need an id, so they are not in the model).
    ///
    /// Why: the status says how many endpoints the model leaves out.
    pub fn prefixes(&self) -> usize {
        self.module.endpoints.iter().filter(|e| e.0.ends_with('/')).count()
    }

    /// Gives the value of the product struct. Why: /value/product and the model both give it.
    pub fn product_value(&self) -> Value {
        let m = &self.module;
        json!({"struct_value": {"fields": {
            "name": {"string_value": format!("WBS {}", m.name.to_uppercase())},
            "vendor": {"string_value": "Ward-Beck Systems"},
            "version": {"string_value": m.version},
            "serial_number": {"string_value": format!("{}-{}", m.host, m.name)},
            "st2138_sdk": {"string_value": SDK},
            "st2138_sdk_version": {"string_value": format!("{} ({SPEC})", m.version)},
        }}})
    }

    /// Gives the descriptor of the product struct. Why: ST 2138-A requires it in each model.
    fn product(&self) -> Value {
        let sub = |en: &str| json!({"type": "STRING", "read_only": true, "name": {"display_strings": {"en": en}}});
        json!({
            "type": "STRUCT", "read_only": true, "minimal_set": true,
            "name": {"display_strings": {"en": "Product"}},
            "value": self.product_value(),
            "params": {
                "name": sub("Name"), "vendor": sub("Vendor"), "version": sub("Version"), "serial_number": sub("Serial number"),
                "st2138_sdk": sub("ST 2138 SDK"), "st2138_sdk_version": sub("ST 2138 SDK version"),
            }
        })
    }

    /// Gives the shared constraints (device.constraints). Why: each bool param refers to on_off.
    pub fn constraints() -> Value {
        json!({"on_off": {"type": "INT_CHOICE", "int32_choice": {"choices": [
            {"value": 0, "name": {"display_strings": {"en": "Off"}}},
            {"value": 1, "name": {"display_strings": {"en": "On"}}},
        ]}}})
    }

    /// Gives a param's descriptor. `with_value` adds its value (a registry parameter's, as last read).
    ///
    /// Why: /param, /param-info and the model use it.
    pub fn param(&self, oid: &str, with_value: bool) -> Option<Value> {
        if oid == "product" {
            return Some(self.product());
        }
        match self.params.get(oid)? {
            Item::Param(e) => Some(param_descriptor(e, with_value)),
            Item::Get(path) => Some(json!({
                "type": "STRING", "read_only": true, "stateless": true, "access_scope": "st2138:op",
                "name": {"display_strings": {"en": format!("GET {path}")}},
                "help": {"display_strings": {"en": "What the Tap answers on this path, as JSON text (read when asked)"}},
                "client_hints": {"wbs_path": path, "wbs_method": "GET"},
            })),
            _ => None,
        }
    }

    /// Gives a command's descriptor. Why: the model and /param of a command use it.
    pub fn command(&self, oid: &str) -> Option<Value> {
        match self.commands.get(oid)? {
            Item::Post(path) => Some(json!({
                "type": "STRING", "response": true, "access_scope": "st2138:adm",
                "name": {"display_strings": {"en": format!("POST {path}")}},
                "help": {"display_strings": {"en": "A JSON body to this path of the Tap; responds with what it answered"}},
                "client_hints": {"wbs_path": path, "wbs_method": "POST"},
            })),
            Item::Action(e) => Some(json!({
                "type": "EMPTY", "response": false, "access_scope": "st2138:op",
                "name": {"display_strings": {"en": e.param.label}},
                "client_hints": hints(e),
            })),
            _ => None,
        }
    }

    /// Gives the device model at a detail level (FULL / MINIMAL / SUBSCRIPTIONS / COMMANDS / NONE).
    ///
    /// Why: GET /{slot} answers with it, by the Detail-Level header.
    pub fn json(&self, detail: &str) -> Value {
        let mut d = Map::new();
        d.insert("slot".into(), json!(self.slot));
        d.insert("detail_level".into(), json!(detail));
        d.insert("multi_set_enabled".into(), json!(true));
        d.insert("subscriptions".into(), json!(false));
        d.insert("access_scopes".into(), json!(SCOPES));
        d.insert("default_scope".into(), json!(DEFAULT_SCOPE));
        d.insert("constraints".into(), Device::constraints());
        if matches!(detail, "FULL" | "MINIMAL" | "SUBSCRIPTIONS") {
            let mut p = Map::new();
            p.insert("product".into(), self.product());
            if detail == "FULL" {
                for oid in self.params.keys() {
                    if let Some(v) = self.param(oid, true) {
                        p.insert(oid.clone(), v);
                    }
                }
            }
            d.insert("params".into(), Value::Object(p));
        }
        if matches!(detail, "FULL" | "COMMANDS") && !self.commands.is_empty() {
            let c: Map<String, Value> = self.commands.keys().filter_map(|o| Some((o.clone(), self.command(o)?))).collect();
            d.insert("commands".into(), Value::Object(c));
        }
        Value::Object(d)
    }

    /// Gives each top-level param oid, product first. Why: the tester and /param-info walk the params in order.
    pub fn param_oids(&self) -> Vec<String> {
        std::iter::once("product".to_string()).chain(self.params.keys().cloned()).collect()
    }
}

/// Gives the client_hints of a parameter: wbs_path, unit, on_air. Why: a client can show the Tap's own path and unit.
fn hints(e: &Entry) -> Value {
    let mut h = Map::new();
    h.insert("wbs_path".into(), json!(e.param.path));
    if let Kind::Number { unit, .. } = &e.param.kind {
        if !unit.is_empty() {
            h.insert("unit".into(), json!(unit));
        }
    }
    if e.param.on_air {
        h.insert("on_air".into(), json!("true"));
    }
    Value::Object(h)
}

/// Tells if a number fits an INT32: whole steps and whole bounds in range. Why: an INT32 is better than a FLOAT32 there.
fn whole(kind: &Kind) -> bool {
    match kind {
        Kind::Number { min, max, step, .. } => *step >= 1.0 && min.fract() == 0.0 && max.fract() == 0.0 && *min >= i32::MIN as f64 && *max <= i32::MAX as f64,
        _ => false,
    }
}

/// Gives the Catena type of a parameter kind. Why: the descriptor and the value checks use it.
pub fn type_of(kind: &Kind) -> &'static str {
    match kind {
        Kind::Bool => "INT32",
        Kind::Number { .. } if whole(kind) => "INT32",
        Kind::Number { .. } => "FLOAT32",
        Kind::Enum(_) | Kind::Text => "STRING",
        Kind::Action => "EMPTY",
    }
}

/// Gives the number as an f32 would hold it. Why: a FLOAT32 range must not change when a client reads it.
fn f32ok(n: f64) -> f64 {
    n.clamp(-3.4028234663852886e38, 3.4028234663852886e38)
}

/// Gives the descriptor of a registry parameter: type, access, constraint, hints and, if asked, its value.
///
/// Why: Device::param builds the params from it.
fn param_descriptor(e: &Entry, with_value: bool) -> Value {
    let p = &e.param;
    let mut d = Map::new();
    d.insert("type".into(), json!(type_of(&p.kind)));
    d.insert("name".into(), json!({"display_strings": {"en": p.label}}));
    match &p.kind {
        Kind::Bool => {
            d.insert("constraint".into(), json!({"ref_oid": "on_off"}));
        }
        Kind::Number { min, max, step, .. } if whole(&p.kind) => {
            let mut r = json!({"min_value": *min as i32, "max_value": *max as i32});
            if *step >= 1.0 {
                r["step"] = json!(step.round() as i32);
            }
            d.insert("constraint".into(), json!({"type": "INT_RANGE", "int32_range": r}));
        }
        Kind::Number { min, max, step, .. } => {
            let mut r = json!({"min_value": f32ok(*min), "max_value": f32ok(*max)});
            if *step > 0.0 {
                r["step"] = json!(step);
            }
            d.insert("constraint".into(), json!({"type": "FLOAT_RANGE", "float_range": r}));
            d.insert("precision".into(), json!(if *step > 0.0 { (-step.log10()).ceil().clamp(0.0, 6.0) as i64 } else { 2 }));
        }
        Kind::Enum(opts) => {
            d.insert("constraint".into(), json!({"type": "STRING_CHOICE", "string_choice": {"choices": opts, "strict": true}}));
        }
        _ => {}
    }
    if p.set.is_none() {
        d.insert("read_only".into(), json!(true));
    } else {
        d.insert("access_scope".into(), json!("st2138:op"));
    }
    d.insert("client_hints".into(), hints(e));
    if with_value {
        if let Some(v) = to_catena(&p.kind, &e.value) {
            d.insert("value".into(), v);
        }
    }
    Value::Object(d)
}

/// Gives a Tap value as a Catena value (None: not read yet, or nothing to show).
///
/// Why: /value, the model and the /connect push give Catena values.
pub fn to_catena(kind: &Kind, v: &Value) -> Option<Value> {
    if v.is_null() {
        return None;
    }
    Some(match kind {
        Kind::Bool => json!({"int32_value": wbs_pyshim::truthy(v) as i32}),
        Kind::Number { min, max, .. } => {
            let n = v.as_f64().or_else(|| v.as_bool().map(|b| b as u8 as f64))?;
            if !n.is_finite() {
                return None;
            }
            if whole(kind) {
                json!({"int32_value": n.round().clamp(*min, *max) as i32})
            } else {
                json!({"float32_value": f32ok(n)})
            }
        }
        Kind::Enum(_) | Kind::Text => json!({"string_value": v.as_str().map(String::from).unwrap_or_else(|| v.to_string())}),
        Kind::Action => return None,
    })
}

/// Gives a Catena value as the Tap takes it, after a check against the type and the constraint.
///
/// Why: a PUT must not give a parameter a value that it cannot take.
pub fn from_catena(kind: &Kind, v: &Value) -> Result<Value, String> {
    let o = v.as_object().filter(|o| o.len() == 1).ok_or("a value is one of int32_value, float32_value, string_value …")?;
    let (k, x) = o.iter().next().unwrap();
    let num = || x.as_f64().filter(|n| n.is_finite());
    match kind {
        Kind::Bool => match (k.as_str(), x.as_i64()) {
            ("int32_value", Some(n @ (0 | 1))) => Ok(json!(n == 1)),
            ("int32_value", _) => Err("on_off: 0 or 1".into()),
            _ => Err("INT32 wanted (int32_value)".into()),
        },
        Kind::Number { min, max, .. } => {
            let n = match (k.as_str(), whole(kind)) {
                ("int32_value", true) => x.as_i64().map(|n| n as f64).ok_or("int32_value: a whole number")?,
                ("float32_value", false) => num().ok_or("float32_value: a number")?,
                (_, true) => return Err("INT32 wanted (int32_value)".into()),
                (_, false) => return Err("FLOAT32 wanted (float32_value)".into()),
            };
            if n < *min || n > *max {
                return Err(format!("out of range {min} … {max}"));
            }
            Ok(json!(n))
        }
        Kind::Enum(opts) => {
            let s = x.as_str().filter(|_| k == "string_value").ok_or("STRING wanted (string_value)")?;
            if !opts.iter().any(|o| o == s) {
                return Err(format!("one of {}", opts.join(", ")));
            }
            Ok(json!(s))
        }
        Kind::Text => Ok(json!(x.as_str().filter(|_| k == "string_value").ok_or("STRING wanted (string_value)")?)),
        Kind::Action => Ok(Value::Null),
    }
}

/// Gives the type of a Catena value ("int32_value" → INT32 …). Why: the tester checks each value against its param's type.
pub fn value_type(v: &Value) -> Option<&'static str> {
    let k = v.as_object().filter(|o| o.len() == 1)?.keys().next()?.as_str();
    Some(match k {
        "undefined_value" => "UNDEFINED",
        "empty_value" => "EMPTY",
        "int32_value" => "INT32",
        "float32_value" => "FLOAT32",
        "string_value" => "STRING",
        "struct_value" => "STRUCT",
        "struct_variant_value" => "STRUCT_VARIANT",
        "int32_array_values" => "INT32_ARRAY",
        "float32_array_values" => "FLOAT32_ARRAY",
        "string_array_values" => "STRING_ARRAY",
        "struct_array_values" => "STRUCT_ARRAY",
        "struct_variant_array_values" => "STRUCT_VARIANT_ARRAY",
        "data_value" => "DATA",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wbs_plugin::params::Param;

    fn entry(p: Param, v: Value) -> Entry {
        Entry { param: p, value: v, rev: 1 }
    }

    fn module() -> Module {
        Module {
            name: "faders".into(),
            host: "studio".into(),
            version: "2.0.0".into(),
            endpoints: vec![("/api/faders".into(), true, true), ("/api/faders/meters".into(), true, false), ("/api/faders/ch/".into(), false, true)],
            params: vec![
                entry(Param::number("faders", "faders/3/level", "FADERS 3 · LEVEL", -90.0, 10.0, "dB", 0.5).write("/api/faders", "{\"level\": $v}"), json!(-6.5)),
                entry(Param::boolean("faders", "faders/3/on", "FADERS 3 · ON").write("/api/faders", "{\"on\": $v}").on_air(), json!(true)),
                entry(Param::number("faders", "faders/bank", "BANK", 1.0, 4.0, "", 1.0), json!(2)),
                entry(Param::options("faders", "faders/mode", "MODE", &["VCA", "DCA"]).write("/api/faders", "{\"mode\": $v}"), json!("VCA")),
                entry(Param::action("faders", "faders/reset", "RESET").write("/api/faders", "{\"reset\": true}"), Value::Null),
            ],
        }
    }

    #[test]
    fn oids_are_simple() {
        assert_eq!(simple_oid("faders/3/level"), "faders_3_level");
        assert_eq!(simple_oid("3/level"), "n3_level");
        let long = simple_oid("receivers/rx16/some/very/long/parameter/path/here");
        assert!(is_simple_oid(&long) && long.len() == 31, "{long}");
        assert_ne!(long, simple_oid("receivers/rx16/some/very/long/parameter/path/there"));
    }

    #[test]
    fn device_model() {
        let d = Device::new(3, module());
        let m = d.json("FULL");
        assert_eq!(m["slot"], 3);
        assert_eq!(m["default_scope"], "st2138:mon");
        let p = &m["params"];
        assert_eq!(p["product"]["type"], "STRUCT");
        assert_eq!(p["product"]["read_only"], true);
        for k in ["name", "vendor", "version", "serial_number", "st2138_sdk", "st2138_sdk_version"] {
            assert_eq!(p["product"]["params"][k]["type"], "STRING");
            assert!(p["product"]["value"]["struct_value"]["fields"][k]["string_value"].is_string());
        }
        assert_eq!(p["faders_3_level"]["type"], "FLOAT32");
        assert_eq!(p["faders_3_level"]["value"], json!({"float32_value": -6.5}));
        assert_eq!(p["faders_3_level"]["constraint"]["float_range"]["min_value"], -90.0);
        assert_eq!(p["faders_3_on"]["value"], json!({"int32_value": 1}));
        assert_eq!(p["faders_3_on"]["constraint"]["ref_oid"], "on_off");
        assert_eq!(p["faders_bank"]["type"], "INT32");
        assert_eq!(p["faders_bank"]["read_only"], true);
        assert_eq!(p["faders_mode"]["constraint"]["string_choice"]["choices"], json!(["VCA", "DCA"]));
        assert_eq!(p["get_faders_meters"]["read_only"], true);
        assert!(p["get_faders_meters"].get("value").is_none());
        let c = &m["commands"];
        assert_eq!(c["post_faders"]["response"], true);
        assert_eq!(c["faders_reset"]["type"], "EMPTY");
        assert!(c.get("post_faders_ch").is_none(), "a prefix needs an id");
        assert_eq!(d.prefixes(), 1);
        assert!(d.json("MINIMAL")["params"].as_object().unwrap().len() == 1);
        assert!(d.json("NONE").get("params").is_none());
        assert!(d.json("COMMANDS").get("params").is_none() && d.json("COMMANDS").get("commands").is_some());
        for k in p.as_object().unwrap().keys().chain(c.as_object().unwrap().keys()) {
            assert!(is_simple_oid(k), "{k}");
        }
    }

    #[test]
    fn values_both_ways() {
        let num = Kind::Number { min: -90.0, max: 10.0, unit: "dB", step: 0.5 };
        assert_eq!(from_catena(&num, &json!({"float32_value": -3.0})), Ok(json!(-3.0)));
        assert!(from_catena(&num, &json!({"float32_value": 30.0})).is_err());
        assert!(from_catena(&num, &json!({"int32_value": 3})).is_err());
        assert_eq!(from_catena(&Kind::Bool, &json!({"int32_value": 1})), Ok(json!(true)));
        assert!(from_catena(&Kind::Bool, &json!({"int32_value": 2})).is_err());
        let e = Kind::Enum(vec!["A".into(), "B".into()]);
        assert!(from_catena(&e, &json!({"string_value": "C"})).is_err());
        assert_eq!(to_catena(&Kind::Text, &json!(5)), Some(json!({"string_value": "5"})));
        assert_eq!(value_type(&json!({"string_value": "x"})), Some("STRING"));
    }
}
