//! `grok-bot-unofficial-agent`, as an agent container: a thin wrapper
//! over a Grok Bot.
//!
//! Grok Bot is not here. It is reached from a tool container of the
//! `grok-bot-unofficial-tool` image, which the agent's arguments name by
//! its template, and reaches over the civilization, through the tool's
//! API.
//!
//! The agent holds the Bot's run in its tool open for as long as it
//! lives ([`pump`]). A run comes in as any agent's does: the proxy
//! posts the messages to `/run`, or the agent asks for a run of its own
//! when the Bot does something with none open. The events the tool
//! says of the Bot are the run's, until the Bot is idle.
//!
//! The program is an HTTP server on the container's loopback, at the
//! port [`diverge_sdk::container_proxy::inside::port()`] names, and the
//! proxy beside it is its only caller: `POST /register` once
//! ([`register`]), and `POST /run` and `POST /enqueue` ([`run`]). What
//! it asks of its tool goes out through the same proxy, on its civilization
//! connection ([`tool`]). `--schema`, the program's one argument,
//! prints the JSON Schema of the arguments it takes, which is the
//! `schema` of the image's `/.diverge/DIVERGE.md` frontmatter.
//!
//! # Nothing of the proxy's before it is needed
//!
//! The host injects the proxy at runtime, and it may not be up until a
//! request comes. So nothing here touches it before registration: the
//! civilization is reached once the agent is registered, and kept.

mod approvals;
mod arguments;
mod convert;
mod pump;
mod register;
mod request;
mod run;
mod setup;
mod tool;

use std::io::Write as _;

use crate::arguments::Arguments;

/// The program: the server, or, on `--schema`, the schema.
///
/// `--schema` alone prints the JSON Schema of [`Arguments`] on stdout
/// and exits 0; no argument is the server, for the container's life;
/// anything else is a usage line on stderr and exit 2.
fn main() {
    let mut arguments = std::env::args_os().skip(1);
    match (arguments.next(), arguments.next()) {
        (None, None) => {}
        (Some(argument), None) if argument == "--schema" => return schema(),
        _ => {
            let _ = writeln!(std::io::stderr(), "usage: grok-bot-unofficial-agent [--schema]");
            std::process::exit(2);
        }
    }
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("the runtime could not be built");
    runtime.block_on(serve());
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

/// The server, for the container's life, bound on the loopback.
async fn serve() {
    let app = axum::Router::new()
        .route("/register", axum::routing::post(register::register))
        .route("/run", axum::routing::post(run::run))
        .route("/enqueue", axum::routing::post(run::enqueue))
        // No limit here: the civilization's own, 64 MiB for each message, is
        // the only one, and the proxy joins those that wait into one request.
        .layer(axum::extract::DefaultBodyLimit::disable());
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", diverge_sdk::container_proxy::inside::port())).await.expect("the port could not be bound");
    axum::serve(listener, app).await.expect("the server stopped unexpectedly");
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
        assert_eq!(document["type"], "agent");
        assert_eq!(document["name"], "grok-bot-unofficial-agent");
        assert_eq!(document["schema"], serde_json::to_value(schemars::schema_for!(Arguments)).expect("the schema is JSON"));
    }
}
