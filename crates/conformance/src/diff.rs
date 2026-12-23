// SPDX-License-Identifier: Apache-2.0

//! Structural differences between two normalised bodies.

use std::fmt;

use serde_json::Value;

use crate::normalise::Body;

/// One difference, at a JSON path such as `listzonesresponse.zone[0].name`. The fields are
/// the path and the expected and actual values or texts.
#[allow(missing_docs)]
#[derive(Debug, Clone, PartialEq)]
pub enum Difference {
    /// In the expected body only.
    Missing { path: String, expected: Value },
    /// In the actual body only.
    Extra { path: String, actual: Value },
    /// Present in both with different values.
    Changed {
        path: String,
        expected: Value,
        actual: Value,
    },
    /// Same keys, different order.
    KeyOrder {
        path: String,
        expected: Vec<String>,
        actual: Vec<String>,
    },
    /// A text body differs; the first differing line is shown.
    Text {
        line: usize,
        expected: String,
        actual: String,
    },
    /// One body is JSON and the other is not.
    Kind { expected: String, actual: String },
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Difference::Missing { path, expected } => write!(f, "missing {path} (expected {expected})"),
            Difference::Extra { path, actual } => write!(f, "extra {path} = {actual}"),
            Difference::Changed { path, expected, actual } => write!(f, "{path}: expected {expected}, got {actual}"),
            Difference::KeyOrder { path, expected, actual } => {
                write!(
                    f,
                    "key order at {}: expected {expected:?}, got {actual:?}",
                    or_root(path)
                )
            }
            Difference::Text { line, expected, actual } => {
                write!(f, "line {line}: expected {expected:?}, got {actual:?}")
            }
            Difference::Kind { expected, actual } => write!(f, "expected a {expected} body, got {actual}"),
        }
    }
}

fn or_root(path: &str) -> &str {
    if path.is_empty() { "<root>" } else { path }
}

/// The differences between `expected` and `actual`.
pub fn bodies(expected: &Body, actual: &Body) -> Vec<Difference> {
    match (expected, actual) {
        (Body::Json(e), Body::Json(a)) => {
            let mut out = Vec::new();
            values("", e, a, &mut out);
            out
        }
        (Body::Text(e), Body::Text(a)) => text(e, a).into_iter().collect(),
        (Body::Json(_), Body::Text(_)) => vec![Difference::Kind {
            expected: "JSON".into(),
            actual: "text".into(),
        }],
        (Body::Text(_), Body::Json(_)) => vec![Difference::Kind {
            expected: "text".into(),
            actual: "JSON".into(),
        }],
    }
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

fn values(path: &str, e: &Value, a: &Value, out: &mut Vec<Difference>) {
    match (e, a) {
        (Value::Object(em), Value::Object(am)) => {
            for (k, ev) in em {
                match am.get(k) {
                    Some(av) => values(&join(path, k), ev, av, out),
                    None => out.push(Difference::Missing {
                        path: join(path, k),
                        expected: ev.clone(),
                    }),
                }
            }
            for (k, av) in am {
                if !em.contains_key(k) {
                    out.push(Difference::Extra {
                        path: join(path, k),
                        actual: av.clone(),
                    });
                }
            }
            let common_e: Vec<String> = em.keys().filter(|k| am.contains_key(*k)).cloned().collect();
            let common_a: Vec<String> = am.keys().filter(|k| em.contains_key(*k)).cloned().collect();
            if common_e != common_a {
                out.push(Difference::KeyOrder {
                    path: path.to_string(),
                    expected: common_e,
                    actual: common_a,
                });
            }
        }
        (Value::Array(ea), Value::Array(aa)) => {
            for (i, (ev, av)) in ea.iter().zip(aa).enumerate() {
                values(&format!("{path}[{i}]"), ev, av, out);
            }
            for (i, ev) in ea.iter().enumerate().skip(aa.len()) {
                out.push(Difference::Missing {
                    path: format!("{path}[{i}]"),
                    expected: ev.clone(),
                });
            }
            for (i, av) in aa.iter().enumerate().skip(ea.len()) {
                out.push(Difference::Extra {
                    path: format!("{path}[{i}]"),
                    actual: av.clone(),
                });
            }
        }
        _ if e != a => out.push(Difference::Changed {
            path: path.to_string(),
            expected: e.clone(),
            actual: a.clone(),
        }),
        _ => {}
    }
}

fn text(e: &str, a: &str) -> Option<Difference> {
    if e == a {
        return None;
    }
    let (el, al): (Vec<&str>, Vec<&str>) = (e.lines().collect(), a.lines().collect());
    let line = el
        .iter()
        .zip(&al)
        .position(|(x, y)| x != y)
        .unwrap_or(el.len().min(al.len()));
    Some(Difference::Text {
        line: line + 1,
        expected: el.get(line).copied().unwrap_or("<end>").to_string(),
        actual: al.get(line).copied().unwrap_or("<end>").to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalise::Placeholders;

    fn json(s: &str) -> Body {
        Placeholders::default().body(s)
    }

    #[test]
    fn reports_paths_values_and_key_order() {
        let e = json(r#"{"r":{"count":1,"zone":[{"id":"a","name":"z1"}]}}"#);
        let a = json(r#"{"r":{"zone":[{"name":"z2","id":"a","extra":true}],"count":1}}"#);
        let d: Vec<String> = bodies(&e, &a).iter().map(ToString::to_string).collect();
        assert_eq!(
            d,
            [
                r#"r.zone[0].name: expected "z1", got "z2""#,
                "extra r.zone[0].extra = true",
                r#"key order at r.zone[0]: expected ["id", "name"], got ["name", "id"]"#,
                r#"key order at r: expected ["count", "zone"], got ["zone", "count"]"#,
            ]
        );
        assert!(bodies(&e, &e).is_empty());
    }

    #[test]
    fn text_bodies() {
        let d = bodies(&Body::Text("a\nb".into()), &Body::Text("a\nc".into()));
        assert_eq!(d[0].to_string(), r#"line 2: expected "b", got "c""#);
    }
}
