// SPDX-License-Identifier: Apache-2.0

//! `listDomains`, as `ListDomainsCmd.execute`, `QueryManagerImpl.searchForDomains` and
//! `DomainJoinDaoImpl.newDomainResponse` (CloudStack 24.0) compute it.
//!
//! The parent limits `ViewResponseHelper.createDomainResponse` copies from the parents' view
//! rows give the same limit as `ResourceLimitManagerImpl`'s walk up the domains, which
//! [`Limits`] does.
//!
//! Not supported yet, each answered with 432 rather than a wrong reply: callers other than
//! root admins, the `tags` filter, domains with resource tags, `showicon` for a domain with
//! an icon, and tagged resource limits (`resource.limit.host.tags` or
//! `resource.limit.storage.tags` set).

use stapelwolk_accounting::{DbSource, Limits, ROOT_DOMAIN, ResourceType, UNLIMITED};
use stapelwolk_config::{DbStore, Settings};
use stapelwolk_core::{CsError, RoleType};
use stapelwolk_db::tables::cloud::DomainViewRow;
use stapelwolk_governance::Governance;
use stapelwolk_identity::{DomainSearch, Identity};

use crate::dispatch::{Call, Handler, Reply};
use crate::generated::commands::{ListDomainsCmd, ListDomainsCmdByAdmin};
use crate::generated::responses::DomainResponse;
use crate::handlers::limits::{display, row_limits, set_limits};
use crate::handlers::{
    internal, java_hashmap_entries, not_yet, paging, pretty_path, tagged_limits, timestamp, wants_resources,
};
use crate::response::Response;
use crate::views::Views;

/// What `listDomains` needs from the contexts.
pub struct ListDomains {
    /// Domains, for the search.
    pub identity: Identity,
    /// `domain_view`.
    pub views: Views,
    /// Resource limits.
    pub limits: Limits<DbSource>,
    /// Settings: the page size and the tags of tagged limits.
    pub settings: Settings<DbStore, Identity>,
    /// `domain_details`.
    pub details: DbStore,
    /// Annotations, tags and icons.
    pub governance: Governance,
}

/// The parameters both command classes have.
struct Request {
    id: Option<i64>,
    level: Option<i32>,
    domain_name: Option<String>,
    list_all: bool,
    view_details: Option<Vec<String>>,
    show_icon: bool,
    tag: Option<String>,
    tags: bool,
    keyword: Option<String>,
    page: Option<i32>,
    page_size: Option<i32>,
}

macro_rules! request_from {
    ($cmd:ty) => {
        impl From<$cmd> for Request {
            fn from(c: $cmd) -> Self {
                Request {
                    id: c.id,
                    level: c.level,
                    domain_name: c.domain_name,
                    list_all: c.list_all.unwrap_or(false),
                    view_details: c.view_details,
                    show_icon: c.show_icon.unwrap_or(false),
                    tag: c.tag,
                    tags: c.tags.is_some_and(|t| !t.is_empty()),
                    keyword: c.keyword,
                    page: c.page,
                    page_size: c.page_size,
                }
            }
        }
    };
}
request_from!(ListDomainsCmd);
request_from!(ListDomainsCmdByAdmin);

impl ListDomains {
    async fn list(&self, call: Call, req: Request, full: bool) -> Result<Reply, CsError> {
        if call.caller != RoleType::Admin {
            return Err(not_yet("listDomains", "for callers other than root admins"));
        }
        if req.tags {
            return Err(not_yet("listDomains", "with the tags parameter"));
        }
        // searchForDomainIdsAndCount. A root admin sees every domain, so `listall` and the
        // access check on `id` change nothing.
        if let Some(id) = req.id
            && self.identity.domain(id).await.map_err(internal)?.is_none()
        {
            return Err(CsError::invalid_parameter_value(format!(
                "Domain id={id} doesn't exist"
            )));
        }
        let _ = req.list_all;
        let (offset, limit) = paging(&self.settings, req.page, req.page_size).await?;
        let search = DomainSearch {
            id: req.id,
            name: req.domain_name,
            level: req.level,
            path_prefix: None,
            keyword: req.keyword,
            offset,
            limit,
        };
        let (ids, count) = self.identity.search_domains(&search).await.map_err(internal)?;
        if count == 0 {
            return Ok(Reply::List {
                count: Some(0),
                items: Vec::new(),
                object_name: None,
            });
        }
        let resources = wants_resources(&req.view_details)?;
        let ids: Vec<u64> = ids.iter().map(|&i| i as u64).collect();
        let rows = self.views.domains(&ids).await.map_err(internal)?;

        // updateDomainResponse: tagged limits and icons, which this does not render yet.
        if resources && tagged_limits(&self.settings, req.tag.as_deref()).await? {
            return Err(not_yet(
                "listDomains",
                "with tagged resource limits (resource.limit.host.tags or resource.limit.storage.tags)",
            ));
        }

        let mut items: Vec<Box<dyn Response>> = Vec::with_capacity(rows.len());
        for row in &rows {
            let uuid = row.uuid.clone().unwrap_or_default();
            if self.governance.has_tags("Domain", &uuid).await.map_err(internal)? {
                return Err(not_yet("listDomains", "for domains with resource tags"));
            }
            if req.show_icon && self.governance.has_icon("Domain", &uuid).await.map_err(internal)? {
                return Err(not_yet("listDomains", "with showicon for domains with an icon"));
            }
            items.push(Box::new(self.response(row, &rows, full, resources, &call).await?));
        }
        Ok(Reply::List {
            count: Some(count),
            items,
            object_name: None,
        })
    }

