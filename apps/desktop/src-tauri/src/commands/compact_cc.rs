//! His Compact on a Claude Code chat (nightshift item 1058): the record by
//! code, the ledger by one Sonnet request, the next message on a fresh CLI
//! session seeded with the ledger — `nightloom_service::compact_ledger` holds
//! every rule; this is the window's half (locks, the CLI's file, events).
//!
//! His click calls [`compact_claude`] (the right panel, an aside's column,
//! the phone's chat menu); since item 1063 the auto-compact clock
//! (`crate::auto_compact`) calls [`compact_chat`] with the trigger
//! `auto-cold`, which asks for the ledger at most twice and keeps it only
//! with all five sections. Nothing is written until the ledger is back; a
//! failure leaves the chat exactly as it was.
//!
//! Item 1271r: [`fold`] keeps a chat's rolling summary in the background
//! (the auto-compact clock starts it), and [`prepare`] compacts to it when
//! it is current (`compact_ledger::rolling::apply`).

#[allow(unused_imports)]
use crate::*;
use nightloom_core::{CompactMark, HelperRun, SessionEvent};
use nightloom_service::auto_compact;
use nightloom_service::compact_ledger::{self, Folder, Plan};
use nightloom_service::compact_telemetry::{self as telemetry, CompactionLine, Line};
use nightloom_service::fly_compact::{self, FlyResult};
use nightloom_service::{AgentSpec, ClaudeCodeAgent, PassSpec};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Chats with a compaction running, so a second click is refused.
static RUNNING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

/// The window's (and the phone's) word on a compaction: `running`, `done`
/// or `failed`, with the sentence to show.
#[derive(Serialize, Clone)]
struct CompactEvent {
    chat: String,
    stage: &'static str,
    message: String,
    /// Item 1063: `click`, `auto-cold` or `fly` — the window reloads the
    /// chat and shows its notice for an automatic one.
    trigger: String,
    /// Item 1355: a busy-stretch summary swapped in at his send (the
    /// window's toast then carries Undo for that turn).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    at_send: bool,
}

fn tell(
    app: &AppHandle,
    chat: &str,
    trigger: &str,
    stage: &'static str,
    message: impl Into<String>,
) {
    let _ = app.emit(
        "claude-compact",
        CompactEvent {
            chat: chat.to_string(),
            stage,
            message: message.into(),
            trigger: trigger.to_string(),
            at_send: false,
        },
    );
}

/// [`tell`] for a busy-stretch swap: `at_send` when his send did it.
fn tell_swap(app: &AppHandle, chat: &str, stage: &'static str, message: String, at_send: bool) {
    let _ = app.emit(
        "claude-compact",
        CompactEvent {
            chat: chat.to_string(),
            stage,
            message,
            trigger: nightloom_service::busy_stretch::TRIGGER.to_string(),
            at_send,
        },
    );
}

/// Whether a compaction of `chat` is running (the auto-compact clock asks).
pub(crate) fn running(chat: &str) -> bool {
    RUNNING
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(chat)
}

/// How far the chat has moved: its replies and his messages. A message
/// that went in during the compaction changes it even when its turn failed
/// before a reply (review 2026-12-01: replies alone missed that case).
/// One definition with the away server's (`fly_compact::counts`).
fn moved(session: &Session) -> (usize, usize) {
    fly_compact::counts(session)
}

/// A chat's place in [`RUNNING`], given up when dropped.
struct Claim(String);

impl Claim {
    fn take(chat: &str) -> Option<Self> {
        let mut running = RUNNING.lock().unwrap_or_else(|p| p.into_inner());
        running
            .insert(chat.to_string())
            .then(|| Self(chat.to_string()))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        RUNNING
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.0);
    }
}

const BUSY: &str = "A reply is running in this chat — compact when it ends";

/// What a finished compaction reports.
#[derive(Serialize)]
pub(crate) struct CompactReply {
    record: String,
    ledger: String,
    turn: String,
    ledger_chars: usize,
}

impl CompactReply {
    /// The turn the compaction stands at (item 1271's card message).
    pub(crate) fn turn(&self) -> &str {
        &self.turn
    }
}

/// Item 1062: what one compaction leaves for telemetry, filled as [`run`]
/// goes. `recordable` turns true only once the chat is read as an ordinary
/// one: an incognito or ephemeral chat, or a refusal before the chat was
/// read (busy), leaves nothing.
#[derive(Default)]
struct Draft {
    line: CompactionLine,
    recordable: bool,
    span: Option<String>,
    request: Option<String>,
    reply: Option<String>,
    ledger: Option<String>,
    seed: Option<String>,
    record_text: Option<String>,
    /// The source CLI session file, copied whole into the archive as
    /// `session.jsonl` (his preference: keep more data, 2026-12-01).
    source_file: Option<std::path::PathBuf>,
    meta: serde_json::Map<String, serde_json::Value>,
}

/// Write the draft's line and its archive (`compactions/<n>/`), off the
/// runtime; best-effort, never failing the compaction.
async fn keep(mut d: Draft, out: &Result<CompactReply, String>, started: Instant) {
    if !d.recordable {
        return;
    }
    let Some(dir) = telemetry::default_dir() else {
        return;
    };
    d.line.ok = out.is_ok();
    d.line.reason = out.as_ref().err().cloned();
    d.line.total_ms = started.elapsed().as_millis() as u64;
    let _ = blocking(move || -> Result<(), String> {
        if let Some(request) = &d.request {
            let folder = telemetry::archive_dir(&dir, &d.line.chat, d.line.n, d.line.ok, d.line.at);
            let mut meta = d.meta.clone();
            meta.insert(
                "line".into(),
                serde_json::to_value(&d.line).unwrap_or_default(),
            );
            let kind = if d.line.merge { "merge" } else { "first" };
            let template = if d.line.merge {
                compact_ledger::MERGE_PROMPT
            } else {
                compact_ledger::LEDGER_PROMPT
            };
            let written = telemetry::write_archive(
                &folder,
                &telemetry::Archive {
                    record: d.record_text.as_deref(),
                    span: d.span.as_deref().unwrap_or(""),
                    request,
                    prompt_kind: kind,
                    prompt_sha256: telemetry::sha256(template.as_bytes()),
                    rule_header_sha256: telemetry::sha256(compact_ledger::RULE_HEADER.as_bytes()),
                    reply: d.reply.as_deref(),
                    ledger: d.ledger.as_deref(),
                    seed: d.seed.as_deref(),
                    meta: serde_json::Value::Object(meta),
                },
            );
            if written.is_ok() {
                d.line.archive = Some(folder.to_string_lossy().into_owned());
                let copy = folder.join("session.jsonl");
                if let Some(src) = &d.source_file
                    && !copy.exists()
                {
                    let _ = std::fs::copy(src, &copy);
                }
            }
        }
        telemetry::append(&dir, &Line::Compaction(Box::new(d.line))).map_err(|e| e.to_string())
    })
    .await;
}

/// Compact chat `chat` (of `project`; `None` is the app-data folder): see
/// the module docs. Refused while the chat's turn or an aside runs, on an
/// incognito or ephemeral chat, and on a chat with no Claude Code session.
/// `trigger` is `click` (his; the default), `auto-cold` or `fly`;
/// `surface` is `mac` (the default), `aside` or `phone` — telemetry only.
#[tauri::command]
pub(crate) async fn compact_claude(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: String,
    project: Option<String>,
    trigger: Option<String>,
    surface: Option<String>,
) -> Result<CompactReply, String> {
    compact_chat(&app, &state, chat, project, trigger, surface).await
}

