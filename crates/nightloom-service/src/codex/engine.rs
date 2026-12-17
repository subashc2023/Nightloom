//! One chat's Codex engine: the turn, over a long-lived `codex app-server`
//! (item 1120).
//!
//! A turn: start the server if it is not running; resume the chat's thread
//! by the id its log holds, or start one and write the id down **before**
//! the turn starts (a kill mid-reply still resumes); `turn/start`; then map
//! what streams back onto [`TurnEvent`] and into the log through the same
//! [`Recorder`] the Claude Code engine uses, so the transcript reloads after
//! a restart and every `tool_use` has its result.
//!
//! The method names and params here are Codex's (`external`:
//! learn.chatgpt.com/docs/app-server.md, fetched 2026-12-03). Four shapes
//! the page does not show are `inferred` and read leniently — the delta
//! params (`{itemId, delta}`), the approval answer (`{"decision": …}`), the
//! token-usage params, and the answer to a permissions request
//! (`{"permissions": {}}`). `docs/service-agent.md` "Codex" lists them.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nightloom_core::{Effect, Session, SessionEvent, Usage};
use serde::Serialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::client::{Client, ClientError, ClientInfo, Incoming};
use super::status;
use super::translate::{self, ErrorKind};
use crate::{Approver, Decision, PendingCall, Recorder, TurnEvent};

/// The agent name a Codex chat's log carries beside its thread id.
pub const AGENT: &str = "codex";

/// How long `thread/start` / `thread/resume` and `turn/start` may take to
/// answer (a thread start loads the configured MCP servers).
const START_LIMIT: Duration = Duration::from_secs(90);
/// How long `turn/interrupt` may take to answer.
const INTERRUPT_ANSWER: Duration = Duration::from_secs(5);
/// How long an interrupted turn has to end before the server is killed.
const INTERRUPT_GRACE: Duration = Duration::from_secs(10);
/// How long the reset-time read may take after a limit hit.
const LIMITS_READ: Duration = Duration::from_secs(5);
/// A running command's passing output: how many lines, how often.
const TAIL_LINES: usize = 5;
const TAIL_EVERY: Duration = Duration::from_millis(300);

/// What a chat's Codex connection is made of.
#[derive(Debug, Clone, PartialEq)]
pub struct CodexSpec {
    /// The CLI: a name resolved like `claude` is, or a path.
    pub binary: String,
    /// `None` is Codex's own default.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// The folder the thread works in.
    pub workspace: PathBuf,
    /// `true`: Codex asks before a command or a file change it is unsure
    /// of (`approvalPolicy: "on-request"`); `false`: it never asks
    /// (`"never"`). Either way the sandbox is `workspace-write`.
    pub approval: bool,
    /// Item 1121: Nightloom's auto-compact setting for this chat (his
    /// Settings default and the chat's own "never"). `true` leaves Codex's
    /// own automatic compaction as it is; `false` turns it off
    /// (`model_auto_compact_token_limit` past any context). Read when a
    /// thread is started, resumed or forked into this process.
    pub auto_compact: bool,
    /// Item 1177: a scheduled job's hold. `Some(true)`: the turn runs in
    /// Codex's read-only sandbox (the web still reachable) under
    /// `untrusted` — only Codex's known-safe reading commands run unasked;
    /// anything else asks first, and the job's approver refuses it in the
    /// Chat policy's words (`jobs::HeldApprover`, item 1177g) — so the
    /// job's card asks him, as on Claude; `Some(false)`: the workspace sandbox
    /// again, never asking (an approved job); `None`: the thread's own
    /// (every chat he drives).
    pub read_only: Option<bool>,
    /// Item 1216 slice 2: Nightloom's `ask_engine` server for this chat,
    /// given to the thread at start, resume and fork. `None`: no server.
    pub ask_engine: Option<crate::agent::ask_engine::Attach>,
}

impl CodexSpec {
    fn approval_policy(&self) -> &'static str {
        match self.read_only {
            // Item 1177g: a held job's turn asks before anything but a
            // known-safe read, so a change it wanted is refused on the
            // record (`jobs::refused_in`). Measured 2026-12-05 10:42 AM:
            // under "on-request" gpt-6-luna ran `echo hi > f` in the
            // read-only sandbox, got "operation not permitted" and never
            // asked — nothing on the record, no card.
            Some(true) => "untrusted",
            Some(false) => "never",
            None if self.approval => "on-request",
            None => "never",
        }
    }

    /// Item 1177: `turn/start`'s `sandboxPolicy` for a job's hold (it
    /// stands "for this turn and subsequent turns", so an approved job sets
    /// the workspace sandbox back). `None` leaves the thread's.
    pub fn sandbox_policy(&self) -> Option<Value> {
        match self.read_only? {
            true => Some(json!({ "type": "readOnly", "networkAccess": true })),
            false => Some(json!({
                "type": "workspaceWrite",
                "writableRoots": [],
                "networkAccess": false,
                "excludeTmpdirEnvVar": false,
                "excludeSlashTmp": false,
            })),
        }
    }
}

/// The plan's usage limit stopped the turn.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CodexLimit {
    /// Unix seconds at which the window rolls over, when Codex said.
    pub resets_at: Option<i64>,
}

/// How a Codex turn ended — the window's `CodexTurn`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CodexOutcome {
    pub interrupted: bool,
    /// `end_turn`, `stopped`, `cut off: <why>` (its stream dropped part-way
    /// through a reply, item 1318), or `error: <why>` (`error: signed out: …`
    /// when Codex is signed out — the mark the window offers Sign in on).
    pub stop_reason: Option<String>,
    pub usage: Usage,
    pub model: Option<String>,
    pub context_limit: Option<u64>,
    pub limit: Option<CodexLimit>,
    pub is_error: bool,
    pub notices: Vec<String>,
    /// Codex compacted its context during this turn (item 1121); the log
    /// already has the line.
    pub compacted: bool,
    /// Item 1121 wave 2 (c): a council turn's seat blocks and record, pushed
    /// into the chair's reply before it closes (`council.rs`). Not sent.
    #[serde(skip)]
    pub council: Option<super::council::CouncilTail>,
}

/// Whether a chat's log says it runs on Codex.
pub fn is_codex_chat(session: &Session) -> bool {
    matches!(session.agent_session(), Some((agent, _)) if agent == AGENT)
}

/// The Codex thread a chat continues, from its log. Another engine's id is
/// never one (a Claude Code session id is not a thread id).
fn thread_of(session: &Session) -> Option<String> {
    session
        .agent_session()
        .filter(|(agent, _)| *agent == AGENT)
        .and_then(|(_, id)| super::thread_sync::Mark::parse(id))
        .map(|at| at.thread)
}

/// Whether a Codex turn may run in this chat: a new chat, or one already
/// on Codex. A chat with another engine's replies is refused — Codex's
/// thread would know none of them (the window starts a linked new chat for
/// a switch between companies).
pub fn can_run_in(session: &Session) -> Result<(), String> {
    match session.agent_session() {
        Some((agent, _)) if agent == AGENT => return Ok(()),
        Some(_) => {
            return Err(
                "This chat runs on Claude Code; ChatGPT (Codex) starts in a new chat.".into(),
            );
        }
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
            "This chat already has replies from another engine; ChatGPT (Codex) starts in a new chat."
                .into(),
        );
    }
    Ok(())
}

/// The process and what it has loaded.
#[derive(Default)]
pub(super) struct Live {
    pub(super) client: Option<Client>,
    /// The thread this process has started or resumed.
    pub(super) thread: Option<String>,
}

/// One chat's engine. Cheap until its first turn (no process).
pub struct CodexEngine {
    spec: Mutex<CodexSpec>,
    /// Held for a turn's length: one turn at a time per chat.
    pub(super) live: tokio::sync::Mutex<Live>,
    used: Mutex<Instant>,
    /// Messages sent into the running turn (item 1121, `steer.rs`).
    pub(super) steers: super::steer::Inbox,
    /// Each aside's fork and the chat's mark it was cut at, by the aside's
    /// key, while this server lives (item 1121, `aside.rs`; item 1199).
    pub(super) asides: Mutex<HashMap<String, (String, String)>>,
}

impl CodexEngine {
    pub fn new(spec: CodexSpec) -> Self {
        Self {
            spec: Mutex::new(spec),
            live: tokio::sync::Mutex::new(Live::default()),
            used: Mutex::new(Instant::now()),
            steers: super::steer::Inbox::new(),
            asides: Mutex::new(HashMap::new()),
        }
    }

