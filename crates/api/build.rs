// SPDX-License-Identifier: Apache-2.0

//! Generates the API types from `spec/api` (see `docs/adr/0005-generated-api-types.md`).

use std::env;
use std::fs;
use std::path::PathBuf;

/// The CloudStack version whose API is generated.
const VERSION: &str = "24.0.0";

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let spec_dir = manifest.join("../../spec");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));

    let spec = stapelwolk_codegen::load(&spec_dir, VERSION).unwrap_or_else(|e| panic!("reading the API spec: {e}"));
    for input in &spec.inputs {
        println!("cargo::rerun-if-changed={}", input.display());
    }
    fs::write(out.join("responses.rs"), stapelwolk_codegen::responses(&spec))
        .unwrap_or_else(|e| panic!("writing responses.rs: {e}"));
    let commands = stapelwolk_codegen::commands(&spec).unwrap_or_else(|e| panic!("generating commands: {e}"));
    fs::write(out.join("commands.rs"), commands).unwrap_or_else(|e| panic!("writing commands.rs: {e}"));
}
