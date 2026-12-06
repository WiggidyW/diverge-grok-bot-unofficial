//! `POST /run` and `POST /enqueue`: a run is one run of the agent's
//! Bot in the tool, and an enqueue a message put into it.
//!
//! The rules:
//!
//! 1. A run that is not a chat run is `400`, `content`. A run before
//!    the registration is `409`, `unregistered`.
//! 2. A run waits at the agent's gate ([`setup`](crate::setup)), which
//!    is open once the agent's Bot has a webhook. Until then the run
//!    is held, and not refused: the gate asks for the Bot to be set
//!    up, and opens by itself when it is. Then the Bot's run is opened
//!    in the tool, on the run's messages.
//! 3. A run the tool refuses for want of a webhook, the gate being
//!    open, found the webhook gone since: the gate is closed, and the
//!    run waits at it again.
//! 4. The tool's answer is had before the run is answered. A tool that
//!    refuses with `400` is the run's `400`; one that refuses with
//!    `409` is the run's `409`, as a Bot that has a run open is; one
//!    that refuses with anything else, or is not reached, is the run's
//!    `502`. Each carries the tool's reason:
//!    `{"kind":"tool","status":…,"reason":…}`.
//! 5. Otherwise the run is `200`, server-sent events. Each event of
//!    the tool's is one item of what it sees of the Bot, and is
//!    emitted as the chunks it is ([`convert`](crate::convert)), in
//!    the tool's order, until the tool ends its stream, which ends the
//!    run.
//! 6. A comment goes out on the stream when it is quiet, so the
//!    connection is never idle for long; the proxy reads only data.
//! 7. An enqueue is put into the Bot's open run in the tool, and is
//!    answered as the tool answers it: `200` where the tool took it,
//!    and `409`, `closed`, where it did not, for whatever reason, so
//!    the proxy starts the next run on it, and that run says why. The
//!    agent's run and the tool's are one: the agent decides nothing of
//!    its own about whether a run is open.
//! 8. An `error` of the tool's is held. Where anything follows it, it
//!    is emitted before that, not fatal. Where the tool's stream ends
//!    with nothing after it, it is emitted fatal.
//! 9. An `approval` of the tool's is a request, kept standing until it
//!    is decided or the run ends ([`approvals`](crate::approvals)).

use std::convert::Infallible;

use axum::Json;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use diverge_sdk::container_proxy::inside::agent::enqueue;
use diverge_sdk::container_proxy::inside::agent::run;
use diverge_sdk::daemon::endpoints::dependency_tools::api::server::response::Frame;
use futures_util::{Stream, StreamExt as _};
use serde_json::{Value, json};

use crate::approvals::Approvals;
use crate::convert::{self, Converted};
use crate::setup;
use crate::tool::{self, Refused};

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

/// One chunk, as the event it is sent as.
fn chunk(chunk: &diverge_sdk::provider::endpoints::containers::agents::run::server::response::AgenticLoopChunk) -> Result<Event, Infallible> {
    Ok(Event::default().data(serde_json::to_string(chunk).unwrap_or_default()))
}

/// Rules 1 to 6, 8 and 9.
pub async fn run(Json(request): Json<run::request::Request>) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Refusal> {
    // Rule 1.
    let messages = match request {
        run::request::Request::Chat { messages } => messages,
        run::request::Request::StructuredDecisions(_) => return Err((StatusCode::BAD_REQUEST, Json(json!({ "kind": "content", "error": "structured decisions are not supported by this agent" })))),
        run::request::Request::Autonomous => return Err((StatusCode::BAD_REQUEST, Json(json!({ "kind": "autonomous", "error": "this agent never asks for a run of its own" })))),
    };
    let mut answers = loop {
        // Rule 2.
        setup::ready().await;
        match tool::begin(&messages).await {
            Ok(answers) => break answers,
            // Rule 3.
            Err(Refused::Answered(409, reason)) if reason.get("kind").and_then(Value::as_str) == Some("no_webhook") => setup::lost(),
            // Rule 4.
            Err(refused) => return Err(refusal(refused)),
        }
    };
    // Rule 5.
    let events = async_stream::stream! {
        // What has come down and is not yet a whole event.
        let mut buffer: Vec<u8> = Vec::new();
        // Rule 8: an error of the tool's, not yet followed.
        let mut held = convert::Held::default();
        // Rule 9: withdrawn, every one, when the run ends.
        let mut approvals = Approvals::default();
        while let Some(Ok(Frame::Body(bytes))) = answers.next().await {
            buffer.extend_from_slice(&bytes);
            while let Some(at) = buffer.windows(2).position(|pair| pair == b"\n\n") {
                let event: Vec<u8> = buffer.drain(..at + 2).collect();
                let Some(data) = data(&event) else { continue };
                // Rule 8: something follows it.
                if let Some(error) = held.followed() {
                    yield chunk(&error);
                }
                match convert::convert(&data) {
                    Converted::Chunks(chunks) => {
                        for made in &chunks {
                            yield chunk(made);
                        }
                    }
                    Converted::Approval(approval) => approvals.item(approval),
                    Converted::Error(error) => held.hold(error),
                }
            }
        }
        // Rule 8: nothing followed it.
        if let Some(error) = held.ended() {
            yield chunk(&error);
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
