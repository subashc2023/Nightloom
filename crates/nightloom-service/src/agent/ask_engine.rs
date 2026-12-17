//! `ask_engine`: a ChatGPT or Gemini chat calls a helper on any engine
//! (nightshift item 1216, slice 2, 2026-12-11).
//!
//! His words (item 1216): "any sort of model (chatgpt, gemini, claude,
//! openrouter, etc.) to be calling any other thru subagents." Slice 1 gave a
//! Claude chat three helper types through its `--agents` roster; Codex and
//! Antigravity have no roster Nightloom can add to, so their chats get one
//! MCP tool instead, served by Nightloom's own server (`--mcp-serve
//! --ask-engine <json>`, attached to the Codex thread as
//! `config.mcp_servers.nightloom` and to the ACP session in `mcpServers`).
//!
//! The tool runs the **same runner** as slice 1 ([`super::cross`]): the same
//! command lines, read-only every one (blocker 2617), the same caps (his
//! Settings → Tuning values, item 1246), the OpenRouter key from the same
//! file and scrubbed from everything written, the same report with the cost
//! line last, the stream kept in `<chat dir>/forks/` — where the chat's turn
//! loop tails it for the Agent row's live steps ([`super::cross_tail`]).
//! The one engine slice 1 has no use for is the callee here as well:
//! `claude`, on his Max plan.
//!
//! **Stop.** The call's token (`notifications/cancelled`, which the server
//! now routes to the call it names) sets the runner's stop flag; the
//! helper's process group is killed within a second. The engine going away
//! (chat closed, app quit) is the runner's own parent watch.
//!
//! The server for this tool serves it **alone**: the chat tools on these
//! engines (remember, send_file, …) are not part of this item, and each
//! would need its own approval story there.
//!
//! **Start, then poll (item 1251, 2026-12-11).** Antigravity cuts every MCP
//! call at 3 minutes (measured; progress does not extend it), so a Gemini
//! chat's server runs in poll mode ([`AskEngineServe::poll`]): `ask_engine`
//! starts the helper and answers within [`START_WAIT_S`] with the report if
//! it is done, else "Still running — ticket hN"; a second tool,
//! [`RESULT_TOOL`] `{ticket}`, waits up to [`POLL_WAIT_S`] and answers with
//! the report or "Still running" and its progress. The helper keeps the
//! runner's own 45-minute clock; a cancelled call of either kind stops it,
//! and so does the server's end (its jobs' [`Drop`]). A ChatGPT chat keeps
//! the one long call (Codex's tool timeout is set past the runner's clock).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

use nightloom_core::ToolDef;
use nightloom_core::tool::{CancellationToken, Effect, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::cross::{self, CrossEngine};

/// The tool's name on the wire.
pub const TOOL_NAME: &str = "ask_engine";

/// The argument after `--ask-engine`: where the helper's stream is kept and
/// where it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskEngineServe {
    /// The chat's own directory (`<logs>/ask/<chat>`): its `forks/` gets
    /// the helper's stream, beside the brief a Claude chat's hook reads.
    pub dir: PathBuf,
    /// The chat's working folder: the helper reads there.
    pub cwd: PathBuf,
    /// The helper's wall clock in seconds when the calling engine gives up
    /// on a tool call sooner than the runner's own ([`cross::CROSS_WALL_MS`]):
    /// a Gemini chat's ([`GEMINI_WALL_S`]). `None`: the runner's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_s: Option<u64>,
    /// Start, then poll (item 1251): the calling engine cuts a tool call
    /// short (a Gemini chat's agy, at 3 minutes), so `ask_engine` answers
    /// with a ticket when the helper is not done within [`START_WAIT_S`],
    /// and [`RESULT_TOOL`] is served beside it. `false`: one long call.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub poll: bool,
}

impl AskEngineServe {
    /// The argument as it goes after `--ask-engine`.
    pub fn to_arg(&self) -> String {
        serde_json::to_string(self).expect("two paths serialize")
    }

    pub fn parse(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| format!("--ask-engine is not a chat: {e}"))
    }

    /// The MCP server entry an engine is handed: this binary, `--mcp-serve
    /// --ask-engine <json>`. `exe` is the running app.
    pub fn server_args(&self) -> Vec<String> {
        vec!["--mcp-serve".into(), "--ask-engine".into(), self.to_arg()]
    }
}

/// Nightloom's server as a ChatGPT or Gemini chat is handed it: the
/// running app (`command`) serving `ask_engine` for one chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attach {
    pub command: String,
    pub serve: AskEngineServe,
    /// The secrets he typed in this chat (item 766): the helper's live
    /// rows are scrubbed of them as the main stream is.
    pub scrub: crate::secret::Scrub,
    /// Item 1275: the app's preview socket, for `terminals` and
    /// `read_terminal` (his terminal tabs, read-only) beside `ask_engine`.
    /// `None`: no socket, or a chat that writes nothing (incognito,
    /// ephemeral), which promised to know nothing of his.
    pub terminals: Option<PathBuf>,
    /// Item 1323: a Claude chat's readers (`search_chats`, `read_chat`,
    /// `fetch_page`, `memory_where`, Notion's) for this chat's project
    /// (`Some(None)`: unfiled). `None`: a chat that writes nothing, which
    /// promised to know nothing of his, gets none.
    pub readers: Option<Option<String>>,
    /// Item 1323b: the chat's Playwright browser, behind its gate
    /// ([`super::engine_browser`]). `None`: not installed, a chat that
    /// writes nothing, a job, or a warm chat that has not met it yet.
    pub browser: Option<super::engine_browser::EngineBrowser>,
}

