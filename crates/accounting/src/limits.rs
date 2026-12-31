// SPDX-License-Identifier: Apache-2.0

//! Resolving limits: [`Limits`].

use crate::source::{AccountingError, Source};

/// `Resource.RESOURCE_UNLIMITED`.
pub const UNLIMITED: i64 = -1;

/// `ResourceType.bytesToGiB`.
pub const BYTES_PER_GIB: i64 = 1024 * 1024 * 1024;

/// `Domain.ROOT_DOMAIN`.
pub const ROOT_DOMAIN: i64 = 1;

/// Who a limit is for, which picks the defaults: `max.domain.*`, `max.account.*` or
/// `max.project.*` (for accounts of type project).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OwnerKind {
    /// A domain.
    Domain,
    /// An account that is not a project's.
    Account,
    /// The account of a project.
    Project,
}

impl OwnerKind {
    fn key(self) -> &'static str {
        match self {
            OwnerKind::Domain => "domain",
            OwnerKind::Account => "account",
            OwnerKind::Project => "project",
        }
    }
}

/// CloudStack's `Resource.ResourceType`, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceType {
    /// `user_vm`
    UserVm,
    /// `public_ip`
    PublicIp,
    /// `volume`
    Volume,
    /// `snapshot`
    Snapshot,
    /// `template`
    Template,
    /// `project`
    Project,
    /// `network`
    Network,
    /// `vpc`
    Vpc,
    /// `cpu`
    Cpu,
    /// `memory`, in MiB.
    Memory,
    /// `primary_storage`, in bytes.
    PrimaryStorage,
    /// `secondary_storage`, in bytes.
    SecondaryStorage,
    /// `backup`
    Backup,
    /// `backup_storage`, in bytes.
    BackupStorage,
    /// `bucket`
    Bucket,
    /// `object_storage`, in bytes.
    ObjectStorage,
    /// `gpu`
    Gpu,
}

impl ResourceType {
    /// Every type, in CloudStack's order.
    pub const ALL: [ResourceType; 17] = [
        Self::UserVm,
        Self::PublicIp,
        Self::Volume,
        Self::Snapshot,
        Self::Template,
        Self::Project,
        Self::Network,
        Self::Vpc,
        Self::Cpu,
        Self::Memory,
        Self::PrimaryStorage,
        Self::SecondaryStorage,
        Self::Backup,
        Self::BackupStorage,
        Self::Bucket,
        Self::ObjectStorage,
        Self::Gpu,
    ];

    /// The name in `resource_limit.type` and `resource_count.type`.
    pub fn name(self) -> &'static str {
        match self {
            Self::UserVm => "user_vm",
            Self::PublicIp => "public_ip",
            Self::Volume => "volume",
            Self::Snapshot => "snapshot",
            Self::Template => "template",
            Self::Project => "project",
            Self::Network => "network",
            Self::Vpc => "vpc",
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::PrimaryStorage => "primary_storage",
            Self::SecondaryStorage => "secondary_storage",
            Self::Backup => "backup",
            Self::BackupStorage => "backup_storage",
            Self::Bucket => "bucket",
            Self::ObjectStorage => "object_storage",
            Self::Gpu => "gpu",
        }
    }

    /// `ResourceType.isStorageType`: counted in bytes, with defaults in GiB.
    pub fn is_storage(self) -> bool {
        matches!(
            self,
            Self::PrimaryStorage | Self::SecondaryStorage | Self::BackupStorage | Self::ObjectStorage
        )
    }

    /// The setting with the default limit for `owner`, as `ResourceLimitManagerImpl.configure`
    /// fills its maps: `max.<owner>.<type>`. Projects have no default for projects.
    pub fn default_setting(self, owner: OwnerKind) -> Option<String> {
        let suffix = match self {
            Self::UserVm => "user.vms",
            Self::PublicIp => "public.ips",
            Self::Volume => "volumes",
            Self::Snapshot => "snapshots",
            Self::Template => "templates",
            Self::Project if owner == OwnerKind::Project => return None,
            Self::Project => "projects",
            Self::Network => "networks",
            Self::Vpc => "vpcs",
            Self::Cpu => "cpus",
            Self::Memory => "memory",
            Self::PrimaryStorage => "primary.storage",
            Self::SecondaryStorage => "secondary.storage",
            Self::Backup => "backups",
            Self::BackupStorage => "backup.storage",
            Self::Bucket => "buckets",
            Self::ObjectStorage => "object.storage",
            Self::Gpu => "gpus",
        };
        Some(format!("max.{}.{suffix}", owner.key()))
    }

    /// Whether CloudStack reads the default with `ConfigKey.value()` (the value, else the
    /// default) rather than `ConfigurationDao.getValue` (the value column alone).
    pub fn default_is_config_key(self, owner: OwnerKind) -> bool {
        match self {
            Self::Gpu | Self::Project => true,
            Self::SecondaryStorage => owner != OwnerKind::Domain,
            _ => false,
        }
    }
}

