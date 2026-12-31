// SPDX-License-Identifier: Apache-2.0

//! Limits against a real database with the CloudStack schema. Ignored by default; run as
//! `stapelwolk-db`'s database tests (see CONTRIBUTING.md), with the same variables.

use std::env;

use sea_query::{Expr, ExprTrait, Query};
use stapelwolk_accounting::{AccountingError, DbSource, Limits, OwnerKind, ResourceType, Source, UNLIMITED};
use stapelwolk_db::Db;
use stapelwolk_db::tables::cloud::{Account, Domain, ResourceLimit};

async fn db() -> Db {
    let url = env::var("STAPELWOLK_TEST_DATABASE_URL").expect("set STAPELWOLK_TEST_DATABASE_URL");
    Db::connect_url(&url).await.unwrap()
}

/// On a deployed database every default reads, ROOT and the admin are unlimited. A bare
/// schema has no settings, accounts or domains: then every lookup is unlimited or missing.
#[tokio::test]
#[ignore = "needs a database (STAPELWOLK_TEST_DATABASE_URL)"]
async fn defaults_read_and_root_is_unlimited() {
    let source = DbSource::new(db().await);
    let mut missing = 0;
    for owner in [OwnerKind::Domain, OwnerKind::Account, OwnerKind::Project] {
        for ty in ResourceType::ALL {
            match source.default_limit(owner, ty).await {
                Ok(_) => {}
                Err(AccountingError::MissingDefault(_)) => missing += 1,
                Err(e) => panic!("{owner:?} {ty:?}: {e}"),
            }
        }
    }
    assert!(missing == 0 || missing == 50, "{missing} of 50 defaults are missing");
    let limits = Limits::new(source);
    for ty in ResourceType::ALL {
        assert_eq!(limits.domain(1, ty).await.unwrap(), UNLIMITED, "{ty:?}");
        assert_eq!(limits.account(2, ty).await.unwrap(), UNLIMITED, "{ty:?}");
    }
}

const PARENT: u64 = 900_201;
const CHILD: u64 = 900_202;
const ACCOUNT: u64 = 900_210;

async fn cleanup(db: &Db) {
    for q in [
        Query::delete()
            .from_table(ResourceLimit::Table)
            .and_where(Expr::col(ResourceLimit::DomainId).is_in([PARENT, CHILD]))
            .to_owned(),
        Query::delete()
            .from_table(ResourceLimit::Table)
            .and_where(Expr::col(ResourceLimit::AccountId).eq(ACCOUNT))
            .to_owned(),
        Query::delete()
            .from_table(Account::Table)
            .and_where(Expr::col(Account::Id).eq(ACCOUNT))
            .to_owned(),
        Query::delete()
            .from_table(Domain::Table)
            .and_where(Expr::col(Domain::Id).eq(CHILD))
            .to_owned(),
        Query::delete()
            .from_table(Domain::Table)
            .and_where(Expr::col(Domain::Id).eq(PARENT))
            .to_owned(),
    ] {
        db.execute(&q).await.unwrap();
    }
}

#[tokio::test]
#[ignore = "needs a database (STAPELWOLK_TEST_DATABASE_URL)"]
async fn limits_come_from_the_domain_tree_and_the_account() {
    if env::var("STAPELWOLK_TEST_DATABASE_WRITE").as_deref() != Ok("1") {
        eprintln!("skipped: set STAPELWOLK_TEST_DATABASE_WRITE=1 to allow writes");
        return;
    }
    let db = db().await;
    cleanup(&db).await;
    let domain = |id: u64, parent: u64, path: &str| {
        Query::insert()
            .into_table(Domain::Table)
            .columns([
                Domain::Id,
                Domain::Parent,
                Domain::Name,
                Domain::Owner,
                Domain::Path,
                Domain::Level,
            ])
            .values_panic([
                Expr::val(id),
                Expr::val(parent),
                Expr::val(format!("sw-acct-{id}")),
                Expr::val(2),
                Expr::val(path.to_string()),
                Expr::val(if parent == 1 { 1 } else { 2 }),
            ])
            .to_owned()
    };
    let limit = |owner: (ResourceLimit, u64), ty: &str, max: i64, tag: Option<&str>| {
        Query::insert()
            .into_table(ResourceLimit::Table)
            .columns([owner.0, ResourceLimit::Type, ResourceLimit::Max, ResourceLimit::Tag])
            .values_panic([
                Expr::val(owner.1),
                Expr::val(ty.to_string()),
                Expr::val(max),
                Expr::val(tag.map(str::to_string)),
            ])
            .to_owned()
    };
    for q in [
        domain(PARENT, 1, "/sw-acct-parent/"),
        domain(CHILD, PARENT, "/sw-acct-parent/sw-acct-child/"),
        Query::insert()
            .into_table(Account::Table)
            .columns([Account::Id, Account::AccountName, Account::Type, Account::DomainId])
            .values_panic([Expr::val(ACCOUNT), Expr::val("sw-acct"), Expr::val(0), Expr::val(CHILD)])
            .to_owned(),
        limit((ResourceLimit::DomainId, PARENT), "volume", 7, None),
        limit((ResourceLimit::DomainId, CHILD), "snapshot", 9, None),
        // A tagged limit is not the untagged one.
        limit((ResourceLimit::DomainId, CHILD), "volume", 3, Some("ssd")),
        limit((ResourceLimit::AccountId, ACCOUNT), "vpc", 4, None),
    ] {
        db.execute(&q).await.unwrap();
    }

    let limits = Limits::new(DbSource::new(db.clone()));
    let child = CHILD as i64;
    assert_eq!(limits.domain(child, ResourceType::Snapshot).await.unwrap(), 9);
    assert_eq!(limits.domain(child, ResourceType::Volume).await.unwrap(), 7);
    assert_eq!(limits.domain(PARENT as i64, ResourceType::Volume).await.unwrap(), 7);
    assert_eq!(limits.account(ACCOUNT as i64, ResourceType::Vpc).await.unwrap(), 4);

    cleanup(&db).await;
}
