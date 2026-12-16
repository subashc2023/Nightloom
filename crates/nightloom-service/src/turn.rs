use crate::approval::{Approver, Decision, PendingCall, denial_message};
use crate::sidecar::{self, SidecarContext, SidecarPart};
use crate::store::one_line;
use crate::tools::{CompactContext, CompactSignal, Review, Reviewer, Root, Subagent, TurnHandle};
use futures::StreamExt;
use nightloom_core::{
    CacheKey, ChatRequest, ContentBlock, DocumentInput, Effect, ImageInput, Message, Provider,
    ProviderError, Role, Session, StreamEvent, SystemPrompt, Thinking, Usage, WireView,
    tool::{Tool, defs, effect_of, run_tool},
};
use nightloom_providers::pricing::Price;
use serde::Serialize;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Streaming progress of one turn, for a shell to render as it happens.
/// Serializable so app shells can forward events across an IPC boundary.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum TurnEvent {
    TextDelta {
        text: String,
    },
    ThinkingDelta {
        text: String,
    },
    /// The provider encrypted a thinking block instead of streaming it.
    RedactedThinking,
    /// The model requested a tool call (recorded; about to execute).
    ToolCall {
        id: String,
        name: String,
        input: serde_json::Value,
    },
    /// One executed call's result, as fed back to the model.
    ToolResult {
        tool_use_id: String,
        name: String,
        content: String,
        is_error: bool,
    },
    /// The user refused a call, so it never ran.
    ///
    /// There is no matching [`ToolResult`](TurnEvent::ToolResult) for it —
    /// nothing was executed, and a result event would say otherwise. The
    /// session log does record a `ToolResult` with `is_error: true`, because
    /// the model has to be told and a `tool_use` block without a result is
    /// invalid on replay; `reason` is what the shell put in it.
    ToolDenied {
        tool_use_id: String,
        name: String,
        reason: String,
    },
    /// The per-turn tool-round cap was hit: the final round's results are
    /// recorded, but the model gets no further reply this turn.
    RoundLimit {
        rounds: usize,
    },
    /// The model asked to compact and the engine did, once the reply was
    /// finished. The session's projection now restarts from `summary`, so a
    /// shell holding a live transcript buffer has to re-read it.
    Compacted {
        summary: String,
    },
    /// One round's token accounting, as soon as the provider reports it.
    ///
    /// `input_tokens + output_tokens` is what the *next* request will carry
    /// as its prefix, which makes this the live reading a context gauge
    /// wants — not the turn total, which double-counts the prefix once per
    /// round. Shells that only refresh between turns can ignore it and read
    /// the same number off the trailing `AssistantMessage` instead.
    Usage {
        usage: Usage,
    },
    /// The turn's first request, as soon as its `message_start` names what
    /// it read and wrote of the prompt cache (item 1260; Claude Code engine
    /// only): seconds after the send, where [`TurnEvent::Usage`] waits for
    /// the round's end. Sent once per run, for the main thread's first
    /// round; `output_tokens` is 0. The shell's cache-miss toast prices the
    /// miss from it — the re-write, not the run.
    FirstRound {
        usage: Usage,
    },
    /// The context a reply has built so far, live (nightshift backlog 590;
    /// Claude Code engine only). `exact_tokens` is the last exact figure —
    /// a round's `message_start` prompt, or its `message_delta` prompt plus
    /// output — and `estimate_tokens` what has streamed since, counted by
    /// characters (text, tool arguments, tool results). `rough` when
    /// thinking is part of the estimate: Claude Code streams a summary of
    /// it, so its length says little about the tokens it cost. Sent at
    /// each exact figure and as the estimate grows; the turn's trailing
    /// `AssistantMessage` is still the final word.
    ContextLive {
        exact_tokens: u64,
        estimate_tokens: u64,
        rough: bool,
        /// Exact figures seen this turn (1 at the first round's start).
        steps: u32,
        /// Tool-call arguments streamed since the round's start, in
        /// characters (item 829): the model writing its next call, which
        /// the trace shows only once the call is whole.
        writing_chars: u64,
    },
    /// What the Claude Code session has, from the CLI's `system/init` line
    /// — the first line of every turn on that engine (nightshift backlog
    /// 077, 2026-09-16). The provider engine never emits it. Carried as an
    /// event rather than folded into the outcome so the shell has it at
    /// the turn's start, and so a shell that ignores unknown events loses
    /// nothing: MCP servers with their status, the built-in and MCP tool
    /// names, the skills, the slash commands, the agents, the CLI's version
    /// and the permission mode it started in. Under Nightloom's safe mode
    /// the lists are honestly short (measured: no servers, no skills, no
    /// slash commands; the agents and built-in tools stay).
    AgentInit {
        session_id: Option<String>,
        model: Option<String>,
        version: Option<String>,
        permission_mode: Option<String>,
        tools: Vec<String>,
        mcp_servers: Vec<McpServer>,
        slash_commands: Vec<String>,
        skills: Vec<String>,
        agents: Vec<String>,
    },
    /// The CLI's predicted next prompt, after the turn's result (nightshift
    /// backlog 083). Shown as a ghost line in the composer; never sent
    /// unless accepted. Claude Code engine, and only when asked for.
    PromptSuggestion {
        text: String,
    },
    /// A message reached the model mid-turn that is not a tool's result —
    /// a subagent's hand-back, a task's notification, a held message, a note
    /// on stdin (item 1091): the model's next words are a new message, so
    /// the text before it ends here and the text after starts a block of
    /// its own. Claude Code engine only.
    TextBoundary,
    /// A message he sent while the turn ran reached it (nightshift backlog
    /// 328): the CLI took it at its next step. `id` is the window's id for
    /// the queued message; `after` says where, in words ("after Bash",
    /// "after the reply"). Claude Code engine only.
    MessageDelivered {
        id: String,
        text: String,
        after: String,
        /// Its files (backlog 339), for the log; the window has them.
        #[serde(skip)]
        images: Vec<nightloom_core::ImageInput>,
        #[serde(skip)]
        documents: Vec<nightloom_core::DocumentInput>,
    },
    /// The main model passed a message on to a running subagent with
    /// SendMessage (nightshift backlog 339): `agent_id` is the running
    /// agent it named, `ok` whether the CLI accepted it ("queued for
    /// delivery at its next tool round"). Claude Code engine only.
    Relayed {
        to: String,
        agent_id: Option<String>,
        text: String,
        ok: bool,
        detail: String,
    },
    /// The main thread's reply ended while subagents it started still run
    /// (nightshift backlog 329): their descriptions. The turn waits for
    /// them (the CLI wakes the main agent as each ends) unless he stops
    /// them. Claude Code engine only.
    StillRunning {
        tasks: Vec<String>,
    },
    /// Nightloom woke an idle main thread (nightshift backlog 406): a
    /// subagent finished and its report never reached the main agent —
    /// CLI 2.1.309 sends no hand-back for an agent resumed by a message
    /// it took mid-run, and starts no turn for its notification. `text` is
    /// the Nightloom-authored line written to the chat (not his words);
    /// `agents` the descriptions it named. Claude Code engine only.
    Woke {
        text: String,
        agents: Vec<String>,
    },
    /// Nightloom woke an idle main thread for the message's usage cap
    /// (item 538): `text` is the Nightloom-authored line written to the
    /// chat (not his words); `kind` the thresholds it was for (`reserved`,
    /// `near`, `at_cap`, `pace`, `hard`, `raised`), and `usage` when the
    /// usage line rode it (item 938: a band crossed while the main thread
    /// waits on helpers); `pct` the five-hour reading and `cap` the cap,
    /// when one is set. Claude Code engine only. `window` (958) is the
    /// window `pct` and `cap` are of — `five_hour` or `weekly` — when a
    /// wake fired; `None` for the usage line alone (its `pct` is the
    /// five-hour reading).
    BudgetWake {
        text: String,
        kind: Vec<String>,
        pct: Option<u8>,
        cap: Option<u8>,
        window: Option<String>,
    },
    /// The Claude Code CLI is retrying a failed API call (nightshift items
    /// 440 + 441, 2026-10-27): its `system/api_retry` line, one per try.
    /// Live only — a shell keeps **one** status line for the turn and
    /// updates it in place ("Can't reach Claude — retrying (2/10)"); it is
    /// not a notice, so a stalled turn does not end in a stack of toasts.
    /// `error` is the CLI's category (`overloaded`, `rate_limit`,
    /// `authentication_failed`, `server_error`, `cloud_credential_error`,
    /// or `unknown` — what a failed connection, with no HTTP status, is
    /// called); `status` the HTTP status when one came back; `delay_ms`
    /// the wait before the next try; `waited_ms` set when the call timed
    /// out with no response at all. Claude Code engine only.
    Retry {
        attempt: u32,
        max_retries: u32,
        error: Option<String>,
        status: Option<u16>,
        delay_ms: Option<u64>,
        waited_ms: Option<u64>,
    },
    /// A running Bash command's latest output (nightshift item 633): its
    /// last few non-blank lines, as a terminal shows them, whole each time
    /// they change — at most ~3 a second. Read from the CLI's own spool of
    /// the command's output, since its stream carries none while a command
    /// runs. Live only: a shell draws it as the row's passing text and
    /// drops it at the call's result; never logged. Claude Code engine only.
    ToolOutput {
        tool_use_id: String,
        lines: Vec<String>,
    },
    /// An event of a subagent's own turn — one the Claude Code CLI spawned
    /// through its `Agent` tool — carrying the id of the call that spawned
    /// it (2026-09-16, nightshift backlog 075; `--forward-subagent-text`).
    /// `event` is the child's text, thinking, call or result exactly as the
    /// main thread's would be, so a renderer nests it under the parent's
    /// row and a log keeps it against the parent's id; a nested subagent's
    /// parent is itself a child's call. Claude Code engine only.
    Subagent {
        parent_tool_use_id: String,
        event: Box<TurnEvent>,
    },
    /// A subagent's standing, whole, each time it changes (2026-09-17,
    /// nightshift backlog 152): the CLI's `task_started`,
    /// `task_progress` and `task_notification` lines, and each new round
    /// of the child's own messages, keyed by the spawning call's id. A
    /// shell replaces its row by `tool_use_id` — the Running-tasks panel
    /// (type, model, running or done, elapsed, tokens, tool uses) and the
    /// gauge's "+ subagents" line. Claude Code engine only.
    SubagentStatus {
        /// The spawning `Agent` call — the key.
        tool_use_id: String,
        /// The CLI's own id for the task (`agent-<id>.jsonl` on disk).
        task_id: String,
        subagent_type: String,
        description: String,
        /// The task the child was given, as the CLI reports it —
        /// with the brief in front when the hook put it there.
        prompt: String,
        /// `running`, `completed`, `failed`, or whatever the CLI's
        /// `task_notification.status` said.
        status: String,
        background: bool,
        /// The child's model, from its first message.
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// The CLI's figure: the latest round's whole request and
        /// response — what the Claude app's panel shows.
        tokens: u64,
        tool_uses: u32,
        duration_ms: u64,
        /// The translator's sum over the child's rounds: the prompt side
        /// from each round's message, the output from the CLI's totals.
        usage: Usage,
        /// Rounds seen so far — the child's API calls.
        rounds: u32,
    },
}

/// One MCP server as the CLI's init line lists it (see
/// [`TurnEvent::AgentInit`]): measured statuses are `connected`,
/// `pending` and `needs-auth`; the headless reference also names `failed`
/// with an `error` string.
#[derive(Debug, Clone, Default, Serialize)]
pub struct McpServer {
    pub name: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What the user is sending this turn.
///
/// A bare `&str` or `String` converts, so the common text-only call reads the
/// way it always did; attachments are the case that has to say so.
#[derive(Debug, Clone, Default)]
pub struct TurnInput {
    pub text: String,
    pub images: Vec<ImageInput>,
    pub documents: Vec<DocumentInput>,
}

impl From<&str> for TurnInput {
    fn from(text: &str) -> Self {
        Self {
            text: text.to_string(),
            ..Self::default()
        }
    }
}

impl From<String> for TurnInput {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

/// One call from a round with consent already settled, on its way to running.
struct PlannedCall {
    id: String,
    name: String,
    input: serde_json::Value,
    /// The user's reason, when they refused it. Nothing runs.
    denial: Option<String>,
    /// Whether this call may overlap its neighbours: approved, and read-only,
    /// so it cannot change what another call in the round sees.
    concurrent: bool,
}

/// Announce an executed call's result. Denials never reach here — nothing ran,
/// and a `ToolResult` event would say otherwise.
fn emit_result(result: &ContentBlock, on_event: &mut (dyn FnMut(TurnEvent) + Send)) {
    if let ContentBlock::ToolResult {
        tool_use_id,
        name,
        content,
        is_error,
    } = result
    {
        on_event(TurnEvent::ToolResult {
            tool_use_id: tool_use_id.clone(),
            name: name.clone(),
            content: content.clone(),
            is_error: *is_error,
        });
    }
}

/// How a turn ended. `usage` and `stop_reason` cover the whole turn: usage
/// sums every round, stop_reason is the final round's.
#[derive(Debug, Clone, Serialize)]
pub struct TurnOutcome {
    pub interrupted: bool,
    pub stop_reason: Option<String>,
    pub usage: Usage,
}

/// Result of [`Chat::compact`]. `summary` is empty when `interrupted`.
#[derive(Debug, Clone, Serialize)]
pub struct CompactOutcome {
    pub interrupted: bool,
    pub summary: String,
    pub usage: Usage,
}

/// A configured conversation engine: provider + model + tools + knobs. Owns
/// no session — callers pass one per turn, so one `Chat` can serve many.
pub struct Chat {
    pub provider: Box<dyn Provider>,
    pub model: String,
    /// The static, cache-stable preamble. Assemble it once (see
    /// [`crate::prompt::assemble`]) and leave it alone — every byte that
    /// changes between turns costs a full cache miss.
    pub system: SystemPrompt,
    pub thinking: Thinking,
    pub max_tokens: u32,
    pub tools: Vec<Box<dyn Tool>>,
    /// The shell's Tools switch (nightshift item 635), recorded in each
    /// reply's cache key so the window warns when it changes. `None` when
    /// the shell has no such switch; the key then records whether any tool
    /// was offered.
    pub tools_switch: Option<bool>,
    /// How many tool rounds one turn may take before the engine stops it.
    ///
    /// A runaway guard, not a budget, and it was measurably too tight at 8.
    /// The `rename-across-files` eval — four files, one small edit each — took
    /// Gemini 2.5 Flash ten rounds, and at 8 it was cut off mid-task on every
    /// attempt while still working correctly. A cap that truncates ordinary
    /// work is indistinguishable from a model that cannot do it, which is the
    /// worse of the two failures because nothing in the transcript says which
    /// happened. Raised to 24, which still bounds a loop.
    pub max_rounds: usize,
    /// Everything the preamble deliberately can't hold: the clock, the task
    /// list, how full the window is. Rendered fresh each turn onto the tail
    /// of the user's message. Empty disables it.
    pub sidecar: Vec<Box<dyn SidecarPart>>,
    /// The model's input-token limit, for the context gauge. `None` leaves
    /// the gauge reporting usage without a percentage rather than inventing
    /// a limit.
    pub context_limit: Option<u64>,
    /// What this model charges, for the per-exchange cost recorded in the
    /// log. `None` leaves the cost unrecorded rather than recorded as zero;
    /// see [`SessionCost`](nightloom_core::SessionCost).
    pub price: Option<Price>,
    /// Who decides whether a tool call may run. `None` runs everything.
    ///
    /// Allow-by-default is deliberate. The alternative — refusing until a
    /// policy is installed — would silently turn every existing caller
    /// (the CLI, the probe, any embedder) into one whose tools all fail,
    /// and it would do so at runtime rather than at the type level, since
    /// the field has to have a default. A shell that wants a gate installs
    /// one; see [`AutoApprove`](crate::AutoApprove) for the policy nearly
    /// every shell wants.
    pub approver: Option<Arc<dyn Approver>>,
    /// Set when the model holds the `compact_context` tool. Read once per
    /// turn, after the reply lands.
    compact_signal: Option<CompactSignal>,
    /// Whether an unnamed session gets a name at the end of a turn. See
    /// [`Chat::enable_titles`].
    auto_title: bool,
    /// Set when the model holds a tool that runs a nested `Chat` — `task` or
    /// `review`. Refreshed each round so whatever it spawns inherits the live
    /// cancellation token and approval policy. One handle serves both: a
    /// second would be a second thing the round loop has to remember to lend
    /// to, and forgetting is silent — a subagent that never sees a Ctrl-C.
    handle: Option<Arc<TurnHandle>>,
}

/// What an API-engine reply's cache was built with (nightshift item 601),
/// on the terms of [`CacheKey`]: engine `"api"`, the model the request
/// named, and whether it offered tools. The window compares it with the
/// engine and model the next turn goes to; the Claude Code fields that do
/// not exist here (safe mode, Ask, Plan) are off.
///
/// Item 635: also the Tools switch (`tools_switch`, [`Chat::tools_switch`];
/// when the shell set none, whether any tool was offered) and the thinking
/// setting as sent, so the window can warn of a change to either.
pub fn api_cache_key(
    model: &str,
    has_tools: bool,
    tools_switch: Option<bool>,
    thinking: &Thinking,
) -> CacheKey {
    CacheKey {
        engine: "api".into(),
        model: Some(model.to_owned()),
        tools: has_tools,
        safe_mode: false,
        ask: false,
        plan: false,
        tools_switch: Some(tools_switch.unwrap_or(has_tools)),
        thinking: Some(thinking.to_string()),
        browser: None,
    }
}

impl Chat {
    /// This chat's [`api_cache_key`], written on every reply it records.
    fn cache_key(&self) -> CacheKey {
        api_cache_key(
            &self.model,
            !self.tools.is_empty(),
            self.tools_switch,
            &self.thinking,
        )
    }

