//! Item 1315: the change strip (item 1292) on Away, with the Mac closed.
//!
//! The pending changes — other chats' file changes each chat's next message
//! will tell it of (`sharedChanges.ts`), and its own asides' (item 775,
//! `asideNotes.ts`) — live in the Mac window's storage. So:
//!
//! - **Up:** the window writes both stores whole to
//!   `<config>/pending-changes.json` ([`MAC_FILE`]) on each save; the push
//!   sends it, cut to what the server may know ([`for_mirror`]), as
//!   `mirror/pending-changes.json` ([`MIRROR_FILE`]).
//! - **On Away:** the server serves rows from that copy and its own event
//!   log `<home>/sync/pending-events.jsonl` ([`EVENTS_FILE`], written only
//!   here): his × ([`Kind::Drop`]), a phone send's note ([`Kind::Told`]),
//!   and each fork of a Mac chat ([`Kind::Copy`], the parent's state then,
//!   so the copy hears exactly what the parent had not).
//! - **Down:** the Mac's pass takes the events ([`exchange`]) into
//!   `<config>/pending-changes-down.jsonl` ([`INBOX_FILE`], written only by
//!   the Mac's Rust); the window applies each once.
//!
//! [`rows`] and [`note_text`] are `pendingFor`/`pendingRows`/`noteText` of
//! the TypeScript, ported; the fixture `pending-parity.json` (beside the
//! TS tests) pins both to the same text.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::Client;

/// The window's stores on the Mac (`~/.nightloom`).
pub const MAC_FILE: &str = "pending-changes.json";
/// Their mirrored copy, cut by [`for_mirror`].
pub const MIRROR_FILE: &str = "pending-changes.json";
/// The server's events, under `<home>/sync`.
pub const EVENTS_FILE: &str = "pending-events.jsonl";
/// The events taken down, on the Mac (`~/.nightloom`).
pub const INBOX_FILE: &str = "pending-changes-down.jsonl";
/// `sharedChanges.KEEP_MS`: a change older than this is never carried.
pub const KEEP_MS: i64 = 7 * 24 * 3600 * 1000;
/// `sharedChanges.GLOBAL_PROJECT`.
pub const GLOBAL_PROJECT: &str = "*global*";
/// `asideNotes.ASIDE_NOTE_OPEN` / `_CLOSE`.
pub const NOTE_OPEN: &str = "<nightloom-aside-changes>";
pub const NOTE_CLOSE: &str = "</nightloom-aside-changes>";
const QUESTION_CHARS: usize = 60;

/// One changed file (`asideNotes.AsideChange`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub path: String,
    #[serde(default)]
    pub added: Option<i64>,
    #[serde(default)]
    pub removed: Option<i64>,
    pub how: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
}

/// One chat's (or aside's) changes kept for others (`SharedNote`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedNote {
    pub id: String,
    pub project: String,
    pub source: String,
    #[serde(default)]
    pub source_name: String,
    #[serde(default)]
    pub aside: bool,
    pub changes: Vec<Change>,
    #[serde(default)]
    pub at: i64,
    #[serde(default)]
    pub told: Vec<String>,
    #[serde(default)]
    pub dropped: BTreeMap<String, Vec<String>>,
}

/// The per-chat switch (`SharePrefs`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prefs {
    #[serde(default)]
    pub off: Vec<String>,
    #[serde(default)]
    pub since: BTreeMap<String, i64>,
}

/// One aside's changes waiting for its own chat (`PendingAsideNote`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnNote {
    pub id: String,
    #[serde(default)]
    pub question: String,
    pub changes: Vec<Change>,
    #[serde(default)]
    pub at: i64,
}

/// The window's two stores, as it writes them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Store {
    #[serde(default)]
    pub shared: Vec<SharedNote>,
    #[serde(default)]
    pub prefs: Prefs,
    /// By chat.
    #[serde(default)]
    pub own: BTreeMap<String, Vec<OwnNote>>,
    /// The ids of the copy events ([`Kind::Copy`]) the window has applied:
    /// from then on the store's switch for the copy is the Mac's word, not
    /// the event's (item 1315f, review finding 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub applied: Vec<String>,
}

