//! The API an agent reaches the tool by, beneath `/api`: the wait for its
//! Bot to be set up, the run, and the message put into the Bot.
//!
//! A run is a stream, and a message mid-run is a `POST`, as the
//! civilization's own run and its queue are. What a run streams is not
//! Diverge's: it is what the tool sees of the Bot, in Grok Bot's own
//! terms ([`Item`]), for the agent to convert. The rules:
//!
//! 1. Every route is an agent's. Which agents may come here is their
//!    authorizers' to decide, before a request does. One with no stamp,
//!    or stamped as anything but an agent, is `403`, `forbidden`: the
//!    public, which reaches these routes too now that the API is
//!    exposed, is refused so.
//! 2. Every body has the name of the caller's Bot, `bot_name`. The Bot
//!    is the one of the caller's template, given to it where it has none
//!    ([`bots::served`]). A name another agent's Bot holds is `409`,
//!    `bot_name_taken`; one the caller's own Bot does not have is `400`,
//!    `bot_name`. Where the authorizer would not let the tool see
//!    whether the name is still another's, it is `409`,
//!    `bot_name_unsettled`; where that failed, `503`.
//! 3. `POST` [`SETUP`] is `200`, server-sent events: `{"webhook":false}`
//!    where the Bot has no webhook, and `{"webhook":true}`, the last,
//!    once it has one. The agent holds it until then, and while it does
//!    the frontend shows the Bot as one to set up ([`wanted`]).
//! 4. `POST` [`RUN`] opens the Bot's run, which the agent holds for as
//!    long as it lives. Its body is `{"bot_name":…,"timeout":…}`:
//!    `timeout` is for how many seconds the Bot is idle before an
//!    `idle` is sent, at least [`LEAST`]. No such
//!    `timeout` is `400`. A Bot with a run open
//!    is `409`, `busy`: a Bot has one run at a time.
//! 5. Otherwise the answer is `200`, server-sent events, each event's
//!    data one [`Item`]: whatever is seen of the Bot, as it is seen
//!    ([`watch`](crate::watch)), what its MCP server is asked
//!    ([`proxy`](crate::proxy)), and a `posted` for each message put
//!    into the Bot (rule 8).
//! 6. Once the Bot has been idle for `timeout`, nothing of its open
//!    and no item sent for that long, an `idle` is sent, once until the
//!    next item. The Bot is looked at every [`LOOK`]. Whether it is
//!    idle is the watch's to say ([`watch::idle`]), under the lock a
//!    message is put into the Bot under: see rule 8. At each `idle`,
//!    the app's files are looked at, and kept where they have changed
//!    (see [`state`](crate::state)).
//! 7. A run that can no longer see the Bot sends an `error`, once until
//!    it sees it again: the app running, and no stream of its open for
//!    [`UNSEEN`], `unseen`; or the app's list of Bots naming none of
//!    this name, [`UNSEEN`] after the run opened, `unknown`. While the
//!    app is being installed or started no `error` is sent. An `error`
//!    counts as the Bot's `idle`; the next item after it is told of,
//!    and an `idle` follows it as rule 6 says, whether the app is seen
//!    or not.
//! 8. `POST` [`ENQUEUE`] puts a message into the Bot. Its body is a
//!    [`Turn`]: no message, a message with no content, or content that is not text, is `400`.
//!    A Bot with no webhook is `409`, `no_webhook`: what sets one up is
//!    on the frontend, and nowhere else. It first waits for the app's
//!    traffic to be seen, since the app may not be up yet: nothing is
//!    handed to the webhook before the Bot's answer can be read. How
//!    long it waits is the app's to say, and no clock's (see [`seen`]).
//!    Before it waits, it takes a hold on the Bot's run where one is
//!    open ([`watch::hold`]), so that the Bot is not idle meanwhile. The
//!    messages' text, joined by blank lines, is handed to the webhook
//!    (`502`, `webhook`, on failure); then the message is marked posted
//!    and a `posted` for each message goes down the run's stream, both
//!    before the hold is let go; and the answer is `200`.
//! 9. When a run ends, the app's files are looked at, and kept where
//!    they have changed (see [`state`](crate::state)).
//!
//! Every refusal's body is JSON, `{"kind":…,"error":…}`.

use std::collections::HashMap;
use std::convert::Infallible;
use std::time::{Duration, Instant};

use axum::Json;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use diverge_sdk::container_proxy::inside::agent::run::request::Message;
use diverge_sdk::civilization::key::exact;
use diverge_sdk::shared::mcp::attestation::Caller;
use futures_util::Stream;
use rmcp::model::ContentBlock;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::bots::{self, Unasked, Unserved};
use crate::caller::caller;
use crate::desktop;
use crate::feed;
use crate::item::{self, Item};
use crate::shared::Shared;
use crate::state;
use crate::store::{self, Bot};
use crate::watch;
use crate::webhook;

