// SPDX-License-Identifier: Apache-2.0

//! Reading the API spec.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The API spec of one CloudStack version.
#[derive(Debug)]
pub struct Spec {
    /// `spec/api/<version>/commands.json`, the `commands` array.
    pub commands: Vec<Value>,
    /// `spec/api/<version>/responses.json`, the `responses` array.
    pub responses: Vec<Value>,
    /// The files read, for `cargo::rerun-if-changed`.
    pub inputs: Vec<PathBuf>,
}

/// Reads `spec/api/<version>/` under `spec_dir`.
pub fn load(spec_dir: &Path, version: &str) -> Result<Spec, String> {
    let dir = spec_dir.join("api").join(version);
    let commands = dir.join("commands.json");
    let responses = dir.join("responses.json");
    Ok(Spec {
        commands: array(&commands, "commands")?,
        responses: array(&responses, "responses")?,
        inputs: vec![commands, responses],
    })
}

impl Spec {
    /// A spec from JSON text, for tests.
    pub fn from_json(commands: &str, responses: &str) -> Result<Spec, String> {
        Ok(Spec {
            commands: parse(commands, "commands")?,
            responses: parse(responses, "responses")?,
            inputs: Vec::new(),
        })
    }
}

fn array(path: &Path, key: &str) -> Result<Vec<Value>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text, key).map_err(|e| format!("{}: {e}", path.display()))
}

fn parse(text: &str, key: &str) -> Result<Vec<Value>, String> {
    let doc: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    match doc.get(key) {
        Some(Value::Array(items)) => Ok(items.clone()),
        _ => Err(format!("no `{key}` array")),
    }
}
