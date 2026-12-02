//! The app's own files, kept: what the Grok Bot app writes for itself,
//! its sign-in among it, carried from one container to the next.
//!
//! A tool's container is never started twice, so whatever the app wrote
//! in one is gone with it, and the person would sign in again in every
//! container. So the files are kept in the tool's `template` database,
//! beside the package (see [`cache`]), and put back at startup.
//!
//! The rules:
//!
//! 1. The files are those under [`PATHS`], less what [`LEFT`] names:
//!    the app's caches, which it makes again, and the marks of a
//!    running app, which would keep the next one from starting.
//! 2. At startup they are put back, once, beside the install and not
//!    after it. The app is not started before that has ended (see
//!    [`desktop`](crate::desktop)).
//! 3. They are looked at whenever an agent's run ends (see
//!    [`api`](crate::api)) and whenever a frontend's desktop socket
//!    ends (see [`frontend`](crate::frontend)), and kept where they
//!    are not what was last kept or put back. Looks are made one at a
//!    time. Any number asked for while one is under way are one look,
//!    made after it: so many sockets ending at once come to two looks
//!    at most, and the second keeps nothing where nothing changed.
//! 4. Nothing is kept by a container that could not learn what was
//!    kept before it: its files would replace ones it never saw. Run
//!    [by hand](caller::by_hand) there is no database, and nothing is
//!    kept or put back.
//! 5. The files are read while the app runs and may be writing them.
//!    What is kept is what was there at that moment.
//!
//! The files hold the app's sign-in. They go to the account's own
//! database and nowhere else, and are never logged.

use std::process::Stdio;

use tokio::process::Command;
use tokio::sync::{Notify, OnceCell};

use crate::cache;
use crate::caller;

/// Where the app keeps its files (rule 1), as the app at 1.3.0 does,
/// each from the root.
const PATHS: [&str; 2] = ["root/.config/Grok Bot", "root/.grokbot"];

/// What is left out, by name, wherever it is beneath [`PATHS`]
/// (rule 1).
const LEFT: [&str; 12] = ["Cache", "Code Cache", "GPUCache", "Dawn*Cache", "v8-code-cache", "Shared Dictionary", "blob_storage", "Crashpad", "sentry", "Singleton*", "logs", "*.log"];

/// The key the files are kept under.
const KEY: &str = "state";

/// Where the files' archive is written, on its way in or out.
const ARCHIVE: &str = "/tmp/grok-bot-state.tar.gz";

/// What putting the files back came to: whether this container may
/// keep files (rule 4), and the SHA-256 of the archive put back, where
/// one was.
struct Restored {
    /// Whether this container may keep files.
    keeps: bool,
    /// The archive put back.
    sum: Option<String>,
}

/// Rule 2's outcome, memoized.
static RESTORED: OnceCell<Restored> = OnceCell::const_new();

/// The looks asked for and not yet made (rule 3).
static LOOK: Notify = Notify::const_new();

/// Rule 2: the files put back, if nobody has. Returns once they are.
pub async fn restored() {
    RESTORED.get_or_init(restore).await;
}

/// Rule 2.
async fn restore() -> Restored {
    if caller::by_hand() {
        return Restored { keeps: false, sum: None };
    }
    let entry = match cache::reach(KEY).await {
        Ok(Some(entry)) => entry,
        Ok(None) => {
            eprintln!("no files of the app's are kept: it starts afresh");
            return Restored { keeps: true, sum: None };
        }
        // Rule 4.
        Err(why) => {
            eprintln!("the app's kept files are out of reach, so the app starts afresh and this container keeps none: {why}");
            return Restored { keeps: false, sum: None };
        }
    };
    let put = async {
        cache::restore(KEY, &entry, ARCHIVE).await?;
        tar(&["-xzf", ARCHIVE, "-C", "/"]).await
    }
    .await;
    let _ = tokio::fs::remove_file(ARCHIVE).await;
    match put {
        Ok(()) => {
            eprintln!("the app's files are put back ({} bytes kept)", entry.bytes);
            Restored { keeps: true, sum: Some(entry.sha256) }
        }
        // What is kept cannot be read back, so nothing is lost by
        // replacing it.
        Err(why) => {
            eprintln!("the app's kept files could not be put back, and the app starts afresh: {why}");
            Restored { keeps: true, sum: None }
        }
    }
}

/// Rule 3: a look is asked for. Returns at once.
pub fn look() {
    LOOK.notify_one();
}

/// Rule 3, for the container's life: each look, one at a time.
pub async fn keep() {
    let restored = RESTORED.get_or_init(restore).await;
    if !restored.keeps {
        return;
    }
    let mut last = restored.sum.clone();
    loop {
        LOOK.notified().await;
        match kept(&last).await {
            Ok(Some(sum)) => {
                eprintln!("the app's files had changed, and are kept");
                last = Some(sum);
            }
            Ok(None) => {}
            Err(why) => eprintln!("the app's files could not be kept: {why}"),
        }
        let _ = tokio::fs::remove_file(ARCHIVE).await;
    }
}

/// One look: the files archived, and kept where the archive is not
/// `last`. The SHA-256 of what was kept, or none where nothing was.
async fn kept(last: &Option<String>) -> Result<Option<String>, String> {
    let mut paths = Vec::new();
    for path in PATHS {
        if tokio::fs::metadata(format!("/{path}")).await.is_ok() {
            paths.push(path);
        }
    }
    // An app that has not run yet has written nothing.
    if paths.is_empty() {
        return Ok(None);
    }
    let excludes: Vec<String> = LEFT.iter().map(|name| format!("--exclude={name}")).collect();
    let mut arguments = vec!["-czf", ARCHIVE, "--ignore-failed-read", "--warning=no-file-changed", "--warning=no-file-removed", "--sort=name"];
    arguments.extend(excludes.iter().map(String::as_str));
    arguments.extend(["-C", "/", "--"]);
    arguments.extend(paths);
    tar(&arguments).await?;
    let sum = cache::sha256(ARCHIVE).await?;
    if last.as_deref() == Some(sum.as_str()) {
        return Ok(None);
    }
    cache::save(KEY, "", "", ARCHIVE).await.map(Some)
}

/// One `tar` run. Its exit `1` is a file that changed while it was
/// read (rule 5), and is no failure.
async fn tar(arguments: &[&str]) -> Result<(), String> {
    let output = Command::new("tar").args(arguments).stdin(Stdio::null()).output().await.map_err(|error| format!("tar could not be spawned: {error}"))?;
    match output.status.code() {
        Some(0 | 1) => Ok(()),
        _ => Err(format!("tar failed ({}): {}", output.status, String::from_utf8_lossy(&output.stderr))),
    }
}
