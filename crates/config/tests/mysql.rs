// SPDX-License-Identifier: Apache-2.0

//! `DbStore` against a real database with the CloudStack schema. Ignored by default; run as
//! `stapelwolk-db`'s database tests (see CONTRIBUTING.md), with the same variables.

use std::env;

use sea_query::{Expr, ExprTrait, Query};
use stapelwolk_config::{ConfigError, DbStore, Hierarchy, Scope, Settings};
use stapelwolk_db::Db;
use stapelwolk_db::tables::cloud::Configuration;

/// No accounts or domains: enough for global values and missing overrides.
struct Flat;

impl Hierarchy for Flat {
    async fn account_domain(&self, _: i64) -> Result<Option<i64>, ConfigError> {
        Ok(None)
    }
    async fn parent_domain(&self, _: i64) -> Result<Option<i64>, ConfigError> {
        Ok(None)
    }
    async fn domain_exists(&self, _: i64) -> Result<bool, ConfigError> {
        Ok(false)
    }
}

async fn db() -> Db {
    let url = env::var("STAPELWOLK_TEST_DATABASE_URL").expect("set STAPELWOLK_TEST_DATABASE_URL");
    Db::connect_url(&url).await.unwrap()
}

#[tokio::test]
#[ignore = "needs a database (STAPELWOLK_TEST_DATABASE_URL)"]
async fn queries_run_on_the_engine() {
    let settings = Settings::new(DbStore::new(db().await), Flat);
    // Present on a deployed database, absent on a bare schema; either way the queries run.
    let _ = settings.global("enable.account.settings.for.domain").await.unwrap();
    assert_eq!(
        settings.in_scope("no.such.setting", Scope::Account, -1).await.unwrap(),
        None
    );
}

#[tokio::test]
#[ignore = "needs a database (STAPELWOLK_TEST_DATABASE_URL)"]
async fn account_scope_falls_back_to_the_global_value() {
    if env::var("STAPELWOLK_TEST_DATABASE_WRITE").as_deref() != Ok("1") {
        eprintln!("skipped: set STAPELWOLK_TEST_DATABASE_WRITE=1 to allow writes");
        return;
    }
    let db = db().await;
    let name = format!("stapelwolk.config.test.{}", std::process::id());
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
            Configuration::DefaultValue,
            Configuration::Scope,
        ])
        .values_panic([
            Expr::val("DEFAULT"),
            Expr::val(name.as_str()),
            Expr::val("720"),
            Expr::val(i64::from(Scope::Account.bit())),
        ])
        .to_owned();
    db.execute(&insert).await.unwrap();

    let settings = Settings::new(DbStore::new(db.clone()), Flat);
    assert_eq!(settings.i32(&name).await.unwrap(), Some(720));
    assert_eq!(
        settings
            .in_scope(&name, Scope::Account, 999_999)
            .await
            .unwrap()
            .as_deref(),
        Some("720")
    );

    db.execute(&delete).await.unwrap();
}
