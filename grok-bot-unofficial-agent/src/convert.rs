//! The tool's items, as Diverge's chunks.
//!
//! The tool's run streams what it sees of the Bot in Grok Bot's own
//! terms, one item an event. A run of the agent's is Diverge's, so each
//! item is mapped here to the chunks it is. Nothing is dropped: what
//! has no chunk of its own is a notification that carries it. The
//! rules:
//!
//! 1. `posted` is a user text message, under the item's `key`.
//! 2. `message` is an assistant text message.
//! 3. `typed`, what a person typed to the Bot in the app, is a user
//!    text message with no key. The SDK's key is not optional yet, so
//!    it is the empty key ([`NO_KEY`]) until it is.
//! 4. `tool_call` is an assistant tool call: the item's `call` its id,
//!    its `arguments` as JSON text. `tool_result` is the tool response
//!    of that id: the item's `content`, `structured_content` and
//!    `is_error`.
//! 5. `tool_refused` is an assistant tool call and, at once, its tool
//!    response: an error, the item's `why`.
//! 6. `resource_read` is an assistant tool call named
//!    [`READ`], whose arguments are `{"uri":…}`, the item's `read` its
//!    id. `resource_result` is the tool response of that id: each of
//!    the resource's contents an embedded resource, or, where the read
//!    failed, the reason as text.
//! 7. `activity`, `event`, `other` and `error` are notifications whose
//!    message is `{"kind":…,"value":…}`: the item's type, and the rest
//!    of it but for `at`. `event`'s value is the vendor's event itself.
//!    An `error` is not emitted here: whether it is fatal is the run's
//!    to say ([`run`](crate::run)).
//! 8. `approval` is no chunk: it is a request
//!    ([`approvals`](crate::approvals)).
//! 9. An event that is no known item is a notification of kind
//!    `unknown`, its value the event's data, whole.
//!
//! An item's `at` is not carried: Diverge stamps each chunk itself.

use diverge_sdk::provider::endpoints::containers::agents::run::server::response::{
    AgenticLoopChunk, AssistantTextContentChunk, AssistantToolCallChunk, NotificationChunk, ToolResponseChunk, UserTextContentChunk,
};
use rmcp::model::{CallToolResult, ContentBlock, TextContent};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::approvals::Approval;

/// Rule 3: the key of a message nobody of Diverge's sent.
const NO_KEY: &str = "";

/// Rule 6: the name a resource read is called by, MCP's own.
const READ: &str = "resources/read";

/// The tool's item, as far as the agent reads it.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Item {
    Posted { key: String, text: String },
    Message { text: String },
    Typed { text: String },
    Activity(Value),
    Approval(Approval),
    Event { event: Value },
    Other(Value),
    ToolCall { call: String, name: String, arguments: Value },
    ToolResult {
        call: String,
        is_error: bool,
        #[serde(default)]
        content: Value,
        #[serde(default)]
        structured_content: Option<Value>,
    },
    ToolRefused {
        call: String,
        name: String,
        #[serde(default)]
        arguments: Value,
        why: String,
    },
    ResourceRead { read: String, uri: String },
    ResourceResult {
        read: String,
        is_error: bool,
        #[serde(default)]
        contents: Value,
    },
    Error(Value),
}

/// What one event of the tool's is.
#[derive(Debug, PartialEq)]
pub enum Converted {
    /// Chunks, in order.
    Chunks(Vec<AgenticLoopChunk>),
    /// Rule 8.
    Approval(Approval),
    /// Rule 7: an error's notification message, for the run to emit.
    Error(Value),
}

