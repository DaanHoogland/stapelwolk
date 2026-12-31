// SPDX-License-Identifier: Apache-2.0

//! `listCapabilities`, as `ListCapabilitiesCmd.execute` and
//! `ManagementServerImpl.listCapabilities` (CloudStack 24.0) compute it.
//!
//! Values read through a `ConfigKey` in Java come from `Settings::global` or `in_scope`;
//! values Java reads with `ConfigurationDao.getValue` come from `Settings::raw`, without the
//! default. Where Java would throw (`Integer.valueOf(null)`), the handler fails with 530.
//!
//! Not done yet: the access check when `domainid` names another domain.

use serde_json::{Map, Value};
use stapelwolk_config::{DbStore, Scope, Settings};
use stapelwolk_core::CsError;
use stapelwolk_identity::Identity;
use stapelwolk_network::Network;
use stapelwolk_storage::Storage;

use crate::dispatch::{Call, Handler, Reply};
use crate::generated::commands::ListCapabilitiesCmd;
use crate::generated::responses::CapabilitiesResponse;
use crate::handlers::{commons_boolean, internal, java_hashmap_order, parse_boolean};

/// What `listCapabilities` needs from the contexts and the server.
pub struct ListCapabilities {
    /// Settings, resolved through the account and domain tree.
    pub settings: Settings<DbStore, Identity>,
    /// Accounts, for the caller's type.
    pub identity: Identity,
    /// For security group networks.
    pub network: Network,
    /// For region-wide image stores.
    pub storage: Storage,
    /// The CloudStack version this server reports, such as `24.0.0`.
    pub version: String,
    /// The extensions directory, reported to root admins.
    pub extensions_path: String,
}

/// The VPN customer gateway settings, in the order Java puts them in its map, with the key
/// each is reported under.
const VPN_PARAMETERS: [(&str, &str); 8] = [
    (
        "excludedencryptionalgorithms",
        "vpn.customer.gateway.excluded.encryption.algorithms",
    ),
    (
        "obsoleteencryptionalgorithms",
        "vpn.customer.gateway.obsolete.encryption.algorithms",
    ),
    (
        "excludedhashingalgorithms",
        "vpn.customer.gateway.excluded.hashing.algorithms",
    ),
    (
        "obsoletehashingalgorithms",
        "vpn.customer.gateway.obsolete.hashing.algorithms",
    ),
    ("excludedikeversions", "vpn.customer.gateway.excluded.ike.versions"),
    ("obsoleteikeversions", "vpn.customer.gateway.obsolete.ike.versions"),
    ("excludeddhgroups", "vpn.customer.gateway.excluded.dh.group"),
    ("obsoletedhgroups", "vpn.customer.gateway.obsolete.dh.group"),
];

impl ListCapabilities {
    async fn bool(&self, name: &str) -> Result<bool, CsError> {
        Ok(self.settings.bool(name).await.map_err(internal)?.unwrap_or(false))
    }

    async fn bool_in(&self, name: &str, scope: Scope, id: i64) -> Result<bool, CsError> {
        Ok(self
            .settings
            .bool_in(name, scope, id)
            .await
            .map_err(internal)?
            .unwrap_or(false))
    }

    async fn raw(&self, name: &str) -> Result<Option<String>, CsError> {
        self.settings.raw(name).await.map_err(internal)
    }

