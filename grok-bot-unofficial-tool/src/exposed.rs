//! The public's MCP server, beneath `/api/mcp`: for now a stand-in
//! that writes down what it is sent.
//!
//! The agent declares the tool with its API exposed on a provider, so
//! `/api` has a public URL, and that URL's `/mcp` is this path. A Grok
//! Bot is to connect here. What a Bot sends when it does, and how it
//! says who it is, is not documented, so this serves no tool yet. The
//! rules:
//!
//! 1. Every request to [`PATH`], or beneath it, is taken, whatever its
//!    method and whoever its caller.
//! 2. It is written down whole: the method, the path with its query,
//!    every header as it came, the daemon's stamp among them, and the
//!    body, to [`MOST`] bytes. One line of JSON for each request, on
//!    the program's standard error and at the end of [`LOG`]. A
//!    credential a caller sends is written as it came.
//! 3. The answer is an error that says why ([`WHY`]). A `POST` whose
//!    body is a JSON-RPC request is `200`, a JSON-RPC error with the
//!    request's id. A `POST` whose body is a JSON-RPC message with no
//!    id is `202`, with no body. A `POST` of anything else is `400`,
//!    and any other method is `405`, each a JSON-RPC error with no id.
//! 4. Nothing else is done: no webhook is read, and the app's files
//!    are not looked at.

use axum::Router;
use axum::body::Bytes;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt as _;

/// The path of the public's MCP server.
pub const PATH: &str = "/api/mcp";

/// Where each request is written, beside the app's traffic.
const LOG: &str = "/var/log/grok-bot-tool/mcp.log";

/// The most of a body that is written.
const MOST: usize = 64 * 1024;

/// What every answer says.
const WHY: &str = "debugging: this server only writes down what it is sent, to see how a caller says who it is. It serves no tool yet.";

/// The routes: [`PATH`] and everything beneath it, by any method
/// (rule 1).
pub fn routes() -> Router {
    Router::new().route(PATH, axum::routing::any(taken)).route(&format!("{PATH}/{{*rest}}"), axum::routing::any(taken))
}

/// A JSON-RPC error with `id`, saying [`WHY`].
fn error(status: StatusCode, id: Value) -> Response {
    let body = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": WHY } });
    (status, [(header::CONTENT_TYPE, "application/json")], body.to_string()).into_response()
}

/// Rule 2: one request, as one line.
async fn written(method: &Method, uri: &Uri, headers: &HeaderMap, body: &[u8]) {
    let headers: Vec<Value> = headers.iter().map(|(name, value)| json!([name.as_str(), String::from_utf8_lossy(value.as_bytes())])).collect();
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|since| since.as_secs_f64()).unwrap_or_default();
    let line = json!({
        "at": seconds,
        "method": method.as_str(),
        "path": uri.path_and_query().map(|path| path.as_str()).unwrap_or_else(|| uri.path()),
        "headers": headers,
        "body_bytes": body.len(),
        "body": String::from_utf8_lossy(&body[..body.len().min(MOST)]),
    })
    .to_string();
    eprintln!("mcp request: {line}");
    let appended = async {
        tokio::fs::create_dir_all("/var/log/grok-bot-tool").await?;
        let mut file = tokio::fs::OpenOptions::new().create(true).append(true).open(LOG).await?;
        file.write_all(format!("{line}\n").as_bytes()).await
    };
    if let Err(error) = appended.await {
        eprintln!("{LOG} could not be written: {error}");
    }
}

/// Rules 1 to 4.
async fn taken(method: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    written(&method, &uri, &headers, &body).await;
    // Rule 3.
    if method != Method::POST {
        return error(StatusCode::METHOD_NOT_ALLOWED, Value::Null);
    }
    match serde_json::from_slice::<Value>(&body) {
        Ok(Value::Object(message)) => match message.get("id") {
            Some(id) if !id.is_null() => error(StatusCode::OK, id.clone()),
            _ => StatusCode::ACCEPTED.into_response(),
        },
        _ => error(StatusCode::BAD_REQUEST, Value::Null),
    }
}
