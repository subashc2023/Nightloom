//! Real-use compaction outcomes (nightshift item 1298): do his chats go as
//! well after a compaction as before? Item 1062's telemetry
//! ([`crate::compact_telemetry`]) keeps each compaction and each turn after
//! one; this file turns a chat's own event log into **windows of his sends**
//! and counts, per window, the signs that a chat lost its thread:
//!
//! - **after**: his next 10 sends after a compaction (cut early by his Undo
//!   — "Continue from the full chat instead" — or the next hand-off);
//! - **before** (baseline, same chat): his sends 11–20 before that
//!   compaction, so the stretch just before it does not count;
//! - **uncompacted** (baseline, other chats): up to three 10-send windows,
//!   from his 11th send on, of a chat that never compacted.
//!
//! Per window, counts only: his Undo; rewinds, redos (a rewind lifted),
//! edits of his messages and edit-and-send forks; files read again that
//! were read before the window (paths hashed in memory, never stored);
//! his message length over his median before the window (a ratio); his
//! re-explaining and corrections (fixed regexes, counts only); the model
//! asking where things stand; tool errors; model rounds per send.
//!
//! Where it lives (under the Nightloom home, never a project folder):
//!
//! ```text
//! telemetry/compact/outcomes.jsonl          one line per closed window (append-only)
//! telemetry/compact/outcomes-weekly.jsonl   one dated summary line a week
//! ```
//!
//! **What is never stored:** message text, file names, paths, or the chat's
//! id (a salted hash stands for it). [`WindowLine`] holds numbers, a hash,
//! a time and fixed labels only — the test
//! `the_record_holds_no_string_from_the_chat` checks it. Nothing here
//! sends anything anywhere. Read it with `nightloom compact-outcomes`
//! ([`report`]), which also scans every chat log on disk (the backfill).

use chrono::{DateTime, Datelike, Duration, Utc};
use nightloom_core::{ChatMode, ContentBlock, Session, SessionEvent};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

/// His sends per window.
pub const WINDOW: usize = 10;
/// A baseline window starts at his 11th send at the earliest (a chat's
/// opening sends are set-up, unlike the middle of a chat a compaction cuts).
pub const SKIP_OPENING: usize = 10;
/// At most this many baseline windows from one uncompacted chat, so a few
/// long chats do not stand for all of them.
pub const UNCOMPACTED_PER_CHAT: usize = 3;
/// An after-window cut short by nothing closes once the chat has been idle
/// this long.
pub const IDLE_CLOSE_HOURS: i64 = 24;
/// Bootstrap resamples.
pub const BOOTSTRAP: usize = 2000;
/// Fewer windows than this in a group and the report says the sample is thin.
pub const THIN: usize = 20;
/// A send this many times his median counts as long.
pub const LONG_RATIO: f64 = 2.0;
/// The record's shape.
pub const VERSION: u32 = 1;

pub const OUTCOMES_FILE: &str = "outcomes.jsonl";
pub const WEEKLY_FILE: &str = "outcomes-weekly.jsonl";

/// One closed window: numbers and fixed labels only.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct WindowLine {
    pub v: u32,
    /// sha256 of a fixed salt and the chat id, 16 hex characters.
    pub chat: String,
    /// `after`, `before` or `uncompacted`.
    pub kind: String,
    /// The log index the window hangs on: the compaction's hand-off (after,
    /// before) or the window's first send (uncompacted).
    pub anchor: usize,
    /// The compaction's number in its chat (0 for uncompacted).
    pub n: usize,
    /// `click`, `auto-cold` or `fly` (after, before); empty otherwise.
    pub trigger: String,
    /// His first send in the window.
    pub start_at: Option<DateTime<Utc>>,
    /// `ten`, `undo`, `handoff`, `idle` (after); `ten` (baselines).
    pub closed_by: String,
    pub sends: usize,
    /// His Undo of the compaction inside the window (after only).
    pub undo: bool,
    pub rewinds: usize,
    pub redos: usize,
    pub edits: usize,
    /// Edit-and-send forks cut inside the window (seen by the log scan
    /// only: a fork is another chat's log).
    pub edit_resends: usize,
    pub reads: usize,
    /// Reads of a file already read before the window.
    pub rereads: usize,
    /// Sum over his sends of (his length / his median before the window).
    pub len_ratio_sum: f64,
    /// His sends at least [`LONG_RATIO`] times his median (the mean ratio
    /// is pulled about by one pasted page; this count is not).
    #[serde(default)]
    pub long_sends: usize,
    /// Sends that re-explain or complain of a miss.
    pub reexplain: usize,
    /// Sends that open with a correction ("no, …", "I meant").
    pub corrections: usize,
    /// Bare puzzled sends ("what?").
    pub confused: usize,
    /// Model replies asking where things stand or saying they lack context.
    pub status_questions: usize,
    pub tool_calls: usize,
    pub tool_errors: usize,
    /// Model replies (rounds) in the window.
    pub rounds: usize,
    /// `turn` (written at a turn's end) or `scan` (the log scan).
    pub source: String,
}

impl WindowLine {
    fn key(&self) -> Key {
        (self.chat.clone(), self.kind.clone(), self.anchor)
    }
}

/// The chat id's stand-in: never reversible to the id without the id.
pub fn chat_hash(chat: &str) -> String {
    let h = crate::compact_telemetry::sha256(format!("nightloom-1298:{chat}").as_bytes());
    h[..16].to_string()
}

fn path_hash(path: &str) -> u64 {
    // Never stored: only compared within one pass over one log.
    let h = crate::compact_telemetry::sha256(path.as_bytes());
    u64::from_str_radix(&h[..16], 16).unwrap_or(0)
}

fn rx(r: &str) -> Regex {
    Regex::new(r).expect("1298 regex")
}

/// His re-explaining: what 1100's complaint regex and the repeat check do
/// not already catch.
static REEXPLAIN: LazyLock<Regex> = LazyLock::new(|| {
    rx(
        r"(?i)\b(what were we (doing|working on|talking about|on)|where were we|where did we (leave|stop)|we were (just )?(working on|talking about|doing)|like i said|as i said|i already (told|said|asked|mentioned|explained)|i told you|we already|you forgot|remember (when|that|how) (i|we|you))\b",
    )
});

/// The model asking where things stand.
static STATUS_Q: LazyLock<Regex> = LazyLock::new(|| {
    rx(
        r"(?i)\b(remind me|where (did )?we (left|leave) off|what (were|are) we (working on|doing)|what('s| is) the (current )?(status|state) of|could you (re-?)?(share|paste|tell me)|can you (remind|confirm) (me )?(what|which|where)|which (one|file|step|version) (did|do) you mean)\b",
    )
});
/// The model saying it lacks the context (a question mark not needed).
static NO_CONTEXT: LazyLock<Regex> = LazyLock::new(|| {
    rx(
        r"(?i)\b(i (don'?t|do not) have (the |any )?(earlier |previous |prior )?(context|record|details|history|conversation)|(lost|missing) (the )?(earlier )?context|i (can'?t|cannot) see (the |our )?(earlier|previous) (messages|conversation))\b",
    )
});