/// What an event on Away was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Kind {
    /// A phone send in `chat` carried these notes (shared ids; own ids).
    Told {
        chat: String,
        #[serde(default)]
        shared: Vec<String>,
        #[serde(default)]
        own: Vec<String>,
    },
    /// His × on the phone: `path` of note `note` left out of `recipient`'s
    /// next message (`change`: `own` or `shared`).
    Drop {
        recipient: String,
        change: String,
        note: String,
        path: String,
    },
    /// Chat `from` was continued on Away as `to`: what `from` had heard,
    /// dropped and switched then, so `to` hears exactly the rest.
    Copy {
        from: String,
        to: String,
        #[serde(default)]
        heard: Vec<String>,
        #[serde(default)]
        heard_own: Vec<String>,
        #[serde(default)]
        dropped: BTreeMap<String, Vec<String>>,
        #[serde(default)]
        off: bool,
        #[serde(default)]
        since: Option<i64>,
    },
}

/// One event, with its own id (applied once on the Mac) and time (ms).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub at: i64,
    #[serde(flatten)]
    pub kind: Kind,
}

impl Event {
    pub fn new(kind: Kind, at: i64) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            at,
            kind,
        }
    }
}

/// One strip row (`PendingRow`): what the phone lists and its × names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub kind: String,
    pub recipient: String,
    pub id: String,
    pub from: String,
    pub path: String,
}

/// Now, in ms.
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// ---- the Mac's side: up ----

/// The prefix of a note id the mirror gets in place of one that names a
/// chat it does not mirror ([`anon_id`]).
pub const ANON: &str = "anon:";

/// A note's id as the mirror gets it when its source is a chat the server
/// does not mirror: the id holds that chat's id (`<chat>:turn:<ms>`), so it
/// goes as a hash; the Mac maps it back ([`merge_inbox`]).
pub fn anon_id(id: &str) -> String {
    let hex = super::manifest::sha256_hex(id.as_bytes());
    format!("{ANON}{}", &hex[..32])
}

