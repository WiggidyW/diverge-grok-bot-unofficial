//! The MCP server the public reaches, beneath `/api/mcp`: each Bot's
//! own, through which it uses its agent's tools.
//!
//! The tool's template exposes its API on a provider, so
//! `/api` has a public URL, and that URL's `/mcp` is this path. A Grok
//! Bot adds it as an MCP server. A Bot sends nothing of its own that
//! says which Bot it is, so each is given a key to send, and the key
//! is the Bot. What the server answers with is not the tool's: it is
//! what the civilization serves the Bot's agent, asked for over a connect
//! scope on that agent. The rules:
//!
//! 1. Every request carries `Authorization: Bearer <key>`, a Bot's key
//!    ([`store`](crate::store)). One with none, or with a key no Bot
//!    has, is `401`, before anything of MCP is read. The Bot is the
//!    key's, on every request, whatever a session began with.
//! 2. A Bot's requests are answered from one connect scope on its
//!    agent ([`bots`](crate::bots) says which of the template's), shared by
//!    every session of the Bot. Its notifications are linked to the
//!    Bot's own listeners, whatever MCP version each speaks:
//!    - A listener opens the Bot's scope where none is open: a session
//!      of 2025-11-25 or before as it initializes, a
//!      `subscriptions/listen` stream of 2026-07-28 as it opens. Where
//!      the scope cannot be opened, the initialize or the listen fails,
//!      saying why.
//!    - The scope ending ends every listener of the Bot: each listen
//!      stream fails, and each session is closed, so the Bot connects
//!      again, onto a new scope.
//!    - With no listener, the scope is closed once [`IDLE`] has passed
//!      with no request. A request opens it where none is.
//!
//!    While it is open the agent's container is held up. A scope found
//!    gone is opened again. One the authorizer refuses is refused with
//!    what it said, and is asked for again only by the Bot's next
//!    request; one it gave no answer about is asked for once more.
//! 3. The tools are the agent's, each with its input wrapped: an
//!    object of exactly two members, `bot_name`, a string, and
//!    `arguments`, the tool's own input. The server adds none of its
//!    own. The tool's webhook tools ([`mcp`](crate::mcp)) are among
//!    them all the same: the agent has the tool, so the
//!    civilization serves the agent its tools, and a Bot sets its own
//!    webhook by calling one here, as its agent.
//! 4. A call whose `bot_name` is not the Bot's own name, exactly, is
//!    the tool's error result, [`UNAUTHORIZED`], and reaches nothing.
//!    An account's Bots are all shown every Bot's server, and nothing
//!    the vendor sends tells them apart: this is an honor rule, by
//!    which a Bot that would use another's tools has to say it is the
//!    other.
//! 5. Otherwise a call's `arguments` are the arguments the agent's
//!    tool is called with, and its result is returned as it came. A
//!    call is asked once and never again, whatever became of it.
//! 6. The resources are the agent's, listed and read as they are. No
//!    `bot_name` can be asked of a read, so rule 4 does not hold for
//!    them. There are no resource templates: the civilization carries none.
//! 7. What the agent's tools notify of is sent to every listener of the
//!    Bot: its sessions and its listen streams.
//! 11. **The scope holds the agent's lists of tools and of resources**,
//!     each listed once and kept, so that a Bot's list is answered at
//!     once however long the agent's tools take to be asked. Each is
//!     listed as the scope opens. When the agent's tools say a list
//!     changed, it is listed again first, and the change is said to the
//!     Bot's listeners only once the new list is held. A list that could
//!     not be listed again is held by none, and the next list asks.
//! 8. What happens here is written to the program's standard error, a
//!    line each: a request turned away, with where it came from and
//!    what sent it; a session opened; a list, a call and a read, each
//!    with its Bot's name. No key is ever written, nor a call's
//!    arguments or result.
//! 10. What a Bot asks of its server is told to the Bot's open run
//!    ([`watch`](crate::watch)), as items: a call as `tool_call` when
//!    it arrives and `tool_result` when its result goes back, one
//!    refused by rule 4 as `tool_refused`, a read as `resource_read`
//!    and `resource_result`. A call or a read is open, for the Bot's
//!    idleness, from the one to the other. A list is no item.
//! 9. `POST` [`WEBHOOK`], `/api/webhook`, sets the Bot's webhook
//!    without MCP: the same key (rule 1), and a body of
//!    `{"url":…,"key":…}`, neither empty. It is `200`,
//!    `{"set":true,"url":…}`, and never returns the webhook's key; a
//!    body that is not that is `400`. A Bot holds its webhook's key as
//!    a saved secret, which the vendor lets its shell send and its
//!    tool calls not: this is the one request a shell command needs.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::Request;
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use diverge_sdk::civilization::endpoints::agents::connect;
use diverge_sdk::civilization::reference;
use diverge_sdk::provider::endpoints::containers::client::UnaryError;
use futures_util::StreamExt as _;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, InitializeRequestParams, InitializeResult, JsonObject, ListResourceTemplatesResult, ListResourcesResult, ListToolsResult,
    PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse, Resource, ServerCapabilities, ServerConfig, ServerNotification, SubscriptionFilter, Tool,
};
use rmcp::service::{NotificationContext, Peer, RequestContext, SubscriptionContext, SubscriptionSink};
use rmcp::transport::common::http_header::HEADER_SESSION_ID;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::session::{SessionId, SessionManager as _};
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::{Mutex, OnceCell};
use tokio::sync::watch as signal;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{Value, json};

