// SPDX-License-Identifier: Apache-2.0

//! The `/client/api` HTTP edge: command dispatch from the API spec, parameter parsing,
//! signature and session authentication, role checks, and JSON/XML responses shaped exactly
//! like CloudStack's.

pub mod dispatch;
pub mod handlers;
pub mod params;
pub mod request;
pub mod response;
pub mod views;

/// Types generated from `spec/api` at build time (see `build.rs`).
pub mod generated {
    /// One struct per response class.
    #[allow(missing_docs, clippy::all, clippy::pedantic)]
    pub mod responses {
        include!(concat!(env!("OUT_DIR"), "/responses.rs"));
    }

    /// One struct per command class, and `COMMANDS`, the metadata of all of them.
    #[allow(missing_docs, clippy::all, clippy::pedantic)]
    pub mod commands {
        include!(concat!(env!("OUT_DIR"), "/commands.rs"));
    }
}

/// Response format, selected by the `response` parameter. CloudStack defaults to XML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResponseFormat {
    /// `response=xml` or no `response` parameter.
    #[default]
    Xml,
    /// `response=json`
    Json,
}

/// The name of the object that wraps a command's response, such as `listzonesresponse`.
pub fn response_wrapper(command: &str) -> String {
    format!("{}response", command.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapper_name() {
        assert_eq!(response_wrapper("listZones"), "listzonesresponse");
    }
}
