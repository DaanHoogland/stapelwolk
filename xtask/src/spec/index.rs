// SPDX-License-Identifier: Apache-2.0

//! An index over all parsed classes: resolves type names the way javac would (enclosing
//! classes, imports, same package, wildcard imports), walks supertypes, and evaluates
//! compile-time string constants such as `ApiConstants.ZONE_ID`.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use serde_json::{Map, Number, Value};

use super::java::{Annotation, Class, Expr, JavaFile, Kind};

/// `java.lang` types, which are never imported and must not resolve to a repository class
/// that happens to have the same simple name.
const JAVA_LANG: &[&str] = &[
    "Boolean",
    "Byte",
    "Character",
    "Class",
    "Double",
    "Enum",
    "Exception",
    "Float",
    "Integer",
    "Iterable",
    "Long",
    "Number",
    "Object",
    "Override",
    "Runnable",
    "RuntimeException",
    "Short",
    "String",
    "Throwable",
    "Void",
];

pub struct Index {
    files: Vec<JavaFile>,
    by_binary: HashMap<String, (usize, usize)>,
    by_canonical: HashMap<String, String>,
    by_simple: HashMap<String, Vec<String>>,
    cache: RefCell<HashMap<(String, String), Option<String>>>,
}

impl Index {
    pub fn new(files: Vec<JavaFile>) -> Self {
        let mut ix = Index {
            files,
            by_binary: HashMap::new(),
            by_canonical: HashMap::new(),
            by_simple: HashMap::new(),
            cache: RefCell::default(),
        };
        for (fi, f) in ix.files.iter().enumerate() {
            for (ci, c) in f.classes.iter().enumerate() {
                ix.by_binary.insert(c.binary_name.clone(), (fi, ci));
                ix.by_canonical
                    .insert(c.binary_name.replace('$', "."), c.binary_name.clone());
                ix.by_simple
                    .entry(c.name.clone())
                    .or_default()
                    .push(c.binary_name.clone());
            }
        }
        for v in ix.by_simple.values_mut() {
            v.sort();
            v.dedup();
        }
        ix
    }

    pub fn classes(&self) -> impl Iterator<Item = &Class> {
        self.files.iter().flat_map(|f| f.classes.iter())
    }

    pub fn class(&self, binary: &str) -> Option<&Class> {
        let (fi, ci) = *self.by_binary.get(binary)?;
        Some(&self.files[fi].classes[ci])
    }

    fn file_of(&self, binary: &str) -> Option<&JavaFile> {
        let (fi, _) = *self.by_binary.get(binary)?;
        Some(&self.files[fi])
    }

    /// Resolves a type name as written inside class `ctx` to a binary class name.
    pub fn resolve(&self, name: &str, ctx: &str) -> Option<String> {
        let key = (name.to_string(), ctx.to_string());
        if let Some(hit) = self.cache.borrow().get(&key) {
            return hit.clone();
        }
        let found = self.resolve_at(name, ctx, 0);
        self.cache.borrow_mut().insert(key, found.clone());
        found
    }

    fn resolve_at(&self, name: &str, ctx: &str, depth: u8) -> Option<String> {
        let name = name.split('<').next()?.trim_end_matches("...").trim_end_matches("[]");
        if depth > 8 || name.is_empty() {
            return None;
        }
        if let Some((first, rest)) = name.split_once('.') {
            if let Some(b) = self.by_canonical.get(name) {
                return Some(b.clone());
            }
            let outer = self.resolve_simple(first, ctx, depth)?;
            let candidate = format!("{outer}${}", rest.replace('.', "$"));
            return self.by_binary.contains_key(&candidate).then_some(candidate);
        }
        self.resolve_simple(name, ctx, depth)
    }

    fn resolve_simple(&self, name: &str, ctx: &str, depth: u8) -> Option<String> {
        // The class itself, its member classes, and those of its enclosing classes.
        let mut cur = Some(ctx.to_string());
        while let Some(c) = cur {
            let class = self.class(&c)?;
            if class.name == name {
                return Some(c);
            }
            let member = format!("{c}${name}");
            if self.by_binary.contains_key(&member) {
                return Some(member);
            }
            cur = class.outer.clone();
        }
        let file = self.file_of(ctx)?;
        for imp in file.imports.iter().filter(|i| !i.is_static && !i.wildcard) {
            if imp.path.rsplit('.').next() == Some(name) {
                // An import names the class exactly; if it is not ours, it is external.
                return self.by_canonical.get(&imp.path).cloned();
            }
        }
        let same_package = format!("{}.{name}", file.package);
        if let Some(b) = self.by_canonical.get(&same_package) {
            return Some(b.clone());
        }
        for imp in file.imports.iter().filter(|i| i.wildcard) {
            if let Some(b) = self.by_canonical.get(&format!("{}.{name}", imp.path)) {
                return Some(b.clone());
            }
        }
        if JAVA_LANG.contains(&name) {
            return None;
        }
        // Member classes inherited from supertypes.
        for anc in self.supertypes_at(ctx, depth + 1) {
            let member = format!("{anc}${name}");
            if self.by_binary.contains_key(&member) {
                return Some(member);
            }
        }
        match self.by_simple.get(name).map(Vec::as_slice) {
            Some([only]) => Some(only.clone()),
            _ => None,
        }
    }