use crate::bots::{self, Unasked};
use crate::item::{self, Item};
use crate::store::{self, Bot};
use crate::watch;

/// The path of the server.
pub const PATH: &str = "/api/mcp";

/// The path a Bot's webhook is set at with no MCP (rule 9).
pub const WEBHOOK: &str = "/api/webhook";

/// Rule 9's body.
#[derive(serde::Deserialize)]
struct Set {
    /// The address the webhook is posted to.
    url: String,
    /// The webhook's key.
    key: String,
}

/// Rule 4's refusal.
const UNAUTHORIZED: &str = "You are not authorized to use this Bot's tools. This MCP server is another Bot's: `bot_name` must be your own name, and you may use only the server that is yours.";

/// How long a Bot's scope is kept with no request (rule 2).
const IDLE: Duration = Duration::from_secs(300);

/// What the server tells a client of itself.
const INSTRUCTIONS: &str = "The tools of one Diverge agent, for the one Grok Bot it is. Every tool takes an object of exactly two members: `bot_name`, which is the Bot's own name, and `arguments`, which holds the tool's own arguments. Only the Bot this server is for may use it.";

/// One Bot's connect scope (rule 2).
struct Scope {
    /// The scope, on the Bot's agent.
    agent: connect::client::execute::ExecuteHandle,
    /// When it last answered a request.
    used: Mutex<Instant>,
    /// Turned `true` when it ends, which ends every listen stream on it.
    ended: signal::Sender<bool>,
    /// The agent's tools, as last listed on this scope: rule 11.
    tools: Mutex<Option<Vec<Tool>>>,
    /// The agent's resources, as last listed on this scope: rule 11.
    resources: Mutex<Option<Vec<Resource>>>,
}

/// Rule 11: the scope's tools listed again. Where they cannot be, the
/// scope holds none, and the next list asks.
async fn refresh_tools(scope: &Scope) {
    let mut held = scope.tools.lock().await;
    *held = match scope.agent.list_tools(None).await {
        Ok(listed) => Some(listed.tools),
        Err(error) => {
            eprintln!("mcp: the agent's tools could not be listed again: {error}");
            None
        }
    };
}

/// Rule 11: the scope's resources listed again; none held where they
/// cannot be.
async fn refresh_resources(scope: &Scope) {
    let mut held = scope.resources.lock().await;
    *held = match scope.agent.list_resources(None).await {
        Ok(listed) => Some(listed.resources),
        Err(error) => {
            eprintln!("mcp: the agent's resources could not be listed again: {error}");
            None
        }
    };
}

