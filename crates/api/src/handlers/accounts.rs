// SPDX-License-Identifier: Apache-2.0

//! `listAccounts`, as `ListAccountsCmd.execute`, `QueryManagerImpl.searchForAccounts`,
//! `AccountJoinDaoImpl.newAccountResponse` and `UserAccountJoinDaoImpl.newUserResponse`
//! (CloudStack 24.0) compute it.
//!
//! `groups` is always empty: CloudStack has no `QuerySelector` to list ACL groups.
//!
//! Not supported yet, each answered with 432 rather than a wrong reply: callers other than
//! root admins, `showicon` for an account with an icon, tagged resource limits, and users
//! with API keys while `use.secret.key.in.response` is on (the secret key is encrypted).

use std::collections::HashMap;

use stapelwolk_accounting::{DbSource, Limits, ResourceType, UNLIMITED};
use stapelwolk_config::{DbStore, Scope, Settings};
use stapelwolk_core::{CsError, RoleType};
use stapelwolk_db::tables::cloud::{AccountViewRow, UserViewRow};
use stapelwolk_governance::Governance;
use stapelwolk_identity::{AccountSearch, AccountType, Identity, Role};

use crate::dispatch::{Call, Handler, Reply};
use crate::generated::commands::{ListAccountsCmd, ListAccountsCmdByAdmin};
use crate::generated::responses::{AccountResponse, UserResponse};
use crate::handlers::limits::{display, row_limits, set_limits};
use crate::handlers::{
    internal, java_hashmap_entries, not_yet, paging, pretty_path, tagged_limits, timestamp, wants_resources,
};
use crate::response::Response;
use crate::views::Views;

/// `Account.ACCOUNT_ID_SYSTEM`.
const SYSTEM_ACCOUNT: i64 = 1;

/// What `listAccounts` needs from the contexts.
pub struct ListAccounts {
    /// Accounts, domains, roles and API keys.
    pub identity: Identity,
    /// `account_view` and `user_view`.
    pub views: Views,
    /// Resource limits.
    pub limits: Limits<DbSource>,
    /// Settings.
    pub settings: Settings<DbStore, Identity>,
    /// `account_details`.
    pub details: DbStore,
    /// Icons.
    pub governance: Governance,
}

/// The parameters both command classes have.
struct Request {
    account_type: Option<i32>,
    id: Option<i64>,
    cleanup_required: Option<bool>,
    name: Option<String>,
    state: Option<String>,
    view_details: Option<Vec<String>>,
    api_key_access: Option<String>,
    show_icon: bool,
    tag: Option<String>,
    list_all: bool,
    domain_id: Option<i64>,
    recursive: bool,
    keyword: Option<String>,
    page: Option<i32>,
    page_size: Option<i32>,
}

macro_rules! request_from {
    ($cmd:ty) => {
        impl From<$cmd> for Request {
            fn from(c: $cmd) -> Self {
                Request {
                    account_type: c.account_type,
                    id: c.id,
                    cleanup_required: c.cleanup_required,
                    name: c.search_name,
                    state: c.state,
                    view_details: c.view_details,
                    api_key_access: c.api_key_access,
                    show_icon: c.show_icon.unwrap_or(false),
                    tag: c.tag,
                    list_all: c.list_all.unwrap_or(false),
                    domain_id: c.domain_id,
                    recursive: c.recursive.unwrap_or(false),
                    keyword: c.keyword,
                    page: c.page,
                    page_size: c.page_size,
                }
            }
        }
    };
}
request_from!(ListAccountsCmd);
request_from!(ListAccountsCmdByAdmin);

/// `ApiConstants.ApiKeyAccess.fromBoolean`, as Gson writes the enum.
fn api_key_access(v: Option<bool>) -> String {
    match v {
        None => "INHERIT",
        Some(true) => "ENABLED",
        Some(false) => "DISABLED",
    }
    .to_string()
}

/// `UserResponse.setUserSource`: the source in lower case, `unknown` shown as `native`.
fn user_source(source: &str) -> String {
    let s = source.to_lowercase();
    if s == "unknown" { "native".to_string() } else { s }
}

fn invalid(text: String) -> CsError {
    CsError::invalid_parameter_value(text)
}