/// The store cut to what the away server may know: notes of the marked
/// projects (`marked`) and global ones; own notes, told and dropped keys
/// and the switch only for the chats it mirrors (`chats`). A global note
/// from a chat it does not mirror keeps its files but not the chat's name
/// or id — not in its source, not in its own id ([`anon_id`]).
pub fn for_mirror(store: &Store, marked: &BTreeSet<String>, chats: &BTreeSet<String>) -> Store {
    let keep_key = |k: &String| chats.contains(k);
    let shared = store
        .shared
        .iter()
        .filter(|n| n.project == GLOBAL_PROJECT || marked.contains(&n.project))
        .map(|n| SharedNote {
            id: if chats.contains(&n.source) {
                n.id.clone()
            } else {
                anon_id(&n.id)
            },
            // A chat it does not mirror is not named, not even by its id.
            source: if chats.contains(&n.source) {
                n.source.clone()
            } else {
                String::new()
            },
            source_name: if chats.contains(&n.source) {
                n.source_name.clone()
            } else {
                String::new()
            },
            told: n.told.iter().filter(|k| keep_key(k)).cloned().collect(),
            dropped: n
                .dropped
                .iter()
                .filter(|(k, _)| keep_key(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            ..n.clone()
        })
        .collect();
    Store {
        shared,
        prefs: Prefs {
            off: store
                .prefs
                .off
                .iter()
                .filter(|k| keep_key(k))
                .cloned()
                .collect(),
            since: store
                .prefs
                .since
                .iter()
                .filter(|(k, _)| keep_key(k))
                .map(|(k, v)| (k.clone(), *v))
                .collect(),
        },
        own: store
            .own
            .iter()
            .filter(|(k, _)| keep_key(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        applied: store.applied.clone(),
    }
}

/// The Mac's file, cut for the mirror, as bytes; `None` when there is no
/// file or it cannot be read (nothing is sent; the server keeps none).
pub fn mirror_bytes(
    config: &Path,
    marked: &BTreeSet<String>,
    chats: &BTreeSet<String>,
) -> Option<Vec<u8>> {
    let raw = fs::read(config.join(MAC_FILE)).ok()?;
    let store: Store = serde_json::from_slice(&raw).ok()?;
    serde_json::to_vec(&for_mirror(&store, marked, chats)).ok()
}

/// Write the window's stores (whole: temp file, then rename).
pub fn write_mac_file(config: &Path, store: &serde_json::Value) -> io::Result<()> {
    let store: Store = serde_json::from_value(store.clone())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    write_whole(&config.join(MAC_FILE), &serde_json::to_vec(&store)?)
}

fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(tmp, path)
}

// ---- the Mac's side: down ----

/// What a pass took down.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Taken {
    pub new: usize,
}

/// What asking the server for its events found (item 1315f, review
/// finding 1: the pass asks first, before its push and its pull).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exchange {
    /// The server knows the change strip; its events are in the inbox.
    Taken(Taken),
    /// A server from before item 1315 (no such route): it would refuse the
    /// whole manifest if it named [`MIRROR_FILE`], so the push leaves the
    /// store out and the chats sync as before.
    Old,
    /// The server did not answer this time (or the inbox could not be
    /// written).
    Failed(String),
}

impl Exchange {
    /// May the push send [`MIRROR_FILE`]? Not to a server that lacks the
    /// route. A failed answer is not an old server (an old one always
    /// answers 404 here), so the store still goes.
    pub fn store_known(&self) -> bool {
        !matches!(self, Exchange::Old)
    }

    /// May the pull bring copies down this pass? Not when their events did
    /// not come first (review finding 3: a copy on the Mac without what it
    /// inherited would repeat its parent's notes).
    pub fn pull_safe(&self) -> bool {
        !matches!(self, Exchange::Failed(_))
    }
}

/// Take the server's events into the Mac's inbox (each once, by id; those
/// past [`KEEP_MS`] let go). The window applies them.
pub async fn exchange(client: &Client, config: &Path) -> Exchange {
    let theirs = client.get_json::<Vec<Event>>("pending/events").await;
    classify(theirs, config, now_ms())
}

/// [`exchange`]'s answer, sorted: a 404 with no body is a server from
/// before the route (`fly_warm::server_is_old`).
pub fn classify(theirs: Result<Vec<Event>, String>, config: &Path, now: i64) -> Exchange {
    match theirs {
        Ok(events) => match merge_inbox(config, &events, now) {
            Ok(t) => Exchange::Taken(t),
            Err(e) => Exchange::Failed(e.to_string()),
        },
        Err(e) if crate::fly_warm::server_is_old(&e) => Exchange::Old,
        Err(e) => Exchange::Failed(e),
    }
}

/// The inbox's events, oldest first.
pub fn read_inbox(config: &Path) -> Vec<Event> {
    read_events(&config.join(INBOX_FILE))
}

/// The Mac's note ids by their [`anon_id`], from its own file.
fn anon_map(config: &Path) -> BTreeMap<String, String> {
    let store: Store = fs::read(config.join(MAC_FILE))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default();
    store
        .shared
        .into_iter()
        .map(|n| (anon_id(&n.id), n.id))
        .collect()
}

/// An event with each hashed note id ([`anon_id`]) put back to the Mac's
/// own; an id the Mac no longer has stays as it came (it matches nothing).
fn unhash(mut e: Event, map: &BTreeMap<String, String>) -> Event {
    let back = |id: &mut String| {
        if let Some(real) = map.get(id.as_str()) {
            *id = real.clone();
        }
    };
    match &mut e.kind {
        Kind::Told { shared, .. } => shared.iter_mut().for_each(back),
        Kind::Drop { change, note, .. } if change != "own" => back(note),
        Kind::Copy { heard, dropped, .. } => {
            heard.iter_mut().for_each(back);
            let keys: Vec<String> = dropped.keys().cloned().collect();
            for k in keys {
                if let Some(real) = map.get(&k)
                    && let Some(v) = dropped.remove(&k)
                {
                    dropped.entry(real.clone()).or_default().extend(v);
                }
            }
        }
        _ => {}
    }
    e
}

/// Add `theirs` to the inbox where it lacks them, hashed note ids put back.
pub fn merge_inbox(config: &Path, theirs: &[Event], now: i64) -> io::Result<Taken> {
    let path = config.join(INBOX_FILE);
    let mut have: Vec<Event> = read_events(&path)
        .into_iter()
        .filter(|e| now - e.at <= KEEP_MS)
        .collect();
    let known: BTreeSet<String> = have.iter().map(|e| e.id.clone()).collect();
    let mut new = 0;
    let mut map: Option<BTreeMap<String, String>> = None;
    for e in theirs {
        if !known.contains(&e.id) && now - e.at <= KEEP_MS {
            let map = map.get_or_insert_with(|| anon_map(config));
            have.push(unhash(e.clone(), map));
            new += 1;
        }
    }
    if new > 0 || path.is_file() {
        have.sort_by_key(|e| e.at);
        let mut out = Vec::new();
        for e in &have {
            out.extend(serde_json::to_vec(e)?);
            out.push(b'\n');
        }
        write_whole(&path, &out)?;
    }
    Ok(Taken { new })
}

// ---- the server's side ----

/// The events in a JSONL file, oldest first; an unreadable line is skipped.
pub fn read_events(path: &Path) -> Vec<Event> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| serde_json::from_str::<Event>(l.trim()).ok())
        .collect()
}