/// The path a Bot's setting up is waited for at (rule 3).
pub const SETUP: &str = "/api/setup";
/// The path of the run (rule 4).
pub const RUN: &str = "/api/watch";
/// The path a message is put into a run at (rule 8).
pub const ENQUEUE: &str = "/api/enqueue";

/// The least `timeout` a run takes, in seconds (rule 4). The vendor's
/// statements of a Bot can lack, for some seconds, what the next one
/// has again: a shorter wait would end a run on that.
const LEAST: u64 = 10;

/// How long the app's traffic may go unseen (rules 4 and 7).
const UNSEEN: Duration = Duration::from_secs(60);

/// How many times the app may exit and be started again while a run
/// waits for it, before the run is refused (rule 4).
const EXITS: u32 = 3;

/// How often a run looks at its Bot (rule 6).
const LOOK: Duration = Duration::from_secs(1);

/// The body of a wait for the Bot to be set up: `{"bot_name":…}`.
#[derive(Debug, Deserialize)]
pub struct Waiting {
    /// The name of the agent's Bot, as the agent was made with it.
    pub bot_name: String,
}

/// The body of a run: `{"bot_name":…,"timeout":…}`.
#[derive(Debug, Deserialize)]
pub struct Watching {
    /// The name of the agent's Bot, as the agent was made with it.
    pub bot_name: String,
    /// Rule 4, in seconds.
    #[serde(default)]
    pub timeout: Option<u64>,
}

/// The body of a message put into the Bot:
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

/// Rule 1: the agent calling.
fn agent(headers: &HeaderMap) -> Result<exact::Agent, Refusal> {
    match caller(headers) {
        Ok(Caller::Agent(agent)) => Ok(agent.key.into()),
        Ok(_) => Err(refused(StatusCode::FORBIDDEN, "forbidden", "not an agent")),
        Err(why) => Err(refused(StatusCode::FORBIDDEN, "forbidden", &why)),
    }
}

/// Rules 1 and 2: the Bot of the agent calling, by the name it says.
async fn bot(headers: &HeaderMap, bot_name: &str) -> Result<Bot, Refusal> {
    let agent = agent(headers)?;
    if bot_name.is_empty() {
        return Err(refused(StatusCode::BAD_REQUEST, "bot_name", "`bot_name` is empty"));
    }
    bots::served(&agent, bot_name).await.map_err(|unserved| match unserved {
        Unserved::Named => refused(StatusCode::BAD_REQUEST, "bot_name", "the agent's Bot has another name in this tool"),
        Unserved::Taken => refused(StatusCode::CONFLICT, "bot_name_taken", "the agent's `bot_name` is taken: another agent, of another template, is that Bot in this tool"),
        Unserved::Unasked(Unasked::Refused(why)) => refused(StatusCode::CONFLICT, "bot_name_unsettled", &format!("the agent's `bot_name` is another agent's in this tool, and that one could not be looked for: {why}")),
        Unserved::Unasked(unasked) => refused(StatusCode::SERVICE_UNAVAILABLE, "bot_name_unsettled", unasked.why()),
        Unserved::Store(why) => refused(StatusCode::SERVICE_UNAVAILABLE, "store", &why),
    })
}

/// Rule 3: how many agents of each template wait for their Bot.
static WAITED: Shared<HashMap<String, u32>> = Shared::new();

/// Rule 3: one agent waiting, for as long as this lives.
struct Wait(String);

impl Wait {
    fn new(template: &str) -> Wait {
        WAITED.change(|waited| *waited.entry(template.to_string()).or_default() += 1);
        Wait(template.to_string())
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        WAITED.change(|waited| {
            let left = waited.get(&self.0).copied().unwrap_or_default().saturating_sub(1);
            if left == 0 { waited.remove(&self.0) } else { waited.insert(self.0.clone(), left) }
        });
    }
}

/// Whether an agent of the template is there for its Bot: waiting for it
/// to be set up, or watching it.
pub fn wanted(template: &str) -> bool {
    WAITED.read(|waited| waited.contains_key(template)) || watch::running(template)
}