/// [`compact_claude`] for a caller inside the app (item 1063: the
/// auto-compact clock, with the trigger `auto-cold`).
pub(crate) async fn compact_chat(
    app: &AppHandle,
    state: &AppState,
    chat: String,
    project: Option<String>,
    trigger: Option<String>,
    surface: Option<String>,
) -> Result<CompactReply, String> {
    let app = app.clone();
    let claim = Claim::take(&chat).ok_or("This chat is already compacting")?;
    let started = Instant::now();
    let mut draft = Draft::default();
    draft.line.at = chrono::Utc::now();
    draft.line.chat = chat.clone();
    draft.line.engine = "claude-code".into();
    draft.line.trigger = trigger.unwrap_or_else(|| "click".into());
    draft.line.surface = surface.unwrap_or_else(|| "mac".into());
    let trigger = draft.line.trigger.clone();
    let out = run(&app, state, &chat, project.as_deref(), &mut draft).await;
    drop(claim);
    keep(draft, &out, started).await;
    match &out {
        Ok(r) => tell(&app, &chat, &trigger, "done", done_message(r)),
        Err(e) => tell(&app, &chat, &trigger, "failed", e.clone()),
    }
    out
}

/// Item 1362: the trigger of his Compact armed while a reply ran.
pub(crate) const AFTER_TRIGGER: &str = "after-reply";

/// Item 1362: how often a "compact when it ends" looks at the chat, and
/// how long the chat must stay idle before it goes (a queued message of
/// his goes out within this at a turn's end, and then it waits again).
const AFTER_POLL: Duration = Duration::from_secs(2);
const AFTER_SETTLE: Duration = Duration::from_secs(3);
/// Past this it gives up and says so (a background step that never ends).
const AFTER_GIVE_UP: Duration = Duration::from_secs(12 * 3600);
/// A send that wins the race at the turn's end refuses the compaction as
/// busy; it waits again, this many times at most.
const AFTER_TRIES: u32 = 5;

/// Item 1362: chats with a "compact when it ends" armed, each with the
/// token that cancels it.
static AFTER: LazyLock<Mutex<HashMap<String, CancellationToken>>> = LazyLock::new(Mutex::default);

fn after_map() -> std::sync::MutexGuard<'static, HashMap<String, CancellationToken>> {
    AFTER.lock().unwrap_or_else(|p| p.into_inner())
}

/// What one look at an armed chat decides (pure, item 1362).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AfterStep {
    /// A reply (or its background step), an aside or a compaction runs.
    Wait,
    /// Idle now: settle, look again, then compact.
    Settle,
    /// Idle through the settle: compact.
    Go,
    GiveUp,
}

pub(crate) fn after_step(busy: bool, settled: bool, waited: Duration) -> AfterStep {
    if waited >= AFTER_GIVE_UP {
        AfterStep::GiveUp
    } else if busy {
        AfterStep::Wait
    } else if settled {
        AfterStep::Go
    } else {
        AfterStep::Settle
    }
}

/// Item 1362: his Compact while a reply runs — the reply's turn lives as
/// long as anything it left running (a background command, a `Monitor`,
/// a background subagent: the CLI's process stays up and the chat's agent
/// is held), so compacting now is refused. This arms it instead: the chat
/// compacts the moment it is idle, as his click would (trigger
/// `after-reply`). Every surface hears `waiting`, then the usual `done` or
/// `failed`. Armed already: nothing more.
#[tauri::command]
pub(crate) async fn compact_after_turn(
    app: AppHandle,
    chat: String,
    project: Option<String>,
    surface: Option<String>,
) -> Result<(), String> {
    let cancel = {
        let mut map = after_map();
        if map.contains_key(&chat) {
            return Ok(());
        }
        let cancel = CancellationToken::new();
        map.insert(chat.clone(), cancel.clone());
        cancel
    };
    tell(
        &app,
        &chat,
        AFTER_TRIGGER,
        "waiting",
        "Compacts when this reply ends",
    );
    tauri::async_runtime::spawn(async move {
        let outcome = wait_then_compact(&app, &chat, project, surface, &cancel).await;
        after_map().remove(&chat);
        if let Some(why) = outcome {
            tell(&app, &chat, AFTER_TRIGGER, "failed", why);
        }
    });
    Ok(())
}

/// Item 1362: cancel `chat`'s "compact when it ends"; `false` if none.
#[tauri::command]
pub(crate) fn compact_after_cancel(app: AppHandle, chat: String) -> bool {
    let Some(cancel) = after_map().remove(&chat) else {
        return false;
    };
    cancel.cancel();
    tell(
        &app,
        &chat,
        AFTER_TRIGGER,
        "failed",
        "Not compacted — you cancelled it",
    );
    true
}

/// A compaction refused because a send won the race at the turn's end.
fn raced(e: &str) -> bool {
    e == BUSY || e.starts_with("A message went in while compacting")
}

/// The armed wait: `None` once compacted (its own `done`/`failed` told)
/// or cancelled (told by [`compact_after_cancel`]); else why it stopped
/// without compacting, for the caller to tell.
async fn wait_then_compact(
    app: &AppHandle,
    chat: &str,
    project: Option<String>,
    surface: Option<String>,
    cancel: &CancellationToken,
) -> Option<String> {
    let started = Instant::now();
    let mut tries = 0;
    let mut settled = false;
    loop {
        let pause = if settled { AFTER_SETTLE } else { AFTER_POLL };
        tokio::select! {
            _ = cancel.cancelled() => return None,
            _ = tokio::time::sleep(pause) => {}
        }
        let state = app.try_state::<AppState>()?;
        // Not "queued": a continue-later timer may wait an hour, and his
        // Compact carries it over; a message queued for the turn's end
        // goes out within the settle, and a race is retried below.
        let busy = state.agents.busy(chat) || running(chat);
        match after_step(busy, settled, started.elapsed()) {
            AfterStep::Wait => settled = false,
            AfterStep::Settle => settled = true,
            AfterStep::GiveUp => {
                return Some("Not compacted — the reply was still running after 12 hours".into());
            }
            AfterStep::Go => {
                if cancel.is_cancelled() {
                    return None;
                }
                // Out of the map first: from here it is an ordinary compaction.
                after_map().remove(chat);
                let out = compact_chat(
                    app,
                    &state,
                    chat.to_string(),
                    project.clone(),
                    Some(AFTER_TRIGGER.into()),
                    surface.clone(),
                )
                .await;
                match out {
                    Err(e) if raced(&e) && tries + 1 < AFTER_TRIES => {
                        tries += 1;
                        settled = false;
                        after_map().insert(chat.to_string(), cancel.clone());
                        tell(
                            app,
                            chat,
                            AFTER_TRIGGER,
                            "waiting",
                            "Compacts when this reply ends",
                        );
                    }
                    // The window skips a race's own `failed` (it waits
                    // again), so the last one says why here.
                    Err(e) if raced(&e) => {
                        return Some(
                            "Not compacted — messages kept going in as the reply ended".into(),
                        );
                    }
                    _ => return None,
                }
            }
        }
    }
}

fn done_message(r: &CompactReply) -> String {
    // A ChatGPT chat (item 1121): Codex compacts on OpenAI's server.
    if r.ledger.is_empty() && r.record.is_empty() {
        return "Compacted by Codex — there is no summary text to show".into();
    }
    format!(
        "Compacted at {} · ledger {} characters",
        r.turn, r.ledger_chars
    )
}

/// The chat's agent, only to read its spec; never waited on (a turn or an
/// aside holds it).
async fn chat_spec(
    state: &AppState,
    chat: &str,
    target: &chats::Target,
) -> Result<AgentSpec, String> {
    Ok(match state.agents.existing(chat) {
        Some(slot) => slot
            .try_lock_owned()
            .map_err(|_| BUSY.to_string())?
            .spec()
            .clone(),
        None => {
            let guard = lock_agent_at(state, target).await;
            guard
                .as_ref()
                .ok_or("Compact is for Claude Code chats — this chat is not on that engine")?
                .spec()
                .clone()
        }
    })
}

