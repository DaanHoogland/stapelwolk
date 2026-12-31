// SPDX-License-Identifier: Apache-2.0

//! Repository checks.
//!
//! - `check-deps`: every crate declares a layer in `[package.metadata.stapelwolk]`, and
//!   depends only on crates in the layers its own layer allows (see `docs/MODULES.md`).
//!   Crates in the `build` layer are code generators: any crate may use them as a
//!   build dependency, and none as a normal dependency.
//! - `check-headers`: every Rust source file starts with the SPDX licence line.
//! - `check`: both.

use std::fs;
use std::path::{Path, PathBuf};

const HEADER: &str = "// SPDX-License-Identifier: Apache-2.0";

/// Which layers a crate in a given layer may depend on.
fn allowed(layer: &str) -> Option<&'static [&'static str]> {
    Some(match layer {
        "foundation" | "build" => &[],
        "platform" | "spi" => &["foundation", "platform"],
        "driver" => &["foundation", "platform", "spi"],
        "domain" | "edge" => &["foundation", "platform", "spi", "domain"],
        "app" => &["foundation", "platform", "spi", "domain", "edge", "driver"],
        // Test crates may drive the composed server.
        "test" => &["foundation", "platform", "spi", "domain", "edge", "driver", "app"],
        _ => return None,
    })
}

struct Manifest {
    name: String,
    layer: Option<String>,
    deps: Vec<String>,
    build_deps: Vec<String>,
}

pub fn check_deps(root: &Path) -> Vec<String> {
    let manifests: Vec<Manifest> = crate_dirs(root)
        .iter()
        .filter_map(|d| fs::read_to_string(d.join("Cargo.toml")).ok())
        .map(|text| parse_manifest(&text))
        .collect();
    let layer_of = |name: &str| manifests.iter().find(|m| m.name == name).and_then(|m| m.layer.clone());

    let mut errors = Vec::new();
    for m in &manifests {
        let Some(layer) = &m.layer else {
            errors.push(format!("{}: no layer in [package.metadata.stapelwolk]", m.name));
            continue;
        };
        let Some(ok) = allowed(layer) else {
            errors.push(format!("{}: unknown layer `{layer}`", m.name));
            continue;
        };
        for dep in &m.build_deps {
            match layer_of(dep).as_deref() {
                Some("build") => {}
                Some(_) => errors.push(format!("{}: build dependency {dep} is not a `build` crate", m.name)),
                None => errors.push(format!("{}: build dependency {dep} is not a workspace crate", m.name)),
            }
        }
        for dep in &m.deps {
            match layer_of(dep) {
                Some(dl) if dl == "build" => {
                    errors.push(format!("{} must use {dep} as a build dependency only", m.name));
                }
                Some(dl) if ok.contains(&dl.as_str()) => {}
                Some(dl) => errors.push(format!("{} ({layer}) must not depend on {dep} ({dl})", m.name)),
                None => errors.push(format!("{}: dependency {dep} is not a workspace crate", m.name)),
            }
        }
    }
    errors
}

/// A small reader for the parts of a crate manifest this check needs.
fn parse_manifest(text: &str) -> Manifest {
    let mut m = Manifest {
        name: String::new(),
        layer: None,
        deps: Vec::new(),
        build_deps: Vec::new(),
    };
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim().trim_matches('"'));
        match section {
            "[package]" if key == "name" => m.name = value.to_string(),
            "[package.metadata.stapelwolk]" if key == "layer" => m.layer = Some(value.to_string()),
            "[dependencies]" | "[build-dependencies]" => {
                let dep = key.split('.').next().unwrap_or(key);
                if dep.starts_with("stapelwolk-") {
                    let list = if section == "[dependencies]" {
                        &mut m.deps
                    } else {
                        &mut m.build_deps
                    };
                    list.push(dep.to_string());
                }
            }
            _ => {}
        }
    }
    m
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

pub fn check_headers(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    for dir in ["crates", "drivers", "xtask"] {
        rust_files(&root.join(dir), &mut files);
    }
    files
        .into_iter()
        .filter(|f| !fs::read_to_string(f).is_ok_and(|t| t.starts_with(HEADER)))
        .map(|f| format!("{}: missing `{HEADER}`", f.strip_prefix(root).unwrap_or(&f).display()))
        .collect()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() && !path.ends_with("target") {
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
    fn parses_layer_and_deps() {
        let m = parse_manifest(
            "[package]\nname = \"stapelwolk-x\"\n[package.metadata.stapelwolk]\nlayer = \"domain\"\n\
             [dependencies]\nstapelwolk-core.workspace = true\nstapelwolk-db = { path = \"../db\" }\nserde = \"1\"\n\
             [dev-dependencies]\nstapelwolk-api.workspace = true\n",
        );
        assert_eq!(m.name, "stapelwolk-x");
        assert_eq!(m.layer.as_deref(), Some("domain"));
        assert_eq!(m.deps, ["stapelwolk-core", "stapelwolk-db"]);
    }

    #[test]
    fn drivers_cannot_use_domains() {
        assert!(!allowed("driver").unwrap().contains(&"domain"));
        assert!(!allowed("domain").unwrap().contains(&"edge"));
    }
}
