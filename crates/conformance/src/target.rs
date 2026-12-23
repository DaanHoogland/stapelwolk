// SPDX-License-Identifier: Apache-2.0

//! Targets: what the scenarios run against.

use std::future::Future;

use cloudstack_rs::{Client, Params};

use crate::scenario::Step;

/// A raw reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// HTTP status.
    pub status: u16,
    /// `Content-Type`, if sent.
    pub content_type: Option<String>,
    /// The body as text.
    pub body: String,
}

/// Something that answers API calls.
pub trait Target {
    /// A short description for reports: URL and version.
    fn describe(&self) -> String;
    /// Makes one call and returns the reply as sent.
    fn call(&self, step: &Step) -> impl Future<Output = Result<Reply, String>>;
}

/// A server reached over HTTP through cloudstack-rs's raw calls.
pub struct Remote {
    client: Client,
    url: String,
}

impl Remote {
    /// A client for `url`. With `keys`, requests are signed; without, they are sent
    /// unauthenticated, for CloudStack's integration API (`integration.api.port`).
    pub fn new(url: &str, keys: Option<(String, String)>) -> Result<Remote, String> {
        let builder = Client::builder(url).discovery(cloudstack_rs::Discovery::Disabled);
        let builder = match keys {
            Some((key, secret)) => builder.api_key(key, secret),
            None => builder.unauthenticated(),
        };
        let client = builder.build().map_err(|e| e.to_string())?;
        Ok(Remote {
            client,
            url: url.to_string(),
        })
    }
}

impl Target for Remote {
    fn describe(&self) -> String {
        self.url.clone()
    }

    async fn call(&self, step: &Step) -> Result<Reply, String> {
        let mut params = Params::new();
        for (k, v) in &step.params {
            params.set(k.clone(), v.clone());
        }
        let raw = self
            .client
            .raw(&step.command, params, step.format.client())
            .await
            .map_err(|e| e.to_string())?;
        Ok(Reply {
            status: raw.status,
            content_type: raw.content_type().map(String::from),
            body: raw.text().into_owned(),
        })
    }
}
