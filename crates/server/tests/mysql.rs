// SPDX-License-Identifier: Apache-2.0

//! The composed handlers against a real database with the CloudStack schema. Ignored by
//! default; run as `stapelwolk-db`'s database tests (see CONTRIBUTING.md), with the same
//! variables. Needs a deployed database (settings, ROOT and the admin account), so on a bare
//! schema it does nothing.

use std::env;

use sea_query::{Expr, ExprTrait, Query};
use serde_json::Value;
use stapelwolk_api::dispatch::Call;
use stapelwolk_api::params::NoEntities;
use stapelwolk_api::request::Server;
use stapelwolk_db::Db;
use stapelwolk_db::tables::cloud::{Configuration, Domain, DomainDetails, ResourceLimit};

const PARENT: u64 = 900_301;
const CHILD: u64 = 900_302;

async fn cleanup(db: &Db) {
    for q in [
        Query::delete()
            .from_table(ResourceLimit::Table)
            .and_where(Expr::col(ResourceLimit::DomainId).is_in([PARENT, CHILD]))
            .to_owned(),
        Query::delete()
            .from_table(DomainDetails::Table)
            .and_where(Expr::col(DomainDetails::DomainId).is_in([PARENT, CHILD]))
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

async fn setting(db: &Db, name: &str) -> Option<String> {
    let q = Query::select()
        .column(Configuration::Value)
        .from(Configuration::Table)
        .and_where(Expr::col(Configuration::Name).eq(name))
        .to_owned();
    let row = db.fetch_optional(&q).await.unwrap()?;
    sqlx::Row::try_get(&row, Configuration::Value.name()).unwrap()
}

async fn list(db: &Db, params: &[(&str, &str)]) -> Value {
    let registry = stapelwolk_server::handlers(db);
    let server = Server {
        registry: &registry,
        resolver: &NoEntities,
        utc_offset_minutes: 0,
    };
    let mut pairs = vec![
        ("command".to_string(), "listDomains".to_string()),
        ("response".into(), "json".into()),
    ];
    pairs.extend(params.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    let reply = server.handle(&pairs, &Call::system()).await;
    let body: Value = serde_json::from_str(&reply.body).unwrap_or_else(|e| panic!("{e}: {}", reply.body));
    assert_eq!(reply.status, 200, "{body}");
    body["listdomainsresponse"].clone()
}

fn domain<'a>(response: &'a Value, name: &str) -> &'a Value {
    response["domain"]
        .as_array()
        .and_then(|d| d.iter().find(|d| d["name"] == name))
        .unwrap_or_else(|| panic!("no domain {name} in {response}"))
}

#[tokio::test]
#[ignore = "needs a database (STAPELWOLK_TEST_DATABASE_URL)"]
async fn list_domains_on_a_tree() {
    if env::var("STAPELWOLK_TEST_DATABASE_WRITE").as_deref() != Ok("1") {
        eprintln!("skipped: set STAPELWOLK_TEST_DATABASE_WRITE=1 to allow writes");
        return;
    }
    let url = env::var("STAPELWOLK_TEST_DATABASE_URL").expect("set STAPELWOLK_TEST_DATABASE_URL");
    let db = Db::connect_url(&url).await.unwrap();
    let Some(vm_default) = setting(&db, "max.domain.user.vms").await else {
        eprintln!("skipped: not a deployed database");
        return;
    };
    cleanup(&db).await;
    let insert_domain = |id: u64, parent: u64, name: &str, path: &str, level: i32| {
        Query::insert()
            .into_table(Domain::Table)
            .columns([
                Domain::Id,
                Domain::Parent,
                Domain::Name,
                Domain::Uuid,
                Domain::Owner,
                Domain::Path,
                Domain::Level,
                Domain::ChildCount,
                Domain::Created,
            ])
            .values_panic([
                Expr::val(id),
                Expr::val(parent),
                Expr::val(name.to_string()),
                Expr::val(format!("6f1e1d3c-0000-4000-8000-000000{id}")),
                Expr::val(2),
                Expr::val(path.to_string()),
                Expr::val(level),
                Expr::val(i32::from(id == PARENT)),
                Expr::cust("'2026-12-31 10:20:30'"),
            ])
            .to_owned()
    };
    let limit = |domain: u64, ty: &str, max: i64| {
        Query::insert()
            .into_table(ResourceLimit::Table)
            .columns([ResourceLimit::DomainId, ResourceLimit::Type, ResourceLimit::Max])
            .values_panic([Expr::val(domain), Expr::val(ty.to_string()), Expr::val(max)])
            .to_owned()
    };
    let detail = |domain: u64, name: &str, value: &str| {
        Query::insert()
            .into_table(DomainDetails::Table)
            .columns([DomainDetails::DomainId, DomainDetails::Name, DomainDetails::Value])
            .values_panic([
                Expr::val(domain),
                Expr::val(name.to_string()),
                Expr::val(value.to_string()),
            ])
            .to_owned()
    };
    for q in [
        insert_domain(PARENT, 1, "sw-ld", "/sw-ld/", 1),
        insert_domain(CHILD, PARENT, "sw-ld-c", "/sw-ld/sw-ld-c/", 2),
        limit(PARENT, "volume", 7),
        limit(CHILD, "snapshot", 9),
        limit(CHILD, "primary_storage", 5 * 1024 * 1024 * 1024),
        detail(CHILD, "vm.allocation.algorithm", "random"),
        detail(CHILD, "use.system.public.ips", "false"),
    ] {
        db.execute(&q).await.unwrap();
    }

    let all = list(&db, &[("keyword", "sw-ld")]).await;
    assert_eq!(all["count"], 2, "{all}");
    let parent = domain(&all, "sw-ld");
    let child = domain(&all, "sw-ld-c");
    assert_eq!(parent["haschild"], true);
    assert_eq!(parent["parentdomainname"], "ROOT");
    assert_eq!(parent["path"], "ROOT/sw-ld");
    assert_eq!(child["haschild"], false);
    assert_eq!(child["level"], 2);
    assert_eq!(child["parentdomainname"], "sw-ld");
    assert_eq!(child["parentdomainid"], parent["id"]);
    assert_eq!(child["path"], "ROOT/sw-ld/sw-ld-c");
    assert_eq!(child["created"], "2026-12-31T10:20:30+0000");
    // Own, inherited from the parent, and the default.
    assert_eq!(child["snapshotlimit"], "9");
    assert_eq!(child["volumelimit"], "7");
    assert_eq!(child["volumeavailable"], "7");
    let vm = if vm_default.parse::<i64>().unwrap() < 0 {
        "Unlimited".to_string()
    } else {
        vm_default
    };
    assert_eq!(child["vmlimit"], vm.as_str());
    // Storage in GiB.
    assert_eq!(child["primarystoragelimit"], "5");
    assert_eq!(child["secondarystoragetotal"], 0.0);
    // The details, in the order Java's HashMap gives them.
    let details: Vec<&String> = child["domaindetails"].as_object().unwrap().keys().collect();
    assert_eq!(details, ["use.system.public.ips", "vm.allocation.algorithm"]);
    assert!(parent.get("domaindetails").is_none());

    // Paging: the count stays, the page has the second domain.
    let page = list(&db, &[("keyword", "sw-ld"), ("page", "2"), ("pagesize", "1")]).await;
    assert_eq!(page["count"], 2);
    assert_eq!(page["domain"].as_array().unwrap().len(), 1);
    assert_eq!(page["domain"][0]["name"], "sw-ld-c");

    // details=min leaves the limits out.
    let min = list(&db, &[("name", "sw-ld-c"), ("details", "min")]).await;
    assert_eq!(min["count"], 1);
    assert!(min["domain"][0].get("vmlimit").is_none());

    // Level and name filters.
    assert_eq!(list(&db, &[("keyword", "sw-ld"), ("level", "1")]).await["count"], 1);
    assert_eq!(list(&db, &[("name", "no-such-domain")]).await, serde_json::json!({}));

    cleanup(&db).await;
}
