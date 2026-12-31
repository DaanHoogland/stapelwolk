// SPDX-License-Identifier: Apache-2.0

//! Shared vocabulary for every Stapelwolk crate: entity references, API errors with
//! CloudStack's error codes, and pagination.

mod error;
mod id;
mod page;
mod role;

pub use error::{ApiErrorCode, CS_INVALID_PARAMETER_VALUE, CS_SERVER_API_EXCEPTION, CsError, Result};
pub use id::{DbId, EntityRef};
pub use page::Page;
pub use role::RoleType;

/// The CloudStack release whose external contracts (API, schema, agent protocol) this build
/// implements. Until 24.0.0 is released, the contracts come from CloudStack's `main` branch.
pub const TARGET_CLOUDSTACK_VERSION: &str = "24.0.0";
