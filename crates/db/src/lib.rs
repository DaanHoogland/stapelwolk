// SPDX-License-Identifier: Apache-2.0

//! MySQL access over the existing CloudStack `cloud` and `cloud_usage` schemas (ADR 0003).
//!
//! - [`tables`]: an identifier enum per table and view, generated from `spec/schema`, so that
//!   queries name only tables and columns that exist. Crates declare the tables they own, and
//!   `cargo xtask check-tables` rejects the use of any other.
//! - [`Db`]: a connection pool, opened from CloudStack's `db.properties`, with the
//!   schema-version gate: Stapelwolk refuses a database that is not at the target release.
//! - Queries are built with `sea_query` and run here; [`Db::fetch_all`] and friends bind the
//!   values. Engine-specific SQL stays in this crate.

mod pool;
mod properties;
mod query;

pub use pool::{Db, DbError, check_version};
pub use properties::DbProperties;
pub use query::{Row, query_builder};

/// Identifiers for every table and view of the target release's schema.
#[allow(missing_docs, clippy::all, clippy::pedantic)]
pub mod tables {
    include!(concat!(env!("OUT_DIR"), "/tables.rs"));
}
