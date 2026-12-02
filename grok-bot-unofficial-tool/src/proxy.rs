//! The MCP server the public reaches, beneath `/api/mcp`: each Bot's
//! own, through which it uses its agent's tools.
//!
//! The agent declares the tool with its API exposed on a provider, so
//! `/api` has a public URL, and that URL's `/mcp` is this path. A Grok
//! Bot adds it as an MCP server. A Bot sends nothing of its own that
//! says which Bot it is, so each is given a key to send, and the key
//! is the Bot. What the server answers with is not the tool's: it is
//! what the daemon serves the Bot's agent, asked for over a connect
//! scope on that agent. The rules:
//!
//! 1. Every request carries `Authorization: Bearer <key>`, a Bot's key
//!    ([`store`](crate::store)). One with none, or with a key no Bot
//!    has, is `401`, before anything of MCP is read. The Bot is the
//!    key's, on every request, whatever a session began with.
//! 2. A Bot's requests are answered from one connect scope on its
//!    agent, the template's highest-numbered attached one: opened at
//!    the first request that needs it, shared by every session of the
//!    Bot, and closed once [`IDLE`] has passed with no request. While
//!    it is open the agent's container is held up. A scope found gone
//!    is opened again.
//! 3. The tools are the agent's, each with its input wrapped: an
//!    object of exactly two members, `bot_name`, a string, and
//!    `arguments`, the tool's own input. Beside them is one tool of
//!    the server's own, [`SET`], wrapped the same.
//! 4. A call whose `bot_name` is not the Bot's own name, exactly, is
//!    the tool's error result, [`UNAUTHORIZED`], and reaches nothing.
//!    An account's Bots are all shown every Bot's server, and nothing
//!    the vendor sends tells them apart: this is an honor rule, by
//!    which a Bot that would use another's tools has to say it is the
//!    other.
//! 5. Otherwise a call's `arguments` are the arguments the agent's
//!    tool is called with, and its result is returned as it came. A
//!    call is asked once and never again, whatever became of it.
//! 6. [`SET`] takes `url` and `key`, neither empty, and keeps them as
//!    the Bot's webhook, in place of any it had.
//! 7. The resources are the agent's, listed and read as they are. No
//!    `bot_name` can be asked of a read, so rule 4 does not hold for
//!    them. There are no resource templates: the daemon carries none.
//! 8. What the agent's tools notify of is sent to every session the
//!    Bot has open, while its scope is.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::Request;
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use diverge_sdk::daemon::endpoints::agents::connect;
use diverge_sdk::daemon::reference;
use diverge_sdk::provider::endpoints::containers::client::UnaryError;
use futures_util::StreamExt as _;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, JsonObject, ListResourceTemplatesResult, ListResourcesResult, ListToolsResult, PaginatedRequestParams, ReadResourceRequestParams,
    ReadResourceResponse, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::{NotificationContext, Peer, RequestContext};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::bots;
use crate::store::{self, Bot, Webhook};

/// The path of the server.
pub const PATH: &str = "/api/mcp";

/// Rule 6's tool.
const SET: &str = "set_webhook";

/// Rule 4's refusal.
const UNAUTHORIZED: &str = "You are not authorized to use this Bot's tools. This MCP server is another Bot's: `bot_name` must be your own name, and you may use only the server that is yours.";

/// How long a Bot's scope is kept with no request (rule 2).
const IDLE: Duration = Duration::from_secs(300);

/// What the server tells a client of itself.
const INSTRUCTIONS: &str = "The tools of one Diverge agent, for the one Grok Bot it is. Every tool takes an object of exactly two members: `bot_name`, which is the Bot's own name, and `arguments`, which holds the tool's own arguments. Only the Bot this server is for may use it.";

/// What [`SET`] takes, inside `arguments`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Set {
    /// The address the routine's webhook is called at, shown as
    /// "POST to" in the Grok Bot app.
    url: String,
    /// The key of the same webhook, sent as its bearer token.
    key: String,
}

