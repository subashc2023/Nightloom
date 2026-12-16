//! One chat's Gemini engine: the turn, over a long-lived `agy acp` (item
//! 1125).
//!
//! A turn: start the server if it is not running; decide from the log
//! whether the chat's session continues or a new one is seeded
//! ([`super::seed`]); reopen a session this process has not loaded
//! (`session/resume`, else `session/load` with its replay dropped); write
//! the mark down **before** the prompt (a kill mid-reply still resumes);
//! set the model and thinking level when they differ; `session/prompt`,
//! and map what streams back onto [`TurnEvent`] and into the log through
//! the same [`Recorder`] the other engines use.
//!
//! Method names and shapes are the Agent Client Protocol's (`external`:
//! agentclientprotocol.com/protocol/schema, fetched 2026-12-04); that
//! Antigravity speaks it is antigravity.google/docs/cli/acp.md's claim.
//! Approvals are ACP's own `session/request_permission`, asked of
//! Nightloom — so the blocking-hook workaround the item names is not
//! needed (usage pass, "Design decision").

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nightloom_core::{Effect, Session, SessionEvent, Usage};
use serde::Serialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::models;
use super::seed::{self, Plan};
use super::status;
use super::translate::{self, ErrorKind};
use crate::codex::{Client, ClientError, ClientInfo, Handshake, Incoming};
use crate::{Approver, Decision, PendingCall, Recorder, TurnEvent};

/// The agent name a Gemini chat's log carries beside its session mark.
pub const AGENT: &str = "gemini";

/// The ACP version spoken (antigravity.google/docs/ide/extensions/acp.md:
/// "protocol version 1").
pub const PROTOCOL_VERSION: u64 = 1;

/// How long `session/new`, `/resume`, `/load` may take.
const START_LIMIT: Duration = Duration::from_secs(90);
/// How long a model or thinking-level change may take.
const CONFIG_LIMIT: Duration = Duration::from_secs(15);
/// How long a cancelled turn has to end before the server is killed.
const CANCEL_GRACE: Duration = Duration::from_secs(10);

/// What a chat's Gemini connection is made of.
#[derive(Debug, Clone, PartialEq)]
pub struct GeminiSpec {
    /// The CLI: a name resolved like `codex` is, or a path.
    pub binary: String,
    /// `None` is Antigravity's own default.
    pub model: Option<String>,
    /// A thinking level (`low` … `max`); `None` is the CLI's.
    pub effort: Option<String>,
    pub workspace: PathBuf,
    /// `true`: every permission request is put to him; `false`: each is
    /// allowed once without a card (his own deny rules in Antigravity's
    /// settings still stand — no `--dangerously-skip-permissions`).
    pub approval: bool,
    /// Where the model list is cached ([`models::FILE`]); `None` skips it.
    pub home: Option<PathBuf>,
    /// Item 1216 slice 2: Nightloom's `ask_engine` server for this chat,
    /// in every session's `mcpServers`. `None`: an empty list.
    pub ask_engine: Option<crate::agent::ask_engine::Attach>,
}

/// The plan's quota stopped the turn.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GeminiLimit {
    /// Not given by ACP or the docs read; kept for the window's shape.
    pub resets_at: Option<i64>,
}

/// How a Gemini turn ended — the window's `GeminiTurn`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct GeminiOutcome {
    pub interrupted: bool,
    /// `end_turn`, `stopped`, ACP's other stop reasons, `cut off: <why>`
    /// (its stream ended part-way, or at a token or request cap, item 1318),
    /// or `error: <why>` (the signed-out mark when it is signed out).
    pub stop_reason: Option<String>,
    pub usage: Usage,
    pub model: Option<String>,
    pub context_limit: Option<u64>,
    pub limit: Option<GeminiLimit>,
    pub is_error: bool,
    pub notices: Vec<String>,
    /// This turn started a new session given the chat's history as text
    /// (a rewind, an edit, a fork, a session the CLI lost).
    pub reseeded: bool,
    /// Messages sent into this turn by Send-now (each one more prompt on
    /// the session, so one more mark).
    #[serde(skip)]
    pub steered: u32,
    /// Item 1181: a council turn's seat blocks and record, pushed into the
    /// chair's reply before it closes (`council.rs`). Not sent.
    #[serde(skip)]
    pub council: Option<super::council::CouncilTail>,
}

/// Whether a chat's log says it runs on Gemini.
///
/// Item 1181: a chat handed off in place (his Compact) has no live agent
/// session until its next turn, and is still Gemini's: the newest mark
/// any engine wrote says whose it is.
pub fn is_gemini_chat(session: &Session) -> bool {
    last_agent(session) == Some(AGENT)
}

/// The engine of the newest live agent-session mark, past any hand-off.
fn last_agent(session: &Session) -> Option<&str> {
    session
        .live_events()
        .into_iter()
        .rev()
        .find_map(|(_, e)| match e {
            SessionEvent::AgentSession { agent, .. } => Some(agent.as_str()), // any-engine: the newest mark
            _ => None,
        })
}

/// Whether a Gemini turn may run in this chat: a new chat, or one already
/// on Gemini. Another engine's replies are refused, as Codex refuses them.
pub fn can_run_in(session: &Session) -> Result<(), String> {
    match session.agent_session() {
        Some((agent, _)) if agent == AGENT => return Ok(()),
        Some(_) => {
            return Err("This chat runs on another engine; Gemini starts in a new chat.".into());
        }
        // Item 1181: compacted (or handed off in place) on Gemini.
        None if last_agent(session) == Some(AGENT) => return Ok(()),
        None => {}
    }
    let answered = session.live_events().into_iter().any(|(_, e)| match e {
        SessionEvent::AssistantMessage {
            blocks,
            stop_reason,
            usage,
            ..
        } => !nightloom_core::is_unanswered_stand_in(blocks, stop_reason.as_deref(), usage),
        SessionEvent::ToolResult { .. } => true,
        _ => false,
    });
    if answered {
        return Err(
            "This chat already has replies from another engine; Gemini starts in a new chat."
                .into(),
        );
    }
    Ok(())
}

/// The process and what it has loaded.
#[derive(Default)]
pub(super) struct Live {
    pub(super) client: Option<Client>,
    /// `agentCapabilities` from `initialize`.
    pub(super) caps: Value,
    /// Sessions this process has started or reopened.
    loaded: HashSet<String>,
    /// The newest `configOptions` seen, by session.
    options: HashMap<String, Value>,
    /// The `mcpServers` every session is opened with (item 1216 slice 2),
    /// from the spec the server was started for; `Null` reads as `[]`.
    pub(super) mcp: Value,
}

impl Live {
    fn mcp_servers(&self) -> Value {
        if self.mcp.is_array() {
            self.mcp.clone()
        } else {
            json!([])
        }
    }
}

impl Live {
    /// Whether the server takes image blocks in a prompt.
    pub(super) fn images_ok(&self) -> bool {
        self.caps
            .pointer("/promptCapabilities/image")
            .and_then(Value::as_bool)
            == Some(true)
    }
}

