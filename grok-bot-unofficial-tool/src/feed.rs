//! The feed: what the traffic proxy hands the program of the app's
//! traffic, as it passes, and nothing kept of it.
//!
//! The proxy's addon ([`traffic`](crate::traffic)) reads none of the
//! app's traffic but three answers of the vendor's, and sends each
//! piece of those here the moment it passes. The rules:
//!
//! 1. The feed is a listener on the loopback, at [`PORT`]: a port of
//!    the container's own, which no door of the tool's leads to. The
//!    tool's `/api` is exposed to the public, so this is no route.
//! 2. What comes is a sequence of records: one byte of kind, one of
//!    event, the length of the flow's id in two bytes, the length of
//!    the data in four, both big-endian, then the id and the data.
//!    The kinds are [`TRANSCRIPTS`], [`BOTS`] and [`MADE`]; the events
//!    are [`OPEN`], [`PIECE`], [`END`] and [`DROP`], an end with nothing
//!    to be made of what came. A record of any other kind
//!    or event, or with data over [`vendor::MOST`], ends the
//!    connection.
//! 3. A flow of transcripts is the vendor's stream of every Bot's chat:
//!    its pieces are put together into frames, and what each frame
//!    holds is given to the [`watch`](crate::watch).
//! 4. A flow of Bots is the account's list of them, and one made is the
//!    answer to making one: its pieces are gathered, as far as
//!    [`vendor::MOST`], and at its end the Bots it names are given to
//!    the watch.
//! 5. A flow's buffer is freed at its end, and every flow of a
//!    connection at the connection's. No more than [`FLOWS`] are open
//!    on one connection: one more ends it.
//! 6. [`unseen`] is for how long no flow of transcripts has been open:
//!    the app closed, signed out, or between two streams.
//!
//! Nothing here is written anywhere. The addon sends no request, no
//! header and so no sign-in.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tokio::io::AsyncReadExt as _;

use crate::vendor::{self, Frames};
use crate::watch;

/// The loopback port the feed listens on (rule 1).
pub const PORT: u16 = 8083;

/// Rule 2's kinds.
const TRANSCRIPTS: u8 = 1;
const BOTS: u8 = 2;
const MADE: u8 = 3;

/// Rule 2's events.
const OPEN: u8 = 1;
const PIECE: u8 = 2;
const END: u8 = 3;
const DROP: u8 = 4;

/// The most flows open on one connection (rule 5).
const FLOWS: usize = 64;

/// One open flow.
enum Flow {
    /// Rule 3.
    Transcripts(Frames),
    /// Rule 4: whether it is the whole list, and what has come of it.
    Bots(bool, Vec<u8>),
}

/// Rule 6: how many flows of transcripts are open, and since when none
/// is. None before the feed has started.
static SIGHT: Mutex<Option<(usize, Instant)>> = Mutex::new(None);

/// Rule 6: one more or one fewer flow of transcripts.
fn sighted(more: bool) {
    if let Ok(mut sight) = SIGHT.lock() {
        let (open, since) = sight.get_or_insert((0, Instant::now()));
        if more {
            *open += 1;
        } else {
            *open = open.saturating_sub(1);
            if *open == 0 {
                *since = Instant::now();
            }
        }
    }
}

/// Rule 6: for how long no flow of transcripts has been open, or none
/// where one is.
pub fn unseen() -> Option<Duration> {
    match SIGHT.lock().ok().and_then(|sight| *sight) {
        Some((0, since)) => Some(since.elapsed()),
        Some(_) => None,
        // The feed has not started: nothing has been seen, for ever.
        None => Some(Duration::MAX),
    }
}

/// Rules 2 to 5: one connection of the addon's, to its end.
async fn connection(mut stream: tokio::net::TcpStream) {
    let mut flows: HashMap<Vec<u8>, Flow> = HashMap::new();
    loop {
        let mut head = [0u8; 8];
        if stream.read_exact(&mut head).await.is_err() {
            break;
        }
        let (kind, event) = (head[0], head[1]);
        let named = u16::from_be_bytes([head[2], head[3]]) as usize;
        let size = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if size > vendor::MOST {
            break;
        }
        let mut flow = vec![0u8; named];
        let mut data = vec![0u8; size];
        if stream.read_exact(&mut flow).await.is_err() || stream.read_exact(&mut data).await.is_err() {
            break;
        }
        match (kind, event) {
            (TRANSCRIPTS | BOTS | MADE, OPEN) => {
                if flows.len() >= FLOWS {
                    break;
                }
                let opened = if kind == TRANSCRIPTS { Flow::Transcripts(Frames::default()) } else { Flow::Bots(kind == BOTS, Vec::new()) };
                let was = flows.insert(flow, opened);
                if kind == TRANSCRIPTS && !matches!(was, Some(Flow::Transcripts(_))) {
                    sighted(true);
                }
            }
            (_, PIECE) => match flows.get_mut(&flow) {
                Some(Flow::Transcripts(frames)) => {
                    for frame in frames.push(&data) {
                        for seen in vendor::transcript(&frame) {
                            watch::seen(seen);
                        }
                    }
                }
                Some(Flow::Bots(_, body)) => {
                    if body.len() + data.len() <= vendor::MOST {
                        body.extend_from_slice(&data);
                    }
                }
                None => {}
            },
            (_, END) => match flows.remove(&flow) {
                Some(Flow::Transcripts(_)) => sighted(false),
                Some(Flow::Bots(whole, body)) => {
                    if let Some(bots) = vendor::bots(&body) {
                        watch::listed(bots, whole);
                        tokio::spawn(watch::refresh());
                    }
                }
                None => {}
            },
            (_, DROP) => {
                if let Some(Flow::Transcripts(_)) = flows.remove(&flow) {
                    sighted(false);
                }
            }
            _ => break,
        }
    }
    // Rule 5.
    for flow in flows.into_values() {
        if matches!(flow, Flow::Transcripts(_)) {
            sighted(false);
        }
    }
}

/// Rule 1: the feed, for the container's life.
pub async fn run() {
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", PORT)).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("the feed could not listen, so no Bot is followed: {error}");
            return;
        }
    };
    sighted(false);
    loop {
        match listener.accept().await {
            Ok((stream, from)) if from.ip().is_loopback() => {
                tokio::spawn(connection(stream));
            }
            Ok(_) => {}
            Err(error) => {
                eprintln!("the feed could not take a connection: {error}");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
}