/// The open scopes, each by its Bot's template.
static SCOPES: tokio::sync::Mutex<Option<HashMap<String, Arc<Scope>>>> = tokio::sync::Mutex::const_new(None);

/// Rule 2: held while a Bot's scope is being opened, each by its Bot's
/// template: an authorizer may take long over one, and no other Bot
/// waits for it.
static OPENING: tokio::sync::Mutex<Option<HashMap<String, Arc<Mutex<()>>>>> = tokio::sync::Mutex::const_new(None);

/// One Bot's listeners (rules 2 and 7): its sessions, each with its id to
/// close it by, and its listen streams, each by an id of the proxy's.
#[derive(Default)]
struct Listeners {
    sessions: Vec<(Peer<RoleServer>, Option<SessionId>)>,
    streams: HashMap<u64, SubscriptionSink>,
}

/// Every Bot's listeners, by its template.
static LISTENERS: tokio::sync::Mutex<Option<HashMap<String, Listeners>>> = tokio::sync::Mutex::const_new(None);

/// The sessions, to close them by when a scope ends (rule 2).
static SESSIONS: OnceCell<Arc<LocalSessionManager>> = OnceCell::const_new();

/// An id for one listen stream.
fn minted() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Whether the Bot of `template` has a listener: a session whose
/// transport is open, or a listen stream. Sessions closed are dropped.
async fn listened(template: &str) -> bool {
    let mut listeners = LISTENERS.lock().await;
    let Some(held) = listeners.get_or_insert_with(HashMap::new).get_mut(template) else { return false };
    held.sessions.retain(|(peer, _)| !peer.is_transport_closed());
    !held.sessions.is_empty() || !held.streams.is_empty()
}

/// Rule 2: every session of the Bot of `template` closed, its scope
/// having ended, so that it connects again.
async fn closed(template: &str) {
    let sessions: Vec<SessionId> = {
        let mut listeners = LISTENERS.lock().await;
        listeners.get_or_insert_with(HashMap::new).get_mut(template).map(|held| held.sessions.drain(..).filter_map(|(_, session)| session).collect()).unwrap_or_default()
    };
    if let Some(manager) = SESSIONS.get() {
        for session in sessions {
            let _ = manager.close_session(&session).await;
        }
    }
}

/// The routes: the server at [`PATH`] and beneath it, behind rule 1.
pub fn routes() -> Router {
    let sessions = crate::sessions();
    let _ = SESSIONS.set(Arc::clone(&sessions));
    let served = StreamableHttpService::new(|| Ok(Proxy), sessions, StreamableHttpServerConfig::default());
    Router::new().nest_service(PATH, served).route(WEBHOOK, axum::routing::post(webhook)).layer(axum::middleware::from_fn(keyed))
}

/// Rule 9.
async fn webhook(axum::Extension(bot): axum::Extension<Bot>, body: axum::body::Bytes) -> Response {
    let answer = |status: StatusCode, body: Value| (status, axum::Json(body)).into_response();
    let set = match serde_json::from_slice::<Set>(&body) {
        Ok(set) if !set.url.trim().is_empty() && !set.key.trim().is_empty() => set,
        _ => {
            eprintln!("mcp: {} sent its webhook, and it was refused: not `url` and `key`", bot.bot_name);
            return answer(StatusCode::BAD_REQUEST, json!({ "set": false, "error": "the body is `{\"url\":…,\"key\":…}`, and neither is empty" }));
        }
    };
    let url = set.url.trim().to_string();
    match store::set_webhook(&bot.template, &store::Webhook { url: url.clone(), key: set.key.trim().to_string() }).await {
        Ok(true) => {
            eprintln!("mcp: {} set its webhook", bot.bot_name);
            answer(StatusCode::OK, json!({ "set": true, "url": url }))
        }
        Ok(false) => answer(StatusCode::CONFLICT, json!({ "set": false, "error": "this Bot is no longer served" })),
        Err(why) => answer(StatusCode::SERVICE_UNAVAILABLE, json!({ "set": false, "error": why })),
    }
}

