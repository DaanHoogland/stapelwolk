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

use stapelwolk_accounting::{BYTES_PER_GIB, DbSource, Limits, ROOT_DOMAIN, ResourceType, UNLIMITED};
use stapelwolk_config::{DbStore, Settings};
use stapelwolk_core::{ApiErrorCode, CsError, RoleType};
use stapelwolk_db::tables::cloud::DomainViewRow;
use stapelwolk_governance::Governance;
use stapelwolk_identity::{DomainSearch, Identity};

use crate::dispatch::{Call, Handler, Reply};
use crate::generated::commands::{ListDomainsCmd, ListDomainsCmdByAdmin};
use crate::generated::responses::DomainResponse;
use crate::handlers::{internal, java_hashmap_entries, paging};
use crate::response::{Response, Timestamp, java_double};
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

fn not_yet(what: &str) -> CsError {
    CsError::new(
        ApiErrorCode::UnsupportedAction,
        format!("listDomains {what} is not supported by Stapelwolk yet"),
    )
}

/// `ApiConstants.DomainDetails`: whether the resource limits are wanted.
fn wants_resources(details: &Option<Vec<String>>) -> Result<bool, CsError> {
    let Some(details) = details.as_ref().filter(|d| !d.is_empty()) else {
        return Ok(true);
    };
    let mut resources = false;
    for d in details {
        match d.as_str() {
            "all" | "resource" => resources = true,
            "min" => {}
            _ => {
                return Err(CsError::invalid_parameter_value(
                    "The details parameter contains a non permitted value. The allowed values are [all, resource, min]",
                ));
            }
        }
    }
    Ok(resources)
}

/// `ApiResponseHelper.getPrettyDomainPath`: `/a/b/` becomes `ROOT/a/b`.
fn pretty_path(path: &str) -> String {
    let mut p = format!("ROOT{path}");
    p.pop();
    p
}

/// The limit, total and available amount of one resource type, as `setResourceLimits` shows
/// them.
struct Shown {
    limit: String,
    total: i64,
    available: String,
}

fn show(limit: i64, total: Option<i64>, ty: ResourceType, full_view: bool) -> Shown {
    let unlimited = full_view || limit == UNLIMITED;
    let (limit, total) = if ty.is_storage() {
        (limit / BYTES_PER_GIB, total.unwrap_or(0) / BYTES_PER_GIB)
    } else {
        (limit, total.unwrap_or(0))
    };
    let shown = |v: i64| {
        if unlimited {
            "Unlimited".to_string()
        } else {
            v.to_string()
        }
    };
    Shown {
        limit: shown(limit),
        total,
        available: shown(limit - total),
    }
}

