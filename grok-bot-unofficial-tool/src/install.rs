//! The one install: the Grok Bot desktop app, installed at startup.
//!
//! The image ships WITHOUT the app. The app is the vendor's software,
//! and this image does not redistribute it: the program installs it the
//! moment it starts, from the vendor, or from the package an earlier
//! container fetched and kept (see [`cache`]).
//!
//! The rules:
//!
//! 1. The vendor's release feed names the current release for this
//!    machine's architecture, and its `debUrl` is the package. No
//!    version is pinned here: the vendor disables old builds, so the
//!    current one is the only one sure to run.
//! 2. The kept package is used where it is the feed's current release,
//!    and where the feed cannot be read. Otherwise the package is
//!    fetched from the vendor. Run [by hand](caller::by_hand) there is
//!    no database, and nothing is kept or looked for.
//! 3. A kept package is installed with `dpkg`, which needs no network,
//!    and with `apt-get` where `dpkg` lacks something it depends on. A
//!    fetched one is installed with `apt-get`, which resolves what the
//!    package itself says it depends on.
//! 4. A kept package that cannot be read back whole, or does not
//!    install, is forgotten, and the package is fetched instead.
//! 5. A fetched package is kept only once the app has run well, which
//!    the [`desktop`](crate::desktop) decides and states with [`ran`].
//!    A kept package whose app did not run well is forgotten.
//! 6. The outcome is memoized and final: one install per process, and
//!    no retry. A container whose install failed is replaced.
//! 7. The [`desktop`](crate::desktop) waits on the install, and starts
//!    the app once it has ended well. The webhook needs no app, and
//!    waits on nothing.

use std::time::Instant;

use tokio::io::AsyncWriteExt as _;
use tokio::process::Command;
use tokio::sync::OnceCell;

use crate::cache;
use crate::caller;

/// Where the package is written before it is installed.
const PACKAGE: &str = "/tmp/grok-bot.deb";

/// Where an installed package came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The package an earlier container kept.
    Cache,
    /// The vendor.
    Network,
}

impl Source {
    /// The source, in a few words.
    pub fn phrase(self) -> &'static str {
        match self {
            Source::Cache => "from the cache",
            Source::Network => "downloaded",
        }
    }
}

/// What was installed.
pub struct Installed {
    /// The release's version, as the feed names it.
    pub version: String,
    /// The package's name, as its own control file names it.
    pub package: String,
    /// Where the package came from.
    pub source: Source,
}

/// The install's memoized outcome: what was installed, or why not.
static INSTALL: OnceCell<Result<Installed, String>> = OnceCell::const_new();

/// The install's outcome, starting the install if nobody has (rule 6).
pub async fn installed() -> &'static Result<Installed, String> {
    INSTALL.get_or_init(install).await
}

/// The feed's platform name for this machine, or none for an
/// architecture the vendor publishes no Linux build for.
fn platform() -> Option<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Some("linux-x64"),
        "aarch64" => Some("linux-arm64"),
        _ => None,
    }
}

/// The current release, as the feed names it.
struct Release {
    /// Its version, or none where the feed names none.
    version: Option<String>,
    /// Where its package is.
    url: String,
}

/// Rule 1's reading.
async fn release(platform: &str) -> Result<Release, String> {
    let feed = format!("https://api2.cursor.sh/updates/api/download/stable/{platform}/sand");
    let release: serde_json::Value = reqwest::get(&feed)
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| format!("the release feed could not be read: {error}"))?
        .json()
        .await
        .map_err(|error| format!("the release feed did not parse: {error}"))?;
    let url = release.get("debUrl").and_then(serde_json::Value::as_str).ok_or("the release feed names no `debUrl`")?.to_string();
    let version = release.get("version").and_then(serde_json::Value::as_str).map(str::to_string);
    Ok(Release { version, url })
}

/// The package kept for `platform`, or none: none kept, or the database
/// not reached within [`REACH`].
async fn kept(platform: &str) -> Option<cache::Entry> {
    if caller::by_hand() {
        return None;
    }
    match cache::reach(platform).await {
        Ok(entry) => entry,
        Err(why) => {
            eprintln!("the kept package is out of reach: {why}");
            None
        }
    }
}

/// Rules 1 to 4.
async fn install() -> Result<Installed, String> {
    let platform = platform().ok_or_else(|| format!("no Grok Bot build exists for {}", std::env::consts::ARCH))?;
    let (release, kept) = tokio::join!(release(platform), kept(platform));
    // Rule 2.
    if let Some(entry) = kept {
        let current = match &release {
            Ok(release) => release.version.as_deref() == Some(entry.version.as_str()),
            Err(why) => {
                eprintln!("{why}; the kept package is used");
                true
            }
        };
        if current {
            match from_cache(platform, &entry).await {
                Ok(installed) => return Ok(installed),
                // Rule 4.
                Err(why) => {
                    eprintln!("the kept package was not installed, and is forgotten: {why}");
                    if let Err(why) = cache::forget(platform).await {
                        eprintln!("the kept package could not be forgotten: {why}");
                    }
                }
            }
        }
    }
    from_network(release?).await
}

