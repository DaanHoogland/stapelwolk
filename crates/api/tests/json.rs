// SPDX-License-Identifier: Apache-2.0

//! Generated response types written as JSON, the way CloudStack's Gson setup writes them.

use stapelwolk_api::generated::responses::NetworkACLResponse;
use stapelwolk_api::response::{Response, RoleType, WriteOptions, to_json};

fn options(caller: RoleType) -> WriteOptions {
    WriteOptions {
        caller,
        log: false,
        encode: false,
        utc_offset_minutes: 0,
    }
}

fn acl() -> NetworkACLResponse {
    NetworkACLResponse {
        id: Some("7c4e5b2a".into()),
        name: Some("web <tier>".into()),
        vpc_id: Some("vpc-1".into()),
        for_display: Some(true),
        ..Default::default()
    }
}

#[test]
fn nulls_are_left_out_and_role_restricted_fields_follow_the_caller() {
    assert_eq!(
        to_json(&acl(), &options(RoleType::User)),
        r#"{"id":"7c4e5b2a","name":"web <tier>","vpcid":"vpc-1"}"#
    );
    assert_eq!(
        to_json(&acl(), &options(RoleType::Admin)),
        r#"{"id":"7c4e5b2a","name":"web <tier>","vpcid":"vpc-1","fordisplay":true}"#
    );
}

#[test]
fn inherited_fields_come_after_the_class_own_fields() {
    let mut acl = acl();
    acl.job_id = Some("job-9".into());
    acl.job_status = Some(0);
    assert_eq!(
        to_json(&acl, &options(RoleType::User)),
        r#"{"id":"7c4e5b2a","name":"web <tier>","vpcid":"vpc-1","jobid":"job-9","jobstatus":0}"#
    );
}

#[test]
fn strings_are_url_encoded_when_configured() {
    let options = WriteOptions {
        encode: true,
        ..options(RoleType::User)
    };
    assert_eq!(
        to_json(&acl(), &options),
        r#"{"id":"7c4e5b2a","name":"web%20%3Ctier%3E","vpcid":"vpc-1"}"#
    );
}

#[test]
fn object_names_come_from_the_spec() {
    assert_eq!(acl().object_names(), ["networkacllist"]);
}