/// One chat's engine. Cheap until its first turn (no process).
pub struct GeminiEngine {
    spec: Mutex<GeminiSpec>,
    pub(super) live: tokio::sync::Mutex<Live>,
    /// Send-now into the chat's running turn ([`super::steer`]).
    pub(super) steers: super::steer::Inbox,
    /// Each aside's session and the print of the chat it was seeded with,
    /// by the aside's key, while this server lives (item 1199).
    pub(super) asides: Mutex<HashMap<String, (String, u64)>>,
    used: Mutex<Instant>,
}

/// Why a step failed, for the stand-in under his message.
pub(super) struct Fail {
    pub(super) why: String,
    pub(super) signed_out: bool,
    /// The process is gone: let it go.
    pub(super) gone: bool,
}

impl Fail {
    fn from(e: &ClientError, doing: &str) -> Self {
        match e {
            ClientError::Rpc { code, message, .. }
                if translate::error_kind(*code, message) == ErrorKind::SignedOut =>
            {
                Self {
                    why: status::SIGNED_OUT.into(),
                    signed_out: true,
                    gone: false,
                }
            }
            other => Self {
                why: format!("Antigravity could not {doing}: {other}"),
                signed_out: false,
                gone: *other == ClientError::Closed,
            },
        }
    }
}

impl GeminiEngine {
    pub fn new(spec: GeminiSpec) -> Self {
        Self {
            spec: Mutex::new(spec),
            live: tokio::sync::Mutex::new(Live::default()),
            asides: Mutex::new(HashMap::new()),
            steers: super::steer::Inbox::default(),
            used: Mutex::new(Instant::now()),
        }
    }

    /// How long since its last turn or aside began or ended.
    pub fn idle_for(&self) -> Duration {
        self.used
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .elapsed()
    }

    pub(super) fn touch(&self) {
        *self.used.lock().unwrap_or_else(|p| p.into_inner()) = Instant::now();
    }

