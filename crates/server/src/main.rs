// SPDX-License-Identifier: Apache-2.0

//! The Stapelwolk management server. This binary only composes the other crates.
//!
//! ```text
//! stapelwolk-server [--db-properties <path>] [--integration-port <port>] [--integration-bind <address>]
//! ```
//!
//! It reads the `cloud` database settings from CloudStack's `db.properties` (by default
//! `/etc/cloudstack/management/db.properties`), refuses a database that is not at the target
//! release, and serves the integration API on `integration.api.port` (or `--integration-port`).
//!
//! Unlike CloudStack, which listens on every interface, the integration API binds to
//! `127.0.0.1` unless `--integration-bind` says otherwise: it runs every request as the system
//! account, without authentication. The authenticated API on port 8080 comes with
//! authentication.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use stapelwolk_api::params::NoEntities;
use stapelwolk_config::{DbStore, Settings};
use stapelwolk_core::TARGET_CLOUDSTACK_VERSION;
use stapelwolk_db::{Db, DbProperties};
use stapelwolk_identity::Identity;
use stapelwolk_server::integration::{self, IntegrationApi};

const DEFAULT_DB_PROPERTIES: &str = "/etc/cloudstack/management/db.properties";

#[tokio::main]
async fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("stapelwolk-server: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Vec<String>) -> Result<(), String> {
    let get = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let props_path = PathBuf::from(get("--db-properties").unwrap_or_else(|| DEFAULT_DB_PROPERTIES.into()));
    let props = DbProperties::read(&props_path).map_err(|e| e.to_string())?;
    let db = Db::connect(&props).await.map_err(|e| e.to_string())?;
    db.verify_version(TARGET_CLOUDSTACK_VERSION)
        .await
        .map_err(|e| e.to_string())?;

    let port = match get("--integration-port") {
        Some(p) => p.parse::<u16>().map_err(|_| format!("bad --integration-port {p}"))?,
        None => {
            let settings = Settings::new(DbStore::new(db.clone()), Identity::new(db.clone()));
            let value = settings
                .global("integration.api.port")
                .await
                .map_err(|e| e.to_string())?;
            value.as_deref().unwrap_or("0").trim().parse::<u16>().unwrap_or(0)
        }
    };
    if port == 0 {
        return Err(
            "the integration API is disabled (integration.api.port is 0 or unset), and it is all \
                    Stapelwolk serves so far"
                .into(),
        );
    }
    let bind = get("--integration-bind").unwrap_or_else(|| "127.0.0.1".into());
    let listener = tokio::net::TcpListener::bind((bind.as_str(), port))
        .await
        .map_err(|e| format!("binding {bind}:{port}: {e}"))?;
    eprintln!(
        "stapelwolk-server {} (CloudStack {TARGET_CLOUDSTACK_VERSION}): integration API on http://{bind}:{port}/client/api",
        env!("CARGO_PKG_VERSION")
    );
    let api = Arc::new(IntegrationApi {
        registry: stapelwolk_server::handlers(&db),
        resolver: Box::new(NoEntities),
        utc_offset_minutes: 0,
    });
    integration::serve(listener, api).await.map_err(|e| e.to_string())
}
