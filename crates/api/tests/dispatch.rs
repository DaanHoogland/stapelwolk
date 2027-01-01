// SPDX-License-Identifier: Apache-2.0

//! Dispatch of generated commands: class selection, parsing, errors and the JSON envelope.

use std::sync::Mutex;

use stapelwolk_api::dispatch::{Call, Handler, Registry, Reply, reply_to_json, select};
use stapelwolk_api::generated::commands::{DeleteZoneCmd, ListZonesCmd};
use stapelwolk_api::generated::responses::ZoneResponse;
use stapelwolk_api::params::{EntityResolver, Params, ParseContext};
use stapelwolk_api::response::{RoleType, WriteOptions};
use stapelwolk_core::{ApiErrorCode, CsError};

const ZONE_UUID: &str = "9e3a5a5c-3d2b-4c1f-9a6e-1f2b3c4d5e6f";

/// `ZoneResponse`'s fields of Java primitive types, which Gson always writes.
const PRIMITIVES: &str = r#""isnsxenabled":false,"ismultiarch":false,"routedmodeenabled":false"#;

struct Zones;
impl EntityResolver for Zones {
    fn id_by_uuid(&self, entity_type: &str, uuid: &str) -> Option<i64> {
        (entity_type == "org.apache.cloudstack.api.response.ZoneResponse" && uuid == ZONE_UUID).then_some(4)
    }
}

fn cx() -> ParseContext<'static> {
    ParseContext {
        command: String::new(),
        caller: RoleType::User,
        resolver: &Zones,
        utc_offset_minutes: 0,
    }
}

/// Records the parsed command and answers with one zone.
#[derive(Default)]
struct ListZones(Mutex<Option<ListZonesCmd>>);

impl Handler<ListZonesCmd> for ListZones {
    async fn handle(&self, _call: Call, cmd: ListZonesCmd) -> Result<Reply, CsError> {
        *self.0.lock().unwrap() = Some(cmd);
        let zone = ZoneResponse {
            id: Some(ZONE_UUID.into()),
            name: Some("z1".into()),
            ..Default::default()
        };
        Ok(Reply::List {
            count: Some(1),
            items: vec![Box::new(zone)],
            object_name: None,
        })
    }
}

struct Never;
impl Handler<DeleteZoneCmd> for Never {
    async fn handle(&self, _call: Call, _cmd: DeleteZoneCmd) -> Result<Reply, CsError> {
        panic!("not reached");
    }
}

#[test]
fn picks_the_class_by_caller() {
    assert!(
        select("listZones", RoleType::Admin)
            .unwrap()
            .class
            .ends_with("ListZonesCmdByAdmin")
    );
    assert!(
        select("listZones", RoleType::User)
            .unwrap()
            .class
            .ends_with(".ListZonesCmd")
    );
    assert!(
        select("listZones", RoleType::DomainAdmin)
            .unwrap()
            .class
            .ends_with(".ListZonesCmd")
    );
    assert!(select("deployVirtualMachine", RoleType::User).unwrap().is_async);
    assert!(select("noSuchCommand", RoleType::User).is_none());
}

