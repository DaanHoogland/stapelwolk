// SPDX-License-Identifier: Apache-2.0

//! Storage context: primary pools, volumes, snapshots, disk offerings, image stores, object
//! storage and data motion. Owns the tables behind them.
//!
//! So far one query, for `listCapabilities`: whether a region-wide image store exists.

use sea_query::{Expr, ExprTrait, Query};
use stapelwolk_db::tables::cloud::ImageStore;
use stapelwolk_db::{Db, DbError};

/// Storage in the database.
#[derive(Clone, Debug)]
pub struct Storage {
    db: Db,
}

impl Storage {
    /// Storage on `db`.
    pub fn new(db: Db) -> Self {
        Storage { db }
    }

    /// Whether an image store that is not removed has region scope and the `Image` role, as
    /// `ImageStoreDao.findRegionImageStores` is non-empty.
    pub async fn region_image_stores_exist(&self) -> Result<bool, DbError> {
        let query = Query::select()
            .column(ImageStore::Id)
            .from(ImageStore::Table)
            .and_where(Expr::col(ImageStore::Scope).eq("REGION"))
            .and_where(Expr::col(ImageStore::Role).eq("Image"))
            .and_where(Expr::col(ImageStore::Removed).is_null())
            .limit(1)
            .to_owned();
        Ok(self.db.fetch_optional(&query).await?.is_some())
    }
}
