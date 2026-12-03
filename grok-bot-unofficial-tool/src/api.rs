//! The API an agent reaches the tool by, beneath `/api`: the ping, the
//! run, and the message put into a run.
//!
//! A run is a stream, and a message mid-run is a `POST`, as the
//! daemon's own run and its queue are. What a run streams is not
//! Diverge's: it is what the tool sees of the Bot, in Grok Bot's own
//! terms ([`Item`]), for the agent to convert. The rules:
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
//! 4. `POST` [`RUN`] opens the Bot's run. Its body is a [`Turn`], with
//!    `timeout`: for how many seconds the Bot is idle before the run
//!    ends, at least [`LEAST`]. A `bot_name` that is not the Bot's
//!    own, no message, a message with no content, content that is not
//!    text, or no such `timeout`, is `400`. A Bot with a run open is
//!    `409`, `busy`: a Bot has one run at a time. A Bot with no
//!    webhook is `409`, `no_webhook`: what sets one up is on the
//!    frontend, and nowhere else. The run then waits for the app's
//!    traffic to be seen, since the tool is lazy and a run may be what
//!    started it, with the app not yet up: nothing is handed to the
//!    webhook before the Bot's answer can be read. How long it waits
//!    is the app's to say, and no clock's — see [`seen`]. The
//!    messages' text, joined by blank lines,
//!    is handed to the webhook before the run is answered; a delivery
//!    that fails is `502`, `webhook`, and no run is open.
//! 5. Otherwise the answer is `200`, server-sent events, each event's
//!    data one [`Item`]: a `posted` for each message, then whatever is
//!    seen of the Bot, as it is seen ([`watch`](crate::watch)), and
//!    what its MCP server is asked ([`proxy`](crate::proxy)).
//! 6. The run ends, with no last item, once the Bot has been idle for
//!    `timeout`: nothing of its open, and no item sent, for that long.
//!    The Bot is looked at every [`LOOK`]. Whether it ends is the
//!    watch's to say ([`watch::finish`]), under the lock a message is
//!    put into a run under: see rule 8.
//! 7. A run that can no longer see the Bot ends with an `error`: no
//!    stream of the app's open for [`UNSEEN`], `unseen`; or the app's
//!    list of Bots naming none of this name, [`UNSEEN`] after the run
//!    opened, `unknown`. A stream the app opens again sooner is no
//!    error. Before the `error` the run takes no more messages, waits
//!    for those being put into it, no longer than [`WAIT`], and sends
//!    every item it still has: a message the webhook took is told of
//!    with its `posted`, and the `error` is the run's last item.
//! 8. `POST` [`ENQUEUE`] puts a message into the Bot's open run. Its
//!    body is a [`Turn`], held to rule 4's `400` but for `timeout`,
//!    which is not read. It first takes a hold on the run
//!    ([`watch::hold`]): with no run open there is none, the answer is
//!    `409`, `closed`, and nothing is handed to the webhook. With the
//!    hold the run cannot end idle. The text is handed to the webhook
//!    (`502`, `webhook`, on failure); then the message is marked
//!    posted and a `posted` for each message goes down the run's
//!    stream, both before the hold is let go, so the run goes on for
//!    its `timeout` at the least; and the answer is `200`. A run
//!    ending on an `error` waits for the hold (rule 7). One whose
//!    reader is gone ends at once, and the answer is `200` all the
//!    same: the webhook took the message, and `closed` would have it
//!    handed over a second time.
//! 9. When a run ends, the app's files are looked at, and kept where
//!    they have changed (see [`state`](crate::state)).
//!
//! Every refusal's body is JSON, `{"kind":…,"error":…}`.

use std::convert::Infallible;
use std::time::{Duration, Instant};

