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

    /// The ids of the `Active` domains that are not removed and match `search`, in id order,
    /// and how many match in all, as `QueryManagerImpl.searchForDomainIdsAndCount` finds them
    /// with `searchAndCount`.
    pub async fn search_domains(&self, search: &DomainSearch) -> Result<(Vec<i64>, i64), DbError> {
        let mut filter = Query::select();
        filter
            .from(D::Table)
            .and_where(Expr::col(D::Removed).is_null())
            .and_where(Expr::col(D::State).eq("Active"));
        if let Some(id) = search.id {
            filter.and_where(Expr::col(D::Id).eq(id));
        }
        if let Some(name) = &search.name {
            filter.and_where(Expr::col(D::Name).eq(name.as_str()));
        }
        if let Some(level) = search.level {
            filter.and_where(Expr::col(D::Level).eq(level));
        }
        if let Some(path) = &search.path_prefix {
            // Java appends `%` to the path without escaping it, and so does this.
            filter.and_where(Expr::col(D::Path).like(format!("{path}%")));
        }
        if let Some(keyword) = &search.keyword {
            filter.and_where(Expr::col(D::Name).like(format!("%{keyword}%")));
        }

        let mut ids = filter.clone();
        ids.distinct().column(D::Id).order_by(D::Id, sea_query::Order::Asc);
        if let Some(limit) = search.limit {
            ids.limit(limit).offset(search.offset);
        }
        let ids = self
            .db
            .fetch_all(&ids)
            .await?
            .iter()
            .map(|r| r.try_get::<u64, _>(D::Id.name()).map(|v| v as i64).map_err(sql))
            .collect::<Result<Vec<_>, _>>()?;

        let count = filter.expr_as(Expr::col(D::Id).count_distinct(), "n").to_owned();
        let count = match self.db.fetch_optional(&count).await? {
            Some(r) => r.try_get::<i64, _>("n").map_err(sql)?,
            None => 0,
        };
        Ok((ids, count))
    }
}

/// What [`Identity::search_domains`] matches; every field narrows the search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DomainSearch {
    /// The domain with this id.
    pub id: Option<i64>,
    /// Domains with exactly this name (in the column's collation).
    pub name: Option<String>,
    /// Domains at this level.
    pub level: Option<i32>,
    /// Domains whose path starts with this, such as `/a/` for `a` and its subdomains.
    pub path_prefix: Option<String>,
    /// Domains whose name contains this.
    pub keyword: Option<String>,
    /// How many to skip, with `limit`.
    pub offset: u64,
    /// At most this many; all without.
    pub limit: Option<u64>,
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
