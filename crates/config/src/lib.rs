// SPDX-License-Identifier: Apache-2.0

//! Typed, scoped settings, the equivalent of CloudStack's `ConfigKey`.
//!
//! Settings are declared next to the code that uses them. Values come from the
//! `configuration` table and, for narrower scopes, from the matching `*_details` tables.
//! Names, scopes and defaults must match the target CloudStack release, so that
//! `listConfigurations` and `updateConfiguration` behave the same.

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
}