impl ListAccounts {
    async fn list(&self, call: Call, req: Request, full: bool) -> Result<Reply, CsError> {
        if call.caller != RoleType::Admin {
            return Err(not_yet("listAccounts", "for callers other than root admins"));
        }
        let caller_account = call.account_id.unwrap_or(SYSTEM_ACCOUNT);
        let caller_domain = call.domain_id.unwrap_or(1);
        let caller_is_admin = true;

        // searchForAccountIdsAndCount.
        let mut domain_id = req.domain_id;
        let mut account_id = req.id;
        let mut recursive = req.recursive;
        let mut domain = None;
        if let Some(d) = domain_id {
            domain = self.identity.domain(d).await.map_err(internal)?;
            if domain.is_none() {
                return Err(invalid(format!("Domain id={d} doesn't exist")));
            }
        }
        match (account_id, domain_id, &req.name) {
            (None, _, _) => {
                let view_all = self
                    .settings
                    .bool_in("allow.user.view.all.domain.accounts", Scope::Domain, caller_domain)
                    .await
                    .map_err(internal)?
                    .unwrap_or(false);
                if (req.list_all && caller_is_admin) || view_all {
                    domain_id = domain_id.or(Some(caller_domain));
                    recursive = true;
                } else if !caller_is_admin || domain_id.is_none() {
                    account_id = Some(caller_account);
                }
            }
            (Some(_), Some(d), Some(name)) => {
                let found = self.identity.account_by_name(name, d).await.map_err(internal)?;
                if found.is_none_or(|a| a.id == SYSTEM_ACCOUNT) {
                    return Err(invalid(format!("Unable to find account by name {name} in domain {d}")));
                }
            }
            (Some(id), d, _) => {
                let found = match d {
                    None => self.identity.account(id).await,
                    Some(d) => self.identity.account_in_domain(id, d).await,
                }
                .map_err(internal)?;
                if found.is_none_or(|a| a.id == SYSTEM_ACCOUNT) {
                    let within = d.map(|d| format!(" in domain {d}")).unwrap_or_default();
                    return Err(invalid(format!("Unable to find account by id {id}{within}")));
                }
            }
        }
        let (offset, limit) = paging(&self.settings, req.page, req.page_size).await?;
        let api_key_access = match req.api_key_access.as_deref() {
            None => None,
            Some(v) => Some(match v.to_uppercase().as_str() {
                "ENABLED" => Some(true),
                "DISABLED" => Some(false),
                "INHERIT" => None,
                _ => {
                    return Err(invalid(
                        "ApiKeyAccess value can only be Enabled/Disabled/Inherit".into(),
                    ));
                }
            }),
        };
        let mut path_prefix = None;
        if let (Some(d), true) = (domain_id, recursive) {
            let domain = match domain {
                Some(domain) => Some(domain),
                None => self.identity.domain(d).await.map_err(internal)?,
            };
            path_prefix = domain.map(|d| d.path);
        }
        let search = AccountSearch {
            id: account_id,
            name: req.name.clone(),
            domain_id: if recursive { None } else { domain_id },
            path_prefix,
            // Account.Type.getFromValue: an unknown type filters nothing.
            account_type: req.account_type.filter(|t| (0..=6).contains(t)),
            state: req.state.clone(),
            needs_cleanup: req.cleanup_required,
            api_key_access,
            keyword: req.keyword.clone(),
            exclude_domain_admins: !caller_is_admin,
            offset,
            limit,
        };
        let (ids, count) = self.identity.search_accounts(&search).await.map_err(internal)?;
        if count == 0 {
            return Ok(Reply::List {
                count: Some(0),
                items: Vec::new(),
                object_name: None,
            });
        }

        let resources = wants_resources(&req.view_details)?;
        let ids: Vec<u64> = ids.iter().map(|&i| i as u64).collect();
        let rows = self.views.accounts(&ids).await.map_err(internal)?;
        let role_ids: Vec<i64> = rows.iter().filter_map(|r| r.role_id).map(|r| r as i64).collect();
        let roles: HashMap<i64, Role> = self
            .identity
            .roles(&role_ids)
            .await
            .map_err(internal)?
            .into_iter()
            .map(|r| (r.id, r))
            .collect();
        if resources && tagged_limits(&self.settings, req.tag.as_deref()).await? {
            return Err(not_yet(
                "listAccounts",
                "with tagged resource limits (resource.limit.host.tags or resource.limit.storage.tags)",
            ));
        }
        let secret_keys = self
            .settings
            .bool("use.secret.key.in.response")
            .await
            .map_err(internal)?
            .unwrap_or(false);

        let mut items: Vec<Box<dyn Response>> = Vec::with_capacity(rows.len());
        for row in &rows {
            if req.show_icon
                && self
                    .governance
                    .has_icon("Account", row.uuid.as_deref().unwrap_or_default())
                    .await
                    .map_err(internal)?
            {
                return Err(not_yet("listAccounts", "with showicon for accounts with an icon"));
            }
            let mut r = self.account(row, full, resources, secret_keys).await?;
            if let Some(role) = row.role_id.and_then(|id| roles.get(&(id as i64))) {
                (r.role_id, r.role_type, r.role_name) =
                    (role.uuid.clone(), Some(role.role_type.clone()), role.name.clone());
            }
            items.push(Box::new(r));
        }
        Ok(Reply::List {
            count: Some(count),
            items,
            object_name: None,
        })
    }

