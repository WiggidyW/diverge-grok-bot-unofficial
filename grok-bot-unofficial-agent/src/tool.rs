//! The tool, as the agent reaches it: requests on the tool's API,
//! through the civilization.
//!
//! The tool is the one the agent's `grok_bot_tool` argument names, a
//! container beside it and shared with every agent of the same Grok Bot
//! account, where Grok Bot is reached. The rules:
//!
//! 1. Every request is a `POST` with a JSON body that names the agent's
//!    Bot, and has a justification. Which agent it is from, the
//!    civilization attests.
//! 2. [`setup`] is `POST` [`SETUP`]. The tool answers `200` with
//!    server-sent events: `{"webhook":false}` while the agent's Bot has
//!    no webhook, for as long as that is, and `{"webhook":true}` once it
//!    has one, at once where it has one already. The agent's gate holds
//!    it ([`setup`](crate::setup)).
//! 3. [`begin`] is `POST` [`RUN`], with for how many seconds the Bot is
//!    idle before the tool says it is, [`TIMEOUT`]. It opens the Bot's
//!    run, and the tool answers `200` with server-sent events for as
//!    long as the run lasts, each one item of what it sees of the Bot.
//! 4. [`enqueue`] is `POST` [`ENQUEUE`], with the messages. It puts
//!    messages into the Bot. One that was never sent, or that the
//!    authorizer gave no answer about, is asked once more; no other is.
//! 5. An answer that is not `200` is a refusal: its status, and its
//!    JSON reason. Which an answer is, is known before the caller is
//!    answered. A tool that was not reached is a refusal too, with why:
//!    see [`Refused`].

use diverge_sdk::civilization::endpoints::tools::api;
use diverge_sdk::civilization::endpoints::tools::api::server::response::Frame;
use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::container_proxy::inside::agent::run::request::Message;
use diverge_sdk::shared::containers::api::request::Head;
use diverge_sdk::wire::client::handle::Handle;
use futures_util::StreamExt as _;
use serde_json::{Value, json};
use tokio::sync::{Mutex, OnceCell};

use crate::register;

/// The path a Bot's setting up is waited for at (rule 2).
const SETUP: &str = "/api/setup";
/// The path of the tool's run (rule 3).
const RUN: &str = "/api/watch";
/// The path messages are put into the Bot at (rule 4).
const ENQUEUE: &str = "/api/enqueue";

/// For how many seconds the Bot is idle before the tool says it is
/// (rule 3): the least the tool takes.
const TIMEOUT: u64 = 10;

/// The most of an answer's body that is read whole.
const REASON: usize = 64 * 1024;

/// The proxy beside the program, which the civilization is dialled through.
pub async fn client() -> &'static Client {
    static CLIENT: OnceCell<Client> = OnceCell::const_new();
    CLIENT.get_or_init(|| async { Client::new() }).await
}

/// The connection to the civilization: dialled on first use, kept, and
/// dialled again when a request finds it gone.
static HANDLE: Mutex<Option<Handle>> = Mutex::const_new(None);

/// Why a request was not answered `200` (rule 5).
#[derive(Debug, Clone, PartialEq)]
pub enum Refused {
    /// The agent is not registered, so it has no tool yet.
    Unregistered,
    /// The tool answered, and not with `200`: its status, and its
    /// reason.
    Answered(u16, Value),
    /// The civilization refused it, for good: the authorizer said no, or
    /// there is no such tool. The same request is not made again by
    /// itself.
    Final(String),
    /// The authorizer gave no answer. Nothing was sent to the tool.
    Undecided(String),
    /// Nothing was sent: the civilization was not reached.
    Unsent(String),
    /// It was sent, and no answer came whole.
    Lost(String),
}

impl Refused {
    /// Why, as text.
    pub fn why(&self) -> String {
        match self {
            Refused::Unregistered => "the agent is not registered".to_string(),
            Refused::Answered(status, reason) => match reason.get("error").and_then(Value::as_str) {
                Some(error) => error.to_string(),
                None => format!("the tool answered {status}: {reason}"),
            },
            Refused::Final(why) | Refused::Undecided(why) | Refused::Unsent(why) | Refused::Lost(why) => why.clone(),
        }
    }
}

/// The connection held, or a new one dialled.
pub async fn handle() -> Result<Handle, String> {
    let mut held = HANDLE.lock().await;
    if let Some(handle) = held.as_ref() {
        return Ok(handle.clone());
    }
    let handle = client().await.civilization().await.map_err(|error| error.to_string())?;
    *held = Some(handle.clone());
    Ok(handle)
}

/// Forget the held connection, so the next request dials again.
pub async fn forget() {
    *HANDLE.lock().await = None;
}

/// What the civilization answered in place of the tool's head, as why
/// the request failed; `None` for a head or a piece of a body.
fn refused(frame: Frame) -> Option<Refused> {
    Some(match frame {
        Frame::NotFound => Refused::Final("the civilization has no tool made from the template the agent's `grok_bot_tool` argument names: list that template in the agent template's `tools`, or attach the tool to the agent".to_string()),
        Frame::Unauthorized => Refused::Final("the agent is not authorized to use its Grok Bot tool".to_string()),
        Frame::UnauthorizedWithMessage(message) => Refused::Final(format!("the agent is not authorized to use its Grok Bot tool: {message}")),
        Frame::UnauthorizedWithError(error) => Refused::Undecided(format!("whether the agent is authorized to use its Grok Bot tool could not be decided: {}", error.0)),
        Frame::NoApi => Refused::Final("the tool the agent's `grok_bot_tool` argument names has no API, so it is no Grok Bot tool".to_string()),
        Frame::Error(error) => Refused::Lost(error.0.to_string()),
        Frame::Head(_) | Frame::Body(_) => return None,
    })
}

