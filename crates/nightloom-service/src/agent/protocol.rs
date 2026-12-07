//! Claude Code's `stream-json` wire format.
//!
//! One `Deserialize` per line shape, and deliberately partial: every struct
//! here ignores fields it does not name, and every tagged enum has an
//! `Unknown` arm. That is the same bet [`SessionEvent::Unknown`] makes and
//! for the same reason — this is another process's output, on its own
//! release cadence, and a new event type appearing in a `claude` update
//! must cost one ignored line rather than the rest of the turn.
//!
//! [`SessionEvent::Unknown`]: nightloom_core::SessionEvent
//!
//! Shapes captured from `claude -p --output-format stream-json --verbose
//! --include-partial-messages` on 2.1.237; the fixtures in
//! [`super::translate`] are verbatim lines from those runs.

use nightloom_core::Usage;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One line of the NDJSON stream.
#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub(super) enum Line {
    #[serde(rename = "system")]
    System(SystemLine),
    /// A passthrough of the underlying Anthropic SSE event. Present only
    /// with `--include-partial-messages`, which is why the supervisor always
    /// passes it: without these there are no deltas to stream and a turn
    /// arrives as one block at the end.
    #[serde(rename = "stream_event")]
    StreamEvent { event: StreamEv },
    #[serde(rename = "assistant")]
    Assistant(TurnLine),
    #[serde(rename = "user")]
    User(TurnLine),
    #[serde(rename = "result")]
    Result(ResultLine),
    /// Subscription budget, reported once per turn. Only ever emitted when
    /// the CLI authenticated with OAuth — an API-key run has no plan window
    /// to report — which makes its presence the one honest signal that this
    /// turn was billed to the plan and not to a key.
    #[serde(rename = "rate_limit_event")]
    RateLimitEvent { rate_limit_info: RateLimitInfo },
    /// The CLI's predicted next prompt (nightshift backlog 083): one line
    /// after `result`, only with `--prompt-suggestions true`. Measured
    /// shape on 2.1.263: `{"type":"prompt_suggestion","suggestion":"Write
    /// the code","uuid":"…","session_id":"…"}`.
    #[serde(rename = "prompt_suggestion")]
    PromptSuggestion {
        #[serde(default)]
        suggestion: String,
    },
    #[serde(other)]
    Unknown,
}

/// A line's top-level `type`, wherever the key sits (item 658): 2.1.322's
/// `result` line starts `{"duration_api_ms":…`, so a test of the line's
/// prefix misses it, and a substring test also matches a `type` nested in
/// it. The CLI's usual `{"type":"…"` start is read without a parse — this
/// runs on every line; any other order is parsed once, every other value
/// skipped unbuilt.
pub(super) fn line_type(line: &str) -> Option<&str> {
    let line = line.trim_start();
    if let Some(rest) = line.strip_prefix(r#"{"type":""#)
        && let Some(end) = rest.find('"')
        && !rest[..end].contains('\\')
    {
        return Some(&rest[..end]);
    }
    #[derive(Deserialize)]
    struct Head<'a> {
        #[serde(rename = "type", borrow)]
        kind: Option<&'a str>,
    }
    serde_json::from_str::<Head>(line).ok()?.kind
}

/// One MCP server as the init line lists it: `{"name": "openalex",
/// "status": "pending"}` — measured statuses `connected`, `pending`,
/// `needs-auth`; the headless reference also allows `failed` with an
/// `error` string, kept optional since no run here produced one.
/// `Serialize` too, since it rides out on a [`crate::TurnEvent`] as is.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct McpServerStatus {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `api_retry`'s `no_response`: how long the CLI waited for a first byte.
#[derive(Debug, Deserialize)]
pub(super) struct NoResponse {
    #[serde(default)]
    pub waited_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "subtype")]
