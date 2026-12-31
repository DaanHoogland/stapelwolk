// SPDX-License-Identifier: Apache-2.0

//! The read models against a real database with the CloudStack schema. Ignored by default;
//! run as `stapelwolk-db`'s database tests (see CONTRIBUTING.md), with the same variables.

use std::env;

use sea_query::{Expr, ExprTrait, Query};
use stapelwolk_api::views::{DEFAULT_BATCH_SIZE, Views};
use stapelwolk_db::Db;
use stapelwolk_db::tables::cloud::{Account, Domain, User};

async fn db() -> Db {
    let url = env::var("STAPELWOLK_TEST_DATABASE_URL").expect("set STAPELWOLK_TEST_DATABASE_URL");
    Db::connect_url(&url).await.unwrap()
}

#[tokio::test]
#[ignore = "needs a database (STAPELWOLK_TEST_DATABASE_URL)"]
async fn reads_root_and_the_admin_account_on_a_deployed_database() {
    let views = Views::new(db().await, DEFAULT_BATCH_SIZE);
    // A bare schema has no rows; a deployed one has ROOT, the system and the admin account.
    if let Some(root) = views.domains(&[1]).await.unwrap().first() {
        assert_eq!(root.path, "/");
        assert_eq!(root.parent, None);
    }
    let accounts = views.accounts(&[1, 2]).await.unwrap();
    if !accounts.is_empty() {
        assert_eq!(accounts.len(), 2);
        // DECIMAL sums, read as their text.
        for a in &accounts {
            if let Some(bytes) = &a.bytes_received {
                assert!(bytes.chars().all(|c| c.is_ascii_digit()), "{bytes:?}");
            }
        }
        // DECIMAL sums, read as their text.
        for a in &accounts {
            if let Some(bytes) = &a.bytes_received {
                assert!(bytes.chars().all(|c| c.is_ascii_digit()), "{bytes:?}");
            }
        }
        let users = views.users_of_account(2).await.unwrap();
        assert!(users.iter().any(|u| u.username == "admin"));
    }
}

const DOMAIN: u64 = 900_101;
const ACCOUNT: u64 = 900_110;
const USER: u64 = 900_120;

async fn cleanup(db: &Db) {
    for q in [
        Query::delete()
            .from_table(User::Table)
            .and_where(Expr::col(User::Id).eq(USER))
            .to_owned(),
        Query::delete()
            .from_table(Account::Table)
            .and_where(Expr::col(Account::Id).eq(ACCOUNT))
            .to_owned(),
        Query::delete()
            .from_table(Domain::Table)
            .and_where(Expr::col(Domain::Id).eq(DOMAIN))
            .to_owned(),
    ] {
        db.execute(&q).await.unwrap();
    }
}

/// Every column of the three views decodes into the generated types, on every engine.
#[tokio::test]
#[ignore = "needs a database (STAPELWOLK_TEST_DATABASE_URL)"]
async fn rows_decode_with_the_generated_types() {
    if env::var("STAPELWOLK_TEST_DATABASE_WRITE").as_deref() != Ok("1") {
        eprintln!("skipped: set STAPELWOLK_TEST_DATABASE_WRITE=1 to allow writes");
        return;
    }
    let db = db().await;
    cleanup(&db).await;
    let inserts = [
        Query::insert()
            .into_table(Domain::Table)
            .columns([
                Domain::Id,
                Domain::Name,
                Domain::Owner,
                Domain::Path,
                Domain::Uuid,
                Domain::Created,
            ])
            .values_panic([
                Expr::val(DOMAIN),
                Expr::val("sw-views"),
                Expr::val(2),
                Expr::val("/sw-views/"),
                Expr::val("6f1e1d3c-0000-4000-8000-000000900101"),
                Expr::cust("NOW()"),
            ])
            .to_owned(),
        Query::insert()
            .into_table(Account::Table)
            .columns([
                Account::Id,
                Account::AccountName,
                Account::Type,
                Account::DomainId,
                Account::Uuid,
            ])
            .values_panic([
                Expr::val(ACCOUNT),
                Expr::val("sw-views-account"),
                Expr::val(0),
                Expr::val(DOMAIN),
                Expr::val("6f1e1d3c-0000-4000-8000-000000900110"),
            ])
            .to_owned(),
        Query::insert()
            .into_table(User::Table)
            .columns([
                User::Id,
                User::Username,
                User::Password,
                User::AccountId,
                User::Created,
                User::Uuid,
            ])
            .values_panic([
                Expr::val(USER),
                Expr::val("sw-views-user"),
                Expr::val("x"),
                Expr::val(ACCOUNT),
                Expr::cust("NOW()"),
                Expr::val("6f1e1d3c-0000-4000-8000-000000900120"),
            ])
            .to_owned(),
    ];
    for q in &inserts {
        db.execute(q).await.unwrap();
    }

    let views = Views::new(db.clone(), 1);
    let domains = views.domains(&[DOMAIN]).await.unwrap();
    assert_eq!(domains.len(), 1);
    assert_eq!(domains[0].path, "/sw-views/");
    let accounts = views.accounts(&[ACCOUNT]).await.unwrap();
    assert_eq!(accounts[0].account_name.as_deref(), Some("sw-views-account"));
    assert_eq!(accounts[0].domain_path, "/sw-views/");
    let users = views.users_of_account(ACCOUNT).await.unwrap();
    assert_eq!(users[0].username, "sw-views-user");
    assert_eq!(users[0].account_name.as_deref(), Some("sw-views-account"));

    cleanup(&db).await;
}
