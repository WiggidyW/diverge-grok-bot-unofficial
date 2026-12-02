//! `POST /register`: the arguments, once, and what the tool asks of
//! the daemon.

use std::sync::OnceLock;

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register;
use diverge_sdk::container_proxy::inside::register::response::Response;
use diverge_sdk::daemon::{key, reference};
use diverge_sdk::shared::containers::request::Which;
use diverge_sdk::shared::permission::{Grant, Reach, agents, agents_templates, dependency_tools};
use serde_json::{Value, json};

use crate::arguments::Arguments;

/// What the one registration gave: the digest of the agent image the
/// tool serves, and the tool itself, as the daemon's requests name it.
struct Registered {
    /// The digest of the agent image the tool serves.
    agent: String,
    /// The tool itself.
    own: reference::Dependency,
}

/// The one registration.
static REGISTERED: OnceLock<Registered> = OnceLock::new();

/// The digest of the agent image the tool serves; `None` before the
/// registration, which a turn is refused for.
pub fn agent() -> Option<&'static str> {
    REGISTERED.get().map(|registered| registered.agent.as_str())
}

/// The tool itself, as a request of the daemon names it; `None` before
/// the registration.
pub fn own() -> Option<&'static reference::Dependency> {
    REGISTERED.get().map(|registered| &registered.own)
}

/// What the tool asks of the daemon. The rules:
///
/// 1. Over the agents attached to it, which are those that declare it:
///    `get` and `list`, to know which Bots it serves
///    ([`bots`](crate::bots)), and `connect`, to answer a Bot's MCP
///    server as its agent ([`proxy`](crate::proxy)).
/// 2. Over agent templates: `get` and `arguments`, to read each
///    attached agent's `bot_name`. **Every agent template, for now**:
///    the reach that names only the templates of the attached agents,
///    `attached`, is not in the SDK this crate is pinned to. It is
///    this one grant's `within` that changes when it is.
/// 3. Over itself: `get`, to read the address its API is exposed at.
fn permissions() -> Vec<Grant> {
    vec![
        // Rule 1.
        Grant::Agents(agents::Permission::Over { actions: vec![agents::Over::Get, agents::Over::List, agents::Over::Connect], within: agents::Within::Attached }),
        // Rule 2.
        Grant::AgentsTemplates(agents_templates::Permission::Over { actions: vec![agents_templates::Over::Get, agents_templates::Over::Arguments], within: Reach::Any }),
        // Rule 3.
        Grant::DependencyTools(dependency_tools::Permission::Over { actions: vec![dependency_tools::Over::Get], within: dependency_tools::Within::Itself }),
    ]
}

/// A `400`, with its kind and why.
fn refused(kind: &str, error: &str) -> (StatusCode, Json<Value>) {
    (StatusCode::BAD_REQUEST, Json(json!({ "kind": kind, "error": error })))
}

/// `POST /register`. The rules:
///
/// 1. Arguments that are not [`Arguments`], or that name an empty
///    account or an empty agent digest, are `400`.
/// 2. The tool is every agent's that declares it with its account: a
///    registration that says the tool is owned by its template is
///    taken; one that says anything else is `400`, since the image's
///    scope is `template`.
/// 3. A second registration, whatever it carries, is `409`.
/// 4. Otherwise `200`, declaring no dependency, and [`permissions`].
pub async fn register(Json(request): Json<register::request::Request>) -> Result<(StatusCode, Json<Response>), (StatusCode, Json<Value>)> {
    // Rule 1.
    let arguments = serde_json::from_value::<Arguments>(request.arguments).map_err(|error| refused("arguments", &error.to_string()))?;
    if arguments.account_name.is_empty() {
        return Err(refused("arguments", "`account_name` is required, and is not empty"));
    }
    if arguments.agent.is_empty() {
        return Err(refused("arguments", "`agent` is required, and is not empty"));
    }
    // Rule 2.
    let Which::Owner(key::Owner::Template) = request.which else {
        return Err(refused("owner", "the tool is its template's, and this registration says otherwise"));
    };
    let own = reference::Dependency { template: request.template, owner: reference::Owner::Template };
    // Rules 3 and 4.
    if REGISTERED.set(Registered { agent: arguments.agent, own }).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "the tool is registered, and it never changes" }))));
    }
    Ok((StatusCode::OK, Json(Response { dependencies: Vec::new(), permissions: permissions() })))
}
