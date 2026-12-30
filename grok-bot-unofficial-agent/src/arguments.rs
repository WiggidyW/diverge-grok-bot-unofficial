//! What the agent takes as its arguments: its Bot's name, its tool, and
//! whom it may ask to set its Bot up.

use diverge_sdk::civilization::key::exact;
use diverge_sdk::shared::Identity;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

// The agent is a thin wrapper: Grok Bot is reached from a tool
// container of its own, the `grok-bot-unofficial-tool` image, which the
// agent is told of by its template's id. One tool is one Grok Bot
// account: every agent that names one shares its container.
//
// An agent template is one Bot, named by `bot_name`. Which Bot the
// agent's turns reach is that Bot's webhook, which the Bot sets
// itself, in the tool, once a person has given it the instruction
// the tool's frontend shows.

/// Which Grok Bot the agent is, the tool that reaches it, and whom the
/// agent may ask for help with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(example = example())]
pub struct Arguments {
    /// The Bot's name, exactly as the Grok Bot app shows it. One agent
    /// template is one Bot.
    #[schemars(length(min = 1))]
    pub bot_name: String,
    /// The `grok-bot-unofficial-tool` that reaches the Bot, by its tool
    /// template's id. List the same id in the agent template's `tools`.
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    pub grok_bot_tool: String,
    /// Whom the agent may ask to set its Bot up, and to allow what the
    /// vendor has stopped: the word `"all"`, or an object that says
    /// which accounts, which agents and which tools. Where it names
    /// nobody, nobody is asked.
    pub requests: Targets,
}

impl Arguments {
    /// Why these are not arguments the agent takes, where they are not.
    pub fn refused(&self) -> Option<String> {
        if self.bot_name.is_empty() {
            return Some("`bot_name` is required, and is not empty".to_string());
        }
        let id = &self.grok_bot_tool;
        let written = id.len() == 64 && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        (!written).then(|| format!("`grok_bot_tool` is a tool template's id, 64 lowercase hexadecimal characters, and {id:?} is not"))
    }
}

/// Everyone, or those an object names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged, expecting = "`requests` is `\"all\"`, or an object of all three of `accounts`, `agents` and `tools`, each of them `\"all\"` or an object of two lists, either of which may be empty: `accounts` has `identities`, each `{\"issuer\":…,\"subject\":…}`, and `tags`; `agents` has `instances`, each `{\"template\":…,\"index\":…}`, and `tags`; `tools` has `instances`, each `{\"template\":…}` with an `owner`, `{\"template\":…,\"index\":…}`, where the tool is one agent's own, and `tags`. An agent is never given by name")]
pub enum Targets {
    /// Every account, agent and tool.
    All(All),
    /// Those of each kind that its member names.
    Only(Only),
}

/// The word `"all"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum All {
    /// Every one there is.
    All,
}

/// Some accounts, agents and tools. Every member is required.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Only {
    /// The accounts: people, and programs that act as one.
    pub accounts: Kind<Accounts>,
    /// The agents.
    pub agents: Kind<Agents>,
    /// The tools.
    pub tools: Kind<Tools>,
}

/// All of a kind, or some of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
#[schemars(rename = "AllOr{T}")]
pub enum Kind<T> {
    /// Every one of the kind.
    All(All),
    /// Those either list names.
    Some(T),
}

/// Some accounts. Both lists are required, and may be empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Accounts {
    /// These accounts.
    pub identities: Vec<Identity>,
    /// The accounts that carry any one of these tags.
    pub tags: Vec<String>,
}

/// Some agents. Both lists are required, and may be empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Agents {
    /// These agents.
    pub instances: Vec<exact::Agent>,
    /// The agents that carry any one of these tags.
    pub tags: Vec<String>,
}

/// Some tools. Both lists are required, and may be empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tools {
    /// These tools.
    pub instances: Vec<Tool>,
    /// The tools that carry any one of these tags.
    pub tags: Vec<String>,
}

/// One tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    /// Its tool template, by id.
    pub template: String,
    /// The agent whose own it is. Absent for a shared tool, which is no
    /// one agent's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<exact::Agent>,
}

/// A template's arguments, as an example of them: every account, and no
/// agent or tool.
fn example() -> Value {
    json!({
        "bot_name": "Scout",
        "grok_bot_tool": "0".repeat(64),
        "requests": { "accounts": "all", "agents": { "instances": [], "tags": [] }, "tools": { "instances": [], "tags": [] } }
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The example, with one member another value.
    pub fn with(member: &str, value: Value) -> Value {
        let mut arguments = example();
        arguments[member] = value;
        arguments
    }

    #[test]
    fn the_arguments_are_read() {
        let arguments: Arguments = serde_json::from_value(example()).expect("the example is arguments");
        assert_eq!(arguments.refused(), None);
        assert_eq!(serde_json::to_value(&arguments).expect("JSON"), example());
        assert!(serde_json::from_value::<Arguments>(with("requests", json!("all"))).is_ok());
    }

    #[test]
    fn what_is_not_an_argument_is_refused() {
        // The members the agent took before, and none it takes left out.
        for wrong in [with("account_name", json!("mine")), with("provider", json!({ "issuer": "i", "subject": "s" })), json!({ "bot_name": "Scout" })] {
            assert!(serde_json::from_value::<Arguments>(wrong).is_err());
        }
        for requests in [json!([{ "accounts": "any" }]), json!("any"), json!({ "accounts": "all" }), json!({ "accounts": "all", "agents": { "instances": [{ "name": "helper" }], "tags": [] }, "tools": "all" })] {
            let error = serde_json::from_value::<Arguments>(with("requests", requests)).expect_err("refused").to_string();
            assert!(error.contains("never given by name"), "{error}");
        }
        for (member, value) in [("bot_name", json!("")), ("grok_bot_tool", json!("")), ("grok_bot_tool", json!("A".repeat(64))), ("grok_bot_tool", json!("sha256:12"))] {
            let arguments: Arguments = serde_json::from_value(with(member, value)).expect("of the right shape");
            assert!(arguments.refused().expect("refused").contains(member));
        }
    }
}
