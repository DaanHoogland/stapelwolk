// SPDX-License-Identifier: Apache-2.0

//! Stapelwolk's handlers, wired to a database, for the in-process target.

use stapelwolk_api::dispatch::Registry;
use stapelwolk_db::Db;

/// A registry with every handler Stapelwolk has, on the database at `url` (a CloudStack
/// `cloud` database, such as the reference's), wired as `stapelwolk-server` wires it.
pub async fn registry(url: &str) -> Result<Registry, String> {
    let db = Db::connect_url(url).await.map_err(|e| e.to_string())?;
    Ok(stapelwolk_server::handlers(&db))
}