pub(super) enum SystemLine {
    /// Session metadata, first line of the stream.
    #[serde(rename = "init")]
    Init {
        #[serde(default)]
        session_id: Option<String>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        tools: Vec<String>,
        /// What else the session has (nightshift backlog 077, 2026-09-16;
        /// keys as measured on 2.1.263, nightshift
        /// `notes/runner-design/077-measurements-2026-09-16.md`): the MCP
        /// servers with their status, the slash commands (the skills
        /// first, then the built-ins), the skills, the agents, the CLI's
        /// version and the permission mode it started in.
        #[serde(default)]
        mcp_servers: Vec<McpServerStatus>,
        #[serde(default)]
        slash_commands: Vec<String>,
        #[serde(default)]
        skills: Vec<String>,
        #[serde(default)]
        agents: Vec<String>,
        #[serde(default)]
        claude_code_version: Option<String>,
        #[serde(default, rename = "permissionMode")]
        permission_mode: Option<String>,
    },
    /// A retryable API failure, about to be retried. Reported rather than
    /// swallowed for the same reason `Retry` notifies the shell: a stall
    /// with no explanation reads as a hang.
    #[serde(rename = "api_retry")]
    ApiRetry {
        #[serde(default)]
        attempt: u32,
        #[serde(default)]
        max_retries: u32,
        #[serde(default)]
        error: Option<String>,
        /// The HTTP status, `null` when no response came back — a failed
        /// connection (items 440 + 441; CLI 2.1.312's emitter sets
        /// `error_status: h.error.status ?? null`, and calls such an
        /// error `"unknown"`).
        #[serde(default)]
        error_status: Option<u16>,
        #[serde(default)]
        retry_delay_ms: Option<u64>,
        /// Set when the call got no response at all within the CLI's wait.
        #[serde(default)]
        no_response: Option<NoResponse>,
    },
    /// A call the CLI refused because it would have prompted and nobody
    /// could answer — Manual mode, headless. Verbatim on 2.1.263
    /// (2026-09-16): `{"type":"system","subtype":"permission_denied",
    /// "tool_name":"Write","tool_use_id":"toolu_…","message":"Claude
    /// requested permissions to write to …, but you haven't granted it
    /// yet."}`. Under the Ask position this is what a turn with several
    /// calls at once comes to, since the CLI ignores `defer` for a batch.
    #[serde(rename = "permission_denied")]
    PermissionDenied {
        #[serde(default)]
        tool_name: String,
        #[serde(default)]
        tool_use_id: String,
        #[serde(default)]
        message: String,
    },
    /// A subagent's life, as the CLI narrates it beside the child's own
    /// lines (2026-09-17, nightshift backlog 152; verbatim keys on 2.1.263,
    /// `152-evidence-2026-09-17/ma.jsonl` and 104's `m1.jsonl`):
    /// `task_started` once, with the spawning call's id, the agent type,
    /// the description and the task's `prompt`; `task_progress` after each
    /// of the child's tool calls, with `usage {total_tokens, tool_uses,
    /// duration_ms}` and `last_tool_name`; `task_notification` when it
    /// ends, with `status` and the final `usage`. `task_updated` and
    /// `background_tasks_changed` carry nothing these do not and stay in
    /// `Other`. `total_tokens` is **the latest round's whole request and
    /// response** (input + cache read + cache write + output; arithmetic
    /// on `m1.jsonl`: 26,104 + 1,178 + 10 + 157 = 27,449), not a sum over
    /// rounds — the same figure the `Agent` result's `<usage>` trailer
    /// and, by its numbers, the Claude app's Running tasks show.
    #[serde(rename = "task_started")]
    TaskStarted {
        #[serde(default)]
        task_id: String,
        #[serde(default)]
        tool_use_id: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        subagent_type: String,
        #[serde(default)]
        is_backgrounded: bool,
        #[serde(default)]
        prompt: String,
        /// `local_agent` for a subagent; `local_bash` for a Bash call,
        /// which the CLI also narrates as a task — every one, foreground
        /// included (`external`, 339's `timeline-promote.txt` on 2.1.294;
        /// backlog 346). Absent on older builds, whose tasks were agents.
        #[serde(default)]
        task_type: String,
    },
    #[serde(rename = "task_progress")]
    TaskProgress {
        /// The agent's id: the key a resume by SendMessage keeps when its
        /// `tool_use_id` becomes the SendMessage call's (backlog 406).
        #[serde(default)]
        task_id: String,
        #[serde(default)]
        tool_use_id: String,
        #[serde(default)]
        usage: TaskUsage,
    },
    #[serde(rename = "task_notification")]
    TaskNotification {
        #[serde(default)]
        task_id: String,
        #[serde(default)]
        tool_use_id: String,
        #[serde(default)]
        status: String,
        #[serde(default)]
        usage: TaskUsage,
    },
    #[serde(other)]
    Other,
}

