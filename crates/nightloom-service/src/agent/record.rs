//! Writing an agent's turn into a session log.
//!
//! An agent that owns its own loop owns its own history, so this log is a
//! **record** and never the thing replayed: `--resume` is what continues the
//! conversation, and the handle for it is written down as a
//! [`SessionEvent::AgentSession`]. That could argue for recording nothing at
//! all, and it is the wrong answer for a windowed shell — the sidebar, the
//! search, the transcript you reopen tomorrow are every one of them a
//! projection of this log, and a chat that appears in none of them is a chat
//! the app forgot the moment it scrolled off.
//!
//! So it is written, and written in the *same* shape a provider turn is,
//! which buys the property worth having: switching the rail back to a
//! provider mid-conversation replays what the agent did as ordinary history.
//! That only holds if the log is valid on the wire, and the one way it could
//! fail to be is the one `orphan_marker` already exists for — a `tool_use`
//! whose `tool_result` never arrived, which every provider 400s. The agent is
//! another process and can die mid-round, so pairing is *guaranteed here*
//! rather than assumed: [`Recorder::finish`] supplies a result for any call
//! still open, and says in the result that it is doing so.
//!
//! [`SessionEvent::AgentSession`]: nightloom_core::SessionEvent

use chrono::{DateTime, Utc};
use nightloom_core::{CacheKey, CacheTtl, ContentBlock, Role, Session, Usage};

use crate::TurnEvent;

/// What this engine's cache writes live for when the usage does not say.
///
/// Measured, not configured: one `claude -p` turn on 2.1.263 (2026-09-15)
/// reported `cache_creation: {ephemeral_1h_input_tokens: 7619,
/// ephemeral_5m_input_tokens: 0}`, and every turn since has said the same.
/// The CLI owns the request and the `ttl` in it, so this is a fact about
/// the CLI at that version and nothing here can change it; a turn whose
/// usage names a lifetime is believed over this constant
/// ([`Usage::cache_ttl`]).
pub const CLAUDE_CODE_CACHE_TTL: CacheTtl = CacheTtl::OneHour;

/// How much of one tool result is kept.
///
/// The agent has already shaped its own output — this is the backstop under
/// that, on `RESULT_LIMIT`'s argument and at the same size: what arrives is
/// whatever another process decided to return, and a log is not the place to
/// find out it decided on forty megabytes.
const RECORD_LIMIT: usize = 64 * 1024;

/// How much replayed conversation an ephemeral turn carries, in characters
/// of transcript, keeping the most recent. An ephemeral chat is short by
/// its nature — "I open it up, I do the thing, I close it" — and this is a
/// backstop under that, not a budget anyone should reach.
const CARRY_LIMIT: usize = 200 * 1024;

/// The prompt for one turn of an ephemeral chat on this engine: the
/// conversation so far, rendered back in front of the new message.
///
/// The recorder's inverse, and the reason it exists is a measurement: a
/// session run with `--no-session-persistence` cannot be `--resume`d
/// (2.1.263 answers "No conversation found"), and this module continues a
/// conversation *only* by resume. So a second turn would begin with a model
/// that had never seen the first. The log is in memory anyway — the
/// recorder wrote it there — and this renders what it holds as the chat's
/// earlier turns: what was said, by whom, in order, with the tool results
/// left out for the reason every other reader of a log leaves them out. It
/// is not a resume — the CLI's own tool calls are gone with the session,
/// and the prompt cache starts over each turn — and the block says so to
/// the model rather than pretending.
///
/// The turn just being sent is `text`; `session` holds everything before
/// it, so a caller renders this *before* recording the new user message.
/// With nothing before it (the first turn) the text goes out untouched.
pub fn carry_transcript(session: &Session, text: &str) -> String {
    carry_messages(&session.messages(), text)
}

/// [`carry_transcript`] over a list of messages rather than a whole log:
/// a council's seats (nightshift backlog 167) carry the log *without* the
/// message just recorded, since the seat's own prompt already holds it.
pub fn carry_messages(messages: &[nightloom_core::Message], text: &str) -> String {
    let mut earlier = String::new();
    let mut say = |who: &str, said: &str| {
        earlier.push_str(who);
        earlier.push_str(": ");
        earlier.push_str(said.trim());
        earlier.push_str("\n\n");
    };
    for m in messages {
        // A subagent's narrative is the window's (backlog 244): its steps
        // never reach the parent in the CLI, so they are not carried
        // either. What the parent did get — the Agent tool's result, the
        // child's report — is, as the one tool result a carry keeps.
        let said: String = m
            .content
            .iter()
            .filter_map(|b| match b {
                ContentBlock::Text { text } if !b.is_subagent_narrative() => Some(text.as_str()),
                _ => None,
            })
            .collect();
        if !said.trim().is_empty() {
            let who = match m.role {
                Role::User => "user",
                Role::Assistant => "assistant",
            };
            say(who, &said);
        }
        for b in &m.content {
            if let ContentBlock::ToolResult { name, content, .. } = b
                && is_subagent_tool(name)
                && !content.trim().is_empty()
            {
                say("subagent report", content);
            }
        }
    }
    if earlier.is_empty() {
        return text.to_string();
    }
    let mut cut_note = "";
    if earlier.len() > CARRY_LIMIT {
        let mut from = earlier.len() - CARRY_LIMIT;
        while !earlier.is_char_boundary(from) {
            from += 1;
        }
        earlier = earlier[from..].to_string();
        cut_note = " The earliest turns were cut to fit.";
    }
    format!(
        "<earlier-turns>\n\
         This chat is ephemeral: nothing about it is kept, by Nightloom or by you, so its \
         earlier turns are replayed here rather than resumed. Tool results from those turns \
         are not included, except a subagent's report.{cut_note} Continue the conversation from the last message.\n\n\
         {}\
         </earlier-turns>\n\n{text}",
        earlier.trim_end_matches('\n').to_string() + "\n"
    )
}

/// The Claude Code CLI's subagent tool: `Agent`, and `Task`, its older name.
fn is_subagent_tool(name: &str) -> bool {
    matches!(name, "Agent" | "Task")
}