    /// The superclass chain, nearest first. Stops at the first class outside the repository.
    pub fn ancestors(&self, binary: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut cur = binary.to_string();
        while let Some(next) = self
            .class(&cur)
            .and_then(|c| c.extends.as_deref())
            .and_then(|e| self.resolve(e, &cur))
        {
            if next == binary || out.contains(&next) {
                break;
            }
            out.push(next.clone());
            cur = next;
        }
        out
    }

    /// All supertypes (classes and interfaces), transitively.
    pub fn supertypes(&self, binary: &str) -> Vec<String> {
        self.supertypes_at(binary, 0)
    }

    fn supertypes_at(&self, binary: &str, depth: u8) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut order = Vec::new();
        let mut work = vec![binary.to_string()];
        while let Some(cur) = work.pop() {
            let Some(c) = self.class(&cur) else { continue };
            for t in c.extends.iter().chain(&c.implements) {
                if let Some(b) = self.resolve_at(t, &cur, depth + 1)
                    && b != binary
                    && seen.insert(b.clone())
                {
                    order.push(b.clone());
                    work.push(b);
                }
            }
        }
        order
    }

    /// Evaluates a constant expression inside class `ctx`.
    pub fn eval(&self, e: &Expr, ctx: &str, depth: u8) -> Option<Value> {
        if depth > 16 {
            return None;
        }
        match e {
            Expr::Str(s) => Some(Value::String(s.clone())),
            Expr::Num(n) => Some(number(n)),
            Expr::Bool(b) => Some(Value::Bool(*b)),
            Expr::Concat(parts) => {
                let mut s = String::new();
                for p in parts {
                    match self.eval(p, ctx, depth)? {
                        Value::String(x) => s.push_str(&x),
                        v => s.push_str(&v.to_string()),
                    }
                }
                Some(Value::String(s))
            }
            Expr::Ref(path) => self.constant(path, ctx, depth),
            _ => None,
        }
    }

    fn constant(&self, path: &str, ctx: &str, depth: u8) -> Option<Value> {
        if let Some((owner, field)) = path.rsplit_once('.') {
            let owner = self.resolve(owner, ctx)?;
            return self.field_constant(&owner, field, depth);
        }
        let mut cur = Some(ctx.to_string());
        while let Some(c) = cur {
            if let Some(v) = self.field_constant(&c, path, depth) {
                return Some(v);
            }
            cur = self.class(&c).and_then(|k| k.outer.clone());
        }
        for imp in self.file_of(ctx)?.imports.iter().filter(|i| i.is_static) {
            let (owner, member) = if imp.wildcard {
                (imp.path.as_str(), path)
            } else {
                match imp.path.rsplit_once('.') {
                    Some((o, m)) if m == path => (o, m),
                    _ => continue,
                }
            };
            if let Some(v) = self
                .by_canonical
                .get(owner)
                .and_then(|o| self.field_constant(o, member, depth))
            {
                return Some(v);
            }
        }
        None
    }

    fn field_constant(&self, owner: &str, field: &str, depth: u8) -> Option<Value> {
        for c in std::iter::once(owner.to_string()).chain(self.supertypes(owner)) {
            let Some(class) = self.class(&c) else { continue };
            if let Some(f) = class.fields.iter().find(|f| f.name == field) {
                let constant = class.kind == Kind::Interface || (f.has("static") && f.has("final"));
                return if constant {
                    self.eval(f.init.as_ref()?, &c, depth + 1)
                } else {
                    None
                };
            }
        }
        None
    }

    /// An annotation argument as JSON: constants evaluated, class literals resolved to binary
    /// names, and enum constants (such as `CommandType.UUID`) reduced to their name.
    pub fn value(&self, e: &Expr, ctx: &str) -> Value {
        match e {
            Expr::Array(items) => Value::Array(items.iter().map(|x| self.value(x, ctx)).collect()),
            Expr::ClassLit(t) => Value::String(self.resolve(t, ctx).unwrap_or_else(|| t.clone())),
            Expr::Annotation(a) => Value::Object(self.annotation(a, ctx)),
            Expr::Other => Value::Null,
            Expr::Ref(path) => self
                .eval(e, ctx, 0)
                .unwrap_or_else(|| Value::String(path.rsplit('.').next().unwrap_or(path).to_string())),
            _ => self.eval(e, ctx, 0).unwrap_or(Value::Null),
        }
    }

    /// An annotation's arguments as JSON, completed with the defaults its declaration gives for
    /// elements that are not written out. A single value written for an array element becomes a
    /// one-element array, as it does in Java.
    pub fn annotation(&self, a: &Annotation, ctx: &str) -> Map<String, Value> {
        let mut out: Map<String, Value> = a.args.iter().map(|(k, v)| (k.clone(), self.value(v, ctx))).collect();
        let decl = self.resolve(&a.name, ctx).and_then(|b| self.class(&b).map(|c| (b, c)));
        if let Some((binary, decl)) = decl.filter(|(_, c)| c.kind == Kind::Annotation) {
            for (k, e) in &decl.defaults {
                if !out.contains_key(k) {
                    out.insert(k.clone(), self.value(e, &binary));
                }
            }
            for k in &decl.array_elements {
                if let Some(v) = out.get_mut(k)
                    && !v.is_array()
                    && !v.is_null()
                {
                    *v = Value::Array(vec![v.take()]);
                }
            }
        }
        out
    }
}

