// SPDX-License-Identifier: Apache-2.0

//! Running `sea_query` statements: build the SQL for the engine, bind the values, fetch.

use sea_query::{MysqlQueryBuilder, QueryStatementBuilder, Value, Values};
use sqlx::MySql;
use sqlx::mysql::MySqlArguments;
use sqlx::query::Query;

use crate::pool::{Db, DbError};

/// A result row.
pub type Row = sqlx::mysql::MySqlRow;

/// The query builder for the engine in use. Only MySQL and MariaDB for now (ADR 0003).
pub fn query_builder() -> MysqlQueryBuilder {
    MysqlQueryBuilder
}

impl Db {
    /// All rows of a query.
    pub async fn fetch_all(&self, statement: &impl QueryStatementBuilder) -> Result<Vec<Row>, DbError> {
        let (sql, values) = statement.build_any(&query_builder());
        Ok(bind(sqlx::query(&sql), values)?.fetch_all(&self.pool).await?)
    }

    /// The first row of a query, if any.
    pub async fn fetch_optional(&self, statement: &impl QueryStatementBuilder) -> Result<Option<Row>, DbError> {
        let (sql, values) = statement.build_any(&query_builder());
        Ok(bind(sqlx::query(&sql), values)?.fetch_optional(&self.pool).await?)
    }

    /// Runs an insert, update or delete; the number of rows affected.
    pub async fn execute(&self, statement: &impl QueryStatementBuilder) -> Result<u64, DbError> {
        let (sql, values) = statement.build_any(&query_builder());
        Ok(bind(sqlx::query(&sql), values)?
            .execute(&self.pool)
            .await?
            .rows_affected())
    }
}

/// Binds `sea_query` values to a `sqlx` query, in order.
fn bind<'q>(
    mut query: Query<'q, MySql, MySqlArguments>,
    values: Values,
) -> Result<Query<'q, MySql, MySqlArguments>, DbError> {
    for value in values.0 {
        query = match value {
            Value::Bool(v) => query.bind(v),
            Value::TinyInt(v) => query.bind(v),
            Value::SmallInt(v) => query.bind(v),
            Value::Int(v) => query.bind(v),
            Value::BigInt(v) => query.bind(v),
            Value::TinyUnsigned(v) => query.bind(v),
            Value::SmallUnsigned(v) => query.bind(v),
            Value::Unsigned(v) => query.bind(v),
            Value::BigUnsigned(v) => query.bind(v),
            Value::Float(v) => query.bind(v),
            Value::Double(v) => query.bind(v),
            Value::String(v) => query.bind(v),
            Value::Char(v) => query.bind(v.map(String::from)),
            Value::Bytes(v) => query.bind(v),
            Value::ChronoDate(v) => query.bind(v),
            Value::ChronoTime(v) => query.bind(v),
            Value::ChronoDateTime(v) => query.bind(v),
            Value::ChronoDateTimeUtc(v) => query.bind(v),
            other => return Err(DbError::Bind(format!("{other:?}"))),
        };
    }
    Ok(query)
}