impl Attach {
    /// The server's arguments for `serve`: `--mcp-serve --ask-engine
    /// <json>`, then `--preview <socket>` when the chat reads his terminal
    /// tabs (item 1275).
    fn args_for(&self, serve: &AskEngineServe) -> Vec<String> {
        let mut args = serve.server_args();
        if let Some(sock) = &self.terminals {
            args.push("--preview".into());
            args.push(sock.to_string_lossy().into_owned());
        }
        if let Some(project) = &self.readers {
            args.push(crate::mcp_server::CHAT_READERS_ARG.into());
            if let Some(id) = project {
                args.push("--project".into());
                args.push(id.clone());
            }
        }
        args
    }

    /// The Codex thread's `config` entry, under the key [`CODEX_KEY`]
    /// (dotted, so his own `mcp_servers` stay). `asks`: the thread's
    /// approval policy puts calls to him. Measured 2026-12-11 (0.173.0):
    /// under `never` Codex blocks an MCP call that needs approval ("approval
    /// is unavailable") unless the server's tools are pre-approved, so a
    /// chat that never asks pre-approves them; a chat that asks leaves
    /// Codex's own prompt (`mcpServer/elicitation/request`, kind
    /// `mcp_tool_call`), which the engine puts on his card.
    pub fn codex_entry(&self, asks: bool) -> Value {
        let mut e = json!({
            "command": self.command,
            "args": self.args_for(&self.serve),
            "tool_timeout_sec": TOOL_TIMEOUT_S,
        });
        if !asks {
            e["default_tools_approval_mode"] = json!("approve");
        }
        e
    }

    /// The ACP `session/new` / `load` / `resume` `mcpServers` list (measured
    /// 2026-12-11 against agy 1.5.27: each call then asks
    /// `session/request_permission`, the existing card's path).
    ///
    /// In poll mode (item 1251): agy cuts every MCP call at
    /// [`GEMINI_TOOL_LIMIT_S`], so each call answers well inside it and the
    /// helper keeps the runner's own clock across calls. (Slice 2's review
    /// fix held the helper itself to 2 minutes instead.)
    pub fn acp_servers(&self) -> Value {
        let serve = AskEngineServe {
            wall_s: None,
            poll: true,
            ..self.serve.clone()
        };
        let mut servers = vec![json!({
            "name": crate::mcp_server::SERVER_NAME,
            "command": self.command,
            "args": self.args_for(&serve),
            "env": [],
        })];
        if let Some(b) = &self.browser {
            servers.push(b.acp_entry(&self.command));
        }
        Value::Array(servers)
    }

    /// Item 1323b: the Codex thread's browser entry, under
    /// [`super::engine_browser::CODEX_KEY`].
    pub fn codex_browser_entry(&self, asks: bool) -> Option<Value> {
        self.browser
            .as_ref()
            .map(|b| b.codex_entry(&self.command, asks))
    }
}

/// Item 1275: whether an MCP call Codex or agy asks about is one of
/// Nightloom's own read-only tools (the terminal readers, a poll): it reads
/// and changes nothing, as a Claude chat's table classes it
/// ([`crate::mcp_server::effect_of`]), so it runs without a card.
pub fn is_own_read(server: Option<&str>, tool: Option<&str>) -> bool {
    server == Some(crate::mcp_server::SERVER_NAME)
        && tool.is_some_and(|t| {
            crate::mcp_server::effect_of(&crate::mcp_server::mcp_name(t)) == Effect::ReadOnly
        })
}

/// The key a Codex thread's `config` carries the server under.
pub const CODEX_KEY: &str = "mcp_servers.nightloom";

/// Whether an MCP call (Codex's `mcpToolCall` item's server and tool, or
/// agy's `call_mcp_tool` raw input) is this tool.
pub fn is_ask_engine(server: Option<&str>, tool: Option<&str>) -> bool {
    server == Some(crate::mcp_server::SERVER_NAME) && tool == Some(TOOL_NAME)
}

/// Whether an MCP call is [`RESULT_TOOL`] (item 1251).
pub fn is_ask_result(server: Option<&str>, tool: Option<&str>) -> bool {
    server == Some(crate::mcp_server::SERVER_NAME) && tool == Some(RESULT_TOOL)
}

/// How a "still running" answer begins; the ticket follows it.
pub const STILL_RUNNING: &str = "Still running — ticket ";

