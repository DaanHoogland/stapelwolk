// SPDX-License-Identifier: Apache-2.0

//! Repository tooling, run as `cargo xtask <command>`.
//!
//! - `check`, `check-deps`, `check-headers`: repository rules, see [`checks`].
//! - `check-tables`: crates use only the database tables they declare, see [`tables`].
//! - `spec-extract`: write the CloudStack contracts into `spec/`, see [`spec`].

mod checks;
mod spec;
mod tables;

use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask <check | check-deps | check-headers | check-tables | spec-extract ...>";

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the workspace root");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let errors = match args.first().map(String::as_str) {
        Some("check-deps") => checks::check_deps(root),
        Some("check-headers") => checks::check_headers(root),
        Some("check-tables") => tables::check_tables(root),
        Some("check") => [
            checks::check_deps(root),
            checks::check_headers(root),
            tables::check_tables(root),
        ]
        .concat(),
        Some("spec-extract") => spec::run(root, &args[1..]).err().into_iter().collect(),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    for e in &errors {
        eprintln!("error: {e}");
    }
    if errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
