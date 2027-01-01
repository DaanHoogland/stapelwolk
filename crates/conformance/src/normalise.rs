// SPDX-License-Identifier: Apache-2.0

//! Normalising responses so that two runs, or two servers, can be compared.
//!
//! Values that legitimately differ are replaced with placeholders:
//!
//! - UUIDs become `<uuid-1>`, `<uuid-2>`, ... in order of first appearance within a scenario
//!   run, so references between responses stay visible (the same UUID gets the same
//!   placeholder in every step);
//! - dates as CloudStack writes them (`2026-12-23T21:34:25+0100`) become `<date>`;
//! - values of credential fields (API and secret keys, passwords, tokens) become
//!   `<redacted>`, so recordings never hold credentials;
//! - values that describe the reference's environment (local paths) become `<env>`.
//!
//! JSON bodies are parsed with their key order kept, so key order can be compared too.
//! Other bodies (XML, error pages) are compared as text after the same replacements.

use std::collections::HashMap;

use serde_json::Value;

/// A normalised body.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    /// Parsed JSON, key order kept.
    Json(Value),
    /// Anything else, as text.
    Text(String),
}

/// Placeholder assignments, shared by the steps of one scenario run.
#[derive(Debug, Default)]
pub struct Placeholders {
    uuids: HashMap<String, usize>,
}

impl Placeholders {
    /// Normalises a body. JSON is detected by parsing, not by content type, since CloudStack
    /// sometimes sends JSON with a text content type.
    pub fn body(&mut self, text: &str) -> Body {
        match serde_json::from_str::<Value>(text) {
            Ok(v) => Body::Json(self.value(v)),
            Err(_) => Body::Text(self.text(&mask_xml(text))),
        }
    }

    fn value(&mut self, v: Value) -> Value {
        match v {
            Value::String(s) => Value::String(self.text(&s)),
            Value::Array(items) => Value::Array(items.into_iter().map(|i| self.value(i)).collect()),
            Value::Object(map) => Value::Object(
                map.into_iter()
                    .map(|(k, v)| match (mask(&k), &v) {
                        (Some(m), Value::String(_)) => (k, Value::String(m.into())),
                        _ => (k, self.value(v)),
                    })
                    .collect(),
            ),
            other => other,
        }
    }

    /// Replaces UUIDs and dates in free text.
    pub fn text(&mut self, s: &str) -> String {
        let b = s.as_bytes();
        let mut out = String::with_capacity(s.len());
        let mut i = 0;
        while i < b.len() {
            if let Some(len) = uuid_at(b, i) {
                let next = self.uuids.len() + 1;
                let n = *self.uuids.entry(s[i..i + len].to_ascii_lowercase()).or_insert(next);
                out.push_str(&format!("<uuid-{n}>"));
                i += len;
            } else if let Some(len) = date_at(b, i) {
                out.push_str("<date>");
                i += len;
            } else {
                let ch = s[i..].chars().next().unwrap_or('\0');
                out.push(ch);
                i += ch.len_utf8().max(1);
            }
        }
        out
    }
}

/// Credential fields, matched as substrings of the lowercased field name.
const SECRETS: &[&str] = &[
    "apikey",
    "secretkey",
    "password",
    "privatekey",
    "secret",
    "token",
    "sessionkey",
];
/// Fields that describe the reference's environment rather than CloudStack's behaviour: a
/// local path, and the version of the reference build (Stapelwolk reports the release it
/// targets).
const ENVIRONMENT: &[&str] = &["extensionspath", "cloudstackversion"];

/// Applies only the masks (credentials and environment) to an already normalised body, so
/// that recordings made before a mask was added still compare.
pub fn mask_body(body: Body) -> Body {
    fn masked(v: Value) -> Value {
        match v {
            Value::Array(items) => Value::Array(items.into_iter().map(masked).collect()),
            Value::Object(map) => Value::Object(
                map.into_iter()
                    .map(|(k, v)| match (mask(&k), &v) {
                        (Some(m), Value::String(_)) => (k, Value::String(m.into())),
                        _ => (k, masked(v)),
                    })
                    .collect(),
            ),
            other => other,
        }
    }
    match body {
        Body::Json(v) => Body::Json(masked(v)),
        Body::Text(t) => Body::Text(mask_xml(&t)),
    }
}

/// Fields whose names contain a credential word but whose values are not credentials:
/// `apikeyaccess` is `ENABLED`, `DISABLED` or `INHERIT`.
const NOT_SECRETS: &[&str] = &["apikeyaccess"];

