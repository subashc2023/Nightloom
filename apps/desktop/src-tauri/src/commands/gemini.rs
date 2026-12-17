//! The `gemini` engine's commands (item 1125): Gemini on a Google AI Pro
//! plan through the Antigravity CLI — status, the model list, connect, a
//! turn with attachments, Send-now (wave 2), an aside's close — and the
//! backstops that keep a Gemini chat off the paths built for the other
//! engines. The engine is [`nightloom_service::gemini`].

#[allow(unused_imports)]
use crate::*;
use nightloom_service::gemini::{
    self, GeminiEngine, GeminiModel, GeminiOutcome, GeminiSpec, GeminiStatus, models, status,
};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// The provider and engine name of a Gemini connection.
pub(crate) const ENGINE: &str = gemini::AGENT;

/// How long a chat's engine (its `agy acp`) is kept after its last turn.
pub(crate) const IDLE_LIMIT: Duration = Duration::from_secs(30 * 60);

/// Whether the rail is on Gemini.
pub(crate) fn live(state: &AppState) -> bool {
    state.gemini_live.load(Ordering::SeqCst)
}

/// The rail left Gemini: one engine at a time.
pub(crate) fn disconnect(state: &AppState) {
    state.gemini_live.store(false, Ordering::SeqCst);
    *state.gemini_spec.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// Whether this log is a Gemini chat's.
pub(crate) fn in_gemini_chat(session: &Session) -> bool {
    gemini::is_gemini_chat(session)
}

/// Whether `session` (chat `chat`) runs on Gemini: its log says so, or it
/// has an engine here (a chat rewound before its first Gemini mark still
/// keeps its engine — its edits stay off the Claude Code CLI).
pub(crate) fn on_gemini(state: &AppState, session: &Session) -> bool {
    in_gemini_chat(session)
        || state
            .gemini
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains_key(&session.id)
}

/// Refuse `what` in a Gemini chat (a turn on another engine would run
/// without Antigravity's history and end the chat's session).
pub(crate) fn refuse_in_gemini_chat(session: &Session, what: &str) -> Result<(), String> {
    if gemini::is_gemini_chat(session) {
        return Err(format!(
            "cannot {what} in a Gemini chat: Antigravity keeps its own history, and this log is a record of it"
        ));
    }
    Ok(())
}

/// Whether `target`'s chat is a Gemini chat, without waiting on its turn
/// (as [`commands::codex::is_codex_target`]).
pub(crate) fn is_gemini_target(state: &AppState, target: &chats::Target) -> bool {
    let Some(id) = target.id() else {
        return false;
    };
    if state
        .gemini
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains_key(id)
    {
        return true;
    }
    target
        .try_lock()
        .ok()
        .is_some_and(|open| open.as_ref().is_some_and(gemini::is_gemini_chat))
}

/// `chat`'s engine for something that is not a turn of the rail's (an
/// aside): the one it has, else one made from the rail's settings when the
/// rail is on Gemini. `None` when neither.
pub(crate) fn engine_of(state: &AppState, chat: &str) -> Option<Arc<GeminiEngine>> {
    let spec = state
        .gemini_spec
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    match spec {
        Some(spec) => Some(engine_for(state, chat, spec)),
        None => state
            .gemini
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(chat)
            .cloned(),
    }
}

/// A deleted chat's engine goes at once (its `agy acp` is killed).
pub(crate) fn forget(state: &AppState, chat: &str) {
    let gone = state
        .gemini
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(chat);
    if let Some(engine) = gone {
        tauri::async_runtime::spawn(async move { engine.shutdown().await });
    }
}

/// Whether the Antigravity CLI is installed — the path and the version;
/// never the account. Never fails.
#[tauri::command]
pub(crate) async fn gemini_status() -> Result<GeminiStatus, String> {
    Ok(gemini::gemini_status().await)
}

/// Item 1326: [`gemini_status`] plus whether it is signed in and can sign
/// out, asked of `agy acp` with no prompt (Settings → Accounts only). Never fails.
#[tauri::command]
pub(crate) async fn gemini_account_status() -> Result<GeminiStatus, String> {
    Ok(status::gemini_account().await)
}

/// Item 1326: sign the Antigravity CLI out (ACP `logout`), after his confirm.
/// `Err` is a sentence.
#[tauri::command]
pub(crate) async fn gemini_sign_out() -> Result<(), String> {
    status::sign_out(&status::configured_binary()).await
}

/// Item 1182: the Google AI Pro plan's quota windows (`agy usage --json`:
/// no turn, nothing spent), paced and kept for the phone as ChatGPT's are.
/// `Err` is a sentence (not installed, signed out, no answer).
#[tauri::command]
pub(crate) async fn gemini_plan_usage()
-> Result<nightloom_service::codex::limits::CodexPlan, String> {
    let configured = status::configured_binary();
    let binary =
        status::find_binary(&configured).ok_or_else(|| status::not_installed(&configured))?;
    let plan = gemini::usage::read(&binary).await?;
    tokio::task::spawn_blocking(move || nightloom_service::engine_plan::paced("gemini", plan))
        .await
        .map_err(|e| e.to_string())
}

/// The Gemini models the last session offered (cached by every turn);
/// empty before the first Gemini turn — the picker then has the CLI's
/// default only (`models.rs` says why no session is started to ask).
#[tauri::command]
pub(crate) async fn gemini_models() -> Result<Vec<GeminiModel>, String> {
    Ok(nightloom_service::project::config_dir()
        .map(|d| models::load(&d))
        .unwrap_or_default())
}

/// What the window sends `connect_gemini` as `args`.
#[derive(Debug, serde::Deserialize)]
pub(crate) struct GeminiConnectArgs {
    #[serde(default)]
    pub(crate) model: Option<String>,
    #[serde(default)]
    pub(crate) workspace: Option<String>,
    /// Absent reads as asking: the careful side.
    #[serde(default = "ask_by_default")]
    pub(crate) approval: bool,
    #[serde(default)]
    pub(crate) effort: Option<String>,
}

fn ask_by_default() -> bool {
    true
}

fn said(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// The spec `args` asks for.
pub(crate) fn spec_of(args: GeminiConnectArgs, binary: String, workspace: PathBuf) -> GeminiSpec {
    GeminiSpec {
        binary,
        model: said(args.model),
        effort: said(args.effort),
        workspace,
        approval: args.approval,
        home: nightloom_service::project::config_dir(),
        ask_engine: None,
    }
}

/// Connect the `gemini` engine. Refused in a sentence when the CLI is not
/// installed (with the install hint). Clears the other engines, as each of
/// their connects clears this one.
#[tauri::command]
pub(crate) async fn connect_gemini(
    state: State<'_, AppState>,
    args: GeminiConnectArgs,
) -> Result<ConnectedInfo, String> {
    let binary = status::configured_binary();
    if status::find_binary(&binary).is_none() {
        return Err(status::not_installed(&binary));
    }
    let active = state.active().await;
    let workspace = commands::codex::workspace_for(
        active.as_ref().map(Project::workspace_dir),
        args.workspace.as_deref(),
    );
    let spec = spec_of(args, binary, workspace.clone());
    let info = ConnectedInfo {
        provider: ENGINE.into(),
        model: spec.model.clone().unwrap_or_default(),
        context_limit: None,
        workspace: workspace.to_string_lossy().into_owned(),
        price: None,
        mcp: Vec::new(),
        reviewers: Vec::new(),
        project: active.as_ref().map(ProjectInfo::of),
        search: None,
        knowledge: None,
        engine: ENGINE.into(),
        agent: None,
        folders: Vec::new(),
    };
    *state.gemini_spec.lock().unwrap_or_else(|p| p.into_inner()) = Some(spec);
    state.gemini_live.store(true, Ordering::SeqCst);
    // One engine at a time.
    commands::codex::disconnect(&state);
    *state.chat.lock().await = None;
    state.agents.disconnect();
    state.agent_live.store(false, Ordering::SeqCst);
    Ok(info)
}

/// `chat`'s engine with the rail's newest settings; idle ones let go.
fn engine_for(state: &AppState, chat: &str, spec: GeminiSpec) -> Arc<GeminiEngine> {
    let mut engines = state.gemini.lock().unwrap_or_else(|p| p.into_inner());
    engines.retain(|c, e| c == chat || e.busy() || e.idle_for() < IDLE_LIMIT);
    let engine = engines
        .entry(chat.to_string())
        .or_insert_with(|| Arc::new(GeminiEngine::new(spec.clone())))
        .clone();
    engine.set_spec(spec);
    engine
}

/// One turn on the `gemini` engine, streaming the `turn-event`s `send`
/// does; Stop registered by chat and by `stop_key`; approvals on the
/// window gate through [`commands::codex::CodexApprover`] (its call set
/// is shared: an "always" on a CLI engine's card is that CLI's own
/// `allow_always`, never a provider-engine rule).
///
/// `Err` only when the turn may not run at all (not connected, another
/// engine's chat, an attachment that could not be saved). Every other
/// failure is a `GeminiTurn` with `is_error`.
///
/// Wave 2: `images`, `documents`, `files` as `send_codex` takes them —
/// images go as ACP image blocks when Antigravity takes them, else saved
/// in the chat's attachments folder and named; documents and files are
/// saved there and named in the message. The log keeps the chips.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn send_gemini(
    app: AppHandle,
    state: State<'_, AppState>,
    power: State<'_, power::Holder>,
    text: String,
    stop_key: Option<String>,
    images: Option<Vec<ImageInput>>,
    documents: Option<Vec<DocumentInput>>,
    files: Option<Vec<nightloom_service::attach::FileInput>>,
    // Item 1177: a scheduled job's run, off screen in its own chat and
    // project (`runJob`), whatever engine the rail is on.
    chat: Option<String>,
    project: Option<String>,
    job: Option<bool>,
    // Item 1181: a council turn, as `send_codex` takes it — Gemini seats on
    // new sessions seeded with the chat, the chat chairs.
    council: Option<nightloom_service::council::CouncilRequest>,
) -> Result<GeminiOutcome, String> {
    let target = match &chat {
        Some(id) => commands::chat::chat_target(&state, id, project.as_deref()).await?,
        None => state.chats.target(),
    };
    let job = job.unwrap_or(false);
    let rail = state
        .gemini_spec
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let mut spec = if job {
        let codex = commands::codex::job_spec(&state, None, project.as_deref()).await;
        GeminiSpec {
            binary: status::configured_binary(),
            model: rail.as_ref().and_then(|r| r.model.clone()),
            effort: rail.as_ref().and_then(|r| r.effort.clone()),
            workspace: codex.workspace,
            approval: true,
            home: nightloom_service::project::config_dir(),
            ask_engine: None,
        }
    } else {
        rail.ok_or_else(|| "not connected".to_string())?
    };
    let _awake = power.acquire();
    let away_project = state.active().await.map(|p| p.id);
    // Item 1292 review: a chat's changes are labelled with the chat's own
    // project (a job's or background send's, as `send_agent`'s turn_project),
    // not the window's active one.
    let changes_project = if chat.is_some() {
        project.clone()
    } else {
        away_project.clone()
    };
    let log_dir = state.log_dir().await;
    let pending = *state.pending_mode.lock().await;
    let pending_kind = *state.pending_kind.lock().await;
    let (mut held, _) = state
        .chats
        .lock_or_start_at(&target, pending, pending_kind, &log_dir)
        .await?;
    let session: &mut Session = &mut held;
    gemini::engine::can_run_in(session)?;
    // Item 1177: a job's chat holds its run — every permission refused in
    // the Chat policy's words until he approves; approved, none is asked.
    let held = job && session.kind() == ChatKind::Chat;
    if job {
        spec.approval = held;
    }
    state.chats.mark_turn(&session.id);
    // Item 1283: transcript reads of this chat are refused until the turn ends.
    let _running = state.chats.begin_turn(&session.id);
    let chat_id = session.id.clone();
    if session.log_path().is_some() {
        let _ = app.emit("turn-chat", session.id.clone());
    }

    let cancel = CancellationToken::new();
    *state.cancel.lock().unwrap_or_else(|p| p.into_inner()) = cancel.clone();
    let _stop = TurnStop::register(&state.turn_cancels, &chat_id, &cancel);
    let _stop_key = stop_key
        .as_deref()
        .map(|k| TurnStop::register(&state.turn_cancels, k, &cancel));
    if let Some(k) = &stop_key
        && take_early_stop(&state.early_stops, k)
    {
        cancel.cancel();
    }

    // A file that cannot be saved refuses the send before anything is
    // recorded (the draft keeps its chips).
    let input = gemini::GeminiInput::prepare(
        &spec.workspace,
        &chat_id,
        text,
        images.unwrap_or_default(),
        documents.unwrap_or_default(),
        &files.unwrap_or_default(),
    )?;
    // Item 1216 slice 2: `ask_engine`, a helper on any engine, for this chat.
    spec.ask_engine = super::codex::ask_engine_for(
        session,
        &chat_id,
        &log_dir,
        &spec.workspace,
        changes_project.clone(),
    );
    // Item 1323b: the chat's Playwright browser, behind its gate.
    if let Some(a) = spec.ask_engine.as_mut() {
        a.browser = super::codex::browser_for(&app, session, &chat_id, &a.serve.dir, job);
    }
    let _browser_reply = super::codex::BrowserReply::begin(
        spec.ask_engine
            .as_ref()
            .filter(|a| a.browser.is_some())
            .map(|a| a.serve.dir.clone()),
    );
    let _helpers = spec
        .ask_engine
        .as_ref()
        .map(|a| super::codex::HelperStop::arm(&cancel, a.serve.dir.clone()));
    // Item 1216 slice 3: a write helper's edits and commands on this chat's card.
    let _helper_cards = spec.ask_engine.as_ref().map(|a| {
        super::helper_cards::HelperCards::arm(&app, &chat_id, a.serve.dir.clone(), &cancel)
    });
    // Blocker 2694: the helpers that end from here on are this reply's;
    // folded onto the log at the turn's end, before Away relays it.
    let helper_fold = spec.ask_engine.as_ref().map(|a| {
        let now = chrono::Utc::now().timestamp_millis();
        let since =
            nightloom_service::agent::cross::fold_since_in(&a.serve.dir, session.events(), now);
        (a.serve.dir.clone(), since)
    });
    // Item 1292: what this turn changes on disk, for the project's other chats.
    let changes_workspace = spec.workspace.clone();
    let before_look = {
        let at = changes_workspace.clone();
        tokio::task::spawn_blocking(move || nightloom_service::aside_changes::Snapshot::take(&at))
    };
    let span = super::turns::TurnSpan::begin(&changes_workspace);
    let engine = engine_for(&state, &chat_id, spec);
    let approver = commands::codex::CodexApprover {
        pending: &state.gate.pending,
        calls: &state.codex_calls,
        answers: &state.gate.answers,
        chat: &chat_id,
        cancel: &cancel,
        show: |request: ApprovalRequest<'_>| app.emit("tool-approval", request).is_ok(),
    };
    let mut collector = nightloom_service::aside_changes::Collector::new();
    let mut on_event = |e: TurnEvent| {
        collector.on_event(&e);
        let _ = app.emit("turn-event", ChatEvent::new(&chat_id, &e));
    };
    let sealed_before = session.write_failure().is_some();
    let held_approver = nightloom_service::jobs::HeldApprover(&approver);
    let approver: &dyn nightloom_service::Approver = if held { &held_approver } else { &approver };
    let outcome = match council {
        Some(request) => {
            engine
                .run_council(session, input, request, &cancel, approver, &mut on_event)
                .await
        }
        None => {
            engine
                .run_turn_with(session, input, &cancel, approver, &mut on_event)
                .await
        }
    };
    if let Some((dir, since)) = &helper_fold {
        nightloom_service::agent::cross::fold_into(session, dir, *since, &[]);
    }
    crate::away::after_turn(&app, away_project.as_deref());
    // Item 1292: its changed files, for the project's other chats.
    super::turns::emit_chat_changes(
        app.clone(),
        chat_id.clone(),
        changes_project,
        changes_workspace,
        Some(before_look),
        collector,
        span,
    );
    if !sealed_before && let Some(failure) = session.write_failure() {
        let _ = app.emit("turn-notice", failure.summary());
    }
    outcome
}

/// Send-now mid-reply on a Gemini chat (item 1125 wave 2): his message goes
/// into the chat's running turn as a second `session/prompt`, which the
/// turn's loop sends (`gemini::steer`); the turn's stream carries a
/// `message_delivered` event and the log records his message after the
/// reply so far.
///
/// `Err("no reply is running")` — Codex's sentence, which the window
/// matches — when no turn of the chat streams: the window then sends it as
/// a normal message. Any other `Err` keeps the row queued. `id` is the
/// window's id for the queued message; absent, one is made.
#[tauri::command]
pub(crate) async fn steer_gemini(
    state: State<'_, AppState>,
    text: String,
    images: Option<Vec<ImageInput>>,
    documents: Option<Vec<DocumentInput>>,
    files: Option<Vec<nightloom_service::attach::FileInput>>,
    id: Option<String>,
) -> Result<(), String> {
    let not_running = || gemini::steer::NOT_RUNNING.to_string();
    let target = state.chats.target();
    let chat = target.id().ok_or_else(not_running)?.to_string();
    let engine = state
        .gemini
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&chat)
        .cloned()
        .ok_or_else(not_running)?;
    // Refused before any file is saved when the reply has ended (the
    // window then sends it normally, which saves them itself).
    if !engine.takes_steers() {
        return Err(not_running());
    }
    let mut input = gemini::GeminiInput::prepare(
        &engine.spec().workspace,
        &chat,
        text,
        images.unwrap_or_default(),
        documents.unwrap_or_default(),
        &files.unwrap_or_default(),
    )?;
    let saved = std::mem::take(&mut input.saved);
    let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let answer = engine.steer(&id, input).await;
    if matches!(&answer, Err(why) if why == gemini::steer::NOT_RUNNING) {
        gemini::GeminiInput::discard(&saved);
    }
    answer
}

