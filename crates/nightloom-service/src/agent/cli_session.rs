//! The CLI's own session file, edited by copy (nightshift backlog 062,
//! 2026-09-15).
//!
//! Claude Code keeps a conversation as
//! `~/.claude/projects/<cwd, every non-alphanumeric byte as '-'>/<session
//! id>.jsonl`: one JSON object per line, where the conversation is a tree
//! of `user` / `assistant` / `attachment` nodes chained by `uuid` →
//! `parentUuid` and `--resume <id>` continues from the tree's leaf. An
//! assistant reply is several `assistant` nodes, one per content block,
//! sharing a `message.id`. Around the nodes are bookkeeping lines with no
//! `uuid` — `queue-operation`, `file-history-snapshot`, `atis-latch`,
//! `last-prompt` (which names the leaf), `mode`. Every node and most of
//! the bookkeeping carry the `sessionId`.
//!
//! Nothing here writes into that file. An edit is a **copy under a fresh
//! id** with the change made in the copy, and the shell then resumes the
//! copy — which the CLI accepts, and which keeps the prompt cache for the
//! unchanged prefix (measured 2026-09-15, CLI 2.1.263, Haiku: three
//! shapes of edited copy, each resumed with a cache read of the whole
//! prefix; the numbers are in `docs/service-agent.md`). The original is
//! never modified or deleted; it stays where it was, and the persisted
//! tool outputs it names by absolute path stay readable from the copy.
//!
//! The format is the CLI's and undocumented, so this module is pinned to
//! the version it was measured against ([`MEASURED_VERSION`]) and
//! **refuses** a file whose major version differs or whose first node
//! lacks the fields the walk needs — an error the shell shows as a notice,
//! rather than a copy that reads back as something else. Everything below
//! is a pure function over the parsed lines; [`find`] and [`write_copy`]
//! are the two that touch the disk.
//!
//! Text in the file is the user's and the model's and is treated as data
//! throughout: matched, replaced, never interpreted.

use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The CLI version the file shape was measured on. A file written by a
/// CLI whose major version differs is refused.
pub const MEASURED_VERSION: &str = "2.1.263";

/// What the copy says in place of a turn the user removed but that could
/// not be dropped outright — an assistant reply whose tool calls have to
/// stay so their results keep a call to answer. The same sentence the API
/// engine's projection uses, so the model reads one thing on both.
pub const REMOVED_MARKER: &str = "[Content was removed from the context by the user to save space. It is still in the session log; ask if you need it.]";

#[derive(Debug, thiserror::Error)]
pub enum CliSessionError {
    /// The file is not the shape this build knows. The message is the
    /// notice the UI shows, whole.
    #[error(
        "this Claude Code version keeps sessions in a shape Nightloom does not know; the edit was not applied ({0})"
    )]
    Shape(String),
    /// The shape is right and the turn asked for is not in it.
    #[error("{0}")]
    Locate(String),
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// Which node an edit is aimed at, counted from the newest turn.
///
/// From the newest rather than the oldest because that is the end the two
/// histories are guaranteed to share: Nightloom's log may hold turns from
/// before the chat came to this engine, and the CLI's file holds only the
/// turns since. `from_last == 0` is the newest user prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The user prompt `from_last` turns before the newest, whose text
    /// (as the log projects it now) is `text` — checked before anything is
    /// changed, because a copy edited at the wrong node is worse than a
    /// refusal.
    User { from_last: usize, text: String },
    /// The assistant reply in that turn whose text reads `text`.
    Assistant { from_last: usize, text: String },
}

/// One block of an assistant reply, as the CLI's file holds it
/// (2026-09-15, nightshift backlog 066): the n-th text node of the reply,
/// or the `tool_use` node with this id. A text node is counted rather
/// than indexed because the two histories agree on the order of what was
/// said and not on how the file splits a reply into nodes; a call is
/// named by its id because the id is the one thing both histories carry
/// verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// The `nth` text node of the reply, from 0.
    Text(usize),
    /// The call whose `id` this is, with the result that answers it.
    ToolUse(String),
}

/// One line of the file: the bytes as written, and the object they hold.
///
/// The bytes are kept so a line the edit does not touch is copied out
/// exactly as it came in (bar the id), rather than re-serialized with its
/// keys in whatever order this crate's JSON library prefers. A touched
/// line is re-serialized, which the CLI reads the same.
#[derive(Debug, Clone)]
struct Line {
    raw: String,
    json: Value,
    dirty: bool,
}

impl Line {
    fn uuid(&self) -> Option<&str> {
        self.json.get("uuid").and_then(Value::as_str)
    }
    fn parent(&self) -> Option<&str> {
        self.json.get("parentUuid").and_then(Value::as_str)
    }
    fn kind(&self) -> Option<&str> {
        self.json.get("type").and_then(Value::as_str)
    }
    fn is_node(&self) -> bool {
        self.uuid().is_some()
    }
    fn flag(&self, key: &str) -> bool {
        self.json.get(key).and_then(Value::as_bool).unwrap_or(false)
    }
    fn content(&self) -> Option<&Value> {
        self.json.get("message").and_then(|m| m.get("content"))
    }
    fn content_mut(&mut self) -> Option<&mut Value> {
        self.json
            .get_mut("message")
            .and_then(|m| m.get_mut("content"))
    }
    /// The `message.id` an assistant reply's nodes share.
    fn message_id(&self) -> Option<&str> {
        self.json
            .get("message")
            .and_then(|m| m.get("id"))
            .and_then(Value::as_str)
    }
    /// Whether this is a prompt the user typed: a `user` node on the main
    /// chain whose content is text — a string, or a block list with no
    /// `tool_result` — and not one of the CLI's own synthetic user turns.
    fn is_user_prompt(&self) -> bool {
        if self.kind() != Some("user")
            || self.flag("isSidechain")
            || self.flag("isMeta")
            || self.flag("isCompactSummary")
            || self.is_notification()
            || self.is_interrupt_marker()
        {
            return false;
        }
        match self.content() {
            Some(Value::String(_)) => true,
            Some(Value::Array(blocks)) => !blocks
                .iter()
                .any(|b| b.get("type").and_then(Value::as_str) == Some("tool_result")),
            _ => false,
        }
    }
    /// The line the CLI writes as a user node when a turn is stopped
    /// (nightshift items 361 and 363, measured on 2.1.x in the STATS 67
    /// chat aaec4e58, 2026-10-13): `[Request interrupted by user]`, or `…
    /// for tool use`, as the whole content, with no `isMeta` or `origin`.
    /// He never typed it. Counted as a prompt, it put every turn before a
    /// Stop one further from the newest; and when a first message was
    /// stopped before the CLI wrote it, the marker was the file's only
    /// "prompt", so an edit of that message refused (363).
    fn is_interrupt_marker(&self) -> bool {
        matches!(
            self.text().trim(),
            "[Request interrupted by user]" | "[Request interrupted by user for tool use]"
        )
    }
    /// A message the CLI wrote as a user node that he never typed
    /// (nightshift item 252): a background subagent's completion, which
    /// arrives mid-turn as `<task-notification>…` with an `origin` of kind
    /// `task-notification` (CLI 2.1.x, measured on Stuart 9's file). Read
    /// as a prompt, each one split his turn in two: the turn's later
    /// replies fell outside it, and every turn before it was counted one
    /// further from the newest — so Remove found no reply, or the wrong one.
    fn is_notification(&self) -> bool {
        if let Some(kind) = self
            .json
            .get("origin")
            .and_then(|o| o.get("kind"))
            .and_then(Value::as_str)
        {
            return kind != "user";
        }
        self.text().trim_start().starts_with("<task-notification>")
    }
    /// The block type of an assistant node's one content block.
    fn block_type(&self) -> Option<&str> {
        match self.content() {
            Some(Value::Array(blocks)) if blocks.len() == 1 => {
                blocks[0].get("type").and_then(Value::as_str)
            }
            _ => None,
        }
    }
    /// The text of every `text` block, joined.
    fn text(&self) -> String {
        match self.content() {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(blocks)) => blocks
                .iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(""),
            _ => String::new(),
        }
    }
    /// The first text block alone — a user turn's caption, without the
    /// text attachments sent after it (2026-10-11, nightshift item 340).
    fn caption(&self) -> String {
        match self.content() {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(blocks)) => blocks
                .iter()
                .find(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                .and_then(|b| b.get("text").and_then(Value::as_str))
                .unwrap_or_default()
                .to_string(),
            _ => String::new(),
        }
    }
    /// Put `text` where the text was: a string content becomes the text;
    /// in a block list the first `text` block takes it and any further
    /// `text` block goes, while images and documents keep their place.
    fn set_text(&mut self, text: &str) {
        let Some(content) = self.content_mut() else {
            return;
        };
        match content {
            Value::String(s) => *s = text.to_string(),
            Value::Array(blocks) => {
                let mut placed = false;
                blocks.retain_mut(|b| {
                    if b.get("type").and_then(Value::as_str) != Some("text") {
                        return true;
                    }
                    if placed {
                        return false;
                    }
                    placed = true;
                    if let Some(t) = b.get_mut("text") {
                        *t = Value::String(text.to_string());
                    }
                    true
                });
                if !placed {
                    blocks.push(json!({"type": "text", "text": text}));
                }
            }
            _ => {}
        }
        self.dirty = true;
    }
}

/// A parsed session file. Immutable; every edit returns a new one.
#[derive(Debug, Clone)]
pub struct CliSession {
    lines: Vec<Line>,
    /// The id every line carried when it was read.
    id: String,
}

/// A user turn's text without the relay note a mid-turn message carries
/// while subagents run (backlog 339; stripped for the match, 341). Only a
/// trailing note goes — one that ends the text.
fn without_relay_note(text: &str) -> &str {
    match text.rfind(super::inbox::RELAY_NOTE_START) {
        Some(i) if text[i..].trim_end().ends_with(']') => &text[..i],
        _ => text,
    }
}

/// Whether `text` (a CLI prompt, trimmed) is `wanted` (the log's turn,
/// trimmed) with only blank-line-separated wire notes before or after it
/// (item 1264): somewhere `wanted` stands with nothing or whitespace
/// holding a blank line on each side. Nightloom joins every wire-only note
/// to his words by `"\n\n"` (`agent_turn`'s wire note, the compact
/// reminder, the run-log note, the switch note; `hand_off::wire_with`
/// ends its brief `"\n---\n\n"`).
fn wire_wrapped(text: &str, wanted: &str) -> bool {
    if wanted.is_empty() || text.len() <= wanted.len() {
        return false;
    }
    let blank_line = |gap: &str| gap.contains("\n\n") || gap.contains("\n\r\n");
    text.match_indices(wanted).any(|(at, _)| {
        let (pre, post) = (&text[..at], &text[at + wanted.len()..]);
        let before = &pre[pre.trim_end().len()..];
        let after = &post[..post.len() - post.trim_start().len()];
        (pre.is_empty() || blank_line(before)) && (post.is_empty() || blank_line(after))
    })
}

/// The `version` of a node line as `(major, rest)`, or `None` when it is
/// not a dotted number.
fn major_of(version: &str) -> Option<&str> {
    let (major, _) = version.split_once('.')?;
    if major.is_empty() || !major.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(major)
}

