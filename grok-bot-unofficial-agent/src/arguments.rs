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
    /// Whom the agent may ask to set its Bot up: the grants it holds
    /// for that, each a [`Request`]. While its Bot has no webhook the
    /// agent makes a request of everyone, and it reaches whoever these
    /// grants reach, and nobody else. With none, nobody is asked, and
    /// the agent only waits for the Bot to be set up.
    pub requests: Vec<Request>,
    /// More tool containers the agent depends on, each a dependency
    /// tool template, exactly as the SDK's [`Template`] states one.
    /// The agent declares them beside its own tool, and the Bot is
    /// served their tools with the rest of the agent's. Absent is
    /// none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<Template>,
}

/// One grant to make a request: of the accounts, the agents, the
/// standalone tools or the dependency tools it reaches.
///
/// It is the daemon's own grant, held to the one action this agent
/// has a use for. On the wire it is what the daemon's is: an object of
/// one member, named for the kind, holding `actions` and `within`.
///
/// ```json
/// {"accounts": {"actions": ["request"], "within": "any"}}
/// {"agents": {"actions": ["request"], "within": {"any_tags": ["oncall"]}}}
/// ```
///
/// `within` is the daemon's reach for that kind, as it is: `"any"`,
/// the tags object, the kind's own list, and the kind's own words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Of accounts.
    Accounts(Over<Reach<accounts::Listed>>),
    /// Of agents.
    Agents(Over<agents::Within>),
    /// Of standalone tools.
    StandaloneTools(Over<standalone_tools::Within>),
    /// Of dependency tools.
    DependencyTools(Over<dependency_tools::Within>),
}

/// What a [`Request`] holds of its kind: the action, and how far it
/// reaches. Any other member is refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RequestOver{Within}")]
pub struct Over<Within> {
    /// The actions granted: `request`, and no other.
    #[schemars(length(min = 1))]
    pub actions: Vec<Action>,
    /// How far the grant reaches, as the daemon states a reach of
    /// this kind.
    pub within: Within,
}

/// The one action a [`Request`] grants. Snake case on the wire:
/// `"request"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Make a request of them.
    Request,
}

impl From<Request> for Grant {
    /// The daemon's grant a [`Request`] is: the same kind and reach,
    /// and its `request` action.
    fn from(request: Request) -> Grant {
        match request {
            Request::Accounts(over) => Grant::Accounts(accounts::Permission::Over { actions: over.actions.iter().map(|Action::Request| accounts::Over::Request).collect(), within: over.within }),
            Request::Agents(over) => Grant::Agents(agents::Permission::Over { actions: over.actions.iter().map(|Action::Request| agents::Over::Request).collect(), within: over.within }),
            Request::StandaloneTools(over) => {
                Grant::StandaloneTools(standalone_tools::Permission::Over { actions: over.actions.iter().map(|Action::Request| standalone_tools::Over::Request).collect(), within: over.within })
            }
            Request::DependencyTools(over) => {
                Grant::DependencyTools(dependency_tools::Permission::Over { actions: over.actions.iter().map(|Action::Request| dependency_tools::Over::Request).collect(), within: over.within })
            }
        }
    }
}
