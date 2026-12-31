// SPDX-License-Identifier: Apache-2.0

//! Table and column identifiers from `spec/schema/<version>.sql` (ADR 0003).
//!
//! Each database (`cloud`, `cloud_usage`) becomes a module with a `Schema` identifier and one
//! enum per table and view: a `Table` variant for the table itself and one variant per column,
//! each implementing `sea_query::Iden`. A wrong table or column name then fails to compile, and
//! `xtask check-tables` can see which tables a crate uses.

use std::fmt::Write;

/// A database in the schema dump.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Database {
    /// `cloud` or `cloud_usage`.
    pub name: String,
    /// Its tables and views, in dump order.
    pub tables: Vec<Table>,
}

/// A table or view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The table name.
    pub name: String,
    /// A view rather than a table.
    pub view: bool,
    /// Columns, in order.
    pub columns: Vec<Column>,
}

/// A column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// The column name.
    pub name: String,
    /// The column definition after the name, for tables; empty for views.
    pub definition: String,
}

/// Parses a `mysqldump` schema as `spec-extract db` writes it.
pub fn parse(dump: &str) -> Vec<Database> {
    let mut dbs: Vec<Database> = Vec::new();
    let mut current: Option<usize> = None;
    let mut open: Option<Table> = None;
    for line in dump.lines() {
        if let Some(table) = open.as_mut() {
            let ended = if table.view {
                line.trim_end().ends_with("*/;")
            } else {
                line.starts_with(')')
            };
            if let Some(column) = column_of(line, table.view) {
                table.columns.push(column);
            }
            if ended && let (Some(t), Some(i)) = (open.take(), current) {
                dbs[i].tables.push(t);
            }
            continue;
        }
        if let Some(name) = between(line, "USE `", "`") {
            current = Some(match dbs.iter().position(|d| d.name == name) {
                Some(i) => i,
                None => {
                    dbs.push(Database {
                        name: name.to_string(),
                        tables: Vec::new(),
                    });
                    dbs.len() - 1
                }
            });
        } else if let Some(name) = between(line, "CREATE TABLE `", "`") {
            open = Some(Table {
                name: name.to_string(),
                view: false,
                columns: Vec::new(),
            });
        } else if line.starts_with("/*!50001 CREATE VIEW `") && line.trim_end().ends_with("AS SELECT") {
            // mysqldump's stand-in for a view: `1 AS `col`` per column, until `*/;`.
            if let Some(name) = between(line, "CREATE VIEW `", "`") {
                open = Some(Table {
                    name: name.to_string(),
                    view: true,
                    columns: Vec::new(),
                });
            }
        }
    }
    dbs
}

fn between<'a>(line: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = line.find(start)? + start.len();
    let to = line[from..].find(end)? + from;
    Some(&line[from..to])
}

fn column_of(line: &str, view: bool) -> Option<Column> {
    if view {
        let name = between(line, "AS `", "`")?;
        return Some(Column {
            name: name.to_string(),
            definition: String::new(),
        });
    }
    let rest = line.strip_prefix("  `")?;
    let end = rest.find('`')?;
    let definition = rest[end + 1..].trim().trim_end_matches(',').to_string();
    Some(Column {
        name: rest[..end].to_string(),
        definition,
    })
}

/// `snake_case` or `camelCase` to `CamelCase`.
pub fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut upper = true;
    for c in name.chars() {
        if c == '_' || c == '-' || c == ' ' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, 'T');
    }
    out
}

/// The Rust type name of every table and view: `(database, table, type name)`, as
/// [`tables`] names them. `xtask check-tables` uses this to map identifiers back to tables.
pub fn type_names(dump: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for db in parse(dump) {
        let mut names = Unique::default();
        for t in &db.tables {
            out.push((db.name.clone(), t.name.clone(), names.take(camel(&t.name))));
        }
    }
    out
}