    /// `Integer.valueOf` / `Integer.parseInt` of a raw value: fails on `NULL` as Java does.
    async fn raw_int(&self, name: &str) -> Result<i32, CsError> {
        let v = self.raw(name).await?;
        v.as_deref()
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| internal(format!("setting {name}: {v:?} is not an integer")))
    }

    async fn global(&self, name: &str) -> Result<Option<String>, CsError> {
        self.settings.global(name).await.map_err(internal)
    }

    async fn int<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>, CsError> {
        match self.global(name).await? {
            None => Ok(None),
            Some(v) => v
                .parse()
                .map(Some)
                .map_err(|_| internal(format!("setting {name}: {v:?} does not parse"))),
        }
    }

    async fn compute(&self, call: Call, cmd: ListCapabilitiesCmd) -> Result<CapabilitiesResponse, CsError> {
        let account_id = call
            .account_id
            .ok_or_else(|| internal("listCapabilities needs the calling account"))?;
        let account = self.identity.account(account_id).await.map_err(internal)?;
        let domain_id = cmd
            .domain_id
            .or(call.domain_id)
            .or(account.as_ref().and_then(|a| a.domain_id));
        let account_type = account.as_ref().map(|a| a.account_type);
        let root_admin = account_type.is_some_and(|t| t.is_root_admin());
        let admin = root_admin || account_type.is_some_and(|t| t.is_admin());

        let security_groups = self.network.security_groups_enabled().await.map_err(internal)?;
        let mut support_elb = "false".to_string();
        if security_groups
            && parse_boolean(self.raw("network.loadbalancer.basiczone.elb.enabled").await?.as_deref())
            && let Some(network) = self.raw("network.loadbalancer.basiczone.elb.network").await?
        {
            support_elb = network;
        }
        let api_limit = parse_boolean(self.raw("api.throttling.enabled").await?.as_deref());
        let api_limit_interval = self.raw_int("api.throttling.interval").await?;
        let api_limit_max = self.raw_int("api.throttling.max").await?;
        let user = |name: &'static str| self.bool_in(name, Scope::Account, account_id);

        let mut vpn = Map::new();
        if let Some(domain) = domain_id {
            let mut found = Vec::new();
            for (key, setting) in VPN_PARAMETERS {
                let value = self
                    .settings
                    .in_scope(setting, Scope::Domain, domain)
                    .await
                    .map_err(internal)?;
                if let Some(v) = value.filter(|v| !v.is_empty()) {
                    found.push((key, v));
                }
            }
            let keys: Vec<&str> = found.iter().map(|(k, _)| *k).collect();
            for key in java_hashmap_order(&keys) {
                if let Some((_, v)) = found.iter().find(|(k, _)| *k == key) {
                    vpn.insert(key.to_string(), Value::String(v.clone()));
                }
            }
        }

        Ok(CapabilitiesResponse {
            security_groups_enabled: security_groups,
            dynamic_roles_enabled: self.bool("dynamic.apichecker.enabled").await?,
            cloud_stack_version: if self.bool("expose.cloudstack.version.api.list.capabilities").await? {
                Some(self.version.clone())
            } else {
                None
            },
            user_public_template_enabled: user("allow.public.user.templates").await?,
            support_elb: Some(support_elb),
            project_invite_required: Some(commons_boolean(self.raw("project.invite.required").await?.as_deref())),
            allow_users_create_projects: Some(commons_boolean(
                self.raw("allow.user.create.projects").await?.as_deref(),
            )),
            disk_off_min_size: self.int("custom.diskoffering.size.min").await?,
            disk_off_max_size: self.int("custom.diskoffering.size.max").await?,
            region_secondary_enabled: self.storage.region_image_stores_exist().await.map_err(internal)?,
            kvm_snapshot_enabled: self.bool("kvm.snapshot.enabled").await?,
            snapshot_show_chain_size: self.bool("snapshot.show.chain.size").await?,
            allow_user_view_destroyed_vm: user("allow.user.view.destroyed.vm").await? | admin,
            allow_user_expunge_recover_vm: user("allow.user.expunge.recover.vm").await? | admin,
            allow_user_expunge_recover_volume: user("allow.user.expunge.recover.volume").await? | admin,
            allow_user_view_all_domain_accounts: match domain_id {
                Some(d) => {
                    self.bool_in("allow.user.view.all.domain.accounts", Scope::Domain, d)
                        .await?
                }
                None => self.bool("allow.user.view.all.domain.accounts").await?,
            },
            allow_user_force_stop_vm: user("allow.user.force.stop.vm").await? | admin,
            kubernetes_service_enabled: parse_boolean(self.raw("cloud.kubernetes.service.enabled").await?.as_deref()),
            kubernetes_cluster_experimental_features_enabled: parse_boolean(
                self.raw("cloud.kubernetes.cluster.experimental.features.enabled")
                    .await?
                    .as_deref(),
            ),
            custom_hypervisor_display_name: self.global("hypervisor.custom.display.name").await?,
            api_limit_interval: api_limit.then_some(api_limit_interval),
            api_limit_max: api_limit.then_some(api_limit_max),
            default_ui_page_size: self.int("default.ui.page.size").await?,
            instances_stats_retention_time: self.int("vm.stats.max.retention.time").await?,
            instances_stats_user_only: Some(self.bool("vm.stats.user.vm.only").await?),
            instances_disks_stats_retention_enabled: Some(self.bool("vm.disk.stats.retention.enabled").await?),
            instances_disks_stats_retention_time: self.int("vm.disk.stats.max.retention.time").await?,
            shared_fs_vm_min_cpu_count: Some(self.raw_int("sharedfsvm.min.cpu.count").await?),
            shared_fs_vm_min_ram_size: Some(self.raw_int("sharedfsvm.min.ram.size").await?),
            instance_lease_enabled: Some(self.bool("instance.lease.enabled").await?),
            extensions_path: root_admin.then(|| self.extensions_path.clone()),
            dynamic_scaling_enabled: Some(self.bool("enable.dynamic.scale.vm").await?),
            additional_config_enabled: Some(user("enable.additional.vm.configuration").await?),
            vpn_customer_gateway_parameters: (!vpn.is_empty()).then_some(Value::Object(vpn)),
            ..Default::default()
        })
    }
}

impl Handler<ListCapabilitiesCmd> for ListCapabilities {
    async fn handle(&self, call: Call, cmd: ListCapabilitiesCmd) -> Result<Reply, CsError> {
        let response = self.compute(call, cmd).await?;
        Ok(Reply::Object {
            response: Box::new(response),
            object_name: None,
        })
    }
}
