//! Which Bots the tool serves: one for each agent template whose agent
//! has asked, kept in the [`store`].
//!
//! A Bot is one agent template, and its name is the one the template's
//! agent says with every request ([`api`](crate::api)): the
//! civilization attests which agent that is, and the tool reads no
//! template. The rules:
//!
//! 1. An agent whose template has no Bot is given one, by the name it
//!    says ([`served`]).
//! 2. Where another template's Bot holds the name, the civilization is
//!    asked whether that template still has an agent ([`remains`]).
//!    Where it has one, the name is taken. Where it has none, the Bot is
//!    the asking agent's from then on, with its key and its webhook, so
//!    that it need not be set up again.
//! 3. The Bot's MCP server acts as the agent that asked last, but for
//!    while another has the Bot's run open.
//! 4. What the authorizer refuses is refused for good, with what it said
//!    of it, and is not asked again by itself. What it gave no answer
//!    about, or was never sent, is asked once more ([`Unasked`]).
//! 5. The tool's own public address is read from its own record, for
//!    the [`instruction`], and kept once known. Refused, it is not asked
//!    for again until an agent next asks for its Bot to be set up, or a
//!    person opens the page; not known for any other reason, it is after [`LATER`].

use std::time::{Duration, Instant};

use diverge_sdk::civilization::endpoints::agents::list;
use diverge_sdk::civilization::endpoints::tools;
use diverge_sdk::civilization::expose::Door;
use diverge_sdk::civilization::key::exact;
use diverge_sdk::shared::error::Error;
use diverge_sdk::wire::client::handle::Handle;
use futures_util::StreamExt as _;
use tokio::sync::Mutex;

use crate::register;
use crate::store::{self, Bot};
use crate::watch;

/// The connection to the civilization: dialled on first use, kept, and
/// dialled again when an ask finds it gone.
static HANDLE: Mutex<Option<Handle>> = Mutex::const_new(None);

/// The connection held, or a new one dialled.
pub(crate) async fn handle() -> Result<Handle, String> {
    let mut held = HANDLE.lock().await;
    if let Some(handle) = held.as_ref() {
        return Ok(handle.clone());
    }
    let handle = store::client().await.civilization().await.map_err(|error| error.to_string())?;
    *held = Some(handle.clone());
    Ok(handle)
}

/// Forget the held connection, so the next ask dials again.
pub(crate) async fn forget() {
    *HANDLE.lock().await = None;
}

/// Why the civilization did not do what the tool asked of it (rule 4).
#[derive(Debug, Clone, PartialEq)]
pub enum Unasked {
    /// Refused, for good.
    Refused(String),
    /// The authorizer gave no answer, or nothing was sent: it may be
    /// asked once more.
    Undone(String),
    /// It failed once it was sent.
    Failed(String),
}

impl Unasked {
    /// Refused by the authorizer: the tool may not do `what`, and what
    /// it said of it, if anything.
    pub fn unauthorized(what: &str, message: Option<String>) -> Unasked {
        let message = message.map(|message| format!(": {message}")).unwrap_or_default();
        Unasked::Refused(format!("the Grok Bot tool is not authorized to {what}{message}"))
    }

    /// The authorizer gave no answer, and why.
    pub fn undecided(what: &str, error: Error) -> Unasked {
        Unasked::Undone(format!("whether the Grok Bot tool is authorized to {what} could not be decided: {}", error.0))
    }

    /// Why, as text.
    pub fn why(&self) -> &str {
        match self {
            Unasked::Refused(why) | Unasked::Undone(why) | Unasked::Failed(why) => why,
        }
    }
}

/// Rule 4: `$ask`, and once more where it was not done at all.
macro_rules! once_more {
    ($ask:expr) => {
        match $ask.await {
            Err($crate::bots::Unasked::Undone(_)) => $ask.await,
            asked => asked,
        }
    };
}
pub(crate) use once_more;