/// Rust source for all databases in `dump`, plus a row struct for every view described in
/// `views` (the JSON of `spec/schema/<version>.views.json`; empty for none).
pub fn tables(dump: &str, views: &str) -> String {
    let views: Vec<serde_json::Value> = serde_json::from_str::<serde_json::Value>(views)
        .ok()
        .and_then(|v| v.get("views").and_then(|v| v.as_array()).cloned())
        .unwrap_or_default();
    let mut out = String::from(
        "// SPDX-License-Identifier: Apache-2.0\n\
         // @generated by stapelwolk-codegen from spec/schema. Do not edit.\n",
    );
    for db in parse(dump) {
        let _ = write!(
            out,
            "\n/// Database `{0}`.\npub mod {0} {{\n    use std::borrow::Cow;\n\n    use sea_query::Iden;\n\n    \
             /// The database itself, for qualified table references such as `(Schema, T::Table)`.\n    \
             #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n    pub struct Schema;\n\n    \
             impl Iden for Schema {{\n        fn quoted(&self) -> Cow<'static, str> {{\n            Cow::Borrowed({0:?})\n        }}\n\n        \
             fn unquoted(&self) -> &str {{\n            {0:?}\n        }}\n    }}\n",
            db.name
        );
        let mut type_names = Unique::default();
        for t in &db.tables {
            let type_name = type_names.take(camel(&t.name));
            out.push_str(&table(&db.name, t, &type_name));
            let described = views.iter().find(|v| {
                v.get("database").and_then(|d| d.as_str()) == Some(db.name.as_str())
                    && v.get("name").and_then(|n| n.as_str()) == Some(t.name.as_str())
            });
            if let Some(view) = described {
                out.push_str(&view_row(t, &type_name, view));
            }
        }
        out.push_str("}\n");
    }
    out
}

/// The enum variant for each column, as [`table`] names them.
fn variants(t: &Table) -> Vec<(String, String)> {
    let mut names = Unique::default();
    names.take("Table".into());
    t.columns
        .iter()
        .map(|c| (c.name.clone(), names.take(camel(&c.name))))
        .collect()
}

/// The Rust type of a MySQL column type as `information_schema.columns.column_type` gives it,
/// if this generator handles it.
pub fn rust_type(column_type: &str) -> Option<&'static str> {
    let t = column_type.to_ascii_lowercase();
    let unsigned = t.contains("unsigned");
    let base = t.split(['(', ' ']).next().unwrap_or("");
    Some(match base {
        "bigint" if unsigned => "u64",
        "bigint" => "i64",
        "int" | "integer" | "mediumint" if unsigned => "u32",
        "int" | "integer" | "mediumint" => "i32",
        "smallint" if unsigned => "u16",
        "smallint" => "i16",
        "tinyint" if t.starts_with("tinyint(1)") => "bool",
        "tinyint" if unsigned => "u8",
        "tinyint" => "i8",
        "varchar" | "char" | "text" | "tinytext" | "mediumtext" | "longtext" | "enum" | "set" => "String",
        "datetime" | "timestamp" => "sqlx::types::chrono::NaiveDateTime",
        "date" => "sqlx::types::chrono::NaiveDate",
        "double" => "f64",
        "float" => "f32",
        // As its exact decimal text, which is how MySQL sends a DECIMAL; see `view_row`.
        "decimal" => "String",
        _ => return None,
    })
}

/// `<Type>Row`: a view's row with typed fields, its column list and a decoder.
fn view_row(t: &Table, type_name: &str, view: &serde_json::Value) -> String {
    let variants = variants(t);
    let columns = view
        .get("columns")
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();
    let mut fields = String::new();
    let mut decode = String::new();
    let mut list = Vec::new();
    let mut idents = crate::rust::Names::default();
    for c in &columns {
        let name = c.get("name").and_then(|n| n.as_str()).unwrap_or_default();
        let column_type = c.get("type").and_then(|n| n.as_str()).unwrap_or_default();
        let nullable = c.get("nullable").and_then(serde_json::Value::as_bool).unwrap_or(true);
        let Some(variant) = variants.iter().find(|(n, _)| n == name).map(|(_, v)| v) else {
            return format!("\n    // {type_name}Row: column `{name}` is not in the schema dump.\n");
        };
        let Some(ty) = rust_type(column_type) else {
            return format!("\n    // {type_name}Row: column `{name}` has unsupported type `{column_type}`.\n");
        };
        let ty = if nullable {
            format!("Option<{ty}>")
        } else {
            ty.to_string()
        };
        let ident = idents.unique(crate::rust::snake(name));
        let _ = writeln!(
            fields,
            "        /// `{name}` `{column_type}`{}.",
            if nullable { "" } else { " NOT NULL" }
        );
        let _ = writeln!(fields, "        pub {ident}: {ty},");
        // sqlx decodes DECIMAL only into decimal crates; its wire form is the decimal text,
        // so read that without sqlx's type check rather than pull one in.
        let get = if column_type.starts_with("decimal") {
            "try_get_unchecked"
        } else {
            "try_get"
        };
        let _ = writeln!(
            decode,
            "                {ident}: row.{get}({type_name}::{variant}.name())?,"
        );
        list.push(format!("{type_name}::{variant}"));
    }
    format!(
        "\n    /// A row of `{name}`.\n    #[derive(Debug, Clone, PartialEq)]\n    pub struct {type_name}Row {{\n{fields}    }}\n\n    \
         impl {type_name}Row {{\n        /// The columns, in order: select these to decode a row.\n        \
         pub const COLUMNS: [{type_name}; {n}] = [{cols}];\n\n        /// Decodes a row selected with [`Self::COLUMNS`].\n        \
         pub fn decode(row: &sqlx::mysql::MySqlRow) -> Result<Self, sqlx::Error> {{\n            use sqlx::Row as _;\n            \
         Ok(Self {{\n{decode}            }})\n        }}\n    }}\n",
        name = t.name,
        n = list.len(),
        cols = list.join(", "),
    )
}

