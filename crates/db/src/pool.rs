// SPDX-License-Identifier: Apache-2.0

//! The connection pool and the schema-version gate.

use std::fmt;

use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::Row as _;
use sqlx::mysql::{MySqlConnectOptions, MySqlPool, MySqlPoolOptions, MySqlSslMode};

use crate::properties::DbProperties;
use crate::tables::cloud::Version;

/// What can go wrong with the database.
#[derive(Debug)]
pub enum DbError {
    /// Bad or missing connection settings.
    Config(String),
    /// An error from the database or the driver.
    Sql(sqlx::Error),
    /// A query value this crate cannot bind.
    Bind(String),
    /// The database is not at the release Stapelwolk targets.
    Version {
        /// The newest completed version in the `version` table, if any.
        found: Option<String>,
        /// The target release.
        expected: String,
    },
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DbError::Config(m) => write!(f, "database configuration: {m}"),
            DbError::Sql(e) => write!(f, "database: {e}"),
            DbError::Bind(m) => write!(f, "cannot bind query value: {m}"),
            DbError::Version {
                found: Some(v),
                expected,
            } => {
                write!(f, "the database is at CloudStack {v}, but Stapelwolk needs {expected}")
            }
            DbError::Version { found: None, expected } => {
                write!(f, "the database has no completed version; Stapelwolk needs {expected}")
            }
        }
    }
}

impl std::error::Error for DbError {}

impl From<sqlx::Error> for DbError {
    fn from(e: sqlx::Error) -> Self {
        DbError::Sql(e)
    }
}

/// A pool of connections to the `cloud` database.
#[derive(Clone, Debug)]
pub struct Db {
    pub(crate) pool: MySqlPool,
}

impl Db {
    /// Connects with the settings of a CloudStack `db.properties`. `useSSL` in
    /// `db.cloud.url.params` decides TLS: `true` requires it, `false` disables it, absent
    /// prefers it.
    pub async fn connect(props: &DbProperties) -> Result<Db, DbError> {
        let ssl = match props.url_param("useSSL").map(str::to_ascii_lowercase).as_deref() {
            Some("true") => MySqlSslMode::Required,
            Some("false") => MySqlSslMode::Disabled,
            _ => MySqlSslMode::Preferred,
        };
        let options = MySqlConnectOptions::new()
            .host(&props.host)
            .port(props.port)
            .username(&props.username)
            .password(&props.password)
            .database(&props.name)
            .ssl_mode(ssl);
        Ok(Db {
            pool: MySqlPoolOptions::new().connect_with(options).await?,
        })
    }

    /// Connects with a URL such as `mysql://user:password@host:3306/cloud`.
    pub async fn connect_url(url: &str) -> Result<Db, DbError> {
        Ok(Db {
            pool: MySqlPoolOptions::new().connect(url).await?,
        })
    }

    /// The newest completed version in the `version` table, as CloudStack's
    /// `VersionDaoImpl.getCurrentVersion` reads it.
    pub async fn current_version(&self) -> Result<Option<String>, DbError> {
        let query = Query::select()
            .column(Version::Version)
            .from(Version::Table)
            .and_where(Expr::col(Version::Step).eq("Complete"))
            .order_by(Version::Id, Order::Desc)
            .limit(1)
            .to_owned();
        Ok(match self.fetch_optional(&query).await? {
            Some(row) => Some(row.try_get::<String, _>(Version::Version.name())?),
            None => None,
        })
    }

    /// The schema-version gate: fails unless the database is at `expected`.
    pub async fn verify_version(&self, expected: &str) -> Result<(), DbError> {
        check_version(self.current_version().await?.as_deref(), expected)
    }
}

/// Compares a database version with the target release.
pub fn check_version(found: Option<&str>, expected: &str) -> Result<(), DbError> {
    match found {
        Some(v) if v == expected => Ok(()),
        _ => Err(DbError::Version {
            found: found.map(String::from),
            expected: expected.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_gate() {
        assert!(check_version(Some("24.0.0"), "24.0.0").is_ok());
        let err = check_version(Some("4.23.0.0"), "24.0.0").unwrap_err();
        assert_eq!(
            err.to_string(),
            "the database is at CloudStack 4.23.0.0, but Stapelwolk needs 24.0.0"
        );
        assert!(check_version(None, "24.0.0").is_err());
    }
}
