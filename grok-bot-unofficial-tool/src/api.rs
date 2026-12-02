//! The API an agent reaches the tool by, beneath `/api`: the ping, the
//! run, and the message put into a run.
//!
//! A run is a stream, and a message mid-run is a `POST`, as the
//! daemon's own run and its queue are. The rules:
//!
//! 1. Every route is an agent's, of the image the tool was made with:
//!    its `agent` argument. A request before the tool's registration
//!    is `409`, `unregistered`. One with no stamp, one stamped as
//!    anything but an agent, or one from an agent of another image, is
//!    `403`, `forbidden`. The public, which reaches these routes too
//!    now that the API is exposed, is refused so.
//! 2. The caller's Bot is the Bot of its template
//!    ([`store`](crate::store)). Where it has none the Bots are
//!    [synced](crate::bots::sync) once; a template that still has none
//!    is `409`: `bot_name_taken` where another template's Bot holds
//!    its name, `unknown_bot` otherwise.
//! 3. `POST` [`PING`] syncs the Bots, and answers `200`,
//!    `{"bot_name":…,"webhook":…}`: the caller's Bot, and whether it
//!    has a webhook. A sync that fails is `503`, `sync`.
//! 4. `POST` [`RUN`] opens the Bot's run. Its body is a [`Turn`]. A
//!    `bot_name` that is not the Bot's own, no message, a message with
//!    no content, or content that is not text, is `400`. A Bot with a
//!    run open is `409`, `busy`: a Bot has one run at a time. A Bot
//!    with no webhook is `409`, `no_webhook`, with the
//!    [`instruction`](crate::bots::instruction) that sets one up under
//!    `instruction`. The messages' text, joined by blank lines, is
//!    handed to the webhook before the run is answered; a delivery
//!    that fails is `502`, `webhook`, and no run is open.
//! 5. Otherwise the answer is `200`, server-sent events, each event's
//!    data one chunk of the agent's run: the messages' parts, then one
//!    `assistant_text_content` chunk stating that the message was
//!    delivered, then the parts of every message put into the run
//!    (rule 6) as it comes. The run ends once [`QUIET`] has passed
//!    with no message. Nothing of the Bot's own is read: the stream
//!    stands in for the Bot's reply, which is not built.
//! 6. `POST` [`ENQUEUE`] puts a message into the Bot's open run. Its
//!    body is a [`Turn`], held to rule 4's `400`. With no run open it
//!    is `409`, `closed`. Otherwise the text is handed to the webhook
//!    (`502`, `webhook`, on failure), its parts are sent down the
//!    run's stream, and the answer is `200`. A run that ended between
//!    the two is `409`, `closed`, though the webhook took the message.
//! 7. When a run ends, the app's files are looked at, and kept where
//!    they have changed (see [`state`](crate::state)).
//!
//! Every refusal's body is JSON, `{"kind":…,"error":…}`.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Mutex;
use std::time::Duration;

use axum::Json;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use diverge_sdk::container_proxy::inside::agent::run::request::Message;
use diverge_sdk::provider::endpoints::containers::agents::run::server::response::{AgenticLoopChunk, AssistantTextContentChunk, user_parts};
use diverge_sdk::shared::mcp::attestation::Caller;
use futures_util::Stream;
use rmcp::model::ContentBlock;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::bots;
use crate::caller::caller;
use crate::register;
use crate::state;
use crate::store::{self, Bot};
use crate::webhook;

/// The path of the ping (rule 3).
pub const PING: &str = "/api/ping";
/// The path of the run (rule 4).
pub const RUN: &str = "/api/run";
/// The path a message is put into a run at (rule 6).
pub const ENQUEUE: &str = "/api/enqueue";

/// What the run says once its first message is delivered (rule 5).
const DELIVERED: &str = "Delivered to Grok Bot. The webhook returns no reply: the Bot's answer appears in the Grok Bot app.";

/// How long a run stays open with no message (rule 5).
const QUIET: Duration = Duration::from_secs(30);