fn table(db: &str, t: &Table, type_name: &str) -> String {
    let kind = if t.view { "View" } else { "Table" };
    let variants = variants(t);
    let mut decl = String::new();
    let mut names = String::new();
    for (c, (_, v)) in t.columns.iter().zip(&variants) {
        let v = v.clone();
        if c.definition.is_empty() {
            let _ = writeln!(decl, "        /// Column `{}`.", c.name);
        } else {
            let _ = writeln!(
                decl,
                "        /// Column `{}`: `{}`.",
                c.name,
                c.definition.replace('`', "'")
            );
        }
        let _ = writeln!(decl, "        {v},");
        let _ = writeln!(names, "                Self::{v} => {:?},", c.name);
    }
    format!(
        "\n    /// {kind} `{db}.{name}`.\n    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n    pub enum {type_name} {{\n        \
         /// The {lower} itself.\n        Table,\n{decl}    }}\n\n    impl {type_name} {{\n        \
         /// The table or column name.\n        pub const fn name(self) -> &'static str {{\n            match self {{\n                \
         Self::Table => {name:?},\n{names}            }}\n        }}\n    }}\n\n    impl Iden for {type_name} {{\n        \
         fn quoted(&self) -> Cow<'static, str> {{\n            Cow::Borrowed(self.name())\n        }}\n\n        \
         fn unquoted(&self) -> &str {{\n            self.name()\n        }}\n    }}\n",
        name = t.name,
        lower = kind.to_lowercase(),
    )
}

/// Hands out names, appending `2`, `3`, ... to repeats.
#[derive(Default)]
struct Unique(std::collections::HashSet<String>);

impl Unique {
    fn take(&mut self, base: String) -> String {
        let mut name = base.clone();
        let mut n = 2;
        while !self.0.insert(name.clone()) {
            name = format!("{base}{n}");
            n += 1;
        }
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = "USE `cloud`;
CREATE TABLE `account` (
  `id` bigint unsigned NOT NULL AUTO_INCREMENT,
  `account_name` varchar(100) DEFAULT NULL COMMENT 'name',
  `table` int DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `i_account__removed` (`removed`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb3;
/*!50001 CREATE VIEW `account_view` AS SELECT
 1 AS `id`,
 1 AS `vmLimit`,
 1 AS `vm_limit`*/;
USE `cloud_usage`;
CREATE TABLE `usage_event` (
  `id` bigint unsigned NOT NULL
) ENGINE=InnoDB;
USE `cloud`;
/*!50001 VIEW `account_view` AS select 1 */;
";

    #[test]
    fn parses_tables_views_and_databases() {
        let dbs = parse(DUMP);
        assert_eq!(dbs.len(), 2);
        let cloud = &dbs[0];
        assert_eq!(cloud.name, "cloud");
        let account = &cloud.tables[0];
        let cols: Vec<&str> = account.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(cols, ["id", "account_name", "table"]);
        assert_eq!(
            account.columns[1].definition,
            "varchar(100) DEFAULT NULL COMMENT 'name'"
        );
        let view = &cloud.tables[1];
        assert!(view.view);
        assert_eq!(view.columns.len(), 3);
        assert_eq!(dbs[1].tables[0].name, "usage_event");
    }

    #[test]
    fn names() {
        assert_eq!(camel("account_view"), "AccountView");
        assert_eq!(camel("vmLimit"), "VmLimit");
        assert_eq!(camel("ip6_address"), "Ip6Address");
        let src = tables(DUMP, "");
        assert!(src.contains("pub enum AccountView"), "{src}");
        // `table` and the second `VmLimit` are renamed.
        assert!(src.contains("Self::Table2 => \"table\""), "{src}");
        assert!(src.contains("Self::VmLimit2 => \"vm_limit\""), "{src}");
    }
}
