// SPDX-License-Identifier: Apache-2.0

//! CloudStack's `db.properties`.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::pool::DbError;

/// The connection settings of the `cloud` database in a CloudStack `db.properties`.
#[derive(Clone, PartialEq, Eq)]
pub struct DbProperties {
    /// `db.cloud.host`
    pub host: String,
    /// `db.cloud.port`
    pub port: u16,
    /// `db.cloud.name`
    pub name: String,
    /// `db.cloud.username`
    pub username: String,
    /// `db.cloud.password`
    pub password: String,
    /// `db.cloud.url.params`, such as `useSSL=false&serverTimezone=UTC`.
    pub url_params: String,
}

impl std::fmt::Debug for DbProperties {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbProperties")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("name", &self.name)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("url_params", &self.url_params)
            .finish()
    }
}

impl DbProperties {
    /// Reads a `db.properties` file.
    pub fn read(path: &Path) -> Result<DbProperties, DbError> {
        let text = fs::read_to_string(path).map_err(|e| DbError::Config(format!("{}: {e}", path.display())))?;
        DbProperties::parse(&text)
    }

    /// Parses the text of a `db.properties` file. Encrypted passwords (`ENC(...)`) are not
    /// supported yet: they need the key that `stapelwolk-crypto` will load.
    pub fn parse(text: &str) -> Result<DbProperties, DbError> {
        let map: HashMap<&str, &str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('!'))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim(), v.trim()))
            .collect();
        let get = |k: &str| map.get(k).map(|v| (*v).to_string());
        let required = |k: &str| get(k).ok_or_else(|| DbError::Config(format!("db.properties: {k} is not set")));
        let password = get("db.cloud.password").unwrap_or_default();
        if password.starts_with("ENC(") {
            return Err(DbError::Config(
                "db.properties: encrypted db.cloud.password is not supported yet".into(),
            ));
        }
        let port = get("db.cloud.port").unwrap_or_else(|| "3306".into());
        Ok(DbProperties {
            host: get("db.cloud.host").unwrap_or_else(|| "localhost".into()),
            port: port
                .parse()
                .map_err(|_| DbError::Config(format!("db.properties: bad db.cloud.port {port}")))?,
            name: get("db.cloud.name").unwrap_or_else(|| "cloud".into()),
            username: required("db.cloud.username")?,
            password,
            url_params: get("db.cloud.url.params").unwrap_or_default(),
        })
    }

    /// The value of a parameter in `db.cloud.url.params`.
    pub fn url_param(&self, name: &str) -> Option<&str> {
        self.url_params
            .split('&')
            .filter_map(|p| p.split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cloudstack_db_properties() {
        let p = DbProperties::parse(
            "# comment\ncluster.node.IP=127.0.0.1\ndb.cloud.username=cloud\ndb.cloud.password=secret\n\
             db.cloud.host=db.example\ndb.cloud.port=3307\ndb.cloud.name=cloud\n\
             db.cloud.url.params=prepStmtCacheSize=517&useSSL=false&serverTimezone=UTC\n",
        )
        .unwrap();
        assert_eq!(p.host, "db.example");
        assert_eq!(p.port, 3307);
        assert_eq!(p.username, "cloud");
        assert_eq!(p.url_param("usessl"), Some("false"));
        assert!(!format!("{p:?}").contains("secret"));
        assert!(DbProperties::parse("db.cloud.username=cloud\ndb.cloud.password=ENC(abc)\n").is_err());
        assert!(DbProperties::parse("db.cloud.password=x\n").is_err());
    }
}
