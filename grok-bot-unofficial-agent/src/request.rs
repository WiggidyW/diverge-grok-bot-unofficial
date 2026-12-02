//! A request of the agent's: made of everyone, and so reaching whoever
//! the agent's `requests` grants reach.
//!
//! The agent asks for two things: for its Bot to be set up
//! ([`setup`](crate::setup)), and for an approval the vendor waits on
//! to be decided ([`approvals`](crate::approvals)). Each is one text,
//! and each says where to go, with a link to the tool's frontend. The
//! rules:
//!
//! 1. A request is one text block, markdown, to everyone.
//! 2. It stands until someone answers it, it is withdrawn, or it is
//!    over: the daemon would not take it, it reached nobody, or it was
//!    lost.
//! 3. The link to the tool's frontend ([`frontend`]) is Diverge's own
//!    link: the tool is the agent's dependency, whose scope is its
//!    template, named by the dependency template's id. It names no
//!    daemon: it is read against the daemon the request came from.

use diverge_sdk::daemon::endpoints::requests::create;
use diverge_sdk::daemon::link::{Link, Tab, Target};
use futures_util::StreamExt as _;
use serde_json::json;

use crate::register;
use crate::tool;

/// A request that stands: its answers, and what it is withdrawn by.
pub type Standing = (create::client::execute::ExecuteStream, diverge_sdk::daemon::client::Cancel);

/// How a standing request ended (rule 2).
pub enum Ended {
    /// Someone answered it.
    Answered,
    /// It stands no more, and nobody answered it.
    Over,
}

/// Rule 3: the link to the tool's frontend, as text. None before the
/// registration.
pub fn frontend() -> Option<String> {
    let template = register::tool()?.template.clone();
    Link::new(Target::DependencyTool { template, agent: None }, Tab::Frontend).map(|link| link.to_string())
}

/// Rule 1: the request, made. `None` where it could not be: the daemon
/// was not reached, or would not open it.
pub async fn ask(text: &str) -> Option<Standing> {
    let block = serde_json::from_value(json!({ "type": "text", "text": text })).ok()?;
    let request = create::client::request::Frame { request: vec![block], to: create::client::request::To::All, relay: None };
    let handle = tool::handle().await.ok()?;
    match create::client::execute::execute(&handle, &request).await {
        Ok(standing) => Some(standing),
        Err(error) => {
            eprintln!("a request could not be made: {error}");
            tool::forget().await;
            None
        }
    }
}

/// Rule 2: the request's end, waited for.
pub async fn heard(standing: &mut Standing) -> Ended {
    loop {
        match standing.0.next().await {
            Some(Ok(create::server::response::Frame::Created(_) | create::server::response::Frame::Delivered(_))) => {}
            Some(Ok(create::server::response::Frame::Responded(_))) => return Ended::Answered,
            _ => return Ended::Over,
        }
    }
}

/// Rule 2: the request, withdrawn.
pub async fn withdraw(standing: Standing) {
    let _ = standing.1.cancel().await;
}
