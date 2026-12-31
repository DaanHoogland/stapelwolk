// SPDX-License-Identifier: Apache-2.0

/// CloudStack's `RoleType`: the account type a field or command may be restricted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoleType {
    /// Root admin.
    Admin,
    /// Resource domain admin.
    ResourceAdmin,
    /// Domain admin.
    DomainAdmin,
    /// Normal user.
    User,
    /// No known role.
    Unknown,
}
