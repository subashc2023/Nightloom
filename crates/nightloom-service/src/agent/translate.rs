//! Claude Code's NDJSON, translated into [`TurnEvent`].
//!
//! `TurnEvent` is the seam both shells already render, so a faithful
//! translation here is the whole integration: the CLI's `render` and the
//! desktop's `turn-event` listener light up with no changes at all.
//!
//! The translator is a pure function of the byte stream — no process, no
//! clock, no network — which is what lets it be tested against verbatim
//! captured lines, the same shape as the adapter tests that assert on
//! request-body JSON.

use super::ask::DeferredCall;
use super::protocol::{
    ApiMessage, Block, Delta, DeniedCall, Line, RateLimitInfo, ResultLine, StreamEv, SystemLine,
    TaskUsage, TurnLine,
};
use crate::TurnEvent;
use crate::cli_auth::is_sign_in_failure;
use nightloom_core::Usage;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// What the turn produced beyond its rendered events.
#[derive(Debug, Default, Clone)]
pub struct AgentOutcome {
    /// The final assistant text, as the CLI itself summarized it.
    pub text: String,
    /// Claude Code's session id — the handle `--resume` takes.
    pub session_id: Option<String>,
    /// The model the CLI resolved to, from the `init` line.
    pub model: Option<String>,
    /// Summed across every round of the turn.
    pub usage: Usage,
    /// The newest round's own usage (nightshift item 675): its prompt plus
    /// its output is what the next request carries — the context — where
    /// [`Self::usage`] counts the prefix once per round. `None` when no
    /// round reported.
    pub last_round: Option<Usage>,
    /// The first round's own usage (item 699): its cache read against the
    /// context the run resumed says whether the run found the cache warm —
    /// a later round reads back what the first one wrote, so the newest
    /// round's read hides a miss. `None` when no round reported.
    pub first_round: Option<Usage>,
    /// The CLI's own client-side estimate, and **not** a bill: under a
    /// subscription nothing here is charged per token. Carried so a shell
    /// can show what the same turn would have cost on the API, which is the
    /// only reading of this number that is true.
    ///
    /// **This process's own spend** since item 675 (2026-11-12): the
    /// `result` line's `total_cost_usd` is the session's running total — a
    /// resumed or forked process restores the cost of everything before it
    /// — so [`super::Agent`] takes what it restored off before handing
    /// the outcome on (`session_figures::own_cost`). Straight from the
    /// translator it is still the CLI's total.
    pub cost_usd: Option<f64>,
    /// Assistant turns the CLI took internally, tool rounds included.
    pub rounds: Option<u32>,
    /// The plan window, when the run authenticated with OAuth.
    pub rate_limit: Option<RateLimitInfo>,
    /// The turn was stopped by the plan's usage limit (nightshift backlog
    /// 164): a 429 the CLI reports as a synthetic assistant message. `Some`
    /// makes the turn *paused by the limit*, resumable after `resets_at`,
    /// rather than failed. Read from any of three signals — see
    /// `TurnLine::error` in `protocol.rs`.
    pub limit: Option<LimitHit>,
    /// Retries and other things worth saying out loud once.
    pub notices: Vec<String>,
    /// The CLI reported the turn itself as failed.
    pub is_error: bool,
    /// The call the CLI exited on, waiting for an answer (2026-09-16,
    /// nightshift backlog 084). `Some` exactly when the `result` line said
    /// `stop_reason: "tool_deferred"`; the process is gone, the session on
    /// disk still holds the call, and the turn is not over until a
    /// `--resume` runs it or refuses it — see [`super::ask`].
    pub deferred: Option<DeferredCall>,
    /// The calls the CLI refused on permission during the turn (nightshift
    /// backlog 143, pass 2): under Ask, a read outside the folders the
    /// chat may see is one — the prompt host denies it rather than pausing
    /// (see [`super::ask::PromptTool`]) and the model is told; this is how
    /// the shell learns which folder, so the rail can offer the grant. As
    /// the last `result` line listed them.
    pub denied: Vec<DeniedCall>,
    /// The API error the CLI ended the turn with, when it was not the
    /// usage limit (nightshift backlog 202) — a content-filter block, say.
    /// The CLI's own sentence, for a notice and the log's stop reason; a
    /// turn stopped this way otherwise ends silently.
    pub api_error: Option<String>,
    /// The CLI refused the turn because it is signed out (backlog 409): its
    /// OAuth session expired and could not be refreshed, or it was never
    /// logged in. Read from the CLI's own failure ([`is_sign_in_failure`]);
    /// `api_error` still holds its sentence.
    pub signed_out: bool,
    /// Item 1198: the API's safety classifier stopped the reply — Anthropic's
    /// stop, not Nightloom's. `api_error` then holds [`REFUSED_LINE`], one
    /// short line, never the CLI's paragraph or the reply itself.
    pub refused: bool,
    /// The CLI's `result` line was read (backlog 332). A stream that ends
    /// without one lost its tail somewhere — the reply was cut off.
    pub result_seen: bool,
    /// Why the reply ended before its `result` line (backlog 332), set by
    /// the driver: the text that arrived is kept, and this says so.
    pub cut_off: Option<String>,
    /// `stream_event` lines read (item 723): zero on a turn whose every
    /// round came whole — the CLI's non-streaming fallback after its
    /// streamed request failed.
    pub stream_events: u32,
    /// Main-thread rounds whose text arrived whole on their `assistant`
    /// line, with no `message_start` for them (item 723), and so were
    /// emitted from it.
    pub whole_rounds: u32,
    /// Item 1057: the main thread's `thinking_dropped` input
    /// transformations, once per API message — `None` when no main-thread
    /// line reported the field at all (so "none dropped" is told from "not
    /// reported").
    pub thinking_dropped: Option<u32>,
    /// Item 1192d: the images each tool result carried, by call id — kept
    /// only when the translator was asked to ([`Translator::keep_images`]):
    /// an aside's fork writes no session file, so its screenshots exist
    /// nowhere else once the stream is read.
    pub tool_images: HashMap<String, super::cli_session::ToolResultImages>,
}

/// The usage limit that stopped a turn (nightshift backlog 164).
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct LimitHit {
    /// Unix seconds at which the window rolls over, when the CLI said.
    pub resets_at: Option<i64>,
    /// `five_hour`, `seven_day`, when the CLI said.
    pub window: Option<String>,
    /// The CLI's own sentence, for the transcript's mark.
    pub text: String,
    /// The spawning calls of the subagents that died on it, each once, in
    /// the order they died — a resume names them so the parent continues
    /// them rather than relaunching.
    pub subagents: Vec<String>,
    /// Every child that had not returned when the limit ended the turn
    /// (backlog 164, pass 2): those in `subagents`, then any other whose
    /// last status was not `completed` — a background child's own lines
    /// need not reach this stream. Each with the agent id SendMessage
    /// takes, which the parent never got for a child whose call failed.
    /// Filled by [`Translator::finish`].
    pub agents: Vec<StoppedAgent>,
}

/// A subagent the usage limit stopped before it returned (backlog 164,
/// pass 2), as the stream named it.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct StoppedAgent {
    /// The spawning call's id — what the transcript's `<subagent>` blocks
    /// carry.
    pub tool_use_id: String,
    /// The CLI's agent id (`system/task_started`'s `task_id`, the
    /// `agent-<id>.jsonl` name): what SendMessage takes. Empty when no
    /// `task_started` line was seen for the call.
    pub agent_id: String,
    /// The spawning call's description, when the CLI gave one.
    pub description: String,
    /// The child's last status on the stream (`running`, `failed`, …).
    pub status: String,
}

/// The CLI's synthetic message for a refused request, as it begins.
pub const LIMIT_TEXT_PREFIX: &str = "You've hit your";

/// Item 1198: the one line a turn the API's safety classifier stopped is
/// said with — in the footer, the aside's note and the toast alike. The
/// desktop's `REFUSED_LINE` (`replyFooter.ts`) mirrors it.
pub const REFUSED_LINE: &str = "Anthropic's safety classifier stopped this reply — not Nightloom";

/// Item 1198: whether the CLI's own sentence is its refusal message —
/// "…'s safeguards flagged this message" on 2.1.337, "…violate our Usage
/// Policy" on older builds.
pub fn is_refusal_text(text: &str) -> bool {
    text.contains("safeguards flagged this message")
        || text.contains("Usage Policy")
        || text.contains("can't help with this. Start a new session")
}

/// Feeds lines in, gets [`TurnEvent`]s out, accumulates an [`AgentOutcome`].
#[derive(Debug, Default)]
pub struct Translator {
    /// `tool_use_id` → tool name. `TurnEvent::ToolResult` carries a name and
    /// Claude Code's `tool_result` block does not, so the pairing has to be
    /// remembered from the call that opened it.
    pending: HashMap<String, String>,
    /// One ledger per subagent, keyed by the spawning call's id (backlog
    /// 152): what [`TurnEvent::SubagentStatus`] is drawn from, kept whole
    /// so every emission carries the row entire.
    subagents: HashMap<String, SubagentLedger>,
    /// The ledgers' keys in the order first seen (backlog 164, pass 2), so
    /// the children a limit stopped are named in the order they started.
    subagent_order: Vec<String>,
    /// The calls the CLI narrates as tasks that are not subagents (backlog
    /// 346): a Bash call's `task_started` has `task_type: "local_bash"`,
    /// and its progress and end lines carry only its call id. Each became
    /// a Running-tasks row, so the top bar read "1 agent · 1 running"
    /// over a sleep and "6 agents · done" after six of them.
    not_agents: HashSet<String>,
    /// The foreground Bash commands that started since the last
    /// [`Translator::take_bash`] (item 633): `(call id, task id)`, for the
    /// read loop's tail of the CLI's spool ([`super::bash_tail`]).
    bash_started: Vec<(String, String)>,
    /// The not-agent tasks that ended since the last take (their
    /// `task_notification`).
    bash_ended: Vec<String>,
    /// Each agent's first spawning call, by its `task_id` (backlog 406):
    /// a SendMessage that resumes a finished agent makes the CLI narrate
    /// the resumed run under the SendMessage call's id (measured on
    /// 2.1.309), which would open a nameless second row and leave the
    /// original reading done while the agent works.
    spawned_by: HashMap<String, String>,
    /// A resuming call's id → the spawning call's (406), for task lines
    /// that name only the call.
    aliases: HashMap<String, String>,
    /// Where each `rate_limit_event`'s five-hour figure is written for the
    /// Agent hook (backlog 165, `brief::USAGE_FILE`); `None` writes nothing.
    pub usage_sink: Option<std::path::PathBuf>,
    /// Item 1192d: keep each tool result's images in the outcome
    /// (`AgentOutcome::tool_images`) — an aside's, whose fork keeps no
    /// session file to read them from later. Off for the chat's own turns,
    /// whose images are read from the CLI's session file.
    pub keep_images: bool,
    outcome: AgentOutcome,
    /// The last character of the main thread's prose since its last call,
    /// result or thought — `None` when the next text starts a block of its
    /// own anyway (backlog 152).
    prose_tail: Option<char>,
    /// A new text block opened right after prose: its first delta is led
    /// by a paragraph break, or the two run together in the transcript and
    /// the log ("…notifies me.The agent said: hello", walk 2026-09-25).
    text_break: bool,
    /// Item 1091: the prose's last character when a message was injected
    /// mid-turn (a subagent's hand-back, a notification, a held message):
    /// the next prose is led by a paragraph break from it even if the
    /// model thinks first — a thought clears `prose_tail` (an empty
    /// thinking block did, and "…</ask>The researcher" ran together).
    boundary_tail: Option<char>,
    /// The live context reading (backlog 590).
    live: LiveContext,
    /// The rounds that streamed, by the id their `message_start` named
    /// (item 723): an `assistant` line for any other id came whole.
    streamed: HashSet<String>,
    /// The newest round's `message_start` usage while no `message_delta`
    /// has closed it (item 786): a run killed mid-answer still says what
    /// its request read and wrote, so [`Self::finish`] gives it to the
    /// rounds when nothing else did.
    open_start: Option<Usage>,
    /// Item 1260: the run's first round was sent as [`TurnEvent::FirstRound`].
    first_round_sent: bool,
    /// `stream_event` lines since the last main-thread `assistant` or
    /// `user` line (item 723), where the rounds have no ids to go by.
    events_since_line: u32,
    /// The whole rounds counted in `whole_rounds`, once per id: the CLI
    /// writes one `assistant` line per block, each with the round's id.
    whole_ids: HashSet<String>,
    /// Item 1057: the main-thread messages whose input transformations
    /// were counted, once per id.
    transformed_ids: HashSet<String>,
    /// Item 1119: every SendMessage call seen, by id.
    send_calls: HashSet<String>,
    /// Item 1119: a resume by SendMessage of an agent spawned in an earlier
    /// turn's process, by its `task_id`, until one of its own lines names
    /// the spawning call. Until then it is no row: a row keyed by the
    /// SendMessage call would be a second, nameless one, and the spawning
    /// call's row — revived by the child's lines — was never closed by the
    /// notification, which went to the other (PoC 6, 2026-12-01 4:09 PM:
    /// "Session cut — 1 agent was stopped: a subagent" after a resume that
    /// finished).
    unplaced: HashMap<String, Unplaced>,
    /// Item 1119: each agent id a child's line named, → its spawning call.
    agent_parent: HashMap<String, String>,
    /// Item 1198: the main thread's reply text, block by block, as its
    /// `assistant` lines carried it — so a failed `result` that merely
    /// repeats the reply is never taken for the turn's error.
    reply_texts: Vec<String>,
}

/// Item 1119: a resume's `task_started` line, held until its child names
/// the spawning call.
#[derive(Debug, Default)]
struct Unplaced {
    call: String,
    description: String,
    subagent_type: String,
    background: bool,
}

/// The context a reply has built so far, as the stream lets it be known
/// (nightshift backlog 590, his "calculate context like in the middle of a
/// reply … and like take estimates"). Exact at each round's two ends — the
/// `message_start` usage is the whole prompt that round sent, the
/// `message_delta` usage that plus the round's output — and between them
/// an estimate of what has streamed since, by characters: three to a token
/// for everything — measured 2026-11-10 on a real Claude Code turn (2.1.322,
/// Haiku 4.5): 3,294 characters of markdown reply cost 1,140 output tokens
/// (2.9 a token), so the usual "four for English" undercounted a reply by a
/// quarter. Thinking makes the estimate rough:
/// Claude Code streams a summary of it, not every token it cost. Nothing
/// is sent before the first exact figure, and the estimate goes out once
/// it has grown by [`LiveContext::STEP`] tokens, not on every delta.
#[derive(Debug, Default)]
struct LiveContext {
    exact: u64,
    steps: u32,
    prose_chars: u64,
    dense_chars: u64,
    thinking_chars: u64,
    /// Of `dense_chars`, the tool-call arguments alone (item 829).
    args_chars: u64,
    sent: u64,
}

/// What a character run streamed since the last exact figure is.
#[derive(Debug, Clone, Copy)]
enum Streamed {
    Prose,
    Dense,
    /// A tool call's arguments as they stream: dense, and counted apart
    /// for the working line's "writing a call" (item 829).
    Args,
    Thinking,
}

impl LiveContext {
    /// Tokens of estimate between two sends (~100 characters).
    const STEP: u64 = 32;
    /// Characters to a token, for every kind (see the type's note).
    const CHARS_PER_TOKEN: u64 = 3;

    fn estimate(&self) -> u64 {
        (self.prose_chars + self.thinking_chars + self.dense_chars).div_ceil(Self::CHARS_PER_TOKEN)
    }

    fn event(&self) -> TurnEvent {
        TurnEvent::ContextLive {
            exact_tokens: self.exact,
            estimate_tokens: self.estimate(),
            rough: self.thinking_chars > 0,
            steps: self.steps,
            writing_chars: self.args_chars,
        }
    }

    /// An exact figure: the estimate starts again from it.
    fn exact(&mut self, tokens: u64) -> TurnEvent {
        *self = LiveContext {
            exact: tokens,
            steps: self.steps + 1,
            ..LiveContext::default()
        };
        self.event()
    }

    /// Characters streamed; an event once the estimate has grown a step.
    fn grow(&mut self, kind: Streamed, chars: usize) -> Option<TurnEvent> {
        if self.steps == 0 || chars == 0 {
            return None;
        }
        let n = chars as u64;
        match kind {
            Streamed::Prose => self.prose_chars += n,
            Streamed::Dense => self.dense_chars += n,
            Streamed::Args => {
                self.dense_chars += n;
                self.args_chars += n;
            }
            Streamed::Thinking => self.thinking_chars += n,
        }
        let est = self.estimate();
        (est >= self.sent + Self::STEP).then(|| {
            self.sent = est;
            self.event()
        })
    }
}

/// A subagent's accounting, as the stream lets it be kept (2026-09-17,
/// nightshift backlog 152). Two sources, and what each is good for:
///
/// - The child's own `assistant` lines carry `message.usage` — the round's
///   `message_start` figure, so the **prompt side is final** (`input`, the
///   cache read, the cache write) and **`output_tokens` is a placeholder**
///   (1–4 on every measured line, whatever the reply). One line per block,
///   the same `message.id` and usage on each, so a round is summed once
///   by its id.
/// - The CLI's `task_progress` (after each of the child's tool calls) and
///   `task_notification` (at its end) carry `total_tokens` = the latest
///   round's whole request and response, `tool_uses` and `duration_ms`.
///
/// So a round's output is `total_tokens − that round's prompt` once a
/// task line has reported it (arithmetic on 104's `m1.jsonl`: 26,271 −
/// 26,114 = 157; the final round 28,127 − 27,821 = 306), and `usage` sums
/// the rounds. `tokens` is the CLI's figure itself — the Claude app's
/// number, kept as it is. A round the CLI never reported (a child killed
/// mid-round) keeps output 0, which is a floor, not a claim.
#[derive(Debug, Default, Clone)]
struct SubagentLedger {
    task_id: String,
    subagent_type: String,
    description: String,
    prompt: String,
    status: String,
    background: bool,
    model: Option<String>,
    tokens: u64,
    tool_uses: u32,
    duration_ms: u64,
    /// The rounds seen: `(message id, the round's prompt tokens, its
    /// output as derived, its prompt usage)`.
    rounds: Vec<Round>,
}

#[derive(Debug, Clone)]
struct Round {
    id: String,
    prompt_tokens: u64,
    output_tokens: u64,
    usage: Usage,
}

impl SubagentLedger {
    /// The sum over rounds, output from the CLI's totals.
    fn usage(&self) -> Usage {
        let mut sum = Usage::default();
        for r in &self.rounds {
            let mut u = r.usage;
            u.output_tokens = r.output_tokens;
            sum.add(u);
        }
        sum
    }

    /// A new round of the child's, by message id; `false` when the line
    /// is another block of a round already counted.
    fn round(&mut self, id: &str, usage: Usage) -> bool {
        if self.rounds.iter().any(|r| r.id == id) {
            return false;
        }
        self.rounds.push(Round {
            id: id.to_string(),
            prompt_tokens: usage.input_tokens,
            output_tokens: 0,
            usage: Usage {
                output_tokens: 0,
                ..usage
            },
        });
        true
    }

