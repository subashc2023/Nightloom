//! Auto-compact on the away server for the chats it keeps warm (nightshift
//! item 1063b step 4): the Mac's rule ([`crate::auto_compact::decide`],
//! with `kept_warm` from the server's own schedule) and the Mac's fixes
//! (`ask_ledger(strict = true)`, `finish_with(strict = true)`), written
//! into the kit's folder; the Mac applies it on return only if its chat
//! has not moved.
//!
//! **What the server makes.** Once a held chat's keep-warm run is over
//! (cap, sleep, switched off) and its cache is [`crate::auto_compact::LEAD_MS`]
//! from going cold, [`tick`] plans the compaction from the kit's session
//! copy and a copy of the Mac's compaction folder (carried in the kit's
//! [`Extra`], so a second compaction merges as the Mac's would), asks for
//! the ledger (at most twice, all five sections), and finishes it into
//! `<home>/warm/kits/<chat>/compact/`:
//!
//! ```text
//! compact/folder/      record.txt, ledger.md, his-messages.txt, compact.json …
//! compact/result.json  what it was made from, the ledger reply, every attempt
//! ```
//!
//! Nothing is written into the mirror, a CLI session file or another
//! chat's folder. A failed compaction leaves the kit as it was and says why
//! in `result.json`. Once the cache is cold the server makes none (the Mac
//! compacts when it wakes, by its own rule): nothing keeps the machine up
//! or the session copy kept for a compaction past that moment.
//!
//! **What the Mac applies.** A compaction writes no CLI session file (the
//! next message starts a fresh session from the seed: `compact_chat`
//! records the seed and clears the resume), so the Mac takes only the
//! ledger reply, and — when the chat is still on the same CLI session with
//! the same replies and his same messages, and is idle — runs its own
//! compaction's last half with it: it plans from its own session file and
//! folder (the request must hash to what the server sent: [`replan`]),
//! finishes, and records the compaction with trigger `fly`. Undo is the
//! Mac's own. A chat that moved discards it ([`unmoved`]).
//!
//! The model call goes through an [`Asker`] ([`cli_asker`] in use, a fake
//! in tests); tests make no request.

use crate::auto_compact::{self, Asked, Attempt, Decision, Facts, Why};
use crate::compact_ledger::{self, Folder, Plan};
use crate::compact_telemetry::{Request, sha256};
use crate::fly_warm::{FileKind, Kit};
use crate::fly_warm_server::{FlyWarm, KitState};
use crate::keep_warm::Step;
use nightloom_core::{Session, SessionEvent};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

/// `<kit dir>/compact`.
pub const DIR: &str = "compact";
/// `<kit dir>/compact/result.json`.
pub const RESULT: &str = "result.json";
/// `<kit dir>/compact/folder`: the compaction folder the server finished.
pub const FOLDER: &str = "folder";
/// The most the Mac's compaction folder may add to a kit (its state, the
/// record's ids, the ledger). `kit.json` is read at every look, and its
/// route takes 32 MB; over this the server never compacts the chat (the
/// Mac's own rule still does).
pub const EXTRA_MAX: usize = 1024 * 1024;
/// A compaction the server started and never finished (it was stopped)
/// is offered to the Mac as failed after this long; while younger it
/// keeps the machine up.
pub const STALE_MS: i64 = 15 * 60_000;
/// The `surface` of a Fly compaction's telemetry line.
pub const SURFACE: &str = "fly";

/// What [`crate::fly_warm::KitCompact::extra`] carries: the Mac's
/// compaction folder as it stood when the kit was made, and the Mac's two
/// pass settings (recorded only: the server's request always runs in safe
/// mode — `ledger_spec` — on the server's own subscription login).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extra {
    /// `compact.json`, `record-ids.txt` and `ledger.md`, when present.
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub ids: Option<String>,
    #[serde(default)]
    pub ledger: Option<String>,
    #[serde(default)]
    pub safe_mode: bool,
    #[serde(default = "yes")]
    pub use_subscription: bool,
    /// Why the server must not compact this chat (the folder was too big
    /// or could not be read).
    #[serde(default)]
    pub refused: Option<String>,
    /// The chat's helper logs cut to their file calls
    /// ([`compact_ledger::helper_calls`]: paths and times, nothing else),
    /// so the server's working set counts them as the Mac's does (item
    /// 1101). `None`: not sent (an older Mac, or over [`EXTRA_MAX`] with
    /// the folder) — the server counts the chat alone, and the Mac's
    /// re-plan, whose working set is the one kept, counts them anyway.
    #[serde(default)]
    pub helpers: Option<Vec<String>>,
}

