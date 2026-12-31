// SPDX-License-Identifier: Apache-2.0

//! Response objects and how they are written.
//!
//! The response structs are generated from the API spec (see `generated`). Each one hands its
//! fields to a [`FieldWriter`] with the metadata CloudStack's Gson configuration acts on: the
//! roles that may see a field and whether it is sensitive. [`JsonWriter`] reproduces
//! `ApiResponseGsonHelper` and `ApiResponseSerializer`:
//!
//! - null fields are left out (the generated code does not call the writer for them);
//! - a field restricted to some roles is left out for any other caller;
//! - in the log form, sensitive fields are left out as well;
//! - dates are written as `yyyy-MM-dd'T'HH:mm:ssZ` in the server's time zone;
//! - strings are URL-encoded when `encode.api.response` is on (enums are not);
//! - numbers are written as Java's `toString` writes them.
//!
//! [`to_xml`] reproduces `ApiResponseSerializer.serializeResponseObjFieldsXML`, which differs:
//! only fields with `@SerializedName`; every scalar written with `toString`, XML-escaped and,
//! with `encode.api.response`, URL-encoded (enums and numbers too); dates neither; a list of
//! strings as repeated elements, unescaped; a list of responses as one element per item,
//! named after the field; lists of other types left out; maps as Java's `{k=v, ...}` text.

use std::fmt::Write;

/// CloudStack's `RoleType`: the account type a field or command may be restricted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoleType {
    /// Root admin.
    Admin,
    /// Resource domain admin.
    ResourceAdmin,
    /// Domain admin.
    DomainAdmin,
    /// Normal user.
    User,
    /// No known role.
    Unknown,
}

/// What a writer needs to know about a field.
#[derive(Debug)]
pub struct Field {
    /// The serialized name.
    pub name: &'static str,
    /// Roles that may see the field; empty means everyone.
    pub authorized: &'static [RoleType],
    /// Left out of logs.
    pub sensitive: bool,
    /// Serialized under its Java field name, without `@SerializedName`. Gson writes such
    /// fields to JSON; the XML serializer skips them.
    pub implicit_name: bool,
}

/// A point in time, written in the server's time zone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp {
    /// Seconds since 1970-01-01T00:00:00Z.
    pub epoch_seconds: i64,
}

/// A Java `BigDecimal`, kept as the text `BigDecimal.toString()` gives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decimal(pub String);

