// SPDX-License-Identifier: Apache-2.0

//! Where limits come from: [`Source`], and [`DbSource`] on the database.

use std::fmt;
use std::future::Future;

use sea_query::{Expr, ExprTrait, Query};
use sqlx::Row as _;
use stapelwolk_config::{ConfigError, DbStore, Settings};
use stapelwolk_db::tables::cloud::ResourceLimit as RL;
use stapelwolk_db::{Db, DbError};
use stapelwolk_identity::{AccountType, Identity};

use crate::limits::{OwnerKind, ResourceType};

/// What can go wrong resolving a limit.
#[derive(Debug)]
pub enum AccountingError {
    /// The database.
    Db(DbError),
    /// Reading a default.
    Config(ConfigError),
    /// A default read as CloudStack's `ConfigurationDao.getValue` has no value; CloudStack
    /// does not start then.
    MissingDefault(String),
    /// A default is not a number; CloudStack does not start then either.
    BadDefault {
        /// The setting.
        name: String,
        /// Its value.
        value: String,
    },
}

impl fmt::Display for AccountingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AccountingError::Db(e) => write!(f, "{e}"),
            AccountingError::Config(e) => write!(f, "{e}"),
            AccountingError::MissingDefault(n) => write!(f, "setting {n} has no value"),
            AccountingError::BadDefault { name, value } => write!(f, "setting {name}: {value:?} is not a valid long"),
        }
    }
}

impl std::error::Error for AccountingError {}

impl From<DbError> for AccountingError {
    fn from(e: DbError) -> Self {
        AccountingError::Db(e)
    }
}

impl From<ConfigError> for AccountingError {
    fn from(e: ConfigError) -> Self {
        AccountingError::Config(e)
    }
}

/// The facts limit resolution reads. Removed domains and accounts are not found, as
/// CloudStack's `findById` leaves them out.
pub trait Source {
    /// The `max` of the untagged `resource_limit` row of a domain (`owner` is
    /// [`OwnerKind::Domain`]) or an account, if there is one
    /// (`ResourceLimitDao.findByOwnerIdAndTypeAndTag` with a `null` tag).
    fn own_limit(
        &self,
        owner: OwnerKind,
        id: i64,
        ty: ResourceType,
    ) -> impl Future<Output = Result<Option<i64>, AccountingError>> + Send;
    /// The parent of a domain: `None` if the domain is not found, `Some(None)` for ROOT.
    fn parent_domain(&self, id: i64) -> impl Future<Output = Result<Option<Option<i64>>, AccountingError>> + Send;
    /// The type of an account, if it is found.
    fn account_type(&self, id: i64) -> impl Future<Output = Result<Option<AccountType>, AccountingError>> + Send;
    /// The default limit for an owner kind and type as CloudStack reads it: the setting's
    /// value, unconverted; `None` if CloudStack has no default for the pair.
    fn default_limit(
        &self,
        owner: OwnerKind,
        ty: ResourceType,
    ) -> impl Future<Output = Result<Option<i64>, AccountingError>> + Send;
}

/// [`Source`] on the database.
#[derive(Clone)]
pub struct DbSource {
    db: Db,
    identity: Identity,
    settings: std::sync::Arc<Settings<DbStore, Identity>>,
}

impl DbSource {
    /// On `db`.
    pub fn new(db: Db) -> Self {
        let identity = Identity::new(db.clone());
        let settings = std::sync::Arc::new(Settings::new(DbStore::new(db.clone()), identity.clone()));
        DbSource { db, identity, settings }
    }
}

impl fmt::Debug for DbSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DbSource").finish_non_exhaustive()
    }
}

impl Source for DbSource {
    async fn own_limit(&self, owner: OwnerKind, id: i64, ty: ResourceType) -> Result<Option<i64>, AccountingError> {
        let owner_col = match owner {
            OwnerKind::Domain => RL::DomainId,
            OwnerKind::Account | OwnerKind::Project => RL::AccountId,
        };
        let query = Query::select()
            .column(RL::Max)
            .from(RL::Table)
            .and_where(Expr::col(RL::Type).eq(ty.name()))
            .and_where(Expr::col(owner_col).eq(id))
            .and_where(Expr::col(RL::Tag).is_null())
            .limit(1)
            .to_owned();
        match self.db.fetch_optional(&query).await? {
            Some(row) => Ok(Some(row.try_get::<i64, _>(RL::Max.name()).map_err(DbError::Sql)?)),
            None => Ok(None),
        }
    }

    async fn parent_domain(&self, id: i64) -> Result<Option<Option<i64>>, AccountingError> {
        Ok(self.identity.domain(id).await?.map(|d| d.parent))
    }

    async fn account_type(&self, id: i64) -> Result<Option<AccountType>, AccountingError> {
        Ok(self.identity.account(id).await?.map(|a| a.account_type))
    }

    async fn default_limit(&self, owner: OwnerKind, ty: ResourceType) -> Result<Option<i64>, AccountingError> {
        let Some(name) = ty.default_setting(owner) else {
            return Ok(None);
        };
        // `ConfigKey.value()` takes the default when the value is NULL; the settings read
        // with `ConfigurationDao.getValue` take the value column alone.
        let value = if ty.default_is_config_key(owner) {
            self.settings.global(&name).await?
        } else {
            self.settings.raw(&name).await?
        };
        let Some(value) = value else {
            return Err(AccountingError::MissingDefault(name));
        };
        value
            .parse::<i64>()
            .map(Some)
            .map_err(|_| AccountingError::BadDefault { name, value })
    }
}