fn yes() -> bool {
    true
}

/// The kit's `compact.extra` for chat `chat` in `workspace`, without its
/// helpers (see [`kit_extra_with`]).
pub fn kit_extra(
    workspace: &Path,
    chat: &str,
    safe_mode: bool,
    use_subscription: bool,
) -> serde_json::Value {
    kit_extra_with(workspace, chat, &[], safe_mode, use_subscription)
}

/// The kit's `compact.extra` for chat `chat` in `workspace` (the Mac's
/// half; the shell calls it when it fills `KitCompact`). `helpers`: the
/// text of the chat's helper logs ([`compact_ledger::helper_logs`]); the
/// kit carries only their file calls, and leaves them out (the folder
/// still goes) when the two together are over [`EXTRA_MAX`].
pub fn kit_extra_with(
    workspace: &Path,
    chat: &str,
    helpers: &[String],
    safe_mode: bool,
    use_subscription: bool,
) -> serde_json::Value {
    kit_extra_on(
        Folder::new(compact_ledger::compact_dir(workspace, chat)),
        helpers,
        safe_mode,
        use_subscription,
    )
}

/// [`kit_extra_with`] for the folder as the chat lives on it (item 1114:
/// [`Folder::live`] with the chat log's live compaction): the kit carries
/// that compaction's ledger and the record ids it had seen, so the
/// server's plan is the Mac's ([`replan`] with the same folder).
pub fn kit_extra_on(
    folder: Folder,
    helpers: &[String],
    safe_mode: bool,
    use_subscription: bool,
) -> serde_json::Value {
    let read = |p: PathBuf| -> Result<Option<String>, String> {
        match std::fs::read_to_string(&p) {
            Ok(t) => Ok(Some(t)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", p.display())),
        }
    };
    let mut x = Extra {
        safe_mode,
        use_subscription,
        ..Extra::default()
    };
    match (
        read(folder.state_file()),
        read(folder.ids_file()),
        read(folder.ledger()),
    ) {
        (Ok(state), Ok(ids), Ok(ledger)) => {
            let size = [&state, &ids, &ledger]
                .iter()
                .map(|t| t.as_ref().map_or(0, String::len))
                .sum::<usize>();
            if size > EXTRA_MAX {
                x.refused = Some(format!(
                    "the chat's compaction folder is {} KB, over the {} KB a kit carries",
                    size >> 10,
                    EXTRA_MAX >> 10
                ));
            } else {
                // Item 1114: what the chat lives on, not a lifted newest.
                let base = folder.base();
                let ids = match (ids, base.ids) {
                    (Some(t), Some(n)) => Some(
                        t.lines()
                            .take(n)
                            .map(|l| format!("{l}\n"))
                            .collect::<String>(),
                    ),
                    (t, _) => t,
                };
                (x.state, x.ids, x.ledger) = (state, ids, base.ledger);
                let calls = compact_ledger::helper_calls(helpers);
                if size + calls.iter().map(String::len).sum::<usize>() <= EXTRA_MAX {
                    x.helpers = Some(calls);
                }
            }
        }
        (a, b, c) => {
            x.refused = [a.err(), b.err(), c.err()].into_iter().flatten().next();
        }
    }
    serde_json::to_value(x).unwrap_or_default()
}

/// The chat's replies and his messages: what "has not moved" counts (the
/// Mac's compaction, `compact_cc.rs`, and the kit's `KitCompact` use this
/// one definition).
pub fn counts(session: &Session) -> (usize, usize) {
    let his = session
        .events()
        .iter()
        .filter(|e| matches!(e, SessionEvent::UserMessage { .. }))
        .count();
    (crate::cache_miss::assistant_count(session), his)
}

/// One ledger request as the server sent it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AttemptOut {
    pub n: u32,
    pub reply: Option<String>,
    pub error: Option<String>,
    pub refused: Option<String>,
    pub request: Option<Request>,
}

