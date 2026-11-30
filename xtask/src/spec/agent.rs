// SPDX-License-Identifier: Apache-2.0

//! The agent command catalogue: every subclass of `com.cloud.agent.api.Command` (answers
//! included) and every repository type reachable from their fields. On the wire each command is
//! a Gson object keyed by its binary class name, and its non-static, non-transient fields are
//! serialized by name (or by `@SerializedName`).

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::index::Index;
use super::java::{Class, Kind};

const COMMAND: &str = "com.cloud.agent.api.Command";
const ANSWER: &str = "com.cloud.agent.api.Answer";

/// Where CloudStack configures its agent Gson instance.
pub const GSON_HELPER: &str = "com.cloud.serializer.GsonHelper";

pub struct Catalogue {
    pub commands: Vec<Value>,
    pub types: Vec<Value>,
    /// The `registerTypeAdapter` calls in `GsonHelper`: types with custom serialization.
    pub adapters: Vec<Value>,
}

/// `gson_helper` is the source text of [`GSON_HELPER`]. Interfaces registered there are
/// serialized with the concrete class name, so all their implementations join the catalogue.
pub fn catalogue(ix: &Index, gson_helper: &str) -> Catalogue {
    let mut commands = Vec::new();
    let mut is_command = BTreeSet::new();
    let mut referenced = BTreeSet::new();

    let adapters = adapters(ix, gson_helper);
    let polymorphic: BTreeSet<String> = adapters
        .iter()
        .filter(|a| a["array"] == false)
        .filter_map(|a| a["class"].as_str())
        .filter(|b| ix.class(b).is_some_and(|c| c.kind == Kind::Interface))
        .map(str::to_string)
        .collect();
    for c in ix.classes() {
        if c.kind != Kind::Interface && ix.supertypes(&c.binary_name).iter().any(|s| polymorphic.contains(s)) {
            referenced.insert(c.binary_name.clone());
        }
    }

    let mut classes: Vec<&Class> = ix.classes().collect();
    classes.sort_by(|a, b| a.binary_name.cmp(&b.binary_name));
    for c in &classes {
        let ancestors = ix.ancestors(&c.binary_name);
        if c.binary_name != COMMAND && !ancestors.iter().any(|a| a == COMMAND) {
            continue;
        }
        let answer = c.binary_name == ANSWER || ancestors.iter().any(|a| a == ANSWER);
        is_command.insert(c.binary_name.clone());
        commands.push(json!({
            "class": c.binary_name,
            "kind": if answer { "answer" } else { "command" },
            "abstract": c.modifiers.iter().any(|m| m == "abstract"),
            "extends": ancestors.first(),
            "fields": fields(ix, c, &mut referenced),
        }));
    }

    // Close over the types the commands' fields refer to, and their supertypes.
    let mut types = Vec::new();
    let mut done = BTreeSet::new();
    while let Some(t) = referenced.pop_first() {
        if is_command.contains(&t) || !done.insert(t.clone()) {
            continue;
        }
        let Some(c) = ix.class(&t) else { continue };
        referenced.extend(ix.supertypes(&t));
        let kind = match c.kind {
            Kind::Interface => "interface",
            Kind::Enum => "enum",
            _ if c.modifiers.iter().any(|m| m == "abstract") => "abstract",
            _ => "class",
        };
        let interfaces: Vec<String> = c.implements.iter().filter_map(|i| ix.resolve(i, &t)).collect();
        types.push(json!({
            "class": t,
            "kind": kind,
            "polymorphic": polymorphic.contains(&t),
            "extends": ix.ancestors(&t).first(),
            "implements": interfaces,
            "fields": fields(ix, c, &mut referenced),
        }));
    }
    types.sort_by(|a, b| a["class"].as_str().cmp(&b["class"].as_str()));
    Catalogue {
        commands,
        types,
        adapters,
    }
}

/// Reads the `registerTypeAdapter(<type>, <adapter>)` calls from `GsonHelper`'s source.
fn adapters(ix: &Index, src: &str) -> Vec<Value> {
    const CALL: &str = "registerTypeAdapter(";
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(i) = rest.find(CALL) {
        rest = &rest[i + CALL.len()..];
        let (target, after) = split_arg(rest);
        let (adapter, _) = split_arg(after.get(1..).unwrap_or_default());
        let target = target.split_whitespace().collect::<Vec<_>>().join(" ");
        let class_name = target.strip_suffix(".class").map(|t| t.trim_end_matches("[]"));
        out.push(json!({
            "target": target,
            "class": class_name.and_then(|n| ix.resolve(n, GSON_HELPER)),
            "array": class_name.is_some() && target.ends_with("[].class"),
            "adapter": adapter.trim(),
        }));
    }
    out
}

/// Splits off one call argument: everything up to a `,` or `)` that is not nested.
fn split_arg(s: &str) -> (&str, &str) {
    let mut depth = 0i32;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' | '{' | '[' | '<' => depth += 1,
            ')' | '}' | ']' | '>' if depth > 0 => depth -= 1,
            ',' | ')' if depth == 0 => return (&s[..i], &s[i..]),
            _ => {}
        }
    }
    (s, "")
}

fn fields(ix: &Index, c: &Class, referenced: &mut BTreeSet<String>) -> Vec<Value> {
    if c.kind == Kind::Interface || c.kind == Kind::Enum {
        return Vec::new();
    }
    c.fields
        .iter()
        .filter(|f| !f.has("static") && !f.has("transient"))
        .map(|f| {
            let serialized = f
                .annotation("SerializedName")
                .and_then(|a| a.args.iter().find(|(k, _)| k == "value"))
                .map(|(_, e)| ix.value(e, &c.binary_name));
            let mut refs = Vec::new();
            for name in
                f.ty.split(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '$' || ch == '.'))
            {
                if let Some(b) = ix.resolve(name, &c.binary_name) {
                    referenced.insert(b.clone());
                    refs.push(b);
                }
            }
            json!({
                "name": serialized.unwrap_or_else(|| Value::String(f.name.clone())),
                "field": f.name,
                "javaType": f.ty,
                "types": refs,
            })
        })
        .collect()
}
