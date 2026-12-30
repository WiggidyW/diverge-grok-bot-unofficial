//! The Bots, kept: for each agent template whose agent has asked for
//! its Bot, the Bot it is for, the key that Bot's MCP server is reached
//! with, and the routine's webhook its turns are sent to.
//!
//! They are in the tool's `template` database, which outlives the
//! container and is this tool's across every agent that uses it. A tool
//! whose scope is `template` has no `instance` database.
//!
//! The rules:
//!
//! 1. A Bot is one agent template's: the row's key is the template's
//!    id, and its name is the one the template's agent says. No two rows
//!    hold one name.
//! 2. A Bot's key is made with its row, from the system's randomness,
//!    and never changes. It and the webhook's key are kept in the
//!    clear: each is a credential the tool has to compare or send as
//!    it is.
//! 3. A Bot's `agent_index` is which agent of the template the Bot's MCP
//!    server acts as.
//! 4. A row given to another template takes its key and its webhook with
//!    it ([`give`]).
//! 5. Whoever waits for a webhook is told of each one set ([`told`]).

use diverge_sdk::container_proxy::inside::{Client, Scope};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::{OnceCell, watch};

use crate::shared::Shared;

/// The table, made on first use.
const CREATE: [&str; 1] = [
    "CREATE TABLE IF NOT EXISTS grok_bot_bots (template text PRIMARY KEY, bot_name text NOT NULL UNIQUE, api_key text NOT NULL UNIQUE, agent_index bigint NOT NULL, webhook_url text, webhook_key text, created_at timestamptz NOT NULL DEFAULT now())",
];

/// One routine's webhook, as the Grok Bot app shows it.
#[derive(Debug, Clone)]
pub struct Webhook {
    /// The address it is called at.
    pub url: String,
    /// Its key, sent as the bearer token.
    pub key: String,
}

/// One Bot (rule 1).
#[derive(Debug, Clone)]
pub struct Bot {
    /// The agent template it is of.
    pub template: String,
    /// Its name, as the template's agent says it.
    pub bot_name: String,
    /// The key its MCP server is reached with (rule 2).
    pub api_key: String,
    /// The agent its MCP server acts as (rule 3).
    pub agent_index: u64,
    /// Its webhook, once the Bot has set one.
    pub webhook: Option<Webhook>,
}

/// A row, as every read selects it: the template, the name, the key,
/// the index, and the webhook's address and key.
type Row = (String, String, String, i64, Option<String>, Option<String>);

/// The [`Bot`] a row is.
fn bot((template, bot_name, api_key, agent_index, url, key): Row) -> Bot {
    let webhook = match (url, key) {
        (Some(url), Some(key)) => Some(Webhook { url, key }),
        _ => None,
    };
    Bot { template, bot_name, api_key, agent_index: agent_index.max(0) as u64, webhook }
}

/// The proxy beside the program, which the database and the civilization are
/// reached through.
pub(crate) async fn client() -> &'static Client {
    static CLIENT: OnceCell<Client> = OnceCell::const_new();
    CLIENT.get_or_init(|| async { Client::new() }).await
}

/// The pool, made and the tables ensured on first use. A failure
/// leaves it unmade, so the next use tries again.
pub(crate) async fn pool() -> Result<&'static PgPool, String> {
    static POOL: OnceCell<PgPool> = OnceCell::const_new();
    POOL.get_or_try_init(|| async {
        let pool = PgPoolOptions::new().max_connections(6).connect(&client().await.postgres_url(Scope::Template)).await.map_err(|error| error.to_string())?;
        for statement in CREATE {
            sqlx::query(statement).execute(&pool).await.map_err(|error| error.to_string())?;
        }
        Ok::<_, String>(pool)
    })
    .await
}

