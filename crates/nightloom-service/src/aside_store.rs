//! An aside's records on disk, beside its chat (items 1057 and 1044,
//! 2026-12-01).
//!
//! Both files live in the chat's folder, `<log dir>/ask/<log stem>/`
//! ([`crate::cache_miss::ask_dir_of`]), where its keep-warm pings and
//! prefix prints already are:
//!
//! - [`REQUESTS_FILE`] (item 1057, his "saving more data in general seems
//!   preferred in case it's ever used"): one line per aside request — when,
//!   which model, its tokens (input, cache read, cache write, output, the
//!   first round's read and write), the thinking the API dropped when the
//!   CLI reported it, and a hash of the request's prefix parts. Appended,
//!   never rewritten. Until 1057 an aside's usage lived only in the
//!   window's localStorage, summed over its rounds.
//! - [`ASIDES_FILE`] (item 1044): the chat's aside threads in the window's
//!   own stored form (`asides.ts` `storedAsideOf`, the past ones as
//!   `asideHistory.ts` keeps them) — opaque here, written whole by the
//!   window, so the away server (which mirrors the folder with the chat,
//!   `sync::Layout::allowed`) can list them to the phone. One writer: the
//!   Mac's window. The away server never writes a mirrored copy.
//!
//! Both are best-effort for the caller: a failure is logged, never the
//! aside's error.
//!
//! Item 1044, phase 2 (2026-12-01) — an aside asked on the away server.
//! One writer per file, so two more files, never the two above:
//!
//! - `<home>/sync/asides/<chat>.json` on the server ([`away_path`]): the
//!   threads asked there ([`AwayDoc`]), each thread under a key, each
//!   exchange under an id. Written only by the server.
//! - [`AWAY_FILE`] beside the chat on the Mac: the server's exchanges as
//!   the Mac's pull brought them down, merged by exchange id
//!   ([`merge_away`]) — a second pull adds nothing. Written only by the
//!   pull. The window folds it into its own threads and names the ids it
//!   has taken in [`ASIDES_FILE`] (`awaySeen`, and `awayId` on each
//!   exchange), so the server stops listing its own copy of an exchange
//!   the Mac's doc already tells ([`open_view`]).

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

/// `<ask dir>/aside-requests.jsonl`.
pub const REQUESTS_FILE: &str = "aside-requests.jsonl";
/// `<ask dir>/asides.json`.
pub const ASIDES_FILE: &str = "asides.json";
/// The stored doc's shape version.
pub const ASIDES_VERSION: u64 = 1;

/// One aside request's record (item 1057).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RequestRecord {
    /// When the request went out, unix ms.
    pub at_ms: i64,
    /// How long it ran, ms.
    #[serde(default)]
    pub took_ms: i64,
    /// The window's exchange number (per launch).
    #[serde(default)]
    pub seq: u64,
    /// The model the CLI resolved, and his pick in the aside (absent: the chat's).
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub picked_model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    /// Whether it ran on the chat's own model (item 949's resolver).
    #[serde(default)]
    pub same_model: bool,
    /// Summed over the answer's rounds, input counted inclusively (fresh
    /// input plus both cache counts), as the window's figures are.
    pub input_tokens: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output_tokens: u64,
    /// The first round's own read and write (the cold-or-warm test reads
    /// these: a later round reads back what the first one wrote).
    #[serde(default)]
    pub first_read: Option<u64>,
    #[serde(default)]
    pub first_write: Option<u64>,
    #[serde(default)]
    pub first_input: Option<u64>,
    /// The newest round's prompt plus output: the context the next
    /// follow-up carries.
    #[serde(default)]
    pub context_tokens: Option<u64>,
    #[serde(default)]
    pub rounds: Option<u32>,
    /// Thinking blocks the API dropped before the request ran, when the CLI
    /// reported its `input_transformations`; `None`: not reported.
    #[serde(default)]
    pub thinking_dropped: Option<u32>,
    /// FNV-1a of the request's prefix print ([`prefix_hash`]), and the print
    /// itself (part name → hash; the parts' texts are in the prints folder).
    #[serde(default)]
    pub prefix_hash: Option<String>,
    #[serde(default)]
    pub prefix: BTreeMap<String, String>,
    #[serde(default)]
    pub cost_usd: Option<f64>,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default)]
    pub cancelled: bool,
    /// Items 1265 + 1266 (his ask 2026-12-14, "actual numbers on … one
    /// version versus the other"): how the request ran — `legacy` (an
    /// unsaved fork of the chat's newest point, the thread as text),
    /// `pinned` (the thread's own session, or its first question forked
    /// where it branched), `pinned_updates` (pinned, main-chat updates
    /// added to this message), `refork` (its session was gone: re-made
    /// where it branched). Absent on records before 1265: legacy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// A pinned request's counterfactual: what the legacy fork would have
    /// paid for the same question ([`crate::agent::aside_pin::legacy_estimate`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_est_usd: Option<f64>,
    /// The figures that estimate rests on: the main chat's newest context
    /// at the time, the stem the thread branched from, and how many main
    /// replies he added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates: Option<u32>,
}

impl RequestRecord {
    /// The record's mode, `legacy` when it predates 1265.
    pub fn mode(&self) -> &str {
        self.mode.as_deref().unwrap_or("legacy")
    }
}

/// One mode's totals in [`CostSummary`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModeTotals {
    pub requests: u64,
    pub cost_usd: f64,
    /// Summed over the pinned requests that carry an estimate.
    pub legacy_est_usd: f64,
    pub cache_read: u64,
    pub cache_write: u64,
}

/// Pinned against legacy (his ask 2026-12-14): totals per mode over every
/// record, and over the newest `last` pinned requests what they cost
/// against what the legacy fork would have.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CostSummary {
    pub modes: BTreeMap<String, ModeTotals>,
    pub last: usize,
    pub last_pinned_cost_usd: f64,
    pub last_legacy_est_usd: f64,
    /// How many of the last `last` pinned requests had an estimate.
    pub last_estimated: usize,
}

/// [`CostSummary`] over `records` (oldest first); errors and cancels count.
pub fn cost_summary(records: &[RequestRecord], last: usize) -> CostSummary {
    let mut out = CostSummary {
        last,
        ..CostSummary::default()
    };
    for r in records {
        let m = out.modes.entry(r.mode().to_string()).or_default();
        m.requests += 1;
        m.cost_usd += r.cost_usd.unwrap_or(0.0);
        m.legacy_est_usd += r.legacy_est_usd.unwrap_or(0.0);
        m.cache_read += r.cache_read;
        m.cache_write += r.cache_write;
    }
    for r in records
        .iter()
        .rev()
        .filter(|r| r.mode() != "legacy" && r.legacy_est_usd.is_some())
        .take(last)
    {
        out.last_pinned_cost_usd += r.cost_usd.unwrap_or(0.0);
        out.last_legacy_est_usd += r.legacy_est_usd.unwrap_or(0.0);
        out.last_estimated += 1;
    }
    out
}

/// One hash over a whole print, stable across builds: `name=hash` lines in
/// name order.
pub fn prefix_hash(print: &BTreeMap<String, String>) -> String {
    let joined: String = print.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    crate::cache_miss::fnv64(&joined)
}

/// Append one record to the chat's [`REQUESTS_FILE`].
pub fn append_request(dir: &Path, rec: &RequestRecord) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let line = serde_json::to_string(rec).map_err(std::io::Error::other)?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(REQUESTS_FILE))?;
    writeln!(f, "{line}")
}

/// [`append_request`], a failure logged and dropped.
pub fn append_request_quiet(dir: &Path, rec: &RequestRecord) {
    if let Err(e) = append_request(dir, rec) {
        eprintln!(
            "aside: request record not written in {}: {e}",
            dir.display()
        );
    }
}

/// The chat's records, oldest first; unreadable lines skipped.
pub fn read_requests(dir: &Path) -> Vec<RequestRecord> {
    let Ok(f) = std::fs::File::open(dir.join(REQUESTS_FILE)) else {
        return Vec::new();
    };
    std::io::BufReader::new(f)
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_str(&l).ok())
        .collect()
}

/// Write the chat's threads whole: to a temporary file, then renamed over
/// the old one, so a crash mid-write never leaves half a file. A doc that
/// is not an object with `open` and `past` lists is refused.
pub fn write_asides(dir: &Path, doc: &serde_json::Value) -> Result<(), String> {
    check_doc(doc)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("could not make {}: {e}", dir.display()))?;
    let raw = serde_json::to_vec(doc).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(".{ASIDES_FILE}.tmp"));
    std::fs::write(&tmp, &raw).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, dir.join(ASIDES_FILE))
        .map_err(|e| format!("could not keep {}: {e}", dir.display()))
}

/// The chat's stored threads, or `None` when it has none on disk (or the
/// file does not parse — the window's copy then stands).
pub fn read_asides(dir: &Path) -> Option<serde_json::Value> {
    let raw = std::fs::read(dir.join(ASIDES_FILE)).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    check_doc(&v).ok()?;
    Some(v)
}

fn check_doc(doc: &serde_json::Value) -> Result<(), String> {
    let ok = doc.get("open").is_some_and(|v| v.is_array())
        && doc.get("past").is_some_and(|v| v.is_array());
    if ok {
        Ok(())
    } else {
        Err("an aside store needs `open` and `past` lists".into())
    }
}

/// The phone's rows (`AsideRow` in `remoteHandlers.ts`, `GET
/// /api/chats/{id}/asides`) from a stored doc, newest last: the closed
/// threads (by when they closed), then the open ones. An open thread's
/// number is its place, from 1 — the window's ids are per launch and are
/// not stored.
pub fn rows(doc: &serde_json::Value) -> Vec<serde_json::Value> {
    rows_with_away(Some(doc), &AwayDoc::default(), &Default::default())
}

fn str_of(v: Option<&serde_json::Value>) -> Option<String> {
    v.and_then(serde_json::Value::as_str).map(str::to_string)
}

fn turns_of(t: &serde_json::Value) -> Vec<&serde_json::Value> {
    t.get("turns")
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default()
}

