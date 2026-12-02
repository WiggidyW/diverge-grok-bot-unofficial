//! Each Bot, watched: what the vendor last said of it, whether it is
//! idle, and the run that is told what is seen.
//!
//! The app's traffic says what every Bot of the account is doing, all
//! the time ([`feed`](crate::feed)). The tool keeps a small record of
//! each of its own Bots from that, whether or not a run is open, so
//! that a run knows where its Bot stands the moment it opens, and when
//! the Bot has gone idle. The rules:
//!
//! 1. A vendor Bot is the tool's where its name, in the app's list of
//!    the account's Bots, is the `bot_name` of a Bot the tool serves
//!    ([`store`](crate::store)). Two of one name: the later in the
//!    list. What is seen of any other vendor Bot is dropped unread.
//! 2. A record is fixed in size: the last state, the approvals pending,
//!    how many calls wait for a result, when a message was last posted,
//!    and the number of the last chat entry seen. With no run open,
//!    what is seen updates the record and is dropped: nothing is kept
//!    for a later run.
//! 3. A Bot is **idle** when nothing of its is open. What is open:
//!    - its chat in a turn, or its routines running: from a state that
//!      says so until one that does not, and no longer than the state
//!      holds ([`VALID`] where it does not say);
//!    - a message just posted to it: until its next state, and no
//!      longer than [`POSTED`];
//!    - a call or a read at its MCP server: from its arrival until its
//!      result has gone back ([`Call`]);
//!    - an approval: from an entry asking for one, or a state marked
//!      so, until that entry's status changes, or a state comes without
//!      the mark after one with it, or the chat is in a turn again. It
//!      has no time limit.
//! 4. A state said again and unchanged renews how long it holds, and is
//!    no item. An `activity` item is sent when the chat's activity is
//!    not the last one sent to that run.
//! 5. A chat entry is sent once. The vendor numbers a chat's entries,
//!    rising, and says some again: unchanged, or changed under the
//!    same number, as an approval is when the person allows it. So an
//!    entry numbered above the last seen is sent; one numbered the
//!    same is sent where it is not what that one was; and one numbered
//!    below is sent only where it is the new status of an approval
//!    still pending. Every text of the vendor's has any bearer token
//!    in it blanked ([`item::blanked`]): a person pastes a Bot its
//!    key.
//! 6. A record goes with its Bot: when the tool serves the Bot no more
//!    ([`forget`]), when the vendor's id for that name changes or is
//!    listed no more, and by itself once nothing is open, its state
//!    holds no longer, and it has no run ([`swept`]). A Bot with no
//!    record is idle.
//! 7. A run's items wait in a queue of [`QUEUE`]. A run whose reader
//!    lets it fill is ended.
//! 8. A message is put into a run under a **hold** ([`hold`]), taken
//!    only while the run is open and not closing, and counted on the
//!    run: any number at once. A run that has been idle long enough
//!    ends by [`finish`] alone, which ends it only where nothing of
//!    the Bot's is open and no hold is held, and under the lock a hold
//!    is taken under. So a hold is never taken on a run that then ends
//!    idle: either the hold came first and the run goes on, or the run
//!    ended first and there is no hold. A run is known by a number
//!    ([`begin`]), so that the end of one is never the end of the next.
//! 9. A run that must end whatever is open, on an error, is first
//!    **closing** ([`closing`]): no hold is taken on it any more, and
//!    it waits for those held ([`held`]) before it ends, so that what
//!    was posted under them is told of.

use std::collections::{BTreeSet, HashMap};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::mpsc;

use crate::item::{self, Item};
use crate::store;
use crate::vendor::{self, Activity, Seen};

/// How long a state holds where it does not say (rule 3).
const VALID: Duration = Duration::from_secs(90);

/// How long a posted message is open with no state after it (rule 3).
const POSTED: Duration = Duration::from_secs(30);

/// The most approvals held pending for one Bot (rule 2).
const APPROVALS: usize = 16;

/// How many items wait for a run's reader (rule 7).
const QUEUE: usize = 256;