/// A new key (rule 2): thirty-two bytes of the system's randomness, in
/// hexadecimal.
async fn key() -> Result<String, String> {
    use tokio::io::AsyncReadExt as _;
    let mut bytes = [0u8; 32];
    let mut source = tokio::fs::File::open("/dev/urandom").await.map_err(|error| format!("the system's randomness could not be opened: {error}"))?;
    source.read_exact(&mut bytes).await.map_err(|error| format!("the system's randomness could not be read: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Every Bot, in the order of their names.
pub async fn all() -> Result<Vec<Bot>, String> {
    let rows: Vec<Row> = sqlx::query_as("SELECT template, bot_name, api_key, agent_index, webhook_url, webhook_key FROM grok_bot_bots ORDER BY bot_name").fetch_all(pool().await?).await.map_err(|error| error.to_string())?;
    Ok(rows.into_iter().map(bot).collect())
}

/// The Bot of the template, or none.
pub async fn by_template(template: &str) -> Result<Option<Bot>, String> {
    let row: Option<Row> = sqlx::query_as("SELECT template, bot_name, api_key, agent_index, webhook_url, webhook_key FROM grok_bot_bots WHERE template = $1").bind(template).fetch_optional(pool().await?).await.map_err(|error| error.to_string())?;
    Ok(row.map(bot))
}

/// The Bot of that name, or none.
pub async fn by_name(bot_name: &str) -> Result<Option<Bot>, String> {
    let row: Option<Row> = sqlx::query_as("SELECT template, bot_name, api_key, agent_index, webhook_url, webhook_key FROM grok_bot_bots WHERE bot_name = $1").bind(bot_name).fetch_optional(pool().await?).await.map_err(|error| error.to_string())?;
    Ok(row.map(bot))
}

/// The Bot the key is of, or none.
pub async fn by_key(key: &str) -> Result<Option<Bot>, String> {
    let row: Option<Row> = sqlx::query_as("SELECT template, bot_name, api_key, agent_index, webhook_url, webhook_key FROM grok_bot_bots WHERE api_key = $1").bind(key).fetch_optional(pool().await?).await.map_err(|error| error.to_string())?;
    Ok(row.map(bot))
}

/// Rules 1 and 2: a Bot for a template that has none, with a new key.
/// Whether it was made: not where the template has one, or another
/// template's Bot holds the name.
pub async fn keep(template: &str, bot_name: &str, agent_index: u64) -> Result<bool, String> {
    let made = sqlx::query("INSERT INTO grok_bot_bots (template, bot_name, api_key, agent_index) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING")
        .bind(template)
        .bind(bot_name)
        .bind(key().await?)
        .bind(agent_index as i64)
        .execute(pool().await?)
        .await
        .map_err(|error| error.to_string())?;
    Ok(made.rows_affected() > 0)
}

/// Rule 3: which agent of the template the Bot's MCP server acts as,
/// from now on.
pub async fn act_as(template: &str, agent_index: u64) -> Result<(), String> {
    sqlx::query("UPDATE grok_bot_bots SET agent_index = $2 WHERE template = $1").bind(template).bind(agent_index as i64).execute(pool().await?).await.map_err(|error| error.to_string())?;
    Ok(())
}

/// Rule 4: the Bot of the template `from`, made the template `to`'s,
/// and its agent the one of that index. Whether `from` still had it.
pub async fn give(from: &str, to: &str, agent_index: u64) -> Result<bool, String> {
    let given = sqlx::query("UPDATE grok_bot_bots SET template = $2, agent_index = $3 WHERE template = $1").bind(from).bind(to).bind(agent_index as i64).execute(pool().await?).await.map_err(|error| error.to_string())?;
    Ok(given.rows_affected() > 0)
}

/// The template's Bot's webhook, set: the one it had, if any, is
/// replaced. Whether the template has a Bot.
pub async fn set_webhook(template: &str, webhook: &Webhook) -> Result<bool, String> {
    let done = sqlx::query("UPDATE grok_bot_bots SET webhook_url = $2, webhook_key = $3 WHERE template = $1")
        .bind(template)
        .bind(&webhook.url)
        .bind(&webhook.key)
        .execute(pool().await?)
        .await
        .map_err(|error| error.to_string())?;
    // Rule 5.
    SET.change(|set| *set += 1);
    Ok(done.rows_affected() > 0)
}

/// How many webhooks have been set since the program started.
static SET: Shared<u64> = Shared::new();

/// Rule 5: told of each webhook set from now on.
pub fn told() -> watch::Receiver<u64> {
    SET.subscribe()
}

/// The template's Bot's webhook, forgotten; whether it had one.
pub async fn clear_webhook(template: &str) -> Result<bool, String> {
    let done = sqlx::query("UPDATE grok_bot_bots SET webhook_url = NULL, webhook_key = NULL WHERE template = $1 AND webhook_url IS NOT NULL")
        .bind(template)
        .execute(pool().await?)
        .await
        .map_err(|error| error.to_string())?;
    Ok(done.rows_affected() > 0)
}
