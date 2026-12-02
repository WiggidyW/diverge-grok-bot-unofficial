//! The tool, as the agent reaches it: requests on the tool's API,
//! through the daemon.
//!
//! The tool is the agent's dependency tool, a container beside it and
//! shared with every agent of the same account, where Grok Bot is
//! reached. The rules:
//!
//! 1. Every request is a `POST` with a JSON body. Whose it is, is the
//!    tool's to know: the daemon attests the agent on each, and the
//!    agent's Bot is the one of its template.
//! 2. The ping is `POST` [`PING`], with an empty object. The tool
//!    looks again at which Bots it serves, so an agent made since is
//!    known to it. It is sent once in the agent's life, as early as
//!    it can be answered ([`pinged`]), and never again.
//! 3. [`begin`] is `POST` [`RUN`], the Bot's name and the run's
//!    messages: `{"bot_name":…,"messages":[{"key":…,"content":[…]}]}`.
//!    It opens the Bot's run, and the tool answers `200` with
//!    server-sent events for as long as the run lasts.
//! 4. [`enqueue`] is `POST` [`ENQUEUE`], with a body of the same
//!    shape. It puts messages into the Bot's open run.
//! 5. An answer that is not `200` is a refusal: its status, and its
//!    JSON reason. Which an answer is, is known before the caller is
//!    answered. A tool that cannot be reached at all is a refusal too,
//!    with why.

use std::sync::OnceLock;
use std::time::Duration;

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::container_proxy::inside::agent::run::request::Message;
use diverge_sdk::daemon::endpoints::dependency_tools::api;
use diverge_sdk::daemon::endpoints::dependency_tools::api::server::response::Frame;
use diverge_sdk::shared::containers::api::request::Head;
use diverge_sdk::wire::client::handle::Handle;
use futures_util::StreamExt as _;
use serde_json::{Value, json};
use tokio::sync::{Mutex, OnceCell};

use crate::register;

/// The path of the tool's ping (rule 2).
const PING: &str = "/api/ping";
/// The path of the tool's run (rule 3).
const RUN: &str = "/api/run";
/// The path messages are put into a run at (rule 4).
const ENQUEUE: &str = "/api/enqueue";

/// The most of an answer's body that is read whole.
const REASON: usize = 64 * 1024;

/// The proxy beside the program, which the daemon is dialled through.
fn client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(Client::new)
}

/// The connection to the daemon: dialled on first use, kept, and
/// dialled again when a request finds it gone.
static HANDLE: Mutex<Option<Handle>> = Mutex::const_new(None);

/// Why a request was not answered `200` (rule 5).
#[derive(Debug)]
pub enum Refused {
    /// The agent is not registered, so it has no tool yet.
    Unregistered,
    /// The tool answered, and not with `200`: its status, and its
    /// reason.
    Answered(u16, Value),
    /// The tool was not reached, with why.
    Unreached(String),
}

/// The connection held, or a new one dialled.
pub async fn handle() -> Result<Handle, String> {
    let mut held = HANDLE.lock().await;
    if let Some(handle) = held.as_ref() {
        return Ok(handle.clone());
    }
    let handle = client().daemon().await.map_err(|error| error.to_string())?;
    *held = Some(handle.clone());
    Ok(handle)
}

/// Forget the held connection, so the next request dials again.
pub async fn forget() {
    *HANDLE.lock().await = None;
}

