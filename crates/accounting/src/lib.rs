// SPDX-License-Identifier: Apache-2.0

//! Accounting context: resource limits and counts, and later usage events. Owns
//! `resource_limit` (and, when something writes counts, `resource_count`).
//!
//! So far it resolves limits as CloudStack's `ResourceLimitManagerImpl` does, for the
//! responses of `listDomains` and `listAccounts`:
//!
//! - **Domain** (`findCorrectResourceLimitForDomain`): ROOT is unlimited. Otherwise the
//!   domain's own limit, else the nearest ancestor's below ROOT, else the `max.domain.*`
//!   default.
//! - **Account** (`findCorrectResourceLimitForAccount`): root admin accounts are unlimited.
//!   Otherwise the account's own limit, else the `max.account.*` default, or for project
//!   accounts the `max.project.*` one.
//! - **Defaults**: a negative default means unlimited; storage defaults are in GiB and
//!   come back in bytes.
//!
//! One deliberate difference: CloudStack reads the defaults once at start-up, so a changed
//! default needs a restart. Stapelwolk reads them when they are needed.
//!
//! Only untagged limits so far; the tagged limits of host and storage tags come later.

mod limits;
mod source;

pub use limits::{BYTES_PER_GIB, Limits, OwnerKind, ROOT_DOMAIN, ResourceType, UNLIMITED};
pub use source::{AccountingError, DbSource, Source};
