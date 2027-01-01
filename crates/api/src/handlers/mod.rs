// SPDX-License-Identifier: Apache-2.0

//! Handlers: commands translated into calls on the domain contexts, and their results into
//! response objects. The logic stays in the contexts; a handler only maps.

pub mod accounts;
pub mod capabilities;
pub mod domains;
pub(crate) mod limits;

use std::fmt::Display;

use stapelwolk_config::{DbStore, Settings};
use stapelwolk_core::{ApiErrorCode, CsError};
use stapelwolk_identity::Identity;

/// An unexpected failure, reported as Java reports an exception it did not expect: 530.
pub(crate) fn internal(e: impl Display) -> CsError {
    CsError::internal(e.to_string())
}

/// A feature a handler does not support yet: 432, as for a command without a handler,
/// rather than a reply that differs from CloudStack's.
pub(crate) fn not_yet(command: &str, what: &str) -> CsError {
    CsError::new(
        ApiErrorCode::UnsupportedAction,
        format!("{command} {what} is not supported by Stapelwolk yet"),
    )
}

/// A `DATETIME` column, which CloudStack stores in UTC, as a response date.
pub(crate) fn timestamp(t: sqlx::types::chrono::NaiveDateTime) -> crate::response::Timestamp {
    crate::response::Timestamp {
        epoch_seconds: t.and_utc().timestamp(),
    }
}

/// `ApiResponseHelper.getPrettyDomainPath`: `/a/b/` becomes `ROOT/a/b`.
pub(crate) fn pretty_path(path: &str) -> String {
    let mut p = format!("ROOT{path}");
    p.pop();
    p
}

/// The `details` parameter of `listDomains` and `listAccounts` (`ApiConstants.DomainDetails`):
/// whether the resource limits are wanted.
pub(crate) fn wants_resources(details: &Option<Vec<String>>) -> Result<bool, CsError> {
    let Some(details) = details.as_ref().filter(|d| !d.is_empty()) else {
        return Ok(true);
    };
    let mut resources = false;
    for d in details {
        match d.as_str() {
            "all" | "resource" => resources = true,
            "min" => {}
            _ => {
                return Err(CsError::invalid_parameter_value(
                    "The details parameter contains a non permitted value. The allowed values are [all, resource, min]",
                ));
            }
        }
    }
    Ok(resources)
}

