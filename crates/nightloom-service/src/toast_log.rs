//! Every toast and notification, written down (nightshift item 1075, his
//! "3 notifications … two of them disappeared before i can screenshot",
//! 2026-12-01; "there should be a way for you to be able to read all the
//! information that comes up … put that in like a separate file").
//!
//! Two files under `<config>/logs/`, one JSON line per notice:
//!
//! - `toasts-errors.jsonl` — a failure, a refusal, a thing not done: what a
//!   bug hunt needs (a failed cache ping, a canary, a send that did not go);
//! - `toasts-info.jsonl` — the routine rest (a chat has a question, a turn
//!   ended, a pass finished).
//!
//! The window's toasts (every window: the main one and the asides'), the
//! macOS banners the backend posts, the phone page's toasts (through
//! `POST /api/toast-log`) and the pushes to his phone all come here. The
//! window's notification history (the bell's "Toasts" tab) reads both files
//! back, newest first ([`recent`]). Past [`MAX_BYTES`] a file moves to
//! `.1` (one kept). Best effort: a failed write is dropped, never an error
//! a toast could raise in turn.
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

pub const ERRORS_FILE: &str = "toasts-errors.jsonl";
pub const INFO_FILE: &str = "toasts-info.jsonl";
/// A file past this many bytes moves to `<name>.1` before the next write.
pub const MAX_BYTES: u64 = 2_000_000;
/// One notice's text is kept to this many characters.
pub const MAX_TEXT: usize = 4000;

/// Which file a notice goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Error,
    Info,
}

/// One notice, as the files keep it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Local wall time, 12-hour (`2026-12-01 4:08:12 PM`), for a reader.
    pub time: String,
    /// Milliseconds since the epoch, for sorting.
    pub at_ms: i64,
    pub text: String,
    pub kind: Kind,
    /// Where it showed: `window` (a toast in a Mac window; `aside` for an
    /// aside's own window), `banner` (macOS), `phone` (the phone page's
    /// toast), `push` (a push to his phone).
    pub source: String,
    /// A banner's title, or a toast's button ("Undo", "Resume"), when it had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// Whether `text` says something went wrong — the same words the window's
/// `isImportantToast` keeps a toast longest for (`state/toasts.svelte.ts`),
/// so a backend notice files where its toast would.
pub fn looks_like_error(text: &str) -> bool {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(
            r"(?i)\b(not sent|not taken|not filed|not saved|not done|failed|failure|error|could not|couldn't|cannot|can't|unable|refused|denied|blocked|did not|didn't|wasn't|won't|no longer|lost|missing|invalid|expired|timed out|rate limit|limit reached)\b",
        )
        .expect("a fixed pattern")
    })
    .is_match(text)
}

fn local_time(ms: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|t| t.format("%Y-%m-%d %-I:%M:%S %p").to_string())
        .unwrap_or_default()
}

/// A new entry stamped now. `kind` `None`: decided by [`looks_like_error`]
/// over the title and text.
pub fn entry(text: &str, kind: Option<Kind>, source: &str, title: Option<&str>) -> Entry {
    let at_ms = chrono::Utc::now().timestamp_millis();
    let text: String = text.chars().take(MAX_TEXT).collect();
    let kind = kind.unwrap_or_else(|| {
        if looks_like_error(&text) || title.is_some_and(looks_like_error) {
            Kind::Error
        } else {
            Kind::Info
        }
    });
    Entry {
        time: local_time(at_ms),
        at_ms,
        text,
        kind,
        source: source.chars().take(40).collect(),
        title: title.map(|t| t.chars().take(400).collect()),
    }
}

pub fn logs_dir() -> Option<PathBuf> {
    crate::project::config_dir().map(|c| c.join("logs"))
}

fn file_for(dir: &Path, kind: Kind) -> PathBuf {
    dir.join(match kind {
        Kind::Error => ERRORS_FILE,
        Kind::Info => INFO_FILE,
    })
}

/// Append `e` to its file under `dir`, moving a full file to `.1` first.
pub fn append_in(dir: &Path, e: &Entry) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = file_for(dir, e.kind);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let mut old = path.clone().into_os_string();
        old.push(".1");
        let _ = std::fs::rename(&path, PathBuf::from(old));
    }
    let line = serde_json::to_string(e).map_err(std::io::Error::other)?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    writeln!(f, "{line}")
}

