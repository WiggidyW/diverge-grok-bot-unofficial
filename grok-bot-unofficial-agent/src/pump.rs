//! The Bot's run in the tool, held for as long as the agent lives, and
//! what it says, handed to the agent's run.
//!
//! The rules:
//!
//! 1. Once the gate is open ([`setup`](crate::setup)), the Bot's run in
//!    the tool is opened ([`tool::begin`]) and read for as long as it
//!    lasts. When it ends, or is refused, it is opened again after
//!    [`setup::EVERY`]. A refusal of the tool's closes the gate first
//!    ([`setup::lost`]), so that the gate's request says why.
//! 2. An `approval` is a request ([`approvals`](crate::approvals)) for
//!    as long as the tool's run lasts, and never asks for a run.
//! 3. Anything else goes to the agent's run where one is open. With
//!    none open, an `idle` with nothing held is dropped; anything else
//!    is held, at most [`HELD`] of it, the oldest let go, and a run of
//!    the agent's own is asked for ([`Client::autonomous`]), once until
//!    a run begins. An `idle` held after what is held ends the run that
//!    takes it, as it would have.
//! 4. A run that begins takes everything held. A run of the agent's own
//!    that finds nothing held, and a run whose tool's run ends or cannot
//!    be opened, are told so, and end ([`run`](crate::run)). Nothing
//!    held outlives the tool's run it came from.
//! 5. What a run was handed and did not read, when it ends however it
//!    ends, is held again, first, but for an `idle` with nothing before
//!    it; and where anything is held again, a run is asked for, as in
//!    rule 3 ([`Taken`]).
//! 6. A chat run skips an `idle` handed before its messages were put
//!    into the Bot ([`Taken::posted`]): it is the end of what went
//!    before.
//!
//! [`Client::autonomous`]: diverge_sdk::container_proxy::inside::Client::autonomous

use std::collections::VecDeque;

use diverge_sdk::daemon::endpoints::dependency_tools::api::server::response::Frame;
use futures_util::StreamExt as _;
use tokio::sync::{Mutex, mpsc};

use crate::approvals::Approvals;
use crate::convert::{self, Converted};
use crate::setup;
use crate::tool::{self, Refused};

/// The most held for a run not yet begun (rule 3).
const HELD: usize = 256;

/// What the agent's run is handed.
pub enum Handed {
    /// One item of the tool's.
    Item(Converted),
    /// The tool's run ended (rule 4).
    Ended,
}

/// Where what the tool says goes.
struct Route {
    /// The agent's run, where one is open.
    current: Option<mpsc::UnboundedSender<Handed>>,
    /// Rule 3: what is held for a run not yet begun.
    held: VecDeque<Converted>,
    /// Rule 3: whether a run of the agent's own was asked for.
    asked: bool,
}

static ROUTE: Mutex<Route> = Mutex::const_new(Route { current: None, held: VecDeque::new(), asked: false });