/// The ticket a "still running" answer names (item 1251), so the chat's
/// turn keeps the Agent row open across the polls; `None` for a report.
pub fn still_running(content: &str) -> Option<String> {
    let at = content.find(STILL_RUNNING)? + STILL_RUNNING.len();
    let ticket: String = content[at..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    (!ticket.is_empty()).then_some(ticket)
}

/// The Agent row's input for a [`RESULT_TOOL`] call whose start this turn
/// did not see (a later turn collecting a ticket): a row of its own.
pub fn result_row_input(arguments: &Value) -> Value {
    let ticket = arguments
        .get("ticket")
        .and_then(Value::as_str)
        .unwrap_or("?");
    let task = format!("Wait for the report of helper {ticket}.");
    crate::codex::helpers::agent_input("helper", &task, &task, None)
}

/// The `Agent` row's input for an `ask_engine` call's arguments: its
/// `subagent_type` is the engine, its prompt the task.
pub fn agent_row_input(arguments: &Value) -> Value {
    let engine = arguments
        .get("engine")
        .and_then(Value::as_str)
        .unwrap_or("helper")
        .to_ascii_lowercase();
    let task = arguments.get("task").and_then(Value::as_str).unwrap_or("");
    crate::codex::helpers::agent_input(&engine, &crate::codex::helpers::describe(task), task, None)
}

/// How long the engines are told to wait on the tool: the runner's own wall
/// clock and a minute more, so the runner's "stopped at its limit" report
/// arrives before the engine gives up on the call.
pub const TOOL_TIMEOUT_S: u64 = cross::CROSS_WALL_MS / 1000 + 60;

/// How long agy (Antigravity's CLI) waits on one MCP tool call before it
/// gives up on it. Measured 2026-12-11 against agy 1.5.29 with a fake tool
/// that sleeps: at 180 s agy sent `notifications/cancelled` ("context
/// deadline exceeded") and failed the call "timed out after 3m0s". Its
/// `mcp_config.json` documents no timeout field, and the ACP entry has none.
pub const GEMINI_TOOL_LIMIT_S: u64 = 180;

/// Poll mode (item 1251): how long `ask_engine` waits for the helper before
/// it answers with a ticket.
pub const START_WAIT_S: u64 = 60;
/// Poll mode: how long one [`RESULT_TOOL`] call waits — well inside agy's
/// [`GEMINI_TOOL_LIMIT_S`].
pub const POLL_WAIT_S: u64 = 150;
const _: () = assert!(START_WAIT_S < GEMINI_TOOL_LIMIT_S && POLL_WAIT_S + 20 < GEMINI_TOOL_LIMIT_S);

/// The poll tool's name on the wire (item 1251).
pub const RESULT_TOOL: &str = "ask_engine_result";

/// A helper's answer once it has one.
type Done = Option<Result<String, String>>;

/// One helper started in poll mode.
struct Job {
    engine: CrossEngine,
    stop: Arc<AtomicBool>,
    done: tokio::sync::watch::Receiver<Done>,
    started: Instant,
    /// Its stream, read for the "still running" line's progress.
    tail: super::cross_tail::ForkTail,
    steps: usize,
    last: Option<String>,
    /// When the model last asked about it (or it was started): a helper
    /// left alone for [`UNPOLLED_REAP_S`] is stopped.
    touched: Instant,
}

/// The helpers a poll-mode server has started and not yet reported, by
/// ticket. Shared by its two tools; dropped with them when the server
/// ends, which stops every helper still running.
pub struct Jobs {
    inner: Mutex<(u64, HashMap<String, Job>)>,
    /// Random per server, so a restarted server's tickets never repeat the
    /// old one's (finding 4 of the 1251 review).
    prefix: String,
}

impl Default for Jobs {
    fn default() -> Self {
        Self {
            inner: Mutex::default(),
            prefix: uuid::Uuid::new_v4().simple().to_string()[..6].to_string(),
        }
    }
}

/// How long a helper may sit unpolled before it is stopped (finding 3 of
/// the 1251 review): a model that gave up, or a chat closed with agy still
/// up, must not leave it spending to the runner's 45-minute wall.
pub const UNPOLLED_REAP_S: u64 = 600;

/// Stop and forget `ticket` once nobody has asked about it for `idle`.
/// Holds the jobs weakly: the server's end ends it.
pub fn spawn_reaper(jobs: &Arc<Jobs>, ticket: String, idle: Duration) {
    let weak = Arc::downgrade(jobs);
    tokio::spawn(async move {
        loop {
            let Some(jobs) = weak.upgrade() else { return };
            let due = match jobs.lock().1.get(&ticket) {
                None => return,
                Some(j) => j.touched + idle,
            };
            if Instant::now() >= due {
                if let Some(j) = jobs.lock().1.remove(&ticket) {
                    j.stop.store(true, Ordering::Relaxed);
                }
                return;
            }
            drop(jobs);
            tokio::time::sleep_until(due).await;
        }
    });
}

impl Drop for Jobs {
    fn drop(&mut self) {
        let inner = self.inner.get_mut().unwrap_or_else(|p| p.into_inner());
        for job in inner.1.values() {
            job.stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Jobs {
    fn lock(&self) -> std::sync::MutexGuard<'_, (u64, HashMap<String, Job>)> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn add(&self, job: Job) -> String {
        let mut g = self.lock();
        g.0 += 1;
        let ticket = format!("h{}{}", self.prefix, g.0);
        g.1.insert(ticket.clone(), job);
        ticket
    }

    fn handle(
        &self,
        ticket: &str,
    ) -> Option<(Arc<AtomicBool>, tokio::sync::watch::Receiver<Done>)> {
        self.lock().1.get_mut(ticket).map(|j| {
            j.touched = Instant::now();
            (Arc::clone(&j.stop), j.done.clone())
        })
    }

    fn remove(&self, ticket: &str) {
        self.lock().1.remove(ticket);
    }

    /// "Still running …" for `ticket`, with what its stream shows so far.
    fn running_line(&self, ticket: &str) -> String {
        let mut g = self.lock();
        let Some(job) = g.1.get_mut(ticket) else {
            return format!("{STILL_RUNNING}{ticket}.");
        };
        for e in job.tail.poll() {
            if let crate::TurnEvent::Subagent { event, .. } = e
                && let crate::TurnEvent::ToolCall { name, .. } = *event
            {
                job.steps += 1;
                job.last = Some(name);
            }
        }
        job.touched = Instant::now();
        let secs = job.started.elapsed().as_secs();
        let progress = match (&job.last, job.steps) {
            (Some(last), n) => format!(
                "; {n} tool call{} so far, the last {last}",
                if n == 1 { "" } else { "s" }
            ),
            (None, _) => String::new(),
        };
        format!(
            "{STILL_RUNNING}{ticket}. The {} helper has run {}m {:02}s{progress}. Call \
             {RESULT_TOOL} with ticket \"{ticket}\" to wait for its report, and again each time \
             it says still running; a helper left alone for {} minutes is stopped.",
            job.engine.label(),
            secs / 60,
            secs % 60,
            UNPOLLED_REAP_S / 60
        )
    }
}

/// Wait for a helper's answer up to `limit`, or until `cancel` fires —
/// then stop it and wait for the answer its stop gives.
async fn wait_for(
    mut done: tokio::sync::watch::Receiver<Done>,
    stop: &AtomicBool,
    limit: Duration,
    cancel: &CancellationToken,
) -> Option<Result<String, String>> {
    let waited = tokio::select! {
        r = tokio::time::timeout(limit, done.wait_for(Option::is_some)) => Some(match r {
            Ok(Ok(v)) => v.clone(),
            Ok(Err(_)) => Some(Err("the helper's runner went away".into())),
            Err(_) => None,
        }),
        _ = cancel.cancelled() => None,
    };
    if let Some(v) = waited {
        return v;
    }
    stop.store(true, Ordering::Relaxed);
    match done.wait_for(Option::is_some).await {
        Ok(v) => v.clone(),
        Err(_) => Some(Err("the helper's runner went away".into())),
    }
}

/// The tool.
pub struct AskEngine {
    serve: AskEngineServe,
    jobs: Arc<Jobs>,
}

impl AskEngine {
    pub fn new(serve: AskEngineServe) -> Self {
        Self {
            serve,
            jobs: Arc::default(),
        }
    }

    /// Its poll tool, sharing its helpers (item 1251; poll mode only).
    pub fn result_tool(&self) -> AskEngineResult {
        AskEngineResult {
            jobs: Arc::clone(&self.jobs),
        }
    }
}

/// `ask_engine_result{ticket}` (item 1251): wait for a helper a poll-mode
/// `ask_engine` started.
pub struct AskEngineResult {
    jobs: Arc<Jobs>,
}

const RESULT_DESCRIPTION: &str = "Wait for the report of a helper ask_engine started and \
     answered with a ticket. Waits up to about two and a half minutes, then returns the report, \
     or \"Still running\" with its progress: then call this again with the same ticket, until \
     the report comes. Each report is given once.";

#[async_trait::async_trait]
impl Tool for AskEngineResult {
    fn def(&self) -> ToolDef {
        ToolDef {
            name: RESULT_TOOL.into(),
            description: RESULT_DESCRIPTION.into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "ticket": {
                        "type": "string",
                        "description": "The ticket ask_engine answered with (\"h3k9x21\", …)."
                    }
                },
                "required": ["ticket"]
            }),
        }
    }

    /// Read-only: it starts nothing; it waits on a helper already allowed.
    fn effect(&self) -> Effect {
        Effect::ReadOnly
    }

    async fn call(&self, input: Value, cancel: &CancellationToken) -> Result<String, String> {
        let ticket = input
            .get("ticket")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let Some((stop, done)) = self.jobs.handle(&ticket) else {
            return Err(format!(
                "no helper with ticket {ticket:?} here: a report is given once, and a helper \
                 started before the chat's engine restarted is gone"
            ));
        };
        match wait_for(done, &stop, Duration::from_secs(POLL_WAIT_S), cancel).await {
            Some(r) => {
                self.jobs.remove(&ticket);
                r
            }
            None => Ok(self.jobs.running_line(&ticket)),
        }
    }
}

