// SPDX-License-Identifier: Apache-2.0

//! Read models: CloudStack's `*_view` tables, which the API layer owns (see ARCHITECTURE.md).
//!
//! The queries are the ones CloudStack's join DAOs run, so that rows come back in the same
//! order: an `id IN (...)` filter without `ORDER BY`, in batches of `detail.batch.query.size`
//! ids, as `DomainJoinDaoImpl.searchByIds` and its siblings do.

use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use stapelwolk_db::tables::cloud::{AccountView, AccountViewRow, DomainView, DomainViewRow, UserView, UserViewRow};
use stapelwolk_db::{Db, DbError};

/// The batch size CloudStack uses without `detail.batch.query.size`.
pub const DEFAULT_BATCH_SIZE: usize = 2000;

/// The read models on a database.
#[derive(Clone, Debug)]
pub struct Views {
    db: Db,
    batch_size: usize,
}

impl Views {
    /// Read models on `db`, fetching `batch_size` ids per query (`detail.batch.query.size`).
    pub fn new(db: Db, batch_size: usize) -> Self {
        Views {
            db,
            batch_size: batch_size.max(1),
        }
    }

    async fn by_ids<R>(
        &self,
        ids: &[u64],
        select: impl Fn(&[u64]) -> SelectStatement,
        decode: impl Fn(&stapelwolk_db::Row) -> Result<R, sqlx::Error>,
    ) -> Result<Vec<R>, DbError> {
        let mut out = Vec::with_capacity(ids.len());
        for batch in ids.chunks(self.batch_size) {
            for row in self.db.fetch_all(&select(batch)).await? {
                out.push(decode(&row).map_err(DbError::Sql)?);
            }
        }
        Ok(out)
    }

    /// `domain_view` rows of these domains, removed ones included
    /// (`DomainJoinDaoImpl.searchByIds`).
    pub async fn domains(&self, ids: &[u64]) -> Result<Vec<DomainViewRow>, DbError> {
        self.by_ids(
            ids,
            |batch| {
                Query::select()
                    .columns(DomainViewRow::COLUMNS)
                    .from(DomainView::Table)
                    .and_where(Expr::col(DomainView::Id).is_in(batch.iter().copied()))
                    .to_owned()
            },
            DomainViewRow::decode,
        )
        .await
    }

    /// `account_view` rows of these accounts, removed ones included
    /// (`AccountJoinDaoImpl.searchByIds`).
    pub async fn accounts(&self, ids: &[u64]) -> Result<Vec<AccountViewRow>, DbError> {
        self.by_ids(
            ids,
            |batch| {
                Query::select()
                    .columns(AccountViewRow::COLUMNS)
                    .from(AccountView::Table)
                    .and_where(Expr::col(AccountView::Id).is_in(batch.iter().copied()))
                    .to_owned()
            },
            AccountViewRow::decode,
        )
        .await
    }

    /// `user_view` rows of an account that are not removed
    /// (`UserAccountJoinDaoImpl.searchByAccountId`).
    pub async fn users_of_account(&self, account_id: u64) -> Result<Vec<UserViewRow>, DbError> {
        let query = Query::select()
            .columns(UserViewRow::COLUMNS)
            .from(UserView::Table)
            .and_where(Expr::col(UserView::AccountId).eq(account_id))
            .and_where(Expr::col(UserView::Removed).is_null())
            .to_owned();
        self.db
            .fetch_all(&query)
            .await?
            .iter()
            .map(|r| UserViewRow::decode(r).map_err(DbError::Sql))
            .collect()
    }
}
