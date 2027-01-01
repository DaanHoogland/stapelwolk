// SPDX-License-Identifier: Apache-2.0

//! The [`Store`] on the database.

use sea_query::{Expr, ExprTrait, Query};
use sqlx::Row as _;
use stapelwolk_db::Db;
use stapelwolk_db::tables::cloud::{AccountDetails, Configuration, DomainDetails};

use crate::ConfigError;
use crate::resolve::{GlobalRow, Store};

/// Settings from the `configuration`, `account_details` and `domain_details` tables.
#[derive(Clone, Debug)]
pub struct DbStore {
    db: Db,
}

impl DbStore {
    /// A store on `db`.
    pub fn new(db: Db) -> Self {
        DbStore { db }
    }

    /// Every `domain_details` row of a domain, as `(name, value)` in the order the database
    /// returns them (`DomainDetailsDao.findDetails`, before it fills its `HashMap`). These
    /// include the domain's setting overrides, with the values as stored.
    pub async fn domain_details(&self, domain_id: i64) -> Result<Vec<(String, String)>, ConfigError> {
        let query = Query::select()
            .columns([DomainDetails::Name, DomainDetails::Value])
            .from(DomainDetails::Table)
            .and_where(Expr::col(DomainDetails::DomainId).eq(domain_id))
            .to_owned();
        let db = |e: sqlx::Error| ConfigError::Db(e.into());
        self.db
            .fetch_all(&query)
            .await?
            .iter()
            .map(|r| {
                Ok((
                    r.try_get(DomainDetails::Name.name()).map_err(db)?,
                    r.try_get(DomainDetails::Value.name()).map_err(db)?,
                ))
            })
            .collect()
    }

    /// Every `account_details` row of an account, as `(name, value)` in the order the database
    /// returns them (`AccountDetailsDao.findDetails`, before it fills its `HashMap`). These
    /// include the account's setting overrides, with the values as stored.
    pub async fn account_details(&self, account_id: i64) -> Result<Vec<(String, String)>, ConfigError> {
        let query = Query::select()
            .columns([AccountDetails::Name, AccountDetails::Value])
            .from(AccountDetails::Table)
            .and_where(Expr::col(AccountDetails::AccountId).eq(account_id))
            .to_owned();
        let db = |e: sqlx::Error| ConfigError::Db(e.into());
        self.db
            .fetch_all(&query)
            .await?
            .iter()
            .map(|r| {
                Ok((
                    r.try_get(AccountDetails::Name.name()).map_err(db)?,
                    r.try_get(AccountDetails::Value.name()).map_err(db)?,
                ))
            })
            .collect()
    }
}

impl Store for DbStore {
    async fn global(&self, name: &str) -> Result<Option<GlobalRow>, ConfigError> {
        let query = Query::select()
            .columns([
                Configuration::Value,
                Configuration::DefaultValue,
                Configuration::Category,
                Configuration::Scope,
            ])
            .from(Configuration::Table)
            .and_where(Expr::col(Configuration::Name).eq(name))
            .to_owned();
        let Some(row) = self.db.fetch_optional(&query).await? else {
            return Ok(None);
        };
        let get = |e: sqlx::Error| ConfigError::Db(e.into());
        Ok(Some(GlobalRow {
            value: row.try_get(Configuration::Value.name()).map_err(get)?,
            default_value: row.try_get(Configuration::DefaultValue.name()).map_err(get)?,
            category: row.try_get(Configuration::Category.name()).map_err(get)?,
            scope: row.try_get(Configuration::Scope.name()).map_err(get)?,
        }))
    }

    async fn account_detail(&self, account_id: i64, name: &str) -> Result<Option<String>, ConfigError> {
        let query = Query::select()
            .column(AccountDetails::Value)
            .from(AccountDetails::Table)
            .and_where(Expr::col(AccountDetails::AccountId).eq(account_id))
            .and_where(Expr::col(AccountDetails::Name).eq(name))
            .limit(1)
            .to_owned();
        self.value(&query, AccountDetails::Value.name()).await
    }

    async fn domain_detail(&self, domain_id: i64, name: &str) -> Result<Option<String>, ConfigError> {
        let query = Query::select()
            .column(DomainDetails::Value)
            .from(DomainDetails::Table)
            .and_where(Expr::col(DomainDetails::DomainId).eq(domain_id))
            .and_where(Expr::col(DomainDetails::Name).eq(name))
            .limit(1)
            .to_owned();
        self.value(&query, DomainDetails::Value.name()).await
    }
}

impl DbStore {
    async fn value(&self, query: &sea_query::SelectStatement, column: &str) -> Result<Option<String>, ConfigError> {
        match self.db.fetch_optional(query).await? {
            Some(row) => Ok(Some(
                row.try_get(column)
                    .map_err(|e: sqlx::Error| ConfigError::Db(e.into()))?,
            )),
            None => Ok(None),
        }
    }
}