/// A default as CloudStack applies it: negative is unlimited; storage is in GiB and becomes
/// bytes, with Java's `long` overflow.
fn apply_default(value: i64, ty: ResourceType) -> i64 {
    if value < 0 {
        UNLIMITED
    } else if ty.is_storage() {
        value.wrapping_mul(BYTES_PER_GIB)
    } else {
        value
    }
}

/// Resolves limits on a [`Source`].
#[derive(Debug, Clone)]
pub struct Limits<S> {
    source: S,
}

impl<S: Source + Sync> Limits<S> {
    /// On `source`.
    pub fn new(source: S) -> Self {
        Limits { source }
    }

    /// A domain's limit, where its own is unknown (`ApiDBUtils.findCorrectResourceLimitForDomain(type,
    /// domainId)`): unlimited for a domain that is not found or for ROOT; else its own limit,
    /// the nearest ancestor's below ROOT, or the default.
    pub async fn domain(&self, domain_id: i64, ty: ResourceType) -> Result<i64, AccountingError> {
        let Some(parent) = self.source.parent_domain(domain_id).await? else {
            return Ok(UNLIMITED);
        };
        if domain_id == ROOT_DOMAIN {
            return Ok(UNLIMITED);
        }
        if let Some(max) = self.source.own_limit(OwnerKind::Domain, domain_id, ty).await? {
            return Ok(max);
        }
        let mut next = parent;
        while let Some(id) = next {
            if id == ROOT_DOMAIN {
                break;
            }
            if let Some(max) = self.source.own_limit(OwnerKind::Domain, id, ty).await? {
                return Ok(max);
            }
            // CloudStack would fail on a removed ancestor; stop there instead.
            next = self.source.parent_domain(id).await?.flatten();
        }
        Ok(match self.source.default_limit(OwnerKind::Domain, ty).await? {
            Some(value) => apply_default(value, ty),
            None => UNLIMITED,
        })
    }

    /// A domain's limit given its own, as a `domain_view` row has it
    /// (`ApiDBUtils.findCorrectResourceLimitForDomain(limit, type, domainId)`).
    pub async fn domain_or(&self, own: Option<i64>, domain_id: i64, ty: ResourceType) -> Result<i64, AccountingError> {
        if domain_id == ROOT_DOMAIN {
            return Ok(UNLIMITED);
        }
        match own {
            Some(max) => Ok(max),
            None => self.domain(domain_id, ty).await,
        }
    }

    /// An account's limit given its own, as an `account_view` row has it
    /// (`findCorrectResourceLimitForAccount(accountId, limit, type)`): unlimited for root
    /// admins and accounts that are not found; else its own limit or the default.
    pub async fn account_or(
        &self,
        account_id: i64,
        own: Option<i64>,
        ty: ResourceType,
    ) -> Result<i64, AccountingError> {
        let Some(account_type) = self.source.account_type(account_id).await? else {
            return Ok(UNLIMITED);
        };
        if account_type.is_root_admin() {
            return Ok(UNLIMITED);
        }
        if let Some(max) = own {
            return Ok(max);
        }
        let kind = if account_type == stapelwolk_identity::AccountType::Project {
            OwnerKind::Project
        } else {
            OwnerKind::Account
        };
        Ok(match self.source.default_limit(kind, ty).await? {
            Some(value) => apply_default(value, ty),
            None => UNLIMITED,
        })
    }

