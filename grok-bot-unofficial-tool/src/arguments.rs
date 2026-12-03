//! What the tool takes as its arguments: which account it is, and
//! which agent image it serves.

use serde::{Deserialize, Serialize};

/// The arguments a Grok Bot tool is made with.
///
/// One tool is one Grok Bot account: the app signs in once, so each
/// account has a container of its own, and every agent made with the
/// same `account_name` shares it. Each agent template among them is
/// one Bot of the account, named by the template's `bot_name`: the
/// tool reads which from the daemon. A turn is taken from an agent of
/// the image `agent`
/// names, and from no other caller. Any other
/// member is refused, so a misspelled setting is never silently
/// ignored.
///
/// # How it runs
///
/// As a dependency tool of the `grok-bot-unofficial-agent` agent: a
/// lazy tool whose scope is `template`, so one container serves every
/// agent that declares it with the same account, and runs only while
/// something uses it: a run, a Bot at its MCP server, a person at its
/// frontend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arguments {
    /// A name for the Grok Bot account, chosen by whoever makes the
    /// agents: any text that is not empty. It is a label and not a
    /// credential, and nothing checks it against the vendor. It tells
    /// one account's tool from another's, and nothing else is done
    /// with it yet.
    #[schemars(length(min = 1))]
    pub account_name: String,
    /// The digest of the agent image the tool serves,
    /// `<algorithm>:<hex>`. The agent states its own when it declares
    /// the tool. A turn is taken only from an agent the daemon attests
    /// as made from the image of this digest.
    #[schemars(length(min = 1))]
    pub agent: String,
}