    pub fn spec(&self) -> CodexSpec {
        self.spec.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// The settings the next turn runs with. The model, the effort and the
    /// approval switch ride on each `turn/start`, so the running server is
    /// kept; a new binary or folder takes effect at its next start.
    pub fn set_spec(&self, spec: CodexSpec) {
        *self.spec.lock().unwrap_or_else(|p| p.into_inner()) = spec;
    }

    /// Whether a turn is running on it.
    pub fn busy(&self) -> bool {
        self.live.try_lock().is_err()
    }

    /// How long since its last turn began or ended.
    pub fn idle_for(&self) -> Duration {
        self.used
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .elapsed()
    }

    pub(super) fn touch(&self) {
        *self.used.lock().unwrap_or_else(|p| p.into_inner()) = Instant::now();
    }

    /// Let the server go (it is killed). The next turn starts one and
    /// resumes the chat's thread by id. Waits for a running turn.
    pub async fn shutdown(&self) {
        let mut live = self.live.lock().await;
        live.client = None;
        live.thread = None;
        self.forget_asides();
    }

    /// Run one turn of `text` in `session`.
    ///
    /// `Err` only when the turn may not run in this chat at all
    /// ([`can_run_in`]) — nothing is recorded then. Every other failure is
    /// an outcome with `is_error`, his message recorded and the reason in
    /// words under it: Codex not installed (with the install hint), signed
    /// out, the plan's limit, the server exiting mid-reply.
    pub async fn run_turn(
        &self,
        session: &mut Session,
        text: &str,
        cancel: &CancellationToken,
        approver: &dyn Approver,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<CodexOutcome, String> {
        self.run_turn_with(
            session,
            super::attach::CodexInput::text(text),
            cancel,
            approver,
            on_event,
        )
        .await
    }

    /// [`run_turn`](Self::run_turn) with his message's attachments (item
    /// 1121, [`super::attach`]).
    pub async fn run_turn_with(
        &self,
        session: &mut Session,
        input: super::attach::CodexInput,
        cancel: &CancellationToken,
        approver: &dyn Approver,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<CodexOutcome, String> {
        can_run_in(session)?;
        let spec = self.spec();
        let mut live = self.live.lock().await;
        self.touch();
        session.record_user_with_attachments(
            input.text.clone(),
            input.images.clone(),
            input.documents.clone(),
        );
        let mut out = CodexOutcome {
            model: spec.model.clone(),
            council: input.council.clone(),
            ..CodexOutcome::default()
        };
        let Live { client, thread } = &mut *live;

        // The server: started on the first turn, and again after it exited.
        if client.as_mut().is_none_or(Client::is_closed) {
            *client = None;
            *thread = None;
            self.forget_asides();
            match start_server(&spec).await {
                Ok(started) => *client = Some(started),
                Err(why) => {
                    unanswered(session, &spec, &mut out, &why, false);
                    self.touch();
                    return Ok(out);
                }
            }
        }
        let server = client.as_mut().expect("started above");
        // Send-now reaches this turn from here to its end (`steer.rs`).
        let mut steers = self.steers.open().await;
        let gone = turn(
            server,
            thread,
            &spec,
            session,
            &input.user_input(),
            cancel,
            approver,
            on_event,
            &mut out,
            &mut steers,
        )
        .await;
        self.steers.close(&mut steers);
        drop(steers);
        if gone {
            *client = None;
            *thread = None;
        }
        self.touch();
        Ok(out)
    }
}

/// `codex app-server` with the model's question tool offered outside Plan
/// mode too (item 1176): Codex 0.173 offers `request_user_input` in Plan
/// mode alone unless `default_mode_request_user_input` is on (`codex
/// features list`: "under development", off). Nightloom answers it with
/// the question card.
pub(super) const APP_SERVER_ARGS: [&str; 3] =
    ["app-server", "--enable", "default_mode_request_user_input"];

/// Start `codex app-server` in the chat's folder, or say why not in words.
pub(super) async fn start_server(spec: &CodexSpec) -> Result<Client, String> {
    let Some(binary) = status::find_binary(&spec.binary) else {
        return Err(status::not_installed(&spec.binary));
    };
    Client::spawn(
        &binary,
        &APP_SERVER_ARGS,
        Some(&spec.workspace),
        &ClientInfo::nightloom(),
    )
    .await
    .map_err(|e| match e {
        ClientError::NotFound(_) => status::not_installed(&spec.binary),
        other => format!("Codex's app-server did not start: {other}"),
    })
}

/// The label a reply is logged under: the model asked for, else `codex`.
pub(super) fn label(spec: &CodexSpec, reported: Option<&str>) -> String {
    spec.model
        .clone()
        .or_else(|| reported.map(String::from))
        .unwrap_or_else(|| AGENT.to_string())
}

/// A turn that ended before any reply: the stand-in under his message, and
/// the outcome saying why.
pub(super) fn unanswered(
    session: &mut Session,
    spec: &CodexSpec,
    out: &mut CodexOutcome,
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

/// How long a just-opened thread's first turn waits for Nightloom's own MCP
/// servers to come up (item 1323b). Item 1323c: Codex 0.173 leaves out of a
/// turn every server not yet ready when it starts (measured with a server
/// held back 1–35 s: absent from the first turn, present in the next), so
/// the wait must outlast a slow start — a busy Mac, a binary's first run.
/// The release binary is ready in well under a second, and a `failed`
/// server ends its wait at once, so the ceiling is rarely reached.
pub const OWN_SERVERS_WAIT: Duration = Duration::from_secs(30);

/// How long the wait lasts when Codex says nothing of Nightloom's servers
/// (0.173 announces each `starting` with the `thread/start` answer).
pub const ANNOUNCE_WAIT: Duration = Duration::from_secs(2);

/// Item 1323b: wait for Nightloom's servers on a thread just started or
/// resumed — measured 2026-12-16 on 0.173.0: a turn started at once after
/// `thread/start` had neither `mcp__nightloom` nor `mcp__playwright` among
/// its tools (each came up 0.1–0.6 s later, `mcpServer/startupStatus/
/// updated`); started 4 s later, it had both. Each server's `ready` or
/// `failed` ends its wait; at most [`OWN_SERVERS_WAIT`] in all.
pub(super) async fn await_own_servers(client: &mut Client, spec: &CodexSpec) {
    let Some(a) = &spec.ask_engine else {
        return;
    };
    let mut waiting: Vec<&str> = vec![crate::mcp_server::SERVER_NAME];
    if a.browser.is_some() {
        waiting.push(crate::agent::own_browser::SERVER_NAME);
    }
    let start = tokio::time::Instant::now();
    let until = start + OWN_SERVERS_WAIT;
    // Item 1323c: a Codex that never announces its servers (an older one)
    // must not hold every new thread for the whole wait.
    let mut announced = false;
    while !waiting.is_empty() {
        let limit = if announced {
            until
        } else {
            start + ANNOUNCE_WAIT
        };
        let next = tokio::time::timeout_at(limit, client.next()).await;
        let Ok(Some(msg)) = next else {
            return;
        };
        if let Incoming::Notification { method, params } = msg
            && method == "mcpServer/startupStatus/updated"
            && let Some(name) = params.get("name").and_then(Value::as_str)
            && waiting.contains(&name)
        {
            announced = true;
            if matches!(
                params.get("status").and_then(Value::as_str),
                Some("ready" | "failed")
            ) {
                waiting.retain(|w| *w != name);
            }
        }
    }
}

/// The context window asked of every thread: more than any model has, so
/// each runs at its own maximum.
///
/// Measured on the real server (0.173.0, 2026-12-03, signed out, read from
/// the thread's own record): `config.model_context_window` on `thread/start`
/// and on `thread/resume` is clamped to the model's `max_context_window`
/// from its bundled catalog, then Codex uses 95% of it — gpt-6.2-sol 872,000
/// → 828,400 (its default 500,000 → 475,000), gpt-5.5 272,000 → 258,400
/// with 2,000,000 asked. `model/list` does not say a model's window; the
/// one in use arrives as `thread/tokenUsage/updated`'s `modelContextWindow`,
/// which is what the window's dial shows.
pub const CONTEXT_CEILING: u64 = 1_000_000;

/// What `model_auto_compact_token_limit` is set to when the chat's
/// auto-compact is off: Codex compacts by itself once the context passes
/// it, and no context reaches this — so Codex compacts **only when the
/// context is full**: it forces a compaction at the model's whole window
/// whatever this limit says (1121 review, finding 6; `external`,
/// openai/codex main `core/src/session/context_window.rs`, not checked
/// against 0.173.0).
pub const NEVER_AUTO_COMPACT: i64 = i64::MAX;

/// The `config` every thread is started, resumed and forked with: the
/// largest window, and Codex's own automatic compaction only when the
/// context is full when the chat's auto-compact is off.
pub(super) fn thread_config(spec: &CodexSpec) -> Value {
    let mut config = json!({ "model_context_window": CONTEXT_CEILING });
    if !spec.auto_compact {
        config["model_auto_compact_token_limit"] = json!(NEVER_AUTO_COMPACT);
    }
    if let Some(attach) = &spec.ask_engine {
        config[crate::agent::ask_engine::CODEX_KEY] =
            attach.codex_entry(spec.approval_policy() != "never");
        // Item 1323b: the chat's Playwright browser, behind its gate.
        if let Some(b) = attach.codex_browser_entry(spec.approval_policy() != "never") {
            config[crate::agent::engine_browser::CODEX_KEY] = b;
        }
    }
    config
}

/// Whether `thread/resume` was refused because the thread was never
/// written to disk — started, and no turn ever ran in it.
pub(super) fn never_written(e: &ClientError) -> bool {
    matches!(e, ClientError::Rpc { message, .. }
        if message.to_ascii_lowercase().contains("no rollout found"))
}

/// Whether a refused request reads as "signed out".
pub(super) fn says_signed_out(e: &ClientError) -> bool {
    let ClientError::Rpc { message, data, .. } = e else {
        return false;
    };
    let tagged = data.as_ref().is_some_and(|d| {
        [d.get("type"), d.get("codexErrorInfo")]
            .into_iter()
            .flatten()
            .any(|v| {
                v.as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("unauthorized"))
            })
    });
    let m = message.to_ascii_lowercase();
    tagged
        || [
            "unauthorized",
            "not signed in",
            "not logged in",
            "authentication required",
            "401",
        ]
        .iter()
        .any(|p| m.contains(p))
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

/// How the server said the turn ended.
struct Finished {
    status: String,
    error: Option<Value>,
}

/// What a turn has seen so far.
#[derive(Default)]
struct Stream {
    turn_id: Option<String>,
    /// The message whose text is streaming, and whether any text has
    /// streamed since the last boundary.
    text_item: Option<String>,
    text_open: bool,
    thinking_open: bool,
    /// Items whose text or summary arrived as deltas.
    streamed: HashSet<String>,
    /// Tool rows announced and not finished: id → name.
    open: HashMap<String, String>,
    /// Each announced row's input, for its approval card.
    inputs: HashMap<String, Value>,
    /// Calls he declined: their result is already told.
    declined: HashSet<String>,
    tails: HashMap<String, (String, Instant)>,
    usage: Usage,
    window: Option<u64>,
    last_error: Option<Value>,
    resets_at: Option<i64>,
    notices: Vec<String>,
    /// Codex compacted the thread's history during this turn (item 1121).
    compacted: bool,
    /// Steers Codex took and has not yet put into the thread (`steer.rs`).
    steered: Vec<super::steer::Taken>,
    /// Codex's own helpers and their threads (item 1183).
    helpers: super::helpers::Helpers,
    /// His approval rules for this chat (item 1305): read at each card.
    rules: crate::approval_rules::Places,
    /// His "always" answers, kept by Nightloom for the process's life
    /// (item 1305b), and the thread they are kept within.
    always: crate::agent::engine_rules::Always,
    scope: String,
}

impl Stream {
    fn notice(&mut self, text: &str) {
        if !self.notices.iter().any(|n| n == text) {
            self.notices.push(text.to_string());
        }
    }

    fn text(&mut self, item: &str, delta: &str, sink: &mut Sink<'_, '_>) {
        if delta.is_empty() {
            return;
        }
        // A second message's words are a block of their own.
        if self.text_item.as_deref() != Some(item) {
            if self.text_open {
                sink.emit(TurnEvent::TextBoundary);
            }
            self.text_item = Some(item.to_string());
        }
        self.text_open = true;
        self.thinking_open = false;
        self.streamed.insert(item.to_string());
        sink.emit(TurnEvent::TextDelta {
            text: delta.to_string(),
        });
    }

    fn thinking(&mut self, item: &str, delta: &str, sink: &mut Sink<'_, '_>) {
        if delta.is_empty() {
            return;
        }
        // Thinking after words: the words end here, so the log keeps the order.
        if self.text_open {
            sink.emit(TurnEvent::TextBoundary);
            self.text_open = false;
            self.text_item = None;
        }
        self.thinking_open = true;
        self.streamed.insert(item.to_string());
        sink.emit(TurnEvent::ThinkingDelta {
            text: delta.to_string(),
        });
    }

    fn announce(&mut self, id: &str, name: &str, input: Value, sink: &mut Sink<'_, '_>) {
        self.open.insert(id.to_string(), name.to_string());
        self.inputs.insert(id.to_string(), input.clone());
        self.text_open = false;
        self.text_item = None;
        self.thinking_open = false;
        sink.emit(TurnEvent::ToolCall {
            id: id.to_string(),
            name: name.to_string(),
            input,
        });
    }

    /// A helper's event (item 1183): a row of the chat's own starts a new
    /// block, as any call does.
    fn helper_event(&mut self, event: TurnEvent, sink: &mut Sink<'_, '_>) {
        if matches!(event, TurnEvent::ToolCall { .. }) {
            self.text_open = false;
            self.text_item = None;
            self.thinking_open = false;
        }
        sink.emit(event);
    }

    /// One notification; `Some` when it ends the turn.
    fn notification(
        &mut self,
        method: &str,
        params: &Value,
        sink: &mut Sink<'_, '_>,
    ) -> Option<Finished> {
        // A helper's thread (item 1183): never the chat's own reply.
        if let Some(thread) = self.helpers.other_thread(params) {
            let thread = thread.to_string();
            for e in self.helpers.notification(&thread, method, params) {
                self.helper_event(e, sink);
            }
            return None;
        }
        let item_id = || {
            params
                .get("itemId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let delta = || params.get("delta").and_then(Value::as_str).unwrap_or("");
        match method {
            "turn/started" => {
                if let Some(id) = params.pointer("/turn/id").and_then(Value::as_str) {
                    self.turn_id.get_or_insert_with(|| id.to_string());
                }
            }
            "turn/completed" => {
                let turn = params.get("turn").unwrap_or(&Value::Null);
                let id = turn.get("id").and_then(Value::as_str);
                // Another turn's end (none is expected) is not this one's.
                if let (Some(ours), Some(theirs)) = (self.turn_id.as_deref(), id)
                    && ours != theirs
                {
                    return None;
                }
                return Some(Finished {
                    status: turn
                        .get("status")
                        .and_then(Value::as_str)
                        .unwrap_or("completed")
                        .to_string(),
                    error: turn.get("error").filter(|e| !e.is_null()).cloned(),
                });
            }
            "item/agentMessage/delta" => self.text(&item_id(), delta(), sink),
            "item/reasoning/summaryTextDelta" => self.thinking(&item_id(), delta(), sink),
            "item/reasoning/summaryPartAdded" => {
                if self.thinking_open {
                    self.thinking(&item_id(), "\n\n", sink);
                }
            }
            "item/started" => {
                let item = params.get("item").unwrap_or(&Value::Null);
                self.read_steer(item, sink);
                if item.get("type").and_then(Value::as_str) == Some("collabAgentToolCall") {
                    let main = self.helpers.main().to_string();
                    for e in self.helpers.collab(&main, item, false) {
                        self.helper_event(e, sink);
                    }
                    return None;
                }
                let id = item.get("id").and_then(Value::as_str).unwrap_or("");
                if let Some(name) = translate::tool_name(item)
                    && !id.is_empty()
                    && !self.open.contains_key(id)
                {
                    self.announce(id, &name, translate::tool_input(item), sink);
                }
            }
            "item/completed" => self.completed(params.get("item").unwrap_or(&Value::Null), sink),
            "item/commandExecution/outputDelta" => self.tail(&item_id(), delta(), sink),
            "thread/tokenUsage/updated" => {
                let (usage, window) = translate::usage_of(params);
                if window.is_some() {
                    self.window = window;
                }
                if let Some(usage) = usage {
                    self.usage = fold(self.usage, usage);
                    sink.emit(TurnEvent::Usage { usage });
                }
            }
            "error" => {
                if let Some(e) = params.get("error").filter(|e| !e.is_null()) {
                    self.last_error = Some(e.clone());
                }
            }
            "account/rateLimits/updated" => {
                if let Some(at) = translate::reset_time(params) {
                    self.resets_at = Some(at);
                }
            }
            "thread/compacted" => self.compacted_now(sink),
            "warning" => {
                if let Some(m) = params.get("message").and_then(Value::as_str) {
                    self.notice(&format!("Codex: {m}"));
                }
            }
            "model/rerouted" => {
                if let Some(to) = params.get("toModel").and_then(Value::as_str) {
                    self.notice(&format!(
                        "Codex answered on {to} instead of the model picked."
                    ));
                }
            }
            _ => {}
        }
        None
    }

    /// Codex compacted the thread in the middle of this reply (either
    /// signal, once): the log's line goes in now, where it happened (1121
    /// review finding 10), not after the reply.
    fn compacted_now(&mut self, sink: &mut Sink<'_, '_>) {
        if self.compacted {
            return;
        }
        self.compacted = true;
        sink.rec.compaction(super::compact::NO_SUMMARY);
    }

    /// Codex put a steer into the thread: the model reads it here, so the
    /// log closes the reply so far and writes his message (the order the
    /// model saw, as for a Claude Code turn). Its own turn's message, and a
    /// steer already logged by its `item/started`, match nothing.
    fn read_steer(&mut self, item: &Value, sink: &mut Sink<'_, '_>) {
        if let Some(at) = self.steered.iter().position(|t| t.is(item)) {
            let taken = self.steered.remove(at);
            self.text_open = false;
            self.text_item = None;
            self.thinking_open = false;
            sink.rec.push(&taken.event);
        }
    }

    fn completed(&mut self, item: &Value, sink: &mut Sink<'_, '_>) {
        self.read_steer(item, sink);
        if item.get("type").and_then(Value::as_str) == Some("collabAgentToolCall") {
            let main = self.helpers.main().to_string();
            for e in self.helpers.collab(&main, item, true) {
                self.helper_event(e, sink);
            }
            return;
        }
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        if let Some(name) = translate::tool_name(item) {
            if id.is_empty() {
                return;
            }
            // An item that arrives whole (a web search) is announced now.
            if !self.open.contains_key(id) {
                self.announce(id, &name, translate::tool_input(item), sink);
            }
            self.open.remove(id);
            self.inputs.remove(id);
            self.tails.remove(id);
            if self.declined.remove(id) {
                return;
            }
            let (content, is_error) = translate::tool_result(item);
            sink.emit(TurnEvent::ToolResult {
                tool_use_id: id.to_string(),
                name,
                content,
                is_error,
            });
            return;
        }
        match item.get("type").and_then(Value::as_str) {
            // The completed item is the authority: text that never streamed
            // arrives here whole.
            Some("agentMessage") if !self.streamed.contains(id) => {
                let said = item.get("text").and_then(Value::as_str).unwrap_or("");
                self.text(id, said, sink);
            }
            Some("reasoning") if !self.streamed.contains(id) => {
                let summary = translate::reasoning_summary(item);
                self.thinking(id, &summary, sink);
            }
            Some("contextCompaction") => self.compacted_now(sink),
            _ => {}
        }
    }

    /// A running command's last lines, at most a few times a second. Live
    /// only: the log keeps the finished item's output.
    fn tail(&mut self, id: &str, delta: &str, sink: &mut Sink<'_, '_>) {
        if id.is_empty() || delta.is_empty() {
            return;
        }
        let now = Instant::now();
        let fresh = !self.tails.contains_key(id);
        let (text, sent) = self
            .tails
            .entry(id.to_string())
            .or_insert_with(|| (String::new(), now));
        text.push_str(delta);
        // Only the end matters; keep the buffer small.
        if text.len() > 16 * 1024 {
            let mut cut = text.len() - 8 * 1024;
            while !text.is_char_boundary(cut) {
                cut += 1;
            }
            text.drain(..cut);
        }
        if !fresh && now.duration_since(*sent) < TAIL_EVERY {
            return;
        }
        *sent = now;
        let mut lines: Vec<String> = text
            .lines()
            .rev()
            .filter(|l| !l.trim().is_empty())
            .take(TAIL_LINES)
            .map(String::from)
            .collect();
        lines.reverse();
        (sink.on_event)(TurnEvent::ToolOutput {
            tool_use_id: id.to_string(),
            lines,
        });
    }
}

/// The turn's usage so far: the newest request's prompt side (each request
/// carries the whole context), the output added up.
fn fold(acc: Usage, next: Usage) -> Usage {
    let sum = |a: Option<u64>, b: Option<u64>| match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    };
    Usage {
        input_tokens: next.input_tokens,
        cache_read_tokens: next.cache_read_tokens,
        output_tokens: acc.output_tokens + next.output_tokens,
        reasoning_tokens: sum(acc.reasoning_tokens, next.reasoning_tokens),
        ..Usage::default()
    }
}

/// The thread, the turn and its stream. Returns whether the server is gone
/// (exited, or killed after a Stop it did not honour).
#[allow(clippy::too_many_arguments)]
pub(super) async fn turn(
    client: &mut Client,
    loaded: &mut Option<String>,
    spec: &CodexSpec,
    session: &mut Session,
    input: &[Value],
    cancel: &CancellationToken,
    approver: &dyn Approver,
    on_event: &mut (dyn FnMut(TurnEvent) + Send),
    out: &mut CodexOutcome,
    steers: &mut super::steer::Receiver,
) -> bool {
    let cwd = spec.workspace.to_string_lossy().into_owned();

    // Item 1121: the thread follows the log — after a rewind, an undone
    // compaction or in a forked chat, the thread is forked where the log's
    // newest live mark stands and the chat carries on in the fork.
    let before_sync = loaded.clone();
    let fell_back = match super::thread_sync::follow_log(client, loaded, spec, session).await {
        Ok(fell_back) => fell_back,
        Err(e) => {
            let gone = e == ClientError::Closed;
            if says_signed_out(&e) {
                unanswered(session, spec, out, status::SIGNED_OUT, true);
            } else {
                let why = format!("Codex could not go back to where this chat stands: {e}");
                unanswered(session, spec, out, &why, false);
            }
            return gone;
        }
    };

    // The thread: the one the log names, resumed when this process has not
    // loaded it (a new process after a restart or a crash); else a new one,
    // its id written down before the turn starts.
    // Item 1323b: a thread opened in this call starts its MCP servers anew —
    // here, or by `follow_log` (a fork, or a resume where the log stands).
    let mut opened = *loaded != before_sync;
    let resumable = match thread_of(session) {
        Some(id) if loaded.as_deref() == Some(id.as_str()) => Some(id),
        Some(id) => {
            let resumed = client
                .request_within(
                    "thread/resume",
                    json!({
                        "threadId": id,
                        "excludeTurns": true,
                        "config": thread_config(spec),
                    }),
                    START_LIMIT,
                )
                .await;
            match resumed {
                Ok(_) => {
                    *loaded = Some(id.clone());
                    opened = true;
                    Some(id)
                }
                // A thread that never ran a turn was never written to disk
                // (the real server, 0.173.0: "no rollout found for thread
                // id …"): there is nothing to lose, so a new one is started.
                Err(e) if never_written(&e) => None,
                Err(e) => {
                    let gone = e == ClientError::Closed;
                    if says_signed_out(&e) {
                        unanswered(session, spec, out, status::SIGNED_OUT, true);
                    } else {
                        let why = format!("Codex could not resume this chat's thread: {e}");
                        unanswered(session, spec, out, &why, false);
                    }
                    return gone;
                }
            }
        }
        None => None,
    };
    let thread_id = match resumable {
        Some(id) => id,
        None => {
            let mut params = json!({
                "cwd": cwd,
                "approvalPolicy": spec.approval_policy(),
                "sandbox": "workspace-write",
                "config": thread_config(spec),
            });
            if let Some(model) = &spec.model {
                params["model"] = json!(model);
            }
            let started = client
                .request_within("thread/start", params, START_LIMIT)
                .await;
            let id = match &started {
                Ok(v) => v
                    .pointer("/thread/id")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .ok_or_else(|| "Codex started a thread without naming it".to_string()),
                Err(e) if says_signed_out(e) => Err(String::new()),
                Err(e) => Err(format!("Codex could not start a thread: {e}")),
            };
            match id {
                Ok(id) => {
                    if out.model.is_none() {
                        out.model = started
                            .as_ref()
                            .ok()
                            .and_then(|v| v.get("model"))
                            .and_then(Value::as_str)
                            .map(String::from);
                    }
                    session.record_agent_session(AGENT, id.clone());
                    *loaded = Some(id.clone());
                    opened = true;
                    id
                }
                Err(why) => {
                    if why.is_empty() {
                        unanswered(session, spec, out, status::SIGNED_OUT, true);
                    } else {
                        unanswered(session, spec, out, &why, false);
                    }
                    return started == Err(ClientError::Closed);
                }
            }
        }
    };

    if opened {
        await_own_servers(client, spec).await;
    }

    // The turn. The model, the effort and the approval switch ride on each
    // one, so a change on the rail needs no new thread.
    let mut params = json!({
        "threadId": thread_id,
        "input": input,
        "cwd": cwd,
        "approvalPolicy": spec.approval_policy(),
    });
    if let Some(sandbox) = spec.sandbox_policy() {
        params["sandboxPolicy"] = sandbox;
    }
    if let Some(model) = &spec.model {
        params["model"] = json!(model);
    }
    if let Some(effort) = &spec.effort {
        params["effort"] = json!(effort);
    }
    let started = match client
        .request_within("turn/start", params, START_LIMIT)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            let gone = e == ClientError::Closed;
            if says_signed_out(&e) {
                unanswered(session, spec, out, status::SIGNED_OUT, true);
            } else {
                let why = format!("Codex could not start the turn: {e}");
                unanswered(session, spec, out, &why, false);
            }
            return gone;
        }
    };

    // Item 1305: this chat's rule files, for its approval cards.
    let rules = crate::agent::engine_rules::places(session.log_path());
    // Item 1121: which thread and turn this is, in the log before the reply.
    if let Some(id) = started.pointer("/turn/id").and_then(Value::as_str) {
        super::thread_sync::record_turn(session, &thread_id, id);
    }

    let model = label(spec, out.model.as_deref());
    let mut rec = Recorder::new(&mut *session, model.clone());
    // Codex's cache is not Nightloom's to time (no keep-warm, no cache chip).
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
        turn_id: started
            .pointer("/turn/id")
            .and_then(Value::as_str)
            .map(String::from),
        helpers: super::helpers::Helpers::new(&thread_id),
        rules,
        always: client.always.clone(),
        scope: thread_id.clone(),
        ..Stream::default()
    };
    if let Some(note) = &fell_back {
        st.notice(note);
    }

    let mut interrupted_at: Option<tokio::time::Instant> = None;
    let mut gone = false;
    let finished: Option<Finished> = loop {
        let grace = interrupted_at.unwrap_or_else(tokio::time::Instant::now) + INTERRUPT_GRACE;
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled(), if interrupted_at.is_none() => {
                interrupted_at = Some(tokio::time::Instant::now());
                let mut stop = json!({ "threadId": thread_id });
                if let Some(id) = &st.turn_id {
                    stop["turnId"] = json!(id);
                }
                // Its answer is `{}`; the turn's own end follows as
                // `turn/completed` with `interrupted`.
                let _ = client.request_within("turn/interrupt", stop, INTERRUPT_ANSWER).await;
                continue;
            }
            _ = tokio::time::sleep_until(grace), if interrupted_at.is_some() => {
                // It did not stop: the process goes, and the next turn
                // starts one and resumes the thread.
                gone = true;
                break None;
            }
            Some(steer) = steers.recv() => {
                // Send-now (item 1121): his message into the running turn.
                let turn_id = st.turn_id.clone();
                // The window shows it now; the log waits for Codex to put
                // it into the thread (`Stream::steered`).
                if let Some(taken) =
                    super::steer::deliver(client, &thread_id, turn_id.as_deref(), steer).await
                {
                    (sink.on_event)(taken.event.clone());
                    st.steered.push(taken);
                }
                continue;
            }
            _ = tails_tick.tick(), if sink.tails.active() => {
                sink.tail_steps(false);
                continue;
            }
            next = client.next() => next,
        };
        match next {
            None => {
                gone = true;
                break None;
            }
            Some(Incoming::Notification { method, params }) => {
                if let Some(done) = st.notification(&method, &params, &mut sink) {
                    break Some(done);
                }
            }
            Some(Incoming::Request { id, method, params }) => {
                let answered = match method.as_str() {
                    "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                        let word =
                            ask(&method, &params, &mut st, &mut sink, approver, cancel).await;
                        client.respond(id, json!({ "decision": word })).await
                    }
                    "item/permissions/requestApproval" => {
                        st.notice(
                            "Codex asked for extra permissions. Nightloom cannot show that \
                             request yet, so none were granted.",
                        );
                        client.respond(id, json!({ "permissions": {} })).await
                    }
                    // An MCP tool call Codex asks about (measured 2026-12-11:
                    // `_meta.codex_approval_kind: "mcp_tool_call"`), item
                    // 1216 slice 2: his card, as for a command — declining
                    // it unasked failed every `ask_engine` in an asking chat.
                    "mcpServer/elicitation/request"
                        if params
                            .pointer("/_meta/codex_approval_kind")
                            .and_then(Value::as_str)
                            == Some("mcp_tool_call") =>
                    {
                        let browser = spec.ask_engine.as_ref().and_then(|a| a.browser.as_ref());
                        let reply =
                            mcp_approval(&params, &mut st, &mut sink, approver, cancel, browser)
                                .await;
                        client.respond(id, reply).await
                    }
                    "mcpServer/elicitation/request" => {
                        st.notice(
                            "A Codex MCP server asked for input. Nightloom cannot show that \
                             form yet, so it was declined.",
                        );
                        client
                            .respond(id, json!({ "action": "decline", "content": null }))
                            .await
                    }
                    // The model's question (item 1176): Claude Code's card,
                    // his answers back by question id.
                    "item/tool/requestUserInput" => {
                        let reply = question(&params, &mut st, &mut sink, approver, cancel).await;
                        client.respond(id, reply).await
                    }
                    _ => {
                        client
                            .respond_error(id, -32601, "this client does not support that request")
                            .await
                    }
                };
                if answered.is_err() {
                    gone = true;
                    break None;
                }
            }
        }
    };