/// Rule 7: a notification whose message is `message`.
pub fn notification(message: Value, is_fatal: bool) -> AgenticLoopChunk {
    AgenticLoopChunk::Notification(NotificationChunk { r#type: Default::default(), is_fatal, message, meta: None })
}

/// An error of the tool's, held until it is known whether anything
/// follows it ([`run`](crate::run), rule 8).
#[derive(Default)]
pub struct Held(Option<Value>);

impl Held {
    /// An error, held. One held before it was followed by this one.
    pub fn hold(&mut self, error: Value) {
        self.0 = Some(error);
    }

    /// Something follows: the error held, not fatal.
    pub fn followed(&mut self) -> Option<AgenticLoopChunk> {
        self.0.take().map(|error| notification(error, false))
    }

    /// The stream ended: the error held, fatal.
    pub fn ended(&mut self) -> Option<AgenticLoopChunk> {
        self.0.take().map(|error| notification(error, true))
    }
}

/// Rule 7: `{"kind":…,"value":…}`, the value an item's members but for
/// its `type` and its `at`.
fn message(kind: &str, mut value: Value) -> Value {
    if let Some(members) = value.as_object_mut() {
        members.remove("type");
        members.remove("at");
    }
    json!({ "kind": kind, "value": value })
}

/// A user text message.
fn user(key: &str, text: String) -> AgenticLoopChunk {
    AgenticLoopChunk::UserTextContent(UserTextContentChunk { r#type: Default::default(), key: Some(key.to_string()), inner: TextContent::new(text) })
}

/// An assistant tool call.
fn call(id: String, name: String, arguments: &Value) -> AgenticLoopChunk {
    AgenticLoopChunk::AssistantToolCall(AssistantToolCallChunk { r#type: Default::default(), parent_tool_call_id: None, id, meta: None, name, arguments: Some(arguments.to_string()) })
}

/// A tool response: `content` where it is MCP content, and as JSON
/// text where it is not.
fn response(id: String, content: Value, structured: Option<Value>, is_error: bool) -> AgenticLoopChunk {
    let blocks = match content {
        Value::Null => Vec::new(),
        content => serde_json::from_value::<Vec<ContentBlock>>(content.clone()).unwrap_or_else(|_| vec![ContentBlock::text(content.to_string())]),
    };
    let mut inner = if is_error { CallToolResult::error(blocks) } else { CallToolResult::success(blocks) };
    inner.structured_content = structured;
    AgenticLoopChunk::ToolResponse(ToolResponseChunk { r#type: Default::default(), parent_tool_call_id: None, id, inner })
}

/// Rules 1 to 9: what the data of one event of the tool's is.
pub fn convert(data: &str) -> Converted {
    let whole: Value = serde_json::from_str(data).unwrap_or_else(|_| Value::String(data.to_string()));
    let Ok(item) = serde_json::from_value::<Item>(whole.clone()) else {
        // Rule 9.
        return Converted::Chunks(vec![notification(json!({ "kind": "unknown", "value": whole }), false)]);
    };
    Converted::Chunks(match item {
        Item::Posted { key, text } => vec![user(&key, text)],
        Item::Message { text } => vec![AgenticLoopChunk::AssistantTextContent(AssistantTextContentChunk { r#type: Default::default(), parent_tool_call_id: None, logprobs: None, inner: TextContent::new(text) })],
        Item::Typed { text } => vec![user(NO_KEY, text)],
        Item::ToolCall { call: id, name, arguments } => vec![call(id, name, &arguments)],
        Item::ToolResult { call: id, is_error, content, structured_content } => vec![response(id, content, structured_content, is_error)],
        Item::ToolRefused { call: id, name, arguments, why } => vec![call(id.clone(), name, &arguments), response(id, json!([{ "type": "text", "text": why }]), None, true)],
        Item::ResourceRead { read, uri } => vec![call(read, READ.to_string(), &json!({ "uri": uri }))],
        Item::ResourceResult { read, is_error, contents } => {
            let content = match contents {
                Value::Array(contents) => Value::Array(contents.into_iter().map(|resource| json!({ "type": "resource", "resource": resource })).collect()),
                Value::Null => Value::Null,
                Value::String(why) => json!([{ "type": "text", "text": why }]),
                other => json!([{ "type": "text", "text": other.to_string() }]),
            };
            vec![response(read, content, None, is_error)]
        }
        Item::Activity(value) => vec![notification(message("activity", value), false)],
        Item::Event { event } => vec![notification(json!({ "kind": "event", "value": event }), false)],
        Item::Other(value) => vec![notification(message("other", value), false)],
        Item::Approval(approval) => return Converted::Approval(approval),
        Item::Error(value) => return Converted::Error(message("error", value)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The chunks an item is, as JSON.
    fn chunks(item: Value) -> Vec<Value> {
        match convert(&item.to_string()) {
            Converted::Chunks(chunks) => chunks.iter().map(|chunk| serde_json::to_value(chunk).unwrap()).collect(),
            other => panic!("not chunks: {other:?}"),
        }
    }

    #[test]
    fn a_posted_message_is_a_user_message_under_its_key() {
        assert_eq!(chunks(json!({"type": "posted", "at": 1, "key": "k1", "text": "hello", "worker": "w"})), [json!({"type": "user_text_content", "key": "k1", "text": "hello"})]);
    }

    #[test]
    fn a_message_is_assistant_text_and_what_is_typed_is_a_user_message_with_no_key() {
        assert_eq!(chunks(json!({"type": "message", "at": 1, "id": "t1s3", "request": "r", "text": "BRAVO", "written_at": 2})), [json!({"type": "assistant_text_content", "text": "BRAVO"})]);
        assert_eq!(chunks(json!({"type": "typed", "at": 1, "id": "t2u", "text": "go on"})), [json!({"type": "user_text_content", "key": "", "text": "go on"})]);
    }

    #[test]
    fn a_tool_call_and_its_result_are_a_call_and_a_response_of_one_id() {
        assert_eq!(
            chunks(json!({"type": "tool_call", "at": 1, "call": "call7", "name": "ea66_get_webhook", "arguments": {"a": 1}})),
            [json!({"type": "assistant_tool_call", "id": "call7", "name": "ea66_get_webhook", "arguments": "{\"a\":1}"})]
        );
        assert_eq!(
            chunks(json!({"type": "tool_result", "at": 1, "call": "call7", "is_error": false, "content": [{"type": "text", "text": "done"}], "structured_content": {"set": true}})),
            [json!({"type": "tool_response", "id": "call7", "resultType": "complete", "content": [{"type": "text", "text": "done"}], "structuredContent": {"set": true}, "isError": false})]
        );
        // Content that is not MCP's is given as its JSON.
        let odd = chunks(json!({"type": "tool_result", "at": 1, "call": "c", "is_error": true, "content": {"not": "content"}}));
        assert_eq!((odd[0]["isError"].as_bool(), odd[0]["content"][0]["text"].as_str()), (Some(true), Some("{\"not\":\"content\"}")));
    }

    #[test]
    fn a_refused_call_is_a_call_and_its_error() {
        let got = chunks(json!({"type": "tool_refused", "at": 1, "call": "call9", "name": "x", "arguments": {"bot_name": "Fred"}, "why": "not yours"}));
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], json!({"type": "assistant_tool_call", "id": "call9", "name": "x", "arguments": "{\"bot_name\":\"Fred\"}"}));
        assert_eq!(got[1], json!({"type": "tool_response", "id": "call9", "resultType": "complete", "content": [{"type": "text", "text": "not yours"}], "isError": true}));
    }

    #[test]
    fn a_resource_read_is_a_call_and_its_contents_are_the_response() {
        assert_eq!(
            chunks(json!({"type": "resource_read", "at": 1, "read": "read3", "uri": "file:///a"})),
            [json!({"type": "assistant_tool_call", "id": "read3", "name": "resources/read", "arguments": "{\"uri\":\"file:///a\"}"})]
        );
        let got = chunks(json!({"type": "resource_result", "at": 1, "read": "read3", "is_error": false, "contents": [{"uri": "file:///a", "text": "body"}]}));
        assert_eq!((got[0]["id"].as_str(), got[0]["isError"].as_bool()), (Some("read3"), Some(false)));
        assert_eq!(got[0]["content"][0]["type"], "resource");
        assert_eq!(got[0]["content"][0]["resource"]["text"], "body");
        let failed = chunks(json!({"type": "resource_result", "at": 1, "read": "read4", "is_error": true, "contents": "no such resource"}));
        assert_eq!((failed[0]["isError"].as_bool(), failed[0]["content"][0]["text"].as_str()), (Some(true), Some("no such resource")));
    }

    #[test]
    fn the_rest_are_notifications_of_a_kind_and_a_value() {
        assert_eq!(
            chunks(json!({"type": "activity", "at": 1, "kind": "tool", "tool": "SetStatus", "label": "is running the shell script"})),
            [json!({"type": "notification", "is_fatal": false, "message": {"kind": "activity", "value": {"kind": "tool", "tool": "SetStatus", "label": "is running the shell script"}}})]
        );
        assert_eq!(
            chunks(json!({"type": "event", "at": 1, "event": {"type": "automation-changed"}})),
            [json!({"type": "notification", "is_fatal": false, "message": {"kind": "event", "value": {"type": "automation-changed"}}})]
        );
        assert_eq!(
            chunks(json!({"type": "other", "at": 1, "kind": "send-message", "entry": {"id": "w"}})),
            [json!({"type": "notification", "is_fatal": false, "message": {"kind": "other", "value": {"kind": "send-message", "entry": {"id": "w"}}}})]
        );
    }

    #[test]
    fn an_error_and_an_approval_are_the_run_s_to_deal_with() {
        assert_eq!(convert(&json!({"type": "error", "at": 1, "kind": "unseen", "message": "m"}).to_string()), Converted::Error(json!({"kind": "error", "value": {"kind": "unseen", "message": "m"}})));
        let Converted::Approval(approval) = convert(&json!({"type": "approval", "at": 1, "id": "889c", "status": "pending", "summary": "s", "surface": "box_shell"}).to_string()) else { panic!("not an approval") };
        assert_eq!((approval.id.as_str(), approval.status.as_deref(), approval.summary.as_deref()), ("889c", Some("pending"), Some("s")));
    }

    #[test]
    fn a_held_error_is_fatal_only_where_nothing_follows_it() {
        let error = json!({"kind": "error", "value": {"kind": "unseen"}});
        let mut held = Held::default();
        assert!(held.followed().is_none() && held.ended().is_none());
        held.hold(error.clone());
        assert_eq!(held.followed(), Some(notification(error.clone(), false)));
        assert!(held.ended().is_none());
        held.hold(error.clone());
        assert_eq!(held.ended(), Some(notification(error, true)));
    }

    #[test]
    fn what_is_no_known_item_is_a_notification_of_it_whole() {
        assert_eq!(chunks(json!({"type": "new_thing", "x": 1})), [json!({"type": "notification", "is_fatal": false, "message": {"kind": "unknown", "value": {"type": "new_thing", "x": 1}}})]);
        assert_eq!(convert("not json"), Converted::Chunks(vec![notification(json!({"kind": "unknown", "value": "not json"}), false)]));
    }
}