fn number(n: &str) -> Value {
    let clean: String = n.chars().filter(|c| *c != '_').collect();
    let int = clean.trim_end_matches(['L', 'l']);
    if let Ok(i) = int.parse::<i64>() {
        return Value::Number(i.into());
    }
    if let Some(hex) = int.strip_prefix("0x").or_else(|| int.strip_prefix("0X"))
        && let Ok(i) = i64::from_str_radix(hex, 16)
    {
        return Value::Number(i.into());
    }
    clean
        .trim_end_matches(['f', 'F', 'd', 'D'])
        .parse::<f64>()
        .ok()
        .and_then(Number::from_f64)
        .map_or_else(|| Value::String(n.to_string()), Value::Number)
}

#[cfg(test)]
mod tests {
    use super::super::java::parse;
    use super::*;

    fn index() -> Index {
        Index::new(vec![
            parse(
                "package a; public class ApiConstants { public static final String ID = \"id\"; public static final String ZONE_ID = \"zone\" + ID; }",
            ),
            parse("package a; public abstract class BaseCmd { public enum CommandType { UUID, LONG } }"),
            parse(
                "package b; import a.*; import a.BaseCmd.CommandType; public class Cmd extends BaseCmd { static final String N = ApiConstants.ZONE_ID; CommandType t; }",
            ),
            parse("package c; public class String {} "),
            parse(
                "package a; public @interface Parameter { String name() default \"\"; \
                 BaseCmd.CommandType type() default BaseCmd.CommandType.LONG; boolean required() default false; int noDefault(); \
                 String[] tags() default {}; }",
            ),
        ])
    }

    #[test]
    fn fills_annotation_defaults() {
        let ix = index();
        let written = Annotation {
            name: "Parameter".into(),
            args: vec![("name".into(), Expr::Str("x".into()))],
        };
        let json = Value::Object(ix.annotation(&written, "b.Cmd"));
        assert_eq!(
            json,
            serde_json::json!({ "name": "x", "type": "LONG", "required": false, "tags": [] })
        );
    }

    #[test]
    fn single_value_for_array_element_becomes_array() {
        let ix = index();
        let written = Annotation {
            name: "Parameter".into(),
            args: vec![("tags".into(), Expr::Str("one".into()))],
        };
        let json = ix.annotation(&written, "b.Cmd");
        assert_eq!(json["tags"], serde_json::json!(["one"]));
    }

    #[test]
    fn resolves_types_and_constants() {
        let ix = index();
        assert_eq!(ix.resolve("BaseCmd", "b.Cmd").as_deref(), Some("a.BaseCmd"));
        assert_eq!(
            ix.resolve("CommandType", "b.Cmd").as_deref(),
            Some("a.BaseCmd$CommandType")
        );
        assert_eq!(
            ix.resolve("BaseCmd.CommandType", "b.Cmd").as_deref(),
            Some("a.BaseCmd$CommandType")
        );
        assert_eq!(
            ix.resolve("String", "b.Cmd"),
            None,
            "java.lang wins over a same-named class"
        );
        assert_eq!(ix.ancestors("b.Cmd"), ["a.BaseCmd"]);
        assert_eq!(
            ix.eval(&Expr::Ref("N".into()), "b.Cmd", 0),
            Some(Value::String("zoneid".into()))
        );
        assert_eq!(
            ix.value(&Expr::Ref("CommandType.UUID".into()), "b.Cmd"),
            Value::String("UUID".into())
        );
        assert_eq!(number("0x10"), Value::Number(16.into()));
    }
}
