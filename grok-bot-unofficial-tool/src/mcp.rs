//! The MCP server the daemon reaches, at `/mcp`: it has no tool.
//!
//! Every tool container has this door, and an agent that declares the
//! tool is served what is behind it. This tool serves an agent
//! nothing there: an agent reaches it through its API
//! ([`api`](crate::api)), and a Bot's webhook is set by the Bot
//! itself, through the server the public reaches
//! ([`proxy`](crate::proxy)). So the list of tools is empty, and
//! stays so: nothing of the tool's own is among the tools an agent's
//! Bot is shown.

use rmcp::ServerHandler;
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};

/// What the server tells a client of itself.
const INSTRUCTIONS: &str = "Reaches a Grok Bot for the agent that declares it. It serves no tool here: the agent messages its Bot by running, and the Bot sets itself up through the tool's public MCP server.";

/// The server: stateless, and without a tool.
#[derive(Debug, Clone, Default)]
pub struct Server;

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("grok-bot-unofficial-tool", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}