/// The chat as a compaction reads it: an ordinary chat on a Claude Code
/// session — its id, how far it has moved, its newest reply's context.
fn read_chat(
    session: &Session,
    draft: &mut Draft,
) -> Result<(String, (usize, usize), u64), String> {
    match session.mode() {
        ChatMode::Normal => {}
        ChatMode::Incognito => {
            return Err("Compact is off in incognito chats — its record would be a file other chats can read".into());
        }
        ChatMode::Ephemeral => {
            return Err("Compact is off in a chat that keeps no log".into());
        }
    }
    draft.recordable = telemetry::may_record(session.mode());
    draft.line.model = nightloom_service::agent_turn::last_model(session);
    let id = resume_of(session)
        .ok_or("Nothing to compact yet — this chat has no Claude Code session")?;
    Ok((
        id,
        moved(session),
        session.last_reply_context().map(|(c, _)| c).unwrap_or(0),
    ))
}

/// The plan's figures in the telemetry draft.
fn note_plan(draft: &mut Draft, plan: &Plan) {
    draft.line.n = plan.state.compactions.len() + 1;
    draft.line.merge = plan.old_ledger.is_some();
    draft.line.span_turns = plan.span.next_turn.saturating_sub(plan.span.first_turn);
    draft.line.working_set = plan.working.len();
    draft.meta.insert(
        "working_set".into(),
        plan.working
            .iter()
            .map(|w| serde_json::json!({"path": w.path, "edited": w.edited}))
            .collect::<Vec<_>>()
            .into(),
    );
    draft.span = Some(plan.span.text());
    draft.request = Some(plan.request.clone());
}

/// Item 1062: the source the record was rendered from, by hash.
fn source_meta(sid: &str, file: &Path, text: &str) -> serde_json::Value {
    serde_json::json!({
        "session": sid,
        "file": file.to_string_lossy(),
        "bytes": text.len(),
        "sha256": telemetry::sha256(text.as_bytes()),
    })
}

/// The source with the span's ends, into the draft.
fn note_source(draft: &mut Draft, plan: &Plan, mut source: serde_json::Value) {
    if let Some(o) = source.as_object_mut() {
        o.insert("first_uuid".into(), plan.span.ids.first().cloned().into());
        o.insert("last_uuid".into(), plan.span.ids.last().cloned().into());
        o.insert(
            "first_turn".into(),
            compact_ledger::turn_id(plan.span.first_turn).into(),
        );
        o.insert(
            "last_turn".into(),
            compact_ledger::turn_id(plan.span.next_turn.saturating_sub(1)).into(),
        );
    }
    draft.source_file = source
        .get("file")
        .and_then(|f| f.as_str())
        .map(std::path::PathBuf::from);
    draft.meta.insert("source".into(), source);
}

/// Write the compaction once the ledger is in and the chat is known not to
/// have moved: the files, the telemetry draft's figures, the chat's
/// hand-off. The caller holds the chat, and afterwards starts the next
/// turn on a fresh session ([`fresh_session`]).
#[allow(clippy::too_many_arguments)]
async fn write_compaction(
    session: &mut Session,
    chat: &str,
    plan: Plan,
    reply: String,
    session_id: String,
    context: u64,
    trigger: &str,
    strict: bool,
    record_turns: u32,
    draft: &mut Draft,
) -> Result<CompactReply, String> {
    let (sid, cid) = (session_id.clone(), chat.to_string());
    let done = blocking(move || {
        plan.finish_with(&reply, &sid, &cid, strict)
            .map_err(|e| e.to_string())
    })
    .await?;
    // Item 1271r (review must-fix 1): the chat now lives on a new
    // compaction, so its rolling summary is outdated — deleted, never left.
    if let Some(real) = done.record.parent() {
        compact_ledger::rolling::clear(real);
    }
    let record = done.record.to_string_lossy().into_owned();
    // Item 1062: the files as this compaction left them.
    {
        let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default();
        let text = read(done.record.clone());
        let ledger = read(done.record.with_file_name("ledger.md"));
        let his = read(done.record.with_file_name("his-messages.txt"));
        draft.line.record_bytes = text.len() as u64;
        draft.line.record_turns = record_turns;
        draft.line.ledger_chars = ledger.chars().count();
        draft.line.ledger_bytes = ledger.len();
        draft.line.ledger_sections = telemetry::ledger_sections(&ledger);
        draft.line.his_carried = his.lines().filter(|l| !l.trim().is_empty()).count();
        draft.line.seed_chars = done.seed.chars().count();
        // Item 1156: the last exchange the seed carries word for word.
        draft.line.note_tail(done.tail.as_ref());
        draft.line.turn = Some(done.turn.clone());
        draft.record_text = Some(text);
        draft.ledger = Some(ledger);
        draft.seed = Some(done.seed.clone());
    }
    session.record_compact(
        done.seed.clone(),
        context,
        CompactMark {
            from_session: session_id,
            record: record.clone(),
            turn: done.turn.clone(),
            trigger: strict.then(|| trigger.to_string()),
        },
    );
    let ledger = done
        .record
        .with_file_name("ledger.md")
        .to_string_lossy()
        .into_owned();
    Ok(CompactReply {
        record,
        ledger,
        turn: done.turn,
        ledger_chars: done.ledger_chars,
    })
}

/// The next turn starts a fresh session (the turn engine also does this
/// when it carries the brief); never waited on.
fn fresh_session(state: &AppState, chat: &str) {
    if let Some(slot) = state.agents.existing(chat)
        && let Ok(mut agent) = slot.try_lock_owned()
    {
        agent.set_resume(None);
    }
}

async fn run(
    app: &AppHandle,
    state: &AppState,
    chat: &str,
    project: Option<&str>,
    draft: &mut Draft,
) -> Result<CompactReply, String> {
    match prepare(app, state, chat, project, draft, &CancellationToken::new()).await? {
        Prepared::Codex(r) => Ok(r),
        Prepared::Ledger(ready) => finish(state, chat, *ready, draft).await,
    }
}

/// Item 1271: a ledger asked for and not yet written — everything
/// [`finish`] needs to write it, if the chat has not moved since.
pub(crate) struct Ready {
    target: chats::Target,
    plan: Plan,
    reply: String,
    session_id: String,
    replies_before: (usize, usize),
    context: u64,
    record_turns: u32,
    on_gemini: bool,
    strict: bool,
    trigger: String,
    /// What the ledger requests cost (dollars, as the CLI reports them).
    ledger_usd: f64,
}

/// What [`prepare`] leaves: Codex's own compaction is already done.
enum Prepared {
    Codex(CompactReply),
    Ledger(Box<Ready>),
}