/// A refusal before MCP: the status, and why.
fn turned_away(status: StatusCode, why: &str) -> Response {
    let body = json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32001, "message": why } });
    (status, [(header::CONTENT_TYPE, "application/json"), (header::WWW_AUTHENTICATE, "Bearer")], body.to_string()).into_response()
}

/// Rule 1: the request's Bot, put where the handlers read it.
async fn keyed(mut request: Request, next: Next) -> Response {
    let key = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, key)| key.trim().to_string())
        .filter(|key| !key.is_empty());
    // Rule 8: where a request came from, and what sent it.
    let from = {
        let said = |name: &str| request.headers().get(name).and_then(|value| value.to_str().ok()).unwrap_or("-");
        format!("from {} ({})", said("x-forwarded-for"), said("user-agent"))
    };
    let Some(key) = key else {
        eprintln!("mcp: turned away, no key; {from}");
        return turned_away(StatusCode::UNAUTHORIZED, "this MCP server takes a Bot's key: send `Authorization: Bearer <key>`");
    };
    match store::by_key(&key).await {
        Ok(Some(bot)) => {
            request.extensions_mut().insert(bot);
            next.run(request).await
        }
        Ok(None) => {
            eprintln!("mcp: turned away, a key no Bot has; {from}");
            turned_away(StatusCode::UNAUTHORIZED, "no Bot has this key")
        }
        Err(why) => turned_away(StatusCode::SERVICE_UNAVAILABLE, &format!("the Bots could not be read: {why}")),
    }
}

/// Rule 1: the Bot the request is of, as [`keyed`] found it.
fn bot(extensions: &rmcp::model::Extensions) -> Result<Bot, ErrorData> {
    extensions.get::<Parts>().and_then(|parts| parts.extensions.get::<Bot>()).cloned().ok_or_else(|| ErrorData::invalid_request("no Bot's key came with the request", None))
}

/// Rule 2: the scope let go of, where it is still the Bot's.
async fn gone(template: &str, scope: &Arc<Scope>) {
    {
        let mut scopes = SCOPES.lock().await;
        if let Some(scopes) = scopes.as_mut()
            && scopes.get(template).is_some_and(|held| Arc::ptr_eq(held, scope))
        {
            scopes.remove(template);
        }
    }
    scope.ended.send_replace(true);
    let _ = scope.agent.disconnect().await;
}

/// Rule 2: the Bot's scope, where it has one open.
async fn held(template: &str) -> Option<Arc<Scope>> {
    let scope = SCOPES.lock().await.as_ref()?.get(template).cloned()?;
    *scope.used.lock().await = Instant::now();
    Some(scope)
}

/// Rule 2: a connect scope on the Bot's agent.
async fn connected(bot: &Bot) -> Result<connect::client::execute::ExecuteHandle, Unasked> {
    use connect::client::execute::ExecuteError;
    const DOING: &str = "let the Bot use its agent's tools";
    let handle = bots::handle().await.map_err(|why| Unasked::Undone(format!("the civilization was not reached: {why}")))?;
    let request = connect::client::request::Frame {
        justification: Some(format!("To let the Grok Bot `{}` use its agent's tools.", bot.bot_name)),
        agent: reference::Agent::TemplateIndex { template: bot.template.clone(), index: bot.agent_index },
        relay: None,
    };
    match connect::client::execute::execute(&handle, &request).await {
        Ok(agent) => Ok(agent),
        Err(ExecuteError::Unauthorized) => Err(Unasked::unauthorized(DOING, None)),
        Err(ExecuteError::UnauthorizedWithMessage(message)) => Err(Unasked::unauthorized(DOING, Some(message))),
        Err(ExecuteError::UnauthorizedWithError(error)) => Err(Unasked::undecided(DOING, error)),
        Err(ExecuteError::NotFound) => Err(Unasked::Refused("the Bot's agent exists no more".to_string())),
        Err(ExecuteError::Civilization(error)) => Err(Unasked::Failed(format!("the Bot's agent could not be connected to: {}", error.0))),
        Err(error) => {
            bots::forget().await;
            let why = format!("the Bot's agent could not be connected to: {error}");
            Err(if matches!(error, ExecuteError::Send(_)) { Unasked::Undone(why) } else { Unasked::Failed(why) })
        }
    }
}