impl CliSession {
    /// Parse the file's text, refusing a shape this build was not
    /// measured against. Blank lines are dropped; a line that is not JSON
    /// is a refusal, since a copy that omits it would not be a copy.
    pub fn parse(text: &str) -> Result<Self, CliSessionError> {
        let mut lines = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let raw = raw.trim_end_matches('\r');
            if raw.trim().is_empty() {
                continue;
            }
            let json: Value = serde_json::from_str(raw)
                .map_err(|e| CliSessionError::Shape(format!("line {} is not JSON: {e}", n + 1)))?;
            if !json.is_object() {
                return Err(CliSessionError::Shape(format!(
                    "line {} is not an object",
                    n + 1
                )));
            }
            lines.push(Line {
                raw: raw.to_string(),
                json,
                dirty: false,
            });
        }
        let first = lines
            .iter()
            .find(|l| l.is_node())
            .ok_or_else(|| CliSessionError::Shape("no message node in the file".into()))?;
        if first.kind().is_none() || first.json.get("parentUuid").is_none() {
            return Err(CliSessionError::Shape(
                "the first node lacks `type` or `parentUuid`".into(),
            ));
        }
        let version = first
            .json
            .get("version")
            .and_then(Value::as_str)
            .ok_or_else(|| CliSessionError::Shape("the first node names no `version`".into()))?;
        let measured = major_of(MEASURED_VERSION).expect("a dotted constant");
        if major_of(version) != Some(measured) {
            return Err(CliSessionError::Shape(format!(
                "written by Claude Code {version}, measured on {MEASURED_VERSION}"
            )));
        }
        let id = first
            .json
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| CliSessionError::Shape("the first node names no `sessionId`".into()))?
            .to_string();
        Ok(Self { lines, id })
    }

    /// The id the file was written under.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The file as text, one line per object, every `sessionId` set to
    /// `id`. Lines the edit did not touch go out as they came in, with
    /// the id swapped in place; touched lines are re-serialized.
    pub fn render_as(&self, id: &str) -> String {
        let from = format!("\"sessionId\":\"{}\"", self.id);
        let to = format!("\"sessionId\":\"{id}\"");
        let mut out = String::new();
        for line in &self.lines {
            if line.dirty || !line.raw.contains(&from) && line.json.get("sessionId").is_some() {
                let mut json = line.json.clone();
                if let Some(slot) = json.get_mut("sessionId") {
                    *slot = Value::String(id.to_string());
                }
                out.push_str(&serde_json::to_string(&json).expect("a Value serializes"));
            } else {
                out.push_str(&line.raw.replace(&from, &to));
            }
            out.push('\n');
        }
        out
    }

    /// The main chain — the leaf and its ancestors, root first. The leaf
    /// is the last node in the file that is not a subagent's, which is
    /// what `--resume` continues from; a parent that is missing ends the
    /// walk where it is.
    fn chain(&self) -> Vec<usize> {
        let leaf = self
            .lines
            .iter()
            .rposition(|l| l.is_node() && !l.flag("isSidechain"));
        let Some(mut at) = leaf else {
            return Vec::new();
        };
        let mut chain = vec![at];
        let mut seen = std::collections::HashSet::new();
        seen.insert(at);
        while let Some(parent) = self.lines[at].parent() {
            let Some(i) = self.lines.iter().position(|l| l.uuid() == Some(parent)) else {
                break;
            };
            if !seen.insert(i) {
                break;
            }
            chain.push(i);
            at = i;
        }
        chain.reverse();
        chain
    }

    /// Line indices of the user prompts on the main chain, oldest first.
    fn prompts(&self) -> Vec<usize> {
        self.chain()
            .into_iter()
            .filter(|&i| self.lines[i].is_user_prompt())
            .collect()
    }

    /// The uuid of the last node of the turn `from_last` turns before the
    /// newest — the leaf a checkpoint fork resumes at (nightshift backlog
    /// 104, pass 3): `--resume-session-at <uuid>` keeps everything through
    /// that node and nothing after, so a fork from it starts after that
    /// turn's reply (measured on 2.1.263, survey M3, at a reply's uuid).
    /// The node is the turn's last **assistant** node on the main chain
    /// before the next prompt — the reply's final text — not the last node
    /// of any kind: on 2.1.280 a `prompt_snapshot` attachment follows the
    /// reply (measured in the pass-3 report, the chat `db0e7666`), and the
    /// only form measured to resume is a reply's uuid. A turn with no reply
    /// yet gives its last node, the prompt or its attachments.
    pub fn turn_leaf_uuid(&self, from_last: usize) -> Result<String, CliSessionError> {
        let prompt = self.prompt_from_last(from_last)?;
        let chain = self.chain();
        let Some(start) = chain.iter().position(|&i| i == prompt) else {
            return Err(CliSessionError::Locate(
                "that turn's prompt is not on Claude Code's main chain".into(),
            ));
        };
        let mut last = prompt;
        let mut reply = None;
        for &i in &chain[start + 1..] {
            if self.lines[i].is_user_prompt() {
                break;
            }
            last = i;
            if self.lines[i].kind() == Some("assistant") {
                reply = Some(i);
            }
        }
        self.lines[reply.unwrap_or(last)]
            .uuid()
            .map(str::to_string)
            .ok_or_else(|| CliSessionError::Locate("the turn's last node has no uuid".into()))
    }

    /// How many prompts the user typed on the main chain.
    pub fn prompt_count(&self) -> usize {
        self.prompts().len()
    }

    /// The line index of the prompt `from_last` turns before the newest.
    fn prompt_from_last(&self, from_last: usize) -> Result<usize, CliSessionError> {
        let prompts = self.prompts();
        if from_last >= prompts.len() {
            return Err(CliSessionError::Locate(format!(
                "that turn is not in Claude Code's history: it has {} turn{}, and this one is {} before the newest — it was run on the other engine, or before this session began",
                prompts.len(),
                if prompts.len() == 1 { "" } else { "s" },
                from_last + 1
            )));
        }
        Ok(prompts[prompts.len() - 1 - from_last])
    }

    /// The assistant replies of the turn that starts at prompt line
    /// `prompt`: each a group of line indices sharing a `message.id`, in
    /// order, up to the next prompt.
    fn replies_after(&self, prompt: usize) -> Vec<Vec<usize>> {
        let chain = self.chain();
        let Some(start) = chain.iter().position(|&i| i == prompt) else {
            return Vec::new();
        };
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for &i in &chain[start + 1..] {
            let line = &self.lines[i];
            if line.is_user_prompt() {
                break;
            }
            if line.kind() != Some("assistant") {
                continue;
            }
            match groups.last_mut() {
                Some(g)
                    if self.lines[g[0]].message_id().is_some()
                        && self.lines[g[0]].message_id() == line.message_id() =>
                {
                    g.push(i)
                }
                _ => groups.push(vec![i]),
            }
        }
        groups
    }

    /// Resolve a target to the line indices it names: one for a user
    /// prompt, the reply's nodes for an assistant reply. The text is
    /// checked against what the file holds.
    fn locate(&self, target: &Target) -> Result<Vec<usize>, CliSessionError> {
        match target {
            Target::User { from_last, text } => {
                let prompts = self.prompts();
                let wanted = text.trim();
                let expected = prompts.len() as isize - 1 - *from_last as isize;
                if let Some(&i) = usize::try_from(expected).ok().and_then(|p| prompts.get(p))
                    && self.prompt_reads_wrapped(i, wanted)
                {
                    return Ok(vec![i]);
                }
                // The count missed (nightshift item 356): the log and the
                // file disagree on how many turns follow this one — a turn
                // removed from the CLI's copy is still a live turn in the
                // log, a message stopped before the CLI wrote it is in the
                // log alone. So the prompt is found by its text — only
                // when one turn in the whole file reads so (wave 8 review:
                // ~~the one nearest the counted place~~ — with the count
                // already off, "nearest" can be a repeated "continue" that
                // is not the turn meant, and a wrong Remove loses context
                // silently; a refusal changes nothing). The text check
                // still guards the edit.
                let reads = self.prompts_reading(&prompts, wanted);
                match reads.as_slice() {
                    [i] => Ok(vec![*i]),
                    [_, _, ..] => Err(CliSessionError::Locate(
                        "that turn's text is in Claude Code's history more than once, so which one is meant is unclear; nothing was changed".into(),
                    )),
                    // Counted past the file's first prompt: that refusal
                    // says why (a turn run on the other engine).
                    [] if expected < 0 => self.prompt_from_last(*from_last).map(|i| vec![i]),
                    [] => Err(CliSessionError::Locate(
                        "that turn reads differently in Claude Code's history than in this chat's log; nothing was changed".into(),
                    )),
                }
            }
            Target::Assistant { from_last, text } => {
                let prompts = self.prompts();
                let wanted = text.trim();
                let expected = prompts.len() as isize - 1 - *from_last as isize;
                let same = |g: &Vec<usize>| self.group_text(g).trim() == wanted;
                if let Some(&prompt) = usize::try_from(expected).ok().and_then(|p| prompts.get(p)) {
                    let mut hits = self.replies_after(prompt).into_iter().filter(same);
                    match (hits.next(), hits.next()) {
                        (Some(g), None) => return Ok(g),
                        // Two replies in the turn read the same — in a long
                        // agentic turn, typically two rounds with no text at
                        // all (nightshift item 252). The first used to be
                        // taken, which could be the wrong one.
                        (Some(_), Some(_)) => {
                            return Err(CliSessionError::Locate(
                                "more than one reply in that turn reads the same in Claude Code's history, so which one is meant is unclear; nothing was changed".into(),
                            ));
                        }
                        (None, _) => {}
                    }
                }
                // Not under the counted turn (item 356, as for a prompt
                // above): a reply with words is looked for in every turn,
                // and taken only when exactly one reply in the file reads
                // the same (wave 8 review: ~~the nearest turn~~ — see the
                // prompt's case). A reply with no words is never matched
                // this way — every wordless round would.
                let not_found = || {
                    CliSessionError::Locate(
                        "that reply is not in Claude Code's history as this chat's log has it; nothing was changed".into(),
                    )
                };
                if wanted.is_empty() {
                    return Err(not_found());
                }
                let mut found: Vec<Vec<usize>> = Vec::new();
                for &prompt in &prompts {
                    let hits: Vec<Vec<usize>> = self
                        .replies_after(prompt)
                        .into_iter()
                        .filter(same)
                        .collect();
                    if hits.len() > 1 {
                        return Err(CliSessionError::Locate(
                            "more than one reply in that turn reads the same in Claude Code's history, so which one is meant is unclear; nothing was changed".into(),
                        ));
                    }
                    found.extend(hits);
                }
                if found.len() > 1 {
                    return Err(CliSessionError::Locate(
                        "that reply's text is in Claude Code's history more than once, so which one is meant is unclear; nothing was changed".into(),
                    ));
                }
                match found.pop() {
                    Some(g) => Ok(g),
                    None if expected < 0 => self.prompt_from_last(*from_last).map(|_| Vec::new()),
                    None => Err(not_found()),
                }
            }
        }
    }

    /// Whether the prompt at line `i` reads `wanted`. The caption is the
    /// first text block; a text attachment follows it as another (item
    /// 277), which the log keeps apart from the words — so either reading
    /// matches (item 340: a turn with a text file was refused every edit).
    /// A message sent while subagents ran carries Nightloom's relay note on
    /// the wire only (backlog 341): the log keeps his words, so the note is
    /// not part of the match.
    fn prompt_reads(&self, i: usize, wanted: &str) -> bool {
        let line = &self.lines[i];
        let (full, caption) = (line.text(), line.caption());
        without_relay_note(&full).trim() == wanted || without_relay_note(&caption).trim() == wanted
    }

    /// [`Self::prompt_reads`], or the prompt is `wanted` with Nightloom's
    /// wire-only notes around it (item 1264): `<recently-edited>` (1076),
    /// `<prompt-layer-update>` (725), `<nightloom-notes-changed>` (1118),
    /// the compact reminder (1058), the run-log note (789) ride after his
    /// words, a hand-off brief or an engine-switch note before them, each
    /// set off by a blank line — on the wire only, so the CLI's prompt
    /// holds them and the log does not. Measured on chat d2b1b57f
    /// (2026-12-14): its prompts carried one, so a rewind found neither
    /// the turn nor the one before it and copied the file whole — the
    /// model read the rewound turn as its own cut-off reply.
    fn prompt_reads_wrapped(&self, i: usize, wanted: &str) -> bool {
        let line = &self.lines[i];
        self.prompt_reads(i, wanted)
            || wire_wrapped(without_relay_note(&line.text()).trim(), wanted)
            || wire_wrapped(without_relay_note(&line.caption()).trim(), wanted)
    }

    /// Of `among` (line indices of prompts), those that read `wanted`:
    /// the exact readings when any prompt has one, else those with only
    /// wire-only notes around his words ([`Self::prompt_reads_wrapped`]) —
    /// so a turn he typed as `wanted` plus more of his own never outranks
    /// the turn that reads `wanted` exactly.
    fn prompts_reading(&self, among: &[usize], wanted: &str) -> Vec<usize> {
        let exact: Vec<usize> = among
            .iter()
            .copied()
            .filter(|&i| self.prompt_reads(i, wanted))
            .collect();
        if !exact.is_empty() {
            return exact;
        }
        among
            .iter()
            .copied()
            .filter(|&i| self.prompt_reads_wrapped(i, wanted))
            .collect()
    }

    /// The text of a reply's nodes, joined — what [`locate`](Self::locate)
    /// compares with the log's.
    fn group_text(&self, group: &[usize]) -> String {
        group.iter().map(|&i| self.lines[i].text()).collect()
    }

    /// Whether line `i` is the `tool_use` node of the call `id`.
    fn is_call(&self, i: usize, id: &str) -> bool {
        self.lines[i].block_type() == Some("tool_use")
            && matches!(self.lines[i].content(), Some(Value::Array(b)) if b[0].get("id").and_then(Value::as_str) == Some(id))
    }

    /// [`locate`](Self::locate) for one block of a reply (nightshift item
    /// 252). A call is found by its id, which both histories carry
    /// verbatim — in a long agentic turn many rounds have no text, and a
    /// match by text alone cannot tell them apart — and the reply it is in
    /// must still hold the text the log gives it. A text block is located
    /// by the reply's text, as before.
    fn locate_block(&self, target: &Target, block: &Block) -> Result<Vec<usize>, CliSessionError> {
        let (Target::Assistant { from_last, text }, Block::ToolUse(id)) = (target, block) else {
            return self.locate(target);
        };
        // A call's id is unique to it, so the whole chain is searched when
        // the counted turn does not hold it (nightshift item 356: the count
        // drifts once a turn is removed from the CLI's copy).
        let prompts = self.prompts();
        let counted = prompts
            .len()
            .checked_sub(1 + *from_last)
            .map(|p| prompts[p]);
        let group = counted
            .into_iter()
            .chain(prompts.iter().copied())
            .flat_map(|prompt| self.replies_after(prompt))
            .find(|g| g.iter().any(|&i| self.is_call(i, id)))
            .ok_or_else(|| {
                CliSessionError::Locate(
                    "that tool call is not in Claude Code's history as this chat's log has it; nothing was changed".into(),
                )
            })?;
        // Contains rather than equals: the CLI groups nodes by the API
        // message they came from, and one message whose calls ran one
        // after another is recorded in the log as a round per call — the
        // text in the first, none in the next (measured on Stuart 9's
        // first reply). The id already names the call; this only checks
        // the histories have not drifted apart.
        if !self.group_text(&group).contains(text.trim()) {
            return Err(CliSessionError::Locate(
                "the reply that tool call is in reads differently in Claude Code's history than in this chat's log; nothing was changed".into(),
            ));
        }
        Ok(group)
    }

    /// A copy with the target's text replaced. A user prompt keeps its
    /// attachments; an assistant reply keeps its thinking (signed as it
    /// is, and about a text that is now different — which the API accepts
    /// on the models measured) and its first text node takes the new
    /// text, ~~any further text node going~~ — the other text nodes stay
    /// since 2026-09-15 (nightshift backlog 066), as the core's projection
    /// keeps them; [`rewrite_block`](Self::rewrite_block) takes any of
    /// them.
    pub fn rewrite(&self, target: &Target, text: &str) -> Result<Self, CliSessionError> {
        match target {
            Target::User { .. } => {
                let found = self.locate(target)?;
                let mut copy = self.clone();
                copy.lines[found[0]].set_text(text);
                Ok(copy)
            }
            Target::Assistant { .. } => self.rewrite_block(target, 0, text),
        }
    }

    /// A copy with the user turn at `target` saying `text` and carrying
    /// exactly `images` and `documents` (2026-10-11, nightshift item 336):
    /// the node's content rebuilt as the turn would have been sent
    /// (`protocol::user_content`), so an image removed in the edit box is
    /// gone from what the model reads on `--resume` and one added is there.
    /// A reply is refused; its attachments are none of the user's.
    pub fn rewrite_user(
        &self,
        target: &Target,
        text: &str,
        images: &[nightloom_core::ImageInput],
        documents: &[nightloom_core::DocumentInput],
    ) -> Result<Self, CliSessionError> {
        let Target::User { .. } = target else {
            return Err(CliSessionError::Locate(
                "only a user message's attachments can be edited; nothing was changed".into(),
            ));
        };
        let found = self.locate(target)?;
        let mut copy = self.clone();
        let line = &mut copy.lines[found[0]];
        let Some(content) = line.content_mut() else {
            return Err(CliSessionError::Locate(
                "that message has no content in Claude Code's history; nothing was changed".into(),
            ));
        };
        *content = Value::Array(super::protocol::user_content(text, images, documents));
        line.dirty = true;
        Ok(copy)
    }

    /// The text nodes of a located reply, in order.
    fn text_nodes(&self, found: &[usize]) -> Vec<usize> {
        found
            .iter()
            .copied()
            .filter(|&i| self.lines[i].block_type() == Some("text"))
            .collect()
    }

    /// A copy with the `nth` text node of the reply at `target` replaced
    /// (2026-09-15, nightshift backlog 066): one paragraph reworded, the
    /// thinking, the calls and the other paragraphs left where they were,
    /// which is what the core's `edit_block` projects for the other
    /// engine. `nth` counts the reply's text nodes, not its blocks, since
    /// the two histories agree on the order of what was said and not on
    /// how the CLI splits it into nodes. A reply with no text node gives
    /// its last node the text rather than invent a node.
    pub fn rewrite_block(
        &self,
        target: &Target,
        nth: usize,
        text: &str,
    ) -> Result<Self, CliSessionError> {
        let found = self.locate(target)?;
        let mut copy = self.clone();
        let texts = self.text_nodes(&found);
        match texts.get(nth) {
            Some(&i) => copy.lines[i].set_text(text),
            None if texts.is_empty() && nth == 0 => {
                let last = *found.last().expect("a located reply has a node");
                copy.lines[last].set_text(text);
            }
            None => {
                return Err(CliSessionError::Locate(format!(
                    "that reply has {} text block{} in Claude Code's history, not {}; nothing was changed",
                    texts.len(),
                    if texts.len() == 1 { "" } else { "s" },
                    nth + 1
                )));
            }
        }
        Ok(copy)
    }

    /// The line index of the node holding the result that answers the
    /// call `tool_use_id`: a `user` node whose content lists a
    /// `tool_result` with that id.
    fn result_node(&self, tool_use_id: &str) -> Option<usize> {
        self.lines.iter().position(|l| {
            l.kind() == Some("user")
                && matches!(l.content(), Some(Value::Array(blocks)) if blocks.iter().any(|b| {
                    b.get("type").and_then(Value::as_str) == Some("tool_result")
                        && b.get("tool_use_id").and_then(Value::as_str) == Some(tool_use_id)
                }))
        })
    }

    /// The nodes [`remove_block`](Self::remove_block) drops for `block`
    /// of the reply at `found`, and — for a call whose result shares its
    /// node with other results — the node that keeps its place with the
    /// one result taken out of it.
    fn block_nodes(
        &self,
        found: &[usize],
        block: &Block,
    ) -> Result<(Vec<usize>, Option<usize>), CliSessionError> {
        match block {
            Block::Text(nth) => {
                let texts = self.text_nodes(found);
                texts.get(*nth).map(|&i| (vec![i], None)).ok_or_else(|| {
                    CliSessionError::Locate(format!(
                        "that reply has {} text block{} in Claude Code's history, not {}; nothing was changed",
                        texts.len(),
                        if texts.len() == 1 { "" } else { "s" },
                        nth + 1
                    ))
                })
            }
            Block::ToolUse(id) => {
                let call = found
                    .iter()
                    .copied()
                    .find(|&i| self.is_call(i, id))
                    .ok_or_else(|| {
                        CliSessionError::Locate(
                            "that tool call is not in Claude Code's history as this chat's log has it; nothing was changed".into(),
                        )
                    })?;
                let Some(result) = self.result_node(id) else {
                    return Ok((vec![call], None));
                };
                let alone =
                    matches!(self.lines[result].content(), Some(Value::Array(b)) if b.len() == 1);
                if alone {
                    Ok((vec![call, result], None))
                } else {
                    Ok((vec![call], Some(result)))
                }
            }
        }
    }

    /// A copy with one block of the reply at `target` removed (2026-09-15,
    /// nightshift backlog 066): a text node dropped and its children
    /// re-parented, or a `tool_use` node dropped **with the node holding
    /// its result** — the pair the core's `elide_block` removes together,
    /// so the copy's tree, like the projection, never has the half of a
    /// call every provider rejects. A result that shares its node with
    /// other results (parallel calls) is taken out of that node, which
    /// stays. Nothing here says a marker: the CLI's own "drop outright"
    /// shape was measured to resume.
    pub fn remove_block(&self, target: &Target, block: &Block) -> Result<Self, CliSessionError> {
        let found = self.locate_block(target, block)?;
        let (going, trimmed) = self.block_nodes(&found, block)?;
        let mut copy = self.clone();
        if let (Some(i), Block::ToolUse(id)) = (trimmed, block)
            && let Some(Value::Array(blocks)) = copy.lines[i].content_mut()
        {
            blocks.retain(|b| b.get("tool_use_id").and_then(Value::as_str) != Some(id));
            copy.lines[i].dirty = true;
        }
        copy.drop_nodes(&going);
        Ok(copy)
    }

    /// A copy with one block of the reply put back from `original`, on
    /// [`restore`](Self::restore)'s terms: the text node, or the call's
    /// node and its result's node, from the file the removal copied from.
    /// A result node that stayed (a shared one) takes its original line
    /// again, which puts the one result back among the others.
    pub fn restore_block(
        &self,
        original: &Self,
        target: &Target,
        block: &Block,
    ) -> Result<Self, CliSessionError> {
        let found = original.locate_block(target, block)?;
        let (mut nodes, trimmed) = original.block_nodes(&found, block)?;
        nodes.extend(trimmed);
        Ok(self.restore_nodes(original, &nodes))
    }

    /// A copy with the target removed. A user prompt, and an assistant
    /// reply that calls no tool, are dropped outright, their children
    /// re-parented — measured to resume (the orphaned reply reads as a
    /// second assistant message, which the API merges). A reply *with* a
    /// tool call keeps its `tool_use` nodes, so the results that follow
    /// still answer something, loses its thinking, and says
    /// [`REMOVED_MARKER`] where its text was — the same shape the API
    /// engine's elision projects.
    pub fn remove(&self, target: &Target) -> Result<Self, CliSessionError> {
        let found = self.locate(target)?;
        let mut copy = self.clone();
        let has_call = found
            .iter()
            .any(|&i| self.lines[i].block_type() == Some("tool_use"));
        if !has_call {
            copy.drop_nodes(&found);
            return Ok(copy);
        }
        let mut marked = false;
        let mut going = Vec::new();
        for &i in &found {
            match self.lines[i].block_type() {
                Some("text") if !marked => {
                    copy.lines[i].set_text(REMOVED_MARKER);
                    marked = true;
                }
                Some("tool_use") => {}
                _ => going.push(i),
            }
        }
        copy.drop_nodes(&going);
        Ok(copy)
    }

    /// A copy with the target put back from `original` — the file the
    /// turn was removed from, still on disk because nothing here deletes
    /// (2026-09-15, nightshift backlog 064; the Restore that nightshift
    /// blocker 067 said had to wait for the undo stack).
    ///
    /// The target is located in the *original*, by the same address the
    /// removal used, so the text check runs against the file that still
    /// has the text. Each of its nodes is then put back into this copy: one
    /// that is still here (the marked text node of a reply with a tool
    /// call) takes its original line again; one that was dropped (a prompt,
    /// a text reply, a thinking node) is inserted after its parent's line,
    /// a dropped prompt's `file-history-snapshot` with it. Then every node
    /// this copy shares with the original hangs from the parent it had
    /// there, where that parent is present — which undoes the re-parenting
    /// [`drop_nodes`](Self::drop_nodes) did and leaves alone an edge some
    /// other removal, still standing, moved. `last-prompt` lines are left
    /// as they are; a copy resumes from its last node, not from them.
    pub fn restore(&self, original: &Self, target: &Target) -> Result<Self, CliSessionError> {
        let found = original.locate(target)?;
        Ok(self.restore_nodes(original, &found))
    }

    /// [`restore`](Self::restore)'s body over the `original`'s line
    /// indices `found`, shared with [`restore_block`](Self::restore_block).
    fn restore_nodes(&self, original: &Self, found: &[usize]) -> Self {
        let mut copy = self.clone();
        for &i in found {
            let node = &original.lines[i];
            let Some(uuid) = node.uuid() else {
                continue;
            };
            // From the original's file, so it is re-serialized under this
            // copy's id rather than copied out with the original's.
            let mut line = node.clone();
            line.dirty = true;
            match copy.lines.iter().position(|l| l.uuid() == Some(uuid)) {
                Some(j) => copy.lines[j] = line,
                None => {
                    let at = node
                        .parent()
                        .and_then(|p| copy.lines.iter().position(|l| l.uuid() == Some(p)))
                        .map_or(copy.lines.len(), |p| p + 1);
                    copy.lines.insert(at, line);
                    let names = |l: &Line| {
                        l.kind() == Some("file-history-snapshot")
                            && l.json.get("messageId").and_then(Value::as_str) == Some(uuid)
                    };
                    if let Some(snapshot) = original.lines.iter().find(|l| names(l))
                        && !copy.lines.iter().any(names)
                    {
                        let mut snapshot = snapshot.clone();
                        snapshot.dirty = true;
                        copy.lines.insert(at + 1, snapshot);
                    }
                }
            }
        }
        for j in 0..copy.lines.len() {
            let Some(uuid) = copy.lines[j].uuid().map(str::to_string) else {
                continue;
            };
            let Some(parent) = original
                .lines
                .iter()
                .find(|l| l.uuid() == Some(&uuid))
                .and_then(Line::parent)
                .map(str::to_string)
            else {
                continue;
            };
            if copy.lines[j].parent() == Some(&parent)
                || !copy.lines.iter().any(|l| l.uuid() == Some(&parent))
            {
                continue;
            }
            copy.lines[j].json["parentUuid"] = Value::String(parent);
            copy.lines[j].dirty = true;
        }
        copy
    }

    /// A copy cut before the user prompt `from_last` turns before the
    /// newest: that node and everything descending from it go, with the
    /// bookkeeping that named them — `last-prompt` lines naming a dropped
    /// leaf, the prompt's `file-history-snapshot`, the `queue-operation`
    /// pair that preceded it, and every line after it that is not a
    /// surviving node. What is left ends at the turn before, which is
    /// what `--resume` then continues (measured).
    ///
    /// `Ok(None)` when the cut leaves no turn at all — at the oldest
    /// prompt, or before it, which is where a cut lands when the log's
    /// turn predates this CLI session. There is nothing to resume then;
    /// the shell starts the CLI's next turn fresh rather than resume a
    /// file with no conversation in it.
    pub fn truncate(&self, from_last: usize) -> Result<Option<Self>, CliSessionError> {
        if from_last + 1 >= self.prompt_count() {
            return Ok(None);
        }
        let target = self.prompt_from_last(from_last)?;
        Ok(Some(self.cut_before(target)))
    }

    /// A copy cut before the log's turn `turns[0]`, found by text rather
    /// than by count (nightshift backlog 255). `turns` is what the log's
    /// live user turns read now, from the one being cut through the
    /// newest; `before` is the log's turn just before them.
    ///
    /// Counting from the newest (as [`Self::truncate`] does) cuts one turn
    /// too far when the log holds a turn the CLI never recorded — a
    /// message stopped before the CLI wrote it (Stuart 9, 2026-09-28). So
    /// the cut lands on the first of `turns` the file has, at the prompt
    /// reading the same, counted from the newest among prompts of that
    /// text (two identical messages both happened that day). Turns before
    /// it that the file lacks were never recorded, and need no cut.
    ///
    /// ~~None of `turns` in the file: the CLI recorded none of them, which
    /// is safe to leave as it is only when the file ends at `before` —
    /// then the copy is unchanged. Otherwise, and when the file has fewer
    /// prompts of that text than the log from here on, it refuses~~
    /// (2026-10-13, nightshift item 363: an edit of a chat's first message,
    /// stopped before the CLI wrote it, refused). None of `turns` in the
    /// file: the CLI recorded none of them, so nothing in it is being
    /// rewound. With no `before` the cut is at the log's first turn and
    /// nothing precedes it: `Ok(None)`, a fresh CLI conversation, whatever
    /// the file holds (the CLI's own stop marker, attachments). With a
    /// `before`, the copy keeps the file through `before`'s turn — cut at
    /// the prompt after it, if any — and the file whole when `before` is
    /// not in it either (blocker 1434). A turn the file has fewer times
    /// than the log from here on still refuses: a copy cut at the wrong
    /// turn is worse than a refusal. `Ok(None)` as for
    /// [`Self::truncate`], when the cut leaves no turn. Prompts match as
    /// [`Self::locate`]'s do: the caption or the whole text, the relay
    /// note aside.
    pub fn truncate_by_text(
        &self,
        turns: &[String],
        before: Option<&str>,
    ) -> Result<Option<Self>, CliSessionError> {
        self.truncate_by_text_noting(turns, before)
            .map(|(cut, _)| cut)
    }

    /// [`Self::truncate_by_text`], and whether the copy is the file whole
    /// because neither any of `turns` nor `before` is in it (blocker 1434's
    /// fallback) — the case the caller must say out loud (item 1264): a
    /// copy kept whole for want of the turn may still hold the rewound
    /// reply. A file that ends at `before` is whole by right, not this.
    pub fn truncate_by_text_noting(
        &self,
        turns: &[String],
        before: Option<&str>,
    ) -> Result<(Option<Self>, bool), CliSessionError> {
        let prompts = self.prompts();
        // Positions in `prompts`, exact readings first (item 1264).
        let reading = |turn: &str| -> Vec<usize> {
            let lines = self.prompts_reading(&prompts, turn);
            (0..prompts.len())
                .filter(|&p| lines.contains(&prompts[p]))
                .collect()
        };
        for (k, turn) in turns.iter().enumerate() {
            let turn = turn.trim();
            let matches = reading(turn);
            if matches.is_empty() {
                continue;
            }
            let in_log = turns[k..].iter().filter(|t| t.trim() == turn).count();
            if matches.len() < in_log {
                return Err(CliSessionError::Locate(format!(
                    "that turn's text is in Claude Code's history {} time{} but in this chat's log {in_log} times from here on, so which one to cut at is not clear; nothing was changed",
                    matches.len(),
                    if matches.len() == 1 { "" } else { "s" },
                )));
            }
            let p = matches[matches.len() - in_log];
            if p == 0 {
                return Ok((None, false));
            }
            return Ok((Some(self.cut_before(prompts[p])), false));
        }
        let whole = || {
            Some(Self {
                lines: self.lines.clone(),
                id: self.id.clone(),
            })
        };
        match before {
            None => Ok((None, false)),
            Some(_) if prompts.is_empty() => Ok((None, false)),
            Some(b) => match reading(b.trim()).last() {
                Some(&p) if p + 1 < prompts.len() => {
                    Ok((Some(self.cut_before(prompts[p + 1])), false))
                }
                Some(_) => Ok((whole(), false)),
                None => Ok((whole(), true)),
            },
        }
    }

    /// A copy cut before the user prompt at line `target`; see
    /// [`Self::truncate`].
    fn cut_before(&self, target: usize) -> Self {
        let dropped = self.descendants(target);
        let last_kept = self.lines[..target]
            .iter()
            .rposition(|l| l.is_node() && !dropped.contains(l.uuid().unwrap_or("")));
        let mut lines = Vec::new();
        for (i, line) in self.lines.iter().enumerate() {
            let names_dropped = |key: &str| {
                line.json
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|u| dropped.contains(u))
            };
            if line.uuid().is_some_and(|u| dropped.contains(u)) {
                continue;
            }
            if names_dropped("leafUuid") || names_dropped("messageId") {
                continue;
            }
            if line.kind() == Some("queue-operation")
                && last_kept.is_some_and(|k| i > k)
                && i < target
            {
                continue;
            }
            if i > target && !line.is_node() {
                continue;
            }
            lines.push(line.clone());
        }
        Self {
            lines,
            id: self.id.clone(),
        }
    }

    /// The uuids of node `i` and everything under it.
    fn descendants(&self, i: usize) -> std::collections::HashSet<String> {
        let mut out = std::collections::HashSet::new();
        if let Some(u) = self.lines[i].uuid() {
            out.insert(u.to_string());
        }
        loop {
            let before = out.len();
            for l in &self.lines {
                if let (Some(u), Some(p)) = (l.uuid(), l.parent())
                    && out.contains(p)
                {
                    out.insert(u.to_string());
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }

    /// Take the nodes at `indices` out of the tree: each one's children
    /// hang from its nearest surviving ancestor, a `last-prompt` that
    /// named one as the leaf names that ancestor instead, and a dropped
    /// prompt's `file-history-snapshot` goes with it.
    fn drop_nodes(&mut self, indices: &[usize]) {
        let dropped: std::collections::HashMap<String, Option<String>> = indices
            .iter()
            .filter_map(|&i| {
                let l = &self.lines[i];
                l.uuid()
                    .map(|u| (u.to_string(), l.parent().map(str::to_string)))
            })
            .collect();
        // Nearest ancestor that survives, following the parent links
        // through the dropped set.
        let survivor = |mut u: Option<String>| -> Option<String> {
            let mut hops = 0;
            while let Some(p) = &u {
                match dropped.get(p) {
                    Some(next) if hops < dropped.len() + 1 => {
                        u = next.clone();
                        hops += 1;
                    }
                    Some(_) => return None,
                    None => return u,
                }
            }
            None
        };
        self.lines.retain(|l| {
            !l.uuid().is_some_and(|u| dropped.contains_key(u))
                && !(l.kind() == Some("file-history-snapshot")
                    && l.json
                        .get("messageId")
                        .and_then(Value::as_str)
                        .is_some_and(|m| dropped.contains_key(m)))
        });
        for l in &mut self.lines {
            for key in ["parentUuid", "leafUuid"] {
                let named = l.json.get(key).and_then(Value::as_str).map(str::to_string);
                if let Some(named) = named
                    && dropped.contains_key(&named)
                {
                    l.json[key] = match survivor(Some(named)) {
                        Some(p) => Value::String(p),
                        None => Value::Null,
                    };
                    l.dirty = true;
                }
            }
        }
    }
}

/// The CLI's project root: `$CLAUDE_CONFIG_DIR/projects` when that is set,
/// as the CLI honours it, else `~/.claude/projects`.
pub fn projects_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("CLAUDE_CONFIG_DIR")
        && !dir.trim().is_empty()
    {
        return Some(PathBuf::from(dir).join("projects"));
    }
    crate::usage::claude_dir().map(|d| d.join("projects"))
}

/// The folder name the CLI gives a working directory: every *character*
/// that is not ASCII alphanumeric becomes one `-` (measured: `/private/tmp`
/// → `-private-tmp`, `~/.claude-bridge` → `-Users-…--claude-bridge`,
/// `Application Support` → `Application-Support`).
///
/// This is the one encoding of that path in Nightloom, and it is the CLI's
/// own: the whole-project review of 2026-09-16 (F17) worried that a cwd
/// with a dot or a non-ASCII character might encode differently from what
/// the CLI's init line reports as `memory_paths.auto`, so it was measured
/// (2.1.263, nightshift `m117/`): a cwd ending `…/m117/é.dir_1 ü` got the
/// folder `…-m117---dir-1--` — `é` and `ü` one dash each (not one per
/// UTF-8 byte), `.`, `_` and the space one dash each — which is exactly
/// this function's output, and the folder exists on disk under that name.
/// Callers therefore build `projects_dir()/project_folder(cwd)` (see
/// [`project_dir`]) rather than carrying the init line's path around.
pub fn project_folder(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The CLI's folder for `cwd`: [`projects_dir`] joined with
/// [`project_folder`], or `None` when there is no home directory. The one
/// place the two halves meet, so a caller after the memory file or the
/// session files of a project asks for the folder and never re-encodes.
pub fn project_dir(cwd: &Path) -> Option<PathBuf> {
    projects_dir().map(|p| p.join(project_folder(cwd)))
}

/// Where the session `id` is kept under `projects` ([`projects_dir`]): the
/// folder for `cwd` first, and failing that every project folder, since
/// the cwd the CLI recorded can differ from the one the shell asked for
/// (a symlink, `/tmp` on macOS).
pub fn find(projects: &Path, cwd: &Path, id: &str) -> Result<PathBuf, CliSessionError> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(CliSessionError::Locate(format!(
            "{id:?} is not a Claude Code session id"
        )));
    }
    let name = format!("{id}.jsonl");
    let direct = projects.join(project_folder(cwd)).join(&name);
    if direct.is_file() {
        return Ok(direct);
    }
    for entry in fs::read_dir(projects)?.flatten() {
        let candidate = entry.path().join(&name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(CliSessionError::Locate(format!(
        "Claude Code's file for session {id} is not under {}",
        projects.display()
    )))
}

/// Write `edited` beside `original` under a fresh id, and return the id.
/// `create_new`, so an id collision — or a second writer — fails rather
/// than overwrites; the original is not opened for writing at all.
pub fn write_copy(original: &Path, edited: &CliSession) -> Result<String, CliSessionError> {
    // A dev scratch home never writes into the real home's CLI folders
    // (item 1011): the copy would sit beside his own session.
    if super::dev_guard::foreign_file(original) {
        return Err(CliSessionError::Locate(format!(
            "dev home: {} is in a Claude Code folder outside this home, so no edited copy was written beside it (item 1011)",
            original.display()
        )));
    }
    let id = uuid::Uuid::new_v4().to_string();
    let path = original.with_file_name(format!("{id}.jsonl"));
    let text = edited.render_as(&id);
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)?;
    use std::io::Write;
    file.write_all(text.as_bytes())?;
    file.flush()?;
    // The copy keeps the original's shape (item 758, [`super::flat`]).
    if let Some(from) = original.file_stem().and_then(|s| s.to_str()) {
        super::flat::inherit(from, &id);
    }
    Ok(id)
}

/// One image a tool returned (nightshift backlog 434): a browser
/// screenshot, a zoom, a `Read` of a picture. The stream's translator
/// flattens a structured result to text and names an image `[image]`
/// (`translate::flatten`), and the recorder keeps that text, so the bytes
/// live in one place only — the CLI's own session file — and are read from
/// there when the transcript draws the call, live or reopened.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ToolImage {
    pub media_type: String,
    /// Base64, as the CLI wrote it.
    pub data: String,
}

