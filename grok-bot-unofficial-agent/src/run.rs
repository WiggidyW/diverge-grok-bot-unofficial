//! `POST /run` and `POST /enqueue`: a run is one run of the agent's
//! Bot in the tool, and an enqueue a message put into it.
//!
//! The rules:
//!
//! 1. A run that is not a chat run is `400`, `content`. A run before
//!    the registration is `409`, `unregistered`.
//! 2. A run begins with a ping of the tool, which has the tool look
//!    again at which Bots it serves, so an agent made since is known
//!    to it. Then the Bot's run is opened in the tool, on the run's
//!    messages.
//! 3. A Bot with no webhook cannot be run yet: the tool says so, with
//!    the instruction a person gives the Bot to set one. The agent
//!    then asks for that: it makes a request of the daemon's accounts,
//!    the instruction as its text ([`ask`]), and pings the tool every
//!    [`EVERY`] until the Bot has its webhook. The request is
//!    withdrawn then, and made again where a person answered it and
//!    the Bot still has none. The run's messages are sent once the
//!    webhook is there. A run whose caller goes away meanwhile ends,
//!    and its request with it.
//! 4. The tool's answer is had before the run is answered. A tool that
//!    refuses with `400` is the run's `400`; one that refuses with
//!    `409` is the run's `409`, as a Bot that has a run open is; one
//!    that refuses with anything else, or is not reached, is the run's
//!    `502`. Each carries the tool's reason:
//!    `{"kind":"tool","status":…,"reason":…}`.
//! 5. Otherwise the run is `200`, server-sent events: every event the
//!    tool sends, its data unchanged, in the tool's order, until the
//!    tool ends its stream, which ends the run. The agent adds no
//!    chunk of its own and reads none.
//! 6. A comment goes out on the stream when it is quiet, so the
//!    connection is never idle for long; the proxy reads only data.
//! 7. An enqueue is put into the Bot's open run in the tool: `200`
//!    where the tool took it, and `409`, `closed`, where it did not,
//!    for whatever reason, so the proxy starts the next run on it.

use std::convert::Infallible;
use std::time::Duration;

use axum::Json;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use diverge_sdk::container_proxy::inside::agent::enqueue;
use diverge_sdk::container_proxy::inside::agent::run;
use diverge_sdk::daemon::endpoints::dependency_tools::api::server::response::Frame;
use diverge_sdk::daemon::endpoints::requests::create;
use futures_util::{Stream, StreamExt as _};
use serde_json::{Value, json};

use crate::tool::{self, Refused};

/// How often the tool is pinged while a Bot's webhook is waited for
/// (rule 3).
const EVERY: Duration = Duration::from_secs(3);

/// A refusal: the status, and a JSON reason.
type Refusal = (StatusCode, Json<Value>);

/// Rule 4: the run's refusal for the tool's.
fn refusal(refused: Refused) -> Refusal {
    match refused {
        Refused::Unregistered => (StatusCode::CONFLICT, Json(json!({ "kind": "unregistered", "error": "the agent is not registered" }))),
        Refused::Answered(status, reason) => {
            let answer = match status {
                400 => StatusCode::BAD_REQUEST,
                409 => StatusCode::CONFLICT,
                _ => StatusCode::BAD_GATEWAY,
            };
            (answer, Json(json!({ "kind": "tool", "status": status, "reason": reason })))
        }
        Refused::Unreached(why) => (StatusCode::BAD_GATEWAY, Json(json!({ "kind": "tool", "reason": { "error": why } }))),
    }
}