/// The body of a run and of a message put into one:
/// `{"bot_name":…,"messages":[{"key":…,"content":[…]}]}`.
#[derive(Debug, Deserialize)]
pub struct Turn {
    /// The name of the agent's Bot, as the agent was made with it.
    pub bot_name: String,
    /// The messages, in order.
    pub messages: Vec<Message>,
}

/// A refusal: the status, and a JSON reason.
type Refusal = (StatusCode, Json<Value>);

/// A refusal of `kind`, with why.
fn refused(status: StatusCode, kind: &str, error: &str) -> Refusal {
    (status, Json(json!({ "kind": kind, "error": error })))
}

/// The open runs: each Bot's template, and where a message put into
/// its run is sent.
static RUNS: Mutex<Option<HashMap<String, mpsc::UnboundedSender<Vec<AgenticLoopChunk>>>>> = Mutex::new(None);

/// One open run, in [`RUNS`] for as long as this lives (rules 4 and 7).
struct Open {
    /// The Bot's template.
    template: String,
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Ok(mut runs) = RUNS.lock()
            && let Some(runs) = runs.as_mut()
        {
            runs.remove(&self.template);
        }
        // Rule 7.
        state::look();
    }
}

/// Rule 4: the Bot's run, opened, or none where it has one open.
fn open(template: &str) -> Option<(Open, mpsc::UnboundedReceiver<Vec<AgenticLoopChunk>>)> {
    let mut runs = RUNS.lock().ok()?;
    let runs = runs.get_or_insert_with(HashMap::new);
    if runs.contains_key(template) {
        return None;
    }
    let (sender, receiver) = mpsc::unbounded_channel();
    runs.insert(template.to_string(), sender);
    Some((Open { template: template.to_string() }, receiver))
}

/// Rule 6: where a message put into the Bot's run is sent, or none
/// where it has no run open.
fn running(template: &str) -> Option<mpsc::UnboundedSender<Vec<AgenticLoopChunk>>> {
    let runs = RUNS.lock().ok()?;
    runs.as_ref()?.get(template).filter(|sender| !sender.is_closed()).cloned()
}

/// Rule 1: the template of the agent calling.
fn agent(headers: &HeaderMap) -> Result<String, Refusal> {
    let Some(served) = register::agent() else {
        return Err(refused(StatusCode::CONFLICT, "unregistered", "the tool is not registered"));
    };
    match caller(headers) {
        Ok(Caller::Agent(agent)) if agent.image.digest == served => Ok(agent.key.template),
        Ok(Caller::Agent(_)) => Err(refused(StatusCode::FORBIDDEN, "forbidden", "an agent of another image than the one this tool serves")),
        Ok(_) => Err(refused(StatusCode::FORBIDDEN, "forbidden", "not an agent")),
        Err(why) => Err(refused(StatusCode::FORBIDDEN, "forbidden", &why)),
    }
}

/// Rule 2: the Bot of the template, synced for once where it has none.
async fn bot(template: &str) -> Result<Bot, Refusal> {
    let store = |why: String| refused(StatusCode::SERVICE_UNAVAILABLE, "store", &why);
    if let Some(bot) = store::by_template(template).await.map_err(store)? {
        return Ok(bot);
    }
    bots::sync().await.map_err(|why| refused(StatusCode::SERVICE_UNAVAILABLE, "sync", &why))?;
    match store::by_template(template).await.map_err(store)? {
        Some(bot) => Ok(bot),
        None if bots::taken(template) => Err(refused(StatusCode::CONFLICT, "bot_name_taken", "another agent template's Bot has this `bot_name`: a Bot is one template's")),
        None => Err(refused(StatusCode::CONFLICT, "unknown_bot", "the daemon does not show the tool this agent's template, or the template names no `bot_name`")),
    }
}

