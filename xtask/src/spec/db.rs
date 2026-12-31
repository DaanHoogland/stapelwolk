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

/// Default collations of the reference server. CloudStack's SQL leaves collations to the
/// server's default (it names one only where it needs it), so these are not part of the
/// schema: a server of another version or vendor gives the same schema its own default.
const SERVER_DEFAULT_COLLATIONS: &[&str] = &["utf8mb4_0900_ai_ci"];

/// Removes what depends on the instance or the dump session: auto-increment counters, view
/// definers, the reference server's default collations, and the `SET` statements mysqldump
/// writes around tables and routines (character sets, `sql_mode`, binary log and GTID state).
/// `SET` statements inside routine bodies are kept. Applying it twice gives the same result.
pub(super) fn normalise_dump(dump: &str) -> String {
    let mut out = String::new();
    let mut in_routine = false;
    let mut in_set = false;
    for line in dump.lines() {
        let trimmed = line.trim();
        match trimmed {
            "DELIMITER ;;" => in_routine = true,
            "DELIMITER ;" => in_routine = false,
            _ => {}
        }
        if !in_routine && (in_set || is_session_set(trimmed)) {
            // A statement can span lines, as a long GTID set does.
            in_set = !trimmed.ends_with(';');
            continue;
        }
        let mut line = strip_between(line, " AUTO_INCREMENT=", ' ');
        line = strip_definer(&line);
        if !in_routine {
            line = strip_default_collations(&line);
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Drops `COLLATE x` and `COLLATE=x` where `x` is a server default.
fn strip_default_collations(line: &str) -> String {
    let mut s = line.to_string();
    for c in SERVER_DEFAULT_COLLATIONS {
        s = s
            .replace(&format!(" COLLATE {c}"), "")
            .replace(&format!(" COLLATE={c}"), "");
    }
    s
}

/// `SET ...;` or a versioned comment `/*!50003 SET ... */ ;`.
fn is_session_set(line: &str) -> bool {
    if line.starts_with("SET ") {
        return true;
    }
    line.strip_prefix("/*!")
        .map(|rest| rest.trim_start_matches(|c: char| c.is_ascii_digit()))
        .is_some_and(|rest| rest.trim_start().starts_with("SET "))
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

/// The columns of every view in `cloud` and `cloud_usage`, in order, with their MySQL type and
/// nullability. `mysqldump` writes views as stand-ins (`1 AS col`) without types, and the
/// read models need them.
pub fn views(conn: &[String]) -> Result<Vec<Value>, String> {
    let out = run(
        "mysql",
        conn,
        &[
            "-N",
            "-B",
            "-e",
            "SELECT c.table_schema, c.table_name, c.column_name, c.column_type, c.is_nullable \
             FROM information_schema.columns c JOIN information_schema.views v \
             ON v.table_schema = c.table_schema AND v.table_name = c.table_name \
             WHERE c.table_schema IN ('cloud', 'cloud_usage') \
             ORDER BY c.table_schema, c.table_name, c.ordinal_position",
        ],
    )?;
    let mut views: Vec<Value> = Vec::new();
    for line in out.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let [schema, table, column, ty, nullable] = f.as_slice() else {
            return Err(format!("views: unexpected line {line:?}"));
        };
        let column = serde_json::json!({ "name": column, "type": ty, "nullable": *nullable == "YES" });
        match views.last_mut() {
            Some(v) if v["database"] == *schema && v["name"] == *table => {
                if let Some(cols) = v["columns"].as_array_mut() {
                    cols.push(column);
                }
            }
            _ => views.push(serde_json::json!({ "database": schema, "name": table, "columns": [column] })),
        }
    }
    Ok(views)
}

/// Settings whose default CloudStack generates for each installation, so the default is an
/// instance detail rather than part of the contract.
const PER_INSTALL: &[&str] = &["custom.cs.identifier"];

/// Rows of `cloud.configuration` without instance state: `value` and `updated` are dropped, and
/// the default of hidden or secure settings, and of [`PER_INSTALL`] ones, is withheld.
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
        let per_install = row
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|n| PER_INSTALL.contains(&n));
        if per_install || matches!(row.get("category").and_then(Value::as_str), Some("Hidden" | "Secure")) {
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

    #[test]
    fn drops_session_settings_outside_routines() {
        let dump = "SET @MYSQLDUMP_TEMP_LOG_BIN = @@SESSION.SQL_LOG_BIN;\n\
                    SET @@GLOBAL.GTID_PURGED=/*!80000 '+'*/ 'a:1-5',\n\
                    'b:1-3';\n\
                    CREATE TABLE `t` (\n\
                    ) ENGINE=InnoDB;\n\
                    SET character_set_client = @saved_cs_client;\n\
                    /*!50003 SET sql_mode = 'STRICT_TRANS_TABLES' */ ;\n\
                    DELIMITER ;;\n\
                    CREATE PROCEDURE `p`()\n\
                    SET @x = 1;\n\
                    END ;;\n\
                    DELIMITER ;\n\
                    SET @@SESSION.SQL_LOG_BIN = @MYSQLDUMP_TEMP_LOG_BIN;\n";
        let want = "CREATE TABLE `t` (\n) ENGINE=InnoDB;\nDELIMITER ;;\nCREATE PROCEDURE `p`()\n\
                    SET @x = 1;\nEND ;;\nDELIMITER ;\n";
        assert_eq!(normalise_dump(dump), want);
        assert_eq!(normalise_dump(want), want);
    }

    #[test]
    fn drops_server_default_collations_only() {
        let dump = "CREATE DATABASE `cloud` /*!40100 DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci */;\n\
                    `a` text CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci,\n\
                    `b` varchar(10) COLLATE utf8mb3_general_ci NOT NULL,\n\
                    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;\n";
        let want = "CREATE DATABASE `cloud` /*!40100 DEFAULT CHARACTER SET utf8mb4 */;\n\
                    `a` text CHARACTER SET utf8mb4,\n\
                    `b` varchar(10) COLLATE utf8mb3_general_ci NOT NULL,\n\
                    ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;\n";
        assert_eq!(normalise_dump(dump), want);
    }
}
