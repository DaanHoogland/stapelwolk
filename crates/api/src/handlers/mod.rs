// SPDX-License-Identifier: Apache-2.0

//! Handlers: commands translated into calls on the domain contexts, and their results into
//! response objects. The logic stays in the contexts; a handler only maps.

pub mod capabilities;

use std::fmt::Display;

use stapelwolk_core::CsError;

/// An unexpected failure, reported as Java reports an exception it did not expect: 530.
pub(crate) fn internal(e: impl Display) -> CsError {
    CsError::internal(e.to_string())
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

/// The keys of a `java.util.HashMap` in the order it iterates them, for up to 12 entries
/// inserted in `keys` order (one table of 16 buckets; within a bucket, insertion order).
pub(crate) fn java_hashmap_order<'a>(keys: &[&'a str]) -> Vec<&'a str> {
    let bucket = |k: &str| {
        // HashMap.hash: h ^ (h >>> 16), then the low 4 bits for 16 buckets.
        let h = java_hash(k) as u32;
        (h ^ (h >> 16)) & 15
    };
    let mut out: Vec<&str> = keys.to_vec();
    out.sort_by_key(|k| bucket(k));
    out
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
    fn hashmap_order() {
        // Java: new HashMap<>() with "b", "a", "c" put in that order iterates a, b, c.
        assert_eq!(java_hashmap_order(&["b", "a", "c"]), ["a", "b", "c"]);
    }
}