/// The Mac's answer to an offered compaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    pub made_ms: i64,
    pub at_ms: i64,
    /// Applied to the chat; false when discarded (or a failure noted).
    pub applied: bool,
    #[serde(default)]
    pub why: Option<String>,
}

/// `compact/result.json`: one compaction the server tried for a kit.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FlyResult {
    pub chat: String,
    /// When it started (unix ms): the compaction's id.
    pub made_ms: i64,
    /// False while it runs; a result never finished is a stopped server.
    pub finished: bool,
    pub ok: bool,
    #[serde(default)]
    pub reason: Option<String>,
    /// What it was made from: the reply, the CLI session, the chat's
    /// counts ([`counts`]), its context, the Mac's clock offset.
    pub reply_sent_ms: i64,
    pub session_id: String,
    pub replies: usize,
    pub his_messages: usize,
    pub context: u64,
    pub utc_offset_s: i32,
    pub workspace: String,
    #[serde(default)]
    pub model: Option<String>,
    /// The session copy it read.
    pub source_bytes: u64,
    pub source_sha256: String,
    /// The ledger request's text, by hash (the Mac's must match).
    pub request_sha256: String,
    pub n: usize,
    pub merge: bool,
    pub span_turns: u32,
    pub record_turns: u32,
    #[serde(default)]
    pub turn: Option<String>,
    pub working: Vec<serde_json::Value>,
    /// The kept reply (only when `ok`).
    #[serde(default)]
    pub reply: Option<String>,
    pub attempts: Vec<AttemptOut>,
    pub retries: u32,
    pub sections_ok: bool,
    pub ledger_chars: usize,
    /// Every request's cost, summed.
    #[serde(default)]
    pub cost_usd: Option<f64>,
    pub total_ms: u64,
    #[serde(default)]
    pub taken: Option<Taken>,
}

impl FlyResult {
    /// The figures of the request whose reply was kept (or the last).
    pub fn last_request(&self) -> Request {
        self.attempts
            .iter()
            .rev()
            .find_map(|a| a.request.clone())
            .unwrap_or_default()
    }
}

/// One ledger request for an [`Asker`].
#[derive(Debug, Clone)]
pub struct LedgerJob {
    pub n: u32,
    pub request: String,
    /// Cancelled by the Mac's heartbeat or [`LEDGER_WALL`] (review fix 7).
    pub cancel: tokio_util::sync::CancellationToken,
}

/// The longest a server compaction's ledger requests may take, both
/// attempts together: under [`STALE_MS`], so a compaction ends (failed)
/// before it would be offered as stopped (review fix 7).
pub const LEDGER_WALL: std::time::Duration =
    std::time::Duration::from_millis(STALE_MS as u64 - 60_000);

/// Its answer.
#[derive(Debug, Clone, Default)]
pub struct LedgerAnswer {
    pub text: String,
    pub is_error: bool,
    pub figures: Request,
}

pub type AskFuture = Pin<Box<dyn Future<Output = Result<LedgerAnswer, String>> + Send>>;
/// What sends one ledger request: the CLI ([`cli_asker`]) or a test's fake.
pub type Asker = Arc<dyn Fn(LedgerJob) -> AskFuture + Send + Sync>;

/// The ledger request through the server's own `claude` `binary`, on the
/// server's subscription login (`CLAUDE_CODE_OAUTH_TOKEN`, as its Away
/// chats run; an inherited API key is kept out): `compact_ledger::ledger_spec`
/// as on the Mac — Sonnet, no tools, one turn, no session kept, safe mode's
/// empty `--setting-sources` and `--strict-mcp-config` — from an empty
/// scratch folder of its own.
pub fn cli_asker(binary: String) -> Asker {
    Arc::new(move |job: LedgerJob| {
        let binary = binary.clone();
        Box::pin(async move {
            // A test that reaches the real asker (through `tick`) sends no
            // model request: tests use `tick_with` and a fake.
            if cfg!(test) {
                return Err("no ledger request from a test".to_string());
            }
            ask_cli(binary, job).await
        })
    })
}