/// The placeholder for a field's value, if it must not be recorded as is.
fn mask(field: &str) -> Option<&'static str> {
    let f = field.to_ascii_lowercase();
    if SECRETS.iter().any(|s| f.contains(s)) && !NOT_SECRETS.contains(&f.as_str()) {
        Some("<redacted>")
    } else if ENVIRONMENT.contains(&f.as_str()) {
        Some("<env>")
    } else {
        None
    }
}

/// Replaces the text of XML elements whose name is masked: `<apikey>x</apikey>` becomes
/// `<apikey><redacted></apikey>`.
fn mask_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>').map(|c| open + c) else {
            break;
        };
        let name = &rest[open + 1..close];
        out.push_str(&rest[..=close]);
        rest = &rest[close + 1..];
        let Some(m) = mask(name).filter(|_| !name.starts_with(['/', '?', '!']) && !name.contains(' ')) else {
            continue;
        };
        let end_tag = format!("</{name}>");
        if let Some(end) = rest.find(&end_tag) {
            out.push_str(m);
            rest = &rest[end..];
        }
    }
    out.push_str(rest);
    out
}

/// Length of a UUID (8-4-4-4-12 hex digits) starting at `i`, if there is one.
fn uuid_at(b: &[u8], i: usize) -> Option<usize> {
    if i > 0 && b[i - 1].is_ascii_hexdigit() {
        return None;
    }
    let mut j = i;
    for (g, len) in [8usize, 4, 4, 4, 12].iter().enumerate() {
        if g > 0 {
            if b.get(j) != Some(&b'-') {
                return None;
            }
            j += 1;
        }
        if j + len > b.len() || !b[j..j + len].iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        j += len;
    }
    if b.get(j).is_some_and(u8::is_ascii_hexdigit) {
        return None;
    }
    Some(j - i)
}

/// Length of a `yyyy-MM-ddTHH:mm:ss±hhmm` date starting at `i`, if there is one.
fn date_at(b: &[u8], i: usize) -> Option<usize> {
    const SHAPE: &[u8] = b"dddd-dd-ddTdd:dd:dd";
    if i + SHAPE.len() + 5 > b.len() {
        return None;
    }
    for (k, c) in SHAPE.iter().enumerate() {
        let actual = b[i + k];
        let ok = if *c == b'd' {
            actual.is_ascii_digit()
        } else {
            actual == *c
        };
        if !ok {
            return None;
        }
    }
    let zone = &b[i + SHAPE.len()..i + SHAPE.len() + 5];
    if (zone[0] == b'+' || zone[0] == b'-') && zone[1..].iter().all(u8::is_ascii_digit) {
        Some(SHAPE.len() + 5)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_get_stable_placeholders_and_dates_are_masked() {
        let mut p = Placeholders::default();
        let a = "9e3a5a5c-3d2b-4c1f-9a6e-1f2b3c4d5e6f";
        let b = "00000000-1111-2222-3333-444444444444";
        assert_eq!(p.text(&format!("{a} {b} {a}")), "<uuid-1> <uuid-2> <uuid-1>");
        assert_eq!(p.text(&format!("x{}x", a.to_uppercase())), "x<uuid-1>x");
        assert_eq!(p.text("created 2026-12-23T21:34:25+0100."), "created <date>.");
        assert_eq!(p.text("not-a-uuid 2026-12-23"), "not-a-uuid 2026-12-23");
    }

    #[test]
    fn json_keeps_key_order() {
        let mut p = Placeholders::default();
        let Body::Json(v) = p.body(r#"{"b":1,"a":"2026-01-01T00:00:00+0000"}"#) else {
            panic!()
        };
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["b", "a"]);
        assert_eq!(v["a"], "<date>");
        assert!(matches!(p.body("<xml/>"), Body::Text(_)));
    }

    #[test]
    fn credentials_and_environment_are_masked() {
        let mut p = Placeholders::default();
        let Body::Json(v) =
            p.body(r#"{"user":{"apikey":"abc","secretkey":"def","name":"n","extensionspath":"/home/x"}}"#)
        else {
            panic!()
        };
        assert_eq!(v["user"]["apikey"], "<redacted>");
        assert_eq!(v["user"]["secretkey"], "<redacted>");
        assert_eq!(mask("apikeyaccess"), None);
        assert_eq!(mask("ApiKey"), Some("<redacted>"));
        assert_eq!(v["user"]["name"], "n");
        assert_eq!(v["user"]["extensionspath"], "<env>");
        let Body::Text(t) =
            p.body("<user><apikey>abc</apikey><name>n</name><extensionspath>/x</extensionspath></user>")
        else {
            panic!()
        };
        assert_eq!(
            t,
            "<user><apikey><redacted></apikey><name>n</name><extensionspath><env></extensionspath></user>"
        );
    }
}