/// How often the records are swept (rule 6).
const SWEEP: Duration = Duration::from_secs(30);

/// What the vendor last stated of a Bot, and until when it holds.
struct Stated {
    active: bool,
    background: bool,
    until: Instant,
}

/// One Bot's record (rule 2).
#[derive(Default)]
struct Record {
    state: Option<Stated>,
    /// Whether the last state was marked as waiting for an approval.
    mark: bool,
    /// The approvals pending, by the vendor's id of each.
    approvals: BTreeSet<String>,
    /// The calls and reads waiting for a result.
    calls: u32,
    /// When a message was last posted, with no state since.
    posted: Option<Instant>,
    /// The number of the last chat entry seen (rule 5).
    seq: u64,
    /// A hash of that entry, by which it is known said again.
    last: u64,
}

impl Record {
    /// Rule 3: whether anything is open.
    fn open(&self, now: Instant) -> bool {
        self.state.as_ref().is_some_and(|state| state.until > now && (state.active || state.background))
            || self.posted.is_some_and(|posted| now.saturating_duration_since(posted) < POSTED)
            || self.calls > 0
            || self.mark
            || !self.approvals.is_empty()
    }

    /// Rule 6: whether the record says anything a missing one does not.
    fn live(&self, now: Instant) -> bool {
        self.open(now) || self.state.as_ref().is_some_and(|state| state.until > now)
    }
}

/// A run, as the watch sees it.
struct Run {
    /// Its number (rule 8).
    number: u64,
    /// The holds on it (rule 8).
    holds: u32,
    /// Whether it takes no more (rule 9).
    closing: bool,
    /// Where its items go (rule 7).
    items: mpsc::Sender<Item>,
    /// The activity last sent to it (rule 4).
    sent: Option<Activity>,
}

/// Everything watched.
#[derive(Default)]
struct Watch {
    /// The account's Bots, as the app last listed them.
    listed: Vec<vendor::Bot>,
    /// The tool's Bots: each name, and its template.
    ours: HashMap<String, String>,
    /// Rule 1: each vendor id that is one of ours, and its template.
    vendor: HashMap<String, String>,
    /// The records, by template.
    records: HashMap<String, Record>,
    /// The open runs, by template.
    runs: HashMap<String, Run>,
}

impl Watch {
    /// Rules 1 and 6: the vendor ids that are ours, worked out again.
    /// A template whose vendor id is not what it was loses its record.
    fn relate(&mut self) {
        let mut vendor = HashMap::new();
        for bot in &self.listed {
            if let Some(template) = self.ours.get(&bot.name) {
                // The later of one name is the one.
                vendor.retain(|_, held| held != template);
                vendor.insert(bot.id.clone(), template.clone());
            }
        }
        let was: HashMap<&String, &String> = self.vendor.iter().map(|(id, template)| (template, id)).collect();
        let is: HashMap<&String, &String> = vendor.iter().map(|(id, template)| (template, id)).collect();
        let changed: Vec<String> = self.records.keys().filter(|template| was.get(template) != is.get(template) || !self.ours.values().any(|held| &held == template)).cloned().collect();
        for template in changed {
            // A call still waiting is the tool's own to count.
            match self.records.get(&template).map(|record| record.calls) {
                Some(calls) if calls > 0 && self.ours.values().any(|held| *held == template) => {
                    self.records.insert(template, Record { calls, ..Record::default() });
                }
                _ => {
                    self.records.remove(&template);
                }
            }
        }
        self.vendor = vendor;
    }

    /// An item, to the Bot's run where it has one (rule 7).
    fn send(&mut self, template: &str, item: Item) {
        if let Some(run) = self.runs.get(template)
            && run.items.try_send(item).is_err()
        {
            // Full, or nobody reads: the run is over.
            self.runs.remove(template);
        }
    }