/// Is `e` still read? A drop or a tell lasts [`KEEP_MS`] (the notes it is
/// about last no longer); a copy lasts as long as the log: it fixes what
/// the copy inherited, and the notes made after it can outlive any week
/// (item 1315f, review finding 6).
fn kept(e: &Event, now: i64) -> bool {
    matches!(e.kind, Kind::Copy { .. }) || now - e.at <= KEEP_MS
}

/// The server's events still in force: those of the last [`KEEP_MS`] and
/// every copy.
pub fn server_events(state: &Path, now: i64) -> Vec<Event> {
    read_events(&state.join(EVENTS_FILE))
        .into_iter()
        .filter(|e| kept(e, now))
        .collect()
}

/// The events the Mac takes down: the last [`KEEP_MS`]'s only (it applies
/// each once and lets their ids go after a week).
pub fn recent_events(state: &Path, now: i64) -> Vec<Event> {
    server_events(state, now)
        .into_iter()
        .filter(|e| now - e.at <= KEEP_MS)
        .collect()
}

/// One writer at a time on the server's log (appends, and the prune).
static LOG: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Append one event to the server's log, first letting go of the lines no
/// longer read ([`kept`]; review finding 11: it grew forever).
pub fn append_event(state: &Path, event: &Event) -> io::Result<()> {
    append_event_at(state, event, now_ms())
}

pub fn append_event_at(state: &Path, event: &Event, now: i64) -> io::Result<()> {
    let _g = LOG.lock().unwrap_or_else(|p| p.into_inner());
    fs::create_dir_all(state)?;
    let path = state.join(EVENTS_FILE);
    if let Ok(text) = fs::read_to_string(&path) {
        let lines: Vec<&str> = text.lines().collect();
        let keep: Vec<&str> = lines
            .iter()
            .copied()
            .filter(|l| {
                // An unreadable line is kept: it is not ours to judge.
                serde_json::from_str::<Event>(l.trim())
                    .map_or(!l.trim().is_empty(), |e| kept(&e, now))
            })
            .collect();
        if keep.len() < lines.len() {
            let mut out = keep.join("\n");
            if !out.is_empty() {
                out.push('\n');
            }
            write_whole(&path, out.as_bytes())?;
        }
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    let mut line = serde_json::to_vec(event)?;
    line.push(b'\n');
    f.write_all(&line)
}

/// The mirrored store, or an empty one.
pub fn mirror_store(mirror: &Path) -> Store {
    fs::read(mirror.join(MIRROR_FILE))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

/// The chat a log was continued from on Away (its creation line's
/// `forked_from` with reason `away`), for a copy made before item 1315's
/// events.
pub fn away_parent(log: &Path) -> Option<String> {
    use std::io::BufRead;
    let file = fs::File::open(log).ok()?;
    let mut first = String::new();
    io::BufReader::new(file).read_line(&mut first).ok()?;
    let json: serde_json::Value = serde_json::from_str(first.trim_end()).ok()?;
    let from = &json["forked_from"];
    if json["event"] != "session_created" || from["reason"] != super::FORK_REASON {
        return None;
    }
    from["session"].as_str().map(str::to_string)
}

/// What one chat has heard, dropped and switched, store and events joined.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Heard {
    /// The chat, then the chats it continues (its parent, …).
    pub chain: Vec<String>,
    pub shared: BTreeSet<String>,
    pub own: BTreeSet<String>,
    pub dropped: BTreeMap<String, BTreeSet<String>>,
    pub off: bool,
    pub since: i64,
}

/// The store and the events, read once for one request.
pub struct View<'a> {
    pub store: &'a Store,
    pub events: &'a [Event],
}

