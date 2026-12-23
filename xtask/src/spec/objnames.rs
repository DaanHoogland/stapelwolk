// SPDX-License-Identifier: Apache-2.0

//! Response object names: the element name CloudStack wraps a response in, such as
//! `virtualmachine` in `{"listvirtualmachinesresponse": {"count": 1, "virtualmachine": [...]}}`.
//!
//! Java sets them at run time with `setObjectName(...)`, wherever a response object is built:
//! in commands, in `ApiResponseHelper`, in the `*JoinDaoImpl` classes and elsewhere. This scans
//! the method bodies for those calls and records each name against the declared type of the
//! object it is set on, and against the class the call is written in. It is a token scan, not
//! a full parse: the receiver's type is taken from the nearest preceding declaration of that
//! variable in the same file.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::index::Index;
use super::java::{self, Expr, Tok};

/// Stand-in for `getCommandName()` and its variants: the name is the command's response name
/// (`<command name in lower case>response`), so it depends on the command, not on the class.
pub const COMMAND_RESPONSE_NAME: &str = "<commandresponse>";

#[derive(Debug, Default)]
pub struct ObjectNames {
    /// Response class (binary name) -> names set on objects declared with that type.
    pub by_type: BTreeMap<String, BTreeSet<String>>,
    /// Class the call is written in (binary name of the file's top-level class) -> names.
    pub by_class: BTreeMap<String, BTreeSet<String>>,
    /// Calls whose name or receiver type could not be determined, as `file: text`.
    pub unresolved: Vec<String>,
}

