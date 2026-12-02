//! What the agent takes as its arguments: its tool's image, the
//! account it is for, and its Bot's name.

use diverge_sdk::shared::Identity;
use diverge_sdk::shared::containers::request::Image;
use serde::{Deserialize, Serialize};

/// The arguments a Grok Bot agent is made with.
///
/// The agent is a thin wrapper: Grok Bot is reached from a tool
/// container of its own, the `grok-bot-unofficial-tool` image, which
/// the agent declares as its one dependency. The agent must be told
/// which image that is and which account it is for. One tool is one
/// Grok Bot account: every agent made with the same `tool` and
/// `account_name` shares one container, and agents of another account have
/// another. Every member is required, and any other member is refused,
/// so a misspelled setting is never silently ignored.
///
/// An agent template is one Bot, named by `bot_name`. Which Bot the
/// agent's turns reach is that Bot's webhook, which the Bot sets
/// itself, in the tool, once a person has given it the instruction
/// the tool's frontend shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arguments {
    /// The `grok-bot-unofficial-tool` image the agent's tool is made
    /// from: its digest, and the references under which its bytes may
    /// be fetched. For testing; a released agent image will name it
    /// itself.
    pub tool: Image,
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
}
