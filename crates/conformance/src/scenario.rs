// SPDX-License-Identifier: Apache-2.0

//! Scenarios: named lists of API calls.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The response format a step asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// `response=json`
    #[default]
    Json,
    /// `response=xml`
    Xml,
    /// No `response` parameter: the server's default.
    Default,
}

impl Format {
    /// The cloudstack-rs format.
    pub fn client(self) -> cloudstack_rs::Format {
        match self {
            Format::Json => cloudstack_rs::Format::Json,
            Format::Xml => cloudstack_rs::Format::Xml,
            Format::Default => cloudstack_rs::Format::ServerDefault,
        }
    }
}

/// One API call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// The API command.
    pub command: String,
    /// Parameters, in order, sent as given (names are not lowercased by the harness).
    #[serde(default)]
    pub params: Vec<(String, String)>,
    /// The response format.
    #[serde(default)]
    pub format: Format,
}

/// A named list of calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scenario {
    /// Unique name; also the recording's file name.
    pub name: String,
    /// What the scenario checks.
    pub description: String,
    /// The calls, in order.
    pub steps: Vec<Step>,
}

/// All scenarios in `dir` (`*.json`), sorted by name.
pub fn load_dir(dir: &Path) -> Result<Vec<Scenario>, String> {
    let mut out = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|e| e == "json") {
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let s: Scenario = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            out.push(s);
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}