/// The first half of a compaction: the chat read, the plan made, the
/// ledger asked for (`cancel` stops the request) — nothing written.
async fn prepare(
    app: &AppHandle,
    state: &AppState,
    chat: &str,
    project: Option<&str>,
    draft: &mut Draft,
    cancel: &CancellationToken,
) -> Result<Prepared, String> {
    let trigger = draft.line.trigger.clone();
    // Item 1063, fix A: an automatic compaction retries once and keeps the
    // ledger only with all five sections; item 1271's busy-stretch summary
    // too (made unasked, shown only when whole).
    let strict =
        auto_compact::is_auto(&trigger) || trigger == nightloom_service::busy_stretch::TRIGGER;
    let target = chat_target(state, chat, project).await?;
    // ~~A Gemini chat (item 1125): greyed — Antigravity compacts by itself~~ —
    // item 1181: a Gemini chat gets this same compaction, its record rendered
    // from Nightloom's log (Antigravity's transcript is not ours to read);
    // the next turn seeds a new Antigravity session (`gemini::seed`).
    let on_gemini = commands::gemini::is_gemini_target(state, &target);
    if on_gemini && strict {
        return Err(nightloom_service::gemini::compact::NO_AUTO.into());
    }
    // A ChatGPT chat (item 1121): Codex compacts its own thread, as a turn
    // Stop reaches; the log gets the line and the compaction turn's mark.
    if commands::codex::is_codex_target(state, &target) {
        // Nightloom's automatic compaction is a Claude Code chat's (its
        // cache going cold); a ChatGPT chat's is Codex's own, which its
        // auto-compact setting sets (`model_auto_compact_token_limit`): on,
        // Codex's own limit; off, only when the context is full.
        if strict {
            return Err("A ChatGPT chat compacts by itself, by Codex's own limit".into());
        }
        tell(
            app,
            chat,
            &trigger,
            "running",
            "Compacting — Codex is compacting this chat",
        );
        let turn = commands::codex::compact(state, chat, &target).await?;
        return Ok(Prepared::Codex(CompactReply {
            record: String::new(),
            ledger: String::new(),
            turn,
            ledger_chars: 0,
        }));
    }
    let spec = if on_gemini {
        gemini_ledger_spec(state, chat)?
    } else {
        chat_spec(state, chat, &target).await?
    };
    // Item 1114: the compaction the chat lives on (a rewind or an Undo
    // may have lifted the newest), whose ledger a merge extends.
    let (session_id, replies_before, context, live, gemini_log) = {
        let open = target.try_lock().map_err(|_| BUSY.to_string())?;
        let session = open.as_ref().ok_or("no chat is open")?;
        let (id, before, context) = if on_gemini {
            read_gemini_chat(session, draft)?
        } else {
            read_chat(session, draft)?
        };
        // Item 1181: a Gemini chat's record is its log, read now.
        let log = on_gemini.then(|| nightloom_service::gemini::compact::log_jsonl(session));
        (id, before, context, session.active_compact().cloned(), log)
    };
    // Item 1271: a busy stretch's summary is made quietly; only its card shows.
    if trigger != nightloom_service::busy_stretch::TRIGGER {
        tell(
            app,
            chat,
            &trigger,
            "running",
            "Compacting — writing the record and the ledger",
        );
    }
    draft.line.context_before = context;
    draft.line.from_session = session_id.clone();
    draft.line.workspace = spec.workspace.to_string_lossy().into_owned();
    let workspace = spec.workspace.clone();
    let folder_dir = compact_ledger::compact_dir(&workspace, chat);
    let sid = session_id.clone();
    // Item 1271r: his sends now, for the rolling summary's "current" test.
    let his_now = replies_before.1 as u64;
    let (plan, source) = blocking(move || -> Result<_, String> {
        let from_log = gemini_log.is_some();
        let (text, source, helpers) = match gemini_log {
            // Item 1181: Nightloom's log is the source; no helpers' logs.
            Some(text) => {
                let source = serde_json::json!({
                    "session": sid,
                    "engine": "gemini",
                    "bytes": text.len(),
                    "sha256": telemetry::sha256(text.as_bytes()),
                });
                (text, source, Vec::new())
            }
            None => {
                let projects = cli_session::projects_dir().ok_or("no home folder")?;
                let file =
                    cli_session::find(&projects, &workspace, &sid).map_err(|e| e.to_string())?;
                let text = std::fs::read_to_string(&file)
                    .map_err(|e| format!("{}: {e}", file.display()))?;
                // Item 1062: the source the record was rendered from, by hash.
                let source = source_meta(&sid, &file, &text);
                // Item 1098: the helpers' logs, whose file calls the working set
                // counts — found by the ids this session recorded, in any session
                // folder of the project (a resumed chat's stay under the old one).
                let helpers = compact_ledger::helper_logs(&file, &text);
                (text, source, helpers)
            }
        };
        let mut plan = compact_ledger::plan_with(
            Folder::live(folder_dir, live.as_ref()),
            &text,
            &helpers,
            &chrono::Local,
        )
        .map_err(|e| e.to_string())?;
        // Item 1271r: the rolling summary, when current, instead of a
        // one-shot ledger of the whole span (a Claude Code chat's only:
        // folds read its CLI session file).
        if !from_log {
            compact_ledger::rolling::apply(
                &mut plan,
                &sid,
                &text,
                &helpers,
                his_now,
                &chrono::Local,
            );
        }
        Ok((plan, source))
    })
    .await?;
    note_plan(draft, &plan);
    note_source(draft, &plan, source);
    draft.meta.insert(
        "params".into(),
        serde_json::json!({
            "model": compact_ledger::LEDGER_MODEL,
            "tools": [],
            "max_turns": 1,
            "no_session_persistence": true,
            "safe_mode": spec.safe_mode,
            "use_subscription": spec.use_subscription,
            "nightloom_version": env!("CARGO_PKG_VERSION"),
        }),
    );
    let record_turns = plan.span.next_turn.saturating_sub(1);
    // The Sonnet request: no tools, no project, no session kept.
    let scratch = std::env::temp_dir().join("nightloom-compact-ledger");
    std::fs::create_dir_all(&scratch).map_err(|e| format!("no scratch folder: {e}"))?;
    let mut pass = PassSpec::new(spec.binary.clone(), Vec::new());
    pass.safe_mode = spec.safe_mode;
    pass.use_subscription = spec.use_subscription;
    let ledger_spec = compact_ledger::ledger_spec(&pass, &scratch);
    let request = plan.request.clone();
    if let Some(r) = &plan.rolling {
        draft.meta.insert(
            "rolling".into(),
            serde_json::json!({
                "folds": r.folds,
                "tail_turns": r.tail_turns,
                "empty_tail": r.empty_tail,
            }),
        );
    }
    let whole = plan.rolling.as_ref().is_some_and(|r| r.empty_tail);
    let figures: Mutex<Vec<telemetry::Request>> = Mutex::default();
    // Item 1271r: the rolling summary covers every turn; its ledger is the
    // ledger, asked for nothing.
    let asked = if whole {
        auto_compact::Asked {
            reply: Ok(String::new()),
            attempts: Vec::new(),
            sections_ok: true,
        }
    } else {
        auto_compact::ask_ledger(strict, |n| {
            let (spec, figures) = (ledger_spec.clone(), &figures);
            // Item 1111: attempts 3 and 4 ask for the ledger in two halves.
            let request = compact_ledger::request_for(&request, n);
            async move {
                // Item 1271: a cancelled summary asks no more.
                if cancel.is_cancelled() {
                    return Err(CANCELLED.to_string());
                }
                let sent = Instant::now();
                let outcome = ClaudeCodeAgent::new(spec)
                    .run_turn(request.as_str(), cancel, &mut |_| {})
                    .await
                    .map_err(|e| e.to_string())?;
                figures.lock().unwrap_or_else(|p| p.into_inner()).push(
                    telemetry::Request::from_usage(
                        outcome.model.clone(),
                        &outcome.usage,
                        outcome.cost_usd,
                        sent.elapsed().as_millis() as u64,
                    ),
                );
                if outcome.is_error {
                    return Err(outcome.text.trim().to_string());
                }
                Ok(outcome.text)
            }
        })
        .await
    };
    let figures = figures.into_inner().unwrap_or_else(|p| p.into_inner());
    // Item 1271: every attempt's cost, for the busy-stretch card.
    let ledger_usd: f64 = figures.iter().filter_map(|r| r.cost_usd).sum();
    if let Some(last) = figures.last() {
        draft.line.request = last.clone();
    }
    draft.line.retries = asked.retries();
    draft.line.sections_ok = asked.sections_ok;
    // Every request's answer is kept (item 1062's "full inputs and outputs"):
    // a refused first reply with its reason, beside the one that was kept.
    draft.meta.insert(
        "attempts".into(),
        asked
            .attempts
            .iter()
            .enumerate()
            .map(|(i, a)| {
                serde_json::json!({
                    "n": i + 1,
                    "reply": a.reply.as_ref().ok(),
                    "error": a.reply.as_ref().err(),
                    "refused": a.refused,
                    "request": figures.get(i),
                })
            })
            .collect::<Vec<_>>()
            .into(),
    );
    draft.reply = asked
        .attempts
        .last()
        .and_then(|a| a.reply.as_ref().ok().cloned());
    let reply = asked.reply?;
    if cancel.is_cancelled() {
        return Err(CANCELLED.into());
    }
    Ok(Prepared::Ledger(Box::new(Ready {
        target,
        plan,
        reply,
        session_id,
        replies_before,
        context,
        record_turns,
        on_gemini,
        strict,
        trigger,
        ledger_usd,
    })))
}

