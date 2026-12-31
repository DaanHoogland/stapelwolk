// SPDX-License-Identifier: Apache-2.0

//! Tests against a real MySQL or MariaDB database with the CloudStack schema. Ignored by
//! default; CI runs them against every supported engine version (see `.github/workflows`).
//!
//! ```sh
//! STAPELWOLK_TEST_DATABASE_URL=mysql://root@127.0.0.1:3306/cloud \
//!     cargo test -p stapelwolk-db --test mysql -- --ignored
//! ```
//!
//! Read-only unless `STAPELWOLK_TEST_DATABASE_WRITE=1`: then a test also inserts a row into
//! `configuration` and deletes it again.

use std::env;

use sea_query::{Expr, ExprTrait, Query};
use sqlx::Row as _;
use stapelwolk_db::Db;
use stapelwolk_db::tables::cloud::{AccountView, Configuration};

async fn db() -> Db {
    let url = env::var("STAPELWOLK_TEST_DATABASE_URL").expect("set STAPELWOLK_TEST_DATABASE_URL");
    Db::connect_url(&url).await.unwrap()
}

#[tokio::test]
#[ignore = "needs a database (STAPELWOLK_TEST_DATABASE_URL)"]
async fn reads_the_version_and_queries_views() {
    let db = db().await;
    // A fresh schema load has no version rows; a deployed database has one.
    let version = db.current_version().await.unwrap();
    if let Some(v) = &version {
        assert!(!v.is_empty());
    }
    let query = Query::select()
        .column(AccountView::Id)
        .from(AccountView::Table)
        .limit(1)
        .to_owned();
    db.fetch_all(&query).await.unwrap();
}

#[tokio::test]
#[ignore = "needs a database (STAPELWOLK_TEST_DATABASE_URL)"]
async fn configuration_round_trip_with_case_insensitive_lookup() {
    if env::var("STAPELWOLK_TEST_DATABASE_WRITE").as_deref() != Ok("1") {
        eprintln!("skipped: set STAPELWOLK_TEST_DATABASE_WRITE=1 to allow writes");
        return;
    }
    let db = db().await;
    let name = format!("stapelwolk.test.{}", std::process::id());
    let delete = Query::delete()
        .from_table(Configuration::Table)
        .and_where(Expr::col(Configuration::Name).eq(name.as_str()))
        .to_owned();
    db.execute(&delete).await.unwrap();

    let insert = Query::insert()
        .into_table(Configuration::Table)
        .columns([
            Configuration::Instance,
            Configuration::Name,
            Configuration::Value,
            Configuration::IsDynamic,
        ])
        .values_panic([
            Expr::val("DEFAULT"),
            Expr::val(name.as_str()),
            Expr::val("42"),
            Expr::val(true),
        ])
        .to_owned();
    assert_eq!(db.execute(&insert).await.unwrap(), 1);

    // The column's collation is the server's case-insensitive default (ADR 0003).
    let select = Query::select()
        .columns([Configuration::Value, Configuration::IsDynamic, Configuration::Category])
        .from(Configuration::Table)
        .and_where(Expr::col(Configuration::Name).eq(name.to_uppercase()))
        .to_owned();
    let row = db
        .fetch_optional(&select)
        .await
        .unwrap()
        .expect("found with different case");
    assert_eq!(
        row.try_get::<Option<String>, _>("value").unwrap().as_deref(),
        Some("42")
    );
    assert!(row.try_get::<bool, _>("is_dynamic").unwrap());
    assert_eq!(row.try_get::<String, _>("category").unwrap(), "Advanced");

    assert_eq!(db.execute(&delete).await.unwrap(), 1);
}
