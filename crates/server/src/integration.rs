// SPDX-License-Identifier: Apache-2.0

//! The integration API (`integration.api.port`): CloudStack's unauthenticated listener, which
//! runs every request as the system account.
//!
//! As CloudStack's `ApiServer` listener thread does, it answers any path and method from the
//! query string alone: a POST body is not read, so a command sent only in the body gets
//! "Invalid request, no command sent".

use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use stapelwolk_api::dispatch::{Call, Registry};
use stapelwolk_api::params::EntityResolver;
use stapelwolk_api::request::Server;

/// What the listener serves with.
pub struct IntegrationApi {
    /// The command handlers.
    pub registry: Registry,
    /// For `UUID` parameters.
    pub resolver: Box<dyn EntityResolver>,
    /// The server's offset from UTC, in minutes.
    pub utc_offset_minutes: i32,
}

/// The router: every path and method goes to the API.
pub fn router(api: Arc<IntegrationApi>) -> Router {
    Router::new().fallback(handle).with_state(api)
}

async fn handle(State(api): State<Arc<IntegrationApi>>, Query(pairs): Query<Vec<(String, String)>>) -> Response {
    let server = Server {
        registry: &api.registry,
        resolver: api.resolver.as_ref(),
        utc_offset_minutes: api.utc_offset_minutes,
    };
    let reply = server.handle(&pairs, &Call::system()).await;
    let status = StatusCode::from_u16(reply.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut response = (status, reply.body).into_response();
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(reply.content_type));
    response
}

/// Serves the integration API on `listener` until the process ends.
pub async fn serve(listener: tokio::net::TcpListener, api: Arc<IntegrationApi>) -> std::io::Result<()> {
    axum::serve(listener, router(api)).await
}