/// The ledger request was cancelled (item 1271: the chat moved).
pub(crate) const CANCELLED: &str = "cancelled — the chat moved";

/// The second half: write `ready` if the chat is as it was when its ledger
/// was asked for, then start the next turn on a fresh session.
async fn finish(
    state: &AppState,
    chat: &str,
    ready: Ready,
    draft: &mut Draft,
) -> Result<CompactReply, String> {
    let Ready {
        target,
        plan,
        reply,
        session_id,
        replies_before,
        context,
        record_turns,
        on_gemini,
        strict,
        trigger,
        ledger_usd: _,
    } = ready;
    // The chat as it is now: unchanged since the click, or nothing is written.
    let mut open = target.lock().await;
    let session = open.as_mut().ok_or("the chat closed while compacting")?;
    let now_on = if on_gemini {
        nightloom_service::gemini::compact::from_mark(session).ok()
    } else {
        resume_of(session)
    };
    if now_on.as_deref() != Some(session_id.as_str()) || moved(session) != replies_before {
        return Err("A message went in while compacting — nothing changed; compact again".into());
    }
    let out = write_compaction(
        session,
        chat,
        plan,
        reply,
        session_id,
        context,
        &trigger,
        strict,
        record_turns,
        draft,
    )
    .await?;
    drop(open);
    if !on_gemini {
        fresh_session(state, chat);
    }
    Ok(out)
}

/// Item 1271r: the chat whose rolling-summary fold is running. One fold
/// at a time across every chat (review 2026-12-16, 4: several Sonnet
/// processes at one tick would load his Mac); the others wait a tick.
static FOLDING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

/// Item 1271r: fold spend not on the chat's log yet (he sent before the
/// fold ended) waits on disk, `<config>/rolling-spend/<chat>.json`, so a
/// quit does not lose it (review 2026-12-16, 3); recorded after a later
/// reply.
static HELD_SPEND: Mutex<()> = Mutex::new(());

fn held_spend_dir() -> Option<std::path::PathBuf> {
    nightloom_service::project::config_dir().map(|c| c.join("rolling-spend"))
}

fn held_spend_file(dir: &Path, chat: &str) -> std::path::PathBuf {
    let safe: String = chat
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    dir.join(format!("{safe}.json"))
}

struct FoldClaim(String);

impl FoldClaim {
    fn take(chat: &str) -> Option<Self> {
        let mut folding = FOLDING.lock().unwrap_or_else(|p| p.into_inner());
        if !folding.is_empty() {
            return None;
        }
        folding.insert(chat.to_string());
        Some(Self(chat.to_string()))
    }
}

impl Drop for FoldClaim {
    fn drop(&mut self) {
        FOLDING
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.0);
    }
}

/// Item 1271r: a fold's request as the cost chip counts a helper: plan
/// tokens on his subscription (no dollars), dollars on an API key.
fn fold_run(r: &telemetry::Request, subscription: bool) -> HelperRun {
    HelperRun {
        engine: "claude".into(),
        model: r.model.clone(),
        usd: if subscription { None } else { r.cost_usd },
        input: r.input_tokens + r.cache_read_tokens + r.cache_write_tokens,
        cached: r.cache_read_tokens,
        output: r.output_tokens,
        write: false,
    }
}

/// Item 1271r: put fold spend (`runs`, with any held for the chat in
/// `held`) on the chat's log, after its newest reply — only when the log
/// ends on a reply; else it is held. `true` when the log was written (the
/// window re-reads it).
fn log_spend(
    session: Option<&mut Session>,
    held: Option<&Path>,
    chat: &str,
    mut runs: Vec<HelperRun>,
) -> bool {
    let _g = HELD_SPEND.lock().unwrap_or_else(|p| p.into_inner());
    let file = held.map(|d| held_spend_file(d, chat));
    if let Some(f) = &file
        && let Ok(text) = std::fs::read_to_string(f)
    {
        let mut kept: Vec<HelperRun> = serde_json::from_str(&text).unwrap_or_default();
        kept.append(&mut runs);
        runs = kept;
    }
    if runs.is_empty() {
        return false;
    }
    let hold = |runs: &[HelperRun]| {
        if let Some(f) = &file {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if let Ok(json) = serde_json::to_string(runs) {
                let _ = std::fs::write(f, json);
            }
        }
    };
    let Some(session) = session else {
        hold(&runs);
        return false;
    };
    let on_reply = session
        .events()
        .iter()
        .rev()
        .find_map(|e| match e {
            SessionEvent::AssistantMessage { .. } => Some(true),
            SessionEvent::UserMessage { .. } => Some(false),
            _ => None,
        })
        .unwrap_or(false);
    if on_reply {
        session.record(SessionEvent::HelperSpend {
            runs,
            at: chrono::Utc::now(),
        });
        if let Some(f) = &file {
            let _ = std::fs::remove_file(f);
        }
        true
    } else {
        hold(&runs);
        false
    }
}

/// Item 1271r (review 2026-12-16, 3): the window re-reads a chat whose log
/// gained fold spend in the background, so its cost chip shows it — the
/// event it already re-reads a chat on.
fn spend_logged(app: &AppHandle, chat: &str) {
    let _ = app.emit("away-replaced", serde_json::json!({ "chats": [chat] }));
}

/// Item 1271r: a fold not started because the chat was held at that
/// moment (a turn, an aside, a compaction, another fold); the clock tries
/// the same reply again.
pub(crate) const FOLD_HELD: &str = "held";

/// Item 1271r (re-review A): the longest a fold's ledger requests may take
/// (a one-shot ledger of a long chat takes a few minutes; four attempts at
/// most).
const FOLD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Run a fold's `ask` for at most `limit`; past it, `cancel` stops the
/// request and the fold counts as failed (it waits 3 sends).
async fn fold_deadline(
    limit: Duration,
    cancel: &CancellationToken,
    ask: impl std::future::Future<Output = auto_compact::Asked>,
) -> auto_compact::Asked {
    match tokio::time::timeout(limit, ask).await {
        Ok(asked) => asked,
        Err(_) => {
            cancel.cancel();
            auto_compact::Asked {
                reply: Err(format!(
                    "the fold's ledger request took over {} minutes — stopped",
                    limit.as_secs() / 60
                )),
                attempts: Vec::new(),
                sections_ok: false,
            }
        }
    }
}

/// What one fold did.
pub(crate) struct Folded {
    /// Its requests (one, or more on a retry).
    pub requests: usize,
    /// Written, or why not (nothing was written).
    pub outcome: Result<(), String>,
}