/// One Bot's connect scope (rule 2).
struct Scope {
    /// The scope, on the Bot's agent.
    agent: connect::client::execute::ExecuteHandle,
    /// When it last answered a request.
    used: Mutex<Instant>,
}

/// The open scopes, each by its Bot's template.
static SCOPES: tokio::sync::Mutex<Option<HashMap<String, Arc<Scope>>>> = tokio::sync::Mutex::const_new(None);

/// The open sessions, each Bot's by its template (rule 8).
static PEERS: Mutex<Option<HashMap<String, Vec<Peer<RoleServer>>>>> = Mutex::new(None);

/// The routes: the server at [`PATH`] and beneath it, behind rule 1.
pub fn routes() -> Router {
    let served = StreamableHttpService::new(|| Ok(Proxy), Arc::new(LocalSessionManager::default()), StreamableHttpServerConfig::default());
    Router::new().nest_service(PATH, served).layer(axum::middleware::from_fn(keyed))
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
    let Some(key) = key else {
        return turned_away(StatusCode::UNAUTHORIZED, "this MCP server takes a Bot's key: send `Authorization: Bearer <key>`");
    };
    match store::by_key(&key).await {
        Ok(Some(bot)) => {
            request.extensions_mut().insert(bot);
            next.run(request).await
        }
        Ok(None) => turned_away(StatusCode::UNAUTHORIZED, "no Bot has this key"),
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
    let _ = scope.agent.disconnect().await;
}

/// Rule 2: the Bot's scope, opened where it has none.
async fn upstream(bot: &Bot) -> Result<Arc<Scope>, ErrorData> {
    let mut scopes = SCOPES.lock().await;
    let scopes = scopes.get_or_insert_with(HashMap::new);
    if let Some(scope) = scopes.get(&bot.template) {
        if let Ok(mut used) = scope.used.lock() {
            *used = Instant::now();
        }
        return Ok(Arc::clone(scope));
    }
    let handle = bots::handle().await.map_err(|why| ErrorData::internal_error(format!("the daemon was not reached: {why}"), None))?;
    let request = connect::client::request::Frame { agent: reference::Agent::TemplateIndex { template: bot.template.clone(), index: bot.agent_index }, relay: None };
    let agent = match connect::client::execute::execute(&handle, &request).await {
        Ok(agent) => agent,
        Err(error) => {
            bots::forget().await;
            return Err(ErrorData::internal_error(format!("the Bot's agent could not be connected to: {error}"), None));
        }
    };
    let scope = Arc::new(Scope { agent, used: Mutex::new(Instant::now()) });
    scopes.insert(bot.template.clone(), Arc::clone(&scope));
    tokio::spawn(notified(bot.template.clone(), Arc::clone(&scope)));
    tokio::spawn(reaped(bot.template.clone(), Arc::clone(&scope)));
    Ok(scope)
}

/// Rule 8: the scope's notifications, sent on to the Bot's sessions,
/// until the scope ends.
async fn notified(template: String, scope: Arc<Scope>) {
    if let Ok(mut notifications) = scope.agent.notifications().await {
        while let Some(Ok(notification)) = notifications.next().await {
            let peers: Vec<Peer<RoleServer>> = match PEERS.lock() {
                Ok(mut peers) => {
                    let held = peers.get_or_insert_with(HashMap::new).entry(template.clone()).or_default();
                    held.retain(|peer| !peer.is_transport_closed());
                    held.clone()
                }
                Err(_) => Vec::new(),
            };
            for peer in peers {
                let _ = peer.send_notification(notification.clone()).await;
            }
        }
    }
    // The notifications ended, which is the scope's end or its fault:
    // the next request opens another.
    gone(&template, &scope).await;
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
        if scope.used.lock().map(|used| used.elapsed() >= IDLE).unwrap_or(true) {
            gone(&template, &scope).await;
            return;
        }
    }
}

/// One exchange on the Bot's scope (rule 2). `$again` is whether an
/// exchange the scope did not answer is asked once more, on a new
/// scope: a list or a read is, a call is not (rule 5). What the daemon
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