/// Rule 2: whether the agent template that has the Bot of this name
/// still has an agent.
async fn remains(template: &str, bot_name: &str) -> Result<bool, Unasked> {
    const DOING: &str = "see whether another agent that has this `bot_name` still exists";
    let handle = handle().await.map_err(Unasked::Undone)?;
    let request = list::client::request::Frame {
        justification: Some(format!("To see whether the agent that had the Grok Bot `{bot_name}` still exists.")),
        relay: None,
        filter: list::client::request::Filter { templates: vec![template.to_string()], ..Default::default() },
        count: Some(1),
    };
    let (mut stream, _cancel) = match list::client::execute::execute(&handle, &request).await {
        Ok(opened) => opened,
        Err(error) => {
            forget().await;
            return Err(Unasked::Undone(error.to_string()));
        }
    };
    use list::server::response::Frame;
    loop {
        return match stream.next().await {
            Some(Ok(Frame::Added(_))) => Ok(true),
            Some(Ok(Frame::Listed)) => Ok(false),
            Some(Ok(Frame::Changed(_) | Frame::Removed(_))) => continue,
            Some(Ok(Frame::Unauthorized)) => Err(Unasked::unauthorized(DOING, None)),
            Some(Ok(Frame::UnauthorizedWithMessage(message))) => Err(Unasked::unauthorized(DOING, Some(message))),
            Some(Ok(Frame::UnauthorizedWithError(error))) => Err(Unasked::undecided(DOING, error)),
            Some(Ok(Frame::Error(error))) => Err(Unasked::Failed(format!("the agents could not be listed: {}", error.0))),
            Some(Err(error)) => Err(Unasked::Failed(format!("the list of agents broke off: {error}"))),
            None => Err(Unasked::Failed("the list of agents ended before it was whole".to_string())),
        };
    }
}

/// Why an agent has no Bot.
#[derive(Debug)]
pub enum Unserved {
    /// Rule 2: another template's Bot holds the name.
    Taken,
    /// The template's Bot has another name.
    Named,
    /// Whether the name is taken could not be asked.
    Unasked(Unasked),
    /// The Bots could not be read or written.
    Store(String),
}

/// Rules 1 to 3: the agent's Bot, by the name it says.
pub async fn served(agent: &exact::Agent, bot_name: &str) -> Result<Bot, Unserved> {
    loop {
        if let Some(mut bot) = store::by_template(&agent.template).await.map_err(Unserved::Store)? {
            if bot.bot_name != bot_name {
                return Err(Unserved::Named);
            }
            // Rule 3.
            if bot.agent_index != agent.index && !watch::running(&agent.template) {
                store::act_as(&agent.template, agent.index).await.map_err(Unserved::Store)?;
                bot.agent_index = agent.index;
            }
            return Ok(bot);
        }
        // Rule 1.
        if !store::keep(&agent.template, bot_name, agent.index).await.map_err(Unserved::Store)? {
            // Rule 2. One gone meanwhile is looked at again.
            let Some(holder) = store::by_name(bot_name).await.map_err(Unserved::Store)? else { continue };
            if holder.template == agent.template {
                continue;
            }
            if once_more!(remains(&holder.template, bot_name)).map_err(Unserved::Unasked)? {
                return Err(Unserved::Taken);
            }
            if store::give(&holder.template, &agent.template, agent.index).await.map_err(Unserved::Store)? {
                eprintln!("the Bot {bot_name:?} is another agent's now: the one that had it exists no more");
            }
        }
        // The watch follows the Bots the tool serves now.
        watch::refresh().await;
    }
}

/// How long after the address could not be learned it is asked for
/// again (rule 5).
const LATER: Duration = Duration::from_secs(30);

/// Rule 5: what is known of the address the tool's API is exposed at.
enum Address {
    /// Not asked for yet.
    Unasked,
    /// It, with no trailing `/`.
    Known(String),
    /// Not known, and why; and since when, where it is to be asked for
    /// again.
    Unknown(String, Option<Instant>),
}

static ADDRESS: Mutex<Address> = Mutex::const_new(Address::Unasked);

/// Rule 5: an agent has asked for its Bot to be set up, or a person has
/// opened the page, so an address refused is asked for again.
pub async fn wanted() {
    let mut address = ADDRESS.lock().await;
    if matches!(*address, Address::Unknown(_, None)) {
        *address = Address::Unasked;
    }
}

