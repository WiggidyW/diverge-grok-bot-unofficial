//! The gate: no run opens until the agent's Bot has a webhook.
//!
//! A Bot is reached through one routine's webhook, which the Bot sets
//! itself, in the tool, once someone has given it the instruction the
//! tool's frontend shows. Until then the agent cannot run. It does not
//! refuse a message for that: it holds it, asks for the Bot to be set
//! up, and goes on by itself when it is. The rules:
//!
//! 1. The gate is begun right after the registration, in the
//!    background, and every run waits on it ([`ready`]). The civilization
//!    holds what a container asks until its registration is done and
//!    its tool is up, so the first request is simply answered late.
//! 2. The gate makes one request of the tool, which stays open until
//!    the agent's Bot has a webhook ([`tool::setup`]). Once it has, the
//!    gate is open, for good.
//! 3. While it has none, a request stands
//!    ([`request`](crate::request)), made of those the agent's
//!    `requests` argument names. Its text is one sentence and a link to
//!    the tool's frontend ([`text`]). It carries neither the instruction
//!    nor the Bot's key: the frontend has both. Once the Bot has its
//!    webhook, the request is withdrawn.
//! 4. The request takes no answer. One that could not be made, or that
//!    was lost, is made again after [`LATER`], while the Bot is still
//!    not set up. Where the argument names nobody, none is made.
//! 5. What is refused is not asked again: a request of the tool the
//!    authorizer or the tool itself refuses, or a request for help the
//!    authorizer refuses, fails the gate, with why. Every run waiting on
//!    it then fails with that, and the next message works the gate anew.
//! 6. The tool's answer lost, or the civilization not reached, changes
//!    nothing: the tool is asked again after [`EVERY`]; after [`LATER`]
//!    where the authorizer gave no answer, or the tool failed.
//! 7. A run that finds the webhook gone, after the gate opened, closes
//!    it ([`lost`]), and waits on it again.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::{Mutex, Notify};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::register;
use crate::request::{self, Standing, Unasked};
use crate::tool::{self, Refused};

/// How long after the tool was not reached it is asked again (rule 6).
pub const EVERY: Duration = Duration::from_secs(3);

/// How long after a request that failed another is made (rules 4 and
/// 6).
pub const LATER: Duration = Duration::from_secs(30);

/// Whether the gate is open (rule 2).
static OPEN: AtomicBool = AtomicBool::new(false);

/// Told each time the gate opens.
static OPENED: Notify = Notify::const_new();

/// The one that is working the gate, any other waiting for it; and why
/// it failed last (rule 5).
static ONE: Mutex<String> = Mutex::const_new(String::new());

/// How many times the gate has failed (rule 5).
static FAILED: AtomicU64 = AtomicU64::new(0);

/// Rule 7: the gate, closed again.
pub fn lost() {
    OPEN.store(false, Ordering::SeqCst);
}

/// Whether the gate is open.
pub fn open() -> bool {
    OPEN.load(Ordering::SeqCst)
}

/// The gate, waited for and not worked: rule 5's wait for the next
/// message.
pub async fn opened() {
    loop {
        let opened = OPENED.notified();
        if open() {
            return;
        }
        opened.await;
    }
}

/// Rule 3: what the request says: where to go, and what to do there.
fn text(bot: &str, frontend: Option<&str>) -> String {
    let place = match frontend {
        Some(frontend) => format!("[open the tool's frontend]({frontend})"),
        None => "open the tool's frontend".to_string(),
    };
    format!("Set up the Grok Bot `{bot}`: {place}, create a Bot named `{bot}` if there is none, and paste it the instruction shown for it.")
}

/// Whether an event of the tool's says the Bot has a webhook.
fn webhook(data: &str) -> Option<bool> {
    serde_json::from_str::<Value>(data).ok()?.get("webhook")?.as_bool()
}

/// Rules 3 and 4: the request for help, over the gate's life.
struct Help {
    /// The one that stands.
    standing: Option<Standing>,
    /// The one being made: beside the gate, since an authorizer may
    /// take long over it, and the Bot may be set up meanwhile.
    making: Option<JoinHandle<Result<Standing, Unasked>>>,
    /// When one may next be made; never, where there is nobody to ask.
    from: Option<Instant>,
}