    /// Rules 3 and 4: a state of a Bot's.
    fn state(&mut self, now: Instant, state: vendor::State) {
        let Some(template) = self.vendor.get(&state.bot).cloned() else { return };
        let record = self.records.entry(template.clone()).or_default();
        if state.active || (record.mark && !state.approval) {
            record.approvals.clear();
        }
        record.mark = state.approval;
        record.posted = None;
        record.state = Some(Stated { active: state.active, background: state.background, until: now + state.valid.unwrap_or(VALID) });
        // Rule 4.
        let activity = state.activity.filter(|_| state.active);
        let Some(run) = self.runs.get_mut(&template) else { return };
        if run.sent == activity {
            return;
        }
        run.sent = activity.clone();
        if let Some(activity) = activity {
            self.send(&template, Item::Activity { at: item::now(), kind: activity.kind, tool: activity.tool, label: activity.label });
        }
    }

    /// Rules 3 and 5: an entry of a Bot's chat.
    fn entry(&mut self, entry: vendor::Entry) {
        let Some(template) = self.vendor.get(&entry.bot).cloned() else { return };
        let record = self.records.entry(template.clone()).or_default();
        let hash = {
            use std::hash::{Hash as _, Hasher as _};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            entry.entry.to_string().hash(&mut hasher);
            hasher.finish()
        };
        let item = item(entry.entry);
        // An approval still pending, with a status that is not.
        let decided = matches!(&item, Item::Approval { id, status, .. } if record.approvals.contains(id) && status.as_deref().is_some_and(|status| status != "pending"));
        if entry.seq != 0 && !decided {
            if entry.seq < record.seq || (entry.seq == record.seq && hash == record.last) {
                return;
            }
        }
        if entry.seq >= record.seq {
            record.seq = entry.seq;
            record.last = hash;
        }
        if let Item::Approval { id, status, .. } = &item {
            if status.as_deref() == Some("pending") || status.is_none() {
                if record.approvals.len() < APPROVALS {
                    record.approvals.insert(id.clone());
                }
            } else {
                record.approvals.remove(id);
            }
        }
        self.send(&template, item);
    }

    /// Rules 8 and 9: a hold on the Bot's run, taken where it has one
    /// open and not closing. The run's number, where it was.
    fn hold(&mut self, template: &str) -> Option<u64> {
        let run = self.runs.get_mut(template).filter(|run| !run.closing && !run.items.is_closed())?;
        run.holds += 1;
        Some(run.number)
    }

    /// Rule 8: a hold on the run of that number, let go.
    fn unhold(&mut self, template: &str, number: u64) {
        if let Some(run) = self.runs.get_mut(template).filter(|run| run.number == number) {
            run.holds = run.holds.saturating_sub(1);
        }
    }

    /// Rule 9: the run of that number, closing.
    fn closing(&mut self, template: &str, number: u64) {
        if let Some(run) = self.runs.get_mut(template).filter(|run| run.number == number) {
            run.closing = true;
        }
    }

    /// Rule 9: whether a hold is held on the run of that number.
    fn held(&self, template: &str, number: u64) -> bool {
        self.runs.get(template).is_some_and(|run| run.number == number && run.holds > 0)
    }

    /// Rule 8: the run of that number ended, where nothing of the
    /// Bot's is open. Whether it is over: ended now, or gone already.
    fn finish(&mut self, template: &str, number: u64, now: Instant) -> bool {
        let Some(run) = self.runs.get(template).filter(|run| run.number == number) else {
            return true;
        };
        if run.holds > 0 || self.records.get(template).is_some_and(|record| record.open(now)) {
            return false;
        }
        self.runs.remove(template);
        true
    }

    /// Rule 6: the records that say nothing, dropped.
    fn swept(&mut self, now: Instant) {
        let runs = &self.runs;
        self.records.retain(|template, record| record.live(now) || runs.contains_key(template));
    }
}

/// A string of the vendor's object, at `path`.
fn string(value: &Value, path: &[&str]) -> Option<String> {
    path.iter().try_fold(value, |value, key| value.get(key)).and_then(Value::as_str).map(item::blanked)
}

