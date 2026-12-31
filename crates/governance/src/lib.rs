// SPDX-License-Identifier: Apache-2.0

//! Governance context: resource tags, annotations and resource icons, which CloudStack
//! attaches to many kinds of resources by UUID and type. Owns `resource_tags`,
//! `annotations` and `resource_icon`.
//!
//! So far only what the list responses ask: whether a resource has any of them.

use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use stapelwolk_db::tables::cloud::{Annotations, ResourceIcon, ResourceTags};
use stapelwolk_db::{Db, DbError};

/// Tags, annotations and icons in the database.
#[derive(Clone, Debug)]
pub struct Governance {
    db: Db,
}

impl Governance {
    /// On `db`.
    pub fn new(db: Db) -> Self {
        Governance { db }
    }

    async fn any(&self, mut query: SelectStatement) -> Result<bool, DbError> {
        Ok(self.db.fetch_optional(query.limit(1)).await?.is_some())
    }

    /// `AnnotationDao.hasAnnotations`: whether the entity of `entity_type` (an
    /// `AnnotationService.EntityType` name, such as `DOMAIN`) with this UUID has annotations
    /// that are not removed; for callers that are not admins, only those not for admins only.
    pub async fn has_annotations(&self, entity_type: &str, uuid: &str, caller_is_admin: bool) -> Result<bool, DbError> {
        let mut q = Query::select();
        q.column(Annotations::Id)
            .from(Annotations::Table)
            .and_where(Expr::col(Annotations::EntityType).eq(entity_type))
            .and_where(Expr::col(Annotations::EntityUuid).eq(uuid))
            .and_where(Expr::col(Annotations::Removed).is_null());
        if !caller_is_admin {
            q.and_where(Expr::col(Annotations::AdminsOnly).eq(0));
        }
        self.any(q).await
    }

    /// Whether the resource of `resource_type` (a `ResourceObjectType` name, such as
    /// `Domain`) with this UUID has tags.
    pub async fn has_tags(&self, resource_type: &str, uuid: &str) -> Result<bool, DbError> {
        let q = Query::select()
            .column(ResourceTags::Id)
            .from(ResourceTags::Table)
            .and_where(Expr::col(ResourceTags::ResourceType).eq(resource_type))
            .and_where(Expr::col(ResourceTags::ResourceUuid).eq(uuid))
            .to_owned();
        self.any(q).await
    }

    /// Whether the resource of `resource_type` with this UUID has an icon that is not removed.
    pub async fn has_icon(&self, resource_type: &str, uuid: &str) -> Result<bool, DbError> {
        let q = Query::select()
            .column(ResourceIcon::Id)
            .from(ResourceIcon::Table)
            .and_where(Expr::col(ResourceIcon::ResourceType).eq(resource_type))
            .and_where(Expr::col(ResourceIcon::ResourceUuid).eq(uuid))
            .and_where(Expr::col(ResourceIcon::Removed).is_null())
            .to_owned();
        self.any(q).await
    }
}
