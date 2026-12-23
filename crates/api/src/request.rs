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
//! Not done yet: XML for successful replies (answered with a 530 saying so), async jobs.

use stapelwolk_core::{ApiErrorCode, CsError};

use crate::dispatch::{Call, Registry, reply_to_json, select};
use crate::params::{EntityResolver, Params, ParseContext};
use crate::response::{WriteOptions, json_string};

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
    pub fn handle(&self, pairs: &[(String, String)], call: &Call) -> HttpReply {
        let value = |name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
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
        match self.registry.run(info, &params, &cx, call) {
            Err(e) => error(&wrapper, &e),
            Ok(reply) if json => {
                let options = WriteOptions {
                    caller: call.caller,
                    log: false,
                    encode: false,
                    utc_offset_minutes: self.utc_offset_minutes,
                };
                HttpReply {
                    status: 200,
                    content_type: JSON,
                    body: reply_to_json(info, &reply, &options),
                }
            }
            Ok(_) => error(
                &wrapper,
                &CsError::internal("XML responses are not implemented by Stapelwolk yet"),
            ),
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

/// Text content as `ApiResponseSerializer.escapeSpecialXmlChars` writes it.
fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}
