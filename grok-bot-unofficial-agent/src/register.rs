//! `POST /register`: the arguments, once; the tool it depends on and
//! what it asks of the daemon, answered.

use std::sync::OnceLock;

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register;
use diverge_sdk::container_proxy::inside::register::response::Response;
use diverge_sdk::daemon::expose::{Door, Expose};
use diverge_sdk::daemon::reference;
use diverge_sdk::shared::Identity;
use diverge_sdk::shared::canonical;
use diverge_sdk::shared::containers::dependencies::Template;
use diverge_sdk::shared::containers::request::{Image, Reference};
use diverge_sdk::shared::permission::{Grant, dependency_tools};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::arguments::{Arguments, Request};

/// The agent's tool, as the daemon's requests name it, kept at the one
/// registration.
static TOOL: OnceLock<reference::Dependency> = OnceLock::new();

/// The agent's tool; `None` before the registration, which a run is
/// refused for.
pub fn tool() -> Option<&'static reference::Dependency> {
    TOOL.get()
}

/// The name of the agent's Bot, kept at the one registration.
static BOT_NAME: OnceLock<String> = OnceLock::new();

/// The name of the agent's Bot; `None` before the registration.
pub fn bot_name() -> Option<&'static str> {
    BOT_NAME.get().map(String::as_str)
}

/// Diverge's own registry, as an image reference names it.
const REGISTRY: &str = "registry.diverge.network";

/// Where the tool's releases are published there.
const REPOSITORY: &str = "ronald/grok-bot-unofficial-tool";

/// The tool this agent is for: the digest of the release of
/// `grok-bot-unofficial-tool` it was built against, every platform of
/// it. It is the agent's own to state, and no argument: an agent's
/// image and its tool's are released as a pair, the tool first, and
/// this is set to what that release published before the agent is
/// released. Version 1.0.1.
const TOOL_DIGEST: &str = "sha256:59bd37279f21ceb59fccc37a23b61a5d243406291c038b3131f2a7b1c7aa1b33";

/// The dependency the agent declares: the tool's image, with nothing
/// beyond what the image needs, no mount, and as its arguments the
/// account and `agent`, the digest of the agent's own image. The tool
/// takes a turn from an agent of that image and from no other. Every
/// agent of one image naming the same tool image and the same account
/// declares the same tool; an agent of another image declares another.
/// The Bot's name is not among them, so agents of several Bots of one
/// account share one tool. The tool's API is exposed on `provider`, at
/// the path the daemon derives; the tool runs wherever the daemon puts
/// it.
///
/// The tool's image is [`TOOL_DIGEST`], named with where its release is
/// published, [`REGISTRY`] and [`REPOSITORY`]: so any provider that
/// pulls from Diverge's registry fetches it by its digest. The digest
/// is the image: a registry that does not hold it serves nothing.
fn dependency(account_name: &str, agent: &str, provider: Identity) -> Template {
    let image = Image { digest: TOOL_DIGEST.to_string(), references: vec![Reference { registry: REGISTRY.to_string(), name: REPOSITORY.to_string() }] };
    Template {
        image,
        extra_memory: 0,
        extra_disk: 0,
        arguments: json!({ "account_name": account_name, "agent": agent }),
        provider: None,
        fuse_file_mounts: Vec::new(),
        fuse_directory_mounts: Vec::new(),
        agent_fuse_file_mounts: Vec::new(),
        agent_fuse_directory_mounts: Vec::new(),
        expose: vec![Expose { door: Door::Api, provider: Some(provider), path: None }],
    }
}

/// A dependency template's id, as the daemon names it: the lowercase
/// hexadecimal SHA-256 of the canonical bytes of the template as it is
/// hashed, its image's references absent.
fn id(template: &Template) -> Result<String, serde_json::Error> {
    Ok(hex::encode(Sha256::digest(canonical::bytes(&template.hashed())?)))
}

/// What the agent asks of the daemon: `api` over the dependency tools
/// attached to it, which is its tool and nothing else; and each of
/// `requests`, the grants its arguments give it to ask for its Bot to
/// be set up, as they are.
fn permissions(requests: Vec<Request>) -> Vec<Grant> {
    let mut permissions = vec![Grant::DependencyTools(dependency_tools::Permission::Over { actions: vec![dependency_tools::Over::Api], within: dependency_tools::Within::Attached })];
    permissions.extend(requests.into_iter().map(Grant::from));
    permissions
}

/// A `400`, with its kind and why.
fn refused(kind: &str, error: &str) -> (StatusCode, Json<Value>) {
    (StatusCode::BAD_REQUEST, Json(json!({ "kind": kind, "error": error })))
}

/// `POST /register`. The rules:
///
/// 1. Arguments that are not [`Arguments`], or that name an empty
///    account or an empty Bot, are `400`.
/// 2. The agent's tool is the dependency tool of the template it
///    declares, owned by that template, since the tool's image is of
///    scope `template`: one tool for every agent that declares it
///    with the same account and is of the same image, whose digest
///    the registration states and the dependency's arguments carry.
///    It is kept by that name: the dependency template's id.
/// 3. A second registration, whatever it carries, is `409`.
/// 4. Otherwise `200`, declaring the agent's tool, then every
///    dependency the arguments list, in their order, and
///    [`permissions`]. One the arguments list that is the agent's
///    own tool is declared once.
/// 5. The agent's gate, and the Bot's run in the tool behind it, are
///    begun then, beside the answer: see [`pump`](crate::pump). They
///    are not waited for here. The daemon
///    reads nothing the agent sends it until this answer is out, so
///    waiting would never end.
pub async fn register(Json(request): Json<register::request::Request>) -> Result<(StatusCode, Json<Response>), (StatusCode, Json<Value>)> {
    // Rule 1.
    let arguments = serde_json::from_value::<Arguments>(request.arguments).map_err(|error| refused("arguments", &error.to_string()))?;
    if arguments.account_name.is_empty() {
        return Err(refused("arguments", "`account_name` is required, and is not empty"));
    }
    if arguments.bot_name.is_empty() {
        return Err(refused("arguments", "`bot_name` is required, and is not empty"));
    }
    // Rule 2.
    let template = dependency(&arguments.account_name, &request.image.digest, arguments.provider);
    let id = id(&template).map_err(|error| refused("arguments", &error.to_string()))?;
    let tool = reference::Dependency { template: id, owner: reference::Owner::Template };
    // Rules 3 and 4.
    if TOOL.set(tool).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "the agent is registered, and it never changes" }))));
    }
    let _ = BOT_NAME.set(arguments.bot_name);
    // Rule 5: begun here, and not waited for.
    tokio::spawn(crate::pump::pump());
    // Rule 4.
    let mut dependencies = arguments.dependencies;
    dependencies.retain(|listed| listed != &template);
    dependencies.insert(0, template);
    Ok((StatusCode::OK, Json(Response { dependencies, permissions: permissions(arguments.requests) })))
}