/// Rule 2: the Bot's scope, opened where it has none.
async fn upstream(bot: &Bot) -> Result<Arc<Scope>, ErrorData> {
    if let Some(scope) = held(&bot.template).await {
        return Ok(scope);
    }
    let opening = Arc::clone(OPENING.lock().await.get_or_insert_with(HashMap::new).entry(bot.template.clone()).or_default());
    let _one = opening.lock().await;
    // Whoever held it may have opened one.
    if let Some(scope) = held(&bot.template).await {
        return Ok(scope);
    }
    let agent = bots::once_more!(connected(bot)).map_err(|unasked| ErrorData::internal_error(unasked.why().to_string(), None))?;
    let scope = Arc::new(Scope { agent, used: Mutex::new(Instant::now()), ended: signal::Sender::new(false), tools: Mutex::new(None), resources: Mutex::new(None) });
    SCOPES.lock().await.get_or_insert_with(HashMap::new).insert(bot.template.clone(), Arc::clone(&scope));
    // Rule 11: the lists made ready before anyone asks.
    tokio::spawn({
        let scope = Arc::clone(&scope);
        async move {
            tokio::join!(refresh_tools(&scope), refresh_resources(&scope));
        }
    });
    tokio::spawn(notified(bot.template.clone(), Arc::clone(&scope)));
    tokio::spawn(reaped(bot.template.clone(), Arc::clone(&scope)));
    Ok(scope)
}

/// Rule 7: one notification, sent on to every listener of the Bot of
/// `template`.
async fn broadcast(template: &str, notification: ServerNotification) {
    let (peers, streams): (Vec<Peer<RoleServer>>, Vec<SubscriptionSink>) = {
        let mut listeners = LISTENERS.lock().await;
        let held = listeners.get_or_insert_with(HashMap::new).entry(template.to_string()).or_default();
        held.sessions.retain(|(peer, _)| !peer.is_transport_closed());
        (held.sessions.iter().map(|(peer, _)| peer.clone()).collect(), held.streams.values().cloned().collect())
    };
    for peer in peers {
        let _ = peer.send_notification(notification.clone()).await;
    }
    for stream in streams {
        let _ = stream.send(notification.clone()).await;
    }
}

/// Rules 7 and 11: the scope's notifications, sent on to the Bot's
/// listeners, until the scope ends.
async fn notified(template: String, scope: Arc<Scope>) {
    if let Ok(mut notifications) = scope.agent.notifications().await {
        while let Some(Ok(notification)) = notifications.next().await {
            // One that was too large to send, which says nothing.
            let Some(notification) = notification else { continue };
            match notification {
                // Rule 11: the list is listed again first, and the change
                // said once it is held, so that the Bot's next list is
                // answered at once.
                ServerNotification::ToolListChangedNotification(_) => {
                    let (template, scope) = (template.clone(), Arc::clone(&scope));
                    tokio::spawn(async move {
                        refresh_tools(&scope).await;
                        broadcast(&template, notification).await;
                    });
                }
                ServerNotification::ResourceListChangedNotification(_) => {
                    let (template, scope) = (template.clone(), Arc::clone(&scope));
                    tokio::spawn(async move {
                        refresh_resources(&scope).await;
                        broadcast(&template, notification).await;
                    });
                }
                notification => broadcast(&template, notification).await,
            }
        }
    }
    // The notifications ended, which is the scope's end or its fault.
    // Every listener of the Bot ends with it, and connects again onto a
    // new one; a request opens another.
    gone(&template, &scope).await;
    closed(&template).await;
}