    /// The CLI's figures for the latest round; its output is what the
    /// total says beyond the round's prompt.
    fn task(&mut self, t: TaskUsage) {
        self.tokens = t.total_tokens;
        self.tool_uses = t.tool_uses;
        self.duration_ms = t.duration_ms;
        if let Some(last) = self.rounds.last_mut() {
            last.output_tokens = t.total_tokens.saturating_sub(last.prompt_tokens);
        }
    }

    fn event(&self, tool_use_id: &str) -> TurnEvent {
        TurnEvent::SubagentStatus {
            tool_use_id: tool_use_id.to_string(),
            task_id: self.task_id.clone(),
            subagent_type: self.subagent_type.clone(),
            description: self.description.clone(),
            prompt: self.prompt.clone(),
            status: self.status.clone(),
            background: self.background,
            model: self.model.clone(),
            tokens: self.tokens,
            tool_uses: self.tool_uses,
            duration_ms: self.duration_ms,
            usage: self.usage(),
            rounds: self.rounds.len() as u32,
        }
    }
}

/// Whether a `task_started` line's `task_type` is a subagent (backlog
/// 346): `local_agent` (and a `remote_agent`, by its name), or none at all
/// — the builds before `task_type` narrated only subagents. Anything else
/// (`local_bash`, measured) is a call the transcript already shows and the
/// Running-tasks rows do not count.
fn is_agent_task(task_type: &str) -> bool {
    task_type.is_empty() || task_type.ends_with("_agent")
}

/// The children a limit stopped (backlog 164, pass 2): first those whose
/// own line carried the limit, in the order they died, then every other
/// child seen whose last status is not `completed`, in the order it
/// started. A child that completed is not named — its result reached the
/// parent.
fn stopped_agents(
    died: &[String],
    order: &[String],
    ledgers: &HashMap<String, SubagentLedger>,
) -> Vec<StoppedAgent> {
    let open = order
        .iter()
        .filter(|id| !died.contains(id))
        .filter(|id| ledgers.get(*id).is_some_and(|l| l.status != "completed"));
    died.iter()
        .chain(open)
        .map(|id| {
            let l = ledgers.get(id).cloned().unwrap_or_default();
            StoppedAgent {
                tool_use_id: id.clone(),
                agent_id: l.task_id,
                description: l.description,
                status: l.status,
            }
        })
        .collect()
}

/// What goes between prose ending in `tail` and a new text block starting
/// with `next`, so they read as two paragraphs (backlog 152): nothing when
/// the break is already there, one newline to finish it, else two.
fn paragraph_break(tail: char, next: &str) -> String {
    let starts_nl = next.starts_with('\n');
    match (tail == '\n', starts_nl) {
        (true, true) => String::new(),
        (true, false) | (false, true) => "\n".to_string(),
        (false, false) => "\n\n".to_string(),
    }
}

impl Translator {
    pub fn new() -> Self {
        Self::default()
    }

    /// A translator for the resume of a deferred call: the `tool_result`
    /// that opens that stream belongs to a call this process never saw
    /// announced, so its pairing is seeded from the outcome that deferred
    /// it — or the result would render under the name `unknown`.
    pub fn resuming(call: &DeferredCall) -> Self {
        let mut t = Self::default();
        t.pending.insert(call.id.clone(), call.name.clone());
        t
    }

    /// Translate one line. Unparseable lines yield nothing rather than
    /// failing the turn — the log is another process's and a build of it
    /// newer than this one is expected, not exceptional.
    pub fn push(&mut self, line: &str) -> Vec<TurnEvent> {
        let line = line.trim();
        if line.is_empty() {
            return Vec::new();
        }
        let mut out = self.injected(line);
        let Ok(parsed) = serde_json::from_str::<Line>(line) else {
            return out;
        };
        out.extend(self.translate(parsed));
        out
    }

    /// Item 1091: a `user` line that carries no tool's result is a message
    /// reaching the model — its hand-back from a subagent ("Another Claude
    /// session sent a message"), a task's notification, his held message,
    /// a note on stdin, a turn's own prompt replayed. The model answers it
    /// with a new message, so the prose before it ends: a boundary event
    /// for the window and the log, and a paragraph break owed to the next
    /// prose for whatever only joins the text (an aside, the phone).
    /// Most of these lines carry their content as a bare string, which
    /// [`Line`] refuses — so they are read here, before it.
    fn injected(&mut self, line: &str) -> Vec<TurnEvent> {
        if super::protocol::line_type(line) != Some("user") {
            return Vec::new();
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            return Vec::new();
        };
        if v.get("type").and_then(|t| t.as_str()) != Some("user") {
            return Vec::new();
        }
        let content = v.pointer("/message/content");
        let has_result = content.and_then(|c| c.as_array()).is_some_and(|blocks| {
            blocks
                .iter()
                .any(|b| b.get("type").and_then(|t| t.as_str()) == Some("tool_result"))
        });
        if has_result || content.is_none() {
            return Vec::new();
        }
        match v.get("parent_tool_use_id").and_then(|p| p.as_str()) {
            Some(parent) => vec![TurnEvent::Subagent {
                parent_tool_use_id: parent.to_string(),
                event: Box::new(TurnEvent::TextBoundary),
            }],
            None => {
                if self.prose_tail.is_some() {
                    self.boundary_tail = self.prose_tail;
                }
                vec![TurnEvent::TextBoundary]
            }
        }
    }

    fn translate(&mut self, parsed: Line) -> Vec<TurnEvent> {
        match parsed {
            Line::StreamEvent { event } => {
                self.outcome.stream_events += 1;
                self.events_since_line += 1;
                self.stream_event(event)
            }
            Line::Assistant(t) => {
                self.limit_on(&t);
                self.api_error_on(&t);
                let whole = self.came_whole(&t);
                if whole
                    && t.message
                        .content
                        .iter()
                        .any(|b| matches!(b, Block::Text { text } if !text.is_empty()))
                    && self
                        .whole_ids
                        .insert(t.message.id.clone().unwrap_or_default())
                {
                    self.outcome.whole_rounds += 1;
                }
                if t.parent_tool_use_id.is_none() {
                    self.events_since_line = 0;
                    self.note_transformations(&t.message);
                }
                let mut out = self.place(t.parent_tool_use_id.as_deref(), t.agent_id.as_deref());
                out.extend(self.blocks(t.message, t.parent_tool_use_id, whole));
                out
            }
            Line::User(t) => {
                if t.parent_tool_use_id.is_none() {
                    self.events_since_line = 0;
                }
                let mut out = self.place(t.parent_tool_use_id.as_deref(), t.agent_id.as_deref());
                out.extend(self.blocks(t.message, t.parent_tool_use_id, false));
                out
            }
            Line::System(s) => self.system(s),
            Line::Result(r) => self.result(r),
            Line::RateLimitEvent { rate_limit_info } => {
                // Item 323: the turn's start reading, and the end of any
                // turn that finished before it (`turn_usage`). Only for a
                // chat's turn (the sink is its ask directory).
                if let Some(dir) = &self.usage_sink {
                    let w = rate_limit_info.unified_windows.as_ref();
                    let fh = w.and_then(|w| w.five_hour.as_ref());
                    let sd = w.and_then(|w| w.seven_day.as_ref());
                    if let Some(r) = crate::turn_usage::Reading::from_shares(
                        fh.and_then(|f| f.utilization),
                        fh.and_then(|f| f.resets_at),
                        sd.and_then(|f| f.utilization),
                        sd.and_then(|f| f.resets_at),
                        chrono::Utc::now().timestamp_millis(),
                    ) {
                        crate::turn_usage::reading(Some(dir), r);
                    }
                }
                if let Some(dir) = &self.usage_sink {
                    let fh = rate_limit_info
                        .unified_windows
                        .as_ref()
                        .and_then(|w| w.five_hour.as_ref())
                        .and_then(|f| f.utilization.map(|u| (u, f.resets_at)))
                        .or_else(|| {
                            (rate_limit_info.window.as_deref() == Some("five_hour"))
                                .then_some(())
                                .and_then(|_| {
                                    rate_limit_info
                                        .utilization
                                        .map(|u| (u, rate_limit_info.resets_at))
                                })
                        });
                    if let Some((u, resets_at)) = fh {
                        let pct = (u * 100.0).round().clamp(0.0, 100.0) as u8;
                        super::brief::write_usage(
                            dir,
                            pct,
                            resets_at,
                            chrono::Utc::now().timestamp_millis(),
                        );
                    }
                }
                if rate_limit_info.status.as_deref() == Some("rejected") {
                    let hit = self.outcome.limit.get_or_insert_with(LimitHit::default);
                    hit.resets_at = hit.resets_at.or(rate_limit_info.resets_at);
                    hit.window = hit
                        .window
                        .clone()
                        .or_else(|| rate_limit_info.window.clone());
                }
                self.outcome.rate_limit = Some(rate_limit_info);
                Vec::new()
            }
            Line::PromptSuggestion { suggestion } => {
                let text = suggestion.trim().to_string();
                if text.is_empty() {
                    Vec::new()
                } else {
                    vec![TurnEvent::PromptSuggestion { text }]
                }
            }
            Line::Unknown => Vec::new(),
        }
    }

    /// The accumulated outcome. Call after the stream ends.
    /// Whether the plan's usage limit has been seen on this turn's stream
    /// (543a): a rejected `rate_limit_event`, a 429, the CLI's sentence —
    /// on the main thread or a helper's.
    /// The foreground Bash commands started and the not-agent tasks ended
    /// since the last call (item 633), for the read loop's tails.
    pub(super) fn take_bash(&mut self) -> (Vec<(String, String)>, Vec<String>) {
        (
            std::mem::take(&mut self.bash_started),
            std::mem::take(&mut self.bash_ended),
        )
    }

    /// The session the CLI named on its init line, once seen.
    pub(super) fn session_id(&self) -> Option<&str> {
        self.outcome.session_id.as_deref()
    }

    /// Item 1057: count a main-thread message's `thinking_dropped` entries,
    /// once per message id (every block of a round repeats the line).
    fn note_transformations(&mut self, m: &ApiMessage) {
        let Some(list) = &m.input_transformations else {
            return;
        };
        let id = m.id.clone().unwrap_or_default();
        if !self.transformed_ids.insert(id) {
            return;
        }
        let n = list
            .iter()
            .filter(|v| v.get("type").and_then(|t| t.as_str()) == Some("thinking_dropped"))
            .count() as u32;
        *self.outcome.thinking_dropped.get_or_insert(0) += n;
    }

    pub fn limited(&self) -> bool {
        self.outcome.limit.is_some()
    }

    pub fn finish(mut self) -> AgentOutcome {
        // Item 786: a round that started and never ended (a stop the CLI
        // did not close with its own `message_delta`, a kill): its prompt
        // side is what the request read and wrote. Measured on 2.1.326 the
        // interrupt does send the `message_delta`; this is the backstop.
        if let Some(start) = self.open_start.take() {
            self.outcome.last_round = Some(start);
            self.outcome.first_round.get_or_insert(start);
        }
        if let Some(hit) = self.outcome.limit.as_mut() {
            hit.agents = stopped_agents(&hit.subagents, &self.subagent_order, &self.subagents);
        }
        // Item 1198: a turn the classifier stopped is said in one line. Only
        // a turn that failed: when Claude Code retried the refused request
        // on a fallback model and that answered, nothing was stopped.
        if self.outcome.refused && self.outcome.is_error && self.outcome.limit.is_none() {
            self.outcome.api_error = Some(REFUSED_LINE.to_string());
            self.outcome.signed_out = false;
        } else {
            self.outcome.refused = false;
        }
        self.outcome
    }

    /// The spawning call a task line belongs to (406): the first call
    /// seen for its agent, else the call it names.
    fn origin_of(&self, task_id: &str, tool_use_id: String) -> String {
        self.spawned_by
            .get(task_id)
            .or_else(|| self.aliases.get(&tool_use_id))
            .cloned()
            .unwrap_or(tool_use_id)
    }

    /// Item 1119: a child's line names its spawning call and its agent id.
    /// A resume held in [`Self::unplaced`] for that agent is placed on the
    /// spawning call's row now, which runs again under its own name; the
    /// SendMessage call becomes its alias, so the resume's progress and end
    /// reach that row.
    fn place(&mut self, parent: Option<&str>, agent_id: Option<&str>) -> Vec<TurnEvent> {
        let (Some(parent), Some(agent)) = (parent, agent_id) else {
            return Vec::new();
        };
        if parent.is_empty() || agent.is_empty() {
            return Vec::new();
        }
        self.agent_parent
            .entry(agent.to_string())
            .or_insert_with(|| parent.to_string());
        let Some(u) = self.unplaced.remove(agent) else {
            return Vec::new();
        };
        self.spawned_by
            .insert(agent.to_string(), parent.to_string());
        self.aliases.insert(u.call, parent.to_string());
        let ledger = self.ledger(parent);
        if ledger.task_id.is_empty() {
            ledger.task_id = agent.to_string();
        }
        if ledger.description.is_empty() {
            ledger.description = u.description;
        }
        if ledger.subagent_type.is_empty() {
            ledger.subagent_type = u.subagent_type;
        }
        ledger.background |= u.background;
        ledger.status = "running".into();
        vec![ledger.event(parent)]
    }

    /// Item 1119: the held resume a task line names, by its agent id or,
    /// when it names none, by its SendMessage call.
    fn unplaced_key(&self, task_id: &str, tool_use_id: &str) -> Option<String> {
        if self.unplaced.contains_key(task_id) {
            return Some(task_id.to_string());
        }
        self.unplaced
            .iter()
            .find(|(_, u)| !tool_use_id.is_empty() && u.call == tool_use_id)
            .map(|(k, _)| k.clone())
    }

    /// The ledger of the child spawned by `id`, opened on first sight.
    fn ledger(&mut self, id: &str) -> &mut SubagentLedger {
        if !self.subagents.contains_key(id) {
            self.subagent_order.push(id.to_string());
        }
        self.subagents.entry(id.to_string()).or_default()
    }

    /// Main-thread prose, as a delta or a whole round's block (item 723):
    /// led by a paragraph break when a new block follows prose, and fed to
    /// the live reading.
    fn prose(&mut self, text: String) -> Vec<TurnEvent> {
        if text.is_empty() {
            return vec![TurnEvent::TextDelta { text }];
        }
        let broke = std::mem::take(&mut self.text_break);
        let tail = self
            .boundary_tail
            .take()
            .or(if broke { self.prose_tail } else { None });
        let text = match tail {
            Some(tail) => paragraph_break(tail, &text) + &text,
            None => text,
        };
        self.prose_tail = text.chars().last();
        let live = self.live.grow(Streamed::Prose, text.chars().count());
        std::iter::once(TurnEvent::TextDelta { text })
            .chain(live)
            .collect()
    }

    fn stream_event(&mut self, event: StreamEv) -> Vec<TurnEvent> {
        // Item 1198: the API's safety classifier ended the stream.
        if let StreamEv::MessageDelta { delta: Some(d), .. } = &event
            && d.stop_reason.as_deref() == Some("refusal")
        {
            self.outcome.refused = true;
        }
        match event {
            StreamEv::ContentBlockStart { content_block } => {
                if content_block.kind == "text" && self.prose_tail.is_some() {
                    self.text_break = true;
                }
                Vec::new()
            }
            StreamEv::ContentBlockDelta { delta } => match delta {
                Delta::Text { text } => self.prose(text),
                Delta::Thinking { thinking } => {
                    self.prose_tail = None;
                    self.text_break = false;
                    let live = self.live.grow(Streamed::Thinking, thinking.chars().count());
                    std::iter::once(TurnEvent::ThinkingDelta { text: thinking })
                        .chain(live)
                        .collect()
                }
                Delta::InputJson { partial_json } => self
                    .live
                    .grow(Streamed::Args, partial_json.chars().count())
                    .into_iter()
                    .collect(),
                Delta::Other => Vec::new(),
            },
            // Backlog 590: the round's prompt, exact — the live reading's anchor.
            StreamEv::MessageStart { message } => {
                // Item 723: this round streams; its `assistant` line repeats it.
                if let Some(id) = message.id {
                    self.streamed.insert(id);
                }
                match message.usage {
                    Some(raw) => {
                        let usage = raw.to_usage();
                        let start = Usage {
                            output_tokens: 0,
                            ..usage
                        };
                        self.open_start = Some(start);
                        let live = self.live.exact(usage.input_tokens);
                        // Item 1260: the first round's cache read, seconds after the send.
                        if std::mem::replace(&mut self.first_round_sent, true) {
                            vec![live]
                        } else {
                            vec![TurnEvent::FirstRound { usage: start }, live]
                        }
                    }
                    None => Vec::new(),
                }
            }
            // One per API call, so this is the round's accounting rather
            // than a running total — which is exactly what a context gauge
            // wants and what `TurnEvent::Usage` documents itself as.
            StreamEv::MessageDelta {
                usage: Some(raw), ..
            } => {
                let usage = raw.to_usage();
                self.open_start = None;
                self.outcome.usage.add(usage);
                self.outcome.last_round = Some(usage);
                self.outcome.first_round.get_or_insert(usage);
                let live = self.live.exact(usage.input_tokens + usage.output_tokens);
                vec![TurnEvent::Usage { usage }, live]
            }
            StreamEv::MessageDelta { usage: None, .. } | StreamEv::Other => Vec::new(),
        }
    }

