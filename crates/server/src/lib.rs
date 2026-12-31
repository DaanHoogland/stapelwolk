// SPDX-License-Identifier: Apache-2.0

//! The Stapelwolk management server, as a library: the composition of the crates into
//! handlers ([`handlers`]) and the HTTP listeners ([`integration`]). The binary reads the
//! configuration and runs them; tests run them in process.

pub mod integration;

use stapelwolk_api::dispatch::Registry;
use stapelwolk_api::handlers::capabilities::ListCapabilities;
use stapelwolk_config::{DbStore, Settings};
use stapelwolk_core::TARGET_CLOUDSTACK_VERSION;
use stapelwolk_db::Db;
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
    registry
}