/// Item 1271r: one background fold of chat `chat`'s rolling summary
/// (`compact_ledger::rolling`), when one is due. It never waits on the
/// chat: a turn, an aside or a compaction holding it skips the fold
/// ([`FOLD_HELD`]; the clock tries again); `Ok(None)` is nothing due, or
/// not a chat that folds. The request is the compaction's own ledger request (Sonnet, no
/// tools, no session), so the chat's cache is never read or written. Its
/// spend goes on the chat's log as a helper's, for the cost chip.
pub(crate) async fn fold(
    app: &AppHandle,
    state: &AppState,
    chat: &str,
    project: Option<&str>,
    context: u64,
) -> Result<Option<Folded>, String> {
    if running(chat) {
        return Err(FOLD_HELD.into());
    }
    let Some(_claim) = FoldClaim::take(chat) else {
        return Err(FOLD_HELD.into());
    };
    // No agent (the app relaunched and no turn ran since): left for the
    // next reply, which makes one.
    let Some(slot) = state.agents.existing(chat) else {
        return Ok(None);
    };
    let Ok(agent) = slot.try_lock_owned() else {
        return Err(FOLD_HELD.into());
    };
    let spec = agent.spec().clone();
    drop(agent);
    let target = chat_target(state, chat, project).await?;
    if commands::gemini::is_gemini_target(state, &target)
        || commands::codex::is_codex_target(state, &target)
    {
        return Ok(None);
    }
    let (sid, his_now, live) = {
        let Ok(mut open) = target.try_lock() else {
            return Err(FOLD_HELD.into());
        };
        let Some(session) = open.as_mut() else {
            return Ok(None);
        };
        // Held spend from an earlier fold, now that the chat is idle.
        if log_spend(Some(session), held_spend_dir().as_deref(), chat, Vec::new()) {
            spend_logged(app, chat);
        }
        if session.mode() != ChatMode::Normal {
            return Ok(None);
        }
        let Some(id) = resume_of(session) else {
            return Ok(None);
        };
        (
            id,
            moved(session).1 as u64,
            session.active_compact().cloned(),
        )
    };
    let workspace = spec.workspace.clone();
    let real = compact_ledger::compact_dir(&workspace, chat);
    let (sid2, real2) = (sid.clone(), real.clone());
    let planned = blocking(move || -> Result<_, String> {
        let projects = cli_session::projects_dir().ok_or("no home folder")?;
        let file = cli_session::find(&projects, &workspace, &sid2).map_err(|e| e.to_string())?;
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let helpers = compact_ledger::helper_logs(&file, &text);
        compact_ledger::rolling::plan_fold(
            &Folder::live(real2, live.as_ref()),
            &sid2,
            &text,
            &helpers,
            context,
            his_now,
            &chrono::Local,
        )
        .map_err(|e| e.to_string())
    })
    .await?;
    let Some(planned) = planned else {
        return Ok(None);
    };
    let scratch = std::env::temp_dir().join("nightloom-compact-ledger");
    std::fs::create_dir_all(&scratch).map_err(|e| format!("no scratch folder: {e}"))?;
    let mut pass = PassSpec::new(spec.binary.clone(), Vec::new());
    pass.safe_mode = spec.safe_mode;
    pass.use_subscription = spec.use_subscription;
    let ledger_spec = compact_ledger::ledger_spec(&pass, &scratch);
    let request = planned.plan.request.clone();
    let figures: Mutex<Vec<telemetry::Request>> = Mutex::default();
    let cancel = CancellationToken::new();
    // Strict, as an automatic compaction: all five sections or nothing.
    // Re-review A: bounded, so a hung CLI request cannot hold the one-fold
    // slot (every chat's folds) until the app quits.
    let asked = fold_deadline(
        FOLD_TIMEOUT,
        &cancel,
        auto_compact::ask_ledger(true, |n| {
            let (spec, figures, cancel) = (ledger_spec.clone(), &figures, &cancel);
            let request = compact_ledger::request_for(&request, n);
            async move {
                let sent = Instant::now();
                let outcome = ClaudeCodeAgent::new(spec)
                    .run_turn(request.as_str(), cancel, &mut |_| {})
                    .await
                    .map_err(|e| e.to_string())?;
                figures.lock().unwrap_or_else(|p| p.into_inner()).push(
                    telemetry::Request::from_usage(
                        outcome.model.clone(),
                        &outcome.usage,
                        outcome.cost_usd,
                        sent.elapsed().as_millis() as u64,
                    ),
                );
                if outcome.is_error {
                    return Err(outcome.text.trim().to_string());
                }
                Ok(outcome.text)
            }
        }),
    )
    .await;
    let figures = figures.into_inner().unwrap_or_else(|p| p.into_inner());
    let runs: Vec<HelperRun> = figures
        .iter()
        .map(|r| fold_run(r, spec.use_subscription))
        .collect();
    let cid = chat.to_string();
    let outcome = match asked.reply {
        Ok(reply) => {
            blocking(move || {
                compact_ledger::rolling::finish_fold(planned, &reply, &cid)
                    .map_err(|e| e.to_string())
            })
            .await
        }
        Err(e) => {
            let (real, sid) = (real.clone(), sid.clone());
            let _ = blocking(move || -> Result<(), String> {
                compact_ledger::rolling::note_failed(&real, &sid, his_now);
                Ok(())
            })
            .await;
            Err(e)
        }
    };
    let requests = runs.len();
    let held = held_spend_dir();
    let logged = match target.try_lock() {
        Ok(mut open) => log_spend(open.as_mut(), held.as_deref(), chat, runs),
        Err(_) => log_spend(None, held.as_deref(), chat, runs),
    };
    if logged {
        spend_logged(app, chat);
    }
    Ok(Some(Folded { requests, outcome }))
}

/// Item 1181: the Claude Code CLI the ledger request of a Gemini chat runs
/// on (his Claude plan, as every Nightloom compaction's ledger is), with
/// the Gemini chat's folder; `claude` resolved as a connect resolves it.
fn gemini_ledger_spec(state: &AppState, chat: &str) -> Result<AgentSpec, String> {
    let engine = commands::gemini::engine_of(state, chat)
        .ok_or("This Gemini chat has no engine on this Mac yet — send it a message first")?;
    let binary = commands::cli::cli_binary(None)
        .to_string_lossy()
        .into_owned();
    Ok(PassSpec::new(binary, Vec::new()).spec_in(engine.spec().workspace))
}

/// [`read_chat`] for a Gemini chat: its mark stands where a Claude Code
/// session id would.
fn read_gemini_chat(
    session: &Session,
    draft: &mut Draft,
) -> Result<(String, (usize, usize), u64), String> {
    match session.mode() {
        ChatMode::Normal => {}
        ChatMode::Incognito => {
            return Err("Compact is off in incognito chats — its record would be a file other chats can read".into());
        }
        ChatMode::Ephemeral => {
            return Err("Compact is off in a chat that keeps no log".into());
        }
    }
    draft.recordable = telemetry::may_record(session.mode());
    draft.line.engine = "gemini".into();
    draft.line.model = nightloom_service::agent_turn::last_model(session);
    let id = nightloom_service::gemini::compact::from_mark(session)?;
    Ok((
        id,
        moved(session),
        session.last_reply_context().map(|(c, _)| c).unwrap_or(0),
    ))
}

/// Item 1271: a busy stretch's summary, made in the background and not yet
/// written — held until his "Continue from summary" or until it is passed
/// over (dropped: nothing was written, so nothing changes).
pub(crate) struct Held {
    ready: Box<Ready>,
    draft: Draft,
    started: Instant,
    /// The summary's cost and how long it took.
    pub(crate) ledger_usd: f64,
    pub(crate) ledger_ms: u64,
}

/// Make chat `chat`'s summary for the busy-stretch card: [`prepare`] with
/// the trigger `busy-stretch` (strict, as an automatic one), nothing
/// written. `cancel` stops it (a send moved the chat).
pub(crate) async fn prepare_swap(
    app: &AppHandle,
    state: &AppState,
    chat: &str,
    project: Option<&str>,
    cancel: &CancellationToken,
) -> Result<Held, String> {
    let started = Instant::now();
    let mut draft = Draft::default();
    draft.line.at = chrono::Utc::now();
    draft.line.chat = chat.to_string();
    draft.line.engine = "claude-code".into();
    draft.line.trigger = nightloom_service::busy_stretch::TRIGGER.into();
    draft.line.surface = "mac".into();
    match prepare(app, state, chat, project, &mut draft, cancel).await? {
        Prepared::Codex(_) => Err("A ChatGPT chat compacts by itself".into()),
        Prepared::Ledger(ready) => Ok(Held {
            ledger_usd: ready.ledger_usd,
            ledger_ms: started.elapsed().as_millis() as u64,
            ready,
            draft,
            started,
        }),
    }
}

