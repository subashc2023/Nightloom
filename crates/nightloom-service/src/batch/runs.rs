//! The batches the app shows (nightshift item 1278b, 2026-12-15): a run
//! started from a chat — its `batch_llm` tool, or the terminal command in
//! its shell — is one live row in that chat (or that aside), and its end is
//! the app's usual banner and phone push.
//!
//! **Which chat.** Nightloom gives every chat's `claude` process
//! [`CHAT_ENV`] (and an aside's [`ASIDE_ENV`]) from the chat's own folder
//! (`AgentSpec::env_set`); the MCP server, the chat's shell and a detached
//! run all inherit it, so both doors carry the same place with no argument.
//! A run with no chat (his own terminal) is not registered: it is in no
//! chat to show in.
//!
//! **The registry.** `<config>/batches/<id>.json` ([`Entry`]) points at the
//! run's `<out>.progress.json` and names its place; `id` is the output
//! file's (a re-run on the same output is the same row, its banner owed
//! again). The app lists them ([`list`]), stops one ([`stop`]) and marks
//! its end told ([`mark_notified`]), so a relaunch does not tell it twice.
//! Ended runs past [`KEEP_ENDED`] are dropped from the registry (the
//! output and progress files stay).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Progress, alive, read_progress, side_file, write_atomic};

/// The chat a `claude` process runs for (its log id).
pub const CHAT_ENV: &str = "NIGHTLOOM_CHAT_ID";
/// The aside it runs for, when it is one: the aside's folder name
/// (`AsideSeat::dir_for`'s key).
pub const ASIDE_ENV: &str = "NIGHTLOOM_ASIDE";
/// The registry's folder under the config dir.
pub const DIR: &str = "batches";
/// How long an ended run stays listed: a week.
pub const KEEP_ENDED: chrono::Duration = chrono::Duration::days(7);

/// Where a run was started from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub chat: Option<String>,
    pub aside: Option<String>,
}

impl Place {
    /// The place in this process's environment ([`CHAT_ENV`], [`ASIDE_ENV`]).
    pub fn from_env() -> Self {
        Self::of(
            std::env::var(CHAT_ENV).ok().as_deref(),
            std::env::var(ASIDE_ENV).ok().as_deref(),
        )
    }

    /// A place from its two values; anything that is not an id is dropped
    /// (an aside with no chat with it).
    pub fn of(chat: Option<&str>, aside: Option<&str>) -> Self {
        let ok = |v: Option<&str>| {
            v.map(str::trim)
                .filter(|v| crate::store::is_log_id(v))
                .map(str::to_string)
        };
        let chat = ok(chat);
        let aside = chat.as_ref().and(ok(aside));
        Self { chat, aside }
    }

    /// The place of a chat's folder: `<ask>/<chat>` or, for a seated
    /// aside, `<ask>/<chat>/asides/<key>` (`AsideSeat::dir_for`).
    pub fn of_dir(dir: &Path) -> Self {
        fn name(p: Option<&Path>) -> Option<&str> {
            p.and_then(Path::file_name).and_then(|n| n.to_str())
        }
        let parent = dir.parent();
        if name(parent) == Some("asides") {
            Self::of(name(parent.and_then(Path::parent)), name(Some(dir)))
        } else {
            Self::of(name(Some(dir)), None)
        }
    }
}

/// One registry file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub progress: PathBuf,
    pub chat: String,
    #[serde(default)]
    pub aside: Option<String>,
    /// The end was told (banner and push), or nobody is owed it.
    #[serde(default)]
    pub notified: bool,
}

/// The registry id of an output file: FNV-1a over its path, in hex — the
/// same in the run, the desktop and the phone's server.
pub fn id_of(out: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in out.to_string_lossy().as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Register a run that is starting (its banner owed again). Nothing for a
/// run with no chat.
pub fn register(dir: &Path, out: &Path, place: &Place) -> Result<(), String> {
    let Some(chat) = place.chat.clone() else {
        return Ok(());
    };
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let e = Entry {
        progress: side_file(out, "progress.json"),
        chat,
        aside: place.aside.clone(),
        notified: false,
    };
    let bytes = serde_json::to_vec_pretty(&e).map_err(|e| e.to_string())?;
    write_atomic(&dir.join(format!("{}.json", id_of(out))), &bytes)
}

/// One run as the app shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub chat: String,
    pub aside: Option<String>,
    pub out: PathBuf,
    pub model: String,
    /// `running`, `done`, `stopped`, `failed`, or `died` (its process is
    /// gone while the file still says running).
    pub state: String,
    /// The run's rows to ask, and how many it has asked.
    pub to_ask: usize,
    pub asked: usize,
    pub answered: usize,
    pub errors: usize,
    pub spent_usd: f64,
    pub file_spent_usd: f64,
    pub max_usd: f64,
    /// Whether the money is real (an OpenRouter model), not his plan.
    pub paid: bool,
    pub started: String,
    pub updated: String,
    pub notified: bool,
    pub stop_reason: Option<String>,
    pub last_error: Option<String>,
    /// The run's one-paragraph summary, as `batch status` prints it.
    pub summary: String,
}