/// Feed it the [`TurnEvent`]s of an agent turn; it writes the session log.
///
/// The two dialects differ in one structural way. Nightloom records an
/// assistant message and *then* the results of the calls in it, as separate
/// events; the agent streams text, then calls, then results, with no marker
/// between one round and the next. So a result is what closes a round: the
/// blocks accumulated so far become an `AssistantMessage`, and the results
/// follow it.
pub struct Recorder<'a> {
    session: &'a mut Session,
    model: String,
    /// Blocks of the round being assembled, in stream order — which is the
    /// order they must be replayed in, thinking before the call it led to.
    blocks: Vec<ContentBlock>,
    /// Text and thinking accumulate as deltas and become one block each.
    text: String,
    thinking: String,
    /// Calls opened this round and not yet answered.
    open: Vec<(String, String)>,
    /// Summed since the last assistant message, and written onto the one
    /// that closes the round it belongs to.
    usage: Usage,
    /// When the round being assembled was sent, as near as this side of the
    /// pipe can know it (nightshift backlog 063). The turn's first request
    /// goes out when the CLI is spawned, which is when this recorder is
    /// built; every later round is sent after the last tool result of the
    /// round before it, so the time that result arrived is the tightest
    /// lower bound the stream gives. A lower bound, never an upper one: the
    /// timer built on it may run short, and short is the direction that
    /// never claims a cache the API has already dropped.
    sent_at: DateTime<Utc>,
    /// Whether anything at all was recorded, so an empty turn writes no
    /// empty assistant message.
    wrote: bool,
    /// Each subagent's narrative so far, by the id of the call that
    /// spawned it, in the order the subagents first spoke (2026-09-16,
    /// nightshift backlog 075). Written out as one [`subagent_block`] per
    /// parent when the round's assistant message closes — see
    /// [`Recorder::flush_subagents`] for why then.
    subagents: Vec<(String, String)>,
    /// The settings the turn was spawned with that a change to would lose
    /// its cache (nightshift backlog 408), written on every assistant
    /// message it records. `None` until the turn sets it.
    cache_key: Option<CacheKey>,
    /// Item 766: the secrets kept out of every block written.
    scrub: crate::secret::Scrub,
    /// What a reply's cache lives for when its usage does not say: this
    /// engine's measured hour, unless another engine records through here
    /// (item 1120: Codex's cache is not Nightloom's to time, so `None`).
    default_ttl: Option<CacheTtl>,
    /// Item 1153: the folder and chat a message taken mid-turn is
    /// snapshotted for, so a rewind to it can put its files back.
    snap: Option<(std::path::PathBuf, String)>,
}

/// The cache-relevant settings of a Claude Code spawn (nightshift backlog
/// 408): what [`CacheKey`] keeps, read off the spec the turn runs with.
/// Tools count as on unless the CLI gets the empty set — the read-only list
/// of an Incognito or Chat turn is still tools, and the window's switch is
/// what the comparison reads.
pub fn cache_key(spec: &super::AgentSpec) -> CacheKey {
    let mode = spec.ask.as_ref().map(|a| a.mode);
    CacheKey {
        engine: "claude-code".into(),
        model: spec.model.clone(),
        tools: spec.tools.as_ref().is_none_or(|t| !t.is_empty()),
        safe_mode: spec.safe_mode,
        ask: matches!(mode, Some(super::AskMode::Ask | super::AskMode::Plan)),
        plan: mode == Some(super::AskMode::Plan),
        tools_switch: None,
        thinking: None,
        // Item 1226: Claude in Chrome now changes the CLI's system block.
        browser: Some(spec.browser),
    }
}

impl<'a> Recorder<'a> {
    /// Build this immediately before spawning the turn: construction is
    /// what stamps the first request's start.
    pub fn new(session: &'a mut Session, model: impl Into<String>) -> Self {
        Self {
            session,
            model: model.into(),
            blocks: Vec::new(),
            text: String::new(),
            thinking: String::new(),
            open: Vec::new(),
            usage: Usage::default(),
            sent_at: Utc::now(),
            wrote: false,
            subagents: Vec::new(),
            cache_key: None,
            scrub: crate::secret::Scrub::default(),
            default_ttl: Some(CLAUDE_CODE_CACHE_TTL),
            snap: None,
        }
    }

    /// Item 1153: snapshot `workspace` for `chat` whenever his message is
    /// taken mid-turn, as a turn's own start is.
    pub fn snapshot_messages(&mut self, workspace: std::path::PathBuf, chat: impl Into<String>) {
        self.snap = Some((workspace, chat.into()));
    }

    /// The cache lifetime recorded when a reply's usage names none (item
    /// 1120). `None` for an engine whose cache this build cannot time: the
    /// Codex engine records through this recorder and must not claim Claude
    /// Code's measured hour.
    pub fn default_cache_ttl(&mut self, ttl: Option<CacheTtl>) {
        self.default_ttl = ttl;
    }

    /// The secrets to keep out of the log (item 766): every block this
    /// recorder writes is scrubbed of them — the whole text, not the
    /// deltas, so a value split across two deltas is caught.
    pub fn scrub_with(&mut self, scrub: crate::secret::Scrub) {
        self.scrub = scrub;
    }

    /// The settings the turn was spawned with (nightshift backlog 408),
    /// read off its spec by [`cache_key`].
    pub fn key_cache_from(&mut self, spec: &super::AgentSpec) {
        self.cache_key = Some(cache_key(spec));
    }

    /// The model the CLI resolved to, once its `init` line has named it.
    ///
    /// Later than construction because an alias (`sonnet`) is all a shell has
    /// to offer until the agent answers with the id, and a log that records
    /// the alias is one whose cost and context figures cannot be looked up.
    pub fn set_model(&mut self, model: impl Into<String>) {
        let model = model.into();
        if !model.is_empty() {
            self.model = model;
        }
    }