impl ListDomains {
    async fn list(&self, call: Call, req: Request, full: bool) -> Result<Reply, CsError> {
        if call.caller != RoleType::Admin {
            return Err(not_yet("for callers other than root admins"));
        }
        if req.tags {
            return Err(not_yet("with the tags parameter"));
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
        if resources && self.tagged_limits(req.tag.as_deref()).await? {
            return Err(not_yet(
                "with tagged resource limits (resource.limit.host.tags or resource.limit.storage.tags)",
            ));
        }

        let mut items: Vec<Box<dyn Response>> = Vec::with_capacity(rows.len());
        for row in &rows {
            let uuid = row.uuid.clone().unwrap_or_default();
            if self.governance.has_tags("Domain", &uuid).await.map_err(internal)? {
                return Err(not_yet("for domains with resource tags"));
            }
            if req.show_icon && self.governance.has_icon("Domain", &uuid).await.map_err(internal)? {
                return Err(not_yet("with showicon for domains with an icon"));
            }
            items.push(Box::new(self.response(row, &rows, full, resources, &call).await?));
        }
        Ok(Reply::List {
            count: Some(count),
            items,
            object_name: None,
        })
    }

    /// Whether `ResourceLimitManagerImpl.updateTaggedResourceLimitsAndCountsForAccountsOrDomains`
    /// would add tagged limits: a host or storage tag is configured (and is `tag`, if given).
    async fn tagged_limits(&self, tag: Option<&str>) -> Result<bool, CsError> {
        for name in ["resource.limit.host.tags", "resource.limit.storage.tags"] {
            let value = self.settings.global(name).await.map_err(internal)?.unwrap_or_default();
            if value.is_empty() {
                continue;
            }
            let mut tags = value.split(',').map(str::trim);
            let configured = match tag.filter(|t| !t.is_empty()) {
                Some(t) => tags.any(|x| x == t),
                None => true,
            };
            if configured {
                return Ok(true);
            }
        }
        Ok(false)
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
            created: row.created.map(|c| Timestamp {
                epoch_seconds: c.and_utc().timestamp(),
            }),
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
        let limit = |own: Option<i64>, ty: ResourceType| async move {
            self.limits.domain_or(own, id, ty).await.map_err(internal)
        };
        // The instance limit alone takes the full view as "is ROOT"; the others check the id.
        let vm = if full_view {
            UNLIMITED
        } else {
            match row.vm_limit {
                Some(own) => own,
                None => self.limits.domain(id, ResourceType::UserVm).await.map_err(internal)?,
            }
        };
        let s = show(vm, row.vm_total, ResourceType::UserVm, full_view);
        (r.vm_limit, r.vm_total, r.vm_available) = (Some(s.limit), Some(s.total), Some(s.available));
        macro_rules! set {
            ($own:ident, $total:ident, $ty:expr, $l:ident, $t:ident, $a:ident) => {{
                let s = show(limit(row.$own, $ty).await?, row.$total, $ty, full_view);
                (r.$l, r.$t, r.$a) = (Some(s.limit), Some(s.total), Some(s.available));
            }};
        }
        set!(
            ip_limit,
            ip_total,
            ResourceType::PublicIp,
            ip_limit,
            ip_total,
            ip_available
        );
        set!(
            volume_limit,
            volume_total,
            ResourceType::Volume,
            volume_limit,
            volume_total,
            volume_available
        );
        set!(
            snapshot_limit,
            snapshot_total,
            ResourceType::Snapshot,
            snapshot_limit,
            snapshot_total,
            snapshot_available
        );
        set!(
            template_limit,
            template_total,
            ResourceType::Template,
            template_limit,
            template_total,
            template_available
        );
        set!(
            network_limit,
            network_total,
            ResourceType::Network,
            network_limit,
            network_total,
            network_available
        );
        set!(
            vpc_limit,
            vpc_total,
            ResourceType::Vpc,
            vpc_limit,
            vpc_total,
            vpc_available
        );
        set!(
            cpu_limit,
            cpu_total,
            ResourceType::Cpu,
            cpu_limit,
            cpu_total,
            cpu_available
        );
        set!(
            memory_limit,
            memory_total,
            ResourceType::Memory,
            memory_limit,
            memory_total,
            memory_available
        );
        set!(
            gpu_limit,
            gpu_total,
            ResourceType::Gpu,
            gpu_limit,
            gpu_total,
            gpu_available
        );
        set!(
            primary_storage_limit,
            primary_storage_total,
            ResourceType::PrimaryStorage,
            primary_storage_limit,
            primary_storage_total,
            primary_storage_available
        );
        // Secondary storage: the total is a float in GiB, the available amount a double.
        let secondary = limit(row.secondary_storage_limit, ResourceType::SecondaryStorage).await?;
        let total = row.secondary_storage_total.unwrap_or(0) as f32 / BYTES_PER_GIB as f32;
        let unlimited = full_view || secondary == UNLIMITED;
        r.secondary_storage_limit = Some(if unlimited {
            "Unlimited".into()
        } else {
            (secondary / BYTES_PER_GIB).to_string()
        });
        r.secondary_storage_total = total;
        r.secondary_storage_available = Some(if unlimited {
            "Unlimited".into()
        } else {
            java_double(secondary as f64 / BYTES_PER_GIB as f64 - f64::from(total))
        });
        set!(
            backup_limit,
            backup_total,
            ResourceType::Backup,
            backup_limit,
            backup_total,
            backup_available
        );
        set!(
            backup_storage_limit,
            backup_storage_total,
            ResourceType::BackupStorage,
            backup_storage_limit,
            backup_storage_total,
            backup_storage_available
        );
        set!(
            bucket_limit,
            bucket_total,
            ResourceType::Bucket,
            bucket_limit,
            bucket_total,
            bucket_available
        );
        set!(
            object_storage_limit,
            object_storage_total,
            ResourceType::ObjectStorage,
            object_storage_limit,
            object_storage_total,
            object_storage_available
        );
        set!(
            project_limit,
            project_total,
            ResourceType::Project,
            project_limit,
            project_total,
            project_available
        );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_details() {
        assert_eq!(pretty_path("/"), "ROOT");
        assert_eq!(pretty_path("/a/b/"), "ROOT/a/b");
        assert!(wants_resources(&None).unwrap());
        assert!(wants_resources(&Some(vec![])).unwrap());
        assert!(!wants_resources(&Some(vec!["min".into()])).unwrap());
        assert!(wants_resources(&Some(vec!["min".into(), "resource".into()])).unwrap());
        assert_eq!(wants_resources(&Some(vec!["ALL".into()])).unwrap_err().code.code(), 431);
    }

    #[test]
    fn shown_limits() {
        let s = show(10, Some(3), ResourceType::Volume, false);
        assert_eq!((s.limit.as_str(), s.total, s.available.as_str()), ("10", 3, "7"));
        let s = show(UNLIMITED, None, ResourceType::Volume, false);
        assert_eq!(
            (s.limit.as_str(), s.total, s.available.as_str()),
            ("Unlimited", 0, "Unlimited")
        );
        let s = show(10, Some(3), ResourceType::Volume, true);
        assert_eq!(s.limit, "Unlimited");
        let gib = BYTES_PER_GIB;
        let s = show(5 * gib, Some(gib + 1), ResourceType::PrimaryStorage, false);
        assert_eq!((s.limit.as_str(), s.total, s.available.as_str()), ("5", 1, "4"));
    }
}