impl View<'_> {
    /// What `chat` has heard. `parent` names the chat a copy continues
    /// when no copy event does (a copy from before the events).
    pub fn heard(&self, chat: &str, parent: &dyn Fn(&str) -> Option<String>) -> Heard {
        self.heard_at(chat, parent, 0)
    }

    fn heard_at(&self, chat: &str, parent: &dyn Fn(&str) -> Option<String>, depth: usize) -> Heard {
        let mut h = Heard {
            chain: vec![chat.to_string()],
            ..Heard::default()
        };
        for n in &self.store.shared {
            if n.told.iter().any(|c| c == chat) {
                h.shared.insert(n.id.clone());
            }
            if let Some(d) = n.dropped.get(chat) {
                h.dropped
                    .entry(n.id.clone())
                    .or_default()
                    .extend(d.iter().cloned());
            }
        }
        h.off = self.store.prefs.off.iter().any(|c| c == chat);
        h.since = self.store.prefs.since.get(chat).copied().unwrap_or(0);
        let mut copied = false;
        for e in self.events {
            match &e.kind {
                Kind::Told {
                    chat: c,
                    shared,
                    own,
                } if c == chat => {
                    h.shared.extend(shared.iter().cloned());
                    h.own.extend(own.iter().cloned());
                }
                Kind::Drop {
                    recipient,
                    change,
                    note,
                    path,
                } if recipient == chat => {
                    let key = if change == "own" {
                        format!("own:{note}")
                    } else {
                        note.clone()
                    };
                    h.dropped.entry(key).or_default().insert(path.clone());
                }
                Kind::Copy {
                    from,
                    to,
                    heard,
                    heard_own,
                    dropped,
                    off,
                    since,
                } if to == chat && !copied => {
                    copied = true;
                    h.shared.extend(heard.iter().cloned());
                    h.own.extend(heard_own.iter().cloned());
                    for (k, v) in dropped {
                        h.dropped
                            .entry(k.clone())
                            .or_default()
                            .extend(v.iter().cloned());
                    }
                    // Once the Mac applied this copy, its store's switch
                    // for the copy is his word (review finding 5: he may
                    // have turned it back on there).
                    if !self.store.applied.contains(&e.id) {
                        h.off |= *off;
                        if h.since == 0 {
                            h.since = since.unwrap_or(0);
                        }
                    }
                    if depth < 16 {
                        let up = self.heard_at(from, parent, depth + 1);
                        h.chain.extend(up.chain);
                    }
                }
                _ => {}
            }
        }
        if !copied
            && depth < 16
            && let Some(p) = parent(chat)
            && p != chat
        {
            // A copy with no event: its parent's state now.
            let up = self.heard_at(&p, parent, depth + 1);
            h.shared.extend(up.shared);
            h.own.extend(up.own);
            for (k, v) in up.dropped {
                h.dropped.entry(k).or_default().extend(v);
            }
            h.off |= up.off;
            if h.since == 0 {
                h.since = up.since;
            }
            h.chain.extend(up.chain);
        }
        h
    }

    /// The copy event that records `to` continuing `from` now.
    pub fn copy_event(
        &self,
        from: &str,
        to: &str,
        parent: &dyn Fn(&str) -> Option<String>,
        now: i64,
    ) -> Event {
        let mut h = self.heard(from, parent);
        // The parent's own changes (and its parents') are the copy's own
        // history: the Mac must not tell them to the copy as another
        // chat's (review finding 2; Away leaves them out by the chain).
        for n in &self.store.shared {
            if !n.source.is_empty() && h.chain.contains(&n.source) {
                h.shared.insert(n.id.clone());
            }
        }
        Event::new(
            Kind::Copy {
                from: from.to_string(),
                to: to.to_string(),
                heard: h.shared.into_iter().collect(),
                heard_own: h.own.into_iter().collect(),
                dropped: h
                    .dropped
                    .into_iter()
                    .map(|(k, v)| (k, v.into_iter().collect()))
                    .collect(),
                off: h.off,
                since: (h.since > 0).then_some(h.since),
            },
            now,
        )
    }

    /// What `chat` (in `project`) would hear with its next message: its
    /// (and its parents') asides' notes, then other chats' (`pendingFor`).
    pub fn pending(&self, heard: &Heard, project: Option<&str>, now: i64) -> Pending {
        let mut out = Pending {
            sharing: !heard.off,
            ..Pending::default()
        };
        for key in &heard.chain {
            for n in self.store.own.get(key).into_iter().flatten() {
                if heard.own.contains(&n.id) || out.own.iter().any(|(m, _)| m.id == n.id) {
                    continue;
                }
                let dropped = heard.dropped.get(&format!("own:{}", n.id));
                let changes: Vec<Change> = n
                    .changes
                    .iter()
                    .filter(|c| dropped.is_none_or(|d| !d.contains(&c.path)))
                    .cloned()
                    .collect();
                if !changes.is_empty() {
                    out.own.push((n.clone(), changes));
                }
            }
        }
        if heard.off {
            return out;
        }
        let mut others: Vec<(&SharedNote, Vec<Change>)> = Vec::new();
        for n in &self.store.shared {
            let reaches = n.project == GLOBAL_PROJECT || project.is_some_and(|p| p == n.project);
            if !reaches || heard.chain.contains(&n.source) || heard.shared.contains(&n.id) {
                continue;
            }
            if n.at < heard.since || now - n.at > KEEP_MS {
                continue;
            }
            let dropped = heard.dropped.get(&n.id);
            let changes: Vec<Change> = n
                .changes
                .iter()
                .filter(|c| dropped.is_none_or(|d| !d.contains(&c.path)))
                .cloned()
                .collect();
            if !changes.is_empty() {
                others.push((n, changes));
            }
        }
        others.sort_by_key(|(n, _)| n.at);
        out.others = others.into_iter().map(|(n, c)| (n.clone(), c)).collect();
        out
    }
}

