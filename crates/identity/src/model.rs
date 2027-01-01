// SPDX-License-Identifier: Apache-2.0

//! Accounts and domains.

use stapelwolk_core::RoleType;

/// CloudStack's `Account.Type`, stored as its ordinal in `account.type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccountType {
    /// 0: a normal user account.
    Normal,
    /// 1: root admin.
    Admin,
    /// 2: domain admin.
    DomainAdmin,
    /// 3: resource domain admin.
    ResourceDomainAdmin,
    /// 4: read-only admin.
    ReadOnlyAdmin,
    /// 5: the account behind a project.
    Project,
    /// 6, or anything else.
    Unknown,
}

impl AccountType {
    /// From the `account.type` ordinal.
    pub fn from_ordinal(n: i64) -> Self {
        match n {
            0 => Self::Normal,
            1 => Self::Admin,
            2 => Self::DomainAdmin,
            3 => Self::ResourceDomainAdmin,
            4 => Self::ReadOnlyAdmin,
            5 => Self::Project,
            _ => Self::Unknown,
        }
    }

    /// `AccountManager.isRootAdmin`: `DomainChecker` grants `SystemCapability` to `ADMIN`
    /// accounts only.
    pub fn is_root_admin(self) -> bool {
        self == Self::Admin
    }

    /// `AccountManager.isAdmin`: root, domain, resource domain or read-only admin.
    pub fn is_admin(self) -> bool {
        matches!(
            self,
            Self::Admin | Self::DomainAdmin | Self::ResourceDomainAdmin | Self::ReadOnlyAdmin
        )
    }

    /// The role type with this account type, as `RoleType`'s constructor pairs them. Read-only
    /// admins and projects have none: `Unknown`.
    pub fn role_type(self) -> RoleType {
        match self {
            Self::Admin => RoleType::Admin,
            Self::ResourceDomainAdmin => RoleType::ResourceAdmin,
            Self::DomainAdmin => RoleType::DomainAdmin,
            Self::Normal => RoleType::User,
            Self::ReadOnlyAdmin | Self::Project | Self::Unknown => RoleType::Unknown,
        }
    }
}

/// An `account` row that is not removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// `id`
    pub id: i64,
    /// `uuid`
    pub uuid: Option<String>,
    /// `account_name`
    pub name: Option<String>,
    /// `type`
    pub account_type: AccountType,
    /// `role_id`
    pub role_id: Option<i64>,
    /// `domain_id`
    pub domain_id: Option<i64>,
    /// `state`, such as `enabled`.
    pub state: String,
}

/// A `roles` row that is not removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Role {
    /// `id`
    pub id: i64,
    /// `uuid`
    pub uuid: Option<String>,
    /// `name`
    pub name: Option<String>,
    /// `role_type`, the name of a `RoleType`, such as `Admin`.
    pub role_type: String,
    /// `public_role`
    pub public: bool,
}

/// A `domain` row that is not removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Domain {
    /// `id`
    pub id: i64,
    /// `uuid`
    pub uuid: Option<String>,
    /// `name`
    pub name: Option<String>,
    /// `parent`; `None` for ROOT.
    pub parent: Option<i64>,
    /// `path`, such as `/` or `/child/`.
    pub path: String,
    /// `level`: 0 for ROOT.
    pub level: i32,
    /// `state`, such as `Active`.
    pub state: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_types_and_roles() {
        assert_eq!(AccountType::from_ordinal(1), AccountType::Admin);
        assert_eq!(AccountType::from_ordinal(3).role_type(), RoleType::ResourceAdmin);
        assert_eq!(AccountType::from_ordinal(0).role_type(), RoleType::User);
        assert_eq!(AccountType::from_ordinal(42), AccountType::Unknown);
        assert!(AccountType::Admin.is_root_admin());
        assert!(!AccountType::DomainAdmin.is_root_admin());
        assert!(AccountType::ReadOnlyAdmin.is_admin());
        assert!(!AccountType::Normal.is_admin() && !AccountType::Project.is_admin());
    }
}