/// A field value handed to a [`FieldWriter`].
pub enum Value<'a> {
    /// A Java `String`.
    Str(&'a str),
    /// A Java enum constant, written by name.
    Name(&'a str),
    /// Any Java integer type.
    Int(i64),
    /// A Java `double`.
    F64(f64),
    /// A Java `float`.
    F32(f32),
    /// A Java `boolean`.
    Bool(bool),
    /// A Java `BigDecimal`.
    Decimal(&'a Decimal),
    /// A Java `Date`.
    Date(&'a Timestamp),
    /// A value carried as JSON.
    Json(&'a serde_json::Value),
    /// A list of strings.
    Strs(&'a [String]),
    /// A list of integers.
    Ints(&'a [i64]),
    /// A list of doubles.
    F64s(&'a [f64]),
    /// A `Map<String, String>`, in insertion order.
    Pairs(&'a [(String, String)]),
    /// A nested response object.
    Object(&'a dyn Response),
    /// A list of nested response objects.
    Objects(Vec<&'a dyn Response>),
}

/// Receives the fields of a response.
pub trait FieldWriter {
    /// Writes one field.
    fn write(&mut self, field: &Field, value: Value<'_>);
}

/// A CloudStack response object.
pub trait Response {
    /// The Java class this mirrors.
    fn java_class(&self) -> &'static str;
    /// Its Java superclasses, nearest first.
    fn java_ancestors(&self) -> &'static [&'static str];
    /// The object names CloudStack gives objects of this class. Several mean the command
    /// decides; `<commandresponse>` stands for the command's own response name.
    fn object_names(&self) -> &'static [&'static str];
    /// Hands each non-null field to `w`, in the order Gson writes them.
    fn write_fields(&self, w: &mut dyn FieldWriter);
}

/// How a response is being written.
#[derive(Debug, Clone, Copy)]
pub struct WriteOptions {
    /// The caller's role, for role-restricted fields.
    pub caller: RoleType,
    /// The log form: sensitive fields are left out.
    pub log: bool,
    /// `encode.api.response`: URL-encode strings.
    pub encode: bool,
    /// The server's offset from UTC, in minutes.
    pub utc_offset_minutes: i32,
}

/// Writes a response object as a JSON object, the way CloudStack's Gson setup does.
pub fn to_json(response: &dyn Response, options: &WriteOptions) -> String {
    let mut w = JsonWriter {
        out: String::new(),
        options,
        first: true,
    };
    w.object(response);
    w.out
}

struct JsonWriter<'o> {
    out: String,
    options: &'o WriteOptions,
    first: bool,
}

impl JsonWriter<'_> {
    fn object(&mut self, response: &dyn Response) {
        self.out.push('{');
        let first = std::mem::replace(&mut self.first, true);
        response.write_fields(self);
        self.first = first;
        self.out.push('}');
    }

    fn string(&mut self, s: &str, encode: bool) {
        if encode && self.options.encode {
            json_string(&mut self.out, &url_encode(s));
        } else {
            json_string(&mut self.out, s);
        }
    }

    fn value(&mut self, value: Value<'_>) {
        match value {
            Value::Str(s) => self.string(s, true),
            Value::Name(s) => self.string(s, false),
            Value::Int(i) => {
                let _ = write!(self.out, "{i}");
            }
            Value::F64(f) => self.out.push_str(&java_double(f)),
            Value::F32(f) => self.out.push_str(&java_float(f)),
            Value::Bool(b) => self.out.push_str(if b { "true" } else { "false" }),
            Value::Decimal(d) => self.out.push_str(&d.0),
            Value::Date(t) => json_string(&mut self.out, &format_date(*t, self.options.utc_offset_minutes)),
            Value::Json(j) => self.out.push_str(&j.to_string()),
            Value::Strs(v) => self.array(v.iter(), |w, s| w.string(s, true)),
            Value::Ints(v) => self.array(v.iter(), |w, i| {
                let _ = write!(w.out, "{i}");
            }),
            Value::F64s(v) => self.array(v.iter(), |w, f| w.out.push_str(&java_double(*f))),
            Value::Pairs(pairs) => {
                self.out.push('{');
                for (i, (k, v)) in pairs.iter().enumerate() {
                    if i > 0 {
                        self.out.push(',');
                    }
                    json_string(&mut self.out, k);
                    self.out.push(':');
                    self.string(v, true);
                }
                self.out.push('}');
            }
            Value::Object(o) => self.object(o),
            Value::Objects(v) => self.array(v.into_iter(), |w, o| w.object(o)),
        }
    }

    fn array<T>(&mut self, items: impl Iterator<Item = T>, mut each: impl FnMut(&mut Self, T)) {
        self.out.push('[');
        for (i, item) in items.enumerate() {
            if i > 0 {
                self.out.push(',');
            }
            each(self, item);
        }
        self.out.push(']');
    }
}

impl FieldWriter for JsonWriter<'_> {
    fn write(&mut self, field: &Field, value: Value<'_>) {
        if !field.authorized.is_empty() && !field.authorized.contains(&self.options.caller) {
            return;
        }
        if self.options.log && field.sensitive {
            return;
        }
        if !std::mem::replace(&mut self.first, false) {
            self.out.push(',');
        }
        json_string(&mut self.out, field.name);
        self.out.push(':');
        self.value(value);
    }
}

/// Writes a response object's fields as XML, wrapped in `<object_name>` unless `None`.
pub fn to_xml(response: &dyn Response, object_name: Option<&str>, options: &WriteOptions) -> String {
    let mut w = XmlWriter {
        out: String::new(),
        options,
    };
    w.object(response, object_name);
    w.out
}

struct XmlWriter<'o> {
    out: String,
    options: &'o WriteOptions,
}

impl XmlWriter<'_> {
    fn object(&mut self, response: &dyn Response, name: Option<&str>) {
        if let Some(n) = name {
            let _ = write!(self.out, "<{n}>");
        }
        response.write_fields(self);
        if let Some(n) = name {
            let _ = write!(self.out, "</{n}>");
        }
    }

    fn element(&mut self, name: &str, text: &str) {
        let _ = write!(self.out, "<{name}>{text}</{name}>");
    }

    /// `toString`, escaped and, if configured, URL-encoded.
    fn scalar(&mut self, name: &str, text: &str) {
        let escaped = xml_escape(text);
        let text = if self.options.encode {
            url_encode(&escaped)
        } else {
            escaped
        };
        self.element(name, &text);
    }
}

impl FieldWriter for XmlWriter<'_> {
    fn write(&mut self, field: &Field, value: Value<'_>) {
        if field.implicit_name || (!field.authorized.is_empty() && !field.authorized.contains(&self.options.caller)) {
            return;
        }
        if self.options.log && field.sensitive {
            return;
        }
        let name = field.name;
        match value {
            Value::Str(s) | Value::Name(s) => self.scalar(name, s),
            Value::Int(i) => self.scalar(name, &i.to_string()),
            Value::F64(f) => self.scalar(name, &java_double(f)),
            Value::F32(f) => self.scalar(name, &java_float(f)),
            Value::Bool(b) => self.scalar(name, if b { "true" } else { "false" }),
            Value::Decimal(d) => self.scalar(name, &d.0),
            Value::Date(t) => self.element(name, &format_date(*t, self.options.utc_offset_minutes)),
            Value::Json(j) => self.scalar(name, &java_to_string(j)),
            Value::Pairs(pairs) => {
                let entries: Vec<String> = pairs.iter().map(|(k, v)| format!("{k}={v}")).collect();
                self.scalar(name, &format!("{{{}}}", entries.join(", ")));
            }
            Value::Strs(items) => {
                for s in items {
                    self.element(name, s);
                }
            }
            // Java skips collections of anything but strings and response objects.
            Value::Ints(_) | Value::F64s(_) => {}
            Value::Object(o) => {
                // Java wraps a nested object in its own object name.
                let own = o.object_names().first().copied().unwrap_or("null");
                self.object(o, Some(own));
            }
            Value::Objects(items) => {
                for o in items {
                    self.object(o, Some(name));
                }
            }
        }
    }
}

/// Java's `toString` for a value carried as JSON: maps as `{k=v, ...}`, lists as `[a, b]`.
fn java_to_string(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "null".into(),
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(items) => {
            format!("[{}]", items.iter().map(java_to_string).collect::<Vec<_>>().join(", "))
        }
        serde_json::Value::Object(m) => {
            let entries: Vec<String> = m.iter().map(|(k, v)| format!("{k}={}", java_to_string(v))).collect();
            format!("{{{}}}", entries.join(", "))
        }
        other => other.to_string(),
    }
}

/// `ApiResponseSerializer.escapeSpecialXmlChars`.
pub(crate) fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            c => out.push(c),
        }
    }
    out
}