/// A result's images, and how many were left out by the caps below.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct ToolResultImages {
    pub images: Vec<ToolImage>,
    pub skipped: usize,
}

/// The largest image handed to the window, in base64 characters (~6 MB of
/// image). The API's own cap is 5 MB per image, so a real screenshot is
/// always under it; this is the backstop for a file somebody hand-edited.
pub const TOOL_IMAGE_MAX_CHARS: usize = 8 * 1024 * 1024;
/// The most images drawn for one result; a batch that returns more says so.
pub const TOOL_IMAGES_PER_RESULT: usize = 8;

/// The images of the `tool_result` blocks for `ids` in a CLI session file's
/// text: only base64 sources (a URL source would be a fetch, and nothing
/// here fetches), at most [`TOOL_IMAGES_PER_RESULT`] per result, each at
/// most [`TOOL_IMAGE_MAX_CHARS`]. An id with no image is absent. A result
/// the CLI wrote twice (a resumed or copied session) keeps its first.
pub fn tool_result_images(
    text: &str,
    ids: &[String],
) -> std::collections::HashMap<String, ToolResultImages> {
    let mut out = std::collections::HashMap::new();
    for line in text.lines() {
        // Cheap filters first: most lines carry neither.
        if !line.contains("\"tool_result\"") || !line.contains("\"image\"") {
            continue;
        }
        if !ids.iter().any(|id| line.contains(id.as_str())) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(blocks) = v["message"]["content"].as_array() else {
            continue;
        };
        for b in blocks {
            if b["type"] != "tool_result" {
                continue;
            }
            let Some(id) = b["tool_use_id"].as_str() else {
                continue;
            };
            if !ids.iter().any(|x| x == id) || out.contains_key(id) {
                continue;
            }
            let Some(parts) = b["content"].as_array() else {
                continue;
            };
            let found = images_of(parts);
            if !found.images.is_empty() || found.skipped > 0 {
                out.insert(id.to_string(), found);
            }
        }
    }
    out
}