    // How it ended, in the log's words.
    let stopped = interrupted_at.is_some();
    let mut failure: Option<(String, bool)> = None;
    // Item 1318: a reply its stream dropped part-way (the server gone, the
    // connection lost) is "cut off: <why>" as Claude Code's is (backlog
    // 332) — the chat's and the aside's footer note — not an error.
    let mid_reply = !stopped && sink.rec.said_anything();
    let mut cut: Option<String> = None;
    let reason = match &finished {
        _ if stopped => "stopped".to_string(),
        Some(f) if f.status == "interrupted" => "stopped".to_string(),
        Some(f) if f.status == "failed" => {
            let error = f
                .error
                .clone()
                .or_else(|| st.last_error.clone())
                .unwrap_or(Value::Null);
            let (message, kind) = translate::turn_error(&error);
            match kind {
                ErrorKind::Unauthorized => {
                    failure = Some((status::SIGNED_OUT.to_string(), true));
                    format!(
                        "{}{}",
                        nightloom_core::SIGNED_OUT_REASON,
                        status::SIGNED_OUT
                    )
                }
                ErrorKind::UsageLimit => {
                    let mut resets_at = st.resets_at;
                    if resets_at.is_none() {
                        resets_at = client
                            .request_within("account/rateLimits/read", json!({}), LIMITS_READ)
                            .await
                            .ok()
                            .and_then(|v| translate::reset_time(&v));
                    }
                    out.limit = Some(CodexLimit { resets_at });
                    failure = Some((message.clone(), false));
                    format!("error: {message}")
                }
                // Item 1320: the model's output cap ended it (Codex's
                // `response.incomplete`, `max_output_tokens`) — a cut-off
                // whenever it comes; before a word, the stand-in says why.
                ErrorKind::Other if translate::cap_cut(&error).is_some() => {
                    let why = translate::cap_cut(&error).unwrap_or_default();
                    let reason = format!("cut off: {why}");
                    cut = Some(why);
                    reason
                }
                ErrorKind::Other if mid_reply && translate::stream_cut(&error) => {
                    cut = Some(message.clone());
                    format!("cut off: {message}")
                }
                ErrorKind::Other => {
                    failure = Some((message.clone(), false));
                    format!("error: {message}")
                }
            }
        }
        Some(_) => "end_turn".to_string(),
        None => {
            let why = "Codex's app-server exited mid-reply. What arrived is kept; the next \
                       message restarts it and resumes this thread."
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
        st.notice(&format!("cut off — {why}"));
    }

    // An `ask_engine` row left open (Stop, a cut stream): its steps so far.
    sink.tail_steps(true);
    // A steer Codex took but never reported reading: his words are kept,
    // after the reply.
    for taken in std::mem::take(&mut st.steered) {
        sink.rec.push(&taken.event);
    }
    // Item 1121 wave 2 (c): a council's seat blocks and record, blocks of
    // the chair's reply, whichever way it ended (as `agent_turn` writes them).
    if let Some(tail) = out.council.take() {
        for block in tail.blocks() {
            sink.rec.push_block(block);
        }
    }
    let Sink { rec, .. } = sink;
    let wrote = rec.finish(Some(&reason));
    if !wrote {
        // Nothing under his message: say what happened there.
        match &failure {
            Some((why, true)) => crate::agent_turn::record_signed_out(session, model, why),
            Some((why, false)) => {
                crate::agent_turn::record_unanswered(session, model, Some(why));
            }
            None if reason == "stopped" => {
                crate::agent_turn::record_unanswered(session, model, None);
            }
            // Item 1318: cut off with nothing kept — the stand-in says why.
            None => {
                if let Some(why) = &cut {
                    crate::agent_turn::record_unanswered(session, model, Some(why));
                }
            }
        }
    }
    // Codex compacted mid-turn: its line was written when it happened
    // (`compacted_now`), before the rest of the reply.
    out.compacted = st.compacted;
    out.interrupted = reason == "stopped";
    out.is_error = failure.is_some();
    out.stop_reason = Some(reason);
    out.usage = st.usage;
    out.context_limit = st.window;
    out.notices = st.notices;
    gone
}

/// Put one approval request to him and return Codex's word for the answer:
/// `accept`, `acceptForSession`, `decline`, or `cancel` when the turn was
/// stopped while the card stood.
async fn ask(
    method: &str,
    params: &Value,
    st: &mut Stream,
    sink: &mut Sink<'_, '_>,
    approver: &dyn Approver,
    cancel: &CancellationToken,
) -> &'static str {
    let command = method == "item/commandExecution/requestApproval";
    let name = if command {
        translate::SHELL
    } else {
        translate::APPLY_PATCH
    };
    let item_id = params
        .get("itemId")
        .and_then(Value::as_str)
        .filter(|i| !i.is_empty())
        .map(String::from)
        .unwrap_or_else(|| format!("codex-approval-{}", uuid::Uuid::new_v4()));
    // The row's own input (the command, the changes), with why Codex asks.
    // A helper's row (item 1183) keeps its own input and stays under it.
    let helpers = st.helpers.owns_item(&item_id);
    let mut input = st
        .inputs
        .get(&item_id)
        .cloned()
        .or_else(|| st.helpers.item_input(&item_id))
        .unwrap_or_else(|| {
            if command {
                json!({ "command": translate::command_text(params.get("command")) })
            } else {
                json!({ "changes": [] })
            }
        });
    for (key, from) in [
        ("cwd", "cwd"),
        ("reason", "reason"),
        ("grant_root", "grantRoot"),
        ("network", "networkApprovalContext"),
    ] {
        if input.get(key).is_none()
            && let Some(v) = params.get(from).filter(|v| !v.is_null())
        {
            input[key] = v.clone();
        }
    }
    // A request for a row never announced still gets its row.
    if !st.open.contains_key(&item_id) && !helpers {
        st.announce(&item_id, name, input.clone(), sink);
    }
    let call = PendingCall {
        id: &item_id,
        name,
        input: &input,
        effect: Effect::Mutating,
    };
    // Item 1305: his approval rules first, as a Claude chat's hook reads
    // them — a block refuses without a card, an allow runs it unasked where
    // the card is his, an ask shows the card whatever "always" stood.
    use crate::agent::engine_rules::{self, Ruled};
    let calls = engine_rules::codex_calls(name, &input);
    let ruled = engine_rules::decide(&st.rules, &calls);
    // Item 1305b: his "always" is Nightloom's to keep, after the rules: a
    // block added later still refuses a command he once said "always" to.
    let keys = engine_rules::always_keys(&st.scope, &calls);
    let decision = match &ruled {
        Ruled::Block(why) => Some(Decision::Deny(why.clone())),
        Ruled::Allow if approver.follows_rules() => Some(Decision::Allow),
        Ruled::Card | Ruled::Allow if engine_rules::kept(&st.always, &keys) => {
            Some(Decision::Allow)
        }
        Ruled::Ask => tokio::select! {
            d = approver.approve_asked(&call) => Some(d),
            _ = cancel.cancelled() => None,
        },
        _ => tokio::select! {
            d = approver.approve(&call) => Some(d),
            _ = cancel.cancelled() => None,
        },
    };
    match decision {
        Some(Decision::Allow) => "accept",
        // An ask rule's call is never remembered for the session: the
        // next one must come to the card again.
        Some(Decision::AllowAlways) if ruled == Ruled::Ask => "accept",
        // Item 1305b: never Codex's `acceptForSession` — its session cache
        // would stop asking, and no later rule would reach the call. The
        // "always" is kept here instead, read after the rules.
        Some(Decision::AllowAlways) => {
            engine_rules::keep(&st.always, keys);
            "accept"
        }
        Some(Decision::Deny(reason)) if matches!(ruled, Ruled::Block(_)) => {
            (sink.on_event)(TurnEvent::ToolDenied {
                tool_use_id: item_id.clone(),
                name: name.to_string(),
                reason: reason.clone(),
            });
            // A rule refused it, not he: the model reads the rule's words.
            sink.rec.push(&TurnEvent::ToolResult {
                tool_use_id: item_id.clone(),
                name: name.to_string(),
                content: reason,
                is_error: true,
            });
            st.declined.insert(item_id);
            "decline"
        }
        Some(Decision::Deny(reason)) => {
            (sink.on_event)(TurnEvent::ToolDenied {
                tool_use_id: item_id.clone(),
                name: name.to_string(),
                reason: reason.clone(),
            });
            // The log needs a result for the call; the window got the denial.
            let mut content = "[declined: you refused this, so it did not run]".to_string();
            if !reason.trim().is_empty() {
                content.push_str("\nYou said: ");
                content.push_str(reason.trim());
            }
            sink.rec.push(&TurnEvent::ToolResult {
                tool_use_id: item_id.clone(),
                name: name.to_string(),
                content,
                is_error: true,
            });
            st.declined.insert(item_id);
            "decline"
        }
        None => "cancel",
    }
}

