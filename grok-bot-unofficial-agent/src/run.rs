//! `POST /run` and `POST /enqueue`: a run is one run of the agent's
//! Bot in the tool, and an enqueue a message put into it.
//!
//! The rules:
//!
//! 1. A structured decision is `400`, `content`. A chat run, and a run
//!    of the agent's own, are each one run of the agent's, and are the
//!    same but for the messages a chat run brings. A run while another
//!    is open is `409`, `busy`.
//! 2. A chat run waits at the agent's gate ([`setup`](crate::setup)),
//!    which is open once the agent's Bot has a webhook. Until then the
//!    run is held, and not refused: the gate asks for the Bot to be set
//!    up, and opens by itself when it is. Then its messages are put into
//!    the Bot ([`tool::enqueue`]). Where the gate fails, the run is
//!    `502`, with why.
//! 3. A chat run whose messages the tool refuses for want of a
//!    webhook, the gate being open, found the webhook gone since: the
//!    gate is closed, and the run waits at it again.
//! 4. The tool's answer is had before the run is answered. A tool that
//!    refuses with `400` is the run's `400`; one that refuses with
//!    `409` is the run's `409`; one that refuses with anything else, or
//!    is not reached, is the run's `502`. Each carries the tool's
//!    reason: `{"kind":"tool","status":…,"reason":…}`.
//! 5. Otherwise the run is `200`, server-sent events. Each item the
//!    tool says of the Bot ([`pump`](crate::pump)) is emitted as the
//!    chunks it is ([`convert`](crate::convert)), in the tool's order.
//! 6. The run ends at the first `idle`; at an `error`, emitted fatal;
//!    or when the tool's run ends, whichever is first. A tool's run that
//!    failed is an `error` too.
//! 7. A comment goes out on the stream when it is quiet, so the
//!    connection is never idle for long; the proxy reads only data.
//! 8. An enqueue is put into the Bot, and is answered as the tool
//!    answers it: `200` where the tool took it, and `409`, `closed`,
//!    where it did not, for whatever reason, so the proxy starts the
//!    next run on it, and that run says why.

use std::convert::Infallible;

use axum::Json;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use diverge_sdk::container_proxy::inside::agent::enqueue;
use diverge_sdk::container_proxy::inside::agent::run;
use futures_util::Stream;
use serde_json::{Value, json};

use crate::convert::{self, Converted};
use crate::pump::{self, Handed};
use crate::setup;
use crate::tool::{self, Refused};

/// A refusal: the status, and a JSON reason.
type Refusal = (StatusCode, Json<Value>);

/// Rules 2 and 4: the run's refusal where its tool cannot be used.
fn failed(why: String) -> Refusal {
    (StatusCode::BAD_GATEWAY, Json(json!({ "kind": "tool", "reason": { "error": why } })))
}

/// Rule 4: the run's refusal for the tool's.
fn refusal(refused: Refused) -> Refusal {
    match refused {
        Refused::Unregistered => (StatusCode::CONFLICT, Json(json!({ "kind": "unregistered", "error": refused.why() }))),
        Refused::Answered(status, reason) => {
            let answer = match status {
                400 => StatusCode::BAD_REQUEST,
                409 => StatusCode::CONFLICT,
                _ => StatusCode::BAD_GATEWAY,
            };
            (answer, Json(json!({ "kind": "tool", "status": status, "reason": reason })))
        }
        Refused::Final(why) | Refused::Undecided(why) | Refused::Unsent(why) | Refused::Lost(why) => failed(why),
    }
}

/// One chunk, as the event it is sent as.
fn chunk(chunk: &diverge_sdk::provider::endpoints::containers::agents::run::server::response::AgenticLoopChunk) -> Result<Event, Infallible> {
    Ok(Event::default().data(serde_json::to_string(chunk).unwrap_or_default()))
}

/// Rules 1 to 7.
pub async fn run(Json(request): Json<run::request::Request>) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Refusal> {
    let busy = || (StatusCode::CONFLICT, Json(json!({ "kind": "busy", "error": "a run is open" })));
    // Rule 1.
    let mut handed = match request {
        run::request::Request::Chat { messages } => loop {
            // Rule 2.
            setup::ready().await.map_err(failed)?;
            let Some(mut handed) = pump::begin(false).await else { return Err(busy()) };
            // Closed since: what closed it may have gone by before this
            // run was there to be told.
            if !setup::open() {
                continue;
            }
            match tool::enqueue(&messages).await {
                Ok(()) => {
                    handed.posted();
                    break handed;
                }
                // Rule 3.
                Err(Refused::Answered(409, reason)) if reason.get("kind").and_then(Value::as_str) == Some("no_webhook") => setup::lost(),
                // Rule 4.
                Err(refused) => return Err(refusal(refused)),
            }
        },
        run::request::Request::Autonomous => pump::begin(true).await.ok_or_else(busy)?,
        run::request::Request::StructuredDecisions(_) => return Err((StatusCode::BAD_REQUEST, Json(json!({ "kind": "content", "error": "structured decisions are not supported by this agent" })))),
    };
    // Rule 5.
    let events = async_stream::stream! {
        while let Some(next) = handed.next().await {
            let converted = match next {
                Handed::Item(converted) => converted,
                // Rule 6.
                Handed::Ended(None) => break,
                Handed::Ended(Some(why)) => Converted::Error(json!({ "kind": "error", "value": { "kind": "tool", "message": why } })),
            };
            match converted {
                Converted::Chunks(chunks) => {
                    for made in &chunks {
                        yield chunk(made);
                    }
                }
                // Rule 6.
                Converted::Error(error) => {
                    yield chunk(&convert::notification(error, true));
                    break;
                }
                Converted::Idle => break,
                Converted::Approval(_) => {}
            }
        }
        // Rule 6: over, so that the next run may begin at once, and what
        // it did not read is held again.
        drop(handed);
    };
    Ok(Sse::new(events).keep_alive(KeepAlive::default()))
}

/// Rule 8.
pub async fn enqueue(Json(request): Json<enqueue::request::Request>) -> Result<StatusCode, Refusal> {
    let messages = match request {
        enqueue::request::Request::Chat { messages } => messages,
        enqueue::request::Request::StructuredDecisions(_) => return Err((StatusCode::BAD_REQUEST, Json(json!({ "kind": "content", "error": "this agent takes no structured decisions" })))),
    };
    match tool::enqueue(&messages).await {
        Ok(()) => Ok(StatusCode::OK),
        Err(refused) => {
            let why = match refused {
                Refused::Answered(_, reason) => reason,
                refused => json!(refused.why()),
            };
            Err((StatusCode::CONFLICT, Json(json!({ "kind": "closed", "error": "no run is open", "reason": why }))))
        }
    }
}
