// SPDX-License-Identifier: Apache-2.0

//! Commands: their metadata, typed handlers, and dispatch.
//!
//! Every command class in the API spec becomes a generated struct implementing
//! [`ApiCommand`], with its parameters as typed fields. Domain crates implement [`Handler`] for
//! the commands they own and register it in a [`Registry`]. Dispatch picks the command class
//! the way `ApiServer.getCmdClass` does, parses the parameters, and calls the handler.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

use stapelwolk_core::{ApiErrorCode, CsError};

use crate::generated::commands::COMMANDS;
use crate::params::{ParamSpec, Params, ParseContext};
use crate::response::{Response, RoleType, WriteOptions, to_json, to_xml};

/// `@APICommand(responseView)`: which class serves an API name that has several.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseView {
    /// For root admins.
    Full,
    /// For everyone else.
    Restricted,
}

/// A command class: its `@APICommand` annotation and its parameters.
#[derive(Debug)]
pub struct CommandInfo {
    /// The API name, such as `listZones`.
    pub name: &'static str,
    /// The Java class.
    pub class: &'static str,
    /// Runs as an async job.
    pub is_async: bool,
    /// Roles the annotation names; empty means it is left to the role rules.
    pub authorized: &'static [RoleType],
    /// Which callers this class serves when an API name has several.
    pub response_view: ResponseView,
    /// The response class.
    pub response_object: &'static str,
    /// The description, for `listApis`.
    pub description: &'static str,
    /// The release that added it.
    pub since: &'static str,
    /// All parameters, in the order Java processes them.
    pub params: &'static [ParamSpec],
    /// Parses the parameters into the command struct and drops it: the parameter errors a
    /// command reports even when no handler is registered, as Java parses before executing.
    pub check: fn(&Params, &ParseContext<'_>) -> Result<(), CsError>,
}

/// `CommandInfo::check` for command `C`.
pub fn check<C: ApiCommand>(params: &Params, cx: &ParseContext<'_>) -> Result<(), CsError> {
    C::parse(params, cx).map(drop)
}

/// `SpecificCmdValidationWorker`, which runs after the parameters are parsed: of the
/// `validateSpecificParameters` overrides only `BaseListCmd`'s checks anything, the
/// combination of `page` and `pagesize`. Only `BaseListCmd` declares those two parameters,
/// so having both identifies its subclasses. The checks look at the raw values: an empty
/// `page` counts as given, and an empty `pagesize` fails `Long.valueOf`.
fn validate_specific(info: &CommandInfo, params: &Params) -> Result<(), CsError> {
    const UNLIMITED: i64 = -1;
    let declares = |name| info.params.iter().any(|p| p.name == name);
    if !(declares("page") && declares("pagesize")) {
        return Ok(());
    }
    let page = params.get("page");
    let page_size = match params.get("pagesize") {
        Some(v) => {
            let text = v.text();
            Some(
                text.parse::<i64>()
                    .map_err(|_| CsError::param(format!("For input string: \"{text}\"")))?,
            )
        }
        None => None,
    };
    match (page, page_size) {
        (None, Some(size)) if size != UNLIMITED => Err(CsError::param(
            "\"page\" parameter is required when \"pagesize\" is specified",
        )),
        (Some(_), None) => Err(CsError::param(
            "\"pagesize\" parameter is required when \"page\" is specified",
        )),
        _ => Ok(()),
    }
}

impl CommandInfo {
    /// The response name, such as `listzonesresponse`.
    pub fn response_name(&self) -> String {
        format!("{}response", self.name.to_lowercase())
    }
}

/// A generated command struct.
pub trait ApiCommand: Sized + 'static {
    /// The command's metadata.
    fn info() -> &'static CommandInfo;
    /// Parses the parameters as `ParamProcessWorker` does.
    fn parse(params: &Params, cx: &ParseContext<'_>) -> Result<Self, CsError>;
}

/// Who is calling: CloudStack's `CallContext` as far as handlers need it.
#[derive(Debug, Clone, Copy)]
pub struct Call {
    /// The caller's role.
    pub caller: RoleType,
    /// The calling account's internal id, if known.
    pub account_id: Option<i64>,
    /// The calling account's domain, if known.
    pub domain_id: Option<i64>,
}

impl Call {
    /// A caller known only by role.
    pub fn role(caller: RoleType) -> Call {
        Call {
            caller,
            account_id: None,
            domain_id: None,
        }
    }