/// One chat's pending notes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pending {
    pub own: Vec<(OwnNote, Vec<Change>)>,
    pub others: Vec<(SharedNote, Vec<Change>)>,
    pub sharing: bool,
}

impl Pending {
    pub fn is_empty(&self) -> bool {
        self.own.is_empty() && self.others.is_empty()
    }

    /// The strip's rows, every one `chat`'s to drop.
    pub fn rows(&self, chat: &str) -> Vec<Row> {
        let mut out = Vec::new();
        for (n, cs) in &self.own {
            for c in cs {
                out.push(Row {
                    kind: "own".into(),
                    recipient: chat.into(),
                    id: n.id.clone(),
                    from: format!("aside \"{}\"", question_head(&n.question)),
                    path: c.path.clone(),
                });
            }
        }
        for (n, cs) in &self.others {
            for c in cs {
                out.push(Row {
                    kind: "shared".into(),
                    recipient: chat.into(),
                    id: n.id.clone(),
                    from: source_words(n),
                    path: c.path.clone(),
                });
            }
        }
        out
    }

    /// The note the message ends with (`noteText`), "" when none.
    pub fn text(&self) -> String {
        note_text(&self.own, &self.others)
    }

    /// The event a send that carried these records.
    pub fn told(&self, chat: &str, now: i64) -> Event {
        Event::new(
            Kind::Told {
                chat: chat.to_string(),
                shared: self.others.iter().map(|(n, _)| n.id.clone()).collect(),
                own: self.own.iter().map(|(n, _)| n.id.clone()).collect(),
            },
            now,
        )
    }
}