/// An MCP tool call Codex asks approval for (item 1216 slice 2): the row
/// it already announced (`item/started` comes first, measured), on his card;
/// his answer as the elicitation's `action`.
async fn mcp_approval(
    params: &Value,
    st: &mut Stream,
    sink: &mut Sink<'_, '_>,
    approver: &dyn Approver,
    cancel: &CancellationToken,
    browser: Option<&crate::agent::engine_browser::EngineBrowser>,
) -> Value {
    use crate::agent::engine_browser::{self as eb, Check};
    let meta = params.get("_meta").unwrap_or(&Value::Null);
    let server = params.get("serverName").and_then(Value::as_str);
    let tool = meta.get("tool_name").and_then(Value::as_str);
    // Item 1275: Nightloom's own read-only tools (his terminal tabs, read)
    // run unasked, as in a Claude chat; the call's row stays Codex's own.
    if crate::agent::ask_engine::is_own_read(server, tool) {
        return json!({ "action": "accept", "content": {} });
    }
    // Item 1323b: the chat's Playwright browser. What its rules settle
    // (the chat's switch, this reply's answer, his hold) — and every call
    // of an aside — goes to its gate, which runs it or refuses it in
    // Nightloom's words; anything else gets Playwright's own card, and his
    // answer is kept as a Claude chat's is, not by his approval rules.
    let browser = browser.filter(|_| eb::is_browser(server));
    if let Some(b) = browser
        && (b.side || eb::check(&b.ask_dir, tool.unwrap_or("")) != Check::Card)
    {
        return json!({ "action": "accept", "content": {} });
    }
    let args = meta
        .get("tool_params")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let item = json!({
        "type": "mcpToolCall",
        "server": server,
        "tool": tool,
        "arguments": args,
    });
    let name = translate::tool_name(&item).unwrap_or_else(|| "mcp".into());
    let input = translate::tool_input(&item);
    // The open row of this call: same name and input; else the one open row
    // of that name (the arguments Codex announced may be spelled apart from
    // `tool_params`); else a row of its own, closed below once decided, so
    // it never spins on (review of 0735e416, finding 5).
    let same_name: Vec<&String> = st
        .open
        .iter()
        .filter(|(_, n)| **n == name)
        .map(|(id, _)| id)
        .collect();
    let found = same_name
        .iter()
        .find(|id| st.inputs.get(**id) == Some(&input))
        .or_else(|| (same_name.len() == 1).then(|| &same_name[0]))
        .map(|id| (*id).clone());
    let own_row = found.is_none();
    let item_id = found.unwrap_or_else(|| {
        let id = format!("codex-approval-{}", uuid::Uuid::new_v4());
        st.announce(&id, &name, input.clone(), sink);
        id
    });
    let card_name = match browser {
        Some(_) => eb::card_name(tool.unwrap_or("")),
        None => name.clone(),
    };
    let card_input = match browser {
        Some(_) => args.clone(),
        None => input.clone(),
    };
    let call = PendingCall {
        id: &item_id,
        name: &card_name,
        input: &card_input,
        effect: Effect::Mutating,
    };
    // Item 1305: his approval rules first, as for a command.
    use crate::agent::engine_rules::{self, Ruled};
    let ruled = match browser {
        Some(_) => Ruled::Card,
        None => engine_rules::decide(&st.rules, &engine_rules::codex_calls(&name, &input)),
    };
    let decision = match ruled {
        _ if browser.is_some() => {
            let d = tokio::select! {
                d = approver.approve(&call) => Some(d),
                _ = cancel.cancelled() => None,
            };
            if let (Some(b), Some(d)) = (browser, &d) {
                eb::answered(&b.ask_dir, d);
            }
            d
        }
        Ruled::Block(why) => Some(Decision::Deny(why)),
        Ruled::Allow if approver.follows_rules() => Some(Decision::Allow),
        Ruled::Ask => tokio::select! {
            d = approver.approve_asked(&call) => Some(d),
            _ = cancel.cancelled() => None,
        },
        _ => tokio::select! {
            d = approver.approve(&call) => Some(d),
            _ = cancel.cancelled() => None,
        },
    };
    let action = match decision {
        Some(Decision::Allow) | Some(Decision::AllowAlways) => "accept",
        Some(Decision::Deny(reason)) => {
            (sink.on_event)(TurnEvent::ToolDenied {
                tool_use_id: item_id.clone(),
                name: name.clone(),
                reason,
            });
            "decline"
        }
        None => "cancel",
    };
    if own_row {
        st.open.remove(&item_id);
        st.inputs.remove(&item_id);
        let said = match action {
            "accept" => "Approved; the call runs.",
            "decline" => "Declined.",
            _ => "Stopped before it was approved.",
        };
        sink.emit(TurnEvent::ToolResult {
            tool_use_id: item_id,
            name,
            content: said.to_string(),
            is_error: action != "accept",
        });
    }
    json!({ "action": action, "content": if action == "accept" { json!({}) } else { Value::Null } })
}

