//! What is kept from one container to the next: the Grok Bot package a
//! container fetched, so the next need not fetch it again, and the
//! app's own files (see [`state`](crate::state)).
//!
//! A tool's container is never started twice: it is removed when it
//! goes down, and the next is new from the image. What outlives it is
//! the tool's `template` database (see [`store`](crate::store)), so the
//! package is kept there. It is the account's own copy, in the
//! account's own database; the image still holds none of the app.
//!
//! The rules:
//!
//! 1. One file is kept under each key: a newer one replaces it. A
//!    package's key is its platform; the app's files have one of their
//!    own.
//! 2. The package is kept in pieces of [`PIECE`] bytes, so no one
//!    message through the proxy is large.
//! 3. A package is written in one transaction, its header last, so a
//!    reader sees a whole package or none.
//! 4. The header states the package's SHA-256, and a package read back
//!    that does not have it is refused.
//! 5. What decides that a package is worth keeping is not here: see
//!    [`install`](crate::install).

use std::time::Duration;

use futures_util::StreamExt as _;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::Command;
use tokio::sync::OnceCell;

use crate::store;

/// The size of one piece (rule 2).
const PIECE: usize = 4 * 1024 * 1024;

/// How many pieces are read at once.
const AT_ONCE: usize = 4;

/// How long the database is waited on before it counts as out of
/// reach: the proxy that carries it starts after the program.
const REACH: Duration = Duration::from_secs(30);

/// The header's table, made on first use.
const CREATE_HEADER: &str = "CREATE TABLE IF NOT EXISTS grok_bot_package (platform text PRIMARY KEY, version text NOT NULL, package text NOT NULL, sha256 text NOT NULL, bytes bigint NOT NULL, pieces integer NOT NULL, cached_at timestamptz NOT NULL DEFAULT now())";

/// The pieces' table, made on first use.
const CREATE_PIECES: &str = "CREATE TABLE IF NOT EXISTS grok_bot_package_pieces (platform text NOT NULL, seq integer NOT NULL, data bytea NOT NULL, PRIMARY KEY (platform, seq))";

/// A kept package's header.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The release's version, as the feed named it.
    pub version: String,
    /// The package's name, as its own control file names it.
    pub package: String,
    /// The package's SHA-256, in lowercase hex.
    pub sha256: String,
    /// The package's size.
    pub bytes: i64,
    /// How many pieces it is kept in.
    pub pieces: i32,
}

/// The pool, the tables ensured on first use. A failure leaves them
/// unensured, so the next use tries again.
async fn pool() -> Result<&'static sqlx::PgPool, String> {
    static MADE: OnceCell<()> = OnceCell::const_new();
    let pool = store::pool().await?;
    MADE.get_or_try_init(|| async {
        sqlx::query(CREATE_HEADER).execute(pool).await.map_err(|error| error.to_string())?;
        sqlx::query(CREATE_PIECES).execute(pool).await.map_err(|error| error.to_string())?;
        Ok::<_, String>(())
    })
    .await?;
    Ok(pool)
}

/// The package kept for `platform`, or none.
pub async fn find(platform: &str) -> Result<Option<Entry>, String> {
    let row: Option<(String, String, String, i64, i32)> = sqlx::query_as("SELECT version, package, sha256, bytes, pieces FROM grok_bot_package WHERE platform = $1")
        .bind(platform)
        .fetch_optional(pool().await?)
        .await
        .map_err(|error| error.to_string())?;
    Ok(row.map(|(version, package, sha256, bytes, pieces)| Entry { version, package, sha256, bytes, pieces }))
}

/// What is kept under `platform`, the database waited on for up to
/// [`REACH`]: an error is the database out of reach, and says nothing
/// of what is kept.
pub async fn reach(platform: &str) -> Result<Option<Entry>, String> {
    let until = tokio::time::Instant::now() + REACH;
    loop {
        match tokio::time::timeout_at(until, find(platform)).await {
            Ok(Ok(entry)) => return Ok(entry),
            Ok(Err(_)) if tokio::time::Instant::now() + Duration::from_secs(2) < until => tokio::time::sleep(Duration::from_secs(2)).await,
            Ok(Err(why)) => return Err(why),
            Err(_) => return Err("the database did not answer".to_string()),
        }
    }
}

