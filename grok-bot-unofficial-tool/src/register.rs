//! `POST /register`: the arguments, once.

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::civilization::{key, reference};
use diverge_sdk::container_proxy::inside::register;
use diverge_sdk::shared::containers::request::Which;
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use crate::arguments::Arguments;

/// The tool itself, as the civilization's requests name it, kept at the
/// one registration.
static OWN: OnceCell<reference::Tool> = OnceCell::const_new();

/// The tool itself, as a request of the civilization names it; `None` before
/// the registration.
pub fn own() -> Option<&'static reference::Tool> {
    OWN.get()
}

/// A `400`, with its kind and why.
fn refused(kind: &str, error: &str) -> (StatusCode, Json<Value>) {
    (StatusCode::BAD_REQUEST, Json(json!({ "kind": kind, "error": error })))
}

/// `POST /register`. The rules:
///
/// 1. Arguments that are not [`Arguments`], or that name an empty
///    account, are `400`.
/// 2. The tool is its template's, and nobody's in particular: a
///    registration that says anything else is `400`, since the image's
///    scope is `template`.
/// 3. A second registration, whatever it carries, is `409`.
/// 4. Otherwise `204`.
pub async fn register(Json(request): Json<register::request::Request>) -> Result<StatusCode, (StatusCode, Json<Value>)> {
    // Rule 1.
    let arguments = serde_json::from_value::<Arguments>(request.arguments).map_err(|error| refused("arguments", &error.to_string()))?;
    if arguments.account_name.is_empty() {
        return Err(refused("arguments", "`account_name` is required, and is not empty"));
    }
    // Rule 2.
    let Which::Owner(key::Owner::Template) = request.which else {
        return Err(refused("owner", "the tool is its template's, and this registration says otherwise"));
    };
    // Rules 3 and 4.
    OWN.set(reference::Tool { template: request.template, owner: reference::Owner::Template })
        .map_err(|_| (StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "the tool is registered, and it never changes" }))))?;
    Ok(StatusCode::NO_CONTENT)
}