/// Rule 8's check of a turn: each message's key and text, in order.
fn texts(turn: &Turn) -> Result<Vec<(String, String)>, Refusal> {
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

/// Rule 8: the `posted` of each message of one post.
fn posted(texts: Vec<(String, String)>, worker: Option<String>) -> Vec<Item> {
    let at = item::now();
    texts.into_iter().map(|(key, text)| Item::Posted { at, key, text, worker: worker.clone() }).collect()
}

/// Rules 1 to 3.
pub async fn setup(headers: HeaderMap, Json(waiting): Json<Waiting>) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Refusal> {
    let bot = bot(&headers, &waiting.bot_name).await?;
    tokio::spawn(bots::wanted());
    let events = async_stream::stream! {
        let _wait = Wait::new(&bot.template);
        // Told from before the Bot is read, so that no webhook set
        // between the two is missed.
        let mut told = store::told();
        let mut said = false;
        while let Ok(Some(bot)) = store::by_template(&bot.template).await {
            let webhook = bot.webhook.is_some();
            if webhook || !said {
                said = true;
                yield Ok(Event::default().data(json!({ "webhook": webhook }).to_string()));
            }
            if webhook || told.changed().await.is_err() {
                break;
            }
        }
    };
    Ok(Sse::new(events).keep_alive(KeepAlive::default()))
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

/// Rules 1, 2 and 4 to 7, and 9.
pub async fn run(headers: HeaderMap, Json(watching): Json<Watching>) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Refusal> {
    let bot = bot(&headers, &watching.bot_name).await?;
    // Rule 4.
    let timeout = match watching.timeout {
        Some(timeout) if timeout >= LEAST => Duration::from_secs(timeout),
        _ => return Err(refused(StatusCode::BAD_REQUEST, "timeout", &format!("a run needs `timeout`: for how many seconds the Bot is idle before an `idle` is sent, at least {LEAST}"))),
    };
    // The tool's Bots, as the watch has them: this one may be new.
    watch::refresh().await;
    let Some((number, mut items)) = watch::begin(&bot.template) else {
        return Err(refused(StatusCode::CONFLICT, "busy", "this agent's Bot has a run open: a Bot has one run at a time"));
    };
    let open = Open { template: bot.template.clone(), number };
    let events = async_stream::stream! {
        // Held for the run: its end is rule 9's moment.
        let open = open;
        let opened = Instant::now();
        // Rule 6: since when the Bot has been idle, with no item sent;
        // and whether its `idle` has been sent since its last item.
        let mut idle: Option<Instant> = None;
        let mut idled = false;
        // Rule 7: since when the app has been running, and whether the
        // `error` has been sent since the Bot was last seen.
        let mut running: Option<Instant> = None;
        let mut blinded = false;
        let mut look = tokio::time::interval(LOOK);
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                item = items.recv() => {
                    // Nothing more can come: the run was ended.
                    let Some(item) = item else { break };
                    idle = None;
                    idled = false;
                    if let Ok(data) = serde_json::to_string(&item) {
                        yield Ok(Event::default().data(data));
                    }
                }
                _ = look.tick() => {
                    // Rule 7.
                    if desktop::status().state == "running" {
                        running.get_or_insert_with(Instant::now);
                    } else {
                        running = None;
                    }
                    let lost = running.is_some_and(|since| since.elapsed() >= UNSEEN).then(|| blind(&open.template, opened)).flatten();
                    match lost {
                        Some((kind, message)) if !blinded => {
                            blinded = true;
                            idled = true;
                            state::look();
                            let item = Item::Error { at: item::now(), kind: kind.to_string(), message: message.to_string() };
                            if let Ok(data) = serde_json::to_string(&item) {
                                yield Ok(Event::default().data(data));
                            }
                            continue;
                        }
                        Some(_) => {}
                        None => blinded = false,
                    }
                    // Rule 6, whether or not the app is seen: what the
                    // Bot does at its MCP server comes all the same.
                    if watch::open(&open.template) {
                        idle = None;
                    } else if !idled && idle.get_or_insert_with(Instant::now).elapsed() >= timeout {
                        if watch::idle(&open.template, open.number) {
                            idled = true;
                            state::look();
                            if let Ok(data) = serde_json::to_string(&Item::Idle { at: item::now() }) {
                                yield Ok(Event::default().data(data));
                            }
                        } else {
                            // Something opened at that very moment.
                            idle = None;
                        }
                    }
                }
            }
        }
    };
    Ok(Sse::new(events).keep_alive(KeepAlive::default()))
}

/// Rules 1, 2 and 8.
pub async fn enqueue(headers: HeaderMap, Json(turn): Json<Turn>) -> Result<StatusCode, Refusal> {
    let bot = bot(&headers, &turn.bot_name).await?;
    let texts = texts(&turn)?;
    let Some(set) = bot.webhook.as_ref() else {
        return Err(refused(StatusCode::CONFLICT, "no_webhook", "this agent's Bot has no webhook yet: it sets one itself, once it has been given the instruction the tool's frontend shows"));
    };
    // Rule 8: the Bot is not idle from here to the hold's end, the wait
    // for the app included.
    let hold = watch::hold(&bot.template);
    // Rule 8: the app's traffic, seen, before anything is posted.
    seen().await?;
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