/// Rules 1 and 5: one request at `path` with `body`, for the reason
/// `justification` gives, and the stream the rest of its `200` answer
/// comes down.
async fn post(path: &str, body: &Value, justification: String) -> Result<api::client::execute::ExecuteStream, Refused> {
    let Some(tool) = register::tool() else {
        return Err(Refused::Unregistered);
    };
    let body = body.to_string().into_bytes();
    let handle = handle().await.map_err(Refused::Unsent)?;
    let request = api::client::request::Frame {
        justification: Some(justification),
        tool,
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
            return Err(Refused::Unsent(error.to_string()));
        }
    };
    // A body that does not go out whole is no failure of its own: a
    // request refused is over at once, and its answer says so.
    if way.body(&body).await.is_ok() {
        let _ = way.end().await;
    }
    match answers.next().await {
        Some(Ok(Frame::Head(head))) if head.status == 200 => Ok(answers),
        Some(Ok(Frame::Head(head))) => Err(Refused::Answered(head.status, whole(&mut answers).await)),
        Some(Ok(frame)) => Err(refused(frame).unwrap_or_else(|| Refused::Lost("the tool answered a body before a head".to_string()))),
        Some(Err(error)) => {
            forget().await;
            Err(Refused::Lost(error.to_string()))
        }
        None => {
            forget().await;
            Err(Refused::Lost("the tool did not answer".to_string()))
        }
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

/// Server-sent events as they come down, a piece at a time.
#[derive(Default)]
struct Buffer(Vec<u8>);

impl Buffer {
    /// The data of the next event that is whole; one with none, as a
    /// comment has none, is passed over.
    fn next(&mut self) -> Option<String> {
        while let Some(at) = self.0.windows(2).position(|pair| pair == b"\n\n") {
            let event: Vec<u8> = self.0.drain(..at + 2).collect();
            let text = String::from_utf8_lossy(&event);
            let lines: Vec<&str> = text.lines().filter_map(|line| line.strip_prefix("data:")).map(|line| line.strip_prefix(' ').unwrap_or(line)).collect();
            if !lines.is_empty() {
                return Some(lines.join("\n"));
            }
        }
        None
    }
}

/// An answer of server-sent events (rules 2 and 3).
pub struct Events {
    answers: api::client::execute::ExecuteStream,
    buffer: Buffer,
}

impl Events {
    fn new(answers: api::client::execute::ExecuteStream) -> Events {
        Events { answers, buffer: Buffer::default() }
    }

    /// The data of the next event; `None` once the answer is over. What
    /// has come and is not yet a whole event is kept, so this may be
    /// let go of and called again.
    pub async fn next(&mut self) -> Option<String> {
        loop {
            if let Some(data) = self.buffer.next() {
                return Some(data);
            }
            let Some(Ok(Frame::Body(bytes))) = self.answers.next().await else { return None };
            self.buffer.0.extend_from_slice(&bytes);
        }
    }
}

/// The name of the agent's Bot, or the refusal an agent with no
/// registration is.
fn bot_name() -> Result<&'static str, Refused> {
    register::bot_name().ok_or(Refused::Unregistered)
}

/// Rule 2.
pub async fn setup() -> Result<Events, Refused> {
    let bot = bot_name()?;
    post(SETUP, &json!({ "bot_name": bot }), format!("To wait for the Grok Bot `{bot}` to be set up.")).await.map(Events::new)
}

/// Rule 3: the Bot's run opened, and the stream its events come down.
pub async fn begin() -> Result<Events, Refused> {
    let bot = bot_name()?;
    post(RUN, &json!({ "bot_name": bot, "timeout": TIMEOUT }), format!("To watch the Grok Bot `{bot}`.")).await.map(Events::new)
}

/// Rule 4: `messages` put into the Bot.
pub async fn enqueue(messages: &[Message]) -> Result<(), Refused> {
    let bot = bot_name()?;
    let body = json!({ "bot_name": bot, "messages": messages });
    let ask = || post(ENQUEUE, &body, format!("To send a message to the Grok Bot `{bot}`."));
    let mut answers = match ask().await {
        Err(Refused::Unsent(_) | Refused::Undecided(_)) => ask().await?,
        answered => answered?,
    };
    // The answer has no body worth reading; it is read to its end, so
    // the request is whole.
    while answers.next().await.is_some() {}
    Ok(())
}

#[cfg(test)]
mod tests {
    use diverge_sdk::shared::error::Error;

    use super::*;

    #[test]
    fn a_refusal_is_final_and_no_answer_is_not() {
        let Some(Refused::Final(why)) = refused(Frame::UnauthorizedWithMessage("ask Ronald".to_string())) else { panic!("not final") };
        assert!(why.ends_with(": ask Ronald"), "{why}");
        assert!(matches!(refused(Frame::Unauthorized), Some(Refused::Final(_))));
        assert!(matches!(refused(Frame::NotFound), Some(Refused::Final(_))));
        assert!(matches!(refused(Frame::UnauthorizedWithError(Error("it did not start".into()))), Some(Refused::Undecided(_))));
    }

    #[test]
    fn events_come_whole_however_they_are_cut() {
        let mut buffer = Buffer::default();
        let mut got = Vec::new();
        for piece in [": kept\n", "\ndata: {\"a\"", ":1}\n\ndata: b\ndata: c\n\nda", "ta:d\n\n"] {
            buffer.0.extend_from_slice(piece.as_bytes());
            while let Some(data) = buffer.next() {
                got.push(data);
            }
        }
        assert_eq!(got, ["{\"a\":1}", "b\nc", "d"]);
    }
}