/// The CLI's own accounting of a subagent, on its task lines.
#[derive(Debug, Default, Clone, Copy, Deserialize)]
pub(super) struct TaskUsage {
    #[serde(default)]
    pub total_tokens: u64,
    #[serde(default)]
    pub tool_uses: u32,
    #[serde(default)]
    pub duration_ms: u64,
}

/// An `assistant` or `user` line: one API message, possibly a subagent's.
#[derive(Debug, Deserialize)]
pub(super) struct TurnLine {
    pub message: ApiMessage,
    /// The `task` call that spawned this, or `None` for the main thread.
    #[serde(default)]
    pub parent_tool_use_id: Option<String>,
    /// A subagent's line: its agent id (the `task_id` its task lines carry;
    /// `external`, 406's measured line on 2.1.309). Item 1119: what ties a
    /// resume narrated under a SendMessage call to the spawning call this
    /// process never saw.
    #[serde(default)]
    pub agent_id: Option<String>,
    /// A request the API refused, as the CLI's own log records it
    /// (nightshift backlog 164; `external`, read from
    /// `~/.claude/projects/…/agent-ad35855f8406e281e.jsonl` on 2.1.263):
    /// `"error":"rate_limit"`, `"apiErrorStatus":429`, and `quotaLimits`
    /// with `status: "rejected"` and the window's `resetsAt`, beside a
    /// synthetic assistant message whose text is *You've hit your session
    /// limit · resets 11:50pm (America/Los_Angeles)*. Whether the
    /// stream-json line carries the same top-level fields is unmeasured,
    /// so the translator reads all three signals and any one suffices.
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default, rename = "apiErrorStatus")]
    pub api_error_status: Option<u16>,
    #[serde(default, rename = "quotaLimits")]
    pub quota_limits: Option<RateLimitInfo>,
    /// Any API error the CLI turned into a synthetic assistant message, not
    /// only the limit (nightshift backlog 202; `external`, CLI transcript
    /// `ece63fa7….jsonl` l.48 on 2.1.282): `"isApiErrorMessage":true`,
    /// `"error":"unknown"`, model `<synthetic>`, text *API Error: Output
    /// blocked by content filtering policy*. Whether the stream-json line
    /// carries the flag is unmeasured, so the translator also reads the
    /// synthetic model with an `API Error` sentence.
    #[serde(default, rename = "isApiErrorMessage")]
    pub is_api_error_message: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct ApiMessage {
    /// Absent on some shapes, and a bare string on others — only the block
    /// array carries anything this translator acts on.
    #[serde(default)]
    pub content: Vec<Block>,
    /// The API message's id, model and usage, read for a **subagent's**
    /// line only (backlog 152): every block of one round arrives as its
    /// own `assistant` line carrying the same `id` and the same `usage`,
    /// so the id is what keeps a round from being summed once per block.
    /// That usage is the round's `message_start` figure — the prompt side
    /// (`input_tokens`, the two cache counts) is final, `output_tokens` is
    /// the placeholder (1–4 on every measured line), so a child's output
    /// is read off the CLI's `total_tokens` instead ([`super::translate`]).
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub usage: Option<RawUsage>,
    /// Item 1057: what the API changed in the request before it ran — a
    /// `thinking_dropped` entry each time it stripped earlier thinking whose
    /// signature was bound to another prefix or model. `None` when the line
    /// carried no such field (an older CLI); an empty list when it did.
    #[serde(default)]
    pub input_transformations: Option<Vec<serde_json::Value>>,
    /// Item 1198: `"refusal"` on the frame Claude Code writes when the
    /// API's safety classifier stopped the reply (2.1.337 sets it on its
    /// synthetic error message); otherwise unread.
    #[serde(default)]
    pub stop_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub(super) enum Block {
    #[serde(rename = "tool_use")]
    ToolUse {
        id: String,
        name: String,
        #[serde(default)]
        input: Value,
    },
    #[serde(rename = "tool_result")]
    ToolResult {
        tool_use_id: String,
        #[serde(default)]
        content: Value,
        #[serde(default)]
        is_error: bool,
    },
    #[serde(rename = "redacted_thinking")]
    RedactedThinking,
    /// ~~`text` and `thinking` land in `Other` and are deliberately
    /// dropped~~ — parsed since 2026-09-16 (nightshift backlog 075), and
    /// still dropped on a top-level line, where the same content already
    /// arrived as deltas on `stream_event` and emitting both would render
    /// every reply twice. A **subagent's** line (`parent_tool_use_id` set)
    /// has no deltas — measured on 2.1.263, `m075-1-forward.jsonl`: the
    /// child's text arrives whole on its `assistant` line and nowhere
    /// else — so there these are the only copy, and they are emitted.
    #[serde(rename = "text")]
    Text {
        #[serde(default)]
        text: String,
    },
    #[serde(rename = "thinking")]
    Thinking {
        #[serde(default)]
        thinking: String,
    },
    #[serde(other)]
    Other,
}

/// The Anthropic SSE event carried inside a `stream_event` line.
#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub(super) enum StreamEv {
    #[serde(rename = "content_block_delta")]
    ContentBlockDelta { delta: Delta },
    /// A round opens (nightshift backlog 590). Read for its usage alone:
    /// the prompt side is final here — the whole request this round sent —
    /// which is the exact anchor of the live context reading.
    #[serde(rename = "message_start")]
    MessageStart {
        #[serde(default)]
        message: StartHead,
    },
    /// A block opens. Read only for its type: a text block that follows
    /// text with nothing between (two rounds' replies, as a background
    /// subagent's report makes) is a new paragraph, not a continuation —
    /// nightshift backlog 152's "…notifies me.The agent said: hello".
    #[serde(rename = "content_block_start")]
    ContentBlockStart {
        #[serde(default)]
        content_block: BlockHead,
    },
    /// Carries the round's final usage. Emitted once per API call, which is
    /// what makes it the right feed for a context gauge — see
    /// [`TurnEvent::Usage`](crate::TurnEvent::Usage).
    #[serde(rename = "message_delta")]
    MessageDelta {
        #[serde(default)]
        usage: Option<RawUsage>,
        /// Item 1198: the round's `stop_reason`, read for `"refusal"` —
        /// the API's safety classifier ending the stream.
        #[serde(default)]
        delta: Option<DeltaHead>,
    },
    #[serde(other)]
    Other,
}

