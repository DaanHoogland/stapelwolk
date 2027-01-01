// SPDX-License-Identifier: Apache-2.0

//! Request parameters, parsed the way CloudStack's dispatch chain does it.
//!
//! - [`Params::unpack`] is `ParamUnpackWorker`: names are lowercased, and `name[i].field=v`
//!   is collected into a map of index to fields.
//! - The getters on [`Params`] are `ParamProcessWorker`, one per `CommandType`: the required
//!   check, the validators, the conversion and the error texts. Generated command structs call
//!   them field by field, in the order Java processes the fields.
//!
//! Known differences: Java's `SimpleDateFormat` is lenient (it accepts `2026-13-45` and
//! trailing text) and `Float.valueOf` accepts forms such as `1f` or hex floats; these getters
//! do not. When the same name is sent twice in different case, Java keeps an unspecified one;
//! here the last one wins.

use std::collections::{BTreeMap, HashMap};

use stapelwolk_core::{ApiErrorCode, CsError};

use crate::response::{RoleType, Timestamp};

/// The kind of a parameter, CloudStack's `BaseCmd.CommandType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamType {
    /// `STRING`
    String,
    /// `UUID`: a UUID (or, for parameters without `since`, an internal id) of an entity.
    Uuid,
    /// `BOOLEAN`
    Boolean,
    /// `INTEGER`
    Integer,
    /// `LONG`
    Long,
    /// `SHORT`
    Short,
    /// `FLOAT`
    Float,
    /// `DOUBLE`
    Double,
    /// `DATE`
    Date,
    /// `LIST`: comma-separated values of the collection type.
    List,
    /// `MAP`: `name[i].field=value` pairs.
    Map,
    /// `OBJECT`: kept as sent.
    Object,
}

/// `ApiArgValidator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Validator {
    /// Not null and not empty (`UUID` and `STRING` parameters).
    NotNullOrEmpty,
    /// A number of at least 1 (`SHORT`, `INTEGER` and `LONG` parameters).
    PositiveNumber,
    /// Contains a UUID (`STRING` parameters).
    UuidString,
    /// A valid host name label (`STRING` parameters).
    RFCComplianceDomainName,
    /// A list of mount options with no shell-like content (`STRING` parameters).
    SafeMountCommandOptions,
}

/// What the parser needs to know about a parameter: its `@Parameter` annotation.
#[derive(Debug)]
pub struct ParamSpec {
    /// The parameter name, as annotated.
    pub name: &'static str,
    /// The Java field name, used in some error texts.
    pub field: &'static str,
    /// The parameter type.
    pub kind: ParamType,
    /// For `LIST`: the type of the elements.
    pub collection: ParamType,
    /// Must be present.
    pub required: bool,
    /// Maximum length of a `STRING` value, in UTF-16 code units as Java counts them.
    pub length: u32,
    /// The release that added it; empty for parameters older than 3.0, which also accept
    /// internal ids for `UUID` parameters.
    pub since: &'static str,
    /// For `UUID` parameters: the response class that names the entity (`entityType[0]`).
    pub entity_type: &'static str,
    /// Roles that may pass it; empty means everyone. Others' values are ignored.
    pub authorized: &'static [RoleType],
    /// Validators, in annotation order.
    pub validations: &'static [Validator],
    /// The description, for `listApis`.
    pub description: &'static str,
}

/// Translates entity UUIDs to internal ids. Shared by concurrent requests, so `Send + Sync`.
pub trait EntityResolver: Send + Sync {
    /// The internal id of the entity of `entity_type` (a response class such as
    /// `org.apache.cloudstack.api.response.ZoneResponse`) with this UUID, including removed
    /// entities, as `EntityManager.findByUuidIncludingRemoved` does.
    fn id_by_uuid(&self, entity_type: &str, uuid: &str) -> Option<i64>;
}

/// Finds no entity, as an empty database would. A stand-in until the registry from
/// `entityType` to table (ADR 0005) exists: every UUID parameter is then "not found".
pub struct NoEntities;

impl EntityResolver for NoEntities {
    fn id_by_uuid(&self, _entity_type: &str, _uuid: &str) -> Option<i64> {
        None
    }
}

