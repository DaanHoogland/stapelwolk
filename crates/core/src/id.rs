// SPDX-License-Identifier: Apache-2.0

use std::fmt;

/// The internal, numeric primary key of a CloudStack row. It never leaves the server: the
/// API exposes UUIDs only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DbId(pub u64);

impl fmt::Display for DbId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A reference to an entity owned by another context: the internal id for joins inside the
/// server and the UUID for everything shown to clients. Contexts refer to each other only
/// through values like this.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EntityRef {
    /// Internal primary key.
    pub id: DbId,
    /// Public identifier, the `uuid` column.
    pub uuid: String,
}
