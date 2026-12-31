// SPDX-License-Identifier: Apache-2.0

//! Reading accounts and domains.

use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::Row as _;
use stapelwolk_config::{ConfigError, Hierarchy};
use stapelwolk_db::tables::cloud::{Account as A, Domain as D};
use stapelwolk_db::{Db, DbError, Row};

use crate::model::{Account, AccountType, Domain};

/// Accounts and domains in the database.
#[derive(Clone, Debug)]
pub struct Identity {
    db: Db,
}

fn sql(e: sqlx::Error) -> DbError {
    DbError::Sql(e)
}

impl Identity {
    /// Identity on `db`.
    pub fn new(db: Db) -> Self {
        Identity { db }
    }

    fn accounts() -> SelectStatement {
        Query::select()
            .columns([
                A::Id,
                A::Uuid,
                A::AccountName,
                A::Type,
                A::RoleId,
                A::DomainId,
                A::State,
            ])
            .from(A::Table)
            .and_where(Expr::col(A::Removed).is_null())
            .to_owned()
    }

    fn domains() -> SelectStatement {
        Query::select()
            .columns([D::Id, D::Uuid, D::Name, D::Parent, D::Path, D::Level, D::State])
            .from(D::Table)
            .and_where(Expr::col(D::Removed).is_null())
            .to_owned()
    }

    /// The account with this id, unless removed.
    pub async fn account(&self, id: i64) -> Result<Option<Account>, DbError> {
        let q = Self::accounts().and_where(Expr::col(A::Id).eq(id)).to_owned();
        self.db.fetch_optional(&q).await?.map(|r| account(&r)).transpose()
    }

    /// The account with this UUID, unless removed.
    pub async fn account_by_uuid(&self, uuid: &str) -> Result<Option<Account>, DbError> {
        let q = Self::accounts().and_where(Expr::col(A::Uuid).eq(uuid)).to_owned();
        self.db.fetch_optional(&q).await?.map(|r| account(&r)).transpose()
    }

    /// The domain with this id, unless removed.
    pub async fn domain(&self, id: i64) -> Result<Option<Domain>, DbError> {
        let q = Self::domains().and_where(Expr::col(D::Id).eq(id)).to_owned();
        self.db.fetch_optional(&q).await?.map(|r| domain(&r)).transpose()
    }

    /// The domain with this UUID, unless removed.
    pub async fn domain_by_uuid(&self, uuid: &str) -> Result<Option<Domain>, DbError> {
        let q = Self::domains().and_where(Expr::col(D::Uuid).eq(uuid)).to_owned();
        self.db.fetch_optional(&q).await?.map(|r| domain(&r)).transpose()
    }
}

fn account(r: &Row) -> Result<Account, DbError> {
    Ok(Account {
        id: r.try_get::<u64, _>(A::Id.name()).map_err(sql)? as i64,
        uuid: r.try_get(A::Uuid.name()).map_err(sql)?,
        name: r.try_get(A::AccountName.name()).map_err(sql)?,
        account_type: AccountType::from_ordinal(i64::from(r.try_get::<u32, _>(A::Type.name()).map_err(sql)?)),
        role_id: r
            .try_get::<Option<u64>, _>(A::RoleId.name())
            .map_err(sql)?
            .map(|v| v as i64),
        domain_id: r
            .try_get::<Option<u64>, _>(A::DomainId.name())
            .map_err(sql)?
            .map(|v| v as i64),
        state: r.try_get(A::State.name()).map_err(sql)?,
    })
}

fn domain(r: &Row) -> Result<Domain, DbError> {
    Ok(Domain {
        id: r.try_get::<u64, _>(D::Id.name()).map_err(sql)? as i64,
        uuid: r.try_get(D::Uuid.name()).map_err(sql)?,
        name: r.try_get(D::Name.name()).map_err(sql)?,
        parent: r
            .try_get::<Option<u64>, _>(D::Parent.name())
            .map_err(sql)?
            .map(|v| v as i64),
        path: r.try_get(D::Path.name()).map_err(sql)?,
        level: r.try_get(D::Level.name()).map_err(sql)?,
        state: r.try_get(D::State.name()).map_err(sql)?,
    })
}

/// The account and domain tree for resolving settings, as the scoped config storages walk it.
impl Hierarchy for Identity {
    async fn account_domain(&self, account_id: i64) -> Result<Option<i64>, ConfigError> {
        Ok(self.account(account_id).await?.and_then(|a| a.domain_id))
    }

    async fn parent_domain(&self, domain_id: i64) -> Result<Option<i64>, ConfigError> {
        Ok(self.domain(domain_id).await?.and_then(|d| d.parent))
    }

    async fn domain_exists(&self, domain_id: i64) -> Result<bool, ConfigError> {
        Ok(self.domain(domain_id).await?.is_some())
    }
}