/// Rules 1 and 5: one request at `path` with `body`, and the stream
/// the rest of its `200` answer comes down.
async fn post(path: &str, body: Vec<u8>) -> Result<api::client::execute::ExecuteStream, Refused> {
    let Some(dependency) = register::tool() else {
        return Err(Refused::Unregistered);
    };
    let handle = handle().await.map_err(Refused::Unreached)?;
    let request = api::client::request::Frame {
        dependency: dependency.clone(),
        head: Head {
            method: "POST".to_string(),
            path: path.to_string(),
            headers: vec![("content-type".to_string(), "application/json".to_string()), ("content-length".to_string(), body.len().to_string())],
        },
        relay: None,
    };
    let (mut answers, way) = match api::client::execute::execute(&handle, &request).await {
        Ok(opened) => opened,
        Err(error) => {
            // The next request dials again.
            forget().await;
            return Err(Refused::Unreached(error.to_string()));
        }
    };
    if way.body(&body).await.is_err() || way.end().await.is_err() {
        forget().await;
        return Err(Refused::Unreached("the connection to the daemon was lost".to_string()));
    }
    match answers.next().await {
        Some(Ok(Frame::Head(head))) if head.status == 200 => Ok(answers),
        Some(Ok(Frame::Head(head))) => Err(Refused::Answered(head.status, whole(&mut answers).await)),
        Some(Ok(Frame::NotFound)) => Err(Refused::Unreached("the daemon finds no tool of this agent's".to_string())),
        Some(Ok(Frame::Forbidden)) => Err(Refused::Unreached("the agent may not reach its tool".to_string())),
        Some(Ok(Frame::NoApi)) => Err(Refused::Unreached("the tool's image declares no API".to_string())),
        Some(Ok(Frame::Error(error))) => Err(Refused::Unreached(error.0.to_string())),
        Some(Ok(Frame::Body(_))) => Err(Refused::Unreached("the tool answered a body before a head".to_string())),
        Some(Err(error)) => Err(Refused::Unreached(error.to_string())),
        None => Err(Refused::Unreached("the tool did not answer".to_string())),
    }
}

/// An answer's body, whole: the JSON it is, or, where it is not JSON,
/// its text under `error`.
async fn whole(answers: &mut api::client::execute::ExecuteStream) -> Value {
    let mut body: Vec<u8> = Vec::new();
    while let Some(Ok(Frame::Body(bytes))) = answers.next().await {
        body.extend_from_slice(&bytes);
        if body.len() > REASON {
            break;
        }
    }
    serde_json::from_slice(&body).unwrap_or_else(|_| json!({ "error": String::from_utf8_lossy(&body) }))
}

/// A turn's body (rules 3 and 4), or the refusal an agent with no
/// registration is.
fn turn(messages: &[Message]) -> Result<Vec<u8>, Refused> {
    let Some(bot_name) = register::bot_name() else {
        return Err(Refused::Unregistered);
    };
    Ok(json!({ "bot_name": bot_name, "messages": messages }).to_string().into_bytes())
}

/// The one ping, once it has been answered.
static PINGED: OnceCell<()> = OnceCell::const_new();

/// Rule 2: the agent's one ping, sent, and waited for by whoever asks.
/// It is started right after the registration, and a run waits on it.
///
/// **It cannot be answered at once.** The agent declares its tool in
/// its registration's answer, so the tool exists only once the daemon
/// has read that; the daemon then deploys the tool and waits for it,
/// and only when the agent's own start is over does it take a request
/// from the agent as an agent's. Until then it answers every one with
/// an error, at once, and holds none. So the ping is sent again, a
/// little later each time up to [`SLOWEST`], until the tool answers
/// it. After that moment a tool that is down is started for a request
/// and the request held, which is what makes the first answer the
/// earliest there can be.
///
/// An answer of the tool's own ends it, whatever it says, a refusal
/// among them: the tool has looked. Only its `503`, which states that
/// the look itself failed, is asked again.
pub async fn pinged() {
    PINGED
        .get_or_init(|| async {
            let mut wait = Duration::from_millis(250);
            loop {
                match post(PING, b"{}".to_vec()).await {
                    Ok(mut answers) => {
                        whole(&mut answers).await;
                        return;
                    }
                    Err(Refused::Answered(status, _)) if status != 503 => return,
                    Err(_) => {}
                }
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(SLOWEST);
            }
        })
        .await;
}

/// The longest the ping waits before it is sent again.
const SLOWEST: Duration = Duration::from_secs(5);

/// Rule 3: the run opened on `messages`, and the stream its events
/// come down.
pub async fn begin(messages: &[Message]) -> Result<api::client::execute::ExecuteStream, Refused> {
    post(RUN, turn(messages)?).await
}

/// Rule 4: `messages` put into the Bot's open run.
pub async fn enqueue(messages: &[Message]) -> Result<(), Refused> {
    let mut answers = post(ENQUEUE, turn(messages)?).await?;
    // The answer has no body worth reading; it is read to its end, so
    // the request is whole.
    while answers.next().await.is_some() {}
    Ok(())
}