/// [`rows`] with the away server's own exchanges folded in (item 1044,
/// phase 2): the Mac's closed threads, then the open ones as
/// [`open_view`] merges them. `live` is the exchanges answering now, by
/// exchange id, with the number their `aside-event`s carry.
pub fn rows_with_away(
    mac: Option<&serde_json::Value>,
    away: &AwayDoc,
    live: &std::collections::HashMap<String, u64>,
) -> Vec<serde_json::Value> {
    use serde_json::{Value, json};
    let mut out = Vec::new();
    let mut past: Vec<&Value> = mac
        .and_then(|d| d.get("past"))
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    past.sort_by_key(|p| p.get("closedAt").and_then(Value::as_i64).unwrap_or(0));
    for p in past {
        let Some(thread) = p.get("thread") else {
            continue;
        };
        let at = p
            .get("closedAt")
            .and_then(Value::as_i64)
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        for t in turns_of(thread) {
            out.push(json!({
                "thread": null,
                "key": str_of(p.get("key")),
                "open": false,
                "name": str_of(thread.get("name")),
                "quote": str_of(thread.get("quote").and_then(|q| q.get("text"))),
                "seq": null,
                "question": str_of(t.get("question")).unwrap_or_default(),
                "answer": str_of(t.get("answer")).unwrap_or_default(),
                "error": str_of(t.get("error")),
                "cancelled": t.get("cancelled").and_then(Value::as_bool).unwrap_or(false),
                "asking": false,
                "at": at,
                // Item 1201: its thinking and calls, for the phone's rows.
                "segs": t.get("segs").filter(|v| v.is_array()),
                // Item 1320: cut off before its result, and why.
                "cut_off": str_of(t.get("cutOff")),
            }));
        }
    }
    for thread in open_view(mac, away) {
        for t in thread.turns.iter().filter(|t| t.listed) {
            let seq = t.away_id.as_ref().and_then(|id| live.get(id)).copied();
            let asking = t.asking && seq.is_some();
            out.push(json!({
                "thread": thread.number,
                "key": null,
                "open": true,
                "name": thread.name,
                "quote": thread.quote.as_ref().and_then(|q| str_of(q.get("text"))),
                "seq": seq,
                "question": t.question,
                "answer": t.answer,
                "error": t.error,
                // An exchange left asking by a server that has since
                // restarted reads as stopped, with what had arrived.
                "cancelled": t.cancelled || (t.asking && !asking),
                "asking": asking,
                "at": null,
                "segs": t.segs,
                "cut_off": t.cut_off,
            }));
        }
    }
    out
}

/// Item 1317: the phone's limit card (`PhoneAsideLimit` in `asidePhone.ts`)
/// from a limit pause the Mac stored on an exchange (`asides.ts`
/// `LimitPause`: ms times). `resume_at` is null: the Mac's own continuation
/// is the Mac's, and this server does not hold it. `None` when malformed.
pub fn mac_limit_card(chat: &str, limit: &serde_json::Value) -> Option<serde_json::Value> {
    use serde_json::{Value, json};
    let text = limit.get("text").and_then(Value::as_str)?;
    let secs = |k: &str| {
        limit
            .get(k)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v / 1000.0).floor() as i64)
    };
    let list = |k: &str| {
        limit
            .get(k)
            .filter(|v| v.is_array())
            .cloned()
            .unwrap_or_else(|| json!([]))
    };
    Some(json!({
        "chat": limit.get("session").and_then(Value::as_str).unwrap_or(chat),
        "resets_at": secs("resetsAtMs"),
        "window": limit.get("window").and_then(Value::as_str),
        "text": text,
        "resume_at": null,
        "paused_at": secs("hitAtMs"),
        "subagents": list("subagents"),
        "agents": list("agents"),
    }))
}

/// Item 1317: the limit card on each open thread's last exchange the usage
/// limit stopped, as the Mac's rows carry it (`remoteHandlers.ts`
/// `asideRows`, full review should-fix 2) — so a phone reload on this
/// server shows the card, not a bare stopped answer. `away_card` is this
/// server's own continuation for a thread (by its key), when the limit
/// stopped an exchange asked here; else the Mac's stored pause on the
/// thread's last exchange, when that exchange is the Mac's. Nothing for an
/// exchange still answering or one he stopped.
pub fn attach_limit_cards(
    rows: &mut [serde_json::Value],
    mac: Option<&serde_json::Value>,
    view: &[ViewThread],
    chat: &str,
    away_card: impl Fn(&str) -> Option<serde_json::Value>,
) {
    use serde_json::Value;
    let mac_open: Vec<&Value> = mac
        .and_then(|d| d.get("open"))
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    for thread in view {
        let Some(last) = thread.turns.last() else {
            continue;
        };
        if last.asking || last.cancelled || !last.listed {
            continue;
        }
        let from_away = thread.away_key.as_deref().and_then(&away_card);
        let card = from_away.or_else(|| {
            let uid = thread.mac_uid.as_deref()?;
            let t = mac_open
                .iter()
                .find(|t| t.get("uid").and_then(Value::as_str) == Some(uid))?;
            let turns = turns_of(t);
            // Only when the thread's last exchange is the Mac's own.
            if turns.len() != thread.turns.len() {
                return None;
            }
            let limit = turns.last()?.get("limit").filter(|l| l.is_object())?;
            mac_limit_card(chat, limit)
        });
        let Some(card) = card else {
            continue;
        };
        let n = Value::from(thread.number);
        if let Some(row) = rows.iter_mut().rev().find(|r| {
            r.get("open").and_then(Value::as_bool) == Some(true) && r.get("thread") == Some(&n)
        }) && let Some(obj) = row.as_object_mut()
        {
            obj.insert("limit".into(), card);
        }
    }
}

// ---- Item 1044, phase 2: the away server's own threads ----

/// `<chat ask dir>/away-asides.json` on the Mac: the away server's
/// exchanges, as the pull brought them down.
pub const AWAY_FILE: &str = "away-asides.json";
/// [`AwayDoc`]'s shape version.
pub const AWAY_VERSION: u64 = 1;
/// The words sent for a question that was attachments alone
/// (`asides.svelte.ts` `ATTACHMENTS_ONLY`).
pub const ATTACHMENTS_ONLY: &str = "(The user sent only the attachments above.)";

/// The threads asked of one chat on the away server.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AwayDoc {
    #[serde(default)]
    pub v: u64,
    /// The chat's id (its log's file stem).
    #[serde(default)]
    pub chat: String,
    #[serde(default)]
    pub threads: Vec<AwayThread>,
    /// On the Mac's copy only: the hash of the server's doc this one last
    /// took in, so an unchanged doc is not fetched again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulled_sha256: Option<String>,
}

/// One thread asked on the away server.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AwayThread {
    /// The thread's stable name, made on the server.
    pub key: String,
    /// The Mac's open thread it continues (that thread's `uid`), when the
    /// phone followed up a thread the Mac had sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues: Option<String>,
    /// The passage and the name of the thread it continues, as the Mac
    /// stored them, so a copy that cannot be attached still reads whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub created_ms: i64,
    #[serde(default)]
    pub turns: Vec<AwayTurn>,
    /// Item 1265: the thread's own Claude Code session on this host and
    /// where it branched (the Mac's `Aside.cli`, in its names). Absent on
    /// a thread from before 1265, or one not answered yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli: Option<AwayCli>,
}

/// Item 1265 (his decision 2026-12-14): a pinned thread's session on the
/// away server — its own, saved by the CLI there; the session and message
/// it branched at (for a re-fork when its own is gone); the main chat's
/// context at the branch; and `sync`, how many finished main-chat replies
/// it holds (at the branch, or the last "add main chat updates").
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AwayCli {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<u64>,
}

impl AwayCli {
    /// The Mac's `cli` on one of its stored threads (`asides.ts`), read
    /// leniently: `None` when it has none or names nothing.
    pub fn of_mac(thread: Option<&serde_json::Value>) -> Option<AwayCli> {
        let cli = thread?.get("cli")?;
        let c: AwayCli = serde_json::from_value(cli.clone()).ok()?;
        (c != AwayCli::default()).then_some(c)
    }
}

/// Item 1265: one finished main-chat turn, as an update reads it — his
/// message and the reply's final words (no calls, no thinking).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainTurn {
    pub user: String,
    pub reply: String,
}

/// The chat's finished turns, oldest first, as they read now (rewound
/// ones out): each live message he sent that a reply followed, with the
/// last of that turn's replies that has words. A turn still running (his
/// message, no reply yet) is not counted.
pub fn main_turns(session: &nightloom_core::Session) -> Vec<MainTurn> {
    use nightloom_core::SessionEvent;
    let mut out = Vec::new();
    let mut open: Option<(String, Option<String>, bool)> = None;
    let mut close = |open: &mut Option<(String, Option<String>, bool)>| {
        if let Some((user, reply, replied)) = open.take()
            && replied
        {
            out.push(MainTurn {
                user,
                reply: reply.unwrap_or_default(),
            });
        }
    };
    for (i, e) in session.live_events() {
        match e {
            SessionEvent::UserMessage {
                text,
                images,
                documents,
                ..
            } => {
                close(&mut open);
                // His words, or what the message carried (`asideUpdates.ts` `userWords`).
                let n = images.len() + documents.len();
                let words = if !text.trim().is_empty() || n == 0 {
                    text.clone()
                } else {
                    format!(
                        "(sent {n} attachment{}, no text)",
                        if n == 1 { "" } else { "s" }
                    )
                };
                open = Some((words, None, false));
            }
            SessionEvent::AssistantMessage { .. } => {
                if let Some((_, reply, replied)) = open.as_mut() {
                    *replied = true;
                    if let Some(t) = session.reply_text(i).filter(|t| !t.trim().is_empty()) {
                        *reply = Some(t);
                    }
                }
            }
            _ => {}
        }
    }
    close(&mut open);
    out
}

/// The main chat's newest prompt context (the window's `lastPrompt`): the
/// newest live reply's input tokens; 0 with none.
pub fn main_prompt_tokens(session: &nightloom_core::Session) -> u64 {
    use nightloom_core::SessionEvent;
    session
        .live_events()
        .into_iter()
        .rev()
        .find_map(|(_, e)| match e {
            SessionEvent::AssistantMessage { usage, .. } => Some(usage.input_tokens),
            _ => None,
        })
        .unwrap_or(0)
}

/// Item 1265: the labelled block of main-chat replies after `sync` (the
/// thread's count), inserted before his words when he ticks "add main
/// chat updates" — the window's `asideUpdates.ts` `updatesBlock`, line for
/// line: `Meanwhile in the main chat — replies 11–15:`, then each turn in
/// order (`[Main chat, reply 11]`, his message, the reply), then the
/// closing line. `None` when there is nothing new (a rewound main reads as
/// nothing new). The count is how many replies it carries.
pub fn updates_block(turns: &[MainTurn], sync: u64) -> Option<(String, u32)> {
    let from = usize::try_from(sync).unwrap_or(usize::MAX);
    let new = turns.get(from..).filter(|n| !n.is_empty())?;
    let first = from + 1;
    let last = from + new.len();
    let label = if new.len() == 1 {
        format!("reply {first}")
    } else {
        format!("replies {first}–{last}")
    };
    let body: Vec<String> = new
        .iter()
        .enumerate()
        .map(|(k, t)| {
            let user = t.user.trim();
            let reply = t.reply.trim();
            format!(
                "[Main chat, reply {}]\nThe user wrote:\n{}\n\nThe reply:\n{}",
                first + k,
                if user.is_empty() {
                    "(empty message)"
                } else {
                    user
                },
                if reply.is_empty() {
                    "(no text — tool calls only)"
                } else {
                    reply
                },
            )
        })
        .collect();
    Some((
        format!(
            "Meanwhile in the main chat — {label}:\n\n{}\n\n(End of the main chat's updates. The user's message in this aside follows.)",
            body.join("\n\n")
        ),
        new.len() as u32,
    ))
}

