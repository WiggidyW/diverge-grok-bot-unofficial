//! What the tool takes as its arguments: which account it is, and
//! which agent image it serves.

use serde::{Deserialize, Serialize};

/// Which Grok Bot account the tool is for, and which agent image it
/// serves. A Grok Bot agent gives both: you do not write them.
//
// One tool is one Grok Bot account: the app signs in once, so each
// account has a container of its own, and every agent made with the
// same `account_name` shares it. Each agent template among them is
// one Bot of the account, named by the template's `bot_name`: the
// tool reads which from the civilization. A turn is taken from an agent of
// the image `agent` names, and from no other caller. Any other member
// is refused, so a misspelled setting is never silently ignored.
//
// It runs as the tool the `grok-bot-unofficial-agent` agent declares:
// a lazy tool whose scope is `template`, so one container serves every
// agent that has it with the same account, and runs only while
// something uses it: a run, a Bot at its MCP server, a person at its
// frontend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arguments {
    /// A name for the Grok Bot account, chosen by whoever makes the
    /// agents: any text that is not empty. It is a label and not a
    /// credential. It tells one account's tool from another's.
    #[schemars(length(min = 1))]
    pub account_name: String,
    /// The digest of the agent image the tool serves, as `sha256:…`.
    /// Only agents made from that image reach their Bots through this
    /// tool.
    #[schemars(length(min = 1))]
    pub agent: String,
}