/// The `delta` of a `message_delta`: its stop reason alone (item 1198).
#[derive(Debug, Default, Deserialize)]
pub(super) struct DeltaHead {
    #[serde(default)]
    pub stop_reason: Option<String>,
}

/// The head of a `message_start`: its usage alone (backlog 590).
#[derive(Debug, Default, Deserialize)]
pub(super) struct StartHead {
    #[serde(default)]
    pub usage: Option<RawUsage>,
    /// The round's message id (item 723): the `assistant` line carrying
    /// the same id was streamed, so its text already arrived as deltas.
    #[serde(default)]
    pub id: Option<String>,
}

/// The head of a `content_block_start`: its type alone (`text`,
/// `thinking`, `tool_use`, …).
#[derive(Debug, Default, Deserialize)]
pub(super) struct BlockHead {
    #[serde(rename = "type", default)]
    pub kind: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub(super) enum Delta {
    #[serde(rename = "text_delta")]
    Text { text: String },
    #[serde(rename = "thinking_delta")]
    Thinking { thinking: String },
    /// A tool call's arguments as they stream. Read only for their length
    /// (backlog 590: the live context estimate) — the arguments themselves
    /// arrive already assembled on the `assistant` line.
    #[serde(rename = "input_json_delta")]
    InputJson {
        #[serde(default)]
        partial_json: String,
    },
    /// `signature_delta` lands here: signatures are Claude Code's to replay
    /// into its own session. ~~And `input_json_delta`~~ (read for its length
    /// since 2026-11-10, backlog 590).
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub(super) struct ResultLine {
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub total_cost_usd: Option<f64>,
    #[serde(default)]
    pub num_turns: Option<u32>,
    #[serde(default)]
    pub usage: Option<RawUsage>,
    /// `end_turn` on the common path; `tool_deferred` when a hook parked
    /// a call (2026-09-16, nightshift backlog 084). Then `result` is the
    /// empty string, `is_error` false, and the call is in
    /// `deferred_tool_use`. Verbatim on 2.1.263: `"stop_reason":
    /// "tool_deferred","terminal_reason":"tool_deferred",…,"result":"",
    /// "deferred_tool_use":{"id":"toolu_…","name":"Write","input":{…}}`.
    #[serde(default)]
    pub stop_reason: Option<String>,
    #[serde(default)]
    pub deferred_tool_use: Option<super::ask::DeferredCall>,
    /// The calls the CLI's permission check refused during the turn — a
    /// read outside the working directories under Ask, which the prompt
    /// host denies at once (see `ask::PromptTool`). Measured 2026-09-17
    /// on the headless shape and with a denying prompt host alike:
    /// `[{"tool_name":"Read","tool_use_id":"toolu_…","tool_input":
    /// {"file_path":"…"}}]`. Read for nightshift backlog 143's post-turn
    /// entrance: the folder the model was refused is offered for a grant.
    #[serde(default)]
    pub permission_denials: Vec<DeniedCall>,
}

/// One refused call, as the `result` line's `permission_denials` names it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct DeniedCall {
    pub tool_name: String,
    #[serde(default)]
    pub tool_use_id: String,
    #[serde(default)]
    pub tool_input: serde_json::Value,
}

/// The plan's rate-limit window, as the CLI reports it.
///
/// `Serialize` as well, because this is the one figure in a turn's outcome
/// that is about what the turn actually spent, and a windowed shell has to
/// get it across a command boundary to say so.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RateLimitInfo {
    /// `allowed`, or a throttled state.
    #[serde(default)]
    pub status: Option<String>,
    /// Which window this is — `five_hour`, `weekly`.
    #[serde(default, rename = "rateLimitType")]
    pub window: Option<String>,
    /// Unix seconds at which the window rolls over.
    #[serde(default, rename = "resetsAt")]
    pub resets_at: Option<i64>,
    #[serde(default, rename = "isUsingOverage")]
    pub using_overage: bool,
    /// Share of `window` used, 0–1. Measured on 2.1.263 (2026-09-16,
    /// nightshift backlog 073); the 2.1.237 fixture in `translate.rs`
    /// carries none, so absent on a build that does not send it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utilization: Option<f64>,
    /// Both windows in one event, 2.1.263: the live percentages the top
    /// bar's plan chip prefers over any file, since they are this turn's.
    #[serde(
        default,
        rename = "unifiedWindows",
        skip_serializing_if = "Option::is_none"
    )]
    pub unified_windows: Option<UnifiedWindows>,
}

