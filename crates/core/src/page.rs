// SPDX-License-Identifier: Apache-2.0

/// One page of a list API, following CloudStack's `page` / `pagesize` parameters.
///
/// `page` starts at 1. Without both parameters a list API returns everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Page {
    /// 1-based page number and page size, or `None` for an unpaged list.
    pub window: Option<(u32, u32)>,
}

impl Page {
    /// The SQL `OFFSET` and `LIMIT` for this page, if it is paged.
    pub fn offset_limit(self) -> Option<(u64, u64)> {
        self.window
            .map(|(page, size)| (u64::from(page.max(1) - 1) * u64::from(size), u64::from(size)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets() {
        assert_eq!(Page::default().offset_limit(), None);
        assert_eq!(Page { window: Some((3, 20)) }.offset_limit(), Some((40, 20)));
    }
}