/// The tokens an updates block adds, roughly (four characters a token).
pub fn rough_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(4)
}

/// His words with the updates block before them (item 1265).
pub fn with_updates(block: Option<&str>, words: &str) -> String {
    match block {
        Some(b) => format!("{b}\n\n{words}"),
        None => words.to_string(),
    }
}

/// One exchange. The field names are the window's stored turn's
/// (`asides.ts` `StoredTurn`), so the window reads one as its own.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AwayTurn {
    pub id: String,
    pub question: String,
    #[serde(default)]
    pub answer: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub cancelled: bool,
    /// Item 1320: its stream ended before its result, and why (the
    /// window's stored `cutOff`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_off: Option<String>,
    /// Answering now: the id of the server process that runs it
    /// ([`boot_id`]). One left by a process that has since ended reads as
    /// stopped ([`AwayTurn::is_asking`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asking: Option<String>,
    /// When the answer ended (ISO), and how long it took.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<AwayUsage>,
    /// What the answer itself cost (the CLI's estimate), and the context
    /// it left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u64>,
    /// The first round's cache read and write. (Not the window's `readAt`
    /// / `roundRead`: this read was of the server's cache, and must not
    /// paint the Mac's chat warm.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_read: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_write: Option<u64>,
    /// Item 1201: the answer's thinking and calls in the window's stored
    /// shape ([`SegsBuilder`]); absent on a text-only answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segs: Option<Vec<serde_json::Value>>,
}

/// An answer's tokens, in the window's own names.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AwayUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
}

/// This process's id, for [`AwayTurn::asking`].
pub fn boot_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| uuid::Uuid::new_v4().simple().to_string())
}

impl AwayTurn {
    /// Whether this process is answering it now.
    pub fn is_asking(&self) -> bool {
        self.asking.as_deref() == Some(boot_id())
    }

    /// Whether it has ended — answered, failed or stopped — and so may go
    /// down to the Mac.
    pub fn ended(&self) -> bool {
        !self.is_asking()
    }
}

impl AwayDoc {
    pub fn new(chat: &str) -> Self {
        Self {
            v: AWAY_VERSION,
            chat: chat.to_string(),
            ..Self::default()
        }
    }

    /// The doc as the Mac may take it: ended exchanges only (one left
    /// asking by a dead process as stopped), threads with none left out.
    pub fn ended(&self) -> AwayDoc {
        let threads = self
            .threads
            .iter()
            .map(|t| AwayThread {
                turns: t
                    .turns
                    .iter()
                    .filter(|x| x.ended())
                    .cloned()
                    .map(|mut x| {
                        if x.asking.take().is_some() {
                            x.cancelled = true;
                        }
                        x
                    })
                    .collect(),
                ..t.clone()
            })
            .filter(|t| !t.turns.is_empty())
            .collect();
        AwayDoc {
            v: AWAY_VERSION,
            chat: self.chat.clone(),
            threads,
            pulled_sha256: None,
        }
    }

    pub fn turn_count(&self) -> usize {
        self.threads.iter().map(|t| t.turns.len()).sum()
    }

    fn has_turn(&self, id: &str) -> bool {
        self.threads
            .iter()
            .any(|t| t.turns.iter().any(|x| x.id == id))
    }
}

/// `<state>/asides`: the away server's own threads, one file per chat
/// (`state` is `sync::Layout::state`).
pub fn away_dir(state: &Path) -> std::path::PathBuf {
    state.join("asides")
}

/// `<state>/asides/<chat>.json`.
pub fn away_path(state: &Path, chat: &str) -> std::path::PathBuf {
    away_dir(state).join(format!("{chat}.json"))
}

/// The doc at `path`; an empty one for `chat` when there is none (or it
/// does not parse).
pub fn read_away(path: &Path, chat: &str) -> AwayDoc {
    std::fs::read(path)
        .ok()
        .and_then(|raw| serde_json::from_slice::<AwayDoc>(&raw).ok())
        .map(|mut d| {
            if d.chat.is_empty() {
                d.chat = chat.to_string();
            }
            d
        })
        .unwrap_or_else(|| AwayDoc::new(chat))
}

/// Write the doc whole: a temporary file beside it, then a rename.
pub fn write_away(path: &Path, doc: &AwayDoc) -> Result<(), String> {
    let dir = path
        .parent()
        .ok_or_else(|| "an aside file with no folder".to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("could not make {}: {e}", dir.display()))?;
    let raw = serde_json::to_vec(doc).map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp, &raw).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("could not keep {}: {e}", path.display())
    })
}

/// Take `from`'s ended exchanges into `into`, by exchange id: one `into`
/// already holds (in any thread) is left as it is, a new one is appended
/// to its thread (made when missing). Returns how many were added — none
/// the second time. Nothing in `into` is ever removed or rewritten.
pub fn merge_away(into: &mut AwayDoc, from: &AwayDoc) -> usize {
    let mut added = 0;
    for thread in &from.threads {
        for turn in thread.turns.iter().filter(|t| t.ended()) {
            if turn.id.is_empty() || into.has_turn(&turn.id) {
                continue;
            }
            let mut turn = turn.clone();
            if turn.asking.take().is_some() {
                turn.cancelled = true;
            }
            match into.threads.iter_mut().find(|t| t.key == thread.key) {
                Some(t) => t.turns.push(turn),
                None => into.threads.push(AwayThread {
                    turns: vec![turn],
                    ..thread.clone()
                }),
            }
            added += 1;
        }
    }
    added
}

/// One open thread as the phone on the away server sees it: the Mac's (as
/// its mirrored doc tells it) with the server's own exchanges after.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewThread {
    /// Its place among the open threads, from 1: the Mac's first (a draft
    /// keeps its number and is not listed), then the server's own.
    pub number: u64,
    /// The Mac's name for it (`uid`), and the server's (`key`).
    pub mac_uid: Option<String>,
    pub away_key: Option<String>,
    pub quote: Option<serde_json::Value>,
    pub name: Option<String>,
    pub turns: Vec<ViewTurn>,
    /// Item 1220: an aside asked from inside another aside on the Mac —
    /// the asides it branches from (`asides.ts` `parent`), carried first
    /// by every question asked in it ([`thread_question_text`]).
    pub parent: Option<serde_json::Value>,
    /// Item 1265: the Mac's pin of it (`cli`), when the Mac pinned it.
    pub mac_cli: Option<AwayCli>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViewTurn {
    pub question: String,
    pub answer: String,
    pub error: Option<String>,
    pub cancelled: bool,
    pub asking: bool,
    /// The server's id for it, when it was asked there.
    pub away_id: Option<String>,
    /// When it ended, unix ms, when known.
    pub at_ms: Option<i64>,
    /// Shown in the list. False for a server exchange the Mac's doc
    /// already tells elsewhere (a thread he closed) or dropped (one he
    /// deleted): still part of the thread for a follow-up's wording.
    pub listed: bool,
    /// Item 1201: its thinking and calls (`segs`, the stored shape).
    pub segs: Option<serde_json::Value>,
    /// Item 1320: cut off before its result, and why (`cutOff`).
    pub cut_off: Option<String>,
}

/// Item 1272: what a stopped exchange with no text carries as its answer
/// (`asideStopped.ts`'s `STOPPED_NO_REPLY`, the same words).
pub const STOPPED_NO_REPLY: &str =
    "(No answer: the user stopped this before any reply text arrived.)";
/// Item 1272: what a failed exchange with no text carries as its answer.
pub const FAILED_NO_REPLY: &str = "(No answer: this request failed before any reply text arrived.)";

impl ViewTurn {
    /// Item 1272: over with no answer text — stopped or failed before any.
    pub fn ended_empty(&self) -> bool {
        !self.asking && self.answer.trim().is_empty() && (self.cancelled || self.error.is_some())
    }
}

impl ViewThread {
    /// Whether an exchange in it is answering now.
    pub fn asking(&self) -> bool {
        self.turns.iter().any(|t| t.asking)
    }

    /// Whether it has an answer to follow up.
    pub fn answered(&self) -> bool {
        self.turns.iter().any(|t| !t.answer.trim().is_empty())
    }

    /// The earlier exchanges a follow-up carries: each question and the
    /// answer as he saw it (`followUpAside`'s `prior`).
    /// Item 1272: an exchange stopped or failed before any answer text
    /// keeps its question, its answer said to be missing (the window's
    /// `carriedExchanges`, same words).
    pub fn prior(&self) -> Vec<(String, String)> {
        self.turns
            .iter()
            .filter(|t| !t.answer.trim().is_empty() || t.ended_empty())
            .map(|t| {
                let q = if t.question.trim().is_empty() {
                    ATTACHMENTS_ONLY.to_string()
                } else {
                    t.question.clone()
                };
                let a = if !t.answer.trim().is_empty() {
                    t.answer.clone()
                } else if t.cancelled {
                    STOPPED_NO_REPLY.to_string()
                } else {
                    FAILED_NO_REPLY.to_string()
                };
                (q, a)
            })
            .collect()
    }

    /// Item 1272: the questions its own session may lack — each stopped or
    /// failed before any answer text (the window's `possiblyUnheard`).
    pub fn unheard(&self) -> Vec<String> {
        self.turns
            .iter()
            .filter(|t| t.ended_empty() && !t.question.trim().is_empty())
            .map(|t| t.question.trim().to_string())
            .collect()
    }

    fn newest_ms(&self) -> i64 {
        self.turns.iter().filter_map(|t| t.at_ms).max().unwrap_or(0)
    }
}

fn iso_ms(v: Option<&str>) -> Option<i64> {
    v.and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp_millis())
}

/// Every server exchange id the Mac's doc already accounts for: the
/// `awayId` on an exchange of any thread, open or closed, and the ids in
/// `awaySeen` (taken once, whatever became of the thread since).
pub fn mac_seen(mac: Option<&serde_json::Value>) -> std::collections::HashSet<String> {
    use serde_json::Value;
    let mut seen = std::collections::HashSet::new();
    let Some(doc) = mac else {
        return seen;
    };
    if let Some(list) = doc.get("awaySeen").and_then(Value::as_array) {
        seen.extend(list.iter().filter_map(Value::as_str).map(str::to_string));
    }
    let open = doc.get("open").and_then(Value::as_array);
    let past = doc.get("past").and_then(Value::as_array);
    let threads = open
        .into_iter()
        .flatten()
        .chain(past.into_iter().flatten().filter_map(|p| p.get("thread")));
    for thread in threads {
        for t in turns_of(thread) {
            if let Some(id) = t.get("awayId").and_then(Value::as_str) {
                seen.insert(id.to_string());
            }
        }
    }
    seen
}