/// `rate_limit_info.unifiedWindows` (2.1.263): each window's share used
/// and reset time, whichever window the event itself was about.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct UnifiedWindows {
    #[serde(default)]
    pub five_hour: Option<WindowReading>,
    #[serde(default)]
    pub seven_day: Option<WindowReading>,
}

/// One window of [`UnifiedWindows`].
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct WindowReading {
    /// 0–1.
    #[serde(default)]
    pub utilization: Option<f64>,
    /// Unix seconds.
    #[serde(default, rename = "resetsAt")]
    pub resets_at: Option<i64>,
}

/// Anthropic's usage shape, passed through by the CLI unchanged.
#[derive(Debug, Default, Clone, Deserialize)]
pub(super) struct RawUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: Option<u64>,
    #[serde(default)]
    cache_read_input_tokens: Option<u64>,
    #[serde(default)]
    output_tokens_details: Option<OutputDetails>,
    /// The write split by lifetime (nightshift backlog 063). Where the CLI
    /// puts it depends on the line: at the top of `usage` on the
    /// `assistant` and `result` lines and on `message_start`, but on
    /// `message_delta` — the one line the translator reads usage from — it
    /// is *only* inside `usage.iterations[]`, one entry per server-side
    /// iteration of the round. Measured 2026-09-15 on 2.1.263, one turn:
    /// `{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":7619}`,
    /// the hour being what this engine writes with.
    #[serde(default)]
    cache_creation: Option<CacheCreation>,
    /// `null` on the CLI's synthetic messages (backlog 202, `ece63fa7…`
    /// l.48), which a bare `Vec` refuses — and a refused line is a line
    /// the translator never sees.
    #[serde(default, deserialize_with = "null_as_empty")]
    iterations: Vec<Iteration>,
}