/// A JSON string as CloudStack writes it. Gson escapes HTML characters and the like as
/// `\uXXXX`, and `ApiResponseSerializer.unescape` turns every `\uXXXX` back into the
/// character, so only the short escapes remain.
pub(crate) fn json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Java's `URLEncoder.encode(s, UTF-8)` with `+` replaced by `%20`, as
/// `EncodedStringTypeAdapter` does.
fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'*' | b'_') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// `yyyy-MM-dd'T'HH:mm:ssZ`, for example `2026-12-23T10:15:00+0100`.
pub fn format_date(t: Timestamp, utc_offset_minutes: i32) -> String {
    let local = t.epoch_seconds + i64::from(utc_offset_minutes) * 60;
    let days = local.div_euclid(86_400);
    let secs = local.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let sign = if utc_offset_minutes < 0 { '-' } else { '+' };
    let off = utc_offset_minutes.unsigned_abs();
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}{sign}{:02}{:02}",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60,
        off / 60,
        off % 60
    )
}

/// Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, u32::try_from(m).unwrap_or(1), u32::try_from(d).unwrap_or(1))
}

/// Java's `Double.toString`: at least one decimal, and `1.0E10` notation outside
/// 10^-3 <= |x| < 10^7.
fn java_double(f: f64) -> String {
    java_number(f.is_finite(), f.abs(), f == 0.0, &format!("{f}"), &format!("{f:e}"))
}

/// Java's `Float.toString`, which follows the same rules as `Double.toString`.
fn java_float(f: f32) -> String {
    java_number(
        f.is_finite(),
        f64::from(f.abs()),
        f == 0.0,
        &format!("{f}"),
        &format!("{f:e}"),
    )
}

fn java_number(finite: bool, abs: f64, zero: bool, plain: &str, sci: &str) -> String {
    if !finite {
        return match plain {
            "NaN" => "NaN".into(),
            p if p.starts_with('-') => "-Infinity".into(),
            _ => "Infinity".into(),
        };
    }
    if zero || (1e-3..1e7).contains(&abs) {
        if plain.contains('.') {
            plain.to_string()
        } else {
            format!("{plain}.0")
        }
    } else {
        let (mantissa, exp) = sci.split_once('e').unwrap_or((sci, "0"));
        let mantissa = if mantissa.contains('.') {
            mantissa.to_string()
        } else {
            format!("{mantissa}.0")
        };
        format!("{mantissa}E{exp}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        let t = Timestamp {
            epoch_seconds: 1_766_484_900,
        };
        assert_eq!(format_date(t, 0), "2025-12-23T10:15:00+0000");
        assert_eq!(format_date(t, 60), "2025-12-23T11:15:00+0100");
        assert_eq!(format_date(t, -330), "2025-12-23T04:45:00-0530");
        assert_eq!(
            format_date(Timestamp { epoch_seconds: 0 }, 0),
            "1970-01-01T00:00:00+0000"
        );
    }

    #[test]
    fn numbers_as_java_writes_them() {
        assert_eq!(java_double(1.0), "1.0");
        assert_eq!(java_double(0.5), "0.5");
        assert_eq!(java_double(-2.25), "-2.25");
        assert_eq!(java_double(1e7), "1.0E7");
        assert_eq!(java_double(1.5e-4), "1.5E-4");
        assert_eq!(java_double(0.0), "0.0");
        assert_eq!(java_float(0.1), "0.1");
        assert_eq!(java_float(3.0), "3.0");
    }

    #[test]
    fn strings() {
        let mut s = String::new();
        json_string(&mut s, "a\"b\\c\n<d>&'=");
        assert_eq!(s, r#""a\"b\\c\n<d>&'=""#);
        assert_eq!(url_encode("a b+c/é"), "a%20b%2Bc%2F%C3%A9");
    }
}
