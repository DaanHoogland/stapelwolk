// SPDX-License-Identifier: Apache-2.0

//! `stapelwolk-server`'s integration API over real HTTP, against the recordings.

use std::path::PathBuf;
use std::sync::Arc;

use cloudstack_rs::{Client, Format, HttpMethod, Params};
use stapelwolk_api::dispatch::Registry;
use stapelwolk_api::params::NoEntities;
use stapelwolk_conformance::recording;
use stapelwolk_conformance::target::Remote;
use stapelwolk_server::integration::{self, IntegrationApi};

/// Starts the integration API on a free port, without a database; its URL.
async fn start() -> String {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let api = Arc::new(IntegrationApi {
        registry: Registry::new(),
        resolver: Box::new(NoEntities),
        utc_offset_minutes: 0,
    });
    tokio::spawn(integration::serve(listener, api));
    format!("http://{addr}/client/api")
}

#[tokio::test]
async fn errors_over_http_match_the_reference() {
    let url = start().await;
    let target = Remote::new(&url, None).unwrap();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("recordings");
    let rec = recording::load(&dir, "errors").unwrap();
    let mut failures = Vec::new();
    for report in recording::compare(&rec, &target).await.unwrap() {
        for d in &report.differences {
            failures.push(format!("{} {:?}: {d}", report.step.command, report.step.params));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[tokio::test]
async fn post_bodies_are_not_read() {
    let url = start().await;
    let client = Client::builder(url)
        .unauthenticated()
        .http_method(HttpMethod::Post)
        .build()
        .unwrap();
    let raw = client
        .raw("listCapabilities", Params::new(), Format::Json)
        .await
        .unwrap();
    assert_eq!(raw.status, 432);
    // The format was in the body too, so the reply is XML, as the reference sends it.
    assert!(
        raw.text()
            .contains("<errortext>Invalid request, no command sent</errortext>"),
        "{}",
        raw.text()
    );
}