    /// `nested` is a message from a subagent — one Claude Code spawned via
    /// its own `Agent` tool, carrying the spawning call's id.
    ///
    /// Its calls are rendered rather than hidden, because watching a
    /// subagent work is most of what a subagent's progress *is*. But they
    /// are marked, because a nested `Read` shown as a bare `Read` claims the
    /// main thread did it — and the two have different reasons to worry you.
    /// ~~Marked by a `sub:` prefix on the name~~ — since 2026-09-16
    /// (nightshift backlog 075) marked by wrapping: every event of a nested
    /// line goes out as [`TurnEvent::Subagent`] with the parent's id, the
    /// inner event exactly what the main thread's would be. The prefix
    /// named no parent, so two subagents at once were one stream; and a
    /// name with a colon in it was recorded into the log as a `tool_use`
    /// name, which no provider accepts on replay. The child's text and
    /// thinking are emitted here too — a nested line is their only copy
    /// (`protocol::Block::Text`); a top-level line's are still dropped.
    /// `whole` (item 723): a main-thread round with no deltas before it,
    /// whose text and thinking are emitted here, as a child's are.
    fn blocks(
        &mut self,
        message: ApiMessage,
        nested: Option<String>,
        whole: bool,
    ) -> Vec<TurnEvent> {
        let mut out = Vec::new();
        let mut live = Vec::new();
        // A child's round, once per message id (backlog 152): the status
        // event goes out ahead of the round's blocks, so a panel has the
        // model and the count before the calls land under it.
        if let Some(parent) = &nested
            && let (Some(id), Some(raw)) = (&message.id, &message.usage)
        {
            let ledger = self.ledger(parent);
            if ledger.status.is_empty() {
                ledger.status = "running".into();
            }
            if ledger.model.is_none() {
                ledger.model = message.model.clone();
            }
            if ledger.round(id, raw.to_usage()) {
                out.push(ledger.event(parent));
            }
        }
        for block in message.content {
            let event = match block {
                Block::ToolUse { id, name, input } => {
                    self.pending.insert(id.clone(), name.clone());
                    if name == "SendMessage" {
                        self.send_calls.insert(id.clone());
                    }
                    TurnEvent::ToolCall { id, name, input }
                }
                Block::ToolResult {
                    tool_use_id,
                    content,
                    is_error,
                } => {
                    let name = self
                        .pending
                        .remove(&tool_use_id)
                        .unwrap_or_else(|| "unknown".to_string());
                    if self.keep_images
                        && let Some(parts) = content.as_array()
                    {
                        let found = super::cli_session::images_of(parts);
                        if !found.images.is_empty() || found.skipped > 0 {
                            self.outcome
                                .tool_images
                                .entry(tool_use_id.clone())
                                .or_insert(found);
                        }
                    }
                    let content = flatten(&content);
                    // Backlog 590: a main-thread result is in the next prompt.
                    if nested.is_none() {
                        live.extend(self.live.grow(Streamed::Dense, content.chars().count()));
                    }
                    TurnEvent::ToolResult {
                        tool_use_id,
                        name,
                        content,
                        is_error,
                    }
                }
                Block::RedactedThinking => TurnEvent::RedactedThinking,
                // Item 723: a main-thread round that came whole — its line
                // is the reply's only copy, drawn as prose would have been.
                Block::Text { text } if whole && !text.is_empty() => {
                    if self.prose_tail.is_some() {
                        self.text_break = true;
                    }
                    out.extend(self.prose(text));
                    continue;
                }
                Block::Thinking { thinking } if whole && !thinking.is_empty() => {
                    self.prose_tail = None;
                    self.text_break = false;
                    out.push(TurnEvent::ThinkingDelta { text: thinking });
                    continue;
                }
                Block::Text { text } if nested.is_some() && !text.is_empty() => {
                    TurnEvent::TextDelta { text }
                }
                Block::Thinking { thinking } if nested.is_some() && !thinking.is_empty() => {
                    TurnEvent::ThinkingDelta { text: thinking }
                }
                Block::Text { .. } | Block::Thinking { .. } | Block::Other => continue,
            };
            // A main-thread call, result or withheld thought ends the prose
            // run: the text after it is a block of its own already.
            if nested.is_none() {
                self.prose_tail = None;
                self.text_break = false;
                self.boundary_tail = None;
            }
            out.push(match &nested {
                Some(parent) => TurnEvent::Subagent {
                    parent_tool_use_id: parent.clone(),
                    event: Box::new(event),
                },
                None => event,
            });
        }
        out.extend(live);
        out
    }

    fn system(&mut self, line: SystemLine) -> Vec<TurnEvent> {
        match line {
            SystemLine::Init {
                session_id,
                model,
                tools,
                mcp_servers,
                slash_commands,
                skills,
                agents,
                claude_code_version,
                permission_mode,
            } => {
                self.outcome.session_id = session_id.clone();
                self.outcome.model = model.clone();
                // The rest of the line goes out as one event (nightshift
                // backlog 077): what this session has, for the Context
                // page's *This session* pane.
                return vec![TurnEvent::AgentInit {
                    session_id,
                    model,
                    version: claude_code_version,
                    permission_mode,
                    tools,
                    mcp_servers: mcp_servers
                        .into_iter()
                        .map(|s| crate::turn::McpServer {
                            name: s.name,
                            status: s.status,
                            error: s.error,
                        })
                        .collect(),
                    slash_commands,
                    skills,
                    agents,
                }];
            }
            // ~~One notice per try ("retrying after {error} (n/m)")~~ —
            // struck 2026-10-27 (items 440 + 441): the notices toasted only
            // when the turn returned, so the stall showed nothing and a
            // Stop ended in a stack of toasts reading "unknown" (the CLI's
            // word for a failed connection). Each try is a live event now;
            // the shell keeps one status line and says why in words.
            SystemLine::ApiRetry {
                attempt,
                max_retries,
                error,
                error_status,
                retry_delay_ms,
                no_response,
            } => {
                return vec![TurnEvent::Retry {
                    attempt,
                    max_retries,
                    error,
                    status: error_status,
                    delay_ms: retry_delay_ms,
                    waited_ms: no_response.and_then(|n| n.waited_ms),
                }];
            }
            // The engine's own vocabulary for a refusal, so the transcript
            // marks the call denied where it stands instead of leaving it
            // in flight until the CLI's error result lands — and says why
            // in the one line the CLI gives. The `user` line's error result
            // still follows and pairs the call in the log, as it does for a
            // provider-engine denial.
            SystemLine::PermissionDenied {
                tool_name,
                tool_use_id,
                message,
            } => {
                return vec![TurnEvent::ToolDenied {
                    tool_use_id,
                    name: tool_name,
                    reason: message,
                }];
            }
            SystemLine::TaskStarted {
                task_id,
                tool_use_id,
                description,
                subagent_type,
                is_backgrounded,
                prompt,
                task_type,
            } => {
                if !is_agent_task(&task_type) {
                    if task_type == "local_bash" && !is_backgrounded {
                        self.bash_started.push((tool_use_id.clone(), task_id));
                    }
                    self.not_agents.insert(tool_use_id);
                    return Vec::new();
                }
                // A resume of an agent already seen (406): the original
                // row runs again; the resuming call is not a row. Item
                // 1119: seen also when only its child's line named it.
                if let Some(origin) = self
                    .spawned_by
                    .get(&task_id)
                    .or_else(|| self.agent_parent.get(&task_id))
                    .cloned()
                    && origin != tool_use_id
                {
                    self.aliases.insert(tool_use_id, origin.clone());
                    self.spawned_by
                        .entry(task_id.clone())
                        .or_insert_with(|| origin.clone());
                    let ledger = self.ledger(&origin);
                    if ledger.task_id.is_empty() {
                        ledger.task_id = task_id;
                    }
                    if ledger.description.is_empty() {
                        ledger.description = description;
                    }
                    if ledger.subagent_type.is_empty() {
                        ledger.subagent_type = subagent_type;
                    }
                    ledger.status = "running".into();
                    ledger.background |= is_backgrounded;
                    return vec![ledger.event(&origin)];
                }
                // Item 1119: a SendMessage resuming an agent this process
                // never saw spawned (an earlier turn's): held until its
                // child's first line names the spawning call (`place`).
                if !task_id.is_empty() && self.send_calls.contains(&tool_use_id) {
                    self.unplaced.insert(
                        task_id,
                        Unplaced {
                            call: tool_use_id,
                            description,
                            subagent_type,
                            background: is_backgrounded,
                        },
                    );
                    return Vec::new();
                }
                if !task_id.is_empty() {
                    self.spawned_by
                        .entry(task_id.clone())
                        .or_insert_with(|| tool_use_id.clone());
                }
                let ledger = self.ledger(&tool_use_id);
                ledger.task_id = task_id;
                ledger.description = description;
                ledger.subagent_type = subagent_type;
                ledger.background = is_backgrounded;
                ledger.prompt = prompt;
                ledger.status = "running".into();
                return vec![ledger.event(&tool_use_id)];
            }
            SystemLine::TaskNotification { tool_use_id, .. }
                if self.not_agents.contains(&tool_use_id) =>
            {
                self.bash_ended.push(tool_use_id);
                return Vec::new();
            }
            SystemLine::TaskProgress { tool_use_id, .. }
                if self.not_agents.contains(&tool_use_id) =>
            {
                return Vec::new();
            }
            // Item 1119: a held resume's progress or end before its child
            // spoke: no row to give it to; an end lets it go.
            SystemLine::TaskProgress {
                task_id,
                tool_use_id,
                ..
            } if self.unplaced_key(&task_id, &tool_use_id).is_some() => {
                return Vec::new();
            }
            SystemLine::TaskNotification {
                task_id,
                tool_use_id,
                ..
            } if self.unplaced_key(&task_id, &tool_use_id).is_some() => {
                if let Some(k) = self.unplaced_key(&task_id, &tool_use_id) {
                    self.unplaced.remove(&k);
                }
                return Vec::new();
            }
            SystemLine::TaskProgress {
                task_id,
                tool_use_id,
                usage,
            } => {
                let tool_use_id = self.origin_of(&task_id, tool_use_id);
                let ledger = self.ledger(&tool_use_id);
                if ledger.status.is_empty() {
                    ledger.status = "running".into();
                }
                ledger.task(usage);
                return vec![ledger.event(&tool_use_id)];
            }
            SystemLine::TaskNotification {
                task_id,
                tool_use_id,
                status,
                usage,
            } => {
                let tool_use_id = self.origin_of(&task_id, tool_use_id);
                let ledger = self.ledger(&tool_use_id);
                ledger.task(usage);
                ledger.status = if status.is_empty() {
                    "completed".into()
                } else {
                    status
                };
                return vec![ledger.event(&tool_use_id)];
            }
            SystemLine::Other => {}
        }
        Vec::new()
    }

    /// A refused request on an assistant line (backlog 164): the CLI's
    /// `error: "rate_limit"` / `apiErrorStatus: 429`, or its synthetic
    /// sentence as the line's text. The window and its reset from
    /// `quotaLimits` when present. A subagent's line names its spawning
    /// call, so a resume can name the children that died.
    fn limit_on(&mut self, t: &TurnLine) {
        let text = t.message.content.iter().find_map(|b| match b {
            Block::Text { text }
                if text.starts_with(LIMIT_TEXT_PREFIX) && text.contains("limit") =>
            {
                Some(text.clone())
            }
            _ => None,
        });
        let flagged = t.error.as_deref() == Some("rate_limit") || t.api_error_status == Some(429);
        if !flagged && text.is_none() {
            return;
        }
        let hit = self.outcome.limit.get_or_insert_with(LimitHit::default);
        if let Some(q) = &t.quota_limits {
            hit.resets_at = hit.resets_at.or(q.resets_at);
            hit.window = hit.window.clone().or_else(|| q.window.clone());
        }
        if hit.text.is_empty() {
            hit.text = text.unwrap_or_else(|| "You've hit your usage limit".to_string());
        }
        if let Some(parent) = &t.parent_tool_use_id
            && !hit.subagents.contains(parent)
        {
            hit.subagents.push(parent.clone());
        }
    }

    /// Any other API error on the main thread (backlog 202): the CLI's
    /// synthetic sentence, kept so the turn does not end silently. A
    /// subagent's error reaches the parent as its tool result instead, and
    /// the limit is [`Self::limit_on`]'s.
    fn api_error_on(&mut self, t: &TurnLine) {
        let limit = t.error.as_deref() == Some("rate_limit") || t.api_error_status == Some(429);
        if t.parent_tool_use_id.is_some() || limit {
            return;
        }
        let synthetic = t.message.model.as_deref() == Some("<synthetic>");
        // Item 1198: Claude Code's frame for a reply the API's safety
        // classifier stopped (2.1.337: `stop_reason: "refusal"`).
        if t.message.stop_reason.as_deref() == Some("refusal") {
            self.outcome.refused = true;
        }
        let mut flagged_line = false;
        for b in &t.message.content {
            if let Block::Text { text } = b {
                let text = text.trim();
                let flagged =
                    t.is_api_error_message || (synthetic && text.starts_with("API Error"));
                if flagged && !text.is_empty() && !text.starts_with(LIMIT_TEXT_PREFIX) {
                    flagged_line = true;
                    if is_refusal_text(text) {
                        self.outcome.refused = true;
                    }
                    self.outcome.api_error = Some(text.to_string());
                    if is_sign_in_failure(t.error.as_deref(), t.api_error_status, text) {
                        self.outcome.signed_out = true;
                    }
                }
            }
        }
        // Item 1198: the reply's own words, for the `result` backstop.
        if !flagged_line && !synthetic && !t.is_api_error_message {
            for b in &t.message.content {
                if let Block::Text { text } = b
                    && !text.trim().is_empty()
                {
                    self.reply_texts.push(text.trim().to_string());
                }
            }
        }
    }

    /// Item 1198: whether `text` is the reply already drawn — a block of
    /// it, or all of it run together — rather than an error sentence.
    fn is_the_reply(&self, text: &str) -> bool {
        if self.reply_texts.is_empty() {
            return false;
        }
        let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = squash(text);
        let whole = squash(&self.reply_texts.join("\n"));
        self.reply_texts.iter().any(|b| squash(b) == text)
            || whole == text
            || (text.len() >= 40 && whole.contains(&text))
    }

    /// Whether a main-thread `assistant` line's text came whole, with no
    /// deltas before it (item 723): the CLI's streamed request failed and
    /// it retried without streaming ("Error streaming, falling back to
    /// non-streaming mode", 2.1.325), so the only copy of the reply is
    /// this line. Measured on his chat 8e2f20a1 (2026-11-15): four API
    /// requests, the last at half the `max_tokens`, no `stream_event` at
    /// all, and "ok" never drawn. Not the CLI's own sentences — an API
    /// error or the limit, which [`Self::api_error_on`] and
    /// [`Self::limit_on`] already say as notices.
    fn came_whole(&self, t: &TurnLine) -> bool {
        if t.parent_tool_use_id.is_some()
            || t.is_api_error_message
            || t.error.is_some()
            || t.api_error_status.is_some()
            || t.message.model.as_deref() == Some("<synthetic>")
        {
            return false;
        }
        let limit = t
            .message
            .content
            .iter()
            .any(|b| matches!(b, Block::Text { text } if text.starts_with(LIMIT_TEXT_PREFIX)));
        if limit {
            return false;
        }
        // By id where the stream named its rounds; else (a stream with no
        // ids on its `message_start`s, or none at all) by whether any
        // event came since the last main-thread line — the CLI writes each
        // block's line after that block's deltas, and a whole round's
        // after none.
        match &t.message.id {
            Some(id) if !self.streamed.is_empty() => !self.streamed.contains(id),
            _ => self.events_since_line == 0,
        }
    }

    fn result(&mut self, r: ResultLine) -> Vec<TurnEvent> {
        self.outcome.result_seen = true;
        // The backstop for an error no assistant line named (backlog 202):
        // a failed turn the CLI calls a `success` subtype carries its
        // reason only as `result`. Not a stop (`error_during_execution`)
        // and not the limit, which say so elsewhere.
        let plain = r.subtype.as_deref().is_none_or(|s| s == "success");
        if r.stop_reason.as_deref() == Some("refusal") {
            self.outcome.refused = true;
        }
        // Item 1198: a failed `result` that only repeats the reply already
        // drawn is no error sentence — taken as one, the whole reply drew
        // a second time in the red stop note.
        if r.is_error
            && plain
            && self.outcome.api_error.is_none()
            && self.outcome.limit.is_none()
            && let Some(text) = r.result.as_deref().map(str::trim)
            && !text.is_empty()
            && !self.is_the_reply(text)
        {
            if is_refusal_text(text) {
                self.outcome.refused = true;
            }
            self.outcome.api_error = Some(text.to_string());
            if is_sign_in_failure(None, None, text) {
                self.outcome.signed_out = true;
            }
        }
        if let Some(text) = r.result {
            self.outcome.text = text;
        }
        if let Some(id) = r.session_id {
            self.outcome.session_id = Some(id);
        }
        self.outcome.cost_usd = r.total_cost_usd;
        self.outcome.rounds = r.num_turns;
        self.outcome.is_error = r.is_error;
        if let Some(sub) = r.subtype.filter(|s| s != "success") {
            self.outcome.notices.push(format!("ended: {sub}"));
        }
        // A deferred call is the turn pausing, not ending: the CLI reports
        // `subtype: "success"` and an empty `result` for it, so nothing
        // above says so, and this is the one field that does. Assigned,
        // not merged: a session resumed with a new prompt while a call was
        // still pending prints *two* result lines in one process — the
        // pending call deferred again, then the prompt's own end — and the
        // later line is the one that says how the turn ended (measured
        // 2026-09-16, `m084-8-stale.jsonl`).
        self.outcome.deferred = if r.stop_reason.as_deref() == Some("tool_deferred") {
            r.deferred_tool_use
        } else {
            None
        };
        // The same rule for the refusals: the last result line's list is
        // the turn's, and a deferral's line (empty on the measured shape)
        // is followed by the resume's, which carries the whole turn's.
        self.outcome.denied = r.permission_denials;
        // The `result` line repeats the turn's totals, which `message_delta`
        // has already been reporting per round. Adding them again would
        // double every figure in the gauge, so it is read only when no
        // round ever reported — a turn that failed before it streamed.
        if self.outcome.usage == Usage::default()
            && let Some(raw) = r.usage
        {
            self.outcome.usage = raw.to_usage();
        }
        Vec::new()
    }
}

