// SPDX-License-Identifier: Apache-2.0

//! Stapelwolk's handlers, wired to a database, for the in-process target.

use stapelwolk_api::dispatch::Registry;
use stapelwolk_api::handlers::capabilities::ListCapabilities;
use stapelwolk_config::{DbStore, Settings};
use stapelwolk_core::TARGET_CLOUDSTACK_VERSION;
use stapelwolk_db::Db;
use stapelwolk_identity::Identity;
use stapelwolk_network::Network;
use stapelwolk_storage::Storage;

/// A registry with every handler Stapelwolk has, on the database at `url` (a CloudStack
/// `cloud` database, such as the reference's).
pub async fn registry(url: &str) -> Result<Registry, String> {
    let db = Db::connect_url(url).await.map_err(|e| e.to_string())?;
    let identity = Identity::new(db.clone());
    let mut registry = Registry::new();
    registry.register(ListCapabilities {
        settings: Settings::new(DbStore::new(db.clone()), identity.clone()),
        identity,
        network: Network::new(db.clone()),
        storage: Storage::new(db),
        version: TARGET_CLOUDSTACK_VERSION.to_string(),
        extensions_path: "/usr/share/cloudstack-management/extensions".to_string(),
    });
    Ok(registry)
}