/// Log a notice under the config folder; failures are dropped (a line on
/// stderr says so).
pub fn log(text: &str, kind: Option<Kind>, source: &str, title: Option<&str>) {
    let Some(dir) = logs_dir() else {
        return;
    };
    if let Err(err) = append_in(&dir, &entry(text, kind, source, title)) {
        eprintln!("toast-log: not written to {}: {err}", dir.display());
    }
}

fn read_file(path: &Path) -> Vec<Entry> {
    let Ok(f) = std::fs::File::open(path) else {
        return Vec::new();
    };
    std::io::BufReader::new(f)
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_str(&l).ok())
        .collect()
}

/// The newest `limit` notices of both files under `dir` (their `.1`
/// copies too), newest first.
pub fn recent_in(dir: &Path, limit: usize) -> Vec<Entry> {
    let mut all = Vec::new();
    for name in [ERRORS_FILE, INFO_FILE] {
        all.extend(read_file(&dir.join(format!("{name}.1"))));
        all.extend(read_file(&dir.join(name)));
    }
    all.sort_by_key(|e| std::cmp::Reverse(e.at_ms));
    all.truncate(limit);
    all
}

/// [`recent_in`] under the config folder.
pub fn recent(limit: usize) -> Vec<Entry> {
    logs_dir().map(|d| recent_in(&d, limit)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nightloom-1075-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_failure_files_as_an_error_and_a_routine_notice_as_info() {
        assert!(looks_like_error(
            "Cache ping failed: the chat's process ended"
        ));
        assert!(looks_like_error(
            "Claude Code 2.1.332 may no longer honour the 758 switch"
        ));
        assert!(!looks_like_error("Scorer review has a question for you"));
        assert_eq!(
            entry("Not sent: offline", None, "window", None).kind,
            Kind::Error
        );
        assert_eq!(entry("Copied", None, "window", None).kind, Kind::Info);
        // A banner whose title carries the failure files as an error.
        assert_eq!(
            entry("Open it to see why", None, "banner", Some("A turn failed")).kind,
            Kind::Error
        );
        // The caller's word wins.
        assert_eq!(
            entry("Copied", Some(Kind::Error), "window", None).kind,
            Kind::Error
        );
    }

    #[test]
    fn notices_go_to_their_two_files_and_read_back_newest_first() {
        let dir = scratch("two");
        let mut a = entry("first, routine", Some(Kind::Info), "window", None);
        a.at_ms = 1;
        let mut b = entry("second, failed", Some(Kind::Error), "phone", None);
        b.at_ms = 2;
        let mut c = entry("third, routine", Some(Kind::Info), "banner", Some("Done"));
        c.at_ms = 3;
        for e in [&a, &b, &c] {
            append_in(dir.as_path(), e).unwrap();
        }
        let errors = std::fs::read_to_string(dir.as_path().join(ERRORS_FILE)).unwrap();
        let info = std::fs::read_to_string(dir.as_path().join(INFO_FILE)).unwrap();
        assert_eq!(errors.lines().count(), 1);
        assert_eq!(info.lines().count(), 2);
        assert!(errors.contains("second, failed") && errors.contains("\"source\":\"phone\""));
        let back = recent_in(dir.as_path(), 10);
        assert_eq!(
            back.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            ["third, routine", "second, failed", "first, routine"]
        );
        assert_eq!(recent_in(dir.as_path(), 2).len(), 2);
    }

    #[test]
    fn a_full_file_moves_aside_and_is_still_read() {
        let dir = scratch("full");
        let path = dir.as_path().join(INFO_FILE);
        let mut old = entry("old", Some(Kind::Info), "window", None);
        old.at_ms = 1;
        let mut big = serde_json::to_string(&old).unwrap();
        big.push('\n');
        let pad = " ".repeat(MAX_BYTES as usize + 1);
        std::fs::write(&path, format!("{big}{pad}\n")).unwrap();
        let mut new = entry("new", Some(Kind::Info), "window", None);
        new.at_ms = 2;
        append_in(dir.as_path(), &new).unwrap();
        assert!(dir.as_path().join(format!("{INFO_FILE}.1")).is_file());
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 1);
        let back = recent_in(dir.as_path(), 10);
        assert_eq!(
            back.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            ["new", "old"]
        );
    }

    #[test]
    fn a_long_text_is_cut() {
        let e = entry(&"x".repeat(MAX_TEXT + 50), None, "window", None);
        assert_eq!(e.text.chars().count(), MAX_TEXT);
    }
}
