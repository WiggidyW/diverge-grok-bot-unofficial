//! What the agent takes as its arguments: the account it is for, its
//! Bot's name, where its tool is exposed, and whom it may ask to set
//! its Bot up.

use diverge_sdk::shared::Identity;
use diverge_sdk::shared::containers::dependencies::Template;
use diverge_sdk::shared::permission::{Grant, Reach, accounts, agents, dependency_tools, standalone_tools};
use serde::{Deserialize, Serialize};

/// The arguments a Grok Bot agent is made with.
///
/// The agent is a thin wrapper: Grok Bot is reached from a tool
/// container of its own, the `grok-bot-unofficial-tool` image, which
/// the agent declares as its one dependency. Which image that is, the
/// agent's own image states: a release of the agent is for one release
/// of the tool, by its digest. The agent must be told which account it
/// is for. One tool is one Grok Bot account: every agent of one image
/// made with the same `account_name` shares one container, and agents
/// of another account have another. Every member but `dependencies`
/// is required, and any other member is refused, so a misspelled
/// setting is never silently ignored.
///
/// An agent template is one Bot, named by `bot_name`. Which Bot the
/// agent's turns reach is that Bot's webhook, which the Bot sets
/// itself, in the tool, once a person has given it the instruction
/// the tool's frontend shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(example = example())]
pub struct Arguments {
    /// A name for the Grok Bot account the agent's Bot belongs to,
    /// chosen by whoever makes the agents: any text that is not empty.
    /// It is a label and not a credential. Agents with the same
    /// account share one tool; a different account is a different
    /// tool.
    #[schemars(length(min = 1))]
    pub account_name: String,
    /// The name of the agent's Bot, as the Grok Bot app shows it: any
    /// text that is not empty. One name is one agent template's: a
    /// second template that names a Bot another has is refused by the
    /// tool. The tool reads it from the template, the Bot gives it
    /// with every tool it calls, and the agent sends it with every
    /// turn. Nothing checks it against the vendor.
    #[schemars(length(min = 1))]
    pub bot_name: String,
    /// The provider the tool's API is exposed on, at a public URL: its
    /// identity, as the daemon knows it. It must be connected and
    /// offer `expose`, or the agent is not registered. The last part
    /// of the URL is the daemon's to derive. Agents that name another
    /// provider have another tool.
    pub provider: Identity,
    /// Whom the agent may ask to set its Bot up, and to allow what the
    /// vendor has stopped: a list, each an object of one member, named
    /// for a kind, whose value is how far into the kind the agent
    /// reaches, as `{"accounts": "any"}`. While its Bot has no webhook
    /// the agent makes a request, and it reaches whoever these reach,
    /// and nobody else. With none, nobody is asked, and the agent only
    /// waits for the Bot to be set up.
    pub requests: Vec<Request>,
    /// More tool containers the agent depends on, each a dependency
    /// tool template, exactly as the SDK's [`Template`] states one.
    /// The agent declares them beside its own tool, and the Bot is
    /// served their tools with the rest of the agent's. Absent is
    /// none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<Template>,
}

/// Some of what a daemon has that the agent may make a request of: an
/// object of one member, named for the kind, whose value is how far
/// into the kind the agent reaches, as the daemon states a reach of
/// that kind.
///
/// ```json
/// {"accounts": "any"}
/// {"agents": {"any_tags": ["oncall"]}}
/// ```
///
/// It is the daemon's own grant to make a request, with the one action
/// this agent has a use for left unsaid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Accounts, which are people at their viewers: `"any"`, a list as
    /// `{"identities": [{"issuer": "…", "subject": "…"}]}`, or tags.
    Accounts(Reach<accounts::Listed>),
    /// Agents: `"any"`, a list as `{"agents": [{"template": "…",
    /// "index": 0}]}`, or tags.
    Agents(agents::Within),
    /// Standalone tools: `"any"`, a list as `{"tools": [{"template":
    /// "…", "index": 0}]}`, or tags.
    StandaloneTools(standalone_tools::Within),
    /// Dependency tools: `"any"`, a list as `{"tools": [{"template":
    /// "…", "owner": "template"}]}`, or tags.
    DependencyTools(dependency_tools::Within),
}

impl From<Request> for Grant {
    /// The daemon's grant a [`Request`] is: `request`, over that kind,
    /// that far.
    fn from(request: Request) -> Grant {
        match request {
            Request::Accounts(within) => Grant::Accounts(accounts::Permission::Over { actions: vec![accounts::Over::Request], within }),
            Request::Agents(within) => Grant::Agents(agents::Permission::Over { actions: vec![agents::Over::Request], within }),
            Request::StandaloneTools(within) => Grant::StandaloneTools(standalone_tools::Permission::Over { actions: vec![standalone_tools::Over::Request], within }),
            Request::DependencyTools(within) => Grant::DependencyTools(dependency_tools::Permission::Over { actions: vec![dependency_tools::Over::Request], within }),
        }
    }
}

/// A template's arguments, as an example of them.
fn example() -> serde_json::Value {
    serde_json::json!({
        "account_name": "my Grok Bot account",
        "bot_name": "Scout",
        "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
        "requests": [{ "accounts": "any" }]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_a_kind_and_how_far_it_reaches() {
        // The example the schema gives is arguments.
        let arguments: Arguments = serde_json::from_value(example()).expect("the example is arguments");
        assert_eq!(serde_json::to_value(schemars::schema_for!(Arguments)).expect("JSON")["examples"], serde_json::json!([example()]));
        // Each request is the daemon's grant to make one, over that kind, that far.
        let requests: Vec<Request> = serde_json::from_value(serde_json::json!([{ "accounts": "any" }, { "agents": { "any_tags": ["oncall"] } }, { "standalone_tools": "any" }, { "dependency_tools": "attached" }])).expect("requests");
        let grants: Vec<Grant> = requests.into_iter().map(Grant::from).collect();
        assert_eq!(
            serde_json::to_value(&grants).expect("JSON"),
            serde_json::json!([
                { "accounts": { "actions": ["request"], "within": "any" } },
                { "agents": { "actions": ["request"], "within": { "any_tags": ["oncall"] } } },
                { "standalone_tools": { "actions": ["request"], "within": "any" } },
                { "dependency_tools": { "actions": ["request"], "within": "attached" } }
            ])
        );
        assert_eq!(arguments.requests, vec![Request::Accounts(Reach::Any)]);
        // The old form, with its `actions`, is refused, and so is a kind that is none of the four.
        assert!(serde_json::from_value::<Request>(serde_json::json!({ "accounts": { "actions": ["request"], "within": "any" } })).is_err());
        assert!(serde_json::from_value::<Request>(serde_json::json!({ "roles": "any" })).is_err());
    }
}