/// The address the tool's own record says its API is exposed at; or, for
/// now, why there is none.
async fn exposed() -> Result<Result<String, String>, Unasked> {
    const DOING: &str = "read its own public URL";
    let own = register::own().ok_or_else(|| Unasked::Failed("the tool is not registered".to_string()))?;
    let handle = handle().await.map_err(Unasked::Undone)?;
    let request = tools::get::client::request::Frame { justification: Some("To learn this tool's own public URL, for the Bots' setup instructions.".to_string()), tool: own.clone(), arguments: false, relay: None };
    use tools::get::server::response::Frame;
    let found = match tools::get::client::execute::execute(&handle, &request).await {
        Ok(Frame::Found(found)) => found,
        Ok(Frame::Unauthorized) => return Err(Unasked::unauthorized(DOING, None)),
        Ok(Frame::UnauthorizedWithMessage(message)) => return Err(Unasked::unauthorized(DOING, Some(message))),
        Ok(Frame::UnauthorizedWithError(error)) => return Err(Unasked::undecided(DOING, error)),
        Ok(Frame::NotFound) => return Err(Unasked::Failed("the civilization does not find this tool".to_string())),
        Ok(Frame::Error(error)) => return Err(Unasked::Failed(error.0.to_string())),
        Err(error) => {
            forget().await;
            return Err(Unasked::Undone(error.to_string()));
        }
    };
    let Some(exposure) = found.exposures.into_iter().find(|exposure| exposure.door == Door::Api) else {
        return Err(Unasked::Refused("this tool's template does not expose its `api`: make the tool from a template whose `expose` does".to_string()));
    };
    Ok(match exposure.url {
        Some(url) => Ok(url.trim_end_matches('/').to_string()),
        None => Err(format!("the tool's public URL is not open yet: {}", exposure.closed.unwrap_or_else(|| "try again in a moment".to_string()))),
    })
}

/// Rule 5: the address the tool's API is exposed at, or why it is not
/// known.
pub async fn address() -> Result<String, String> {
    let mut address = ADDRESS.lock().await;
    match &*address {
        Address::Known(url) => return Ok(url.clone()),
        Address::Unknown(why, None) => return Err(why.clone()),
        Address::Unknown(why, Some(since)) if since.elapsed() < LATER => return Err(why.clone()),
        Address::Unknown(..) | Address::Unasked => {}
    }
    let (learned, answer) = match once_more!(exposed()) {
        Ok(Ok(url)) => (Address::Known(url.clone()), Ok(url)),
        Ok(Err(why)) => (Address::Unknown(why.clone(), Some(Instant::now())), Err(why)),
        Err(unasked) => {
            let again = (!matches!(unasked, Unasked::Refused(_))).then(Instant::now);
            (Address::Unknown(unasked.why().to_string(), again), Err(unasked.why().to_string()))
        }
    };
    *address = learned;
    answer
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
///
/// `address` is where the tool's API is reached ([`address`]).
pub fn instruction(bot: &Bot, address: &str) -> String {
    let name = &bot.bot_name;
    let key = &bot.api_key;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_says_what_the_authorizer_said() {
        assert_eq!(Unasked::unauthorized("read", Some("ask Ronald".to_string())).why(), "the Grok Bot tool is not authorized to read: ask Ronald");
        assert_eq!(Unasked::unauthorized("read", None), Unasked::Refused("the Grok Bot tool is not authorized to read".to_string()));
        assert!(matches!(Unasked::undecided("read", Error("it did not start".into())), Unasked::Undone(_)));
    }

    #[tokio::test]
    async fn only_what_was_not_done_is_asked_once_more() {
        let asked = tokio::sync::Mutex::new(0);
        for (answer, times) in [(Unasked::Refused(String::new()), 1), (Unasked::Failed(String::new()), 1), (Unasked::Undone(String::new()), 2)] {
            *asked.lock().await = 0;
            let ask = || async {
                *asked.lock().await += 1;
                Err::<(), _>(answer.clone())
            };
            assert_eq!(once_more!(ask()), Err(answer.clone()));
            assert_eq!(*asked.lock().await, times);
        }
    }

    #[test]
    fn the_instruction_holds_the_address_and_the_key() {
        let bot = Bot { template: "t".to_string(), bot_name: "John".to_string(), api_key: "k3y".to_string(), agent_index: 1, webhook: None };
        let text = instruction(&bot, "https://example.test/a");
        assert!(text.contains("URL: https://example.test/a/mcp") && text.contains("Bearer k3y") && text.contains("https://example.test/a/webhook"));
    }
}