    pub fn new(provider: Box<dyn Provider>, model: impl Into<String>) -> Self {
        Self {
            provider,
            model: model.into(),
            system: SystemPrompt::default(),
            thinking: Thinking::Default,
            max_tokens: 8192,
            tools: Vec::new(),
            tools_switch: None,
            max_rounds: 24,
            sidecar: sidecar::default_parts(),
            context_limit: None,
            price: None,
            approver: None,
            compact_signal: None,
            auto_title: false,
            handle: None,
        }
    }

    /// Itemize the request this chat would send for `session` right now.
    ///
    /// Built from the same three pieces [`Chat::run_turn`] assembles — the
    /// preamble, the projection, and a freshly rendered sidecar — rather
    /// than from a description of them. A context view that reimplemented
    /// the assembly would be a second thing to keep in step with the engine,
    /// and it would drift in exactly the places worth looking at, since
    /// those are the places the engine is doing something non-obvious.
    ///
    /// The sidecar is rendered as it would be for the *first* round of a
    /// turn, which is the only round it attaches to and, between turns, also
    /// the next thing that will really be sent. It shows up in the view
    /// marked as unremovable: it is regenerated every turn, so there is
    /// nothing in the log to act on.
    pub fn context_view(&self, session: &Session) -> WireView {
        let sidecar = sidecar::render(
            &self.sidecar,
            &SidecarContext {
                session,
                model: &self.model,
                context_limit: self.context_limit,
                can_self_compact: self.compact_signal.is_some(),
            },
        );
        WireView::assemble(
            Some(&self.system),
            session,
            sidecar.as_deref(),
            self.context_limit,
        )
    }

    /// Hand the model the `task` tool: a subagent with its own context
    /// window, whose only output is its final message.
    ///
    /// `factory` builds the sub-`Chat`, because only the shell knows how to
    /// construct a provider. Whatever it returns has its own `task` tool
    /// stripped and inherits this chat's approver, so a factory cannot open
    /// a recursion or a hole around the approval gate by omission — see
    /// [`TurnHandle`].
    pub fn enable_subagents(
        &mut self,
        factory: Arc<dyn Fn() -> Result<Chat, String> + Send + Sync>,
    ) {
        let handle = self.turn_handle();
        self.tools.push(Box::new(Subagent::new(factory, handle)));
    }

    /// Hand the model the `review` tool: an adversarial read of a document it
    /// wrote, by a model that is not this one.
    ///
    /// Each [`Reviewer`] carries its own factory because the whole value is
    /// that the reviewer is *different* — a second prior, and a context that
    /// never saw this conversation. A shell with no second set of credentials
    /// should pass an empty list, which advertises nothing; what it must not
    /// do is hand back a factory for the model under review, since that
    /// returns something shaped like a second opinion that is not one.
    ///
    /// `root` is the workspace, used only to tell the model a path is not
    /// there before spending a provider call finding out.
    ///
    /// The reviewer's tool set is stripped to read-only by the tool itself,
    /// not by the factory — see [`Review::effect`] for what that buys.
    pub fn enable_reviews(&mut self, reviewers: Vec<Reviewer>, root: Root) {
        if reviewers.is_empty() {
            return;
        }
        let handle = self.turn_handle();
        self.tools
            .push(Box::new(Review::new(reviewers, root, handle)));
    }

    /// The lend point for nested chats, created on first use. See
    /// [`Chat::handle`].
    fn turn_handle(&mut self) -> Arc<TurnHandle> {
        self.handle
            .get_or_insert_with(|| Arc::new(TurnHandle::default()))
            .clone()
    }

    /// Hand the model the `compact_context` tool and honour what it asks for.
    ///
    /// Both halves matter and they live in different places, which is why this
    /// is one call rather than a tool the shell can push on its own: the tool
    /// records the request, and the engine — the only thing that knows when a
    /// turn is over — acts on it. Pushing [`CompactContext`] onto `tools`
    /// without wiring the signal here would advertise a capability that
    /// accepts every request and performs none of them.
    ///
    /// It also switches on the context gauge's advice to use it, so the model
    /// is told the tool exists at the moment the number starts to matter.
    pub fn enable_self_compaction(&mut self) {
        let signal = CompactSignal::new();
        self.tools
            .push(Box::new(CompactContext::new(signal.clone())));
        self.compact_signal = Some(signal);
    }

    /// Name a session once, at the end of the first turn that leaves it
    /// with a completed exchange and no name.
    ///
    /// Opt-in rather than always on, because the caller is the one paying:
    /// titling is a second provider request, and switching it on for
    /// everybody would put one at the end of every eval workspace and every
    /// probe, where it buys nothing and spends against the numbers being
    /// measured. A subagent should not have it either — its session is
    /// in-memory and nobody will ever pick it out of a list — which is why
    /// this is a call a shell makes on the chat it built rather than
    /// something `build_chat` turns on for everything it returns.
    ///
    /// It fires on the next turn of a session that has no name, not only on
    /// a new one, so a log written before any of this existed gets a name
    /// the first time it is picked up again.
    pub fn enable_titles(&mut self) {
        self.auto_title = true;
    }

