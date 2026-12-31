// SPDX-License-Identifier: Apache-2.0

//! Stapelwolk's real handlers, run in process on the reference's own database, against the
//! recordings made from that reference. Ignored by default: the recordings only hold for the
//! database they were recorded on.
//!
//! ```sh
//! STAPELWOLK_REFERENCE_DATABASE_URL=mysql://root@127.0.0.1:3306/cloud \
//!     cargo test -p stapelwolk-conformance --test reference_database -- --ignored
//! ```

use std::env;
use std::path::PathBuf;

use stapelwolk_conformance::recording;
use stapelwolk_conformance::target::InProcess;

/// Scenarios whose every step a real handler answers.
const SCENARIOS: &[&str] = &["capabilities", "errors"];

#[tokio::test]
#[ignore = "needs the reference's database (STAPELWOLK_REFERENCE_DATABASE_URL)"]
async fn handlers_on_the_reference_database_match_the_recordings() {
    let url = env::var("STAPELWOLK_REFERENCE_DATABASE_URL").expect("set STAPELWOLK_REFERENCE_DATABASE_URL");
    let target = InProcess::new(stapelwolk_conformance::stapelwolk::registry(&url).await.unwrap());
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("recordings");
    let mut failures = Vec::new();
    for name in SCENARIOS {
        let rec = recording::load(&dir, name).unwrap();
        for report in recording::compare(&rec, &target).await.unwrap() {
            for d in &report.differences {
                failures.push(format!("{name}: {} {:?}: {d}", report.step.command, report.step.format));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