/// A reply asks where things stand: a status phrase inside a sentence that
/// is itself a question. Not anywhere in a reply with a `?` somewhere — a
/// reply resuming after a compaction ("Picking up where we left off. Want me
/// to run the tests?") would then count in after-windows alone, the post-cut
/// artifact item 1247's audit warns of.
pub fn is_status_question(text: &str) -> bool {
    questions(text).iter().any(|q| STATUS_Q.is_match(q)) || NO_CONTEXT.is_match(text)
}

/// The sentences of `text` that end in a question mark. A `.` or `!` ends a
/// sentence only before whitespace ("parser.rs?" stays one sentence).
fn questions(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = text.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let next_space = it.peek().is_none_or(|(_, n)| n.is_whitespace());
        match c {
            '?' => {
                out.push(&text[start..=i]);
                start = i + 1;
            }
            '.' | '!' if next_space => start = i + 1,
            '\n' => start = i + 1,
            _ => {}
        }
    }
    out
}

/// His send re-explains, complains of a miss or repeats himself.
pub fn is_reexplain(text: &str, earlier: &[&str]) -> bool {
    let labels = crate::compact_telemetry::miss_labels(text, earlier);
    REEXPLAIN.is_match(text) || labels.iter().any(|l| l == "complaint" || l == "repeat")
}

fn event_at(e: &SessionEvent) -> Option<DateTime<Utc>> {
    Some(match e {
        SessionEvent::SessionCreated { at, .. }
        | SessionEvent::UserMessage { at, .. }
        | SessionEvent::AssistantMessage { at, .. }
        | SessionEvent::ToolResult { at, .. }
        | SessionEvent::Rewind { at, .. }
        | SessionEvent::Unrewind { at, .. }
        | SessionEvent::Compaction { at, .. }
        | SessionEvent::Edit { at, .. }
        | SessionEvent::HandOff { at, .. }
        | SessionEvent::AgentSession { at, .. } => *at, // any-engine: its time only
        _ => return None,
    })
}

/// A fork's copied prefix: the events before its own first new one (copied
/// events keep their old times). 0 for a chat that is not a fork.
pub fn fork_prefix(session: &Session) -> usize {
    fork_prefix_in(session.events())
}

/// [`fork_prefix`] over a chat's events.
fn fork_prefix_in(events: &[SessionEvent]) -> usize {
    let Some(SessionEvent::SessionCreated {
        forked_from: Some(_),
        at: born,
        ..
    }) = events.first()
    else {
        return 0;
    };
    let mut end = 1;
    while end < events.len() && event_at(&events[end]).is_some_and(|a| a < *born) {
        end += 1;
    }
    end
}

fn read_path(name: &str, input: &serde_json::Value) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    if !matches!(lower.as_str(), "read" | "read_file" | "notebookread") {
        return None;
    }
    ["file_path", "path", "notebook_path"]
        .iter()
        .find_map(|k| input.get(k).and_then(|v| v.as_str()))
        .map(str::to_string)
}

fn median(mut v: Vec<usize>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    let m = v.len() / 2;
    Some(if v.len() % 2 == 1 {
        v[m] as f64
    } else {
        (v[m - 1] + v[m]) as f64 / 2.0
    })
}

/// What a scan knows beyond one log: the log indices in this chat where
/// an edit-and-send fork was cut.
#[derive(Debug, Clone, Default)]
pub struct Extra {
    pub fork_cuts: Vec<usize>,
}

struct Span {
    kind: &'static str,
    anchor: usize,
    n: usize,
    trigger: String,
    start: usize,
    end: usize,
    sends: Vec<usize>,
    closed_by: &'static str,
    undo: bool,
}

/// Every closed window of `session` (`chat` is its id, hashed here).
/// An incognito or ephemeral chat has none.
pub fn windows(
    session: &Session,
    chat: &str,
    extra: &Extra,
    now: DateTime<Utc>,
) -> Vec<WindowLine> {
    windows_where(session, chat, extra, now, &|_, _| true)
}

/// [`windows`], counting only the windows `keep(kind, anchor)` accepts (the
/// turn hook skips the ones already written, so a long chat's turn does not
/// re-count every window it ever had).
pub fn windows_where(
    session: &Session,
    chat: &str,
    extra: &Extra,
    now: DateTime<Utc>,
    keep: &dyn Fn(&str, usize) -> bool,
) -> Vec<WindowLine> {
    windows_in(session.events(), chat, extra, now, keep)
}

/// A chat's mode as [`Session::mode`] reads it: its creation event's, else
/// `Normal`.
fn mode_of(events: &[SessionEvent]) -> ChatMode {
    events
        .iter()
        .find_map(|e| match e {
            SessionEvent::SessionCreated { mode, .. } => Some(*mode),
            _ => None,
        })
        .unwrap_or_default()
}

