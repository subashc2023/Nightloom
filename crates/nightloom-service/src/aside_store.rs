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
    use serde_json::{Value, json};
    fn s(v: Option<&Value>) -> Option<String> {
        v.and_then(Value::as_str).map(str::to_string)
    }
    fn turns(t: &Value) -> Vec<&Value> {
        t.get("turns")
            .and_then(Value::as_array)
            .map(|a| a.iter().collect())
            .unwrap_or_default()
    }
    let mut out = Vec::new();
    let mut past: Vec<&Value> = doc
        .get("past")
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
        for t in turns(thread) {
            out.push(json!({
                "thread": null,
                "key": s(p.get("key")),
                "open": false,
                "name": s(thread.get("name")),
                "quote": s(thread.get("quote").and_then(|q| q.get("text"))),
                "seq": null,
                "question": s(t.get("question")).unwrap_or_default(),
                "answer": s(t.get("answer")).unwrap_or_default(),
                "error": s(t.get("error")),
                "cancelled": t.get("cancelled").and_then(Value::as_bool).unwrap_or(false),
                "asking": false,
                "at": at,
            }));
        }
    }
    let open = doc
        .get("open")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for (i, thread) in open.iter().enumerate() {
        if thread.get("draft").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        for t in turns(thread) {
            out.push(json!({
                "thread": i + 1,
                "key": null,
                "open": true,
                "name": s(thread.get("name")),
                "quote": s(thread.get("quote").and_then(|q| q.get("text"))),
                "seq": null,
                "question": s(t.get("question")).unwrap_or_default(),
                "answer": s(t.get("answer")).unwrap_or_default(),
                "error": s(t.get("error")),
                "cancelled": t.get("cancelled").and_then(Value::as_bool).unwrap_or(false),
                "asking": false,
                "at": null,
            }));
        }
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nightloom-asides-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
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
}
