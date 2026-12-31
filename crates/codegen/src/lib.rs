// SPDX-License-Identifier: Apache-2.0

//! Generates Rust code from the CloudStack contracts in `spec/`, at build time
//! (see `docs/adr/0005-generated-api-types.md`). Crates call it from their `build.rs` and
//! include the output from `OUT_DIR`; nothing generated is committed.
//!
//! The output is plain Rust source. It refers to the runtime types of the crate that
//! includes it, under `crate::response`, `crate::params` and `crate::dispatch`; the table
//! identifiers refer to `sea_query`.

mod commands;
mod responses;
mod rust;
mod spec;
pub mod tables;

pub use commands::commands;
pub use responses::responses;
pub use spec::{Spec, load};