/// A list field the CLI writes as `null` when it has nothing.
fn null_as_empty<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

#[derive(Debug, Default, Clone, Deserialize)]
struct OutputDetails {
    #[serde(default)]
    thinking_tokens: Option<u64>,
}

/// `usage.cache_creation`, the API's own field names.
#[derive(Debug, Default, Clone, Deserialize)]
struct CacheCreation {
    #[serde(default)]
    ephemeral_5m_input_tokens: Option<u64>,
    #[serde(default)]
    ephemeral_1h_input_tokens: Option<u64>,
}

/// One entry of `usage.iterations`; only the breakdown is wanted from it,
/// since the totals beside it are already summed at the top.
#[derive(Debug, Default, Clone, Deserialize)]
struct Iteration {
    #[serde(default)]
    cache_creation: Option<CacheCreation>,
}

impl RawUsage {
    /// Normalize to [`Usage`], where `input_tokens` is the **whole** prompt.
    ///
    /// This is the same summing [`Anthropic::read_input_usage`] does, and it
    /// has to be done here too rather than inherited: the CLI hands
    /// Anthropic's accounting through untouched, so `input_tokens` arrives
    /// as the tokens that were neither read from nor written to the cache.
    /// Taken at face value a cached prompt reads near-empty — which is
    /// exactly the turn where the gauge matters most.
    ///
    /// [`Anthropic::read_input_usage`]: nightloom_providers::Anthropic
    pub fn to_usage(&self) -> Usage {
        let read = self.cache_read_input_tokens;
        let write = self.cache_creation_input_tokens;
        let (five, hour) = self.cache_split();
        Usage {
            input_tokens: self.input_tokens + read.unwrap_or(0) + write.unwrap_or(0),
            output_tokens: self.output_tokens,
            reasoning_tokens: self
                .output_tokens_details
                .as_ref()
                .and_then(|d| d.thinking_tokens),
            cache_read_tokens: read,
            cache_write_tokens: write,
            cache_write_5m_tokens: five,
            cache_write_1h_tokens: hour,
        }
    }

    /// The write split by lifetime, from the top-level object when the line
    /// carries one and otherwise summed over `iterations`; `None` on a line
    /// with neither, which is "not reported" rather than "nothing written".
    fn cache_split(&self) -> (Option<u64>, Option<u64>) {
        let split = |c: &CacheCreation| (c.ephemeral_5m_input_tokens, c.ephemeral_1h_input_tokens);
        if let Some(c) = &self.cache_creation {
            return split(c);
        }
        let mut five = None;
        let mut hour = None;
        for c in self
            .iterations
            .iter()
            .filter_map(|i| i.cache_creation.as_ref())
        {
            let (f, h) = split(c);
            if let Some(f) = f {
                *five.get_or_insert(0) += f;
            }
            if let Some(h) = h {
                *hour.get_or_insert(0) += h;
            }
        }
        (five, hour)
    }
}

