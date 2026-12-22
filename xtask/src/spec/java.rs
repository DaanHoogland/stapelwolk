// SPDX-License-Identifier: Apache-2.0

//! A skimming Java parser. It reads just enough structure for spec extraction: packages,
//! imports, class declarations (nested ones included), their supertypes, annotations, and field
//! declarations with simple constant initializers. Method and initializer bodies are skipped.
//! It is not a validating parser: it assumes the input compiles.

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String),
    Str(String),
    Num(String),
    Char,
    Punct(char),
}

/// A value in an annotation argument or a field initializer.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Str(String),
    Num(String),
    Bool(bool),
    /// A possibly qualified name: a constant, an enum constant, or a field.
    Ref(String),
    /// `Foo.class`
    ClassLit(String),
    Array(Vec<Expr>),
    /// String concatenation with `+`.
    Concat(Vec<Expr>),
    Annotation(Annotation),
    /// Anything else (method calls, `new`, arithmetic, ...).
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    /// Simple name, without package.
    pub name: String,
    /// Arguments; a single unnamed argument is stored as `value`.
    pub args: Vec<(String, Expr)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Class,
    Interface,
    Enum,
    Record,
    Annotation,
}

#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub ty: String,
    pub modifiers: Vec<String>,
    pub annotations: Vec<Annotation>,
    pub init: Option<Expr>,
}

impl Field {
    pub fn has(&self, modifier: &str) -> bool {
        self.modifiers.iter().any(|m| m == modifier)
    }

    pub fn annotation(&self, name: &str) -> Option<&Annotation> {
        self.annotations.iter().find(|a| a.name == name)
    }
}

#[derive(Debug, Clone)]
pub struct Class {
    pub name: String,
    /// Name as `Class.getName()` returns it: `pkg.Outer$Inner`.
    pub binary_name: String,
    pub outer: Option<String>,
    pub kind: Kind,
    pub modifiers: Vec<String>,
    pub annotations: Vec<Annotation>,
    /// Superclass as written, without type arguments.
    pub extends: Option<String>,
    /// Implemented interfaces (or extended ones, for an interface), as written.
    pub implements: Vec<String>,
    pub fields: Vec<Field>,
    /// For an annotation type: its elements that have a `default` value.
    pub defaults: Vec<(String, Expr)>,
    /// For an annotation type: its elements of an array type. Java lets a single value stand
    /// for a one-element array, so these need normalising.
    pub array_elements: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Import {
    pub path: String,
    pub is_static: bool,
    pub wildcard: bool,
}

#[derive(Debug, Default)]
pub struct JavaFile {
    pub package: String,
    pub imports: Vec<Import>,
    pub classes: Vec<Class>,
}

pub fn lex(src: &str) -> Vec<Tok> {
    let c: Vec<char> = src.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '/' && at(i + 1) == '/' {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && at(i + 1) == '*' {
            i += 2;
            while i < c.len() && !(c[i] == '*' && at(i + 1) == '/') {
                i += 1;
            }
            i += 2;
        } else if ch == '"' && at(i + 1) == '"' && at(i + 2) == '"' {
            i += 3;
            let start = i;
            while i < c.len() && !(c[i] == '"' && at(i + 1) == '"' && at(i + 2) == '"') {
                i += if c[i] == '\\' { 2 } else { 1 };
            }
            out.push(Tok::Str(c[start..i.min(c.len())].iter().collect()));
            i += 3;
        } else if ch == '"' {
            i += 1;
            let mut s = String::new();
            while i < c.len() && c[i] != '"' {
                if c[i] == '\\' {
                    i += 1;
                    match at(i) {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        'b' => s.push('\u{8}'),
                        'f' => s.push('\u{c}'),
                        '0' => s.push('\0'),
                        'u' => {
                            while at(i) == 'u' {
                                i += 1;
                            }
                            let hex: String = c[i..(i + 4).min(c.len())].iter().collect();
                            if let Some(u) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                                s.push(u);
                            }
                            i += 3;
                        }
                        other => s.push(other),
                    }
                } else {
                    s.push(c[i]);
                }
                i += 1;
            }
            i += 1;
            out.push(Tok::Str(s));
        } else if ch == '\'' {
            i += 1;
            while i < c.len() && c[i] != '\'' {
                i += if c[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            out.push(Tok::Char);
        } else if ch.is_ascii_digit() {
            let start = i;
            while i < c.len()
                && (c[i].is_ascii_alphanumeric()
                    || c[i] == '_'
                    || c[i] == '.'
                    || ((c[i] == '+' || c[i] == '-') && matches!(c[i - 1], 'e' | 'E') && !hex_prefix(&c[start..i])))
            {
                i += 1;
            }
            out.push(Tok::Num(c[start..i].iter().collect()));
        } else if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '$') {
                i += 1;
            }
            out.push(Tok::Ident(c[start..i].iter().collect()));
        } else {
            out.push(Tok::Punct(ch));
            i += 1;
        }
    }
    out
}

