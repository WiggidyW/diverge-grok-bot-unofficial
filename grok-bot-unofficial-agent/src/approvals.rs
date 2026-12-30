//! An approval the vendor waits on, asked for with a request.
//!
//! The vendor stops some of what a Bot does until a person allows it,
//! in the Grok Bot app. The tool tells the run so, and the agent makes
//! a request of it, with a link to the tool's frontend, where the app
//! is. The rules:
//!
//! 1. An approval whose status is `pending`, or that has none, is
//!    asked for: one request ([`text`]), for as long as the run lasts.
//!    One already asked for is not asked for twice.
//! 2. An approval of the same id with any other status is decided: its
//!    request is withdrawn.
//! 3. The request takes no answer: only the approval decided ends it.
//!    One that could not be made, or was lost, is made again after
//!    [`LATER`], until it is decided. One the authorizer refuses is not
//!    made again, and the agent's run says so; where the `requests`
//!    argument names nobody, none is made.
//! 4. When the run ends, every request still standing is withdrawn.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::Notify;

use crate::convert::{self, Converted};
use crate::pump;
use crate::register;
use crate::request::{self, Unasked};

/// How long after a request that could not stand another is made
/// (rule 3).
const LATER: Duration = Duration::from_secs(30);

/// An approval, as the tool's item gives it.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
pub struct Approval {
    pub id: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
}

/// Rule 1: what the request says. Parts the vendor did not give are
/// left out, and so is the link before the registration.
pub fn text(bot: &str, approval: &Approval, frontend: Option<&str>) -> String {
    let mut text = format!("Approval required for the Grok Bot `{bot}`");
    match approval.summary.as_deref().filter(|summary| !summary.is_empty()) {
        Some(summary) => text.push_str(&format!(": {summary}.")),
        None => text.push('.'),
    }
    if let Some(reason) = approval.reason.as_deref().filter(|reason| !reason.is_empty()) {
        text.push(' ');
        text.push_str(reason);
    }
    if let Some(command) = approval.command.as_deref().filter(|command| !command.is_empty()) {
        // A fence longer than any run of backticks in the command.
        let longest = command.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        let fence = "`".repeat(longest.max(2) + 1);
        text.push_str(&format!("\n\n{fence}\n{command}\n{fence}"));
    }
    if let Some(frontend) = frontend {
        text.push_str(&format!("\n\n[Decide it in the tool's frontend]({frontend})."));
    }
    text
}

/// Rules 1 and 3: one approval's request, kept standing until
/// `decided`, and withdrawn then.
async fn standing(bot: &str, text: String, decided: Arc<Notify>) {
    loop {
        // The making is not raced with the deciding: a request half
        // made could be left standing with nothing to withdraw it by.
        match request::ask(&text, format!("To have a person decide an approval the Grok Bot `{bot}` is waiting on.")).await {
            Ok(mut standing) => tokio::select! {
                () = decided.notified() => {
                    request::withdraw(standing).await;
                    return;
                }
                () = request::over(&mut standing) => {}
            },
            Err(Unasked::Nobody) => return,
            Err(Unasked::Refused(why)) => {
                let message = json!({ "kind": "approval_not_asked", "value": { "message": format!("the Grok Bot waits on an approval, and nobody was asked to decide it: {why}") } });
                pump::say(Converted::Chunks(vec![convert::notification(message, false)])).await;
                return;
            }
            Err(Unasked::Failed(why)) => eprintln!("an approval was not asked for: {why}"),
        }
        tokio::select! {
            () = decided.notified() => return,
            () = tokio::time::sleep(LATER) => {}
        }
    }
}

/// The approvals of one run that are asked for and not decided.
#[derive(Default)]
pub struct Approvals {
    /// Each by its id, with what tells its request it is decided.
    asked: HashMap<String, Arc<Notify>>,
}

impl Approvals {
    /// Rules 1 and 2: an approval item of the run's.
    pub fn item(&mut self, approval: Approval) {
        let pending = approval.status.as_deref().is_none_or(|status| status == "pending");
        if !pending {
            if let Some(decided) = self.asked.remove(&approval.id) {
                decided.notify_one();
            }
            return;
        }
        if self.asked.contains_key(&approval.id) {
            return;
        }
        let decided = Arc::new(Notify::new());
        self.asked.insert(approval.id.clone(), Arc::clone(&decided));
        let bot = register::bot_name().unwrap_or("(unnamed)");
        let text = text(bot, &approval, request::frontend().as_deref());
        tokio::spawn(standing(bot, text, decided));
    }
}

impl Drop for Approvals {
    /// Rule 4.
    fn drop(&mut self) {
        for decided in self.asked.values() {
            decided.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_says_what_is_asked_and_where_to_decide_it() {
        let approval = Approval {
            id: "889c".to_string(),
            summary: Some("Register webhook with diverge-Tobias server".to_string()),
            reason: Some("This sends a secret key to an external service.".to_string()),
            status: Some("pending".to_string()),
            command: Some("curl -X POST https://example.test".to_string()),
        };
        assert_eq!(
            text("Tobias", &approval, Some("diverge://tools/abc/frontend")),
            "Approval required for the Grok Bot `Tobias`: Register webhook with diverge-Tobias server. This sends a secret key to an external service.\n\n```\ncurl -X POST https://example.test\n```\n\n[Decide it in the tool's frontend](diverge://tools/abc/frontend)."
        );
    }

    #[test]
    fn what_the_vendor_did_not_give_is_left_out() {
        let approval = Approval { id: "1".to_string(), ..Approval::default() };
        assert_eq!(text("John", &approval, None), "Approval required for the Grok Bot `John`.");
        let approval = Approval { id: "1".to_string(), command: Some("echo ```x```".to_string()), ..Approval::default() };
        assert_eq!(text("John", &approval, None), "Approval required for the Grok Bot `John`.\n\n````\necho ```x```\n````");
    }
}