    pub fn spec(&self) -> GeminiSpec {
        self.spec.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// The settings the next turn runs with (model and thinking level are
    /// set on the session before each prompt; a new binary or folder takes
    /// effect at the next start).
    pub fn set_spec(&self, spec: GeminiSpec) {
        *self.spec.lock().unwrap_or_else(|p| p.into_inner()) = spec;
    }

    /// Whether a turn is running on it.
    pub fn busy(&self) -> bool {
        self.live.try_lock().is_err()
    }

    /// Let the server go. The next turn starts one and reopens the session.
    pub async fn shutdown(&self) {
        let mut live = self.live.lock().await;
        *live = Live::default();
        self.asides
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }

    /// Run one turn of `text` in `session`. `Err` only when the turn may
    /// not run in this chat at all ([`can_run_in`]); every other failure is
    /// an outcome with `is_error`, his message recorded and the reason
    /// under it.
    pub async fn run_turn(
        &self,
        session: &mut Session,
        text: &str,
        cancel: &CancellationToken,
        approver: &dyn Approver,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<GeminiOutcome, String> {
        self.run_turn_with(
            session,
            super::attach::GeminiInput::text(text),
            cancel,
            approver,
            on_event,
        )
        .await
    }

    /// [`run_turn`](Self::run_turn) of a message with attachments
    /// ([`super::attach`]); the turn takes Send-now messages while it
    /// streams ([`super::steer`]).
    pub async fn run_turn_with(
        &self,
        session: &mut Session,
        input: super::attach::GeminiInput,
        cancel: &CancellationToken,
        approver: &dyn Approver,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<GeminiOutcome, String> {
        can_run_in(session)?;
        let spec = self.spec();
        let mut live = self.live.lock().await;
        self.touch();
        let plan = seed::plan(session);
        let text = input.text.as_str();
        // Item 1181: a council's chair prompt goes instead of his words;
        // the log keeps what he typed.
        let wire = input.wire.as_deref().unwrap_or(text);
        // Rendered before his message is recorded: the history it carries
        // must not hold this message twice.
        let seeded = seed::seeded_text(session, wire);
        // Item 1181: a continued turn of a compacted chat says where its
        // earlier turns are, as a Claude chat's does.
        let continued = match seed::compact_reminder(session) {
            Some(line) => format!("{wire}\n\n{line}"),
            None => wire.to_string(),
        };
        session.record_user_with_attachments(
            text.to_string(),
            input.images.clone(),
            input.documents.clone(),
        );
        let mut out = GeminiOutcome {
            model: spec.model.clone(),
            council: input.council.clone(),
            ..GeminiOutcome::default()
        };
        if let Err(why) = self.ensure_server(&mut live, &spec).await {
            unanswered(session, &spec, &mut out, &why, false);
            return Ok(out);
        }
        let (sid, k, fresh) = match open_session(&mut live, &spec, &plan, &mut out).await {
            Ok(opened) => opened,
            Err(fail) => {
                if fail.gone {
                    self.forget(&mut live);
                }
                unanswered(session, &spec, &mut out, &fail.why, fail.signed_out);
                return Ok(out);
            }
        };
        out.reseeded = fresh && seeded != wire;
        if out.reseeded && matches!(plan, Plan::Reseed) {
            out.notices.push(
                "Gemini cannot go back in a conversation, so this message started a new one \
                 given the chat so far as text."
                    .into(),
            );
        }
        seed::record_turn(session, &sid, k);
        configure(&mut live, &spec, &sid, &mut out).await;
        let images_ok = live.images_ok();
        let prompt = input.blocks(if fresh { &seeded } else { &continued }, images_ok);
        let client = live.client.as_mut().expect("started above");
        let mut steers = self.steers.open().await;
        let gone = turn(
            client,
            &sid,
            &spec,
            session,
            prompt,
            Some((&mut steers, images_ok)),
            cancel,
            approver,
            on_event,
            &mut out,
        )
        .await;
        self.steers.close(&mut steers);
        drop(steers);
        // Each message sent into the turn was one more prompt: the mark
        // after them says so, so a rewind to one of them re-seeds.
        if out.steered > 0 {
            seed::record_turn(session, &sid, k + out.steered);
        }
        if gone {
            self.forget(&mut live);
        }
        self.touch();
        Ok(out)
    }

    pub(super) fn forget(&self, live: &mut Live) {
        *live = Live::default();
        self.asides
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }

    /// Start `agy acp` when it is not running (first turn, or it exited).
    pub(super) async fn ensure_server(
        &self,
        live: &mut Live,
        spec: &GeminiSpec,
    ) -> Result<(), String> {
        if live.client.as_mut().is_some_and(|c| !c.is_closed()) {
            return Ok(());
        }
        self.forget(live);
        let (client, answer) = start_server(spec).await?;
        live.caps = answer
            .get("agentCapabilities")
            .cloned()
            .unwrap_or(Value::Null);
        live.client = Some(client);
        live.mcp = spec
            .ask_engine
            .as_ref()
            .map_or(json!([]), |a| a.acp_servers());
        Ok(())
    }
}

/// Start `agy acp` in the chat's folder, or say why not in words.
pub(super) async fn start_server(spec: &GeminiSpec) -> Result<(Client, Value), String> {
    let Some(binary) = status::find_binary(&spec.binary) else {
        return Err(status::not_installed(&spec.binary));
    };
    let info = ClientInfo::nightloom();
    let handshake = Handshake {
        initialize: json!({
            "protocolVersion": PROTOCOL_VERSION,
            // Nightloom serves no files or terminals: the CLI uses its own.
            "clientCapabilities": {
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": false,
            },
            "clientInfo": { "name": info.name, "title": info.title, "version": info.version },
        }),
        initialized: false,
        jsonrpc: true,
    };
    Client::spawn_with(&binary, &["acp"], Some(&spec.workspace), &handshake)
        .await
        .map_err(|e| match e {
            ClientError::NotFound(_) => status::not_installed(&spec.binary),
            other => format!("Antigravity's ACP server did not start: {other}"),
        })
}

/// The session the prompt goes to: `(id, its prompt number, new)`.
pub(super) async fn open_session(
    live: &mut Live,
    spec: &GeminiSpec,
    plan: &Plan,
    out: &mut GeminiOutcome,
) -> Result<(String, u32, bool), Fail> {
    let cwd = spec.workspace.to_string_lossy().into_owned();
    if let Plan::Continue { session, next } = plan {
        if live.loaded.contains(session) {
            return Ok((session.clone(), *next, false));
        }
        let method = if live.caps.pointer("/sessionCapabilities/resume").is_some() {
            Some("session/resume")
        } else if live.caps.get("loadSession").and_then(Value::as_bool) == Some(true) {
            Some("session/load")
        } else {
            None
        };
        let mcp = live.mcp_servers();
        let client = live.client.as_mut().expect("started");
        let reopened = match method {
            Some(method) => Some(
                client
                    .request_within(
                        method,
                        json!({ "sessionId": session, "cwd": cwd, "mcpServers": mcp }),
                        START_LIMIT,
                    )
                    .await,
            ),
            None => None,
        };
        match reopened {
            Some(Ok(answer)) => {
                if method == Some("session/load") {
                    // The history it replays is the log's already.
                    client.drain();
                }
                if let Some(options) = answer.get("configOptions").filter(|o| !o.is_null()) {
                    live.options.insert(session.clone(), options.clone());
                }
                live.loaded.insert(session.clone());
                return Ok((session.clone(), *next, false));
            }
            Some(Err(ClientError::Rpc { code, message, .. }))
                if translate::error_kind(code, &message) == ErrorKind::NoSession =>
            {
                out.notices.push(
                    "Antigravity no longer has this chat's conversation, so a new one was \
                     given the chat so far as text."
                        .into(),
                );
            }
            Some(Err(e)) => return Err(Fail::from(&e, "reopen this chat's conversation")),
            None => out.notices.push(
                "This Antigravity cannot reopen a conversation, so a new one was given the \
                 chat so far as text."
                    .into(),
            ),
        }
    }
    let id = new_session(live, &cwd).await?;
    Ok((id, 1, true))
}

/// `session/new` in `cwd`; the id, its options kept.
pub(super) async fn new_session(live: &mut Live, cwd: &str) -> Result<String, Fail> {
    let mcp = live.mcp_servers();
    new_session_with(live, cwd, mcp).await
}

/// `session/new` with `mcp` as its servers (item 1323b: an aside's, whose
/// browser is its own).
pub(super) async fn new_session_with(
    live: &mut Live,
    cwd: &str,
    mcp: Value,
) -> Result<String, Fail> {
    let client = live.client.as_mut().expect("started");
    let answer = client
        .request_within(
            "session/new",
            json!({ "cwd": cwd, "mcpServers": mcp }),
            START_LIMIT,
        )
        .await
        .map_err(|e| Fail::from(&e, "start a conversation"))?;
    let id = answer
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .ok_or_else(|| Fail {
            why: "Antigravity started a conversation without naming it".into(),
            signed_out: false,
            gone: false,
        })?;
    if let Some(options) = answer.get("configOptions").filter(|o| !o.is_null()) {
        live.options.insert(id.clone(), options.clone());
    }
    live.loaded.insert(id.clone());
    Ok(id)
}

/// Put the picked model and thinking level on the session when they
/// differ; cache the model list. A refusal is a notice, not a failure.
pub(super) async fn configure(
    live: &mut Live,
    spec: &GeminiSpec,
    sid: &str,
    out: &mut GeminiOutcome,
) {
    for (category, wanted, what) in [
        ("model", spec.model.as_deref(), "model"),
        ("thought_level", spec.effort.as_deref(), "thinking level"),
    ] {
        let Some(wanted) = wanted else { continue };
        let options = live.options.get(sid).cloned().unwrap_or(Value::Null);
        let Some((id, current, _)) = translate::select_option(&options, category) else {
            out.notices.push(format!(
                "Antigravity offers no {what} choice here, so it used its own."
            ));
            continue;
        };
        if current == wanted {
            continue;
        }
        let client = live.client.as_ref().expect("started");
        match client
            .request_within(
                "session/set_config_option",
                json!({ "sessionId": sid, "configId": id, "value": wanted }),
                CONFIG_LIMIT,
            )
            .await
        {
            Ok(answer) => {
                if let Some(o) = answer.get("configOptions").filter(|o| !o.is_null()) {
                    live.options.insert(sid.to_string(), o.clone());
                }
            }
            Err(e) => out
                .notices
                .push(format!("Antigravity kept its {what} ({current}): {e}")),
        }
    }
    let options = live.options.get(sid).cloned().unwrap_or(Value::Null);
    if let Some((_, current, _)) = translate::select_option(&options, "model")
        && !current.is_empty()
    {
        out.model = Some(current);
    }
    if let Some(home) = &spec.home {
        models::save(home, &models::from_options(&options));
    }
}

/// The label a reply is logged under: the model in use, else `gemini`.
pub(super) fn label(spec: &GeminiSpec, reported: Option<&str>) -> String {
    reported
        .map(String::from)
        .or_else(|| spec.model.clone())
        .unwrap_or_else(|| AGENT.to_string())
}

/// A turn that ended before any reply: the stand-in, and why.
pub(super) fn unanswered(
    session: &mut Session,
    spec: &GeminiSpec,
    out: &mut GeminiOutcome,
    why: &str,
    signed_out: bool,
) {
    let model = label(spec, out.model.as_deref());
    if signed_out {
        crate::agent_turn::record_signed_out(session, model, why);
        out.stop_reason = Some(format!("{}{why}", nightloom_core::SIGNED_OUT_REASON));
    } else {
        crate::agent_turn::record_unanswered(session, model, Some(why));
        out.stop_reason = Some(format!("error: {why}"));
    }
    out.is_error = true;
}

/// The events of a turn, to the window and to the log.
struct Sink<'s, 'e> {
    rec: Recorder<'s>,
    on_event: &'e mut (dyn FnMut(TurnEvent) + Send),
    /// Item 1216 (owed by slice 2): an `ask_engine` helper's own steps
    /// under its Agent row while it runs.
    tails: crate::agent::cross_tail::Tails,
}

impl Sink<'_, '_> {
    fn emit(&mut self, event: TurnEvent) {
        // A helper's row: its last steps before its result.
        for e in self.tails.observe(&event) {
            self.rec.push(&e);
            (self.on_event)(e);
        }
        self.rec.push(&event);
        (self.on_event)(event);
    }

    /// The open helper rows' new steps (on the tails' tick), and at the
    /// turn's end, every open row's last ones.
    fn tail_steps(&mut self, finish: bool) {
        let steps = if finish {
            self.tails.finish()
        } else {
            self.tails.poll()
        };
        for e in steps {
            self.rec.push(&e);
            (self.on_event)(e);
        }
    }
}

/// What a turn has seen so far.
#[derive(Default)]
struct Stream {
    text_open: bool,
    message: Option<String>,
    thinking_open: bool,
    /// Rows announced and not finished: id → name.
    open: HashMap<String, String>,
    inputs: HashMap<String, Value>,
    declined: HashSet<String>,
    usage: Usage,
    window: Option<u64>,
    /// His "always" answers, kept by Nightloom for the process's life
    /// (item 1305b; this replaced the "allowed once" fallback for a CLI
    /// with no "always" option, Antigravity 1.5.24 measured 2026-12-04),
    /// and the session they are kept within.
    always: crate::agent::engine_rules::Always,
    scope: String,
    /// The model's question waiting on him (item 1176): Antigravity's
    /// `ask_question` goes `pending` and its prompt ends; the turn shows
    /// the card and sends his answer as the next prompt.
    question: Option<String>,
    /// Rows already finished here (an answered question), whose later
    /// updates from Antigravity add nothing.
    finished: HashSet<String>,
    /// Text the model wrote while its question waits (item 1178):
    /// Antigravity prints the question and its options as text before the
    /// prompt ends. Held, not shown: dropped once the card is up, since the
    /// card says it; let out as text if the card could not be shown, or the
    /// text says more than the question, so nothing is lost.
    held: Vec<(Option<String>, String)>,
    /// Antigravity's own helpers (item 1183).
    helpers: super::helpers::Helpers,
    /// Item 1251: `ask_engine` rows whose helper answered with a ticket
    /// and runs on — ticket → the row, kept open across the polls.
    waiting: HashMap<String, String>,
    /// `ask_engine_result` calls for a waiting row, drawn as no row of
    /// their own: call id → ticket.
    polls: HashMap<String, String>,
    /// His approval rules for this chat (item 1305): read at each card.
    rules: crate::approval_rules::Places,
}

impl Stream {
    fn text(&mut self, message: Option<&str>, delta: &str, sink: &mut Sink<'_, '_>) {
        if delta.is_empty() {
            return;
        }
        if self.question.is_some() {
            self.held
                .push((message.map(String::from), delta.to_string()));
            return;
        }
        self.show_text(message, delta, sink);
    }

    /// The held text (item 1178), shown as it came.
    fn release_held(&mut self, sink: &mut Sink<'_, '_>) {
        for (message, delta) in std::mem::take(&mut self.held) {
            self.show_text(message.as_deref(), &delta, sink);
        }
    }

    /// Whether the held text is only the question the card shows: every
    /// question's text in it, and nothing past the question and its options.
    fn held_is_the_question(&self, card: &Value) -> bool {
        let said: String = self.held.iter().map(|(_, d)| d.as_str()).collect();
        let questions = card
            .get("questions")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if questions.is_empty() {
            return false;
        }
        let mut rest = said.clone();
        for q in questions {
            let text = q
                .get("question")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if text.is_empty() || !said.contains(text) {
                return false;
            }
            rest = rest.replacen(text, "", 1);
            for o in q
                .get("options")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(label) = o.get("label").and_then(Value::as_str) {
                    rest = rest.replacen(label, "", 1);
                }
            }
        }
        // What is left is list marks, numbers and punctuation — "- [1]",
        // "1.", "*" — never words.
        !rest.chars().any(char::is_alphabetic)
    }

    fn show_text(&mut self, message: Option<&str>, delta: &str, sink: &mut Sink<'_, '_>) {
        if self.text_open && message.is_some() && self.message.as_deref() != message {
            sink.emit(TurnEvent::TextBoundary);
        }
        self.message = message.map(String::from);
        self.text_open = true;
        self.thinking_open = false;
        sink.emit(TurnEvent::TextDelta {
            text: delta.to_string(),
        });
    }

    fn thinking(&mut self, delta: &str, sink: &mut Sink<'_, '_>) {
        if delta.is_empty() {
            return;
        }
        if self.text_open {
            sink.emit(TurnEvent::TextBoundary);
            self.text_open = false;
            self.message = None;
        }
        self.thinking_open = true;
        sink.emit(TurnEvent::ThinkingDelta {
            text: delta.to_string(),
        });
    }

    /// A helper's event (item 1183): a row of the chat's own starts a new
    /// block, as any call does.
    fn helper_event(&mut self, event: TurnEvent, sink: &mut Sink<'_, '_>) {
        if matches!(event, TurnEvent::ToolCall { .. }) {
            self.text_open = false;
            self.message = None;
            self.thinking_open = false;
        }
        sink.emit(event);
    }

    /// A launch or a helper's call (item 1183): its events, and `true`.
    fn helper_call(&mut self, call: &Value, finish: bool, sink: &mut Sink<'_, '_>) -> bool {
        let Some(events) = self.helpers.take(call, finish) else {
            return false;
        };
        for e in events {
            self.helper_event(e, sink);
        }
        true
    }

    fn announce(&mut self, call: &Value, sink: &mut Sink<'_, '_>) -> String {
        let id = call
            .get("toolCallId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("gemini-call-{}", uuid::Uuid::new_v4()));
        if self.helper_call(call, false, sink) {
            return id;
        }
        // A poll for a row already waiting (item 1251): no row of its own.
        if self.polls.contains_key(&id) {
            return id;
        }
        if let Some(ticket) = translate::ask_result_args(call)
            .and_then(|a| a.get("ticket"))
            .and_then(Value::as_str)
            .map(str::trim)
            && self.waiting.contains_key(ticket)
        {
            self.polls.insert(id.clone(), ticket.to_string());
            return id;
        }
        if self.open.contains_key(&id) || self.finished.contains(&id) {
            return id;
        }
        let mut name = translate::tool_name(call);
        let mut input = translate::tool_input(call);
        // The model's question is Claude Code's card and row (item 1176).
        if name == crate::question::GEMINI_TOOL {
            name = crate::question::QUESTION_TOOL.to_string();
            input = crate::question::from_gemini(call.get("rawInput").unwrap_or(&Value::Null));
        }
        self.open.insert(id.clone(), name.clone());
        self.inputs.insert(id.clone(), input.clone());
        self.text_open = false;
        self.message = None;
        self.thinking_open = false;
        sink.emit(TurnEvent::ToolCall {
            id: id.clone(),
            name,
            input,
        });
        id
    }

    /// A call's update: a result when it finished, a tail while it runs.
    fn tool_update(&mut self, update: &Value, sink: &mut Sink<'_, '_>) {
        if self.helper_call(update, true, sink) {
            return;
        }
        let id = self.announce(update, sink);
        if self.finished.contains(&id) {
            return;
        }
        let status = update.get("status").and_then(Value::as_str).unwrap_or("");
        let content = translate::content_text(update);
        // A poll under a waiting row (item 1251): its report closes that
        // row; "still running" and a failed poll leave it waiting.
        if let Some(ticket) = self.polls.get(&id).cloned() {
            if matches!(status, "completed" | "failed") {
                self.polls.remove(&id);
                // A failed poll is the helper's end too (its ticket is
                // gone from the server): the row closes as an error with
                // the poll's own words, never "runs on" (1251 review).
                let failed = status == "failed";
                if (failed || crate::agent::ask_engine::still_running(&content).is_none())
                    && let Some(row) = self.waiting.remove(&ticket)
                {
                    sink.emit(TurnEvent::ToolResult {
                        tool_use_id: row,
                        name: crate::codex::helpers::AGENT_TOOL.into(),
                        content,
                        is_error: failed,
                    });
                }
            }
            return;
        }
        if status == "pending"
            && self.open.get(&id).map(String::as_str) == Some(crate::question::QUESTION_TOOL)
        {
            self.question = Some(id);
            return;
        }
        match status {
            "completed" | "failed" => {
                let Some(name) = self.open.remove(&id) else {
                    return;
                };
                self.inputs.remove(&id);
                if self.declined.remove(&id) {
                    return;
                }
                // An `ask_engine` row whose helper runs on (item 1251):
                // open until a poll brings the report.
                if status == "completed"
                    && name == crate::codex::helpers::AGENT_TOOL
                    && let Some(ticket) = crate::agent::ask_engine::still_running(&content)
                {
                    sink.emit(TurnEvent::ToolOutput {
                        tool_use_id: id.clone(),
                        lines: vec![format!("running in the background (ticket {ticket})")],
                    });
                    // Its later updates add nothing; a poll closes it.
                    self.finished.insert(id.clone());
                    self.waiting.insert(ticket, id);
                    return;
                }
                sink.emit(TurnEvent::ToolResult {
                    tool_use_id: id,
                    name,
                    content,
                    is_error: status == "failed",
                });
            }
            _ if !content.trim().is_empty() => {
                let mut lines: Vec<String> = content
                    .lines()
                    .rev()
                    .filter(|l| !l.trim().is_empty())
                    .take(5)
                    .map(String::from)
                    .collect();
                lines.reverse();
                (sink.on_event)(TurnEvent::ToolOutput {
                    tool_use_id: id,
                    lines,
                });
            }
            _ => {}
        }
    }

    /// The turn ended with `ask_engine` rows still waiting (item 1251):
    /// each closes saying where its helper is.
    fn close_waiting(&mut self, reason: &str, sink: &mut Sink<'_, '_>) {
        self.polls.clear();
        let mut waiting: Vec<(String, String)> = self.waiting.drain().collect();
        waiting.sort();
        for (ticket, row) in waiting {
            let content = if reason == "stopped" {
                format!("Stopped with the reply; the helper (ticket {ticket}) was stopped too.")
            } else {
                format!(
                    "The reply ended before the helper's report; it runs on in the background \
                     as ticket {ticket} — ask_engine_result with that ticket collects it; left \
                     alone for {} minutes it is stopped.",
                    crate::agent::ask_engine::UNPOLLED_REAP_S / 60
                )
            };
            sink.emit(TurnEvent::ToolResult {
                tool_use_id: row,
                name: crate::codex::helpers::AGENT_TOOL.into(),
                content,
                is_error: false,
            });
        }
    }

    /// One `session/update`.
    fn update(&mut self, update: &Value, sink: &mut Sink<'_, '_>, notices: &mut Vec<String>) {
        let chunk = || {
            update
                .pointer("/content/text")
                .and_then(Value::as_str)
                .unwrap_or("")
        };
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("agent_message_chunk") => {
                let message = update.get("messageId").and_then(Value::as_str);
                self.text(message, chunk(), sink);
            }
            Some("agent_thought_chunk") => self.thinking(chunk(), sink),
            Some("tool_call") | Some("tool_call_update") => self.tool_update(update, sink),
            Some("usage_update") => {
                if let Some(size) = update.get("size").and_then(Value::as_u64) {
                    self.window = Some(size);
                }
                if let Some(used) = update.get("used").and_then(Value::as_u64) {
                    let usage = Usage {
                        input_tokens: used,
                        ..Usage::default()
                    };
                    self.usage.input_tokens = used;
                    sink.emit(TurnEvent::Usage { usage });
                }
            }
            Some("notice") => {
                let said = update
                    .get("message")
                    .or_else(|| update.pointer("/content/text"))
                    .and_then(Value::as_str);
                if let Some(said) = said {
                    let line = format!("Antigravity: {said}");
                    if !notices.contains(&line) {
                        notices.push(line);
                    }
                }
            }
            _ => {}
        }
    }
}

/// A prompt's answer, which comes when its turn ends.
type Answer = tokio::sync::oneshot::Receiver<Result<Value, ClientError>>;

/// The next Send-now, or never when the turn takes none (an aside).
async fn next_steer(
    steers: &mut Option<(&mut super::steer::Receiver, bool)>,
) -> Option<super::steer::Steer> {
    match steers {
        Some((rx, _)) => rx.recv().await,
        None => std::future::pending().await,
    }
}

/// The model's question (item 1176): the card through
/// [`Approver::ask_user`], the answered row, and what goes to Antigravity
/// as the next prompt — `None` when the turn was stopped first.
async fn question(
    id: &str,
    st: &mut Stream,
    sink: &mut Sink<'_, '_>,
    approver: &dyn Approver,
    cancel: &CancellationToken,
) -> Option<String> {
    let input = st.inputs.get(id).cloned().unwrap_or(Value::Null);
    let call = PendingCall {
        id,
        name: crate::question::QUESTION_TOOL,
        input: &input,
        effect: Effect::Mutating,
    };
    let got = tokio::select! {
        got = approver.ask_user(&call) => got,
        _ = cancel.cancelled() => {
            st.release_held(sink);
            return None;
        }
    };
    st.open.remove(id);
    st.inputs.remove(id);
    st.finished.insert(id.to_string());
    // The question as text (item 1178): the card showed it, so the copy
    // goes — unless no card could be shown, or the text says more.
    let shown = !matches!(&got, Err(why) if why == crate::approval::NO_ONE_TO_ASK
        || why == crate::approval::CARD_NOT_SHOWN);
    if shown && st.held_is_the_question(&input) {
        st.held.clear();
    } else {
        st.release_held(sink);
    }
    let (content, is_error) = crate::question::row_result(&got);
    sink.emit(TurnEvent::ToolResult {
        tool_use_id: id.to_string(),
        name: crate::question::QUESTION_TOOL.to_string(),
        content,
        is_error,
    });
    // His message in place of an answer (item 1178): reported after the
    // row's result, as on Claude's engine.
    if let Some(e) = crate::question::delivered(&got) {
        sink.emit(e);
    }
    Some(crate::question::to_gemini(&input, &got))
}

/// The first of the prompts' answers to come: `(which, what)`.
async fn first_answer(answers: &mut [Answer]) -> (usize, Result<Value, ClientError>) {
    if answers.is_empty() {
        return std::future::pending().await;
    }
    let (got, at, _) = futures::future::select_all(answers.iter_mut()).await;
    (at, got.unwrap_or(Err(ClientError::Closed)))
}

/// The prompt and its stream. Returns whether the server is gone.
/// `steers`, for a turn of the chat itself: Send-now messages, and whether
/// the server takes image blocks.
#[allow(clippy::too_many_arguments)]
pub(super) async fn turn(
    client: &mut Client,
    sid: &str,
    spec: &GeminiSpec,
    session: &mut Session,
    prompt: Vec<Value>,
    mut steers: Option<(&mut super::steer::Receiver, bool)>,
    cancel: &CancellationToken,
    approver: &dyn Approver,
    on_event: &mut (dyn FnMut(TurnEvent) + Send),
    out: &mut GeminiOutcome,
) -> bool {
    let params = json!({
        "sessionId": sid,
        "prompt": prompt,
    });
    let answer = match client.start_request("session/prompt", params).await {
        Ok(rx) => rx,
        Err(e) => {
            let fail = Fail::from(&e, "send the message");
            unanswered(session, spec, out, &fail.why, fail.signed_out);
            return fail.gone;
        }
    };

    // Item 1305: this chat's rule files, for its approval cards.
    let rules = crate::agent::engine_rules::places(session.log_path());
    let model = label(spec, out.model.as_deref());
    let mut rec = Recorder::new(&mut *session, model.clone());
    rec.default_cache_ttl(None);
    let mut sink = Sink {
        rec,
        on_event,
        tails: crate::agent::cross_tail::Tails::for_ask_engine(
            spec.ask_engine.as_ref().map(|a| a.serve.dir.clone()),
        )
        .with_scrub(
            spec.ask_engine
                .as_ref()
                .map(|a| a.scrub.clone())
                .unwrap_or_default(),
        ),
    };
    let mut tails_tick = tokio::time::interval(crate::agent::cross_tail::TICK);
    tails_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut st = Stream {
        rules,
        always: client.always.clone(),
        scope: sid.to_string(),
        ..Stream::default()
    };
    let mut notices = std::mem::take(&mut out.notices);

    let mut cancelled_at: Option<tokio::time::Instant> = None;
    let mut gone = false;
    // Every prompt sent this turn — his message, then each Send-now — and
    // whether it is a Send-now. The turn ends when all have answered; the
    // last answer is the turn's (Antigravity may end the first prompt as
    // `cancelled` when a second steers it, and answer the second at the
    // end). A Send-now refused is a notice: his words are in the log.
    let mut answers: Vec<Answer> = vec![answer];
    let mut steered: Vec<bool> = vec![false];
    let mut last: Option<Result<Value, ClientError>> = None;
    let ended: Option<Result<Value, ClientError>> = loop {
        let grace = cancelled_at.unwrap_or_else(tokio::time::Instant::now) + CANCEL_GRACE;
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled(), if cancelled_at.is_none() => {
                cancelled_at = Some(tokio::time::Instant::now());
                let _ = client.notify("session/cancel", json!({ "sessionId": sid })).await;
                continue;
            }
            _ = tokio::time::sleep_until(grace), if cancelled_at.is_some() => {
                gone = true;
                break None;
            }
            // What streamed before an answer is read first.
            _ = tails_tick.tick(), if sink.tails.active() => {
                sink.tail_steps(false);
                continue;
            }
            next = client.next() => next,
            (at, done) = first_answer(&mut answers) => {
                answers.remove(at);
                let was_steer = steered.remove(at);
                // Each answer that ends a prompt carries that prompt's
                // output (a prompt a Send-now overtook carries none).
                if let Ok(v) = &done
                    && let Some(usage) = translate::prompt_usage(v, st.usage.input_tokens)
                {
                    st.usage.output_tokens += usage.output_tokens;
                    if let Some(r) = usage.reasoning_tokens {
                        st.usage.reasoning_tokens =
                            Some(st.usage.reasoning_tokens.unwrap_or(0) + r);
                    }
                    sink.emit(TurnEvent::Usage { usage });
                }
                match done {
                    Err(ClientError::Rpc { message, .. })
                        if was_steer && cancelled_at.is_none() =>
                    {
                        let line = format!(
                            "Antigravity did not take a message sent mid-reply ({message}); \
                             it is in the chat, so send it again if the reply missed it."
                        );
                        if !notices.contains(&line) {
                            notices.push(line);
                        }
                    }
                    other => last = Some(other),
                }
                // The model asked (item 1176): its prompt ended on the
                // question; the card, then his answer as the next prompt,
                // and the turn goes on.
                if answers.is_empty()
                    && cancelled_at.is_none()
                    && matches!(&last, Some(Ok(_)))
                    && let Some(qid) = st.question.take()
                {
                    let text = question(&qid, &mut st, &mut sink, approver, cancel).await;
                    if let Some(text) = text {
                        let params = json!({
                            "sessionId": sid,
                            "prompt": [{ "type": "text", "text": text }],
                        });
                        if let Ok(rx) = client.start_request("session/prompt", params).await {
                            answers.push(rx);
                            steered.push(false);
                            st.text_open = false;
                            st.message = None;
                            st.thinking_open = false;
                            continue;
                        }
                    }
                }
                if answers.is_empty() {
                    break last.take().or(Some(Err(ClientError::Closed)));
                }
                continue;
            }
            Some(steer) = next_steer(&mut steers) => {
                let images_ok = steers.as_ref().is_some_and(|(_, ok)| *ok);
                let super::steer::Steer { id, input, done } = steer;
                if cancelled_at.is_some() {
                    let _ = done.send(Err(super::steer::NOT_RUNNING.to_string()));
                    continue;
                }
                let params = json!({
                    "sessionId": sid,
                    "prompt": input.blocks(&input.text, images_ok),
                });
                match client.start_request("session/prompt", params).await {
                    Ok(rx) => {
                        let _ = done.send(Ok(()));
                        answers.push(rx);
                        steered.push(true);
                        out.steered += 1;
                        st.text_open = false;
                        st.message = None;
                        st.thinking_open = false;
                        // The reply so far closes; his words follow it.
                        sink.emit(TurnEvent::MessageDelivered {
                            id,
                            text: input.text,
                            after: "into the running reply".into(),
                            images: input.images,
                            documents: input.documents,
                        });
                    }
                    Err(e) => {
                        let why = if e == ClientError::Closed {
                            super::steer::NOT_RUNNING.to_string()
                        } else {
                            format!("Antigravity did not take the message: {e}")
                        };
                        let _ = done.send(Err(why));
                    }
                }
                continue;
            }
        };
        match next {
            None => {
                // The process ended; the answers may have come first.
                for mut rx in answers.drain(..) {
                    if let Ok(done) = rx.try_recv() {
                        last = Some(done);
                    }
                }
                break match last.take() {
                    Some(done) => Some(done),
                    None => {
                        gone = true;
                        None
                    }
                };
            }
            Some(Incoming::Notification { method, params }) => {
                if method == "session/update"
                    && params.get("sessionId").and_then(Value::as_str) == Some(sid)
                {
                    st.update(
                        params.get("update").unwrap_or(&Value::Null),
                        &mut sink,
                        &mut notices,
                    );
                }
            }
            Some(Incoming::Request { id, method, params }) => {
                let answered = if method == "session/request_permission" {
                    let call = params.get("toolCall").unwrap_or(&Value::Null);
                    // Item 1251: a poll starts nothing — it waits on a
                    // helper he already allowed — so it never asks him;
                    // nor does a read of his terminal tabs (item 1275),
                    // read-only as in a Claude chat.
                    let outcome = if translate::ask_result_args(call).is_some()
                        || translate::own_read(call)
                    {
                        st.announce(call, &mut sink);
                        selected(translate::option_for(
                            params.get("options").unwrap_or(&Value::Null),
                            &["allow_once", "allow_always"],
                        ))
                    } else if let Some(b) = spec
                        .ask_engine
                        .as_ref()
                        .and_then(|a| a.browser.as_ref())
                        .filter(|_| {
                            translate::mcp_call(call).is_some_and(|(server, _, _)| {
                                crate::agent::engine_browser::is_browser(Some(server))
                            })
                        })
                    {
                        // Item 1323b: the chat's browser, carded in every
                        // position, as on Claude.
                        browser_ask(&params, b, &mut st, &mut sink, approver, cancel).await
                    } else if spec.approval {
                        ask(&params, &mut st, &mut sink, approver, cancel).await
                    } else {
                        st.announce(params.get("toolCall").unwrap_or(&Value::Null), &mut sink);
                        let options = params.get("options").unwrap_or(&Value::Null);
                        selected(translate::option_for(
                            options,
                            &["allow_once", "allow_always"],
                        ))
                    };
                    client.respond(id, json!({ "outcome": outcome })).await
                } else {
                    // `fs/*` and `terminal/*`: not offered in `initialize`.
                    client
                        .respond_error(id, -32601, "this client does not serve that request")
                        .await
                };
                if answered.is_err() {
                    gone = true;
                    break None;
                }
            }
        }
    };
    // A question never asked (stopped, failed, the server gone): the text
    // held for its card is shown after all (item 1178).
    st.question = None;
    st.release_held(&mut sink);

    let stopped = cancelled_at.is_some();
    let mut failure: Option<(String, bool)> = None;
    // Item 1318: a reply ended part-way — its stream dropped, or ACP's
    // token or request cap — is "cut off: <why>" as Claude Code's is
    // (backlog 332): the chat's and the aside's footer note, not an error.
    let mid_reply = !stopped && sink.rec.said_anything();
    let mut cut: Option<String> = None;
    let reason = match &ended {
        Some(Ok(v)) => match v.get("stopReason").and_then(Value::as_str) {
            // A prompt a Send-now steered may end `cancelled` though he
            // stopped nothing.
            Some("cancelled") if !stopped && out.steered > 0 => "end_turn".to_string(),
            Some("cancelled") => "stopped".to_string(),
            _ if stopped => "stopped".to_string(),
            Some(other) => match translate::cap_cut(other) {
                Some(why) => {
                    let reason = format!("cut off: {why}");
                    cut = Some(why);
                    reason
                }
                None => other.to_string(),
            },
            None => "end_turn".to_string(),
        },
        _ if stopped => "stopped".to_string(),
        Some(Err(ClientError::Rpc { code, message, .. })) => {
            match translate::error_kind(*code, message) {
                ErrorKind::SignedOut => {
                    failure = Some((status::SIGNED_OUT.to_string(), true));
                    format!(
                        "{}{}",
                        nightloom_core::SIGNED_OUT_REASON,
                        status::SIGNED_OUT
                    )
                }
                ErrorKind::Limit => {
                    out.limit = Some(GeminiLimit::default());
                    let why = format!("Your Google AI Pro quota ran out: {message}");
                    failure = Some((why.clone(), false));
                    format!("error: {why}")
                }
                ErrorKind::Other if mid_reply && translate::network_cut(message) => {
                    let why = format!("Antigravity: {message}");
                    cut = Some(why.clone());
                    format!("cut off: {why}")
                }
                _ => {
                    let why = format!("Antigravity: {message}");
                    failure = Some((why.clone(), false));
                    format!("error: {why}")
                }
            }
        }
        _ => {
            gone = true;
            let why = "Antigravity exited mid-reply. What arrived is kept; the next message \
                       restarts it and resumes this conversation."
                .to_string();
            if mid_reply {
                cut = Some(why.clone());
                format!("cut off: {why}")
            } else {
                failure = Some((why.clone(), false));
                format!("error: {why}")
            }
        }
    };
    if let Some(why) = &cut {
        let note = format!("cut off — {why}");
        if !notices.contains(&note) {
            notices.push(note);
        }
    }

    // An `ask_engine` row still waiting on its helper (item 1251), then
    // every helper row's steps so far.
    st.close_waiting(&reason, &mut sink);
    sink.tail_steps(true);
    // Its helpers end with it (item 1183).
    for e in st.helpers.finish(&reason) {
        st.helper_event(e, &mut sink);
    }
    // Item 1181: a council's seat blocks and record, blocks of the chair's
    // reply, whichever way it ended (as `agent_turn` writes them).
    if let Some(tail) = out.council.take() {
        for block in tail.blocks() {
            sink.rec.push_block(block);
        }
    }
    let Sink { rec, .. } = sink;
    let wrote = rec.finish(Some(&reason));
    if !wrote {
        match &failure {
            Some((why, true)) => crate::agent_turn::record_signed_out(session, model, why),
            Some((why, false)) => crate::agent_turn::record_unanswered(session, model, Some(why)),
            None if reason == "stopped" => {
                crate::agent_turn::record_unanswered(session, model, None);
            }
            // Item 1318: a cap reached before a word — the stand-in says why.
            None => {
                if let Some(why) = &cut {
                    crate::agent_turn::record_unanswered(session, model, Some(why));
                }
            }
        }
    }
    out.interrupted = reason == "stopped";
    out.is_error = failure.is_some();
    out.stop_reason = Some(reason);
    out.usage = st.usage;
    out.context_limit = st.window;
    out.notices = notices;
    gone
}

fn selected(option: Option<&str>) -> Value {
    match option {
        Some(id) => json!({ "outcome": "selected", "optionId": id }),
        None => json!({ "outcome": "cancelled" }),
    }
}

/// Item 1323b: a Playwright call agy asks about. What the chat's rules
/// settle — and every call of an aside — is let through to the browser's
/// gate, which runs it or refuses it in Nightloom's words; anything else
/// gets Playwright's own card (in every position: agy asks for each MCP
/// call), his answer kept as a Claude chat's is. Never `allow_always`,
/// which agy would keep past the chat's switch.
async fn browser_ask(
    params: &Value,
    browser: &crate::agent::engine_browser::EngineBrowser,
    st: &mut Stream,
    sink: &mut Sink<'_, '_>,
    approver: &dyn Approver,
    cancel: &CancellationToken,
) -> Value {
    use crate::agent::engine_browser::{self as eb, Check};
    let call = params.get("toolCall").unwrap_or(&Value::Null);
    let options = params.get("options").unwrap_or(&Value::Null);
    let (_, tool, args) = translate::mcp_call(call).unwrap_or(("", "", json!({})));
    let tool = tool.to_string();
    let id = st.announce(call, sink);
    if browser.side || eb::check(&browser.ask_dir, &tool) != Check::Card {
        return selected(translate::option_for(options, &["allow_once"]));
    }
    let name = eb::card_name(&tool);
    let pending = PendingCall {
        id: &id,
        name: &name,
        input: &args,
        effect: Effect::Mutating,
    };
    let decision = tokio::select! {
        d = approver.approve(&pending) => Some(d),
        _ = cancel.cancelled() => None,
    };
    if let Some(d) = &decision {
        eb::answered(&browser.ask_dir, d);
    }
    match decision {
        Some(Decision::Allow | Decision::AllowAlways) => {
            selected(translate::option_for(options, &["allow_once"]))
        }
        Some(Decision::Deny(reason)) => {
            (sink.on_event)(TurnEvent::ToolDenied {
                tool_use_id: id.clone(),
                name: name.clone(),
                reason: reason.clone(),
            });
            st.declined.insert(id);
            selected(translate::option_for(options, &["reject_once"]))
        }
        None => selected(None),
    }
}

/// Put one permission request to him; ACP's outcome for his answer
/// (`cancelled` when the turn was stopped while the card stood).
async fn ask(
    params: &Value,
    st: &mut Stream,
    sink: &mut Sink<'_, '_>,
    approver: &dyn Approver,
    cancel: &CancellationToken,
) -> Value {
    let call = params.get("toolCall").unwrap_or(&Value::Null);
    let options = params.get("options").unwrap_or(&Value::Null);
    let id = st.announce(call, sink);
    // A helper's call (item 1183) keeps its row under the helper.
    let mine = st.helpers.call(&id);
    let name = st
        .open
        .get(&id)
        .cloned()
        .or_else(|| mine.as_ref().map(|m| m.0.clone()))
        .unwrap_or_else(|| "tool".into());
    let input = st
        .inputs
        .get(&id)
        .cloned()
        .or_else(|| mine.map(|m| m.1))
        .unwrap_or_else(|| json!({}));
    let pending = PendingCall {
        id: &id,
        name: &name,
        input: &input,
        effect: Effect::Mutating,
    };
    // Item 1305: his approval rules first, as a Claude chat's hook reads
    // them — a block refuses without a card, an allow runs it unasked where
    // the card is his, an ask shows the card whatever "always" stood.
    use crate::agent::engine_rules::{self, Ruled};
    let calls = engine_rules::gemini_calls(call, &name, &input);
    let ruled = engine_rules::decide(&st.rules, &calls);
    // Item 1305b: his "always" is Nightloom's to keep, after the rules: a
    // block added later still refuses a call he once said "always" to.
    let keys = engine_rules::always_keys(&st.scope, &calls);
    let decision = match &ruled {
        Ruled::Block(why) => Some(Decision::Deny(why.clone())),
        Ruled::Allow if approver.follows_rules() => Some(Decision::Allow),
        Ruled::Card | Ruled::Allow if engine_rules::kept(&st.always, &keys) => {
            Some(Decision::Allow)
        }
        Ruled::Ask => tokio::select! {
            d = approver.approve_asked(&pending) => Some(d),
            _ = cancel.cancelled() => None,
        },
        _ => tokio::select! {
            d = approver.approve(&pending) => Some(d),
            _ = cancel.cancelled() => None,
        },
    };
    match decision {
        Some(Decision::Allow) => selected(translate::option_for(
            options,
            &["allow_once", "allow_always"],
        )),
        // An ask rule's call is allowed once: the next comes to the card.
        Some(Decision::AllowAlways) if ruled == Ruled::Ask => selected(translate::option_for(
            options,
            &["allow_once", "allow_always"],
        )),
        Some(Decision::Deny(reason)) if matches!(ruled, Ruled::Block(_)) => {
            (sink.on_event)(TurnEvent::ToolDenied {
                tool_use_id: id.clone(),
                name: name.clone(),
                reason: reason.clone(),
            });
            // A rule refused it, not he: the model reads the rule's words.
            sink.rec.push(&TurnEvent::ToolResult {
                tool_use_id: id.clone(),
                name,
                content: reason,
                is_error: true,
            });
            st.declined.insert(id);
            selected(translate::option_for(
                options,
                &["reject_once", "reject_always"],
            ))
        }
        // Item 1305b: never the CLI's "allow_always" — its remembered
        // choice would stop asking, and no later rule would reach the call.
        // The "always" is kept here instead, read after the rules.
        Some(Decision::AllowAlways) => {
            engine_rules::keep(&st.always, keys);
            selected(translate::option_for(
                options,
                &["allow_once", "allow_always"],
            ))
        }
        Some(Decision::Deny(reason)) => {
            (sink.on_event)(TurnEvent::ToolDenied {
                tool_use_id: id.clone(),
                name: name.clone(),
                reason: reason.clone(),
            });
            let mut content = "[declined: you refused this, so it did not run]".to_string();
            if !reason.trim().is_empty() {
                content.push_str("\nYou said: ");
                content.push_str(reason.trim());
            }
            sink.rec.push(&TurnEvent::ToolResult {
                tool_use_id: id.clone(),
                name,
                content,
                is_error: true,
            });
            st.declined.insert(id);
            selected(translate::option_for(
                options,
                &["reject_once", "reject_always"],
            ))
        }
        None => selected(None),
    }
}
