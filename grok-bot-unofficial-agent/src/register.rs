//! `POST /register`: the arguments, once.

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::civilization::reference;
use diverge_sdk::container_proxy::inside::register;
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use crate::arguments::{Arguments, Targets};

/// The arguments, kept at the one registration.
static ARGUMENTS: OnceCell<Arguments> = OnceCell::const_new();

/// The agent's tool, as the civilization's requests name it: the one of
/// the template its arguments name, nobody's in particular, since the
/// tool image's scope is `template`. `None` before the registration,
/// which a run is refused for.
pub fn tool() -> Option<reference::Tool> {
    ARGUMENTS.get().map(|arguments| reference::Tool { template: arguments.grok_bot_tool.clone(), owner: reference::Owner::Template })
}

/// The name of the agent's Bot; `None` before the registration.
pub fn bot_name() -> Option<&'static str> {
    ARGUMENTS.get().map(|arguments| arguments.bot_name.as_str())
}

/// Whom the agent may ask for help; `None` before the registration.
pub fn requests() -> Option<&'static Targets> {
    ARGUMENTS.get().map(|arguments| &arguments.requests)
}

/// `POST /register`. The rules:
///
/// 1. Arguments that are not [`Arguments`], or that are
///    [refused](Arguments::refused), are `400`.
/// 2. A second registration, whatever it carries, is `409`.
/// 3. Otherwise `204`. The agent's gate, and the Bot's run in the tool
///    behind it, are begun then, beside the answer: see
///    [`pump`](crate::pump). They are not waited for here. The
///    civilization reads nothing the agent sends it until this answer is
///    out, so waiting would never end.
pub async fn register(Json(request): Json<register::request::Request>) -> Result<StatusCode, (StatusCode, Json<Value>)> {
    // Rule 1.
    let arguments = serde_json::from_value::<Arguments>(request.arguments).map_err(|error| error.to_string());
    let arguments = arguments
        .and_then(|arguments| arguments.refused().map_or(Ok(arguments), Err))
        .map_err(|error| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "arguments", "error": error }))))?;
    // Rule 2.
    if ARGUMENTS.set(arguments).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "the agent is registered, and it never changes" }))));
    }
    // Rule 3.
    tokio::spawn(crate::pump::pump());
    Ok(StatusCode::NO_CONTENT)
}
