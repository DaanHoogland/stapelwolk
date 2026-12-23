// SPDX-License-Identifier: Apache-2.0

//! Scenarios that Stapelwolk's API layer must already pass, called in process against the
//! recordings of the reference CloudStack. Runs in CI without a server.

use std::path::PathBuf;

use stapelwolk_api::dispatch::Registry;
use stapelwolk_conformance::recording;
use stapelwolk_conformance::target::InProcess;

/// Scenarios Stapelwolk matches completely. Add a scenario here once it passes.
const PASSING: &[&str] = &["errors"];

#[tokio::test]
async fn passing_scenarios_match_the_reference() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("recordings");
    let target = InProcess::new(Registry::new());
    let mut failures = Vec::new();
    for name in PASSING {
        let rec = recording::load(&dir, name).unwrap();
        for report in recording::compare(&rec, &target).await.unwrap() {
            for d in &report.differences {
                failures.push(format!("{name}: {} {:?}: {d}", report.step.command, report.step.params));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
