// SPDX-License-Identifier: Apache-2.0

//! Reads files from a git revision without checking it out.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The commit id a revision points to.
pub fn commit(repo: &Path, rev: &str) -> Result<String, String> {
    Ok(git(repo, &["rev-parse", "--verify", &format!("{rev}^{{commit}}")])?
        .trim()
        .to_string())
}

/// One file's content at a revision.
pub fn show(repo: &Path, rev: &str, path: &str) -> Result<String, String> {
    git(repo, &["show", &format!("{rev}:{path}")])
}

/// All files at `rev` whose path matches `keep`, as `(path, content)`.
pub fn files(repo: &Path, rev: &str, keep: impl Fn(&str) -> bool) -> Result<Vec<(String, String)>, String> {
    let listing = git(repo, &["ls-tree", "-r", "--full-tree", rev])?;
    let wanted: Vec<(String, String)> = listing
        .lines()
        .filter_map(|line| {
            let (meta, path) = line.split_once('\t')?;
            let mut parts = meta.split_whitespace();
            let (_mode, kind, id) = (parts.next()?, parts.next()?, parts.next()?);
            (kind == "blob" && keep(path)).then(|| (id.to_string(), path.to_string()))
        })
        .collect();

    let mut child = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("git cat-file: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("git cat-file: no stdin")?;
    let ids: Vec<String> = wanted.iter().map(|(id, _)| id.clone()).collect();
    let writer = std::thread::spawn(move || {
        for id in ids {
            if writeln!(stdin, "{id}").is_err() {
                break;
            }
        }
    });

    let mut out = BufReader::new(child.stdout.take().ok_or("git cat-file: no stdout")?);
    let mut result = Vec::with_capacity(wanted.len());
    for (_, path) in wanted {
        let mut header = String::new();
        out.read_line(&mut header).map_err(|e| e.to_string())?;
        let size: usize = header
            .split_whitespace()
            .nth(2)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("git cat-file: unexpected header `{}` for {path}", header.trim()))?;
        let mut buf = vec![0; size + 1];
        out.read_exact(&mut buf).map_err(|e| e.to_string())?;
        buf.pop();
        result.push((path, String::from_utf8_lossy(&buf).into_owned()));
    }
    writer.join().map_err(|_| "git cat-file: writer thread failed")?;
    child.wait().map_err(|e| e.to_string())?;
    Ok(result)
}
