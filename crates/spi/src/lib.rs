// SPDX-License-Identifier: Apache-2.0

//! Extension point contracts. Every extension point is a trait here with a contract version.
//! An implementation can be linked in, run as a separate process, or be a script; the core
//! cannot tell the difference. See `docs/EXTENSIONS.md`.

/// The kinds of extension points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ExtensionKind {
    /// Hypervisor driver.
    Hypervisor,
    /// Primary storage driver.
    PrimaryStorage,
    /// Image (secondary) store driver.
    ImageStore,
    /// Network provider.
    Network,
    /// User authenticator.
    Authenticator,
    /// Second authentication factor.
    SecondFactor,
    /// Deployment planner or allocator.
    Placement,
    /// Backup provider.
    Backup,
    /// Event sink.
    EventSink,
    /// Contributes API commands.
    Api,
}

/// A contract version, such as `primary-storage/1`. An extension states the contract it was
/// built against; the host accepts the same major version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Contract {
    /// The extension point.
    pub kind: ExtensionKind,
    /// Major version of its contract.
    pub major: u16,
}
