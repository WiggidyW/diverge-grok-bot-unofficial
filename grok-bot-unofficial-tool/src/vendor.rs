//! The vendor's frames, read: what the Grok Bot app is sent about each
//! Bot, as far as the tool needs it.
//!
//! The vendor publishes no schema for these. Every field number below
//! was worked out from the app's own traffic, on app 1.6.0, and is
//! stated beside what was seen in it. An app update may move them: a
//! frame that is not what is expected here is skipped, and never an
//! error. The rules:
//!
//! 1. The transcript stream is a sequence of envelopes: one flag byte,
//!    a length of four bytes, big-endian, and that many bytes. Flag bit
//!    0 states that the bytes are gzip. Flag bit 1 states the stream's
//!    trailer, which is not a frame. An envelope longer than [`MOST`]
//!    is passed over unread.
//! 2. A frame is a protobuf message. At its root, field 6 holds, in its
//!    own field 1, a Bot's **state** ([`State`]), and field 2 holds a
//!    chat **entry** ([`Entry`]). Every other field is passed over: a
//!    change notice, a summary of the chat, a heartbeat.
//! 3. A Bot is named by the vendor's id of it, a UUID as text. A state
//!    or an entry without one is passed over.
//! 4. The list of the account's Bots is a protobuf message whose every
//!    field 1 is a Bot: its field 2 the id, its field 3 the name. The
//!    answer to making one Bot has the same shape, with the one Bot.

use std::io::Read as _;
use std::time::Duration;

use serde_json::Value;

/// The longest envelope read, and the most a gzip body is let grow to
/// (rule 1).
pub const MOST: usize = 4 * 1024 * 1024;

/// What a Bot's chat is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// `thinking` or `tool`, as seen.
    pub kind: String,
    /// The tool's name, where the kind is a tool: `SetStatus`, as seen.
    pub tool: Option<String>,
    /// The line the app shows: "is running the shell script".
    pub label: Option<String>,
}

/// A Bot's state, as the vendor states it whole, and again every few
/// seconds while the Bot is active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// The Bot (rule 3): field 1.
    pub bot: String,
    /// Field 2, `1`: the chat is in a turn. Absent when it is not.
    pub active: bool,
    /// Field 13, `1`: routine runs of the Bot's are under way though
    /// its chat is not in a turn. Absent once none is.
    pub background: bool,
    /// Field 6, whose own field 1 is `auto-review`: the vendor waits
    /// for the person to allow something.
    pub approval: bool,
    /// Field 5: its field 1 the kind, 2 the tool, 3 the label.
    pub activity: Option<Activity>,
    /// Field 8, in milliseconds: `90000` on every state seen. Read as
    /// how long the state holds without being stated again.
    pub valid: Option<Duration>,
}

/// One entry of a Bot's chat: a message of the Bot's or the person's,
/// an event, an approval request.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The Bot (rule 3): field 1.
    pub bot: String,
    /// Field 3's field 1: the entry's number in the chat, rising.
    pub seq: u64,
    /// Field 3's field 3: the vendor's JSON object, with its `kind`.
    pub entry: Value,
}

/// What one frame of the transcript stream held (rule 2).
#[derive(Debug, Clone, PartialEq)]
pub enum Seen {
    State(State),
    Entry(Entry),
}

/// One of the account's Bots (rule 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bot {
    pub id: String,
    pub name: String,
}

/// One protobuf field's value.
enum Field<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    /// A fixed 32 or 64 bits: none is read.
    Fixed,
}

/// A varint at `at`, and where it ends.
fn varint(data: &[u8], mut at: usize) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *data.get(at)?;
        at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some((value, at));
        }
    }
    None
}