/// An aside card closed (item 1125 wave 2): a Gemini chat's aside session
/// is let go (its follow-ups would have continued it). `aside` is the key
/// `ask_aside` took. A no-op for any other chat's aside, so the window may
/// call it on every close.
#[tauri::command]
pub(crate) fn close_aside(app: tauri::AppHandle, state: State<'_, AppState>, aside: String) {
    // Item 1265 follow-up (review): a closed pinned aside is no longer kept warm.
    crate::keep_warm::stop_thread(&app, &aside);
    // Item 1341 (review): nor watched for auto-compaction, now or after a relaunch.
    crate::auto_compact_aside::closed(&app, &aside);
    let engines: Vec<Arc<GeminiEngine>> = state
        .gemini
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .values()
        .cloned()
        .collect();
    for engine in engines {
        engine.forget_aside(&aside);
    }
}

#[cfg(test)]
mod wave2_tests {
    use super::*;

    #[test]
    fn another_engines_send_is_refused_in_a_gemini_chat_only() {
        let mut g = Session::new();
        g.record_user("hi");
        g.record_agent_session(ENGINE, "S#1");
        let refused = refuse_in_gemini_chat(&g, "send with another engine").unwrap_err();
        assert!(refused.contains("Gemini"), "{refused}");
        assert!(in_gemini_chat(&g));
        let mut c = Session::new();
        c.record_agent_session(commands::codex::ENGINE, "T#u1");
        assert!(refuse_in_gemini_chat(&c, "send").is_ok());
        assert!(refuse_in_gemini_chat(&Session::new(), "send").is_ok());
        // Codex's backstop still holds on its own chats, not on Gemini's.
        assert!(commands::codex::refuse_middle(&g).is_ok());
        assert!(commands::codex::refuse_middle(&c).is_err());
    }

    #[test]
    fn the_steer_refusal_is_codexs_sentence() {
        assert_eq!(
            gemini::steer::NOT_RUNNING,
            nightloom_service::codex::steer::NOT_RUNNING
        );
    }
}