/// What the model read before slice 3 (item 1216, 2026-12-14): a warm chat
/// with no tool hold yet keeps it until its cache is cold
/// ([`crate::tool_hold::legacy_def`]).
pub const DESCRIPTION_BEFORE_WRITE: &str = "Ask a helper on another AI engine to do a task and report back. \
     engine: \"claude\" (Anthropic's Claude, his Max plan), \"chatgpt\" (OpenAI through Codex, \
     his ChatGPT plan), \"gemini\" (Google through Antigravity, his Google quota) or \
     \"openrouter\" (an OpenRouter model he picked; costs real money, capped per call). The \
     helper is read-only — it reads files in this chat's folder and reports, never edits or \
     runs commands that change anything — and starts cold with only your task, so write the \
     task in full: what to read, what to find, what to report. Use it for a second opinion \
     from a different model or a task another model is known to be better at, not for small \
     lookups. The result is its report, with a cost line last.";

/// What the model reads. Static: the tool list is part of the chat's
/// cached prefix, so no setting or login state is named here. Slice 3
/// (2026-12-14): `mode: "write"` lets the helper edit and run commands,
/// each on the user's approval card in this chat.
const DESCRIPTION: &str = "Ask a helper on another AI engine to do a task and report back. \
     engine: \"claude\" (Anthropic's Claude, his Max plan), \"chatgpt\" (OpenAI through Codex, \
     his ChatGPT plan), \"gemini\" (Google through Antigravity, his Google quota) or \
     \"openrouter\" (an OpenRouter model he picked; costs real money, capped per call). By \
     default (mode \"read\") the helper is read-only — it reads files in this chat's folder and \
     reports, never edits or runs commands that change anything. With mode \"write\" it may also \
     edit files and run commands in this folder; each edit or command is shown to the user on an \
     approval card first, and a refused one does not run. It starts cold with only your task, so \
     write the task in full: what to read, what to find or change, what to report. Use it for a \
     second opinion from a different model or a task another model is known to be better at, \
     not for small lookups. The result is its report, with a cost line last.";