/// [`windows_where`] over a chat's events (the turn hook hands it a copy,
/// off the async runtime).
fn windows_in(
    events: &[SessionEvent],
    chat: &str,
    extra: &Extra,
    now: DateTime<Utc>,
    keep: &dyn Fn(&str, usize) -> bool,
) -> Vec<WindowLine> {
    if mode_of(events) != ChatMode::Normal {
        return Vec::new();
    }
    let prefix = fork_prefix_in(events);
    let sends: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(i, e)| *i >= 1 && matches!(e, SessionEvent::UserMessage { .. }))
        .map(|(i, _)| i)
        .collect();
    let pos = |idx: usize| sends.partition_point(|&s| s < idx);
    let handoffs: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, SessionEvent::HandOff { .. }))
        .map(|(i, _)| i)
        .collect();
    let last_at = events.iter().rev().find_map(event_at);
    let idle = last_at.is_some_and(|a| now - a > Duration::hours(IDLE_CLOSE_HOURS));

    let mut spans: Vec<Span> = Vec::new();
    let mut compactions = 0usize;
    for (hi, &h) in handoffs.iter().enumerate() {
        let SessionEvent::HandOff {
            compact: Some(mark),
            ..
        } = &events[h]
        else {
            continue;
        };
        compactions += 1;
        if h < prefix {
            continue;
        }
        let trigger = mark.trigger.clone().unwrap_or_else(|| "click".into());
        let next = handoffs.get(hi + 1).copied().unwrap_or(events.len());
        let undo_at = (h + 1..next).find(|&i| {
            matches!(&events[i], SessionEvent::AgentSession { id, .. } if *id == mark.from_session)
            // any-engine: an id equal to the compaction's `from_session` is his Undo, whichever engine; nothing is resumed.
        });
        let stop = undo_at.unwrap_or(next);
        let after: Vec<usize> = sends
            .iter()
            .copied()
            .filter(|&s| s > h && s < stop)
            .collect();
        let taken: Vec<usize> = after.iter().copied().take(WINDOW).collect();
        let (end, closed_by) = if taken.len() == WINDOW {
            (after.get(WINDOW).copied().unwrap_or(stop), "ten")
        } else if undo_at.is_some() {
            (stop, "undo")
        } else if next < events.len() {
            (stop, "handoff")
        } else if idle && !taken.is_empty() {
            (stop, "idle")
        } else {
            (stop, "")
        };
        if !closed_by.is_empty() {
            spans.push(Span {
                kind: "after",
                anchor: h,
                n: compactions,
                trigger: trigger.clone(),
                start: taken.first().copied().unwrap_or(h + 1),
                end,
                undo: undo_at.is_some_and(|u| u <= end),
                sends: taken,
                closed_by,
            });
        }
        // Before: his sends 11–20 before it, clear of the opening, any
        // earlier hand-off's own after-stretch and a fork's copied prefix.
        let k = pos(h);
        let mut min = SKIP_OPENING.max(pos(prefix));
        if hi > 0 {
            min = min.max(pos(handoffs[hi - 1]) + WINDOW);
        }
        if k >= 2 * WINDOW && k - 2 * WINDOW >= min {
            let w = &sends[k - 2 * WINDOW..k - WINDOW];
            spans.push(Span {
                kind: "before",
                anchor: h,
                n: compactions,
                trigger,
                start: w[0],
                end: sends[k - WINDOW],
                sends: w.to_vec(),
                closed_by: "ten",
                undo: false,
            });
        }
    }
    if compactions == 0 {
        let mut p = SKIP_OPENING.max(pos(prefix));
        let mut taken = 0;
        while taken < UNCOMPACTED_PER_CHAT && p + WINDOW < sends.len() {
            let (start, end) = (sends[p], sends[p + WINDOW]);
            // A hand-off inside, or one within a window's sends before it.
            if let Some(&h) = handoffs.iter().rev().find(|&&h| h < end)
                && pos(h) + WINDOW > p
            {
                p = (pos(h) + WINDOW).max(p + 1);
                continue;
            }
            spans.push(Span {
                kind: "uncompacted",
                anchor: start,
                n: 0,
                trigger: String::new(),
                start,
                end,
                sends: sends[p..p + WINDOW].to_vec(),
                closed_by: "ten",
                undo: false,
            });
            taken += 1;
            p += WINDOW;
        }
    }
    let hash = chat_hash(chat);
    spans
        .into_iter()
        .filter(|s| keep(s.kind, s.anchor))
        .map(|s| count(events, &sends, &hash, s, extra))
        .collect()
}