/// The model's question (item 1176): its row, the card through
/// [`Approver::ask_user`], the answered row, and Codex's answer.
async fn question(
    params: &Value,
    st: &mut Stream,
    sink: &mut Sink<'_, '_>,
    approver: &dyn Approver,
    cancel: &CancellationToken,
) -> Value {
    let item_id = params
        .get("itemId")
        .and_then(Value::as_str)
        .filter(|i| !i.is_empty())
        .map(String::from)
        .unwrap_or_else(|| format!("codex-question-{}", uuid::Uuid::new_v4()));
    let (input, ids) = crate::question::from_codex(params);
    st.announce(
        &item_id,
        crate::question::QUESTION_TOOL,
        input.clone(),
        sink,
    );
    let call = PendingCall {
        id: &item_id,
        name: crate::question::QUESTION_TOOL,
        input: &input,
        effect: Effect::Mutating,
    };
    let got = tokio::select! {
        got = approver.ask_user(&call) => got,
        _ = cancel.cancelled() => Err("the reply was stopped before this was answered".to_string()),
    };
    st.open.remove(&item_id);
    st.inputs.remove(&item_id);
    let (content, is_error) = crate::question::row_result(&got);
    sink.emit(TurnEvent::ToolResult {
        tool_use_id: item_id,
        name: crate::question::QUESTION_TOOL.to_string(),
        content,
        is_error,
    });
    // His message in place of an answer (item 1178): reported after the
    // row's result, so his queued row leaves and the log keeps it.
    if let Some(e) = crate::question::delivered(&got) {
        sink.emit(e);
    }
    crate::question::to_codex(&ids, &got)
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::testkit::Fake;
    use super::*;
    use nightloom_core::ContentBlock;

    /// Answers every prompt the same way and keeps what it was asked.
    struct Scripted {
        answer: Decision,
        asked: Mutex<Vec<(String, String, Value, Effect)>>,
    }

    impl Scripted {
        fn new(answer: Decision) -> Self {
            Self {
                answer,
                asked: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait::async_trait]
    impl Approver for Scripted {
        async fn approve(&self, call: &PendingCall<'_>) -> Decision {
            self.asked.lock().unwrap().push((
                call.id.to_string(),
                call.name.to_string(),
                call.input.clone(),
                call.effect,
            ));
            self.answer.clone()
        }
    }

    fn spec(fake: &Fake, approval: bool) -> CodexSpec {
        CodexSpec {
            read_only: None,
            binary: fake.binary.display().to_string(),
            model: Some("gpt-fake-large".into()),
            effort: Some("high".into()),
            workspace: fake.dir.clone(),
            approval,
            auto_compact: true,
            ask_engine: None,
        }
    }

    /// One turn, with a limit so a hung fake fails the test instead of the run.
    async fn run(
        engine: &CodexEngine,
        session: &mut Session,
        text: &str,
        cancel: &CancellationToken,
        approver: &dyn Approver,
    ) -> (CodexOutcome, Vec<TurnEvent>) {
        let mut events = Vec::new();
        let mut on_event = |e: TurnEvent| events.push(e);
        let out = tokio::time::timeout(
            Duration::from_secs(60),
            engine.run_turn(session, text, cancel, approver, &mut on_event),
        )
        .await
        .expect("the turn ended")
        .expect("the turn may run in this chat");
        (out, events)
    }

    fn allow() -> Scripted {
        Scripted::new(Decision::Allow)
    }

    fn text_of(events: &[TurnEvent]) -> String {
        events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// The log's replies: each assistant message's blocks and stop reason.
    fn replies(session: &Session) -> Vec<(Vec<ContentBlock>, Option<String>)> {
        session
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::AssistantMessage {
                    blocks,
                    stop_reason,
                    ..
                } => Some((blocks.clone(), stop_reason.clone())),
                _ => None,
            })
            .collect()
    }

    fn results(session: &Session) -> Vec<(String, String, bool)> {
        session
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::ToolResult {
                    name,
                    content,
                    is_error,
                    ..
                } => Some((name.clone(), content.clone(), *is_error)),
                _ => None,
            })
            .collect()
    }

    /// His first message in the log.
    fn first_message(session: &Session) -> Option<String> {
        session.events().iter().find_map(|e| match e {
            SessionEvent::UserMessage { text, .. } => Some(text.clone()),
            _ => None,
        })
    }

    fn said(session: &Session) -> String {
        replies(session)
            .iter()
            .flat_map(|(blocks, _)| blocks.iter())
            .filter_map(|b| match b {
                ContentBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    #[tokio::test]
    async fn streamed_text_arrives_as_deltas_and_is_recorded() {
        let fake = Fake::new("plain");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (out, events) = run(&engine, &mut session, "hello", &cancel, &allow()).await;

        let deltas: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(deltas, ["Hello", " from", " Codex."]);
        assert!(events.iter().any(
            |e| matches!(e, TurnEvent::ThinkingDelta { text } if text == "Thinking it over.")
        ));
        assert!(!out.is_error && !out.interrupted);
        assert_eq!(out.stop_reason.as_deref(), Some("end_turn"));
        assert_eq!(
            (out.usage.input_tokens, out.usage.output_tokens),
            (1200, 30)
        );
        assert_eq!(out.usage.cache_read_tokens, Some(1000));
        // The window Codex reported for the largest one asked: the fake's
        // maximum, 400,000, at 95%.
        assert_eq!(out.context_limit, Some(380_000));
        assert_eq!(out.model.as_deref(), Some("gpt-fake-large"));
        assert_eq!(out.limit, None);

        // The log: his message, the thread id, the reply in the ordinary shape.
        let thread = thread_of(&session).expect("the thread id is recorded");
        assert!(is_codex_chat(&session));
        assert_eq!(first_message(&session).as_deref(), Some("hello"));
        let logged = replies(&session);
        assert_eq!(logged.len(), 1);
        assert!(matches!(
            logged[0].0.as_slice(),
            [ContentBlock::Thinking { text: t, .. }, ContentBlock::Text { text }]
                if t == "Thinking it over." && text == "Hello from Codex."
        ));
        assert_eq!(logged[0].1.as_deref(), Some("end_turn"));
        // No cache lifetime is claimed for Codex.
        assert!(session.events().iter().any(|e| matches!(
            e,
            SessionEvent::AssistantMessage { model, cache_ttl: None, usage, .. }
                if model == "gpt-fake-large" && usage.input_tokens == 1200
        )));

        // What the server was asked: no approvals, the workspace sandbox.
        let start = &fake.requests("thread/start")[0]["params"];
        assert_eq!(start["approvalPolicy"], "never");
        assert_eq!(start["sandbox"], "workspace-write");
        assert_eq!(start["model"], "gpt-fake-large");
        assert_eq!(start["cwd"], fake.dir.to_str().unwrap());
        let turn = &fake.requests("turn/start")[0]["params"];
        assert_eq!(turn["threadId"], thread.as_str());
        assert_eq!(turn["input"], json!([{"type": "text", "text": "hello"}]));
        assert_eq!(turn["effort"], "high");
        assert_eq!(turn["approvalPolicy"], "never");

        // A second turn: the same process and thread, nothing resumed.
        let (out, _) = run(&engine, &mut session, "again", &cancel, &allow()).await;
        assert!(!out.is_error);
        assert_eq!(fake.processes(), 1);
        assert_eq!(fake.requests("thread/start").len(), 1);
        assert!(fake.requests("thread/resume").is_empty());
        assert_eq!(
            fake.requests("turn/start")[1]["params"]["threadId"],
            thread.as_str()
        );
        assert_eq!(replies(&session).len(), 2);
    }

    /// Item 1177: a scheduled job's hold rides on each turn — read-only
    /// (web on) before he approves, asking before all but a safe read
    /// (`untrusted`, item 1177g); the
    /// workspace sandbox after, never asking — whatever the rail's
    /// approval switch says.
    #[tokio::test]
    async fn a_held_jobs_turn_asks_codex_for_the_read_only_sandbox() {
        let fake = Fake::new("plain");
        let mut sp = spec(&fake, false);
        sp.read_only = Some(true);
        let engine = CodexEngine::new(sp.clone());
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "check", &cancel, &allow()).await;
        assert!(!out.is_error);
        let turn = &fake.requests("turn/start")[0]["params"];
        assert_eq!(turn["approvalPolicy"], "untrusted");
        assert_eq!(
            turn["sandboxPolicy"],
            json!({"type": "readOnly", "networkAccess": true})
        );
        sp.read_only = Some(false);
        engine.set_spec(sp.clone());
        let (out, _) = run(&engine, &mut session, "again", &cancel, &allow()).await;
        assert!(!out.is_error);
        let turn = &fake.requests("turn/start")[1]["params"];
        assert_eq!(turn["sandboxPolicy"]["type"], "workspaceWrite");
        assert_eq!(turn["approvalPolicy"], "never");
        // A chat he drives: no sandbox override, his approval switch.
        sp.read_only = None;
        sp.approval = true;
        engine.set_spec(sp);
        let (_, _) = run(&engine, &mut session, "third", &cancel, &allow()).await;
        let turn = &fake.requests("turn/start")[2]["params"];
        assert!(turn.get("sandboxPolicy").is_none());
        assert_eq!(turn["approvalPolicy"], "on-request");
    }

    /// Item 1177g: a held job's command is refused by the job's approver in
    /// the Chat policy's words, Codex is told no, and the job reads the
    /// refusal back from the log — the card then asks him, as on Claude.
    #[tokio::test]
    async fn a_held_jobs_command_is_refused_on_the_record_so_the_card_asks() {
        let fake = Fake::new("approval");
        let mut sp = spec(&fake, false);
        sp.read_only = Some(true);
        let engine = CodexEngine::new(sp);
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let inner = allow();
        let held = crate::jobs::HeldApprover(&inner);
        let (out, _) = run(&engine, &mut session, "make it", &cancel, &held).await;
        assert!(!out.is_error);
        assert!(fake.calls().iter().any(|c| c["decision"] == "decline"));
        assert!(inner.asked.lock().unwrap().is_empty());
        let events: Vec<Value> = session
            .events()
            .iter()
            .filter_map(|e| serde_json::to_value(e).ok())
            .collect();
        assert_eq!(
            crate::jobs::refused_in(&events, "make it"),
            vec!["run commands"]
        );
    }

    #[tokio::test]
    async fn an_accepted_command_runs_and_always_is_for_the_session() {
        for (answer, word) in [
            (Decision::Allow, "accept"),
            // Item 1305b: "always" is kept by Nightloom, so Codex is told
            // `accept` — never its session-wide `acceptForSession`.
            (Decision::AllowAlways, "accept"),
        ] {
            let fake = Fake::new("approval");
            let engine = CodexEngine::new(spec(&fake, true));
            let mut session = Session::new();
            let approver = Scripted::new(answer);
            let cancel = CancellationToken::new();
            let (out, events) = run(&engine, &mut session, "make it", &cancel, &approver).await;
            assert!(!out.is_error, "{:?}", out.stop_reason);

            let asked = approver.asked.lock().unwrap().clone();
            assert_eq!(asked.len(), 1);
            let (id, name, input, effect) = &asked[0];
            assert_eq!((id.as_str(), name.as_str()), ("cmd_1", "shell"));
            assert_eq!(input["command"], "touch made-by-codex.txt");
            assert_eq!(input["reason"], "writes a file");
            assert_eq!(*effect, Effect::Mutating);
            assert!(fake.calls().iter().any(|c| c["decision"] == word), "{word}");
            assert_eq!(
                fake.requests("thread/start")[0]["params"]["approvalPolicy"],
                "on-request"
            );
            assert_eq!(
                fake.requests("turn/start")[0]["params"]["approvalPolicy"],
                "on-request"
            );

            // The row, its live output, its result; then the reply.
            assert!(events.iter().any(|e| matches!(
                e,
                TurnEvent::ToolCall { id, name, input }
                    if id == "cmd_1" && name == "shell" && input["command"] == "touch made-by-codex.txt"
            )));
            assert!(events.iter().any(|e| matches!(
                e,
                TurnEvent::ToolOutput { tool_use_id, lines } if tool_use_id == "cmd_1" && lines == &["ran"]
            )));
            assert!(events.iter().any(|e| matches!(
                e,
                TurnEvent::ToolResult { tool_use_id, content, is_error: false, .. }
                    if tool_use_id == "cmd_1" && content == "ran\n"
            )));
            assert_eq!(text_of(&events), "Done.");
            assert_eq!(
                results(&session),
                [("shell".to_string(), "ran\n".to_string(), false)]
            );
            let logged = replies(&session);
            assert!(matches!(
                logged[0].0.as_slice(),
                [ContentBlock::ToolUse { id, name, .. }] if id == "cmd_1" && name == "shell"
            ));
            assert_eq!(logged[0].1.as_deref(), Some("tool_use"));
            assert_eq!(said(&session), "Done.");
        }
    }

    /// A logged chat with these rules in its own rule file (item 1305).
    fn ruled_session(fake: &Fake, rules: &[(&str, &str, &str)]) -> Session {
        let session = Session::with_log(fake.dir.join("sessions")).unwrap();
        let places = crate::approval_rules::Places {
            all: None,
            chat: Some(crate::approval_rules::ask_dir_of_log(session.log_path().unwrap()).unwrap()),
        };
        for (action, tool, text) in rules {
            crate::approval_rules::edit(
                &places,
                crate::approval_rules::Edit::Add {
                    scope: "chat".into(),
                    action: (*action).into(),
                    tool: (*tool).into(),
                    text: (*text).into(),
                },
            )
            .unwrap();
        }
        session
    }

    /// His card, which an allow rule may answer for (item 1305).
    struct Card(Scripted);

    #[async_trait::async_trait]
    impl Approver for Card {
        async fn approve(&self, call: &PendingCall<'_>) -> Decision {
            self.0.approve(call).await
        }
        fn follows_rules(&self) -> bool {
            true
        }
    }

    /// Item 1305: a block rule refuses a ChatGPT chat's command without a
    /// card, and the model reads the rule's words — before, the card went
    /// up (and an allow ran it) whatever the rule said.
    #[tokio::test]
    async fn a_block_rule_refuses_a_codex_command_without_a_card() {
        let fake = Fake::new("approval");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = ruled_session(&fake, &[("block", "Bash", "touch")]);
        let approver = allow();
        let cancel = CancellationToken::new();
        let (out, events) = run(&engine, &mut session, "make it", &cancel, &approver).await;
        assert!(!out.is_error);
        assert!(approver.asked.lock().unwrap().is_empty(), "no card");
        assert!(fake.calls().iter().any(|c| c["decision"] == "decline"));
        assert!(!fake.dir.join("made-by-codex.txt").exists());
        assert!(events.iter().any(|e| matches!(
            e,
            TurnEvent::ToolDenied { name, reason, .. }
                if name == "shell" && reason.contains("A rule the user set blocks this call (Bash \"touch\")")
        )));
        let logged = results(&session);
        assert_eq!(logged.len(), 1);
        assert!(logged[0].2 && logged[0].1.contains("A rule the user set blocks"));
    }

    /// Item 1305: an allow rule runs it unasked on his card; an ask rule
    /// shows the card and his "always" is taken as once; a policy that is
    /// not his card (a job's hold) is still asked under an allow rule.
    #[tokio::test]
    async fn allow_and_ask_rules_answer_a_codex_card_as_in_a_claude_chat() {
        let fake = Fake::new("approval");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = ruled_session(&fake, &[("allow", "Bash", "touch")]);
        let card = Card(allow());
        let cancel = CancellationToken::new();
        run(&engine, &mut session, "make it", &cancel, &card).await;
        assert!(card.0.asked.lock().unwrap().is_empty(), "allowed unasked");
        assert!(fake.calls().iter().any(|c| c["decision"] == "accept"));

        let fake = Fake::new("approval");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = ruled_session(&fake, &[("allow", "Bash", "touch")]);
        let held = allow();
        run(&engine, &mut session, "make it", &cancel, &held).await;
        assert_eq!(held.asked.lock().unwrap().len(), 1, "not his card: asked");

        let fake = Fake::new("approval");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = ruled_session(&fake, &[("ask", "Bash", "touch")]);
        let card = Card(Scripted::new(Decision::AllowAlways));
        run(&engine, &mut session, "make it", &cancel, &card).await;
        assert_eq!(card.0.asked.lock().unwrap().len(), 1);
        assert!(fake.calls().iter().any(|c| c["decision"] == "accept"));
        assert!(
            !fake
                .calls()
                .iter()
                .any(|c| c["decision"] == "acceptForSession")
        );
    }

    /// Item 1305b: an "always" is kept by Nightloom, never handed to Codex
    /// as `acceptForSession` — so the same command later runs without a
    /// card, yet a block rule added since still refuses it. Before, Codex
    /// kept the "always" and asked no more, and no rule reached the call.
    #[tokio::test]
    async fn always_is_kept_by_nightloom_so_a_later_block_rule_still_refuses() {
        let fake = Fake::new("approval");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = ruled_session(&fake, &[]);
        let cancel = CancellationToken::new();
        let first = Scripted::new(Decision::AllowAlways);
        run(&engine, &mut session, "make it", &cancel, &first).await;
        assert_eq!(first.asked.lock().unwrap().len(), 1);
        assert!(
            !fake
                .calls()
                .iter()
                .any(|c| c["decision"] == "acceptForSession"),
            "never the CLI's session-wide always"
        );

        // The same command again: his "always" answers it, no card.
        let again = Scripted::new(Decision::Deny("should not be asked".into()));
        run(&engine, &mut session, "make it", &cancel, &again).await;
        assert!(again.asked.lock().unwrap().is_empty(), "kept always");
        let accepts = fake
            .calls()
            .iter()
            .filter(|c| c["decision"] == "accept")
            .count();
        assert_eq!(accepts, 2);

        // A block rule added since: refused, whatever "always" stood.
        let places = crate::approval_rules::Places {
            all: None,
            chat: Some(crate::approval_rules::ask_dir_of_log(session.log_path().unwrap()).unwrap()),
        };
        crate::approval_rules::edit(
            &places,
            crate::approval_rules::Edit::Add {
                scope: "chat".into(),
                action: "block".into(),
                tool: "Bash".into(),
                text: "touch".into(),
            },
        )
        .unwrap();
        let third = allow();
        let (_, events) = run(&engine, &mut session, "make it", &cancel, &third).await;
        assert!(third.asked.lock().unwrap().is_empty());
        assert!(fake.calls().iter().any(|c| c["decision"] == "decline"));
        assert!(events.iter().any(|e| matches!(
            e,
            TurnEvent::ToolDenied { reason, .. } if reason.contains("A rule the user set blocks")
        )));
    }

    #[tokio::test]
    async fn a_declined_command_does_not_run_and_codex_is_told() {
        let fake = Fake::new("approval");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = Session::new();
        let approver = Scripted::new(Decision::Deny("not now".into()));
        let cancel = CancellationToken::new();
        let (out, events) = run(&engine, &mut session, "make it", &cancel, &approver).await;
        assert!(!out.is_error);
        assert!(fake.calls().iter().any(|c| c["decision"] == "decline"));
        assert!(events.iter().any(|e| matches!(
            e,
            TurnEvent::ToolDenied { tool_use_id, name, reason }
                if tool_use_id == "cmd_1" && name == "shell" && reason == "not now"
        )));
        // A denial is not a result on the stream; the log pairs the call once.
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, TurnEvent::ToolResult { .. }))
        );
        let logged = results(&session);
        assert_eq!(logged.len(), 1);
        assert!(logged[0].2);
        assert!(logged[0].1.contains("did not run") && logged[0].1.contains("not now"));
        assert_eq!(said(&session), "Skipped: you declined it.");
    }

    #[tokio::test]
    async fn a_file_change_asks_with_its_changes() {
        let fake = Fake::new("patch");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = Session::new();
        let approver = allow();
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "edit it", &cancel, &approver).await;
        assert!(!out.is_error);
        let asked = approver.asked.lock().unwrap().clone();
        assert_eq!(
            (asked[0].0.as_str(), asked[0].1.as_str()),
            ("patch_1", "apply_patch")
        );
        assert_eq!(asked[0].2["changes"][0]["path"], "/tmp/a.txt");
        assert_eq!(asked[0].2["reason"], "adds a file");
        assert_eq!(
            results(&session),
            [(
                "apply_patch".to_string(),
                "[applied]\nadd /tmp/a.txt".to_string(),
                false
            )]
        );
    }

    #[tokio::test]
    async fn each_kind_of_tool_item_is_a_row_with_its_result() {
        let fake = Fake::new("tools");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let approver = allow();
        let cancel = CancellationToken::new();
        let (out, events) = run(&engine, &mut session, "do things", &cancel, &approver).await;
        assert!(!out.is_error);
        assert!(approver.asked.lock().unwrap().is_empty());
        let calls: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::ToolCall { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            calls,
            ["shell", "apply_patch", "mcp__docs__search", "web_search"]
        );
        assert_eq!(
            results(&session),
            [
                (
                    "shell".to_string(),
                    "a.txt\nb.txt\n[exit code 2]".to_string(),
                    true
                ),
                (
                    "apply_patch".to_string(),
                    "[applied]\nupdate /tmp/a.txt".to_string(),
                    false
                ),
                (
                    "mcp__docs__search".to_string(),
                    "found it".to_string(),
                    false
                ),
                ("web_search".to_string(), String::new(), false),
            ]
        );
        assert!(events.iter().any(|e| matches!(
            e,
            TurnEvent::ToolCall { name, input, .. }
                if name == "web_search" && input["query"] == "nightloom codex"
        )));
        // Two requests: the newest prompt, the outputs added up.
        assert_eq!(
            (out.usage.input_tokens, out.usage.output_tokens),
            (1500, 60)
        );
        assert_eq!(said(&session), "All four ran.");
    }

    #[tokio::test]
    async fn stop_interrupts_the_turn_and_keeps_what_arrived() {
        let fake = Fake::new("slow");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let mut events = Vec::new();
        let mut on_event = |e: TurnEvent| {
            // His Stop, at the first words.
            if matches!(e, TurnEvent::TextDelta { .. }) {
                stop.cancel();
            }
            events.push(e);
        };
        let out = tokio::time::timeout(
            Duration::from_secs(30),
            engine.run_turn(&mut session, "count", &cancel, &allow(), &mut on_event),
        )
        .await
        .expect("the stop ended the turn")
        .unwrap();
        assert!(out.interrupted && !out.is_error);
        assert_eq!(out.stop_reason.as_deref(), Some("stopped"));
        let interrupts = fake.requests("turn/interrupt");
        assert_eq!(interrupts.len(), 1);
        assert_eq!(interrupts[0]["params"]["turnId"], "turn_1");
        assert_eq!(
            interrupts[0]["params"]["threadId"],
            thread_of(&session).unwrap().as_str()
        );
        // Well short of the forty ticks; what came is in the log, marked.
        let got = text_of(&events);
        assert!(
            got.starts_with("tick 0 ") && !got.contains("tick 39"),
            "{got}"
        );
        let logged = replies(&session);
        assert_eq!(logged.last().unwrap().1.as_deref(), Some("stopped"));
        assert!(said(&session).starts_with("tick 0 "));

        // The server lives on: the next turn is the same process and thread.
        fake.set("plain");
        let fresh = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "and now", &fresh, &allow()).await;
        assert_eq!(out.stop_reason.as_deref(), Some("end_turn"));
        assert_eq!(fake.processes(), 1);
        assert!(fake.requests("thread/resume").is_empty());
    }

    #[tokio::test]
    async fn the_plans_limit_sets_limit_with_its_reset() {
        let fake = Fake::new("limit");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        assert!(out.is_error && !out.interrupted);
        assert_eq!(
            out.limit,
            Some(CodexLimit {
                resets_at: Some(1790000000)
            })
        );
        assert_eq!(
            out.stop_reason.as_deref(),
            Some("error: You've hit your usage limit. Try again later.")
        );
        // His message is answered in the log by the reason.
        assert_eq!(
            said(&session),
            "No reply: You've hit your usage limit. Try again later."
        );

        // No reset time to be had: the limit is still marked.
        fake.set("limit_noreset");
        let (out, _) = run(&engine, &mut session, "again", &cancel, &allow()).await;
        assert_eq!(out.limit, Some(CodexLimit { resets_at: None }));
    }

    #[tokio::test]
    async fn signed_out_reads_in_words_and_is_marked_for_sign_in() {
        let fake = Fake::new("unauthorized");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        assert!(out.is_error);
        assert_eq!(out.limit, None);
        let reason = out.stop_reason.unwrap();
        assert!(
            reason.starts_with(nightloom_core::SIGNED_OUT_REASON),
            "{reason}"
        );
        assert!(reason.contains("ChatGPT (Codex) is signed out"), "{reason}");
        assert!(reason.contains("Settings"), "{reason}");
        // The server's own words (which may name an account) are not kept.
        assert!(!reason.contains("401"));
        assert!(said(&session).contains("signed out"));
        assert_eq!(replies(&session)[0].1.as_deref(), Some(reason.as_str()));
    }

    #[tokio::test]
    async fn the_real_signed_out_failure_is_marked_for_sign_in() {
        // As the real server (0.173.0) ends a signed-out turn: retries on
        // 401, then `httpConnectionFailed` with status 401.
        let fake = Fake::new("signed_out");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        assert!(out.is_error);
        let reason = out.stop_reason.unwrap();
        assert!(
            reason.starts_with(nightloom_core::SIGNED_OUT_REASON),
            "{reason}"
        );
        assert!(!reason.contains("401"), "{reason}");
    }

    #[tokio::test]
    async fn a_thread_that_never_ran_a_turn_is_started_again_not_resumed_forever() {
        let fake = Fake::new("plain");
        // A thread started, and the process gone before its first turn: the
        // real server never wrote it, and refuses to resume it.
        std::fs::write(fake.dir.join("unwritten"), "thr_never_written\n").unwrap();
        let mut session = Session::new();
        session.record_agent_session(AGENT, "thr_never_written");
        let engine = CodexEngine::new(spec(&fake, false));
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        assert!(!out.is_error, "{:?}", out.stop_reason);
        assert_eq!(fake.requests("thread/resume").len(), 1);
        assert_eq!(fake.requests("thread/start").len(), 1);
        let thread = thread_of(&session).expect("the new thread");
        assert_ne!(thread, "thr_never_written");
        assert_eq!(
            fake.requests("turn/start")[0]["params"]["threadId"],
            thread.as_str()
        );
        assert_eq!(said(&session), "Hello from Codex.");
    }

    /// Item 1318: a stream that dropped part-way through a reply is cut
    /// off, as Claude Code's is (backlog 332): the words stay, the log's
    /// stop reason is `cut off: <why>` (the footer's "cut off · <why>",
    /// and the aside's `cut_off`), and it is not an error.
    #[tokio::test]
    async fn a_failed_turn_keeps_its_words_and_says_why() {
        let fake = Fake::new("failed");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        assert!(!out.is_error && !out.interrupted, "{:?}", out.stop_reason);
        assert_eq!(
            out.stop_reason.as_deref(),
            Some("cut off: stream disconnected before completion")
        );
        assert_eq!(said(&session), "Half a");
        assert_eq!(
            replies(&session).last().unwrap().1.as_deref(),
            Some("cut off: stream disconnected before completion")
        );
        assert!(out.notices.iter().any(|n| n.starts_with("cut off — ")));
    }

    /// Item 1320: a reply the model's output cap ended (`max_output_tokens`,
    /// as 0.173.0 words it) is cut off, its words kept; with no words yet,
    /// the stand-in says why.
    #[tokio::test]
    async fn an_output_capped_reply_says_cut_off() {
        let fake = Fake::new("capped");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        assert!(!out.is_error && !out.interrupted, "{:?}", out.stop_reason);
        let reason = out.stop_reason.unwrap();
        assert!(
            reason.starts_with("cut off: ") && reason.contains("max_output_tokens"),
            "{reason}"
        );
        assert_eq!(said(&session), "Half a");
        assert_eq!(
            replies(&session).last().unwrap().1.as_deref(),
            Some(reason.as_str())
        );
        assert!(out.notices.iter().any(|n| n.starts_with("cut off — ")));

        let fake = Fake::new("capped_empty");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let (out, _) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        assert!(!out.is_error, "{:?}", out.stop_reason);
        assert!(out.stop_reason.unwrap().starts_with("cut off: "));
        assert!(
            said(&session).starts_with(nightloom_core::NO_REPLY_PREFIX)
                && said(&session).contains("max_output_tokens"),
            "{}",
            said(&session)
        );
    }

    /// Item 1320: the server gone while a command runs — the call gets its
    /// supplied result, and the reply still ends "cut off", not `tool_use`.
    #[tokio::test]
    async fn a_reply_cut_during_a_command_still_says_cut_off() {
        let fake = Fake::new("die_in_tool");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        assert!(!out.is_error && !out.interrupted, "{:?}", out.stop_reason);
        let reason = out.stop_reason.unwrap();
        assert!(reason.starts_with("cut off: "), "{reason}");
        let logged = replies(&session);
        assert!(matches!(
            logged.last().unwrap().0.as_slice(),
            [ContentBlock::ToolUse { id, .. }] if id == "cmd_1"
        ));
        assert_eq!(logged.last().unwrap().1.as_deref(), Some(reason.as_str()));
        assert_eq!(results(&session).len(), 1, "the open call is closed");
    }

    /// Item 1318: a refusal after part of a reply (not a dropped stream)
    /// stays an error.
    #[tokio::test]
    async fn a_refusal_after_part_of_a_reply_is_still_an_error() {
        let fake = Fake::new("overflow");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        assert!(out.is_error);
        let reason = out.stop_reason.unwrap();
        assert!(
            reason.starts_with("error: Codex ran out of room"),
            "{reason}"
        );
        assert_eq!(said(&session), "Half a");
    }

    #[tokio::test]
    async fn a_server_killed_mid_reply_is_said_and_the_next_turn_resumes_the_thread() {
        let fake = Fake::new("die");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (out, events) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        // Item 1318: killed mid-reply is cut off, not an error.
        assert!(!out.is_error && !out.interrupted);
        let reason = out.stop_reason.unwrap();
        assert!(
            reason.starts_with("cut off: ") && reason.contains("exited mid-reply"),
            "{reason}"
        );
        assert_eq!(
            replies(&session).last().unwrap().1.as_deref(),
            Some(reason.as_str())
        );
        // What arrived stays, on the stream and in the log.
        assert_eq!(text_of(&events), "Half a reply");
        assert_eq!(said(&session), "Half a reply");
        let thread = thread_of(&session).expect("recorded before the turn started");

        fake.set("plain");
        let (out, _) = run(&engine, &mut session, "are you there", &cancel, &allow()).await;
        assert!(!out.is_error, "{:?}", out.stop_reason);
        assert_eq!(fake.processes(), 2);
        let resumed = fake.requests("thread/resume");
        assert_eq!(resumed.len(), 1);
        assert_eq!(resumed[0]["params"]["threadId"], thread.as_str());
        assert_eq!(resumed[0]["params"]["excludeTurns"], true);
        assert_eq!(
            resumed[0]["params"]["config"]["model_context_window"],
            CONTEXT_CEILING
        );
        assert_eq!(
            fake.requests("thread/start")[0]["params"]["config"]["model_context_window"],
            CONTEXT_CEILING
        );
        assert_eq!(fake.requests("thread/start").len(), 1);
        assert_eq!(
            fake.requests("turn/start")[1]["params"]["threadId"],
            thread.as_str()
        );
        assert_eq!(said(&session), "Half a reply|Hello from Codex.");
        assert_eq!(thread_of(&session).as_deref(), Some(thread.as_str()));
    }

    #[tokio::test]
    async fn a_fresh_engine_resumes_from_the_id_in_the_log() {
        let fake = Fake::new("plain");
        let logs = fake.dir.join("sessions");
        let cancel = CancellationToken::new();
        let (path, thread) = {
            let engine = CodexEngine::new(spec(&fake, false));
            let mut session = Session::with_log(&logs).unwrap();
            run(&engine, &mut session, "first", &cancel, &allow()).await;
            (
                session.log_path().unwrap().to_path_buf(),
                thread_of(&session).unwrap(),
            )
            // The engine and its process go here: the app quit.
        };
        // The app restarts: the log off disk, a new engine, a new process.
        let mut session = Session::load(&path).unwrap();
        assert_eq!(said(&session), "Hello from Codex.");
        let engine = CodexEngine::new(spec(&fake, false));
        let (out, _) = run(&engine, &mut session, "second", &cancel, &allow()).await;
        assert!(!out.is_error);
        assert_eq!(fake.processes(), 2);
        assert_eq!(fake.requests("thread/start").len(), 1);
        let resumed = fake.requests("thread/resume");
        assert_eq!(resumed.len(), 1);
        assert_eq!(resumed[0]["params"]["threadId"], thread.as_str());
        assert_eq!(
            fake.requests("turn/start")[1]["params"]["threadId"],
            thread.as_str()
        );
        // One thread in the log: the line a new thread writes, then each
        // turn's mark (item 1121), all naming it.
        let marks: Vec<String> = session
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::AgentSession { id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            marks,
            [
                thread.clone(),
                format!("{thread}#turn_1"),
                format!("{thread}#turn_2")
            ]
        );
        assert_eq!(replies(&Session::load(&path).unwrap()).len(), 2);
    }

    #[tokio::test]
    async fn not_installed_reads_in_words_with_the_install_hint() {
        let fake = Fake::new("plain");
        let mut s = spec(&fake, false);
        s.binary = fake.dir.join("no-such-codex").display().to_string();
        let engine = CodexEngine::new(s);
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (out, events) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        assert!(out.is_error && events.is_empty());
        let reason = out.stop_reason.unwrap();
        assert!(reason.starts_with("error: "), "{reason}");
        assert!(reason.contains("is not installed"), "{reason}");
        assert!(reason.contains("brew install --cask codex"), "{reason}");
        // His message stands, with the reason under it; no thread was made.
        assert_eq!(first_message(&session).as_deref(), Some("hello"));
        assert!(said(&session).starts_with("No reply: The Codex CLI"));
        assert_eq!(thread_of(&session), None);
        // And the chat is still his to send in once Codex is there.
        engine.set_spec(spec(&fake, false));
        let (out, _) = run(&engine, &mut session, "now", &cancel, &allow()).await;
        assert_eq!(out.stop_reason.as_deref(), Some("end_turn"));
    }

    /// Answers the question card with a fixed map; keeps what it was shown.
    struct Answers {
        answers: Result<Value, String>,
        shown: Mutex<Vec<(String, String, Value)>>,
    }

    #[async_trait::async_trait]
    impl Approver for Answers {
        async fn approve(&self, _call: &PendingCall<'_>) -> Decision {
            Decision::Allow
        }
        async fn ask_user(&self, call: &PendingCall<'_>) -> Result<Value, String> {
            self.shown.lock().unwrap().push((
                call.id.to_string(),
                call.name.to_string(),
                call.input.clone(),
            ));
            self.answers.clone()
        }
    }

    /// Item 1176: Codex's question is Claude Code's card; his answer goes
    /// back by question id and the turn goes on with it. The app-server is
    /// started with the question tool offered outside Plan mode.
    #[tokio::test]
    async fn a_codex_question_shows_the_card_and_the_turn_goes_on_with_his_answer() {
        let fake = Fake::new("questions");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = Session::new();
        let approver = Answers {
            answers: Ok(json!({"Which one?": "Blue"})),
            shown: Mutex::new(Vec::new()),
        };
        let cancel = CancellationToken::new();
        let (out, events) = run(&engine, &mut session, "ask me", &cancel, &approver).await;
        assert!(!out.is_error);
        let shown = approver.shown.lock().unwrap().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].0, "ask_1");
        assert_eq!(shown[0].1, "AskUserQuestion");
        assert_eq!(shown[0].2["questions"][0]["question"], "Which one?");
        assert_eq!(shown[0].2["questions"][0]["options"][1]["label"], "Blue");
        // The row: announced as the card's tool, answered in Claude's words.
        assert!(events.iter().any(|e| matches!(e,
            TurnEvent::ToolCall { id, name, .. } if id == "ask_1" && name == "AskUserQuestion")));
        assert!(events.iter().any(|e| matches!(e,
            TurnEvent::ToolResult { tool_use_id, content, is_error: false, .. }
                if tool_use_id == "ask_1" && content.contains("\"Which one?\"=\"Blue\""))));
        let calls = fake.calls();
        let answers = calls
            .iter()
            .find_map(|c| c.get("unanswered").cloned())
            .expect("the fake logged the answers");
        assert_eq!(
            answers[0]["result"],
            json!({"answers": {"q1": {"answers": ["Blue"]}}})
        );
        assert_eq!(said(&session), "You chose Blue.");
        assert!(
            calls
                .iter()
                .any(|c| c["flags"] == json!(["--enable", "default_mode_request_user_input"]))
        );
        // The other two are still declined with a notice.
        assert_eq!(out.notices.len(), 2, "{:?}", out.notices);
    }

    /// Item 1176: skipped (or nobody to ask), every question carries why.
    #[tokio::test]
    async fn a_skipped_codex_question_tells_the_model_why() {
        let fake = Fake::new("questions");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = Session::new();
        let approver = Answers {
            answers: Err("the user skipped the question; decide yourself".into()),
            shown: Mutex::new(Vec::new()),
        };
        let cancel = CancellationToken::new();
        let (_, events) = run(&engine, &mut session, "ask me", &cancel, &approver).await;
        let answers = fake
            .calls()
            .into_iter()
            .find_map(|c| c.get("unanswered").cloned())
            .expect("the fake logged the answers");
        assert_eq!(
            answers[0]["result"]["answers"]["q1"]["answers"][0],
            "The user did not answer this question: the user skipped the question; decide yourself"
        );
        assert!(events.iter().any(|e| matches!(e,
            TurnEvent::ToolResult { tool_use_id, is_error: true, .. } if tool_use_id == "ask_1")));
    }

    /// Item 1178: a message he sends while the question waits answers it,
    /// as on Claude — every question carries his words in Claude's refusal
    /// wording, the row says so, and the message is reported delivered
    /// after the row's result so his queued row leaves.
    #[tokio::test]
    async fn a_message_sent_while_the_codex_question_waits_answers_it() {
        let fake = Fake::new("questions");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = Session::new();
        let approver = Answers {
            answers: Ok(crate::question::reply_answers(
                Some("row-7"),
                "  neither, use green  ",
            )),
            shown: Mutex::new(Vec::new()),
        };
        let cancel = CancellationToken::new();
        let (out, events) = run(&engine, &mut session, "ask me", &cancel, &approver).await;
        assert!(!out.is_error);
        let words = crate::agent::ask::reply_reason("neither, use green");
        let answers = fake
            .calls()
            .into_iter()
            .find_map(|c| c.get("unanswered").cloned())
            .expect("the fake logged the answers");
        assert_eq!(
            answers[0]["result"],
            json!({"answers": {"q1": {"answers": [words.clone()]}}})
        );
        let result = events
            .iter()
            .position(|e| {
                matches!(e,
                TurnEvent::ToolResult { tool_use_id, content, is_error: true, .. }
                    if tool_use_id == "ask_1" && *content == words)
            })
            .expect("the row says he replied");
        let delivered = events
            .iter()
            .position(|e| {
                matches!(e,
                TurnEvent::MessageDelivered { id, text, after, .. }
                    if id == "row-7" && text == "neither, use green"
                        && after == "in place of an answer to AskUserQuestion")
            })
            .expect("his message is reported delivered");
        assert!(result < delivered, "after the row's result");
    }

    /// Item 1216 (review of 0735e416, finding 5): an MCP approval finds its
    /// call's row even when Codex spelled the arguments apart, and a call
    /// with no row gets one that closes once decided — no row spins on.
    #[tokio::test]
    async fn an_mcp_approval_reuses_its_row_or_closes_its_own() {
        let fake = Fake::new("mcpapproval");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = Session::new();
        let approver = allow();
        let cancel = CancellationToken::new();
        let (out, events) = run(&engine, &mut session, "use docs", &cancel, &approver).await;
        assert!(!out.is_error);
        let asked = approver.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0].0, "mcp_1", "the announced row is reused");
        // Item 1329: the card, the rows and the saved transcript name each
        // call as a Claude chat does (`mcp__<server>__<tool>`).
        assert_eq!(
            (asked[0].1.as_str(), asked[1].1.as_str()),
            ("mcp__docs__look", "mcp__docs__peek")
        );
        let names: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::ToolCall { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(names, ["mcp__docs__look", "mcp__docs__peek"]);
        let saved: Vec<String> = session
            .messages()
            .iter()
            .flat_map(|m| m.content.iter())
            .filter_map(|b| match b {
                ContentBlock::ToolUse { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        assert!(saved.iter().any(|n| n == "mcp__docs__look"), "{saved:?}");
        assert!(
            saved.iter().all(|n| n.starts_with("mcp__docs__")),
            "{saved:?}"
        );
        let own = asked[1].0.clone();
        assert!(own.starts_with("codex-approval-"), "{own}");
        let calls: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::ToolCall { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(calls, ["mcp_1", own.as_str()]);
        for id in ["mcp_1", own.as_str()] {
            assert!(
                events.iter().any(|e| matches!(e,
                    TurnEvent::ToolResult { tool_use_id, .. } if tool_use_id == id)),
                "{id} never closed"
            );
        }
        let answers = fake
            .calls()
            .into_iter()
            .find_map(|c| c.get("mcp_answers").cloned())
            .expect("the fake logged the answers");
        assert_eq!(answers[0]["result"]["action"], "accept");
        assert_eq!(answers[1]["result"]["action"], "accept");
    }

    /// Item 1323b: a ChatGPT chat's Playwright call in an asking position
    /// shows Playwright's own card (Claude's tool name), past his approval
    /// rules; *Allow once* is kept for the reply, so the next call runs
    /// without a card; the thread's config wraps the server in its gate.
    #[tokio::test]
    async fn a_browser_call_shows_playwrights_card_once_per_reply() {
        let fake = Fake::new("browserapproval");
        let ask_dir = fake.dir.join("ask-c1");
        let mut sp = spec(&fake, true);
        let b = crate::agent::engine_browser::EngineBrowser {
            install: crate::agent::own_browser::Install {
                node: "/opt/node".into(),
                cli: "/x/cli.js".into(),
            },
            ask_dir: ask_dir.clone(),
            endpoint: None,
            output_dir: "/o".into(),
            side: false,
        };
        sp.ask_engine = Some(crate::agent::ask_engine::Attach {
            command: "/nonexistent/nightloom".into(),
            serve: crate::agent::ask_engine::AskEngineServe {
                dir: ask_dir.clone(),
                cwd: fake.dir.clone(),
                wall_s: None,
                poll: false,
            },
            scrub: Default::default(),
            terminals: None,
            readers: None,
            browser: Some(b),
        });
        let config = thread_config(&sp);
        let entry = &config[crate::agent::engine_browser::CODEX_KEY];
        assert_eq!(entry["default_tools_approval_mode"], "prompt");
        assert_eq!(entry["args"][0], crate::agent::engine_browser::FLAG);
        assert_eq!(entry["args"][2], "card");
        let engine = CodexEngine::new(sp);
        let mut session = Session::new();
        let approver = allow();
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "browse", &cancel, &approver).await;
        assert!(!out.is_error);
        let asked = approver.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 1, "only the first call asks: {asked:?}");
        assert_eq!(asked[0].1, "mcp__playwright__browser_navigate");
        assert_eq!(asked[0].2["url"], "https://example.com");
        let answers = fake
            .calls()
            .into_iter()
            .find_map(|c| c.get("mcp_answers").cloned())
            .expect("the fake logged the answers");
        assert_eq!(answers[0]["result"]["action"], "accept");
        assert_eq!(answers[1]["result"]["action"], "accept");
        assert_eq!(
            crate::agent::ask::AskDir::new(&ask_dir)
                .playwright_reply()
                .as_deref(),
            Some("allow")
        );
    }

    #[tokio::test]
    async fn requests_this_build_does_not_answer_are_declined_with_a_notice() {
        let fake = Fake::new("questions");
        let engine = CodexEngine::new(spec(&fake, true));
        let mut session = Session::new();
        let approver = allow();
        let cancel = CancellationToken::new();
        let (out, _) = run(&engine, &mut session, "ask me", &cancel, &approver).await;
        assert!(!out.is_error);
        // ~~3 notices, the question among them~~ (item 1176: the question
        // is the card now; with nobody to ask it goes back unanswered).
        assert_eq!(out.notices.len(), 2, "{:?}", out.notices);
        assert!(out.notices.iter().all(|n| n.contains("yet")));
        assert!(approver.asked.lock().unwrap().is_empty());
        let answers = fake
            .calls()
            .into_iter()
            .find_map(|c| c.get("unanswered").cloned())
            .expect("the fake logged the three answers");
        assert!(
            answers[0]["result"]["answers"]["q1"]["answers"][0]
                .as_str()
                .unwrap()
                .starts_with("The user did not answer")
        );
        assert_eq!(answers[1]["result"], json!({"permissions": {}}));
        assert_eq!(
            answers[2]["result"],
            json!({"action": "decline", "content": null})
        );
        assert_eq!(said(&session), "I went on without them.");
    }

    #[tokio::test]
    async fn a_reply_that_never_streamed_is_taken_from_the_finished_item() {
        let fake = Fake::new("nodelta");
        let engine = CodexEngine::new(spec(&fake, false));
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let (_, events) = run(&engine, &mut session, "hello", &cancel, &allow()).await;
        assert_eq!(text_of(&events), "Whole at once.");
        assert!(
            events
                .iter()
                .any(|e| matches!(e, TurnEvent::ThinkingDelta { text } if text == "Weighing it."))
        );
        assert_eq!(said(&session), "Whole at once.");
    }

    #[tokio::test]
    async fn another_engines_chat_is_refused_and_its_id_never_sent_to_codex() {
        let fake = Fake::new("plain");
        let engine = CodexEngine::new(spec(&fake, false));
        let cancel = CancellationToken::new();
        let mut on_event = |_e: TurnEvent| {};

        let mut claude = Session::new();
        claude.record_user("hi");
        claude.record_agent_session("claude-code", "claude-session-id");
        let before = claude.events().len();
        let err = engine
            .run_turn(&mut claude, "hello", &cancel, &allow(), &mut on_event)
            .await
            .unwrap_err();
        assert!(err.contains("Claude Code"), "{err}");
        assert_eq!(claude.events().len(), before);
        assert!(!is_codex_chat(&claude));
        assert_eq!(thread_of(&claude), None);

        let mut provider = Session::new();
        provider.record_user("hi");
        provider.record_assistant(
            "some-model",
            vec![ContentBlock::Text {
                text: "hello".into(),
            }],
            Some("end_turn".into()),
            Usage {
                input_tokens: 5,
                output_tokens: 1,
                ..Usage::default()
            },
        );
        let err = engine
            .run_turn(&mut provider, "hello", &cancel, &allow(), &mut on_event)
            .await
            .unwrap_err();
        assert!(err.contains("another engine"), "{err}");
        // Nothing was started for either.
        assert_eq!(fake.processes(), 0);
    }

    /// Item 1251 review: the helper's live rows under an `ask_engine` row
    /// are scrubbed of the secrets he typed in this chat.
    #[tokio::test]
    async fn a_helpers_live_rows_are_scrubbed_of_typed_secrets() {
        let fake = Fake::new("askhelper");
        let ask_dir = fake.dir.join("ask");
        let forks = ask_dir.join(crate::agent::cross::CROSS_DIR);
        std::fs::create_dir_all(&forks).unwrap();
        std::fs::write(
            forks.join(format!(
                "20261211T000000.000-1-0-claude-{}.jsonl",
                crate::agent::cross::task_key("Read a.txt and report.")
            )),
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"Bash\",\"input\":{\"command\":\"echo fake-secret-value-1251\"}}]}}\n{\"type\":\"user\",\"message\":{\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"t1\",\"content\":\"fake-secret-value-1251\"}]}}\n",
        )
        .unwrap();
        let store = crate::secret::Store::at(fake.dir.join("secrets"));
        store.put("c", "TOKEN", "fake-secret-value-1251").unwrap();
        let scrub = crate::secret::Scrub::default();
        scrub.add(store.get("c", "TOKEN").unwrap());
        let mut sp = spec(&fake, false);
        sp.ask_engine = Some(crate::agent::ask_engine::Attach {
            command: "/nonexistent/nightloom".into(),
            serve: crate::agent::ask_engine::AskEngineServe {
                dir: ask_dir,
                cwd: fake.dir.clone(),
                wall_s: None,
                poll: false,
            },
            scrub,
            terminals: None,
            readers: None,
            browser: None,
        });
        let engine = CodexEngine::new(sp);
        let mut s = Session::new();
        let (_out, events) = run(&engine, &mut s, "ask", &CancellationToken::new(), &allow()).await;
        let inner: Vec<String> = events
            .iter()
            .filter(|e| matches!(e, TurnEvent::Subagent { .. }))
            .map(|e| format!("{e:?}"))
            .collect();
        assert!(!inner.is_empty(), "the helper's steps show");
        let shown = inner.join("\n");
        assert!(!shown.contains("fake-secret"), "{shown}");
        assert!(shown.contains("[secret TOKEN]"), "{shown}");
    }
}
