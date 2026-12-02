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
//! 1. Every request is a person's: one the daemon stamped as a client.
//!    One with no stamp, or one stamped as an agent or as a tool, is
//!    `403`. See [`person`].
//! 2. `GET /frontend` sends the page on to `/frontend/`, where it is
//!    served: one HTML file.
//! 3. `GET /frontend/novnc/…` is the noVNC web client's files, as the
//!    Debian package installed them at [`NOVNC`].
//! 4. `GET /frontend/status` is the desktop's
//!    [`Status`](crate::desktop::Status), as JSON, with one more
//!    member, `links`: the [`links`](crate::links) held, oldest first,
//!    each `{"id":…,"url":…}`. `POST /frontend/links/<id>` ends the
//!    link of that number, for every person: `204`, or `404` where
//!    none is held by it.
//! 5. `GET /frontend/vnc` is answered `101`, and from then the socket
//!    is the display's VNC connection: each binary message the page
//!    sends is written to it, and what it sends comes back as binary
//!    messages, until either side ends. With the display down the
//!    socket is closed with nothing sent.

use axum::Router;
use axum::extract::Request;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tower_http::services::ServeDir;

use crate::caller::person;
use crate::desktop;
use crate::links;

/// The page, whole.
const PAGE: &str = include_str!("page.html");

/// Where the Debian package keeps the noVNC web client.
const NOVNC: &str = "/usr/share/novnc";

/// The routes beneath `/frontend`.
pub fn routes() -> Router {
    Router::new()
        .route("/frontend", get(|| async { Redirect::permanent("/frontend/") }))
        .route("/frontend/", get(|| async { Html(PAGE) }))
        .route("/frontend/status", get(status))
        .route("/frontend/links/{id}", post(ended))
        .route("/frontend/vnc", get(socket))
        .nest_service("/frontend/novnc", ServeDir::new(NOVNC))
        .layer(axum::middleware::from_fn(guard))
}

/// Rule 4: the status, and the links held.
async fn status() -> axum::Json<serde_json::Value> {
    let mut status = serde_json::to_value(desktop::status()).unwrap_or_else(|_| json!({}));
    if let Some(members) = status.as_object_mut() {
        members.insert("links".to_string(), json!(links::held()));
    }
    axum::Json(status)
}

/// Rule 4: a link ended.
async fn ended(axum::extract::Path(id): axum::extract::Path<u64>) -> StatusCode {
    if links::end(id) { StatusCode::NO_CONTENT } else { StatusCode::NOT_FOUND }
}

/// Rule 1.
async fn guard(request: Request, next: Next) -> Response {
    match person(request.headers()) {
        Ok(()) => next.run(request).await,
        Err(why) => (StatusCode::FORBIDDEN, axum::Json(json!({ "error": why }))).into_response(),
    }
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
}