/// Rule 5: every string in `value`, with any bearer token blanked.
fn scrubbed(mut value: Value) -> Value {
    fn scrub(value: &mut Value) {
        match value {
            Value::String(text) => *text = item::blanked(text),
            Value::Array(values) => values.iter_mut().for_each(scrub),
            Value::Object(members) => members.values_mut().for_each(scrub),
            _ => {}
        }
    }
    scrub(&mut value);
    value
}

/// The item a chat entry is, by the vendor's `kind` and, for what the
/// Bot sends, its message's `type`.
fn item(entry: Value) -> Item {
    let at = item::now();
    let kind = string(&entry, &["kind"]).unwrap_or_default();
    let id = string(&entry, &["id"]).unwrap_or_default();
    let written_at = entry.get("timestampMs").and_then(Value::as_u64);
    match (kind.as_str(), entry.get("role").and_then(Value::as_str), entry.get("message").and_then(|message| message.get("type")).and_then(Value::as_str)) {
        ("message", Some("user"), _) => Item::Typed { at, id, text: string(&entry, &["content"]).unwrap_or_default(), written_at },
        ("send-message", _, Some("text")) => Item::Message { at, id, request: string(&entry, &["requestId"]), text: string(&entry, &["message", "content"]).unwrap_or_default(), written_at },
        ("send-message", _, Some("auto-review-approval")) => {
            let of = |member: &str| string(&entry, &["message", "approval", member]);
            Item::Approval { at, id: of("requestId").unwrap_or(id), surface: of("surface"), summary: of("summary"), reason: of("reason"), caution: of("cautionNote"), status: of("status"), command: of("command") }
        }
        ("event", _, _) => Item::Event { at, event: scrubbed(entry.get("event").cloned().unwrap_or(entry)) },
        _ => Item::Other { at, kind, entry: scrubbed(entry) },
    }
}

/// The one watch.
static WATCH: LazyLock<Mutex<Watch>> = LazyLock::new(|| Mutex::new(Watch::default()));

/// The watch, held. A poisoned lock is taken all the same: every
/// change to it is whole before the lock is let go.
fn watch() -> std::sync::MutexGuard<'static, Watch> {
    WATCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What the transcript stream held of a Bot.
pub fn seen(seen: Seen) {
    let mut watch = watch();
    match seen {
        Seen::State(state) => watch.state(Instant::now(), state),
        Seen::Entry(entry) => watch.entry(entry),
    }
}

/// The account's Bots, as the app was told them: all of them, where
/// `whole`, or some more.
pub fn listed(bots: Vec<vendor::Bot>, whole: bool) {
    let mut watch = watch();
    if whole {
        watch.listed = bots;
    } else {
        for bot in bots {
            watch.listed.retain(|held| held.id != bot.id);
            watch.listed.push(bot);
        }
    }
    watch.relate();
}

/// Rule 1: the tool's Bots, read again. Called when they may have
/// changed, and when the account's Bots have.
pub async fn refresh() {
    let Ok(bots) = store::all().await else { return };
    let mut watch = watch();
    watch.ours = bots.into_iter().map(|bot| (bot.bot_name, bot.template)).collect();
    watch.relate();
}

/// Rule 6: a Bot the tool serves no more.
pub fn forget(template: &str) {
    let mut watch = watch();
    watch.ours.retain(|_, held| held != template);
    watch.runs.remove(template);
    watch.relate();
}

/// Whether the vendor's Bot of this template is known (rule 1).
pub fn known(template: &str) -> bool {
    watch().vendor.values().any(|held| held == template)
}

/// Rule 3: whether anything of the Bot's is open.
pub fn open(template: &str) -> bool {
    watch().records.get(template).is_some_and(|record| record.open(Instant::now()))
}

/// The Bot's run, begun: its number, and where its items come. None
/// where it has one.
pub fn begin(template: &str) -> Option<(u64, mpsc::Receiver<Item>)> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let mut watch = watch();
    if watch.runs.get(template).is_some_and(|run| !run.items.is_closed()) {
        return None;
    }
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (items, read) = mpsc::channel(QUEUE);
    watch.runs.insert(template.to_string(), Run { number, holds: 0, closing: false, items, sent: None });
    Some((number, read))
}

