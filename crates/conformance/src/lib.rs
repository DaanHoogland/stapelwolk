// SPDX-License-Identifier: Apache-2.0

//! Conformance harness: replays scenarios against a reference CloudStack and a target (later
//! Stapelwolk), normalises the responses and diffs them.
//!
//! - A [`scenario::Scenario`] is a list of API calls, kept as JSON in `scenarios/`.
//! - A [`target::Target`] answers a call with the raw response: status, content type, body.
//!   [`target::Remote`] is any server reachable over HTTP, through cloudstack-rs.
//! - `record` runs the scenarios against the reference and stores the normalised responses
//!   in `recordings/`. `compare` runs them against a target and diffs with the recordings.
//! - [`normalise`] replaces what differs between runs and servers (UUIDs, dates) with
//!   stable placeholders; [`diff`] compares the results, including key order.

pub mod diff;
pub mod normalise;
pub mod recording;
pub mod scenario;
pub mod stapelwolk;
pub mod target;