/// What a parse needs besides the parameters.
pub struct ParseContext<'a> {
    /// The command name as Java's messages give it: the API name in lower case.
    pub command: String,
    /// The caller's role, for role-restricted parameters.
    pub caller: RoleType,
    /// For `UUID` parameters.
    pub resolver: &'a dyn EntityResolver,
    /// The server's offset from UTC, for dates without one.
    pub utc_offset_minutes: i32,
}

/// A map parameter: index to field to value.
pub type ParamMap = BTreeMap<i32, BTreeMap<String, String>>;

/// A parameter value after unpacking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamValue {
    /// A plain value.
    Str(String),
    /// Values sent as `name[i].field=value`.
    Map(ParamMap),
}

impl ParamValue {
    /// The value as Java's `toString()` gives it.
    pub(crate) fn text(&self) -> String {
        match self {
            ParamValue::Str(s) => s.clone(),
            ParamValue::Map(m) => {
                let entries: Vec<String> = m
                    .iter()
                    .map(|(i, fields)| {
                        let f: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
                        format!("{i}={{{}}}", f.join(", "))
                    })
                    .collect();
                format!("{{{}}}", entries.join(", "))
            }
        }
    }
}

/// Request parameters after unpacking.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Params {
    values: HashMap<String, ParamValue>,
}

const MALFORMED: &str =
    "; if specifying an object array, please use parameter[index].field=XXX, e.g. userGroupList[0].group=httpGroup";

impl Params {
    /// `ParamUnpackWorker`: lowercases names and collects `name[i].field=value`.
    pub fn unpack<K: AsRef<str>, V: Into<String>>(raw: impl IntoIterator<Item = (K, V)>) -> Result<Params, CsError> {
        let mut values: HashMap<String, ParamValue> = HashMap::new();
        for (key, value) in raw {
            let key = key.as_ref();
            let value = value.into();
            let malformed = || {
                CsError::new(
                    ApiErrorCode::MalformedParameter,
                    format!("Unable to decode parameter {key}{MALFORMED}"),
                )
            };
            let (Some(open), Some(last_open)) = (key.find('['), key.rfind('[')) else {
                values.insert(key.to_lowercase(), ParamValue::Str(value));
                continue;
            };
            if open != last_open {
                return Err(malformed());
            }
            if open == 0 {
                // Java only unpacks when `[` is past the first character.
                values.insert(key.to_lowercase(), ParamValue::Str(value));
                continue;
            }
            let close = key.find(']');
            let (Some(close), true) = (close, close == key.rfind(']')) else {
                return Err(malformed());
            };
            if close < open {
                return Err(malformed());
            }
            let field = match key.find('.') {
                Some(dot) if dot > close => &key[dot + 1..],
                _ => return Err(malformed()),
            };
            let index: i32 = key[open + 1..close].parse().map_err(|_| malformed())?;
            let entry = values
                .entry(key[..open].to_lowercase())
                .or_insert_with(|| ParamValue::Map(ParamMap::new()));
            if let ParamValue::Map(map) = entry {
                map.entry(index).or_default().insert(field.to_string(), value);
            }
        }
        Ok(Params { values })
    }

    /// The raw value of a parameter.
    pub fn get(&self, name: &str) -> Option<&ParamValue> {
        self.values.get(name)
    }

    /// The parameter names, for the unknown-parameter warning.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }

    /// The first steps for every parameter: role filter, presence, required non-empty, and
    /// the validators. `None` means: leave the field unset.
    fn present(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<&ParamValue>, CsError> {
        if !spec.authorized.is_empty() && !spec.authorized.contains(&cx.caller) {
            return Ok(None);
        }
        let Some(value) = self.values.get(spec.name) else {
            if spec.required {
                return Err(CsError::param(format!(
                    "Unable to execute API command {} due to missing parameter {}",
                    cx.command, spec.name
                )));
            }
            return Ok(None);
        };
        if spec.required && value.text().is_empty() {
            // Raised outside ParamProcessWorker's try block, so it reaches the client as the
            // InvalidParameterValueException itself.
            let text = invalid_arg(spec.name, "").text;
            return Err(CsError::invalid_parameter_value(text));
        }
        validate(spec, value, cx)?;
        Ok(Some(value))
    }

    /// `STRING`
    pub fn string(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<String>, CsError> {
        let Some(v) = self.present(spec, cx)? else {
            return Ok(None);
        };
        let text = v.text();
        let length = text.encode_utf16().count();
        if length > spec.length as usize {
            return Err(wrapped(
                cx,
                &format!(
                    "Value greater than max allowed length {} for param: {}",
                    spec.length, spec.field
                ),
            ));
        }
        Ok(Some(text))
    }

    /// `OBJECT`: the value as sent.
    pub fn object(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<String>, CsError> {
        Ok(self.present(spec, cx)?.map(ParamValue::text))
    }

    /// `BOOLEAN`: `Boolean.valueOf`, so anything but `true` (in any case) is false.
    pub fn boolean(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<bool>, CsError> {
        Ok(self.present(spec, cx)?.map(|v| v.text().eq_ignore_ascii_case("true")))
    }

    /// `INTEGER`: blank leaves the field unset.
    pub fn integer(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<i32>, CsError> {
        self.number(spec, cx, true)
    }

    /// `LONG`
    pub fn long(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<i64>, CsError> {
        self.number(spec, cx, false)
    }

    /// `SHORT`
    pub fn short(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<i16>, CsError> {
        self.number(spec, cx, false)
    }

    /// `FLOAT`: blank leaves the field unset.
    pub fn float(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<f32>, CsError> {
        self.decimal(spec, cx)
    }

    /// `DOUBLE`: blank leaves the field unset.
    pub fn double(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<f64>, CsError> {
        self.decimal(spec, cx)
    }

    fn number<T: std::str::FromStr>(
        &self,
        spec: &ParamSpec,
        cx: &ParseContext<'_>,
        blank_is_unset: bool,
    ) -> Result<Option<T>, CsError> {
        let Some(v) = self.present(spec, cx)? else {
            return Ok(None);
        };
        let text = v.text();
        if blank_is_unset && text.trim().is_empty() {
            return Ok(None);
        }
        text.parse().map(Some).map_err(|_| invalid_value(cx, &text, spec.name))
    }

    fn decimal<T: std::str::FromStr>(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<T>, CsError> {
        let Some(v) = self.present(spec, cx)? else {
            return Ok(None);
        };
        let text = v.text();
        if text.trim().is_empty() {
            return Ok(None);
        }
        // `Float.valueOf` and `Double.valueOf` ignore surrounding whitespace.
        text.trim()
            .parse()
            .map(Some)
            .map_err(|_| invalid_value(cx, &text, spec.name))
    }

    /// `UUID`: the internal id of the entity.
    pub fn uuid(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<i64>, CsError> {
        let Some(v) = self.present(spec, cx)? else {
            return Ok(None);
        };
        translate_uuid(&v.text(), spec, cx)
    }

    /// `DATE`
    pub fn date(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<Timestamp>, CsError> {
        let Some(v) = self.present(spec, cx)? else {
            return Ok(None);
        };
        let text = v.text();
        parse_date(&text, spec.field, cx.utc_offset_minutes)
            .map(Some)
            .ok_or_else(|| {
                CsError::param(format!(
                    "Unable to parse date {text} for command {}, please pass dates in the format mentioned in the api documentation",
                    cx.command
                ))
            })
    }

    /// `LIST` of `STRING` (or of a type Java does not convert, which gives an empty list).
    pub fn string_list(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<Vec<String>>, CsError> {
        let Some(v) = self.present(spec, cx)? else {
            return Ok(None);
        };
        if spec.collection != ParamType::String {
            return Ok(Some(Vec::new()));
        }
        Ok(Some(tokens(&v.text()).map(String::from).collect()))
    }

    /// `LIST` of `LONG` or `UUID`: internal ids.
    pub fn id_list(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<Vec<i64>>, CsError> {
        let Some(v) = self.present(spec, cx)? else {
            return Ok(None);
        };
        let text = v.text();
        let mut out = Vec::new();
        for token in tokens(&text) {
            match spec.collection {
                ParamType::Uuid => {
                    if let Some(id) = translate_uuid(token, spec, cx)? {
                        out.push(id);
                    }
                }
                _ => out.push(token.parse().map_err(|_| invalid_value(cx, &text, spec.name))?),
            }
        }
        Ok(Some(out))
    }

    /// `MAP`
    pub fn map(&self, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<ParamMap>, CsError> {
        match self.present(spec, cx)? {
            None => Ok(None),
            Some(ParamValue::Map(m)) => Ok(Some(m.clone())),
            // A plain value cannot be stored in the command's map field.
            Some(v @ ParamValue::Str(_)) => Err(invalid_value(cx, &v.text(), spec.name)),
        }
    }
}

/// `StringTokenizer(value, ",")`: empty tokens are skipped.
fn tokens(value: &str) -> impl Iterator<Item = &str> {
    value.split(',').filter(|t| !t.is_empty())
}

/// `Invalid value provided for API arg: <name>[ - <detail>]`, CloudStack's
/// `InvalidParameterValueException` text.
fn invalid_arg(name: &str, detail: &str) -> CsError {
    if detail.is_empty() {
        CsError::param(format!("Invalid value provided for API arg: {name}"))
    } else {
        CsError::param(format!("Invalid value provided for API arg: {name} - {detail}"))
    }
}

/// An `InvalidParameterValueException` raised while processing, as `ParamProcessWorker`
/// wraps it.
fn wrapped(cx: &ParseContext<'_>, message: &str) -> CsError {
    CsError::param(format!(
        "Unable to execute API command {} due to invalid value. {message}",
        cx.command
    ))
}

/// A conversion failure (`IllegalArgumentException`), as `ParamProcessWorker` reports it.
fn invalid_value(cx: &ParseContext<'_>, value: &str, name: &str) -> CsError {
    CsError::param(format!(
        "Unable to execute API command {} due to invalid value {value} for parameter {name}",
        cx.command
    ))
}

fn validate(spec: &ParamSpec, value: &ParamValue, cx: &ParseContext<'_>) -> Result<(), CsError> {
    let text = value.text();
    for v in spec.validations {
        match (v, spec.kind) {
            (Validator::NotNullOrEmpty, ParamType::Uuid | ParamType::String) if text.is_empty() => {
                return Err(wrapped(cx, &invalid_arg(spec.name, "").text));
            }
            (Validator::PositiveNumber, ParamType::Short | ParamType::Integer | ParamType::Long) => {
                let n: i64 = text.parse().map_err(|_| invalid_value(cx, &text, spec.name))?;
                if n < 1 {
                    return Err(wrapped(cx, &invalid_arg(spec.name, "").text));
                }
            }
            (Validator::UuidString, ParamType::String) if !is_uuid(&text) => {
                return Err(wrapped(cx, &invalid_arg(spec.name, "").text));
            }
            (Validator::RFCComplianceDomainName, ParamType::String) if !is_host_name_label(&text) => {
                let detail = "it can contain ASCII letters 'a' through 'z', the digits '0' through '9', and the hyphen ('-'), must be between 1 and 63 characters long, and can't start or end with \"-\" and can't start with digit";
                return Err(wrapped(cx, &invalid_arg(spec.name, detail).text));
            }
            (Validator::SafeMountCommandOptions, ParamType::String) => {
                if let Some(detail) = unsafe_mount_options(&text) {
                    return Err(wrapped(cx, &invalid_arg(spec.name, detail).text));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// `ParamProcessWorker.translateUuidToInternalId`.
fn translate_uuid(value: &str, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<i64>, CsError> {
    if value == "-1" {
        return Ok(Some(-1));
    }
    let pre3x = spec.since.is_empty();
    let uuid = is_uuid(value);
    if !pre3x && !uuid {
        // Java leaves the field unset.
        return Ok(None);
    }
    if pre3x
        && !uuid
        && let Ok(id) = value.parse::<i64>()
    {
        return natural(id, spec, cx);
    }
    match cx.resolver.id_by_uuid(spec.entity_type, value) {
        Some(id) => natural(id, spec, cx),
        None => Err(wrapped(
            cx,
            &format!(
                "Invalid parameter {} value={value} due to incorrect long value format, or entity does not exist or due to incorrect parameter annotation for the field in api cmd class.",
                spec.name
            ),
        )),
    }
}

fn natural(id: i64, spec: &ParamSpec, cx: &ParseContext<'_>) -> Result<Option<i64>, CsError> {
    if id < 1 {
        return Err(wrapped(cx, &invalid_arg(spec.name, "").text));
    }
    Ok(Some(id))
}

/// `UuidUtils.isUuid`: Xerces' `RegularExpression.matches` looks for the pattern anywhere in
/// the text, so a UUID with text around it passes.
pub fn is_uuid(s: &str) -> bool {
    const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
    let b = s.as_bytes();
    (0..b.len()).any(|start| {
        let mut i = start;
        for (g, len) in GROUPS.iter().enumerate() {
            if g > 0 {
                if b.get(i) != Some(&b'-') {
                    return false;
                }
                i += 1;
            }
            if i + len > b.len() || !b[i..i + len].iter().all(u8::is_ascii_hexdigit) {
                return false;
            }
            i += len;
        }
        true
    })
}

/// `NetUtils.verifyDomainNameLabel(value, true)`, after the blank check.
fn is_host_name_label(s: &str) -> bool {
    !s.trim().is_empty()
        && (1..=63).contains(&s.encode_utf16().count())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.starts_with(|c: char| c.is_ascii_digit())
}

/// `ApiArgValidator.validateSafeMountCommandOptions`: the detail text if the value is unsafe.
/// An empty value is allowed; otherwise every comma-separated option must be `key` or
/// `key=value`, keys from `[A-Za-z0-9_.-]` and values also from `+:/@!#%^~=`.
fn unsafe_mount_options(s: &str) -> Option<&'static str> {
    if s.is_empty() {
        return None;
    }
    let key_char = |c: char| c.is_ascii_alphanumeric() || "_.-".contains(c);
    let value_char = |c: char| key_char(c) || "+:/@!#%^~=".contains(c);
    let safe_option = |o: &str| {
        let (key, value) = match o.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (o, None),
        };
        !key.is_empty() && key.chars().all(key_char) && value.is_none_or(|v| v.chars().all(value_char))
    };
    // `split(",", -1)` keeps empty options, which do not match.
    if !s.split(',').all(safe_option) {
        return Some("contains unsupported or unsafe characters");
    }
    let lower = s.to_lowercase();
    if ["$(", "`", "&&", "||", ";", "|", ">", "<"]
        .iter()
        .any(|t| lower.contains(t))
    {
        return Some("contains code-like or unsafe content");
    }
    None
}

/// `ParamProcessWorker.parseAndSetDate`: an ISO 8601 date-time with an offset (several
/// variants), else `yyyy-MM-dd HH:mm:ss` or `yyyy-MM-dd` in the server's time zone. A plain
/// date for a field named `startDate` or `endDate` means the start or end of that day.
pub fn parse_date(s: &str, field: &str, utc_offset_minutes: i32) -> Option<Timestamp> {
    if let Some(t) = parse_offset_date_time(s) {
        return Some(t);
    }
    let local = |date: &str, h: i64, m: i64, sec: i64| {
        let days = days_from_date(date)?;
        let secs = days * 86_400 + h * 3600 + m * 60 + sec - i64::from(utc_offset_minutes) * 60;
        Some(Timestamp { epoch_seconds: secs })
    };
    if let Some((date, time)) = s.split_once(' ') {
        let (h, m, sec) = parse_time(time)?;
        return local(date, h, m, sec);
    }
    match field {
        "endDate" => local(s, 23, 59, 59),
        _ => local(s, 0, 0, 0),
    }
}

/// `yyyy-MM-ddTHH:mm:ss[.fraction](Z|±HH:mm|±HHmm)` and the legacy `...'Z'±HHmm`.
fn parse_offset_date_time(s: &str) -> Option<Timestamp> {
    let (date, rest) = s.split_once('T')?;
    let days = days_from_date(date)?;
    let time_end = rest.find(['Z', '+', '-'])?;
    let (time, zone) = rest.split_at(time_end);
    let time = time.split('.').next()?;
    let (h, m, sec) = parse_time(time)?;
    let zone = zone.strip_prefix('Z').filter(|z| !z.is_empty()).unwrap_or(zone);
    let offset = match zone {
        "Z" => 0,
        z => {
            let sign = if z.starts_with('-') { -1 } else { 1 };
            let digits: String = z[1..].chars().filter(char::is_ascii_digit).collect();
            if digits.len() != 4 || z[1..].len() > 5 {
                return None;
            }
            let hh: i64 = digits[..2].parse().ok()?;
            let mm: i64 = digits[2..].parse().ok()?;
            sign * (hh * 60 + mm)
        }
    };
    Some(Timestamp {
        epoch_seconds: days * 86_400 + h * 3600 + m * 60 + sec - offset * 60,
    })
}

fn parse_time(s: &str) -> Option<(i64, i64, i64)> {
    let mut parts = s.split(':');
    let h: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let sec: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || h > 23 || m > 59 || sec > 59 {
        return None;
    }
    Some((h, m, sec))
}

/// `yyyy-MM-dd` to days since 1970-01-01.
fn days_from_date(s: &str) -> Option<i64> {
    let mut parts = s.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::response::format_date;

    struct Zones;
    impl EntityResolver for Zones {
        fn id_by_uuid(&self, entity_type: &str, uuid: &str) -> Option<i64> {
            (entity_type.ends_with("ZoneResponse") && uuid == "9e3a5a5c-3d2b-4c1f-9a6e-1f2b3c4d5e6f").then_some(4)
        }
    }

    fn cx() -> ParseContext<'static> {
        ParseContext {
            command: "listzones".into(),
            caller: RoleType::User,
            resolver: &Zones,
            utc_offset_minutes: 0,
        }
    }

    const fn spec(name: &'static str, kind: ParamType) -> ParamSpec {
        ParamSpec {
            name,
            field: "field",
            kind,
            collection: ParamType::Object,
            required: false,
            length: 255,
            since: "4.0",
            entity_type: "org.apache.cloudstack.api.response.ZoneResponse",
            authorized: &[],
            validations: &[],
            description: "",
        }
    }

    #[test]
    fn unpacks_names_and_maps() {
        let p = Params::unpack([
            ("ZoneId", "z"),
            ("details[0].key", "a"),
            ("details[0].value", "1"),
            ("Details[1].key", "b"),
        ])
        .unwrap();
        assert_eq!(p.get("zoneid"), Some(&ParamValue::Str("z".into())));
        let ParamValue::Map(m) = p.get("details").unwrap() else {
            panic!()
        };
        assert_eq!(m[&0]["key"], "a");
        assert_eq!(m[&0]["value"], "1");
        assert_eq!(m[&1]["key"], "b");
        let err = Params::unpack([("details[0][1].key", "a")]).unwrap_err();
        assert_eq!(err.code, ApiErrorCode::MalformedParameter);
        assert!(Params::unpack([("details[x].key", "a")]).is_err());
        assert!(Params::unpack([("details[0]key", "a")]).is_err());
    }

    #[test]
    fn missing_required_and_empty_required() {
        let required = ParamSpec {
            required: true,
            ..spec("name", ParamType::String)
        };
        let p = Params::unpack(Vec::<(&str, &str)>::new()).unwrap();
        assert_eq!(
            p.string(&required, &cx()).unwrap_err().text,
            "Unable to execute API command listzones due to missing parameter name"
        );
        let p = Params::unpack([("name", "")]).unwrap();
        assert_eq!(
            p.string(&required, &cx()).unwrap_err().text,
            "Invalid value provided for API arg: name"
        );
    }

    #[test]
    fn conversions() {
        let p = Params::unpack([("n", "12"), ("b", "TRUE"), ("x", "abc"), ("blank", ""), ("l", "a,,b")]).unwrap();
        assert_eq!(p.integer(&spec("n", ParamType::Integer), &cx()).unwrap(), Some(12));
        assert_eq!(p.boolean(&spec("b", ParamType::Boolean), &cx()).unwrap(), Some(true));
        assert_eq!(p.boolean(&spec("x", ParamType::Boolean), &cx()).unwrap(), Some(false));
        assert_eq!(p.integer(&spec("blank", ParamType::Integer), &cx()).unwrap(), None);
        assert_eq!(
            p.long(&spec("x", ParamType::Long), &cx()).unwrap_err().text,
            "Unable to execute API command listzones due to invalid value abc for parameter x"
        );
        let list = ParamSpec {
            collection: ParamType::String,
            ..spec("l", ParamType::List)
        };
        assert_eq!(
            p.string_list(&list, &cx()).unwrap(),
            Some(vec!["a".to_string(), "b".to_string()])
        );
        let short = ParamSpec {
            length: 2,
            ..spec("x", ParamType::String)
        };
        assert_eq!(
            p.string(&short, &cx()).unwrap_err().text,
            "Unable to execute API command listzones due to invalid value. Value greater than max allowed length 2 for param: field"
        );
    }

    #[test]
    fn uuids() {
        let p = Params::unpack([
            ("zoneid", "9e3a5a5c-3d2b-4c1f-9a6e-1f2b3c4d5e6f"),
            ("other", "00000000-0000-0000-0000-000000000000"),
            ("num", "7"),
            ("neg", "-1"),
        ])
        .unwrap();
        let s = spec("zoneid", ParamType::Uuid);
        assert_eq!(p.uuid(&s, &cx()).unwrap(), Some(4));
        assert!(
            p.uuid(&spec("other", ParamType::Uuid), &cx())
                .unwrap_err()
                .text
                .contains("entity does not exist")
        );
        // Since 3.0, an internal id is silently ignored; before, it is accepted.
        assert_eq!(p.uuid(&spec("num", ParamType::Uuid), &cx()).unwrap(), None);
        assert_eq!(
            p.uuid(
                &ParamSpec {
                    since: "",
                    ..spec("num", ParamType::Uuid)
                },
                &cx()
            )
            .unwrap(),
            Some(7)
        );
        assert_eq!(p.uuid(&spec("neg", ParamType::Uuid), &cx()).unwrap(), Some(-1));
        assert!(is_uuid("x9e3a5a5c-3d2b-4c1f-9a6e-1f2b3c4d5e6fx"));
        assert!(!is_uuid("9e3a5a5c3d2b4c1f9a6e1f2b3c4d5e6f"));
    }

    #[test]
    fn roles_and_validators() {
        let admin_only = ParamSpec {
            authorized: &[RoleType::Admin],
            ..spec("n", ParamType::Long)
        };
        let p = Params::unpack([("n", "0")]).unwrap();
        assert_eq!(p.long(&admin_only, &cx()).unwrap(), None);
        let positive = ParamSpec {
            validations: &[Validator::PositiveNumber],
            ..spec("n", ParamType::Long)
        };
        assert_eq!(
            p.long(&positive, &cx()).unwrap_err().text,
            "Unable to execute API command listzones due to invalid value. Invalid value provided for API arg: n"
        );
        assert!(is_host_name_label("web-01"));
        assert!(!is_host_name_label("1web"));
        assert!(!is_host_name_label("-web"));
        assert_eq!(unsafe_mount_options(""), None);
        assert_eq!(
            unsafe_mount_options("vers=3,username=user@domain,password=p!#%^~"),
            None
        );
        assert_eq!(unsafe_mount_options("ro,soft"), None);
        for bad in [" ", "a b", "a,,b", "a,", "=x", "a;b", "k=v;"] {
            assert_eq!(
                unsafe_mount_options(bad),
                Some("contains unsupported or unsafe characters"),
                "{bad}"
            );
        }
    }

    #[test]
    fn dates() {
        let at = |s: &str, field: &str| parse_date(s, field, 60).map(|t| format_date(t, 0));
        assert_eq!(
            at("2026-12-23T10:15:00+0100", "d").as_deref(),
            Some("2026-12-23T09:15:00+0000")
        );
        assert_eq!(
            at("2026-12-23T10:15:00Z", "d").as_deref(),
            Some("2026-12-23T10:15:00+0000")
        );
        assert_eq!(
            at("2026-12-23T10:15:00.123456+01:00", "d").as_deref(),
            Some("2026-12-23T09:15:00+0000")
        );
        assert_eq!(
            at("2026-12-23 10:15:00", "d").as_deref(),
            Some("2026-12-23T09:15:00+0000")
        );
        assert_eq!(
            at("2026-12-23", "startDate").as_deref(),
            Some("2026-12-22T23:00:00+0000")
        );
        assert_eq!(at("2026-12-23", "endDate").as_deref(), Some("2026-12-23T22:59:59+0000"));
        assert_eq!(at("yesterday", "d"), None);
    }
}