/// Rule 3's own tool.
fn set(bot_name: &str) -> Tool {
    let input = serde_json::to_value(schemars::schema_for!(Set)).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    Tool::new(
        SET,
        "Set your webhook: the address and the key of one routine's webhook, as the Grok Bot app shows them. Messages sent to you through Diverge are posted to it. It replaces any webhook you set before.",
        Arc::new(wrapped(bot_name, input)),
    )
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

    /// Rule 8: the session, kept for the Bot's notifications.
    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        let Ok(bot) = bot(&context.extensions) else { return };
        if let Ok(mut peers) = PEERS.lock() {
            let held = peers.get_or_insert_with(HashMap::new).entry(bot.template).or_default();
            held.retain(|peer| !peer.is_transport_closed());
            held.push(context.peer);
        }
    }

    /// Rule 3.
    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        let bot = bot(&context.extensions)?;
        let listed: Result<ListToolsResult, ErrorData> = ask!(&bot, true, |scope| scope.agent.list_tools(None));
        let mut tools = listed?.tools;
        for tool in &mut tools {
            tool.input_schema = Arc::new(wrapped(&bot.bot_name, (*tool.input_schema).clone()));
        }
        tools.retain(|tool| tool.name != SET);
        tools.push(set(&bot.bot_name));
        Ok(ListToolsResult::with_all_items(tools))
    }

    /// Rules 4 to 6.
    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let bot = bot(&context.extensions)?;
        let mut given = request.arguments.unwrap_or_default();
        // Rule 4.
        if given.get("bot_name").and_then(Value::as_str) != Some(bot.bot_name.as_str()) {
            return Ok(failed(UNAUTHORIZED));
        }
        let arguments = match given.remove("arguments") {
            Some(Value::Object(arguments)) => arguments,
            None | Some(Value::Null) => JsonObject::new(),
            Some(_) => return Ok(failed("`arguments` is an object: the tool's own arguments")),
        };
        // Rule 6.
        if request.name == SET {
            let Set { url, key } = match serde_json::from_value(Value::Object(arguments)) {
                Ok(set) => set,
                Err(error) => return Ok(failed(format!("the arguments are not what this takes: {error}"))),
            };
            if url.is_empty() || key.is_empty() {
                return Ok(failed("a webhook needs its address and its key, and neither is empty"));
            }
            return Ok(match store::set_webhook(&bot.template, &Webhook { url: url.clone(), key }).await {
                Ok(true) => CallToolResponse::from(CallToolResult::structured(json!({ "set": true, "url": url }))),
                Ok(false) => failed("this Bot is the tool's no more: its agent's template is not attached"),
                Err(why) => failed(format!("the webhook could not be kept: {why}")),
            });
        }
        // Rule 5.
        let name = request.name;
        let called: Result<CallToolResult, ErrorData> = ask!(&bot, false, |scope| scope.agent.call_tool(CallToolRequestParams::new(name.clone()).with_arguments(arguments.clone())));
        Ok(CallToolResponse::from(called?))
    }

    /// Rule 7.
    async fn list_resources(&self, _request: Option<PaginatedRequestParams>, context: RequestContext<RoleServer>) -> Result<ListResourcesResult, ErrorData> {
        let bot = bot(&context.extensions)?;
        ask!(&bot, true, |scope| scope.agent.list_resources(None))
    }

    /// Rule 7.
    async fn list_resource_templates(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListResourceTemplatesResult, ErrorData> {
        Ok(ListResourceTemplatesResult::with_all_items(Vec::new()))
    }

    /// Rule 7.
    async fn read_resource(&self, request: ReadResourceRequestParams, context: RequestContext<RoleServer>) -> Result<ReadResourceResponse, ErrorData> {
        let bot = bot(&context.extensions)?;
        let uri = request.uri;
        let read: Result<_, ErrorData> = ask!(&bot, true, |scope| scope.agent.read_resource(ReadResourceRequestParams::new(uri.clone())));
        Ok(ReadResourceResponse::from(read?))
    }
}
