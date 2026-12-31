// SPDX-License-Identifier: Apache-2.0

//! Generates the table and column identifiers from `spec/schema` (ADR 0003, ADR 0005).

use std::env;
use std::fs;
use std::path::PathBuf;

/// The CloudStack version whose schema is generated.
const VERSION: &str = "24.0.0";

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let schema = manifest.join("../../spec/schema").join(format!("{VERSION}.sql"));
    let views = manifest.join("../../spec/schema").join(format!("{VERSION}.views.json"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    println!("cargo::rerun-if-changed={}", schema.display());
    println!("cargo::rerun-if-changed={}", views.display());
    let dump = fs::read_to_string(&schema).unwrap_or_else(|e| panic!("{}: {e}", schema.display()));
    let views = fs::read_to_string(&views).unwrap_or_else(|e| panic!("{}: {e}", views.display()));
    fs::write(out.join("tables.rs"), stapelwolk_codegen::tables::tables(&dump, &views))
        .unwrap_or_else(|e| panic!("writing tables.rs: {e}"));
}