    pub fn push(&mut self, event: &TurnEvent) {
        match event {
            TurnEvent::TextDelta { text } => self.text.push_str(text),
            TurnEvent::ThinkingDelta { text } => self.thinking.push_str(text),
            // Item 1091: a message reached the model mid-turn; what it says
            // next is a block of its own, not more of the text before.
            TurnEvent::TextBoundary => self.flush_prose(),
            TurnEvent::RedactedThinking => {
                self.flush_prose();
                // Kept for the transcript's sake and deliberately empty: the
                // payload is the agent's to replay into its own session, and
                // an adapter here may only replay a token it issued itself.
                self.blocks.push(ContentBlock::RedactedThinking {
                    data: String::new(),
                });
            }
            TurnEvent::ToolCall { id, name, input } => {
                self.flush_prose();
                self.open.push((id.clone(), name.clone()));
                self.blocks.push(ContentBlock::ToolUse {
                    id: id.clone(),
                    name: name.clone(),
                    input: input.clone(),
                    signature: None,
                });
            }
            TurnEvent::ToolResult {
                tool_use_id,
                name,
                content,
                is_error,
            } => {
                // A result for a call this turn never opened is not this
                // turn's to record (the whole-project review of
                // 2026-09-16, F1): it is the refusal of a call a Stop left
                // pending, delivered by the next turn's process as its
                // first line (measured, `m084-9-deny-stale.jsonl`), and
                // the turn that was stopped already closed that call with
                // the orphan marker. A second result for one id is a log
                // no provider accepts on replay.
                if !self.open.iter().any(|(id, _)| id == tool_use_id) {
                    return;
                }
                // The first result of a round is what says the assistant
                // message before it is complete.
                self.flush_assistant(Some("tool_use"));
                self.open.retain(|(id, _)| id != tool_use_id);
                self.session
                    .record_tool_result(&self.scrub.block(ContentBlock::ToolResult {
                        tool_use_id: tool_use_id.clone(),
                        name: name.clone(),
                        content: clip(content),
                        is_error: *is_error,
                    }));
                self.wrote = true;
                // The next round cannot have been sent before this result
                // was in; the last result of the round is the bound kept.
                self.sent_at = Utc::now();
            }
            // His message, taken mid-turn (backlog 328): the round so far
            // closes, his words follow it, and the next round answers
            // them — the order the model saw.
            TurnEvent::MessageDelivered {
                text,
                images,
                documents,
                ..
            } => {
                let reason = if self.open.is_empty() {
                    Some("end_turn")
                } else {
                    Some("tool_use")
                };
                self.flush_assistant(reason);
                self.session.record_user_with_attachments(
                    text.clone(),
                    images.clone(),
                    documents.clone(),
                );
                if let Some((ws, chat)) = &self.snap {
                    let index = self.session.events().len().saturating_sub(1);
                    crate::turn_snapshot::snapshot_mid(ws.clone(), chat.clone(), index);
                }
                self.wrote = true;
                self.sent_at = Utc::now();
            }
            TurnEvent::Usage { usage } => self.usage = fold_round(self.usage, *usage),
            // Item 903: the CLI names the model it runs on at the turn's
            // start; every round from here is that model's. Before this,
            // only the finished turn learned it, so a pick's mid-turn
            // rounds were logged under the previous reply's model (his
            // Fable 5.2 turn, 2026-11-23, logged as Opus 5.5).
            TurnEvent::AgentInit { model: Some(m), .. } => self.set_model(m.clone()),
            TurnEvent::Subagent {
                parent_tool_use_id,
                event,
            } => self.push_subagent(parent_tool_use_id, event),
            // Nothing else an agent emits reaches the log: a denial and a
            // round limit are the engine's own vocabulary, and a compaction
            // is the agent's business inside its own history.
            _ => {}
        }
    }

    /// A subagent's event goes into its narrative, not into the round's
    /// blocks (backlog 075). Its calls used to be recorded as the main
    /// thread's `tool_use` blocks under a `sub:` name — which named no
    /// parent and, carrying a colon, was a name no provider accepts on
    /// replay. Now the child's turn is kept as prose against the parent's
    /// id: each call one line, its result's first line under it, its
    /// words as they are. A log reader that knows the marker
    /// ([`SUBAGENT_OPEN`]) nests it under the parent's row; ~~a provider
    /// replaying the log sees assistant text, which is valid~~ (struck
    /// 2026-09-27, backlog 244: that text was the child's whole step list
    /// reaching the parent model) — the projection and the carry now leave
    /// it out, and the parent gets the Agent result, as in the CLI.
    fn push_subagent(&mut self, parent: &str, event: &TurnEvent) {
        let line = match event {
            TurnEvent::TextDelta { text } => text.clone(),
            // Empty on Haiku (2.1.263 sends the block with no text); a
            // model that forwards its thinking gets a row per thought.
            TurnEvent::ThinkingDelta { text } if text.trim().is_empty() => return,
            TurnEvent::ThinkingDelta { text } => format!("✦ {}", first_line(text)),
            TurnEvent::RedactedThinking => "✦ (thinking withheld)".to_string(),
            TurnEvent::ToolCall { name, input, .. } => {
                format!("▸ {name} {}", first_line(&compact_input(input)))
            }
            TurnEvent::ToolResult {
                content, is_error, ..
            } => format!(
                "  ↳ {}{}",
                if *is_error { "error: " } else { "" },
                first_line(content)
            ),
            // A nested subagent's events arrive wrapped again, under its
            // own parent; anything else a child emits has no place here.
            _ => return,
        };
        let entry = match self.subagents.iter_mut().find(|(id, _)| id == parent) {
            Some(entry) => entry,
            None => {
                self.subagents.push((parent.to_string(), String::new()));
                self.subagents.last_mut().expect("just pushed")
            }
        };
        if !entry.1.is_empty() && !entry.1.ends_with('\n') {
            entry.1.push('\n');
        }
        entry.1.push_str(&line);
    }

    /// Every subagent narrative so far becomes a marked text block. Called
    /// as the round's assistant message closes, which is the one moment
    /// that works for both kinds of subagent: a foreground one has spoken
    /// before its parent's result arrives, so its block lands in the
    /// message holding the parent's call; a background one speaks after
    /// that result (the parent's result is "Async agent launched…" at
    /// once; measured `m075-1-forward.jsonl`) and its block lands in a
    /// later message of the same turn, still tagged with the parent's id.
    fn flush_subagents(&mut self) {
        for (parent, narrative) in std::mem::take(&mut self.subagents) {
            if narrative.trim().is_empty() {
                continue;
            }
            self.blocks.push(ContentBlock::Text {
                text: subagent_block(&parent, &clip(&narrative)),
            });
        }
    }

    /// A block of the caller's own, after whatever prose has streamed so
    /// far (nightshift backlog 149, 2026-09-17): the council's seat blocks
    /// and its record, appended to the chair's message before `finish` so
    /// they are blocks of that message and not text merged into its reply.
    /// The prose is closed first, so the order in the log is the order of
    /// events.
    pub fn push_block(&mut self, block: ContentBlock) {
        self.flush_prose();
        self.blocks.push(block);
    }

    /// A compaction the engine made in the middle of this reply (item 1121
    /// wave 2, review finding 10): what streamed before it closes as its own
    /// message (its usage is the context before the compaction), then the
    /// `Compaction` line — so the reply after it, with its usage, follows the
    /// line, and the context dial reads the reply rather than nothing.
    pub fn compaction(&mut self, summary: &str) {
        self.flush_assistant(None);
        self.session.record_compaction(summary);
        self.wrote = true;
    }

    /// Whether the turn has said anything yet — written, or still being
    /// assembled (text, thinking, a call). Item 1318: an engine whose
    /// stream ends early tells "cut off mid-reply" from "no reply" by it.
    pub fn said_anything(&self) -> bool {
        self.wrote
            || !self.text.is_empty()
            || !self.thinking.is_empty()
            || !self.blocks.is_empty()
            || !self.open.is_empty()
    }

    /// Close the turn: the final assistant message, plus a result for any
    /// call left open.
    ///
    /// Returns whether anything was recorded, so a caller can tell a turn
    /// that failed before it said anything from one that merely said little.
    pub fn finish(mut self, stop_reason: Option<&str>) -> bool {
        self.flush_prose();
        let orphans: Vec<(String, String)> = std::mem::take(&mut self.open);
        // Item 1320: a reply cut off (or failed) with a call still open
        // keeps why it ended — the footer reads this message's stop reason,
        // and `tool_use` here lost the "cut off · <why>" note on every
        // engine. The supplied results below still pair every call.
        let says_why =
            stop_reason.is_some_and(|r| r.starts_with("cut off: ") || r.starts_with("error: "));
        let reason = if orphans.is_empty() || says_why {
            stop_reason
        } else {
            Some("tool_use")
        };
        self.flush_assistant(reason);
        for (id, name) in orphans {
            self.session.record_tool_result(&ContentBlock::ToolResult {
                tool_use_id: id,
                name,
                content: ORPHAN.to_string(),
                is_error: true,
            });
            self.wrote = true;
        }
        self.wrote
    }

