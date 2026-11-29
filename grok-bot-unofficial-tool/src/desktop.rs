//! The desktop: one virtual display in the container, holding the
//! Grok Bot app's window and a browser's, which the frontend streams.
//!
//! The person signs in to the app through the frontend. Sign-in opens
//! a web page, and the page's last step hands a link back to the app,
//! which only works where the browser and the app are on one machine.
//! So both run here.
//!
//! The rules:
//!
//! 1. The display is `Xvnc`, display [`DISPLAY`], serving VNC on the
//!    loopback at [`VNC_PORT`] with no password: the frontend is the
//!    only way to it, and the daemon's stamp is its gate. It is shared,
//!    so every open page sees the one desktop.
//! 2. A session bus, a window manager (`openbox`) and a taskbar
//!    (`tint2`) are started on it. The panel is started again whenever
//!    the display's size changes. Openbox opens every ordinary window
//!    maximized, by the image's settings.
//! 3. The browser is Debian's Chromium behind the image's
//!    `tool-browser` wrapper, and is the default for web addresses, so
//!    a link the app opens lands in it. It is not started with the
//!    desktop: the first link opens it.
//! 4. The app is started once its install has ended well and its own
//!    files are put back (see [`state`](crate::state)). Its launcher
//!    and the link schemes it claims are read from the `.desktop` file
//!    its own package installed, and never guessed. The vendor's files
//!    are not changed: a wrapper, [`APP`], starts the vendor's program
//!    with the flags a root container needs, and a `.desktop` file of
//!    ours claims the same schemes for that wrapper, so the link a
//!    sign-in page hands back reaches the app.
//! 5. The app is sent through the [`traffic`] proxy, by the same
//!    wrapper, and is not started unless the proxy is up and trusted:
//!    a session that is not logged is not wanted, and would be easy to
//!    miss.
//! 6. An app that exits is started again after [`AGAIN`].
//! 7. The app ran well where, [`WELL`] after its first start, that
//!    process is still there and has a window on the display. The
//!    [`install`] is told which, once, and keeps or forgets the app's
//!    package by it.
//! 8. What has happened so far is the [`Status`], which the frontend
//!    shows.

use std::process::Stdio;
use std::sync::RwLock;
use std::time::Duration;

use serde::Serialize;
use tokio::process::Command;

use crate::install;
use crate::traffic;

/// The display's name.
pub const DISPLAY: &str = ":1";

/// The loopback port the display serves VNC on.
pub const VNC_PORT: u16 = 5901;

/// The wrapper the app is started through (rule 4).
const APP: &str = "/usr/local/bin/tool-app";

/// The flags a Chromium program needs as root in a container: no
/// sandbox of its own, and no reliance on a large `/dev/shm`.
const FLAGS: &str = "--no-sandbox --disable-dev-shm-usage";

/// How long after the app exits it is started again (rule 6).
const AGAIN: Duration = Duration::from_secs(3);

/// How long after its first start the app is looked at, to say whether
/// it ran well (rule 7).
const WELL: Duration = Duration::from_secs(60);

/// The desktop so far (rule 8).
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    /// Whether the display is up, so the page has something to show.
    pub display: bool,
    /// `starting`, `installing`, `running`, `restarting` or `failed`.
    pub state: &'static str,
    /// What there is to say of the state, where anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The status, as last set.
static STATUS: RwLock<Status> = RwLock::new(Status { display: false, state: "starting", detail: None });

/// The status, as last set.
pub fn status() -> Status {
    STATUS.read().map(|status| status.clone()).unwrap_or(Status { display: false, state: "failed", detail: Some("the status is lost".to_string()) })
}

/// Set the state, and its detail (rule 8).
fn state(state: &'static str, detail: Option<String>) {
    if let Ok(mut status) = STATUS.write() {
        status.state = state;
        status.detail = detail;
    }
}