fn count(
    events: &[SessionEvent],
    all_sends: &[usize],
    hash: &str,
    s: Span,
    extra: &Extra,
) -> WindowLine {
    let mut w = WindowLine {
        v: VERSION,
        chat: hash.to_string(),
        kind: s.kind.into(),
        anchor: s.anchor,
        n: s.n,
        trigger: s.trigger,
        start_at: s.sends.first().and_then(|&i| event_at(&events[i])),
        closed_by: s.closed_by.into(),
        sends: s.sends.len(),
        undo: s.undo,
        source: "turn".into(),
        ..Default::default()
    };
    // Read before the window, hashed; his sends before it.
    let mut read_before: HashSet<u64> = HashSet::new();
    let mut earlier: Vec<&str> = Vec::new();
    for e in &events[..s.start.min(events.len())] {
        match e {
            SessionEvent::UserMessage { text, .. } => earlier.push(text),
            SessionEvent::AssistantMessage { blocks, .. } => {
                for b in blocks {
                    if let ContentBlock::ToolUse { name, input, .. } = b
                        && let Some(p) = read_path(name, input)
                    {
                        read_before.insert(path_hash(&p));
                    }
                }
            }
            _ => {}
        }
    }
    let lens = |ix: &[usize]| -> Vec<usize> {
        ix.iter()
            .filter_map(|&i| match &events[i] {
                SessionEvent::UserMessage { text, .. } => Some(text.chars().count()),
                _ => None,
            })
            .collect()
    };
    let before_ix: Vec<usize> = all_sends.iter().copied().filter(|&i| i < s.start).collect();
    let med = if before_ix.len() >= 5 {
        median(lens(&before_ix))
    } else {
        let upto: Vec<usize> = all_sends.iter().copied().filter(|&i| i < s.end).collect();
        median(lens(&upto))
    }
    .filter(|m| *m > 0.0);
    let in_window: HashSet<usize> = s.sends.iter().copied().collect();
    let end = s.end.min(events.len());
    for i in s.start.min(end)..end {
        match &events[i] {
            SessionEvent::UserMessage { text, .. } if in_window.contains(&i) => {
                if let Some(m) = med {
                    let r = text.chars().count() as f64 / m;
                    w.len_ratio_sum += r;
                    if r >= LONG_RATIO {
                        w.long_sends += 1;
                    }
                }
                let labels = crate::compact_telemetry::miss_labels(text, &earlier);
                if is_reexplain(text, &earlier) {
                    w.reexplain += 1;
                }
                if labels.iter().any(|l| l == "correction") {
                    w.corrections += 1;
                }
                if labels.iter().any(|l| l == "confused") {
                    w.confused += 1;
                }
                earlier.push(text);
            }
            SessionEvent::AssistantMessage { blocks, .. } => {
                w.rounds += 1;
                let mut asked = false;
                for b in blocks {
                    match b {
                        ContentBlock::Text { text } => asked |= is_status_question(text),
                        ContentBlock::ToolUse { name, input, .. } => {
                            w.tool_calls += 1;
                            if let Some(p) = read_path(name, input) {
                                w.reads += 1;
                                if read_before.contains(&path_hash(&p)) {
                                    w.rereads += 1;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if asked {
                    w.status_questions += 1;
                }
            }
            SessionEvent::ToolResult { is_error: true, .. } => w.tool_errors += 1,
            SessionEvent::Rewind { .. } => w.rewinds += 1,
            SessionEvent::Unrewind { .. } => w.redos += 1,
            SessionEvent::Edit { target, .. }
                if matches!(events.get(*target), Some(SessionEvent::UserMessage { .. })) =>
            {
                w.edits += 1
            }
            _ => {}
        }
    }
    w.edit_resends = extra
        .fork_cuts
        .iter()
        .filter(|&&c| c >= s.start && c < end)
        .count();
    w
}

fn append_to(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    f.write_all(text.as_bytes())
}

/// Every line of `outcomes.jsonl` (unreadable lines skipped).
pub fn read_lines(dir: &Path) -> Vec<WindowLine> {
    std::fs::read_to_string(dir.join(OUTCOMES_FILE))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// Append the windows not already in `dir`'s file; the number appended.
pub fn append_new(dir: &Path, lines: &[WindowLine]) -> std::io::Result<usize> {
    let have: HashSet<_> = read_lines(dir).iter().map(WindowLine::key).collect();
    let mut text = String::new();
    let mut added = HashSet::new();
    for l in lines {
        if have.contains(&l.key()) || !added.insert(l.key()) {
            continue;
        }
        text.push_str(&serde_json::to_string(l).map_err(std::io::Error::other)?);
        text.push('\n');
    }
    if !text.is_empty() {
        append_to(&dir.join(OUTCOMES_FILE), &text)?;
    }
    Ok(added.len())
}

/// Keys already written by this process (the turn hook reads the file once).
/// A window's identity in the record: chat hash, kind, anchor.
type Key = (String, String, usize);

static SEEN: LazyLock<Mutex<Option<HashSet<Key>>>> = LazyLock::new(|| Mutex::new(None));

/// At a turn's end: write the chat's newly closed windows, and the weekly
/// line when one is due. Best-effort, never fails a turn; a test build
/// writes nothing.
pub fn record(session: &Session, chat: &str) {
    if session.mode() != ChatMode::Normal {
        return;
    }
    record_events(session.events(), chat);
}

/// [`record`], off the async runtime (full review 2026-12-16, S7): the scan
/// of the whole chat, the global lock and the file reads run on tokio's
/// blocking pool over a copy of the chat's events, and the turn awaits it,
/// so one turn's windows are written before the next turn's are counted.
/// Not in a tokio runtime (a plain thread), it runs in place and returns
/// `None`; otherwise the caller awaits the handle.
pub fn record_off_runtime(session: &Session, chat: &str) -> Option<tokio::task::JoinHandle<()>> {
    if session.mode() != ChatMode::Normal {
        return None;
    }
    if tokio::runtime::Handle::try_current().is_err() {
        record_events(session.events(), chat);
        return None;
    }
    let events = session.events().to_vec();
    let chat = chat.to_string();
    Some(tokio::task::spawn_blocking(move || {
        record_events(&events, &chat)
    }))
}

/// Test probe: the thread each recording ran on, by chat.
#[cfg(test)]
pub(crate) static RECORDED_ON: LazyLock<Mutex<Vec<(String, std::thread::ThreadId)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

fn record_events(events: &[SessionEvent], chat: &str) {
    #[cfg(test)]
    if let Ok(mut on) = RECORDED_ON.lock() {
        on.push((chat.to_string(), std::thread::current().id()));
    }
    if cfg!(test) || mode_of(events) != ChatMode::Normal {
        return;
    }
    let Some(dir) = crate::compact_telemetry::default_dir() else {
        return;
    };
    let Ok(mut seen) = SEEN.lock() else { return };
    let seen = seen.get_or_insert_with(|| read_lines(&dir).iter().map(WindowLine::key).collect());
    let hash = chat_hash(chat);
    let fresh = windows_in(
        events,
        chat,
        &Extra::default(),
        Utc::now(),
        &|kind, anchor| !seen.contains(&(hash.clone(), kind.to_string(), anchor)),
    );
    if fresh.is_empty() {
        return;
    }
    let mut text = String::new();
    for l in &fresh {
        if let Ok(s) = serde_json::to_string(l) {
            text.push_str(&s);
            text.push('\n');
        }
        seen.insert(l.key());
    }
    if append_to(&dir.join(OUTCOMES_FILE), &text).is_ok() {
        let _ = weekly_if_due(
            &dir,
            &merge(read_lines(&dir), Vec::new()),
            "turn",
            Utc::now(),
        );
    }
}

/// Every chat log Nightloom owns under `config`: each project's
/// `sessions/` and the unfiled chats' (not the Claude Code mirror).
pub fn log_files(config: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![
        config
            .join(crate::capture::UNFILED)
            .join(crate::project::SESSIONS_DIR),
    ];
    if let Ok(rd) = std::fs::read_dir(config.join(crate::project::PROJECTS_DIR)) {
        for e in rd.flatten() {
            dirs.push(e.path().join(crate::project::SESSIONS_DIR));
        }
    }
    let mut out = Vec::new();
    for d in dirs {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "jsonl") && p.is_file() {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

/// What a scan saw.
#[derive(Debug, Default)]
pub struct Scan {
    pub logs: usize,
    pub unreadable: usize,
    pub skipped_mode: usize,
    pub compacted_chats: usize,
    pub chats: HashSet<String>,
    pub windows: Vec<WindowLine>,
}

/// Count every chat log under `config` (the backfill, and each report).
pub fn scan(config: &Path, now: DateTime<Utc>) -> Scan {
    let mut out = Scan::default();
    let mut sessions: Vec<(String, Session)> = Vec::new();
    for p in log_files(config) {
        out.logs += 1;
        let Some(id) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        match Session::load(&p) {
            Ok(s) if s.mode() == ChatMode::Normal => sessions.push((id, s)),
            Ok(_) => out.skipped_mode += 1,
            Err(_) => out.unreadable += 1,
        }
    }
    // Edit-and-send forks name their parent and the cut.
    let mut cuts: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (_, s) in &sessions {
        if let Some(f) = s.forked_from()
            && f.reason.is_none()
        {
            cuts.entry(f.session.clone()).or_default().push(f.index);
        }
    }
    for (id, s) in &sessions {
        let created = match s.events().first() {
            Some(SessionEvent::SessionCreated { id, .. }) => id.clone(),
            _ => id.clone(),
        };
        let extra = Extra {
            fork_cuts: cuts.get(&created).cloned().unwrap_or_default(),
        };
        let mut ws = windows(s, id, &extra, now);
        if ws.iter().any(|w| w.kind != "uncompacted") {
            out.compacted_chats += 1;
        }
        out.chats.insert(chat_hash(id));
        for w in &mut ws {
            w.source = "scan".into();
        }
        out.windows.extend(ws);
    }
    out
}

/// The logs' windows, plus recorded ones whose chat's log is gone (a
/// deleted chat keeps its record). The logs win for a chat still on disk.
pub fn merge(recorded: Vec<WindowLine>, scanned: Vec<WindowLine>) -> Vec<WindowLine> {
    let on_disk: HashSet<String> = scanned.iter().map(|w| w.chat.clone()).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for w in scanned
        .into_iter()
        .chain(recorded.into_iter().filter(|w| !on_disk.contains(&w.chat)))
    {
        if seen.insert(w.key()) {
            out.push(w);
        }
    }
    out
}

/// One signal: how a window's count and its weight (sends, or 1 for a
/// per-window share) are read, and the scale it is shown at.
struct Signal {
    name: &'static str,
    label: &'static str,
    get: fn(&WindowLine) -> f64,
    per_window: bool,
    scale: f64,
    after_only: bool,
}

const SIGNALS: &[Signal] = &[
    Signal {
        name: "undo",
        label: "Undo of the compaction (share of windows)",
        get: |w| w.undo as u8 as f64,
        per_window: true,
        scale: 1.0,
        after_only: true,
    },
    Signal {
        name: "rewinds",
        label: "Rewinds per 10 sends",
        get: |w| w.rewinds as f64,
        per_window: false,
        scale: 10.0,
        after_only: false,
    },
    Signal {
        name: "redos",
        label: "Redos (rewind lifted) per 10 sends",
        get: |w| w.redos as f64,
        per_window: false,
        scale: 10.0,
        after_only: false,
    },
    Signal {
        name: "edits",
        label: "Edits of his messages per 10 sends",
        get: |w| w.edits as f64,
        per_window: false,
        scale: 10.0,
        after_only: false,
    },
    Signal {
        name: "edit_resends",
        label: "Edit-and-send forks per 10 sends",
        get: |w| w.edit_resends as f64,
        per_window: false,
        scale: 10.0,
        after_only: false,
    },
    Signal {
        name: "rereads",
        label: "Files re-read per 10 sends",
        get: |w| w.rereads as f64,
        per_window: false,
        scale: 10.0,
        after_only: false,
    },
    Signal {
        name: "len_ratio",
        label: "His length / his median (mean)",
        get: |w| w.len_ratio_sum,
        per_window: false,
        scale: 1.0,
        after_only: false,
    },
    Signal {
        name: "long_sends",
        label: "Sends 2x+ his median length, per 10",
        get: |w| w.long_sends as f64,
        per_window: false,
        scale: 10.0,
        after_only: false,
    },
    Signal {
        name: "reexplain",
        label: "Re-explaining sends per 10",
        get: |w| w.reexplain as f64,
        per_window: false,
        scale: 10.0,
        after_only: false,
    },
    Signal {
        name: "corrections",
        label: "Correction sends per 10",
        get: |w| w.corrections as f64,
        per_window: false,
        scale: 10.0,
        after_only: false,
    },
    Signal {
        name: "confused",
        label: "Puzzled sends (\"what?\") per 10",
        get: |w| w.confused as f64,
        per_window: false,
        scale: 10.0,
        after_only: false,
    },
    Signal {
        name: "status_questions",
        label: "Model asks where things stand, per 10 sends",
        get: |w| w.status_questions as f64,
        per_window: false,
        scale: 10.0,
        after_only: false,
    },
    Signal {
        name: "tool_calls",
        label: "Model tool calls per send",
        get: |w| w.tool_calls as f64,
        per_window: false,
        scale: 1.0,
        after_only: false,
    },
    Signal {
        name: "tool_errors",
        label: "Tool errors per 10 sends",
        get: |w| w.tool_errors as f64,
        per_window: false,
        scale: 10.0,
        after_only: false,
    },
    Signal {
        name: "rounds",
        label: "Model rounds per send (turns to finish)",
        get: |w| w.rounds as f64,
        per_window: false,
        scale: 1.0,
        after_only: false,
    },
];

fn weight(s: &Signal, w: &WindowLine) -> f64 {
    if s.per_window { 1.0 } else { w.sends as f64 }
}

/// Σcount / Σweight × scale, or `None` with no weight.
fn rate(s: &Signal, ws: &[&WindowLine]) -> Option<f64> {
    let (c, n) = ws
        .iter()
        .fold((0.0, 0.0), |(c, n), w| (c + (s.get)(w), n + weight(s, w)));
    (n > 0.0).then(|| c / n * s.scale)
}

/// splitmix64: a fixed seed, so the same windows give the same interval.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn percentile(sorted: &[f64], q: f64) -> f64 {
    let i = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

fn resample<'a>(rng: &mut Rng, ws: &[&'a WindowLine]) -> Vec<&'a WindowLine> {
    (0..ws.len()).map(|_| ws[rng.below(ws.len())]).collect()
}

/// A bootstrap 95% interval of the rate (`b` empty) or of rate(a) − rate(b),
/// resampling windows. `None` when a side has no windows.
fn interval(s: &Signal, a: &[&WindowLine], b: &[&WindowLine]) -> Option<(f64, f64)> {
    if a.is_empty() {
        return None;
    }
    let mut rng = Rng(1298);
    let mut stats = Vec::with_capacity(BOOTSTRAP);
    for _ in 0..BOOTSTRAP {
        let ra = rate(s, &resample(&mut rng, a));
        let v = if b.is_empty() {
            ra
        } else {
            let rb = rate(s, &resample(&mut rng, b));
            ra.zip(rb).map(|(x, y)| x - y)
        };
        if let Some(v) = v {
            stats.push(v);
        }
    }
    if stats.is_empty() {
        return None;
    }
    stats.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    Some((percentile(&stats, 0.025), percentile(&stats, 0.975)))
}

fn groups(ws: &[WindowLine]) -> [Vec<&WindowLine>; 3] {
    let pick = |k: &str| ws.iter().filter(|w| w.kind == k).collect::<Vec<_>>();
    [pick("after"), pick("before"), pick("uncompacted")]
}

fn fmt(v: Option<f64>) -> String {
    v.map_or("–".into(), |x| format!("{x:.2}"))
}

fn fmt_ci(v: Option<(f64, f64)>) -> String {
    v.map_or("–".into(), |(lo, hi)| format!("[{lo:.2}, {hi:.2}]"))
}

/// The table: each signal after a compaction against both baselines, with
/// totals, rates and bootstrap 95% intervals, and the sample's size.
pub fn table(ws: &[WindowLine]) -> String {
    let [after, before, unc] = groups(ws);
    let sends = |g: &[&WindowLine]| g.iter().map(|w| w.sends).sum::<usize>();
    let chats = |g: &[&WindowLine]| g.iter().map(|w| &w.chat).collect::<HashSet<_>>().len();
    let mut out = String::new();
    out.push_str("Compaction outcomes (item 1298): after a compaction vs before it and vs chats that never compacted\n");
    for (name, g) in [
        ("after", &after),
        ("before (same chats)", &before),
        ("uncompacted (other chats)", &unc),
    ] {
        out.push_str(&format!(
            "  {name}: {} windows, {} sends, {} chats{}\n",
            g.len(),
            sends(g),
            chats(g),
            if g.len() < THIN {
                format!("  — THIN SAMPLE (under {THIN} windows): read as anecdote, not proof")
            } else {
                String::new()
            }
        ));
    }
    // Item 1298 (1247's date lesson): when each group's windows ran, so a
    // baseline from another stretch of months shows as one.
    for (name, g) in [
        ("after", &after),
        ("before", &before),
        ("uncompacted", &unc),
    ] {
        let days: Vec<_> = g.iter().filter_map(|w| w.start_at).collect();
        if let (Some(lo), Some(hi)) = (days.iter().min(), days.iter().max()) {
            out.push_str(&format!(
                "  {name} windows ran {} to {}\n",
                lo.format("%Y-%m-%d"),
                hi.format("%Y-%m-%d")
            ));
        }
    }
    let closed: BTreeMap<&str, usize> = after.iter().fold(BTreeMap::new(), |mut m, w| {
        *m.entry(w.closed_by.as_str()).or_default() += 1;
        m
    });
    out.push_str(&format!("  after-windows closed by: {closed:?}\n\n"));
    out.push_str(&format!(
        "{:<44} {:>7} {:>6} {:>7} {:>6} {:>7} {:>6}  {:<18} {:<18}\n",
        "signal",
        "after",
        "total",
        "before",
        "total",
        "uncomp",
        "total",
        "after−before 95%",
        "after−uncomp 95%"
    ));
    for s in SIGNALS {
        let tot = |g: &[&WindowLine]| g.iter().map(|w| (s.get)(w)).sum::<f64>();
        let (rb, tb, ru, tu, db, du) = if s.after_only {
            (None, None, None, None, None, None)
        } else {
            (
                rate(s, &before),
                Some(tot(&before)),
                rate(s, &unc),
                Some(tot(&unc)),
                (!before.is_empty())
                    .then(|| interval(s, &after, &before))
                    .flatten(),
                (!unc.is_empty())
                    .then(|| interval(s, &after, &unc))
                    .flatten(),
            )
        };
        out.push_str(&format!(
            "{:<44} {:>7} {:>6} {:>7} {:>6} {:>7} {:>6}  {:<18} {:<18}\n",
            s.label,
            fmt(rate(s, &after)),
            fmt(Some(tot(&after))),
            fmt(rb),
            fmt(tb),
            fmt(ru),
            fmt(tu),
            if s.after_only {
                format!("after alone {}", fmt_ci(interval(s, &after, &[])))
            } else {
                fmt_ci(db)
            },
            fmt_ci(du),
        ));
    }
    out.push_str(
        "\nRates are pooled (Σ count / Σ sends); intervals resample windows (2000 draws, fixed seed).\n\
         An interval that holds 0 shows no difference this sample can see.\n",
    );
    out
}

/// The weekly summary's numbers.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WeeklyLine {
    pub at: DateTime<Utc>,
    pub week: String,
    pub source: String,
    pub windows: BTreeMap<String, usize>,
    pub sends: BTreeMap<String, usize>,
    /// signal → group → rate; and `after-before` / `after-uncompacted` →
    /// [low, high].
    pub signals: BTreeMap<String, BTreeMap<String, Vec<f64>>>,
}

pub fn weekly_line(ws: &[WindowLine], source: &str, now: DateTime<Utc>) -> WeeklyLine {
    let [after, before, unc] = groups(ws);
    let iso = now.iso_week();
    let mut line = WeeklyLine {
        at: now,
        week: format!("{}-W{:02}", iso.year(), iso.week()),
        source: source.into(),
        windows: BTreeMap::new(),
        sends: BTreeMap::new(),
        signals: BTreeMap::new(),
    };
    for (k, g) in [
        ("after", &after),
        ("before", &before),
        ("uncompacted", &unc),
    ] {
        line.windows.insert(k.into(), g.len());
        line.sends.insert(k.into(), g.iter().map(|w| w.sends).sum());
    }
    for s in SIGNALS {
        let mut m = BTreeMap::new();
        for (k, g) in [
            ("after", &after),
            ("before", &before),
            ("uncompacted", &unc),
        ] {
            if let Some(r) = rate(s, g) {
                m.insert(k.to_string(), vec![r]);
            }
        }
        if !s.after_only {
            if let Some((lo, hi)) = (!before.is_empty())
                .then(|| interval(s, &after, &before))
                .flatten()
            {
                m.insert("after-before".into(), vec![lo, hi]);
            }
            if let Some((lo, hi)) = (!unc.is_empty())
                .then(|| interval(s, &after, &unc))
                .flatten()
            {
                m.insert("after-uncompacted".into(), vec![lo, hi]);
            }
        }
        line.signals.insert(s.name.into(), m);
    }
    line
}

/// Append the weekly line when the newest is a week old or there is none.
/// Whether one was written.
pub fn weekly_if_due(
    dir: &Path,
    ws: &[WindowLine],
    source: &str,
    now: DateTime<Utc>,
) -> std::io::Result<bool> {
    let path = dir.join(WEEKLY_FILE);
    let last = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .rev()
        .find_map(|l| serde_json::from_str::<WeeklyLine>(l).ok());
    if last.is_some_and(|l| now - l.at < Duration::days(7)) || ws.is_empty() {
        return Ok(false);
    }
    let mut text =
        serde_json::to_string(&weekly_line(ws, source, now)).map_err(std::io::Error::other)?;
    text.push('\n');
    append_to(&path, &text)?;
    Ok(true)
}

/// `nightloom compact-outcomes`: scan every chat log under `config` (the
/// backfill), record the windows not yet recorded in `dir`, write the
/// weekly line if due, and return the table. `write: false` reads only.
pub fn report(config: &Path, dir: &Path, write: bool, now: DateTime<Utc>) -> String {
    let scan = scan(config, now);
    let mut head = format!(
        "Scanned {} chat logs ({} unreadable, {} incognito/ephemeral skipped); {} chats with a compaction.\n",
        scan.logs, scan.unreadable, scan.skipped_mode, scan.compacted_chats
    );
    if write {
        match append_new(dir, &scan.windows) {
            Ok(n) => head.push_str(&format!("Recorded {n} new windows in {}.\n", OUTCOMES_FILE)),
            Err(e) => head.push_str(&format!("Could not record windows: {e}\n")),
        }
    }
    let all = merge(read_lines(dir), scan.windows);
    if write && let Ok(true) = weekly_if_due(dir, &all, "scan", now) {
        head.push_str(&format!("Wrote this week's line to {WEEKLY_FILE}.\n"));
    }
    format!("{head}\n{}", table(&all))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    const SECRET_CHAT: &str = "chat-zebra-quartz-0001";

    fn t(min: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).unwrap() + Duration::minutes(min)
    }

    fn ev(v: serde_json::Value) -> SessionEvent {
        serde_json::from_value(v).expect("event")
    }

    struct B {
        s: Session,
        clock: i64,
    }

    impl B {
        fn new() -> Self {
            Self {
                s: Session::new(),
                clock: 0,
            }
        }
        fn at(&mut self) -> String {
            self.clock += 1;
            t(self.clock).to_rfc3339()
        }
        fn send(&mut self, text: &str) -> usize {
            let at = self.at();
            self.s
                .record(ev(json!({"event":"user_message","text":text,"at":at})));
            self.s.events().len() - 1
        }
        fn reply(&mut self, text: &str, reads: &[&str]) {
            let at = self.at();
            let mut blocks = vec![json!({"type":"text","text":text})];
            for (i, r) in reads.iter().enumerate() {
                blocks.push(json!({"type":"tool_use","id":format!("t{i}"),"name":"Read","input":{"file_path":r}}));
            }
            self.s.record(ev(
                json!({"event":"assistant_message","model":"m","blocks":blocks,
                "stop_reason":null,"usage":{"input_tokens":1,"output_tokens":1},"at":at}),
            ));
        }
        fn tool_error(&mut self) {
            let at = self.at();
            self.s.record(ev(
                json!({"event":"tool_result","tool_use_id":"x","name":"Bash",
                "content":"boom /secret/path","is_error":true,"at":at}),
            ));
        }
        fn compact(&mut self, from: &str, trigger: Option<&str>) -> usize {
            let at = self.at();
            let mut mark = json!({"from_session":from,"record":"/Users/me/secret-project/record.txt","turn":"T0042"});
            if let Some(tr) = trigger {
                mark["trigger"] = json!(tr);
            }
            self.s.record(ev(
                json!({"event":"hand_off","brief":"seed with secret words",
                "context":300000,"reason":"compact","compact":mark,"at":at}),
            ));
            self.s.events().len() - 1
        }
        fn agent(&mut self, id: &str) {
            let at = self.at();
            self.s.record(ev(
                json!({"event":"agent_session","agent":"claude-code","id":id,"at":at}),
            ));
        }
        fn rewind(&mut self, to: usize) {
            let at = self.at();
            self.s.record(ev(json!({"event":"rewind","to":to,"at":at})));
        }
        fn turns(&mut self, n: usize, his: &str) {
            for _ in 0..n {
                self.send(his);
                self.reply("done", &[]);
            }
        }
    }

    #[test]
    fn a_compaction_gets_an_after_and_a_before_window_with_their_counts() {
        let mut b = B::new();
        b.agent("cli-old");
        b.send("please read the parser");
        b.reply("reading", &["/repo/src/parser.rs"]);
        b.turns(30, "next step");
        let h = b.compact("cli-old", None);
        // After: a re-read, a status question, a correction, a re-explain,
        // a tool error and a rewind.
        b.send("ok continue");
        b.reply(
            "Could you remind me which file we were in?",
            &["/repo/src/parser.rs"],
        );
        let s2 = b.send("no, the parser — I already told you");
        b.reply("right", &[]);
        b.tool_error();
        b.rewind(s2);
        b.turns(8, "next step");
        b.send("eleventh send closes the window");
        let ws = windows(&b.s, SECRET_CHAT, &Extra::default(), t(10_000));
        let after = ws.iter().find(|w| w.kind == "after").expect("after");
        assert_eq!(after.anchor, h);
        assert_eq!(after.sends, WINDOW);
        assert_eq!(after.closed_by, "ten");
        assert_eq!(after.trigger, "click");
        assert!(!after.undo);
        assert_eq!((after.reads, after.rereads), (1, 1));
        assert_eq!(after.status_questions, 1);
        assert_eq!(after.corrections, 1);
        assert_eq!(after.reexplain, 1);
        assert_eq!(after.tool_errors, 1);
        assert_eq!(after.rewinds, 1);
        assert_eq!(after.rounds, 10);
        // "no, the parser — I already told you" is 2x+ the median "next step".
        assert_eq!(after.long_sends, 1);
        assert_eq!(after.tool_calls, 1);
        let before = ws.iter().find(|w| w.kind == "before").expect("before");
        assert_eq!(before.sends, WINDOW);
        assert_eq!(before.rereads + before.corrections + before.tool_errors, 0);
        // His sends 11–20 before: equal-length sends, ratio 1 each... except
        // the median was taken over sends before the window, all the same.
        assert!((before.len_ratio_sum - WINDOW as f64).abs() < 1e-9);
        assert!(ws.iter().all(|w| w.kind != "uncompacted"));
    }

    #[test]
    fn an_undo_closes_the_after_window_early_and_counts() {
        let mut b = B::new();
        b.agent("cli-old");
        b.turns(25, "work");
        b.compact("cli-old", Some("auto-cold"));
        b.turns(2, "hmm");
        b.agent("cli-old"); // Continue from the full chat instead
        b.turns(5, "back on the full chat");
        let ws = windows(&b.s, "c", &Extra::default(), t(100));
        let after = ws.iter().find(|w| w.kind == "after").unwrap();
        assert!(after.undo);
        assert_eq!(after.closed_by, "undo");
        assert_eq!(after.sends, 2);
        assert_eq!(after.trigger, "auto-cold");
    }

    #[test]
    fn an_open_after_window_waits_until_idle() {
        let mut b = B::new();
        b.agent("cli-old");
        b.turns(3, "x");
        b.compact("cli-old", None);
        b.turns(4, "y");
        let open = windows(&b.s, "c", &Extra::default(), t(b.clock + 60));
        assert!(open.iter().all(|w| w.kind != "after"));
        let idle = windows(&b.s, "c", &Extra::default(), t(b.clock + 60 * 25));
        let a = idle.iter().find(|w| w.kind == "after").unwrap();
        assert_eq!((a.closed_by.as_str(), a.sends), ("idle", 4));
        // Too few sends before it for a baseline.
        assert!(idle.iter().all(|w| w.kind != "before"));
    }

    #[test]
    fn an_uncompacted_chat_gives_at_most_three_windows_past_its_opening() {
        let mut b = B::new();
        b.turns(9, "short");
        let ws = windows(&b.s, "c", &Extra::default(), t(1));
        assert!(ws.is_empty());
        let mut b = B::new();
        b.turns(80, "short");
        let ws = windows(&b.s, "c", &Extra::default(), t(1));
        assert_eq!(ws.len(), UNCOMPACTED_PER_CHAT);
        assert!(
            ws.iter()
                .all(|w| w.kind == "uncompacted" && w.sends == WINDOW)
        );
        // Edit-and-send forks cut inside the first window count there.
        let first = ws[0].anchor;
        let extra = Extra {
            fork_cuts: vec![first, first + 2],
        };
        let ws = windows(&b.s, "c", &extra, t(1));
        assert_eq!(ws[0].edit_resends, 2);
        assert_eq!(ws[1].edit_resends, 0);
    }

    #[test]
    fn an_incognito_chat_has_no_windows() {
        // A normal chat's log, rewritten with an incognito creation line.
        let mut b = B::new();
        b.turns(40, "x");
        let mut events: Vec<serde_json::Value> =
            b.s.events()
                .iter()
                .map(|e| serde_json::to_value(e).unwrap())
                .collect();
        events[0]["mode"] = json!("incognito");
        let dir = std::env::temp_dir().join(format!("nl-1298-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.jsonl");
        std::fs::write(
            &p,
            events
                .iter()
                .map(|e| e.to_string() + "\n")
                .collect::<String>(),
        )
        .unwrap();
        let loaded = Session::load(&p).unwrap();
        assert_eq!(loaded.mode(), ChatMode::Incognito);
        assert!(windows(&loaded, "c", &Extra::default(), t(1)).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The privacy guarantee: nothing from his messages, the replies, the
    /// paths, the brief or the chat id reaches the record or the weekly line.
    #[test]
    fn the_record_holds_no_string_from_the_chat() {
        let words = [
            "zebra",
            "quartz",
            "parser",
            "secret",
            "/repo",
            "/Users",
            "record.txt",
            "cli-old",
            SECRET_CHAT,
            "remind",
            "told you",
        ];
        let mut b = B::new();
        b.agent("cli-old");
        b.send("zebra quartz please read /repo/src/parser.rs");
        b.reply("reading secret", &["/repo/src/parser.rs"]);
        b.turns(25, "zebra quartz secret words again and again");
        b.compact("cli-old", None);
        b.send("I told you zebra");
        b.reply(
            "Could you remind me about quartz?",
            &["/repo/src/parser.rs"],
        );
        b.tool_error();
        b.turns(10, "zebra quartz secret");
        let ws = windows(&b.s, SECRET_CHAT, &Extra::default(), t(99_999));
        assert!(ws.iter().any(|w| w.kind == "after" && w.rereads == 1));
        let dir = std::env::temp_dir().join(format!("nl-1298-{}", uuid::Uuid::new_v4()));
        append_new(&dir, &ws).unwrap();
        weekly_if_due(&dir, &ws, "scan", t(99_999)).unwrap();
        for f in [OUTCOMES_FILE, WEEKLY_FILE] {
            let text = std::fs::read_to_string(dir.join(f)).unwrap();
            assert!(!text.is_empty());
            for w in words {
                assert!(!text.contains(w), "{f} holds {w:?}");
            }
        }
        // Every string field is a fixed label, a hash or a time.
        for w in &ws {
            assert_eq!(w.chat.len(), 16);
            assert!(w.chat.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(["after", "before", "uncompacted"].contains(&w.kind.as_str()));
            assert!(["ten", "undo", "handoff", "idle"].contains(&w.closed_by.as_str()));
            assert!(["click", "auto-cold", "fly", ""].contains(&w.trigger.as_str()));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn appending_twice_adds_nothing_new_and_merge_prefers_the_logs() {
        let mut b = B::new();
        b.turns(40, "x");
        let ws = windows(&b.s, "c", &Extra::default(), t(1));
        let dir = std::env::temp_dir().join(format!("nl-1298-{}", uuid::Uuid::new_v4()));
        assert_eq!(append_new(&dir, &ws).unwrap(), ws.len());
        assert_eq!(append_new(&dir, &ws).unwrap(), 0);
        let mut gone = ws[0].clone();
        gone.chat = chat_hash("deleted-chat");
        let merged = merge(vec![ws[0].clone(), gone.clone()], ws.clone());
        assert_eq!(merged.len(), ws.len() + 1);
        assert!(merged.contains(&gone));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_table_shows_rates_intervals_and_a_thin_sample() {
        let mk = |kind: &str, chat: &str, rewinds: usize| WindowLine {
            v: VERSION,
            chat: chat_hash(chat),
            kind: kind.into(),
            sends: 10,
            rewinds,
            rounds: 20,
            len_ratio_sum: 10.0,
            closed_by: "ten".into(),
            ..Default::default()
        };
        let ws: Vec<WindowLine> = (0..5)
            .map(|i| mk("after", &format!("a{i}"), 2))
            .chain((0..5).map(|i| mk("before", &format!("a{i}"), 0)))
            .collect();
        let out = table(&ws);
        assert!(out.contains("THIN SAMPLE"));
        assert!(out.contains("after: 5 windows, 50 sends, 5 chats"));
        let line = out
            .lines()
            .find(|l| l.starts_with("Rewinds per 10 sends"))
            .unwrap();
        // 2 per 10 after, 0 before, difference exactly 2 in every resample.
        assert!(line.contains("2.00"), "{line}");
        assert!(line.contains("[2.00, 2.00]"), "{line}");
        let w = weekly_line(&ws, "scan", t(0));
        assert_eq!(w.windows["after"], 5);
        assert_eq!(w.signals["rewinds"]["after-before"], vec![2.0, 2.0]);
        assert_eq!(w.signals["rounds"]["after"], vec![2.0]);
    }

    #[test]
    fn the_weekly_line_waits_a_week() {
        let dir = std::env::temp_dir().join(format!("nl-1298-{}", uuid::Uuid::new_v4()));
        let ws = vec![WindowLine {
            kind: "after".into(),
            sends: 3,
            ..Default::default()
        }];
        assert!(weekly_if_due(&dir, &ws, "scan", t(0)).unwrap());
        assert!(!weekly_if_due(&dir, &ws, "scan", t(60 * 24 * 6)).unwrap());
        assert!(weekly_if_due(&dir, &ws, "scan", t(60 * 24 * 7)).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fork_s_copied_prefix_is_not_counted_again() {
        let mut b = B::new();
        b.turns(40, "x");
        // A fork: its creation line is newer than the events it copied.
        let mut events: Vec<serde_json::Value> =
            b.s.events()
                .iter()
                .map(|e| serde_json::to_value(e).unwrap())
                .collect();
        events[0]["at"] = json!(t(10_000).to_rfc3339());
        events[0]["forked_from"] = json!({"session":"parent","index":81});
        let dir = std::env::temp_dir().join(format!("nl-1298-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("f.jsonl");
        std::fs::write(
            &p,
            events
                .iter()
                .map(|e| e.to_string() + "\n")
                .collect::<String>(),
        )
        .unwrap();
        let fork = Session::load(&p).unwrap();
        assert_eq!(fork_prefix(&fork), fork.events().len());
        assert!(windows(&fork, "f", &Extra::default(), t(1)).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_regexes_catch_what_they_name() {
        assert!(is_reexplain("ok so where were we", &[]));
        assert!(is_reexplain("We already did this", &[]));
        assert!(is_reexplain("as I said, the cache", &[]));
        assert!(!is_reexplain("let's do the next step", &[]));
        assert!(is_status_question(
            "Can you remind me which file you meant?"
        ));
        assert!(is_status_question(
            "I don't have the earlier context for this."
        ));
        assert!(!is_status_question("Done. Want me to run the tests?"));
        // A resumption after a cut, with an unrelated question beside it, is no status question.
        assert!(!is_status_question(
            "Picking up where we left off. Want me to run the tests?"
        ));
        assert!(is_status_question(
            "Done. Where did we leave off with the parser?"
        ));
        assert!(is_status_question(
            "Ok. Which file did you mean, parser.rs?"
        ));
    }
}