    /// CloudStack's system account (id 1, a root admin in ROOT), as which the integration
    /// API runs every request.
    pub fn system() -> Call {
        Call {
            caller: RoleType::Admin,
            account_id: Some(1),
            domain_id: Some(1),
        }
    }
}

/// What a handler returns.
pub enum Reply {
    /// One response object. `object_name` overrides the name taken from the response
    /// class, for classes whose name the command chooses.
    Object {
        /// The response.
        response: Box<dyn Response>,
        /// The name to wrap it in, if not the class's own.
        object_name: Option<String>,
    },
    /// A list response.
    List {
        /// The total number of items, which can exceed `items` when paging.
        count: Option<i64>,
        /// The items on this page.
        items: Vec<Box<dyn Response>>,
        /// The name to wrap each item in, if not the item class's own.
        object_name: Option<String>,
    },
}

/// Handles one command.
pub trait Handler<C: ApiCommand>: Send + Sync + 'static {
    /// Runs the command.
    fn handle(&self, call: Call, cmd: C) -> impl Future<Output = Result<Reply, CsError>> + Send;
}

/// A reply in the making.
pub type ReplyFuture = Pin<Box<dyn Future<Output = Result<Reply, CsError>> + Send>>;

/// Parses synchronously, then hands back the handler's future.
type Erased = Box<dyn Fn(&Params, &ParseContext<'_>, Call) -> Result<ReplyFuture, CsError> + Send + Sync>;

/// The handlers, by command class.
#[derive(Default)]
pub struct Registry {
    handlers: HashMap<&'static str, Erased>,
}

impl Registry {
    /// An empty registry: every command is "not implemented".
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `handler` for command class `C`.
    pub fn register<C: ApiCommand + Send, H: Handler<C>>(&mut self, handler: H) {
        let handler = Arc::new(handler);
        let f = move |params: &Params, cx: &ParseContext<'_>, call: Call| -> Result<ReplyFuture, CsError> {
            let cmd = C::parse(params, cx)?;
            validate_specific(C::info(), params)?;
            let handler = Arc::clone(&handler);
            Ok(Box::pin(async move { handler.handle(call, cmd).await }))
        };
        self.handlers.insert(C::info().class, Box::new(f));
    }

    /// Dispatches `command`: picks the class for the caller, parses, and runs the handler.
    pub async fn dispatch(
        &self,
        command: &str,
        params: &Params,
        cx: &ParseContext<'_>,
        call: &Call,
    ) -> Result<Reply, CsError> {
        let info = select(command, call.caller).ok_or_else(|| {
            CsError::new(
                ApiErrorCode::UnsupportedAction,
                format!("Unknown API command: {command}"),
            )
        })?;
        self.run(info, params, cx, call).await
    }

    /// Runs the command class `info`: its handler, or, without one, the parameter checks and
    /// then a "not implemented" error.
    pub async fn run(
        &self,
        info: &CommandInfo,
        params: &Params,
        cx: &ParseContext<'_>,
        call: &Call,
    ) -> Result<Reply, CsError> {
        let cx = cx.with_command(info.name.to_lowercase());
        match self.handlers.get(info.class) {
            Some(handler) => handler(params, &cx, *call)?.await,
            None => {
                (info.check)(params, &cx)?;
                validate_specific(info, params)?;
                Err(CsError::new(
                    ApiErrorCode::UnsupportedAction,
                    format!("API command {} is not implemented by Stapelwolk yet", info.name),
                ))
            }
        }
    }
}

impl<'a> ParseContext<'a> {
    fn with_command(&self, command: String) -> ParseContext<'a> {
        ParseContext {
            command,
            caller: self.caller,
            resolver: self.resolver,
            utc_offset_minutes: self.utc_offset_minutes,
        }
    }
}

/// All command classes, in spec order.
pub fn commands() -> &'static [CommandInfo] {
    &COMMANDS
}

/// The command class serving `name` for `caller`, as `ApiServer.getCmdClass` picks it: the
/// only class, or the `Full` one for root admins and the `Restricted` one for others.
pub fn select(name: &str, caller: RoleType) -> Option<&'static CommandInfo> {
    static BY_NAME: OnceLock<HashMap<&'static str, Vec<&'static CommandInfo>>> = OnceLock::new();
    let by_name = BY_NAME.get_or_init(|| {
        let mut m: HashMap<&'static str, Vec<&'static CommandInfo>> = HashMap::new();
        for c in COMMANDS.iter() {
            m.entry(c.name).or_default().push(c);
        }
        m
    });
    match by_name.get(name)?.as_slice() {
        [only] => Some(*only),
        several => {
            let view = if caller == RoleType::Admin {
                ResponseView::Full
            } else {
                ResponseView::Restricted
            };
            several.iter().copied().find(|c| c.response_view == view)
        }
    }
}