    /// `AccountJoinDaoImpl.newAccountResponse`.
    async fn account(
        &self,
        row: &AccountViewRow,
        full: bool,
        resources: bool,
        secret_keys: bool,
    ) -> Result<AccountResponse, CsError> {
        let id = row.id as i64;
        let account_type = AccountType::from_ordinal(i64::from(row.r#type));
        let mut r = AccountResponse {
            id: row.uuid.clone(),
            name: row.account_name.clone(),
            account_type: Some(row.r#type as i32),
            domain_id: row.domain_uuid.clone(),
            domain_name: row.domain_name.clone(),
            domain_path: Some(pretty_path(&row.domain_path)),
            state: Some(row.state.clone()),
            created: row.created.map(timestamp),
            network_domain: row.network_domain.clone(),
            is_default: Some(row.default == 1),
            api_key_access: full.then(|| api_key_access(row.api_key_access)),
            bytes_received: row.bytes_received.as_deref().and_then(|b| b.parse().ok()),
            bytes_sent: row.bytes_sent.as_deref().and_then(|b| b.parse().ok()),
            groups: Some(Vec::new()),
            ..AccountResponse::default()
        };
        if resources {
            let full_view = full && account_type.is_root_admin();
            let (own, totals) = row_limits!(row);
            let mut limits = [UNLIMITED; 17];
            for (i, ty) in ResourceType::ALL.into_iter().enumerate() {
                limits[i] = self.limits.account_or(id, own[i], ty).await.map_err(internal)?;
            }
            set_limits!(r, display(&limits, &totals, full_view, Some(row.ip_free)));
            r.vm_stopped = Some(row.stopped_vms.unwrap_or(0) as i32);
            r.vm_running = Some(row.running_vms.unwrap_or(0) as i32);
        }
        if row.job_id.is_some() {
            (r.job_id, r.job_status) = (row.job_uuid.clone(), row.job_status);
        }
        let mut users = Vec::new();
        for user in self.views.users_of_account(row.id).await.map_err(internal)? {
            users.push(self.user(&user, secret_keys).await?);
        }
        r.users = Some(users);
        let details = self.details.account_details(id).await.map_err(internal)?;
        if !details.is_empty() {
            let capacity = details.len();
            r.details = Some(java_hashmap_entries(details, Some(capacity)));
        }
        Ok(r)
    }

    /// `ApiDBUtils.newUserResponse` in the restricted view, without a caller domain, as
    /// `newAccountResponse` lists an account's users.
    async fn user(&self, u: &UserViewRow, secret_keys: bool) -> Result<UserResponse, CsError> {
        let domain = u.domain_id as i64;
        let in_domain = |name: &'static str| async move {
            self.settings
                .bool_in(name, Scope::Domain, domain)
                .await
                .map_err(internal)
                .map(|v| v.unwrap_or(false))
        };
        let mandated = in_domain("enable.user.2fa").await? && in_domain("mandate.user.2fa").await?;
        let api_key = self.identity.latest_api_key(u.id as i64).await.map_err(internal)?;
        if api_key.is_some() && secret_keys {
            return Err(not_yet(
                "listAccounts",
                "for users with API keys while use.secret.key.in.response is on",
            ));
        }
        let mut r = UserResponse {
            id: u.uuid.clone(),
            username: Some(u.username.clone()),
            firstname: u.firstname.clone(),
            lastname: u.lastname.clone(),
            email: u.email.clone(),
            created: Some(timestamp(u.created)),
            state: Some(u.state.clone()),
            account_name: u.account_name.clone(),
            account_type: Some(u.account_type as i32),
            user_source: Some(user_source(&u.source)),
            domain_id: u.domain_uuid.clone(),
            domain_name: u.domain_name.clone(),
            timezone: u.timezone.clone(),
            api_key,
            account_id: u.account_uuid.clone(),
            is_caller_child_domain: false,
            is_default: Some(u.default == 1),
            is2_faenabled: Some(u.is_user_2fa_enabled != 0),
            is2_famandated: Some(mandated),
            ..UserResponse::default()
        };
        if let Some(role_id) = u.account_role_id
            && let Some(role) = self
                .identity
                .roles(&[role_id as i64])
                .await
                .map_err(internal)?
                .into_iter()
                .next()
        {
            (r.role_id, r.role_type, r.role_name) = (role.uuid, Some(role.role_type), role.name);
        }
        if u.job_id.is_some() {
            (r.job_id, r.job_status) = (u.job_uuid.clone(), u.job_status);
        }
        Ok(r)
    }
}

impl Handler<ListAccountsCmd> for ListAccounts {
    async fn handle(&self, call: Call, cmd: ListAccountsCmd) -> Result<Reply, CsError> {
        self.list(call, cmd.into(), false).await
    }
}

impl Handler<ListAccountsCmdByAdmin> for ListAccounts {
    async fn handle(&self, call: Call, cmd: ListAccountsCmdByAdmin) -> Result<Reply, CsError> {
        self.list(call, cmd.into(), true).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_values() {
        assert_eq!(api_key_access(None), "INHERIT");
        assert_eq!(api_key_access(Some(true)), "ENABLED");
        assert_eq!(api_key_access(Some(false)), "DISABLED");
        assert_eq!(user_source("NATIVE"), "native");
        assert_eq!(user_source("UNKNOWN"), "native");
        assert_eq!(user_source("SAML2"), "saml2");
    }
}