/// Rule 3, for the kept package.
async fn from_cache(platform: &str, entry: &cache::Entry) -> Result<Installed, String> {
    let began = Instant::now();
    cache::restore(platform, entry, PACKAGE).await?;
    eprintln!("the kept package was read back in {:.0?}", began.elapsed());
    let began = Instant::now();
    let installed = match run("dpkg", &["-i", PACKAGE]).await {
        Ok(()) => Ok(()),
        Err(why) => {
            eprintln!("{why}; apt-get is tried");
            match apt(&["update"]).await {
                Ok(()) => apt(&["install", "-y", "--no-install-recommends", PACKAGE]).await,
                Err(why) => Err(why),
            }
        }
    };
    let _ = tokio::fs::remove_file(PACKAGE).await;
    installed?;
    eprintln!("the kept package was installed in {:.0?}", began.elapsed());
    Ok(Installed { version: entry.version.clone(), package: entry.package.clone(), source: Source::Cache })
}

/// Rule 3, for the vendor's package. The package's file is left where
/// it is, for [`ran`] to keep or remove.
async fn from_network(release: Release) -> Result<Installed, String> {
    let mut download = reqwest::get(&release.url).await.and_then(reqwest::Response::error_for_status).map_err(|error| format!("the package could not be fetched: {error}"))?;
    let mut file = tokio::fs::File::create(PACKAGE).await.map_err(|error| format!("{PACKAGE} could not be made: {error}"))?;
    while let Some(piece) = download.chunk().await.map_err(|error| format!("the package's download broke off: {error}"))? {
        file.write_all(&piece).await.map_err(|error| format!("{PACKAGE} could not be written: {error}"))?;
    }
    file.flush().await.map_err(|error| format!("{PACKAGE} could not be written: {error}"))?;
    drop(file);
    let named = Command::new("dpkg-deb").args(["-f", PACKAGE, "Package"]).output().await.map_err(|error| format!("dpkg-deb could not be spawned: {error}"))?;
    let package = String::from_utf8_lossy(&named.stdout).trim().to_string();
    if package.is_empty() {
        return Err("the package names itself nothing".to_string());
    }
    apt(&["update"]).await?;
    apt(&["install", "-y", "--no-install-recommends", PACKAGE]).await?;
    Ok(Installed { version: release.version.unwrap_or_else(|| "unknown".to_string()), package, source: Source::Network })
}

/// Rule 5: the app's first run is over, `well` or not. Called once.
pub async fn ran(installed: &Installed, well: bool) {
    let Some(platform) = platform() else { return };
    match (installed.source, well) {
        // A release the feed gave no version to could never be told
        // from a later one, so it is not kept.
        (Source::Network, true) if !caller::by_hand() && installed.version != "unknown" => {
            let began = Instant::now();
            match cache::save(platform, &installed.version, &installed.package, PACKAGE).await {
                Ok(_) => eprintln!("Grok Bot {} ran well, and its package is kept (written in {:.0?})", installed.version, began.elapsed()),
                Err(why) => eprintln!("the package could not be kept: {why}"),
            }
        }
        (Source::Cache, false) => {
            eprintln!("Grok Bot {} from the kept package did not run well, and the package is forgotten", installed.version);
            if let Err(why) = cache::forget(platform).await {
                eprintln!("the kept package could not be forgotten: {why}");
            }
        }
        _ => {}
    }
    let _ = tokio::fs::remove_file(PACKAGE).await;
}

/// One `apt-get` run, its failure rendered as prose.
async fn apt(arguments: &[&str]) -> Result<(), String> {
    run("apt-get", arguments).await
}

/// One run of a packaging program, its failure rendered as prose.
async fn run(program: &str, arguments: &[&str]) -> Result<(), String> {
    let output = Command::new(program)
        .args(arguments)
        .env("DEBIAN_FRONTEND", "noninteractive")
        // The package's own script rebuilds the MIME database, which
        // syncs every file it writes unless told not to, and takes
        // minutes at it on a container's storage.
        .env("PKGSYSTEM_ENABLE_FSYNC", "0")
        .output()
        .await
        .map_err(|error| format!("{program} could not be spawned: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("{program} {} failed ({}): {}", arguments[0], output.status, String::from_utf8_lossy(&output.stderr)))
    }
}
