// SPDX-License-Identifier: Apache-2.0

//! Shared vocabulary for every Stapelwolk crate: entity references, API errors with
//! CloudStack's error codes, and pagination.

mod error;
mod id;
mod page;

pub use error::{ApiErrorCode, CsError, Result};
pub use id::{DbId, EntityRef};
pub use page::Page;

/// The CloudStack release whose external contracts (API, schema, agent protocol) this build
/// implements.
pub const TARGET_CLOUDSTACK_VERSION: &str = "4.22.0";