/// Rule 8: the run of that number, ended whatever is open.
pub fn end(template: &str, number: u64) {
    let mut watch = watch();
    if watch.runs.get(template).is_some_and(|run| run.number == number) {
        watch.runs.remove(template);
    }
}

/// Rule 8: the run of that number ended, where nothing of the Bot's is
/// open. Whether it is over.
pub fn finish(template: &str, number: u64) -> bool {
    watch().finish(template, number, Instant::now())
}

/// Rule 8: a hold on a run, for as long as this lives.
pub struct Hold {
    template: String,
    number: u64,
}

impl Drop for Hold {
    fn drop(&mut self) {
        watch().unhold(&self.template, self.number);
    }
}

/// Rule 8: a hold on the Bot's run. None where the Bot has no run
/// open, or the one it has is closing.
pub fn hold(template: &str) -> Option<Hold> {
    let number = watch().hold(template)?;
    Some(Hold { template: template.to_string(), number })
}

/// Rule 9: the run of that number takes no more holds.
pub fn closing(template: &str, number: u64) {
    watch().closing(template, number);
}

/// Rule 9: whether a hold is held on the run of that number.
pub fn held(template: &str, number: u64) -> bool {
    watch().held(template, number)
}

/// An item of the tool's own, to the Bot's run where it has one.
pub fn emit(template: &str, item: Item) {
    watch().send(template, item);
}

/// Rule 3: a message was posted to the Bot.
pub fn posted(template: &str) {
    watch().records.entry(template.to_string()).or_default().posted = Some(Instant::now());
}

/// Rule 3: one call or read at the Bot's MCP server, open for as long
/// as this lives.
pub struct Call {
    template: String,
}

impl Call {
    /// A call, arrived.
    pub fn new(template: &str) -> Call {
        watch().records.entry(template.to_string()).or_default().calls += 1;
        Call { template: template.to_string() }
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        if let Some(record) = watch().records.get_mut(&self.template) {
            record.calls = record.calls.saturating_sub(1);
        }
    }
}