/// Rule 2: the scope closed once it has gone [`IDLE`].
async fn reaped(template: String, scope: Arc<Scope>) {
    loop {
        tokio::time::sleep(Duration::from_secs(30)).await;
        let held = {
            let scopes = SCOPES.lock().await;
            scopes.as_ref().and_then(|scopes| scopes.get(&template)).is_some_and(|held| Arc::ptr_eq(held, &scope))
        };
        if !held {
            return;
        }
        if scope.used.lock().await.elapsed() >= IDLE && !listened(&template).await {
            gone(&template, &scope).await;
            return;
        }
    }
}

/// One exchange on the Bot's scope (rule 2). `$again` is whether an
/// exchange the scope did not answer is asked once more, on a new
/// scope: a list or a read is, a call is not (rule 5). What the civilization
/// refuses is the answer, and is never asked again.
macro_rules! ask {
    ($bot:expr, $again:expr, |$scope:ident| $exchange:expr) => {{
        let mut again: bool = $again;
        loop {
            let $scope = upstream($bot).await?;
            match $exchange.await {
                Ok(answer) => break Ok(answer),
                Err(UnaryError::Refused(error)) => break Err(error),
                Err(error) => {
                    gone(&$bot.template, &$scope).await;
                    if !std::mem::replace(&mut again, false) {
                        break Err(ErrorData::internal_error(format!("the Bot's agent did not answer: {error}"), None));
                    }
                }
            }
        }
    }};
}

/// Rule 11: the agent's tools, as the Bot's scope holds them; listed,
/// once, where it holds none. Lists asked for meanwhile wait for that
/// one.
async fn tools(bot: &Bot) -> Result<Vec<Tool>, ErrorData> {
    let scope = upstream(bot).await?;
    let mut held = scope.tools.lock().await;
    if let Some(tools) = held.as_ref() {
        return Ok(tools.clone());
    }
    let listed: ListToolsResult = ask!(bot, true, |scope| scope.agent.list_tools(None))?;
    *held = Some(listed.tools.clone());
    Ok(listed.tools)
}

/// Rule 11: the agent's resources, as the Bot's scope holds them;
/// listed, once, where it holds none.
async fn resources(bot: &Bot) -> Result<Vec<Resource>, ErrorData> {
    let scope = upstream(bot).await?;
    let mut held = scope.resources.lock().await;
    if let Some(resources) = held.as_ref() {
        return Ok(resources.clone());
    }
    let listed: ListResourcesResult = ask!(bot, true, |scope| scope.agent.list_resources(None))?;
    *held = Some(listed.resources.clone());
    Ok(listed.resources)
}

/// Rule 3: a tool's input, wrapped. What the tool's own schema defines
/// at its root, a wrapped schema refers to from the same root, so the
/// definitions are moved up with it.
fn wrapped(bot_name: &str, mut input: JsonObject) -> JsonObject {
    input.remove("$schema");
    let mut schema = JsonObject::new();
    for definitions in ["$defs", "definitions"] {
        if let Some(defined) = input.remove(definitions) {
            schema.insert(definitions.to_string(), defined);
        }
    }
    schema.insert("type".to_string(), json!("object"));
    schema.insert(
        "properties".to_string(),
        json!({
            "bot_name": { "type": "string", "description": format!("Your own name. This server is the Bot {bot_name}'s: only that Bot may use it, and it gives this as {bot_name:?}.") },
            "arguments": Value::Object(input),
        }),
    );
    schema.insert("required".to_string(), json!(["bot_name", "arguments"]));
    schema.insert("additionalProperties".to_string(), json!(false));
    schema
}

