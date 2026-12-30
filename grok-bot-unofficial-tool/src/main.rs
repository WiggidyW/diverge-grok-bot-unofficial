//! `grok-bot-unofficial-tool`, as a tool container: where a Grok Bot
//! is reached, for each `grok-bot-unofficial-agent` agent that names it.
//!
//! The agent is a thin wrapper. When a run comes to it, it posts the
//! run's messages to this tool's API; the tool hands their text to the
//! Bot through the webhook set for that agent, the one way in the
//! vendor documents, and answers with the chunks of the agent's run.
//!
//! The program is an HTTP server on the container's loopback, at the
//! port [`diverge_sdk::container_proxy::inside::port()`] names, and the
//! proxy beside it is its only caller: `POST /register` once
//! ([`register`]), the MCP server at `/mcp`, by whose tools a Bot's
//! webhook is set ([`mcp`]), the agent's wait for its Bot, its run and its queue beneath `/api`
//! ([`api`]), each Bot's own MCP server beneath `/api/mcp`, which the
//! public reaches ([`proxy`]), and the frontend beneath `/frontend`
//! ([`frontend`]). Which Bots the tool serves it learns from the agents
//! that call it ([`bots`]) and keeps ([`store`]).
//! `--schema`, the program's one argument, prints the JSON Schema of
//! the arguments it takes, which is the `schema` of the image's
//! `/.diverge/DIVERGE.md` frontmatter.
//!
//! # The app
//!
//! The Grok Bot desktop app is not in the image. It is installed at
//! startup, from the vendor or from the copy an earlier container kept
//! in the tool's database: see [`install`] and [`cache`]. It runs on the tool's
//! [`desktop`], which the frontend shows. The container has no browser:
//! a link the app opens, its sign-in above all, is offered to the
//! person on the frontend's page and opened in their own browser (see
//! [`links`]). The app's traffic passes a proxy beside it, by which
//! the tool reads what the vendor tells the app of each Bot, and keeps
//! none of it: see [`traffic`], [`feed`] and [`watch`].

mod api;
mod arguments;
mod bots;
mod cache;
mod caller;
mod desktop;
mod feed;
mod frontend;
mod install;
mod item;
mod links;
mod mcp;
mod proxy;
mod register;
mod shared;
mod state;
mod store;
mod traffic;
mod vendor;
mod watch;
mod webhook;

use std::io::Write as _;
use std::sync::Arc;

use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};

use crate::arguments::Arguments;

/// The program: the server, or, on `--schema`, the schema.
///
/// `--schema` alone prints the JSON Schema of [`Arguments`] on stdout
/// and exits 0; `--link` and an address hands the address to the
/// running program, for a person's browser, and exits 0, or 1 where it
/// could not; no argument is the server, for the container's life;
/// anything else is a usage line on stderr and exit 2.
fn main() {
    let mut arguments = std::env::args_os().skip(1);
    let link = match (arguments.next(), arguments.next(), arguments.next()) {
        (None, None, None) => None,
        (Some(argument), None, None) if argument == "--schema" => return schema(),
        (Some(argument), Some(url), None) if argument == "--link" => Some(url.to_string_lossy().into_owned()),
        _ => {
            let _ = writeln!(std::io::stderr(), "usage: grok-bot-unofficial-tool [--schema | --link <address>]");
            std::process::exit(2);
        }
    };
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("the runtime could not be built");
    match link {
        Some(url) => {
            if let Err(why) = runtime.block_on(links::hand(url)) {
                let _ = writeln!(std::io::stderr(), "{why}");
                std::process::exit(1);
            }
        }
        None => runtime.block_on(serve()),
    }
}

/// `--schema`: the JSON Schema of [`Arguments`], pretty-printed on
/// stdout with a trailing newline.
fn schema() {
    let text = match serde_json::to_string_pretty(&schemars::schema_for!(Arguments)) {
        Ok(text) => text,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "{error}");
            std::process::exit(1);
        }
    };
    if let Err(error) = writeln!(std::io::stdout(), "{text}") {
        let _ = writeln!(std::io::stderr(), "{error}");
        std::process::exit(1);
    }
}

/// The server, for the container's life, bound on the loopback; or,
/// run [by hand](caller::by_hand), on every address. The install and
/// the desktop start beside it; the desktop waits on the install, and
/// the server on neither. The app's files are put back beside both,
/// and the desktop waits on that too.
async fn serve() {
    watch::start();
    tokio::spawn(async {
        match install::installed().await {
            Ok(installed) => eprintln!("Grok Bot {} is installed ({})", installed.version, installed.source.phrase()),
            Err(why) => eprintln!("Grok Bot was not installed: {why}"),
        }
    });
    tokio::spawn(state::restored());
    tokio::spawn(state::keep());
    // The feed listens before the proxy that hands it the app's
    // traffic is started, which the desktop does.
    tokio::spawn(feed::run());
    tokio::spawn(watch::swept());
    tokio::spawn(watch::refresh());
    tokio::spawn(desktop::run());
    let served = StreamableHttpService::new(|| Ok(mcp::Server), sessions(), StreamableHttpServerConfig::default());
    let app = axum::Router::new()
        .route("/register", axum::routing::post(register::register))
        .nest_service("/mcp", served)
        .route(api::SETUP, axum::routing::post(api::setup))
        .route(api::RUN, axum::routing::post(api::run))
        // No limit on a message: the civilization's own, 64 MiB for each message, is
        // the only one, and the proxy joins those that wait into one request.
        .route(api::ENQUEUE, axum::routing::post(api::enqueue).layer(axum::extract::DefaultBodyLimit::disable()))
        .merge(proxy::routes())
        .route(links::PATH, axum::routing::post(links::handed))
        .merge(frontend::routes());
    let address = if caller::by_hand() { "0.0.0.0" } else { "127.0.0.1" };
    let listener = tokio::net::TcpListener::bind((address, diverge_sdk::container_proxy::inside::port())).await.expect("the port could not be bound");
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await.expect("the server stopped unexpectedly");
}

/// MCP sessions with no time limit of their own: rmcp's would close a
/// session idle for five minutes, a call in flight among them, and one not
/// initialized within a minute. Every MCP server of the tool takes these.
pub fn sessions() -> Arc<LocalSessionManager> {
    let mut sessions = LocalSessionManager::default();
    sessions.session_config.keep_alive = None;
    sessions.session_config.init_timeout = None;
    Arc::new(sessions)
}

#[cfg(test)]
mod tests {
    use diverge_sdk::shared::containers::info::Document;

    use super::*;

    /// The image's `.diverge/DIVERGE.md` is one Diverge accepts, and
    /// its `schema` is what `--schema` prints.
    #[test]
    fn the_document_agrees_with_the_program() {
        let document = Document::parse(include_str!("../.diverge/DIVERGE.md"), false).expect("the document is valid");
        let document = serde_json::to_value(&document).expect("the document is JSON");
        assert_eq!(document["type"], "tool");
        assert_eq!(document["name"], "grok-bot-unofficial-tool");
        assert_eq!(document["schema"], serde_json::to_value(schemars::schema_for!(Arguments)).expect("the schema is JSON"));
    }
}
