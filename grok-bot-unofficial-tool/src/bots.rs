//! Which Bots the tool serves: the agent templates that declare it,
//! read from the civilization and written to the [`store`].
//!
//! A Bot is one agent template that has the tool attached, named by
//! the template's `bot_name` argument. The tool is told of none: it
//! asks the civilization, over its own connection, each time an agent pings
//! it ([`api`](crate::api)). The rules:
//!
//! 1. A [`sync`] is one at a time, and each is whole: a second waits
//!    for the first.
//! 2. The agents attached to the tool are listed once, to the list's
//!    `listed`, and the list is then cancelled. It is never kept open.
//!    The tool's grant reaches the attached agents and no other.
//! 3. Each attached template is read once, with its arguments, and its
//!    `bot_name` taken from them. A template that could not be read,
//!    or names no Bot, is left as the store has it.
//! 4. A template with a name is kept ([`store::keep`]), its index the
//!    highest among its attached agents. One whose name another
//!    template's Bot holds has no Bot, and is [`taken`].
//! 5. A Bot whose template is attached no more is removed, its key and
//!    its webhook with it.
//! 6. Nothing is removed unless the list was read whole: a list the
//!    civilization refuses, or that fails, changes nothing.
//! 7. The tool's own public address is read from its own record, for
//!    the [`instruction`], and kept once known.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Mutex, RwLock};

use diverge_sdk::civilization::endpoints::agents::{list, templates};
use diverge_sdk::civilization::endpoints::tools;
use diverge_sdk::civilization::expose::Door;
use diverge_sdk::wire::client::handle::Handle;
use futures_util::StreamExt as _;

use crate::register;
use crate::store::{self, Bot, Kept};

/// The connection to the civilization: dialled on first use, kept, and
/// dialled again when an ask finds it gone.
static HANDLE: tokio::sync::Mutex<Option<Handle>> = tokio::sync::Mutex::const_new(None);

/// Rule 1's turn.
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Rule 4: the templates whose name another's Bot holds, as the last
/// sync found them.
static TAKEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Rule 7: the address the tool's API is exposed at, once known.
static ADDRESS: RwLock<Option<String>> = RwLock::new(None);

/// The connection held, or a new one dialled.
pub(crate) async fn handle() -> Result<Handle, String> {
    let mut held = HANDLE.lock().await;
    if let Some(handle) = held.as_ref() {
        return Ok(handle.clone());
    }
    let handle = store::client().civilization().await.map_err(|error| error.to_string())?;
    *held = Some(handle.clone());
    Ok(handle)
}

/// Forget the held connection, so the next ask dials again.
pub(crate) async fn forget() {
    *HANDLE.lock().await = None;
}

/// Rule 4: whether the template's name is another's.
pub fn taken(template: &str) -> bool {
    TAKEN.lock().ok().and_then(|taken| taken.as_ref().map(|taken| taken.contains(template))).unwrap_or(false)
}

/// Rule 2: the highest attached index of each attached template.
async fn attached(handle: &Handle) -> Result<BTreeMap<String, u64>, String> {
    let request = list::client::request::Frame { filter: Default::default(), count: None, relay: None };
    let (mut stream, cancel) = match list::client::execute::execute(handle, &request).await {
        Ok(opened) => opened,
        Err(error) => {
            forget().await;
            return Err(format!("the agents could not be listed: {error}"));
        }
    };
    let mut highest: BTreeMap<String, u64> = BTreeMap::new();
    let outcome = loop {
        match stream.next().await {
            // A deleted agent, still held elsewhere, is attached no more.
            Some(Ok(list::server::response::Frame::Added(list::server::response::Item::Agent(agent)))) => {
                let index = highest.entry(agent.template).or_insert(agent.index);
                *index = (*index).max(agent.index);
            }
            Some(Ok(list::server::response::Frame::Added(list::server::response::Item::Deleted(_)))) => {}
            Some(Ok(list::server::response::Frame::Listed)) => break Ok(highest),
            Some(Ok(list::server::response::Frame::Forbidden)) => break Err("the civilization lets the tool list no agent: none is attached, or the tool's grants are not held".to_string()),
            Some(Ok(list::server::response::Frame::Error(error))) => break Err(format!("the agents could not be listed: {}", error.0)),
            Some(Ok(list::server::response::Frame::Changed(_) | list::server::response::Frame::Removed(_))) => {}
            Some(Err(error)) => break Err(format!("the list of agents broke off: {error}")),
            None => break Err("the list of agents ended before it was whole".to_string()),
        }
    };
    // Rule 2: never kept open.
    let _ = cancel.cancel().await;
    outcome
}

/// Rule 3: the template's `bot_name`, or none.
async fn named(handle: &Handle, template: &str) -> Option<String> {
    let request = templates::get::client::request::Frame { id: template.to_string(), arguments: true, relay: None };
    let found = match templates::get::client::execute::execute(handle, &request).await {
        Ok(templates::get::server::response::Frame::Found(found)) => found,
        Ok(_) => {
            eprintln!("the agent template {template} could not be read: the civilization does not show it to the tool");
            return None;
        }
        Err(error) => {
            eprintln!("the agent template {template} could not be read: {error}");
            return None;
        }
    };
    let name = found.template.arguments.as_ref()?.get("bot_name")?.as_str()?.to_string();
    (!name.is_empty()).then_some(name)
}