/// The fields of a protobuf message, in order; none where the bytes
/// are not one.
fn fields(data: &[u8]) -> Option<Vec<(u64, Field<'_>)>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let (key, next) = varint(data, at)?;
        at = next;
        let number = key >> 3;
        if number == 0 {
            return None;
        }
        let field = match key & 7 {
            0 => {
                let (value, next) = varint(data, at)?;
                at = next;
                Field::Varint(value)
            }
            1 => {
                at = at.checked_add(8).filter(|end| *end <= data.len())?;
                Field::Fixed
            }
            2 => {
                let (size, next) = varint(data, at)?;
                let end = next.checked_add(usize::try_from(size).ok()?).filter(|end| *end <= data.len())?;
                at = end;
                Field::Bytes(&data[next..end])
            }
            5 => {
                at = at.checked_add(4).filter(|end| *end <= data.len())?;
                Field::Fixed
            }
            _ => return None,
        };
        out.push((number, field));
    }
    Some(out)
}

/// The field's bytes as text, where it is text.
fn text(field: &Field<'_>) -> Option<String> {
    match field {
        Field::Bytes(bytes) => std::str::from_utf8(bytes).ok().map(str::to_string),
        _ => None,
    }
}

/// Rule 3: whether `id` is a UUID as text.
fn uuid(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(at, byte)| if matches!(at, 8 | 13 | 18 | 23) { byte == b'-' } else { byte.is_ascii_hexdigit() })
}

/// A gzip body, whole, as far as [`MOST`]; none where it is not gzip.
fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(data).take(MOST as u64).read_to_end(&mut out).ok()?;
    Some(out)
}

/// Rule 1: the envelopes of one stream, put together from the pieces
/// it comes in.
#[derive(Default)]
pub struct Frames {
    /// What has come and is not a whole envelope yet.
    buffer: Vec<u8>,
    /// How much of an envelope too long to read is still to pass.
    skip: usize,
}

impl Frames {
    /// One more piece, and the frames it completes.
    pub fn push(&mut self, mut piece: &[u8]) -> Vec<Vec<u8>> {
        let mut frames = Vec::new();
        if self.skip > 0 {
            let passed = self.skip.min(piece.len());
            self.skip -= passed;
            piece = &piece[passed..];
        }
        self.buffer.extend_from_slice(piece);
        loop {
            if self.buffer.len() < 5 {
                break;
            }
            let flag = self.buffer[0];
            let size = u32::from_be_bytes([self.buffer[1], self.buffer[2], self.buffer[3], self.buffer[4]]) as usize;
            if size > MOST {
                let have = self.buffer.len() - 5;
                self.skip = size.saturating_sub(have);
                let passed = 5 + size.min(have);
                self.buffer.drain(..passed);
                continue;
            }
            if self.buffer.len() < 5 + size {
                break;
            }
            let body: Vec<u8> = self.buffer.drain(..5 + size).skip(5).collect();
            if flag & 2 != 0 {
                continue;
            }
            if flag & 1 != 0 {
                if let Some(plain) = gunzip(&body) {
                    frames.push(plain);
                }
            } else {
                frames.push(body);
            }
        }
        frames
    }
}

/// A Bot's state, from the message that holds it (rule 2).
fn state(data: &[u8]) -> Option<State> {
    let mut state = State { bot: String::new(), active: false, background: false, approval: false, activity: None, valid: None };
    for (number, field) in fields(data)? {
        match (number, &field) {
            (1, Field::Bytes(_)) => state.bot = text(&field)?,
            (2, Field::Varint(value)) => state.active = *value == 1,
            (5, Field::Bytes(bytes)) => {
                let mut activity = Activity { kind: String::new(), tool: None, label: None };
                for (number, field) in fields(bytes)? {
                    match number {
                        1 => activity.kind = text(&field)?,
                        2 => activity.tool = text(&field),
                        3 => activity.label = text(&field),
                        _ => {}
                    }
                }
                if !activity.kind.is_empty() {
                    state.activity = Some(activity);
                }
            }
            (6, Field::Bytes(bytes)) => {
                let named = fields(bytes).and_then(|fields| fields.iter().find(|(number, _)| *number == 1).and_then(|(_, field)| text(field)));
                state.approval = named.as_deref() == Some("auto-review");
            }
            (8, Field::Varint(value)) => state.valid = Some(Duration::from_millis(*value)),
            (13, Field::Varint(value)) => state.background = *value == 1,
            _ => {}
        }
    }
    uuid(&state.bot).then_some(state)
}

