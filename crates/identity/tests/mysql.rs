// SPDX-License-Identifier: Apache-2.0

//! `Identity` against a real database with the CloudStack schema. Ignored by default; run as
//! `stapelwolk-db`'s database tests (see CONTRIBUTING.md), with the same variables.

use std::env;

use sea_query::{Expr, ExprTrait, Query, SimpleExpr};
use stapelwolk_config::{DbStore, Scope, Settings};
use stapelwolk_db::Db;
use stapelwolk_db::tables::cloud::{Account, AccountDetails, Configuration, Domain, DomainDetails};
use stapelwolk_identity::{AccountType, Identity};

async fn db() -> Db {
    let url = env::var("STAPELWOLK_TEST_DATABASE_URL").expect("set STAPELWOLK_TEST_DATABASE_URL");
    Db::connect_url(&url).await.unwrap()
}

#[tokio::test]
#[ignore = "needs a database (STAPELWOLK_TEST_DATABASE_URL)"]
async fn root_domain_and_admin_account_on_a_deployed_database() {
    let identity = Identity::new(db().await);
    // A bare schema has neither; a deployed one has ROOT (1) and the admin account (2).
    if let Some(root) = identity.domain(1).await.unwrap() {
        assert_eq!(root.parent, None);
        assert_eq!(root.path, "/");
    }
    if let Some(admin) = identity.account(2).await.unwrap() {
        assert_eq!(admin.account_type, AccountType::Admin);
        assert_eq!(admin.domain_id, Some(1));
    }
}

const TOP: i64 = 900_001;
const CHILD: i64 = 900_002;
const GONE: i64 = 900_003;
const ACCOUNT: i64 = 900_010;

async fn cleanup(db: &Db, setting: &str) {
    let deletes = [
        Query::delete()
            .from_table(AccountDetails::Table)
            .and_where(Expr::col(AccountDetails::AccountId).eq(ACCOUNT))
            .to_owned(),
        Query::delete()
            .from_table(DomainDetails::Table)
            .and_where(Expr::col(DomainDetails::DomainId).is_in([TOP, CHILD, GONE]))
            .to_owned(),
        Query::delete()
            .from_table(Account::Table)
            .and_where(Expr::col(Account::Id).eq(ACCOUNT))
            .to_owned(),
        Query::delete()
            .from_table(Domain::Table)
            .and_where(Expr::col(Domain::Id).is_in([CHILD, GONE]))
            .to_owned(),
        Query::delete()
            .from_table(Domain::Table)
            .and_where(Expr::col(Domain::Id).eq(TOP))
            .to_owned(),
        Query::delete()
            .from_table(Configuration::Table)
            .and_where(Expr::col(Configuration::Name).eq(setting))
            .to_owned(),
    ];
    for d in &deletes {
        db.execute(d).await.unwrap();
    }
}

fn domain(id: i64, parent: Option<i64>, path: &str, removed: bool) -> sea_query::InsertStatement {
    let removed: SimpleExpr = if removed {
        Expr::cust("NOW()")
    } else {
        Expr::val(Option::<String>::None)
    };
    Query::insert()
        .into_table(Domain::Table)
        .columns([
            Domain::Id,
            Domain::Parent,
            Domain::Name,
            Domain::Owner,
            Domain::Path,
            Domain::Removed,
        ])
        .values_panic([
            Expr::val(id),
            Expr::val(parent),
            Expr::val(path),
            Expr::val(2),
            Expr::val(path),
            removed,
        ])
        .to_owned()
}

#[tokio::test]
#[ignore = "needs a database (STAPELWOLK_TEST_DATABASE_URL)"]
async fn hierarchy_and_settings_through_identity() {
    if env::var("STAPELWOLK_TEST_DATABASE_WRITE").as_deref() != Ok("1") {
        eprintln!("skipped: set STAPELWOLK_TEST_DATABASE_WRITE=1 to allow writes");
        return;
    }
    let db = db().await;
    let setting = format!("stapelwolk.identity.test.{}", std::process::id());
    cleanup(&db, &setting).await;

    db.execute(&domain(TOP, None, "/sw-top/", false)).await.unwrap();
    db.execute(&domain(CHILD, Some(TOP), "/sw-top/sw-child/", false))
        .await
        .unwrap();
    db.execute(&domain(GONE, Some(TOP), "/sw-top/sw-gone/", true))
        .await
        .unwrap();
    let account = Query::insert()
        .into_table(Account::Table)
        .columns([Account::Id, Account::AccountName, Account::Type, Account::DomainId])
        .values_panic([Expr::val(ACCOUNT), Expr::val("sw-user"), Expr::val(0), Expr::val(CHILD)])
        .to_owned();
    db.execute(&account).await.unwrap();

    let identity = Identity::new(db.clone());
    let a = identity.account(ACCOUNT).await.unwrap().unwrap();
    assert_eq!((a.account_type, a.domain_id), (AccountType::Normal, Some(CHILD)));
    assert_eq!(identity.domain(CHILD).await.unwrap().unwrap().parent, Some(TOP));
    assert_eq!(
        identity.domain(GONE).await.unwrap(),
        None,
        "removed domains are not found"
    );

    // A key settable at account and domain scope: without an account value, the account's
    // domain answers (the parent-scope fallback), whatever the inheritance switches say.
    let scopes = i64::from(Scope::Account.bit() | Scope::Domain.bit());
    let config = Query::insert()
        .into_table(Configuration::Table)
        .columns([
            Configuration::Instance,
            Configuration::Name,
            Configuration::Value,
            Configuration::Scope,
        ])
        .values_panic([
            Expr::val("DEFAULT"),
            Expr::val(setting.as_str()),
            Expr::val("global"),
            Expr::val(scopes),
        ])
        .to_owned();
    db.execute(&config).await.unwrap();
    let detail = Query::insert()
        .into_table(DomainDetails::Table)
        .columns([DomainDetails::DomainId, DomainDetails::Name, DomainDetails::Value])
        .values_panic([Expr::val(CHILD), Expr::val(setting.as_str()), Expr::val("child")])
        .to_owned();
    db.execute(&detail).await.unwrap();

    let settings = Settings::new(DbStore::new(db.clone()), identity.clone());
    assert_eq!(
        settings
            .in_scope(&setting, Scope::Account, ACCOUNT)
            .await
            .unwrap()
            .as_deref(),
        Some("child")
    );

    let own = Query::insert()
        .into_table(AccountDetails::Table)
        .columns([AccountDetails::AccountId, AccountDetails::Name, AccountDetails::Value])
        .values_panic([Expr::val(ACCOUNT), Expr::val(setting.as_str()), Expr::val("own")])
        .to_owned();
    db.execute(&own).await.unwrap();
    assert_eq!(
        settings
            .in_scope(&setting, Scope::Account, ACCOUNT)
            .await
            .unwrap()
            .as_deref(),
        Some("own")
    );

    cleanup(&db, &setting).await;
}
