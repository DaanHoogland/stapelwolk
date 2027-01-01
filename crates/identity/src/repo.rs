// SPDX-License-Identifier: Apache-2.0

//! Reading accounts and domains.

use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::Row as _;
use stapelwolk_config::{ConfigError, Hierarchy};
use stapelwolk_db::tables::cloud::{Account as A, ApiKeypair as K, Domain as D, Roles as R};
use stapelwolk_db::{Db, DbError, Row};

use crate::model::{Account, AccountType, Domain, Role};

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

impl Identity {
    /// The account with this id in this domain, unless removed (`findActiveAccountById`).
    pub async fn account_in_domain(&self, id: i64, domain_id: i64) -> Result<Option<Account>, DbError> {
        let q = Self::accounts()
            .and_where(Expr::col(A::Id).eq(id))
            .and_where(Expr::col(A::DomainId).eq(domain_id))
            .to_owned();
        self.db.fetch_optional(&q).await?.map(|r| account(&r)).transpose()
    }

    /// The account with this name in this domain, unless removed (`findActiveAccount`).
    pub async fn account_by_name(&self, name: &str, domain_id: i64) -> Result<Option<Account>, DbError> {
        let q = Self::accounts()
            .and_where(Expr::col(A::AccountName).eq(name))
            .and_where(Expr::col(A::DomainId).eq(domain_id))
            .limit(1)
            .to_owned();
        self.db.fetch_optional(&q).await?.map(|r| account(&r)).transpose()
    }

    /// The ids of the accounts that are not removed and match `search`, in id order, and how
    /// many match in all, as `QueryManagerImpl.searchForAccountIdsAndCount` finds them. The
    /// system account and project accounts are never found.
    pub async fn search_accounts(&self, search: &AccountSearch) -> Result<(Vec<i64>, i64), DbError> {
        let mut filter = Query::select();
        filter
            .from(A::Table)
            .and_where(Expr::col((A::Table, A::Removed)).is_null())
            .and_where(Expr::col((A::Table, A::Type)).ne(5))
            .and_where(Expr::col((A::Table, A::Id)).ne(1));
        if search.exclude_domain_admins {
            filter.and_where(Expr::col((A::Table, A::Type)).ne(2));
        }
        if let Some(path) = &search.path_prefix {
            filter.inner_join(
                D::Table,
                Expr::col((D::Table, D::Id))
                    .equals((A::Table, A::DomainId))
                    .and(Expr::col((D::Table, D::Path)).like(format!("{path}%"))),
            );
        }
        if let Some(id) = search.id {
            filter.and_where(Expr::col((A::Table, A::Id)).eq(id));
        }
        if let Some(name) = &search.name {
            filter.and_where(Expr::col((A::Table, A::AccountName)).eq(name.as_str()));
        }
        if let Some(domain) = search.domain_id {
            filter.and_where(Expr::col((A::Table, A::DomainId)).eq(domain));
        }
        if let Some(t) = search.account_type {
            filter.and_where(Expr::col((A::Table, A::Type)).eq(t));
        }
        if let Some(state) = &search.state {
            filter.and_where(Expr::col((A::Table, A::State)).eq(state.as_str()));
        }
        if let Some(cleanup) = search.needs_cleanup {
            filter.and_where(Expr::col((A::Table, A::CleanupNeeded)).eq(cleanup));
        }
        match search.api_key_access {
            None => {}
            // CloudStack's EQ with a null value is IS NULL.
            Some(None) => {
                filter.and_where(Expr::col((A::Table, A::ApiKeyAccess)).is_null());
            }
            Some(Some(v)) => {
                filter.and_where(Expr::col((A::Table, A::ApiKeyAccess)).eq(v));
            }
        }
        if let Some(keyword) = &search.keyword {
            let like = format!("%{keyword}%");
            filter.and_where(
                Expr::col((A::Table, A::AccountName))
                    .like(like.clone())
                    .or(Expr::col((A::Table, A::State)).like(like)),
            );
        }

        let mut ids = filter.clone();
        ids.distinct()
            .column((A::Table, A::Id))
            .order_by((A::Table, A::Id), sea_query::Order::Asc);
        if let Some(limit) = search.limit {
            ids.limit(limit).offset(search.offset);
        }
        let ids = self
            .db
            .fetch_all(&ids)
            .await?
            .iter()
            .map(|r| r.try_get::<u64, _>(A::Id.name()).map(|v| v as i64).map_err(sql))
            .collect::<Result<Vec<_>, _>>()?;
        let count = filter
            .expr_as(Expr::col((A::Table, A::Id)).count_distinct(), "n")
            .to_owned();
        let count = match self.db.fetch_optional(&count).await? {
            Some(r) => r.try_get::<i64, _>("n").map_err(sql)?,
            None => 0,
        };
        Ok((ids, count))
    }

