// SPDX-License-Identifier: Apache-2.0

//! The Stapelwolk management server, as a library: the composition of the crates into
//! handlers ([`handlers`]) and the HTTP listeners ([`integration`]). The binary reads the
//! configuration and runs them; tests run them in process.

pub mod integration;

use stapelwolk_accounting::{DbSource, Limits};
use stapelwolk_api::dispatch::Registry;
use stapelwolk_api::generated::commands::{
    ListAccountsCmd, ListAccountsCmdByAdmin, ListDomainsCmd, ListDomainsCmdByAdmin,
};
use stapelwolk_api::handlers::accounts::ListAccounts;
use stapelwolk_api::handlers::capabilities::ListCapabilities;
use stapelwolk_api::handlers::domains::ListDomains;
use stapelwolk_api::views::{DEFAULT_BATCH_SIZE, Views};
use stapelwolk_config::{DbStore, Settings};
use stapelwolk_core::TARGET_CLOUDSTACK_VERSION;
use stapelwolk_db::Db;
use stapelwolk_governance::Governance;
use stapelwolk_identity::Identity;
use stapelwolk_network::Network;
use stapelwolk_storage::Storage;

/// Where the server keeps extensions, reported by `listCapabilities` to root admins. The path
/// CloudStack's packages use.
pub const EXTENSIONS_PATH: &str = "/usr/share/cloudstack-management/extensions";

/// Every handler Stapelwolk has, on `db`. Commands without one answer "not implemented"
/// after their parameters are checked.
pub fn handlers(db: &Db) -> Registry {
    let identity = Identity::new(db.clone());
    let mut registry = Registry::new();
    registry.register(ListCapabilities {
        settings: Settings::new(DbStore::new(db.clone()), identity.clone()),
        identity,
        network: Network::new(db.clone()),
        storage: Storage::new(db.clone()),
        version: TARGET_CLOUDSTACK_VERSION.to_string(),
        extensions_path: EXTENSIONS_PATH.to_string(),
    });
    // One handler per command class: the restricted and the admin view.
    let list_domains = || ListDomains {
        identity: Identity::new(db.clone()),
        // `detail.batch.query.size` is read per search in CloudStack; its default here.
        views: Views::new(db.clone(), DEFAULT_BATCH_SIZE),
        limits: Limits::new(DbSource::new(db.clone())),
        settings: Settings::new(DbStore::new(db.clone()), Identity::new(db.clone())),
        details: DbStore::new(db.clone()),
        governance: Governance::new(db.clone()),
    };
    registry.register::<ListDomainsCmd, _>(list_domains());
    registry.register::<ListDomainsCmdByAdmin, _>(list_domains());
    let list_accounts = || ListAccounts {
        identity: Identity::new(db.clone()),
        views: Views::new(db.clone(), DEFAULT_BATCH_SIZE),
        limits: Limits::new(DbSource::new(db.clone())),
        settings: Settings::new(DbStore::new(db.clone()), Identity::new(db.clone())),
        details: DbStore::new(db.clone()),
        governance: Governance::new(db.clone()),
    };
    registry.register::<ListAccountsCmd, _>(list_accounts());
    registry.register::<ListAccountsCmdByAdmin, _>(list_accounts());
    registry
}