#[tokio::test]
async fn parses_and_runs_a_registered_handler() {
    let handler = std::sync::Arc::new(ListZones::default());
    let mut registry = Registry::new();
    struct Shared(std::sync::Arc<ListZones>);
    impl Handler<ListZonesCmd> for Shared {
        async fn handle(&self, call: Call, cmd: ListZonesCmd) -> Result<Reply, CsError> {
            self.0.handle(call, cmd).await
        }
    }
    registry.register(Shared(handler.clone()));

    let params = Params::unpack([
        ("Id", ZONE_UUID),
        ("available", "true"),
        ("page", "1"),
        ("pagesize", "20"),
        ("tags[0].key", "tier"),
    ])
    .unwrap();
    let call = Call::role(RoleType::User);
    let reply = registry.dispatch("listZones", &params, &cx(), &call).await.unwrap();

    let cmd = handler.0.lock().unwrap().clone().unwrap();
    assert_eq!(cmd.id, Some(4));
    assert_eq!(cmd.available, Some(true));
    assert_eq!(cmd.page_size, Some(20));
    assert_eq!(cmd.tags.unwrap()[&0]["key"], "tier");
    assert_eq!(cmd.name, None);

    let info = select("listZones", RoleType::User).unwrap();
    let options = WriteOptions {
        caller: RoleType::User,
        log: false,
        encode: false,
        utc_offset_minutes: 0,
    };
    assert_eq!(
        reply_to_json(info, &reply, &options),
        format!(r#"{{"listzonesresponse":{{"count":1,"zone":[{{"id":"{ZONE_UUID}","name":"z1",{PRIMITIVES}}}]}}}}"#)
    );
}

#[tokio::test]
async fn errors_as_cloudstack_reports_them() {
    let mut registry = Registry::new();
    registry.register(Never);
    let call = Call::role(RoleType::Admin);
    let none = Params::unpack(Vec::<(&str, &str)>::new()).unwrap();

    let err = registry
        .dispatch("deleteZone", &none, &cx(), &call)
        .await
        .err()
        .unwrap();
    assert_eq!(err.code, ApiErrorCode::ParamError);
    assert_eq!(
        err.text,
        "Unable to execute API command deletezone due to missing parameter id"
    );

    let err = registry.dispatch("fooBar", &none, &cx(), &call).await.err().unwrap();
    assert_eq!(err.code, ApiErrorCode::UnsupportedAction);
    assert_eq!(err.text, "Unknown API command: fooBar");

    let err = registry.dispatch("listZones", &none, &cx(), &call).await.err().unwrap();
    assert_eq!(err.code, ApiErrorCode::UnsupportedAction);
}

#[test]
fn empty_lists_and_single_objects() {
    let info = select("listZones", RoleType::User).unwrap();
    let options = WriteOptions {
        caller: RoleType::User,
        log: false,
        encode: false,
        utc_offset_minutes: 0,
    };
    let empty = Reply::List {
        count: Some(0),
        items: Vec::new(),
        object_name: None,
    };
    assert_eq!(reply_to_json(info, &empty, &options), r#"{"listzonesresponse":{}}"#);
    let zone = ZoneResponse {
        name: Some("z1".into()),
        ..Default::default()
    };
    let one = Reply::Object {
        response: Box::new(zone),
        object_name: None,
    };
    assert_eq!(
        reply_to_json(info, &one, &options),
        format!(r#"{{"listzonesresponse":{{"zone":{{"name":"z1",{PRIMITIVES}}}}}}}"#)
    );
}

#[tokio::test]
async fn list_commands_check_page_and_pagesize_together() {
    // BaseListCmd.validateSpecificParameters, after parsing, whether or not a handler is
    // registered; answers as the Java server gave them.
    let registry = Registry::new();
    let call = Call::role(RoleType::User);
    for (params, text) in [
        (
            &[("pagesize", "20")][..],
            Some("\"page\" parameter is required when \"pagesize\" is specified"),
        ),
        (
            &[("page", "1")][..],
            Some("\"pagesize\" parameter is required when \"page\" is specified"),
        ),
        (&[("pagesize", "")][..], Some("For input string: \"\"")),
        (&[("pagesize", "-1")][..], None),
        (&[("page", ""), ("pagesize", "5")][..], None),
    ] {
        let params = Params::unpack(params.iter().copied()).unwrap();
        let err = registry
            .dispatch("listZones", &params, &cx(), &call)
            .await
            .err()
            .unwrap();
        match text {
            Some(text) => {
                assert_eq!(err.text, text);
                assert_eq!(err.code, ApiErrorCode::ParamError);
                assert_eq!(err.cs_code, 9999);
            }
            // Past the checks: not implemented.
            None => assert_eq!(err.code, ApiErrorCode::UnsupportedAction, "{}", err.text),
        }
    }
}