/// Response classes `ApiResponseSerializer` writes without an object name around them.
const UNWRAPPED: &[&str] = &[
    "org.apache.cloudstack.api.response.SuccessResponse",
    "org.apache.cloudstack.api.response.ExceptionResponse",
    "org.apache.cloudstack.api.response.AsyncJobResponse",
    "org.apache.cloudstack.api.response.CreateCmdResponse",
    "org.apache.cloudstack.api.response.AuthenticationCmdResponse",
];

/// A reply as `ApiResponseSerializer.toJSONSerializedString` writes it.
pub fn reply_to_json(info: &CommandInfo, reply: &Reply, options: &WriteOptions) -> String {
    let name = info.response_name();
    let mut out = format!("{{\"{name}\":");
    match reply {
        Reply::List {
            count,
            items,
            object_name,
        } => {
            let count = count.filter(|c| *c != 0);
            if let Some(c) = count {
                out.push_str(&format!("{{\"count\":{c}"));
            }
            match items.first() {
                Some(first) => {
                    // Java writes the items only with a non-zero count.
                    if count.is_some() {
                        let element = object_name
                            .clone()
                            .unwrap_or_else(|| object_name_of(first.as_ref(), &name));
                        let items: Vec<String> = items.iter().map(|i| to_json(i.as_ref(), options)).collect();
                        out.push_str(&format!(",\"{element}\":[{}]}}", items.join(",")));
                    } else {
                        // Without a count Java still appends the other items, giving text
                        // that is not valid JSON; kept as is for fidelity.
                        for item in &items[1..] {
                            out.push(',');
                            out.push_str(&to_json(item.as_ref(), options));
                        }
                        out.push_str("]}");
                    }
                }
                None => {
                    if count.is_none() {
                        out.push('{');
                    }
                    out.push('}');
                }
            }
        }
        Reply::Object { response, object_name } => {
            let json = to_json(response.as_ref(), options);
            if is_unwrapped(response.as_ref()) {
                out.push_str(&json);
            } else {
                let element = object_name
                    .clone()
                    .unwrap_or_else(|| object_name_of(response.as_ref(), &name));
                out.push_str(&format!("{{\"{element}\":{json}}}"));
            }
        }
    }
    out.push('}');
    out
}

/// A reply as `ApiResponseSerializer.toXMLSerializedString` writes it. `version` is the
/// `cloud-stack-version` attribute of the root element, which Java adds only when
/// `expose.cloudstack.version.api.xml.response` is on and the caller is not the system
/// account.
pub fn reply_to_xml(info: &CommandInfo, reply: &Reply, options: &WriteOptions, version: Option<&str>) -> String {
    let name = info.response_name();
    let mut out = format!(r#"<?xml version="1.0" encoding="UTF-8"?><{name}"#);
    if let Some(v) = version {
        out.push_str(&format!(r#" cloud-stack-version="{v}""#));
    }
    out.push('>');
    match reply {
        Reply::List {
            count,
            items,
            object_name,
        } => {
            if let Some(c) = count.filter(|c| *c != 0) {
                out.push_str(&format!("<count>{c}</count>"));
            }
            for item in items {
                let element = object_name
                    .clone()
                    .unwrap_or_else(|| object_name_of(item.as_ref(), &name));
                out.push_str(&to_xml(item.as_ref(), Some(&element), options));
            }
        }
        Reply::Object { response, object_name } => {
            let element = if is_unwrapped(response.as_ref()) {
                None
            } else {
                Some(
                    object_name
                        .clone()
                        .unwrap_or_else(|| object_name_of(response.as_ref(), &name)),
                )
            };
            out.push_str(&to_xml(response.as_ref(), element.as_deref(), options));
        }
    }
    out.push_str(&format!("</{name}>"));
    out
}

fn is_unwrapped(r: &dyn Response) -> bool {
    UNWRAPPED.contains(&r.java_class()) || r.java_ancestors().iter().any(|a| UNWRAPPED.contains(a))
}

/// The response class's object name: its only one, or the command's response name for
/// `<commandresponse>`. Several names mean the handler must choose; the first is used.
fn object_name_of(r: &dyn Response, response_name: &str) -> String {
    match r.object_names().first() {
        Some(&"<commandresponse>") => response_name.to_string(),
        Some(n) => (*n).to_string(),
        None => String::new(),
    }
}
