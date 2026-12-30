//! A request of the agent's, for help from whoever its `requests`
//! argument names.
//!
//! The agent asks for two things: for its Bot to be set up
//! ([`setup`](crate::setup)), and for an approval the vendor waits on
//! to be decided ([`approvals`](crate::approvals)). Each is one text,
//! and each says where to go, with a link to the tool's frontend. The
//! rules:
//!
//! 1. A request is one text block, markdown, to those the argument
//!    names and nobody else ([`everyone`]). Where it names nobody, no
//!    request is made. It takes no answer: what it asks for is done
//!    elsewhere, and that ends it.
//! 2. A tag stays a tag, which the civilization reads for as long as the
//!    request stands. A whole kind, where another kind is not whole, is
//!    everyone of it at the time, listed first: a request cannot say one
//!    whole kind.
//! 3. A request, or a list, the authorizer refuses is refused for good
//!    ([`Unasked::Refused`]). Any other failure is for now.
//! 4. It stands until it is withdrawn, or it is over: the civilization
//!    let it go, or it was lost.
//! 5. The link to the tool's frontend ([`frontend`]) is Diverge's own
//!    link: the tool is nobody's in particular, its scope being its
//!    template, named by the tool template's id. It names no
//!    civilization: it is read against the civilization the request came from.

use diverge_sdk::civilization::endpoints::requests::create;
use diverge_sdk::civilization::endpoints::requests::create::client::request::{Only, To};
use diverge_sdk::civilization::endpoints::{accounts, agents, tools};
use diverge_sdk::civilization::key;
use diverge_sdk::civilization::key::exact;
use diverge_sdk::civilization::link::{Link, Tab, Target};
use diverge_sdk::civilization::reference;
use futures_util::StreamExt as _;
use rmcp::model::ContentBlock;

use crate::arguments::{Accounts, Agents, Kind, Targets, Tools};
use crate::register;
use crate::tool;

/// A request that stands: its answers, and what it is withdrawn by.
pub type Standing = (create::client::execute::ExecuteStream, diverge_sdk::civilization::client::Cancel);

/// Why a request does not stand.
#[derive(Debug, Clone, PartialEq)]
pub enum Unasked {
    /// Rule 1: the argument names nobody.
    Nobody,
    /// Rule 3: the authorizer refused it, and what it said. Made again,
    /// it would be refused again.
    Refused(String),
    /// Rule 3: it failed, and made again it may not.
    Failed(String),
}

/// Rule 3: that the agent may not do `what`, with what its authorizer
/// said of it, if anything.
fn unauthorized(what: &str, message: Option<String>) -> Unasked {
    let message = message.map(|message| format!(": {message}")).unwrap_or_default();
    Unasked::Refused(format!("the agent is not authorized to {what}{message}"))
}

/// Rule 5: the link to the tool's frontend, as text. None before the
/// registration.
pub fn frontend() -> Option<String> {
    let template = register::tool()?.template;
    Link::new(Target::Tool { template, agent: None }, Tab::Frontend).map(|link| link.to_string())
}

/// Rule 2: every one of a kind, as the civilization lists it now, each
/// read by `$read`.
macro_rules! listed {
    ($kind:ident, $what:literal, $read:expr $(, $member:ident: $value:expr)?) => {{
        let doing = concat!("list the ", $what, " it may ask for help");
        let request = $kind::list::client::request::Frame {
            justification: Some(format!(concat!("To find every one of the ", $what, " this agent may ask for help with the Grok Bot `{}`."), register::bot_name().unwrap_or_default())),
            relay: None,
            filter: Default::default(),
            count: None,
            $($member: $value,)?
        };
        let handle = tool::handle().await.map_err(Unasked::Failed)?;
        let (mut stream, _cancel) = match $kind::list::client::execute::execute(&handle, &request).await {
            Ok(opened) => opened,
            Err(error) => {
                tool::forget().await;
                return Err(Unasked::Failed(error.to_string()));
            }
        };
        let mut items = Vec::new();
        loop {
            use $kind::list::server::response::Frame;
            match stream.next().await {
                Some(Ok(Frame::Added(item))) => items.push($read(item)),
                Some(Ok(Frame::Listed)) => break,
                Some(Ok(Frame::Changed(_) | Frame::Removed(_))) => {}
                Some(Ok(Frame::Unauthorized)) => return Err(unauthorized(doing, None)),
                Some(Ok(Frame::UnauthorizedWithMessage(message))) => return Err(unauthorized(doing, Some(message))),
                Some(Ok(Frame::UnauthorizedWithError(error) | Frame::Error(error))) => return Err(Unasked::Failed(error.0.to_string())),
                Some(Err(error)) => return Err(Unasked::Failed(error.to_string())),
                None => return Err(Unasked::Failed("the list ended before it was whole".to_string())),
            }
        }
        items
    }};
}

/// An agent, as a request names it.
fn agent(agent: exact::Agent) -> reference::Agent {
    reference::Agent::TemplateIndex { template: agent.template, index: agent.index }
}

/// A tool, as a request names it: `owner`, the agent whose own it is.
fn owned(template: String, owner: Option<exact::Agent>) -> reference::Tool {
    reference::Tool { template, owner: owner.map_or(reference::Owner::Template, |owner| reference::Owner::Agent(agent(owner))) }
}

