//! The gate: no run opens until the agent's Bot has a webhook.
//!
//! A Bot is reached through one routine's webhook, which the Bot sets
//! itself, in the tool, once someone has given it the instruction the
//! tool's frontend shows. Until then the agent cannot run. It does not
//! refuse a message for that: it holds it, asks for the Bot to be set
//! up, and goes on by itself when it is. The rules:
//!
//! 1. The gate is begun right after the registration, in the
//!    background, and every run waits on it ([`ready`]). The daemon
//!    holds what a container asks until its registration is done and
//!    its tool is up, so the first ping is simply answered late.
//! 2. The gate pings the tool ([`tool::ping`]), which has the tool
//!    look again at which Bots it serves, and says whether this
//!    agent's Bot has a webhook. With one, the gate is open, for good.
//! 3. With none, or where the tool refuses the ping, a request stands
//!    ([`request`](crate::request)): made of everyone, and so reaching
//!    whoever the agent's `requests` grants reach. Its text is one
//!    sentence and a link to the tool's frontend ([`text`]). It
//!    carries neither the instruction nor the Bot's key: the frontend
//!    has both.
//! 4. The tool is pinged again every [`EVERY`], whatever becomes of
//!    the request: a request may never be answered. Once the Bot has
//!    its webhook, the request is withdrawn.
//! 5. A request that someone answered, with the Bot still not set up,
//!    is made again at the next ping. One the daemon would not take,
//!    or that reached nobody, or was lost, is made again after
//!    [`LATER`].
//! 6. A ping that does not reach the tool changes nothing: it is sent
//!    again after [`EVERY`].
//! 7. A run that finds the webhook gone, after the gate opened, closes
//!    it ([`lost`]), and waits on it again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::register;
use crate::request::{self, Standing};
use crate::tool::{self, Refused};

/// How often the tool is pinged while the gate is closed (rule 4).
const EVERY: Duration = Duration::from_secs(3);

/// How long after a request that could not stand another is made
/// (rule 5).
const LATER: Duration = Duration::from_secs(30);

/// Whether the gate is open (rule 2).
static OPEN: AtomicBool = AtomicBool::new(false);

/// The one that is working the gate: any other waits for it.
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Rule 7: the gate, closed again.
pub fn lost() {
    OPEN.store(false, Ordering::SeqCst);
}

/// Rule 3: what the request says: where to go, and what to do there.
/// `refusal` is the tool's own reason, where it refused the ping.
fn text(bot: &str, frontend: Option<&str>, refusal: Option<&Value>) -> String {
    let place = match frontend {
        Some(frontend) => format!("[open the tool's frontend]({frontend})"),
        None => "open the tool's frontend".to_string(),
    };
    let mut text = format!("Set up the Grok Bot `{bot}`: {place}, create a Bot named `{bot}` if there is none, and paste it the instruction shown for it.");
    if let Some(refusal) = refusal {
        text.push_str(&format!("\n\nThe tool refused this agent: `{refusal}`"));
    }
    text
}

/// Rule 3: the request, made. `None` where it could not be.
async fn ask(refusal: Option<&Value>) -> Option<Standing> {
    request::ask(&text(register::bot_name().unwrap_or("(unnamed)"), request::frontend().as_deref(), refusal)).await
}

/// What a wait ended on.
enum Ended {
    /// [`EVERY`] passed.
    Time,
    /// Someone answered the request.
    Answered,
    /// The request stands no more, and nobody answered it: the daemon
    /// would not take it, it reached nobody, or it was lost.
    Over,
}

/// Rules 4 and 5: one wait between two pings. It ends after [`EVERY`],
/// or as soon as the request is over.
async fn wait(standing: &mut Option<Standing>) -> Ended {
    let heard = async {
        match standing.as_mut() {
            Some(standing) => match request::heard(standing).await {
                request::Ended::Answered => Ended::Answered,
                request::Ended::Over => Ended::Over,
            },
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        ended = heard => ended,
        () = tokio::time::sleep(EVERY) => Ended::Time,
    }
}

/// Rules 1 to 6: wait until the gate is open, working it where nobody
/// is.
pub async fn ready() {
    if OPEN.load(Ordering::SeqCst) {
        return;
    }
    let _one = ONE.lock().await;
    if OPEN.load(Ordering::SeqCst) {
        return;
    }
    let mut standing: Option<Standing> = None;
    // Rule 5: when a request may next be made.
    let mut from = Instant::now();
    loop {
        // Rule 2.
        let refusal = match tool::ping().await {
            Ok(true) => break,
            Ok(false) => None,
            Err(Refused::Answered(_, reason)) => Some(reason),
            // Rule 6.
            Err(Refused::Unreached(why)) => {
                eprintln!("the tool was not reached: {why}");
                match wait(&mut standing).await {
                    Ended::Time => {}
                    Ended::Answered => standing = None,
                    Ended::Over => {
                        standing = None;
                        from = Instant::now() + LATER;
                    }
                }
                continue;
            }
            Err(Refused::Unregistered) => {
                tokio::time::sleep(EVERY).await;
                continue;
            }
        };
        // Rule 3.
        if standing.is_none() && Instant::now() >= from {
            standing = ask(refusal.as_ref()).await;
            if standing.is_none() {
                from = Instant::now() + LATER;
            }
        }
        // Rules 4 and 5.
        match wait(&mut standing).await {
            Ended::Time => {}
            Ended::Answered => standing = None,
            Ended::Over => {
                standing = None;
                from = Instant::now() + LATER;
            }
        }
    }
    // Rule 4.
    if let Some(standing) = standing {
        request::withdraw(standing).await;
    }
    OPEN.store(true, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_one_sentence_and_a_link() {
        assert_eq!(
            text("John", Some("diverge://dependency-tools/abc/frontend"), None),
            "Set up the Grok Bot `John`: [open the tool's frontend](diverge://dependency-tools/abc/frontend), create a Bot named `John` if there is none, and paste it the instruction shown for it."
        );
        let refused = text("John", None, Some(&serde_json::json!({"kind": "bot_name_taken"})));
        assert!(refused.starts_with("Set up the Grok Bot `John`: open the tool's frontend, create"));
        assert!(refused.ends_with("The tool refused this agent: `{\"kind\":\"bot_name_taken\"}`"));
    }
}