/// The `mode` property slice 3 added to the schema.
pub const MODE_PROPERTY: &str = "mode";

/// Poll mode's addition (item 1251): what to do with a ticket.
pub const POLL_DESCRIPTION: &str = " If the helper is not done within about a minute, the result \
     is \"Still running — ticket hN\" instead: then call ask_engine_result with that ticket, and \
     again each time it says still running, until the report comes.";

#[async_trait::async_trait]
impl Tool for AskEngine {
    fn def(&self) -> ToolDef {
        ToolDef {
            name: TOOL_NAME.into(),
            description: if self.serve.poll {
                format!("{DESCRIPTION}{POLL_DESCRIPTION}")
            } else {
                DESCRIPTION.into()
            },
            input_schema: json!({
                "type": "object",
                "properties": {
                    "engine": {
                        "type": "string",
                        "enum": ["claude", "chatgpt", "gemini", "openrouter"],
                        "description": "Which engine the helper runs on."
                    },
                    "task": {
                        "type": "string",
                        "description": "The helper's whole task: it sees nothing of this chat."
                    },
                    "mode": {
                        "type": "string",
                        "enum": ["read", "write"],
                        "description": "read (default): it only reads and reports. write: it may edit files and run commands here, each approved by the user on a card first."
                    }
                },
                "required": ["engine", "task"]
            }),
        }
    }

    /// Mutating: nothing in the folder changes, but the call leaves the
    /// machine and may spend money (an OpenRouter helper), as `fetch_page`
    /// leaving the machine is.
    fn effect(&self) -> Effect {
        Effect::Mutating
    }