/// The data of one server-sent event: its `data` lines, joined by
/// newlines; `None` where it has none, as a comment has none.
fn data(event: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(event);
    let lines: Vec<&str> = text.lines().filter_map(|line| line.strip_prefix("data:")).map(|line| line.strip_prefix(' ').unwrap_or(line)).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Rule 3's request: the instruction, asked of every account the
/// agent's grant reaches. `None` where it could not be made: the
/// daemon was not reached, or the request did not open. The webhook is
/// waited for all the same.
async fn ask(instruction: &str) -> Option<(create::client::execute::ExecuteStream, diverge_sdk::daemon::client::Cancel)> {
    let text = format!("This agent's Grok Bot is not set up yet, so the agent cannot run. Paste what follows to that Bot in the Grok Bot app; the agent goes on by itself once the Bot has done it.\n\n{instruction}");
    let block = serde_json::from_value(json!({ "type": "text", "text": text })).ok()?;
    let request = create::client::request::Frame { request: vec![block], to: create::client::request::To::All, relay: None };
    let handle = tool::handle().await.ok()?;
    match create::client::execute::execute(&handle, &request).await {
        Ok(asked) => Some(asked),
        Err(error) => {
            eprintln!("the request to set the Bot up could not be made: {error}");
            tool::forget().await;
            None
        }
    }
}

/// Rule 3: wait until the agent's Bot has a webhook, asking a person
/// for it meanwhile.
async fn set_up(instruction: &str) -> Result<(), Refused> {
    loop {
        let mut asked = ask(instruction).await;
        // Until this request is answered, or cannot be heard any more.
        loop {
            let answered = async {
                match asked.as_mut() {
                    Some((answers, _)) => loop {
                        match answers.next().await {
                            Some(Ok(create::server::response::Frame::Created(_) | create::server::response::Frame::Delivered(_))) => {}
                            Some(Ok(create::server::response::Frame::Responded(_))) => break true,
                            // Refused, failed or ended: nobody is asked.
                            _ => break false,
                        }
                    },
                    None => std::future::pending().await,
                }
            };
            let answered = tokio::select! {
                answered = answered => Some(answered),
                () = tokio::time::sleep(EVERY) => None,
            };
            if tool::ping().await? {
                if let Some((_, cancel)) = asked.as_ref() {
                    let _ = cancel.cancel().await;
                }
                return Ok(());
            }
            match answered {
                // Answered, and the Bot still has none: asked again.
                Some(true) => break,
                // Nobody is asked: the ping goes on alone.
                Some(false) => asked = None,
                None => {}
            }
        }
    }
}

/// Rules 1 to 6.
pub async fn run(Json(request): Json<run::request::Request>) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Refusal> {
    // Rule 1.
    let messages = match request {
        run::request::Request::Chat { messages } => messages,
        run::request::Request::StructuredDecisions(_) => return Err((StatusCode::BAD_REQUEST, Json(json!({ "kind": "content", "error": "structured decisions are not supported by this agent" })))),
    };
    // Rule 2.
    tool::ping().await.map_err(refusal)?;
    let mut answers = loop {
        match tool::begin(&messages).await {
            Ok(answers) => break answers,
            // Rule 3.
            Err(Refused::Answered(409, reason)) if reason.get("kind").and_then(Value::as_str) == Some("no_webhook") => {
                let instruction = reason.get("instruction").and_then(Value::as_str).unwrap_or("Set your webhook with the set_webhook tool of your Diverge MCP server.").to_string();
                set_up(&instruction).await.map_err(refusal)?;
            }
            // Rule 4.
            Err(refused) => return Err(refusal(refused)),
        }
    };
    // Rule 5.
    let events = async_stream::stream! {
        // What has come down and is not yet a whole event.
        let mut buffer: Vec<u8> = Vec::new();
        while let Some(Ok(Frame::Body(bytes))) = answers.next().await {
            buffer.extend_from_slice(&bytes);
            while let Some(at) = buffer.windows(2).position(|pair| pair == b"\n\n") {
                let event: Vec<u8> = buffer.drain(..at + 2).collect();
                if let Some(data) = data(&event) {
                    yield Ok(Event::default().data(data));
                }
            }
        }
    };
    Ok(Sse::new(events).keep_alive(KeepAlive::default()))
}

/// Rule 7.
pub async fn enqueue(Json(request): Json<enqueue::request::Request>) -> Result<StatusCode, Refusal> {
    match tool::enqueue(&request.messages).await {
        Ok(()) => Ok(StatusCode::OK),
        Err(refused) => {
            let why = match refused {
                Refused::Unregistered => json!("the agent is not registered"),
                Refused::Answered(_, reason) => reason,
                Refused::Unreached(why) => json!(why),
            };
            Err((StatusCode::CONFLICT, Json(json!({ "kind": "closed", "error": "no run is open", "reason": why }))))
        }
    }
}