/// Rule 10: an id for one call or read, the tool's own.
fn numbered(what: &str) -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!("{what}{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// Rule 10: one member of a result, as JSON; null where it has none.
fn member(result: &impl serde::Serialize, name: &str) -> Value {
    serde_json::to_value(result).ok().and_then(|value| value.get(name).cloned()).unwrap_or(Value::Null)
}

/// A tool's error result, with why.
fn failed(why: impl Into<String>) -> CallToolResponse {
    CallToolResponse::from(CallToolResult::error(vec![ContentBlock::text(why.into())]))
}

/// The server: stateless, every Bot's.
#[derive(Debug, Clone, Default)]
pub struct Proxy;

impl ServerHandler for Proxy {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_resources().enable_resources_list_changed().enable_tools().enable_tool_list_changed().build())
            .with_server_info(Implementation::new("grok-bot-unofficial-tool", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    /// Rule 2: a session of 2025-11-25 or before listens from the moment
    /// it initializes, so the Bot's scope is opened for it first; where it
    /// cannot be, the initialize fails, saying why.
    async fn initialize(&self, request: InitializeRequestParams, context: RequestContext<RoleServer>) -> Result<InitializeResult, ErrorData> {
        let bot = bot(&context.extensions)?;
        upstream(&bot).await?;
        context.peer.set_peer_info(request.clone());
        self.negotiate_initialize(&request)
    }

    /// Rules 2 and 7: the session, kept for the Bot's notifications, by
    /// its id, to be closed when the Bot's scope ends.
    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        let Ok(bot) = bot(&context.extensions) else { return };
        eprintln!("mcp: {} opened a session", bot.bot_name);
        let session = context.extensions.get::<Parts>().and_then(|parts| parts.headers.get(HEADER_SESSION_ID)).and_then(|value| value.to_str().ok()).map(SessionId::from);
        {
            let mut listeners = LISTENERS.lock().await;
            let held = listeners.get_or_insert_with(HashMap::new).entry(bot.template.clone()).or_default();
            held.sessions.retain(|(peer, _)| !peer.is_transport_closed());
            held.sessions.push((context.peer, session.clone()));
        }
        // The scope may have ended between the initialize and now: it is
        // opened again, and where it cannot be, the session is closed.
        if upstream(&bot).await.is_err()
            && let (Some(manager), Some(session)) = (SESSIONS.get(), session)
        {
            let _ = manager.close_session(&session).await;
        }
    }

    /// Rule 7: a client of 2026-07-28 hears the Bot's notifications on a
    /// listen stream. Whatever it asks for is accepted, and rmcp trims it
    /// to what [`get_info`](Self::get_info) advertises.
    fn accepted_subscription_filter(&self, requested: &SubscriptionFilter) -> Option<SubscriptionFilter> {
        Some(requested.clone())
    }

    /// Rules 2 and 7: one listen stream of the Bot, on the scope it opens
    /// or finds open, for as long as both are. Where the scope cannot be
    /// opened, the listen fails; where it ends, the listen stream does.
    async fn listen(&self, context: SubscriptionContext) -> Result<(), ErrorData> {
        let bot = bot(&context.request_context().extensions)?;
        let scope = upstream(&bot).await?;
        let mut ended = scope.ended.subscribe();
        let id = minted();
        LISTENERS.lock().await.get_or_insert_with(HashMap::new).entry(bot.template.clone()).or_default().streams.insert(id, context.sink().clone());
        eprintln!("mcp: {} opened a listen stream", bot.bot_name);
        let outcome = tokio::select! {
            () = context.cancelled() => Ok(()),
            _ = ended.wait_for(|ended| *ended) => Err(ErrorData::internal_error("the Bot's agent's notifications ended: listen again", None)),
        };
        if let Some(held) = LISTENERS.lock().await.get_or_insert_with(HashMap::new).get_mut(&bot.template) {
            held.streams.remove(&id);
        }
        outcome
    }

    /// Rules 3 and 11.
    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        let bot = bot(&context.extensions)?;
        let mut tools = match tools(&bot).await {
            Ok(tools) => tools,
            Err(error) => {
                eprintln!("mcp: {} listed its tools, and failed: {}", bot.bot_name, error.message);
                return Err(error);
            }
        };
        eprintln!("mcp: {} listed its tools: {}", bot.bot_name, tools.len());
        for tool in &mut tools {
            tool.input_schema = Arc::new(wrapped(&bot.bot_name, (*tool.input_schema).clone()));
        }
        Ok(ListToolsResult::with_all_items(tools))
    }

    /// Rules 4 and 5.
    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let bot = bot(&context.extensions)?;
        let given = request.arguments.unwrap_or_default();
        // Rule 10: a call that is refused is told of with what it gave.
        let refused = |given: &JsonObject, why: &str| {
            watch::emit(&bot.template, Item::ToolRefused { at: item::now(), call: numbered("call"), name: request.name.to_string(), arguments: Value::Object(given.clone()), why: why.to_string() });
        };
        // Rule 4.
        if given.get("bot_name").and_then(Value::as_str) != Some(bot.bot_name.as_str()) {
            eprintln!("mcp: a call of {} on {}'s server was refused: it gave `bot_name` as {}", request.name, bot.bot_name, given.get("bot_name").unwrap_or(&Value::Null));
            refused(&given, UNAUTHORIZED);
            return Ok(failed(UNAUTHORIZED));
        }
        let arguments = match given.get("arguments") {
            Some(Value::Object(arguments)) => arguments.clone(),
            None | Some(Value::Null) => JsonObject::new(),
            Some(_) => {
                refused(&given, "`arguments` is an object: the tool's own arguments");
                return Ok(failed("`arguments` is an object: the tool's own arguments"));
            }
        };
        // Rule 5.
        let name = request.name;
        // Rule 10.
        let call = numbered("call");
        let _open = watch::Call::new(&bot.template);
        watch::emit(&bot.template, Item::ToolCall { at: item::now(), call: call.clone(), name: name.to_string(), arguments: Value::Object(arguments.clone()) });
        let called: Result<CallToolResult, ErrorData> = ask!(&bot, false, |scope| scope.agent.call_tool(CallToolRequestParams::new(name.clone()).with_arguments(arguments.clone())));
        match &called {
            Ok(result) => eprintln!("mcp: {} called {}: {}", bot.bot_name, name, if result.is_error == Some(true) { "the tool's error" } else { "done" }),
            Err(error) => eprintln!("mcp: {} called {}, and it failed: {}", bot.bot_name, name, error.message),
        }
        let (is_error, content, structured_content) = match &called {
            Ok(result) => (result.is_error == Some(true), member(result, "content"), Some(member(result, "structuredContent")).filter(|structured| !structured.is_null())),
            Err(error) => (true, json!([{ "type": "text", "text": error.message }]), None),
        };
        watch::emit(&bot.template, Item::ToolResult { at: item::now(), call, is_error, content, structured_content });
        Ok(CallToolResponse::from(called?))
    }

    /// Rules 6 and 11.
    async fn list_resources(&self, _request: Option<PaginatedRequestParams>, context: RequestContext<RoleServer>) -> Result<ListResourcesResult, ErrorData> {
        let bot = bot(&context.extensions)?;
        eprintln!("mcp: {} listed its resources", bot.bot_name);
        Ok(ListResourcesResult::with_all_items(resources(&bot).await?))
    }

    /// Rule 6.
    async fn list_resource_templates(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListResourceTemplatesResult, ErrorData> {
        Ok(ListResourceTemplatesResult::with_all_items(Vec::new()))
    }

    /// Rule 6.
    async fn read_resource(&self, request: ReadResourceRequestParams, context: RequestContext<RoleServer>) -> Result<ReadResourceResponse, ErrorData> {
        let bot = bot(&context.extensions)?;
        let uri = request.uri;
        eprintln!("mcp: {} read {uri}", bot.bot_name);
        // Rule 10.
        let id = numbered("read");
        let _open = watch::Call::new(&bot.template);
        watch::emit(&bot.template, Item::ResourceRead { at: item::now(), read: id.clone(), uri: uri.to_string() });
        let read: Result<_, ErrorData> = ask!(&bot, true, |scope| scope.agent.read_resource(ReadResourceRequestParams::new(uri.clone())));
        let (is_error, contents) = match &read {
            Ok(result) => (false, member(result, "contents")),
            Err(error) => (true, json!(error.message)),
        };
        watch::emit(&bot.template, Item::ResourceResult { at: item::now(), read: id, is_error, contents });
        Ok(ReadResourceResponse::from(read?))
    }
}