/// The package `entry` heads, written to `path` and checked (rule 4).
pub async fn restore(platform: &str, entry: &Entry, path: &str) -> Result<(), String> {
    let pool = pool().await?;
    let mut file = tokio::fs::File::create(path).await.map_err(|error| format!("{path} could not be made: {error}"))?;
    let mut bytes: i64 = 0;
    // The pieces are read several at once, and written in their order.
    let mut read = futures_util::stream::iter(0..entry.pieces)
        .map(|seq| async move {
            let piece: Option<(Vec<u8>,)> = sqlx::query_as("SELECT data FROM grok_bot_package_pieces WHERE platform = $1 AND seq = $2")
                .bind(platform)
                .bind(seq)
                .fetch_optional(pool)
                .await
                .map_err(|error| error.to_string())?;
            piece.map(|(piece,)| piece).ok_or_else(|| format!("piece {seq} of {} is missing", entry.pieces))
        })
        .buffered(AT_ONCE);
    while let Some(piece) = read.next().await {
        let piece = piece?;
        bytes += piece.len() as i64;
        file.write_all(&piece).await.map_err(|error| format!("{path} could not be written: {error}"))?;
    }
    file.flush().await.map_err(|error| format!("{path} could not be written: {error}"))?;
    drop(file);
    if bytes != entry.bytes {
        return Err(format!("the kept package is {bytes} bytes, and its header says {}", entry.bytes));
    }
    let sum = sha256(path).await?;
    if sum != entry.sha256 {
        return Err(format!("the kept package's SHA-256 is {sum}, and its header says {}", entry.sha256));
    }
    Ok(())
}

/// The package at `path`, kept for `platform` in place of the one kept
/// before (rules 1 to 3); its SHA-256.
pub async fn save(platform: &str, version: &str, package: &str, path: &str) -> Result<String, String> {
    let sum = sha256(path).await?;
    let mut file = tokio::fs::File::open(path).await.map_err(|error| format!("{path} could not be opened: {error}"))?;
    let mut transaction = pool().await?.begin().await.map_err(|error| error.to_string())?;
    sqlx::query("DELETE FROM grok_bot_package WHERE platform = $1").bind(platform).execute(&mut *transaction).await.map_err(|error| error.to_string())?;
    sqlx::query("DELETE FROM grok_bot_package_pieces WHERE platform = $1").bind(platform).execute(&mut *transaction).await.map_err(|error| error.to_string())?;
    let mut bytes: i64 = 0;
    let mut pieces: i32 = 0;
    loop {
        // One piece, filled to its size unless the file ends first.
        let mut piece = vec![0u8; PIECE];
        let mut filled = 0;
        while filled < PIECE {
            let read = file.read(&mut piece[filled..]).await.map_err(|error| format!("{path} could not be read: {error}"))?;
            if read == 0 {
                break;
            }
            filled += read;
        }
        if filled == 0 {
            break;
        }
        piece.truncate(filled);
        sqlx::query("INSERT INTO grok_bot_package_pieces (platform, seq, data) VALUES ($1, $2, $3)")
            .bind(platform)
            .bind(pieces)
            .bind(piece)
            .execute(&mut *transaction)
            .await
            .map_err(|error| error.to_string())?;
        bytes += filled as i64;
        pieces += 1;
        if filled < PIECE {
            break;
        }
    }
    if bytes == 0 {
        return Err(format!("{path} is empty"));
    }
    sqlx::query("INSERT INTO grok_bot_package (platform, version, package, sha256, bytes, pieces) VALUES ($1, $2, $3, $4, $5, $6)")
        .bind(platform)
        .bind(version)
        .bind(package)
        .bind(&sum)
        .bind(bytes)
        .bind(pieces)
        .execute(&mut *transaction)
        .await
        .map_err(|error| error.to_string())?;
    transaction.commit().await.map_err(|error| error.to_string())?;
    Ok(sum)
}

/// The package kept for `platform`, forgotten.
pub async fn forget(platform: &str) -> Result<(), String> {
    let mut transaction = pool().await?.begin().await.map_err(|error| error.to_string())?;
    sqlx::query("DELETE FROM grok_bot_package WHERE platform = $1").bind(platform).execute(&mut *transaction).await.map_err(|error| error.to_string())?;
    sqlx::query("DELETE FROM grok_bot_package_pieces WHERE platform = $1").bind(platform).execute(&mut *transaction).await.map_err(|error| error.to_string())?;
    transaction.commit().await.map_err(|error| error.to_string())
}

/// The SHA-256 of the file at `path`, in lowercase hex, as `sha256sum`
/// states it.
pub async fn sha256(path: &str) -> Result<String, String> {
    let output = Command::new("sha256sum").arg(path).output().await.map_err(|error| format!("sha256sum could not be spawned: {error}"))?;
    if !output.status.success() {
        return Err(format!("sha256sum failed ({}): {}", output.status, String::from_utf8_lossy(&output.stderr)));
    }
    let sum = String::from_utf8_lossy(&output.stdout).split_whitespace().next().unwrap_or_default().to_string();
    if sum.len() != 64 {
        return Err("sha256sum stated no sum".to_string());
    }
    Ok(sum)
}