/// Rule 6, for the container's life.
pub async fn swept() {
    loop {
        tokio::time::sleep(SWEEP).await;
        watch().swept(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vendor::tests::JOHN;

    const TEMPLATE: &str = "template-john";

    fn watching() -> Watch {
        let mut watch = Watch { listed: vec![vendor::Bot { id: JOHN.to_string(), name: "John".to_string() }], ..Watch::default() };
        watch.ours.insert("John".to_string(), TEMPLATE.to_string());
        watch.relate();
        watch
    }

    fn state(active: bool, background: bool, approval: bool, label: Option<&str>) -> vendor::State {
        vendor::State {
            bot: JOHN.to_string(),
            active,
            background,
            approval,
            activity: label.map(|label| Activity { kind: "tool".to_string(), tool: Some("SetStatus".to_string()), label: Some(label.to_string()) }),
            valid: Some(Duration::from_secs(90)),
        }
    }

    fn entry(seq: u64, json: Value) -> vendor::Entry {
        vendor::Entry { bot: JOHN.to_string(), seq, entry: json }
    }

    fn open(watch: &Watch, now: Instant) -> bool {
        watch.records.get(TEMPLATE).is_some_and(|record| record.open(now))
    }

    #[test]
    fn a_bot_with_no_record_is_idle() {
        assert!(!open(&watching(), Instant::now()));
    }

    #[test]
    fn a_turn_is_open_until_a_state_says_it_is_over_or_the_state_holds_no_longer() {
        let (mut watch, now) = (watching(), Instant::now());
        watch.state(now, state(true, false, false, None));
        assert!(open(&watch, now + Duration::from_secs(89)));
        assert!(!open(&watch, now + Duration::from_secs(91)));
        // Said again, it holds from then.
        watch.state(now + Duration::from_secs(80), state(true, false, false, None));
        assert!(open(&watch, now + Duration::from_secs(160)));
        watch.state(now + Duration::from_secs(161), state(false, false, false, None));
        assert!(!open(&watch, now + Duration::from_secs(161)));
    }

    #[test]
    fn routines_running_are_open_though_the_chat_is_in_no_turn() {
        let (mut watch, now) = (watching(), Instant::now());
        watch.state(now, state(false, true, false, None));
        assert!(open(&watch, now + Duration::from_secs(10)));
        watch.state(now + Duration::from_secs(11), state(false, false, false, None));
        assert!(!open(&watch, now + Duration::from_secs(11)));
    }

    #[test]
    fn a_posted_message_is_open_until_the_next_state_or_thirty_seconds() {
        let (mut watch, now) = (watching(), Instant::now());
        watch.records.entry(TEMPLATE.to_string()).or_default().posted = Some(now);
        assert!(open(&watch, now + Duration::from_secs(29)));
        assert!(!open(&watch, now + Duration::from_secs(31)));
        watch.state(now + Duration::from_secs(2), state(false, false, false, None));
        assert!(!open(&watch, now + Duration::from_secs(3)));
    }

    #[test]
    fn a_call_is_open_until_its_result() {
        let (mut watch, now) = (watching(), Instant::now());
        watch.records.entry(TEMPLATE.to_string()).or_default().calls = 1;
        assert!(open(&watch, now + Duration::from_secs(3600)));
        watch.records.get_mut(TEMPLATE).unwrap().calls = 0;
        assert!(!open(&watch, now));
    }

    #[test]
    fn an_approval_is_open_with_no_time_limit_and_closes_three_ways() {
        let pending = || serde_json::json!({"kind": "send-message", "id": "t1s1", "message": {"type": "auto-review-approval", "approval": {"requestId": "889c", "status": "pending", "command": "curl -H \"Authorization: Bearer KEY\" u"}}});
        let (mut watch, now) = (watching(), Instant::now());
        let far = now + Duration::from_secs(86400);
        // Its entry's status changes.
        watch.entry(entry(1, pending()));
        assert!(open(&watch, far));
        watch.entry(entry(2, serde_json::json!({"kind": "send-message", "id": "t1s1", "message": {"type": "auto-review-approval", "approval": {"requestId": "889c", "status": "approved"}}})));
        assert!(!open(&watch, far));
        // A state without the mark, after one with it.
        watch.entry(entry(3, pending()));
        watch.state(now, state(false, false, true, None));
        assert!(open(&watch, far));
        watch.state(now, state(false, false, false, None));
        assert!(!open(&watch, far));
        // The chat is in a turn again.
        watch.entry(entry(4, pending()));
        assert!(open(&watch, far));
        watch.state(now, state(true, false, false, None));
        watch.state(now, state(false, false, false, None));
        assert!(!open(&watch, far));
    }

    #[test]
    fn a_state_without_the_mark_does_not_close_an_approval_no_state_has_marked() {
        let (mut watch, now) = (watching(), Instant::now());
        watch.entry(entry(1, serde_json::json!({"kind": "send-message", "id": "a", "message": {"type": "auto-review-approval", "approval": {"requestId": "r", "status": "pending"}}})));
        watch.state(now, state(false, false, false, None));
        assert!(open(&watch, now + Duration::from_secs(3600)));
    }

    #[test]
    fn an_unchanged_activity_is_one_item_and_a_new_turn_s_is_another() {
        let (mut watch, now) = (watching(), Instant::now());
        let (items, mut read) = mpsc::channel(QUEUE);
        watch.runs.insert(TEMPLATE.to_string(), Run { number: 1, holds: 0, closing: false, items, sent: None });
        for _ in 0..5 {
            watch.state(now, state(true, false, false, Some("is running the shell script")));
        }
        watch.state(now, state(true, false, false, Some("is setting the webhook")));
        watch.state(now, state(false, false, false, None));
        watch.state(now, state(true, false, false, Some("is setting the webhook")));
        let mut labels = Vec::new();
        while let Ok(Item::Activity { label, .. }) = read.try_recv() {
            labels.push(label.unwrap());
        }
        assert_eq!(labels, ["is running the shell script", "is setting the webhook", "is setting the webhook"]);
    }

    #[test]
    fn an_entry_is_sent_once_and_becomes_its_item() {
        let (mut watch, _) = (watching(), ());
        let (items, mut read) = mpsc::channel(QUEUE);
        watch.runs.insert(TEMPLATE.to_string(), Run { number: 1, holds: 0, closing: false, items, sent: None });
        let said = serde_json::json!({"kind": "send-message", "id": "t1s3", "message": {"type": "text", "content": "BRAVO"}, "timestampMs": 7, "requestId": "279a"});
        watch.entry(entry(11, said.clone()));
        watch.entry(entry(11, said.clone()));
        // Numbered below the last: said before.
        watch.entry(entry(10, said));
        watch.entry(entry(12, serde_json::json!({"kind": "message", "id": "t2u", "role": "user", "content": "use Authorization: Bearer SECRET here"})));
        watch.entry(entry(13, serde_json::json!({"kind": "event", "id": "e", "event": {"type": "automation-changed"}})));
        watch.entry(entry(14, serde_json::json!({"kind": "send-message", "id": "w", "message": {"type": "widget", "token": "Bearer SECRET"}})));
        let mut got = Vec::new();
        while let Ok(item) = read.try_recv() {
            got.push(serde_json::to_value(&item).unwrap());
        }
        assert_eq!(got.len(), 4);
        assert_eq!((got[0]["type"].as_str(), got[0]["text"].as_str(), got[0]["request"].as_str(), got[0]["written_at"].as_u64()), (Some("message"), Some("BRAVO"), Some("279a"), Some(7)));
        assert_eq!((got[1]["type"].as_str(), got[1]["text"].as_str()), (Some("typed"), Some("use Authorization: Bearer [blanked] here")));
        assert_eq!((got[2]["type"].as_str(), got[2]["event"]["type"].as_str()), (Some("event"), Some("automation-changed")));
        assert_eq!((got[3]["type"].as_str(), got[3]["kind"].as_str(), got[3]["entry"]["message"]["token"].as_str()), (Some("other"), Some("send-message"), Some("Bearer [blanked]")));
    }

    #[test]
    fn an_approval_allowed_is_sent_again_under_its_own_number() {
        let approval = |status: &str| serde_json::json!({"kind": "send-message", "id": "t1s1", "message": {"type": "auto-review-approval", "approval": {"requestId": "889c", "status": status}}});
        let (mut watch, now) = (watching(), Instant::now());
        let (items, mut read) = mpsc::channel(QUEUE);
        watch.runs.insert(TEMPLATE.to_string(), Run { number: 1, holds: 0, closing: false, items, sent: None });
        watch.entry(entry(9, approval("pending")));
        watch.entry(entry(9, approval("pending")));
        // The person typed since, and then allowed it.
        watch.entry(entry(10, serde_json::json!({"kind": "message", "id": "t2u", "role": "user", "content": "go on"})));
        watch.entry(entry(9, approval("approved")));
        watch.entry(entry(9, approval("approved")));
        let mut got = Vec::new();
        while let Ok(item) = read.try_recv() {
            let item = serde_json::to_value(&item).unwrap();
            got.push((item["type"].as_str().unwrap().to_string(), item["status"].as_str().map(str::to_string)));
        }
        assert_eq!(got, [("approval".to_string(), Some("pending".to_string())), ("typed".to_string(), None), ("approval".to_string(), Some("approved".to_string()))]);
        assert!(!open(&watch, now));
    }

    #[test]
    fn what_is_seen_of_a_bot_that_is_not_ours_is_dropped() {
        let (mut watch, now) = (watching(), Instant::now());
        let mut other = state(true, false, false, None);
        other.bot = "f8895627-a54a-4695-9ee3-766119a9b623".to_string();
        watch.state(now, other);
        assert!(watch.records.is_empty());
    }

    #[test]
    fn a_record_goes_with_its_bot_and_by_itself() {
        let (mut watch, now) = (watching(), Instant::now());
        watch.state(now, state(true, false, false, None));
        // Still says something.
        watch.swept(now + Duration::from_secs(60));
        assert_eq!(watch.records.len(), 1);
        // Holds no longer, nothing open.
        watch.swept(now + Duration::from_secs(91));
        assert!(watch.records.is_empty());
        // The vendor's Bot of that name is another now: the entries
        // number from the start again.
        watch.entry(entry(40, serde_json::json!({"kind": "event", "id": "e"})));
        assert_eq!(watch.records[TEMPLATE].seq, 40);
        watch.listed = vec![vendor::Bot { id: "de92e7f8-660f-4bf2-8a83-9eedf902bcd3".to_string(), name: "John".to_string() }];
        watch.relate();
        assert!(watch.records.is_empty());
        // The tool serves it no more.
        watch.records.insert(TEMPLATE.to_string(), Record::default());
        watch.ours.clear();
        watch.relate();
        assert!(watch.records.is_empty() && watch.vendor.is_empty());
    }

    #[test]
    fn a_hold_and_a_run_s_end_never_cross() {
        let (mut watch, now) = (watching(), Instant::now());
        // No run: no hold.
        assert!(watch.hold(TEMPLATE).is_none());
        let (items, _read) = mpsc::channel(QUEUE);
        watch.runs.insert(TEMPLATE.to_string(), Run { number: 7, holds: 0, closing: false, items, sent: None });
        // Holds first, any number: the run does not end while one is held.
        assert_eq!((watch.hold(TEMPLATE), watch.hold(TEMPLATE)), (Some(7), Some(7)));
        watch.unhold(TEMPLATE, 7);
        assert!(!watch.finish(TEMPLATE, 7, now));
        assert!(watch.runs.contains_key(TEMPLATE));
        // Let go, and nothing else open: it ends, and no hold is taken after.
        watch.unhold(TEMPLATE, 7);
        assert!(watch.finish(TEMPLATE, 7, now));
        assert!(watch.hold(TEMPLATE).is_none());
        // The end of one run is not the end of the next, nor is a hold
        // on one a hold on the next.
        let (items, _read) = mpsc::channel(QUEUE);
        watch.runs.insert(TEMPLATE.to_string(), Run { number: 8, holds: 0, closing: false, items, sent: None });
        assert!(watch.finish(TEMPLATE, 7, now));
        assert!(watch.runs.contains_key(TEMPLATE));
        watch.unhold(TEMPLATE, 7);
        assert_eq!(watch.hold(TEMPLATE), Some(8));
        assert!(watch.held(TEMPLATE, 8) && !watch.held(TEMPLATE, 7));
    }

    #[test]
    fn a_closing_run_takes_no_hold_and_knows_those_it_has() {
        let (mut watch, _) = (watching(), ());
        let (items, _read) = mpsc::channel(QUEUE);
        watch.runs.insert(TEMPLATE.to_string(), Run { number: 3, holds: 0, closing: false, items, sent: None });
        assert_eq!(watch.hold(TEMPLATE), Some(3));
        watch.closing(TEMPLATE, 3);
        assert!(watch.hold(TEMPLATE).is_none());
        assert!(watch.held(TEMPLATE, 3));
        // What is posted under the hold still reaches the run.
        watch.send(TEMPLATE, Item::Posted { at: 1, key: "k".to_string(), text: "t".to_string(), worker: None });
        assert!(watch.runs.contains_key(TEMPLATE));
        watch.unhold(TEMPLATE, 3);
        assert!(!watch.held(TEMPLATE, 3));
    }

    #[test]
    fn a_run_whose_queue_fills_is_ended() {
        let (mut watch, _) = (watching(), ());
        let (items, _read) = mpsc::channel(2);
        watch.runs.insert(TEMPLATE.to_string(), Run { number: 1, holds: 0, closing: false, items, sent: None });
        for seq in 1..=3 {
            watch.entry(entry(seq, serde_json::json!({"kind": "event", "id": "e"})));
        }
        assert!(watch.runs.is_empty());
    }
}