/// `questionHead`: one line, its first 60 characters.
pub fn question_head(q: &str) -> String {
    let one = q.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = one.chars().collect();
    if chars.len() > QUESTION_CHARS {
        let head: String = chars[..QUESTION_CHARS - 1].iter().collect();
        format!("{head}…")
    } else {
        one
    }
}

/// `sourceWords`. Item 1339: a nameless source is "an untitled chat", never
/// `chat "another chat"` (his words: "I don't know what another chat is").
/// The Mac writes each source's current name into the store it sends up.
pub fn source_words(n: &SharedNote) -> String {
    let name = n.source_name.trim();
    let chat = if name.is_empty() {
        "an untitled chat".to_string()
    } else {
        format!("chat \"{name}\"")
    };
    if n.aside {
        format!("an aside of {chat}")
    } else {
        chat
    }
}

/// `changeWords`.
pub fn change_words(c: &Change) -> String {
    let p = format!("`{}`", c.path);
    match (c.how.as_str(), c.added, c.removed) {
        ("deleted", _, _) => format!("{p} (deleted)"),
        ("written", Some(a), _) => format!("{p} (written whole, {a} lines)"),
        ("written", None, _) => format!("{p} (written whole)"),
        (_, Some(a), Some(r)) => format!("{p} (+{a} \u{2212}{r})"),
        ("shell", _, _) => format!("{p} (changed by a shell command)"),
        _ => format!("{p} (edited)"),
    }
}

/// `noteText`.
pub fn note_text(own: &[(OwnNote, Vec<Change>)], others: &[(SharedNote, Vec<Change>)]) -> String {
    let live: Vec<_> = own.iter().filter(|(_, c)| !c.is_empty()).collect();
    let rest: Vec<_> = others.iter().filter(|(_, c)| !c.is_empty()).collect();
    if live.is_empty() && rest.is_empty() {
        return String::new();
    }
    let asides = match live.len() {
        0 => String::new(),
        1 => "an aside the user asked beside this chat".to_string(),
        n => format!("{n} asides the user asked beside this chat"),
    };
    let head = if rest.is_empty() {
        format!("Nightloom note: since your last turn, {asides} changed files:")
    } else if live.is_empty() {
        "Nightloom note: since your last turn, other chats in this project changed files:"
            .to_string()
    } else {
        format!(
            "Nightloom note: since your last turn, {asides} and other chats in this project changed files:"
        )
    };
    let join = |cs: &[Change]| cs.iter().map(change_words).collect::<Vec<_>>().join(", ");
    let mut lines = vec![NOTE_OPEN.to_string(), head];
    for (n, cs) in &live {
        lines.push(format!(
            "- aside \"{}\": {}",
            question_head(&n.question),
            join(cs)
        ));
    }
    for (n, cs) in &rest {
        lines.push(format!("- {} changed: {}", source_words(n), join(cs)));
    }
    lines.push("Re-read these before relying on their earlier contents.".into());
    lines.push(NOTE_CLOSE.into());
    lines.join("\n")
}

/// `withNote`: his words with the note at their end.
pub fn with_note(text: &str, note: &str) -> String {
    if note.is_empty() {
        text.to_string()
    } else if text.trim().is_empty() {
        note.to_string()
    } else {
        format!("{text}\n\n{note}")
    }
}

/// The ids of the chats in a mirror manifest's paths
/// (`…/sessions/<id>.jsonl`), for [`for_mirror`].
pub fn mirrored_chats<'a>(paths: impl Iterator<Item = &'a str>) -> BTreeSet<String> {
    paths
        .filter_map(|p| {
            let parts: Vec<&str> = p.split('/').collect();
            match parts.as_slice() {
                ["projects", _, "sessions", name] | ["unfiled", "sessions", name] => {
                    name.strip_suffix(".jsonl").map(str::to_string)
                }
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
