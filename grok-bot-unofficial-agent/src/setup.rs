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
//! 3. With none, or where the tool refuses the ping, a request stands:
//!    made of everyone, and so reaching whoever the agent's `requests`
//!    grants reach. Its text names the tool's frontend exactly, and
//!    where on it the Bot's instruction is ([`text`]). It carries
//!    neither the instruction nor the Bot's key: the frontend has
//!    both.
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

use diverge_sdk::daemon::endpoints::requests::create;
use futures_util::StreamExt as _;
use serde_json::{Value, json};

use crate::register;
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

/// A request that stands: its answers, and what it is withdrawn by.
type Standing = (create::client::execute::ExecuteStream, diverge_sdk::daemon::client::Cancel);

/// Rule 7: the gate, closed again.
pub fn lost() {
    OPEN.store(false, Ordering::SeqCst);
}

/// Rule 3: what the request says. `refusal` is the tool's own reason,
/// where it refused the ping.
fn text(refusal: Option<&Value>) -> String {
    let bot = register::bot_name().unwrap_or("(unnamed)");
    let account = register::account_name().unwrap_or("(unnamed)");
    let tool = register::tool().map(|tool| tool.template.as_str()).unwrap_or("(unknown)");
    let mut text = format!(
        "**The Grok Bot `{bot}` is not set up yet, so this agent is holding its messages.**\n\
         \n\
         To set it up, open this tool's frontend:\n\
         \n\
         - **Tool:** the dependency tool `grok-bot-unofficial-tool`, of the account `{account}`\n\
         - **Its reference:** `{{\"template\": \"{tool}\", \"owner\": \"template\"}}`. That id is shown beside the tool's name in the Diverge viewer.\n\
         - **Where:** the tool's **frontend** tab.\n\
         \n\
         On that page:\n\
         \n\
         1. If the Grok Bot app shown there is not signed in, sign in.\n\
         2. At the top right, under **Bots to set up**, find the card named `{bot}` and press **Copy**.\n\
         3. Paste what it copied to the Bot `{bot}`, in the Grok Bot app on the same page.\n\
         \n\
         The Bot then sets itself up. You do not need to answer this: the agent goes on by itself, and withdraws this, once it has."
    );
    if let Some(refusal) = refusal {
        text.push_str(&format!("\n\n**The tool refused this agent, and it cannot go on until that is put right:** `{refusal}`"));
    }
    text
}

/// Rule 3: the request, made. `None` where it could not be: the daemon
/// was not reached, or would not open it.
async fn ask(refusal: Option<&Value>) -> Option<Standing> {
    let block = serde_json::from_value(json!({ "type": "text", "text": text(refusal) })).ok()?;
    let request = create::client::request::Frame { request: vec![block], to: create::client::request::To::All, relay: None };
    let handle = tool::handle().await.ok()?;
    match create::client::execute::execute(&handle, &request).await {
        Ok(standing) => Some(standing),
        Err(error) => {
            eprintln!("the request to set the Bot up could not be made: {error}");
            tool::forget().await;
            None
        }
    }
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
            Some((answers, _)) => loop {
                match answers.next().await {
                    Some(Ok(create::server::response::Frame::Created(_) | create::server::response::Frame::Delivered(_))) => {}
                    Some(Ok(create::server::response::Frame::Responded(_))) => break Ended::Answered,
                    _ => break Ended::Over,
                }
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
    if let Some((_, cancel)) = &standing {
        let _ = cancel.cancel().await;
    }
    OPEN.store(true, Ordering::SeqCst);
}
