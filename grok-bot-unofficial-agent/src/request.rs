//! A request of the agent's: made of everyone, and so reaching whoever
//! the agent's `requests` grants reach.
//!
//! The agent asks for two things: for its Bot to be set up
//! ([`setup`](crate::setup)), and for an approval the vendor waits on
//! to be decided ([`approvals`](crate::approvals)). Each is one text,
//! and each says where to go, with a link to the tool's frontend. The
//! rules:
//!
//! 1. A request is one text block, markdown, to everyone. It takes no
//!    answer: what it asks for is done elsewhere, and that ends it.
//! 2. It stands until it is withdrawn, or it is over: the daemon would
//!    not take it, it reached nobody, or it was lost.
//! 3. The link to the tool's frontend ([`frontend`]) is Diverge's own
//!    link: the tool is nobody's in particular, its scope being its
//!    template, named by the tool template's id. It names no
//!    daemon: it is read against the daemon the request came from.

use diverge_sdk::daemon::endpoints::requests::create;
use diverge_sdk::daemon::link::{Link, Tab, Target};
use futures_util::StreamExt as _;
use serde_json::json;

use crate::register;
use crate::tool;

/// A request that stands: its answers, and what it is withdrawn by.
pub type Standing = (create::client::execute::ExecuteStream, diverge_sdk::daemon::client::Cancel);

/// Rule 3: the link to the tool's frontend, as text. None before the
/// registration.
pub fn frontend() -> Option<String> {
    let template = register::tool()?.template.clone();
    Link::new(Target::Tool { template, agent: None }, Tab::Frontend).map(|link| link.to_string())
}

/// Rule 1: the request, made. `None` where it could not be: the daemon
/// was not reached, or would not open it.
pub async fn ask(text: &str) -> Option<Standing> {
    let block = serde_json::from_value(json!({ "type": "text", "text": text })).ok()?;
    let request = create::client::request::Frame { request: vec![block], respondable: false, to: create::client::request::To::All, relay: None };
    let handle = tool::handle().await.ok()?;
    match create::client::execute::execute(&handle, &request).await {
        Ok(standing) => Some(standing),
        Err(_) => {
            tool::forget().await;
            None
        }
    }
}

/// Rule 2: the request's end, waited for: it stands no more.
pub async fn over(standing: &mut Standing) {
    while let Some(Ok(create::server::response::Frame::Created(_) | create::server::response::Frame::Delivered(_) | create::server::response::Frame::Responded(_))) = standing.0.next().await {}
}

/// Rule 2: the request, withdrawn.
pub async fn withdraw(standing: Standing) {
    let _ = standing.1.cancel().await;
}