use axum::Json;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use diverge_sdk::container_proxy::inside::agent::run::request::Message;
use diverge_sdk::shared::mcp::attestation::Caller;
use futures_util::Stream;
use rmcp::model::ContentBlock;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::bots;
use crate::caller::caller;
use crate::desktop;
use crate::feed;
use crate::item::{self, Item};
use crate::register;
use crate::state;
use crate::store::{self, Bot};
use crate::watch;
use crate::webhook;

/// The path of the ping (rule 3).
pub const PING: &str = "/api/ping";
/// The path of the run (rule 4).
pub const RUN: &str = "/api/run";
/// The path a message is put into a run at (rule 8).
pub const ENQUEUE: &str = "/api/enqueue";

/// The least `timeout` a run takes, in seconds (rule 4). The vendor's
/// statements of a Bot can lack, for some seconds, what the next one
/// has again: a shorter wait would end a run on that.
const LEAST: u64 = 10;

/// How long the app's traffic may go unseen (rules 4 and 7).
const UNSEEN: Duration = Duration::from_secs(60);

/// How long a run ending on an error waits for the messages being put
/// into it (rule 7): longer than the webhook is given to answer.
const WAIT: Duration = Duration::from_secs(35);

/// How many times the app may exit and be started again while a run
/// waits for it, before the run is refused (rule 4).
const EXITS: u32 = 3;

/// How often a run looks at its Bot (rule 6).
const LOOK: Duration = Duration::from_secs(1);

/// The body of a run and of a message put into one:
/// `{"bot_name":…,"timeout":…,"messages":[{"key":…,"content":[…]}]}`.
#[derive(Debug, Deserialize)]
pub struct Turn {
    /// The name of the agent's Bot, as the agent was made with it.
    pub bot_name: String,
    /// Rule 4: a run's, in seconds. Not read of a message put into one.
    #[serde(default)]
    pub timeout: Option<u64>,
    /// The messages, in order.
    pub messages: Vec<Message>,
}

/// A refusal: the status, and a JSON reason.
type Refusal = (StatusCode, Json<Value>);

/// A refusal of `kind`, with why.
fn refused(status: StatusCode, kind: &str, error: &str) -> Refusal {
    (status, Json(json!({ "kind": kind, "error": error })))
}

/// One open run, the Bot's for as long as this lives (rules 4 and 9).
struct Open {
    /// The Bot's template.
    template: String,
    /// The run's number, in the watch.
    number: u64,
}