/// A command on the display, its output discarded.
fn command(program: &str, bus: &str) -> Command {
    let mut command = Command::new(program);
    command.env("DISPLAY", DISPLAY).env("DBUS_SESSION_BUS_ADDRESS", bus).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

/// The desktop, for the container's life: rules 1 to 6. Returns only
/// on a failure nothing here recovers from, which the status states.
pub async fn run() {
    if let Err(why) = up().await {
        eprintln!("the desktop failed: {why}");
        state("failed", Some(why));
    }
}

/// Rules 1 to 6.
async fn up() -> Result<(), String> {
    // Rule 5: the proxy starts now, beside everything else, and is
    // waited on before the app.
    tokio::spawn(traffic::ready());
    // Rule 1.
    Command::new("Xvnc")
        .args([DISPLAY, "-geometry", "1280x800", "-depth", "24", "-SecurityTypes", "None", "-localhost", "-AlwaysShared", "-rfbport", &VNC_PORT.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Xvnc could not be started: {error}"))?;
    let mut tries = 0;
    while tokio::net::TcpStream::connect(("127.0.0.1", VNC_PORT)).await.is_err() {
        tries += 1;
        if tries > 100 {
            return Err("the display did not come up".to_string());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if let Ok(mut status) = STATUS.write() {
        status.display = true;
    }
    // Rule 2.
    let bus = Command::new("dbus-daemon").args(["--session", "--fork", "--print-address"]).output().await.map_err(|error| format!("the session bus could not be started: {error}"))?;
    let bus = String::from_utf8_lossy(&bus.stdout).trim().to_string();
    command("openbox", &bus).spawn().map_err(|error| format!("openbox could not be started: {error}"))?;
    let panel = command("tint2", &bus).spawn().map_err(|error| format!("tint2 could not be started: {error}"))?;
    tokio::spawn(panel_follows(panel, bus.clone()));
    // Rule 3: the browser is not started here; the first link opens it.
    defaults(&[]).await?;
    // Rule 4.
    state("installing", None);
    let installed = match install::installed().await {
        Ok(installed) => installed,
        Err(why) => return Err(format!("Grok Bot was not installed: {why}")),
    };
    let launcher = launcher(&installed.package).await?;
    // Rule 5.
    if let Err(why) = traffic::ready().await {
        return Err(format!("the app's traffic cannot be logged, so the app was not started: {why}"));
    }
    let proxy = format!("http://127.0.0.1:{}", traffic::PORT);
    write(
        APP,
        &format!(
            "#!/bin/sh\nexport HTTP_PROXY={proxy} HTTPS_PROXY={proxy} http_proxy={proxy} https_proxy={proxy}\nexport NO_PROXY=localhost,127.0.0.1 no_proxy=localhost,127.0.0.1\nexport NODE_USE_ENV_PROXY=1 NODE_EXTRA_CA_CERTS={}\nexec \"{}\" {FLAGS} --proxy-server={proxy} \"$@\"\n",
            traffic::CERTIFICATE,
            launcher.program
        ),
        true,
    )
    .await?;
    let schemes: Vec<String> = launcher.schemes.iter().map(|scheme| format!("x-scheme-handler/{scheme}")).collect();
    write(
        "/root/.local/share/applications/tool-app.desktop",
        &format!("[Desktop Entry]\nType=Application\nName=Grok Bot\nExec={APP} %U\nTerminal=false\nMimeType={};\n", schemes.join(";")),
        false,
    )
    .await?;
    defaults(&schemes).await?;
    // The app's files, as an earlier container left them, are back
    // before the app is ever started.
    crate::state::restored().await;
    // Rules 4 and 6.
    let mut first = true;
    loop {
        let mut app = command(APP, &bus).spawn().map_err(|error| format!("Grok Bot could not be started: {error}"))?;
        state("running", Some(format!("Grok Bot {} ({})", installed.version, installed.source.phrase())));
        // Rule 7.
        if std::mem::take(&mut first) {
            let process = app.id();
            tokio::spawn(async move {
                tokio::time::sleep(WELL).await;
                let well = match process {
                    Some(process) => ran_well(process).await,
                    None => false,
                };
                install::ran(installed, well).await;
            });
        }
        let exit = app.wait().await.map_err(|error| format!("Grok Bot could not be waited on: {error}"))?;
        eprintln!("Grok Bot exited: {exit}");
        state("restarting", Some(format!("Grok Bot exited ({exit}) and is being started again")));
        tokio::time::sleep(AGAIN).await;
    }
}

/// Rule 7's test, made [`WELL`] after the app's first start: whether
/// the process started then is still there, and a window on the display
/// is its own or a descendant's.
async fn ran_well(process: u32) -> bool {
    if tokio::fs::metadata(format!("/proc/{process}")).await.is_err() {
        return false;
    }
    let Some(listed) = xprop(&["-root", "_NET_CLIENT_LIST"]).await else { return false };
    let windows: Vec<&str> = listed.split(|c: char| c == ',' || c.is_whitespace()).filter(|word| word.starts_with("0x")).collect();
    for window in windows {
        let Some(owner) = xprop(&["-id", window, "_NET_WM_PID"]).await else { continue };
        let Some(owner) = owner.rsplit('=').next().and_then(|number| number.trim().parse::<u32>().ok()) else { continue };
        if descends(owner, process).await {
            return true;
        }
    }
    false
}

/// What `xprop` prints for `arguments`, or none where it fails.
async fn xprop(arguments: &[&str]) -> Option<String> {
    let output = Command::new("xprop").args(arguments).env("DISPLAY", DISPLAY).stdin(Stdio::null()).stderr(Stdio::null()).output().await.ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).to_string())
}

/// Whether the process `child` is `ancestor`, or descends from it.
async fn descends(child: u32, ancestor: u32) -> bool {
    let mut process = child;
    // No tree here is deep; the bound only ends a walk gone wrong.
    for _ in 0..64 {
        if process == ancestor {
            return true;
        }
        if process <= 1 {
            return false;
        }
        let Ok(stat) = tokio::fs::read_to_string(format!("/proc/{process}/stat")).await else { return false };
        // The parent is the second field after the name, which is in
        // brackets and may itself hold spaces and brackets.
        let Some(parent) = stat.rsplit(')').next().and_then(|rest| rest.split_whitespace().nth(1)).and_then(|number| number.parse::<u32>().ok()) else { return false };
        process = parent;
    }
    false
}

/// The panel, started again whenever the display's size changes: the
/// frontend resizes the display to its frame, and the panel does not
/// always move with it, which leaves it out of sight.
async fn panel_follows(mut panel: tokio::process::Child, bus: String) {
    let mut last = size().await;
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let now = size().await;
        if now.is_some() && now != last {
            last = now;
            let _ = panel.kill().await;
            match command("tint2", &bus).spawn() {
                Ok(started) => panel = started,
                Err(error) => {
                    eprintln!("tint2 could not be started again: {error}");
                    return;
                }
            }
        }
    }
}

/// The display's size, as `xdpyinfo` states it.
async fn size() -> Option<String> {
    let info = Command::new("xdpyinfo").env("DISPLAY", DISPLAY).stdin(Stdio::null()).stderr(Stdio::null()).output().await.ok()?;
    let text = String::from_utf8_lossy(&info.stdout).to_string();
    text.lines().find_map(|line| line.trim().strip_prefix("dimensions:")).and_then(|rest| rest.split_whitespace().next()).map(str::to_string)
}

/// What the app's own `.desktop` file says of it.
struct Launcher {
    /// The program its `Exec` line starts.
    program: String,
    /// The link schemes it claims, each without `x-scheme-handler/`.
    schemes: Vec<String>,
}

/// Rule 4's reading: the launcher of the package named, from the
/// `.desktop` file the package installed.
async fn launcher(package: &str) -> Result<Launcher, String> {
    let listed = Command::new("dpkg").args(["-L", package]).output().await.map_err(|error| format!("dpkg could not be run: {error}"))?;
    let listed = String::from_utf8_lossy(&listed.stdout).to_string();
    let path = listed.lines().find(|line| line.starts_with("/usr/share/applications/") && line.ends_with(".desktop")).ok_or_else(|| format!("the package `{package}` installed no launcher"))?;
    let text = tokio::fs::read_to_string(path).await.map_err(|error| format!("{path} could not be read: {error}"))?;
    let exec = text.lines().find_map(|line| line.strip_prefix("Exec=")).ok_or_else(|| format!("{path} names no program"))?;
    // The program is the line's first word, or its first quoted run.
    let program = match exec.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or_default(),
        None => exec.split_whitespace().next().unwrap_or_default(),
    };
    if program.is_empty() {
        return Err(format!("{path} names no program"));
    }
    let schemes = text
        .lines()
        .find_map(|line| line.strip_prefix("MimeType="))
        .map(|types| types.split(';').filter_map(|kind| kind.strip_prefix("x-scheme-handler/")).map(str::to_string).collect())
        .unwrap_or_default();
    Ok(Launcher { program: program.to_string(), schemes })
}

/// The defaults: the browser for web addresses and pages (rule 3), and
/// the app's wrapper for each of `schemes` (rule 4).
async fn defaults(schemes: &[String]) -> Result<(), String> {
    let mut text = "[Default Applications]\n".to_string();
    for kind in ["x-scheme-handler/http", "x-scheme-handler/https", "text/html"] {
        text.push_str(&format!("{kind}=tool-browser.desktop\n"));
    }
    for scheme in schemes {
        text.push_str(&format!("{scheme}=tool-app.desktop\n"));
    }
    write("/root/.config/mimeapps.list", &text, false).await
}

/// A file written whole, its directory made; executable where asked.
async fn write(path: &str, text: &str, executable: bool) -> Result<(), String> {
    if let Some(parent) = std::path::Path::new(path).parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|error| format!("{} could not be made: {error}", parent.display()))?;
    }
    tokio::fs::write(path, text).await.map_err(|error| format!("{path} could not be written: {error}"))?;
    // The image is Linux; the gate only lets the crate be checked
    // elsewhere.
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt as _;
        tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).await.map_err(|error| format!("{path} could not be made executable: {error}"))?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    Ok(())
}
