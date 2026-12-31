// SPDX-License-Identifier: Apache-2.0

//! Rendering conformance: handlers that return exactly the values the reference returned,
//! so that a scenario checks only how Stapelwolk writes replies (envelope, object names,
//! field order, JSON and XML formatting), not where the values come from.

use std::path::PathBuf;

use stapelwolk_api::dispatch::{Call, Handler, Registry, Reply};
use stapelwolk_api::generated::commands::ListCapabilitiesCmd;
use stapelwolk_api::generated::responses::CapabilitiesResponse;
use stapelwolk_conformance::recording;
use stapelwolk_conformance::target::InProcess;
use stapelwolk_core::CsError;

/// `listCapabilities` with the values of the reference's fresh install.
struct RecordedCapabilities;

impl Handler<ListCapabilitiesCmd> for RecordedCapabilities {
    async fn handle(&self, _call: Call, _cmd: ListCapabilitiesCmd) -> Result<Reply, CsError> {
        let caps = CapabilitiesResponse {
            security_groups_enabled: false,
            dynamic_roles_enabled: true,
            cloud_stack_version: Some("24.0.0-SNAPSHOT".into()),
            user_public_template_enabled: true,
            support_elb: Some("false".into()),
            project_invite_required: Some(false),
            allow_users_create_projects: Some(true),
            disk_off_min_size: Some(1),
            disk_off_max_size: Some(1024),
            region_secondary_enabled: false,
            kvm_snapshot_enabled: true,
            snapshot_show_chain_size: false,
            allow_user_view_destroyed_vm: true,
            allow_user_expunge_recover_vm: true,
            allow_user_expunge_recover_volume: true,
            allow_user_view_all_domain_accounts: false,
            allow_user_force_stop_vm: true,
            kubernetes_service_enabled: true,
            kubernetes_cluster_experimental_features_enabled: false,
            custom_hypervisor_display_name: Some("Custom".into()),
            default_ui_page_size: Some(20),
            instances_stats_retention_time: Some(720),
            instances_stats_user_only: Some(false),
            instances_disks_stats_retention_enabled: Some(false),
            instances_disks_stats_retention_time: Some(720),
            shared_fs_vm_min_cpu_count: Some(2),
            shared_fs_vm_min_ram_size: Some(1024),
            instance_lease_enabled: Some(false),
            // Masked as <env> in the recording; any path compares equal.
            extensions_path: Some("/usr/share/cloudstack-management/extensions".into()),
            dynamic_scaling_enabled: Some(false),
            additional_config_enabled: Some(false),
            ..Default::default()
        };
        Ok(Reply::Object {
            response: Box::new(caps),
            object_name: None,
        })
    }
}

#[tokio::test]
async fn capabilities_render_as_the_reference_writes_them() {
    let mut registry = Registry::new();
    registry.register(RecordedCapabilities);
    let target = InProcess::new(registry);
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("recordings");
    let rec = recording::load(&dir, "capabilities").unwrap();
    let mut failures = Vec::new();
    for report in recording::compare(&rec, &target).await.unwrap() {
        for d in &report.differences {
            failures.push(format!("{} {:?}: {d}", report.step.command, report.step.format));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
