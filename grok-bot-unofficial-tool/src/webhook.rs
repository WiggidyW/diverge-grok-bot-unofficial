//! The one official way into a Grok Bot from outside: a routine's
//! webhook.
//!
//! The rules, as the Grok Bot documentation states them:
//!
//! 1. The call is a `POST` to the routine's address with
//!    `Authorization: Bearer <key>` and a JSON body.
//! 2. `200` states that the call was accepted and a run started. It
//!    does not state that the Bot finished, and it carries no reply.
//! 3. Any other status states that no run started.
//!
//! The Bot receives the body together with the routine's own
//! instruction. Nothing comes back by this route: the Bot's answer
//! appears in the Grok Bot app.

use serde_json::json;
use tokio::sync::OnceCell;

/// How long the webhook is given to answer.
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The one HTTP client, made on first use.
async fn client() -> &'static reqwest::Client {
    static CLIENT: OnceCell<reqwest::Client> = OnceCell::const_new();
    CLIENT.get_or_init(|| async { reqwest::Client::new() }).await
}

/// Why a delivery did not happen. No variant carries the address or
/// the key.
#[derive(Debug)]
pub enum Refused {
    /// The call could not be made at all.
    Unreachable(&'static str),
    /// The webhook answered, and not with `200`: no run started.
    Status(u16),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Unreachable(why) => write!(f, "the webhook could not be reached: {why}"),
            Refused::Status(status) => write!(f, "the webhook answered {status}: no run started"),
        }
    }
}

/// Hand `message` to the Bot (rules 1 to 3): `{"text": <message>}`,
/// at the webhook `url` and `key` name. The answer's `runUuid` is
/// returned where it has one: the vendor's id of the routine's run the
/// call started.
pub async fn deliver(url: &str, key: &str, message: &str) -> Result<Option<String>, Refused> {
    let answer = client().await.post(url).bearer_auth(key).timeout(TIMEOUT).json(&json!({ "text": message })).send().await.map_err(|error| {
        // The error's own text may quote the address, which is not
        // for a log: only its kind is kept.
        Refused::Unreachable(if error.is_timeout() {
            "timed out"
        } else if error.is_connect() {
            "no connection"
        } else {
            "the request failed"
        })
    })?;
    match answer.status().as_u16() {
        200 => Ok(answer.json::<serde_json::Value>().await.ok().and_then(|body| body.get("runUuid").and_then(|run| run.as_str().map(str::to_string)))),
        status => Err(Refused::Status(status)),
    }
}
