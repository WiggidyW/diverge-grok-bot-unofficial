//! What the tool takes as its arguments: which account it is.

use serde::{Deserialize, Serialize};

// One tool is one Grok Bot account: the app signs in once, so each
// account has a container of its own, and every agent that names this
// tool shares it. Each agent template among them is one Bot of the
// account, whose name the agent says in each request. Any other member
// is refused, so a misspelled setting is never silently ignored.

/// Which Grok Bot account the tool is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(example = serde_json::json!({ "account_name": "my Grok Bot account" }))]
pub struct Arguments {
    /// A name you choose for the Grok Bot account: any text that is not
    /// empty. It is a label and not a credential. It tells one account's
    /// tool from another's.
    #[schemars(length(min = 1))]
    pub account_name: String,
}
