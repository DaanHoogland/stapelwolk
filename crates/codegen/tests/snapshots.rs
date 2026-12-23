// SPDX-License-Identifier: Apache-2.0

//! Snapshot tests: the code generated from the fixtures in `tests/fixtures` must match the
//! files in `tests/snapshots`. After an intended change to the generator, update them with
//! `UPDATE_SNAPSHOTS=1 cargo test -p stapelwolk-codegen` and review the diff.

use std::env;
use std::fs;
use std::path::PathBuf;

use stapelwolk_codegen::Spec;

fn dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join(name)
}

fn fixture_spec() -> Spec {
    let commands = fs::read_to_string(dir("fixtures").join("commands.json")).expect("fixture");
    let responses = fs::read_to_string(dir("fixtures").join("responses.json")).expect("fixture");
    Spec::from_json(&commands, &responses).expect("fixture spec")
}

fn check(name: &str, actual: &str) {
    let path = dir("snapshots").join(name);
    if env::var_os("UPDATE_SNAPSHOTS").is_some() {
        fs::write(&path, actual).expect("write snapshot");
        return;
    }
    let expected = fs::read_to_string(&path).unwrap_or_default();
    assert!(
        expected == actual,
        "{} differs from the generated code; run with UPDATE_SNAPSHOTS=1 and review the diff",
        path.display()
    );
}

#[test]
fn responses() {
    check("responses.rs", &stapelwolk_codegen::responses(&fixture_spec()));
}

#[test]
fn commands() {
    check(
        "commands.rs",
        &stapelwolk_codegen::commands(&fixture_spec()).expect("generate"),
    );
}