/// [`cli_asker`]'s request itself. Item 1063 (2026-12-08): apart so the
/// by-hand end-to-end proof (an ignored test) sends the very request the
/// server sends.
async fn ask_cli(binary: String, job: LedgerJob) -> Result<LedgerAnswer, String> {
    if job.cancel.is_cancelled() {
        return Err("cancelled: the Mac is back, or the ledger ran over its time".to_string());
    }
    let scratch = std::env::temp_dir().join("nightloom-fly-compact-ledger");
    std::fs::create_dir_all(&scratch).map_err(|e| format!("no scratch folder: {e}"))?;
    let pass = crate::PassSpec::new(binary, Vec::new());
    let spec = compact_ledger::ledger_spec(&pass, &scratch);
    let sent = std::time::Instant::now();
    let outcome = crate::ClaudeCodeAgent::new(spec)
        .run_turn(job.request.as_str(), &job.cancel, &mut |_| {})
        .await
        .map_err(|e| e.to_string())?;
    Ok(LedgerAnswer {
        figures: Request::from_usage(
            outcome.model.clone(),
            &outcome.usage,
            outcome.cost_usd,
            sent.elapsed().as_millis() as u64,
        ),
        is_error: outcome.is_error,
        text: outcome.text,
    })
}

fn dir_of(server: &FlyWarm, chat: &str) -> PathBuf {
    server.kit_dir(chat).join(DIR)
}