    /// Accumulated deltas become blocks, in the order they streamed.
    fn flush_prose(&mut self) {
        if !self.thinking.is_empty() {
            self.blocks.push(ContentBlock::Thinking {
                text: std::mem::take(&mut self.thinking),
                // Unsigned, which needs no rule of its own: an adapter
                // replays only a signature it issued, so this renders in the
                // transcript and can never be forged onto a wire.
                signature: None,
            });
        }
        if !self.text.is_empty() {
            self.blocks.push(ContentBlock::Text {
                text: std::mem::take(&mut self.text),
            });
        }
    }

    /// Write the round's assistant message, if it has anything in it.
    fn flush_assistant(&mut self, stop_reason: Option<&str>) {
        self.flush_prose();
        self.flush_subagents();
        if self.blocks.is_empty() {
            return;
        }
        let blocks: Vec<ContentBlock> = std::mem::take(&mut self.blocks)
            .into_iter()
            .map(|b| self.scrub.block(b))
            .collect();
        self.session.record_assistant_keyed(
            self.model.clone(),
            blocks,
            stop_reason.map(String::from),
            std::mem::take(&mut self.usage),
            None,
            self.sent_at,
            self.default_ttl,
            self.cache_key.clone(),
        );
        self.wrote = true;
    }
}

/// Folds a call's usage into the round not yet flushed. Usually there is one
/// call per record, but a round whose results never reach this recorder
/// leaves two or three calls to one record — and each call's input is the
/// whole context, the older call's included, so adding them read 577k on a
/// chat holding 196k (item 562, measured). The input side is the newest
/// call's; what was produced or written adds up.
fn fold_round(acc: Usage, next: Usage) -> Usage {
    let sum = |a: Option<u64>, b: Option<u64>| match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    };
    Usage {
        input_tokens: next.input_tokens,
        cache_read_tokens: next.cache_read_tokens,
        output_tokens: acc.output_tokens + next.output_tokens,
        reasoning_tokens: sum(acc.reasoning_tokens, next.reasoning_tokens),
        cache_write_tokens: sum(acc.cache_write_tokens, next.cache_write_tokens),
        cache_write_5m_tokens: sum(acc.cache_write_5m_tokens, next.cache_write_5m_tokens),
        cache_write_1h_tokens: sum(acc.cache_write_1h_tokens, next.cache_write_1h_tokens),
    }
}

/// The marker a subagent's narrative is recorded under, as a text block:
/// `<subagent parent="<tool_use_id>">\n…\n</subagent>` (backlog 075). A
/// renderer that knows it nests the block under the parent's call; one
/// that does not shows a readable transcript with the parent named.
pub const SUBAGENT_OPEN: &str = nightloom_core::SUBAGENT_OPEN;
pub const SUBAGENT_CLOSE: &str = "</subagent>";

/// One subagent's narrative as the log records it.
pub fn subagent_block(parent: &str, narrative: &str) -> String {
    format!(
        "{SUBAGENT_OPEN}{parent}\">\n{}\n{SUBAGENT_CLOSE}",
        narrative.trim_end_matches('\n')
    )
}

/// The first line of a result or a thought, cut to a row's width: the
/// child's narrative is a summary, and the full content is in the CLI's
/// own session.
fn first_line(text: &str) -> String {
    const WIDTH: usize = 160;
    let line = text.lines().next().unwrap_or("").trim();
    if line.chars().count() <= WIDTH {
        return line.to_string();
    }
    let cut: String = line.chars().take(WIDTH).collect();
    format!("{cut}…")
}

/// A call's input on one line: the values of its fields, in order, the
/// way a transcript row shows them (`file_path` first when it has one).
fn compact_input(input: &serde_json::Value) -> String {
    match input {
        serde_json::Value::Object(map) => {
            let mut parts: Vec<String> = Vec::new();
            for key in [
                "file_path",
                "command",
                "pattern",
                "path",
                "prompt",
                "description",
            ] {
                if let Some(v) = map.get(key) {
                    parts.push(scalar(v));
                }
            }
            if parts.is_empty() {
                parts.extend(map.values().map(scalar));
            }
            parts.join(" · ")
        }
        other => scalar(other),
    }
}