fn hex_prefix(num: &[char]) -> bool {
    num.len() > 1 && num[0] == '0' && matches!(num[1], 'x' | 'X')
}

const MODIFIERS: &[&str] = &[
    "public",
    "protected",
    "private",
    "static",
    "final",
    "abstract",
    "native",
    "synchronized",
    "transient",
    "volatile",
    "strictfp",
    "default",
    "sealed",
];

pub fn parse(src: &str) -> JavaFile {
    let mut p = Parser { t: lex(src), i: 0 };
    let mut file = JavaFile::default();
    while !p.at_end() {
        let before = p.i;
        if p.is_ident("package") {
            p.i += 1;
            file.package = p.dotted();
            p.finish_statement();
        } else if p.is_ident("import") {
            p.i += 1;
            let is_static = p.eat_ident("static");
            let path = p.dotted();
            let wildcard = p.is_punct('.') && p.peek_at(1) == Some(&Tok::Punct('*'));
            p.finish_statement();
            file.imports.push(Import {
                path,
                is_static,
                wildcard,
            });
        } else if !p.eat_punct(';') {
            let (modifiers, annotations) = p.modifiers();
            if let Some(kind) = p.class_keyword() {
                p.class_decl(kind, modifiers, annotations, None, &mut file);
            }
        }
        if p.i == before {
            p.i += 1;
        }
    }
    file
}

struct Parser {
    t: Vec<Tok>,
    i: usize,
}

