//! The `gemini` engine's commands (item 1125 wave 1): Gemini on a Google AI
//! Pro plan through the Antigravity CLI — status, the model list, connect,
//! a turn. The engine is [`nightloom_service::gemini`]; the window half
//! (picker row, Accounts row, routing a Gemini chat's send) is wave 2.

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
/// engine's chat). Every other failure is a `GeminiTurn` with `is_error`.
#[tauri::command]
pub(crate) async fn send_gemini(
    app: AppHandle,
    state: State<'_, AppState>,
    power: State<'_, power::Holder>,
    text: String,
    stop_key: Option<String>,
) -> Result<GeminiOutcome, String> {
    let target = state.chats.target();
    let spec = state
        .gemini_spec
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .ok_or_else(|| "not connected".to_string())?;
    let _awake = power.acquire();
    let away_project = state.active().await.map(|p| p.id);
    let log_dir = state.log_dir().await;
    let pending = *state.pending_mode.lock().await;
    let pending_kind = *state.pending_kind.lock().await;
    let (mut held, _) = state
        .chats
        .lock_or_start_at(&target, pending, pending_kind, &log_dir)
        .await?;
    let session: &mut Session = &mut held;
    gemini::engine::can_run_in(session)?;
    state.chats.mark_turn(&session.id);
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

    let engine = engine_for(&state, &chat_id, spec);
    let approver = commands::codex::CodexApprover {
        pending: &state.gate.pending,
        calls: &state.codex_calls,
        chat: &chat_id,
        cancel: &cancel,
        show: |request: ApprovalRequest<'_>| app.emit("tool-approval", request).is_ok(),
    };
    let mut on_event = |e: TurnEvent| {
        let _ = app.emit("turn-event", ChatEvent::new(&chat_id, &e));
    };
    let sealed_before = session.write_failure().is_some();
    let outcome = engine
        .run_turn(session, &text, &cancel, &approver, &mut on_event)
        .await;
    crate::away::after_turn(&app, away_project.as_deref());
    if !sealed_before && let Some(failure) = session.write_failure() {
        let _ = app.emit("turn-notice", failure.summary());
    }
    outcome
}