    async fn call(&self, input: Value, cancel: &CancellationToken) -> Result<String, String> {
        let name = input.get("engine").and_then(Value::as_str).unwrap_or("");
        let engine = CrossEngine::from_name(name).ok_or_else(|| {
            format!("engine must be claude, chatgpt, gemini or openrouter (got {name:?})")
        })?;
        let task = input
            .get("task")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or("task is empty: write the helper's whole task")?
            .to_string();
        // Slice 3: write mode hands the runner this binary (the gate's hook
        // or the engine's driver); read stays slice 1–2's helper.
        let write = match cross::Mode::from_name(input.get(MODE_PROPERTY).and_then(Value::as_str)) {
            cross::Mode::Write => Some(
                std::env::current_exe()
                    .map_err(|e| format!("write mode could not find Nightloom's binary: {e}"))?,
            ),
            cross::Mode::Read => None,
        };
        let serve = self.serve.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let tail_task = task.clone();
        let job = tokio::task::spawn_blocking(move || {
            let key = std::env::var_os("HOME")
                .map(PathBuf::from)
                .and_then(|h| cross::key_from_file(&h));
            let wall_ms = serve
                .wall_s
                .map_or(cross::CROSS_WALL_MS, |s| s.saturating_mul(1000));
            cross::answer_mode(
                &serve.dir,
                engine,
                &task,
                &serve.cwd,
                "claude",
                key.as_deref(),
                Some(&flag),
                wall_ms,
                write.as_deref(),
            )
        });
        let (tx, done) = tokio::sync::watch::channel::<Done>(None);
        tokio::spawn(async move {
            let r = job
                .await
                .map_err(|e| format!("the helper's runner failed: {e}"));
            let _ = tx.send(Some(r));
        });
        if !self.serve.poll {
            // One long call (a ChatGPT chat): until the helper is done.
            return wait_for(done, &stop, Duration::MAX, cancel)
                .await
                .unwrap_or_else(|| Err("the helper's runner went away".into()));
        }
        let ticket = self.jobs.add(Job {
            engine,
            stop: Arc::clone(&stop),
            done: done.clone(),
            started: Instant::now(),
            tail: super::cross_tail::ForkTail::new(&self.serve.dir, "poll", engine, &tail_task),
            steps: 0,
            last: None,
            touched: Instant::now(),
        });
        spawn_reaper(
            &self.jobs,
            ticket.clone(),
            Duration::from_secs(UNPOLLED_REAP_S),
        );
        match wait_for(done, &stop, Duration::from_secs(START_WAIT_S), cancel).await {
            Some(r) => {
                self.jobs.remove(&ticket);
                r
            }
            None => Ok(self.jobs.running_line(&ticket)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_argument_round_trips_and_names_this_binarys_flag() {
        let s = AskEngineServe {
            dir: PathBuf::from("/logs/ask/abc"),
            cwd: PathBuf::from("/w"),
            wall_s: None,
            poll: false,
        };
        assert_eq!(AskEngineServe::parse(&s.to_arg()).unwrap(), s);
        // A ChatGPT chat's argument is spelled as before (no `poll` key).
        assert!(!s.to_arg().contains("poll"));
        let args = s.server_args();
        assert_eq!(args[0], "--mcp-serve");
        assert_eq!(args[1], "--ask-engine");
        assert!(AskEngineServe::parse("nope").is_err());
        const { assert!(TOOL_TIMEOUT_S > cross::CROSS_WALL_MS / 1000) };
    }

    /// Both engines' calls (shapes measured 2026-12-11) draw as an Agent
    /// row typed by the engine; another server's call keeps its own name;
    /// the Codex entry pre-approves only for a chat that never asks.
    #[test]
    fn codex_and_gemini_calls_are_agent_rows_and_the_entries_have_the_measured_shapes() {
        let item = json!({"type": "mcpToolCall", "server": "nightloom", "tool": "ask_engine",
            "arguments": {"engine": "claude", "task": "Read a.txt and report."}});
        assert_eq!(
            crate::codex::translate::tool_name(&item).as_deref(),
            Some("Agent")
        );
        let input = crate::codex::translate::tool_input(&item);
        assert_eq!(input["subagent_type"], "claude");
        assert_eq!(input["prompt"], "Read a.txt and report.");
        let other = json!({"type": "mcpToolCall", "server": "docs", "tool": "ask_engine"});
        assert_eq!(
            crate::codex::translate::tool_name(&other).as_deref(),
            Some("mcp__docs__ask_engine")
        );
        let call = json!({"sessionUpdate": "tool_call", "name": "call_mcp_tool", "kind": "execute",
            "title": "MCP Tool ask_engine", "rawInput": {"ServerName": "nightloom",
            "ToolName": "ask_engine", "Arguments": {"engine": "openrouter", "task": "Say hi."}}});
        assert_eq!(crate::gemini::translate::tool_name(&call), "Agent");
        assert_eq!(
            crate::gemini::translate::tool_input(&call)["subagent_type"],
            "openrouter"
        );
        let a = Attach {
            command: "/App/nightloom".into(),
            serve: AskEngineServe {
                dir: "/d".into(),
                cwd: "/w".into(),
                wall_s: None,
                poll: false,
            },
            scrub: Default::default(),
            terminals: None,
            readers: None,
            browser: None,
        };
        assert_eq!(
            a.codex_entry(false)["default_tools_approval_mode"],
            "approve"
        );
        assert!(
            a.codex_entry(true)
                .get("default_tools_approval_mode")
                .is_none()
        );
        assert_eq!(a.codex_entry(true)["tool_timeout_sec"], TOOL_TIMEOUT_S);
        assert_eq!(a.acp_servers()[0]["name"], "nightloom");
        assert_eq!(a.acp_servers()[0]["args"][1], "--ask-engine");
        // Item 1251: Gemini's server polls, and its helper keeps the
        // runner's own clock; Codex's is one long call on the same clock.
        let gemini =
            AskEngineServe::parse(a.acp_servers()[0]["args"][2].as_str().unwrap()).unwrap();
        assert_eq!(gemini.wall_s, None);
        assert!(gemini.poll);
        let codex =
            AskEngineServe::parse(a.codex_entry(true)["args"][2].as_str().unwrap()).unwrap();
        assert_eq!(codex.wall_s, None);
        assert!(!codex.poll);
        // Item 1275: no socket, no `--preview`; with one, both entries
        // carry it after the chat's argument.
        assert!(
            !a.codex_entry(true)["args"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "--preview")
        );
        let t = Attach {
            terminals: Some("/s.sock".into()),
            readers: None,
            ..a.clone()
        };
        for args in [&t.codex_entry(true)["args"], &t.acp_servers()[0]["args"]] {
            let args: Vec<&str> = args
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            assert_eq!(args[3..], ["--preview", "/s.sock"]);
        }
    }

    /// Item 1323: a chat that writes gets a Claude chat's readers for its
    /// project; the read-only ones skip the card as a Claude chat's do,
    /// `fetch_page` (it leaves the machine) asks.
    #[test]
    fn a_writing_chat_gets_the_chat_readers_and_fetch_still_asks() {
        let a = Attach {
            command: "/app".into(),
            serve: AskEngineServe {
                dir: "/logs/ask/c1".into(),
                cwd: "/w".into(),
                wall_s: None,
                poll: false,
            },
            scrub: crate::secret::Scrub::default(),
            terminals: None,
            readers: Some(Some("p1".into())),
            browser: None,
        };
        for args in [&a.codex_entry(true)["args"], &a.acp_servers()[0]["args"]] {
            let args: Vec<&str> = args
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            assert_eq!(
                args[3..],
                [crate::mcp_server::CHAT_READERS_ARG, "--project", "p1"]
            );
        }
        let parsed = crate::mcp_server::parse_args(
            &a.codex_entry(true)["args"]
                .as_array()
                .unwrap()
                .iter()
                .skip(1) // `--mcp-serve`: the binary's switch, not the server's
                .map(|v| v.as_str().unwrap().to_string())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert!(parsed.chat_readers && parsed.ask_engine.is_some());
        assert_eq!(parsed.project.as_deref(), Some("p1"));
        for tool in crate::mcp_server::CHAT_READER_TOOLS {
            assert_eq!(
                is_own_read(Some("nightloom"), Some(tool)),
                *tool != "fetch_page",
                "{tool}"
            );
        }
        let none = Attach { readers: None, ..a };
        assert!(
            !none.codex_entry(true)["args"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == crate::mcp_server::CHAT_READERS_ARG)
        );
    }

    /// Item 1275: the terminal readers run without a card on both engines;
    /// `ask_engine` and another server's tool of the same name still ask.
    #[test]
    fn only_nightlooms_own_reads_skip_the_card() {
        for tool in [
            crate::terminal_read::LIST_TOOL,
            crate::terminal_read::READ_TOOL,
        ] {
            assert!(is_own_read(Some("nightloom"), Some(tool)));
            assert!(!is_own_read(Some("docs"), Some(tool)));
            let call = json!({"name": "call_mcp_tool", "rawInput": {"ServerName": "nightloom",
                "ToolName": tool, "Arguments": {}}});
            assert!(crate::gemini::translate::own_read(&call));
        }
        assert!(!is_own_read(Some("nightloom"), Some(TOOL_NAME)));
        assert!(!is_own_read(Some("nightloom"), None));
        let call = json!({"rawInput": {"ServerName": "nightloom", "ToolName": TOOL_NAME}});
        assert!(!crate::gemini::translate::own_read(&call));
    }

    #[tokio::test]
    async fn a_bad_engine_or_an_empty_task_is_refused_before_anything_runs() {
        let t = AskEngine::new(AskEngineServe {
            dir: std::env::temp_dir(),
            cwd: std::env::temp_dir(),
            wall_s: None,
            poll: false,
        });
        let c = CancellationToken::new();
        let e = t
            .call(json!({"engine": "llama", "task": "x"}), &c)
            .await
            .unwrap_err();
        assert!(e.contains("claude, chatgpt, gemini or openrouter"), "{e}");
        let e = t
            .call(json!({"engine": "claude", "task": "  "}), &c)
            .await
            .unwrap_err();
        assert!(e.contains("task is empty"), "{e}");
        assert_eq!(
            CrossEngine::from_name(" Claude "),
            Some(CrossEngine::Claude)
        );
        assert_eq!(
            CrossEngine::from_name("openrouter"),
            Some(CrossEngine::OpenRouter)
        );
    }

    /// Item 1251: a still-running answer names its ticket; a report does not.
    #[test]
    fn a_still_running_answer_names_its_ticket() {
        assert_eq!(
            still_running("Still running — ticket h12. The Claude helper has run 1m 00s.")
                .as_deref(),
            Some("h12")
        );
        assert_eq!(still_running("The code word is heliotrope."), None);
        assert_eq!(still_running(STILL_RUNNING), None);
        assert_eq!(
            result_row_input(&json!({"ticket": "h3"}))["subagent_type"],
            "helper"
        );
    }

    fn poll_tool() -> AskEngine {
        AskEngine::new(AskEngineServe {
            dir: std::env::temp_dir().join("nightloom-ask-poll-test-none"),
            cwd: std::env::temp_dir(),
            wall_s: None,
            poll: true,
        })
    }

    /// Item 1251: a poll waits its time and says still running; once the
    /// helper is done it gets the report, once; a stranger's ticket is
    /// refused. The descriptions tell the model to poll only in poll mode.
    #[tokio::test(start_paused = true)]
    async fn a_poll_says_still_running_then_gives_the_report_once() {
        let t = poll_tool();
        assert!(t.def().description.contains(RESULT_TOOL));
        assert!(
            !AskEngine::new(AskEngineServe {
                poll: false,
                ..t.serve.clone()
            })
            .def()
            .description
            .contains(RESULT_TOOL)
        );
        let r = t.result_tool();
        let (tx, done) = tokio::sync::watch::channel::<Done>(None);
        let ticket = t.jobs.add(Job {
            engine: CrossEngine::Claude,
            stop: Arc::default(),
            done,
            started: Instant::now(),
            tail: crate::agent::cross_tail::ForkTail::new(
                &t.serve.dir,
                "poll",
                CrossEngine::Claude,
                "x",
            ),
            steps: 0,
            last: None,
            touched: Instant::now(),
        });
        let c = CancellationToken::new();
        let said = r.call(json!({"ticket": ticket}), &c).await.unwrap();
        assert_eq!(
            still_running(&said).as_deref(),
            Some(ticket.as_str()),
            "{said}"
        );
        assert!(said.contains("2m 30s"), "{said}");
        tx.send(Some(Ok("the report".into()))).unwrap();
        assert_eq!(
            r.call(json!({"ticket": ticket}), &c).await.unwrap(),
            "the report"
        );
        let e = r.call(json!({"ticket": ticket}), &c).await.unwrap_err();
        assert!(e.contains("given once"), "{e}");
    }

    /// Item 1251: a cancelled poll (Stop) stops the helper and answers with
    /// what its stop gave.
    #[tokio::test]
    async fn a_cancelled_poll_stops_the_helper() {
        let t = poll_tool();
        let r = t.result_tool();
        let (tx, done) = tokio::sync::watch::channel::<Done>(None);
        let stop: Arc<AtomicBool> = Arc::default();
        let ticket = t.jobs.add(Job {
            engine: CrossEngine::Gemini,
            stop: Arc::clone(&stop),
            done,
            started: Instant::now(),
            tail: crate::agent::cross_tail::ForkTail::new(
                &t.serve.dir,
                "poll",
                CrossEngine::Gemini,
                "x",
            ),
            steps: 0,
            last: None,
            touched: Instant::now(),
        });
        let flag = Arc::clone(&stop);
        tokio::spawn(async move {
            while !flag.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let _ = tx.send(Some(Ok("stopped".into())));
        });
        let c = CancellationToken::new();
        let cc = c.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            cc.cancel();
        });
        let got = tokio::time::timeout(
            Duration::from_secs(5),
            r.call(json!({"ticket": ticket}), &c),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(got, "stopped");
        assert!(stop.load(Ordering::Relaxed));
        // The server's end stops whatever is left.
        let stop2: Arc<AtomicBool> = Arc::default();
        let (_tx2, done2) = tokio::sync::watch::channel::<Done>(None);
        t.jobs.add(Job {
            engine: CrossEngine::Gemini,
            stop: Arc::clone(&stop2),
            done: done2,
            started: Instant::now(),
            tail: crate::agent::cross_tail::ForkTail::new(
                &t.serve.dir,
                "poll",
                CrossEngine::Gemini,
                "y",
            ),
            steps: 0,
            last: None,
            touched: Instant::now(),
        });
        drop(r);
        drop(t);
        assert!(stop2.load(Ordering::Relaxed));
    }

    fn idle_job(t: &AskEngine, task: &str) -> (String, Arc<AtomicBool>) {
        let stop: Arc<AtomicBool> = Arc::default();
        let (_tx, done) = tokio::sync::watch::channel::<Done>(None);
        let ticket = t.jobs.add(Job {
            engine: CrossEngine::Gemini,
            stop: Arc::clone(&stop),
            done,
            started: Instant::now(),
            tail: crate::agent::cross_tail::ForkTail::new(
                &t.serve.dir,
                "poll",
                CrossEngine::Gemini,
                task,
            ),
            steps: 0,
            last: None,
            touched: Instant::now(),
        });
        (ticket, stop)
    }

    /// Item 1251 review: a helper nobody asks about is stopped and
    /// forgotten after the idle time; a poll resets the clock.
    #[tokio::test(start_paused = true)]
    async fn a_helper_left_unpolled_is_stopped_and_forgotten() {
        let t = poll_tool();
        let (kept, kept_stop) = idle_job(&t, "kept");
        let (gone, gone_stop) = idle_job(&t, "gone");
        let idle = Duration::from_secs(UNPOLLED_REAP_S);
        spawn_reaper(&t.jobs, kept.clone(), idle);
        spawn_reaper(&t.jobs, gone.clone(), idle);
        tokio::time::sleep(idle - Duration::from_secs(60)).await;
        assert!(t.jobs.handle(&kept).is_some(), "a poll resets the clock");
        tokio::time::sleep(Duration::from_secs(120)).await;
        assert!(t.jobs.handle(&gone).is_none());
        assert!(gone_stop.load(Ordering::Relaxed));
        assert!(t.jobs.handle(&kept).is_some());
        assert!(!kept_stop.load(Ordering::Relaxed));
        tokio::time::sleep(idle + Duration::from_secs(60)).await;
        assert!(t.jobs.handle(&kept).is_none());
        assert!(kept_stop.load(Ordering::Relaxed));
    }

    /// Item 1251 review: tickets carry a random per-server prefix, still
    /// alphanumeric so a "still running" answer names them whole.
    #[test]
    fn tickets_carry_a_random_per_server_prefix() {
        let a = Jobs::default();
        let b = Jobs::default();
        assert_ne!(a.prefix, b.prefix);
        let said = format!(
            "{STILL_RUNNING}h{}7. The Claude helper has run 0m 05s.",
            a.prefix
        );
        assert_eq!(still_running(&said), Some(format!("h{}7", a.prefix)));
        assert!(a.prefix.chars().all(|c| c.is_ascii_alphanumeric()));
    }
}
