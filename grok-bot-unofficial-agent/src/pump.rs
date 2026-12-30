//! The Bot's run in the tool, held for as long as the agent lives, and
//! what it says, handed to the agent's run.
//!
//! The rules:
//!
//! 1. Once the gate is open ([`setup`](crate::setup)), the Bot's run in
//!    the tool is opened ([`tool::begin`]) and read for as long as it
//!    lasts. When it ends, or could not be opened, it is opened again,
//!    after [`setup::EVERY`], or [`setup::LATER`] where the tool or the
//!    authorizer has to be asked anew. A refusal of the tool's closes
//!    the gate first ([`setup::lost`]). Where the authorizer refuses,
//!    or the gate fails, nothing is asked again until a message opens
//!    the gate ([`setup::opened`]).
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
//!    be opened, are told so, with why where it failed, and end
//!    ([`run`](crate::run)). Nothing held outlives the tool's run it
//!    came from.
//! 5. What a run was handed and did not read, when it ends however it
//!    ends, is held again, first, but for an `idle` with nothing before
//!    it; and where anything is held again, a run is asked for, as in
//!    rule 3 ([`Taken`]).
//! 6. A chat run skips an `idle` handed before its messages were put
//!    into the Bot ([`Taken::posted`]): it is the end of what went
//!    before.
//!
//! 7. What the agent has to say itself ([`say`]) goes to the run that is
//!    open, or is held with an `idle` after it, for a run of its own.
//!
//! [`Client::autonomous`]: diverge_sdk::container_proxy::inside::Client::autonomous

use std::collections::VecDeque;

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
    /// The tool's run ended (rule 4), and why where it failed.
    Ended(Option<String>),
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

/// Rule 1: the tool's run, opened and read, for as long as the agent
/// lives.
pub async fn pump() {
    loop {
        if let Err(why) = setup::ready().await {
            ended(Some(why)).await;
            setup::opened().await;
        }
        let after = match tool::begin().await {
            Ok(mut events) => {
                // Rule 2: withdrawn, every one, when the tool's run ends.
                let mut approvals = Approvals::default();
                while let Some(data) = events.next().await {
                    match convert::convert(&data) {
                        Converted::Approval(approval) => approvals.item(approval),
                        converted => hand(converted).await,
                    }
                }
                ended(None).await;
                setup::EVERY
            }
            Err(refused) => {
                eprintln!("the Bot is not watched: {}", refused.why());
                let after = match &refused {
                    Refused::Final(_) => {
                        setup::lost();
                        ended(Some(refused.why())).await;
                        setup::opened().await;
                        continue;
                    }
                    Refused::Answered(..) => {
                        setup::lost();
                        setup::LATER
                    }
                    Refused::Undecided(_) => setup::LATER,
                    Refused::Unregistered | Refused::Unsent(_) | Refused::Lost(_) => setup::EVERY,
                };
                ended(Some(refused.why())).await;
                after
            }
        };
        tokio::time::sleep(after).await;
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

/// Rule 7.
pub async fn say(converted: Converted) {
    let mut route = ROUTE.lock().await;
    if let Some(current) = route.current.as_ref().filter(|current| !current.is_closed()) {
        let _ = current.send(Handed::Item(converted));
        return;
    }
    route.held.extend([converted, Converted::Idle]);
    ask(route).await;
}

/// Rule 3: a run of the agent's own, asked for where none was.
async fn ask(mut route: tokio::sync::MutexGuard<'_, Route>) {
    if route.asked {
        return;
    }
    route.asked = true;
    drop(route);
    if tool::client().await.autonomous().await.is_err() {
        ROUTE.lock().await.asked = false;
    }
}

/// Rule 4: the tool's run ended, or could not be opened, and why.
async fn ended(why: Option<String>) {
    let mut route = ROUTE.lock().await;
    route.held.clear();
    if let Some(current) = route.current.take() {
        let _ = current.send(Handed::Ended(why));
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
        let _ = current.send(Handed::Ended(None));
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
                Handed::Ended(_) => {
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
