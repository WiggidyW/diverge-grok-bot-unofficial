//! The frontend, beneath `/frontend`: the tool's desktop, as a page.
//!
//! The page is a remote desktop. It shows the one display the
//! [`desktop`](crate::desktop) runs, with the Grok Bot app's window on
//! it, and carries the person's keys and pointer to it. It also offers
//! the links the app asks to open, for the person's own browser, and
//! keeps the desktop's clipboard and the person's own one clipboard, as
//! text: what is copied on the desktop is written to the person's, and
//! a paste carries the person's to the desktop before the keystroke.
//! In a frame of the Diverge viewer the page also asks the viewer for
//! the clipboard, so a paste from a menu on the desktop has it too.
//!
//! The rules:
//!
//! 1. Whoever the civilization lets through is served: an account, an
//!    agent's container or a tool's. Its authorizer has decided before a
//!    request ever comes here, and the program does not judge it again,
//!    nor ask who the caller is.
//! 2. `GET /frontend` sends the page on to `/frontend/`, where it is
//!    served: one HTML file.
//! 3. `GET /frontend/novnc/…` is the noVNC web client's files, as the
//!    Debian package installed them at [`NOVNC`].
//! 4. `GET /frontend/status` is the desktop's
//!    [`Status`](crate::desktop::Status), as JSON, with one more
//!    member, `links`: the [`links`](crate::links) held, oldest first,
//!    each `{"id":…,"url":…}`. `POST /frontend/links/<id>` ends the
//!    link of that number, for every person: `204`, or `404` where
//!    none is held by it. And one more, `setup`: each Bot that has no
//!    webhook yet and whose agent is there for it
//!    ([`api::wanted`](crate::api::wanted)), in the order of their
//!    names, each `{"bot_name":…,"instruction":…}`, or, where the tool's
//!    public address is not known, `{"bot_name":…,"problem":…}`, why; the
//!    instruction being what a person pastes to that Bot to set it up
//!    ([`bots::instruction`](crate::bots::instruction)). It holds the
//!    Bot's key: whoever may open the frontend may read it. A Bot
//!    leaves the list once its webhook is set. Where the Bots cannot
//!    be read, the member is absent.
//! 5. `GET /frontend/vnc` is answered `101`, and from then the socket
//!    is the display's VNC connection: each binary message the page
//!    sends is written to it, and what it sends comes back as binary
//!    messages, until either side ends. With the display down the
//!    socket is closed with nothing sent.
//! 6. When such a socket ends, the app's files are looked at, and kept
//!    where they have changed (see [`state`](crate::state)): a person
//!    who signed in and left has their sign-in kept.

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::response::{Html, Redirect, Response};
use axum::routing::{get, post};
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tower_http::services::ServeDir;

use crate::api;
use crate::bots;
use crate::desktop;
use crate::links;
use crate::state;
use crate::store;

/// The page, whole.
const PAGE: &str = include_str!("page.html");

/// Where the Debian package keeps the noVNC web client.
const NOVNC: &str = "/usr/share/novnc";

/// The routes beneath `/frontend`.
pub fn routes() -> Router {
    Router::new()
        .route("/frontend", get(|| async { Redirect::permanent("/frontend/") }))
        .route("/frontend/", get(page))
        .route("/frontend/status", get(status))
        .route("/frontend/links/{id}", post(ended))
        .route("/frontend/vnc", get(socket))
        .nest_service("/frontend/novnc", ServeDir::new(NOVNC))
}

/// Rule 2: the page. A person who opens it, or loads it again, has the
/// tool's public address asked for again where that was refused.
async fn page() -> Html<&'static str> {
    tokio::spawn(bots::wanted());
    Html(PAGE)
}

/// Rule 4: the status, the links held, and the Bots to set up.
async fn status() -> axum::Json<serde_json::Value> {
    let mut status = serde_json::to_value(desktop::status()).unwrap_or_else(|_| json!({}));
    let setup = match store::all().await {
        Ok(bots) => {
            let wanting: Vec<_> = bots.iter().filter(|bot| bot.webhook.is_none() && api::wanted(&bot.template)).collect();
            if wanting.is_empty() {
                Some(Vec::new())
            } else {
                let address = bots::address().await;
                Some(
                    wanting
                        .into_iter()
                        .map(|bot| match &address {
                            Ok(address) => json!({ "bot_name": bot.bot_name, "instruction": bots::instruction(bot, address) }),
                            Err(why) => json!({ "bot_name": bot.bot_name, "problem": why }),
                        })
                        .collect::<Vec<_>>(),
                )
            }
        }
        Err(_) => None,
    };
    if let Some(members) = status.as_object_mut() {
        members.insert("links".to_string(), json!(links::held()));
        if let Some(setup) = setup {
            members.insert("setup".to_string(), json!(setup));
        }
    }
    axum::Json(status)
}

/// Rule 4: a link ended.
async fn ended(axum::extract::Path(id): axum::extract::Path<u64>) -> StatusCode {
    if links::end(id) { StatusCode::NO_CONTENT } else { StatusCode::NOT_FOUND }
}

/// Rule 5.
async fn socket(upgrade: WebSocketUpgrade) -> Response {
    upgrade.protocols(["binary"]).on_upgrade(bridge)
}

/// Rule 5: the socket and the display's VNC connection, joined.
async fn bridge(socket: WebSocket) {
    let Ok(display) = tokio::net::TcpStream::connect(("127.0.0.1", desktop::VNC_PORT)).await else {
        return;
    };
    let (mut from_display, mut to_display) = display.into_split();
    let (mut to_page, mut from_page) = socket.split();
    let up = async {
        while let Some(Ok(message)) = from_page.next().await {
            match message {
                Message::Binary(bytes) => {
                    if to_display.write_all(&bytes).await.is_err() {
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    };
    let down = async {
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            match from_display.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if to_page.send(Message::Binary(buffer[..read].to_vec().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    };
    // Either side ending ends both.
    tokio::select! {
        () = up => {}
        () = down => {}
    }
    // Rule 6.
    state::look();
}