    /// Run one user turn: record it, stream the reply into the session and
    /// `on_event`, execute tool calls and loop their results back to the
    /// provider until it answers in text (capped at `max_rounds`).
    ///
    /// Cancelling the token mid-stream records the partial reply with
    /// pending tool calls stripped (a `tool_use` without a result is invalid
    /// on replay) and returns with `interrupted: true`; a mid-stream error
    /// records the same way, then surfaces as `Err`.
    ///
    /// If the model called `compact_context` during the turn (see
    /// [`enable_self_compaction`](Self::enable_self_compaction)), the session
    /// is compacted here — after the reply is complete, never mid-loop.
    pub async fn run_turn(
        &self,
        session: &mut Session,
        input: impl Into<TurnInput>,
        cancel: &CancellationToken,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<TurnOutcome, ProviderError> {
        self.run_turn_as(session, input.into(), false, cancel, on_event)
            .await
    }

    /// [`run_turn`](Self::run_turn) for a message the phone's voice mode
    /// heard (nightshift backlog 246, wave 3): recorded `spoken`, so the
    /// sidecar carries the "answer for the ear" note (`voice.md`) on this
    /// turn's request and on no later typed one.
    pub async fn run_spoken_turn(
        &self,
        session: &mut Session,
        input: impl Into<TurnInput>,
        cancel: &CancellationToken,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<TurnOutcome, ProviderError> {
        self.run_turn_as(session, input.into(), true, cancel, on_event)
            .await
    }

    async fn run_turn_as(
        &self,
        session: &mut Session,
        input: TurnInput,
        spoken: bool,
        cancel: &CancellationToken,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<TurnOutcome, ProviderError> {
        let outcome = self
            .turn_rounds(session, input, spoken, cancel, on_event)
            .await;
        // Stopped or failed before a word (backlog 361, as the agent
        // engine's): the log says so, rather than leave his message with
        // nothing under it.
        match &outcome {
            Ok(o) if o.interrupted => {
                crate::agent_turn::record_unanswered(session, self.model.clone(), None)
            }
            Err(e) => crate::agent_turn::record_unanswered(
                session,
                self.model.clone(),
                Some(&e.to_string()),
            ),
            Ok(_) => {}
        }
        // The request is taken either way: a compaction the model asked for
        // during a turn that then failed is stale, and leaving the flag up
        // would fire it at the end of the *next* turn instead.
        if self.compact_signal.as_ref().is_some_and(|s| s.take())
            && matches!(&outcome, Ok(o) if !o.interrupted)
        {
            // A failed summarization leaves the session untouched and does
            // not fail the turn, which already succeeded. The model finds the
            // window still full next turn and is advised again — the loop is
            // self-correcting, and losing the reply over it would not be.
            if let Ok(done) = self.compact(session, cancel).await
                && !done.interrupted
            {
                on_event(TurnEvent::Compacted {
                    summary: done.summary,
                });
            }
        }
        // A name for the session, from the exchange that settled what it is
        // about. Failures are silent and deliberately so: a title is a label
        // on a file, the session is still unnamed and will be tried again
        // next turn, and there is no version of "the reply is lost because
        // naming it did not work" that is the right trade.
        // Never for an ephemeral chat (2026-09-15): a name is for a list,
        // and this chat is in none — the call would be paid for nothing.
        if self.auto_title
            && matches!(&outcome, Ok(o) if !o.interrupted)
            && session.title().is_none()
            && session.mode() != nightloom_core::ChatMode::Ephemeral
        {
            let _ = self.title(session, cancel).await;
        }
        outcome
    }

    /// The streaming tool loop itself. [`run_turn`](Self::run_turn) wraps it
    /// to settle a pending compaction at the boundary.
    async fn turn_rounds(
        &self,
        session: &mut Session,
        input: TurnInput,
        spoken: bool,
        cancel: &CancellationToken,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<TurnOutcome, ProviderError> {
        session.record_user_message(input.text, input.images, input.documents, spoken);
        let mut turn_usage = Usage::default();

        for round in 1..=self.max_rounds.max(1) {
            // A turn cancelled while the previous round's tools ran must not
            // open another request. The select below is not enough on its
            // own: both of its branches are ready, so which one wins is a
            // coin flip per event, and a fast stream can win every flip and
            // carry the round — and any compaction it requested — through to
            // completion after the user has already interrupted.
            if cancel.is_cancelled() {
                return Ok(TurnOutcome {
                    interrupted: true,
                    stop_reason: None,
                    usage: turn_usage,
                });
            }
            // Lend this turn's token and approval policy to any nested chat
            // the model spawns — a subagent or a reviewer. Refreshed per round
            // rather than captured at setup so the order a shell configures
            // `Chat` in cannot matter.
            if let Some(handle) = &self.handle {
                handle.lend(cancel, self.approver.clone());
            }
            // Composed per round, but it only lands on round one: the
            // projection attaches it to a trailing *user text* message, and
            // later rounds end in tool results. Rounds 2+ still see round
            // one's copy in the replayed history.
            let sidecar = sidecar::render(
                &self.sidecar,
                &SidecarContext {
                    session,
                    model: &self.model,
                    context_limit: self.context_limit,
                    can_self_compact: self.compact_signal.is_some(),
                },
            );
            let request = ChatRequest {
                model: self.model.clone(),
                system: self.system.clone(),
                messages: session.messages_with_sidecar(sidecar.as_deref()),
                max_tokens: self.max_tokens,
                temperature: None,
                thinking: self.thinking.clone(),
                tools: defs(&self.tools),
            };

            // Blocks are assembled in stream order: Anthropic requires
            // thinking to precede the tool_use it led to, and interleaved
            // thinking means thinking/text/tool_use can alternate within one
            // message. A signature with no visible text still marks a real
            // block (adaptive models can emit only empty deltas); it must be
            // kept for replay.
            fn flush_thinking(
                buf: &mut String,
                blocks: &mut Vec<ContentBlock>,
                signature: Option<String>,
            ) {
                if !buf.is_empty() || signature.is_some() {
                    blocks.push(ContentBlock::Thinking {
                        text: std::mem::take(buf),
                        signature,
                    });
                }
            }
            fn flush_text(buf: &mut String, blocks: &mut Vec<ContentBlock>) {
                if !buf.is_empty() {
                    blocks.push(ContentBlock::Text {
                        text: std::mem::take(buf),
                    });
                }
            }

            // The cache's clock starts here, at the request's start, not
            // when the reply lands (nightshift backlog 063): a round that
            // streams for four minutes leaves one on a five-minute entry.
            let sent_at = chrono::Utc::now();
            // Raced against the Stop (item 466, 2026-10-29): opening covers
            // the connection, the headers and the retry wrapper's backoff,
            // and on bad internet a Stop waited for all of it — a stall of
            // 8 s took 7.8 s to stop. Dropping the open aborts the request.
            let opened = tokio::select! {
                biased;
                _ = cancel.cancelled() => None,
                s = self.provider.stream_chat(request) => Some(s),
            };
            let Some(opened) = opened else {
                return Ok(TurnOutcome {
                    interrupted: true,
                    stop_reason: None,
                    usage: turn_usage,
                });
            };
            let mut stream = opened?;
            let mut blocks = Vec::new();
            let mut text_buf = String::new();
            let mut thinking_buf = String::new();
            let mut usage = Usage::default();
            let mut stop_reason = None;
            let mut calls = Vec::new();
            let mut interrupted = false;
            let mut stream_err = None;

            loop {
                let event = tokio::select! {
                    _ = cancel.cancelled() => {
                        interrupted = true;
                        break;
                    }
                    next = stream.next() => match next {
                        Some(Ok(event)) => event,
                        Some(Err(e)) => {
                            stream_err = Some(e);
                            break;
                        }
                        None => break,
                    },
                };
                match event {
                    StreamEvent::TextDelta(delta) => {
                        // Signed thinking was already flushed by
                        // ThinkingSignature; this closes unsigned thinking
                        // when text starts.
                        flush_thinking(&mut thinking_buf, &mut blocks, None);
                        on_event(TurnEvent::TextDelta {
                            text: delta.clone(),
                        });
                        text_buf.push_str(&delta);
                    }
                    StreamEvent::ThinkingDelta(delta) => {
                        flush_text(&mut text_buf, &mut blocks);
                        on_event(TurnEvent::ThinkingDelta {
                            text: delta.clone(),
                        });
                        thinking_buf.push_str(&delta);
                    }
                    StreamEvent::ThinkingSignature(sig) => {
                        flush_thinking(&mut thinking_buf, &mut blocks, Some(sig));
                    }
                    StreamEvent::RedactedThinking { data } => {
                        flush_thinking(&mut thinking_buf, &mut blocks, None);
                        flush_text(&mut text_buf, &mut blocks);
                        on_event(TurnEvent::RedactedThinking);
                        blocks.push(ContentBlock::RedactedThinking { data });
                    }
                    StreamEvent::ToolUse {
                        id,
                        name,
                        input,
                        signature,
                    } => {
                        flush_thinking(&mut thinking_buf, &mut blocks, None);
                        flush_text(&mut text_buf, &mut blocks);
                        on_event(TurnEvent::ToolCall {
                            id: id.clone(),
                            name: name.clone(),
                            input: input.clone(),
                        });
                        // The signature is recorded but never rendered: it is
                        // a wire artifact the next round has to hand back,
                        // not something a shell has any use for.
                        blocks.push(ContentBlock::ToolUse {
                            id: id.clone(),
                            name: name.clone(),
                            input: input.clone(),
                            signature,
                        });
                        calls.push((id, name, input));
                    }
                    // Invisible to shells — it carries no text — but it has
                    // to land between the thinking it summarizes and the
                    // call it led to, which is why it is a block and not a
                    // field on the message.
                    StreamEvent::ReasoningRef { id } => {
                        flush_thinking(&mut thinking_buf, &mut blocks, None);
                        flush_text(&mut text_buf, &mut blocks);
                        blocks.push(ContentBlock::ReasoningRef { id });
                    }
                    StreamEvent::Usage(u) => usage = u,
                    StreamEvent::End { stop_reason: r } => stop_reason = r,
                    _ => {}
                }
            }
            // Cancel the in-flight request before touching the session.
            drop(stream);

            flush_thinking(&mut thinking_buf, &mut blocks, None);
            flush_text(&mut text_buf, &mut blocks);
            turn_usage.add(usage);
            on_event(TurnEvent::Usage { usage });

            if interrupted || stream_err.is_some() {
                // These calls will never get results, and a tool_use without
                // a result is invalid on replay — drop them from the record.
                // The thinking/text streamed so far is kept.
                blocks.retain(|b| !matches!(b, ContentBlock::ToolUse { .. }));
                if !blocks.is_empty() {
                    let reason = if interrupted { "interrupted" } else { "error" };
                    let cost = self.price.map(|p| p.cost(&usage));
                    session.record_assistant_keyed(
                        &self.model,
                        blocks,
                        Some(reason.into()),
                        usage,
                        cost,
                        sent_at,
                        self.provider.cache_ttl(),
                        Some(self.cache_key()),
                    );
                }
                if let Some(e) = stream_err {
                    return Err(e);
                }
                return Ok(TurnOutcome {
                    interrupted: true,
                    stop_reason: None,
                    usage: turn_usage,
                });
            }

            // A tool-only response has no text; recording an empty text
            // block would replay as one, which providers reject. An entirely
            // empty reply still records one.
            if calls.is_empty()
                && !blocks
                    .iter()
                    .any(|b| matches!(b, ContentBlock::Text { .. }))
            {
                blocks.push(ContentBlock::Text {
                    text: String::new(),
                });
            }
            // Per round, not per turn: a tool loop bills each round, and the
            // last one's usage is not the turn's total. The cache lifetime
            // is the adapter's when the usage does not name one, since the
            // adapter is what asked for the cache and with what `ttl`.
            let cost = self.price.map(|p| p.cost(&usage));
            session.record_assistant_keyed(
                &self.model,
                blocks,
                stop_reason.clone(),
                usage,
                cost,
                sent_at,
                self.provider.cache_ttl(),
                Some(self.cache_key()),
            );

            if calls.is_empty() {
                return Ok(TurnOutcome {
                    interrupted: false,
                    stop_reason,
                    usage: turn_usage,
                });
            }
            // Execute even on the last round so no call is left without a
            // result in the session; just don't go back to the provider.
            // Approval is asked for on this round too, for the same reason:
            // the call runs, so the user gets to stop it.
            // Item 1305: this chat's approval rules, read at each call.
            let rules = crate::agent::engine_rules::places(session.log_path());
            let plan = self.plan_round(calls, &rules, on_event).await;
            for result in self.execute(plan, cancel, on_event).await {
                session.record_tool_result(&result);
            }
            // Some tools write conversation state rather than just returning
            // a result to read once (the task list). Fold that into the log
            // now, so the next round's sidecar renders it.
            for tool in &self.tools {
                for event in tool.drain_events() {
                    session.record(event);
                }
            }
            if round == self.max_rounds.max(1) {
                on_event(TurnEvent::RoundLimit {
                    rounds: self.max_rounds,
                });
                return Ok(TurnOutcome {
                    interrupted: false,
                    stop_reason,
                    usage: turn_usage,
                });
            }
        }
        unreachable!("every round either returns or continues the tool loop")
    }

    /// Settle consent for one round's calls, in the order the model made them.
    ///
    /// Sequential, deliberately, and it stays that way even though execution
    /// no longer is: a shell asked for three approvals at once has no sensible
    /// rendering, and the user should be shown the calls in the order the
    /// model asked for them rather than in whatever order three prompts
    /// happened to resolve.
    async fn plan_round(
        &self,
        calls: Vec<(String, String, serde_json::Value)>,
        rules: &crate::approval_rules::Places,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Vec<PlannedCall> {
        let mut plan = Vec::with_capacity(calls.len());
        for (id, name, input) in calls {
            let denial = self.decide(&id, &name, &input, rules).await;
            if let Some(reason) = &denial {
                on_event(TurnEvent::ToolDenied {
                    tool_use_id: id.clone(),
                    name: name.clone(),
                    reason: reason.clone(),
                });
            }
            // Read-only is the whole test, and it is the classification the
            // approval gate already sorts on rather than a second axis every
            // future tool has to answer. A refused call is never concurrent
            // because it never runs.
            let concurrent =
                denial.is_none() && matches!(effect_of(&self.tools, &name), Some(Effect::ReadOnly));
            plan.push(PlannedCall {
                id,
                name,
                input,
                denial,
                concurrent,
            });
        }
        plan
    }

    /// Run a planned round, returning its results in call order.
    ///
    /// A *run of adjacent read-only calls* overlaps; everything else keeps its
    /// position and runs alone. Adjacency is the load-bearing half. Hoisting
    /// every read to the front of the round would be faster still and would
    /// reorder a round that reads what another call in that same round writes,
    /// turning a slow answer into a wrong one — where adjacent reads cannot
    /// affect what each other sees, so overlapping them changes nothing but
    /// the clock.
    ///
    /// Mutating calls stay serial for the reason the two failures are not
    /// symmetric: two `edit_file` calls racing on one file silently lose an
    /// edit, while run one after another the second fails loudly with an
    /// `old_string` that no longer matches, which the model can see and act
    /// on. A tool this engine cannot classify (a hallucinated name, anything
    /// arriving over MCP) is serial by the same default that makes it
    /// `Mutating`.
    ///
    /// The turn's token goes down to every call, and the engine does *not*
    /// race the calls against it. A tool that is dropped part way through
    /// never produces a result, and a `tool_use` with no `tool_result` is
    /// rejected on replay by every provider — the same invalid shape
    /// `orphan_marker` exists to repair after a crash, which would be a
    /// strange thing to manufacture on purpose in response to a Ctrl-C. So
    /// an interrupted round still finishes and still records a result for
    /// everything it started; what the token buys is that those results
    /// arrive in milliseconds rather than at the end of a ten-minute build.
    async fn execute(
        &self,
        plan: Vec<PlannedCall>,
        cancel: &CancellationToken,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Vec<ContentBlock> {
        let mut results = Vec::with_capacity(plan.len());
        let mut batch: Vec<PlannedCall> = Vec::new();
        for call in plan {
            if call.concurrent {
                batch.push(call);
                continue;
            }
            self.drain_batch(&mut batch, &mut results, cancel, on_event)
                .await;
            // A refusal was already announced as `ToolDenied` when consent was
            // settled, and must not also arrive as a `ToolResult`: nothing
            // ran, so a result event would be a lie, and a shell with a live
            // buffer closes the pending call on one or the other.
            let denied = call.denial.is_some();
            let result = self.run_one(call, cancel).await;
            if !denied {
                emit_result(&result, on_event);
            }
            results.push(result);
        }
        self.drain_batch(&mut batch, &mut results, cancel, on_event)
            .await;
        results
    }

    /// Run everything gathered so far at once, appending results in order.
    async fn drain_batch(
        &self,
        batch: &mut Vec<PlannedCall>,
        results: &mut Vec<ContentBlock>,
        cancel: &CancellationToken,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) {
        let batch = std::mem::take(batch);
        if batch.is_empty() {
            return;
        }
        let done =
            futures::future::join_all(batch.into_iter().map(|call| self.run_one(call, cancel)))
                .await;
        // Emitted after the batch rather than as each call lands, so the
        // events a shell renders stay in the order the model called them.
        // What that costs is the difference between the fastest and the
        // slowest read in one batch, which is not a difference anybody sees.
        for result in done {
            emit_result(&result, on_event);
            results.push(result);
        }
    }

    /// One call: the refusal it already collected, or the tool.
    async fn run_one(&self, call: PlannedCall, cancel: &CancellationToken) -> ContentBlock {
        let PlannedCall {
            id,
            name,
            input,
            denial,
            ..
        } = call;
        match denial {
            // Recorded like any failed call, even though nothing ran: the
            // model has to be told, and the tool_use block needs the matching
            // result replay requires.
            Some(reason) => {
                let content = denial_message(&name, &reason);
                ContentBlock::ToolResult {
                    tool_use_id: id,
                    name,
                    content,
                    is_error: true,
                }
            }
            None => run_tool(&self.tools, &id, &name, input, cancel).await,
        }
    }

    /// Put one call to the approver, if there is one. `Some(reason)` means
    /// refused — the reason is the shell's, verbatim, and may be empty.
    ///
    /// A name that matches no registered tool is never asked about: there is
    /// nothing to consent to, and [`run_tool`] already tells the model it
    /// hallucinated the tool.
    ///
    /// His approval rules come first (item 1305), as a Claude chat's hook
    /// reads them: a block refuses in the rule's words without a card, an
    /// allow runs it unasked where the card is his, an ask goes to the card
    /// past any remembered "always".
    async fn decide(
        &self,
        id: &str,
        name: &str,
        input: &serde_json::Value,
        rules: &crate::approval_rules::Places,
    ) -> Option<String> {
        use crate::agent::engine_rules::{self, Ruled};
        let approver = self.approver.as_ref()?;
        let effect = effect_of(&self.tools, name)?;
        let call = PendingCall {
            id,
            name,
            input,
            effect,
        };
        let decision = match engine_rules::decide(rules, &engine_rules::api_calls(name, input)) {
            Ruled::Block(why) => return Some(why),
            Ruled::Allow if approver.follows_rules() => return None,
            Ruled::Ask => approver.approve_asked(&call).await,
            _ => approver.approve(&call).await,
        };
        match decision {
            // `AllowAlways` is a promise about later calls that only the
            // policy can keep; here it is simply a yes.
            Decision::Allow | Decision::AllowAlways => None,
            Decision::Deny(reason) => Some(reason),
        }
    }

    /// Compact the session: ask the model for a briefing-style summary of the
    /// conversation so far and record it as a [`SessionEvent::Compaction`],
    /// after which the provider projection restarts from the summary. The
    /// summarization request runs without thinking or tools.
    ///
    /// Nothing is recorded on cancellation (`interrupted: true`) or error —
    /// a partial summary would silently lose context.
    ///
    /// [`SessionEvent::Compaction`]: nightloom_core::SessionEvent::Compaction
    pub async fn compact(
        &self,
        session: &mut Session,
        cancel: &CancellationToken,
    ) -> Result<CompactOutcome, ProviderError> {
        let mut messages = session.messages();
        if !messages.iter().any(|m| m.role == Role::Assistant) {
            return Err(ProviderError::Config(
                "nothing to compact: the session has no completed exchanges".into(),
            ));
        }
        messages.push(Message::user(COMPACT_PROMPT));

        let request = ChatRequest {
            model: self.model.clone(),
            // Deliberately bare: the summarizer is not the assistant, and a
            // preamble telling it who to be only skews the summary.
            system: SystemPrompt::default(),
            messages,
            max_tokens: self.max_tokens,
            temperature: None,
            thinking: Thinking::Default,
            tools: Vec::new(),
        };
        // Raced against the Stop, as a turn's open is (item 466).
        let opened = tokio::select! {
            biased;
            _ = cancel.cancelled() => None,
            s = self.provider.stream_chat(request) => Some(s),
        };
        let Some(opened) = opened else {
            return Ok(CompactOutcome {
                interrupted: true,
                summary: String::new(),
                usage: Usage::default(),
            });
        };
        let mut stream = opened?;
        let mut summary = String::new();
        let mut usage = Usage::default();
        loop {
            let event = tokio::select! {
                _ = cancel.cancelled() => {
                    return Ok(CompactOutcome {
                        interrupted: true,
                        summary: String::new(),
                        usage,
                    });
                }
                next = stream.next() => match next {
                    Some(Ok(event)) => event,
                    Some(Err(e)) => return Err(e),
                    None => break,
                },
            };
            match event {
                StreamEvent::TextDelta(delta) => summary.push_str(&delta),
                StreamEvent::Usage(u) => usage = u,
                _ => {}
            }
        }
        let summary = summary.trim().to_string();
        if summary.is_empty() {
            return Err(ProviderError::Parse(
                "empty summary from provider; session left unchanged".into(),
            ));
        }
        session.record_compaction(&summary);
        Ok(CompactOutcome {
            interrupted: false,
            summary,
            usage,
        })
    }

    /// Name this session from its first exchange, recording the result as a
    /// [`SessionEvent::Title`].
    ///
    /// The *first* exchange, not the conversation so far, and that is the
    /// whole shape of it. A title answers "which chat was that", a question
    /// already settled once the model has replied once — so titling from the
    /// full history would cost more every turn it fired and would make the
    /// name depend on when it happened to run rather than on what the
    /// conversation is. Two clipped excerpts is the entire request.
    ///
    /// Runs bare like [`compact`](Self::compact): no preamble, no sidecar,
    /// no tools, no thinking. `Ok(None)` means cancelled, with the session
    /// left unnamed; a model that spends its whole allowance thinking and
    /// returns no text is an `Err` for the same reason, and both are
    /// recoverable by the session simply staying nameless until next turn.
    ///
    /// [`SessionEvent::Title`]: nightloom_core::SessionEvent::Title
    pub async fn title(
        &self,
        session: &mut Session,
        cancel: &CancellationToken,
    ) -> Result<Option<String>, ProviderError> {
        let Some(excerpt) = first_exchange(session) else {
            return Err(ProviderError::Config(
                "nothing to title: the session has no completed exchanges".into(),
            ));
        };

        let request = ChatRequest {
            model: self.model.clone(),
            system: SystemPrompt::default(),
            messages: vec![Message::user(format!("{TITLE_PROMPT}\n\n{excerpt}"))],
            // Room for a model that thinks before answering, which some hosts
            // do by default; the answer itself is six words.
            max_tokens: TITLE_MAX_TOKENS,
            temperature: None,
            thinking: Thinking::Default,
            tools: Vec::new(),
        };
        let mut stream = self.provider.stream_chat(request).await?;
        let mut raw = String::new();
        loop {
            let event = tokio::select! {
                _ = cancel.cancelled() => return Ok(None),
                next = stream.next() => match next {
                    Some(Ok(event)) => event,
                    Some(Err(e)) => return Err(e),
                    None => break,
                },
            };
            if let StreamEvent::TextDelta(delta) = event {
                raw.push_str(&delta);
            }
        }

        let title = clean_title(&raw);
        if title.is_empty() {
            return Err(ProviderError::Parse(
                "empty title from provider; session left unnamed".into(),
            ));
        }
        session.record_title_by(&title, nightloom_core::TitleBy::Model);
        Ok(Some(title))
    }
}

/// The first user message and the first assistant reply as plain text,
/// clipped — or `None` when there is no reply yet, which is the same test
/// [`Chat::compact`] makes and for the same reason: there is nothing to
/// summarize or to name until the model has said something.
///
/// Read off the *projection* rather than the raw log, so a compacted session
/// is named from its summary rather than from history the model can no
/// longer see. Images are skipped: `Message::text` takes text blocks only,
/// and an uncaptioned attachment leaves the assistant's reply to name the
/// turn on its own.
fn first_exchange(session: &Session) -> Option<String> {
    let messages = session.messages();
    let first = |role: Role| -> String {
        messages
            .iter()
            .find(|m| m.role == role)
            .map(Message::text)
            .unwrap_or_default()
    };
    if !messages.iter().any(|m| m.role == Role::Assistant) {
        return None;
    }
    let asked = one_line(&first(Role::User), TITLE_EXCERPT);
    let replied = one_line(&first(Role::Assistant), TITLE_EXCERPT);
    Some(format!("User: {asked}\n\nAssistant: {replied}"))
}

/// Trim a model's answer down to a name.
///
/// They answer this question well and package it variously: quoted, bolded,
/// with a trailing period, occasionally with a line of commentary under it.
/// Taking the first non-empty line and stripping the wrapping is cheaper
/// than a stricter prompt and, unlike a validator, does not throw away a
/// good title over its punctuation.
fn clean_title(raw: &str) -> String {
    let line = raw.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let stripped = line
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '\u{201c}' | '\u{201d}' | '*' | '#'))
        .trim()
        .trim_end_matches(['.', ':']);
    one_line(stripped, TITLE_MAX_CHARS)
}

/// The instruction, sent as the whole request alongside the excerpt.
const TITLE_PROMPT: &str = "Name the conversation below, for a list of saved \
chats. At most six words. Say what it is about, using the user's own words \
for it where they gave you any, and prefer the specific noun to the general \
one. Write the title by itself: no quotes, no trailing period, no preamble.";

/// How much of each side of the first exchange the namer is shown.
const TITLE_EXCERPT: usize = 600;

/// Long enough for a model that thinks before it answers.
const TITLE_MAX_TOKENS: u32 = 512;

/// A name, not a sentence — and a column in a sidebar.
const TITLE_MAX_CHARS: usize = 60;

/// The summarization instruction appended as the final user message when
/// compacting.
const COMPACT_PROMPT: &str = "Summarize this conversation so far as a briefing \
for someone who will continue it: the user's goals, key facts and decisions, \
relevant details from tool results, open questions, and the current state. Be \
thorough but do not pad; write only the summary, with no preamble or \
commentary.";

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::approval::AutoApprove;
    use crate::tools::TodoWrite;
    use nightloom_core::TodoStatus;
    use nightloom_core::tool::{Effect, RESULT_LIMIT};
    use nightloom_core::{CacheTtl, EventStream, SessionEvent, ToolDef};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    /// Yields one scripted stream per `stream_chat` call, in order, and keeps
    /// every request it was handed so tests can assert on what actually went
    /// over the wire.
    struct Scripted {
        scripts: Mutex<Vec<Vec<StreamEvent>>>,
        seen: Arc<Mutex<Vec<ChatRequest>>>,
        /// What this pretend adapter caches with when a reply does not
        /// say; `None` like any host the crate cannot vouch for.
        cache_ttl: Option<CacheTtl>,
    }

    type Seen = Arc<Mutex<Vec<ChatRequest>>>;

    impl Scripted {
        fn provider(scripts: Vec<Vec<StreamEvent>>) -> Box<dyn Provider> {
            Self::recording(scripts).0
        }

        fn recording(scripts: Vec<Vec<StreamEvent>>) -> (Box<dyn Provider>, Seen) {
            let seen: Seen = Arc::new(Mutex::new(Vec::new()));
            let provider = Box::new(Self {
                scripts: Mutex::new(scripts),
                seen: Arc::clone(&seen),
                cache_ttl: None,
            });
            (provider, seen)
        }

        fn caching(scripts: Vec<Vec<StreamEvent>>, ttl: CacheTtl) -> Box<dyn Provider> {
            Box::new(Self {
                scripts: Mutex::new(scripts),
                seen: Arc::new(Mutex::new(Vec::new())),
                cache_ttl: Some(ttl),
            })
        }
    }

    #[async_trait::async_trait]
    impl Provider for Scripted {
        fn name(&self) -> &'static str {
            "scripted"
        }

        fn cache_ttl(&self) -> Option<CacheTtl> {
            self.cache_ttl
        }

        async fn stream_chat(&self, request: ChatRequest) -> Result<EventStream, ProviderError> {
            self.seen.lock().unwrap().push(request);
            let mut scripts = self.scripts.lock().unwrap();
            assert!(!scripts.is_empty(), "provider called more than scripted");
            let events = scripts.remove(0);
            Ok(Box::pin(futures::stream::iter(events.into_iter().map(Ok))))
        }
    }

    pub(crate) fn tool_call(name: &str, input: serde_json::Value) -> Vec<StreamEvent> {
        vec![
            StreamEvent::ToolUse {
                id: "c1".into(),
                name: name.into(),
                input,
                signature: None,
            },
            StreamEvent::End {
                stop_reason: Some("tool_use".into()),
            },
        ]
    }

    /// A round of several calls, the shape a model emits when it decides the
    /// work is independent.
    fn tool_calls(calls: &[(&str, &str)]) -> Vec<StreamEvent> {
        let mut events: Vec<StreamEvent> = calls
            .iter()
            .map(|(id, name)| StreamEvent::ToolUse {
                id: (*id).into(),
                name: (*name).into(),
                input: json!({ "msg": id }),
                signature: None,
            })
            .collect();
        events.push(StreamEvent::End {
            stop_reason: Some("tool_use".into()),
        });
        events
    }

    pub(crate) fn says(text: &str) -> Vec<StreamEvent> {
        vec![
            StreamEvent::TextDelta(text.into()),
            StreamEvent::End {
                stop_reason: Some("end_turn".into()),
            },
        ]
    }

    /// Text of the last message in a captured request.
    /// A `Chat` over the scripted provider, for another module's tests to
    /// drive a real turn against. The mocking layer stays in one place; see
    /// the crate conventions.
    pub(crate) fn chat_scripted(scripts: Vec<Vec<StreamEvent>>) -> Chat {
        Chat::new(Scripted::provider(scripts), "scripted-model")
    }

    /// The same, plus every request the provider was handed, for a test in
    /// another module that has to assert on what a pass put in front of
    /// the model rather than only on what came back.
    pub(crate) fn chat_recording(scripts: Vec<Vec<StreamEvent>>) -> (Chat, Seen) {
        let (provider, seen) = Scripted::recording(scripts);
        (Chat::new(provider, "scripted-model"), seen)
    }

    /// Every message text of every recorded request, joined — the whole of
    /// what the model was ever shown.
    pub(crate) fn all_text(seen: &Seen) -> String {
        seen.lock()
            .unwrap()
            .iter()
            .flat_map(|r| r.messages.iter().map(|m| m.text()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn tail_text(requests: &[ChatRequest], i: usize) -> String {
        requests[i].messages.last().unwrap().text()
    }

    /// Yields its events, then never terminates — for cancellation tests.
    struct Stall(Mutex<Vec<StreamEvent>>);

    #[async_trait::async_trait]
    impl Provider for Stall {
        fn name(&self) -> &'static str {
            "stall"
        }

        async fn stream_chat(&self, _: ChatRequest) -> Result<EventStream, ProviderError> {
            let events = std::mem::take(&mut *self.0.lock().unwrap());
            Ok(Box::pin(
                futures::stream::iter(events.into_iter().map(Ok)).chain(futures::stream::pending()),
            ))
        }
    }

    /// Streams a text delta, then dies mid-stream.
    struct Erroring;

    #[async_trait::async_trait]
    impl Provider for Erroring {
        fn name(&self) -> &'static str {
            "erroring"
        }

        async fn stream_chat(&self, _: ChatRequest) -> Result<EventStream, ProviderError> {
            Ok(Box::pin(futures::stream::iter(vec![
                Ok(StreamEvent::TextDelta("half".into())),
                Err(ProviderError::Transport("connection reset".into())),
            ])))
        }
    }

    /// A provider that cannot be reached (backlog 361): the request fails
    /// before a single event.
    struct Unreachable;

    #[async_trait::async_trait]
    impl Provider for Unreachable {
        fn name(&self) -> &'static str {
            "unreachable"
        }

        async fn stream_chat(&self, _: ChatRequest) -> Result<EventStream, ProviderError> {
            Err(ProviderError::Transport(
                "can't reach the API server".into(),
            ))
        }
    }

    struct Echo;

    #[async_trait::async_trait]
    impl Tool for Echo {
        fn def(&self) -> ToolDef {
            ToolDef {
                name: "echo".into(),
                description: "echo the msg argument".into(),
                input_schema: json!({ "type": "object" }),
            }
        }

        async fn call(
            &self,
            input: serde_json::Value,
            _cancel: &CancellationToken,
        ) -> Result<String, String> {
            Ok(input["msg"].as_str().unwrap_or_default().to_string())
        }
    }

    /// A second mutating tool, so a per-tool approval can be shown not to
    /// cover its neighbour.
    struct Shout;

    #[async_trait::async_trait]
    impl Tool for Shout {
        fn def(&self) -> ToolDef {
            ToolDef {
                name: "shout".into(),
                description: "echo the msg argument, loudly".into(),
                input_schema: json!({ "type": "object" }),
            }
        }

        async fn call(
            &self,
            input: serde_json::Value,
            _cancel: &CancellationToken,
        ) -> Result<String, String> {
            Ok(input["msg"].as_str().unwrap_or_default().to_uppercase())
        }
    }

    /// A tool that only reports its name, for asserting on what a sub-chat
    /// was actually offered.
    struct Named(&'static str);

    #[async_trait::async_trait]
    impl Tool for Named {
        fn def(&self) -> ToolDef {
            ToolDef {
                name: self.0.into(),
                description: "a tool".into(),
                input_schema: json!({ "type": "object" }),
            }
        }

        async fn call(
            &self,
            _input: serde_json::Value,
            _cancel: &CancellationToken,
        ) -> Result<String, String> {
            Ok("ran".into())
        }
    }

    /// Only the subagent's final message crosses back — that is the whole
    /// bargain, and the reason the sub-session is never logged.
    #[tokio::test]
    async fn a_subagent_returns_only_its_final_answer() {
        let (provider, _) = Scripted::recording(vec![
            tool_call("task", json!({"prompt": "go find out"})),
            says("the parent's reply"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.enable_subagents(Arc::new(|| {
            Ok(Chat::new(
                Scripted::provider(vec![tool_call("peek", json!({})), says("  THE ANSWER  ")]),
                "sub-model",
            ))
        }));
        // The sub-chat above calls `peek`, which it does not have; that is
        // deliberate — the failure is the subagent's to handle and must not
        // reach the parent, which sees only the final text.
        let mut session = Session::new();
        let (_, events) = run(&chat, &mut session, "question").await;

        let result = events.iter().find_map(|e| match e {
            TurnEvent::ToolResult { name, content, .. } if name == "task" => Some(content.clone()),
            _ => None,
        });
        assert_eq!(result.as_deref(), Some("THE ANSWER"));

        // The parent's log holds one exchange plus the task result — none of
        // the subagent's own turns.
        assert!(
            !session
                .events()
                .iter()
                .any(|e| matches!(e, SessionEvent::AssistantMessage { model, .. } if model == "sub-model")),
            "the subagent's turns leaked into the parent log"
        );
    }

    /// A subagent that can spawn subagents recurses until something runs out,
    /// and a fresh window is the point anyway — so the tool is stripped from
    /// whatever the factory hands back, rather than trusted not to be there.
    #[tokio::test]
    async fn a_subagent_is_not_offered_the_task_tool() {
        let (sub_provider, sub_seen) = Scripted::recording(vec![says("done")]);
        let sub_provider = Mutex::new(Some(sub_provider));
        let (provider, _) =
            Scripted::recording(vec![tool_call("task", json!({"prompt": "go"})), says("ok")]);
        let mut chat = Chat::new(provider, "test-model");
        chat.enable_subagents(Arc::new(move || {
            let mut sub = Chat::new(
                sub_provider.lock().unwrap().take().expect("one spawn"),
                "sub-model",
            );
            // A factory that hands back the parent's whole tool set — the
            // mistake the stripping exists to survive.
            sub.tools = vec![Box::new(Named("task")), Box::new(Named("grep"))];
            Ok(sub)
        }));
        run(&chat, &mut Session::new(), "question").await.0.unwrap();

        let offered: Vec<String> = sub_seen.lock().unwrap()[0]
            .tools
            .iter()
            .map(|t| t.name.clone())
            .collect();
        assert_eq!(offered, ["grep"], "the subagent was offered a task tool");
    }

    /// Without this the `task` tool is a door beside the approval gate: the
    /// model could reach every mutating tool by asking a subagent to run it.
    #[tokio::test]
    async fn a_subagent_inherits_the_approval_policy() {
        // Allow the spawn, refuse what the subagent then tries: the gate has
        // to bite *inside* the subagent, not merely at its front door.
        let (gate, asked) = Gate::new(|name| match name {
            "task" => Decision::Allow,
            _ => Decision::Deny("not this time".into()),
        });
        let (provider, _) =
            Scripted::recording(vec![tool_call("task", json!({"prompt": "go"})), says("ok")]);
        let mut chat = Chat::new(provider, "test-model");
        chat.approver = Some(gate);
        chat.enable_subagents(Arc::new(|| {
            let mut sub = Chat::new(
                Scripted::provider(vec![
                    tool_call("echo", json!({"msg": "hi"})),
                    says("finished anyway"),
                ]),
                "sub-model",
            );
            sub.tools = vec![Box::new(Echo)];
            Ok(sub)
        }));
        run(&chat, &mut Session::new(), "question").await.0.unwrap();

        // Both the parent's `task` call and the subagent's `echo` call were
        // put to the same policy — the second is the one that matters.
        assert_eq!(*asked.lock().unwrap(), ["task", "echo"]);
    }

    /// The whole point of routing compaction through a tool: it must land
    /// *after* the reply, not in the middle of the loop that produced it.
    #[tokio::test]
    async fn a_requested_compaction_runs_once_the_reply_is_done() {
        let (provider, seen) = Scripted::recording(vec![
            tool_call("compact_context", json!({})),
            says("here is the answer"),
            says("SUMMARY OF EVERYTHING"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.enable_self_compaction();
        let mut session = Session::new();
        let (out, events) = run(&chat, &mut session, "question").await;
        assert!(!out.unwrap().interrupted);

        // Three requests: the call, the reply, then the summarizer — in that
        // order. A compaction that fired mid-loop would have summarized a
        // conversation the model had not finished having.
        assert_eq!(seen.lock().unwrap().len(), 3);
        assert!(
            matches!(events.last(), Some(TurnEvent::Compacted { summary }) if summary == "SUMMARY OF EVERYTHING"),
            "{events:?}"
        );

        // The reply survives compaction in the log even though the model can
        // no longer see it: the log is the source of truth, the projection is
        // what got shortened.
        assert!(matches!(
            session.events().last(),
            Some(SessionEvent::Compaction { .. })
        ));
        let projected = session.messages();
        assert_eq!(projected.len(), 1);
        assert!(projected[0].text().contains("SUMMARY OF EVERYTHING"));
    }

    /// The tool has to be wired, not merely constructed: a shell that pushes
    /// `CompactContext` itself gets a tool that accepts every request and
    /// honours none, so `enable_self_compaction` is the only way in.
    #[tokio::test]
    async fn without_enabling_it_the_tool_is_not_offered() {
        let (provider, seen) = Scripted::recording(vec![says("hi")]);
        let chat = Chat::new(provider, "test-model");
        let mut session = Session::new();
        run(&chat, &mut session, "question").await.0.unwrap();
        let requests = seen.lock().unwrap();
        assert!(
            !requests[0]
                .tools
                .iter()
                .any(|t| t.name == "compact_context"),
            "compact_context offered without being enabled"
        );
    }

    /// An interrupted turn drops the request rather than carrying it into the
    /// next one, where it would compact a conversation nobody asked to lose.
    #[tokio::test]
    async fn a_cancelled_turn_discards_the_compaction_request() {
        let provider = Scripted::provider(vec![
            tool_call("compact_context", json!({})),
            says("reply"),
            says("SUMMARY"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.enable_self_compaction();
        let mut session = Session::new();

        // Cancel from the callback, the moment the tool has actually run —
        // pre-cancelling would race the tool call and could pass without ever
        // raising the request the test is about.
        let cancel = CancellationToken::new();
        let mut events = Vec::new();
        chat.run_turn(&mut session, "q", &cancel, &mut |e| {
            if matches!(e, TurnEvent::ToolResult { .. }) {
                cancel.cancel();
            }
            events.push(e);
        })
        .await
        .unwrap();
        assert!(
            events.iter().any(
                |e| matches!(e, TurnEvent::ToolResult { name, .. } if name == "compact_context")
            ),
            "the tool never ran, so the test proves nothing: {events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, TurnEvent::Compacted { .. }))
        );

        // And the stale request must not fire at the end of the next turn.
        let mut events = Vec::new();
        let cancel = CancellationToken::new();
        chat.run_turn(&mut session, "q2", &cancel, &mut |e| events.push(e))
            .await
            .unwrap();
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, TurnEvent::Compacted { .. })),
            "a request from a cancelled turn leaked into the next one"
        );
        assert!(
            !session
                .events()
                .iter()
                .any(|e| matches!(e, SessionEvent::Compaction { .. })),
            "session was compacted despite the request being cancelled"
        );
    }

    #[tokio::test]
    async fn the_sidecar_rides_the_first_round_and_stays_out_of_the_log() {
        let (provider, seen) =
            Scripted::recording(vec![tool_call("echo", json!({"msg": "hi"})), says("done")]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        let mut session = Session::new();
        run(&chat, &mut session, "question").await.0.unwrap();

        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 2);
        // Round one: the user's text, then the status block beside it.
        assert!(tail_text(&requests, 0).starts_with("question"));
        assert!(tail_text(&requests, 0).contains("<session-status>"));
        // Round two ends in tool results — appending text there is the wire
        // hazard the projection refuses to create.
        assert!(!tail_text(&requests, 1).contains("<session-status>"));

        // And none of it is in the log, so replay stays clean.
        assert_eq!(session.messages()[0].text(), "question");
        assert!(matches!(
            &session.events()[1],
            SessionEvent::UserMessage { text, .. } if text == "question"
        ));
    }

    #[tokio::test]
    async fn an_empty_sidecar_sends_the_user_text_alone() {
        let (provider, seen) = Scripted::recording(vec![says("ok")]);
        let mut chat = Chat::new(provider, "test-model");
        chat.sidecar = Vec::new();
        let mut session = Session::new();
        run(&chat, &mut session, "question").await.0.unwrap();

        let requests = seen.lock().unwrap();
        assert_eq!(requests[0].messages[0].content.len(), 1);
        assert_eq!(tail_text(&requests, 0), "question");
    }

    #[tokio::test]
    async fn a_todo_write_is_logged_and_read_back_on_the_next_turn() {
        let (provider, seen) = Scripted::recording(vec![
            tool_call(
                "todo_write",
                json!({"todos": [
                    {"content": "write the docs", "status": "in_progress"},
                    {"content": "ship it", "status": "pending"}
                ]}),
            ),
            says("planned"),
            says("still going"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(TodoWrite::default())];
        let mut session = Session::new();
        run(&chat, &mut session, "plan the work").await.0.unwrap();

        // The tool's write reached the log through `drain_events`.
        assert_eq!(session.todos().len(), 2);
        assert_eq!(session.todos()[0].status, TodoStatus::InProgress);
        assert!(
            session
                .events()
                .iter()
                .any(|e| matches!(e, SessionEvent::TodoState { .. }))
        );

        run(&chat, &mut session, "carry on").await.0.unwrap();

        // …and comes back to the model on the next turn. This read-back is
        // the whole point: a list the model can't see is a list it forgets.
        let requests = seen.lock().unwrap();
        let next = tail_text(&requests, 2);
        assert!(next.contains("tasks:"), "{next}");
        assert!(next.contains("[~] write the docs"), "{next}");
        assert!(next.contains("[ ] ship it"), "{next}");
    }

    async fn run(
        chat: &Chat,
        session: &mut Session,
        input: &str,
    ) -> (Result<TurnOutcome, ProviderError>, Vec<TurnEvent>) {
        let mut events = Vec::new();
        let cancel = CancellationToken::new();
        let out = chat
            .run_turn(session, input, &cancel, &mut |e| events.push(e))
            .await;
        (out, events)
    }

    #[tokio::test]
    async fn records_blocks_in_stream_order() {
        let provider = Scripted::provider(vec![vec![
            StreamEvent::ThinkingDelta("hm".into()),
            StreamEvent::ThinkingSignature("sig-1".into()),
            StreamEvent::TextDelta("hi".into()),
            StreamEvent::End {
                stop_reason: Some("end_turn".into()),
            },
        ]]);
        let chat = Chat::new(provider, "test-model");
        let mut session = Session::new();
        let (out, _) = run(&chat, &mut session, "hello").await;
        assert_eq!(out.unwrap().stop_reason.as_deref(), Some("end_turn"));

        let msgs = session.messages();
        assert_eq!(msgs.len(), 2);
        assert!(matches!(
            &msgs[1].content[0],
            ContentBlock::Thinking { text, signature: Some(s) } if text == "hm" && s == "sig-1"
        ));
        assert!(matches!(
            &msgs[1].content[1],
            ContentBlock::Text { text } if text == "hi"
        ));
    }

    #[tokio::test]
    async fn tool_calls_execute_and_loop_back() {
        let provider = Scripted::provider(vec![
            vec![
                StreamEvent::ToolUse {
                    id: "c1".into(),
                    name: "echo".into(),
                    input: json!({ "msg": "pong" }),
                    signature: None,
                },
                StreamEvent::End {
                    stop_reason: Some("tool_use".into()),
                },
            ],
            vec![
                StreamEvent::TextDelta("done".into()),
                StreamEvent::End {
                    stop_reason: Some("end_turn".into()),
                },
            ],
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        let mut session = Session::new();
        let (out, events) = run(&chat, &mut session, "call echo").await;
        assert_eq!(out.unwrap().stop_reason.as_deref(), Some("end_turn"));

        // user, assistant tool_use, user tool result, assistant text
        assert_eq!(session.messages().len(), 4);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, TurnEvent::ToolCall { name, .. } if name == "echo"))
        );
        assert!(events.iter().any(|e| matches!(
            e,
            TurnEvent::ToolResult { content, is_error: false, .. } if content == "pong"
        )));
    }

    /// Replay tokens are opaque to the engine but must survive the trip
    /// into the log and back out into the next round's request — Gemini 3
    /// rejects a function call replayed without its thought signature.
    #[tokio::test]
    async fn tool_call_signature_survives_into_the_next_round() {
        let (provider, seen) = Scripted::recording(vec![
            vec![
                StreamEvent::ThinkingDelta("need the tool".into()),
                StreamEvent::ToolUse {
                    id: "c1".into(),
                    name: "echo".into(),
                    input: json!({ "msg": "pong" }),
                    signature: Some("sig-A".into()),
                },
                // A parallel sibling: unsigned by design, and it has to stay
                // that way rather than inherit the first call's signature.
                StreamEvent::ToolUse {
                    id: "c2".into(),
                    name: "echo".into(),
                    input: json!({ "msg": "ping" }),
                    signature: None,
                },
                StreamEvent::End {
                    stop_reason: Some("tool_use".into()),
                },
            ],
            says("done"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        let mut session = Session::new();
        run(&chat, &mut session, "call echo").await.0.unwrap();

        let requests = seen.lock().unwrap();
        let replayed = &requests[1].messages[1].content;
        assert!(
            matches!(
                &replayed[..],
                [
                    ContentBlock::Thinking { .. },
                    ContentBlock::ToolUse { signature: Some(a), .. },
                    ContentBlock::ToolUse { signature: None, .. },
                ] if a == "sig-A"
            ),
            "replayed blocks: {replayed:?}"
        );
    }

    /// The OpenAI Responses artifact: recorded between the thinking it
    /// summarizes and the call it led to, so the adapter can put it back in
    /// the position the API validates.
    #[tokio::test]
    async fn reasoning_ref_is_recorded_in_stream_order() {
        let (provider, seen) = Scripted::recording(vec![
            vec![
                StreamEvent::ThinkingDelta("planning".into()),
                StreamEvent::ReasoningRef {
                    id: "rs_abc".into(),
                },
                StreamEvent::ToolUse {
                    id: "c1".into(),
                    name: "echo".into(),
                    input: json!({ "msg": "pong" }),
                    signature: None,
                },
                StreamEvent::End {
                    stop_reason: Some("tool_use".into()),
                },
            ],
            says("done"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        let mut session = Session::new();
        run(&chat, &mut session, "call echo").await.0.unwrap();

        let requests = seen.lock().unwrap();
        let replayed = &requests[1].messages[1].content;
        assert!(
            matches!(
                &replayed[..],
                [
                    ContentBlock::Thinking { .. },
                    ContentBlock::ReasoningRef { id },
                    ContentBlock::ToolUse { .. },
                ] if id == "rs_abc"
            ),
            "replayed blocks: {replayed:?}"
        );
    }

    #[tokio::test]
    async fn cancel_strips_pending_tool_calls_and_records_partial() {
        let provider: Box<dyn Provider> = Box::new(Stall(Mutex::new(vec![
            StreamEvent::TextDelta("partial".into()),
            StreamEvent::ToolUse {
                id: "c1".into(),
                name: "echo".into(),
                input: json!({}),
                signature: None,
            },
        ])));
        let chat = Chat::new(provider, "test-model");
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let trigger = cancel.clone();
        let out = chat
            .run_turn(&mut session, "hi", &cancel, &mut move |e| {
                // Cancel once the call arrives, as a user would mid-stream.
                if matches!(e, TurnEvent::ToolCall { .. }) {
                    trigger.cancel();
                }
            })
            .await
            .unwrap();
        assert!(out.interrupted);

        let msgs = session.messages();
        assert_eq!(msgs.len(), 2);
        assert!(matches!(
            &msgs[1].content[..],
            [ContentBlock::Text { text }] if text == "partial"
        ));
        assert!(matches!(
            session.events().last(),
            Some(SessionEvent::AssistantMessage { stop_reason: Some(r), .. }) if r == "interrupted"
        ));
    }

    #[tokio::test]
    async fn mid_stream_error_records_partial_and_surfaces() {
        let chat = Chat::new(Box::new(Erroring), "test-model");
        let mut session = Session::new();
        let (out, _) = run(&chat, &mut session, "hi").await;
        assert!(matches!(out, Err(ProviderError::Transport(_))));
        assert!(matches!(
            session.events().last(),
            Some(SessionEvent::AssistantMessage { stop_reason: Some(r), .. }) if r == "error"
        ));
    }

    /// Backlog 361: a turn that fails before any text leaves a reply that
    /// says so, not his message with nothing under it.
    #[tokio::test]
    async fn a_turn_that_fails_before_any_text_leaves_a_reply_that_says_so() {
        let chat = Chat::new(Box::new(Unreachable), "test-model");
        let mut session = Session::new();
        let (out, _) = run(&chat, &mut session, "hi").await;
        assert!(matches!(out, Err(ProviderError::Transport(_))));
        let Some(SessionEvent::AssistantMessage {
            blocks,
            stop_reason: Some(r),
            usage,
            ..
        }) = session.events().last()
        else {
            panic!("a reply under his message: {:?}", session.events().last())
        };
        assert!(r.starts_with("error: "), "{r}");
        assert!(r.contains("can't reach"), "{r}");
        assert!(
            matches!(&blocks[..], [ContentBlock::Text { text }] if text.starts_with("No reply: "))
        );
        assert_eq!(usage.input_tokens + usage.output_tokens, 0);
    }

    /// Backlog 361: stopped before any text, the same, as `stopped`.
    #[tokio::test]
    async fn a_turn_stopped_before_any_text_leaves_a_reply_that_says_so() {
        let chat = Chat::new(Scripted::provider(vec![]), "test-model");
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        cancel.cancel();
        let out = chat
            .run_turn(&mut session, "hi", &cancel, &mut |_| {})
            .await
            .unwrap();
        assert!(out.interrupted);
        assert!(matches!(
            session.events().last(),
            Some(SessionEvent::AssistantMessage { stop_reason: Some(r), blocks, .. })
                if r == "stopped"
                    && matches!(&blocks[..], [ContentBlock::Text { text }]
                        if text == crate::agent_turn::STOPPED_BEFORE_REPLY)
        ));
    }

    #[tokio::test]
    async fn round_cap_executes_final_results_but_stops() {
        let call = || {
            vec![
                StreamEvent::ToolUse {
                    id: "c".into(),
                    name: "echo".into(),
                    input: json!({ "msg": "again" }),
                    signature: None,
                },
                StreamEvent::End {
                    stop_reason: Some("tool_use".into()),
                },
            ]
        };
        let provider = Scripted::provider(vec![call(), call()]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        chat.max_rounds = 2;
        let mut session = Session::new();
        let (out, events) = run(&chat, &mut session, "loop forever").await;
        assert!(!out.unwrap().interrupted);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, TurnEvent::RoundLimit { rounds: 2 }))
        );
        // The final round's call still has its result in the session.
        assert!(matches!(
            session.events().last(),
            Some(SessionEvent::ToolResult { .. })
        ));
    }

    #[tokio::test]
    async fn compact_records_summary_and_resets_projection() {
        let provider = Scripted::provider(vec![
            vec![
                StreamEvent::TextDelta("the answer".into()),
                StreamEvent::End {
                    stop_reason: Some("end_turn".into()),
                },
            ],
            vec![
                StreamEvent::TextDelta("summary of it all".into()),
                StreamEvent::End {
                    stop_reason: Some("end_turn".into()),
                },
            ],
        ]);
        let chat = Chat::new(provider, "test-model");
        let mut session = Session::new();
        run(&chat, &mut session, "question").await.0.unwrap();

        let cancel = CancellationToken::new();
        let out = chat.compact(&mut session, &cancel).await.unwrap();
        assert!(!out.interrupted);
        assert_eq!(out.summary, "summary of it all");
        assert!(matches!(
            session.events().last(),
            Some(SessionEvent::Compaction { summary, .. }) if summary == "summary of it all"
        ));
        // The projection restarts from the summary alone.
        let msgs = session.messages();
        assert_eq!(msgs.len(), 1);
        assert!(msgs[0].text().contains("summary of it all"));
    }

    #[tokio::test]
    async fn compact_refuses_a_session_with_no_exchanges() {
        let chat = Chat::new(Scripted::provider(vec![]), "test-model");
        let mut session = Session::new();
        session.record_user("unanswered");
        let cancel = CancellationToken::new();
        let out = chat.compact(&mut session, &cancel).await;
        assert!(matches!(out, Err(ProviderError::Config(_))));
        assert_eq!(session.events().len(), 2); // nothing recorded
    }

    #[tokio::test]
    async fn cancelled_compact_records_nothing() {
        let provider: Box<dyn Provider> =
            Box::new(Stall(Mutex::new(vec![StreamEvent::TextDelta(
                "the answer".into(),
            )])));
        // First build a completed exchange with a scripted provider…
        let seed = Chat::new(
            Scripted::provider(vec![vec![
                StreamEvent::TextDelta("hi".into()),
                StreamEvent::End {
                    stop_reason: Some("end_turn".into()),
                },
            ]]),
            "test-model",
        );
        let mut session = Session::new();
        run(&seed, &mut session, "hello").await.0.unwrap();
        let before = session.events().len();

        // …then compact against one that stalls, cancelling mid-stream.
        let chat = Chat::new(provider, "test-model");
        let cancel = CancellationToken::new();
        cancel.cancel();
        let out = chat.compact(&mut session, &cancel).await.unwrap();
        assert!(out.interrupted);
        assert_eq!(session.events().len(), before);
    }

    /// Announces that it is running, then waits for the turn's own token.
    ///
    /// Both halves are load-bearing. The interrupt has to arrive while a call
    /// is genuinely in flight — cancelling any earlier takes the engine's
    /// stream-cancel path, which strips the pending call and never reaches a
    /// tool at all, so a test that cancels on `ToolCall` proves nothing. And
    /// the wait is what makes this a check rather than a tautology: hand this
    /// tool any token but the live one and it blocks forever, which is why
    /// the runs below are wrapped in a timeout.
    struct Blocker {
        running: Arc<tokio::sync::Notify>,
    }

    #[async_trait::async_trait]
    impl Tool for Blocker {
        fn def(&self) -> ToolDef {
            ToolDef {
                name: "blocker".into(),
                description: "waits".into(),
                input_schema: json!({ "type": "object" }),
            }
        }

        async fn call(
            &self,
            _input: serde_json::Value,
            cancel: &CancellationToken,
        ) -> Result<String, String> {
            self.running.notify_one();
            cancel.cancelled().await;
            Err("interrupted".into())
        }
    }

    /// Run a turn whose one tool call is interrupted while it is running.
    async fn interrupted_tool_turn(session: &mut Session) -> TurnOutcome {
        let provider =
            Scripted::provider(vec![tool_call("blocker", json!({})), says("never reached")]);
        let mut chat = Chat::new(provider, "test-model");
        let running = Arc::new(tokio::sync::Notify::new());
        chat.tools = vec![Box::new(Blocker {
            running: running.clone(),
        })];

        let cancel = CancellationToken::new();
        let trigger = cancel.clone();
        tokio::spawn(async move {
            running.notified().await;
            trigger.cancel();
        });

        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            chat.run_turn(session, "go", &cancel, &mut |_| {}),
        )
        .await
        .expect("the tool was never handed the live token")
        .unwrap()
    }

    /// The point of the whole exercise: a tool call already in flight can be
    /// told to stop, so a turn is not held open for the length of the longest
    /// thing the model happened to start.
    #[tokio::test]
    async fn a_tool_is_handed_the_turns_own_cancellation_token() {
        let mut session = Session::new();
        let outcome = interrupted_tool_turn(&mut session).await;
        assert!(outcome.interrupted);
        // The tool ran, saw the token and said so. Without the wiring this
        // would have timed out above; without the *result* being recorded it
        // would be the orphan the next test is about.
        let recorded = session.events().iter().any(|e| {
            matches!(e, SessionEvent::ToolResult { content, is_error, .. }
                if *is_error && content.contains("interrupted"))
        });
        assert!(recorded, "the interrupted call recorded no result");
    }

    /// The restraint that makes the token safe to hand out: an interrupted
    /// round still records a result for every call it started.
    ///
    /// Racing the calls against the token would be the obvious implementation
    /// and would leave an assistant `tool_use` with no `tool_result` —
    /// invalid on replay against every provider, and the exact damage
    /// `orphan_marker` exists to repair after a crash. So the engine asks a
    /// tool to stop and waits for it to say that it did.
    #[tokio::test]
    async fn an_interrupted_round_still_answers_every_call_it_started() {
        let mut session = Session::new();
        interrupted_tool_turn(&mut session).await;

        // Read off the projection rather than the log: that is the list a
        // provider is sent, and it is where an orphan would be a 400.
        let mut announced: Vec<String> = Vec::new();
        let mut answered: Vec<String> = Vec::new();
        for message in session.messages() {
            for block in &message.content {
                match block {
                    ContentBlock::ToolUse { id, .. } => announced.push(id.clone()),
                    ContentBlock::ToolResult { tool_use_id, .. } => {
                        answered.push(tool_use_id.clone())
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(announced, vec!["c1".to_string()], "the call was not made");
        assert_eq!(
            answered, announced,
            "an interrupted round left a tool_use with no tool_result"
        );
    }

    /// A read-only sibling of `Echo`, for proving the gate sorts on effect.
    struct Peek;

    #[async_trait::async_trait]
    impl Tool for Peek {
        fn def(&self) -> ToolDef {
            ToolDef {
                name: "peek".into(),
                description: "look at something".into(),
                input_schema: json!({ "type": "object" }),
            }
        }

        fn effect(&self) -> Effect {
            Effect::ReadOnly
        }

        async fn call(
            &self,
            _input: serde_json::Value,
            _cancel: &CancellationToken,
        ) -> Result<String, String> {
            Ok("looked".into())
        }
    }

    /// Answers from a closure and records every question, so a test can
    /// assert on the questions that were *not* asked.
    struct Gate {
        asked: Arc<Mutex<Vec<String>>>,
        answer: Box<dyn Fn(&str) -> Decision + Send + Sync>,
    }

    impl Gate {
        fn new<F>(answer: F) -> (Arc<Self>, Arc<Mutex<Vec<String>>>)
        where
            F: Fn(&str) -> Decision + Send + Sync + 'static,
        {
            let asked = Arc::new(Mutex::new(Vec::new()));
            let gate = Arc::new(Self {
                asked: Arc::clone(&asked),
                answer: Box::new(answer),
            });
            (gate, asked)
        }
    }

    #[async_trait::async_trait]
    impl Approver for Gate {
        async fn approve(&self, call: &PendingCall<'_>) -> Decision {
            self.asked.lock().unwrap().push(call.name.to_string());
            (self.answer)(call.name)
        }
    }

    /// A refusal is a message to the model, not an abort: the call is
    /// recorded as a failed result and the model gets a round to react.
    #[tokio::test]
    async fn a_denied_call_is_recorded_as_an_error_and_the_turn_continues() {
        let (provider, seen) = Scripted::recording(vec![
            tool_call("echo", json!({ "msg": "pong" })),
            says("understood, I'll leave it alone"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        let (gate, _) = Gate::new(|_| Decision::Deny("not that file".into()));
        chat.approver = Some(gate);
        let mut session = Session::new();
        let (out, events) = run(&chat, &mut session, "call echo").await;

        // The model was asked again after the refusal — that second request
        // is the turn continuing.
        assert_eq!(out.unwrap().stop_reason.as_deref(), Some("end_turn"));
        assert_eq!(seen.lock().unwrap().len(), 2);

        assert!(
            events
                .iter()
                .any(|e| matches!(e, TurnEvent::ToolDenied { name, reason, .. }
                    if name == "echo" && reason == "not that file"))
        );
        // Nothing executed, so nothing may claim to be a result of executing.
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, TurnEvent::ToolResult { .. }))
        );

        // But the log has one, or the tool_use block above it is invalid on
        // replay — and its content is the denial, not the tool's output.
        assert!(matches!(
            session.events().iter().find(|e| matches!(e, SessionEvent::ToolResult { .. })),
            Some(SessionEvent::ToolResult { is_error: true, content, .. })
                if content.contains("refused permission") && content.contains("not that file")
        ));
        // user, assistant tool_use, user tool result, assistant text
        assert_eq!(session.messages().len(), 4);
    }

    /// `AllowAlways` is remembered by the policy, not the engine — so it
    /// only works if a shell wraps its prompt in [`AutoApprove`], which is
    /// the arrangement this asserts end to end.
    #[tokio::test]
    async fn allow_always_stops_asking_for_that_tool_but_not_others() {
        let (gate, asked) = Gate::new(|_| Decision::AllowAlways);
        let provider = Scripted::provider(vec![
            vec![
                StreamEvent::ToolUse {
                    id: "c1".into(),
                    name: "echo".into(),
                    input: json!({ "msg": "one" }),
                    signature: None,
                },
                StreamEvent::ToolUse {
                    id: "c2".into(),
                    name: "echo".into(),
                    input: json!({ "msg": "two" }),
                    signature: None,
                },
                StreamEvent::ToolUse {
                    id: "c3".into(),
                    name: "shout".into(),
                    input: json!({ "msg": "three" }),
                    signature: None,
                },
                StreamEvent::End {
                    stop_reason: Some("tool_use".into()),
                },
            ],
            says("done"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo), Box::new(Shout)];
        chat.approver = Some(Arc::new(AutoApprove::new(gate)));
        let mut session = Session::new();
        let (out, events) = run(&chat, &mut session, "call them").await;
        assert!(!out.unwrap().interrupted);

        assert_eq!(*asked.lock().unwrap(), ["echo", "shout"]);
        // All three still ran: remembering the answer is not skipping the
        // call.
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, TurnEvent::ToolResult { .. }))
                .count(),
            3
        );
    }

    /// A logged chat whose own rule file holds `rules` (item 1305), written
    /// as stored so a test tool's name may be ruled.
    fn ruled_session(dir: &std::path::Path, rules: serde_json::Value) -> Session {
        let session = Session::with_log(dir).unwrap();
        let ask = crate::approval_rules::ask_dir_of_log(session.log_path().unwrap()).unwrap();
        std::fs::create_dir_all(&ask).unwrap();
        std::fs::write(
            ask.join(crate::approval_rules::FILE),
            json!({ "rules": rules, "next": 9 }).to_string(),
        )
        .unwrap();
        session
    }

    /// Item 1305: on the API engine too, a block rule refuses without a
    /// card and an ask rule takes back a remembered "always".
    #[tokio::test]
    async fn approval_rules_decide_before_the_card_on_the_api_engine() {
        let dir = std::env::temp_dir().join(format!("nightloom-1305-{}", uuid::Uuid::new_v4()));
        let (gate, asked) = Gate::new(|_| Decision::Allow);
        let provider = Scripted::provider(vec![
            tool_call("echo", json!({ "msg": "pong" })),
            says("ok"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        chat.approver = Some(Arc::new(AutoApprove::new(gate)));
        let mut session = ruled_session(
            &dir,
            json!([{ "id": "c1", "action": "block", "tool": "echo", "text": "pong" }]),
        );
        let (_, events) = run(&chat, &mut session, "call echo").await;
        assert!(asked.lock().unwrap().is_empty(), "no card");
        assert!(events.iter().any(|e| matches!(
            e,
            TurnEvent::ToolDenied { reason, .. } if reason.contains("A rule the user set blocks")
        )));

        let dir = std::env::temp_dir().join(format!("nightloom-1305-{}", uuid::Uuid::new_v4()));
        let (gate, asked) = Gate::new(|_| Decision::AllowAlways);
        let provider = Scripted::provider(vec![
            vec![
                StreamEvent::ToolUse {
                    id: "c1".into(),
                    name: "echo".into(),
                    input: json!({ "msg": "one" }),
                    signature: None,
                },
                StreamEvent::ToolUse {
                    id: "c2".into(),
                    name: "echo".into(),
                    input: json!({ "msg": "two" }),
                    signature: None,
                },
                StreamEvent::End {
                    stop_reason: Some("tool_use".into()),
                },
            ],
            says("done"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        chat.approver = Some(Arc::new(AutoApprove::new(gate)));
        let mut session = ruled_session(
            &dir,
            json!([{ "id": "c1", "action": "ask", "tool": "echo", "text": "two" }]),
        );
        let _ = run(&chat, &mut session, "call them").await;
        assert_eq!(*asked.lock().unwrap(), ["echo", "echo"], "asked again");
    }

    /// Prompting on reads is how a user learns to answer without reading —
    /// the gate has to stay quiet for anything that cannot act.
    #[tokio::test]
    async fn read_only_tools_are_never_asked_about() {
        let (gate, asked) = Gate::new(|_| Decision::Deny("no".into()));
        let provider = Scripted::provider(vec![tool_call("peek", json!({})), says("saw it")]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Peek)];
        chat.approver = Some(Arc::new(AutoApprove::new(gate)));
        let mut session = Session::new();
        let (_, events) = run(&chat, &mut session, "have a look").await;

        assert!(asked.lock().unwrap().is_empty());
        assert!(events.iter().any(|e| matches!(
            e,
            TurnEvent::ToolResult { content, .. } if content == "looked"
        )));
    }

    /// The 64 KiB ceiling is in `run_tool`, which is the funnel every call
    /// goes through — so it covers a tool that never truncates its own
    /// output, which is the whole population it exists for. What this adds
    /// over the unit test on the funnel is the second half: the *log* keeps
    /// the capped text, so nothing downstream re-inflates it and a session
    /// reopened tomorrow replays what was actually sent.
    #[tokio::test]
    async fn one_tool_result_cannot_swallow_the_context() {
        let fat = "x".repeat(RESULT_LIMIT * 2);
        let provider =
            Scripted::provider(vec![tool_call("echo", json!({ "msg": fat })), says("done")]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        let mut session = Session::new();
        let (out, events) = run(&chat, &mut session, "call echo").await;
        assert!(out.is_ok(), "a cut result is not a failed turn");

        let announced = events
            .iter()
            .find_map(|e| match e {
                TurnEvent::ToolResult { content, .. } => Some(content.clone()),
                _ => None,
            })
            .expect("a result was announced");
        assert!(
            announced.len() < RESULT_LIMIT + 1_000,
            "{} bytes reached the shell",
            announced.len()
        );
        assert!(announced.contains("truncated"));

        let logged = session
            .events()
            .iter()
            .find_map(|e| match e {
                SessionEvent::ToolResult { content, .. } => Some(content.clone()),
                _ => None,
            })
            .expect("a result was logged");
        assert_eq!(
            logged, announced,
            "the log and the shell saw the same bytes"
        );
    }

    /// The default has to leave every existing caller — CLI, probe, any
    /// embedder — running exactly as it did before the gate existed.
    #[tokio::test]
    async fn no_approver_runs_every_call() {
        let provider = Scripted::provider(vec![
            tool_call("echo", json!({ "msg": "pong" })),
            says("done"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        assert!(chat.approver.is_none());
        let mut session = Session::new();
        let (out, events) = run(&chat, &mut session, "call echo").await;
        assert_eq!(out.unwrap().stop_reason.as_deref(), Some("end_turn"));
        assert!(events.iter().any(|e| matches!(
            e,
            TurnEvent::ToolResult { content, is_error: false, .. } if content == "pong"
        )));
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, TurnEvent::ToolDenied { .. }))
        );
    }

    /// The final round executes its calls precisely so none is left without
    /// a result; a refusal there has to hold the same line.
    #[tokio::test]
    async fn a_denial_on_the_final_round_still_records_a_result() {
        let (gate, asked) = Gate::new(|_| Decision::Deny(String::new()));
        let provider = Scripted::provider(vec![tool_call("echo", json!({ "msg": "pong" }))]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        chat.approver = Some(gate);
        chat.max_rounds = 1;
        let mut session = Session::new();
        let (out, events) = run(&chat, &mut session, "call echo").await;
        assert!(!out.unwrap().interrupted);

        assert_eq!(*asked.lock().unwrap(), ["echo"]);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, TurnEvent::RoundLimit { rounds: 1 }))
        );
        assert!(matches!(
            session.events().last(),
            Some(SessionEvent::ToolResult { is_error: true, .. })
        ));
    }

    /// A name no tool answers to is not a consent question. The model
    /// invented the tool; there is nothing for a user to permit.
    #[tokio::test]
    async fn an_unknown_tool_is_not_put_to_the_user() {
        let (gate, asked) = Gate::new(|_| Decision::Deny("no".into()));
        let provider = Scripted::provider(vec![tool_call("no_such_tool", json!({})), says("oops")]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Box::new(Echo)];
        chat.approver = Some(gate);
        let mut session = Session::new();
        let (_, events) = run(&chat, &mut session, "go").await;

        assert!(asked.lock().unwrap().is_empty());
        assert!(events.iter().any(|e| matches!(
            e,
            TurnEvent::ToolResult { content, is_error: true, .. } if content.contains("unknown tool")
        )));
    }

    #[tokio::test]
    async fn empty_reply_records_placeholder_text_block() {
        let provider = Scripted::provider(vec![vec![StreamEvent::End {
            stop_reason: Some("end_turn".into()),
        }]]);
        let chat = Chat::new(provider, "test-model");
        let mut session = Session::new();
        let (out, _) = run(&chat, &mut session, "hi").await;
        assert!(out.is_ok());
        let msgs = session.messages();
        assert!(matches!(
            &msgs[1].content[..],
            [ContentBlock::Text { text }] if text.is_empty()
        ));
    }

    #[tokio::test]
    async fn each_round_of_a_tool_loop_is_costed_separately() {
        let round = |input: u64, output: u64, events: Vec<StreamEvent>| {
            let mut v = vec![StreamEvent::Usage(Usage {
                input_tokens: input,
                output_tokens: output,
                ..Default::default()
            })];
            v.extend(events);
            v
        };
        let provider = Scripted::provider(vec![
            round(1_000, 100, tool_call("current_time", json!({}))),
            round(1_500, 50, says("half past")),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = crate::tools::builtin();
        // $1/MTok in, $10/MTok out, no caching.
        chat.price = Some(Price {
            input: 1.0,
            output: 10.0,
            cache_read: None,
            cache_write: None,
            long_prompt: None,
        });
        let mut session = Session::new();
        let (out, _) = run(&chat, &mut session, "when").await;
        assert!(out.is_ok());

        let costs: Vec<Option<f64>> = session
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::AssistantMessage { cost, .. } => Some(*cost),
                _ => None,
            })
            .collect();
        // Two rounds, each billed on its own usage. Costing the turn total
        // once would charge the cached prefix a single time and undercount.
        assert_eq!(costs.len(), 2);
        let expected = [
            (1_000.0 * 1.0 + 100.0 * 10.0) / 1e6,
            (1_500.0 * 1.0 + 50.0 * 10.0) / 1e6,
        ];
        for (got, want) in costs.iter().zip(expected) {
            assert!((got.unwrap() - want).abs() < 1e-12, "{got:?} vs {want}");
        }
        let total = session.cost();
        assert!(total.is_complete());
        assert!((total.usd - expected.iter().sum::<f64>()).abs() < 1e-12);
    }

    /// Every round's message says when its request went out and how long
    /// the cache it left lives (nightshift backlog 063): the reply's own
    /// split when it names one, the adapter's lifetime when the round only
    /// read, nothing on a host with no lifetime to vouch for.
    #[tokio::test]
    async fn each_round_records_its_send_time_and_the_adapters_cache_lifetime() {
        let round = |usage: Usage, events: Vec<StreamEvent>| {
            let mut v = vec![StreamEvent::Usage(usage)];
            v.extend(events);
            v
        };
        let wrote_5m = Usage {
            input_tokens: 1_000,
            cache_write_tokens: Some(900),
            cache_write_5m_tokens: Some(900),
            cache_write_1h_tokens: Some(0),
            ..Default::default()
        };
        let read_only = Usage {
            input_tokens: 1_500,
            cache_read_tokens: Some(1_400),
            cache_write_tokens: Some(0),
            ..Default::default()
        };
        let provider = Scripted::caching(
            vec![
                round(wrote_5m, tool_call("current_time", json!({}))),
                round(read_only, says("half past")),
            ],
            CacheTtl::OneHour,
        );
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = crate::tools::builtin();
        let mut session = Session::new();
        let before = chrono::Utc::now();
        let (out, _) = run(&chat, &mut session, "when").await;
        assert!(out.is_ok());

        let rounds: Vec<(chrono::DateTime<chrono::Utc>, Option<CacheTtl>)> = session
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::AssistantMessage {
                    sent_at, cache_ttl, ..
                } => Some((sent_at.expect("sent_at recorded"), *cache_ttl)),
                _ => None,
            })
            .collect();
        assert_eq!(rounds.len(), 2);
        assert!(rounds[0].0 >= before && rounds[1].0 >= rounds[0].0);
        // The reply named five minutes; the adapter's hour does not override it.
        assert_eq!(rounds[0].1, Some(CacheTtl::FiveMinutes));
        // A read refreshes the entry for what the adapter writes with.
        assert_eq!(rounds[1].1, Some(CacheTtl::OneHour));

        // A host with no lifetime to vouch for records the time and no timer.
        let provider = Scripted::provider(vec![round(
            Usage {
                input_tokens: 10,
                cache_read_tokens: Some(8),
                ..Default::default()
            },
            says("hi"),
        )]);
        let chat = Chat::new(provider, "test-model");
        let mut session = Session::new();
        let (out, _) = run(&chat, &mut session, "hi").await;
        assert!(out.is_ok());
        assert!(matches!(
            session.events().last().unwrap(),
            SessionEvent::AssistantMessage {
                sent_at: Some(_),
                cache_ttl: None,
                ..
            }
        ));
    }

    /// Item 601: every API-engine reply names what its cache was built
    /// with, so the window can warn of a switch to the other engine or
    /// another model while it is warm.
    #[tokio::test]
    async fn an_api_reply_records_its_cache_key() {
        let provider = Scripted::provider(vec![says("hi")]);
        let chat = Chat::new(provider, "test-model");
        let mut session = Session::new();
        let (out, _) = run(&chat, &mut session, "hi").await;
        assert!(out.is_ok());
        let Some(SessionEvent::AssistantMessage {
            cache_key: Some(k), ..
        }) = session.events().last()
        else {
            panic!("no keyed reply");
        };
        assert_eq!(
            k,
            &api_cache_key("test-model", false, None, &Thinking::Default)
        );
        assert_eq!(k.engine, "api");
        assert_eq!(k.model.as_deref(), Some("test-model"));
        // Item 635: no switch set, so the switch reads as "no tools offered";
        // the thinking setting is the one sent.
        assert_eq!(k.tools_switch, Some(false));
        assert_eq!(k.thinking.as_deref(), Some("default"));
    }

    /// Item 635: the key records the Tools switch the shell set and the
    /// thinking setting the request went out with, and both reach the log
    /// line; a Claude Code key's line is unchanged (no new fields).
    #[tokio::test]
    async fn an_api_reply_records_the_tools_switch_and_thinking() {
        let provider = Scripted::provider(vec![says("hi")]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools_switch = Some(true);
        chat.thinking = Thinking::Effort("high".into());
        let mut session = Session::new();
        let (out, _) = run(&chat, &mut session, "hi").await;
        assert!(out.is_ok());
        let last = session.events().last().unwrap();
        let SessionEvent::AssistantMessage {
            cache_key: Some(k), ..
        } = last
        else {
            panic!("no keyed reply");
        };
        // No tool objects here, but the switch is what the window compares.
        assert!(!k.tools);
        assert_eq!(k.tools_switch, Some(true));
        assert_eq!(k.thinking.as_deref(), Some("effort=high"));
        let line = serde_json::to_string(last).unwrap();
        assert!(
            line.contains(r#""tools_switch":true,"thinking":"effort=high""#),
            "{line}"
        );
    }

    /// Item 635: a key logged before the fields existed reads back with
    /// both absent — the window warns of nothing it cannot compare.
    #[test]
    fn an_old_api_key_reads_without_the_new_fields() {
        let old = r#"{"engine":"api","model":"m","tools":true,"safe_mode":false,"ask":false,"plan":false}"#;
        let k: CacheKey = serde_json::from_str(old).unwrap();
        assert_eq!(k.tools_switch, None);
        assert_eq!(k.thinking, None);
        assert_eq!(serde_json::to_string(&k).unwrap(), old);
    }

    #[tokio::test]
    async fn an_unpriced_model_records_no_cost_rather_than_zero() {
        let provider = Scripted::provider(vec![says("hi")]);
        let chat = Chat::new(provider, "some-local-model");
        let mut session = Session::new();
        let (out, _) = run(&chat, &mut session, "hi").await;
        assert!(out.is_ok());
        let total = session.cost();
        assert_eq!(total.usd, 0.0);
        // Zero dollars across one unpriced exchange is not a free session,
        // and a UI has to be able to tell the two apart.
        assert!(!total.is_complete());
        assert_eq!(total.unpriced_exchanges, 1);
    }

    /// Records the order calls actually ran in, and the peak number in flight
    /// at once. `effect` is what the engine sorts on, so one type covers both
    /// sides of the concurrency rule.
    struct Observer {
        name: &'static str,
        effect: Effect,
        log: Arc<Mutex<Vec<String>>>,
        active: Arc<std::sync::atomic::AtomicUsize>,
        peak: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Observer {
        fn boxed(name: &'static str, effect: Effect, w: &Watch) -> Box<dyn Tool> {
            Box::new(Self {
                name,
                effect,
                log: Arc::clone(&w.log),
                active: Arc::clone(&w.active),
                peak: Arc::clone(&w.peak),
            })
        }
    }

    /// The shared counters an `Observer` writes to.
    #[derive(Clone, Default)]
    struct Watch {
        log: Arc<Mutex<Vec<String>>>,
        active: Arc<std::sync::atomic::AtomicUsize>,
        peak: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Watch {
        fn order(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
        fn peak(&self) -> usize {
            self.peak.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    #[async_trait::async_trait]
    impl Tool for Observer {
        fn def(&self) -> ToolDef {
            ToolDef {
                name: self.name.into(),
                description: "an observed tool".into(),
                input_schema: json!({ "type": "object" }),
            }
        }

        fn effect(&self) -> Effect {
            self.effect
        }

        async fn call(
            &self,
            input: serde_json::Value,
            _cancel: &CancellationToken,
        ) -> Result<String, String> {
            use std::sync::atomic::Ordering::SeqCst;
            let msg = input["msg"].as_str().unwrap_or_default().to_string();
            let now = self.active.fetch_add(1, SeqCst) + 1;
            self.peak.fetch_max(now, SeqCst);
            self.log.lock().unwrap().push(msg.clone());
            // Long enough that sequential execution cannot look concurrent.
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            self.active.fetch_sub(1, SeqCst);
            Ok(msg)
        }
    }

    /// The win: a model that asks for three reads at once gets three reads at
    /// once, rather than one after another.
    #[tokio::test]
    async fn adjacent_read_only_calls_run_at_the_same_time() {
        let watch = Watch::default();
        let provider = Scripted::provider(vec![
            tool_calls(&[("a", "look"), ("b", "look"), ("c", "look")]),
            says("done"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Observer::boxed("look", Effect::ReadOnly, &watch)];
        let mut session = Session::new();
        let (out, _) = run(&chat, &mut session, "read three things").await;

        assert!(out.is_ok());
        assert_eq!(watch.peak(), 3);
    }

    /// A mutating call is not something to race, so it runs alone.
    #[tokio::test]
    async fn a_mutating_call_never_overlaps_anything() {
        let watch = Watch::default();
        let provider = Scripted::provider(vec![
            tool_calls(&[("a", "edit"), ("b", "edit"), ("c", "edit")]),
            says("done"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Observer::boxed("edit", Effect::Mutating, &watch)];
        let mut session = Session::new();
        let _ = run(&chat, &mut session, "edit three things").await;

        assert_eq!(watch.peak(), 1);
        assert_eq!(watch.order(), ["a", "b", "c"]);
    }

    /// Only *adjacent* reads overlap. Hoisting every read to the front of the
    /// round would be faster and would let a read see the file as it was
    /// before a write in the same round — a wrong answer instead of a slow
    /// one.
    #[tokio::test]
    async fn a_write_between_two_reads_keeps_its_place() {
        let watch = Watch::default();
        let provider = Scripted::provider(vec![
            tool_calls(&[("a", "look"), ("b", "edit"), ("c", "look")]),
            says("done"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![
            Observer::boxed("look", Effect::ReadOnly, &watch),
            Observer::boxed("edit", Effect::Mutating, &watch),
        ];
        let mut session = Session::new();
        let _ = run(&chat, &mut session, "read, write, read").await;

        assert_eq!(watch.order(), ["a", "b", "c"]);
        assert_eq!(watch.peak(), 1);
    }

    /// Whatever order they finished in, the model sees them in the order it
    /// asked — Gemini pairs function responses by position, and a shell
    /// renders the events as a transcript.
    #[tokio::test]
    async fn results_are_recorded_and_announced_in_call_order() {
        let watch = Watch::default();
        let provider = Scripted::provider(vec![
            tool_calls(&[("a", "look"), ("b", "look"), ("c", "look")]),
            says("done"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![Observer::boxed("look", Effect::ReadOnly, &watch)];
        let mut session = Session::new();
        let (_, events) = run(&chat, &mut session, "read three things").await;

        let announced: Vec<String> = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::ToolResult { content, .. } => Some(content.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(announced, ["a", "b", "c"]);

        let logged: Vec<String> = session
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::ToolResult { content, .. } => Some(content.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(logged, ["a", "b", "c"]);
    }

    /// A refusal is settled before anything runs, and still arrives as
    /// `ToolDenied` rather than `ToolResult` — with the neighbouring reads
    /// unaffected.
    #[tokio::test]
    async fn a_denial_in_a_batch_stops_only_itself() {
        let watch = Watch::default();
        let provider = Scripted::provider(vec![
            tool_calls(&[("a", "look"), ("b", "edit"), ("c", "look")]),
            says("done"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.tools = vec![
            Observer::boxed("look", Effect::ReadOnly, &watch),
            Observer::boxed("edit", Effect::Mutating, &watch),
        ];
        chat.approver = Some(Arc::new(Denies));
        let mut session = Session::new();
        let (_, events) = run(&chat, &mut session, "read, write, read").await;

        // The write never ran; the reads did, in place.
        assert_eq!(watch.order(), ["a", "c"]);
        assert!(events.iter().any(|e| matches!(
            e,
            TurnEvent::ToolDenied { name, .. } if name == "edit"
        )));
        assert!(!events.iter().any(|e| matches!(
            e,
            TurnEvent::ToolResult { name, .. } if name == "edit"
        )));
        // The log still carries a result for it: a tool_use without one is
        // invalid on replay.
        let logged: Vec<&str> = session
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::ToolResult { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(logged, ["look", "edit", "look"]);
    }

    /// Refuses everything mutating, with a reason.
    struct Denies;

    #[async_trait::async_trait]
    impl Approver for Denies {
        async fn approve(&self, call: &PendingCall<'_>) -> Decision {
            match call.effect {
                Effect::Mutating => Decision::Deny("not this time".into()),
                _ => Decision::Allow,
            }
        }
    }

    /// The point of the feature: a session comes out of its first turn with
    /// a name, generated from that turn and nothing else.
    #[tokio::test]
    async fn a_session_is_named_from_its_first_exchange() {
        let (provider, seen) = Scripted::recording(vec![
            says("Renaming it in four files and one test."),
            says("Renaming fetch_rows across the crate"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.enable_titles();
        let mut session = Session::new();
        let _ = run(&chat, &mut session, "rename fetch_rows everywhere").await;

        assert_eq!(
            session.title(),
            Some("Renaming fetch_rows across the crate")
        );

        // Two clipped excerpts and the instruction, not the conversation:
        // the naming request must not grow with the session it names.
        let requests = seen.lock().unwrap();
        let naming = &requests[1];
        assert_eq!(naming.messages.len(), 1);
        assert!(naming.tools.is_empty());
        assert!(naming.system.segments().is_empty());
        let sent = naming.messages[0].text();
        assert!(sent.contains("rename fetch_rows everywhere"), "{sent}");
        assert!(sent.contains("four files and one test"), "{sent}");
    }

    /// Once, not once a turn. The scripted provider panics if called a third
    /// time, which is the assertion.
    #[tokio::test]
    async fn a_named_session_is_not_named_again() {
        let provider = Scripted::provider(vec![
            says("first reply"),
            says("A name for it"),
            says("second reply"),
        ]);
        let mut chat = Chat::new(provider, "test-model");
        chat.enable_titles();
        let mut session = Session::new();
        let _ = run(&chat, &mut session, "one").await;
        let _ = run(&chat, &mut session, "two").await;

        assert_eq!(session.title(), Some("A name for it"));
        let names = session
            .events()
            .iter()
            .filter(|e| matches!(e, SessionEvent::Title { .. }))
            .count();
        assert_eq!(names, 1);
    }

    /// An ephemeral chat is never named, even with titles on: it appears in
    /// no list, so the call would buy nothing.
    #[tokio::test]
    async fn an_ephemeral_chat_is_never_named() {
        // One script only: a title call would panic the provider.
        let provider = Scripted::provider(vec![says("reply")]);
        let mut chat = Chat::new(provider, "test-model");
        chat.enable_titles();
        let mut session = Session::ephemeral();
        let _ = run(&chat, &mut session, "one").await;
        assert_eq!(session.title(), None);
    }

    /// Off unless a shell asks, so the probe and the eval suite are not
    /// quietly paying for a second call at the end of every turn.
    #[tokio::test]
    async fn titling_is_off_unless_asked_for() {
        // One script only: a title call would panic the provider.
        let provider = Scripted::provider(vec![says("reply")]);
        let chat = Chat::new(provider, "test-model");
        let mut session = Session::new();
        let _ = run(&chat, &mut session, "one").await;
        assert_eq!(session.title(), None);
    }

    /// A model that answers with nothing usable leaves the session nameless
    /// rather than failing the turn — and gets asked again next turn.
    #[tokio::test]
    async fn an_unusable_title_does_not_cost_the_turn() {
        let provider = Scripted::provider(vec![says("the reply"), says("   ")]);
        let mut chat = Chat::new(provider, "test-model");
        chat.enable_titles();
        let mut session = Session::new();
        let (out, _) = run(&chat, &mut session, "one").await;

        assert!(out.is_ok());
        assert_eq!(session.title(), None);
        assert_eq!(session.messages().len(), 2);
    }

    /// Models package a title variously. Unwrapping it is cheaper than a
    /// stricter prompt and does not throw away a good name over a full stop.
    #[test]
    fn a_title_is_stripped_of_its_packaging() {
        assert_eq!(clean_title("Renaming fetch_rows"), "Renaming fetch_rows");
        assert_eq!(
            clean_title("  \"Renaming fetch_rows.\"  "),
            "Renaming fetch_rows"
        );
        assert_eq!(
            clean_title("**Renaming fetch_rows**"),
            "Renaming fetch_rows"
        );
        assert_eq!(
            clean_title("\u{201c}Renaming fetch_rows\u{201d}"),
            "Renaming fetch_rows"
        );
        assert_eq!(
            clean_title("Renaming fetch_rows\n\nI kept it short as asked."),
            "Renaming fetch_rows"
        );
        assert_eq!(clean_title("\n\n"), "");
        // Long enough to need clipping: a name is a column, not a sentence.
        let long = "a ".repeat(60);
        assert!(clean_title(&long).chars().count() <= TITLE_MAX_CHARS + 1);
    }

    /// Nothing to name until the model has spoken, the same test `compact`
    /// makes before summarizing.
    #[tokio::test]
    async fn titling_refuses_a_session_with_no_reply() {
        let provider = Scripted::provider(vec![]);
        let chat = Chat::new(provider, "test-model");
        let mut session = Session::new();
        session.record_user("just asked");
        let cancel = CancellationToken::new();
        assert!(chat.title(&mut session, &cancel).await.is_err());
    }

    /// A spoken turn (nightshift backlog 246, wave 3): logged with
    /// `spoken`, his words alone in the log, the ear note on that turn's
    /// request after the status block — and not on the next typed turn.
    #[tokio::test]
    async fn a_spoken_turn_is_logged_spoken_and_asks_for_an_answer_for_the_ear() {
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let note = crate::voice::note();
        assert!(!note.is_empty());
        let (chat, seen) = chat_recording(vec![says("Sunny."), says("Noted.")]);
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        chat.run_spoken_turn(&mut session, "what's the weather", &cancel, &mut |_| {})
            .await
            .unwrap();
        chat.run_turn(&mut session, "typed now", &cancel, &mut |_| {})
            .await
            .unwrap();
        let requests = seen.lock().unwrap().clone();
        let first = tail_text(&requests, 0);
        assert!(first.starts_with("what's the weather"), "{first}");
        assert!(
            first.contains(&format!("<spoken-turn>\n{note}\n</spoken-turn>")),
            "{first}"
        );
        assert!(!tail_text(&requests, 1).contains("spoken-turn"));
        let spoken: Vec<(String, bool)> = session
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::UserMessage { text, spoken, .. } => Some((text.clone(), *spoken)),
                _ => None,
            })
            .collect();
        assert_eq!(
            spoken,
            vec![
                ("what's the weather".to_string(), true),
                ("typed now".to_string(), false)
            ]
        );
    }

    /// Item 466 (2026-10-29): a provider whose request does not open for
    /// `0` — a connection stalled on bad internet, or the retry wrapper's
    /// backoff between failed tries — then streams `1`.
    struct SlowOpen(std::time::Duration, Mutex<Vec<StreamEvent>>);

    #[async_trait::async_trait]
    impl Provider for SlowOpen {
        fn name(&self) -> &'static str {
            "slow-open"
        }

        async fn stream_chat(&self, _: ChatRequest) -> Result<EventStream, ProviderError> {
            tokio::time::sleep(self.0).await;
            let events = std::mem::take(&mut *self.1.lock().unwrap());
            Ok(Box::pin(
                futures::stream::iter(events.into_iter().map(Ok)).chain(futures::stream::pending()),
            ))
        }
    }

    /// Click-to-ended on the provider engine: the Stop lands `after` the
    /// turn starts; the clock runs until `run_turn` returns.
    async fn time_api_stop(
        provider: Box<dyn Provider>,
        after: std::time::Duration,
    ) -> (std::time::Duration, TurnOutcome) {
        let chat = Chat::new(provider, "test-model");
        let mut session = Session::new();
        let cancel = CancellationToken::new();
        let trigger = cancel.clone();
        let at = Arc::new(Mutex::new(None::<std::time::Instant>));
        let mark = Arc::clone(&at);
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            *mark.lock().unwrap() = Some(std::time::Instant::now());
            trigger.cancel();
        });
        let out = chat
            .run_turn(&mut session, "hi", &cancel, &mut |_e| {})
            .await
            .unwrap();
        let t = at.lock().unwrap().expect("stopped").elapsed();
        (t, out)
    }

    /// Item 466: a Stop while the request is still opening (a stalled
    /// connection, the retry backoff) ends the turn at once, interrupted.
    #[tokio::test]
    async fn a_stop_while_the_request_opens_ends_the_turn_at_once() {
        let ms = std::time::Duration::from_millis;
        let (t, out) = time_api_stop(
            Box::new(SlowOpen(
                ms(8000),
                Mutex::new(vec![StreamEvent::TextDelta("late".into())]),
            )),
            ms(100),
        )
        .await;
        assert!(out.interrupted);
        assert!(t < ms(500), "{t:?}");
    }

    /// Item 466's measurement, printed (`--ignored --nocapture`).
    #[tokio::test]
    #[ignore]
    async fn measure_466_stop_latency_api() {
        let ms = std::time::Duration::from_millis;
        let (t, _) = time_api_stop(
            Box::new(Stall(Mutex::new(vec![StreamEvent::TextDelta(
                "partial".into(),
            )]))),
            ms(200),
        )
        .await;
        println!("466 api streaming: {:.2} s", t.as_secs_f64());
        let (t, _) = time_api_stop(
            Box::new(SlowOpen(
                ms(8000),
                Mutex::new(vec![StreamEvent::TextDelta("late".into())]),
            )),
            ms(200),
        )
        .await;
        println!("466 api opening (8 s stall): {:.2} s", t.as_secs_f64());
    }
}