impl Row {
    pub fn ended(&self) -> bool {
        self.state != "running"
    }
    /// Whether the end is bad news: an error stop or a dead process.
    pub fn failed(&self) -> bool {
        matches!(self.state.as_str(), "failed" | "died")
    }
}

fn row_of(id: String, e: &Entry, mut p: Progress, alive_now: impl Fn(u32) -> bool) -> Row {
    if p.state == "running" && !alive_now(p.pid) {
        p.state = "died".into();
        p.stop_reason
            .get_or_insert_with(|| "the run's process is gone; run it again to resume".into());
    }
    let paid = super::EngineKind::of(&p.model) == super::EngineKind::OpenRouter;
    Row {
        id,
        chat: e.chat.clone(),
        aside: e.aside.clone(),
        out: p.out.clone(),
        model: p.model.clone(),
        state: p.state.clone(),
        to_ask: p.to_ask,
        asked: p.asked,
        answered: p.answered,
        errors: p.errors,
        spent_usd: p.spent_usd,
        file_spent_usd: p.file_spent_usd,
        max_usd: p.max_usd,
        paid,
        started: p.started.clone(),
        updated: p.updated.clone(),
        notified: e.notified,
        stop_reason: p.stop_reason.clone(),
        last_error: p.last_error.clone(),
        summary: p.summary(),
    }
}

fn entries(dir: &Path) -> Vec<(String, Entry)> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for f in rd.flatten() {
        let path = f.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Some(e) = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Entry>(&b).ok())
        {
            out.push((id.to_string(), e));
        }
    }
    out
}

/// Every registered run, oldest first. An entry whose progress file is
/// gone, or that ended more than [`KEEP_ENDED`] ago, is dropped from the
/// registry here.
pub fn list(dir: &Path) -> Vec<Row> {
    list_with(dir, chrono::Local::now().fixed_offset(), alive)
}

pub fn list_with(
    dir: &Path,
    now: chrono::DateTime<chrono::FixedOffset>,
    alive_now: impl Fn(u32) -> bool + Copy,
) -> Vec<Row> {
    let mut rows = Vec::new();
    for (id, e) in entries(dir) {
        let file = dir.join(format!("{id}.json"));
        let Some(p) = read_progress(&e.progress) else {
            // Not written yet (a run that is starting) is kept a minute.
            let young = std::fs::metadata(&file)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|d| d < std::time::Duration::from_secs(60));
            if !young {
                let _ = std::fs::remove_file(&file);
            }
            continue;
        };
        let row = row_of(id, &e, p, alive_now);
        let old = chrono::DateTime::parse_from_rfc3339(&row.updated)
            .is_ok_and(|t| now.signed_duration_since(t) > KEEP_ENDED);
        if row.ended() && old {
            let _ = std::fs::remove_file(&file);
            continue;
        }
        rows.push(row);
    }
    rows.sort_by(|a, b| a.started.cmp(&b.started).then(a.id.cmp(&b.id)));
    rows
}

fn entry(dir: &Path, id: &str) -> Result<Entry, String> {
    if !crate::store::is_log_id(id) {
        return Err("no such batch".into());
    }
    std::fs::read(dir.join(format!("{id}.json")))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or_else(|| "no such batch".into())
}

/// Mark a run's end told. Idempotent.
pub fn mark_notified(dir: &Path, id: &str) -> Result<(), String> {
    let mut e = entry(dir, id)?;
    if e.notified {
        return Ok(());
    }
    e.notified = true;
    let bytes = serde_json::to_vec_pretty(&e).map_err(|e| e.to_string())?;
    write_atomic(&dir.join(format!("{id}.json")), &bytes)
}

/// Ask a registered run to send no more rows (the `<out>.stop` file, as
/// `batch stop` does).
pub fn stop(dir: &Path, id: &str) -> Result<String, String> {
    let e = entry(dir, id)?;
    stop_entry(&e)
}

fn stop_entry(e: &Entry) -> Result<String, String> {
    let p = read_progress(&e.progress).ok_or("the batch has no progress file")?;
    super::cli::stop(&p.out)
}

/// Whose runs a caller may list and stop (1278c): a chat — its own runs
/// and its asides' (the phone's aside sheet is the chat's) — or, with
/// `aside`, only the runs that one aside started. The aside is its folder
/// key (`AsideSeat::dir_for`), as the registry holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scope<'a> {
    pub chat: &'a str,
    pub aside: Option<&'a str>,
}

impl Scope<'_> {
    fn holds(&self, chat: &str, aside: Option<&str>) -> bool {
        chat == self.chat && self.aside.is_none_or(|a| aside == Some(a))
    }
}

/// [`list`], only the runs `scope` may see.
pub fn list_for(dir: &Path, scope: Scope<'_>) -> Vec<Row> {
    list(dir)
        .into_iter()
        .filter(|r| scope.holds(&r.chat, r.aside.as_deref()))
        .collect()
}

/// [`stop`], only for a run `scope` may stop; another chat's run reads as
/// no such batch (its id says nothing to this caller).
pub fn stop_for(dir: &Path, id: &str, scope: Scope<'_>) -> Result<String, String> {
    let e = entry(dir, id)?;
    if !scope.holds(&e.chat, e.aside.as_deref()) {
        return Err("no such batch".into());
    }
    stop_entry(&e)
}