impl Drop for Open {
    fn drop(&mut self) {
        watch::end(&self.template, self.number);
        // Rule 9.
        state::look();
    }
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

/// Rule 4's check of a turn against its Bot: each message's key and
/// text, in order.
fn texts(turn: &Turn, bot: &Bot) -> Result<Vec<(String, String)>, Refusal> {
    if turn.bot_name != bot.bot_name {
        return Err(refused(StatusCode::BAD_REQUEST, "bot_name", "the turn's `bot_name` is not the name of the calling agent's Bot"));
    }
    if turn.messages.is_empty() || turn.messages.iter().any(|message| message.content.is_empty()) {
        return Err(refused(StatusCode::BAD_REQUEST, "content", "a turn needs messages, each with content"));
    }
    let mut texts = Vec::new();
    for message in &turn.messages {
        let mut parts = Vec::new();
        for block in &message.content {
            match block {
                ContentBlock::Text(text) => parts.push(text.text.as_str()),
                _ => return Err(refused(StatusCode::BAD_REQUEST, "content", "this agent takes text only: the webhook carries no image, audio or file")),
            }
        }
        texts.push((message.key.clone(), parts.join("\n\n")));
    }
    Ok(texts)
}

/// What is handed to the webhook: the messages' text, joined by blank
/// lines.
fn joined(texts: &[(String, String)]) -> String {
    texts.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>().join("\n\n")
}

/// Rules 5 and 8: the `posted` of each message of one post.
fn posted(texts: Vec<(String, String)>, worker: Option<String>) -> Vec<Item> {
    let at = item::now();
    texts.into_iter().map(|(key, text)| Item::Posted { at, key, text, worker: worker.clone() }).collect()
}

/// Rules 1 to 3.
pub async fn ping(headers: HeaderMap) -> Result<Json<Value>, Refusal> {
    let template = agent(&headers)?;
    bots::sync().await.map_err(|why| refused(StatusCode::SERVICE_UNAVAILABLE, "sync", &why))?;
    let bot = bot(&template).await?;
    Ok(Json(json!({ "bot_name": bot.bot_name, "webhook": bot.webhook.is_some() })))
}

/// Rule 7: why the run can no longer see its Bot, where it cannot.
fn blind(template: &str, opened: Instant) -> Option<(&'static str, &'static str)> {
    if feed::unseen().is_some_and(|unseen| unseen >= UNSEEN) {
        return Some(("unseen", "the Grok Bot app's traffic is not seen: the app is closed or signed out, so nothing of the Bot can be read"));
    }
    if opened.elapsed() >= UNSEEN && !watch::known(template) {
        return Some(("unknown", "the Grok Bot app lists no Bot of this agent's `bot_name`: nothing of it can be read"));
    }
    None
}

/// Rule 4: the app's traffic, seen, however long the app takes to
/// come up. What is waited on is what the desktop says the app is
/// doing ([`desktop::status`]), so that nothing is refused for being
/// slow. The rules:
///
/// 1. **Seen, the wait is over.**
/// 2. **While the app is being installed or started, the wait goes
///    on**, with no limit: a slow download is not a failure.
/// 3. **An app that could not be installed or started** is `503`,
///    `app`, with why: waiting would change nothing.
/// 4. **An app that is running, whose traffic is not seen for
///    [`UNSEEN`]**, is `503`, `unseen`: it is up, and not signed in.
///    Nobody at the frontend, nothing will change that.
/// 5. **An app that has exited [`EXITS`] times** while the run waited
///    is `503`, `app`: it does not stay up.
async fn seen() -> Result<(), Refusal> {
    // Since when the app has been running, and how often it has exited.
    let mut running: Option<Instant> = None;
    let mut exits = 0;
    loop {
        // Rule 1.
        if feed::unseen().is_none() {
            return Ok(());
        }
        let status = desktop::status();
        match status.state {
            // Rule 3.
            "failed" => {
                return Err(refused(StatusCode::SERVICE_UNAVAILABLE, "app", &format!("the Grok Bot app is not running: {}", status.detail.as_deref().unwrap_or("the desktop failed"))));
            }
            // Rule 4.
            "running" => {
                if running.get_or_insert_with(Instant::now).elapsed() >= UNSEEN {
                    return Err(refused(StatusCode::SERVICE_UNAVAILABLE, "unseen", "the Grok Bot app is running and its traffic is not seen: it is not signed in. Sign in at the tool's frontend"));
                }
            }
            // Rules 2 and 5.
            state => {
                if running.take().is_some() && state == "restarting" {
                    exits += 1;
                    if exits >= EXITS {
                        return Err(refused(StatusCode::SERVICE_UNAVAILABLE, "app", "the Grok Bot app keeps exiting: it does not stay up"));
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Rules 1, 2, 4 to 7 and 9.
pub async fn run(headers: HeaderMap, Json(turn): Json<Turn>) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Refusal> {
    let template = agent(&headers)?;
    let bot = bot(&template).await?;
    // Rule 4.
    let texts = texts(&turn, &bot)?;
    let timeout = match turn.timeout {
        Some(timeout) if timeout >= LEAST => Duration::from_secs(timeout),
        _ => return Err(refused(StatusCode::BAD_REQUEST, "timeout", &format!("a run needs `timeout`: for how many seconds the Bot is idle before the run ends, at least {LEAST}"))),
    };
    let Some(set) = bot.webhook.clone() else {
        return Err(refused(StatusCode::CONFLICT, "no_webhook", "this agent's Bot has no webhook yet: it sets one itself, once it has been given the instruction the tool's frontend shows"));
    };
    // The tool's Bots, as the watch has them: this one may be new.
    watch::refresh().await;
    let Some((number, mut items)) = watch::begin(&bot.template) else {
        return Err(refused(StatusCode::CONFLICT, "busy", "this agent's Bot has a run open: a Bot has one run at a time"));
    };
    let open = Open { template: bot.template.clone(), number };
    // Rule 4: the app's traffic, seen, before anything is posted.
    seen().await?;
    let worker = match webhook::deliver(&set.url, &set.key, &joined(&texts)).await {
        Ok(worker) => worker,
        Err(why) => return Err(refused(StatusCode::BAD_GATEWAY, "webhook", &why.to_string())),
    };
    watch::posted(&bot.template);
    let first = posted(texts, worker);
    let events = async_stream::stream! {
        // Held for the run: its end is rule 9's moment.
        let open = open;
        let opened = Instant::now();
        for item in first {
            if let Ok(data) = serde_json::to_string(&item) {
                yield Ok(Event::default().data(data));
            }
        }
        // Rule 6: since when the Bot has been idle, with no item sent.
        let mut idle: Option<Instant> = None;
        let mut look = tokio::time::interval(LOOK);
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                item = items.recv() => {
                    // Nothing more can come: the run was ended.
                    let Some(item) = item else { break };
                    idle = None;
                    if let Ok(data) = serde_json::to_string(&item) {
                        yield Ok(Event::default().data(data));
                    }
                }
                _ = look.tick() => {
                    // Rule 7.
                    if let Some((kind, message)) = blind(&open.template, opened) {
                        // No more messages, those under way waited
                        // for, and what is left sent.
                        watch::closing(&open.template, open.number);
                        let waiting = Instant::now();
                        while watch::held(&open.template, open.number) && waiting.elapsed() < WAIT {
                            tokio::time::sleep(Duration::from_millis(50)).await;
                        }
                        while let Ok(item) = items.try_recv() {
                            if let Ok(data) = serde_json::to_string(&item) {
                                yield Ok(Event::default().data(data));
                            }
                        }
                        let item = Item::Error { at: item::now(), kind: kind.to_string(), message: message.to_string() };
                        if let Ok(data) = serde_json::to_string(&item) {
                            yield Ok(Event::default().data(data));
                        }
                        break;
                    }
                    // Rule 6.
                    if watch::open(&open.template) {
                        idle = None;
                    } else if idle.get_or_insert_with(Instant::now).elapsed() >= timeout {
                        if watch::finish(&open.template, open.number) {
                            break;
                        }
                        // Something opened at that very moment.
                        idle = None;
                    }
                }
            }
        }
    };
    Ok(Sse::new(events).keep_alive(KeepAlive::default()))
}

/// Rules 1, 2 and 8.
pub async fn enqueue(headers: HeaderMap, Json(turn): Json<Turn>) -> Result<StatusCode, Refusal> {
    let template = agent(&headers)?;
    let bot = bot(&template).await?;
    let texts = texts(&turn, &bot)?;
    let closed = || refused(StatusCode::CONFLICT, "closed", "this agent's Bot has no run open: open one");
    let Some(set) = bot.webhook.as_ref() else {
        return Err(closed());
    };
    // Rule 8: the run cannot end idle from here to the hold's end.
    let Some(hold) = watch::hold(&bot.template) else {
        return Err(closed());
    };
    let worker = match webhook::deliver(&set.url, &set.key, &joined(&texts)).await {
        Ok(worker) => worker,
        Err(why) => return Err(refused(StatusCode::BAD_GATEWAY, "webhook", &why.to_string())),
    };
    watch::posted(&bot.template);
    for item in posted(texts, worker) {
        watch::emit(&bot.template, item);
    }
    drop(hold);
    Ok(StatusCode::OK)
}