/// A chat entry, from the message that holds it (rule 2).
fn entry(data: &[u8]) -> Option<Entry> {
    let mut bot = None;
    let mut seq = 0;
    let mut object = None;
    for (number, field) in fields(data)? {
        match (number, &field) {
            (1, Field::Bytes(_)) => bot = text(&field),
            (3, Field::Bytes(bytes)) => {
                for (number, field) in fields(bytes)? {
                    match (number, &field) {
                        (1, Field::Varint(value)) => seq = *value,
                        (3, Field::Bytes(json)) => object = serde_json::from_slice::<Value>(json).ok().filter(Value::is_object),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let bot = bot.filter(|bot| uuid(bot))?;
    Some(Entry { bot, seq, entry: object? })
}

/// Rule 2: what one frame of the transcript stream holds.
pub fn transcript(frame: &[u8]) -> Vec<Seen> {
    let mut seen = Vec::new();
    let Some(root) = fields(frame) else { return seen };
    for (number, field) in root {
        match (number, field) {
            (2, Field::Bytes(bytes)) => seen.extend(entry(bytes).map(Seen::Entry)),
            (6, Field::Bytes(bytes)) => {
                let Some(inner) = fields(bytes) else { continue };
                for (number, field) in inner {
                    if let (1, Field::Bytes(bytes)) = (number, field) {
                        seen.extend(state(bytes).map(Seen::State));
                    }
                }
            }
            _ => {}
        }
    }
    seen
}

/// Rule 4: the Bots a list of them, or the answer to making one, names.
/// None where the body is not one.
pub fn bots(body: &[u8]) -> Option<Vec<Bot>> {
    let plain;
    let body = if body.starts_with(&[0x1f, 0x8b]) {
        plain = gunzip(body)?;
        &plain[..]
    } else {
        body
    };
    let mut bots = Vec::new();
    for (number, field) in fields(body)? {
        let (1, Field::Bytes(bytes)) = (number, field) else { continue };
        let Some(inner) = fields(bytes) else { continue };
        let mut id = None;
        let mut name = None;
        for (number, field) in inner {
            match number {
                2 => id = text(&field),
                3 => name = text(&field),
                _ => {}
            }
        }
        if let (Some(id), Some(name)) = (id, name)
            && uuid(&id)
        {
            bots.push(Bot { id, name });
        }
    }
    Some(bots)
}

#[cfg(test)]
pub mod tests {
    use std::io::Write as _;

    use super::*;

    pub const JOHN: &str = "0526013b-2621-4d5f-a80c-49b1d367a9c4";

    fn var(mut value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte);
                return out;
            }
            out.push(byte | 0x80);
        }
    }

    /// A varint field.
    pub fn number(field: u64, value: u64) -> Vec<u8> {
        [var(field << 3), var(value)].concat()
    }

    /// A length-delimited field.
    pub fn bytes(field: u64, value: &[u8]) -> Vec<u8> {
        [var(field << 3 | 2), var(value.len() as u64), value.to_vec()].concat()
    }

    /// An envelope.
    pub fn envelope(flag: u8, body: &[u8]) -> Vec<u8> {
        [vec![flag], (body.len() as u32).to_be_bytes().to_vec(), body.to_vec()].concat()
    }

    /// A state frame, as the vendor sends one.
    pub fn state_frame(bot: &str, active: bool, background: bool, activity: Option<(&str, Option<&str>, Option<&str>)>, approval: bool) -> Vec<u8> {
        let mut state = bytes(1, bot.as_bytes());
        if active {
            state.extend(number(2, 1));
        }
        if let Some((kind, tool, label)) = activity {
            let mut inner = bytes(1, kind.as_bytes());
            if let Some(tool) = tool {
                inner.extend(bytes(2, tool.as_bytes()));
            }
            if let Some(label) = label {
                inner.extend(bytes(3, label.as_bytes()));
            }
            state.extend(bytes(5, &inner));
        }
        if approval {
            state.extend(bytes(6, &[bytes(1, b"auto-review"), bytes(2, b"Approval needed"), number(3, 1796241021103)].concat()));
        }
        state.extend(number(7, 1796240191590));
        state.extend(number(8, 90000));
        if background {
            state.extend(number(13, 1));
        }
        bytes(6, &bytes(1, &state))
    }

    /// An entry frame, as the vendor sends one.
    pub fn entry_frame(bot: &str, seq: u64, json: &str) -> Vec<u8> {
        let inner = [number(1, seq), bytes(2, b"send-message"), bytes(3, json.as_bytes()), number(5, seq), bytes(6, b"t1s3")].concat();
        bytes(2, &[bytes(1, bot.as_bytes()), bytes(3, &inner)].concat())
    }

    #[test]
    fn a_state_is_read_with_its_flags_and_its_activity() {
        let frame = state_frame(JOHN, true, false, Some(("tool", Some("SetStatus"), Some("is running the shell script"))), false);
        let [Seen::State(state)] = &transcript(&frame)[..] else { panic!("not one state") };
        assert_eq!(state.bot, JOHN);
        assert!(state.active && !state.background && !state.approval);
        assert_eq!(state.activity, Some(Activity { kind: "tool".to_string(), tool: Some("SetStatus".to_string()), label: Some("is running the shell script".to_string()) }));
        assert_eq!(state.valid, Some(Duration::from_secs(90)));

        let frame = state_frame(JOHN, false, true, None, true);
        let [Seen::State(state)] = &transcript(&frame)[..] else { panic!("not one state") };
        assert!(!state.active && state.background && state.approval && state.activity.is_none());
    }

    #[test]
    fn an_entry_is_read_with_its_number_and_its_object() {
        let frame = entry_frame(JOHN, 11, r#"{"kind":"send-message","id":"t1s3","message":{"type":"text","content":"BRAVO"}}"#);
        let [Seen::Entry(entry)] = &transcript(&frame)[..] else { panic!("not one entry") };
        assert_eq!((entry.bot.as_str(), entry.seq), (JOHN, 11));
        assert_eq!(entry.entry["message"]["content"], "BRAVO");
    }

    #[test]
    fn what_is_not_a_state_or_an_entry_is_passed_over() {
        // A change notice, at field 8; a summary, at field 6's field 3.
        let notice = bytes(8, &[bytes(1, JOHN.as_bytes()), bytes(2, b"automations"), number(3, 1)].concat());
        assert!(transcript(&notice).is_empty());
        let summary = bytes(6, &bytes(3, &[bytes(1, JOHN.as_bytes()), number(2, 5)].concat()));
        assert!(transcript(&summary).is_empty());
        // No Bot, and not protobuf at all.
        assert!(transcript(&bytes(6, &bytes(1, &number(2, 1)))).is_empty());
        assert!(transcript(&[0xff, 0xff, 0xff]).is_empty());
        assert!(transcript(&entry_frame(JOHN, 1, "not json")).is_empty());
    }

    #[test]
    fn envelopes_are_put_together_from_pieces_and_gzip_is_opened() {
        let plain = state_frame(JOHN, true, false, None, false);
        let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        packed.write_all(&plain).unwrap();
        let packed = packed.finish().unwrap();
        let stream = [envelope(0, &plain), envelope(1, &packed), envelope(2, b"{}"), envelope(0, &plain)].concat();
        // Whole.
        assert_eq!(Frames::default().push(&stream), vec![plain.clone(), plain.clone(), plain.clone()]);
        // A byte at a time.
        let mut frames = Frames::default();
        let mut got = Vec::new();
        for byte in &stream {
            got.extend(frames.push(std::slice::from_ref(byte)));
        }
        assert_eq!(got, vec![plain.clone(), plain.clone(), plain.clone()]);
    }

    #[test]
    fn an_envelope_too_long_is_passed_over_and_the_next_is_read() {
        let plain = state_frame(JOHN, false, false, None, false);
        let long = (MOST + 10) as u32;
        let mut frames = Frames::default();
        assert!(frames.push(&[vec![0], long.to_be_bytes().to_vec(), vec![7; 100]].concat()).is_empty());
        let rest = [vec![7; MOST + 10 - 100], envelope(0, &plain)].concat();
        assert_eq!(frames.push(&rest), vec![plain]);
    }

    #[test]
    fn the_bots_of_a_list_are_read() {
        let one = |number_id: &str, id: &str, name: &str| bytes(1, &[bytes(1, number_id.as_bytes()), bytes(2, id.as_bytes()), bytes(3, name.as_bytes()), bytes(6, b"star")].concat());
        let list = [one("42526303", "133daf87-0675-41d6-85f1-e00c148d2957", "Fred"), one("42792744", JOHN, "John"), number(2, 2)].concat();
        let bots = bots(&list).unwrap();
        assert_eq!(bots, vec![Bot { id: "133daf87-0675-41d6-85f1-e00c148d2957".to_string(), name: "Fred".to_string() }, Bot { id: JOHN.to_string(), name: "John".to_string() }]);
        assert_eq!(super::bots(b"").unwrap(), Vec::new());
    }
}

/// Against traffic captured from the app: run with `GROK_BOT_CAPTURE`
/// naming a directory of flows, each a file of pieces, every piece its
/// length in four bytes and then its bytes. The capture holds a
/// person's chats, and is in no repository.
#[cfg(test)]
mod captured {
    use super::*;

    #[test]
    #[ignore = "needs a capture: set GROK_BOT_CAPTURE"]
    fn the_app_s_own_traffic_is_read() {
        let directory = std::env::var("GROK_BOT_CAPTURE").expect("GROK_BOT_CAPTURE");
        let (mut states, mut entries, mut frames_read, mut listed) = (0, 0, 0, Vec::new());
        let mut kinds = std::collections::BTreeMap::<String, usize>::new();
        let mut labels = std::collections::BTreeSet::new();
        let (mut active, mut background, mut approval) = (0, 0, 0);
        for file in std::fs::read_dir(directory).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let data = std::fs::read(&path).unwrap();
            let mut pieces = Vec::new();
            let mut at = 0;
            while at + 4 <= data.len() {
                let size = u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize;
                pieces.push(&data[at + 4..at + 4 + size]);
                at += 4 + size;
            }
            if name.starts_with("ListGrokBotAgents") {
                listed = bots(&pieces.concat()).expect("a list");
                continue;
            }
            let mut frames = Frames::default();
            for piece in pieces {
                for frame in frames.push(piece) {
                    frames_read += 1;
                    for seen in transcript(&frame) {
                        match seen {
                            Seen::State(state) => {
                                states += 1;
                                active += usize::from(state.active);
                                background += usize::from(state.background);
                                approval += usize::from(state.approval);
                                assert_eq!(state.valid, Some(Duration::from_secs(90)));
                                if let Some(activity) = state.activity {
                                    labels.insert(format!("{}/{}", activity.kind, activity.tool.unwrap_or_default()));
                                }
                            }
                            Seen::Entry(entry) => {
                                entries += 1;
                                assert!(entry.seq > 0);
                                let kind = entry.entry["kind"].as_str().unwrap_or("?").to_string();
                                let of = entry.entry["message"]["type"].as_str().map(|of| format!("/{of}")).unwrap_or_default();
                                *kinds.entry(format!("{kind}{of}")).or_default() += 1;
                            }
                        }
                    }
                }
            }
        }
        println!("frames {frames_read}, states {states} (active {active}, background {background}, approval {approval}), entries {entries}");
        println!("entry kinds {kinds:?}");
        println!("activities {labels:?}");
        println!("bots {:?}", listed.iter().map(|bot| bot.name.as_str()).collect::<Vec<_>>());
        assert!(states > 0 && entries > 0 && !listed.is_empty());
    }
}
