// SPDX-License-Identifier: Apache-2.0

//! `check-tables`: a crate only uses the database tables it declares (ADR 0003).
//!
//! A crate lists the tables it owns in its manifest:
//!
//! ```toml
//! [package.metadata.stapelwolk]
//! tables = ["cloud.configuration", "cloud.version"]
//! ```
//!
//! The check reads every Rust file under the crate's `src/` for identifiers from
//! `stapelwolk_db::tables` (`tables::cloud::Configuration`, or the names in
//! `use ...::tables::cloud::{Configuration, Version}`), maps them back to table names with the
//! same naming the generator uses, and reports:
//!
//! - a table used but not declared;
//! - a declared table that is not in the schema;
//! - a table declared by more than one crate;
//! - a glob import of a tables module, which cannot be checked.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

/// The schema the generated identifiers come from.
const SCHEMA: &str = "spec/schema/24.0.0.sql";

pub fn check_tables(root: &Path) -> Vec<String> {
    let dump = match fs::read_to_string(root.join(SCHEMA)) {
        Ok(d) => d,
        Err(e) => return vec![format!("{SCHEMA}: {e}")],
    };
    // (database, type name) -> "database.table"
    let by_type: HashMap<(String, String), String> = stapelwolk_codegen::tables::type_names(&dump)
        .into_iter()
        .map(|(db, table, ty)| ((db.clone(), ty), format!("{db}.{table}")))
        .collect();
    let known: BTreeSet<&String> = by_type.values().collect();

    let mut errors = Vec::new();
    let mut owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for dir in crate_dirs(root) {
        let Ok(manifest) = fs::read_to_string(dir.join("Cargo.toml")) else {
            continue;
        };
        let name = package_name(&manifest).unwrap_or_else(|| dir.display().to_string());
        let declared = declared_tables(&manifest);
        for t in &declared {
            if !known.contains(t) {
                errors.push(format!("{name}: declares unknown table {t}"));
            }
            owners.entry(t.clone()).or_default().push(name.clone());
        }
        let mut files = Vec::new();
        rust_files(&dir.join("src"), &mut files);
        for file in files {
            let Ok(text) = fs::read_to_string(&file) else { continue };
            let rel = file.strip_prefix(root).unwrap_or(&file).display().to_string();
            for usage in usages(&text) {
                match usage {
                    Usage::Glob(db) => errors.push(format!("{rel}: glob import of tables::{db}; name the tables")),
                    Usage::Type(db, ty) => match by_type.get(&(db.clone(), ty.clone())) {
                        Some(table) if declared.contains(table) => {}
                        Some(table) => errors.push(format!("{rel}: {name} uses {table} without declaring it")),
                        None => {}
                    },
                }
            }
        }
    }
    for (table, crates) in owners {
        if crates.len() > 1 {
            errors.push(format!(
                "{table} is declared by more than one crate: {}",
                crates.join(", ")
            ));
        }
    }
    errors
}

#[derive(Debug, PartialEq, Eq)]
enum Usage {
    /// `(database, type name)`
    Type(String, String),
    /// `tables::<database>::*`
    Glob(String),
}

/// Identifiers used from `tables::cloud` and `tables::cloud_usage`.
fn usages(text: &str) -> Vec<Usage> {
    let mut out = Vec::new();
    for db in ["cloud_usage", "cloud"] {
        let needle = format!("tables::{db}::");
        let mut rest = text;
        while let Some(i) = rest.find(&needle) {
            // `tables::cloud::` must not be the tail of `tables::cloud_usage::`.
            let after = &rest[i + needle.len()..];
            rest = after;
            if let Some(list) = after.strip_prefix('{') {
                let end = list.find('}').unwrap_or(list.len());
                for item in list[..end].split(',') {
                    push(&mut out, db, item.trim());
                }
            } else {
                let ident: String = after
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '*')
                    .collect();
                push(&mut out, db, &ident);
            }
        }
    }
    out
}

fn push(out: &mut Vec<Usage>, db: &str, item: &str) {
    let ident = item.split_whitespace().next().unwrap_or("").trim_end_matches("::");
    match ident {
        "*" => out.push(Usage::Glob(db.into())),
        "" | "self" | "Schema" => {}
        ty => out.push(Usage::Type(db.into(), ty.into())),
    }
}

fn package_name(manifest: &str) -> Option<String> {
    manifest.lines().find_map(|l| {
        l.trim()
            .strip_prefix("name = ")
            .map(|v| v.trim_matches('"').to_string())
    })
}

/// The `tables = [...]` array of `[package.metadata.stapelwolk]`, which may span lines.
fn declared_tables(manifest: &str) -> BTreeSet<String> {
    let mut section = "";
    let mut collecting = false;
    let mut text = String::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') && !collecting {
            section = line;
            continue;
        }
        if section == "[package.metadata.stapelwolk]" && line.starts_with("tables") {
            collecting = true;
        }
        if collecting {
            text.push_str(line);
            if line.contains(']') {
                break;
            }
        }
    }
    text.split('"').skip(1).step_by(2).map(String::from).collect()
}

fn crate_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = subdirs(&root.join("crates"));
    for kind in subdirs(&root.join("drivers")) {
        dirs.extend(subdirs(&kind));
    }
    dirs
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    v.sort();
    v
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_paths_and_use_lists() {
        let text = "use stapelwolk_db::tables::cloud::{AccountView, Configuration as C, Schema};\n\
                    let q = tables::cloud_usage::UsageEvent::Table;\n\
                    use crate::tables::cloud::Version;\n\
                    use stapelwolk_db::tables::cloud::*;";
        assert_eq!(
            usages(text),
            [
                Usage::Type("cloud_usage".into(), "UsageEvent".into()),
                Usage::Type("cloud".into(), "AccountView".into()),
                Usage::Type("cloud".into(), "Configuration".into()),
                Usage::Type("cloud".into(), "Version".into()),
                Usage::Glob("cloud".into()),
            ]
        );
    }

    #[test]
    fn reads_declared_tables() {
        let manifest = "[package]\nname = \"x\"\n\n[package.metadata.stapelwolk]\nlayer = \"platform\"\n\
                        tables = [\n    \"cloud.version\",\n    \"cloud.configuration\",\n]\n\n[dependencies]\n";
        let t: Vec<String> = declared_tables(manifest).into_iter().collect();
        assert_eq!(t, ["cloud.configuration", "cloud.version"]);
        assert!(declared_tables("[package]\nname = \"y\"\n").is_empty());
    }
}
