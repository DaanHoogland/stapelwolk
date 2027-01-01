// SPDX-License-Identifier: Apache-2.0

//! Identity context: domains, accounts, users, projects, roles and their rules, API keys,
//! sessions, and the built-in password authenticator. Owns the tables behind these entities.
//!
//! So far the read side of accounts and domains: [`Identity`] finds them by id or UUID,
//! leaving out removed ones as CloudStack's `findById` does, and implements
//! `stapelwolk_config::Hierarchy`, so that settings can be resolved at account and domain
//! scope.

mod model;
mod repo;

pub use model::{Account, AccountType, Domain, Role};
pub use repo::{AccountSearch, DomainSearch, Identity};