/// The images of one `tool_result`'s block array, under the caps above —
/// what [`tool_result_images`] reads from a session file's line, and what
/// an aside's translator keeps from its stream (item 1192d: an aside runs
/// `--no-session-persistence`, so its stream is the only copy).
pub fn images_of(parts: &[Value]) -> ToolResultImages {
    let mut found = ToolResultImages::default();
    for p in parts {
        if p["type"] != "image" {
            continue;
        }
        let src = &p["source"];
        let (Some("base64"), Some(media), Some(data)) = (
            src["type"].as_str(),
            src["media_type"].as_str(),
            src["data"].as_str(),
        ) else {
            found.skipped += 1;
            continue;
        };
        if !media.starts_with("image/")
            || data.len() > TOOL_IMAGE_MAX_CHARS
            || found.images.len() >= TOOL_IMAGES_PER_RESULT
        {
            found.skipped += 1;
            continue;
        }
        found.images.push(ToolImage {
            media_type: media.to_string(),
            data: data.to_string(),
        });
    }
    found
}

/// The images for `ids` from the session file at `path` and, for ids it
/// does not hold, from its subagents' files (item 476). Claude Code writes
/// a subagent's own turn — its calls and their results — to
/// `<session id>/subagents/agent-<id>.jsonl` beside the session's file, in
/// the same line shape (observed, CLI 2.1.x), so a screenshot a subagent
/// took is found there. A file that cannot be read is skipped.
pub fn tool_result_images_in(
    path: &Path,
    ids: &[String],
) -> io::Result<std::collections::HashMap<String, ToolResultImages>> {
    let mut out = tool_result_images(&fs::read_to_string(path)?, ids);
    let mut left: Vec<String> = ids
        .iter()
        .filter(|id| !out.contains_key(id.as_str()))
        .cloned()
        .collect();
    if left.is_empty() {
        return Ok(out);
    }
    let dir = path.with_extension("").join("subagents");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(out);
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    files.sort();
    for f in files {
        let Ok(text) = fs::read_to_string(&f) else {
            continue;
        };
        for (id, got) in tool_result_images(&text, &left) {
            out.insert(id, got);
        }
        left.retain(|id| !out.contains_key(id.as_str()));
        if left.is_empty() {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Item 476: a screenshot a subagent took is in its own file under the
    /// session's `subagents/` folder; the main file's results still win,
    /// and an id in neither is absent.
    #[test]
    fn tool_result_images_in_reads_the_subagents_files_too() {
        let dir = std::env::temp_dir().join(format!("nightloom-476-{}", uuid::Uuid::new_v4()));
        let sid = "0ec12560-0000-4000-8000-000000000476";
        fs::create_dir_all(dir.join(sid).join("subagents")).unwrap();
        let line = |id: &str, data: &str| {
            json!({
                "type": "user",
                "isSidechain": true,
                "message": {"role": "user", "content": [{
                    "type": "tool_result",
                    "tool_use_id": id,
                    "content": [{"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": data}}],
                }]},
            })
            .to_string()
        };
        let main = dir.join(format!("{sid}.jsonl"));
        fs::write(&main, line("toolu_top", "QUJD") + "\n").unwrap();
        fs::write(
            dir.join(sid).join("subagents").join("agent-a1.jsonl"),
            line("toolu_sub", "REVG") + "\n" + &line("toolu_top", "WFla") + "\n",
        )
        .unwrap();
        let ids = ["toolu_top", "toolu_sub", "toolu_none"].map(String::from);
        let got = tool_result_images_in(&main, &ids).unwrap();
        assert_eq!(got["toolu_top"].images[0].data, "QUJD");
        assert_eq!(got["toolu_sub"].images[0].data, "REVG");
        assert!(!got.contains_key("toolu_none"));
        // No subagents folder: the main file's answer alone.
        let other = dir.join("other.jsonl");
        fs::write(&other, line("toolu_x", "WA==") + "\n").unwrap();
        let got = tool_result_images_in(&other, &["toolu_x".to_string()]).unwrap();
        assert_eq!(got["toolu_x"].images[0].data, "WA==");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Backlog 434: a browser screenshot's result line, in the shape the
    /// CLI writes (`message.content[].tool_result.content[]`, a base64
    /// image source), dummy bytes; a text-only result and an unasked id
    /// yield nothing, a URL source and an over-cap image count as skipped.
    #[test]
    fn tool_result_images_reads_base64_images_by_id() {
        let shot = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_SHOT","content":[{"type":"text","text":"Took a screenshot"},{"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":"AAAA"}}]}]}}"#;
        let url = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_URL","content":[{"type":"image","source":{"type":"url","url":"https://example.com/x.png"}}]}]}}"#;
        let text_only = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_TXT","content":"no \"image\" here"}]}}"#;
        let other = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_OTHER","content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"BBBB"}}]}]}}"#;
        let big = format!(
            r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_BIG","content":[{{"type":"image","source":{{"type":"base64","media_type":"image/png","data":"{}"}}}}]}}]}}}}"#,
            "A".repeat(TOOL_IMAGE_MAX_CHARS + 1)
        );
        let file = [shot, url, text_only, other, big.as_str()].join("\n");
        let ids: Vec<String> = ["toolu_SHOT", "toolu_URL", "toolu_TXT", "toolu_BIG"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let got = tool_result_images(&file, &ids);
        assert_eq!(
            got["toolu_SHOT"].images,
            vec![ToolImage {
                media_type: "image/jpeg".into(),
                data: "AAAA".into()
            }]
        );
        assert_eq!(got["toolu_SHOT"].skipped, 0);
        assert_eq!(got["toolu_URL"].images.len(), 0);
        assert_eq!(got["toolu_URL"].skipped, 1);
        assert_eq!(got["toolu_BIG"].skipped, 1);
        assert!(!got.contains_key("toolu_TXT"));
        assert!(!got.contains_key("toolu_OTHER"));
    }

    /// A session file built from the *shape* measured on 2.1.263 — the
    /// node types, the fields, the chaining, the bookkeeping lines — with
    /// dummy content. Never a copy of a real file: a real one carries the
    /// user's instructions files, e-mail and system prompt in its
    /// `attachment` nodes. Two turns: "first" answered "one" (thinking +
    /// text), then "second" answered by a tool call, its result, and
    /// "two".
    const SID: &str = "11111111-1111-1111-1111-111111111111";

    fn node(uuid: &str, parent: Option<&str>, kind: &str, extra: Value) -> String {
        let mut o = json!({
            "parentUuid": parent,
            "isSidechain": false,
            "type": kind,
            "uuid": uuid,
            "timestamp": "2026-09-15T22:00:00.000Z",
            "userType": "external",
            "cwd": "/private/tmp/x",
            "sessionId": SID,
            "version": MEASURED_VERSION,
            "gitBranch": "main"
        });
        for (k, v) in extra.as_object().unwrap() {
            o[k] = v.clone();
        }
        serde_json::to_string(&o).unwrap()
    }

    fn user(uuid: &str, parent: Option<&str>, content: Value) -> String {
        node(
            uuid,
            parent,
            "user",
            json!({"message": {"role": "user", "content": content}, "promptSource": "sdk"}),
        )
    }

    fn attachment(uuid: &str, parent: &str, kind: &str) -> String {
        node(
            uuid,
            Some(parent),
            "attachment",
            json!({"attachment": {"type": kind, "text": "dummy"}, "rendered": [{"content": "dummy"}]}),
        )
    }

    fn assistant(uuid: &str, parent: &str, msg: &str, block: Value) -> String {
        node(
            uuid,
            Some(parent),
            "assistant",
            json!({
                "message": {"model": "claude-haiku-4-5-20251001", "id": msg, "type": "message",
                            "role": "assistant", "content": [block], "stop_reason": "end_turn",
                            "usage": {"input_tokens": 10, "output_tokens": 5}},
                "apiBlockIndex": 0,
                "requestId": "req_x"
            }),
        )
    }

    fn fixture() -> String {
        let lines = vec![
            json!({"type": "queue-operation", "operation": "enqueue", "timestamp": "t", "sessionId": SID, "content": "first"}).to_string(),
            json!({"type": "queue-operation", "operation": "dequeue", "timestamp": "t", "sessionId": SID}).to_string(),
            user("u1", None, json!("first")),
            attachment("a1", "u1", "environment"),
            attachment("a2", "a1", "instructions"),
            json!({"type": "file-history-snapshot", "messageId": "u1", "snapshot": {"messageId": "u1", "trackedFileBackups": {}, "timestamp": "t"}, "isSnapshotUpdate": false}).to_string(),
            json!({"type": "atis-latch", "atis": "", "sessionId": SID}).to_string(),
            attachment("a3", "a2", "prompt_snapshot"),
            json!({"type": "last-prompt", "lastPrompt": "first", "leafUuid": "a3", "sessionId": SID}).to_string(),
            assistant("s1", "a3", "msg_1", json!({"type": "thinking", "thinking": "hm", "signature": "sig1"})),
            assistant("s2", "s1", "msg_1", json!({"type": "text", "text": "one"})),
            json!({"type": "last-prompt", "lastPrompt": "first", "leafUuid": "s2", "sessionId": SID}).to_string(),
            json!({"type": "queue-operation", "operation": "enqueue", "timestamp": "t", "sessionId": SID, "content": "second"}).to_string(),
            json!({"type": "queue-operation", "operation": "dequeue", "timestamp": "t", "sessionId": SID}).to_string(),
            user("u2", Some("s2"), json!("second")),
            attachment("a4", "u2", "total_tokens_reminder"),
            json!({"type": "file-history-snapshot", "messageId": "u2", "snapshot": {"messageId": "u2", "trackedFileBackups": {}, "timestamp": "t"}, "isSnapshotUpdate": false}).to_string(),
            assistant("s3", "a4", "msg_2", json!({"type": "thinking", "thinking": "look", "signature": "sig2"})),
            assistant("s4", "s3", "msg_2", json!({"type": "text", "text": "let me look"})),
            assistant("s5", "s4", "msg_2", json!({"type": "tool_use", "id": "toolu_1", "name": "Read", "input": {"file_path": "a.txt"}})),
            user("r1", Some("s5"), json!([{"type": "tool_result", "tool_use_id": "toolu_1", "content": "contents"}])),
            assistant("s6", "r1", "msg_3", json!({"type": "text", "text": "two"})),
            json!({"type": "last-prompt", "lastPrompt": "second", "leafUuid": "s6", "sessionId": SID}).to_string(),
            json!({"type": "mode", "mode": "normal", "sessionId": SID}).to_string(),
        ];
        lines.join("\n") + "\n"
    }

    fn parsed(text: &str) -> Vec<Value> {
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn uuids(text: &str) -> Vec<String> {
        parsed(text)
            .iter()
            .filter_map(|o| o.get("uuid").and_then(Value::as_str).map(str::to_string))
            .collect()
    }

    #[test]
    fn the_fixture_parses_and_counts_two_prompts() {
        let s = CliSession::parse(&fixture()).unwrap();
        assert_eq!(s.id(), SID);
        assert_eq!(s.prompt_count(), 2, "tool results are not prompts");
        assert_eq!(s.chain().len(), 13);
    }

    /// Every line that carried the id carries the new one, and nothing
    /// else about an untouched line changes.
    #[test]
    fn the_id_substitution_reaches_every_line() {
        let s = CliSession::parse(&fixture()).unwrap();
        let out = s.render_as("22222222-2222-2222-2222-222222222222");
        assert!(!out.contains(SID), "{out}");
        let n = out.matches("22222222-2222").count();
        let m = fixture().matches(SID).count();
        assert_eq!(n, m);
        // Untouched lines are byte-identical bar the id.
        let expected = fixture().replace(SID, "22222222-2222-2222-2222-222222222222");
        assert_eq!(out, expected);
    }

    /// The checkpoint's leaf (backlog 104, pass 3): the last node of the
    /// turn on the main chain — the first turn's reply text `s2`, the
    /// second's final text `s6` (past its tool call and result) — and a
    /// turn the file does not have is the usual refusal.
    #[test]
    fn a_turns_leaf_is_its_replys_last_node() {
        let s = CliSession::parse(&fixture()).unwrap();
        assert_eq!(s.turn_leaf_uuid(1).unwrap(), "s2");
        assert_eq!(s.turn_leaf_uuid(0).unwrap(), "s6");
        assert!(s.turn_leaf_uuid(2).is_err());
        // The shape 2.1.280 writes (measured): a `prompt_snapshot`
        // attachment after the reply, the next prompt hanging off it. The
        // leaf is still the reply, not the attachment; and a turn with no
        // reply yet gives its last node.
        let lines = [
            user("u1", None, json!("first")),
            attachment("a1", "u1", "prompt_snapshot"),
            assistant("s1", "a1", "msg_1", json!({"type": "text", "text": "one"})),
            attachment("a2", "s1", "prompt_snapshot"),
            user("u2", Some("a2"), json!("second")),
            attachment("a3", "u2", "total_tokens_reminder"),
        ];
        let s = CliSession::parse(&(lines.join("\n") + "\n")).unwrap();
        assert_eq!(s.turn_leaf_uuid(1).unwrap(), "s1");
        assert_eq!(s.turn_leaf_uuid(0).unwrap(), "a3");
    }

    #[test]
    fn a_user_edit_changes_that_prompt_and_nothing_else() {
        let s = CliSession::parse(&fixture()).unwrap();
        let target = Target::User {
            from_last: 1,
            text: "first".into(),
        };
        let out = s
            .rewrite(&target, "first, edited")
            .unwrap()
            .render_as("new");
        let lines = parsed(&out);
        let u1 = lines.iter().find(|o| o["uuid"] == "u1").unwrap();
        assert_eq!(u1["message"]["content"], "first, edited");
        assert_eq!(u1["sessionId"], "new");
        let u2 = lines.iter().find(|o| o["uuid"] == "u2").unwrap();
        assert_eq!(u2["message"]["content"], "second");
        assert_eq!(uuids(&out), uuids(&fixture()), "no node added or dropped");
        assert_eq!(lines.len(), fixture().lines().count());
    }

    /// Backlog 341: a message sent while subagents ran carries the relay
    /// note in Claude Code's history and not in the chat's log — a Save on
    /// it still finds the turn, and the note goes with the old words.
    #[test]
    fn a_turn_sent_while_subagents_ran_is_found_without_its_relay_note() {
        let note =
            crate::agent::inbox::relay_note(&[("a8bb".into(), "survey June".into())]).unwrap();
        let wire = serde_json::to_string(&format!("second\n\n{note}")).unwrap();
        let text = fixture().replace(r#""content":"second""#, &format!(r#""content":{wire}"#));
        assert_ne!(text, fixture());
        let s = CliSession::parse(&text).unwrap();
        let target = Target::User {
            from_last: 0,
            text: "second".into(),
        };
        let out = s
            .rewrite(&target, "second, edited")
            .unwrap()
            .render_as("new");
        let u2 = parsed(&out)
            .into_iter()
            .find(|o| o["uuid"] == "u2")
            .unwrap();
        assert_eq!(u2["message"]["content"], "second, edited");
        // The words must still match: only the note is set aside.
        let other = Target::User {
            from_last: 0,
            text: "something else".into(),
        };
        assert!(s.rewrite(&other, "x").is_err());
        // With files the words are the first text block, the note at its end.
        let blocks = format!(
            r#""content":[{{"type":"text","text":{wire}}},{{"type":"image","source":{{"type":"base64","media_type":"image/png","data":"AAAA"}}}}]"#
        );
        let s = CliSession::parse(&fixture().replace(r#""content":"second""#, &blocks)).unwrap();
        assert!(s.rewrite(&target, "second, edited").is_ok());
        // A note in the middle of his words is his words.
        assert_eq!(
            without_relay_note("a\n\n[Nightloom: sent while your subagents run — x] b"),
            "a\n\n[Nightloom: sent while your subagents run — x] b"
        );
    }

    /// An attachment turn keeps its image and swaps its caption.
    #[test]
    fn a_user_edit_keeps_attachments() {
        let text = fixture().replace(
            r#""content":"second""#,
            r#""content":[{"type":"text","text":"second"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AAAA"}}]"#,
        );
        let s = CliSession::parse(&text).unwrap();
        let target = Target::User {
            from_last: 0,
            text: "second".into(),
        };
        let out = s.rewrite(&target, "look at this").unwrap().render_as("new");
        let u2 = parsed(&out)
            .into_iter()
            .find(|o| o["uuid"] == "u2")
            .unwrap();
        let blocks = u2["message"]["content"].as_array().unwrap().clone();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["text"], "look at this");
        assert_eq!(blocks[1]["type"], "image");
    }

    /// Item 340: a text attachment travels as a second text block, which
    /// `rewrite` drops (it keeps the first text block only); a words-only
    /// Save therefore goes by `rewrite_user` with the turn's current set,
    /// and the attachment's block stays.
    #[test]
    fn a_words_only_save_keeps_a_text_attachment_when_rebuilt() {
        let doc = nightloom_core::DocumentInput {
            media_type: "text/plain".into(),
            name: "a.txt".into(),
            data: "aGk=".into(),
        };
        let blocks =
            super::super::protocol::user_content("second", &[], std::slice::from_ref(&doc));
        let text = fixture().replace(
            r#""content":"second""#,
            &format!(r#""content":{}"#, serde_json::Value::Array(blocks)),
        );
        let s = CliSession::parse(&text).unwrap();
        let target = Target::User {
            from_last: 0,
            text: "second".into(),
        };
        let content_of = |out: &str| {
            let lines = parsed(out);
            let u2 = lines.iter().find(|o| o["uuid"] == "u2").unwrap();
            u2["message"]["content"].as_array().unwrap().clone()
        };

        let dropped = content_of(&s.rewrite(&target, "new words").unwrap().render_as("a"));
        assert_eq!(
            dropped.len(),
            1,
            "the plain rewrite loses the attachment: {dropped:?}"
        );

        let kept = content_of(
            &s.rewrite_user(&target, "new words", &[], std::slice::from_ref(&doc))
                .unwrap()
                .render_as("b"),
        );
        assert_eq!(kept.len(), 2, "{kept:?}");
        assert_eq!(kept[0]["text"], "new words");
        assert_eq!(kept[1]["type"], "text");
        assert!(kept[1]["text"].as_str().unwrap().contains("hi"));
    }

    /// Item 336: an edit that sets the attachments rebuilds the turn's
    /// node as it would have been sent — the removed image gone, the added
    /// PDF and text file there, the caption first — and touches no other
    /// node. A reply is refused.
    #[test]
    fn a_user_edit_can_replace_the_attachments() {
        let text = fixture().replace(
            r#""content":"second""#,
            r#""content":[{"type":"text","text":"second"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AAAA"}},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"BBBB"}}]"#,
        );
        let s = CliSession::parse(&text).unwrap();
        let target = Target::User {
            from_last: 0,
            text: "second".into(),
        };
        let images = [nightloom_core::ImageInput {
            media_type: "image/png".into(),
            data: "BBBB".into(),
        }];
        let documents = [
            nightloom_core::DocumentInput {
                media_type: "application/pdf".into(),
                name: "notes.pdf".into(),
                data: "JVBERi0=".into(),
            },
            nightloom_core::DocumentInput {
                media_type: "text/plain".into(),
                name: "a.txt".into(),
                data: "aGk=".into(),
            },
        ];
        let out = s
            .rewrite_user(&target, "this one", &images, &documents)
            .unwrap()
            .render_as("new");
        let lines = parsed(&out);
        let u2 = lines.iter().find(|o| o["uuid"] == "u2").unwrap();
        let blocks = u2["message"]["content"].as_array().unwrap().clone();
        assert_eq!(blocks.len(), 4, "{blocks:?}");
        assert_eq!(blocks[0]["text"], "this one");
        assert_eq!(blocks[1]["source"]["data"], "BBBB");
        assert_eq!(blocks[2]["type"], "document");
        assert_eq!(blocks[2]["title"], "notes.pdf");
        assert_eq!(blocks[3]["type"], "text");
        assert!(blocks[3]["text"].as_str().unwrap().contains("hi"));
        let u1 = lines.iter().find(|o| o["uuid"] == "u1").unwrap();
        assert_eq!(u1["message"]["content"], "first");
        assert_eq!(uuids(&out), uuids(&text), "no node added or dropped");

        let reply = Target::Assistant {
            from_last: 1,
            text: "one".into(),
        };
        assert!(s.rewrite_user(&reply, "x", &[], &[]).is_err());
    }

    #[test]
    fn an_assistant_edit_swaps_the_text_and_keeps_the_thinking() {
        let s = CliSession::parse(&fixture()).unwrap();
        let target = Target::Assistant {
            from_last: 1,
            text: "one".into(),
        };
        let out = s.rewrite(&target, "uno").unwrap().render_as("new");
        let lines = parsed(&out);
        let s1 = lines.iter().find(|o| o["uuid"] == "s1").unwrap();
        assert_eq!(s1["message"]["content"][0]["thinking"], "hm");
        assert_eq!(s1["message"]["content"][0]["signature"], "sig1");
        let s2 = lines.iter().find(|o| o["uuid"] == "s2").unwrap();
        assert_eq!(s2["message"]["content"][0]["text"], "uno");
        assert_eq!(uuids(&out), uuids(&fixture()));
    }

    /// A text-only reply is dropped outright and its child re-parented;
    /// a reply with a tool call keeps the call and says the marker.
    #[test]
    fn removal_drops_a_text_reply_and_marks_a_tool_reply() {
        let s = CliSession::parse(&fixture()).unwrap();
        let out = s
            .remove(&Target::Assistant {
                from_last: 1,
                text: "one".into(),
            })
            .unwrap()
            .render_as("new");
        let lines = parsed(&out);
        assert!(lines.iter().all(|o| o["uuid"] != "s1" && o["uuid"] != "s2"));
        let u2 = lines.iter().find(|o| o["uuid"] == "u2").unwrap();
        assert_eq!(u2["parentUuid"], "a3", "re-parented past the dropped reply");
        let leaf: Vec<&Value> = lines
            .iter()
            .filter(|o| o["type"] == "last-prompt")
            .collect();
        assert_eq!(leaf[1]["leafUuid"], "a3", "the leaf pointer follows");

        let out = s
            .remove(&Target::Assistant {
                from_last: 0,
                text: "let me look".into(),
            })
            .unwrap()
            .render_as("new");
        let lines = parsed(&out);
        assert!(lines.iter().all(|o| o["uuid"] != "s3"), "thinking dropped");
        let s4 = lines.iter().find(|o| o["uuid"] == "s4").unwrap();
        assert_eq!(s4["message"]["content"][0]["text"], REMOVED_MARKER);
        assert_eq!(s4["parentUuid"], "a4");
        let s5 = lines.iter().find(|o| o["uuid"] == "s5").unwrap();
        assert_eq!(
            s5["message"]["content"][0]["type"], "tool_use",
            "the call stays"
        );
        let r1 = lines.iter().find(|o| o["uuid"] == "r1").unwrap();
        assert_eq!(r1["parentUuid"], "s5", "the result still answers it");
    }

    #[test]
    fn removing_a_prompt_drops_it_and_its_snapshot() {
        let s = CliSession::parse(&fixture()).unwrap();
        let out = s
            .remove(&Target::User {
                from_last: 0,
                text: "second".into(),
            })
            .unwrap()
            .render_as("new");
        let lines = parsed(&out);
        assert!(lines.iter().all(|o| o["uuid"] != "u2"));
        assert!(lines.iter().all(|o| o["messageId"] != "u2"));
        let a4 = lines.iter().find(|o| o["uuid"] == "a4").unwrap();
        assert_eq!(a4["parentUuid"], "s2");
    }

    /// Item 356, his report: Remove did nothing on a Claude Code chat and
    /// a toast spoke of Claude Code's history. A turn removed from the
    /// CLI's copy is gone from the file but still a live turn in the log,
    /// so the log's count from the newest ran one past the file for every
    /// turn before it, and each later Remove or Edit was refused.
    #[test]
    fn a_second_removal_finds_its_turn_after_the_first_dropped_a_prompt() {
        let s = CliSession::parse(&fixture()).unwrap();
        let copy = s
            .remove(&Target::User {
                from_last: 0,
                text: "second".into(),
            })
            .unwrap();
        assert_eq!(copy.prompt_count(), 1);
        // The log still counts "second" after "first": from_last 1.
        let out = copy
            .remove(&Target::Assistant {
                from_last: 1,
                text: "one".into(),
            })
            .unwrap()
            .render_as("n");
        assert!(
            parsed(&out).iter().all(|o| o["uuid"] != "s2"),
            "the reply went"
        );
        let out = copy
            .remove(&Target::User {
                from_last: 1,
                text: "first".into(),
            })
            .unwrap()
            .render_as("n");
        assert!(parsed(&out).iter().all(|o| o["uuid"] != "u1"));
    }

    /// The other drift (backlog 255's): a message stopped before the CLI
    /// wrote it is a turn in the log alone, so every turn before it was
    /// counted one too far back.
    #[test]
    fn a_turn_the_cli_never_recorded_does_not_misplace_an_edit() {
        let s = CliSession::parse(&fixture()).unwrap();
        // The log: first, second, stopped — "second" is 1 from the newest.
        let out = s
            .rewrite(
                &Target::User {
                    from_last: 1,
                    text: "second".into(),
                },
                "second, reworded",
            )
            .unwrap()
            .render_as("n");
        let u2 = parsed(&out)
            .into_iter()
            .find(|o| o["uuid"] == "u2")
            .unwrap();
        assert_eq!(u2["message"]["content"], "second, reworded");
        let out = s
            .remove(&Target::Assistant {
                from_last: 1,
                text: "two".into(),
            })
            .unwrap()
            .render_as("n");
        assert!(parsed(&out).iter().all(|o| o["uuid"] != "s6"));
        let out = s
            .remove_block(
                &Target::Assistant {
                    from_last: 1,
                    text: "let me look".into(),
                },
                &Block::ToolUse("toolu_1".into()),
            )
            .unwrap()
            .render_as("n");
        assert!(parsed(&out).iter().all(|o| o["uuid"] != "s5"));
        // A text in neither place is still refused, and a wordless reply
        // is never matched outside its counted turn.
        assert!(
            s.remove(&Target::Assistant {
                from_last: 1,
                text: "never said".into(),
            })
            .is_err()
        );
        assert!(
            s.remove(&Target::Assistant {
                from_last: 1,
                text: String::new(),
            })
            .is_err()
        );
    }

    /// Wave 8 review: once the count has drifted, a text that more than
    /// one turn reads is refused, never guessed — the turn nearest the
    /// counted place can be a repeated prompt that is not the one meant.
    #[test]
    fn a_drifted_count_refuses_a_text_two_turns_read() {
        let s = CliSession::parse(&fixture()).unwrap();
        // Both prompts reworded to the same text: "same" twice.
        let s = s
            .rewrite(
                &Target::User {
                    from_last: 1,
                    text: "first".into(),
                },
                "same",
            )
            .unwrap()
            .rewrite(
                &Target::User {
                    from_last: 0,
                    text: "second".into(),
                },
                "same",
            )
            .unwrap();
        // Counted exactly, the turn is taken as before.
        assert!(
            s.remove(&Target::User {
                from_last: 0,
                text: "same".into(),
            })
            .is_ok()
        );
        // Counted one too far back (2 from the newest: before the file's
        // first), the text alone cannot tell the two apart: refused.
        let err = s
            .remove(&Target::User {
                from_last: 2,
                text: "same".into(),
            })
            .unwrap_err();
        assert!(err.to_string().contains("more than once"), "{err}");
    }

    /// The main chain as uuids, with each node's message — what `--resume`
    /// reads; line order and bookkeeping are not part of it.
    fn shape(s: &CliSession) -> Vec<(String, Option<String>, Value)> {
        s.chain()
            .into_iter()
            .map(|i| {
                let l = &s.lines[i];
                (
                    l.uuid().unwrap().to_string(),
                    l.parent().map(str::to_string),
                    l.json.get("message").cloned().unwrap_or(Value::Null),
                )
            })
            .collect()
    }

    /// A restore from the original puts the removed turn back in both of
    /// removal's shapes: the dropped reply (and a dropped prompt) return
    /// with their edges, the marked reply gets its text and thinking
    /// back, and the tree reads as the original did.
    #[test]
    fn a_restore_from_the_original_undoes_both_shapes_of_removal() {
        let original = CliSession::parse(&fixture()).unwrap();
        let before = shape(&original);

        // The dropped text reply.
        let target = Target::Assistant {
            from_last: 1,
            text: "one".into(),
        };
        let removed = CliSession::parse(&original.remove(&target).unwrap().render_as("b")).unwrap();
        assert_eq!(removed.chain().len(), before.len() - 2);
        let restored = removed.restore(&original, &target).unwrap();
        assert_eq!(shape(&restored), before);
        let out = restored.render_as("c");
        assert!(
            !out.contains(SID) && !out.contains("\"sessionId\":\"b\""),
            "one id throughout"
        );

        // The marked tool reply: thinking back, marker gone, call untouched.
        let target = Target::Assistant {
            from_last: 0,
            text: "let me look".into(),
        };
        let removed = CliSession::parse(&original.remove(&target).unwrap().render_as("b")).unwrap();
        let restored = removed.restore(&original, &target).unwrap();
        assert_eq!(shape(&restored), before);
        assert!(!restored.render_as("c").contains(REMOVED_MARKER));

        // A dropped prompt, its snapshot with it.
        let target = Target::User {
            from_last: 0,
            text: "second".into(),
        };
        let removed = CliSession::parse(&original.remove(&target).unwrap().render_as("b")).unwrap();
        assert_eq!(removed.prompt_count(), 1);
        let restored = removed.restore(&original, &target).unwrap();
        assert_eq!(shape(&restored), before);
        assert_eq!(restored.prompt_count(), 2);
        let snapshots = parsed(&restored.render_as("c"))
            .into_iter()
            .filter(|o| o["type"] == "file-history-snapshot" && o["messageId"] == "u2")
            .count();
        assert_eq!(snapshots, 1);

        // A restore of a turn the original does not have is the same
        // refusal a removal of it would be.
        let err = removed
            .restore(
                &original,
                &Target::User {
                    from_last: 0,
                    text: "not this".into(),
                },
            )
            .unwrap_err();
        assert!(err.to_string().contains("reads differently"), "{err}");
    }

    // ---- One block of a reply (nightshift backlog 066, 2026-09-15) ----

    /// The fixture with the first reply split in two text nodes: "one"
    /// then "one more" (`s2b`, under `s2`), the second prompt hanging from
    /// the new node.
    fn fixture_two_texts() -> String {
        let extra = assistant(
            "s2b",
            "s2",
            "msg_1",
            json!({"type": "text", "text": "one more"}),
        );
        let mut lines: Vec<String> = fixture().lines().map(str::to_string).collect();
        let at = lines
            .iter()
            .position(|l| l.contains("\"uuid\":\"s2\""))
            .unwrap();
        lines.insert(at + 1, extra);
        for l in &mut lines {
            if l.contains("\"uuid\":\"u2\"") || l.contains("\"type\":\"last-prompt\"") {
                *l = l.replace("\"parentUuid\":\"s2\"", "\"parentUuid\":\"s2b\"");
                *l = l.replace("\"leafUuid\":\"s2\"", "\"leafUuid\":\"s2b\"");
            }
        }
        lines.join("\n") + "\n"
    }

    /// The n-th text node takes the text and the other text node, the
    /// thinking and the call stay; `rewrite` on a reply is its first text
    /// node and drops nothing now; a count past the reply's text nodes is
    /// a refusal that names the count.
    #[test]
    fn a_block_rewrite_changes_one_text_node_and_keeps_the_rest() {
        let s = CliSession::parse(&fixture_two_texts()).unwrap();
        let target = Target::Assistant {
            from_last: 1,
            text: "oneone more".into(),
        };
        let out = s
            .rewrite_block(&target, 1, "uno más")
            .unwrap()
            .render_as("new");
        let lines = parsed(&out);
        let s2 = lines.iter().find(|o| o["uuid"] == "s2").unwrap();
        assert_eq!(s2["message"]["content"][0]["text"], "one");
        let s2b = lines.iter().find(|o| o["uuid"] == "s2b").unwrap();
        assert_eq!(s2b["message"]["content"][0]["text"], "uno más");
        assert_eq!(
            uuids(&out),
            uuids(&fixture_two_texts()),
            "no node added or dropped"
        );

        let out = s.rewrite(&target, "uno").unwrap().render_as("new");
        let lines = parsed(&out);
        let s2 = lines.iter().find(|o| o["uuid"] == "s2").unwrap();
        assert_eq!(s2["message"]["content"][0]["text"], "uno");
        let s2b = lines.iter().find(|o| o["uuid"] == "s2b").unwrap();
        assert_eq!(
            s2b["message"]["content"][0]["text"], "one more",
            "the other text node stays"
        );
        assert_eq!(uuids(&out), uuids(&fixture_two_texts()));

        let err = s.rewrite_block(&target, 2, "x").unwrap_err();
        assert!(err.to_string().contains("has 2 text blocks"), "{err}");
    }

    /// Nightshift item 252, the shape of Stuart 9's first reply: a long
    /// agentic turn whose rounds mostly have no text, a background
    /// subagent's `<task-notification>` arriving mid-turn as a user node,
    /// and one API message whose two calls the log records as two rounds.
    fn fixture_agentic() -> String {
        let note = node(
            "n1",
            Some("r1"),
            "user",
            json!({"message": {"role": "user", "content": "<task-notification>\n<task-id>x</task-id>\n</task-notification>"},
                   "origin": {"kind": "task-notification"}, "promptSource": "sdk"}),
        );
        let lines = vec![
            user("u1", None, json!("go deep")),
            assistant(
                "s1",
                "u1",
                "msg_1",
                json!({"type": "text", "text": "starting"}),
            ),
            assistant(
                "s2",
                "s1",
                "msg_1",
                json!({"type": "tool_use", "id": "t1", "name": "Agent", "input": {}}),
            ),
            user(
                "r1",
                Some("s2"),
                json!([{"type": "tool_result", "tool_use_id": "t1", "content": "launched"}]),
            ),
            note,
            assistant(
                "s3",
                "n1",
                "msg_2",
                json!({"type": "tool_use", "id": "t2", "name": "Read", "input": {}}),
            ),
            user(
                "r2",
                Some("s3"),
                json!([{"type": "tool_result", "tool_use_id": "t2", "content": "a"}]),
            ),
            assistant(
                "s4",
                "r2",
                "msg_3",
                json!({"type": "tool_use", "id": "t3", "name": "Read", "input": {}}),
            ),
            user(
                "r3",
                Some("s4"),
                json!([{"type": "tool_result", "tool_use_id": "t3", "content": "b"}]),
            ),
            assistant("s5", "r3", "msg_4", json!({"type": "text", "text": "then"})),
            assistant(
                "s6",
                "s5",
                "msg_4",
                json!({"type": "tool_use", "id": "t4", "name": "Read", "input": {}}),
            ),
            user(
                "r4",
                Some("s6"),
                json!([{"type": "tool_result", "tool_use_id": "t4", "content": "c"}]),
            ),
            assistant(
                "s7",
                "r4",
                "msg_4",
                json!({"type": "tool_use", "id": "t5", "name": "Read", "input": {}}),
            ),
            user(
                "r5",
                Some("s7"),
                json!([{"type": "tool_result", "tool_use_id": "t5", "content": "d"}]),
            ),
            assistant("s8", "r5", "msg_5", json!({"type": "text", "text": "done"})),
        ];
        lines.join("\n") + "\n"
    }

    #[test]
    fn a_call_in_a_long_agentic_reply_is_removed_by_its_id() {
        let cli = CliSession::parse(&fixture_agentic()).unwrap();
        // The notification is not a prompt he typed.
        assert_eq!(cli.prompt_count(), 1);
        let gone = |text: &str, id: &str| -> Vec<Value> {
            let target = Target::Assistant {
                from_last: 0,
                text: text.into(),
            };
            let out = cli
                .remove_block(&target, &Block::ToolUse(id.into()))
                .unwrap()
                .render_as("b");
            parsed(&out)
        };
        // After the notification, and in a round with no text: two such
        // rounds (t2, t3) read the same, so only the id tells them apart.
        let lines = gone("", "t3");
        assert!(lines.iter().all(|o| o["uuid"] != "s4" && o["uuid"] != "r3"));
        assert!(lines.iter().any(|o| o["uuid"] == "s3"), "t2 stays");
        // The second call of one message, which the log holds as a round
        // of its own with no text.
        let lines = gone("", "t5");
        assert!(lines.iter().all(|o| o["uuid"] != "s7" && o["uuid"] != "r5"));
        assert!(lines.iter().any(|o| o["uuid"] == "s6"), "t4 stays");
        // A round whose text is not in the call's reply is refused.
        let target = Target::Assistant {
            from_last: 0,
            text: "something else".into(),
        };
        assert!(
            cli.remove_block(&target, &Block::ToolUse("t2".into()))
                .is_err()
        );
        // By text alone, two text-less rounds are ambiguous: refused, not
        // the first one taken.
        let blank = Target::Assistant {
            from_last: 0,
            text: String::new(),
        };
        let err = cli.remove(&blank).unwrap_err().to_string();
        assert!(err.contains("more than one reply"), "{err}");
    }

    /// A call goes with the node holding its result, the reply's text and
    /// thinking staying and the next reply re-parented past both; a text
    /// node goes alone; the restore from the original puts either back and
    /// the tree reads as it did; a shared result node keeps its place with
    /// the one result taken out, and gets it back.
    #[test]
    fn a_block_removal_drops_a_call_with_its_result_or_one_text_node() {
        let original = CliSession::parse(&fixture()).unwrap();
        let before = shape(&original);
        let target = Target::Assistant {
            from_last: 0,
            text: "let me look".into(),
        };
        let call = Block::ToolUse("toolu_1".into());
        let out = original
            .remove_block(&target, &call)
            .unwrap()
            .render_as("b");
        let lines = parsed(&out);
        assert!(lines.iter().all(|o| o["uuid"] != "s5"), "the call is gone");
        assert!(
            lines.iter().all(|o| o["uuid"] != "r1"),
            "its result with it"
        );
        let s4 = lines.iter().find(|o| o["uuid"] == "s4").unwrap();
        assert_eq!(s4["message"]["content"][0]["text"], "let me look");
        assert!(lines.iter().any(|o| o["uuid"] == "s3"), "thinking stays");
        let s6 = lines.iter().find(|o| o["uuid"] == "s6").unwrap();
        assert_eq!(s6["parentUuid"], "s4", "the next reply hangs from the text");
        let removed = CliSession::parse(&out).unwrap();
        let restored = removed.restore_block(&original, &target, &call).unwrap();
        assert_eq!(shape(&restored), before);

        // A text node alone.
        let text = Block::Text(0);
        let out = original
            .remove_block(&target, &text)
            .unwrap()
            .render_as("b");
        let lines = parsed(&out);
        assert!(lines.iter().all(|o| o["uuid"] != "s4"));
        let s5 = lines.iter().find(|o| o["uuid"] == "s5").unwrap();
        assert_eq!(s5["parentUuid"], "s3", "the call hangs from the thinking");
        let removed = CliSession::parse(&out).unwrap();
        let restored = removed.restore_block(&original, &target, &text).unwrap();
        assert_eq!(shape(&restored), before);

        // A result that shares its node: the node stays, one result out.
        let shared = fixture().replace(
            r#"[{"content":"contents","tool_use_id":"toolu_1","type":"tool_result"}]"#,
            r#"[{"content":"contents","tool_use_id":"toolu_1","type":"tool_result"},{"content":"other","tool_use_id":"toolu_2","type":"tool_result"}]"#,
        );
        assert_ne!(shared, fixture(), "the fixture's result line was found");
        let original = CliSession::parse(&shared).unwrap();
        let before = shape(&original);
        let out = original
            .remove_block(&target, &call)
            .unwrap()
            .render_as("b");
        let lines = parsed(&out);
        let r1 = lines.iter().find(|o| o["uuid"] == "r1").unwrap();
        let results = r1["message"]["content"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["tool_use_id"], "toolu_2");
        assert!(lines.iter().all(|o| o["uuid"] != "s5"));
        let removed = CliSession::parse(&out).unwrap();
        let restored = removed.restore_block(&original, &target, &call).unwrap();
        assert_eq!(shape(&restored), before);

        // A call the file does not have.
        let err = original
            .remove_block(&target, &Block::ToolUse("toolu_9".into()))
            .unwrap_err();
        assert!(
            err.to_string().contains("not in Claude Code's history"),
            "{err}"
        );
    }

    /// Backlog 255: the cut finds the turn by its text. A turn the CLI
    /// never recorded (stopped before it was written) no longer shifts the
    /// cut onto the turn before it.
    #[test]
    fn truncation_by_text_skips_a_turn_the_cli_never_recorded() {
        let s = CliSession::parse(&fixture()).unwrap();
        let by_count = uuids(&s.truncate(0).unwrap().unwrap().render_as("n"));
        let t = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();

        // The plain case agrees with the count.
        let out = s.truncate_by_text(&t(&["second"]), Some("first")).unwrap();
        assert_eq!(uuids(&out.unwrap().render_as("n")), by_count);

        // Stuart 9: the log has first, second, then a stopped message the
        // CLI never wrote. Rewinding it leaves the CLI's history whole —
        // the count cut "second" away.
        let out = s
            .truncate_by_text(&t(&["stopped"]), Some("second"))
            .unwrap()
            .unwrap();
        assert_eq!(out.prompt_count(), 2);
        assert_eq!(uuids(&out.render_as("n")), uuids(&fixture()));

        // An unrecorded turn before a recorded one: the cut lands on the
        // recorded one.
        let out = s
            .truncate_by_text(&t(&["stopped", "second"]), Some("first"))
            .unwrap();
        assert_eq!(uuids(&out.unwrap().render_as("n")), by_count);

        // Cutting at the oldest prompt leaves nothing to resume.
        assert!(
            s.truncate_by_text(&t(&["first", "second"]), None)
                .unwrap()
                .is_none()
        );

        // ~~None of the turns in the file, and the file does not end at the
        // turn before them: refuse rather than guess.~~ (2026-10-13, item
        // 363) Nothing in the file is being rewound, so the copy keeps it
        // through the turn before them: cut at the prompt after "first".
        let out = s
            .truncate_by_text(&t(&["stopped"]), Some("first"))
            .unwrap()
            .unwrap();
        assert_eq!(uuids(&out.render_as("n")), by_count);
        // And whole when the turn before is not in it either.
        let out = s
            .truncate_by_text(&t(&["stopped"]), Some("never sent here"))
            .unwrap()
            .unwrap();
        assert_eq!(uuids(&out.render_as("n")), uuids(&fixture()));
    }

    /// Item 363, his chat by shape: the first prompt was stopped before the
    /// CLI wrote it, leaving its attachments and the CLI's own
    /// `[Request interrupted by user]` line. Editing that first message
    /// (no turn before it) refused; it now starts fresh.
    #[test]
    fn rewinding_a_first_message_the_cli_never_wrote_starts_fresh() {
        let lines = [
            attachment("a1", "a0", "environment").replace(r#""parentUuid":"a0""#, r#""parentUuid":null"#),
            attachment("a2", "a1", "instructions"),
            user("i1", Some("a2"), json!([{"type": "text", "text": "[Request interrupted by user]"}])),
            json!({"type": "last-prompt", "lastPrompt": "Lecture 4 & 5", "leafUuid": "i1", "sessionId": SID}).to_string(),
        ];
        let s = CliSession::parse(&(lines.join("\n") + "\n")).unwrap();
        assert_eq!(
            s.prompt_count(),
            0,
            "the stop marker is not a prompt he typed"
        );
        let t = vec!["Lecture 4 & 5".to_string()];
        assert!(s.truncate_by_text(&t, None).unwrap().is_none());
        // A first message the file does have, and anything else in it: the
        // cut at the log's first turn leaves nothing before it either.
        let f = CliSession::parse(&fixture()).unwrap();
        assert!(f.truncate_by_text(&t, None).unwrap().is_none());
    }

    /// Item 361's patch note: a Stop mid-conversation leaves the CLI's
    /// marker after his prompt; counted as a prompt, it put every turn
    /// before the Stop one further from the newest.
    #[test]
    fn a_stop_marker_does_not_count_as_a_turn() {
        // A third prompt, stopped: the CLI writes its marker under it.
        let text = fixture()
            + &user("u3", Some("s6"), json!("third"))
            + "\n"
            + &user(
                "x1",
                Some("u3"),
                json!([{"type": "text", "text": "[Request interrupted by user]"}]),
            )
            + "\n";
        let s = CliSession::parse(&text).unwrap();
        assert_eq!(s.prompt_count(), 3, "first, second, third; not the marker");
        // "first" is two before the newest, and the count alone finds it.
        let first = Target::User {
            from_last: 2,
            text: "first".into(),
        };
        assert_eq!(s.prompts()[0], s.prompt_from_last(2).unwrap());
        assert!(s.rewrite(&first, "first, again").is_ok());
    }

    /// Item 1264, his chat d2b1b57f by shape: every prompt the CLI holds
    /// carries a wire-only note after his words (`<recently-edited>`,
    /// `<prompt-layer-update>`), which the log never has. The rewind
    /// matched neither the turn nor the one before by exact text and
    /// copied the file whole, so the model still read the rewound turn.
    #[test]
    fn a_rewind_finds_turns_that_carry_wire_notes() {
        let wrap = |text: &str, note: &str| format!("{text}\n\n{note}");
        let wrapped = fixture()
            .replacen(
                &user("u1", None, json!("first")),
                &user(
                    "u1",
                    None,
                    json!(wrap(
                        "first",
                        "<recently-edited>\nnotes/a.md (1 h ago)\n</recently-edited>"
                    )),
                ),
                1,
            )
            .replacen(
                &user("u2", Some("s2"), json!("second")),
                &user(
                    "u2",
                    Some("s2"),
                    json!(wrap(
                        "second",
                        "<prompt-layer-update>\n- was\n+ is\n</prompt-layer-update>"
                    )),
                ),
                1,
            );
        let s = CliSession::parse(&wrapped).unwrap();
        assert_eq!(s.prompt_count(), 2);
        let t = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let by_count = uuids(&s.truncate(0).unwrap().unwrap().render_as("n"));
        let whole = uuids(&wrapped);

        // The cut lands before "second" (it was the whole file, the
        // rewound turn kept).
        let out = s
            .truncate_by_text(&t(&["second"]), Some("first"))
            .unwrap()
            .unwrap();
        assert_ne!(uuids(&out.render_as("n")), whole, "the rewound turn stayed");
        assert_eq!(uuids(&out.render_as("n")), by_count);
        assert_eq!(out.prompt_count(), 1);
        // Cutting at the first leaves nothing to resume.
        assert!(
            s.truncate_by_text(&t(&["first", "second"]), None)
                .unwrap()
                .is_none()
        );
        // A turn the CLI never recorded, found by the wrapped turn before.
        let out = s
            .truncate_by_text(&t(&["stopped"]), Some("first"))
            .unwrap()
            .unwrap();
        assert_eq!(uuids(&out.render_as("n")), by_count);
        // Edit and remove find the wrapped prompt too.
        let second = Target::User {
            from_last: 0,
            text: "second".into(),
        };
        assert!(s.rewrite(&second, "second, again").is_ok());
        let off_count = Target::User {
            from_last: 5,
            text: "second".into(),
        };
        assert!(s.rewrite(&off_count, "second, again").is_ok());
    }

    /// Item 1264: what counts as a wire note around his words — a blank
    /// line on each side — and an exact reading outranks a wrapped one.
    #[test]
    fn wire_notes_are_set_off_by_a_blank_line() {
        assert!(wire_wrapped(
            "hi\n\n<recently-edited>x</recently-edited>",
            "hi"
        ));
        assert!(wire_wrapped("brief\n---\n\nhi\n\n(Nightloom: note.)", "hi"));
        assert!(wire_wrapped("hi \n\n<n>", "hi"));
        assert!(!wire_wrapped("hi there", "hi"));
        assert!(!wire_wrapped("hi\nmore of his words", "hi"));
        assert!(!wire_wrapped("hi", "hi"), "equal is the exact reading's");
        assert!(!wire_wrapped("anything", ""));

        // He typed "first" and, later, "first" plus a paragraph of his
        // own: the exact one is the turn meant.
        let text = fixture().replacen(
            &user("u2", Some("s2"), json!("second")),
            &user("u2", Some("s2"), json!("first\n\nand more of his own")),
            1,
        );
        let s = CliSession::parse(&text).unwrap();
        let prompts = s.prompts();
        assert_eq!(s.prompts_reading(&prompts, "first"), vec![prompts[0]]);
    }

    /// Backlog 255: two prompts reading the same are told apart by how
    /// many of that text the log has from the cut on, counted from the
    /// newest; more in the log than in the file refuses.
    #[test]
    fn truncation_by_text_counts_identical_prompts_from_the_newest() {
        let same = fixture().replace("\"second\"", "\"first\"");
        let s = CliSession::parse(&same).unwrap();
        assert_eq!(s.prompt_count(), 2);
        let t = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let by_count = uuids(&s.truncate(0).unwrap().unwrap().render_as("n"));

        let out = s.truncate_by_text(&t(&["first"]), Some("first")).unwrap();
        assert_eq!(uuids(&out.unwrap().render_as("n")), by_count);
        assert!(
            s.truncate_by_text(&t(&["first", "first"]), None)
                .unwrap()
                .is_none()
        );
        let err = s
            .truncate_by_text(&t(&["first", "first", "first"]), None)
            .unwrap_err();
        assert!(err.to_string().contains("not clear"), "{err}");
    }

    /// The cut drops the prompt, everything under it, and the bookkeeping
    /// that named any of it; what is left ends at the turn before.
    #[test]
    fn truncation_cuts_before_the_prompt_with_its_bookkeeping() {
        let s = CliSession::parse(&fixture()).unwrap();
        let out = s.truncate(0).unwrap().unwrap().render_as("new");
        let lines = parsed(&out);
        assert_eq!(uuids(&out), ["u1", "a1", "a2", "a3", "s1", "s2"]);
        assert!(lines.iter().all(|o| o["messageId"] != "u2"));
        assert!(lines.iter().all(|o| o["leafUuid"] != "s6"));
        assert!(
            lines.iter().all(|o| o["type"] != "mode"),
            "trailing bookkeeping goes"
        );
        let queued: Vec<&Value> = lines
            .iter()
            .filter(|o| o["type"] == "queue-operation")
            .collect();
        assert_eq!(
            queued.len(),
            2,
            "the second prompt's pair goes, the first's stays"
        );
        assert_eq!(queued[0]["content"], "first");
        assert_eq!(lines.last().unwrap()["leafUuid"], "s2");
        assert_eq!(s.truncate(0).unwrap().unwrap().prompt_count(), 1);
        // Cutting at the first prompt, or before the file's history
        // begins, leaves no conversation to resume.
        assert!(s.truncate(1).unwrap().is_none());
        assert!(s.truncate(2).unwrap().is_none());
    }

    #[test]
    fn refusals_name_the_reason() {
        // A version from another major.
        let text = fixture().replace(MEASURED_VERSION, "3.0.1");
        let err = CliSession::parse(&text).unwrap_err().to_string();
        assert!(err.contains("shape Nightloom does not know"), "{err}");
        assert!(err.contains("3.0.1"), "{err}");
        // A minor step is not a refusal.
        let text = fixture().replace(MEASURED_VERSION, "2.2.0");
        assert!(CliSession::parse(&text).is_ok());
        // The first node without a parent key.
        let text = fixture().replace(r#""parentUuid":null,"#, "");
        assert!(CliSession::parse(&text).is_err());
        // A line that is not JSON.
        assert!(CliSession::parse("{}\nnot json\n").is_err());
        // No nodes at all.
        assert!(CliSession::parse(r#"{"type":"mode","mode":"normal"}"#).is_err());

        // The right shape, the wrong turn.
        let s = CliSession::parse(&fixture()).unwrap();
        let err = s
            .rewrite(
                &Target::User {
                    from_last: 5,
                    text: "x".into(),
                },
                "y",
            )
            .unwrap_err()
            .to_string();
        assert!(err.contains("not in Claude Code's history"), "{err}");
        let err = s
            .rewrite(
                &Target::User {
                    from_last: 0,
                    text: "something else".into(),
                },
                "y",
            )
            .unwrap_err()
            .to_string();
        assert!(err.contains("reads differently"), "{err}");
        assert!(
            s.rewrite(
                &Target::Assistant {
                    from_last: 0,
                    text: "not said".into()
                },
                "y"
            )
            .is_err()
        );
    }

    #[test]
    fn the_project_folder_is_the_cwd_with_every_other_byte_dashed() {
        assert_eq!(project_folder(Path::new("/private/tmp")), "-private-tmp");
        assert_eq!(
            project_folder(Path::new("/Users/a/.claude-bridge workdir")),
            "-Users-a--claude-bridge-workdir"
        );
    }

    /// The measured pair from `m117/` (F17): a non-ASCII character is one
    /// dash, not one per byte, and a dot, an underscore and a space are one
    /// each — so the folder Nightloom computes is the one the CLI's init
    /// line names in `memory_paths.auto`.
    #[test]
    fn the_project_folder_matches_the_clis_own_encoding_on_a_dotted_non_ascii_cwd() {
        let cwd = "/private/tmp/claude-501/-Users-swaraagsistla-Documents-ComputerScience-Nightloom-nightshift-code/885ac8f6-2f89-4d49-9d63-0d1e84fd58d1/scratchpad/m117/é.dir_1 ü";
        let measured = "-private-tmp-claude-501--Users-swaraagsistla-Documents-ComputerScience-Nightloom-nightshift-code-885ac8f6-2f89-4d49-9d63-0d1e84fd58d1-scratchpad-m117---dir-1--";
        assert_eq!(project_folder(Path::new(cwd)), measured);
        let dir = project_dir(Path::new(cwd)).expect("a home directory");
        assert_eq!(dir.file_name().unwrap().to_string_lossy(), measured);
        assert_eq!(dir.parent(), projects_dir().as_deref());
    }

    /// Item 1011: on a dev scratch home, no edited copy is written beside
    /// a session in a folder of the real home's; beside its own it is.
    #[test]
    fn a_dev_home_writes_no_copy_beside_his_session() {
        let (_t, scope, real_dir, own_dir) = super::super::dev_guard::tests::layout();
        let _g = super::super::dev_guard::test_scope(scope);
        let s = CliSession::parse(&fixture()).unwrap();
        let his = real_dir.join("bf71e603-aaaa.jsonl");
        let before = fs::read_dir(&real_dir).unwrap().count();
        let err = write_copy(&his, &s).unwrap_err();
        assert!(err.to_string().contains("item 1011"), "{err}");
        assert_eq!(
            fs::read_dir(&real_dir).unwrap().count(),
            before,
            "nothing written"
        );
        assert!(write_copy(&own_dir.join("0e1-own.jsonl"), &s).is_ok());
    }

    #[test]
    fn a_copy_is_written_beside_the_original_and_the_original_is_untouched() {
        let dir = std::env::temp_dir().join(format!("nightloom-cli-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let original = dir.join(format!("{SID}.jsonl"));
        fs::write(&original, fixture()).unwrap();
        let before = fs::read(&original).unwrap();
        let s = CliSession::parse(&fixture()).unwrap();
        let edited = s
            .rewrite(
                &Target::User {
                    from_last: 0,
                    text: "second".into(),
                },
                "second, edited",
            )
            .unwrap();
        let id = write_copy(&original, &edited).unwrap();
        assert_ne!(id, SID);
        let copy = fs::read_to_string(dir.join(format!("{id}.jsonl"))).unwrap();
        assert!(copy.contains(&format!("\"sessionId\":\"{id}\"")));
        assert!(copy.contains("second, edited"));
        assert!(!copy.contains(SID));
        assert_eq!(fs::read(&original).unwrap(), before);
        // The copy parses back as a session of its own.
        assert_eq!(CliSession::parse(&copy).unwrap().id(), id);
        fs::remove_dir_all(&dir).ok();
    }

    /// The file is found under the cwd's own folder, and under any other
    /// project folder when the cwd the CLI recorded differs.
    #[test]
    fn a_session_file_is_found_by_its_cwd_or_by_a_scan() {
        let projects =
            std::env::temp_dir().join(format!("nightloom-projects-{}", uuid::Uuid::new_v4()));
        let cwd = Path::new("/private/tmp/work dir");
        let own = projects.join(project_folder(cwd));
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("aaaa-1.jsonl"), fixture()).unwrap();
        let other = projects.join("-elsewhere");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("bbbb-2.jsonl"), fixture()).unwrap();

        assert_eq!(
            find(&projects, cwd, "aaaa-1").unwrap(),
            own.join("aaaa-1.jsonl")
        );
        assert_eq!(
            find(&projects, cwd, "bbbb-2").unwrap(),
            other.join("bbbb-2.jsonl")
        );
        assert!(find(&projects, cwd, "cccc-3").is_err());
        assert!(find(&projects, cwd, "../x").is_err(), "not a path");
        fs::remove_dir_all(&projects).ok();
    }
}