fn read_result(dir: &Path) -> Option<FlyResult> {
    let text = std::fs::read_to_string(dir.join(RESULT)).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_in(dir: &Path, r: &FlyResult) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(RESULT);
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(r).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// The compaction the server holds for `chat`, if any.
pub fn result(server: &FlyWarm, chat: &str) -> Option<FlyResult> {
    read_result(&dir_of(server, chat))
}

/// A chat id as the warm routes take one (it names a folder).
fn chat_ok(chat: &str) -> bool {
    !chat.is_empty()
        && chat.len() <= 128
        && chat.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// `r` is this kit's: the same reply on the same CLI session.
fn for_kit(r: &FlyResult, kit: &Kit) -> bool {
    r.reply_sent_ms == kit.reply.sent_ms && r.session_id == kit.session_id
}

/// `r` is still running (started, not finished, not yet taken for a
/// stopped server).
fn running(r: &FlyResult, now: i64) -> bool {
    !r.finished && now - r.made_ms < STALE_MS
}

/// The compaction made for `kit` and not yet taken by the Mac, for the
/// heartbeat's answer; `Null` when there is none. The Mac fetches the
/// whole result (`GET /sync/warm/compact/<chat>`) and answers
/// (`POST /sync/warm/compact/<chat>/taken`).
pub fn pending(server: &FlyWarm, kit: &Kit) -> serde_json::Value {
    pending_at(server, kit, chrono::Utc::now().timestamp_millis())
}

/// [`pending`] at `now`.
pub fn pending_at(server: &FlyWarm, kit: &Kit, now: i64) -> serde_json::Value {
    let Some(r) = result(server, &kit.chat) else {
        return serde_json::Value::Null;
    };
    if !for_kit(&r, kit) || r.taken.is_some() || running(&r, now) {
        return serde_json::Value::Null;
    }
    serde_json::json!({
        "made_ms": r.made_ms,
        "ok": r.ok && r.finished,
        "reply_sent_ms": r.reply_sent_ms,
        "session_id": r.session_id,
    })
}

/// The whole result for the Mac (only the held kit's, only once), with a
/// stopped one marked failed.
pub fn offer(server: &FlyWarm, chat: &str, now: i64) -> Option<FlyResult> {
    if !chat_ok(chat) {
        return None;
    }
    let kit = server.kit(chat)?;
    let mut r = result(server, chat)?;
    if !for_kit(&r, &kit) || r.taken.is_some() || running(&r, now) {
        return None;
    }
    if !r.finished {
        r.ok = false;
        r.reply = None;
        r.reason = Some("the server stopped before the compaction finished".into());
    }
    Some(r)
}

/// The Mac took (applied or discarded) the compaction `made_ms`; it is
/// offered no more. The folder stays until the kit goes.
pub fn take(server: &FlyWarm, chat: &str, t: Taken) -> Result<(), String> {
    if !chat_ok(chat) {
        return Err("not a chat id".into());
    }
    let dir = dir_of(server, chat);
    let mut r = read_result(&dir).ok_or("no compaction for this chat")?;
    if r.made_ms != t.made_ms {
        return Err("not the compaction this server holds".into());
    }
    r.taken = Some(t);
    save_in(&dir, &r)
}

/// Why the server will not compact `kit`, before the rule is asked: the
/// server's switch, the session copy, his switch and the Mac's folder.
///
/// Item 1063 (2026-12-08): **not** the pings' guards ([`FlyWarm::refusal`],
/// [`FlyWarm::stopped`]). Those are about running his Claude Code setup
/// here (config files, MCP stubs, the same CLI version and time zone);
/// the ledger runs in safe mode from an empty folder and needs none of
/// it. With them, an unarmed kit (an MCP server that did not answer, a
/// CLI update on the Mac) or one missed ping anywhere left every chat to
/// go cold uncompacted while the Mac was closed.
fn guard(server: &FlyWarm, kit: &Kit, extra: &Extra) -> Result<(), String> {
    if !server.enabled() {
        return Err("off".into());
    }
    match kit.files.iter().find(|f| f.kind == FileKind::Session) {
        Some(f) if server.present(&kit.chat, f) => {}
        Some(f) => return Err(format!("the kit's file {} has not arrived", f.rel)),
        None => return Err("the kit carries no session file".into()),
    }
    if !kit.compact.on {
        return Err("auto-compact is off for this chat".into());
    }
    if let Some(why) = &extra.refused {
        return Err(why.clone());
    }
    Ok(())
}

fn extra_of(kit: &Kit) -> Extra {
    if kit.compact.extra.is_null() {
        return Extra {
            use_subscription: true,
            refused: Some("the Mac sent no compaction folder with this chat".into()),
            ..Extra::default()
        };
    }
    serde_json::from_value(kit.compact.extra.clone()).unwrap_or_else(|e| Extra {
        refused: Some(format!("the kit's compaction facts do not read: {e}")),
        ..Extra::default()
    })
}

/// What the rule says for `kit` at `now`, by the server's own schedule.
/// Unlike the Mac (which compacts a chat it slept through when it wakes),
/// the server never compacts once the cache is cold: that is the Mac's,
/// and nothing here waits for it.
pub fn decide(server: &FlyWarm, kit: &Kit, st: &KitState, now: i64) -> Decision {
    let tried = result(server, &kit.chat).is_some_and(|r| for_kit(&r, kit));
    let reply = kit.reply.reply();
    // Item 1246: his tuned floors as the kit carries them; a kit from a Mac
    // build before 1246 carries none, and the built-in floors apply.
    let floor = match &kit.compact.floors {
        Some(f) => f.floor_for(kit.model.as_deref()),
        None => auto_compact::floor_for(kit.model.as_deref()),
    };
    if kit.compact.floor > 0 && auto_compact::too_small(reply.context, floor) {
        return Decision::No(Why::Small);
    }
    let d = auto_compact::decide(
        &Facts {
            on: kit.compact.on,
            never: false,
            // The Mac folds a hand-off into `kit.compact.on` (item 1113).
            handed_off: false,
            // `fly_warm::eligible`: a kit is a Claude Code chat, never
            // incognito or ephemeral.
            claude_code: true,
            ordinary: true,
            reply: Some(reply),
            touched_ms: st.touched_ms,
            // Kept warm only by pings that will go: a kit this server
            // will not ping (item 1063, 2026-12-08) is compacted by the
            // reply's own hour.
            kept_warm: server.would_ping(kit, now)
                && matches!(server.step_of(kit, st, now), Step::Wait(_) | Step::Ping),
            busy: false,
            queued: false,
            tried,
            floor,
        },
        now,
    );
    if d == Decision::Compact && now >= auto_compact::cold_at(&reply, st.touched_ms) {
        return Decision::No(Why::Cold);
    }
    d
}

/// One compaction the server is about to run: everything it needs, owned,
/// so it can run beside the ping loop.
struct Job {
    kit: Kit,
    kit_dir: PathBuf,
    session: PathBuf,
    session_sha: String,
    extra: Extra,
    r: FlyResult,
    cancel: tokio_util::sync::CancellationToken,
}

/// Start the compaction of `kit` when the rule says so: its result is
/// written (unfinished) before anything else — one try per reply,
/// whatever happens.
fn start(server: &FlyWarm, kit: &Kit, st: &KitState, now: i64) -> Option<Job> {
    let extra = extra_of(kit);
    guard(server, kit, &extra).ok()?;
    if !server.mac_away(now) || decide(server, kit, st, now) != Decision::Compact {
        return None;
    }
    let file = kit.files.iter().find(|f| f.kind == FileKind::Session)?;
    let r = FlyResult {
        chat: kit.chat.clone(),
        made_ms: now,
        reply_sent_ms: kit.reply.sent_ms,
        session_id: kit.session_id.clone(),
        replies: kit.compact.replies,
        his_messages: kit.compact.his_messages,
        context: kit.reply.context,
        utc_offset_s: kit.utc_offset_s,
        workspace: kit.workspace.clone(),
        model: kit.model.clone(),
        ..FlyResult::default()
    };
    let kit_dir = server.kit_dir(&kit.chat);
    save_in(&kit_dir.join(DIR), &r).ok()?;
    Some(Job {
        kit: kit.clone(),
        session: server.stored(&kit.chat, file),
        session_sha: file.sha256.clone(),
        kit_dir,
        extra,
        r,
        cancel: server.compaction_token(&kit.chat),
    })
}

impl Job {
    async fn run(self, ask: Asker) -> Option<FlyResult> {
        let dir = self.kit_dir.join(DIR);
        let started = std::time::Instant::now();
        let mut r = self.r.clone();
        let wall = {
            let c = self.cancel.clone();
            tokio::spawn(async move {
                tokio::time::sleep(LEDGER_WALL).await;
                c.cancel();
            })
        };
        let out = compact(&self, &ask, &mut r).await;
        wall.abort();
        if let Err(why) = out {
            // A failure leaves nothing a later look could take for a result.
            let _ = std::fs::remove_dir_all(dir.join(FOLDER));
            r.ok = false;
            r.reason = Some(why);
            r.reply = None;
        }
        r.finished = true;
        r.total_ms = started.elapsed().as_millis() as u64;
        // The kit went (released) or was replaced while the ledger ran:
        // nothing of this compaction stays.
        let held: Option<Kit> = std::fs::read_to_string(self.kit_dir.join("kit.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok());
        if held.is_none_or(|k| !for_kit(&r, &k)) {
            if still_ours(&dir, r.made_ms) {
                let _ = std::fs::remove_dir_all(&dir);
            }
            return None;
        }
        save_in(&dir, &r).ok()?;
        Some(r)
    }
}

/// The result in `dir` is still the one made at `made_ms` (a newer kit's
/// compaction is never removed by an older one's ending).
fn still_ours(dir: &Path, made_ms: i64) -> bool {
    read_result(dir).is_none_or(|r| r.made_ms == made_ms)
}

/// Called for every kit that has no ping due at `now`, while the Mac is
/// away: compact it here when the rule says so. The compaction runs on its
/// own task (its ledger takes minutes; the next ping of another chat must
/// not wait for it).
pub async fn tick(server: &FlyWarm, kit: &Kit, state: &KitState, now: i64) {
    if let Some(job) = start(server, kit, state, now) {
        // Serve's `--claude` binary (review nit), as the pings run.
        let ask = cli_asker(server.binary().to_string());
        tokio::spawn(job.run(ask));
    }
}

/// [`tick`] with its model call given, run to its end here. Returns the
/// result it wrote, if it tried and the kit is still held.
pub async fn tick_with(
    server: &FlyWarm,
    kit: &Kit,
    st: &KitState,
    now: i64,
    ask: &Asker,
) -> Option<FlyResult> {
    start(server, kit, st, now)?.run(ask.clone()).await
}

async fn compact(job: &Job, ask: &Asker, r: &mut FlyResult) -> Result<(), String> {
    let source = job.session.clone();
    let folder_dir = job.kit_dir.join(DIR).join(FOLDER);
    let seed = job.extra.clone();
    let offset = job.kit.utc_offset_s;
    let planned = tokio::task::spawn_blocking(move || -> Result<(Plan, String, u64), String> {
        let text = std::fs::read_to_string(&source)
            .map_err(|e| format!("the session copy could not be read: {e}"))?;
        let _ = std::fs::remove_dir_all(&folder_dir);
        let folder = Folder::new(&folder_dir);
        std::fs::create_dir_all(&folder_dir).map_err(|e| e.to_string())?;
        for (path, text) in [
            (folder.state_file(), &seed.state),
            (folder.ids_file(), &seed.ids),
            (folder.ledger(), &seed.ledger),
        ] {
            if let Some(t) = text {
                std::fs::write(path, t).map_err(|e| e.to_string())?;
            }
        }
        let tz = chrono::FixedOffset::east_opt(offset).ok_or("the Mac's clock offset is wrong")?;
        // Item 1101: the helpers' file calls the Mac sent, counted as the
        // Mac's own compaction counts its helper logs.
        let helpers = seed.helpers.as_deref().unwrap_or_default();
        let plan =
            compact_ledger::plan_with(folder, &text, helpers, &tz).map_err(|e| e.to_string())?;
        Ok((
            plan,
            crate::sync::manifest::sha256_hex(text.as_bytes()),
            text.len() as u64,
        ))
    })
    .await
    .map_err(|e| e.to_string())??;
    let (plan, source_sha, bytes) = planned;
    if source_sha != job.session_sha {
        return Err("the session copy is not the kit's".into());
    }
    r.source_sha256 = source_sha;
    r.source_bytes = bytes;
    r.request_sha256 = sha256(plan.request.as_bytes());
    r.n = plan.state.compactions.len() + 1;
    r.merge = plan.old_ledger.is_some();
    r.span_turns = plan.span.next_turn.saturating_sub(plan.span.first_turn);
    r.record_turns = plan.span.next_turn.saturating_sub(1);
    r.working = plan
        .working
        .iter()
        .map(|w| serde_json::json!({"path": w.path, "edited": w.edited}))
        .collect();
    let figures: Mutex<Vec<Option<Request>>> = Mutex::default();
    let request = plan.request.clone();
    let cancel = job.cancel.clone();
    let asked = auto_compact::ask_ledger(true, |n| {
        let job = LedgerJob {
            n,
            // Item 1111: attempts 3 and 4 ask for the ledger in two halves.
            request: compact_ledger::request_for(&request, n),
            cancel: cancel.clone(),
        };
        let (ask, figures) = (ask.clone(), &figures);
        async move {
            let out = ask(job).await;
            let push =
                |v: Option<Request>| figures.lock().unwrap_or_else(|p| p.into_inner()).push(v);
            match out {
                Ok(a) => {
                    push(Some(a.figures));
                    if a.is_error {
                        Err(a.text.trim().to_string())
                    } else {
                        Ok(a.text)
                    }
                }
                Err(e) => {
                    push(None);
                    Err(e)
                }
            }
        }
    })
    .await;
    let figures = figures.into_inner().unwrap_or_else(|p| p.into_inner());
    r.attempts = asked
        .attempts
        .iter()
        .enumerate()
        .map(|(i, a)| AttemptOut {
            n: i as u32 + 1,
            reply: a.reply.as_ref().ok().cloned(),
            error: a.reply.as_ref().err().cloned(),
            refused: a.refused.clone(),
            request: figures.get(i).cloned().flatten(),
        })
        .collect();
    r.retries = asked.retries();
    r.sections_ok = asked.sections_ok;
    let costs: Vec<f64> = figures
        .iter()
        .flatten()
        .filter_map(|f| f.cost_usd)
        .collect();
    r.cost_usd = (!costs.is_empty()).then(|| costs.iter().sum());
    let reply = asked.reply?;
    let (sid, chat) = (job.kit.session_id.clone(), job.kit.chat.clone());
    let kept = reply.clone();
    let done = tokio::task::spawn_blocking(move || plan.finish_with(&kept, &sid, &chat, true))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    r.turn = Some(done.turn);
    r.ledger_chars = done.ledger_chars;
    r.reply = Some(reply);
    r.ok = true;
    Ok(())
}

/// Whether a compaction is still to come for `kit` here: one is running,
/// or the rule would compact it now or names the time (never once the
/// cache is cold, never once a result exists for this reply). The machine
/// stays up for it ([`FlyWarm::keeps_up`]) — and for nothing else once the
/// pings are over.
pub fn to_come(server: &FlyWarm, kit: &Kit, st: &KitState, now: i64) -> bool {
    if result(server, &kit.chat).is_some_and(|r| for_kit(&r, kit) && running(&r, now)) {
        return true;
    }
    guard(server, kit, &extra_of(kit)).is_ok()
        && matches!(
            decide(server, kit, st, now),
            Decision::Compact | Decision::Wait(_)
        )
}

/// Whether the kit's session copy must stay although its keep-warm run is
/// over: a compaction may still be made from it here (see [`to_come`]).
pub fn needs_session(server: &FlyWarm, kit: &Kit) -> bool {
    needs_session_at(server, kit, chrono::Utc::now().timestamp_millis())
}

/// [`needs_session`] at `now`.
pub fn needs_session_at(server: &FlyWarm, kit: &Kit, now: i64) -> bool {
    to_come(server, kit, &server.state(&kit.chat), now)
}

// ---- The Mac's half: is the chat where the server left it ----

/// The chat has not moved since the kit: the same CLI session, the same
/// replies, the same count of his messages. `Err` says what moved.
pub fn unmoved(r: &FlyResult, session_id: Option<&str>, now: (usize, usize)) -> Result<(), String> {
    if session_id != Some(r.session_id.as_str()) {
        return Err("discarded: the chat is on another Claude Code session than the one the server compacted".into());
    }
    if now.0 != r.replies {
        return Err(format!(
            "discarded: the chat has {} replies, the server compacted it at {}",
            now.0, r.replies
        ));
    }
    if now.1 != r.his_messages {
        return Err(format!(
            "discarded: the chat has {} of his messages, the server compacted it at {}",
            now.1, r.his_messages
        ));
    }
    Ok(())
}

/// The Mac's own plan of the compaction from its session text `jsonl`,
/// its helper logs `helpers` ([`compact_ledger::helper_logs`], counted in
/// the working set as the Mac's own compaction counts them — item 1101)
/// and its folder, with the Mac's clock offset as the kit carried it;
/// `Err` when its request is not the one the server's ledger answered (the
/// folder or the session changed; the helpers never touch the request).
/// Planning reads and never writes, so a refused plan leaves the folder as
/// it was.
pub fn replan(
    r: &FlyResult,
    folder: Folder,
    jsonl: &str,
    helpers: &[String],
) -> Result<Plan, String> {
    let tz = chrono::FixedOffset::east_opt(r.utc_offset_s).ok_or("the clock offset is wrong")?;
    let plan = compact_ledger::plan_with(folder, jsonl, helpers, &tz)
        .map_err(|e| format!("discarded: {e}"))?;
    if sha256(plan.request.as_bytes()) != r.request_sha256 {
        return Err(
            "discarded: the chat's record or ledger changed since the server compacted it".into(),
        );
    }
    Ok(plan)
}

/// The server's ledger, as the Mac's [`auto_compact::ask_ledger`] would
/// have given it; `None` for a failed compaction.
pub fn asked(r: &FlyResult) -> Option<Asked> {
    let reply = r.reply.clone().filter(|_| r.ok && r.finished)?;
    Some(Asked {
        reply: Ok(reply),
        attempts: r
            .attempts
            .iter()
            .map(|a| Attempt {
                reply: match (&a.reply, &a.error) {
                    (Some(t), _) => Ok(t.clone()),
                    (None, e) => Err(e.clone().unwrap_or_default()),
                },
                refused: a.refused.clone(),
            })
            .collect(),
        sections_ok: r.sections_ok,
    })
}

impl crate::sync::Client {
    /// The compaction the server made for `chat` (whole, with its ledger).
    pub async fn warm_compaction(&self, chat: &str) -> Result<FlyResult, String> {
        self.get_json(&format!("warm/compact/{chat}")).await
    }

    /// Tell the server the compaction was applied or discarded.
    pub async fn warm_compaction_taken(&self, chat: &str, t: &Taken) -> Result<(), String> {
        self.post_empty(&format!("warm/compact/{chat}/taken"), t)
            .await
    }
}

// Fly runs on a Linux server for a Mac's chats: Unix paths throughout (item 1163: Windows CI).
#[cfg(all(test, unix))]
#[path = "fly_compact_tests.rs"]
mod tests;
