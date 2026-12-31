// SPDX-License-Identifier: Apache-2.0

//! One API request, handled the way `ApiServer.handleRequest` and `ApiServlet` do it, from
//! the request parameters to the HTTP reply.
//!
//! 1. `command` names the API; without it the reply is 432 `Invalid request, no command
//!    sent`. `response=json` (in any case) selects JSON, anything else XML.
//! 2. An API name without a command class for the caller gives 432
//!    `Unknown API command: <name>`. These two errors are wrapped in `errorresponse`.
//! 3. The other parameters are unpacked (`ParamUnpackWorker`) and the command class runs
//!    (see [`Registry::run`]). Its errors are wrapped in `<command>response`.
//!
//! Errors use CloudStack's envelope: `uuidList` (JSON only), `errorcode`, `cserrorcode` and
//! `errortext`, with the HTTP status equal to `errorcode`.
//!
//! Not done yet: async jobs, and the `cloud-stack-version` attribute of XML replies for
//! authenticated callers when `expose.cloudstack.version.api.xml.response` is on.

use stapelwolk_core::{ApiErrorCode, CsError};

use crate::dispatch::{Call, Registry, reply_to_json, reply_to_xml, select};
use crate::params::{EntityResolver, Params, ParseContext};
use crate::response::{WriteOptions, json_string, xml_escape};

/// The HTTP reply to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReply {
    /// HTTP status.
    pub status: u16,
    /// `Content-Type`.
    pub content_type: &'static str,
    /// The body.
    pub body: String,
}

/// The `Content-Type` of JSON replies.
pub const JSON: &str = "application/json; charset=UTF-8";
/// The `Content-Type` of XML replies.
pub const XML: &str = "text/xml";

/// What handling a request needs besides its parameters.
pub struct Server<'a> {
    /// The command handlers.
    pub registry: &'a Registry,
    /// For `UUID` parameters.
    pub resolver: &'a dyn EntityResolver,
    /// The server's offset from UTC.
    pub utc_offset_minutes: i32,
}

impl Server<'_> {
    /// Handles one request, given its parameters as sent (query string and form body).
    pub async fn handle(&self, pairs: &[(String, String)], call: &Call) -> HttpReply {
        // A repeated parameter: the last value counts, as in Java's parameter map.
        let value = |name: &str| pairs.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
        let json = value("response").is_some_and(|r| r.eq_ignore_ascii_case("json"));
        let error = |wrapper: &str, e: &CsError| error_reply(wrapper, e, json);

        let Some(command) = value("command") else {
            let e = CsError::new(ApiErrorCode::UnsupportedAction, "Invalid request, no command sent");
            return error("errorresponse", &e);
        };
        let Some(info) = select(command, call.caller) else {
            let e = CsError::new(
                ApiErrorCode::UnsupportedAction,
                format!("Unknown API command: {command}"),
            );
            return error("errorresponse", &e);
        };
        let wrapper = info.response_name();
        let params = match Params::unpack(
            pairs
                .iter()
                .filter(|(k, _)| !k.eq_ignore_ascii_case("command"))
                .cloned(),
        ) {
            Ok(p) => p,
            Err(e) => return error(&wrapper, &e),
        };
        let cx = ParseContext {
            command: info.name.to_lowercase(),
            caller: call.caller,
            resolver: self.resolver,
            utc_offset_minutes: self.utc_offset_minutes,
        };
        match self.registry.run(info, &params, &cx, call).await {
            Err(e) => error(&wrapper, &e),
            Ok(reply) => {
                let options = WriteOptions {
                    caller: call.caller,
                    log: false,
                    encode: false,
                    utc_offset_minutes: self.utc_offset_minutes,
                };
                if json {
                    HttpReply {
                        status: 200,
                        content_type: JSON,
                        body: reply_to_json(info, &reply, &options),
                    }
                } else {
                    HttpReply {
                        status: 200,
                        content_type: XML,
                        body: reply_to_xml(info, &reply, &options, None),
                    }
                }
            }
        }
    }
}

/// An error in CloudStack's envelope.
pub fn error_reply(wrapper: &str, e: &CsError, json: bool) -> HttpReply {
    let code = e.code.code();
    if json {
        let mut text = String::new();
        json_string(&mut text, &e.text);
        HttpReply {
            status: code,
            content_type: JSON,
            body: format!(
                r#"{{"{wrapper}":{{"uuidList":[],"errorcode":{code},"cserrorcode":{},"errortext":{text}}}}}"#,
                e.cs_code
            ),
        }
    } else {
        HttpReply {
            status: code,
            content_type: XML,
            body: format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><{wrapper}><errorcode>{code}</errorcode><cserrorcode>{}</cserrorcode><errortext>{}</errortext></{wrapper}>"#,
                e.cs_code,
                xml_escape(&e.text)
            ),
        }
    }
}