impl Help {
    /// Rules 3 to 5: a request kept standing. It returns only where the
    /// authorizer refuses one, with why. It may be let go of at any
    /// point and called again.
    async fn stand(&mut self) -> String {
        loop {
            if let Some(standing) = self.standing.as_mut() {
                request::over(standing).await;
                self.standing = None;
                self.from = Some(Instant::now() + LATER);
            } else if let Some(making) = self.making.as_mut() {
                let made = making.await;
                self.making = None;
                match made {
                    Ok(Ok(standing)) => self.standing = Some(standing),
                    Ok(Err(Unasked::Refused(why))) => return why,
                    Ok(Err(Unasked::Nobody)) => self.from = None,
                    Ok(Err(Unasked::Failed(why))) => {
                        eprintln!("the request to set the Bot up was not made: {why}");
                        self.from = Some(Instant::now() + LATER);
                    }
                    Err(_) => self.from = Some(Instant::now() + LATER),
                }
            } else if let Some(from) = self.from {
                tokio::time::sleep_until(from).await;
                let bot = register::bot_name().unwrap_or("(unnamed)");
                self.making = Some(tokio::spawn(async move { request::ask(&text(bot, request::frontend().as_deref()), format!("To have a person set up the Grok Bot `{bot}`.")).await }));
            } else {
                std::future::pending::<()>().await;
            }
        }
    }

    /// Rule 3: withdrawn, whether it stands or is still being made.
    async fn end(self) {
        if let Some(standing) = self.standing {
            request::withdraw(standing).await;
        }
        if let Some(making) = self.making {
            tokio::spawn(async move {
                if let Ok(Ok(standing)) = making.await {
                    request::withdraw(standing).await;
                }
            });
        }
    }
}

/// Rules 2 to 6: the gate, worked until it is open, or fails with why.
async fn work(help: &mut Help) -> Result<(), String> {
    // Whether the tool has said the Bot has no webhook.
    let mut wanting = false;
    loop {
        let after = match tool::setup().await {
            Ok(mut events) => loop {
                tokio::select! {
                    said = events.next() => match said.as_deref().map(webhook) {
                        Some(Some(true)) => return Ok(()),
                        Some(Some(false)) => wanting = true,
                        Some(None) => {}
                        None => break EVERY,
                    },
                    why = help.stand(), if wanting => return Err(why),
                }
            },
            // Rule 5.
            Err(refused @ (Refused::Final(_) | Refused::Unregistered)) => return Err(refused.why()),
            Err(refused @ Refused::Answered(..=499, _)) => return Err(refused.why()),
            // Rule 6.
            Err(Refused::Undecided(_) | Refused::Answered(..)) => LATER,
            Err(Refused::Unsent(_) | Refused::Lost(_)) => EVERY,
        };
        tokio::select! {
            why = help.stand(), if wanting => return Err(why),
            () = tokio::time::sleep(after) => {}
        }
    }
}

/// Rules 1 to 6: wait until the gate is open, working it where nobody
/// is; or why it failed.
pub async fn ready() -> Result<(), String> {
    if open() {
        return Ok(());
    }
    let failed = FAILED.load(Ordering::SeqCst);
    let mut why = ONE.lock().await;
    if open() {
        return Ok(());
    }
    // Rule 5: it failed while this waited, and is not worked again for
    // it.
    if FAILED.load(Ordering::SeqCst) != failed {
        return Err(why.clone());
    }
    let mut help = Help { standing: None, making: None, from: Some(Instant::now()) };
    let worked = work(&mut help).await;
    help.end().await;
    match &worked {
        Ok(()) => {
            OPEN.store(true, Ordering::SeqCst);
            OPENED.notify_waiters();
        }
        Err(failure) => {
            eprintln!("the Bot cannot be reached: {failure}");
            why.clone_from(failure);
            FAILED.fetch_add(1, Ordering::SeqCst);
        }
    }
    worked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_one_sentence_and_a_link() {
        assert_eq!(
            text("John", Some("diverge://tools/abc/frontend")),
            "Set up the Grok Bot `John`: [open the tool's frontend](diverge://tools/abc/frontend), create a Bot named `John` if there is none, and paste it the instruction shown for it."
        );
        assert!(text("John", None).starts_with("Set up the Grok Bot `John`: open the tool's frontend, create"));
    }

    #[test]
    fn the_tool_says_whether_there_is_a_webhook() {
        assert_eq!((webhook("{\"webhook\":true}"), webhook("{\"webhook\":false}"), webhook("{}"), webhook("no")), (Some(true), Some(false), None, None));
    }

    #[tokio::test]
    async fn the_gate_opening_wakes_whoever_waits() {
        let waiting = tokio::spawn(opened());
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        OPEN.store(true, Ordering::SeqCst);
        OPENED.notify_waiters();
        waiting.await.expect("woken");
        lost();
        assert!(!open());
    }
}
