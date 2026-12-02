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

#[allow(unused_imports)]
use crate::*;
use nightloom_core::CompactMark;
use nightloom_service::auto_compact;
use nightloom_service::compact_ledger::{self, Folder};
use nightloom_service::compact_telemetry::{self as telemetry, CompactionLine, Line};
use nightloom_service::{ClaudeCodeAgent, PassSpec};
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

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
fn moved(session: &Session) -> (usize, usize) {
    let his = session
        .events()
        .iter()
        .filter(|e| matches!(e, nightloom_core::SessionEvent::UserMessage { .. }))
        .count();
    (nightloom_service::cache_miss::assistant_count(session), his)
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
    {
        let mut running = RUNNING.lock().unwrap_or_else(|p| p.into_inner());
        if !running.insert(chat.clone()) {
            return Err("This chat is already compacting".into());
        }
    }
    let started = Instant::now();
    let mut draft = Draft::default();
    draft.line.at = chrono::Utc::now();
    draft.line.chat = chat.clone();
    draft.line.engine = "claude-code".into();
    draft.line.trigger = trigger.unwrap_or_else(|| "click".into());
    draft.line.surface = surface.unwrap_or_else(|| "mac".into());
    let trigger = draft.line.trigger.clone();
    let out = run(&app, state, &chat, project.as_deref(), &mut draft).await;
    RUNNING
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&chat);
    keep(draft, &out, started).await;
    match &out {
        Ok(r) => tell(
            &app,
            &chat,
            &trigger,
            "done",
            format!(
                "Compacted at {} · ledger {} characters",
                r.turn, r.ledger_chars
            ),
        ),
        Err(e) => tell(&app, &chat, &trigger, "failed", e.clone()),
    }
    out
}

async fn run(
    app: &AppHandle,
    state: &AppState,
    chat: &str,
    project: Option<&str>,
    draft: &mut Draft,
) -> Result<CompactReply, String> {
    let trigger = draft.line.trigger.clone();
    // Item 1063, fix A: an automatic compaction retries once and keeps the
    // ledger only with all five sections.
    let strict = auto_compact::is_auto(&trigger);
    let target = chat_target(state, chat, project).await?;
    // The chat's agent, only to read its spec; never waited on (a turn or
    // an aside holds it).
    let spec = match state.agents.existing(chat) {
        Some(slot) => slot
            .try_lock_owned()
            .map_err(|_| BUSY.to_string())?
            .spec()
            .clone(),
        None => {
            let guard = lock_agent_at(state, &target).await;
            guard
                .as_ref()
                .ok_or("Compact is for Claude Code chats — this chat is not on that engine")?
                .spec()
                .clone()
        }
    };
    let (session_id, replies_before, context) = {
        let open = target.try_lock().map_err(|_| BUSY.to_string())?;
        let session = open.as_ref().ok_or("no chat is open")?;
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
        (
            id,
            moved(session),
            session.last_reply_context().map(|(c, _)| c).unwrap_or(0),
        )
    };
    tell(
        app,
        chat,
        &trigger,
        "running",
        "Compacting — writing the record and the ledger",
    );
    draft.line.context_before = context;
    draft.line.from_session = session_id.clone();
    draft.line.workspace = spec.workspace.to_string_lossy().into_owned();
    let workspace = spec.workspace.clone();
    let folder_dir = compact_ledger::compact_dir(&workspace, chat);
    let sid = session_id.clone();
    let (plan, source) = blocking(move || -> Result<_, String> {
        let projects = cli_session::projects_dir().ok_or("no home folder")?;
        let file = cli_session::find(&projects, &workspace, &sid).map_err(|e| e.to_string())?;
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        // Item 1062: the source the record was rendered from, by hash.
        let source = serde_json::json!({
            "session": sid,
            "file": file.to_string_lossy(),
            "bytes": text.len(),
            "sha256": telemetry::sha256(text.as_bytes()),
        });
        // Item 1098: the helpers' logs, whose file calls the working set
        // counts — found by the ids this session recorded, in any session
        // folder of the project (a resumed chat's stay under the old one).
        let helpers = compact_ledger::helper_logs(&file, &text);
        let plan =
            compact_ledger::plan_with(Folder::new(folder_dir), &text, &helpers, &chrono::Local)
                .map_err(|e| e.to_string())?;
        Ok((plan, source))
    })
    .await?;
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
    let mut source = source;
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
    let figures: Mutex<Vec<telemetry::Request>> = Mutex::default();
    let asked = auto_compact::ask_ledger(strict, |_| {
        let (spec, request, figures) = (ledger_spec.clone(), &request, &figures);
        async move {
            let sent = Instant::now();
            let outcome = ClaudeCodeAgent::new(spec)
                .run_turn(request.as_str(), &CancellationToken::new(), &mut |_| {})
                .await
                .map_err(|e| e.to_string())?;
            figures
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(telemetry::Request::from_usage(
                    outcome.model.clone(),
                    &outcome.usage,
                    outcome.cost_usd,
                    sent.elapsed().as_millis() as u64,
                ));
            if outcome.is_error {
                return Err(outcome.text.trim().to_string());
            }
            Ok(outcome.text)
        }
    })
    .await;
    let figures = figures.into_inner().unwrap_or_else(|p| p.into_inner());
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
    // The chat as it is now: unchanged since the click, or nothing is written.
    let mut open = target.lock().await;
    let session = open.as_mut().ok_or("the chat closed while compacting")?;
    if resume_of(session).as_deref() != Some(session_id.as_str())
        || moved(session) != replies_before
    {
        return Err("A message went in while compacting — nothing changed; compact again".into());
    }
    let (sid, cid) = (session_id.clone(), chat.to_string());
    let done = blocking(move || {
        plan.finish_with(&reply, &sid, &cid, strict)
            .map_err(|e| e.to_string())
    })
    .await?;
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
            trigger: strict.then(|| trigger.clone()),
        },
    );
    drop(open);
    // The next turn starts a fresh session (the turn engine also does this
    // when it carries the brief); never waited on.
    if let Some(slot) = state.agents.existing(chat)
        && let Ok(mut agent) = slot.try_lock_owned()
    {
        agent.set_resume(None);
    }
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

/// "Continue from the full chat instead": the chat goes back to the CLI
/// session its newest compaction left. Nothing is deleted.
#[tauri::command]
pub(crate) async fn uncompact_claude(
    state: State<'_, AppState>,
    chat: String,
    project: Option<String>,
) -> Result<(), String> {
    let target = chat_target(&state, &chat, project.as_deref()).await?;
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
