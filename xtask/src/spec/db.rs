// SPDX-License-Identifier: Apache-2.0

//! Schema and settings from a deployed CloudStack database, through the `mysql` and
//! `mysqldump` clients. Connection options are passed through unchanged.

use std::process::Command;

use serde_json::{Map, Value};

fn run(tool: &str, conn: &[String], args: &[&str]) -> Result<String, String> {
    let out = Command::new(tool)
        .args(conn)
        .args(args)
        .output()
        .map_err(|e| format!("{tool}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{tool}: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The newest version in the `version` table.
pub fn version(conn: &[String]) -> Result<String, String> {
    let v = run(
        "mysql",
        conn,
        &[
            "-N",
            "-B",
            "-e",
            "SELECT version FROM cloud.version ORDER BY id DESC LIMIT 1",
        ],
    )?;
    let v = v.trim();
    if v.is_empty() {
        Err("cloud.version is empty".into())
    } else {
        Ok(v.to_string())
    }
}

/// `CREATE` statements for `cloud` and `cloud_usage`, without data and without anything that
/// depends on the instance (auto-increment counters, view definers, session settings).
pub fn schema(conn: &[String]) -> Result<String, String> {
    let dump = run(
        "mysqldump",
        conn,
        &[
            "--no-data",
            "--skip-comments",
            "--skip-add-drop-table",
            "--skip-set-charset",
            "--routines",
            "--databases",
            "cloud",
            "cloud_usage",
        ],
    )?;
    Ok(normalise_dump(&dump))
}

fn normalise_dump(dump: &str) -> String {
    let mut out = String::new();
    for line in dump.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("/*!") && trimmed.contains(" SET ") && trimmed.ends_with("*/;") {
            continue;
        }
        let mut line = strip_between(line, " AUTO_INCREMENT=", ' ');
        line = strip_definer(&line);
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn strip_between(line: &str, start: &str, end: char) -> String {
    match line.find(start) {
        Some(i) => {
            let rest = &line[i + start.len()..];
            let tail = rest.find(end).map_or("", |j| &rest[j..]);
            format!("{}{}", &line[..i], tail)
        }
        None => line.to_string(),
    }
}

/// Removes `DEFINER=`user`@`host`` clauses, which name the account that loaded the schema.
fn strip_definer(line: &str) -> String {
    let mut s = line.to_string();
    while let Some(i) = s.find("DEFINER=`") {
        // DEFINER=`user`@`host`: the fourth backtick closes the clause.
        let Some((j, _)) = s[i..].match_indices('`').nth(3) else {
            break;
        };
        let mut end = i + j + 1;
        while s[end..].starts_with(' ') {
            end += 1;
        }
        s.replace_range(i..end, "");
    }
    s
}

/// Rows of `cloud.configuration` without instance state: `value` and `updated` are dropped, and
/// the default of hidden or secure settings is withheld.
pub fn settings(conn: &[String]) -> Result<Vec<Value>, String> {
    let out = run(
        "mysql",
        conn,
        &["-B", "-e", "SELECT * FROM cloud.configuration ORDER BY name, instance"],
    )?;
    let mut lines = out.lines();
    let header: Vec<&str> = lines.next().ok_or("configuration: no header")?.split('\t').collect();
    let mut rows = Vec::new();
    for line in lines {
        let mut row = Map::new();
        for (col, raw) in header.iter().zip(line.split('\t')) {
            if matches!(*col, "value" | "updated") {
                continue;
            }
            let v = if raw == "NULL" {
                Value::Null
            } else {
                Value::String(unescape(raw))
            };
            let v = match (*col, &v) {
                ("scope" | "is_dynamic" | "group_id" | "subgroup_id", Value::String(s)) => {
                    s.parse::<i64>().map_or(v.clone(), |n| Value::Number(n.into()))
                }
                _ => v,
            };
            row.insert(col.to_string(), v);
        }
        if matches!(row.get("category").and_then(Value::as_str), Some("Hidden" | "Secure")) {
            row.insert("default_value".into(), Value::Null);
        }
        rows.push(Value::Object(row));
    }
    Ok(rows)
}

/// Undoes the escaping of `mysql -B` output.
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_instance_details() {
        let dump = "/*!40101 SET character_set_client = utf8 */;\n\
                    ) ENGINE=InnoDB AUTO_INCREMENT=42 DEFAULT CHARSET=utf8mb3;\n\
                    /*!50013 DEFINER=`cloud`@`localhost` SQL SECURITY DEFINER */\n";
        assert_eq!(
            normalise_dump(dump),
            ") ENGINE=InnoDB DEFAULT CHARSET=utf8mb3;\n/*!50013 SQL SECURITY DEFINER */\n"
        );
        assert_eq!(unescape(r"a\tb\\c\n"), "a\tb\\c\n");
    }
}