/// His "Continue from summary": write `held` as his Compact click writes a
/// compaction (the same files, divider and Undo), if the chat has not
/// moved; the telemetry line and the window's event as for any compaction.
/// `at_send`: his send did it (item 1355), not his click.
pub(crate) async fn accept_swap(
    app: &AppHandle,
    state: &AppState,
    chat: &str,
    held: Held,
    surface: &str,
    at_send: bool,
) -> Result<CompactReply, String> {
    let claim = Claim::take(chat).ok_or("This chat is already compacting")?;
    let Held {
        ready,
        mut draft,
        started,
        ..
    } = held;
    draft.line.surface = surface.to_string();
    let out = finish(state, chat, *ready, &mut draft).await;
    drop(claim);
    keep(draft, &out, started).await;
    match &out {
        Ok(r) => tell_swap(app, chat, "done", done_message(r), at_send),
        Err(e) => tell_swap(app, chat, "failed", e.clone(), at_send),
    }
    out
}

/// "Continue from the full chat instead": the chat goes back to the CLI
/// session its newest compaction left. Nothing is deleted.
#[tauri::command]
pub(crate) async fn uncompact_claude(
    state: State<'_, AppState>,
    chat: String,
    project: Option<String>,
) -> Result<(), String> {
    let target = chat_target(&state, &chat, project.as_deref()).await?;
    // ~~A Gemini chat (item 1125): no compaction of ours to undo.~~ Item
    // 1181: the chat goes back to the Gemini mark its compaction left; that
    // session continues (re-seeded if Antigravity lost it).
    if commands::gemini::is_gemini_target(&state, &target) {
        let mut open = target.try_lock().map_err(|_| BUSY.to_string())?;
        let session = open.as_mut().ok_or("no chat is open")?;
        let undo = telemetry::may_record(session.mode())
            .then(|| telemetry::undo_line(session, &chat, chrono::Utc::now()))
            .flatten();
        nightloom_service::gemini::compact::undo(session)?;
        if let Some(line) = undo {
            telemetry::record(&Line::Undo(line));
        }
        return Ok(());
    }
    // A ChatGPT chat (item 1121): the log goes back to the mark before the
    // compaction; its next turn forks the Codex thread there.
    if commands::codex::is_codex_target(&state, &target) {
        let mut open = target.try_lock().map_err(|_| BUSY.to_string())?;
        let session = open.as_mut().ok_or("no chat is open")?;
        nightloom_service::codex::compact::undo(session)?;
        return Ok(());
    }
    // The agent first (lock order: the agent, then the chat), never waited on.
    let mut agent = match state.agents.existing(&chat) {
        Some(slot) => Some(slot.try_lock_owned().map_err(|_| BUSY.to_string())?),
        None => None,
    };
    let mut open = target.try_lock().map_err(|_| BUSY.to_string())?;
    let session = open.as_mut().ok_or("no chat is open")?;
    // Item 1062: the undo's line, read before the undo is recorded.
    let undo = telemetry::may_record(session.mode())
        .then(|| telemetry::undo_line(session, &chat, chrono::Utc::now()))
        .flatten();
    let from = session
        .undo_compact()
        .ok_or("This chat is not on a compaction now")?;
    if let Some(line) = undo {
        telemetry::record(&Line::Undo(line));
    }
    if let Some(agent) = agent.as_mut() {
        agent.set_resume(Some(from));
    }
    Ok(())
}

// ---- Item 1063b: a compaction the away server made while the Mac was closed ----

/// How the Mac answered a compaction the away server made.
pub(crate) enum FlyApplied {
    /// Applied: the chat runs on the server's ledger; the window was told.
    Applied(String),
    /// Not applied, and it never will be (the chat moved, a switch is off,
    /// it failed on the server): the server is told, the Mac's own rule
    /// still runs.
    Dropped(String),
    /// Not now (the chat is busy): asked again at the next heartbeat.
    Later(String),
}

enum FlyStop {
    Drop(String),
    Later(String),
}

/// Apply the away server's compaction `r` to chat `chat` (of `project`;
/// its keep-warm folder `ask_dir`) — only if, at this moment and under the
/// chat's own locks, the chat is idle, his switches still allow it, and it
/// has not moved since the kit (the same CLI session, replies and his
/// messages, and a request that hashes to the server's). Applying is the
/// last half of [`compact_chat`]: the Mac re-plans from its own files and
/// finishes with the server's ledger, so Undo is its own. Applied, the
/// reply is marked tried, so the Mac's rule does not compact it again.
pub(crate) async fn apply_fly(
    app: &AppHandle,
    state: &AppState,
    chat: &str,
    project: Option<&str>,
    ask_dir: &Path,
    r: &FlyResult,
) -> FlyApplied {
    let Some(claim) = Claim::take(chat) else {
        return FlyApplied::Later("this chat is compacting".into());
    };
    // The line's time is the server's work and the Mac's.
    let started = Instant::now()
        .checked_sub(Duration::from_millis(r.total_ms))
        .unwrap_or_else(Instant::now);
    let mut draft = Draft::default();
    draft.line.at = chrono::Utc::now();
    draft.line.chat = chat.to_string();
    draft.line.engine = "claude-code".into();
    draft.line.trigger = auto_compact::TRIGGER_FLY.into();
    draft.line.surface = fly_compact::SURFACE.into();
    let out = fly_run(app, state, chat, project, ask_dir, r, &mut draft).await;
    drop(claim);
    let out = match out {
        Ok(reply) => Ok(reply),
        Err(FlyStop::Drop(why)) => Err(why),
        Err(FlyStop::Later(why)) => return FlyApplied::Later(why),
    };
    keep(draft, &out, started).await;
    match out {
        Ok(reply) => {
            let message = done_message(&reply);
            tell(
                app,
                chat,
                auto_compact::TRIGGER_FLY,
                "done",
                message.clone(),
            );
            FlyApplied::Applied(message)
        }
        Err(why) => FlyApplied::Dropped(why),
    }
}

