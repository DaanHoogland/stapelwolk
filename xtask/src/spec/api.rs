// SPDX-License-Identifier: Apache-2.0

//! API commands (`@APICommand` classes with their `@Parameter` fields, including inherited
//! ones) and response objects (`@SerializedName` / `@Param` fields).

use serde_json::{Value, json};

use super::index::Index;
use super::java::Kind;
use super::objnames::ObjectNames;

const BASE_ASYNC_CMD: &str = "org.apache.cloudstack.api.BaseAsyncCmd";
const BASE_RESPONSE: &str = "org.apache.cloudstack.api.BaseResponse";

/// `objectNames` lists the object names set in the command class itself (see `objnames`).
pub fn commands(ix: &Index, names: &ObjectNames) -> Vec<Value> {
    let mut out: Vec<(String, String, Value)> = Vec::new();
    for c in ix.classes() {
        let Some(a) = c.annotations.iter().find(|a| a.name == "APICommand") else {
            continue;
        };
        let mut annotation = ix.annotation(a, &c.binary_name);
        let name = match annotation.remove("name") {
            Some(Value::String(n)) => n,
            other => {
                eprintln!("warning: {}: unresolved @APICommand name {other:?}", c.binary_name);
                continue;
            }
        };
        let ancestors = ix.ancestors(&c.binary_name);

        // In the order Java processes them (`ReflectUtil.getAllFieldsForClass`): the class's
        // own fields first, then each ancestor's. A parameter redeclared in a subclass is
        // listed once, as the subclass declares it.
        let mut params: Vec<Value> = Vec::new();
        for owner in std::iter::once(&c.binary_name).chain(ancestors.iter()) {
            let Some(oc) = ix.class(owner) else { continue };
            for f in &oc.fields {
                let Some(pa) = f.annotation("Parameter") else { continue };
                let mut p = ix.annotation(pa, owner);
                let pname = match p.remove("name") {
                    Some(Value::String(n)) => n,
                    _ => f.name.clone(),
                };
                if params.iter().any(|q| q["name"] == pname.as_str()) {
                    continue;
                }
                params.push(
                    json!({ "name": pname, "field": f.name, "javaType": f.ty, "declaredIn": owner, "annotation": p }),
                );
            }
        }

        let value = json!({
            "name": name,
            "class": c.binary_name,
            "async": ancestors.iter().any(|a| a == BASE_ASYNC_CMD),
            "abstract": c.modifiers.iter().any(|m| m == "abstract"),
            "annotation": annotation,
            "objectNames": names.for_class(&c.binary_name),
            "params": params,
        });
        out.push((name, c.binary_name.clone(), value));
    }
    out.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    out.into_iter().map(|(_, _, v)| v).collect()
}

/// `objectNames` lists the object names set on objects declared with the class's type.
pub fn responses(ix: &Index, names: &ObjectNames) -> Vec<Value> {
    let mut out: Vec<(String, Value)> = Vec::new();
    for c in ix.classes() {
        if c.kind == Kind::Annotation {
            continue;
        }
        let ancestors = ix.ancestors(&c.binary_name);
        let annotated = c
            .fields
            .iter()
            .any(|f| f.annotation("SerializedName").is_some() && f.annotation("Param").is_some());
        if !(c.binary_name == BASE_RESPONSE || ancestors.iter().any(|a| a == BASE_RESPONSE) || annotated) {
            continue;
        }
        let fields: Vec<Value> = c
            .fields
            .iter()
            // Gson serializes every field that is neither static nor transient, under its
            // `@SerializedName` or, without one, under the Java field name.
            .filter(|f| !f.has("static") && !f.has("transient"))
            .map(|f| {
                let sn = f.annotation("SerializedName");
                let name = sn
                    .and_then(|sn| sn.args.iter().find(|(k, _)| k == "value"))
                    .map_or_else(|| Value::String(f.name.clone()), |(_, e)| ix.value(e, &c.binary_name));
                let param = f
                    .annotation("Param")
                    .map(|p| Value::Object(ix.annotation(p, &c.binary_name)));
                let mut field = json!({ "name": name, "field": f.name, "javaType": f.ty, "param": param });
                if sn.is_none() {
                    field["implicitName"] = Value::Bool(true);
                }
                field
            })
            .collect();
        out.push((
            c.binary_name.clone(),
            json!({
                "class": c.binary_name,
                "extends": ancestors.first(),
                "objectNames": names.for_type(&c.binary_name),
                "fields": fields,
            }),
        ));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|(_, v)| v).collect()
}
