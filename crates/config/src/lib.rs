// SPDX-License-Identifier: Apache-2.0

//! Typed, scoped settings, the equivalent of CloudStack's `ConfigKey`.
//!
//! Settings are declared next to the code that uses them. Values come from the
//! `configuration` table and, for narrower scopes, from the matching `*_details` tables.
//! Names, scopes and defaults must match the target CloudStack release, so that
//! `listConfigurations` and `updateConfiguration` behave the same.
//!
//! [`Settings`] resolves values the way `ConfigKey.value()` and `valueInScope()` do (see
//! [`resolve`]), over a [`Store`] for the tables this crate owns and a [`Hierarchy`] for the
//! account and domain tree, which belongs to `identity`. [`DbStore`] is the `Store` on
//! `stapelwolk-db`.

mod error;
pub mod resolve;
mod store;

pub use error::ConfigError;
pub use resolve::{Hierarchy, Settings, Store};
pub use store::DbStore;

/// The scope a setting can be overridden at. The parent chain and bit values are the same as
/// CloudStack's `ConfigKey.Scope`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// The `configuration` table.
    Global,
    /// `data_center_details`
    Zone,
    /// `cluster_details`
    Cluster,
    /// `storage_pool_details`
    StoragePool,
    /// `mshost_details`
    ManagementServer,
    /// `image_store_details`
    ImageStore,
    /// `domain_details`
    Domain,
    /// `account_details`
    Account,
}

impl Scope {
    /// The next wider scope that a value is inherited from.
    pub const fn parent(self) -> Option<Scope> {
        match self {
            Self::Global => None,
            Self::Zone | Self::ManagementServer | Self::Domain => Some(Self::Global),
            Self::Cluster | Self::ImageStore => Some(Self::Zone),
            Self::StoragePool => Some(Self::Cluster),
            Self::Account => Some(Self::Domain),
        }
    }

    /// The scopes in a `configuration.scope` bitmask, in CloudStack's enum order.
    pub fn decode(bitmask: i64) -> Vec<Scope> {
        Self::ALL
            .into_iter()
            .filter(|s| bitmask & i64::from(s.bit()) != 0)
            .collect()
    }

    /// Every scope, in CloudStack's enum order.
    pub const ALL: [Scope; 8] = [
        Self::Global,
        Self::Zone,
        Self::Cluster,
        Self::StoragePool,
        Self::ManagementServer,
        Self::ImageStore,
        Self::Domain,
        Self::Account,
    ];

    /// The bit for this scope in the `configuration.scope` bitmask.
    pub const fn bit(self) -> u32 {
        match self {
            Self::Global => 1,
            Self::Zone => 1 << 1,
            Self::Cluster => 1 << 2,
            Self::StoragePool => 1 << 3,
            Self::ManagementServer => 1 << 4,
            Self::ImageStore => 1 << 5,
            Self::Domain => 1 << 6,
            Self::Account => 1 << 7,
        }
    }
}

/// The declaration of a setting. A crate or extension declares its settings as constants;
/// the config service registers them at startup.
#[derive(Debug, Clone, Copy)]
pub struct ConfigKey {
    /// Category shown in the UI, such as `Advanced`.
    pub category: &'static str,
    /// Setting name, such as `vm.allocation.algorithm`.
    pub name: &'static str,
    /// Default value as stored in the database.
    pub default: &'static str,
    /// Description shown in `listConfigurations`.
    pub description: &'static str,
    /// Whether a change applies without a restart.
    pub dynamic: bool,
    /// Scopes the setting can be set at, besides global.
    pub scopes: &'static [Scope],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scope_reaches_global() {
        for scope in [
            Scope::Account,
            Scope::StoragePool,
            Scope::ImageStore,
            Scope::ManagementServer,
        ] {
            let mut s = scope;
            while let Some(p) = s.parent() {
                s = p;
            }
            assert_eq!(s, Scope::Global);
        }
    }

    #[test]
    fn decodes_scope_bitmasks() {
        assert!(Scope::decode(0).is_empty());
        assert_eq!(Scope::decode(1), [Scope::Global]);
        assert_eq!(Scope::decode(64 | 128), [Scope::Domain, Scope::Account]);
        assert_eq!(Scope::decode(10), [Scope::Zone, Scope::StoragePool]);
    }
}