/// Whether `ResourceLimitManagerImpl.updateTaggedResourceLimitsAndCountsForAccountsOrDomains`
/// would add tagged limits: a host or storage tag is configured (and is `tag`, if given).
pub(crate) async fn tagged_limits(settings: &Settings<DbStore, Identity>, tag: Option<&str>) -> Result<bool, CsError> {
    for name in ["resource.limit.host.tags", "resource.limit.storage.tags"] {
        let value = settings.global(name).await.map_err(internal)?.unwrap_or_default();
        if value.is_empty() {
            continue;
        }
        let mut tags = value.split(',').map(str::trim);
        let configured = match tag.filter(|t| !t.is_empty()) {
            Some(t) => tags.any(|x| x == t),
            None => true,
        };
        if configured {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `BaseListCmd`'s paging: the offset and the page size (`None` for all), from `page`,
/// `pagesize` and `default.page.size` (which caps `pagesize`; -1 for no cap).
///
/// CloudStack reads `default.page.size` once; Stapelwolk reads it per request, as it does
/// the default resource limits (see COMPATIBILITY.md).
pub(crate) async fn paging(
    settings: &Settings<DbStore, Identity>,
    page: Option<i32>,
    page_size: Option<i32>,
) -> Result<(u64, Option<u64>), CsError> {
    const UNLIMITED: i64 = -1;
    // ConfigurationManagerImpl: NumbersUtil.parseLong(getValue(...), 500).
    let max = settings
        .raw("default.page.size")
        .await
        .map_err(internal)?
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(500);
    if let Some(size) = page_size.map(i64::from) {
        if max != UNLIMITED && size > max {
            return Err(CsError::invalid_parameter_value(format!(
                "Page size can't exceed max allowed page size value: {max}"
            )));
        }
        if size == UNLIMITED && page.is_some() {
            return Err(CsError::invalid_parameter_value(
                "Can't specify page parameter when pagesize is -1 (Unlimited)",
            ));
        }
    }
    let size = page_size.map(i64::from).unwrap_or(max);
    if size == UNLIMITED {
        return Ok((0, None));
    }
    // A negative LIMIT is an SQL error in CloudStack.
    let size = u64::try_from(size).map_err(|_| internal(format!("invalid page size {size}")))?;
    let offset = match page {
        Some(p) if p > 0 => size.wrapping_mul(u64::from(p.unsigned_abs()) - 1),
        _ => 0,
    };
    Ok((offset, Some(size)))
}

/// Commons Lang's `BooleanUtils.toBoolean(String)`: true for `true`, `on`, `yes`, `y` and
/// `t`, in any case.
pub(crate) fn commons_boolean(v: Option<&str>) -> bool {
    v.is_some_and(|v| {
        ["true", "on", "yes", "y", "t"]
            .iter()
            .any(|t| v.eq_ignore_ascii_case(t))
    })
}

/// Java's `Boolean.parseBoolean`: true only for `true`, in any case.
pub(crate) fn parse_boolean(v: Option<&str>) -> bool {
    v.is_some_and(|v| v.eq_ignore_ascii_case("true"))
}

/// Java's `String.hashCode`.
fn java_hash(s: &str) -> i32 {
    s.encode_utf16()
        .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// The keys of a `new java.util.HashMap<>()` in the order it iterates them, with `keys` put
/// in that order.
pub(crate) fn java_hashmap_order<'a>(keys: &[&'a str]) -> Vec<&'a str> {
    let entries: Vec<(&str, ())> = keys.iter().map(|k| (*k, ())).collect();
    java_hashmap_entries(entries, None)
        .into_iter()
        .map(|(k, ())| k)
        .collect()
}

/// The entries of a `java.util.HashMap` in the order it iterates them, with `entries` put in
/// that order into a map made with `new HashMap<>(initial_capacity)` (or `new HashMap<>()`
/// for `None`). A key put again keeps its place and takes the later value.
///
/// The table starts at `tableSizeFor(initial_capacity)` buckets (16 without), doubles when
/// the size passes three quarters of it, and is iterated bucket by bucket, each bucket in
/// insertion order (a resize keeps that order). Buckets that Java turns into trees, at 8
/// keys in one bucket of a table of 64 or more, are not modelled.
pub(crate) fn java_hashmap_entries<K: AsRef<str>, V>(
    entries: Vec<(K, V)>,
    initial_capacity: Option<usize>,
) -> Vec<(K, V)> {
    let mut unique: Vec<(K, V)> = Vec::with_capacity(entries.len());
    for (k, v) in entries {
        match unique.iter_mut().find(|(u, _)| u.as_ref() == k.as_ref()) {
            Some(slot) => slot.1 = v,
            None => unique.push((k, v)),
        }
    }
    // The table size after all puts: tableSizeFor gives the first table, and each put that
    // takes the size past the threshold doubles it.
    let mut capacity = match initial_capacity {
        None => 16,
        Some(n) => n.max(1).next_power_of_two(),
    };
    for size in 1..=unique.len() {
        if size * 4 > capacity * 3 {
            capacity *= 2;
        }
    }
    let bucket = |k: &str| {
        // HashMap.hash: h ^ (h >>> 16), then the low bits for the table.
        let h = java_hash(k) as u32;
        ((h ^ (h >> 16)) as usize) & (capacity - 1)
    };
    // A stable sort keeps insertion order within a bucket.
    unique.sort_by_key(|(k, _)| bucket(k.as_ref()));
    unique
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_semantics() {
        assert_eq!(java_hash("hello"), 99_162_322);
        assert_eq!(java_hash("polygenelubricants"), i32::MIN);
        assert!(commons_boolean(Some("Yes")) && commons_boolean(Some("t")) && !commons_boolean(Some("1")));
        assert!(parse_boolean(Some("TRUE")) && !parse_boolean(Some("yes")) && !parse_boolean(None));
    }

    #[test]
    fn paths_and_details() {
        assert_eq!(pretty_path("/"), "ROOT");
        assert_eq!(pretty_path("/a/b/"), "ROOT/a/b");
        assert!(wants_resources(&None).unwrap());
        assert!(wants_resources(&Some(vec![])).unwrap());
        assert!(!wants_resources(&Some(vec!["min".into()])).unwrap());
        assert!(wants_resources(&Some(vec!["min".into(), "resource".into()])).unwrap());
        assert_eq!(wants_resources(&Some(vec!["ALL".into()])).unwrap_err().code.code(), 431);
    }

    #[test]
    fn hashmap_order() {
        // Java: new HashMap<>() with "b", "a", "c" put in that order iterates a, b, c.
        assert_eq!(java_hashmap_order(&["b", "a", "c"]), ["a", "b", "c"]);
    }

    /// Orders recorded from Java 11's `HashMap` (`java_hashmap_orders.txt`: the number of
    /// keys put, the initial capacity or `-` for none, and the keys as `keySet()` gives
    /// them), with "Aa" and "BB" sharing a hash and enough keys to force resizes.
    #[test]
    fn hashmap_matches_java() {
        let keys = [
            "max.account.user.vms",
            "vm.allocation.algorithm",
            "use.system.public.ips",
            "allow.user.expunge.recover.vm",
            "Aa",
            "BB",
            "network.throttling.rate",
            "x",
            "domain.a",
            "storage.overprovisioning.factor",
            "enable.dynamic.scale.vm",
            "kvm.ssh.to.agent",
            "remote.access.vpn.client.iprange",
            "umask",
            "y",
            "zone.vlan.capacity.notificationthreshold",
            "secstorage.allowed.internal.sites",
        ];
        for line in include_str!("java_hashmap_orders.txt").lines() {
            let mut f = line.splitn(3, ' ');
            let n: usize = f.next().unwrap().parse().unwrap();
            let cap = match f.next().unwrap() {
                "-" => None,
                c => Some(c.parse().unwrap()),
            };
            let want: Vec<&str> = f.next().unwrap_or("").split(',').filter(|k| !k.is_empty()).collect();
            let entries = keys[..n].iter().map(|k| (*k, ())).collect();
            let got: Vec<&str> = java_hashmap_entries(entries, cap)
                .into_iter()
                .map(|(k, ())| k)
                .collect();
            assert_eq!(got, want, "{line}");
        }
        // A key put twice keeps its first place and its last value.
        let twice = java_hashmap_entries(vec![("a", 1), ("b", 2), ("a", 3)], None);
        assert_eq!(twice, [("a", 3), ("b", 2)]);
    }
}