fn scalar(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// What stands in for a result the agent never delivered.
///
/// Addressed to a model, like every other tool string here, because that is
/// who reads it if this conversation is later carried on by a provider.
const ORPHAN: &str =
    "[no result recorded: the agent ended before this call returned. Do not assume it ran.]";

/// Cut an oversized result down, saying so and naming the full size — a
/// result that stops early without saying it reads as output that ended
/// there.
fn clip(text: &str) -> String {
    if text.len() <= RECORD_LIMIT {
        return text.to_string();
    }
    let mut cut = RECORD_LIMIT;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!(
        "{}\n\n[truncated: {} bytes of output, {} kept]",
        &text[..cut],
        text.len(),
        cut
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nightloom_core::SessionEvent;
    use serde_json::json;

    fn call(id: &str) -> TurnEvent {
        TurnEvent::ToolCall {
            id: id.into(),
            name: "Read".into(),
            input: json!({"file_path": "a.txt"}),
        }
    }

    fn result(id: &str) -> TurnEvent {
        TurnEvent::ToolResult {
            tool_use_id: id.into(),
            name: "Read".into(),
            content: "contents".into(),
            is_error: false,
        }
    }

    /// Item 903: a turn on a newly picked model logs its mid-turn rounds
    /// under the model the CLI's init line names, not the seed (the
    /// previous reply's model).
    #[test]
    fn a_rounds_model_is_the_init_lines_not_the_previous_replys() {
        let mut s = Session::new();
        s.record_user("go on");
        let mut r = Recorder::new(&mut s, "claude-opus-5-5");
        r.push(&TurnEvent::AgentInit {
            session_id: None,
            model: Some("claude-fable-5-2".into()),
            version: None,
            permission_mode: None,
            tools: vec![],
            mcp_servers: vec![],
            slash_commands: vec![],
            skills: vec![],
            agents: vec![],
        });
        r.push(&call("c1"));
        r.push(&result("c1"));
        r.push(&TurnEvent::TextDelta {
            text: "done".into(),
        });
        assert!(r.finish(Some("end_turn")));
        let models: Vec<&str> = s
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::AssistantMessage { model, .. } => Some(model.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(models, ["claude-fable-5-2", "claude-fable-5-2"]);
    }

    /// The shape a tool round has to land in: assistant (thinking, text,
    /// tool_use) then the result as its own event, then the final reply.
    #[test]
    fn a_tool_round_records_as_a_provider_turn_would() {
        let mut s = Session::new();
        s.record_user("read a.txt");
        let mut r = Recorder::new(&mut s, "claude-sonnet-5");
        r.push(&TurnEvent::ThinkingDelta {
            text: "let me look".into(),
        });
        r.push(&TurnEvent::TextDelta {
            text: "Reading it.".into(),
        });
        r.push(&call("c1"));
        r.push(&result("c1"));
        r.push(&TurnEvent::TextDelta {
            text: "It says contents.".into(),
        });
        assert!(r.finish(Some("end_turn")));

        let events = s.events();
        assert!(matches!(events[1], SessionEvent::UserMessage { .. }));
        let SessionEvent::AssistantMessage { blocks, .. } = &events[2] else {
            panic!("expected an assistant message, got {:?}", events[2]);
        };
        // Stream order, thinking before the call it led to.
        assert!(matches!(blocks[0], ContentBlock::Thinking { .. }));
        assert!(matches!(blocks[1], ContentBlock::Text { .. }));
        assert!(matches!(blocks[2], ContentBlock::ToolUse { .. }));
        assert!(matches!(events[3], SessionEvent::ToolResult { .. }));
        assert!(matches!(events[4], SessionEvent::AssistantMessage { .. }));

        // And it is a valid request: every call has its result.
        assert_eq!(s.messages().len(), 4);
    }

    /// The log's conversation events by kind, for order checks (328).
    fn kinds(s: &Session) -> Vec<&'static str> {
        s.events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::UserMessage { .. } => Some("user"),
                SessionEvent::AssistantMessage { .. } => Some("assistant"),
                SessionEvent::ToolResult { .. } => Some("result"),
                _ => None,
            })
            .collect()
    }

    /// Backlog 328: his message taken mid-turn lands where the model saw
    /// it — after the round's results, before the round that answers it.
    #[test]
    fn a_message_taken_mid_turn_is_his_between_the_rounds() {
        let mut s = Session::new();
        s.record_user("run three commands");
        let mut r = Recorder::new(&mut s, "claude-haiku-5-5");
        r.push(&call("c1"));
        r.push(&result("c1"));
        r.push(&TurnEvent::MessageDelivered {
            id: "u".into(),
            text: "also echo PINEAPPLE".into(),
            after: "after Bash".into(),
            images: Vec::new(),
            documents: Vec::new(),
        });
        r.push(&TurnEvent::TextDelta {
            text: "PINEAPPLE".into(),
        });
        assert!(r.finish(Some("end_turn")));
        assert_eq!(
            kinds(&s),
            ["user", "assistant", "result", "user", "assistant"]
        );
        assert!(s.events().iter().any(
            |e| matches!(e, SessionEvent::UserMessage { text, .. } if text == "also echo PINEAPPLE")
        ));
    }

    /// Item 1091: his 1080 turn replayed through the translator — the reply
    /// ends on `</ask>`, a subagent's hand-back is handed in mid-turn, the
    /// model thinks (empty) and answers. The log holds two text blocks,
    /// not "…</ask>The researcher…" as one.
    #[test]
    fn a_message_injected_mid_turn_is_logged_as_a_new_text_block() {
        use crate::agent::translate::Translator;
        let delta = |text: &str| {
            serde_json::json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}}}).to_string()
        };
        let start_text = r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#.to_string();
        let thought = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":""}}}"#.to_string();
        let handback = r#"{"type":"user","origin":{"kind":"peer","handback":true},"message":{"role":"user","content":"Another Claude session sent a message: <agent-message>report</agent-message>"},"parent_tool_use_id":null}"#.to_string();
        let lines = [
            start_text.clone(),
            delta("Should I?\n- Yes\n- No\n</ask>"),
            handback,
            thought,
            start_text,
            delta("The researcher has reviewed it."),
        ];
        let mut s = Session::new();
        s.record_user("ask the researcher");
        let mut t = Translator::new();
        let mut r = Recorder::new(&mut s, "claude-opus-5-5");
        for line in &lines {
            for e in t.push(line) {
                r.push(&e);
            }
        }
        assert!(r.finish(Some("end_turn")));
        let texts: Vec<String> = s
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::AssistantMessage { blocks, .. } => Some(blocks),
                _ => None,
            })
            .flatten()
            .filter_map(|b| match b {
                ContentBlock::Text { text } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            [
                "Should I?\n- Yes\n- No\n</ask>",
                "\n\nThe researcher has reviewed it."
            ]
        );
    }

    /// Backlog 339: a mid-turn message with files is logged with them.
    #[test]
    fn a_mid_turn_message_with_files_is_logged_with_them() {
        let mut s = Session::new();
        s.record_user("run a command");
        let mut r = Recorder::new(&mut s, "claude-haiku-5-5");
        r.push(&call("c1"));
        r.push(&result("c1"));
        r.push(&TurnEvent::MessageDelivered {
            id: "u".into(),
            text: "see the picture".into(),
            after: "at once, stopping Bash".into(),
            images: vec![nightloom_core::ImageInput {
                media_type: "image/png".into(),
                data: "iVBORw0KGgo=".into(),
            }],
            documents: Vec::new(),
        });
        r.push(&TurnEvent::TextDelta { text: "ok".into() });
        assert!(r.finish(Some("end_turn")));
        assert!(s.events().iter().any(|e| matches!(
            e,
            SessionEvent::UserMessage { text, images, .. } if text == "see the picture" && images.len() == 1
        )));
    }

    /// And one taken after the reply closes the reply first.
    #[test]
    fn a_message_taken_after_the_reply_follows_it() {
        let mut s = Session::new();
        s.record_user("a story");
        let mut r = Recorder::new(&mut s, "claude-haiku-5-5");
        r.push(&TurnEvent::TextDelta {
            text: "Once.".into(),
        });
        r.push(&TurnEvent::MessageDelivered {
            id: "u".into(),
            text: "end with PINEAPPLE".into(),
            after: "after the reply".into(),
            images: Vec::new(),
            documents: Vec::new(),
        });
        r.push(&TurnEvent::TextDelta {
            text: "PINEAPPLE".into(),
        });
        assert!(r.finish(Some("end_turn")));
        assert_eq!(kinds(&s), ["user", "assistant", "user", "assistant"]);
    }

    #[test]
    fn a_call_the_agent_never_answered_still_gets_a_result() {
        let mut s = Session::new();
        s.record_user("go");
        let mut r = Recorder::new(&mut s, "m");
        r.push(&call("c1"));
        r.push(&call("c2"));
        r.push(&result("c1"));
        // c2 never came back — the agent died, or was killed mid-round.
        r.finish(None);

        let ids: Vec<&str> = s
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::ToolResult { tool_use_id, .. } => Some(tool_use_id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(ids, ["c1", "c2"]);
        let SessionEvent::ToolResult {
            content, is_error, ..
        } = &s.events()[4]
        else {
            panic!("expected the supplied result");
        };
        assert!(*is_error);
        assert!(content.contains("Do not assume it ran"));
    }

    /// Item 1320: a reply cut off (or failed) while a call is open keeps
    /// its "cut off: <why>" on the message holding the call; the call still
    /// gets its supplied result. A plain end with an open call stays
    /// `tool_use`.
    #[test]
    fn a_cut_during_an_open_call_keeps_why_it_ended() {
        let stop_of = |s: &Session| {
            s.events()
                .iter()
                .rev()
                .find_map(|e| match e {
                    SessionEvent::AssistantMessage { stop_reason, .. } => Some(stop_reason.clone()),
                    _ => None,
                })
                .flatten()
        };
        for reason in ["cut off: the connection dropped", "error: boom"] {
            let mut s = Session::new();
            s.record_user("go");
            let mut r = Recorder::new(&mut s, "m");
            r.push(&TurnEvent::TextDelta {
                text: "Running it.".into(),
            });
            r.push(&call("c1"));
            assert!(r.finish(Some(reason)));
            assert_eq!(stop_of(&s).as_deref(), Some(reason));
            assert!(matches!(
                s.events().last(),
                Some(SessionEvent::ToolResult { tool_use_id, is_error: true, .. }) if tool_use_id == "c1"
            ));
        }
        for reason in [None, Some("end_turn"), Some("stopped")] {
            let mut s = Session::new();
            s.record_user("go");
            let mut r = Recorder::new(&mut s, "m");
            r.push(&call("c1"));
            r.finish(reason);
            assert_eq!(stop_of(&s).as_deref(), Some("tool_use"), "{reason:?}");
        }
    }

    /// The refusal of a call a Stop left pending arrives as the first
    /// line of the next turn (review F1, 2026-09-16); the stopped turn
    /// already closed that call, so the result has no open call here and
    /// is not recorded — one result per call, whatever the stream says.
    #[test]
    fn a_result_for_a_call_this_turn_never_opened_is_dropped() {
        let mut s = Session::new();
        s.record_user("go");
        let mut r = Recorder::new(&mut s, "m");
        r.push(&TurnEvent::ToolResult {
            tool_use_id: "stale".into(),
            name: "Edit".into(),
            content: "the turn was stopped before this was approved".into(),
            is_error: true,
        });
        r.push(&call("c1"));
        r.push(&result("c1"));
        r.push(&TurnEvent::TextDelta {
            text: "done".into(),
        });
        assert!(r.finish(Some("end_turn")));

        let ids: Vec<&str> = s
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::ToolResult { tool_use_id, .. } => Some(tool_use_id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(ids, ["c1"]);
        // And nothing else of the stray result: no empty assistant
        // message was flushed ahead of the round it did not belong to.
        assert!(matches!(
            s.events()[2],
            SessionEvent::AssistantMessage { .. }
        ));
        assert!(matches!(s.events()[3], SessionEvent::ToolResult { .. }));
    }

    #[test]
    fn an_empty_turn_records_nothing() {
        let mut s = Session::new();
        s.record_user("go");
        let before = s.events().len();
        let r = Recorder::new(&mut s, "m");
        assert!(!r.finish(Some("end_turn")));
        assert_eq!(s.events().len(), before);
    }

    #[test]
    fn usage_lands_on_the_message_that_closes_each_round() {
        let mut s = Session::new();
        s.record_user("go");
        let mut r = Recorder::new(&mut s, "m");
        r.push(&TurnEvent::Usage {
            usage: Usage {
                input_tokens: 10,
                output_tokens: 1,
                ..Usage::default()
            },
        });
        r.push(&call("c1"));
        r.push(&result("c1"));
        r.push(&TurnEvent::Usage {
            usage: Usage {
                input_tokens: 20,
                output_tokens: 2,
                ..Usage::default()
            },
        });
        r.push(&TurnEvent::TextDelta {
            text: "done".into(),
        });
        r.finish(Some("end_turn"));

        let totals: Vec<u64> = s
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::AssistantMessage { usage, .. } => Some(usage.input_tokens),
                _ => None,
            })
            .collect();
        // The message that opened the tool call carries what had been
        // reported by then; the closing one carries the rest — which is what
        // makes the trailing message the live reading a gauge wants.
        assert_eq!(totals, [10, 20]);
    }

    /// Item 562: three calls before one flush read 3x the context.
    #[test]
    fn calls_folded_into_one_record_keep_the_newest_context() {
        let mut s = Session::new();
        let mut r = Recorder::new(&mut s, "m");
        for (input, out) in [(190_000u64, 5u64), (192_000, 6), (196_000, 7)] {
            r.push(&TurnEvent::Usage {
                usage: Usage {
                    input_tokens: input,
                    output_tokens: out,
                    cache_read_tokens: Some(input - 1_000),
                    cache_write_tokens: Some(1_000),
                    ..Usage::default()
                },
            });
        }
        r.push(&TurnEvent::TextDelta {
            text: "done".into(),
        });
        r.finish(Some("end_turn"));
        let u = s
            .events()
            .iter()
            .find_map(|e| match e {
                SessionEvent::AssistantMessage { usage, .. } => Some(*usage),
                _ => None,
            })
            .unwrap();
        assert_eq!(u.input_tokens, 196_000);
        assert_eq!(u.cache_read_tokens, Some(195_000));
        assert_eq!(u.output_tokens, 18);
        assert_eq!(u.cache_write_tokens, Some(3_000));
    }

    /// Each round's message carries when its request went out and the
    /// lifetime of the cache it left (nightshift backlog 063): the split's
    /// own when the usage names one, this engine's measured hour when the
    /// round only read, nothing when it touched no cache.
    #[test]
    fn each_round_records_its_send_time_and_cache_lifetime() {
        let mut s = Session::new();
        let built = Utc::now();
        let mut r = Recorder::new(&mut s, "m");
        r.push(&TurnEvent::TextDelta { text: "a".into() });
        r.push(&call("t1"));
        r.push(&TurnEvent::Usage {
            usage: Usage {
                input_tokens: 10,
                cache_write_tokens: Some(10),
                cache_write_1h_tokens: Some(10),
                cache_write_5m_tokens: Some(0),
                ..Usage::default()
            },
        });
        r.push(&result("t1"));
        let after_result = Utc::now();
        r.push(&TurnEvent::TextDelta { text: "b".into() });
        r.push(&TurnEvent::Usage {
            usage: Usage {
                input_tokens: 20,
                cache_read_tokens: Some(20),
                cache_write_tokens: Some(0),
                ..Usage::default()
            },
        });
        r.finish(Some("end_turn"));

        let rounds: Vec<(DateTime<Utc>, Option<CacheTtl>)> = s
            .events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::AssistantMessage {
                    sent_at, cache_ttl, ..
                } => Some((sent_at.unwrap(), *cache_ttl)),
                _ => None,
            })
            .collect();
        assert_eq!(rounds.len(), 2);
        // The first request was sent when the recorder was built, before
        // the first result; the second no earlier than that result.
        assert!(rounds[0].0 >= built && rounds[0].0 <= after_result);
        assert!(rounds[1].0 >= rounds[0].0 && rounds[1].0 <= Utc::now());
        assert_eq!(rounds[0].1, Some(CacheTtl::OneHour));
        assert_eq!(rounds[1].1, Some(CLAUDE_CODE_CACHE_TTL));

        // A round that neither read nor wrote leaves nothing to time.
        let mut s = Session::new();
        let mut r = Recorder::new(&mut s, "m");
        r.push(&TurnEvent::TextDelta { text: "a".into() });
        r.push(&TurnEvent::Usage {
            usage: Usage {
                input_tokens: 10,
                ..Usage::default()
            },
        });
        r.finish(Some("end_turn"));
        assert!(matches!(
            s.events().last().unwrap(),
            SessionEvent::AssistantMessage {
                sent_at: Some(_),
                cache_ttl: None,
                ..
            }
        ));
    }

    #[test]
    fn an_oversized_result_is_cut_and_says_so() {
        let mut s = Session::new();
        let mut r = Recorder::new(&mut s, "m");
        r.push(&call("c1"));
        r.push(&TurnEvent::ToolResult {
            tool_use_id: "c1".into(),
            name: "Bash".into(),
            content: "x".repeat(RECORD_LIMIT + 500),
            is_error: false,
        });
        r.finish(None);
        let SessionEvent::ToolResult { content, .. } = &s.events()[2] else {
            panic!("expected a tool result");
        };
        assert!(content.len() < RECORD_LIMIT + 200);
        assert!(content.contains(&format!("{} bytes", RECORD_LIMIT + 500)));
    }

    /// The first turn goes out as typed; a later one carries what was said
    /// before it, in order, with the speakers named, the tool result left
    /// out, and the new message last and untouched.
    #[test]
    fn an_ephemeral_turn_carries_the_earlier_conversation_and_never_a_tool_result() {
        let mut s = Session::ephemeral();
        assert_eq!(carry_transcript(&s, "first question"), "first question");

        s.record_user("first question");
        let mut r = Recorder::new(&mut s, "m");
        r.push(&TurnEvent::TextDelta {
            text: "let me read".into(),
        });
        r.push(&call("c1"));
        r.push(&TurnEvent::ToolResult {
            tool_use_id: "c1".into(),
            name: "Read".into(),
            content: "SECRET-FILE-CONTENTS".into(),
            is_error: false,
        });
        r.push(&TurnEvent::TextDelta {
            text: "the file says hello".into(),
        });
        r.finish(Some("end_turn"));

        let out = carry_transcript(&s, "second question");
        assert!(out.starts_with("<earlier-turns>\n"), "{out}");
        assert!(
            out.ends_with("</earlier-turns>\n\nsecond question"),
            "{out}"
        );
        assert!(
            out.contains("user: first question\n\nassistant: let me read"),
            "{out}"
        );
        assert!(out.contains("assistant: the file says hello"), "{out}");
        assert!(!out.contains("SECRET-FILE-CONTENTS"), "{out}");
        assert!(out.contains("replayed here rather than resumed"), "{out}");
        assert!(!out.contains("were cut"), "{out}");
    }

    /// A turn that ran a subagent (backlog 244): the carry holds the Agent
    /// tool's result — the child's report — and none of its steps, which
    /// the parent in the CLI never saw either. Measured leaking before the
    /// fix: the whole `<subagent>` block went out, the child's own tool
    /// results in it, and the report did not.
    #[test]
    fn a_carry_holds_a_subagents_report_and_never_its_steps() {
        let mut s = Session::ephemeral();
        s.record_user("explore");
        let mut r = Recorder::new(&mut s, "m");
        r.push(&TurnEvent::ToolCall {
            id: "p1".into(),
            name: "Agent".into(),
            input: json!({"prompt": "x"}),
        });
        r.push(&sub("p1", call("c1")));
        r.push(&sub(
            "p1",
            TurnEvent::ToolResult {
                tool_use_id: "c1".into(),
                name: "Read".into(),
                content: "CHILD-STEP-RESULT".into(),
                is_error: false,
            },
        ));
        r.push(&sub(
            "p1",
            TurnEvent::TextDelta {
                text: "CHILD-FINAL-WORDS".into(),
            },
        ));
        r.push(&TurnEvent::ToolResult {
            tool_use_id: "p1".into(),
            name: "Agent".into(),
            content: "AGENT-RESULT-SUMMARY".into(),
            is_error: false,
        });
        r.push(&TurnEvent::TextDelta {
            text: "Done.".into(),
        });
        r.finish(Some("end_turn"));
        // The log keeps the narrative for the window.
        assert!(
            assistant_blocks(&s)[0]
                .iter()
                .any(|b| b.is_subagent_narrative())
        );

        // The ephemeral carry, and a council seat's (the same function
        // over the messages without the one just typed).
        for out in [
            carry_transcript(&s, "next"),
            carry_messages(&s.messages(), "next"),
        ] {
            assert!(!out.contains("<subagent"), "{out}");
            assert!(!out.contains("CHILD-STEP-RESULT"), "{out}");
            assert!(!out.contains("CHILD-FINAL-WORDS"), "{out}");
            assert!(
                out.contains(
                    "user: explore\n\nsubagent report: AGENT-RESULT-SUMMARY\n\nassistant: Done."
                ),
                "{out}"
            );
        }

        // And a list of messages that still holds a block (built by hand,
        // not by the projection) is carried without it.
        let raw = vec![nightloom_core::Message {
            role: Role::Assistant,
            content: vec![
                ContentBlock::Text {
                    text: "before ".into(),
                },
                ContentBlock::Text {
                    text: subagent_block("p9", "\u{25b8} Read secret\n  \u{21b3} STEP"),
                },
            ],
        }];
        let out = carry_messages(&raw, "now");
        assert!(out.contains("assistant: before"), "{out}");
        assert!(!out.contains("STEP"), "{out}");
    }

    /// Past the limit the oldest turns go and the block says so.
    #[test]
    fn an_oversized_carry_keeps_the_most_recent_turns() {
        let mut s = Session::ephemeral();
        for i in 0..40 {
            s.record_user(format!("turn {i} {}", "x".repeat(8 * 1024)));
            s.record_assistant(
                "m",
                vec![ContentBlock::Text {
                    text: format!("reply {i}"),
                }],
                None,
                Usage::default(),
            );
        }
        let out = carry_transcript(&s, "now");
        assert!(out.len() < CARRY_LIMIT + 2048, "{}", out.len());
        assert!(out.contains("were cut to fit"));
        assert!(out.contains("reply 39"));
        assert!(!out.contains("reply 0\n"));
    }

    fn sub(parent: &str, event: TurnEvent) -> TurnEvent {
        TurnEvent::Subagent {
            parent_tool_use_id: parent.into(),
            event: Box::new(event),
        }
    }

    fn assistant_blocks(s: &Session) -> Vec<Vec<ContentBlock>> {
        s.events()
            .iter()
            .filter_map(|e| match e {
                SessionEvent::AssistantMessage { blocks, .. } => Some(blocks.clone()),
                _ => None,
            })
            .collect()
    }

    /// A foreground subagent (backlog 075): its calls and words become one
    /// marked text block in the message that holds the parent's call — no
    /// `sub:` tool_use blocks of its own, so the message replays — and the
    /// parent's real result is recorded as it was.
    #[test]
    fn a_subagents_turn_is_recorded_as_a_marked_block_against_its_parent() {
        let mut s = Session::new();
        s.record_user("explore");
        let mut r = Recorder::new(&mut s, "m");
        r.push(&TurnEvent::ToolCall {
            id: "p1".into(),
            name: "Agent".into(),
            input: json!({"prompt": "read everything", "subagent_type": "Explore"}),
        });
        r.push(&sub(
            "p1",
            TurnEvent::ThinkingDelta {
                text: String::new(),
            },
        ));
        r.push(&sub("p1", call("c1")));
        r.push(&sub(
            "p1",
            TurnEvent::ToolResult {
                tool_use_id: "c1".into(),
                name: "Read".into(),
                content: "1\tdef add(a, b):\n2\t    return a + b\n".into(),
                is_error: false,
            },
        ));
        r.push(&sub(
            "p1",
            TurnEvent::TextDelta {
                text: "## Summary\n\nAdds numbers.".into(),
            },
        ));
        r.push(&TurnEvent::ToolResult {
            tool_use_id: "p1".into(),
            name: "Agent".into(),
            content: "Adds numbers.".into(),
            is_error: false,
        });
        r.push(&TurnEvent::TextDelta {
            text: "Done.".into(),
        });
        assert!(r.finish(Some("end_turn")));
        let msgs = assistant_blocks(&s);
        assert_eq!(msgs.len(), 2, "{msgs:?}");
        let first = &msgs[0];
        assert!(matches!(&first[0], ContentBlock::ToolUse { name, .. } if name == "Agent"));
        let text = match &first[1] {
            ContentBlock::Text { text } => text.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            text,
            "<subagent parent=\"p1\">\n\u{25b8} Read a.txt\n  \u{21b3} 1\tdef add(a, b):\n## Summary\n\nAdds numbers.\n</subagent>"
        );
        assert_eq!(first.len(), 2, "no sub: tool_use blocks: {first:?}");
        assert!(
            !s.events().iter().any(|e| matches!(e,
                SessionEvent::ToolResult { tool_use_id, .. } if tool_use_id == "c1")),
            "the child's result is in the narrative, not a result event"
        );
        assert!(s.events().iter().any(|e| matches!(e,
            SessionEvent::ToolResult { tool_use_id, content, .. } if tool_use_id == "p1" && content == "Adds numbers.")));
        assert!(matches!(&msgs[1][0], ContentBlock::Text { text } if text == "Done."));
    }

    /// A background subagent speaks after its parent's result: the block
    /// lands in the next message of the turn, still tagged with the
    /// parent's id, and a turn that ends while the child is mid-sentence
    /// still writes what it had.
    #[test]
    fn a_background_subagents_words_land_in_a_later_message_of_the_turn() {
        let mut s = Session::new();
        s.record_user("explore in the background");
        let mut r = Recorder::new(&mut s, "m");
        r.push(&TurnEvent::ToolCall {
            id: "p2".into(),
            name: "Agent".into(),
            input: json!({"prompt": "x"}),
        });
        r.push(&TurnEvent::ToolResult {
            tool_use_id: "p2".into(),
            name: "Agent".into(),
            content: "Async agent launched successfully.".into(),
            is_error: false,
        });
        r.push(&TurnEvent::TextDelta {
            text: "Waiting.".into(),
        });
        r.push(&sub("p2", call("c2")));
        r.push(&sub(
            "p2",
            TurnEvent::TextDelta {
                text: "Found it.".into(),
            },
        ));
        r.finish(Some("end_turn"));
        let msgs = assistant_blocks(&s);
        assert_eq!(msgs.len(), 2, "{msgs:?}");
        assert!(matches!(&msgs[1][0], ContentBlock::Text { text } if text == "Waiting."));
        assert!(matches!(&msgs[1][1], ContentBlock::Text { text }
            if text.starts_with("<subagent parent=\"p2\">\n") && text.contains("\u{25b8} Read a.txt\nFound it.\n</subagent>")));
        assert_eq!(
            subagent_block("p", "a\n"),
            "<subagent parent=\"p\">\na\n</subagent>"
        );
    }

    /// Backlog 408: each reply keeps the cache-relevant settings its turn
    /// was spawned with; a recorder never told them records none.
    #[test]
    fn a_reply_keeps_the_settings_its_cache_was_built_with() {
        let mut spec = crate::agent::AgentSpec::new("/tmp");
        spec.model = Some("haiku".into());
        spec.tools = Some(vec![]);
        spec.safe_mode = true;
        let mut s = Session::new();
        s.record_user("q");
        let mut r = Recorder::new(&mut s, "claude-haiku-5-5");
        r.key_cache_from(&spec);
        r.push_block(ContentBlock::Text { text: "a".into() });
        r.finish(Some("end_turn"));
        let SessionEvent::AssistantMessage {
            cache_key: kept, ..
        } = s.events().last().unwrap()
        else {
            panic!("no reply");
        };
        assert_eq!(
            kept.as_ref(),
            Some(&CacheKey {
                engine: "claude-code".into(),
                model: Some("haiku".into()),
                tools: false,
                safe_mode: true,
                ask: false,
                plan: false,
                tools_switch: None,
                thinking: None,
                browser: Some(false),
            })
        );
        let line = serde_json::to_string(s.events().last().unwrap()).unwrap();
        assert!(
            line.contains(r#""cache_key":{"engine":"claude-code","model":"haiku","tools":false"#),
            "{line}"
        );

        // Tools on (no `--tools`) and the CLI's default model.
        let spec = crate::agent::AgentSpec::new("/tmp");
        let key = cache_key(&spec);
        assert!(key.tools && key.model.is_none() && !key.plan);

        let mut s = Session::new();
        s.record_user("q");
        let mut r = Recorder::new(&mut s, "m");
        r.push_block(ContentBlock::Text { text: "a".into() });
        r.finish(Some("end_turn"));
        assert!(matches!(
            s.events().last().unwrap(),
            SessionEvent::AssistantMessage {
                cache_key: None,
                ..
            }
        ));
    }
}
