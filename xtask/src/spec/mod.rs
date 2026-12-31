// SPDX-License-Identifier: Apache-2.0

//! `cargo xtask spec-extract`: writes the CloudStack contracts into `spec/`.
//!
//! ```text
//! spec-extract source --repo <cloudstack checkout> --ref <tag or commit> [--out <dir>]
//! spec-extract db [--only schema|views|settings] [--out <dir>] -- <mysql client options>
//! spec-extract renormalise [--out <dir>]
//! ```
//!
//! `source` reads the Java sources at a git revision (no checkout, no build) and writes
//! `api/<version>/{commands,responses}.json` and `agent/<version>/{commands,types,adapters}.json`.
//! `db` reads a deployed database and writes `schema/<version>.sql`,
//! `schema/<version>.views.json` (the column types of the views, which the dump leaves out)
//! and `settings/<version>.json`. A database fresh from `deploydb` has the full schema, but most
//! settings appear only after a management server has started on it.
//!
//! `renormalise` applies the current dump normalisation to the stored `schema/*.sql` files,
//! for when it changes and no reference database is at hand.

mod agent;
mod api;
mod db;
mod git;
mod index;
mod java;
mod objnames;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let (opts, passthrough) = match args.iter().position(|a| a == "--") {
        Some(i) => (&args[..i], &args[i + 1..]),
        None => (args, &[][..]),
    };
    let get = |flag: &str| {
        opts.iter()
            .position(|a| a == flag)
            .and_then(|i| opts.get(i + 1))
            .cloned()
    };
    let out = get("--out").map_or_else(|| root.join("spec"), PathBuf::from);
    match opts.first().map(String::as_str) {
        Some("source") => {
            let repo = PathBuf::from(get("--repo").ok_or("--repo is required")?);
            let rev = get("--ref").ok_or("--ref is required")?;
            source(&repo, &rev, &out)
        }
        Some("db") => database(passthrough, &out, get("--only").as_deref()),
        Some("renormalise") => renormalise(&out),
        _ => Err("usage: spec-extract source --repo <path> --ref <rev> [--out <dir>] | \
                  spec-extract db [--only schema|views|settings] [--out <dir>] -- <mysql options> | \
                  spec-extract renormalise [--out <dir>]"
            .into()),
    }
}

fn source(repo: &Path, rev: &str, out: &Path) -> Result<(), String> {
    let commit = git::commit(repo, rev)?;
    let pom = pom_version(&git::show(repo, &commit, "pom.xml")?).ok_or("no version in pom.xml")?;
    // A development snapshot is filed under the release it leads to, as the database's
    // `version` table does; `snapshot` records that it is not the release itself.
    let version = pom.trim_end_matches("-SNAPSHOT").to_string();
    let origin = json!({
        "repository": "apache/cloudstack",
        "ref": rev,
        "commit": commit,
        "version": version,
        "snapshot": pom != version,
    });

    let sources = git::files(repo, &commit, |p| p.ends_with(".java") && p.contains("/src/main/java/"))?;
    let parsed = sources.iter().map(|(_, text)| java::parse(text)).collect();
    let ix = index::Index::new(parsed);
    eprintln!("{version} ({rev}): parsed {} Java files", sources.len());

    let names = objnames::collect(&ix, &sources);
    for u in &names.unresolved {
        eprintln!("  object name not resolved: {u}");
    }
    let commands = api::commands(&ix, &names);
    let responses = api::responses(&ix, &names);
    let helper_path = format!("/{}.java", agent::GSON_HELPER.replace('.', "/"));
    let helper = sources
        .iter()
        .find(|(p, _)| p.ends_with(&helper_path))
        .map(|(_, text)| text.as_str())
        .ok_or_else(|| format!("{} not found", agent::GSON_HELPER))?;
    let agent = agent::catalogue(&ix, helper);
    eprintln!(
        "  api: {} command classes, {} response classes; agent: {} commands/answers, {} referenced types",
        commands.len(),
        responses.len(),
        agent.commands.len(),
        agent.types.len()
    );

    let api_dir = out.join("api").join(&version);
    write_json(&api_dir.join("commands.json"), &origin, "commands", commands)?;
    write_json(&api_dir.join("responses.json"), &origin, "responses", responses)?;
    let agent_dir = out.join("agent").join(&version);
    write_json(&agent_dir.join("commands.json"), &origin, "commands", agent.commands)?;
    write_json(&agent_dir.join("types.json"), &origin, "types", agent.types)?;
    write_json(&agent_dir.join("adapters.json"), &origin, "adapters", agent.adapters)
}

fn database(conn: &[String], out: &Path, only: Option<&str>) -> Result<(), String> {
    let (want_schema, want_views, want_settings) = match only {
        None => (true, true, true),
        Some("schema") => (true, false, false),
        Some("views") => (false, true, false),
        Some("settings") => (false, false, true),
        Some(other) => return Err(format!("--only takes `schema`, `views` or `settings`, not `{other}`")),
    };
    let version = db::version(conn)?;
    if want_schema {
        let schema = db::schema(conn)?;
        let path = out.join("schema").join(format!("{version}.sql"));
        fs::create_dir_all(path.parent().unwrap_or(out)).map_err(|e| e.to_string())?;
        fs::write(&path, &schema).map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!(
            "{version}: {} schema lines\n  wrote {}",
            schema.lines().count(),
            path.display()
        );
    }
    if want_views {
        let views = db::views(conn)?;
        eprintln!("{version}: {} views", views.len());
        let origin = json!({ "database": "cloud", "version": version });
        write_json(
            &out.join("schema").join(format!("{version}.views.json")),
            &origin,
            "views",
            views,
        )?;
    }
    if want_settings {
        let settings = db::settings(conn)?;
        eprintln!("{version}: {} settings", settings.len());
        let origin = json!({ "database": "cloud", "version": version });
        write_json(
            &out.join("settings").join(format!("{version}.json")),
            &origin,
            "settings",
            settings,
        )?;
    }
    Ok(())
}

fn renormalise(out: &Path) -> Result<(), String> {
    let dir = out.join("schema");
    let entries = fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|e| e == "sql") {
            let dump = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            fs::write(&path, db::normalise_dump(&dump)).map_err(|e| format!("{}: {e}", path.display()))?;
            eprintln!("  wrote {}", path.display());
        }
    }
    Ok(())
}

/// The project version: the first `<version>` after the root `<artifactId>`.
fn pom_version(pom: &str) -> Option<String> {
    let after = &pom[pom.find("<artifactId>cloudstack</artifactId>")?..];
    let start = after.find("<version>")? + "<version>".len();
    let end = after[start..].find("</version>")?;
    Some(after[start..start + end].trim().to_string())
}

fn write_json(path: &Path, origin: &Value, key: &str, items: Vec<Value>) -> Result<(), String> {
    fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    let doc = json!({ "origin": origin, key: items });
    let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())? + "\n";
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    eprintln!("  wrote {}", path.display());
    Ok(())
}
