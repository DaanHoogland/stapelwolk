// SPDX-License-Identifier: Apache-2.0

//! `stapelwolk-conformance`: record reference responses, or compare a target with them.
//!
//! ```text
//! stapelwolk-conformance record  --url <reference API URL> [--only <scenario>]
//! stapelwolk-conformance compare --url <target API URL>    [--only <scenario>]
//! stapelwolk-conformance compare --in-process [--database <URL>] [--only <scenario>]
//! ```
//!
//! `--in-process` compares Stapelwolk's API layer, called directly, with the recordings. With
//! `--database` (such as `mysql://root@127.0.0.1:3306/cloud`, the reference's database) its
//! handlers run on that database; without, only request handling and parameter errors do.
//!
//! Scenarios are read from `crates/conformance/scenarios`, recordings written to and read
//! from `crates/conformance/recordings`. Requests are unauthenticated (for CloudStack's
//! integration API) unless `CONFORMANCE_API_KEY` and `CONFORMANCE_SECRET_KEY` are set.

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use stapelwolk_api::dispatch::Registry;
use stapelwolk_conformance::recording;
use stapelwolk_conformance::scenario::Scenario;
use stapelwolk_conformance::scenario::{self, Format, Step};
use stapelwolk_conformance::target::{InProcess, Remote, Target};

fn dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(name)
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(env::args().skip(1).collect()).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

async fn run(args: Vec<String>) -> Result<bool, String> {
    let get = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let only = get("--only");
    let scenarios: Vec<_> = scenario::load_dir(&dir("scenarios"))?
        .into_iter()
        .filter(|s| only.as_deref().is_none_or(|o| o == s.name))
        .collect();
    if scenarios.is_empty() {
        return Err("no scenarios selected".into());
    }

    let remote = || -> Result<Remote, String> {
        let url = get("--url").ok_or("--url is required")?;
        let keys = match (env::var("CONFORMANCE_API_KEY"), env::var("CONFORMANCE_SECRET_KEY")) {
            (Ok(k), Ok(s)) => Some((k, s)),
            _ => None,
        };
        Remote::new(&url, keys)
    };
    match args.first().map(String::as_str) {
        Some("record") => {
            let target = remote()?;
            let reference = format!("{} ({})", target.describe(), version(&target).await);
            for s in &scenarios {
                let rec = recording::record(s, &target, &reference).await?;
                recording::save(&dir("recordings"), &rec)?;
                println!("recorded {} ({} steps)", s.name, rec.steps.len());
            }
            Ok(true)
        }
        Some("compare") if args.iter().any(|a| a == "--in-process") => {
            let registry = match get("--database") {
                Some(url) => stapelwolk_conformance::stapelwolk::registry(&url).await?,
                None => Registry::new(),
            };
            compare(&scenarios, &InProcess::new(registry)).await
        }
        Some("compare") => compare(&scenarios, &remote()?).await,
        _ => Err(
            "usage: stapelwolk-conformance record --url <API URL> | compare (--url <API URL> | --in-process \
                  [--database <URL>]) [--only <scenario>]"
                .into(),
        ),
    }
}

/// Compares `target` with the recordings; true if every step matches.
async fn compare<T: Target>(scenarios: &[Scenario], target: &T) -> Result<bool, String> {
    let mut all_equal = true;
    for s in scenarios {
        let rec = recording::load(&dir("recordings"), &s.name)?;
        let reports = recording::compare(&rec, target).await?;
        let failing: Vec<_> = reports.iter().filter(|r| !r.differences.is_empty()).collect();
        if failing.is_empty() {
            println!("ok   {} ({} steps)", s.name, reports.len());
            continue;
        }
        all_equal = false;
        println!("FAIL {} ({} of {} steps differ)", s.name, failing.len(), reports.len());
        for r in failing {
            println!("  {} {:?} {:?}", r.step.command, r.step.format, r.step.params);
            for d in &r.differences {
                println!("    {d}");
            }
        }
    }
    Ok(all_equal)
}

/// The server's `cloudstackversion`, for the recording header.
async fn version(target: &Remote) -> String {
    let step = Step {
        command: "listCapabilities".into(),
        params: Vec::new(),
        format: Format::Json,
    };
    let Ok(reply) = target.call(&step).await else {
        return "unknown version".into();
    };
    serde_json::from_str::<serde_json::Value>(&reply.body)
        .ok()
        .and_then(|v| {
            v["listcapabilitiesresponse"]["capability"]["cloudstackversion"]
                .as_str()
                .map(String::from)
        })
        .unwrap_or_else(|| "unknown version".into())
}