/// The chat's open threads on the away server: the Mac's open threads in
/// their order, each with the server's exchanges that continue it and
/// that the Mac's doc does not tell yet; then the server's threads that
/// continue none of them. A server exchange is never listed twice: once
/// the Mac's doc names its id ([`mac_seen`]) the Mac's telling stands.
pub fn open_view(mac: Option<&serde_json::Value>, away: &AwayDoc) -> Vec<ViewThread> {
    use serde_json::Value;
    let seen = mac_seen(mac);
    let of_away = |t: &AwayTurn, listed: bool| ViewTurn {
        question: t.question.clone(),
        answer: t.answer.clone(),
        error: t.error.clone(),
        // One left asking by a process that has since ended is stopped.
        cancelled: t.cancelled || (t.asking.is_some() && !t.is_asking()),
        asking: t.is_asking(),
        away_id: Some(t.id.clone()),
        at_ms: iso_ms(t.at.as_deref()),
        listed,
        segs: t.segs.clone().map(serde_json::Value::Array),
        cut_off: t.cut_off.clone(),
    };
    let mut out: Vec<ViewThread> = Vec::new();
    let mut attached: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let open = mac
        .and_then(|d| d.get("open"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for (i, thread) in open.iter().enumerate() {
        if thread.get("draft").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let uid = str_of(thread.get("uid"));
        let key = str_of(thread.get("away"));
        let mut turns: Vec<ViewTurn> = turns_of(thread)
            .into_iter()
            .map(|t| ViewTurn {
                question: str_of(t.get("question")).unwrap_or_default(),
                answer: str_of(t.get("answer")).unwrap_or_default(),
                error: str_of(t.get("error")),
                cancelled: t.get("cancelled").and_then(Value::as_bool).unwrap_or(false),
                asking: false,
                away_id: str_of(t.get("awayId")),
                at_ms: iso_ms(t.get("at").and_then(Value::as_str)),
                listed: true,
                segs: t.get("segs").filter(|v| v.is_array()).cloned(),
                cut_off: str_of(t.get("cutOff")),
            })
            .collect();
        let mut away_key = key.clone();
        for t in &away.threads {
            let continues = t.continues.is_some() && t.continues == uid;
            if !(continues || key.as_deref() == Some(t.key.as_str())) {
                continue;
            }
            attached.insert(t.key.as_str());
            away_key.get_or_insert_with(|| t.key.clone());
            turns.extend(
                t.turns
                    .iter()
                    .filter(|x| !seen.contains(&x.id))
                    .map(|x| of_away(x, true)),
            );
        }
        out.push(ViewThread {
            number: i as u64 + 1,
            mac_uid: uid,
            away_key,
            quote: thread.get("quote").filter(|q| !q.is_null()).cloned(),
            name: str_of(thread.get("name")),
            turns,
            parent: thread.get("parent").filter(|p| !p.is_null()).cloned(),
            mac_cli: AwayCli::of_mac(Some(thread)),
        });
    }
    let mut number = open.len() as u64;
    for t in &away.threads {
        if attached.contains(t.key.as_str()) {
            continue;
        }
        let turns: Vec<ViewTurn> = t
            .turns
            .iter()
            .map(|x| of_away(x, !seen.contains(&x.id)))
            .collect();
        // All of it is the Mac's to tell now (closed there, or deleted).
        if !turns.iter().any(|x| x.listed) {
            continue;
        }
        number += 1;
        out.push(ViewThread {
            number,
            mac_uid: None,
            away_key: Some(t.key.clone()),
            quote: t.quote.clone(),
            name: t.name.clone(),
            turns,
            parent: None,
            mac_cli: None,
        });
    }
    out
}

/// The thread a question with no thread named continues — what the Mac's
/// composer does (`askAside`): the newest answered thread that is about
/// no passage and is not answering now. Newest by its last answer's time;
/// a tie (or no times) goes to the later in the list.
pub fn composer_thread(view: &[ViewThread]) -> Option<&ViewThread> {
    view.iter()
        .filter(|t| t.quote.is_none() && t.answered() && !t.asking())
        .max_by_key(|t| (t.newest_ms(), t.number))
}

/// Where a passage came from, for the model (`asideQuote.ts`
/// `quoteLabel`).
fn quote_label(quote: &serde_json::Value) -> String {
    let n = quote
        .get("ordinal")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(1);
    let suffix = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    let user = quote.get("role").and_then(serde_json::Value::as_str) == Some("user");
    // Item 1220: a passage of an aside's own exchange.
    if in_aside(quote) {
        return if user {
            format!("the user's {n}{suffix} question in the earlier side conversation")
        } else {
            format!("your {n}{suffix} answer in the earlier side conversation")
        };
    }
    if user {
        format!("the user's {n}{suffix} message")
    } else {
        format!("your {n}{suffix} reply")
    }
}

/// The one string an aside's question goes as (`asideQuote.ts`): his
/// words alone for a first question about no passage; a first question
/// about a passage framed as `asideQuestion` frames it; a follow-up
/// carrying the thread so far as `asideFollowUp` does — the CLI's aside
/// is a fresh fork each time, with no memory of the last one.
pub fn question_text(
    quote: Option<&serde_json::Value>,
    prior: &[(String, String)],
    typed: &str,
) -> String {
    const FENCE: &str = "\"\"\"";
    let passage = quote
        .and_then(|q| q.get("text"))
        .and_then(serde_json::Value::as_str)
        .map(|t| t.trim_end().trim_start_matches('\n').to_string());
    let typed = typed.trim();
    if prior.is_empty() {
        return match (quote, passage) {
            (Some(q), Some(p)) => [
                format!(
                    "The user selected this passage in the transcript, from {}, quoted exactly:",
                    quote_label(q)
                ),
                String::new(),
                FENCE.into(),
                p,
                FENCE.into(),
                String::new(),
                if typed.is_empty() {
                    "Explain this.".into()
                } else {
                    typed.to_string()
                },
            ]
            .join("\n"),
            _ => typed.to_string(),
        };
    }
    let fenced = |text: &str| [FENCE, text.trim_end().trim_start_matches('\n'), FENCE].join("\n");
    let mut out: Vec<String> =
        vec!["This is a side conversation beside the chat, not part of it.".into()];
    if let (Some(q), Some(p)) = (quote, &passage) {
        out.push(format!(
            "It is about this passage the user selected in the transcript, from {}, quoted exactly:",
            quote_label(q)
        ));
        out.push(String::new());
        out.push(fenced(p));
        out.push(String::new());
    }
    for (i, (question, answer)) in prior.iter().enumerate() {
        out.push(
            if i == 0 {
                "Earlier in the side conversation, the user asked:"
            } else {
                "Then the user asked:"
            }
            .into(),
        );
        out.push(String::new());
        out.push(fenced(question));
        out.push(String::new());
        out.push("and you answered:".into());
        out.push(String::new());
        out.push(fenced(answer));
        out.push(String::new());
    }
    out.push("Now the user asks:".into());
    out.push(String::new());
    out.push(if typed.is_empty() {
        "Go on.".into()
    } else {
        typed.to_string()
    });
    out.join("\n")
}

/// Item 1220: whether a passage was selected in an aside's own exchanges.
fn in_aside(quote: &serde_json::Value) -> bool {
    quote.get("in").and_then(serde_json::Value::as_str) == Some("aside")
}

/// One aside of a branched aside's line (`asideQuote.ts` `AsideCarry`).
struct Carry {
    quote: Option<serde_json::Value>,
    turns: Vec<(String, String)>,
}

/// A stored `parent`'s chain, oldest first; empty when it has none or is
/// malformed (`asides.ts` `cleanParent`).
fn carries(parent: Option<&serde_json::Value>) -> Vec<Carry> {
    let Some(chain) = parent
        .and_then(|p| p.get("chain"))
        .and_then(serde_json::Value::as_array)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for c in chain {
        if c.get("label").and_then(serde_json::Value::as_str).is_none() {
            return Vec::new();
        }
        let Some(turns) = c.get("turns").and_then(serde_json::Value::as_array) else {
            return Vec::new();
        };
        let turns = turns
            .iter()
            .filter_map(|t| {
                let q = t.get("question")?.as_str()?;
                let a = t.get("answer")?.as_str()?;
                Some((q.to_string(), a.to_string()))
            })
            .collect();
        let quote = c
            .get("quote")
            .filter(|q| q.get("text").and_then(serde_json::Value::as_str).is_some())
            .cloned();
        out.push(Carry { quote, turns });
    }
    out
}

/// The string a question in a thread goes as (item 1220): a branched
/// aside's framing when the thread came from an aside on the Mac
/// (`asideQuote.ts` `asideCarryText`), else [`question_text`]'s. A first
/// question about no passage in a plain thread is his words alone, as before.
pub fn thread_question_text(
    parent: Option<&serde_json::Value>,
    quote: Option<&serde_json::Value>,
    prior: &[(String, String)],
    typed: &str,
) -> String {
    let chain = carries(parent);
    if chain.is_empty() {
        return question_text(quote, prior, typed);
    }
    branch_text(&chain, quote, prior, typed)
}

/// `asideQuote.ts` `asideBranch`, line for line: the asides it branches
/// from (passage and exchanges, oldest first), then its own passage and
/// exchanges, then what he asks now.
fn branch_text(
    chain: &[Carry],
    quote: Option<&serde_json::Value>,
    prior: &[(String, String)],
    typed: &str,
) -> String {
    const FENCE: &str = "\"\"\"";
    let typed = typed.trim();
    let question = if !typed.is_empty() {
        typed.to_string()
    } else if quote.is_some() && prior.is_empty() {
        "Explain this.".into()
    } else {
        "Go on.".into()
    };
    let fenced = |text: &str| [FENCE, text.trim_end().trim_start_matches('\n'), FENCE].join("\n");
    let text_of = |q: &serde_json::Value| {
        q.get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let place = |q: &serde_json::Value, before: &str| {
        if in_aside(q) {
            let label = quote_label(q);
            let label = label
                .strip_suffix(" in the earlier side conversation")
                .map(|l| format!("{l} there"))
                .unwrap_or(label);
            format!("in {before}, from {label}")
        } else {
            format!("in the transcript, from {}", quote_label(q))
        }
    };
    let many = chain.len() > 1;
    let mut out: Vec<String> = vec![
        "This is a side conversation beside the chat, not part of it.".into(),
        if many {
            format!(
                "It branches from a line of {} earlier side conversations the user held beside the chat, each branched from the one before; what was said in them comes first.",
                chain.len()
            )
        } else {
            "It branches from an earlier side conversation the user held beside the chat; what was said there comes first.".into()
        },
        String::new(),
    ];
    let exchange = |out: &mut Vec<String>, first: String, q: &str, a: &str| {
        out.push(first);
        out.push(String::new());
        out.push(fenced(q));
        out.push(String::new());
        out.push("and you answered:".into());
        out.push(String::new());
        out.push(fenced(a));
        out.push(String::new());
    };
    for (k, c) in chain.iter().enumerate() {
        let name = if many {
            format!("side conversation {}", k + 1)
        } else {
            "the earlier side conversation".into()
        };
        let mut cap = name.clone();
        cap[..1].make_ascii_uppercase();
        if let Some(q) = &c.quote {
            out.push(format!(
                "{cap} is about this passage the user selected {}, quoted exactly:",
                place(q, &format!("side conversation {k}"))
            ));
            out.push(String::new());
            out.push(fenced(&text_of(q)));
            out.push(String::new());
        }
        for (i, (q, a)) in c.turns.iter().enumerate() {
            let first = if i == 0 {
                format!("In {name}, the user asked:")
            } else {
                "Then the user asked:".into()
            };
            exchange(&mut out, first, q, a);
        }
    }
    if let Some(q) = quote {
        let last = if many {
            format!("side conversation {}", chain.len())
        } else {
            "the earlier side conversation".into()
        };
        out.push(format!(
            "This side conversation is about this passage the user selected {}, quoted exactly:",
            place(q, &last)
        ));
        out.push(String::new());
        out.push(fenced(&text_of(q)));
        out.push(String::new());
    }
    for (i, (q, a)) in prior.iter().enumerate() {
        let first = if i == 0 {
            "Earlier in this side conversation, the user asked:".into()
        } else {
            "Then the user asked:".into()
        };
        exchange(&mut out, first, q, a);
    }
    out.push("Now the user asks:".into());
    out.push(String::new());
    out.push(question);
    out.join("\n")
}

/// Item 1057 (1052's fix 2): the prefix parts that changed since the chat's
/// newest main-chat request (a turn or a rewind) — its print in the chat's
/// prints file against `now`, the print the chat would send next. Non-empty
/// means the chat's last context reading is stale: a changed system prompt
/// makes the API drop earlier thinking, so the next send's prompt comes in
/// lower than the reading. Empty when unchanged or when the chat has no
/// recorded turn.
pub fn turn_prefix_changed(dir: &Path, now: &BTreeMap<String, String>) -> Vec<String> {
    use crate::cache_miss::{CACHE_PARTS, Kind, changed, read_prints};
    read_prints(dir)
        .iter()
        .rev()
        .find(|p| matches!(p.kind, Kind::Turn | Kind::Rewind))
        .map(|p| changed(&p.print, now, Some(&CACHE_PARTS)))
        .unwrap_or_default()
}

// ---- Item 1201: an aside's thinking and calls, kept and sent to the phone ----

/// The most of a thinking block, a call's input (as JSON) and a call's
/// result an exchange keeps — the window's `ASIDE_SEG_MAX` (`asides.ts`).
pub const SEG_MAX_THINKING: usize = 8000;
pub const SEG_MAX_INPUT: usize = 2000;
pub const SEG_MAX_RESULT: usize = 2000;
/// Item 1273: a joined message's words, kept whole up to this.
pub const SEG_MAX_JOINED: usize = 20_000;

fn cut_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// An exchange's segments as its answer streams, in the window's stored
/// shape (`asides.ts` `StoredSeg`): `{k:"th",text}` thinking, `{k:"rd"}`
/// a redacted block, `{k:"tx",n}` a run of the answer's text by its
/// length in UTF-16 units (JavaScript's `length`, which the window cuts
/// the answer back out by), `{k:"tl",id,name,input,result?}` a call. So
/// the Mac's pull (`asideAway.ts` reads an away exchange as its own stored
/// turn), the phone's list and the phone's sheet all read the same thing.
/// A subagent's own calls are not kept (the stored shape has no nesting);
/// they reach the phone live only.
#[derive(Debug, Default)]
pub struct SegsBuilder {
    segs: Vec<serde_json::Value>,
    said: String,
}

impl SegsBuilder {
    /// Fold one event of the answer in.
    pub fn push(&mut self, e: &crate::turn::TurnEvent) {
        use crate::turn::TurnEvent;
        use serde_json::{Value, json};
        match e {
            TurnEvent::TextDelta { text } => {
                self.said.push_str(text);
                let n = text.encode_utf16().count() as u64;
                if let Some(last) = self.segs.last_mut()
                    && last.get("k").and_then(Value::as_str) == Some("tx")
                {
                    let was = last.get("n").and_then(Value::as_u64).unwrap_or(0);
                    last["n"] = json!(was + n);
                    return;
                }
                self.segs.push(json!({ "k": "tx", "n": n }));
            }
            TurnEvent::ThinkingDelta { text } => {
                if let Some(last) = self.segs.last_mut()
                    && last.get("k").and_then(Value::as_str) == Some("th")
                {
                    let was = last.get("text").and_then(Value::as_str).unwrap_or("");
                    let joined = format!("{was}{text}");
                    last["text"] = json!(cut_chars(&joined, SEG_MAX_THINKING));
                    return;
                }
                self.segs
                    .push(json!({ "k": "th", "text": cut_chars(text, SEG_MAX_THINKING) }));
            }
            TurnEvent::RedactedThinking => self.segs.push(json!({ "k": "rd" })),
            // Item 1273: his message joined the running answer — kept in
            // place (`{k:"jn",text,after?}`, the window's stored shape), so
            // the phone's list, its sheet and the Mac's pull draw it there.
            TurnEvent::MessageDelivered { text, after, .. } => {
                let mut seg = json!({ "k": "jn", "text": cut_chars(text, SEG_MAX_JOINED) });
                if !after.is_empty() {
                    seg["after"] = json!(after);
                }
                self.segs.push(seg);
            }
            TurnEvent::ToolCall { id, name, input } => {
                let fits =
                    serde_json::to_string(input).map_or(0, |s| s.chars().count()) <= SEG_MAX_INPUT;
                let input = if fits { input.clone() } else { json!({}) };
                self.segs
                    .push(json!({ "k": "tl", "id": id, "name": name, "input": input }));
            }
            TurnEvent::ToolResult {
                tool_use_id,
                content,
                is_error,
                ..
            } => self.result(tool_use_id, content, *is_error),
            TurnEvent::ToolDenied {
                tool_use_id,
                reason,
                ..
            } => self.result(tool_use_id, reason, true),
            _ => {}
        }
    }

    fn result(&mut self, id: &str, content: &str, is_error: bool) {
        use serde_json::{Value, json};
        if let Some(seg) = self.segs.iter_mut().rev().find(|s| {
            s.get("k").and_then(Value::as_str) == Some("tl")
                && s.get("id").and_then(Value::as_str) == Some(id)
        }) {
            seg["result"] = json!({
                "content": cut_chars(content, SEG_MAX_RESULT),
                "is_error": is_error,
            });
        }
    }

    /// The segments to keep with an exchange whose answer is `answer`, or
    /// `None` when its text says it all (no thinking and no calls) — the
    /// window's `storeSegs`. When the text runs do not add up to `answer`
    /// (the end's whole text replaced the deltas), they are left out and
    /// the window puts the answer after the rest.
    pub fn finish(&self, answer: &str) -> Option<Vec<serde_json::Value>> {
        use serde_json::Value;
        let not_text = |s: &Value| s.get("k").and_then(Value::as_str) != Some("tx");
        if !self.segs.iter().any(not_text) {
            return None;
        }
        Some(if self.said == answer {
            self.segs.clone()
        } else {
            self.segs.iter().filter(|s| not_text(s)).cloned().collect()
        })
    }
}

/// The event a phone draws in an aside's answer as it streams (item
/// 1201): a call, its result, a refusal, and a subagent's own calls under
/// its `Agent` row — the main chat's `foldTurnEvent` reads them — and (item
/// 1273) his message joining a pinned aside's running answer. A result's
/// text is cut to [`SEG_MAX_RESULT`] (the phone reads it only for a sent
/// file's chip). `None` for anything else: the words come as `delta`s.
pub fn phone_event(e: &crate::turn::TurnEvent) -> Option<serde_json::Value> {
    use crate::turn::TurnEvent;
    use serde_json::json;
    match e {
        // Item 1273: his message joined the running answer — the phone
        // draws it in place, as the Mac does (its files stay on the Mac).
        TurnEvent::ToolCall { .. }
        | TurnEvent::ToolDenied { .. }
        | TurnEvent::MessageDelivered { .. }
        // Item 1297a: the model's own compaction inside the answer — the
        // phone's aside says so, with the summary (the 1297c report's #20).
        | TurnEvent::Compacted { .. } => serde_json::to_value(e).ok(),
        TurnEvent::ToolResult {
            tool_use_id,
            name,
            content,
            is_error,
        } => Some(json!({
            "type": "tool_result",
            "tool_use_id": tool_use_id,
            "name": name,
            "content": cut_chars(content, SEG_MAX_RESULT),
            "is_error": is_error,
        })),
        TurnEvent::Subagent {
            parent_tool_use_id,
            event,
        } => phone_event(event).map(|inner| {
            json!({
                "type": "subagent",
                "parent_tool_use_id": parent_tool_use_id,
                "event": inner,
            })
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nightloom-asides-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Item 1272: the phone's follow-up carries a stopped exchange with no
    /// text, question and all, and names it for the presence check.
    #[test]
    fn a_stopped_exchange_with_no_text_is_carried_and_named() {
        let turn = |q: &str, a: &str, cancelled: bool, asking: bool| ViewTurn {
            question: q.into(),
            answer: a.into(),
            error: None,
            cancelled,
            asking,
            away_id: None,
            at_ms: None,
            listed: true,
            segs: None,
            cut_off: None,
        };
        let thread = ViewThread {
            number: 1,
            mac_uid: None,
            away_key: None,
            quote: None,
            name: None,
            turns: vec![
                turn("q1", "a1", false, false),
                turn("the long one", "", true, false),
                turn("cut", "half", true, false),
                turn("live", "", false, true),
            ],
            parent: None,
            mac_cli: None,
        };
        assert_eq!(
            thread.prior(),
            vec![
                ("q1".to_string(), "a1".to_string()),
                ("the long one".to_string(), STOPPED_NO_REPLY.to_string()),
                ("cut".to_string(), "half".to_string()),
            ]
        );
        assert_eq!(thread.unheard(), vec!["the long one".to_string()]);
    }

    #[test]
    fn records_append_and_read_back_in_order() {
        let dir = scratch().join("ask").join("chat");
        let mut a = RequestRecord {
            at_ms: 1,
            input_tokens: 116_521,
            cache_read: 13_131,
            cache_write: 103_390,
            output_tokens: 900,
            first_read: Some(13_131),
            first_write: Some(103_390),
            thinking_dropped: Some(2),
            ..Default::default()
        };
        let mut print = BTreeMap::new();
        print.insert("append".to_string(), "be8cd1".to_string());
        a.prefix_hash = Some(prefix_hash(&print));
        a.prefix = print;
        append_request(&dir, &a).unwrap();
        let b = RequestRecord {
            at_ms: 2,
            ..Default::default()
        };
        append_request(&dir, &b).unwrap();
        // A torn line is skipped, the rest kept.
        std::fs::OpenOptions::new()
            .append(true)
            .open(dir.join(REQUESTS_FILE))
            .unwrap()
            .write_all(b"{\"at_ms\":")
            .unwrap();
        assert_eq!(read_requests(&dir), vec![a, b]);
    }

    #[test]
    fn a_changed_prompt_since_the_last_turn_is_named() {
        use crate::cache_miss::{Kind, record_print};
        let dir = scratch();
        let parts = |append: &str| -> BTreeMap<String, String> {
            [("append", append), ("model", "opus"), ("argv", "x")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let now = crate::cache_miss::print_of(&parts("new release"));
        // No turn recorded: nothing to call stale.
        assert!(turn_prefix_changed(&dir, &now).is_empty());
        record_print(&dir, Kind::Turn, 1, &parts("old release")).unwrap();
        // A later aside or ping on the new prompt does not hide the turn's.
        record_print(&dir, Kind::Aside, 2, &parts("new release")).unwrap();
        assert_eq!(turn_prefix_changed(&dir, &now), vec!["append".to_string()]);
        record_print(&dir, Kind::Turn, 3, &parts("new release")).unwrap();
        assert!(turn_prefix_changed(&dir, &now).is_empty());
    }

    /// The save refuses a private chat by its log's creation line.
    #[test]
    fn a_logs_mode_is_read_from_its_creation_line() {
        use nightloom_core::{ChatKind, ChatMode, Session};
        let dir = scratch();
        let mut s = Session::start(&dir, ChatMode::Normal, ChatKind::Build).unwrap();
        s.record_user("hello");
        assert_eq!(
            crate::store::mode_of_log(s.log_path().unwrap()),
            Some(ChatMode::Normal)
        );
        let mut i = Session::start(&dir, ChatMode::Incognito, ChatKind::Build).unwrap();
        i.record_user("quiet");
        if let Some(p) = i.log_path() {
            assert_eq!(crate::store::mode_of_log(p), Some(ChatMode::Incognito));
        }
        assert_eq!(crate::store::mode_of_log(&dir.join("none.jsonl")), None);
    }

    #[test]
    fn the_prefix_hash_is_stable_and_tells_prints_apart() {
        let mut p = BTreeMap::new();
        p.insert("append".to_string(), "53c45f".to_string());
        let h = prefix_hash(&p);
        assert_eq!(h, prefix_hash(&p.clone()));
        p.insert("append".to_string(), "be8cd1".to_string());
        assert_ne!(h, prefix_hash(&p));
    }

    #[test]
    fn threads_are_written_whole_and_read_back_equal() {
        let dir = scratch().join("ask").join("chat");
        assert_eq!(read_asides(&dir), None);
        let doc = json!({"v": 1, "open": [{"quote": null, "turns": [{"question": "q", "answer": "a", "error": null, "cancelled": false}]}], "past": []});
        write_asides(&dir, &doc).unwrap();
        assert_eq!(read_asides(&dir), Some(doc));
        assert!(write_asides(&dir, &json!({"open": []})).is_err());
        assert!(!dir.join(format!(".{ASIDES_FILE}.tmp")).exists());
    }

    fn away_turn(id: &str, q: &str, a: &str) -> AwayTurn {
        AwayTurn {
            id: id.into(),
            question: q.into(),
            answer: a.into(),
            at: Some("2026-12-01T12:00:00.000Z".into()),
            ..AwayTurn::default()
        }
    }

    /// Item 1044, phase 2: the pull's merge is by exchange id — nothing
    /// twice, nothing lost, nothing of the Mac's copy rewritten.
    #[test]
    fn a_server_doc_merges_once_and_never_rewrites() {
        let mut server = AwayDoc::new("chat");
        server.threads.push(AwayThread {
            key: "k1".into(),
            turns: vec![away_turn("t1", "q1", "a1")],
            ..AwayThread::default()
        });
        let mut mac = AwayDoc::new("chat");
        assert_eq!(merge_away(&mut mac, &server), 1);
        assert_eq!(
            merge_away(&mut mac, &server),
            0,
            "a second pull adds nothing"
        );
        // The server's thread grows, a second thread appears, and one
        // exchange is still answering (it waits for the next pass).
        server.threads[0].turns.push(away_turn("t2", "q2", "a2"));
        server.threads.push(AwayThread {
            key: "k2".into(),
            turns: vec![
                away_turn("t3", "q3", "a3"),
                AwayTurn {
                    asking: Some(boot_id().to_string()),
                    ..away_turn("t4", "q4", "")
                },
            ],
            ..AwayThread::default()
        });
        // The Mac's copy of t1 is never rewritten, whatever the server says.
        server.threads[0].turns[0].answer = "changed on the server".into();
        assert_eq!(merge_away(&mut mac, &server), 2);
        assert_eq!(merge_away(&mut mac, &server), 0);
        let ids: Vec<&str> = mac
            .threads
            .iter()
            .flat_map(|t| t.turns.iter().map(|x| x.id.as_str()))
            .collect();
        assert_eq!(ids, ["t1", "t2", "t3"]);
        assert_eq!(mac.threads[0].turns[0].answer, "a1");
        // What the server hands the Mac leaves the answering one out; one
        // left asking by a dead process goes as stopped.
        assert_eq!(server.ended().turn_count(), 3);
        server.threads[1].turns[1].asking = Some("a-process-that-ended".into());
        let ended = server.ended();
        assert_eq!(ended.turn_count(), 4);
        assert!(ended.threads[1].turns[1].cancelled && ended.threads[1].turns[1].asking.is_none());
        assert_eq!(merge_away(&mut mac, &server), 1);
        // Written whole and read back equal.
        let path = scratch().join("ask").join("chat").join(AWAY_FILE);
        write_away(&path, &mac).unwrap();
        assert_eq!(read_away(&path, "chat"), mac);
        assert_eq!(
            read_away(&path.with_file_name("none.json"), "chat"),
            AwayDoc::new("chat")
        );
    }

    /// The phone's view on the away server: the Mac's threads with the
    /// server's exchanges after, each told once.
    #[test]
    fn the_view_tells_each_exchange_once() {
        let mac = json!({"v": 1, "past": [
            {"key": "p1", "closedAt": 5, "thread": {"quote": null, "turns": [
                {"question": "closed", "answer": "x", "error": null, "cancelled": false, "awayId": "t9"}]}}
        ], "open": [
            {"quote": {"text": "a passage", "role": "assistant", "ordinal": 2}, "uid": "u-passage",
             "turns": [{"question": "about it", "answer": "yes", "error": null, "cancelled": false}]},
            {"quote": null, "uid": "u-composer", "turns": [
                {"question": "m1", "answer": "ma1", "error": null, "cancelled": false, "at": "2026-12-01T10:00:00.000Z"},
                {"question": "s1", "answer": "sa1", "error": null, "cancelled": false, "awayId": "t1"}]},
            {"quote": null, "turns": [], "draft": true, "unsent": "half"}
        ]});
        let mut away = AwayDoc::new("chat");
        away.threads.push(AwayThread {
            key: "k1".into(),
            continues: Some("u-composer".into()),
            turns: vec![away_turn("t1", "s1", "sa1"), away_turn("t2", "s2", "sa2")],
            ..AwayThread::default()
        });
        // Its Mac thread was closed there: the Mac's doc tells it (t9).
        away.threads.push(AwayThread {
            key: "k9".into(),
            turns: vec![away_turn("t9", "closed", "x")],
            ..AwayThread::default()
        });
        away.threads.push(AwayThread {
            key: "k3".into(),
            turns: vec![away_turn("t3", "own", "oa")],
            ..AwayThread::default()
        });
        let view = open_view(Some(&mac), &away);
        let shape: Vec<(u64, Vec<&str>)> = view
            .iter()
            .map(|t| {
                (
                    t.number,
                    t.turns.iter().map(|x| x.question.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            shape,
            [
                (1, vec!["about it"]),
                (2, vec!["m1", "s1", "s2"]),
                (4, vec!["own"]),
            ]
        );
        assert_eq!(view[1].away_key.as_deref(), Some("k1"));
        assert_eq!(view[1].prior().len(), 3);
        // No thread named: the newest answered composer thread — the
        // server's own (its answers are the latest), never the passage's.
        assert_eq!(composer_thread(&view).map(|t| t.number), Some(4));
        assert_eq!(composer_thread(&view[..2]).map(|t| t.number), Some(2));
        let rows = rows_with_away(Some(&mac), &away, &Default::default());
        let qs: Vec<&str> = rows
            .iter()
            .map(|r| r["question"].as_str().unwrap())
            .collect();
        assert_eq!(qs, ["closed", "about it", "m1", "s1", "s2", "own"]);
        // With no doc from the Mac the server's threads stand alone.
        let alone = open_view(None, &away);
        assert_eq!(alone.len(), 3);
        assert_eq!(alone[0].number, 1);
        // An exchange answering now is asking in the rows, under its number.
        away.threads[2].turns.push(AwayTurn {
            asking: Some(boot_id().to_string()),
            ..away_turn("t5", "live", "so far")
        });
        let live = [("t5".to_string(), 7u64)].into_iter().collect();
        let rows = rows_with_away(Some(&mac), &away, &live);
        let last = rows.last().unwrap();
        assert_eq!(
            (last["asking"].clone(), last["seq"].clone()),
            (json!(true), json!(7))
        );
        assert!(composer_thread(&open_view(Some(&mac), &away)).is_some_and(|t| t.number == 2));
    }

    /// Item 1320: a cut-off exchange's why reaches the phone's rows — the
    /// Mac's (its stored `cutOff`, past and open) and the server's own.
    #[test]
    fn a_cut_off_exchange_says_so_in_the_rows() {
        let mac = json!({"v": 1, "past": [
            {"key": "p1", "closedAt": 5, "thread": {"quote": null, "turns": [
                {"question": "closed", "answer": "Half", "error": null, "cancelled": false, "cutOff": "dropped"}]}}
        ], "open": [
            {"quote": null, "uid": "u1", "turns": [
                {"question": "m1", "answer": "Half", "error": null, "cancelled": false, "cutOff": "capped"},
                {"question": "m2", "answer": "whole", "error": null, "cancelled": false}]}
        ]});
        let mut away = AwayDoc::new("chat");
        away.threads.push(AwayThread {
            key: "k1".into(),
            turns: vec![AwayTurn {
                cut_off: Some("gone".into()),
                ..away_turn("t1", "own", "Half")
            }],
            ..AwayThread::default()
        });
        let rows = rows_with_away(Some(&mac), &away, &Default::default());
        let cuts: Vec<(&str, Option<&str>)> = rows
            .iter()
            .map(|r| (r["question"].as_str().unwrap(), r["cut_off"].as_str()))
            .collect();
        assert_eq!(
            cuts,
            [
                ("closed", Some("dropped")),
                ("m1", Some("capped")),
                ("m2", None),
                ("own", Some("gone")),
            ]
        );
        // Stored as the window's own field name.
        let stored = serde_json::to_value(&away.threads[0].turns[0]).unwrap();
        assert_eq!(stored["cutOff"], "gone");
    }

    /// The words sent are the window's (`asideQuote.ts`), line for line.
    #[test]
    fn a_follow_up_carries_the_thread_as_the_window_words_it() {
        assert_eq!(question_text(None, &[], "  why?  "), "why?");
        let quote = json!({"text": "\nthe passage  \n", "role": "assistant", "ordinal": 3});
        assert_eq!(
            question_text(Some(&quote), &[], ""),
            "The user selected this passage in the transcript, from your 3rd reply, quoted exactly:\n\n\"\"\"\nthe passage\n\"\"\"\n\nExplain this."
        );
        let prior = vec![
            ("q1".to_string(), "a1\n".to_string()),
            ("q2".to_string(), "a2".to_string()),
        ];
        assert_eq!(
            question_text(None, &prior, "q3"),
            "This is a side conversation beside the chat, not part of it.\nEarlier in the side conversation, the user asked:\n\n\"\"\"\nq1\n\"\"\"\n\nand you answered:\n\n\"\"\"\na1\n\"\"\"\n\nThen the user asked:\n\n\"\"\"\nq2\n\"\"\"\n\nand you answered:\n\n\"\"\"\na2\n\"\"\"\n\nNow the user asks:\n\nq3"
        );
        let user = json!({"text": "his words", "role": "user", "ordinal": 12});
        let with = question_text(Some(&user), &prior[..1], "");
        assert!(with.starts_with("This is a side conversation beside the chat, not part of it.\nIt is about this passage the user selected in the transcript, from the user's 12th message, quoted exactly:\n\n\"\"\"\nhis words\n\"\"\"\n\nEarlier"), "{with}");
        assert!(with.ends_with("Now the user asks:\n\nGo on."));
    }

    #[test]
    fn rows_list_past_threads_then_open_ones() {
        let doc = json!({
            "v": 1,
            "open": [
                {"quote": {"text": "the passage"}, "name": "Why", "turns": [
                    {"question": "q1", "answer": "a1", "error": null, "cancelled": false},
                    {"question": "q2", "answer": "a2", "error": null, "cancelled": true}
                ]},
                {"quote": null, "turns": [], "draft": true, "unsent": "half"}
            ],
            "past": [
                {"key": "k2", "closedAt": 2000, "thread": {"quote": null, "turns": [{"question": "old2", "answer": "x", "error": null, "cancelled": false}]}},
                {"key": "k1", "closedAt": 1000, "thread": {"quote": null, "turns": [{"question": "old1", "answer": "y", "error": "e", "cancelled": false}]}}
            ]
        });
        let r = rows(&doc);
        let qs: Vec<&str> = r.iter().map(|x| x["question"].as_str().unwrap()).collect();
        assert_eq!(qs, ["old1", "old2", "q1", "q2"]);
        assert_eq!(r[0]["key"], "k1");
        assert_eq!(r[0]["open"], false);
        assert_eq!(r[0]["error"], "e");
        assert_eq!(r[0]["at"], "1970-01-01T00:00:01.000Z");
        assert_eq!(r[2]["thread"], 1);
        assert_eq!(r[2]["quote"], "the passage");
        assert_eq!(r[2]["name"], "Why");
        assert_eq!(r[3]["cancelled"], true);
    }

    /// Item 1220: a thread branched from an aside on the Mac carries that
    /// aside first, word for word as the Mac's `asideBranch` (the same
    /// literal is pinned in `aside1220branch.dom.test.ts`); a plain thread
    /// is unchanged.
    #[test]
    fn a_branched_thread_carries_its_parent_aside_as_the_mac_does() {
        let parent = json!({"label": "P", "chain": [{"label": "P", "quote": null,
            "turns": [{"question": "why?", "answer": "TTL ran out."}]}]});
        let quote = json!({"text": "TTL", "role": "assistant", "ordinal": 1, "in": "aside"});
        let want = "This is a side conversation beside the chat, not part of it.\nIt branches from an earlier side conversation the user held beside the chat; what was said there comes first.\n\nIn the earlier side conversation, the user asked:\n\n\"\"\"\nwhy?\n\"\"\"\n\nand you answered:\n\n\"\"\"\nTTL ran out.\n\"\"\"\n\nThis side conversation is about this passage the user selected in the earlier side conversation, from your 1st answer there, quoted exactly:\n\n\"\"\"\nTTL\n\"\"\"\n\nNow the user asks:\n\nwhat?";
        assert_eq!(
            thread_question_text(Some(&parent), Some(&quote), &[], "what?"),
            want
        );
        // No parent (or a malformed one): the plain framing.
        assert_eq!(thread_question_text(None, None, &[], "why?"), "why?");
        assert_eq!(
            thread_question_text(Some(&json!({"chain": []})), None, &[], "why?"),
            "why?"
        );
        // The Mac's stored parent reaches the phone's view of the thread.
        let mac = json!({"open": [{"uid": "u-child", "quote": null, "parent": parent,
            "turns": [{"question": "q", "answer": "a"}]}], "past": []});
        let view = open_view(Some(&mac), &AwayDoc::default());
        assert_eq!(view[0].parent.as_ref(), Some(&parent));
    }

    #[test]
    fn an_answers_calls_are_kept_in_the_windows_stored_shape_and_listed() {
        use crate::turn::TurnEvent;
        let mut b = SegsBuilder::default();
        for e in [
            TurnEvent::ThinkingDelta { text: "hm".into() },
            TurnEvent::ThinkingDelta { text: "m".into() },
            TurnEvent::TextDelta {
                text: "Looking ".into(),
            },
            TurnEvent::TextDelta {
                text: "é…".into()
            },
            TurnEvent::ToolCall {
                id: "t1".into(),
                name: "Bash".into(),
                input: json!({"command": "ls"}),
            },
            TurnEvent::ToolResult {
                tool_use_id: "t1".into(),
                name: "Bash".into(),
                content: "a\nb".into(),
                is_error: false,
            },
            TurnEvent::ToolCall {
                id: "t2".into(),
                name: "Write".into(),
                input: json!({"content": "x".repeat(SEG_MAX_INPUT + 1)}),
            },
            TurnEvent::ToolDenied {
                tool_use_id: "t2".into(),
                name: "Write".into(),
                reason: "no".into(),
            },
            TurnEvent::TextDelta {
                text: "done".into(),
            },
        ] {
            b.push(&e);
        }
        let answer = "Looking é…done";
        let segs = b.finish(answer).unwrap();
        assert_eq!(
            serde_json::Value::Array(segs.clone()),
            json!([
                {"k": "th", "text": "hmm"},
                // UTF-16 units, as the window's `answer.slice` counts them.
                {"k": "tx", "n": 10},
                {"k": "tl", "id": "t1", "name": "Bash", "input": {"command": "ls"},
                 "result": {"content": "a\nb", "is_error": false}},
                {"k": "tl", "id": "t2", "name": "Write", "input": {},
                 "result": {"content": "no", "is_error": true}},
                {"k": "tx", "n": 4},
            ])
        );
        // The end's whole text replaced the deltas: the runs go, the rest stays.
        let other = b.finish("something else").unwrap();
        assert!(other.iter().all(|s| s["k"] != "tx") && other.len() == 3);
        // Text alone keeps nothing.
        let mut plain = SegsBuilder::default();
        plain.push(&TurnEvent::TextDelta { text: "hi".into() });
        assert_eq!(plain.finish("hi"), None);

        // Kept on the exchange, listed to the phone with it.
        let mut doc = AwayDoc::new("c");
        doc.threads.push(AwayThread {
            key: "k".into(),
            turns: vec![AwayTurn {
                id: "x1".into(),
                question: "q".into(),
                answer: answer.into(),
                segs: Some(segs),
                ..AwayTurn::default()
            }],
            ..AwayThread::default()
        });
        let back: AwayDoc = serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
        assert_eq!(back, doc);
        let rows = rows_with_away(None, &doc, &Default::default());
        assert_eq!(rows[0]["segs"][2]["name"], "Bash");
        // The Mac's own stored turns carry theirs too.
        let mac = json!({"open": [{"uid": "u", "turns": [
            {"question": "mq", "answer": "ma", "segs": [{"k": "rd"}]}
        ]}], "past": []});
        let rows = rows_with_away(Some(&mac), &AwayDoc::default(), &Default::default());
        assert_eq!(rows[0]["segs"], json!([{"k": "rd"}]));
    }

    /// Item 1273: his message joining a pinned aside's running answer goes to
    /// the phone (drawn in place) and is kept with the exchange as `jn`,
    /// between the text before it and after it.
    #[test]
    fn a_joined_message_reaches_the_phone_and_is_kept_in_place() {
        use crate::turn::TurnEvent;
        let joined = TurnEvent::MessageDelivered {
            id: "q-1".into(),
            text: "also check the tests".into(),
            after: "after Bash".into(),
            images: Vec::new(),
            documents: Vec::new(),
        };
        let ev = phone_event(&joined).unwrap();
        assert_eq!(ev["type"], "message_delivered");
        assert_eq!(ev["text"], "also check the tests");
        assert_eq!(ev["after"], "after Bash");
        let mut b = SegsBuilder::default();
        b.push(&TurnEvent::TextDelta {
            text: "First. ".into(),
        });
        b.push(&joined);
        b.push(&TurnEvent::TextDelta {
            text: "Then.".into(),
        });
        let segs = b
            .finish("First. Then.")
            .expect("kept: a joined message is more than text");
        assert_eq!(
            segs,
            vec![
                json!({"k": "tx", "n": 7}),
                json!({"k": "jn", "text": "also check the tests", "after": "after Bash"}),
                json!({"k": "tx", "n": 5}),
            ]
        );
    }

    #[test]
    fn the_phone_is_sent_calls_results_and_a_subagents_calls_only() {
        use crate::turn::TurnEvent;
        let call = TurnEvent::ToolCall {
            id: "t1".into(),
            name: "Agent".into(),
            input: json!({"description": "look"}),
        };
        assert_eq!(phone_event(&call).unwrap()["type"], "tool_call");
        let long = TurnEvent::ToolResult {
            tool_use_id: "t1".into(),
            name: "Agent".into(),
            content: "y".repeat(SEG_MAX_RESULT * 2),
            is_error: false,
        };
        let r = phone_event(&long).unwrap();
        assert_eq!(r["type"], "tool_result");
        assert_eq!(
            r["content"].as_str().unwrap().chars().count(),
            SEG_MAX_RESULT
        );
        let child = TurnEvent::Subagent {
            parent_tool_use_id: "t1".into(),
            event: Box::new(TurnEvent::ToolCall {
                id: "c1".into(),
                name: "Read".into(),
                input: json!({"file_path": "/a"}),
            }),
        };
        let s = phone_event(&child).unwrap();
        assert_eq!(s["type"], "subagent");
        assert_eq!(s["event"]["name"], "Read");
        assert!(phone_event(&TurnEvent::TextDelta { text: "w".into() }).is_none());
        assert!(
            phone_event(&TurnEvent::Subagent {
                parent_tool_use_id: "t1".into(),
                event: Box::new(TurnEvent::TextDelta { text: "w".into() }),
            })
            .is_none()
        );
    }

    /// Item 1297a: the model's own compaction reaches the phone's aside,
    /// with its summary (the 1297c report's #20).
    #[test]
    fn the_phone_is_sent_an_asides_compaction_with_its_summary() {
        use crate::turn::TurnEvent;
        let c = phone_event(&TurnEvent::Compacted {
            summary: "what came before".into(),
        })
        .unwrap();
        assert_eq!(c["type"], "compacted");
        assert_eq!(c["summary"], "what came before");
    }
}

#[cfg(test)]
mod cost_summary_tests {
    use super::*;

    fn rec(mode: Option<&str>, cost: f64, est: Option<f64>) -> RequestRecord {
        RequestRecord {
            mode: mode.map(str::to_string),
            cost_usd: Some(cost),
            legacy_est_usd: est,
            cache_read: 100,
            cache_write: 10,
            ..RequestRecord::default()
        }
    }

    /// Per mode, and pinned against legacy over the newest N (his ask
    /// 2026-12-14); a record from before 1265 counts as legacy.
    #[test]
    fn totals_per_mode_and_the_last_pinned_against_legacy() {
        let recs = vec![
            rec(None, 0.30, None),
            rec(Some("pinned"), 0.05, Some(0.25)),
            rec(Some("pinned_updates"), 0.08, Some(0.20)),
            rec(Some("pinned"), 0.04, Some(0.30)),
        ];
        let s = cost_summary(&recs, 2);
        assert_eq!(s.modes["legacy"].requests, 1);
        assert_eq!(s.modes["pinned"].requests, 2);
        assert!((s.modes["pinned"].legacy_est_usd - 0.55).abs() < 1e-9);
        assert_eq!(s.last_estimated, 2);
        assert!((s.last_pinned_cost_usd - 0.12).abs() < 1e-9);
        assert!((s.last_legacy_est_usd - 0.50).abs() < 1e-9);
        // A legacy line round-trips without the new fields.
        let line = serde_json::to_string(&rec(None, 0.1, None)).unwrap();
        assert!(!line.contains("legacy_est_usd") && !line.contains("\"mode\""));
    }
}

#[cfg(test)]
mod away_pin_tests {
    use super::*;
    use nightloom_core::{ChatKind, ChatMode, ContentBlock, Session, SessionEvent, Usage};

    fn reply(s: &mut Session, text: &str, input: u64) {
        s.record(SessionEvent::AssistantMessage {
            model: "claude-opus-5-5".into(),
            blocks: vec![ContentBlock::Text { text: text.into() }],
            stop_reason: Some("end_turn".into()),
            usage: Usage {
                input_tokens: input,
                ..Usage::default()
            },
            cost: None,
            sent_at: None,
            cache_ttl: None,
            cache_key: None,
            at: chrono::Utc::now(),
        });
    }

    fn chat(dir: &Path) -> Session {
        Session::start(dir, ChatMode::Normal, ChatKind::Build).unwrap()
    }

    /// Item 1265: the finished turns are his messages and each turn's last
    /// worded reply; a turn still running is not one; a rewind takes its
    /// turns out.
    #[test]
    fn main_turns_are_finished_turns_as_they_read_now() {
        let dir = std::env::temp_dir().join(format!("nl-1265-{}", uuid::Uuid::new_v4()));
        let mut s = chat(&dir);
        s.record_user("one");
        reply(&mut s, "", 10); // a call round, no words
        reply(&mut s, "first answer", 20);
        s.record_user("two");
        reply(&mut s, "second answer", 30);
        s.record_user("three, running");
        let turns = main_turns(&s);
        assert_eq!(
            turns,
            [
                MainTurn {
                    user: "one".into(),
                    reply: "first answer".into()
                },
                MainTurn {
                    user: "two".into(),
                    reply: "second answer".into()
                },
            ]
        );
        assert_eq!(main_prompt_tokens(&s), 30);
        // Rewound to before "two": one turn left.
        let two = s
            .live_events()
            .into_iter()
            .find(|(_, e)| matches!(e, SessionEvent::UserMessage { text, .. } if text == "two"))
            .map(|(i, _)| i)
            .unwrap();
        s.rewind(two).unwrap();
        assert_eq!(main_turns(&s).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The updates block: labelled with the reply numbers, each turn in
    /// order (his message, then the reply), nothing when nothing is new.
    #[test]
    fn the_updates_block_is_labelled_and_in_order() {
        let turns: Vec<MainTurn> = (1..=15)
            .map(|i| MainTurn {
                user: format!("main {i}"),
                reply: format!("reply {i}"),
            })
            .collect();
        let (block, n) = updates_block(&turns, 10).unwrap();
        assert_eq!(n, 5);
        assert!(block.starts_with(
            "Meanwhile in the main chat — replies 11–15:\n\n[Main chat, reply 11]\nThe user wrote:\nmain 11\n\nThe reply:\nreply 11\n\n[Main chat, reply 12]"
        ));
        let at = |s: &str| block.find(s).unwrap();
        assert!(at("main 14") < at("[Main chat, reply 15]"));
        assert!(block.ends_with(
            "reply 15\n\n(End of the main chat's updates. The user's message in this aside follows.)"
        ));
        assert!(!block.contains("main 10"));
        let (one, n) = updates_block(&turns, 14).unwrap();
        assert_eq!(n, 1);
        assert!(one.starts_with("Meanwhile in the main chat — reply 15:"));
        let bare = [MainTurn {
            user: " ".into(),
            reply: String::new(),
        }];
        let (b, _) = updates_block(&bare, 0).unwrap();
        assert!(b.contains("(empty message)") && b.contains("(no text — tool calls only)"));
        assert_eq!(updates_block(&turns, 15), None);
        // A main chat rewound below the thread's point: nothing new.
        assert_eq!(updates_block(&turns, 20), None);
        assert_eq!(
            with_updates(Some("B"), "why?"),
            "B\n\nwhy?",
            "the block goes before his words"
        );
        assert_eq!(with_updates(None, "why?"), "why?");
        assert!(rough_tokens(&block) > 0);
    }

    /// The thread's pin round-trips in the Mac's names; the Mac's `cli` on
    /// its stored thread is read, an empty one is none.
    #[test]
    fn the_pin_is_kept_in_the_macs_names() {
        let t = AwayThread {
            key: "k".into(),
            cli: Some(AwayCli {
                session: Some("s".into()),
                base_session: Some("b".into()),
                base_at: Some("u".into()),
                base_tokens: Some(9),
                sync: Some(3),
            }),
            ..AwayThread::default()
        };
        let v = serde_json::to_value(&t).unwrap();
        assert_eq!(v["cli"]["baseSession"], "b");
        assert_eq!(v["cli"]["sync"], 3);
        assert_eq!(serde_json::from_value::<AwayThread>(v).unwrap(), t);
        let old = serde_json::to_value(AwayThread::default()).unwrap();
        assert!(
            old.get("cli").is_none(),
            "a thread before 1265 keeps its shape"
        );
        let mac = serde_json::json!({"uid": "x", "cli": {"baseAt": "u-7", "sync": 4}});
        let c = AwayCli::of_mac(Some(&mac)).unwrap();
        assert_eq!((c.base_at.as_deref(), c.sync), (Some("u-7"), Some(4)));
        assert_eq!(AwayCli::of_mac(Some(&serde_json::json!({"cli": {}}))), None);
        assert_eq!(AwayCli::of_mac(Some(&serde_json::json!({}))), None);
    }
}

#[cfg(test)]
mod limit_cards_1317 {
    use super::*;
    use serde_json::json;

    fn mac_doc(limit: bool) -> serde_json::Value {
        let mut last = json!({"question": "go on", "answer": "part", "cancelled": false});
        if limit {
            last["limit"] = json!({
                "session": "chat-1", "resetsAtMs": 1_900_000_000_000_i64, "window": "five_hour",
                "text": "You've hit your limit", "subagents": ["t9"], "hitAtMs": 1_899_990_000_000_i64,
                "agents": [{"tool_use_id": "t9", "agent_id": "a9", "description": "scan", "status": "running"}],
            });
        }
        json!({
            "open": [
                {"uid": "u1", "turns": [{"question": "first", "answer": "one"}, last]},
                {"uid": "u2", "turns": [{"question": "other", "answer": "fine"}]},
            ],
            "past": [],
        })
    }

    #[test]
    fn a_mac_stopped_exchange_carries_its_card_after_a_reload() {
        let mac = mac_doc(true);
        let away = AwayDoc::default();
        let mut rows = rows_with_away(Some(&mac), &away, &Default::default());
        let view = open_view(Some(&mac), &away);
        attach_limit_cards(&mut rows, Some(&mac), &view, "chat-1", |_| None);
        let carded: Vec<_> = rows.iter().filter(|r| r.get("limit").is_some()).collect();
        assert_eq!(carded.len(), 1, "{rows:?}");
        let r = carded[0];
        assert_eq!(r["thread"], 1);
        assert_eq!(r["question"], "go on");
        let l = &r["limit"];
        assert_eq!(l["chat"], "chat-1");
        assert_eq!(l["resets_at"], 1_900_000_000);
        assert_eq!(l["paused_at"], 1_899_990_000);
        assert_eq!(l["window"], "five_hour");
        assert_eq!(l["resume_at"], serde_json::Value::Null);
        assert_eq!(l["agents"][0]["agent_id"], "a9");
    }

    #[test]
    fn no_card_without_a_pause_and_the_away_entry_wins() {
        let mac = mac_doc(false);
        let away = AwayDoc::default();
        let mut rows = rows_with_away(Some(&mac), &away, &Default::default());
        let view = open_view(Some(&mac), &away);
        attach_limit_cards(&mut rows, Some(&mac), &view, "chat-1", |_| None);
        assert!(rows.iter().all(|r| r.get("limit").is_none()), "{rows:?}");
        // This server's own continuation for a thread (by its key) is its card.
        let mut view = view;
        view[1].away_key = Some("k2".into());
        attach_limit_cards(&mut rows, Some(&mac), &view, "chat-1", |k| {
            (k == "k2").then(|| json!({"chat": "chat-1", "resume_at": 5}))
        });
        let carded: Vec<_> = rows.iter().filter(|r| r.get("limit").is_some()).collect();
        assert_eq!(carded.len(), 1);
        assert_eq!(carded[0]["thread"], 2);
        assert_eq!(carded[0]["limit"]["resume_at"], 5);
    }

    #[test]
    fn a_stopped_or_answering_exchange_carries_none() {
        let mut mac = mac_doc(true);
        mac["open"][0]["turns"][1]["cancelled"] = json!(true);
        let away = AwayDoc::default();
        let mut rows = rows_with_away(Some(&mac), &away, &Default::default());
        let view = open_view(Some(&mac), &away);
        attach_limit_cards(&mut rows, Some(&mac), &view, "chat-1", |_| None);
        assert!(rows.iter().all(|r| r.get("limit").is_none()));
    }
}
