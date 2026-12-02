//! The links the app asks to open, held for a person's own browser.
//!
//! The container has no browser. A link the Grok Bot app opens, its
//! sign-in page above all, is opened by the person, in the browser on
//! their own computer: the page a sign-in ends on needs no way back to
//! the app's machine. The rules:
//!
//! 1. The desktop's default for web addresses is the image's
//!    `tool-browser`, which starts this program with `--link` and the
//!    address ([`hand`]). That posts the address to the running
//!    program at [`PATH`], and is done.
//! 2. [`PATH`] is the container's own: a request from any address but
//!    the loopback is `403`. The proxy sends nothing there.
//! 3. An address that is not `http` or `https`, or is longer than
//!    [`LONGEST`], is refused, `400`, and offered to nobody.
//! 4. An address taken is held, with a number of its own, until a
//!    person says they are done with it. At most [`MOST`] are held;
//!    past that the oldest is let go. An address already held is not
//!    held twice.
//! 5. The frontend shows what is held to every person who has it open
//!    (see [`frontend`](crate::frontend)), and whoever opens or
//!    dismisses one ends it for all.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Mutex;

use axum::Json;
use axum::extract::ConnectInfo;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The path a link is handed in at (rule 1).
pub const PATH: &str = "/link";

/// The most links held at once (rule 4).
const MOST: usize = 8;

/// The longest address taken, in bytes (rule 3).
const LONGEST: usize = 8 * 1024;

/// One link held.
#[derive(Debug, Clone, Serialize)]
pub struct Link {
    /// Its number, which names it to whoever ends it.
    pub id: u64,
    /// The address.
    pub url: String,
}

/// The body of a hand-in: `{"url":…}`.
#[derive(Debug, Serialize, Deserialize)]
pub struct Handed {
    /// The address.
    pub url: String,
}

/// The links held, oldest first, and the next number.
static HELD: Mutex<(VecDeque<Link>, u64)> = Mutex::new((VecDeque::new(), 1));

/// The links held, oldest first.
pub fn held() -> Vec<Link> {
    HELD.lock().map(|held| held.0.iter().cloned().collect()).unwrap_or_default()
}

/// Rule 5: the link numbered `id` is ended; whether it was held.
pub fn end(id: u64) -> bool {
    let Ok(mut held) = HELD.lock() else { return false };
    let before = held.0.len();
    held.0.retain(|link| link.id != id);
    held.0.len() != before
}

/// Rules 3 and 4.
fn hold(url: &str) -> Result<(), &'static str> {
    if url.len() > LONGEST {
        return Err("the address is too long");
    }
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err("only an http or https address is opened");
    }
    let Ok(mut held) = HELD.lock() else { return Err("the links are lost") };
    if held.0.iter().any(|link| link.url == url) {
        return Ok(());
    }
    let id = held.1;
    held.1 += 1;
    held.0.push_back(Link { id, url: url.to_string() });
    while held.0.len() > MOST {
        held.0.pop_front();
    }
    Ok(())
}

/// `POST` [`PATH`]: rules 2 to 4.
pub async fn handed(ConnectInfo(from): ConnectInfo<SocketAddr>, Json(handed): Json<Handed>) -> (StatusCode, Json<Value>) {
    // Rule 2.
    if !from.ip().is_loopback() {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "a link is handed in from the container itself" })));
    }
    match hold(&handed.url) {
        Ok(()) => {
            eprintln!("a link is held for a person's browser");
            (StatusCode::OK, Json(json!({})))
        }
        Err(why) => (StatusCode::BAD_REQUEST, Json(json!({ "error": why }))),
    }
}

/// Rule 1: `--link <url>`. The address is posted to the running
/// program; the failure, where there is one, is why.
pub async fn hand(url: String) -> Result<(), String> {
    let to = format!("http://127.0.0.1:{}{PATH}", diverge_sdk::container_proxy::inside::port());
    let answer = reqwest::Client::builder()
        .no_proxy()
        .build()
        .map_err(|error| error.to_string())?
        .post(&to)
        .json(&Handed { url })
        .send()
        .await
        .map_err(|error| format!("the tool's program was not reached: {error}"))?;
    if answer.status().is_success() { Ok(()) } else { Err(format!("the link was refused: {}", answer.text().await.unwrap_or_default())) }
}
