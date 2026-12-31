// SPDX-License-Identifier: Apache-2.0

//! Recordings: the reference's normalised replies to a scenario, stored as JSON.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::diff::{self, Difference};
use crate::normalise::{Body, Placeholders, mask_body};
use crate::scenario::{Scenario, Step};
use crate::target::{Reply, Target};

/// A normalised reply as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedReply {
    /// HTTP status.
    pub status: u16,
    /// `Content-Type`.
    pub content_type: Option<String>,
    /// The normalised body: JSON as JSON, anything else as a string.
    pub body: Value,
    /// Whether `body` holds JSON or text.
    pub json: bool,
}

impl RecordedReply {
    fn from_reply(reply: &Reply, placeholders: &mut Placeholders) -> RecordedReply {
        match placeholders.body(&reply.body) {
            Body::Json(v) => RecordedReply {
                status: reply.status,
                content_type: reply.content_type.clone(),
                body: v,
                json: true,
            },
            Body::Text(t) => RecordedReply {
                status: reply.status,
                content_type: reply.content_type.clone(),
                body: Value::String(t),
                json: false,
            },
        }
    }

    fn body(&self) -> Body {
        let body = match (&self.body, self.json) {
            (v, true) => Body::Json(v.clone()),
            (Value::String(s), false) => Body::Text(s.clone()),
            (v, false) => Body::Text(v.to_string()),
        };
        mask_body(body)
    }
}

/// One recorded step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedStep {
    /// The call.
    pub step: Step,
    /// The reference's reply.
    pub reply: RecordedReply,
}

/// A scenario as the reference answered it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recording {
    /// The scenario name.
    pub scenario: String,
    /// The reference: URL and `cloudstackversion`.
    pub reference: String,
    /// The steps and replies.
    pub steps: Vec<RecordedStep>,
}

/// Runs `scenario` against `target` and records the replies.
pub async fn record<T: Target>(scenario: &Scenario, target: &T, reference: &str) -> Result<Recording, String> {
    let mut placeholders = Placeholders::default();
    let mut steps = Vec::new();
    for step in &scenario.steps {
        let reply = target
            .call(step)
            .await
            .map_err(|e| format!("{} {}: {e}", scenario.name, step.command))?;
        steps.push(RecordedStep {
            step: step.clone(),
            reply: RecordedReply::from_reply(&reply, &mut placeholders),
        });
    }
    Ok(Recording {
        scenario: scenario.name.clone(),
        reference: reference.to_string(),
        steps,
    })
}

/// How one step of a target compares with the recording.
#[derive(Debug)]
pub struct StepReport {
    /// The call.
    pub step: Step,
    /// Status, content type and body differences.
    pub differences: Vec<String>,
}

/// Runs the recorded steps against `target` and compares the replies.
pub async fn compare<T: Target>(recording: &Recording, target: &T) -> Result<Vec<StepReport>, String> {
    let mut placeholders = Placeholders::default();
    let mut out = Vec::new();
    for rec in &recording.steps {
        let reply = target
            .call(&rec.step)
            .await
            .map_err(|e| format!("{} {}: {e}", recording.scenario, rec.step.command))?;
        let actual = RecordedReply::from_reply(&reply, &mut placeholders);
        let mut differences = Vec::new();
        if actual.status != rec.reply.status {
            differences.push(format!("status: expected {}, got {}", rec.reply.status, actual.status));
        }
        if !same_content_type(rec.reply.content_type.as_deref(), actual.content_type.as_deref()) {
            differences.push(format!(
                "content type: expected {:?}, got {:?}",
                rec.reply.content_type, actual.content_type
            ));
        }
        differences.extend(
            diff::bodies(&rec.reply.body(), &actual.body())
                .iter()
                .map(Difference::to_string),
        );
        out.push(StepReport {
            step: rec.step.clone(),
            differences,
        });
    }
    Ok(out)
}

/// Content types compared without case and spacing differences.
fn same_content_type(a: Option<&str>, b: Option<&str>) -> bool {
    let norm = |s: Option<&str>| s.map(|s| s.to_ascii_lowercase().replace(' ', ""));
    norm(a) == norm(b)
}

/// Writes a recording to `dir/<scenario>.json`.
pub fn save(dir: &Path, recording: &Recording) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(format!("{}.json", recording.scenario));
    let text = serde_json::to_string_pretty(recording).map_err(|e| e.to_string())? + "\n";
    fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Reads `dir/<scenario>.json`.
pub fn load(dir: &Path, scenario: &str) -> Result<Recording, String> {
    let path = dir.join(format!("{scenario}.json"));
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}