impl ObjectNames {
    pub fn for_type(&self, binary: &str) -> Vec<String> {
        self.by_type
            .get(binary)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn for_class(&self, binary: &str) -> Vec<String> {
        self.by_class
            .get(binary)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }
}

pub fn collect(ix: &Index, sources: &[(String, String)]) -> ObjectNames {
    let mut out = ObjectNames::default();
    for (path, text) in sources {
        if !text.contains("setObjectName") && !text.contains("super(\"") {
            continue;
        }
        let file = java::parse(text);
        let Some(ctx) = file.classes.first().map(|c| c.binary_name.clone()) else {
            continue;
        };
        let toks = java::lex(text);
        // A response constructor can pass its name to `BaseResponse(String objectName)`.
        if ix.ancestors(&ctx).iter().any(|a| a == BASE_RESPONSE) {
            for name in super_names(&toks) {
                out.by_type.entry(ctx.clone()).or_default().insert(name);
            }
        }
        for call in calls(&toks) {
            let name = name_of(ix, &toks[call.arg.clone()], &ctx);
            let receiver = match &call.receiver {
                Receiver::This => Some(ctx.clone()),
                Receiver::Var(v) => declared_type(&toks[..call.at], v).and_then(|t| ix.resolve(&t, &ctx)),
                Receiver::Other => None,
            };
            let Some(name) = name else {
                out.unresolved
                    .push(format!("{path}: setObjectName({})", render(&toks[call.arg])));
                continue;
            };
            out.by_class.entry(ctx.clone()).or_default().insert(name.clone());
            match receiver {
                Some(t) => {
                    out.by_type.entry(t).or_default().insert(name);
                }
                None => out
                    .unresolved
                    .push(format!("{path}: unknown receiver type for `{name}`")),
            }
        }
    }
    out
}

const BASE_RESPONSE: &str = "org.apache.cloudstack.api.BaseResponse";

/// String literals passed to `super(...)` as the only argument.
fn super_names(toks: &[Tok]) -> Vec<String> {
    toks.windows(4)
        .enumerate()
        .filter(|(i, _)| *i == 0 || toks[i - 1] != Tok::Punct('.'))
        .filter_map(|(_, w)| match w {
            [Tok::Ident(s), Tok::Punct('('), Tok::Str(name), Tok::Punct(')')] if s == "super" => Some(name.clone()),
            _ => None,
        })
        .collect()
}

enum Receiver {
    /// `setObjectName(...)`, `this.setObjectName(...)` or `super.setObjectName(...)`.
    This,
    Var(String),
    /// A method call result or anything else.
    Other,
}

struct Call {
    /// Index of the `setObjectName` token.
    at: usize,
    receiver: Receiver,
    /// Tokens of the argument, without the parentheses.
    arg: std::ops::Range<usize>,
}

fn calls(toks: &[Tok]) -> Vec<Call> {
    let mut out = Vec::new();
    for i in 0..toks.len() {
        if !matches!(&toks[i], Tok::Ident(n) if n == "setObjectName") || toks.get(i + 1) != Some(&Tok::Punct('(')) {
            continue;
        }
        // A declaration (`public void setObjectName(String objectName) {`) has a type before it.
        if i > 0 && matches!(&toks[i - 1], Tok::Ident(t) if t != "this" && t != "super" && t != "return") {
            continue;
        }
        let receiver = if i >= 2 && toks[i - 1] == Tok::Punct('.') {
            match &toks[i - 2] {
                Tok::Ident(t) if t == "this" || t == "super" => Receiver::This,
                Tok::Ident(v) => Receiver::Var(v.clone()),
                _ => Receiver::Other,
            }
        } else {
            Receiver::This
        };
        let Some(close) = matching(toks, i + 1) else { continue };
        out.push(Call {
            at: i,
            receiver,
            arg: i + 2..close,
        });
    }
    out
}

/// Index of the `)` matching the `(` at `open`.
fn matching(toks: &[Tok], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (j, t) in toks.iter().enumerate().skip(open) {
        match t {
            Tok::Punct('(') => depth += 1,
            Tok::Punct(')') => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
    }
    None
}

const NOT_TYPES: &[&str] = &[
    "return",
    "new",
    "else",
    "case",
    "throw",
    "instanceof",
    "assert",
    "yield",
    "this",
    "super",
];

/// The declared type of `var` in the nearest declaration before the end of `toks`: a local,
/// a parameter, a field or a for-each variable. `var x = new T(...)` gives `T`.
fn declared_type(toks: &[Tok], var: &str) -> Option<String> {
    for j in (1..toks.len()).rev() {
        if !matches!(&toks[j], Tok::Ident(n) if n == var) {
            continue;
        }
        if !matches!(toks.get(j + 1), Some(Tok::Punct('=' | ';' | ',' | ')' | ':'))) {
            continue;
        }
        let mut k = j - 1;
        // Skip generic arguments and array brackets: `List<Foo> x`, `Foo[] x`.
        if toks[k] == Tok::Punct('>') {
            let mut depth = 0;
            loop {
                match toks[k] {
                    Tok::Punct('>') => depth += 1,
                    Tok::Punct('<') => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                k = k.checked_sub(1)?;
            }
            k = k.checked_sub(1)?;
        } else if toks[k] == Tok::Punct(']') && k >= 1 && toks[k - 1] == Tok::Punct('[') {
            k = k.checked_sub(2)?;
        }
        let Tok::Ident(ty) = &toks[k] else { continue };
        if NOT_TYPES.contains(&ty.as_str()) || (k >= 1 && toks[k - 1] == Tok::Punct('.') && is_lower(ty)) {
            continue;
        }
        if ty == "var" {
            return match (toks.get(j + 2), toks.get(j + 3)) {
                (Some(Tok::Ident(n)), Some(Tok::Ident(t))) if n == "new" => Some(t.clone()),
                _ => None,
            };
        }
        return Some(ty.clone());
    }
    None
}

fn is_lower(s: &str) -> bool {
    s.chars().next().is_some_and(char::is_lowercase)
}

/// The object name an argument evaluates to, if it is one of the forms CloudStack uses.
fn name_of(ix: &Index, arg: &[Tok], ctx: &str) -> Option<String> {
    let idents: Vec<&str> = arg
        .iter()
        .map(|t| match t {
            Tok::Ident(s) => s.as_str(),
            Tok::Punct('.') => ".",
            Tok::Punct('(') => "(",
            Tok::Punct(')') => ")",
            _ => "?",
        })
        .collect();
    let (base, lower) = match idents.as_slice() {
        [rest @ .., ".", "toLowerCase", "(", ")"] => (rest, true),
        rest => (rest, false),
    };
    let base_toks = &arg[..base.len()];
    let name = match (base_toks, base) {
        ([Tok::Str(s)], _) => s.clone(),
        (_, [class, ".", "class", ".", "getSimpleName", "(", ")"]) => class.to_string(),
        (_, ["getCommandName" | "getActualCommandName", "(", ")"])
        | (_, ["this" | "cmd", ".", "getCommandName" | "getActualCommandName", "(", ")"]) => {
            return Some(COMMAND_RESPONSE_NAME.into());
        }
        (toks, path) if !toks.is_empty() && toks.iter().all(|t| matches!(t, Tok::Ident(_) | Tok::Punct('.'))) => {
            match ix.eval(&Expr::Ref(path.concat()), ctx, 0)? {
                Value::String(s) => s,
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(if lower { name.to_lowercase() } else { name })
}

fn render(toks: &[Tok]) -> String {
    toks.iter()
        .map(|t| match t {
            Tok::Ident(s) | Tok::Num(s) => s.clone(),
            Tok::Str(s) => format!("{s:?}"),
            Tok::Char => "'?'".into(),
            Tok::Punct(c) => c.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scans `src` with an index that holds it and a few classes it refers to.
    fn scan(src: &str) -> ObjectNames {
        let mut files = vec![
            java::parse(
                "package a; public class ApiConstants { public static final String USER_DATA = \"userdata\"; }",
            ),
            java::parse("package org.apache.cloudstack.api; public class BaseResponse { }"),
            java::parse("package a; public class Thing { }"),
        ];
        if !src.contains("class FooResponse") {
            files.push(java::parse(
                "package a; import org.apache.cloudstack.api.BaseResponse; public class FooResponse extends BaseResponse { }",
            ));
        }
        files.push(java::parse(src));
        collect(&Index::new(files), &[("X.java".into(), src.into())])
    }

    #[test]
    fn records_names_by_receiver_type_and_class() {
        let names = scan(
            "package a; import java.util.List; public class Helper {
               FooResponse make(List<Thing> things) {
                 FooResponse r = new FooResponse();
                 r.setObjectName(\"foo\");
                 for (FooResponse each : list) { each.setObjectName(ApiConstants.USER_DATA); }
                 var v = new FooResponse(); v.setObjectName(Thing.class.getSimpleName().toLowerCase());
                 r.setObjectName(getCommandName());
                 return r;
               }
             }",
        );
        assert_eq!(
            names.for_type("a.FooResponse"),
            vec![COMMAND_RESPONSE_NAME, "foo", "thing", "userdata"]
        );
        assert_eq!(names.for_class("a.Helper").len(), 4);
        assert!(names.unresolved.is_empty(), "{:?}", names.unresolved);
    }

    #[test]
    fn bare_calls_name_the_enclosing_class_and_declarations_are_skipped() {
        let names = scan(
            "package a; import org.apache.cloudstack.api.BaseResponse; public class FooResponse extends BaseResponse {
               public FooResponse() { setObjectName(\"foo\"); }
               public void setObjectName(String objectName) { this.objectName = objectName; }
             }",
        );
        assert_eq!(names.for_type("a.FooResponse"), vec!["foo"]);
    }

    #[test]
    fn super_constructor_names_count_for_responses_only() {
        let names = scan(
            "package a; import org.apache.cloudstack.api.BaseResponse; public class FooResponse extends BaseResponse { public FooResponse() { super(\"foo\"); } }",
        );
        assert_eq!(names.for_type("a.FooResponse"), vec!["foo"]);
        let names = scan("package a; public class Thing2 extends Thing { public Thing2() { super(\"message\"); } }");
        assert!(names.by_type.is_empty());
    }

    #[test]
    fn reports_what_it_cannot_resolve() {
        let names = scan(
            "package a; public class Helper { void f(Object o) { make().setObjectName(\"x\"); o.setObjectName(name); } }",
        );
        assert_eq!(names.unresolved.len(), 2, "{:?}", names.unresolved);
    }
}