/// Rule 4's check of a turn against its Bot, and the text it carries.
fn text(turn: &Turn, bot: &Bot) -> Result<String, Refusal> {
    if turn.bot_name != bot.bot_name {
        return Err(refused(StatusCode::BAD_REQUEST, "bot_name", "the turn's `bot_name` is not the name of the calling agent's Bot"));
    }
    if turn.messages.is_empty() || turn.messages.iter().any(|message| message.content.is_empty()) {
        return Err(refused(StatusCode::BAD_REQUEST, "content", "a turn needs messages, each with content"));
    }
    let mut parts = Vec::new();
    for block in turn.messages.iter().flat_map(|message| &message.content) {
        match block {
            ContentBlock::Text(text) => parts.push(text.text.as_str()),
            _ => return Err(refused(StatusCode::BAD_REQUEST, "content", "this agent takes text only: the webhook carries no image, audio or file")),
        }
    }
    Ok(parts.join("\n\n"))
}

/// The chunks a turn's messages are echoed as.
fn parts(messages: Vec<Message>) -> Vec<AgenticLoopChunk> {
    messages.into_iter().flat_map(|message| user_parts(&message.key, message.content)).collect()
}

/// Rules 1 to 3.
pub async fn ping(headers: HeaderMap) -> Result<Json<Value>, Refusal> {
    let template = agent(&headers)?;
    bots::sync().await.map_err(|why| refused(StatusCode::SERVICE_UNAVAILABLE, "sync", &why))?;
    let bot = bot(&template).await?;
    Ok(Json(json!({ "bot_name": bot.bot_name, "webhook": bot.webhook.is_some() })))
}

/// Rules 1, 2, 4, 5 and 7.
pub async fn run(headers: HeaderMap, Json(turn): Json<Turn>) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Refusal> {
    let template = agent(&headers)?;
    let bot = bot(&template).await?;
    // Rule 4.
    let text = text(&turn, &bot)?;
    let Some(set) = bot.webhook.clone() else {
        let instruction = bots::instruction(&bot).await;
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "no_webhook", "error": "this agent's Bot has no webhook yet: it sets one itself, once a person has given it the instruction", "instruction": instruction }))));
    };
    let Some((open, mut put)) = open(&bot.template) else {
        return Err(refused(StatusCode::CONFLICT, "busy", "this agent's Bot has a run open: a Bot has one run at a time"));
    };
    if let Err(why) = webhook::deliver(&set.url, &set.key, &text).await {
        return Err(refused(StatusCode::BAD_GATEWAY, "webhook", &why.to_string()));
    }
    // Rule 5.
    let mut first = parts(turn.messages);
    first.push(AgenticLoopChunk::AssistantTextContent(AssistantTextContentChunk {
        r#type: Default::default(),
        parent_tool_call_id: None,
        logprobs: None,
        inner: rmcp::model::TextContent::new(DELIVERED.to_string()),
    }));
    let events = async_stream::stream! {
        // Held for the run: its end is rule 7's moment.
        let _open = open;
        let mut chunks = first;
        loop {
            for chunk in chunks.drain(..) {
                if let Ok(data) = serde_json::to_string(&chunk) {
                    yield Ok(Event::default().data(data));
                }
            }
            match tokio::time::timeout(QUIET, put.recv()).await {
                Ok(Some(more)) => chunks = more,
                // Quiet for long enough, or nothing can be put any more.
                Ok(None) | Err(_) => break,
            }
        }
    };
    Ok(Sse::new(events).keep_alive(KeepAlive::default()))
}

/// Rules 1, 2 and 6.
pub async fn enqueue(headers: HeaderMap, Json(turn): Json<Turn>) -> Result<StatusCode, Refusal> {
    let template = agent(&headers)?;
    let bot = bot(&template).await?;
    let text = text(&turn, &bot)?;
    let closed = || refused(StatusCode::CONFLICT, "closed", "this agent's Bot has no run open: open one");
    let Some(run) = running(&bot.template) else {
        return Err(closed());
    };
    let Some(set) = bot.webhook.as_ref() else {
        return Err(closed());
    };
    if let Err(why) = webhook::deliver(&set.url, &set.key, &text).await {
        return Err(refused(StatusCode::BAD_GATEWAY, "webhook", &why.to_string()));
    }
    run.send(parts(turn.messages)).map_err(|_| closed())?;
    Ok(StatusCode::OK)
}