impl Parser {
    fn at_end(&self) -> bool {
        self.i >= self.t.len()
    }

    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }

    fn peek_at(&self, n: usize) -> Option<&Tok> {
        self.t.get(self.i + n)
    }

    fn is_punct(&self, c: char) -> bool {
        self.peek() == Some(&Tok::Punct(c))
    }

    fn is_ident(&self, s: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(x)) if x == s)
    }

    fn eat_punct(&mut self, c: char) -> bool {
        let hit = self.is_punct(c);
        if hit {
            self.i += 1;
        }
        hit
    }

    fn eat_ident(&mut self, s: &str) -> bool {
        let hit = self.is_ident(s);
        if hit {
            self.i += 1;
        }
        hit
    }

    fn ident(&mut self) -> Option<String> {
        match self.peek() {
            Some(Tok::Ident(s)) => {
                let s = s.clone();
                self.i += 1;
                Some(s)
            }
            _ => None,
        }
    }

    fn dotted(&mut self) -> String {
        let mut s = self.ident().unwrap_or_default();
        while self.is_punct('.') && matches!(self.peek_at(1), Some(Tok::Ident(_))) {
            self.i += 1;
            s.push('.');
            s.push_str(&self.ident().unwrap_or_default());
        }
        s
    }

    /// Skips a balanced group that starts at the current `(`, `{`, `[` or `<`.
    fn skip_group(&mut self) {
        let (open, close) = match self.peek() {
            Some(Tok::Punct('(')) => ('(', ')'),
            Some(Tok::Punct('{')) => ('{', '}'),
            Some(Tok::Punct('[')) => ('[', ']'),
            Some(Tok::Punct('<')) => ('<', '>'),
            _ => return,
        };
        let mut depth = 0;
        while let Some(t) = self.t.get(self.i) {
            self.i += 1;
            if *t == Tok::Punct(open) {
                depth += 1;
            } else if *t == Tok::Punct(close) {
                depth -= 1;
                if depth == 0 {
                    return;
                }
            }
        }
    }

    /// Advances to the next of `stops` at nesting depth 0, or to a closing bracket that would
    /// leave the current group. Neither is consumed.
    fn skip_until(&mut self, stops: &[char]) {
        let mut depth = 0usize;
        while let Some(t) = self.peek() {
            if let Tok::Punct(c) = *t {
                if depth == 0 && stops.contains(&c) {
                    return;
                }
                match c {
                    '(' | '{' | '[' => depth += 1,
                    ')' | '}' | ']' => {
                        if depth == 0 {
                            return;
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
            }
            self.i += 1;
        }
    }

    fn finish_statement(&mut self) {
        self.skip_until(&[';']);
        self.eat_punct(';');
    }

    fn modifiers(&mut self) -> (Vec<String>, Vec<Annotation>) {
        let (mut modifiers, mut annotations) = (Vec::new(), Vec::new());
        loop {
            if self.is_punct('@') && !matches!(self.peek_at(1), Some(Tok::Ident(s)) if s == "interface") {
                annotations.push(self.annotation());
            } else if let Some(Tok::Ident(s)) = self.peek() {
                if MODIFIERS.contains(&s.as_str()) {
                    modifiers.push(s.clone());
                    self.i += 1;
                } else if s == "non" && self.peek_at(1) == Some(&Tok::Punct('-')) {
                    self.i += 3;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        (modifiers, annotations)
    }

    fn annotation(&mut self) -> Annotation {
        self.i += 1;
        let full = self.dotted();
        let name = full.rsplit('.').next().unwrap_or_default().to_string();
        let mut args = Vec::new();
        if self.eat_punct('(') {
            let named = matches!(self.peek(), Some(Tok::Ident(_))) && self.peek_at(1) == Some(&Tok::Punct('='));
            if named {
                loop {
                    let key = self.ident().unwrap_or_default();
                    self.eat_punct('=');
                    args.push((key, self.expr()));
                    if !self.eat_punct(',') {
                        break;
                    }
                }
            } else if !self.is_punct(')') {
                args.push(("value".to_string(), self.expr()));
            }
            self.skip_until(&[')']);
            self.eat_punct(')');
        }
        Annotation { name, args }
    }

    fn expr(&mut self) -> Expr {
        let mut parts = vec![self.term()];
        while self.eat_punct('+') {
            parts.push(self.term());
        }
        let e = if parts.len() == 1 {
            parts.remove(0)
        } else {
            Expr::Concat(parts)
        };
        if self.at_end() || matches!(self.peek(), Some(Tok::Punct(',' | ')' | '}' | ';'))) {
            e
        } else {
            self.skip_until(&[',', ')', '}', ';']);
            Expr::Other
        }
    }

    fn term(&mut self) -> Expr {
        match self.peek().cloned() {
            Some(Tok::Str(s)) => {
                self.i += 1;
                Expr::Str(s)
            }
            Some(Tok::Num(n)) => {
                self.i += 1;
                Expr::Num(n)
            }
            Some(Tok::Punct('-')) if matches!(self.peek_at(1), Some(Tok::Num(_))) => {
                self.i += 1;
                match self.term() {
                    Expr::Num(n) => Expr::Num(format!("-{n}")),
                    _ => Expr::Other,
                }
            }
            Some(Tok::Punct('{')) => {
                self.i += 1;
                let mut items = Vec::new();
                while !self.is_punct('}') && !self.at_end() {
                    let before = self.i;
                    items.push(self.expr());
                    if !self.eat_punct(',') || self.i == before {
                        break;
                    }
                }
                self.skip_until(&['}']);
                self.eat_punct('}');
                Expr::Array(items)
            }
            Some(Tok::Punct('@')) => Expr::Annotation(self.annotation()),
            Some(Tok::Punct('(')) => {
                self.i += 1;
                let e = self.expr();
                self.skip_until(&[')']);
                self.eat_punct(')');
                e
            }
            Some(Tok::Ident(s)) if s == "true" || s == "false" => {
                self.i += 1;
                Expr::Bool(s == "true")
            }
            Some(Tok::Ident(_)) => {
                let path = self.dotted();
                if self.is_punct('(') {
                    self.skip_group();
                    Expr::Other
                } else if let Some(class) = path.strip_suffix(".class") {
                    Expr::ClassLit(class.to_string())
                } else {
                    Expr::Ref(path)
                }
            }
            _ => Expr::Other,
        }
    }

    fn type_name(&mut self) -> String {
        while self.is_punct('@') {
            self.annotation();
        }
        let mut s = self.dotted();
        if self.is_punct('<') {
            let start = self.i;
            self.skip_group();
            s.push_str(&render(&self.t[start..self.i]));
        }
        loop {
            if self.is_punct('[') && self.peek_at(1) == Some(&Tok::Punct(']')) {
                self.i += 2;
                s.push_str("[]");
            } else if self.is_punct('.') && self.peek_at(1) == Some(&Tok::Punct('.')) {
                self.i += 3;
                s.push_str("...");
            } else {
                return s;
            }
        }
    }

    fn type_list(&mut self) -> Vec<String> {
        let mut v = Vec::new();
        loop {
            let t = self.type_name();
            v.push(t.split('<').next().unwrap_or_default().to_string());
            if !self.eat_punct(',') {
                return v;
            }
        }
    }

    fn class_keyword(&mut self) -> Option<Kind> {
        let (kind, len) = match (self.peek(), self.peek_at(1), self.peek_at(2)) {
            (Some(Tok::Ident(s)), ..) if s == "class" => (Kind::Class, 1),
            (Some(Tok::Ident(s)), ..) if s == "interface" => (Kind::Interface, 1),
            (Some(Tok::Ident(s)), ..) if s == "enum" => (Kind::Enum, 1),
            (Some(Tok::Ident(s)), Some(Tok::Ident(_)), Some(Tok::Punct('(' | '<'))) if s == "record" => {
                (Kind::Record, 1)
            }
            (Some(Tok::Punct('@')), Some(Tok::Ident(s)), _) if s == "interface" => (Kind::Annotation, 2),
            _ => return None,
        };
        self.i += len;
        Some(kind)
    }

    fn class_decl(
        &mut self,
        kind: Kind,
        modifiers: Vec<String>,
        annotations: Vec<Annotation>,
        outer: Option<&str>,
        file: &mut JavaFile,
    ) {
        let name = self.ident().unwrap_or_default();
        let binary_name = match outer {
            Some(o) => format!("{o}${name}"),
            None if file.package.is_empty() => name.clone(),
            None => format!("{}.{name}", file.package),
        };
        if self.is_punct('<') {
            self.skip_group();
        }
        if kind == Kind::Record && self.is_punct('(') {
            self.skip_group();
        }
        let (mut extends, mut implements) = (None, Vec::new());
        loop {
            if self.eat_ident("extends") {
                let list = self.type_list();
                if kind == Kind::Interface {
                    implements.extend(list);
                } else {
                    extends = list.into_iter().next();
                }
            } else if self.eat_ident("implements") {
                implements.extend(self.type_list());
            } else if self.eat_ident("permits") {
                self.type_list();
            } else {
                break;
            }
        }
        self.skip_until(&['{']);
        let mut class = Class {
            name,
            binary_name,
            outer: outer.map(str::to_string),
            kind,
            modifiers,
            annotations,
            extends,
            implements,
            fields: Vec::new(),
            defaults: Vec::new(),
            array_elements: Vec::new(),
        };
        if self.eat_punct('{') {
            self.class_body(&mut class, file);
        }
        file.classes.push(class);
    }

    fn class_body(&mut self, class: &mut Class, file: &mut JavaFile) {
        if class.kind == Kind::Enum {
            self.skip_until(&[';', '}']);
            if self.eat_punct('}') {
                return;
            }
            self.eat_punct(';');
        }
        while !self.at_end() {
            let before = self.i;
            if self.eat_punct('}') {
                return;
            }
            if self.eat_punct(';') {
                continue;
            }
            if self.is_punct('{') {
                self.skip_group();
                continue;
            }
            if self.is_ident("static") && self.peek_at(1) == Some(&Tok::Punct('{')) {
                self.i += 1;
                self.skip_group();
                continue;
            }
            let (modifiers, annotations) = self.modifiers();
            if let Some(kind) = self.class_keyword() {
                let outer = class.binary_name.clone();
                self.class_decl(kind, modifiers, annotations, Some(&outer), file);
            } else {
                self.member(class, modifiers, annotations);
            }
            if self.i == before {
                self.i += 1;
            }
        }
    }

    fn member(&mut self, class: &mut Class, modifiers: Vec<String>, annotations: Vec<Annotation>) {
        if self.is_punct('<') {
            self.skip_group();
        }
        let ty = self.type_name();
        if self.is_punct('(') {
            self.skip_method_rest();
            return;
        }
        let Some(mut name) = self.ident() else {
            self.skip_until(&[';']);
            self.eat_punct(';');
            return;
        };
        if class.kind == Kind::Annotation && self.is_punct('(') && self.peek_at(1) == Some(&Tok::Punct(')')) {
            self.i += 2;
            if ty.ends_with("[]") {
                class.array_elements.push(name.clone());
            }
            if self.eat_ident("default") {
                let value = self.expr();
                class.defaults.push((name, value));
            }
            self.finish_statement();
            return;
        }
        if self.is_punct('(') {
            self.skip_method_rest();
            return;
        }
        loop {
            let mut field_ty = ty.clone();
            while self.is_punct('[') && self.peek_at(1) == Some(&Tok::Punct(']')) {
                self.i += 2;
                field_ty.push_str("[]");
            }
            let mut init = None;
            if self.eat_punct('=') {
                let start = self.i;
                let e = self.expr();
                if e == Expr::Other || !matches!(self.peek(), Some(Tok::Punct(';' | ','))) {
                    self.i = start;
                    self.skip_until(&[';']);
                } else {
                    init = Some(e);
                }
            }
            class.fields.push(Field {
                name,
                ty: field_ty,
                modifiers: modifiers.clone(),
                annotations: annotations.clone(),
                init,
            });
            if !self.eat_punct(',') {
                break;
            }
            match self.ident() {
                Some(n) => name = n,
                None => break,
            }
        }
        self.finish_statement();
    }

    fn skip_method_rest(&mut self) {
        self.skip_group();
        self.skip_until(&['{', ';']);
        if self.is_punct('{') {
            self.skip_group();
        } else {
            self.eat_punct(';');
        }
    }
}

fn render(toks: &[Tok]) -> String {
    let mut s = String::new();
    for t in toks {
        match t {
            Tok::Ident(x) | Tok::Num(x) => {
                if s.ends_with(|c: char| c.is_alphanumeric()) {
                    s.push(' ');
                }
                s.push_str(x);
            }
            Tok::Punct(',') => s.push_str(", "),
            Tok::Punct(c) => s.push(*c),
            Tok::Str(x) => s.push_str(&format!("{x:?}")),
            Tok::Char => s.push_str("'?'"),
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
        package com.example.api; // comment
        import java.util.List;
        import static com.example.Consts.*;

        /** Doc with a "quote" and } brace. */
        @APICommand(name = ListThingsCmd.APINAME, description = "Lists " + "things", responseObject = ThingResponse.class,
                authorized = {RoleType.Admin, RoleType.User}, since = "4.22.0")
        public class ListThingsCmd extends BaseListCmd<String> implements Foo, Bar {
            public static final String APINAME = "listThings";
            private static final Map<String, String> MAP = new HashMap<String, String>() {{ put("a", "}"); }};
            static { int x = 1; }

            @Parameter(name = ApiConstants.ID, type = CommandType.UUID, entityType = ThingResponse.class, required = true,
                    description = "the id", length = 255)
            private Long id;

            private transient int a, b = 2;
            protected List<Map<String, Long>> nested;
            char c = '}';

            public ListThingsCmd() { super(); }
            @Override
            public <T> T get(Class<T> t) { if (x) { return null; } return t.cast(null); }

            public enum Mode { A("x") { void f() {} }, B; private final String v; Mode(String v) { this.v = v; } }
            interface Inner { String KEY = "k"; String value() default "v"; }
        }
        "#;

    #[test]
    fn parses_classes_annotations_and_fields() {
        let f = parse(SRC);
        assert_eq!(f.package, "com.example.api");
        assert_eq!(f.imports.len(), 2);
        assert!(f.imports[1].is_static && f.imports[1].wildcard);

        let names: Vec<_> = f.classes.iter().map(|c| c.binary_name.as_str()).collect();
        assert_eq!(
            names,
            [
                "com.example.api.ListThingsCmd$Mode",
                "com.example.api.ListThingsCmd$Inner",
                "com.example.api.ListThingsCmd"
            ]
        );

        let cmd = &f.classes[2];
        assert_eq!(cmd.extends.as_deref(), Some("BaseListCmd"));
        assert_eq!(cmd.implements, ["Foo", "Bar"]);
        let api = &cmd.annotations[0];
        assert_eq!(api.name, "APICommand");
        assert_eq!(api.args[0], ("name".into(), Expr::Ref("ListThingsCmd.APINAME".into())));
        assert_eq!(
            api.args[1].1,
            Expr::Concat(vec![Expr::Str("Lists ".into()), Expr::Str("things".into())])
        );
        assert_eq!(api.args[2].1, Expr::ClassLit("ThingResponse".into()));

        let fields: Vec<_> = cmd.fields.iter().map(|f| (f.name.as_str(), f.ty.as_str())).collect();
        assert_eq!(
            fields,
            [
                ("APINAME", "String"),
                ("MAP", "Map<String, String>"),
                ("id", "Long"),
                ("a", "int"),
                ("b", "int"),
                ("nested", "List<Map<String, Long>>"),
                ("c", "char"),
            ]
        );
        assert_eq!(cmd.fields[0].init, Some(Expr::Str("listThings".into())));
        assert_eq!(cmd.fields[1].init, None);
        assert!(cmd.fields[3].has("transient") && cmd.fields[4].has("transient"));
        let param = cmd.fields[2].annotation("Parameter").unwrap();
        assert_eq!(param.args.len(), 6);
        assert_eq!(param.args[5], ("length".into(), Expr::Num("255".into())));

        let inner = &f.classes[1];
        assert_eq!(inner.kind, Kind::Interface);
        assert_eq!(inner.fields.len(), 1);
    }
}