async fn fly_run(
    app: &AppHandle,
    state: &AppState,
    chat: &str,
    project: Option<&str>,
    ask_dir: &Path,
    r: &FlyResult,
    draft: &mut Draft,
) -> Result<CompactReply, FlyStop> {
    use FlyStop::{Drop, Later};
    let gone = |e: String| Drop(format!("discarded: {e}"));
    let target = chat_target(state, chat, project).await.map_err(gone)?;
    if state.agents.busy(chat) || crate::auto_compact::queued_for(app, state, chat) {
        return Err(Later(BUSY.into()));
    }
    let spec = chat_spec(state, chat, &target)
        .await
        .map_err(|e| if e == BUSY { Later(e) } else { gone(e) })?;
    let mut open = target.try_lock().map_err(|_| Later(BUSY.into()))?;
    let session = open
        .as_mut()
        .ok_or_else(|| Drop("discarded: no chat is open".into()))?;
    let (session_id, now_counts, context) = read_chat(session, draft).map_err(gone)?;
    // Item 1114: the kit carried this compaction's ledger (fly_warm).
    let live = session.active_compact().cloned();
    // What the server made, for the line whatever happens next.
    draft.line.context_before = r.context;
    draft.line.from_session = r.session_id.clone();
    draft.line.workspace = spec.workspace.to_string_lossy().into_owned();
    draft.line.n = r.n;
    draft.line.merge = r.merge;
    draft.line.span_turns = r.span_turns;
    draft.line.working_set = r.working.len();
    draft.line.request = r.last_request();
    draft.line.retries = r.retries;
    draft.line.sections_ok = r.sections_ok;
    draft.meta.insert(
        "attempts".into(),
        serde_json::to_value(&r.attempts).unwrap_or_default(),
    );
    draft.meta.insert(
        "params".into(),
        serde_json::json!({
            "model": compact_ledger::LEDGER_MODEL,
            "tools": [],
            "max_turns": 1,
            "no_session_persistence": true,
            "safe_mode": true,
            "use_subscription": true,
            "made_on": fly_compact::SURFACE,
            "made_ms": r.made_ms,
            "server_total_ms": r.total_ms,
            "cost_usd": r.cost_usd,
            "nightloom_version": env!("CARGO_PKG_VERSION"),
        }),
    );
    draft.reply = r
        .attempts
        .last()
        .and_then(|a| a.reply.clone())
        .or_else(|| r.reply.clone());
    // His switches, asked again now.
    if !auto_compact::load_default(nightloom_service::project::config_dir().as_deref()) {
        return Err(Drop(
            "discarded: automatic compaction is off in Settings".into(),
        ));
    }
    if auto_compact::ChatFile::load(ask_dir).never {
        return Err(Drop(
            "discarded: this chat is marked never to compact automatically".into(),
        ));
    }
    let Some(asked) = fly_compact::asked(r) else {
        return Err(Drop(format!(
            "failed on the away server: {}",
            r.reason.as_deref().unwrap_or("no ledger came back")
        )));
    };
    fly_compact::unmoved(r, Some(&session_id), now_counts).map_err(Drop)?;
    if spec.workspace != Path::new(&r.workspace) {
        return Err(Drop(
            "discarded: the chat's folder is not the one the server compacted".into(),
        ));
    }
    // The Mac's own plan from its own files: the same request, or nothing.
    let (workspace, sid, made) = (spec.workspace.clone(), session_id.clone(), r.clone());
    let folder_dir = compact_ledger::compact_dir(&workspace, chat);
    let (plan, source) = blocking(move || -> Result<_, String> {
        let projects = cli_session::projects_dir().ok_or("no home folder")?;
        let file = cli_session::find(&projects, &workspace, &sid).map_err(|e| e.to_string())?;
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let mut source = source_meta(&sid, &file, &text);
        if let Some(o) = source.as_object_mut() {
            o.insert("server_sha256".into(), made.source_sha256.clone().into());
            o.insert("server_bytes".into(), made.source_bytes.into());
        }
        // Item 1101: helpers counted as the Mac's own compaction counts
        // them (the working set kept is this plan's).
        let helpers = compact_ledger::helper_logs(&file, &text);
        let folder = Folder::live(folder_dir, live.as_ref());
        let plan = fly_compact::replan(&made, folder, &text, &helpers)?;
        Ok((plan, source))
    })
    .await
    .map_err(|e| {
        Drop(if e.starts_with("discarded") {
            e
        } else {
            format!("discarded: {e}")
        })
    })?;
    note_plan(draft, &plan);
    note_source(draft, &plan, source);
    let record_turns = plan.span.next_turn.saturating_sub(1);
    let reply = asked.reply.map_err(Drop)?;
    let out = write_compaction(
        session,
        chat,
        plan,
        reply,
        session_id,
        context,
        auto_compact::TRIGGER_FLY,
        true,
        record_turns,
        draft,
    )
    .await
    .map_err(Drop)?;
    drop(open);
    fresh_session(state, chat);
    // Applied: the Mac's own rule leaves this reply alone.
    let _ = auto_compact::mark_tried(ask_dir, r.reply_sent_ms);
    let _ = auto_compact::mark_outcome(
        ask_dir,
        auto_compact::Last {
            at_ms: chrono::Utc::now().timestamp_millis(),
            ok: true,
            reason: None,
            trigger: auto_compact::TRIGGER_FLY.into(),
        },
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Item 1362: "compact when it ends" waits while the reply — or a
    /// background step it left running — holds the chat, goes only after
    /// an idle settle, and gives up after 12 hours.
    #[test]
    fn compact_after_waits_for_the_reply_and_its_background_steps() {
        let m = Duration::from_secs(60);
        assert_eq!(after_step(true, false, m), AfterStep::Wait);
        assert_eq!(after_step(true, true, m), AfterStep::Wait, "busy again");
        assert_eq!(after_step(false, false, m), AfterStep::Settle);
        assert_eq!(after_step(false, true, m), AfterStep::Go);
        assert_eq!(after_step(true, false, AFTER_GIVE_UP), AfterStep::GiveUp);
        assert!(raced(BUSY));
        assert!(raced(
            "A message went in while compacting — nothing changed; compact again"
        ));
        assert!(!raced("Compact is for Claude Code chats"));
    }

    fn run(output: u64) -> HelperRun {
        HelperRun {
            engine: "claude".into(),
            model: Some("claude-sonnet-5-5".into()),
            usd: None,
            input: 1_000,
            cached: 0,
            output,
            write: false,
        }
    }

    fn spend(s: &Session) -> Vec<Vec<HelperRun>> {
        s.events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::HelperSpend { runs, .. } => Some(runs.clone()),
                _ => None,
            })
            .collect()
    }

    /// Item 1271r: fold spend goes on the log only after a reply; sent
    /// before the fold ended, it waits on disk (a quit keeps it) and joins
    /// the next reply's.
    #[test]
    fn fold_spend_waits_on_disk_for_a_reply() {
        let held = std::env::temp_dir().join(format!("nl-1271r-{}", uuid::Uuid::new_v4()));
        let chat = format!("c-{}", uuid::Uuid::new_v4());
        let mut s = Session::new();
        s.record_user("one");
        s.record_assistant(
            "claude-opus-5-5",
            vec![nightloom_core::ContentBlock::Text { text: "a".into() }],
            None,
            nightloom_core::Usage::default(),
        );
        assert!(log_spend(Some(&mut s), Some(&held), &chat, vec![run(1)]));
        assert_eq!(spend(&s), vec![vec![run(1)]]);
        s.record_user("two");
        assert!(!log_spend(Some(&mut s), Some(&held), &chat, vec![run(2)]));
        assert!(held_spend_file(&held, &chat).is_file(), "held on disk");
        assert!(
            !log_spend(None, Some(&held), &chat, vec![run(3)]),
            "chat busy"
        );
        assert_eq!(spend(&s).len(), 1, "nothing after his message");
        s.record_assistant(
            "claude-opus-5-5",
            vec![nightloom_core::ContentBlock::Text { text: "b".into() }],
            None,
            nightloom_core::Usage::default(),
        );
        assert!(log_spend(Some(&mut s), Some(&held), &chat, Vec::new()));
        assert_eq!(spend(&s)[1], vec![run(2), run(3)]);
        assert!(
            !held_spend_file(&held, &chat).exists(),
            "cleared once logged"
        );
        let _ = std::fs::remove_dir_all(held);
    }

    /// Item 1271r (re-review A): a hung fold request is stopped at the
    /// deadline — its token cancelled, a failure returned — so the slot is
    /// given back.
    #[tokio::test]
    async fn a_hung_fold_is_stopped_at_its_deadline() {
        let cancel = CancellationToken::new();
        let hung = std::future::pending::<auto_compact::Asked>();
        let asked = fold_deadline(Duration::from_millis(50), &cancel, hung).await;
        assert!(asked.reply.is_err());
        assert!(cancel.is_cancelled(), "the request is stopped");
        let cancel = CancellationToken::new();
        let quick = async {
            auto_compact::Asked {
                reply: Ok("ledger".into()),
                attempts: Vec::new(),
                sections_ok: true,
            }
        };
        let asked = fold_deadline(FOLD_TIMEOUT, &cancel, quick).await;
        assert_eq!(asked.reply.as_deref(), Ok("ledger"));
        assert!(!cancel.is_cancelled());
    }

    /// Item 1271r (review 4): one fold at a time across every chat.
    #[test]
    fn one_fold_runs_at_a_time() {
        let a = FoldClaim::take("chat-a-1271r").expect("first");
        assert!(FoldClaim::take("chat-b-1271r").is_none());
        drop(a);
        assert!(FoldClaim::take("chat-b-1271r").is_some());
    }
}