    /// The roles with these ids that are not removed, in id order (`RoleDao.searchByIds`).
    pub async fn roles(&self, ids: &[i64]) -> Result<Vec<Role>, DbError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let q = Query::select()
            .columns([R::Id, R::Uuid, R::Name, R::RoleType, R::PublicRole])
            .from(R::Table)
            .and_where(Expr::col(R::Id).is_in(ids.iter().copied()))
            .and_where(Expr::col(R::Removed).is_null())
            .order_by(R::Id, sea_query::Order::Asc)
            .to_owned();
        self.db
            .fetch_all(&q)
            .await?
            .iter()
            .map(|r| {
                Ok(Role {
                    id: r.try_get::<u64, _>(R::Id.name()).map_err(sql)? as i64,
                    uuid: r.try_get(R::Uuid.name()).map_err(sql)?,
                    name: r.try_get(R::Name.name()).map_err(sql)?,
                    role_type: r.try_get(R::RoleType.name()).map_err(sql)?,
                    public: r.try_get(R::PublicRole.name()).map_err(sql)?,
                })
            })
            .collect()
    }

    /// The API key of the newest key pair of a user that is not removed
    /// (`ApiKeyPairDao.getLastApiKeyCreatedByUser`), and whether it has one.
    pub async fn latest_api_key(&self, user_id: i64) -> Result<Option<String>, DbError> {
        let q = Query::select()
            .column(K::ApiKey)
            .from(K::Table)
            .and_where(Expr::col(K::UserId).eq(user_id))
            .and_where(Expr::col(K::Removed).is_null())
            .order_by(K::Id, sea_query::Order::Desc)
            .limit(1)
            .to_owned();
        match self.db.fetch_optional(&q).await? {
            Some(r) => Ok(Some(r.try_get(K::ApiKey.name()).map_err(sql)?)),
            None => Ok(None),
        }
    }
}

/// What [`Identity::search_accounts`] matches; every field narrows the search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountSearch {
    /// The account with this id.
    pub id: Option<i64>,
    /// Accounts with exactly this name.
    pub name: Option<String>,
    /// Accounts directly in this domain.
    pub domain_id: Option<i64>,
    /// Accounts in domains whose path starts with this.
    pub path_prefix: Option<String>,
    /// Accounts of this type (the `account.type` ordinal).
    pub account_type: Option<i32>,
    /// Accounts in this state.
    pub state: Option<String>,
    /// Accounts with `cleanup_needed` set to this.
    pub needs_cleanup: Option<bool>,
    /// Accounts with this `api_key_access`: `Some(None)` for those that inherit it.
    pub api_key_access: Option<Option<bool>>,
    /// Accounts whose name or state contains this.
    pub keyword: Option<String>,
    /// Leave out domain admin accounts, as for callers that are not admins.
    pub exclude_domain_admins: bool,
    /// How many to skip, with `limit`.
    pub offset: u64,
    /// At most this many; all without.
    pub limit: Option<u64>,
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
