//! His Compact on a Claude Code chat (nightshift item 1058): the record by
//! code, the ledger by one Sonnet request, the next message on a fresh CLI
//! session seeded with the ledger — `nightloom_service::compact_ledger` holds
//! every rule; this is the window's half (locks, the CLI's file, events).
//!
//! Only his click calls [`compact_claude`] (the right panel, an aside's
//! column, the phone's chat menu). Nothing is written until the ledger is
//! back; a failure leaves the chat exactly as it was.

#[allow(unused_imports)]
use crate::*;
use nightloom_core::CompactMark;
use nightloom_service::compact_ledger::{self, Folder};
use nightloom_service::{ClaudeCodeAgent, PassSpec};
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

/// Chats with a compaction running, so a second click is refused.
static RUNNING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

/// The window's (and the phone's) word on a compaction: `running`, `done`
/// or `failed`, with the sentence to show.
#[derive(Serialize, Clone)]
struct CompactEvent {
    chat: String,
    stage: &'static str,
    message: String,
}

fn tell(app: &AppHandle, chat: &str, stage: &'static str, message: impl Into<String>) {
    let _ = app.emit(
        "claude-compact",
        CompactEvent {
            chat: chat.to_string(),
            stage,
            message: message.into(),
        },
    );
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

/// Compact chat `chat` (of `project`; `None` is the app-data folder): see
/// the module docs. Refused while the chat's turn or an aside runs, on an
/// incognito or ephemeral chat, and on a chat with no Claude Code session.
#[tauri::command]
pub(crate) async fn compact_claude(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: String,
    project: Option<String>,
) -> Result<CompactReply, String> {
    {
        let mut running = RUNNING.lock().unwrap_or_else(|p| p.into_inner());
        if !running.insert(chat.clone()) {
            return Err("This chat is already compacting".into());
        }
    }
    let out = run(&app, &state, &chat, project.as_deref()).await;
    RUNNING
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&chat);
    match &out {
        Ok(r) => tell(
            &app,
            &chat,
            "done",
            format!(
                "Compacted at {} · ledger {} characters",
                r.turn, r.ledger_chars
            ),
        ),
        Err(e) => tell(&app, &chat, "failed", e.clone()),
    }
    out
}

async fn run(
    app: &AppHandle,
    state: &AppState,
    chat: &str,
    project: Option<&str>,
) -> Result<CompactReply, String> {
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
        "running",
        "Compacting — writing the record and the ledger",
    );
    let workspace = spec.workspace.clone();
    let folder_dir = compact_ledger::compact_dir(&workspace, chat);
    let sid = session_id.clone();
    let plan = blocking(move || -> Result<compact_ledger::Plan, String> {
        let projects = cli_session::projects_dir().ok_or("no home folder")?;
        let file = cli_session::find(&projects, &workspace, &sid).map_err(|e| e.to_string())?;
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        compact_ledger::plan(Folder::new(folder_dir), &text, &chrono::Local)
            .map_err(|e| e.to_string())
    })
    .await?;
    // The Sonnet request: no tools, no project, no session kept.
    let scratch = std::env::temp_dir().join("nightloom-compact-ledger");
    std::fs::create_dir_all(&scratch).map_err(|e| format!("no scratch folder: {e}"))?;
    let mut pass = PassSpec::new(spec.binary.clone(), Vec::new());
    pass.safe_mode = spec.safe_mode;
    pass.use_subscription = spec.use_subscription;
    let outcome = ClaudeCodeAgent::new(compact_ledger::ledger_spec(&pass, &scratch))
        .run_turn(
            plan.request.as_str(),
            &CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .map_err(|e| format!("The ledger request failed: {e} — nothing changed"))?;
    if outcome.is_error {
        return Err(format!(
            "The ledger request failed: {} — nothing changed",
            outcome.text.trim()
        ));
    }
    // The chat as it is now: unchanged since the click, or nothing is written.
    let mut open = target.lock().await;
    let session = open.as_mut().ok_or("the chat closed while compacting")?;
    if resume_of(session).as_deref() != Some(session_id.as_str())
        || moved(session) != replies_before
    {
        return Err("A message went in while compacting — nothing changed; compact again".into());
    }
    let reply = outcome.text.clone();
    let (sid, cid) = (session_id.clone(), chat.to_string());
    let done = blocking(move || plan.finish(&reply, &sid, &cid).map_err(|e| e.to_string())).await?;
    let record = done.record.to_string_lossy().into_owned();
    session.record_compact(
        done.seed.clone(),
        context,
        CompactMark {
            from_session: session_id,
            record: record.clone(),
            turn: done.turn.clone(),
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
    let from = session
        .undo_compact()
        .ok_or("This chat is not on a compaction now")?;
    if let Some(agent) = agent.as_mut() {
        agent.set_resume(Some(from));
    }
    Ok(())
}
