//! The items of a run's stream: what the tool saw of a Bot, in Grok
//! Bot's own terms.
//!
//! A run answers with server-sent events, and each event's data is one
//! [`Item`], as JSON: an object with a `type` and the members that type
//! has. Nothing is merged or summarised to fit another format: what
//! reads the stream converts it. The rules:
//!
//! 1. Every item carries `at`: when the tool learned of it, in
//!    milliseconds since the epoch, by the container's own clock.
//! 2. A member the vendor did not give is absent, not null.
//! 3. No item carries a Bot's key, a webhook's key or the app's
//!    sign-in. A command an approval quotes has any bearer token in it
//!    blanked ([`blanked`]).

use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;

/// One thing seen of a Bot.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Item {
    /// The webhook accepted one of the run's messages.
    Posted {
        at: u64,
        /// The message's key, as the agent sent it.
        key: String,
        /// The message's text, as it was posted.
        text: String,
        /// The id the webhook answered with: the vendor's run of the
        /// routine, which every message of one post shares.
        #[serde(skip_serializing_if = "Option::is_none")]
        worker: Option<String>,
    },
    /// The Bot wrote a text message.
    Message {
        at: u64,
        /// The vendor's id of the entry, such as `t1s3`.
        id: String,
        /// The vendor's id of the turn it was written in.
        #[serde(skip_serializing_if = "Option::is_none")]
        request: Option<String>,
        text: String,
        /// When the vendor says it was written, in milliseconds.
        #[serde(skip_serializing_if = "Option::is_none")]
        written_at: Option<u64>,
    },
    /// What the Bot's chat is doing changed.
    Activity {
        at: u64,
        /// `thinking`, `tool`, or whatever else the vendor names.
        kind: String,
        /// The tool, where the activity is one.
        #[serde(skip_serializing_if = "Option::is_none")]
        tool: Option<String>,
        /// The short line the app shows, such as "is running the shell
        /// script".
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// The vendor asks the person to allow something.
    Approval {
        at: u64,
        /// The vendor's id of the request.
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        surface: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        caution: Option<String>,
        /// `pending` when first seen.
        #[serde(skip_serializing_if = "Option::is_none")]
        status: Option<String>,
        /// What would run, with any bearer token blanked (rule 3).
        #[serde(skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
    /// A person typed to the Bot in the app.
    Typed {
        at: u64,
        id: String,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        written_at: Option<u64>,
    },
    /// The vendor recorded an event in the chat, given whole.
    Event { at: u64, event: Value },
    /// Any other kind of chat entry, given whole.
    Other {
        at: u64,
        /// The vendor's kind.
        kind: String,
        entry: Value,
    },
    /// A call reached the Bot's MCP server.
    ToolCall {
        at: u64,
        /// An id the tool makes, which the call's result carries too.
        call: String,
        name: String,
        /// The tool's own arguments, unwrapped.
        arguments: Value,
    },
    /// That call's result went back to the Bot.
    ToolResult {
        at: u64,
        call: String,
        is_error: bool,
        /// The result's content, as the agent's tool returned it.
        content: Value,
        /// The result's structured content, where it has any.
        #[serde(skip_serializing_if = "Option::is_none")]
        structured_content: Option<Value>,
    },
    /// A call was refused before it reached the agent.
    ToolRefused {
        at: u64,
        /// An id the tool makes, as a call that is let through has.
        call: String,
        name: String,
        /// What the Bot gave, wrapped as it gave it.
        arguments: Value,
        why: String,
    },
    /// The Bot asked to read one of the agent's resources.
    ResourceRead {
        at: u64,
        /// An id the tool makes, which the read's result carries too.
        read: String,
        uri: String,
    },
    /// That read's answer went back to the Bot.
    ResourceResult {
        at: u64,
        read: String,
        is_error: bool,
        /// The resource's contents, as the agent returned them.
        contents: Value,
    },
    /// Something went wrong while the run was streaming: sent once,
    /// until it is right again.
    Error { at: u64, kind: String, message: String },
    /// The Bot has been idle for the run's `timeout`: sent once, until
    /// the next item.
    Idle { at: u64 },
}

/// Rule 1: now, in milliseconds since the epoch.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_millis() as u64).unwrap_or(0)
}

/// Rule 3: `text` with what follows each `Bearer ` blanked, up to the
/// next quote or space.
pub fn blanked(text: &str) -> String {
    const MARK: &str = "bearer ";
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(found) = lower[at..].find(MARK) {
        let token = at + found + MARK.len();
        out.push_str(&text[at..token]);
        let end = text[token..].find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '\\')).map_or(text.len(), |end| token + end);
        if end > token {
            out.push_str("[blanked]");
        }
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_tagged_by_its_type_and_leaves_out_what_is_absent() {
        let item = Item::Message { at: 5, id: "t1s3".to_string(), request: None, text: "hi".to_string(), written_at: Some(4) };
        assert_eq!(serde_json::to_value(&item).unwrap(), serde_json::json!({ "type": "message", "at": 5, "id": "t1s3", "text": "hi", "written_at": 4 }));
        let item = Item::ToolRefused { at: 1, call: "call1".to_string(), name: "x".to_string(), arguments: serde_json::json!({}), why: "y".to_string() };
        assert_eq!(serde_json::to_value(&item).unwrap()["type"], "tool_refused");
    }

    #[test]
    fn a_bearer_token_is_blanked_and_nothing_else() {
        assert_eq!(blanked(r#"H=(-H "Authorization: Bearer abc123" -H "x: y")"#), r#"H=(-H "Authorization: Bearer [blanked]" -H "x: y")"#);
        assert_eq!(blanked("curl -H 'authorization: bearer K' u"), "curl -H 'authorization: bearer [blanked]' u");
        assert_eq!(blanked("no token here"), "no token here");
        assert_eq!(blanked("Bearer "), "Bearer ");
    }
}