/// Rules 1 and 2: whom `targets` are, now.
async fn everyone(targets: &Targets) -> Result<To, Unasked> {
    let kinds = match targets {
        Targets::All(_) => return Ok(To::All),
        Targets::Only(kinds) if matches!((&kinds.accounts, &kinds.agents, &kinds.tools), (Kind::All(_), Kind::All(_), Kind::All(_))) => return Ok(To::All),
        Targets::Only(kinds) => kinds.clone(),
    };
    let mut only = Only::default();
    match kinds.accounts {
        Kind::All(_) => only.accounts = listed!(accounts, "accounts", |account: accounts::list::server::response::Account| account.identity),
        Kind::Some(Accounts { identities, tags }) => (only.accounts, only.account_tags) = (identities, tags),
    }
    match kinds.agents {
        Kind::All(_) => only.agents = listed!(agents, "agents", |listed: agents::list::server::response::Agent| reference::Agent::TemplateIndex { template: listed.template, index: listed.index }),
        Kind::Some(Agents { instances, tags }) => (only.agents, only.agent_tags) = (instances.into_iter().map(agent).collect(), tags),
    }
    match kinds.tools {
        Kind::All(_) => {
            let read = |tool: tools::list::server::response::Listed| {
                let owner = match tool.owner {
                    key::Owner::Agent(owner) => Some(owner.into()),
                    key::Owner::Template => None,
                };
                owned(tool.id, owner)
            };
            only.tools = listed!(tools, "tools", read, arguments: false);
        }
        Kind::Some(Tools { instances, tags }) => (only.tools, only.tool_tags) = (instances.into_iter().map(|tool| owned(tool.template, tool.owner)).collect(), tags),
    }
    if only == Only::default() { Err(Unasked::Nobody) } else { Ok(To::Only(only)) }
}

/// Rules 1 to 3: the request, made, for the reason `justification`
/// gives.
pub async fn ask(text: &str, justification: String) -> Result<Standing, Unasked> {
    const DOING: &str = "make a request for help with its Grok Bot";
    let to = everyone(register::requests().ok_or(Unasked::Nobody)?).await?;
    let request = create::client::request::Frame { justification: Some(justification), request: vec![ContentBlock::text(text)], respondable: false, to, relay: None };
    let handle = tool::handle().await.map_err(Unasked::Failed)?;
    let mut standing = match create::client::execute::execute(&handle, &request).await {
        Ok(standing) => standing,
        Err(error) => {
            tool::forget().await;
            return Err(Unasked::Failed(error.to_string()));
        }
    };
    use create::server::response::Frame;
    match standing.0.next().await {
        Some(Ok(Frame::Created(_))) => Ok(standing),
        Some(Ok(Frame::Unauthorized)) => Err(unauthorized(DOING, None)),
        Some(Ok(Frame::UnauthorizedWithMessage(message))) => Err(unauthorized(DOING, Some(message))),
        Some(Ok(other)) => Err(Unasked::Failed(serde_json::to_string(&other).unwrap_or_default())),
        Some(Err(error)) => Err(Unasked::Failed(error.to_string())),
        None => Err(Unasked::Failed("the civilization ended the request before it was made".to_string())),
    }
}

/// Rule 4: the request's end, waited for: it stands no more.
pub async fn over(standing: &mut Standing) {
    while let Some(Ok(create::server::response::Frame::Created(_) | create::server::response::Frame::Responded(_))) = standing.0.next().await {}
}

/// Rule 4: the request, withdrawn.
pub async fn withdraw(standing: Standing) {
    let _ = standing.1.cancel().await;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(targets: serde_json::Value) -> Targets {
        serde_json::from_value(targets).expect("targets")
    }

    #[tokio::test]
    async fn a_request_is_of_those_named_and_of_nobody_else() {
        assert_eq!(everyone(&read(json!("all"))).await, Ok(To::All));
        assert_eq!(everyone(&read(json!({ "accounts": "all", "agents": "all", "tools": "all" }))).await, Ok(To::All));
        let none = json!({ "instances": [], "tags": [] });
        assert_eq!(everyone(&read(json!({ "accounts": { "identities": [], "tags": [] }, "agents": none, "tools": none }))).await, Err(Unasked::Nobody));
        let To::Only(only) = everyone(&read(json!({
            "accounts": { "identities": [{ "issuer": "i", "subject": "s" }], "tags": ["oncall"] },
            "agents": { "instances": [{ "template": "9f2c", "index": 2 }], "tags": ["helpers"] },
            "tools": { "instances": [{ "template": "66cc" }, { "template": "77aa", "owner": { "template": "9f2c", "index": 2 } }], "tags": ["desk"] },
        })))
        .await
        .expect("somebody") else {
            panic!("not everyone")
        };
        let owner = reference::Agent::TemplateIndex { template: "9f2c".to_string(), index: 2 };
        assert_eq!((only.accounts.len(), only.account_tags, only.agent_tags, only.tool_tags), (1, vec!["oncall".to_string()], vec!["helpers".to_string()], vec!["desk".to_string()]));
        assert_eq!(only.agents, [owner.clone()]);
        assert_eq!(only.tools, [reference::Tool { template: "66cc".to_string(), owner: reference::Owner::Template }, reference::Tool { template: "77aa".to_string(), owner: reference::Owner::Agent(owner) }]);
    }

    #[test]
    fn a_refusal_says_what_the_authorizer_said() {
        assert_eq!(unauthorized("ask", Some("not today".to_string())), Unasked::Refused("the agent is not authorized to ask: not today".to_string()));
        assert_eq!(unauthorized("ask", None), Unasked::Refused("the agent is not authorized to ask".to_string()));
    }
}