/// The data of one server-sent event: its `data` lines, joined by
/// newlines; `None` where it has none, as a comment has none.
fn data(event: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(event);
    let lines: Vec<&str> = text.lines().filter_map(|line| line.strip_prefix("data:")).map(|line| line.strip_prefix(' ').unwrap_or(line)).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Rule 1: the tool's run, opened and read, for as long as the agent
/// lives.
pub async fn pump() {
    loop {
        setup::ready().await;
        match tool::begin().await {
            Ok(mut answers) => {
                // Rule 2: withdrawn, every one, when the tool's run ends.
                let mut approvals = Approvals::default();
                // What has come down and is not yet a whole event.
                let mut buffer: Vec<u8> = Vec::new();
                while let Some(Ok(Frame::Body(bytes))) = answers.next().await {
                    buffer.extend_from_slice(&bytes);
                    while let Some(at) = buffer.windows(2).position(|pair| pair == b"\n\n") {
                        let event: Vec<u8> = buffer.drain(..at + 2).collect();
                        let Some(data) = data(&event) else { continue };
                        match convert::convert(&data) {
                            Converted::Approval(approval) => approvals.item(approval),
                            converted => hand(converted).await,
                        }
                    }
                }
                ended().await;
            }
            Err(Refused::Answered(..)) => {
                setup::lost();
                ended().await;
            }
            Err(_) => ended().await,
        }
        tokio::time::sleep(setup::EVERY).await;
    }
}

/// Rule 3: one item, to the agent's run, or held.
async fn hand(converted: Converted) {
    let mut route = ROUTE.lock().await;
    if let Some(current) = route.current.as_ref().filter(|current| !current.is_closed()) {
        let _ = current.send(Handed::Item(converted));
        return;
    }
    if converted == Converted::Idle && route.held.is_empty() {
        return;
    }
    if route.held.len() >= HELD {
        route.held.pop_front();
    }
    route.held.push_back(converted);
    ask(route).await;
}

/// Rule 3: a run of the agent's own, asked for where none was.
async fn ask(mut route: tokio::sync::MutexGuard<'_, Route>) {
    if route.asked {
        return;
    }
    route.asked = true;
    drop(route);
    if tool::client().autonomous().await.is_err() {
        ROUTE.lock().await.asked = false;
    }
}

/// Rule 4: the tool's run ended.
async fn ended() {
    let mut route = ROUTE.lock().await;
    route.held.clear();
    if let Some(current) = route.current.take() {
        let _ = current.send(Handed::Ended);
    }
}

/// Rule 4: a run of the agent's, begun, of its own where `autonomous`:
/// where it is handed what the tool says. None where one is open.
pub async fn begin(autonomous: bool) -> Option<Taken> {
    let mut route = ROUTE.lock().await;
    if route.current.as_ref().is_some_and(|current| !current.is_closed()) {
        return None;
    }
    let (current, handed) = mpsc::unbounded_channel();
    if autonomous && route.held.is_empty() {
        let _ = current.send(Handed::Ended);
    }
    for held in route.held.drain(..) {
        let _ = current.send(Handed::Item(held));
    }
    route.asked = false;
    route.current = Some(current);
    Some(Taken { handed: Some(handed), read: VecDeque::new() })
}

/// What a run is handed (rule 4), and, when it ends, what it did not
/// read, held again (rule 5).
pub struct Taken {
    /// Where it is handed what the tool says.
    handed: Option<mpsc::UnboundedReceiver<Handed>>,
    /// Rule 6: what came before its messages were put into the Bot.
    read: VecDeque<Handed>,
}

impl Taken {
    /// The next thing handed. None where nothing more can come.
    pub async fn next(&mut self) -> Option<Handed> {
        if let Some(handed) = self.read.pop_front() {
            return Some(handed);
        }
        self.handed.as_mut()?.recv().await
    }

    /// Rule 6: the run's messages were put into the Bot; an `idle`
    /// handed before then is skipped.
    pub fn posted(&mut self) {
        let Some(handed) = self.handed.as_mut() else { return };
        while let Ok(item) = handed.try_recv() {
            if !matches!(item, Handed::Item(Converted::Idle)) {
                self.read.push_back(item);
            }
        }
    }
}

impl Drop for Taken {
    /// Rule 5.
    fn drop(&mut self) {
        let Some(mut handed) = self.handed.take() else { return };
        handed.close();
        let mut unread: Vec<Converted> = Vec::new();
        for handed in self.read.drain(..).chain(std::iter::from_fn(|| handed.try_recv().ok())) {
            match handed {
                Handed::Item(converted) => unread.push(converted),
                // Nothing held outlives the tool's run it came from.
                Handed::Ended => {
                    unread.clear();
                    break;
                }
            }
        }
        while unread.first() == Some(&Converted::Idle) {
            unread.remove(0);
        }
        if unread.is_empty() {
            return;
        }
        tokio::spawn(async move {
            let mut route = ROUTE.lock().await;
            for converted in unread.into_iter().rev() {
                route.held.push_front(converted);
            }
            route.held.truncate(HELD);
            ask(route).await;
        });
    }
}
