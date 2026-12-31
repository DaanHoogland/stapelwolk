// SPDX-License-Identifier: Apache-2.0

use std::fmt;

use stapelwolk_db::DbError;

/// What can go wrong reading a setting.
#[derive(Debug)]
pub enum ConfigError {
    /// The database.
    Db(DbError),
    /// The setting is in the `Hidden` or `Secure` category, whose values are encrypted;
    /// decrypting needs `stapelwolk-crypto`.
    Encrypted(String),
    /// The value does not parse as the requested type, as Java's `valueOf` would fail.
    Parse {
        /// The setting.
        name: String,
        /// The value found.
        value: String,
        /// The type asked for.
        ty: &'static str,
    },
    /// A scope this crate cannot read yet.
    UnsupportedScope(crate::Scope),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Db(e) => write!(f, "{e}"),
            ConfigError::Encrypted(n) => write!(f, "setting {n} is encrypted; decryption is not supported yet"),
            ConfigError::Parse { name, value, ty } => write!(f, "setting {name}: {value:?} is not a valid {ty}"),
            ConfigError::UnsupportedScope(s) => write!(f, "settings at {s:?} scope are not supported yet"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl From<DbError> for ConfigError {
    fn from(e: DbError) -> Self {
        ConfigError::Db(e)
    }
}