    /// An account's limit (`findCorrectResourceLimitForAccount(account, type, null)`): as
    /// [`Self::account_or`] with its own limit read from `resource_limit`.
    pub async fn account(&self, account_id: i64, ty: ResourceType) -> Result<i64, AccountingError> {
        let own = self.source.own_limit(OwnerKind::Account, account_id, ty).await?;
        self.account_or(account_id, own, ty).await
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use stapelwolk_identity::AccountType;

    use super::*;

    /// ROOT (1) ⟵ a (2) ⟵ b (3) ⟵ c (4); accounts 10 (admin), 11 (normal), 12 (project).
    #[derive(Default)]
    struct Fake {
        limits: HashMap<(OwnerKind, i64, ResourceType), i64>,
        defaults: HashMap<(OwnerKind, ResourceType), i64>,
    }

    impl Source for Fake {
        async fn own_limit(&self, owner: OwnerKind, id: i64, ty: ResourceType) -> Result<Option<i64>, AccountingError> {
            let owner = if owner == OwnerKind::Project {
                OwnerKind::Account
            } else {
                owner
            };
            Ok(self.limits.get(&(owner, id, ty)).copied())
        }
        async fn parent_domain(&self, id: i64) -> Result<Option<Option<i64>>, AccountingError> {
            Ok(match id {
                1 => Some(None),
                2..=4 => Some(Some(id - 1)),
                _ => None,
            })
        }
        async fn account_type(&self, id: i64) -> Result<Option<AccountType>, AccountingError> {
            Ok(match id {
                10 => Some(AccountType::Admin),
                11 => Some(AccountType::Normal),
                12 => Some(AccountType::Project),
                _ => None,
            })
        }
        async fn default_limit(&self, owner: OwnerKind, ty: ResourceType) -> Result<Option<i64>, AccountingError> {
            if ty.default_setting(owner).is_none() {
                return Ok(None);
            }
            Ok(Some(self.defaults.get(&(owner, ty)).copied().unwrap_or(20)))
        }
    }

    fn block<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn domains_take_their_own_then_the_nearest_ancestor_below_root_then_the_default() {
        let mut fake = Fake::default();
        fake.limits.insert((OwnerKind::Domain, 1, ResourceType::UserVm), 1);
        fake.limits.insert((OwnerKind::Domain, 2, ResourceType::Volume), 7);
        fake.limits.insert((OwnerKind::Domain, 3, ResourceType::Volume), 8);
        fake.defaults.insert((OwnerKind::Domain, ResourceType::Cpu), -5);
        fake.defaults
            .insert((OwnerKind::Domain, ResourceType::PrimaryStorage), 3);
        let limits = Limits::new(fake);
        block(async {
            assert_eq!(limits.domain(1, ResourceType::Volume).await.unwrap(), UNLIMITED);
            assert_eq!(limits.domain(4, ResourceType::Volume).await.unwrap(), 8);
            assert_eq!(limits.domain(2, ResourceType::Volume).await.unwrap(), 7);
            // ROOT's own limits are never inherited.
            assert_eq!(limits.domain(4, ResourceType::UserVm).await.unwrap(), 20);
            assert_eq!(limits.domain(4, ResourceType::Cpu).await.unwrap(), UNLIMITED);
            assert_eq!(
                limits.domain(4, ResourceType::PrimaryStorage).await.unwrap(),
                3 * BYTES_PER_GIB
            );
            assert_eq!(limits.domain(99, ResourceType::Volume).await.unwrap(), UNLIMITED);
            assert_eq!(
                limits.domain_or(Some(5), 1, ResourceType::Volume).await.unwrap(),
                UNLIMITED
            );
            assert_eq!(limits.domain_or(Some(5), 4, ResourceType::Volume).await.unwrap(), 5);
            assert_eq!(limits.domain_or(None, 4, ResourceType::Volume).await.unwrap(), 8);
        });
    }

    #[test]
    fn accounts_take_their_own_then_the_account_or_project_default() {
        let mut fake = Fake::default();
        fake.limits.insert((OwnerKind::Account, 11, ResourceType::Vpc), 3);
        fake.limits.insert((OwnerKind::Account, 10, ResourceType::Vpc), 3);
        fake.defaults.insert((OwnerKind::Account, ResourceType::Network), 21);
        fake.defaults.insert((OwnerKind::Project, ResourceType::Network), 22);
        let limits = Limits::new(fake);
        block(async {
            assert_eq!(limits.account(10, ResourceType::Vpc).await.unwrap(), UNLIMITED);
            assert_eq!(limits.account(11, ResourceType::Vpc).await.unwrap(), 3);
            assert_eq!(limits.account(11, ResourceType::Network).await.unwrap(), 21);
            assert_eq!(limits.account(12, ResourceType::Network).await.unwrap(), 22);
            // Projects have no project limit.
            assert_eq!(limits.account(12, ResourceType::Project).await.unwrap(), UNLIMITED);
            assert_eq!(limits.account(99, ResourceType::Vpc).await.unwrap(), UNLIMITED);
            assert_eq!(limits.account_or(11, Some(4), ResourceType::Network).await.unwrap(), 4);
        });
    }

    #[test]
    fn default_settings_and_how_they_are_read() {
        assert_eq!(
            ResourceType::UserVm.default_setting(OwnerKind::Domain),
            Some("max.domain.user.vms".into())
        );
        assert_eq!(
            ResourceType::Memory.default_setting(OwnerKind::Project),
            Some("max.project.memory".into())
        );
        assert_eq!(ResourceType::Project.default_setting(OwnerKind::Project), None);
        assert!(ResourceType::Gpu.default_is_config_key(OwnerKind::Domain));
        assert!(ResourceType::SecondaryStorage.default_is_config_key(OwnerKind::Account));
        assert!(!ResourceType::SecondaryStorage.default_is_config_key(OwnerKind::Domain));
        assert!(!ResourceType::Backup.default_is_config_key(OwnerKind::Account));
        assert_eq!(apply_default(-1, ResourceType::PrimaryStorage), UNLIMITED);
        assert_eq!(
            apply_default(i64::MAX, ResourceType::ObjectStorage),
            i64::MAX.wrapping_mul(BYTES_PER_GIB)
        );
    }

    /// Every default exists in the settings of the target release.
    #[test]
    fn every_default_setting_is_in_the_spec() {
        let spec =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../spec/settings/24.0.0.json")).unwrap();
        for owner in [OwnerKind::Domain, OwnerKind::Account, OwnerKind::Project] {
            for ty in ResourceType::ALL {
                if let Some(name) = ty.default_setting(owner) {
                    assert!(
                        spec.contains(&format!("\"name\": \"{name}\"")),
                        "{name} is not in the spec"
                    );
                }
            }
        }
    }
}