/// A tool's name as the transcript should show it. ASCII, because this
/// lands in a terminal chip and in the desktop's tool list alike.
/// A `tool_result`'s content, which is a bare string on the common path and
/// a block array when the tool returned something structured.
fn flatten(content: &serde_json::Value) -> String {
    match content {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(blocks) => blocks
            .iter()
            .map(|b| match b.get("text").and_then(|t| t.as_str()) {
                Some(t) => t.to_string(),
                // Naming what cannot be carried rather than dropping it, on
                // `McpTool`'s argument: an empty result reads as a call that
                // did nothing and invites a retry.
                None => match b.get("type").and_then(|t| t.as_str()) {
                    Some(kind) => format!("[{kind}]"),
                    None => String::new(),
                },
            })
            .collect::<Vec<_>>()
            .join("\n"),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nightloom_core::CacheTtl;

    /// Verbatim lines from `claude -p "Say exactly: hello" --tools ""
    /// --output-format stream-json --include-partial-messages --verbose`
    /// on 2.1.237, trimmed of fields nothing here reads.
    const INIT: &str = r#"{"type":"system","subtype":"init","cwd":"C:\\tmp","tools":[],"mcp_servers":[],"model":"claude-haiku-4-5-20251001","permissionMode":"default","session_id":"e111a725-ecb4-40e9-8ccf-033e6b658866"}"#;
    const THINK: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"The user is","estimated_tokens":null}}}"#;
    const SIG: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"EpwDCq8BCBAYAipA"}}}"#;
    const TEXT: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"hello"}}}"#;
    const MSG_DELTA: &str = r#"{"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"input_tokens":3546,"cache_creation_input_tokens":10,"cache_read_input_tokens":100,"output_tokens":43,"output_tokens_details":{"thinking_tokens":36}}}}"#;
    const ASSISTANT_TEXT: &str = r#"{"type":"assistant","message":{"model":"claude-haiku-4-5","role":"assistant","content":[{"type":"text","text":"hello"}]},"parent_tool_use_id":null,"session_id":"e1"}"#;
    const TOOL_USE: &str = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_012V","name":"Read","input":{"file_path":"C:\\tmp\\data.txt"},"caller":{"type":"direct"}}]},"parent_tool_use_id":null}"#;
    const TOOL_RESULT_ERR: &str = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"File does not exist.","is_error":true,"tool_use_id":"toolu_012V"}]},"parent_tool_use_id":null}"#;
    const RATE_LIMIT: &str = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1787269200,"rateLimitType":"five_hour","overageStatus":"allowed","isUsingOverage":false}}"#;
    const RESULT: &str = r#"{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"hello","session_id":"e111a725","total_cost_usd":0.003761,"usage":{"input_tokens":3546,"output_tokens":43}}"#;

    fn drive(lines: &[&str]) -> (Vec<TurnEvent>, AgentOutcome) {
        let mut t = Translator::new();
        let events = lines.iter().flat_map(|l| t.push(l)).collect();
        (events, t.finish())
    }

    /// The init line goes out whole as one event (nightshift backlog 077):
    /// a verbatim 2.1.263 line, trimmed to the lists' first entries.
    #[test]
    fn the_init_line_is_one_event_with_what_the_session_has() {
        const FULL: &str = r#"{"type":"system","subtype":"init","cwd":"/tmp/x","session_id":"3dc6cb69-b57a-4617-b43d-6c9b9992b643","tools":["Task","Bash","mcp__claude_ai_Google_Drive__search_files"],"mcp_servers":[{"name":"openalex","status":"pending"},{"name":"claude.ai Gmail","status":"needs-auth"}],"model":"claude-haiku-4-5-20251001","permissionMode":"default","slash_commands":["design","clear"],"terminal_slash_commands":["doctor"],"apiKeySource":"none","claude_code_version":"2.1.263","output_style":"default","agents":["Explore","Plan"],"skills":["design"],"plugins":[],"capabilities":["msg_lifecycle_v1"],"uuid":"54c8ef44-b001-4c04-b4f4-6043092b9529","memory_paths":{"auto":"/Users/x/.claude/projects/-tmp-x/memory/"}}"#;
        let (events, outcome) = drive(&[FULL]);
        assert_eq!(events.len(), 1);
        match &events[0] {
            TurnEvent::AgentInit {
                session_id,
                model,
                version,
                permission_mode,
                tools,
                mcp_servers,
                slash_commands,
                skills,
                agents,
            } => {
                assert_eq!(
                    session_id.as_deref(),
                    Some("3dc6cb69-b57a-4617-b43d-6c9b9992b643")
                );
                assert_eq!(model.as_deref(), Some("claude-haiku-4-5-20251001"));
                assert_eq!(version.as_deref(), Some("2.1.263"));
                assert_eq!(permission_mode.as_deref(), Some("default"));
                assert_eq!(tools.len(), 3);
                assert_eq!(mcp_servers[0].name, "openalex");
                assert_eq!(mcp_servers[0].status, "pending");
                assert!(mcp_servers[0].error.is_none());
                assert_eq!(mcp_servers[1].status, "needs-auth");
                assert_eq!(slash_commands, &["design", "clear"]);
                assert_eq!(skills, &["design"]);
                assert_eq!(agents, &["Explore", "Plan"]);
            }
            other => panic!("expected AgentInit, got {other:?}"),
        }
        // And the outcome still learns the id and model from it.
        assert_eq!(outcome.model.as_deref(), Some("claude-haiku-4-5-20251001"));
        // The older, shorter line (no lists) still parses, with empty lists.
        let (events, _) = drive(&[INIT]);
        assert!(
            matches!(&events[0], TurnEvent::AgentInit { skills, version, .. }
            if skills.is_empty() && version.is_none())
        );
    }

    /// The suggestion line (backlog 083): verbatim from 2.1.263, one event.
    #[test]
    fn a_prompt_suggestion_line_is_one_event() {
        const LINE: &str = r#"{"type":"prompt_suggestion","suggestion":"Write the code","uuid":"967e0cd2-5115-4642-ad23-c4e38a6c28d5","session_id":"2279a73e-2a14-4b5d-a9af-2cce68531f10"}"#;
        let (events, _) = drive(&[LINE]);
        assert!(
            matches!(&events[0], TurnEvent::PromptSuggestion { text } if text == "Write the code")
        );
        let (none, _) = drive(&[r#"{"type":"prompt_suggestion","suggestion":"  "}"#]);
        assert!(none.is_empty());
    }

    #[test]
    fn text_and_thinking_stream_as_deltas() {
        let (events, _) = drive(&[THINK, TEXT]);
        assert!(matches!(&events[0], TurnEvent::ThinkingDelta { text } if text == "The user is"));
        assert!(matches!(&events[1], TurnEvent::TextDelta { text } if text == "hello"));
        assert_eq!(events.len(), 2);
    }

    /// Backlog 152, walk 2026-09-25: a background subagent's report is a
    /// second round's text straight after the first's, and the two ran
    /// together — "…notifies me.The agent said: hello". A new text block
    /// after prose opens a paragraph; after a call it needs none.
    #[test]
    fn a_text_block_after_prose_starts_a_new_paragraph() {
        const START: &str = r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#;
        const FIRST: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"I'll report once it notifies me."}}}"#;
        const SECOND: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"The agent said: hello"}}}"#;
        let (events, _) = drive(&[START, FIRST, START, SECOND]);
        let text: String = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            text,
            "I'll report once it notifies me.\n\nThe agent said: hello"
        );
        // Deltas within one block are not split.
        let (one, _) = drive(&[START, FIRST, SECOND]);
        assert!(
            matches!(&one[1], TurnEvent::TextDelta { text } if text == "The agent said: hello")
        );
        // The first block of a turn gets nothing in front of it.
        assert!(matches!(&one[0], TurnEvent::TextDelta { text } if text.starts_with("I'll")));
        assert_eq!(paragraph_break('\n', "x"), "\n");
        assert_eq!(paragraph_break('\n', "\nx"), "");
        assert_eq!(paragraph_break('.', "x"), "\n\n");
    }

    /// Item 1091 (his 1080 chat, `e0840a34…` l.814–831): the reply ends on
    /// `</ask>`, a subagent's hand-back is handed in as a `user` line whose
    /// content is a bare string, the model thinks (an empty, signed block)
    /// and answers. The answer is a block of its own — a boundary event —
    /// and its text is led by a paragraph break, so a reader that only
    /// joins the text (an aside, the phone) keeps them apart too.
    #[test]
    fn a_message_injected_mid_turn_starts_a_new_text_block() {
        let start_text = r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#;
        let start_thinking = r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}}"#;
        let empty_thought = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":""}}}"#;
        let signature = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"abc"}}}"#;
        let first = text_delta("- No, leave the repo as it is for now\n</ask>");
        let second = text_delta("The researcher has reviewed it.");
        let handback = r#"{"type":"user","isReplay":true,"isSynthetic":true,"origin":{"kind":"peer","from":"a62","handback":true},"message":{"role":"user","content":"Another Claude session sent a message: <agent-message>report</agent-message>"},"parent_tool_use_id":null,"session_id":"s"}"#;
        let (events, _) = drive(&[
            start_text,
            &first,
            RESULT,
            handback,
            start_thinking,
            empty_thought,
            signature,
            start_text,
            &second,
        ]);
        let at = events
            .iter()
            .position(|e| matches!(e, TurnEvent::TextBoundary))
            .expect("a boundary");
        let before: String = events[..at]
            .iter()
            .filter_map(|e| match e {
                TurnEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let after: String = events[at..]
            .iter()
            .filter_map(|e| match e {
                TurnEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(before, "- No, leave the repo as it is for now\n</ask>");
        assert_eq!(after, "\n\nThe researcher has reviewed it.");
        // The same with no thought between, and with the content as blocks.
        let blocks = r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"<task-notification>done</task-notification>"}]},"parent_tool_use_id":null}"#;
        let (plain, _) = drive(&[start_text, &first, blocks, start_text, &second]);
        assert_eq!(
            plain
                .iter()
                .filter(|e| matches!(e, TurnEvent::TextBoundary))
                .count(),
            1
        );
        assert!(plain.iter().any(
            |e| matches!(e, TurnEvent::TextDelta { text } if text == "\n\nThe researcher has reviewed it.")
        ));
        // A tool's result is no boundary: it is the round going on.
        let (tool, _) = drive(&[TOOL_RESULT_ERR]);
        assert!(!tool.iter().any(|e| matches!(e, TurnEvent::TextBoundary)));
        // A message to a subagent ends the subagent's text, under its row.
        let nested = r#"{"type":"user","message":{"role":"user","content":"Another Claude session sent a message"},"parent_tool_use_id":"toolu_P"}"#;
        let (sub, _) = drive(&[nested]);
        assert!(matches!(
            &sub[..],
            [TurnEvent::Subagent { parent_tool_use_id, event }]
                if parent_tool_use_id == "toolu_P" && matches!(**event, TurnEvent::TextBoundary)
        ));
        // A turn's first message has no prose before it: nothing owed.
        let (fresh, _) = drive(&[handback, start_text, &second]);
        assert!(fresh.iter().any(
            |e| matches!(e, TurnEvent::TextDelta { text } if text == "The researcher has reviewed it.")
        ));
    }

    /// The same reply arrives twice — as deltas, then as a whole block on
    /// the `assistant` line. Emitting both renders every answer twice.
    #[test]
    fn assistant_text_block_does_not_duplicate_the_deltas() {
        let (events, _) = drive(&[TEXT, ASSISTANT_TEXT]);
        assert_eq!(events.len(), 1, "assistant text block must be dropped");
    }

    /// Signature and input-json deltas are not content and must not render.
    #[test]
    fn opaque_deltas_are_dropped() {
        let (events, _) = drive(&[SIG]);
        assert!(events.is_empty());
    }

    /// `tool_result` carries no name; the pairing comes from the call.
    #[test]
    fn tool_result_takes_its_name_from_the_call() {
        let (events, _) = drive(&[TOOL_USE, TOOL_RESULT_ERR]);
        assert!(matches!(&events[0], TurnEvent::ToolCall { name, id, .. }
            if name == "Read" && id == "toolu_012V"));
        match &events[1] {
            TurnEvent::ToolResult {
                name,
                is_error,
                content,
                tool_use_id,
            } => {
                assert_eq!(name, "Read");
                assert_eq!(tool_use_id, "toolu_012V");
                assert!(is_error);
                assert_eq!(content, "File does not exist.");
            }
            other => panic!("expected ToolResult, got {other:?}"),
        }
    }

    /// A subagent's calls render, and say whose they are: wrapped with the
    /// parent's id, the inner call bare. Shown as the main thread's they
    /// would claim it opened the file; named `sub:Read` (the old marking)
    /// they named no parent and could not be replayed. Its text is the
    /// nested line's only copy, so it is emitted; its empty thinking (what
    /// Haiku sent on 2.1.263, `m075-1-forward.jsonl`) is not.
    #[test]
    fn subagent_calls_are_marked() {
        const NESTED: &str = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_9","name":"Read","input":{}}]},"parent_tool_use_id":"toolu_parent"}"#;
        const NESTED_RESULT: &str = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"ok","tool_use_id":"toolu_9"}]},"parent_tool_use_id":"toolu_parent"}"#;
        const NESTED_TEXT: &str = r###"{"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":"","signature":"x"},{"type":"text","text":"## Project Summary\n\nTiny."}]},"parent_tool_use_id":"toolu_parent"}"###;
        let (events, _) = drive(&[NESTED, NESTED_RESULT, NESTED_TEXT]);
        assert_eq!(events.len(), 3, "{events:?}");
        match &events[0] {
            TurnEvent::Subagent {
                parent_tool_use_id,
                event,
            } => {
                assert_eq!(parent_tool_use_id, "toolu_parent");
                assert!(
                    matches!(&**event, TurnEvent::ToolCall { name, id, .. } if name == "Read" && id == "toolu_9")
                );
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(&events[1], TurnEvent::Subagent { event, .. }
            if matches!(&**event, TurnEvent::ToolResult { name, content, .. } if name == "Read" && content == "ok")));
        assert!(matches!(&events[2], TurnEvent::Subagent { event, .. }
            if matches!(&**event, TurnEvent::TextDelta { text } if text == "## Project Summary\n\nTiny.")));
        // The main thread's calls keep their plain, unwrapped names, and
        // its text blocks are still left to the deltas. ~~A text line with
        // no delta before it was dropped too~~ — 2026-11-16 (item 723):
        // that is a round the CLI fetched without streaming and is drawn
        // from its line, so here its delta comes first, as on the wire.
        const TOP_TEXT: &str = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"hello"}]},"parent_tool_use_id":null}"#;
        let (top, _) = drive(&[TOOL_USE, TEXT, TOP_TEXT]);
        assert_eq!(top.len(), 2, "{top:?}");
        assert!(matches!(&top[0], TurnEvent::ToolCall { name, .. } if name == "Read"));
        assert!(matches!(&top[1], TurnEvent::TextDelta { text } if text == "hello"));
        // The wire shape the window reads.
        let json = serde_json::to_string(&events[2]).unwrap();
        assert!(json.contains(r#""type":"subagent""#), "{json}");
        assert!(
            json.contains(r#""parent_tool_use_id":"toolu_parent""#),
            "{json}"
        );
        assert!(json.contains(r#""event":{"type":"text_delta""#), "{json}");
    }

    /// Backlog 346 (b): the CLI narrates every Bash call as a task too
    /// (`task_type: "local_bash"`, foreground included; lines as 339's
    /// `timeline-promote.txt` measured them on 2.1.294, ids shortened).
    /// Each made a Running-tasks row, so the top bar read "1 agent · 1
    /// running" over a `sleep 8` while the one real agent's box said done.
    /// A Bash task makes no row; a `local_agent` task beside it still does.
    #[test]
    fn a_bash_calls_task_lines_make_no_subagent_row() {
        const L: [&str; 6] = [
            r#"{"type":"system","subtype":"task_started","task_id":"bo0ek5knp","run_id":"r","tool_use_id":"toolu_BASH","description":"Sleep 20 seconds then echo one","is_backgrounded":false,"task_type":"local_bash","uuid":"u1","session_id":"s"}"#,
            r#"{"type":"system","subtype":"task_progress","task_id":"bo0ek5knp","tool_use_id":"toolu_BASH","usage":{"total_tokens":0,"tool_uses":0,"duration_ms":1000}}"#,
            r#"{"type":"system","subtype":"task_notification","task_id":"bo0ek5knp","run_id":"r","tool_use_id":"toolu_BASH","status":"completed","output_file":"","summary":"Sleep 20 seconds then echo one","uuid":"u2","session_id":"s"}"#,
            r#"{"type":"system","subtype":"task_started","task_id":"a8bb","tool_use_id":"toolu_AGENT","description":"sleeper","subagent_type":"general-purpose","is_backgrounded":true,"prompt":"p","task_type":"local_agent"}"#,
            r#"{"type":"system","subtype":"task_notification","task_id":"a8bb","tool_use_id":"toolu_AGENT","status":"completed","usage":{"total_tokens":18000,"tool_uses":5,"duration_ms":9000}}"#,
            r#"{"type":"system","subtype":"task_started","task_id":"old","tool_use_id":"toolu_OLD","description":"no task_type (older CLI)","subagent_type":"general-purpose"}"#,
        ];
        let (events, _) = drive(&L);
        let rows: Vec<(&str, &str)> = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::SubagentStatus {
                    tool_use_id,
                    status,
                    ..
                } => Some((tool_use_id.as_str(), status.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                ("toolu_AGENT", "running"),
                ("toolu_AGENT", "completed"),
                ("toolu_OLD", "running"),
            ]
        );
    }

    /// A result whose call was never seen still renders, rather than being
    /// dropped: a missing chip is harder to diagnose than a vague one.
    /// A subagent's accounting (backlog 152), on the lines of 104's
    /// `m1.jsonl` (2.1.263, one Haiku child, three tool calls; the blocks'
    /// inputs and the task prompt trimmed, every figure verbatim): the
    /// status event goes out on `task_started`, once per new round of the
    /// child's (never per block), and on each task line; the prompt side
    /// is summed from the rounds, the output read off the CLI's totals,
    /// the CLI's own `total_tokens` kept as `tokens`.
    #[test]
    fn a_subagents_rounds_and_task_lines_keep_one_ledger() {
        const L: [&str; 13] = [
            r#"{"type":"system","subtype":"task_started","task_id":"a12828ee3ef35acd0","tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb","description":"Call mcp__nightloom__context_status and report result","subagent_type":"general-purpose","is_backgrounded":true,"prompt":"Call the MCP tool `mcp__nightloom__conte"}"#,
            r#"{"type":"assistant","message":{"model":"claude-haiku-4-5-20251001","id":"msg_011Cf8mdP6osvLZuoFSfWRFz","role":"assistant","content":[{"type":"thinking","thinking":"","signature":"x"}],"usage":{"input_tokens":10,"cache_creation_input_tokens":26104,"cache_read_input_tokens":0,"output_tokens":4,"cache_creation":{"ephemeral_5m_input_tokens":26104,"ephemeral_1h_input_tokens":0}}},"parent_tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb"}"#,
            r#"{"type":"assistant","message":{"model":"claude-haiku-4-5-20251001","id":"msg_011Cf8mdP6osvLZuoFSfWRFz","role":"assistant","content":[{"type":"tool_use","id":"toolu_01PdAuMAK2o1GcSNBxhzybV1","name":"ToolSearch","input":{}}],"usage":{"input_tokens":10,"cache_creation_input_tokens":26104,"cache_read_input_tokens":0,"output_tokens":4,"cache_creation":{"ephemeral_5m_input_tokens":26104,"ephemeral_1h_input_tokens":0}}},"parent_tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb"}"#,
            r#"{"type":"system","subtype":"task_progress","task_id":"a12828ee3ef35acd0","tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb","description":"Call mcp__nightloom__context_status and report result","subagent_type":"general-purpose","usage":{"total_tokens":26271,"tool_uses":1,"duration_ms":1915},"last_tool_name":"ToolSearch"}"#,
            r#"{"type":"assistant","message":{"model":"claude-haiku-4-5-20251001","id":"msg_011Cf8mdX91TEHFsDoeJnJHH","role":"assistant","content":[{"type":"thinking","thinking":"","signature":"x"}],"usage":{"input_tokens":10,"cache_creation_input_tokens":1178,"cache_read_input_tokens":26104,"output_tokens":4,"cache_creation":{"ephemeral_5m_input_tokens":1178,"ephemeral_1h_input_tokens":0}}},"parent_tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb"}"#,
            r#"{"type":"assistant","message":{"model":"claude-haiku-4-5-20251001","id":"msg_011Cf8mdX91TEHFsDoeJnJHH","role":"assistant","content":[{"type":"tool_use","id":"toolu_01KWcRpPJ7T7wkNKe4d2o2uW","name":"ToolSearch","input":{}}],"usage":{"input_tokens":10,"cache_creation_input_tokens":1178,"cache_read_input_tokens":26104,"output_tokens":4,"cache_creation":{"ephemeral_5m_input_tokens":1178,"ephemeral_1h_input_tokens":0}}},"parent_tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb"}"#,
            r#"{"type":"system","subtype":"task_progress","task_id":"a12828ee3ef35acd0","tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb","description":"Call mcp__nightloom__context_status and report result","subagent_type":"general-purpose","usage":{"total_tokens":27449,"tool_uses":2,"duration_ms":3987},"last_tool_name":"ToolSearch"}"#,
            r#"{"type":"assistant","message":{"model":"claude-haiku-4-5-20251001","id":"msg_011Cf8mdgJAU21up3eurddBB","role":"assistant","content":[{"type":"thinking","thinking":"","signature":"x"}],"usage":{"input_tokens":10,"cache_creation_input_tokens":315,"cache_read_input_tokens":27282,"output_tokens":2,"cache_creation":{"ephemeral_5m_input_tokens":315,"ephemeral_1h_input_tokens":0}}},"parent_tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb"}"#,
            r#"{"type":"assistant","message":{"model":"claude-haiku-4-5-20251001","id":"msg_011Cf8mdgJAU21up3eurddBB","role":"assistant","content":[{"type":"tool_use","id":"toolu_01H6m8s2MyxdCZGoCNfGAVgD","name":"mcp__nightloom__context_status","input":{}}],"usage":{"input_tokens":10,"cache_creation_input_tokens":315,"cache_read_input_tokens":27282,"output_tokens":2,"cache_creation":{"ephemeral_5m_input_tokens":315,"ephemeral_1h_input_tokens":0}}},"parent_tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb"}"#,
            r#"{"type":"system","subtype":"task_progress","task_id":"a12828ee3ef35acd0","tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb","description":"Call mcp__nightloom__context_status and report result","subagent_type":"general-purpose","usage":{"total_tokens":27729,"tool_uses":3,"duration_ms":5190},"last_tool_name":"mcp__nightloom__context_status"}"#,
            r#"{"type":"assistant","message":{"model":"claude-haiku-4-5-20251001","id":"msg_011Cf8mdmMWfBGXtDVuF78U2","role":"assistant","content":[{"type":"thinking","thinking":"","signature":"x"}],"usage":{"input_tokens":10,"cache_creation_input_tokens":214,"cache_read_input_tokens":27597,"output_tokens":1,"cache_creation":{"ephemeral_5m_input_tokens":214,"ephemeral_1h_input_tokens":0}}},"parent_tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb"}"#,
            r#"{"type":"assistant","message":{"model":"claude-haiku-4-5-20251001","id":"msg_011Cf8mdmMWfBGXtDVuF78U2","role":"assistant","content":[{"type":"text","text":"done"}],"usage":{"input_tokens":10,"cache_creation_input_tokens":214,"cache_read_input_tokens":27597,"output_tokens":1,"cache_creation":{"ephemeral_5m_input_tokens":214,"ephemeral_1h_input_tokens":0}}},"parent_tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb"}"#,
            r#"{"type":"system","subtype":"task_notification","task_id":"a12828ee3ef35acd0","tool_use_id":"toolu_014fzZSdzNmXkngw9uEk2cBb","status":"completed","usage":{"total_tokens":28127,"tool_uses":3,"duration_ms":8767}}"#,
        ];
        let (events, outcome) = drive(&L);
        let statuses: Vec<&TurnEvent> = events
            .iter()
            .filter(|e| matches!(e, TurnEvent::SubagentStatus { .. }))
            .collect();
        // started + 4 rounds + 3 progress + 1 notification.
        assert_eq!(statuses.len(), 9, "{statuses:#?}");
        let TurnEvent::SubagentStatus {
            tool_use_id,
            task_id,
            subagent_type,
            description,
            prompt,
            status,
            background,
            model,
            tokens,
            tool_uses,
            rounds,
            ..
        } = statuses[0]
        else {
            unreachable!()
        };
        assert_eq!(tool_use_id, "toolu_014fzZSdzNmXkngw9uEk2cBb");
        assert_eq!(task_id, "a12828ee3ef35acd0");
        assert_eq!(subagent_type, "general-purpose");
        assert!(description.starts_with("Call mcp__nightloom__context_status"));
        assert!(prompt.starts_with("Call the MCP tool"));
        assert_eq!(status, "running");
        assert!(background);
        assert_eq!((model, *tokens, *tool_uses, *rounds), (&None, 0, 0, 0));
        // The first round: the model known, the prompt side summed, no
        // output yet — the CLI has not said.
        let TurnEvent::SubagentStatus {
            model,
            usage,
            rounds,
            tokens,
            ..
        } = statuses[1]
        else {
            unreachable!()
        };
        assert_eq!(model.as_deref(), Some("claude-haiku-4-5-20251001"));
        assert_eq!(
            (usage.input_tokens, usage.output_tokens, *rounds, *tokens),
            (26114, 0, 1, 0)
        );
        assert_eq!(usage.cache_write_tokens, Some(26104));
        // After the first task_progress: the CLI's total, and the round's
        // output as what the total says beyond its prompt.
        let TurnEvent::SubagentStatus {
            usage,
            tokens,
            tool_uses,
            duration_ms,
            ..
        } = statuses[2]
        else {
            unreachable!()
        };
        assert_eq!((*tokens, *tool_uses, *duration_ms), (26271, 1, 1915));
        assert_eq!(usage.output_tokens, 157);
        // The end: four rounds summed, the output from each total, the
        // status the CLI's.
        let TurnEvent::SubagentStatus {
            status,
            usage,
            tokens,
            tool_uses,
            duration_ms,
            rounds,
            ..
        } = statuses[8]
        else {
            unreachable!()
        };
        assert_eq!(status, "completed");
        assert_eq!(
            (*tokens, *tool_uses, *duration_ms, *rounds),
            (28127, 3, 8767, 4)
        );
        assert_eq!(usage.input_tokens, 26114 + 27292 + 27607 + 27821);
        assert_eq!(usage.output_tokens, 157 + 157 + 122 + 306);
        assert_eq!(usage.cache_read_tokens, Some(26104 + 27282 + 27597));
        assert_eq!(usage.cache_write_tokens, Some(26104 + 1178 + 315 + 214));
        assert_eq!(usage.cache_write_5m_tokens, Some(26104 + 1178 + 315 + 214));
        // The child's blocks still go out nested, after the round's status.
        let i_status = events
            .iter()
            .position(|e| matches!(e, TurnEvent::SubagentStatus { rounds: 1, .. }))
            .unwrap();
        let i_call = events
            .iter()
            .position(|e| matches!(e, TurnEvent::Subagent { event, .. } if matches!(**event, TurnEvent::ToolCall { .. })))
            .unwrap();
        assert!(i_status < i_call);
        // The main thread's own usage is untouched by the child's.
        assert_eq!(outcome.usage, Usage::default());
    }

    #[test]
    fn orphan_tool_result_still_renders() {
        let (events, _) = drive(&[TOOL_RESULT_ERR]);
        assert!(matches!(&events[0], TurnEvent::ToolResult { name, .. } if name == "unknown"));
    }

    /// The live readings in a stream (backlog 590), as (exact, estimate, rough, steps).
    fn live_of(events: &[TurnEvent]) -> Vec<(u64, u64, bool, u32)> {
        events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::ContextLive {
                    exact_tokens,
                    estimate_tokens,
                    rough,
                    steps,
                    ..
                } => Some((*exact_tokens, *estimate_tokens, *rough, *steps)),
                _ => None,
            })
            .collect()
    }

    fn text_delta(text: &str) -> String {
        serde_json::json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}}}).to_string()
    }

    const MSG_START: &str = r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","model":"claude-opus-4-1","content":[],"usage":{"input_tokens":3,"cache_creation_input_tokens":500,"cache_read_input_tokens":20000,"output_tokens":1}}},"session_id":"s","parent_tool_use_id":null}"#;

    /// Backlog 590: each round's start is an exact figure, the streamed text
    /// an estimate on top of it sent a step at a time, and the round's end
    /// exact again (prompt plus output).
    #[test]
    fn the_context_reads_live_through_a_round() {
        let mut lines = vec![MSG_START.to_string()];
        // 40 deltas of 10 characters: 400 characters, ~134 tokens.
        for _ in 0..40 {
            lines.push(text_delta("abcdefghij"));
        }
        lines.push(MSG_DELTA.to_string());
        let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        let (events, _) = drive(&refs);
        let live = live_of(&events);
        assert_eq!(live.first(), Some(&(20503, 0, false, 1)));
        // A send each time the estimate has grown 32 tokens: at 100, 200,
        // 300 and 400 characters (34, 67, 100 and 134 tokens).
        let estimates: Vec<u64> = live[1..live.len() - 1].iter().map(|l| l.1).collect();
        assert_eq!(estimates, vec![34, 67, 100, 134]);
        assert!(
            live[1..live.len() - 1]
                .iter()
                .all(|l| l.0 == 20503 && !l.2 && l.3 == 1)
        );
        // The round's end: MSG_DELTA's 3656 prompt + 43 output, exact.
        assert_eq!(live.last(), Some(&(3656 + 43, 0, false, 2)));
        // The text still streams whole, every delta.
        let text = events
            .iter()
            .filter(|e| matches!(e, TurnEvent::TextDelta { .. }))
            .count();
        assert_eq!(text, 40);
    }

    /// Item 1260: the first round's `message_start` goes out as
    /// `FirstRound` — its cache read and write, before any text — and a
    /// later round's start does not.
    #[test]
    fn the_first_round_is_sent_once_at_its_start() {
        let (events, _) = drive(&[
            MSG_START,
            &text_delta("hi"),
            MSG_DELTA,
            MSG_START,
            MSG_DELTA,
        ]);
        let firsts: Vec<(usize, Usage)> = events
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match e {
                TurnEvent::FirstRound { usage } => Some((i, *usage)),
                _ => None,
            })
            .collect();
        assert_eq!(firsts.len(), 1);
        let (at, usage) = firsts[0];
        assert_eq!(at, 0);
        assert_eq!(usage.cache_read_tokens, Some(20000));
        assert_eq!(usage.cache_write_tokens, Some(500));
        assert_eq!(usage.input_tokens, 20503);
        assert_eq!(usage.output_tokens, 0);
    }

    /// Thinking marks the estimate rough; tool arguments and a main-thread
    /// result count; a subagent's result does not.
    #[test]
    fn thinking_is_rough_and_results_count_dense() {
        let thinking = serde_json::json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"x".repeat(200)}}}).to_string();
        let args = serde_json::json!({"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"y".repeat(99)}}}).to_string();
        let result = serde_json::json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"z".repeat(300)}]},"parent_tool_use_id":null}).to_string();
        let nested = serde_json::json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_2","content":"z".repeat(3000)}]},"parent_tool_use_id":"toolu_AGENT"}).to_string();
        let (events, _) = drive(&[MSG_START, &thinking, &args, &result, &nested]);
        let live = live_of(&events);
        // 200 thinking chars = 67 tokens, rough; + 99 = 100; + 300 = 200.
        assert_eq!(
            live,
            vec![
                (20503, 0, false, 1),
                (20503, 67, true, 1),
                (20503, 100, true, 1),
                (20503, 200, true, 1)
            ]
        );
    }

    /// Item 829: the reading says how much of the next call's arguments
    /// has streamed — the arguments alone, not thinking or a result.
    #[test]
    fn the_reading_counts_the_call_being_written() {
        let args = serde_json::json!({"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"y".repeat(150)}}}).to_string();
        let result = serde_json::json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"z".repeat(300)}]},"parent_tool_use_id":null}).to_string();
        let (events, _) = drive(&[MSG_START, &args, &args, &result]);
        let writing: Vec<u64> = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::ContextLive { writing_chars, .. } => Some(*writing_chars),
                _ => None,
            })
            .collect();
        // The round's start, then a reading per 32 tokens grown: 150 and
        // 300 characters of arguments; the result adds none of its own.
        assert_eq!(writing, vec![0, 150, 300, 300]);
    }

    /// Backlog 590's measurement: a real recorded stream (`NIGHTLOOM_590_STREAM`
    /// names the file), each live reading printed beside the next exact one,
    /// so the estimate's error at each step can be read off. Run by hand.
    #[test]
    #[ignore]
    fn replay_a_recorded_stream_for_the_live_reading() {
        let Ok(path) = std::env::var("NIGHTLOOM_590_STREAM") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let mut t = Translator::new();
        for line in text.lines() {
            for e in t.push(line) {
                if let TurnEvent::ContextLive {
                    exact_tokens,
                    estimate_tokens,
                    rough,
                    steps,
                    ..
                } = e
                {
                    println!(
                        "step {steps} exact {exact_tokens} estimate {estimate_tokens} total {} rough {rough}",
                        exact_tokens + estimate_tokens
                    );
                }
            }
        }
    }

    /// Before the first exact figure nothing is guessed.
    #[test]
    fn no_live_reading_before_a_round_starts() {
        let (events, _) = drive(&[&text_delta(&"a".repeat(400))]);
        assert!(live_of(&events).is_empty());
    }

    /// Anthropic reports `input_tokens` exclusive of cache traffic. Summed
    /// here or the gauge reads 3546 against a real prompt of 3656.
    #[test]
    fn usage_input_is_the_whole_prompt() {
        let (events, outcome) = drive(&[MSG_DELTA]);
        let TurnEvent::Usage { usage } = &events[0] else {
            panic!("expected Usage, got {:?}", events[0]);
        };
        assert_eq!(usage.input_tokens, 3546 + 10 + 100);
        assert_eq!(usage.cache_read_tokens, Some(100));
        assert_eq!(usage.cache_write_tokens, Some(10));
        assert_eq!(usage.reasoning_tokens, Some(36));
        assert_eq!(outcome.usage.input_tokens, 3656);
    }

    /// Item 675: the outcome's usage sums the turn's rounds, each of which
    /// sends the prefix again; the newest round's own reading is the
    /// context the next request carries (an aside's dial reads it).
    /// Item 1057: the main thread's `thinking_dropped` entries are counted
    /// once per message; a line without the field leaves it unreported.
    #[test]
    fn thinking_drops_are_counted_once_per_message() {
        const DROP: &str = r#"{"type":"assistant","message":{"id":"msg_a","content":[{"type":"text","text":"hi"}],"input_transformations":[{"type":"thinking_dropped","reason":"prefix_binding_mismatch"},{"type":"other"}]},"parent_tool_use_id":null,"session_id":"s"}"#;
        const DROP_AGAIN: &str = r#"{"type":"assistant","message":{"id":"msg_a","content":[{"type":"text","text":" there"}],"input_transformations":[{"type":"thinking_dropped","reason":"prefix_binding_mismatch"}]},"parent_tool_use_id":null,"session_id":"s"}"#;
        const CHILD: &str = r#"{"type":"assistant","message":{"id":"msg_c","content":[],"input_transformations":[{"type":"thinking_dropped"}]},"parent_tool_use_id":"toolu_x","session_id":"s"}"#;
        const NONE: &str = r#"{"type":"assistant","message":{"id":"msg_b","content":[],"input_transformations":[]},"parent_tool_use_id":null,"session_id":"s"}"#;
        let (_, out) = drive(&[DROP, DROP_AGAIN, CHILD]);
        assert_eq!(out.thinking_dropped, Some(1));
        let (_, out) = drive(&[NONE]);
        assert_eq!(out.thinking_dropped, Some(0));
        let (_, out) = drive(&[MSG_DELTA]);
        assert_eq!(out.thinking_dropped, None);
    }

    #[test]
    fn the_last_round_is_kept_beside_the_sum() {
        let (_, outcome) = drive(&[MSG_DELTA, MSG_DELTA_263]);
        assert_eq!(outcome.usage.input_tokens, 3656 + 10 + 7619 + 12144);
        let last = outcome.last_round.expect("a round reported");
        assert_eq!(last.input_tokens, 10 + 7619 + 12144);
        assert_eq!(last.output_tokens, 42);
        // Item 699: the first round is kept too — its read is the miss test's.
        let first = outcome.first_round.expect("a round reported");
        assert_eq!(first.input_tokens, 3656);
        let (_, none) = drive(&[]);
        assert_eq!(none.last_round, None);
        assert_eq!(none.first_round, None);
    }

    /// Item 786: a round stopped before its `message_delta` (a kill) still
    /// reports what its request read, from its `message_start`; one the CLI
    /// closed itself keeps the closing figure, as before.
    #[test]
    fn a_round_cut_off_after_its_start_still_reports_its_read() {
        let (_, cut) = drive(&[MSG_START]);
        let first = cut.first_round.expect("the start's figure");
        assert_eq!(first.cache_read_tokens, Some(20000));
        assert_eq!(first.cache_write_tokens, Some(500));
        assert_eq!(first.output_tokens, 0);
        assert_eq!(cut.last_round, Some(first));
        assert_eq!(
            cut.usage.input_tokens, 0,
            "the sum counts closed rounds only"
        );
        let (_, closed) = drive(&[MSG_START, MSG_DELTA_263]);
        assert_eq!(closed.last_round.expect("closed").output_tokens, 42);
        assert_eq!(
            closed.first_round.expect("closed").cache_read_tokens,
            Some(12144)
        );
    }

    /// Verbatim from one `claude -p` turn on 2.1.263 (2026-09-15, nightshift
    /// backlog 063), trimmed of fields nothing here reads. On `message_delta`
    /// the lifetime split is only inside `iterations`; on `result` it is at
    /// the top of `usage` as well.
    const MSG_DELTA_263: &str = r#"{"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"input_tokens":10,"cache_creation_input_tokens":7619,"cache_read_input_tokens":12144,"output_tokens":42,"output_tokens_details":{"thinking_tokens":35},"iterations":[{"input_tokens":10,"output_tokens":42,"cache_read_input_tokens":12144,"cache_creation_input_tokens":7619,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":7619},"type":"message"}]},"context_management":{"applied_edits":[]}},"session_id":"1e5bca8c","parent_tool_use_id":null}"#;
    const RESULT_263: &str = r#"{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"hi","session_id":"1e5bca8c","total_cost_usd":0.0022,"usage":{"input_tokens":10,"cache_creation_input_tokens":7619,"cache_read_input_tokens":12144,"output_tokens":42,"output_tokens_details":{"thinking_tokens":35},"cache_creation":{"ephemeral_1h_input_tokens":7619,"ephemeral_5m_input_tokens":0}}}"#;

    /// The Claude Code engine writes its cache with the one-hour lifetime,
    /// and the translator finds the split wherever the CLI put it.
    #[test]
    fn the_cache_write_lifetime_is_read_from_wherever_the_cli_puts_it() {
        let (events, _) = drive(&[MSG_DELTA_263]);
        let TurnEvent::Usage { usage } = &events[0] else {
            panic!("expected Usage, got {:?}", events[0]);
        };
        assert_eq!(usage.cache_write_tokens, Some(7619));
        assert_eq!(usage.cache_write_1h_tokens, Some(7619));
        assert_eq!(usage.cache_write_5m_tokens, Some(0));
        assert_eq!(usage.cache_write_ttl(), Some(CacheTtl::OneHour));

        let (_, outcome) = drive(&[RESULT_263]);
        assert_eq!(outcome.usage.cache_write_1h_tokens, Some(7619));
        assert_eq!(outcome.usage.cache_write_ttl(), Some(CacheTtl::OneHour));

        // The older shape has no split: unknown, not zero.
        let (events, _) = drive(&[MSG_DELTA]);
        let TurnEvent::Usage { usage } = &events[0] else {
            panic!("expected Usage, got {:?}", events[0]);
        };
        assert_eq!(usage.cache_write_1h_tokens, None);
        assert_eq!(usage.cache_write_ttl(), None);
    }

    /// The `result` line repeats the turn total. Added on top of the
    /// per-round figures it would double every number in the gauge.
    #[test]
    fn result_usage_does_not_double_count_rounds() {
        let (_, outcome) = drive(&[MSG_DELTA, RESULT]);
        assert_eq!(outcome.usage.input_tokens, 3656);
        assert_eq!(outcome.usage.output_tokens, 43);
    }

    /// A turn that died before streaming has no round to read, so the
    /// totals on `result` are the only accounting there is.
    #[test]
    fn result_usage_is_read_when_no_round_reported() {
        let (_, outcome) = drive(&[RESULT]);
        assert_eq!(outcome.usage.input_tokens, 3546);
    }

    #[test]
    fn outcome_carries_session_model_and_plan_window() {
        let (_, outcome) = drive(&[INIT, RATE_LIMIT, RESULT]);
        assert_eq!(outcome.session_id.as_deref(), Some("e111a725"));
        assert_eq!(outcome.model.as_deref(), Some("claude-haiku-4-5-20251001"));
        assert_eq!(outcome.text, "hello");
        assert_eq!(outcome.rounds, Some(2));
        assert_eq!(outcome.cost_usd, Some(0.003761));
        let plan = outcome.rate_limit.expect("plan window");
        assert_eq!(plan.window.as_deref(), Some("five_hour"));
        assert_eq!(plan.status.as_deref(), Some("allowed"));
        assert!(!plan.using_overage);
    }

    /// A line this build cannot read costs that line and nothing else —
    /// `claude` ships on its own cadence and will add event types.
    #[test]
    fn unknown_and_torn_lines_are_survivable() {
        let (events, outcome) = drive(&[
            r#"{"type":"some_future_event","payload":{}}"#,
            r#"{"type":"stream_event","event":{"type":"content_bl"#,
            "",
            "   ",
            TEXT,
        ]);
        assert_eq!(events.len(), 1, "the good line still translates");
        assert!(!outcome.is_error);
    }

    /// Verbatim from the 2026-09-16 defer measurement on 2.1.263
    /// (nightshift `082-five-measurements-2026-09-16.md`, 4(b)), usage
    /// fields trimmed: the CLI's `subtype` is still `success` and its
    /// `result` empty, so the deferred call is the only thing that says
    /// the turn paused.
    const TOOL_USE_WRITE: &str = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_0183kRSEVfCJqZ7Xkb2qtMU8","name":"Write","input":{"file_path":"/tmp/b.txt","content":"hello"}}]},"parent_tool_use_id":null}"#;
    const RESULT_DEFERRED: &str = r#"{"type":"result","subtype":"success","stop_reason":"tool_deferred","terminal_reason":"tool_deferred","is_error":false,"num_turns":1,"result":"","permission_denials":[],"session_id":"37d58676-f0f2-489b-8d59-f73106054e94","deferred_tool_use":{"id":"toolu_0183kRSEVfCJqZ7Xkb2qtMU8","name":"Write","input":{"file_path":"/tmp/b.txt","content":"hello"}}}"#;
    /// The resume's opening line, same measurement (4(c)): the result for
    /// the deferred call arrives before any `init`.
    const RESUME_RESULT_LINE: &str = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"File created successfully at: /tmp/b.txt","is_error":false,"tool_use_id":"toolu_0183kRSEVfCJqZ7Xkb2qtMU8"}]},"parent_tool_use_id":null}"#;
    /// A headless Manual-mode refusal, verbatim (4(a)'s first run).
    const PERMISSION_DENIED: &str = r#"{"type":"system","subtype":"permission_denied","tool_name":"Write","tool_use_id":"toolu_01ARqRycp8phHpqzvrPHQTZ1","message":"Claude requested permissions to write to /tmp/a.txt, but you haven't granted it yet.","uuid":"12a21463","session_id":"c222b9af"}"#;

    /// Items 440 + 441: the CLI's `api_retry` line for a failed connection,
    /// in the shape CLI 2.1.312 emits it (`error` is its category, and a
    /// call with no HTTP status is `"unknown"`; `error_status` null). Each
    /// try is a live `Retry` event — never a notice, which toasted every
    /// try at the turn's end ("retrying after unknown (1/10)" … (5/10)).
    #[test]
    fn an_api_retry_is_a_live_event_not_a_notice() {
        let retry = |n: u32| {
            format!(
                r#"{{"type":"system","subtype":"api_retry","attempt":{n},"max_retries":10,"retry_delay_ms":{},"error_status":null,"error":"unknown","session_id":"s","uuid":"u{n}"}}"#,
                500 * n
            )
        };
        let timed_out = r#"{"type":"system","subtype":"api_retry","attempt":3,"max_retries":10,"retry_delay_ms":2000,"error_status":null,"error":"unknown","no_response":{"waited_ms":60000,"retry_wait_ms":2000}}"#;
        let overloaded = r#"{"type":"system","subtype":"api_retry","attempt":4,"max_retries":10,"retry_delay_ms":4000,"error_status":529,"error":"overloaded"}"#;
        let (r1, r2) = (retry(1), retry(2));
        let (events, outcome) = drive(&[INIT, &r1, &r2, timed_out, overloaded]);
        let tries: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::Retry {
                    attempt,
                    max_retries,
                    error,
                    status,
                    delay_ms,
                    waited_ms,
                } => Some((
                    *attempt,
                    *max_retries,
                    error.clone(),
                    *status,
                    *delay_ms,
                    *waited_ms,
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            tries,
            vec![
                (1, 10, Some("unknown".into()), None, Some(500), None),
                (2, 10, Some("unknown".into()), None, Some(1000), None),
                (3, 10, Some("unknown".into()), None, Some(2000), Some(60000)),
                (
                    4,
                    10,
                    Some("overloaded".into()),
                    Some(529),
                    Some(4000),
                    None
                ),
            ]
        );
        assert!(outcome.notices.is_empty(), "{:?}", outcome.notices);
    }

    /// A deferred result carries the call out on the outcome, not as an
    /// error and not as an ended turn: the call was already announced on
    /// the `assistant` line and renders there, and `deferred` is what the
    /// shell reads to know the turn is waiting.
    #[test]
    fn a_deferred_result_carries_the_pending_call() {
        let (events, outcome) = drive(&[INIT, TOOL_USE_WRITE, RESULT_DEFERRED]);
        assert_eq!(
            events.len(),
            2,
            "the init line's event and the call itself, nothing for the result line"
        );
        assert!(matches!(&events[0], TurnEvent::AgentInit { .. }));
        assert!(matches!(&events[1], TurnEvent::ToolCall { id, name, .. }
            if id == "toolu_0183kRSEVfCJqZ7Xkb2qtMU8" && name == "Write"));
        let call = outcome.deferred.expect("deferred call");
        assert_eq!(call.id, "toolu_0183kRSEVfCJqZ7Xkb2qtMU8");
        assert_eq!(call.name, "Write");
        assert_eq!(call.input["content"], "hello");
        assert!(!outcome.is_error);
        assert!(outcome.notices.is_empty(), "{:?}", outcome.notices);
        assert_eq!(
            outcome.session_id.as_deref(),
            Some("37d58676-f0f2-489b-8d59-f73106054e94")
        );
        // An ordinary end is not a deferral, and a later end clears an
        // earlier deferral in the same stream.
        let (_, plain) = drive(&[RESULT]);
        assert!(plain.deferred.is_none());
        let (_, two) = drive(&[RESULT_DEFERRED, RESULT]);
        assert!(two.deferred.is_none(), "the last result line wins");
        assert_eq!(two.text, "hello");
    }

    /// Verbatim from the 2026-09-17 measurement with a denying prompt
    /// host (nightshift `remainders-report-2026-09-17.md`, m143-3), the
    /// usage trimmed: a read outside the working directories under Ask
    /// ends the turn normally and names the refused call here.
    const RESULT_DENIED: &str = r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":4489,"num_turns":3,"result":"denied by the test host","stop_reason":"end_turn","session_id":"622c001b-584c-4eae-ac58-9ec6b07a1cc7","total_cost_usd":0.0071,"permission_denials":[{"tool_name":"Read","tool_use_id":"toolu_01Lm3HWyuxzs8mJZDetcpE5H","tool_input":{"file_path":"/elsewhere/hello.txt"}}]}"#;

    /// The refused calls ride out on the outcome (backlog 143, pass 2),
    /// and a plain result carries none.
    #[test]
    fn a_result_carries_the_calls_the_permission_check_refused() {
        let (_, outcome) = drive(&[INIT, RESULT_DENIED]);
        assert_eq!(outcome.denied.len(), 1);
        assert_eq!(outcome.denied[0].tool_name, "Read");
        assert_eq!(
            outcome.denied[0].tool_use_id,
            "toolu_01Lm3HWyuxzs8mJZDetcpE5H"
        );
        assert_eq!(
            outcome.denied[0].tool_input["file_path"],
            "/elsewhere/hello.txt"
        );
        assert!(!outcome.is_error);
        let (_, plain) = drive(&[RESULT]);
        assert!(plain.denied.is_empty());
    }

    /// The resume stream opens with the result of a call this translator
    /// never saw; seeded, it pairs by name as if it had.
    #[test]
    fn a_resuming_translator_names_the_deferred_calls_result() {
        let call = DeferredCall {
            id: "toolu_0183kRSEVfCJqZ7Xkb2qtMU8".into(),
            name: "Write".into(),
            input: serde_json::json!({}),
        };
        let mut t = Translator::resuming(&call);
        let events = t.push(RESUME_RESULT_LINE);
        assert!(
            matches!(&events[0], TurnEvent::ToolResult { name, is_error, .. }
            if name == "Write" && !is_error)
        );
        // Unseeded, the same line is an orphan.
        let (events, _) = drive(&[RESUME_RESULT_LINE]);
        assert!(matches!(&events[0], TurnEvent::ToolResult { name, .. } if name == "unknown"));
    }

    /// A headless refusal renders as the engine's own denial, so the call
    /// is marked where it stands with the CLI's one line of why.
    #[test]
    fn a_permission_denied_line_is_a_tool_denied_event() {
        let (events, _) = drive(&[PERMISSION_DENIED]);
        match &events[0] {
            TurnEvent::ToolDenied {
                tool_use_id,
                name,
                reason,
            } => {
                assert_eq!(tool_use_id, "toolu_01ARqRycp8phHpqzvrPHQTZ1");
                assert_eq!(name, "Write");
                assert!(
                    reason.starts_with("Claude requested permissions"),
                    "{reason}"
                );
            }
            other => panic!("expected ToolDenied, got {other:?}"),
        }
    }

    /// Item 1192d: an aside's translator keeps the images its tool results
    /// carried, by call id (its fork writes no session file); a chat turn's
    /// does not — its images are read from the CLI's session file.
    #[test]
    fn an_asides_translator_keeps_its_tool_results_images() {
        let shot = serde_json::json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_SHOT","content":[{"type":"text","text":"Took a screenshot"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgo="}}]}]},"parent_tool_use_id":null}).to_string();
        let plain = serde_json::json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_TXT","content":"ok"}]},"parent_tool_use_id":null}).to_string();
        let mut t = Translator::new();
        t.keep_images = true;
        let events: Vec<_> = [shot.as_str(), plain.as_str()]
            .iter()
            .flat_map(|l| t.push(l))
            .collect();
        // The stream still carries the text with the image named, as before.
        assert!(events.iter().any(
            |e| matches!(e, TurnEvent::ToolResult { content, .. } if content == "Took a screenshot\n[image]")
        ));
        let out = t.finish();
        let got = out
            .tool_images
            .get("toolu_SHOT")
            .expect("the screenshot is kept");
        assert_eq!(got.images.len(), 1);
        assert_eq!(got.images[0].media_type, "image/png");
        assert_eq!(got.images[0].data, "iVBORw0KGgo=");
        assert!(!out.tool_images.contains_key("toolu_TXT"));
        let (_, chat) = drive(&[shot.as_str()]);
        assert!(chat.tool_images.is_empty(), "a chat turn keeps none");
    }

    /// A structured tool result flattens to text, naming what it cannot
    /// carry rather than yielding an empty string.
    #[test]
    fn structured_tool_result_flattens() {
        let blocks = serde_json::json!([
            {"type": "text", "text": "line one"},
            {"type": "image", "source": {}},
        ]);
        assert_eq!(flatten(&blocks), "line one\n[image]");
        assert_eq!(flatten(&serde_json::Value::Null), "");
    }

    /// Verbatim from `env -u ANTHROPIC_API_KEY claude -p "Say exactly: hello"
    /// --tools "" --output-format stream-json --verbose --model haiku` on
    /// 2.1.263, 2026-09-16 (nightshift backlog 073): the event now carries
    /// the window's share used and both windows under `unifiedWindows`,
    /// which the 2.1.237 line above does not. Both spellings parse; the
    /// older one reads as no figure, never as zero.
    const RATE_LIMIT_263: &str = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1789552800,"rateLimitType":"seven_day","utilization":0.86,"isUsingOverage":false,"surpassedThreshold":0.75,"unifiedWindows":{"five_hour":{"utilization":0.85,"resetsAt":1789551600},"seven_day":{"utilization":0.86,"resetsAt":1789552800}}},"uuid":"c2d83942-97f4-4c02-b0a2-0d08d4ed4c8e","session_id":"1767de8a-1fcd-4dda-af8d-219cd2c14c5e"}"#;

    #[test]
    fn rate_limit_event_carries_both_windows_on_263_and_none_on_237() {
        let (_, outcome) = drive(&[RATE_LIMIT_263, RESULT]);
        let plan = outcome.rate_limit.expect("plan window");
        assert_eq!(plan.window.as_deref(), Some("seven_day"));
        assert_eq!(plan.status.as_deref(), Some("allowed_warning"));
        assert_eq!(plan.utilization, Some(0.86));
        let w = plan.unified_windows.expect("unifiedWindows on 2.1.263");
        assert_eq!(w.five_hour.as_ref().and_then(|x| x.utilization), Some(0.85));
        assert_eq!(
            w.five_hour.as_ref().and_then(|x| x.resets_at),
            Some(1789551600)
        );
        assert_eq!(w.seven_day.as_ref().and_then(|x| x.utilization), Some(0.86));

        let (_, outcome) = drive(&[RATE_LIMIT, RESULT]);
        let plan = outcome.rate_limit.expect("plan window");
        assert_eq!(plan.utilization, None);
        assert!(plan.unified_windows.is_none());
    }

    // The usage limit (nightshift backlog 164). The shapes are the CLI's
    // own log of 2026-09-18 02:30Z (`external`, 2.1.263): the synthetic
    // assistant message with `error: "rate_limit"`, `apiErrorStatus: 429`
    // and `quotaLimits.status: "rejected"`; the same sentence on a
    // subagent's line with its spawning call; and a `rate_limit_event`
    // carrying `status: "rejected"` (inferred from the stream's known
    // statuses — nobody has caught one live).
    const LIMIT_MAIN_429: &str = r#"{"type":"assistant","message":{"id":"9cd2b807","model":"<synthetic>","role":"assistant","stop_reason":"stop_sequence","content":[{"type":"text","text":"You've hit your session limit · resets 11:50pm (America/Los_Angeles)"}],"usage":{"input_tokens":0,"output_tokens":0}},"parent_tool_use_id":null,"error":"rate_limit","isApiErrorMessage":true,"apiErrorStatus":429,"quotaLimits":{"status":"rejected","resetsAt":1789714200,"rateLimitType":"five_hour","overageStatus":"rejected","isUsingOverage":false},"session_id":"0a35e04d"}"#;
    const LIMIT_CHILD_TEXT: &str = r#"{"type":"assistant","message":{"id":"9cd2b808","model":"<synthetic>","role":"assistant","content":[{"type":"text","text":"You've hit your session limit · resets 11:50pm (America/Los_Angeles)"}],"usage":{"input_tokens":0,"output_tokens":0}},"parent_tool_use_id":"toolu_01LgezcY45B8rbkKB4rGMVzE","session_id":"0a35e04d"}"#;
    const LIMIT_EVENT_REJECTED: &str = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1789714200,"rateLimitType":"five_hour","overageStatus":"rejected","isUsingOverage":false}}"#;
    const RESULT_LIMIT: &str = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":4,"result":"","session_id":"0a35e04d","usage":{"input_tokens":10,"output_tokens":1}}"#;

    #[test]
    fn a_429_on_the_main_thread_marks_the_turn_paused_by_the_limit_with_its_reset() {
        let (_, outcome) = drive(&[LIMIT_MAIN_429, RESULT_LIMIT]);
        let hit = outcome.limit.expect("the limit");
        assert_eq!(hit.resets_at, Some(1789714200));
        assert_eq!(hit.window.as_deref(), Some("five_hour"));
        assert!(hit.text.starts_with("You've hit your session limit"));
        assert!(hit.subagents.is_empty());
        assert!(outcome.is_error, "the CLI still reports the turn as failed");
    }

    #[test]
    fn a_childs_limit_sentence_names_its_spawning_call_once_and_the_event_supplies_the_reset() {
        let (_, outcome) = drive(&[
            LIMIT_CHILD_TEXT,
            LIMIT_CHILD_TEXT,
            LIMIT_EVENT_REJECTED,
            RESULT_LIMIT,
        ]);
        let hit = outcome.limit.expect("the limit");
        assert_eq!(
            hit.subagents,
            vec!["toolu_01LgezcY45B8rbkKB4rGMVzE".to_string()]
        );
        assert_eq!(hit.resets_at, Some(1789714200));
        assert!(hit.text.starts_with("You've hit your"));
    }

    // A content-filter block (nightshift backlog 202): the CLI's own log line,
    // verbatim, from `ece63fa7….jsonl` l.48 (`external`, 2.1.282, the app
    // walk of 2026-09-25). The result line is inferred — its stdout was not
    // kept — and is the backstop's shape: a `success` subtype that failed.
    const FILTERED: &str = r#"{"parentUuid":"44538cac-9074-4544-b804-e6dc331ce997","isSidechain":false,"type":"assistant","uuid":"a1f0dc2a-906e-4afb-9a90-16ae356a8730","timestamp":"2026-09-25T10:26:08.884Z","message":{"diagnostics":null,"id":"b2c72f5e-e2ce-466b-808c-0efac1a613f1","container":null,"model":"<synthetic>","role":"assistant","stop_details":null,"stop_reason":"stop_sequence","stop_sequence":"","type":"message","usage":{"output_tokens_details":null,"input_tokens":0,"output_tokens":0,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"server_tool_use":{"web_search_requests":0,"web_fetch_requests":0},"service_tier":null,"cache_creation":{"ephemeral_1h_input_tokens":0,"ephemeral_5m_input_tokens":0},"inference_geo":null,"iterations":null,"speed":null},"content":[{"type":"text","text":"API Error: Output blocked by content filtering policy"}],"context_management":null},"requestId":"req_011CfPzmv4gn9fsKV9ajn69F","error":"unknown","isApiErrorMessage":true,"perTurnEffort":null,"userType":"external","entrypoint":"sdk-cli","cwd":"/Users/swaraagsistla/Documents/ComputerScience/PersonalProjects/Nightloom/projects/Unfiled-chats","sessionId":"ece63fa7-7c73-413e-b7f5-0db54ba3969e","version":"2.1.282","gitBranch":"HEAD"}"#;
    const RESULT_FILTERED: &str = r#"{"type":"result","subtype":"success","is_error":true,"num_turns":1,"result":"API Error: Output blocked by content filtering policy","session_id":"ece63fa7","usage":{"input_tokens":0,"output_tokens":0}}"#;
    const FILTER_TEXT: &str = "API Error: Output blocked by content filtering policy";

    #[test]
    fn a_content_filter_block_is_kept_as_the_turns_api_error_not_a_limit() {
        let (_, outcome) = drive(&[FILTERED]);
        assert_eq!(outcome.api_error.as_deref(), Some(FILTER_TEXT));
        assert!(outcome.limit.is_none());
    }

    #[test]
    fn a_failed_success_result_is_the_backstop_for_an_unnamed_api_error() {
        let (_, outcome) = drive(&[RESULT_FILTERED]);
        assert_eq!(outcome.api_error.as_deref(), Some(FILTER_TEXT));
        assert!(outcome.is_error);
    }

    #[test]
    fn neither_the_limit_nor_a_good_turn_reads_as_an_api_error() {
        let (_, limit) = drive(&[LIMIT_MAIN_429, RESULT_LIMIT]);
        assert!(limit.api_error.is_none());
        let (_, fine) = drive(&[RESULT]);
        assert!(fine.api_error.is_none());
    }

    // Item 1198: a reply the API's safety classifier stopped. The reply's
    // own line (streamed, then written whole), Claude Code 2.1.337's frame
    // for the stop — its shape read from the CLI's own builder (`Kao`, a
    // synthetic `isApiErrorMessage` line with `stop_reason: "refusal"`;
    // `external`, the 2.1.337 binary, 2026-12-06), text shortened — and a
    // failed `result` that repeats the reply (`inferred`: the double he saw
    // on 2026-12-05 ~8:56 PM, aside d2b1b57f seq 16, exit 1, result seen;
    // its stdout was not kept).
    const REPLY_1198: &str = r#"{"type":"assistant","message":{"id":"m1198","model":"claude-opus-5-5","role":"assistant","stop_reason":"refusal","content":[{"type":"text","text":"Here is the labeling page plan, step one of three."}]},"parent_tool_use_id":null,"session_id":"s1198"}"#;
    const DELTA_REFUSAL: &str = r#"{"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"refusal","stop_details":{"type":"refusal","category":null}},"usage":{"input_tokens":5,"output_tokens":9}},"session_id":"s1198","parent_tool_use_id":null}"#;
    const FRAME_REFUSAL: &str = r#"{"type":"assistant","message":{"id":"e1198","model":"<synthetic>","role":"assistant","stop_reason":"refusal","content":[{"type":"text","text":"API Error: Claude Opus 5.5's safeguards flagged this message (https://www.anthropic.com/legal/aup). This sometimes happens with safe, normal conversations. Claude Code can't respond to this message with Claude Opus 5.5.\n\nDouble press esc to edit your last message, or try a different model with /model."}]},"parent_tool_use_id":null,"error":"invalid_request","isApiErrorMessage":true,"session_id":"s1198"}"#;
    const RESULT_REPEATS_REPLY: &str = r#"{"type":"result","subtype":"success","is_error":true,"num_turns":9,"result":"Here is the labeling page plan, step one of three.","stop_reason":"refusal","session_id":"s1198","usage":{"input_tokens":5,"output_tokens":9}}"#;

    #[test]
    fn a_classifier_stop_is_one_short_line_never_the_reply_again() {
        // The CLI's frame on stdout, then the failed result.
        let (_, o) = drive(&[
            DELTA_REFUSAL,
            REPLY_1198,
            FRAME_REFUSAL,
            RESULT_REPEATS_REPLY,
        ]);
        assert!(o.refused);
        assert_eq!(o.api_error.as_deref(), Some(REFUSED_LINE));
        assert!(!o.signed_out);
        // No frame at all: the delta or the result's stop reason says it.
        let (_, o) = drive(&[DELTA_REFUSAL, REPLY_1198, RESULT_REPEATS_REPLY]);
        assert_eq!(o.api_error.as_deref(), Some(REFUSED_LINE));
        // Only the CLI's sentence says it (an older CLI's wording).
        const OLD: &str = r#"{"type":"assistant","message":{"model":"<synthetic>","role":"assistant","content":[{"type":"text","text":"API Error: Claude Code is unable to respond to this request, which appears to violate our Usage Policy (https://www.anthropic.com/legal/aup)."}]},"parent_tool_use_id":null,"isApiErrorMessage":true}"#;
        let (_, o) = drive(&[OLD, RESULT_FILTERED]);
        assert_eq!(o.api_error.as_deref(), Some(REFUSED_LINE));
    }

    #[test]
    fn a_failed_result_that_repeats_the_reply_is_not_its_error() {
        const REPLY: &str = r#"{"type":"assistant","message":{"id":"m2","model":"claude-opus-5-5","role":"assistant","content":[{"type":"text","text":"Here is the labeling page plan, step one of three."}]},"parent_tool_use_id":null}"#;
        const RESULT: &str = r#"{"type":"result","subtype":"success","is_error":true,"num_turns":1,"result":"Here is the labeling page plan, step one of three.","session_id":"s2"}"#;
        let (_, o) = drive(&[REPLY, RESULT]);
        assert!(o.is_error);
        assert!(
            o.api_error.is_none(),
            "the reply is never drawn again as the error"
        );
        assert!(!o.refused);
        // A real error sentence still is.
        let (_, o) = drive(&[REPLY, RESULT_FILTERED]);
        assert_eq!(o.api_error.as_deref(), Some(FILTER_TEXT));
    }

    #[test]
    fn a_refusal_the_cli_answered_on_a_fallback_model_stopped_nothing() {
        const OK: &str = r#"{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"answered on the fallback","stop_reason":"end_turn","session_id":"s3"}"#;
        let (_, o) = drive(&[DELTA_REFUSAL, OK]);
        assert!(!o.refused);
        assert!(o.api_error.is_none());
    }

    // Backlog 409: the CLI signed out. Verbatim from its own transcripts
    // (cwd, branch and ids dropped), `external`: 2.1.310 on 2026-10-24 — the
    // line behind the reply he saw — 2.1.280 with its 401, and 2.1.263's
    // never-logged-in.
    const SIGNED_OUT_2_1_310: &str = r#"{"type":"assistant","message":{"id":"61cfc640","container":null,"model":"<synthetic>","role":"assistant","stop_reason":"stop_sequence","stop_sequence":"","type":"message","usage":{"input_tokens":0,"output_tokens":0},"content":[{"type":"text","text":"Failed to authenticate: OAuth session expired and could not be refreshed"}],"context_management":null},"parent_tool_use_id":null,"error":"authentication_failed","isApiErrorMessage":true,"session_id":"aaec4e58"}"#;
    const SIGNED_OUT_401: &str = r#"{"type":"assistant","message":{"id":"3400f30d","model":"<synthetic>","role":"assistant","stop_reason":"stop_sequence","usage":{"input_tokens":0,"output_tokens":0},"content":[{"type":"text","text":"Failed to authenticate. API Error: 401 OAuth access token has expired. Re-authenticate to continue."}]},"parent_tool_use_id":null,"error":"authentication_failed","isApiErrorMessage":true,"apiErrorStatus":401,"session_id":"d9779319"}"#;
    const NOT_LOGGED_IN: &str = r#"{"type":"assistant","message":{"id":"fb08f1d7","model":"<synthetic>","role":"assistant","stop_reason":"stop_sequence","usage":{"input_tokens":0,"output_tokens":0},"content":[{"type":"text","text":"Not logged in · Please run /login"}]},"parent_tool_use_id":null,"error":"authentication_failed","isApiErrorMessage":true,"session_id":"63206cd7"}"#;
    const RESULT_SIGNED_OUT: &str = r#"{"type":"result","subtype":"success","is_error":true,"num_turns":1,"result":"Failed to authenticate: OAuth session expired and could not be refreshed","session_id":"aaec4e58","usage":{"input_tokens":0,"output_tokens":0}}"#;

    #[test]
    fn each_sign_in_failure_the_cli_writes_reads_as_signed_out() {
        for line in [SIGNED_OUT_2_1_310, SIGNED_OUT_401, NOT_LOGGED_IN] {
            let (_, o) = drive(&[line, RESULT_SIGNED_OUT]);
            assert!(o.signed_out, "{line}");
            assert!(o.is_error);
            assert!(o.limit.is_none());
            assert!(o.api_error.is_some());
        }
        let (_, o) = drive(&[SIGNED_OUT_2_1_310]);
        assert_eq!(
            o.api_error.as_deref(),
            Some("Failed to authenticate: OAuth session expired and could not be refreshed")
        );
    }

    #[test]
    fn a_failed_result_alone_is_the_backstop_for_signed_out() {
        let (_, o) = drive(&[RESULT_SIGNED_OUT]);
        assert!(o.signed_out);
    }

    #[test]
    fn no_other_failure_reads_as_signed_out() {
        for lines in [
            &[FILTERED][..],
            &[RESULT_FILTERED],
            &[LIMIT_MAIN_429, RESULT_LIMIT],
            &[RESULT],
        ] {
            let (_, o) = drive(lines);
            assert!(!o.signed_out);
        }
        assert!(!is_sign_in_failure(
            Some("rate_limit"),
            Some(429),
            "You've hit your session limit"
        ));
        assert!(!is_sign_in_failure(Some("unknown"), None, FILTER_TEXT));
        assert!(is_sign_in_failure(None, Some(401), "API Error: 401"));
    }

    // Pass 2 of 164 (2026-10-09): a whole turn replayed, synthetic but in
    // the shapes measured above and in 152 (`task_started` / `task_notification`
    // as in `TASK_STARTED` here; the child's 429 line as `LIMIT_CHILD_TEXT`).
    // Two foreground children: one completes, one dies on the limit; then
    // the main thread's own request is refused. The `task_notification`
    // status of a child killed by the limit was never caught live — the
    // stopped list does not depend on it (the child's own line names it).
    const SPAWN_TWO: &str = r#"{"type":"assistant","message":{"id":"m_spawn","model":"claude-opus-5-5","role":"assistant","content":[{"type":"tool_use","id":"toolu_LAW","name":"Agent","input":{"description":"Law and jurisprudence scan","prompt":"scan","subagent_type":"general-purpose"}},{"type":"tool_use","id":"toolu_ART","name":"Agent","input":{"description":"Art scan","prompt":"scan","subagent_type":"general-purpose"}}],"usage":{"input_tokens":10,"output_tokens":5}},"parent_tool_use_id":null,"session_id":"0a35e04d"}"#;
    const STARTED_LAW: &str = r#"{"type":"system","subtype":"task_started","task_id":"ad35855f8406e281e","tool_use_id":"toolu_LAW","description":"Law and jurisprudence scan","subagent_type":"general-purpose","is_backgrounded":false,"prompt":"scan"}"#;
    const STARTED_ART: &str = r#"{"type":"system","subtype":"task_started","task_id":"a0000000000000a2t","tool_use_id":"toolu_ART","description":"Art scan","subagent_type":"general-purpose","is_backgrounded":false,"prompt":"scan"}"#;
    const LAW_ROUND: &str = r#"{"type":"assistant","message":{"id":"m_law1","model":"claude-opus-5-5","role":"assistant","content":[{"type":"text","text":"Searching."}],"usage":{"input_tokens":900,"output_tokens":3}},"parent_tool_use_id":"toolu_LAW","session_id":"0a35e04d"}"#;
    const LAW_429: &str = r#"{"type":"assistant","message":{"id":"m_law2","model":"<synthetic>","role":"assistant","content":[{"type":"text","text":"You've hit your session limit · resets 11:50pm (America/Los_Angeles)"}],"usage":{"input_tokens":0,"output_tokens":0}},"parent_tool_use_id":"toolu_LAW","error":"rate_limit","apiErrorStatus":429,"quotaLimits":{"status":"rejected","resetsAt":1789714200,"rateLimitType":"five_hour"},"session_id":"0a35e04d"}"#;
    const DONE_ART: &str = r#"{"type":"system","subtype":"task_notification","task_id":"a0000000000000a2t","tool_use_id":"toolu_ART","status":"completed","usage":{"total_tokens":4000,"tool_uses":2,"duration_ms":9000}}"#;
    const ART_RESULT: &str = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"Art: three findings.","tool_use_id":"toolu_ART"}]},"parent_tool_use_id":null}"#;
    const LAW_RESULT: &str = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"You've hit your session limit · resets 11:50pm (America/Los_Angeles)","is_error":true,"tool_use_id":"toolu_LAW"}]},"parent_tool_use_id":null}"#;

    #[test]
    fn a_replayed_limit_names_the_dead_child_by_its_agent_id_and_not_the_one_that_finished() {
        let (events, outcome) = drive(&[
            SPAWN_TWO,
            STARTED_LAW,
            STARTED_ART,
            LAW_ROUND,
            DONE_ART,
            ART_RESULT,
            LAW_429,
            LAW_RESULT,
            LIMIT_MAIN_429,
            RESULT_LIMIT,
        ]);
        // What the transcript sees: the dead child's call fails with the
        // CLI's sentence; the finished one's result stands.
        assert!(events.iter().any(|e| matches!(e,
            TurnEvent::ToolResult { tool_use_id, is_error: true, name, content }
                if tool_use_id == "toolu_LAW" && name == "Agent" && content.starts_with("You've hit your"))));
        let hit = outcome.limit.expect("the limit");
        assert_eq!(hit.subagents, vec!["toolu_LAW".to_string()]);
        assert_eq!(
            hit.agents,
            vec![StoppedAgent {
                tool_use_id: "toolu_LAW".into(),
                agent_id: "ad35855f8406e281e".into(),
                description: "Law and jurisprudence scan".into(),
                status: "running".into(),
            }]
        );
        assert_eq!(hit.resets_at, Some(1789714200));
    }

    #[test]
    fn a_child_that_never_returned_is_named_though_its_own_lines_never_came() {
        // A background child: started, its lines not on the parent's
        // stream, no notification before the main thread's 429.
        let bg = STARTED_LAW.replace(r#""is_backgrounded":false"#, r#""is_backgrounded":true"#);
        let failed = DONE_ART.replace("completed", "failed");
        let (_, outcome) = drive(&[&bg, STARTED_ART, &failed, LIMIT_MAIN_429, RESULT_LIMIT]);
        let hit = outcome.limit.expect("the limit");
        assert!(hit.subagents.is_empty(), "no child line carried the limit");
        let named: Vec<(&str, &str)> = hit
            .agents
            .iter()
            .map(|a| (a.agent_id.as_str(), a.status.as_str()))
            .collect();
        assert_eq!(
            named,
            vec![
                ("ad35855f8406e281e", "running"),
                ("a0000000000000a2t", "failed")
            ]
        );
    }

    /// Wave 7 review (2026-10-12) of 346: a Bash call still running when
    /// the limit lands (its `task_started` with `local_bash`, no end line)
    /// is not named as a stopped agent; a `local_agent` child beside it is.
    #[test]
    fn a_running_bash_task_is_not_named_among_the_stopped_agents() {
        const BASH: &str = r#"{"type":"system","subtype":"task_started","task_id":"bo0ek5knp","tool_use_id":"toolu_BASH","description":"Sleep 20 seconds","is_backgrounded":false,"task_type":"local_bash"}"#;
        let law = STARTED_LAW.replace(
            r#""prompt":"scan"}"#,
            r#""prompt":"scan","task_type":"local_agent"}"#,
        );
        let (_, outcome) = drive(&[BASH, &law, LIMIT_MAIN_429, RESULT_LIMIT]);
        let hit = outcome.limit.expect("the limit");
        let named: Vec<&str> = hit.agents.iter().map(|a| a.tool_use_id.as_str()).collect();
        assert_eq!(named, vec!["toolu_LAW"]);
        assert_eq!(hit.agents[0].agent_id, "ad35855f8406e281e");
    }

    #[test]
    fn a_limit_line_from_a_child_never_announced_is_named_by_its_call_alone() {
        let (_, outcome) = drive(&[LIMIT_CHILD_TEXT, RESULT_LIMIT]);
        let hit = outcome.limit.expect("the limit");
        assert_eq!(hit.agents.len(), 1);
        assert_eq!(hit.agents[0].tool_use_id, "toolu_01LgezcY45B8rbkKB4rGMVzE");
        assert!(hit.agents[0].agent_id.is_empty());
    }

    #[test]
    fn an_ordinary_turn_has_no_limit() {
        let (_, outcome) = drive(&[RATE_LIMIT_263, RESULT]);
        assert!(outcome.limit.is_none());
    }

    // Backlog 406: a SendMessage to an agent that had already finished
    // resumes it, and CLI 2.1.309 narrates the resumed run under the
    // SendMessage call's id with the same `task_id` (scratch run, Haiku,
    // 2026-10-23, lines verbatim).
    const R_SPAWN: &str = r##"{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_011CgJrz8GWsDGRMhMqQhLo3","type":"message","role":"assistant","content":[{"type":"tool_use","id":"toolu_0167io1Y9jPZHdt16w6e2dkQ","name":"Agent","input":{"description":"Reply with ONE","prompt":"Reply with the single word ONE.","subagent_type":"general-purpose","model":"haiku","run_in_background":false},"caller":{"type":"direct"}}],"container":null,"stop_reason":null,"stop_sequence":null,"stop_details":null,"usage":{"input_tokens":2,"cache_creation_input_tokens":10072,"cache_read_input_tokens":23910,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":10072},"output_tokens":5,"service_tier":"standard","inference_geo":"global","speed":"standard"},"input_transformations":[],"diagnostics":null,"context_management":null},"parent_tool_use_id":null,"session_id":"97fc691b-9334-4601-8c3d-83e60e451405","uuid":"d9ea7a82-3801-452b-98fb-7efd01029f51","timestamp":"2026-10-23T08:35:30.929Z","request_id":"req_011CgJrz7z97JFLsLAVTeG7s","wire_tool_inputs":{"toolu_0167io1Y9jPZHdt16w6e2dkQ":{"description":"Reply with ONE","prompt":"Reply with the single word ONE.","subagent_type":"general-purpose","model":"haiku","run_in_background":false}}}"##;
    const R_STARTED: &str = r##"{"type":"system","subtype":"task_started","task_id":"a393aa129621de155","run_id":"0mvkpt14v-ffc7534b","tool_use_id":"toolu_0167io1Y9jPZHdt16w6e2dkQ","description":"Reply with ONE","subagent_type":"general-purpose","is_backgrounded":false,"spawn_depth":1,"task_type":"local_agent","prompt":"Reply with the single word ONE.","uuid":"be9d540d-72f0-46bc-aa85-ed891a52ccb1","session_id":"97fc691b-9334-4601-8c3d-83e60e451405"}"##;
    const R_DONE_ONE: &str = r##"{"type":"system","subtype":"task_notification","task_id":"a393aa129621de155","run_id":"0mvkpt14v-ffc7534b","tool_use_id":"toolu_0167io1Y9jPZHdt16w6e2dkQ","status":"completed","output_file":"/private/tmp/claude-501/-private-tmp-claude-501--Users-swaraagsistla-Documents-ComputerScience-PersonalProjects-Nightloom-nightshift-code-6fe7c7ab-c9b8-4d4c-8cca-4edc5844dcf9-scratchpad-406/97fc691b-9334-4601-8c3d-83e60e451405/tasks/a393aa129621de155.output","summary":"ONE","usage":{"total_tokens":25487,"tool_uses":0,"duration_ms":1299},"uuid":"6124c974-7f6b-4f24-95bf-8543149b4e7a","session_id":"97fc691b-9334-4601-8c3d-83e60e451405"}"##;
    const R_SENDMESSAGE: &str = r##"{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_011CgJrzS1cCx1oiJtj8JmMD","type":"message","role":"assistant","content":[{"type":"tool_use","id":"toolu_0176QKYiQvXCpGikuLVDdohv","name":"SendMessage","input":{"to":"a393aa129621de155","message":"Now reply with the single word TWO.","summary":"Ask agent to reply TWO","type":"message","recipient":"a393aa129621de155","recipient_kind":"agent","content":"Now reply with the single word TWO."},"caller":{"type":"direct"}}],"container":null,"stop_reason":null,"stop_sequence":null,"stop_details":null,"usage":{"input_tokens":2,"cache_creation_input_tokens":2787,"cache_read_input_tokens":33982,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":2787},"output_tokens":24,"service_tier":"standard","inference_geo":"global","speed":"standard"},"input_transformations":[],"diagnostics":null,"context_management":null},"parent_tool_use_id":null,"session_id":"97fc691b-9334-4601-8c3d-83e60e451405","uuid":"b5833338-2e93-4170-b8ba-518ca3cd8b76","timestamp":"2026-10-23T08:35:33.606Z","request_id":"req_011CgJrzReXxs5oP8i5gQFJK","wire_tool_inputs":{"toolu_0176QKYiQvXCpGikuLVDdohv":{"to":"a393aa129621de155","message":"Now reply with the single word TWO.","summary":"Ask agent to reply TWO"}}}"##;
    const R_RESUMED: &str = r##"{"type":"system","subtype":"task_started","task_id":"a393aa129621de155","run_id":"0mvkpt37k-c69743af","tool_use_id":"toolu_0176QKYiQvXCpGikuLVDdohv","description":"Reply with ONE","subagent_type":"general-purpose","is_backgrounded":true,"spawn_depth":1,"task_type":"local_agent","prompt":"Now reply with the single word TWO.","uuid":"8ae47d8d-b464-412d-b77a-dab8217f80e6","session_id":"97fc691b-9334-4601-8c3d-83e60e451405"}"##;
    const R_CHILD_THINKING: &str = r##"{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_011CgJrzY2WMQQyaKAUaHgci","type":"message","role":"assistant","content":[{"type":"thinking","thinking":"","signature":"CAQS3QYKEAgTGAI4AUIIdGhpbmtpbmcSDGIJnFeRbPGpIS1hphoMPKiLlJ8fP9yVbnlVIjD0TjhuPOIV5UUuURGxoRVUWCRwIAdJkkOruZIwyYbNM8NCLrPYIaW00nMQGii4Jrsq+gUcRVgH3ykiZKAqJ6m0CXdquP80uywy/ZBEh8LskemrB+OSn1NQ4YPnu7jXeAyWG89VQVKDN28xvs/iMYIjMWjDARGoSheq22pIkiVTTfLu2eHqFlPINOyA0lXDqkVcjbnt0DeTP5gryNgid4jJHzLRxQznAiUAAEPv9N3xJfLj2hkBFDdSZ+Z/i1YfJr7U+8czEk/xEFqvvtTnPJNsTbTEm/L4L5pD2n4yKldt/VSh2ACU8SQTqe7FgV14mYiWRwF1qe52Gr0yQ33EHGxuBv4K/Ko5XOD3RMRqEQLEwnIbw3CblLQ0gZgA04jllAT63h/dQJxh+L9EosxZKJxwkWPvqk9Izq6/S7G+zCiWH7xGBweb7aQ9Y+9QBfs36is9UPUU2/UgDFwLNIN8COkTWgeFGUBxwjfWZ4kmwl88wXvxiD1Z68PsswjMM1ouqfx3HheLbir6y0Qwu4spZid04YKToEog8MaXgpZ8gBa6xTB3pXQFgqt/zqEbJH5TIClY/9+C8LbQJLPW/YaMU7afeGCTse5/aWTJZPuG1UgP0gMdDMMxnswDjOx3ibyFFOzwg66Q3DeijP5LbQO+1SFxpAylqdOd5gYssglxtbwIuqQcV6AtrKIRSSWvSSwDprwm9q6oF47RZCQd1TeLbLCvo5C9u8eW2uTRft03CypfrphnTzyiEi8pKiuEI1De8tYjBxEgyIBnKAeHKV4Fy0VtUlwSqBzntg2YFhHJuVT9rDJUa+qN4peV2tsq78jNT7j4UzY9qxp9cUcrrnGZ6V9/Lf8S3c1x/jJNDUCu0CXHgkqlu1j4arvHvh7c/lD7yS4vXRGivbhwHr9zBOt/gH/tdu4AhLsSJHsTKD4VKbJtKC24o8miJPlG/tlS0pFTft/9iXjk7TMdnQ/MgNZLgY9VF7L+RB3rHfSOGUi2UaWrsLAk2nUMVDONIl+MqWmubtnwydWuTB0zv6/0TcXHAoorQbYEKLbcxuEdWLHXGwnxVo4JdXdqPZe48D/o0h4YAQ=="}],"container":null,"stop_reason":null,"stop_sequence":null,"stop_details":null,"usage":{"input_tokens":4,"cache_creation_input_tokens":4911,"cache_read_input_tokens":20613,"cache_creation":{"ephemeral_5m_input_tokens":4911,"ephemeral_1h_input_tokens":0},"output_tokens":9,"service_tier":"standard","inference_geo":"global","speed":"standard"},"input_transformations":[],"diagnostics":{"cache_miss_reason":{"type":"messages_changed","cache_missed_input_tokens":4834}},"context_management":null},"parent_tool_use_id":"toolu_0167io1Y9jPZHdt16w6e2dkQ","agent_id":"a393aa129621de155","session_id":"97fc691b-9334-4601-8c3d-83e60e451405","uuid":"e5231816-1f5b-43af-a305-831d2a8b804e","timestamp":"2026-10-23T08:35:34.828Z","request_id":"req_011CgJrzXdwpDgZ7sQ2jJvHg","subagent_type":"general-purpose","task_description":"Reply with ONE"}"##;
    const R_CHILD_TWO: &str = r##"{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_011CgJrzY2WMQQyaKAUaHgci","type":"message","role":"assistant","content":[{"type":"text","text":"TWO"}],"container":null,"stop_reason":null,"stop_sequence":null,"stop_details":null,"usage":{"input_tokens":4,"cache_creation_input_tokens":4911,"cache_read_input_tokens":20613,"cache_creation":{"ephemeral_5m_input_tokens":4911,"ephemeral_1h_input_tokens":0},"output_tokens":9,"service_tier":"standard","inference_geo":"global","speed":"standard"},"input_transformations":[],"diagnostics":{"cache_miss_reason":{"type":"messages_changed","cache_missed_input_tokens":4834}},"context_management":null},"parent_tool_use_id":"toolu_0167io1Y9jPZHdt16w6e2dkQ","agent_id":"a393aa129621de155","session_id":"97fc691b-9334-4601-8c3d-83e60e451405","uuid":"f1fe8ff7-3537-44df-a21d-1322147d9db9","timestamp":"2026-10-23T08:35:34.830Z","request_id":"req_011CgJrzXdwpDgZ7sQ2jJvHg","subagent_type":"general-purpose","task_description":"Reply with ONE"}"##;
    const R_DONE_TWO: &str = r##"{"type":"system","subtype":"task_notification","task_id":"a393aa129621de155","run_id":"0mvkpt37k-c69743af","tool_use_id":"toolu_0176QKYiQvXCpGikuLVDdohv","status":"completed","output_file":"/private/tmp/claude-501/-private-tmp-claude-501--Users-swaraagsistla-Documents-ComputerScience-PersonalProjects-Nightloom-nightshift-code-6fe7c7ab-c9b8-4d4c-8cca-4edc5844dcf9-scratchpad-406/97fc691b-9334-4601-8c3d-83e60e451405/tasks/a393aa129621de155.output","summary":"TWO","usage":{"total_tokens":25764,"tool_uses":0,"duration_ms":1235},"uuid":"75fb5141-1bc7-4a0c-8921-b83072f8e484","session_id":"97fc691b-9334-4601-8c3d-83e60e451405"}"##;

    fn statuses(events: &[TurnEvent]) -> Vec<(String, String, String)> {
        events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::SubagentStatus {
                    tool_use_id,
                    status,
                    description,
                    ..
                } => Some((tool_use_id.clone(), status.clone(), description.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_resume_by_sendmessage_revives_the_original_row_and_opens_no_other() {
        const ORIGIN: &str = "toolu_0167io1Y9jPZHdt16w6e2dkQ";
        let mut t = Translator::new();
        let mut per_line = Vec::new();
        for line in [
            R_SPAWN,
            R_STARTED,
            R_DONE_ONE,
            R_SENDMESSAGE,
            R_RESUMED,
            R_CHILD_THINKING,
            R_CHILD_TWO,
            R_DONE_TWO,
        ] {
            per_line.push(statuses(&t.push(line)));
        }
        // Every status names the spawning call; the SendMessage call
        // (`toolu_0176…`) is never a row.
        let all: Vec<_> = per_line.iter().flatten().collect();
        assert!(!all.is_empty());
        assert!(all.iter().all(|(id, _, _)| id == ORIGIN), "{all:?}");
        assert!(all.iter().all(|(_, _, d)| d == "Reply with ONE"));
        // Done after the first run, running again at the resume, done at
        // its end.
        assert_eq!(per_line[2].last().unwrap().1, "completed");
        assert_eq!(
            per_line[4],
            vec![(
                ORIGIN.to_string(),
                "running".to_string(),
                "Reply with ONE".to_string()
            )]
        );
        assert_eq!(per_line[7].last().unwrap().1, "completed");
        let outcome = t.finish();
        assert!(outcome.limit.is_none());
    }

    /// Item 1119: the resume in a later turn's process, which never saw the
    /// spawn (PoC 6, 2026-12-01): the spawning call's row runs under its
    /// own name and is closed by the resume's notification; the SendMessage
    /// call is never a row. Before, the child's lines revived the spawning
    /// row nameless and the end went to a second row, so the turn's end
    /// read "Session cut — 1 agent was stopped: a subagent".
    #[test]
    fn a_resume_in_a_later_process_closes_the_spawning_row() {
        const ORIGIN: &str = "toolu_0167io1Y9jPZHdt16w6e2dkQ";
        let mut t = Translator::new();
        let mut all = Vec::new();
        for line in [
            R_SENDMESSAGE,
            R_RESUMED,
            R_CHILD_THINKING,
            R_CHILD_TWO,
            R_DONE_TWO,
        ] {
            all.extend(statuses(&t.push(line)));
        }
        assert!(!all.is_empty());
        assert!(all.iter().all(|(id, _, _)| id == ORIGIN), "{all:?}");
        assert!(all.iter().all(|(_, _, d)| d == "Reply with ONE"), "{all:?}");
        assert_eq!(all.first().unwrap().1, "running");
        assert_eq!(all.last().unwrap().1, "completed");
    }

    /// Item 1119: the child's line before the resume's `task_started`.
    #[test]
    fn a_resume_whose_child_spoke_first_still_names_and_closes_the_spawning_row() {
        const ORIGIN: &str = "toolu_0167io1Y9jPZHdt16w6e2dkQ";
        let mut t = Translator::new();
        let mut all = Vec::new();
        for line in [R_SENDMESSAGE, R_CHILD_TWO, R_RESUMED, R_DONE_TWO] {
            all.extend(statuses(&t.push(line)));
        }
        assert!(all.iter().all(|(id, _, _)| id == ORIGIN), "{all:?}");
        assert_eq!(all.last().unwrap().1, "completed");
        assert_eq!(all.last().unwrap().2, "Reply with ONE");
    }

    /// Item 1119: a resume that ended before its child spoke opens no row.
    #[test]
    fn a_resume_that_ends_unplaced_opens_no_row() {
        let mut t = Translator::new();
        let mut all = Vec::new();
        for line in [R_SENDMESSAGE, R_RESUMED, R_DONE_TWO] {
            all.extend(statuses(&t.push(line)));
        }
        assert!(all.is_empty(), "{all:?}");
    }

    #[test]
    fn a_resume_notified_only_by_its_call_id_still_finds_the_original() {
        let mut t = Translator::new();
        t.push(R_STARTED);
        t.push(R_RESUMED);
        // A progress line naming only the SendMessage call (no task_id).
        let ev = t.push(r#"{"type":"system","subtype":"task_progress","tool_use_id":"toolu_0176QKYiQvXCpGikuLVDdohv","usage":{"total_tokens":10,"tool_uses":1,"duration_ms":5}}"#);
        assert_eq!(statuses(&ev)[0].0, "toolu_0167io1Y9jPZHdt16w6e2dkQ");
    }

    /// Item 633: a foreground Bash task (as measured on 2.1.322) is handed
    /// to the read loop's tail with its task id; a backgrounded one and an
    /// agent are not; its `task_notification` ends it; the session is the
    /// init line's.
    #[test]
    fn foreground_bash_tasks_are_handed_to_the_tail() {
        let mut t = Translator::default();
        t.push(r#"{"type":"system","subtype":"init","cwd":"/tmp/x","session_id":"20ed5f14-9880","tools":[],"mcp_servers":[],"model":"m","permissionMode":"default"}"#);
        assert_eq!(t.session_id(), Some("20ed5f14-9880"));
        let ev = t.push(r#"{"type":"system","subtype":"task_started","task_id":"bi4s82vn0","tool_use_id":"toolu_FG","description":"ticks","is_backgrounded":false,"task_type":"local_bash","session_id":"20ed5f14-9880"}"#);
        assert!(ev.is_empty());
        t.push(r#"{"type":"system","subtype":"task_started","task_id":"bbg","tool_use_id":"toolu_BG","description":"bg","is_backgrounded":true,"task_type":"local_bash"}"#);
        t.push(r#"{"type":"system","subtype":"task_started","task_id":"a1","tool_use_id":"toolu_AG","description":"agent","subagent_type":"general-purpose","is_backgrounded":false,"task_type":"local_agent"}"#);
        let (started, ended) = t.take_bash();
        assert_eq!(
            started,
            vec![("toolu_FG".to_string(), "bi4s82vn0".to_string())]
        );
        assert!(ended.is_empty());
        t.push(r#"{"type":"system","subtype":"task_notification","task_id":"bi4s82vn0","tool_use_id":"toolu_FG","status":"completed","output_file":"","summary":"ticks"}"#);
        let (started, ended) = t.take_bash();
        assert!(started.is_empty());
        assert_eq!(ended, vec!["toolu_FG".to_string()]);
        // The event's wire shape.
        let json = serde_json::to_string(&TurnEvent::ToolOutput {
            tool_use_id: "toolu_FG".into(),
            lines: vec!["tick 3".into()],
        })
        .unwrap();
        assert_eq!(
            json,
            r#"{"type":"tool_output","tool_use_id":"toolu_FG","lines":["tick 3"]}"#
        );
    }

    /// Item 723: a round the CLI fetched without streaming — its streamed
    /// request failed and it retried — arrives as one `assistant` line with
    /// no `stream_event` before it (his chat 8e2f20a1, 2026-11-15: "ok",
    /// never drawn). Its text is the reply's only copy and is emitted.
    #[test]
    fn a_round_that_came_whole_is_drawn_from_its_line() {
        const WHOLE: &str = r#"{"type":"assistant","message":{"id":"msg_011Ch6E5","model":"claude-fable-5-2","role":"assistant","content":[{"type":"text","text":"ok"}]},"parent_tool_use_id":null,"session_id":"s"}"#;
        const DONE: &str = r#"{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"ok","session_id":"s","usage":{"input_tokens":3,"output_tokens":4}}"#;
        let (events, outcome) = drive(&[INIT, WHOLE, DONE]);
        let text: String = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "ok");
        assert_eq!(outcome.stream_events, 0);
        assert_eq!(outcome.whole_rounds, 1);
    }

    /// Item 723: a streamed round's line repeats what its deltas drew, and
    /// stays dropped — by its `message_start` id, and with no ids at all by
    /// the deltas that came before it.
    #[test]
    fn a_streamed_rounds_line_is_still_dropped() {
        const START: &str = r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"msg_s","usage":{"input_tokens":3,"output_tokens":1}}}}"#;
        const LINE: &str = r#"{"type":"assistant","message":{"id":"msg_s","model":"m","role":"assistant","content":[{"type":"text","text":"hello"}]},"parent_tool_use_id":null}"#;
        let count = |events: &[TurnEvent]| {
            events
                .iter()
                .filter(|e| matches!(e, TurnEvent::TextDelta { .. }))
                .count()
        };
        let (events, outcome) = drive(&[INIT, START, TEXT, LINE, MSG_DELTA, RESULT]);
        assert_eq!(count(&events), 1);
        assert_eq!(outcome.whole_rounds, 0);
        let (events, outcome) = drive(&[INIT, TEXT, ASSISTANT_TEXT, MSG_DELTA, RESULT]);
        assert_eq!(count(&events), 1);
        assert_eq!(outcome.whole_rounds, 0);
    }

    /// Item 723: a streamed round, a tool call, then a round that came
    /// whole: the second is drawn, as a paragraph after the first.
    #[test]
    fn a_whole_round_after_a_streamed_one_is_drawn() {
        const START: &str = r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"msg_1","usage":{"input_tokens":3,"output_tokens":1}}}}"#;
        const LINE1: &str = r#"{"type":"assistant","message":{"id":"msg_1","model":"m","role":"assistant","content":[{"type":"text","text":"hello"}]},"parent_tool_use_id":null}"#;
        const CALL: &str = r#"{"type":"assistant","message":{"id":"msg_1","model":"m","role":"assistant","content":[{"type":"tool_use","id":"toolu_012V","name":"Read","input":{}}]},"parent_tool_use_id":null}"#;
        const LINE2: &str = r#"{"type":"assistant","message":{"id":"msg_2","model":"m","role":"assistant","content":[{"type":"text","text":"done"}]},"parent_tool_use_id":null}"#;
        let (events, outcome) = drive(&[
            INIT,
            START,
            TEXT,
            LINE1,
            CALL,
            MSG_DELTA,
            TOOL_RESULT_ERR,
            LINE2,
            RESULT,
        ]);
        let text: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, ["hello", "done"]);
        assert_eq!(outcome.whole_rounds, 1);
    }

    /// Item 723: the CLI's own sentences on a whole line — an API error,
    /// the limit — stay notices, never drawn as the reply.
    #[test]
    fn an_api_error_line_is_not_drawn_as_a_whole_round() {
        const ERR: &str = r#"{"type":"assistant","message":{"id":"e1","model":"<synthetic>","role":"assistant","content":[{"type":"text","text":"API Error: 500 boom"}]},"parent_tool_use_id":null,"isApiErrorMessage":true}"#;
        const LIMIT: &str = r#"{"type":"assistant","message":{"id":"e2","model":"m","role":"assistant","content":[{"type":"text","text":"You've hit your session limit"}]},"parent_tool_use_id":null}"#;
        let (events, outcome) = drive(&[INIT, ERR, LIMIT]);
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, TurnEvent::TextDelta { .. })),
            "{events:?}"
        );
        assert_eq!(outcome.whole_rounds, 0);
        assert!(outcome.api_error.is_some());
    }
}
