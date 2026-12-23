// SPDX-License-Identifier: Apache-2.0

//! Helpers for writing Rust source.

use std::collections::HashSet;

const KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn",
    "for", "gen", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "static",
    "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while", "abstract", "become", "box", "do",
    "final", "macro", "override", "priv", "try", "typeof", "unsized", "virtual", "yield",
];

/// `camelCase` or `UPPER_CASE` to `snake_case`, as a valid identifier.
pub fn snake(name: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() {
            let prev_lower = i > 0 && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit());
            let next_lower = chars.get(i + 1).is_some_and(char::is_ascii_lowercase);
            // In `HTTPServer` the `S` starts a word; in `IPv6` the `P` does not, because the
            // run of capitals before it is a single letter.
            let prev_upper = chars[..i].iter().rev().take_while(|c| c.is_ascii_uppercase()).count() >= 2;
            if !out.is_empty() && !out.ends_with('_') && (prev_lower || (prev_upper && next_lower)) {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_string();
    let out = if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        format!("f_{out}")
    } else {
        out
    };
    if KEYWORDS.contains(&out.as_str()) {
        format!("r#{out}")
    } else if out == "self" {
        "self_".to_string()
    } else {
        out
    }
}

/// A Java binary class name (`a.b.Outer$Inner`) to a Rust type name (`OuterInner`).
pub fn type_name(binary: &str) -> String {
    binary.rsplit('.').next().unwrap_or(binary).replace('$', "")
}

/// A string literal.
pub fn lit(s: &str) -> String {
    format!("{s:?}")
}

/// Doc comment lines for `text`, indented by `indent`.
pub fn doc(text: &str, indent: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            out.push_str(&format!("{indent}///\n"));
        } else {
            out.push_str(&format!("{indent}/// {line}\n"));
        }
    }
    out
}

/// Hands out identifiers, appending `_2`, `_3`, ... to repeats.
#[derive(Default)]
pub struct Names(HashSet<String>);

impl Names {
    pub fn unique(&mut self, base: String) -> String {
        let mut name = base.clone();
        let mut n = 2;
        while !self.0.insert(name.clone()) {
            name = format!("{}_{n}", base.trim_start_matches("r#"));
            n += 1;
        }
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snake_case() {
        assert_eq!(snake("csUrl"), "cs_url");
        assert_eq!(snake("ipAddress"), "ip_address");
        assert_eq!(snake("vpcID"), "vpc_id");
        assert_eq!(snake("IPv6Routes"), "ipv6_routes");
        assert_eq!(snake("HTTPServer"), "http_server");
        assert_eq!(snake("UUID"), "uuid");
        assert_eq!(snake("type"), "r#type");
        assert_eq!(snake("is_dynamic"), "is_dynamic");
        assert_eq!(type_name("a.b.Outer$Inner"), "OuterInner");
    }

    #[test]
    fn unique_names() {
        let mut n = Names::default();
        assert_eq!(n.unique("id".into()), "id");
        assert_eq!(n.unique("id".into()), "id_2");
        assert_eq!(n.unique("r#type".into()), "r#type");
        assert_eq!(n.unique("r#type".into()), "type_2");
    }
}