    /// `DomainJoinDaoImpl.newDomainResponse`, after `createDomainResponse` found the parent.
    async fn response(
        &self,
        row: &DomainViewRow,
        rows: &[DomainViewRow],
        full: bool,
        resources: bool,
        call: &Call,
    ) -> Result<DomainResponse, CsError> {
        let id = row.id as i64;
        let parent = match row.parent {
            None => None,
            Some(p) => match rows.iter().find(|r| r.id == p) {
                Some(r) => Some(r.clone()),
                None => self.views.domains(&[p]).await.map_err(internal)?.into_iter().next(),
            },
        };
        let uuid = row.uuid.clone().unwrap_or_default();
        let mut r = DomainResponse {
            id: row.uuid.clone(),
            domain_name: row.name.clone(),
            level: Some(row.level),
            parent_domain_id: parent.as_ref().and_then(|p| p.uuid.clone()),
            parent_domain_name: parent.as_ref().and_then(|p| p.name.clone()),
            has_child: row.child_count > 0,
            network_domain: row.network_domain.clone(),
            path: Some(pretty_path(&row.path)),
            state: Some(row.state.clone()),
            created: row.created.map(timestamp),
            has_annotation: Some(
                self.governance
                    .has_annotations("DOMAIN", &uuid, call.caller == RoleType::Admin)
                    .await
                    .map_err(internal)?,
            ),
            ..DomainResponse::default()
        };
        if resources {
            self.set_limits(&mut r, row, full && id == ROOT_DOMAIN).await?;
        }
        let details = self.details.domain_details(id).await.map_err(internal)?;
        if !details.is_empty() {
            let capacity = details.len();
            r.details = Some(java_hashmap_entries(details, Some(capacity)));
        }
        Ok(r)
    }

    /// `DomainJoinDaoImpl.setResourceLimits` and the project limits after it.
    async fn set_limits(&self, r: &mut DomainResponse, row: &DomainViewRow, full_view: bool) -> Result<(), CsError> {
        let id = row.id as i64;
        let (own, totals) = row_limits!(row);
        let mut limits = [UNLIMITED; 17];
        for (i, ty) in ResourceType::ALL.into_iter().enumerate() {
            limits[i] = if ty == ResourceType::UserVm {
                // The instance limit alone takes the full view as "is ROOT"; the others check
                // the id.
                match (full_view, own[i]) {
                    (true, _) => UNLIMITED,
                    (false, Some(max)) => max,
                    (false, None) => self.limits.domain(id, ty).await.map_err(internal)?,
                }
            } else {
                self.limits.domain_or(own[i], id, ty).await.map_err(internal)?
            };
        }
        set_limits!(*r, display(&limits, &totals, full_view, None));
        Ok(())
    }
}

impl Handler<ListDomainsCmd> for ListDomains {
    async fn handle(&self, call: Call, cmd: ListDomainsCmd) -> Result<Reply, CsError> {
        self.list(call, cmd.into(), false).await
    }
}

impl Handler<ListDomainsCmdByAdmin> for ListDomains {
    async fn handle(&self, call: Call, cmd: ListDomainsCmdByAdmin) -> Result<Reply, CsError> {
        self.list(call, cmd.into(), true).await
    }
}