/// The one line Nightloom writes *to* the CLI, when a turn has attachments.
///
/// Everything above reads the stream; this is the only shape that goes the
/// other way. With `--input-format stream-json` the CLI takes its user turn
/// on stdin as a `user` line carrying a Messages-API message, and that
/// message's `content` may be the block list rather than a string — which is
/// how an image or a PDF reaches the model at all, since argv carries text and
/// nothing else. The shape is the one the Agent SDK sends on its own behalf
/// (`external`, the SDK "Streaming Input" page shows exactly this `image`
/// block and lists image uploads as a streaming-mode-only capability), and
/// it was verified live on 2.1.263: a `document` block is accepted the same
/// way, and both survive a `--resume` of a session whose earlier turns went
/// on argv (`agent-attachments-report-2026-09-14.md` in the nightshift
/// repo).
///
/// Caption first, then images, then documents — the log's own order, and
/// the order the provider adapters build a user message in, so what the
/// agent saw and what the transcript replays are the same message. A caption
/// of nothing is still sent as a text block: the CLI has no "attachment
/// only" turn, and an empty string is what the composer sends for one.
///
/// `parent_tool_use_id` is `null` for a top-level turn. The SDK writes the
/// field on every user line it sends, so it is written here too rather than
/// left for the CLI to default — whether it would is not something that was
/// checked, and matching the SDK's shape exactly costs one key.
pub(super) fn user_line(input: &crate::TurnInput) -> String {
    let content = user_content(&input.text, &input.images, &input.documents);
    let line = serde_json::json!({
        "type": "user",
        "message": { "role": "user", "content": content },
        "parent_tool_use_id": Value::Null,
    });
    // NDJSON: the newline is the frame, and the CLI waits for it.
    format!("{line}\n")
}

/// A user turn's `content` block list as [`user_line`] sends it — caption,
/// images, documents. Also what an edit that changes a past turn's
/// attachments writes into the CLI's copy of that turn (2026-10-11,
/// nightshift item 336, `CliSession::rewrite_user`), so the edited turn
/// reads in the CLI's history as if it had been sent that way. Also what a
/// mid-turn message with files carries (nightshift backlog 339,
/// [`super::inbox`]).
pub(crate) fn user_content(
    text: &str,
    images: &[nightloom_core::ImageInput],
    documents: &[nightloom_core::DocumentInput],
) -> Vec<Value> {
    let mut content = vec![serde_json::json!({ "type": "text", "text": text })];
    content.extend(images.iter().map(|img| {
        serde_json::json!({
            "type": "image",
            "source": { "type": "base64", "media_type": img.media_type, "data": img.data },
        })
    }));
    content.extend(documents.iter().map(|doc| {
        // A text attachment goes as text, as on every provider (item 277).
        if doc.is_text() {
            return serde_json::json!({
                "type": "text",
                "text": nightloom_core::text_attachment(&doc.name, &doc.decoded_text()),
            });
        }
        serde_json::json!({
            "type": "document",
            "source": { "type": "base64", "media_type": doc.media_type, "data": doc.data },
            "title": doc.name,
        })
    }));
    content
}

#[cfg(test)]
mod tests {
    use super::line_type;

    /// Item 658: the `type` key read wherever it sits — the CLI's usual
    /// order, 2.1.322's `result` order, and never a `type` nested deeper.
    #[test]
    fn a_lines_type_is_read_wherever_the_key_sits() {
        let old = r#"{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"done"}"#;
        let new = r#"{"duration_api_ms":2219,"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1},"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"done"}"#;
        assert_eq!(line_type(old), Some("result"));
        assert_eq!(line_type(new), Some("result"));
        // A nested `type` first, the line's own after it.
        let nested = r#"{"message":{"content":[{"type":"result"}]},"type":"assistant","parent_tool_use_id":null}"#;
        assert_eq!(line_type(nested), Some("assistant"));
        // Nested only: no type of its own.
        assert_eq!(line_type(r#"{"event":{"type":"result"}}"#), None);
        assert_eq!(line_type("  {\"type\":\"user\",\"x\":1}\r"), Some("user"));
        assert_eq!(line_type("not json"), None);
        assert_eq!(line_type(""), None);
        // An escape in the value: not one of the CLI's types, read as none.
        assert_eq!(line_type("{\"type\":\"res\\u0075lt\"}"), None);
    }
}