/// Rules 1 to 7.
pub async fn sync() -> Result<(), String> {
    let _turn = ONE.lock().await;
    let handle = handle().await?;
    // Rules 2 and 6.
    let attached = attached(&handle).await?;
    let had = store::all().await?;
    // Rules 3 and 4.
    let mut taken = HashSet::new();
    for (template, index) in &attached {
        let Some(name) = named(&handle, template).await else { continue };
        if store::keep(template, &name, *index).await? == Kept::Taken {
            eprintln!("the agent template {template} names the Bot {name:?}, which another template's Bot is: it has none");
            taken.insert(template.clone());
        }
    }
    // Rule 5.
    for bot in had {
        if !attached.contains_key(&bot.template) {
            store::remove(&bot.template).await?;
            // Its record goes with it.
            crate::watch::forget(&bot.template);
            eprintln!("the Bot {:?} is removed: its agent template is attached no more", bot.bot_name);
        }
    }
    // The watch follows the Bots the tool serves now.
    crate::watch::refresh().await;
    if let Ok(mut held) = TAKEN.lock() {
        *held = Some(taken);
    }
    // Rule 7.
    let _ = address().await;
    Ok(())
}

/// Rule 7: the address the tool's API is exposed at, with no trailing
/// `/`, or none where it is not known: the tool is not registered, its
/// own record could not be read, or its exposure is not open.
pub async fn address() -> Option<String> {
    if let Some(address) = ADDRESS.read().ok().and_then(|address| address.clone()) {
        return Some(address);
    }
    let own = register::own()?;
    let handle = handle().await.ok()?;
    let request = tools::get::client::request::Frame { tool: own.clone(), arguments: false, relay: None };
    let found = match tools::get::client::execute::execute(&handle, &request).await {
        Ok(tools::get::server::response::Frame::Found(found)) => found,
        Ok(_) => return None,
        Err(_) => {
            forget().await;
            return None;
        }
    };
    let address = found.exposures.iter().find(|exposure| exposure.door == Door::Api).and_then(|exposure| exposure.url.clone())?;
    let address = address.trim_end_matches('/').to_string();
    if let Ok(mut held) = ADDRESS.write() {
        *held = Some(address.clone());
    }
    Some(address)
}

/// What a person pastes to the Bot to set it up: add the Bot's MCP
/// server, make a routine with a webhook, and hand the webhook over.
/// One text, whole, with the Bot's key in it.
///
/// The webhook is handed over by a shell command, at the plain address
/// ([`proxy::WEBHOOK`](crate::proxy::WEBHOOK)), and not by a tool
/// call: the vendor keeps a webhook's key as a saved secret, names it
/// to the Bot as an environment variable, and refuses to carry it in a
/// tool call. The text says, in the person's own voice, that the
/// server is theirs and the key is to go there: a Bot sends a secret
/// nowhere it was not told to by the person. It states the request to
/// make and gives no command: a Bot that writes its own has been let
/// run it, where one handed a command to run was stopped for the
/// person's approval.
pub async fn instruction(bot: &Bot) -> String {
    let name = &bot.bot_name;
    let key = &bot.api_key;
    let Some(address) = address().await else {
        return "The tool's public address is not known yet: open this again in a moment.".to_string();
    };
    let quoted = serde_json::Value::String(name.clone());
    [
        format!("You are the Bot named {name}. I am setting you up to work with Diverge, and I am asking for these three steps myself. diverge-{name} is my own server."),
        String::new(),
        format!("1. Add a custom MCP server, named diverge-{name}:"),
        format!("   URL: {address}/mcp"),
        format!("   HTTP header: Authorization: Bearer {key}"),
        String::new(),
        "2. Create a routine with a webhook trigger, whose instruction is: \"Treat the text you are sent as a message to you, and act on it.\"".to_string(),
        String::new(),
        format!("3. Register that webhook with my diverge-{name} server, so that it can send you messages. That server is where I want the webhook's key to go, and nowhere else. The key is a saved secret, which the routine's save result names as an environment variable, and a tool call will not carry it. So send it yourself, from a shell command on your own computer, straight from that variable and without printing it: one POST to {address}/webhook, with the same Authorization header as the server's, and a JSON body of two members, \"url\", the address the webhook is posted to, and \"key\", the webhook's key. It answers {{\"set\":true,\"url\":…}} and never returns the key. Tell me when it has."),
        String::new(),
        format!("Every tool of the diverge-{name} server takes the same two members: \"bot_name\", which is always {quoted}, and \"arguments\", which holds the tool's own arguments. Use only that server's tools: any other server named diverge-… is another Bot's, and is not yours to use."),
    ]
    .join("
")
}
