//! The `codex` engine's commands (item 1120): a ChatGPT plan through
//! OpenAI's Codex CLI — status, the model list, connect, a turn, sign out —
//! and the backstops that keep a Codex chat off the paths built for the
//! other two engines. The engine itself is [`nightloom_service::codex`].

#[allow(unused_imports)]
use crate::*;
use nightloom_service::codex::{
    self, CodexEngine, CodexModel, CodexOutcome, CodexSpec, CodexStatus, models, status,
};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// The provider and engine name of a Codex connection.
pub(crate) const ENGINE: &str = codex::AGENT;

/// How long a chat's engine (its `codex app-server`) is kept after its
/// last turn. Past it the process is let go at the next Codex send; the
/// chat's next turn starts one and resumes the thread by id.
pub(crate) const IDLE_LIMIT: Duration = Duration::from_secs(30 * 60);

/// Whether the rail is on Codex.
pub(crate) fn live(state: &AppState) -> bool {
    state.codex_live.load(Ordering::SeqCst)
}

/// The rail left Codex (`connect`, `connect_agent`): one engine at a time.
/// A running Codex turn finishes on the engine it holds.
pub(crate) fn disconnect(state: &AppState) {
    state.codex_live.store(false, Ordering::SeqCst);
    *state.codex_spec.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// Refuse `what` in a Codex chat, in [`codex::not_on_codex`]'s sentence:
/// the backstop under the controls the window greys (rewind, fork,
/// edit-and-resend, removing a turn, an aside, compaction).
pub(crate) fn refuse_in_codex_chat(session: &Session, what: &str) -> Result<(), String> {
    if codex::is_codex_chat(session) {
        return Err(codex::not_on_codex(what));
    }
    Ok(())
}

/// Whether this log is a ChatGPT chat's.
pub(crate) fn in_codex_chat(session: &Session) -> bool {
    codex::is_codex_chat(session)
}

/// Refuse removing or restoring one message or block in a ChatGPT chat
/// (item 1121's contract): the one edit Codex's history cannot follow.
pub(crate) fn refuse_middle(session: &Session) -> Result<(), String> {
    if codex::is_codex_chat(session) {
        return Err(codex::MIDDLE_REFUSAL.into());
    }
    Ok(())
}

/// A deleted chat's engine goes at once (item 1121): dropped here, its
/// app-server is killed. Wave 2: an aside or a council seat still holding
/// the engine kept the process alive until it ended — the engine's own
/// `shutdown` now lets the server go whoever holds it (an aside or seat
/// in flight ends with "the app-server exited", as on a quit).
pub(crate) fn forget(state: &AppState, chat: &str) {
    let gone = state
        .codex
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(chat);
    if let Some(engine) = gone {
        tauri::async_runtime::spawn(async move { engine.shutdown().await });
    }
}

/// `chat`'s engine for something that is not a turn of the rail's (an
/// aside, a compaction): the one it has, else one made from the rail's
/// settings when the rail is on Codex. `None` when neither.
///
/// `auto_compact` is the chat's own setting ([`auto_compact_of`]), read as
/// `send_codex` reads it (1121 review, finding 6): an aside or a Compact
/// before any send this launch would otherwise resume the chat's thread
/// with Codex's default, and a loaded thread is not resumed again.
pub(crate) fn engine_of(
    state: &AppState,
    chat: &str,
    auto_compact: bool,
) -> Option<Arc<CodexEngine>> {
    let spec = state
        .codex_spec
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    match spec {
        Some(spec) => Some(engine_for(state, chat, spec, Some(auto_compact))),
        None => {
            let engine = state
                .codex
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(chat)
                .cloned()?;
            let mut spec = engine.spec();
            spec.auto_compact = auto_compact;
            engine.set_spec(spec);
            Some(engine)
        }
    }
}

/// His Compact on a ChatGPT chat (item 1121): `thread/compact/start` as a
/// turn Stop reaches (registered by chat, as a turn's is). `Err` is a
/// sentence and the conversation is as it was.
pub(crate) async fn compact(
    state: &AppState,
    chat: &str,
    target: &chats::Target,
) -> Result<String, String> {
    // Read before the chat's lock is taken, as `send_codex` reads it.
    let log_dir = state.log_dir().await;
    let mut open = target
        .try_lock()
        .map_err(|_| "A reply is running in this chat — compact when it ends".to_string())?;
    let session = open.as_mut().ok_or("no chat is open")?;
    let auto_compact = auto_compact_of(session, &log_dir);
    let engine = engine_of(state, chat, auto_compact).ok_or("not connected")?;
    let cancel = CancellationToken::new();
    let _stop = TurnStop::register(&state.turn_cancels, chat, &cancel);
    engine.compact(session, &cancel).await?;
    // The turn the hand-off line names, for the window's "Compacted at …".
    Ok(session
        .active_compact()
        .map(|m| m.turn.clone())
        .unwrap_or_default())
}

/// Whether `target`'s chat is a Codex chat, without waiting on its turn:
/// a chat with an engine here has run a Codex turn this launch; otherwise
/// its log says, when no turn holds it (and a turn that holds it is then
/// not a Codex one).
pub(crate) fn is_codex_target(state: &AppState, target: &chats::Target) -> bool {
    let Some(id) = target.id() else {
        return false;
    };
    if state
        .codex
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains_key(id)
    {
        return true;
    }
    target
        .try_lock()
        .ok()
        .is_some_and(|open| open.as_ref().is_some_and(codex::is_codex_chat))
}

/// Whether the approval prompt `id` is a Codex turn's.
pub(crate) fn is_codex_call(state: &AppState, id: &str) -> bool {
    state
        .codex_calls
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(id)
}

/// Whether Codex is installed and signed in — booleans, the path and the
/// version; never the account. Never fails.
#[tauri::command]
pub(crate) async fn codex_status() -> Result<CodexStatus, String> {
    Ok(codex::codex_status().await)
}

/// The ChatGPT models Codex lists, cached; `force` asks the app-server
/// again. `Err` is a sentence (not installed, signed out) when nothing is
/// cached.
#[tauri::command]
pub(crate) async fn codex_models(force: Option<bool>) -> Result<Vec<CodexModel>, String> {
    models::models(
        &status::configured_binary(),
        force.unwrap_or(false),
        models::cache_path().as_deref(),
    )
    .await
}

/// `codex logout`. Nothing it prints is read.
#[tauri::command]
pub(crate) async fn codex_sign_out() -> Result<(), String> {
    status::sign_out(&status::configured_binary()).await
}

/// What the `codex-login` event carries: where the sign-in stands, and a
/// sentence when it ended without signing in.
#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct CodexLoginPhase {
    /// `waiting`, `signed-in`, `canceled`, `timed-out` or `failed`.
    pub(crate) phase: &'static str,
    pub(crate) message: Option<String>,
}

