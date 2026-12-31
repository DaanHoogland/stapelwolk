// SPDX-License-Identifier: Apache-2.0

//! Generated response types written as XML, the way `ApiResponseSerializer` writes them.

use stapelwolk_api::generated::responses::{
    AutoScaleVmProfileResponse, NetworkACLResponse, ResourceTagResponse, UserVmResponse,
};
use stapelwolk_api::response::{RoleType, WriteOptions, to_json, to_xml};

fn options(caller: RoleType) -> WriteOptions {
    WriteOptions {
        caller,
        log: false,
        encode: false,
        utc_offset_minutes: 0,
    }
}

#[test]
fn values_are_escaped_and_role_restricted_fields_follow_the_caller() {
    let acl = NetworkACLResponse {
        name: Some("a<b & 'c'".into()),
        for_display: Some(true),
        ..Default::default()
    };
    assert_eq!(
        to_xml(&acl, Some("networkacl"), &options(RoleType::User)),
        "<networkacl><name>a&lt;b &amp; &apos;c&apos;</name></networkacl>"
    );
    assert_eq!(
        to_xml(&acl, Some("networkacl"), &options(RoleType::Admin)),
        "<networkacl><name>a&lt;b &amp; &apos;c&apos;</name><fordisplay>true</fordisplay></networkacl>"
    );
}

#[test]
fn encoding_applies_to_every_scalar() {
    let acl = NetworkACLResponse {
        name: Some("a b".into()),
        ..Default::default()
    };
    let options = WriteOptions {
        encode: true,
        ..options(RoleType::User)
    };
    assert_eq!(to_xml(&acl, None, &options), "<name>a%20b</name>");
}

#[test]
fn fields_without_serialized_name_are_json_only() {
    let profile = AutoScaleVmProfileResponse {
        id: Some("p".into()),
        cs_url: Some("http://x".into()),
        ..Default::default()
    };
    assert_eq!(to_xml(&profile, None, &options(RoleType::Admin)), "<id>p</id>");
    assert!(to_json(&profile, &options(RoleType::Admin)).contains(r#""csUrl":"http://x""#));
}

#[test]
fn lists_of_responses_are_named_after_the_field() {
    let tag = |k: &str| ResourceTagResponse {
        key: Some(k.into()),
        ..Default::default()
    };
    let vm = UserVmResponse {
        name: Some("vm".into()),
        tags: Some(vec![tag("a"), tag("b")]),
        ..Default::default()
    };
    let xml = to_xml(&vm, Some("virtualmachine"), &options(RoleType::Admin));
    assert!(xml.starts_with("<virtualmachine><name>vm</name>"), "{xml}");
    assert!(
        xml.contains("<tags><key>a</key></tags><tags><key>b</key></tags>"),
        "{xml}"
    );
}