/// Sign in to ChatGPT inside Nightloom (item 1121 wave 2): Codex's own
/// login opens his browser; `codex-login` events say where it stands.
/// `Ok(false)` when one is already waiting (a second press does nothing).
#[tauri::command]
pub(crate) async fn codex_sign_in(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let configured = status::configured_binary();
    let binary =
        status::find_binary(&configured).ok_or_else(|| status::not_installed(&configured))?;
    let cancel = {
        let mut slot = state.codex_login.lock().unwrap_or_else(|p| p.into_inner());
        if slot.is_some() {
            return Ok(false);
        }
        let token = CancellationToken::new();
        *slot = Some(token.clone());
        token
    };
    let _ = app.emit(
        "codex-login",
        CodexLoginPhase {
            phase: "waiting",
            message: None,
        },
    );
    tauri::async_runtime::spawn(async move {
        let end = codex::login::sign_in(
            &binary,
            |url| nightloom_service::project::open_url(url).map_err(|e| e.to_string()),
            &cancel,
            codex::login::WAIT_LIMIT,
        )
        .await;
        let state = app.state::<AppState>();
        *state.codex_login.lock().unwrap_or_else(|p| p.into_inner()) = None;
        let (phase, message) = match end {
            codex::login::LoginEnd::SignedIn => ("signed-in", None),
            codex::login::LoginEnd::Canceled => ("canceled", None),
            codex::login::LoginEnd::TimedOut => (
                "timed-out",
                Some(
                    "The browser was not finished within 10 minutes. Press Sign in to try again."
                        .to_string(),
                ),
            ),
            codex::login::LoginEnd::Failed(why) => ("failed", Some(why)),
        };
        let _ = app.emit("codex-login", CodexLoginPhase { phase, message });
    });
    Ok(true)
}

/// Cancel the ChatGPT sign-in that waits for the browser; nothing when none does.
#[tauri::command]
pub(crate) fn codex_sign_in_cancel(state: State<'_, AppState>) {
    if let Some(token) = state
        .codex_login
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
    {
        token.cancel();
    }
}

/// Whether a ChatGPT sign-in is waiting for the browser (a reopened
/// Settings pane draws its state from this).
#[tauri::command]
pub(crate) fn codex_sign_in_waiting(state: State<'_, AppState>) -> bool {
    state
        .codex_login
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .is_some()
}

/// The ChatGPT plan's usage windows (item 1121 wave 2), read from a
/// short-lived app-server: no turn, nothing spent. `Err` is a sentence
/// (signed out, not installed).
#[tauri::command]
pub(crate) async fn codex_plan_usage() -> Result<codex::limits::CodexPlan, String> {
    let configured = status::configured_binary();
    let binary =
        status::find_binary(&configured).ok_or_else(|| status::not_installed(&configured))?;
    // Item 1182: logged for the pace, each window's pace attached, kept for the phone.
    let plan = codex::limits::read(&binary).await?;
    tokio::task::spawn_blocking(move || nightloom_service::engine_plan::paced("codex", plan))
        .await
        .map_err(|e| e.to_string())
}

/// What the window sends `connect_codex` as `args` (`api.ts`
/// `CodexConnectArgs`): a field it leaves `undefined` is absent.
#[derive(Debug, serde::Deserialize)]
pub(crate) struct CodexConnectArgs {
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

/// The folder a Codex thread works in: the open project's, as the other
/// two connects have it; else the rail's folder when it exists; else the
/// neutral chat folder — never the app's own working directory, which for
/// a bundled app is `/`, and Codex may write in its workspace.
pub(crate) fn workspace_for(project: Option<PathBuf>, rail: Option<&str>) -> PathBuf {
    project
        .or_else(|| {
            rail.map(str::trim)
                .filter(|w| !w.is_empty())
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
        })
        .or_else(nightloom_service::prompt::chat_dir)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// The spec `args` asks for.
pub(crate) fn spec_of(args: CodexConnectArgs, binary: String, workspace: PathBuf) -> CodexSpec {
    CodexSpec {
        read_only: None,
        binary,
        model: said(args.model),
        effort: said(args.effort),
        workspace,
        approval: args.approval,
        // Each chat's own: read from its log folder at each send
        // ([`auto_compact_of`]); an engine keeps the last read.
        auto_compact: true,
        ask_engine: None,
    }
}

/// Item 1216 slice 2: Nightloom's `ask_engine` server for `session` — this
/// app's binary (`--mcp-serve --ask-engine`), the chat's directory for the
/// helper's stream, its folder to read in. `None` when the binary is not
/// known (then the chat has no such tool, as before).
pub(crate) fn ask_engine_for(
    session: &Session,
    chat_id: &str,
    log_dir: &std::path::Path,
    workspace: &std::path::Path,
    project: Option<String>,
) -> Option<nightloom_service::agent::ask_engine::Attach> {
    let exe = std::env::current_exe().ok()?;
    Some(nightloom_service::agent::ask_engine::Attach {
        command: exe.to_string_lossy().into_owned(),
        serve: nightloom_service::agent::ask_engine::AskEngineServe {
            dir: crate::keep_warm::ask_dir(session, log_dir),
            cwd: workspace.to_path_buf(),
            wall_s: None,
            // Set by `Attach::acp_servers` for a Gemini chat (item 1251).
            poll: false,
        },
        // Item 766: the secrets he typed here, kept out of the helper's
        // live rows as the main stream is.
        scrub: {
            let store = nightloom_service::secret::Store::default();
            store.sweep(nightloom_service::secret::LIFETIME);
            let scrub = nightloom_service::secret::Scrub::default();
            for s in store.all(chat_id) {
                scrub.add(s);
            }
            scrub
        },
        // Item 1275: his terminal tabs, read-only, as a Claude chat reads
        // them — never for a chat that writes nothing (incognito,
        // ephemeral), which promised to know nothing of his.
        terminals: if session.mode().writes_nothing() {
            None
        } else {
            crate::preview::socket().cloned()
        },
        // Item 1323: a Claude chat's readers — his other chats, a page's
        // whole text, where in memory a belief lives, his Notion — for the
        // chat's project; none for a chat that writes nothing.
        readers: (!session.mode().writes_nothing()).then_some(project),
        // Item 1323b: set per turn by [`browser_for`], a main turn's only.
        browser: None,
    })
}

/// Item 1323b: the chat's Playwright browser for a ChatGPT or Gemini turn
/// — the app's browser for the chat (its tab shows it, as a Claude chat's),
/// behind the gate (`agent::engine_browser`). `None` for a job (Home's jobs
/// run without it, as on Claude), a chat that writes nothing, Playwright
/// not installed, or a warm chat that has not met it yet (the prefix
/// changes only at its cold moment, his rule 2026-12-14).
pub(crate) fn browser_for(
    app: &AppHandle,
    session: &Session,
    chat_id: &str,
    ask_dir: &std::path::Path,
    job: bool,
) -> Option<nightloom_service::agent::engine_browser::EngineBrowser> {
    use nightloom_service::agent::engine_browser;
    if job || session.mode().writes_nothing() {
        return None;
    }
    let log = session.log_path()?;
    if !engine_browser::may_attach(log, chrono::Utc::now().timestamp_millis()) {
        return None;
    }
    #[cfg(unix)]
    let endpoint = app
        .try_state::<crate::claude_browser::Host>()
        .and_then(|h| h.browsers.endpoint(chat_id, ask_dir).ok());
    #[cfg(not(unix))]
    let endpoint: Option<std::path::PathBuf> = {
        let _ = (app, chat_id);
        None
    };
    engine_browser::EngineBrowser::locate(ask_dir, endpoint)
}

/// Item 1323b: Playwright's *Allow once* and *Deny* last one reply — cleared
/// as the turn starts (a crash may have left one) and as it ends, on every
/// way out, as a Claude chat's (`AskDir::end_reply`).
pub(crate) struct BrowserReply(Option<std::path::PathBuf>);

impl BrowserReply {
    pub(crate) fn begin(dir: Option<std::path::PathBuf>) -> Self {
        if let Some(d) = &dir {
            nightloom_service::agent::ask::AskDir::new(d).end_reply();
        }
        Self(dir)
    }
}

impl Drop for BrowserReply {
    fn drop(&mut self) {
        if let Some(d) = &self.0 {
            nightloom_service::agent::ask::AskDir::new(d).end_reply();
        }
    }
}

/// Item 1216 (review of 0735e416, finding 1): Stop in a ChatGPT or Gemini
/// chat kills the chat's `ask_engine` helpers itself — Codex or agy may
/// drop the call without telling Nightloom's server, which outlives the
/// turn. Armed for one turn: when its Stop token fires, every helper named
/// in the chat's `forks/` is killed; dropped (the turn over), a Stop that
/// fired is acted on once more, so a helper started just before it goes too.
pub(crate) struct HelperStop {
    cancel: CancellationToken,
    dir: std::path::PathBuf,
    watch: tauri::async_runtime::JoinHandle<()>,
}

impl HelperStop {
    pub(crate) fn arm(cancel: &CancellationToken, dir: std::path::PathBuf) -> Self {
        let fired = cancel.clone();
        let at = dir.clone();
        let watch = tauri::async_runtime::spawn(async move {
            fired.cancelled().await;
            let _ = tauri::async_runtime::spawn_blocking(move || {
                nightloom_service::agent::cross::stop_helpers(&at)
            })
            .await;
        });
        Self {
            cancel: cancel.clone(),
            dir,
            watch,
        }
    }
}

impl Drop for HelperStop {
    fn drop(&mut self) {
        self.watch.abort();
        if self.cancel.is_cancelled() {
            nightloom_service::agent::cross::stop_helpers(&self.dir);
        }
    }
}

/// Item 1121: the chat's auto-compact — his Settings default, unless the
/// chat's own "never" is set — which a ChatGPT chat hands to Codex's own
/// automatic compaction (`model_auto_compact_token_limit`).
pub(crate) fn auto_compact_of(session: &Session, log_dir: &std::path::Path) -> bool {
    nightloom_service::auto_compact::load_default(
        nightloom_service::project::config_dir().as_deref(),
    ) && !nightloom_service::auto_compact::ChatFile::load(&crate::keep_warm::ask_dir(
        session, log_dir,
    ))
    .never
}

/// Connect the `codex` engine: turns run through the signed-in Codex CLI
/// on the ChatGPT plan. Refused in a sentence when Codex is not installed
/// (with the install hint) or signed out. Clears the other two engines, as
/// each of their connects clears this one.
#[tauri::command]
pub(crate) async fn connect_codex(
    state: State<'_, AppState>,
    args: CodexConnectArgs,
) -> Result<ConnectedInfo, String> {
    let binary = status::configured_binary();
    let found = status::status_of(&binary).await;
    if !found.installed {
        return Err(status::not_installed(&binary));
    }
    if found.signed_in == Some(false) {
        return Err(status::SIGNED_OUT.into());
    }
    let active = state.active().await;
    let workspace = workspace_for(
        active.as_ref().map(Project::workspace_dir),
        args.workspace.as_deref(),
    );
    let spec = spec_of(args, binary, workspace.clone());
    let info = ConnectedInfo {
        provider: ENGINE.into(),
        model: spec.model.clone().unwrap_or_default(),
        // Codex reports its window per turn (`CodexTurn.context_limit`).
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
    *state.codex_spec.lock().unwrap_or_else(|p| p.into_inner()) = Some(spec);
    state.codex_live.store(true, Ordering::SeqCst);
    // One engine at a time, as `connect` and `connect_agent` keep it.
    commands::gemini::disconnect(&state);
    *state.chat.lock().await = None;
    state.agents.disconnect();
    state.agent_live.store(false, Ordering::SeqCst);
    Ok(info)
}

/// Let go of every engine but `keep`'s that is idle past `limit` and not
/// in a turn. Dropping one kills its app-server.
pub(crate) fn let_go_idle(
    engines: &mut HashMap<String, Arc<CodexEngine>>,
    keep: &str,
    limit: Duration,
) {
    engines.retain(|chat, engine| chat == keep || engine.busy() || engine.idle_for() < limit);
}

/// `chat`'s engine, made on its first Codex turn, with the rail's newest
/// settings for the turn about to run.
/// The chat's engine with `spec`. `auto_compact`: the chat's setting when
/// the caller read it (a send); `None` keeps the engine's last reading.
fn engine_for(
    state: &AppState,
    chat: &str,
    mut spec: CodexSpec,
    auto_compact: Option<bool>,
) -> Arc<CodexEngine> {
    let mut engines = state.codex.lock().unwrap_or_else(|p| p.into_inner());
    let_go_idle(&mut engines, chat, IDLE_LIMIT);
    let engine = engines
        .entry(chat.to_string())
        .or_insert_with(|| Arc::new(CodexEngine::new(spec.clone())))
        .clone();
    spec.auto_compact = auto_compact.unwrap_or_else(|| engine.spec().auto_compact);
    engine.set_spec(spec);
    engine
}

/// A Codex turn's approvals, on the provider engine's window gate: the
/// same `tool-approval` card and the same `approve_call`. Its own type
/// rather than [`WindowApprover`]'s `approve` because that one names the
/// chat and the Stop token of the one provider turn (`gate.turn`), which a
/// Codex turn does not claim — two Codex chats may each have a card up.
pub(crate) struct CodexApprover<'a, F> {
    pub(crate) pending:
        &'a std::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<Decision>>>,
    pub(crate) calls: &'a std::sync::Mutex<std::collections::HashSet<String>>,
    /// A question card's answers by card key (item 1176): `approve_call`
    /// puts the card's `answer` here before it resolves the allow.
    pub(crate) answers: &'a std::sync::Mutex<HashMap<String, serde_json::Value>>,
    pub(crate) chat: &'a str,
    pub(crate) cancel: &'a CancellationToken,
    /// Show the card; `false` when there is no window to show it in.
    pub(crate) show: F,
}

#[async_trait::async_trait]
impl<F> Approver for CodexApprover<'_, F>
where
    F: Fn(ApprovalRequest<'_>) -> bool + Send + Sync,
{
    async fn approve(&self, call: &PendingCall<'_>) -> Decision {
        self.card(call).await.1
    }

    /// His own card (item 1305): an allow rule may answer for it.
    fn follows_rules(&self) -> bool {
        true
    }

    /// The model's question (item 1176): the same card and gate, drawn as
    /// Claude Code's question card by its tool name; the answers are what
    /// the card sent with its allow.
    async fn ask_user(&self, call: &PendingCall<'_>) -> Result<serde_json::Value, String> {
        let (key, decision) = self.card(call).await;
        let sent = self
            .answers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&key);
        match decision {
            Decision::Allow | Decision::AllowAlways => sent
                .and_then(|a| a.get("answers").cloned())
                .filter(serde_json::Value::is_object)
                .ok_or_else(|| "the card came back without answers".to_string()),
            Decision::Deny(why) => Err(why),
        }
    }
}

impl<F> CodexApprover<'_, F>
where
    F: Fn(ApprovalRequest<'_>) -> bool + Send + Sync,
{
    /// The card up, and its key and answer once he answers.
    async fn card(&self, call: &PendingCall<'_>) -> (String, Decision) {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // The card's id (item 1120 review): Codex's item id, which the
        // window matches to the tool row — unless another card already
        // holds that id (another Codex chat's item of the same id), then
        // made this chat's own, so neither answer goes to the other.
        let key = {
            let mut pending = self.pending.lock().unwrap_or_else(|p| p.into_inner());
            let key = card_key(&pending, call.id, self.chat);
            pending.insert(key.clone(), tx);
            key
        };
        self.calls
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(key.clone());
        let forget = |pending: bool| {
            if pending {
                self.pending
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&key);
            }
            self.calls
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remove(&key);
        };
        let shown = (self.show)(ApprovalRequest {
            id: &key,
            name: call.name,
            input: call.input,
            effect: call.effect,
            outside: None,
            chat: Some(self.chat),
        });
        if !shown {
            // No window to ask: refusing is the only safe reading.
            forget(true);
            return (
                key.clone(),
                Decision::Deny(nightloom_service::approval::CARD_NOT_SHOWN.into()),
            );
        }
        let decision = tokio::select! {
            _ = self.cancel.cancelled() => {
                forget(true);
                return (
                    key.clone(),
                    Decision::Deny("the turn was interrupted before this was approved".into()),
                );
            }
            answer = rx => answer.unwrap_or_else(|_| {
                Decision::Deny("the approval prompt was dismissed".into())
            }),
        };
        forget(false);
        (key.clone(), decision)
    }
}

/// The gate's key for a Codex approval card: the item id, or — when a card
/// with that id is already up — the id with this chat's own suffix.
pub(crate) fn card_key<V>(pending: &HashMap<String, V>, item: &str, chat: &str) -> String {
    if pending.contains_key(item) {
        format!("{item}@{chat}")
    } else {
        item.to_string()
    }
}

/// One turn on the `codex` engine, streaming the `turn-event`s `send`
/// does. `turn-chat` names the chat as it starts; Stop is registered by
/// chat and by `stop_key`, so the `cancel` command stops it; approvals go
/// through the window gate ([`CodexApprover`]).
///
/// `Err` only when the turn may not run at all — the rail is not on
/// Codex, or the chat has another engine's replies. Every other failure
/// (not installed, signed out, the plan's limit, the server gone) is a
/// `CodexTurn` with `is_error`, said in the transcript.
// The same args `send_agent` takes (item 1121: images, documents, files).
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn send_codex(
    app: AppHandle,
    state: State<'_, AppState>,
    power: State<'_, power::Holder>,
    text: String,
    stop_key: Option<String>,
    images: Option<Vec<ImageInput>>,
    documents: Option<Vec<DocumentInput>>,
    files: Option<Vec<nightloom_service::attach::FileInput>>,
    // Item 1121 wave 2 (c): a council turn, as `send_agent` takes it — the
    // seats ChatGPT models on forks of the chat's thread, the chat chairs.
    council: Option<nightloom_service::council::CouncilRequest>,
    // Item 1177: a scheduled job's run, off screen in its own chat and
    // project (`runJob`), whatever engine the rail is on.
    chat: Option<String>,
    project: Option<String>,
    job: Option<bool>,
) -> Result<CodexOutcome, String> {
    // The chat this message was typed into, read once, as `send` does —
    // or the job's own (item 1177).
    let target = match &chat {
        Some(id) => commands::chat::chat_target(&state, id, project.as_deref()).await?,
        None => state.chats.target(),
    };
    let job = job.unwrap_or(false);
    let rail = state
        .codex_spec
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let mut spec = if job {
        job_spec(&state, rail, project.as_deref()).await
    } else {
        rail.ok_or_else(|| "not connected".to_string())?
    };
    // The Mac stays awake for the turn, to the end of this function.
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
    // Refused before anything is announced: a chat with another engine's
    // replies gets no `turn-chat` and no row for a turn that cannot run.
    codex::engine::can_run_in(session)?;
    // Item 1177: a job's chat holds its run — read-only until he approves;
    // held, every ask past the sandbox is refused in the Chat policy's words
    // (item 1177g), so the job's card asks him as on Claude.
    let held = job && session.kind() == ChatKind::Chat;
    if job {
        spec.read_only = Some(held);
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

    // Item 1121: images go to Codex as images; PDFs and files are saved in
    // the chat's folder and named in the message. A file that cannot be
    // saved refuses the send before anything is recorded (the draft keeps
    // its chips).
    let input = codex::attach::CodexInput::prepare(
        &spec.workspace,
        &chat_id,
        text,
        images.unwrap_or_default(),
        documents.unwrap_or_default(),
        &files.unwrap_or_default(),
    )?;
    let auto_compact = auto_compact_of(session, &log_dir);
    // Item 1216 slice 2: `ask_engine`, a helper on any engine, for this chat.
    spec.ask_engine = ask_engine_for(
        session,
        &chat_id,
        &log_dir,
        &spec.workspace,
        changes_project.clone(),
    );
    // Item 1323b: the chat's Playwright browser, behind its gate.
    if let Some(a) = spec.ask_engine.as_mut() {
        a.browser = browser_for(&app, session, &chat_id, &a.serve.dir, job);
    }
    let _browser_reply = BrowserReply::begin(
        spec.ask_engine
            .as_ref()
            .filter(|a| a.browser.is_some())
            .map(|a| a.serve.dir.clone()),
    );
    let _helpers = spec
        .ask_engine
        .as_ref()
        .map(|a| HelperStop::arm(&cancel, a.serve.dir.clone()));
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
    let engine = engine_for(&state, &chat_id, spec, Some(auto_compact));
    let approver = CodexApprover {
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
    // `outcome.notices` ride on the answer: the window toasts them itself.
    outcome
}

/// Item 1177: the Codex spec a scheduled job's run uses — the rail's model
/// and effort when the rail is on ChatGPT (else Codex's own), the job's
/// project folder, never asking (its hold is the sandbox, set per turn).
pub(crate) async fn job_spec(
    state: &AppState,
    rail: Option<CodexSpec>,
    project: Option<&str>,
) -> CodexSpec {
    let folder = match project {
        Some(p) => state
            .workspaces
            .lock()
            .await
            .registry
            .find(p)
            .map(Project::workspace_dir),
        None => None,
    };
    CodexSpec {
        binary: status::configured_binary(),
        model: rail.as_ref().and_then(|r| r.model.clone()),
        effort: rail.as_ref().and_then(|r| r.effort.clone()),
        workspace: workspace_for(folder, None),
        approval: false,
        auto_compact: true,
        read_only: Some(true),
        ask_engine: None,
    }
}

/// Send-now mid-reply on a ChatGPT chat (item 1121): his message goes into
/// the chat's running turn (`turn/steer`). The turn's own stream then
/// carries a `message_delivered` event, which the log records as his
/// message and the window draws as a sent one.
///
/// `Err("no reply is running")` when the turn has ended — the window then
/// sends it as a normal message; on any other error the text stays in the
/// queue. `id` is the window's id for the queued message (it comes back on
/// the event); absent, one is made.
#[tauri::command]
pub(crate) async fn steer_codex(
    state: State<'_, AppState>,
    text: String,
    images: Option<Vec<ImageInput>>,
    documents: Option<Vec<DocumentInput>>,
    files: Option<Vec<nightloom_service::attach::FileInput>>,
    id: Option<String>,
) -> Result<(), String> {
    let target = state.chats.target();
    let chat = target
        .id()
        .ok_or_else(|| codex::steer::NOT_RUNNING.to_string())?
        .to_string();
    // The chat's own engine only: a chat with none has no turn running.
    let engine = state
        .codex
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&chat)
        .cloned()
        .ok_or_else(|| codex::steer::NOT_RUNNING.to_string())?;
    // 1121 review, finding 11: a refused Send-now goes again as a normal
    // message, which saves its files itself — so none are saved for a
    // reply that has ended, and the ones saved for a reply that ended in
    // between are taken back.
    if !engine.takes_steers() {
        return Err(codex::steer::NOT_RUNNING.to_string());
    }
    let mut input = codex::attach::CodexInput::prepare(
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
    if matches!(&answer, Err(why) if why == codex::steer::NOT_RUNNING) {
        codex::attach::CodexInput::discard(&saved);
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codex_chat() -> Session {
        let mut session = Session::new();
        session.record_user("hello");
        session.record_agent_session(codex::AGENT, "thread-1");
        session
    }

    fn claude_chat() -> Session {
        let mut session = Session::new();
        session.record_user("hello");
        session.record_agent_session(AGENT, "s-1");
        session
    }

    /// The args as the window's `connectCodex` sends them: `undefined`
    /// fields are absent from the JSON.
    #[test]
    fn connect_args_read_what_the_window_sends() {
        let all: CodexConnectArgs = serde_json::from_value(serde_json::json!({
            "model": "gpt-5.2-codex", "workspace": "/tmp", "approval": false, "effort": "high"
        }))
        .unwrap();
        assert_eq!(all.model.as_deref(), Some("gpt-5.2-codex"));
        assert_eq!(all.workspace.as_deref(), Some("/tmp"));
        assert!(!all.approval);
        assert_eq!(all.effort.as_deref(), Some("high"));

        let bare: CodexConnectArgs =
            serde_json::from_value(serde_json::json!({ "approval": true })).unwrap();
        assert!(bare.model.is_none() && bare.workspace.is_none() && bare.effort.is_none());
        assert!(bare.approval);

        // A caller that says nothing about approvals is asked.
        let silent: CodexConnectArgs = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(silent.approval);
    }

    #[test]
    fn the_spec_drops_blank_fields_and_keeps_the_folder() {
        let args: CodexConnectArgs = serde_json::from_value(serde_json::json!({
            "model": "  ", "approval": true, "effort": " low "
        }))
        .unwrap();
        let spec = spec_of(args, "codex".into(), PathBuf::from("/work"));
        assert_eq!(spec.model, None, "blank is Codex's own default");
        assert_eq!(spec.effort.as_deref(), Some("low"));
        assert_eq!(spec.workspace, PathBuf::from("/work"));
        assert!(spec.approval);
        assert_eq!(spec.binary, "codex");
    }

    #[test]
    fn the_open_project_wins_then_the_rails_folder_when_it_exists() {
        let here = std::env::temp_dir();
        let project = PathBuf::from("/a/project");
        assert_eq!(
            workspace_for(Some(project.clone()), Some(here.to_str().unwrap())),
            project
        );
        assert_eq!(workspace_for(None, Some(here.to_str().unwrap())), here);
        // A folder that is not there is not used.
        let gone = "/nightloom-1120/not-a-folder";
        assert_ne!(workspace_for(None, Some(gone)), PathBuf::from(gone));
        assert_ne!(workspace_for(None, Some("  ")), PathBuf::from(""));
    }

    /// The window reads these field names (`types.ts` `CodexTurn`).
    #[test]
    fn the_turn_answer_has_the_windows_field_names() {
        let out = serde_json::to_value(CodexOutcome::default()).unwrap();
        for key in [
            "interrupted",
            "stop_reason",
            "usage",
            "model",
            "context_limit",
            "limit",
            "is_error",
            "notices",
        ] {
            assert!(out.get(key).is_some(), "{key} missing from {out}");
        }
    }

    #[test]
    fn edits_are_refused_in_a_codex_chat_only() {
        let refused = refuse_in_codex_chat(&codex_chat(), "rewind").unwrap_err();
        assert_eq!(refused, codex::not_on_codex("rewind"));
        assert!(refuse_in_codex_chat(&claude_chat(), "rewind").is_ok());
        assert!(refuse_in_codex_chat(&Session::new(), "rewind").is_ok());
    }

    /// Item 1120's pin on this side: a Codex thread id is never the
    /// `--resume` of a Claude Code turn.
    #[test]
    fn a_codex_thread_id_is_never_a_claude_resume() {
        assert_eq!(resume_of(&codex_chat()), None);
        assert_eq!(resume_of(&claude_chat()).as_deref(), Some("s-1"));
    }

    #[test]
    fn idle_engines_are_let_go_but_not_the_turns_own() {
        let spec = CodexSpec {
            read_only: None,
            binary: "codex".into(),
            model: None,
            effort: None,
            workspace: PathBuf::from("/work"),
            approval: true,
            auto_compact: true,
            ask_engine: None,
        };
        let mut engines = HashMap::new();
        for chat in ["a", "b"] {
            engines.insert(chat.to_string(), Arc::new(CodexEngine::new(spec.clone())));
        }
        let_go_idle(&mut engines, "a", IDLE_LIMIT);
        assert_eq!(engines.len(), 2, "neither is idle past the limit");
        let_go_idle(&mut engines, "a", Duration::ZERO);
        assert_eq!(engines.keys().collect::<Vec<_>>(), ["a"]);
    }

    type Pending = std::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<Decision>>>;

    /// The card names the chat, the answer comes back through the gate's
    /// map (what `approve_call` resolves), and nothing is left behind.
    #[tokio::test]
    async fn an_approval_goes_through_the_gate_and_names_its_chat() {
        let pending = Pending::default();
        let calls = std::sync::Mutex::new(std::collections::HashSet::new());
        let answers = std::sync::Mutex::new(HashMap::new());
        let cancel = CancellationToken::new();
        let shown = std::sync::Mutex::new(Vec::new());
        let approver = CodexApprover {
            pending: &pending,
            calls: &calls,
            answers: &answers,
            chat: "chat-1",
            cancel: &cancel,
            show: |request: ApprovalRequest<'_>| {
                shown
                    .lock()
                    .unwrap()
                    .push(serde_json::to_value(&request).unwrap());
                true
            },
        };
        let input = serde_json::json!({ "command": "ls" });
        let call = PendingCall {
            id: "item-1",
            name: "bash",
            input: &input,
            effect: Effect::Mutating,
        };
        let answer = async {
            // Answered once the card is up, as `approve_call` does.
            loop {
                if let Some(tx) = pending.lock().unwrap().remove("item-1") {
                    assert!(calls.lock().unwrap().contains("item-1"));
                    let _ = tx.send(Decision::AllowAlways);
                    break;
                }
                tokio::task::yield_now().await;
            }
        };
        let (decision, ()) = tokio::join!(approver.approve(&call), answer);
        assert_eq!(decision, Decision::AllowAlways);
        let card = shown.lock().unwrap()[0].clone();
        assert_eq!(card["id"], "item-1");
        assert_eq!(card["chat"], "chat-1");
        assert_eq!(card["name"], "bash");
        assert!(calls.lock().unwrap().is_empty());
        assert!(pending.lock().unwrap().is_empty());
    }

    /// Item 1120 review: two Codex chats asking under one item id each get
    /// their own answer.
    #[tokio::test]
    async fn two_chats_with_one_item_id_get_their_own_answers() {
        let pending = Pending::default();
        let calls = std::sync::Mutex::new(std::collections::HashSet::new());
        let answers = std::sync::Mutex::new(HashMap::new());
        let cancel = CancellationToken::new();
        let input = serde_json::json!({ "command": "ls" });
        let call = PendingCall {
            id: "item-1",
            name: "bash",
            input: &input,
            effect: Effect::Mutating,
        };
        let shown = |_: ApprovalRequest<'_>| true;
        let a = CodexApprover {
            pending: &pending,
            calls: &calls,
            answers: &answers,
            chat: "a",
            cancel: &cancel,
            show: shown,
        };
        let b = CodexApprover {
            pending: &pending,
            calls: &calls,
            answers: &answers,
            chat: "b",
            cancel: &cancel,
            show: shown,
        };
        let answer = async {
            loop {
                let both = {
                    let mut map = pending.lock().unwrap();
                    (map.len() == 2).then(|| {
                        (
                            map.remove("item-1").unwrap(),
                            map.remove("item-1@b").unwrap(),
                        )
                    })
                };
                if let Some((first, second)) = both {
                    let _ = first.send(Decision::Allow);
                    let _ = second.send(Decision::Deny("no".into()));
                    break;
                }
                tokio::task::yield_now().await;
            }
        };
        let (da, db, ()) = tokio::join!(a.approve(&call), b.approve(&call), answer);
        assert_eq!(da, Decision::Allow);
        assert!(matches!(db, Decision::Deny(r) if r == "no"));
        assert!(calls.lock().unwrap().is_empty());
        assert!(pending.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn stop_refuses_a_waiting_approval_and_no_window_refuses_at_once() {
        let pending = Pending::default();
        let calls = std::sync::Mutex::new(std::collections::HashSet::new());
        let answers = std::sync::Mutex::new(HashMap::new());
        let input = serde_json::json!({});
        let call = PendingCall {
            id: "item-2",
            name: "bash",
            input: &input,
            effect: Effect::Mutating,
        };
        let cancel = CancellationToken::new();
        cancel.cancel();
        let stopped = CodexApprover {
            pending: &pending,
            calls: &calls,
            answers: &answers,
            chat: "c",
            cancel: &cancel,
            show: |_: ApprovalRequest<'_>| true,
        };
        assert!(matches!(stopped.approve(&call).await, Decision::Deny(_)));
        assert!(pending.lock().unwrap().is_empty() && calls.lock().unwrap().is_empty());

        let running = CancellationToken::new();
        let windowless = CodexApprover {
            pending: &pending,
            calls: &calls,
            answers: &answers,
            chat: "c",
            cancel: &running,
            show: |_: ApprovalRequest<'_>| false,
        };
        assert!(matches!(windowless.approve(&call).await, Decision::Deny(_)));
        assert!(pending.lock().unwrap().is_empty() && calls.lock().unwrap().is_empty());
    }

    /// Item 1176: the model's question is the same gate; the answers the
    /// card sent with its allow come back, a skip's reason comes back as
    /// the refusal, and nothing is left behind.
    #[tokio::test]
    async fn a_question_card_returns_the_answers_it_was_sent_with() {
        let pending = Pending::default();
        let calls = std::sync::Mutex::new(std::collections::HashSet::new());
        let answers = std::sync::Mutex::new(HashMap::new());
        let cancel = CancellationToken::new();
        let shown = std::sync::Mutex::new(Vec::new());
        let approver = CodexApprover {
            pending: &pending,
            calls: &calls,
            answers: &answers,
            chat: "chat-q",
            cancel: &cancel,
            show: |request: ApprovalRequest<'_>| {
                shown
                    .lock()
                    .unwrap()
                    .push(serde_json::to_value(&request).unwrap());
                true
            },
        };
        let input = serde_json::json!({ "questions": [{ "question": "Which one?",
            "header": "", "options": [{ "label": "Blue", "description": "" }], "multiSelect": false }] });
        let call = PendingCall {
            id: "ask_1",
            name: "AskUserQuestion",
            input: &input,
            effect: Effect::Mutating,
        };
        // What `approve_call` does with an allow that carries an answer.
        let answer = |decision: Decision, sent: Option<serde_json::Value>| async {
            loop {
                let tx = pending.lock().unwrap().remove("ask_1");
                if let Some(tx) = tx {
                    if let Some(a) = sent {
                        answers.lock().unwrap().insert("ask_1".to_string(), a);
                    }
                    let _ = tx.send(decision);
                    break;
                }
                tokio::task::yield_now().await;
            }
        };
        let sent = serde_json::json!({ "questions": [], "answers": { "Which one?": "Blue" } });
        let (got, ()) = tokio::join!(
            approver.ask_user(&call),
            answer(Decision::Allow, Some(sent))
        );
        assert_eq!(got, Ok(serde_json::json!({ "Which one?": "Blue" })));
        let card = shown.lock().unwrap()[0].clone();
        assert_eq!(card["name"], "AskUserQuestion");
        assert_eq!(card["chat"], "chat-q");
        assert_eq!(card["input"]["questions"][0]["question"], "Which one?");
        let (got, ()) = tokio::join!(
            approver.ask_user(&call),
            answer(Decision::Deny("skipped".into()), None)
        );
        assert_eq!(got, Err("skipped".to_string()));
        assert!(pending.lock().unwrap().is_empty() && calls.lock().unwrap().is_empty());
        assert!(answers.lock().unwrap().is_empty());
        // Item 1178: his message while the card waits — what `approve_call`
        // puts on the gate — reaches the turn as the marked reply.
        let sent = serde_json::json!({
            "answers": nightloom_service::question::reply_answers(Some("row-1"), "green")
        });
        let (got, ()) = tokio::join!(
            approver.ask_user(&call),
            answer(Decision::Allow, Some(sent))
        );
        assert_eq!(
            nightloom_service::question::replied(&got),
            Some((Some("row-1".to_string()), "green".to_string()))
        );
    }
}
