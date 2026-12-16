//! Telemetry for his Compact (nightshift item 1062): enough on every
//! compaction, every undo and every turn after a compaction to judge over
//! days how well the custom compact (item 1058) works — and to re-run a
//! future compaction design on the same inputs and compare.
//!
//! On by default, nothing to enable. Where it lives (all under the
//! Nightloom home, `~/.nightloom`, never in a project folder):
//!
//! ```text
//! telemetry/compact/index.jsonl                       one line per compaction and per undo, every chat
//! telemetry/compact/chats/<chat>/events.jsonl         that chat's compactions, undos and turns after a compaction
//! telemetry/compact/chats/<chat>/compactions/<n>/     compaction n's full inputs and outputs, kept forever
//!     (record, span, request, reply, ledger, seed, meta.json, and session.jsonl: the source CLI session copied whole)
//! ```
//!
//! Every file is append-only; nothing here prunes or rewrites. Read it with
//! `nightloom compact-report [--since 3d|2026-12-01]` ([`report`]).
//!
//! What is never stored: his message text (only its length and the
//! dissatisfaction flags a fixed regex raised), secrets, and anything of an
//! incognito or ephemeral chat ([`may_record`]). The archive keeps what the
//! record and the ledger already hold (both derived from the chat by code
//! and Sonnet), plus the request and reply around them.

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use nightloom_core::{ChatMode, CompactMark, ContentBlock, Session, SessionEvent, Usage};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// `~/.nightloom/telemetry/compact` (or under `NIGHTLOOM_HOME`).
pub fn default_dir() -> Option<PathBuf> {
    crate::project::config_dir().map(|c| c.join("telemetry").join("compact"))
}

/// Only an ordinary chat is ever recorded: an incognito or ephemeral chat
/// leaves nothing here (spec 1062).
pub fn may_record(mode: ChatMode) -> bool {
    mode == ChatMode::Normal
}

fn safe(chat: &str) -> String {
    chat.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// One chat's telemetry folder.
pub fn chat_dir(dir: &Path, chat: &str) -> PathBuf {
    dir.join("chats").join(safe(chat))
}

/// Where compaction `n` of `chat` keeps its inputs and outputs; a failed
/// attempt gets its own folder beside the numbered ones.
pub fn archive_dir(dir: &Path, chat: &str, n: usize, ok: bool, at: DateTime<Utc>) -> PathBuf {
    let name = if ok {
        n.to_string()
    } else {
        format!("{n}-failed-{}", at.format("%Y%m%dT%H%M%SZ"))
    };
    chat_dir(dir, chat).join("compactions").join(name)
}

/// sha256 as lowercase hex.
pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The Sonnet ledger request's own figures.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Request {
    pub model: Option<String>,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: Option<f64>,
    pub latency_ms: u64,
}

impl Request {
    pub fn from_usage(model: Option<String>, u: &Usage, cost: Option<f64>, ms: u64) -> Self {
        Self {
            model,
            input_tokens: u.input_tokens,
            cache_read_tokens: u.cache_read_tokens.unwrap_or(0),
            cache_write_tokens: u.cache_write_tokens.unwrap_or(0),
            output_tokens: u.output_tokens,
            cost_usd: cost,
            latency_ms: ms,
        }
    }
}

/// One compaction, done or failed.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CompactionLine {
    pub at: DateTime<Utc>,
    pub chat: String,
    #[serde(default)]
    pub workspace: String,
    /// The chat's model (its newest reply's).
    pub model: Option<String>,
    pub engine: String,
    /// `click` (his), `auto-cold` or `fly` (automatic, coming next).
    pub trigger: String,
    /// `mac`, `aside` or `phone`.
    pub surface: String,
    /// The newest reply's context when compacted.
    pub context_before: u64,
    /// `record.txt` after this compaction: bytes and turns.
    pub record_bytes: u64,
    pub record_turns: u32,
    /// The turns this compaction added to the record.
    pub span_turns: u32,
    pub ledger_chars: usize,
    pub ledger_bytes: usize,
    /// Each ledger section's heading and its non-empty lines.
    pub ledger_sections: Vec<(String, usize)>,
    /// His messages carried in the seed (all of them, every compaction).
    pub his_carried: usize,
    /// The seed (the next request's opening text) in characters.
    pub seed_chars: usize,
    pub request: Request,
    pub ok: bool,
    pub reason: Option<String>,
    /// 1st, 2nd… compaction of this chat (a failed one: the number it would have had).
    pub n: usize,
    pub merge: bool,
    /// The CLI session it left, and the record's last turn id.
    pub from_session: String,
    pub turn: Option<String>,
    /// Whole time from his click to the files written.
    pub total_ms: u64,
    /// The compaction's archive folder, when one was written.
    pub archive: Option<String>,
    /// Item 1063: ledger requests after the first (an automatic compaction
    /// asks once more when the first reply is refused or fails).
    #[serde(default)]
    pub retries: u32,
    /// Item 1063: the kept reply had all five sections (fix A's check; on
    /// his click it is recorded but not enforced).
    #[serde(default)]
    pub sections_ok: bool,
    /// Item 1063: files in the code-written working set (fix B).
    #[serde(default)]
    pub working_set: usize,
    /// Item 1156: the seed carried the last exchange word for word (its
    /// section 8); `None` on a line written before that build.
    #[serde(default)]
    pub tail_kept: Option<bool>,
    /// The section's characters as carried, his message's and the reply's
    /// before any cut, and whether either was cut to head and tail.
    #[serde(default)]
    pub tail_chars: usize,
    #[serde(default)]
    pub tail_his_chars: usize,
    #[serde(default)]
    pub tail_reply_chars: usize,
    #[serde(default)]
    pub tail_cut: bool,
}

impl CompactionLine {
    /// Item 1156: the last exchange's figures (`None`: no section 8).
    pub fn note_tail(&mut self, tail: Option<&crate::compact_ledger::Tail>) {
        self.tail_kept = Some(tail.is_some());
        if let Some(t) = tail {
            self.tail_chars = t.text.chars().count();
            self.tail_his_chars = t.his_chars;
            self.tail_reply_chars = t.reply_chars;
            self.tail_cut = t.cut;
        }
    }
}

/// One "Continue from the full chat instead".
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct UndoLine {
    pub at: DateTime<Utc>,
    pub chat: String,
    /// The compaction undone: its number, when it was made, how long ago.
    pub n: usize,
    pub compacted_at: Option<DateTime<Utc>>,
    pub after_secs: Option<i64>,
    /// His messages sent while the chat lived on that compaction.
    pub turns_while_compacted: usize,
}

/// One turn on a compacted chat (from the compaction to the next one or
/// the undo).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TurnLine {
    pub at: DateTime<Utc>,
    pub chat: String,
    /// The compaction the chat lived on, and this turn's place after it (1 = the seeded first).
    pub n: usize,
    pub nth: usize,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    /// The newest round's prompt + output: what the next request carries.
    pub context: u64,
    pub cost_usd: Option<f64>,
    pub latency_ms: u64,
    /// Tool calls on `record.txt`: searches (Grep, Glob, grep/rg in Bash) and reads.
    pub record_searches: usize,
    pub record_reads: usize,
    /// search_chats / read_chat calls (the seed names them too).
    pub chat_searches: usize,
    /// The reply names a record turn id (`T0123`).
    pub cites_turn: bool,
    /// His message that opened this turn: its length and the flags it raised
    /// (for turn 2 on, his message after the previous reply).
    pub his_chars: usize,
    pub flags: Vec<String>,
    /// `ok`, `error` or `stopped`.
    pub outcome: String,
    /// Item 1156: what his message answers, by 1156a's rules
    /// (`notes/research/1156/mine.py` `classify`, ported in [`answer_kind`]):
    /// `NUMBERED_ANSWERS`, `BARE_OK`, `CONTINUE`, `PICK_OPTION`,
    /// `PASTED_WORK_TO_GRADE`, `PLAN_OR_STEP_REF`, `DRAFT_EDIT`, `CORRECTION`;
    /// `None` when no rule fires (or a line from before the build).
    #[serde(default)]
    pub answers: Option<String>,
    /// His message was short (at most [`TERSE_CHARS`]), the exam case's shape.
    #[serde(default)]
    pub terse: bool,
    /// Item 1156: signs his message says the previous reply missed
    /// ([`miss_labels`]): `correction`, `complaint`, `confused`, `repeat`.
    #[serde(default)]
    pub miss: Vec<String>,
    /// The line was labelled by the 1156 build (old lines read as `false`).
    #[serde(default)]
    pub labelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Line {
    Compaction(Box<CompactionLine>),
    Undo(UndoLine),
    Turn(TurnLine),
}

impl Line {
    fn chat(&self) -> &str {
        match self {
            Line::Compaction(l) => &l.chat,
            Line::Undo(l) => &l.chat,
            Line::Turn(l) => &l.chat,
        }
    }
    pub fn at(&self) -> DateTime<Utc> {
        match self {
            Line::Compaction(l) => l.at,
            Line::Undo(l) => l.at,
            Line::Turn(l) => l.at,
        }
    }
}

fn append_to(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    f.write_all(text.as_bytes())
}

/// Append `line` to its chat's `events.jsonl` (and a compaction or undo to
/// `index.jsonl`). Best-effort: telemetry never fails a turn.
pub fn append(dir: &Path, line: &Line) -> std::io::Result<()> {
    let mut text = serde_json::to_string(line).map_err(std::io::Error::other)?;
    text.push('\n');
    append_to(&chat_dir(dir, line.chat()).join("events.jsonl"), &text)?;
    if !matches!(line, Line::Turn(_)) {
        append_to(&dir.join("index.jsonl"), &text)?;
    }
    Ok(())
}

/// [`append`] into [`default_dir`], errors dropped. A test build writes
/// nothing (the turn tests run compacted chats; his home is never touched).
pub fn record(line: &Line) {
    if cfg!(test) {
        return;
    }
    if let Some(dir) = default_dir() {
        let _ = append(&dir, line);
    }
}

/// Each `## ` heading of a ledger and its non-empty lines.
pub fn ledger_sections(ledger: &str) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for line in ledger.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            out.push((h.trim().to_string(), 0));
        } else if !line.trim().is_empty()
            && let Some(last) = out.last_mut()
        {
            last.1 += 1;
        }
    }
    out
}

static FLAGS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    [
        ("you forgot", r"(?i)\byou forgot\b"),
        ("we already", r"(?i)\bwe already\b"),
        ("I told you", r"(?i)\bi told you\b"),
        ("again", r"(?i)\bagain\b"),
        ("no,", r"(?i)\bno,"),
        ("wrong", r"(?i)\bwrong\b"),
        ("that's not", r"(?i)\bthat['’]?s not\b"),
    ]
    .into_iter()
    .map(|(k, r)| (k, Regex::new(r).expect("flag regex")))
    .collect()
});

/// The dissatisfaction phrases in a message (flagged by regex, never judged).
pub fn flags(text: &str) -> Vec<String> {
    FLAGS
        .iter()
        .filter(|(_, r)| r.is_match(text))
        .map(|(k, _)| (*k).to_string())
        .collect()
}

static TURN_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bT\d{4,}\b").expect("turn id"));

/// Which compaction `mark` is (1st, 2nd…) among the chat's compact hand-offs.
pub fn compaction_number(session: &Session, mark: &CompactMark) -> usize {
    let mut n = 0;
    for e in session.events() {
        if let SessionEvent::HandOff {
            compact: Some(m), ..
        } = e
        {
            n += 1;
            if m == mark {
                return n;
            }
        }
    }
    n
}

/// When `mark`'s hand-off was recorded and the log index after it.
fn compacted(session: &Session, mark: &CompactMark) -> Option<(DateTime<Utc>, usize)> {
    session
        .events()
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, e)| match e {
            SessionEvent::HandOff {
                compact: Some(m),
                at,
                ..
            } if m == mark => Some((*at, i + 1)),
            _ => None,
        })
}

/// The undo line for the chat's live compaction, read before the undo is
/// recorded. `None` when the chat is not on a compaction.
pub fn undo_line(session: &Session, chat: &str, now: DateTime<Utc>) -> Option<UndoLine> {
    let mark = session.active_compact()?;
    let (at, from) = compacted(session, mark)
        .map(|(a, i)| (Some(a), i))
        .unwrap_or((None, session.events().len()));
    let turns = session.events()[from..]
        .iter()
        .filter(|e| matches!(e, SessionEvent::UserMessage { .. }))
        .count();
    Some(UndoLine {
        at: now,
        chat: chat.to_string(),
        n: compaction_number(session, mark),
        compacted_at: at,
        after_secs: at.map(|a| (now - a).num_seconds()),
        turns_while_compacted: turns,
    })
}

/// Item 1156: a message this short is "terse" (his exam case: "1. b 2. c").
pub const TERSE_CHARS: usize = 120;

fn rx(r: &str) -> Regex {
    Regex::new(r).expect("1156 label regex")
}

// 1156a's rules, from `notes/research/1156/mine.py` (OK, CONTINUE, PICK,
// PLANREF, CORRECT, DRAFT, GRADE, NUMLINE, QUESTIONY), ported as written.
static OK: LazyLock<Regex> = LazyLock::new(|| {
    rx(
        r"(?i)^(y|ya|yes+|yeah+|yep|yup|ok(ay)?|k|sure|go|go (for it|ahead)|do it|do that|ship it|sounds good|lgtm|perfect|approved?|that works|works|bet|alright|aight|sg|cool|great|nice|fine|proceed|yes (please|go|do it|go ahead)|ok (do it|go|go ahead)|yeah (do it|go|go ahead|sure))[\s.!]*$",
    )
});
static CONTINUE: LazyLock<Regex> = LazyLock::new(|| {
    rx(
        r"(?i)^(continue|next|keep going|go on|more|next one|next question|carry on|resume|and\??|then\??)[\s.!]*$",
    )
});
static PICK: LazyLock<Regex> = LazyLock::new(|| {
    rx(
        r"(?i)\b(option|choice|approach|version|plan)\s*[a-e1-9]\b|\b(the )?(first|second|third|fourth|last|other) one\b|\bthat one\b|\bboth\b.{0,15}$|^\s*[a-e1-9]\s*[.!)]?\s*$|^\s*(do|go with|pick|take|use)\s+([a-e1-9](\s*(,|and|&|\+)\s*[a-e1-9])*)\b|^\s*[1-9]\s*(,|and|&|\+)\s*[1-9]",
    )
});
static PLANREF: LazyLock<Regex> = LazyLock::new(|| {
    rx(
        r"(?i)\b(step|phase|part|point|question|q|number|no\.?|#)\s*[1-9]\b|\bthe plan\b|\byour (plan|list|suggestion|draft|proposal|outline|answer|explanation|example|last (message|reply|response))\b",
    )
});
static CORRECT: LazyLock<Regex> = LazyLock::new(|| {
    rx(
        r"(?i)^\s*(no[,. ]|nah|nope|not (that|this|what)|i meant|wrong|that'?s (wrong|not)|actually[, ]|wait[, ])",
    )
});
static DRAFT: LazyLock<Regex> = LazyLock::new(|| {
    rx(
        r"(?i)\b(reword|rephrase|shorter|longer|tone|make it|change (it|the|that)|rewrite|the (draft|email|message|paragraph|intro|ending|bio|post|essay|caption|line)|second paragraph|first paragraph|remove the|cut the)\b",
    )
});
static DRAFT_PREV: LazyLock<Regex> =
    LazyLock::new(|| rx(r"(?i)\b(draft|email|message|post|bio|essay|paragraph)\b"));
static GRADE: LazyLock<Regex> = LazyLock::new(|| {
    rx(
        r"(?i)\b(check (my|this|it)|grade|is (this|that|it) (right|correct)|did i get|am i right|how did i do|here'?s my (answer|work|attempt|code)|my answers?)\b",
    )
});
static NUMLINE: LazyLock<Regex> =
    LazyLock::new(|| rx(r"^\s*(\(?[1-9][0-9]?[.):]|\(?[a-hA-H][.)])\s+\S"));
static QUESTIONY: LazyLock<Regex> =
    LazyLock::new(|| rx(r"(?i)\?|\b(try|exercise|problem|question|quiz|your turn|solve|answer)\b"));
static OPTION_OR: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)\b(option|or)\b"));
static CODE_END: LazyLock<Regex> = LazyLock::new(|| rx(r"(?m)[;{}]\s*$"));
// 1100's miss-complaint regex (`bin/recall_report.py` COMPLAINT), as written.
static COMPLAINT: LazyLock<Regex> = LazyLock::new(|| {
    rx(r"(?ix)
 \bi\s+(?:thought|thoguht|though)\s+(?:we|you|u|i)\b
|\bi\s+(?:already|alr|literally|just)\s+(?:told|said|asked|mentioned)\b
|\b(?:we|u|you)\s+(?:already|alr|literally)\s+(?:talked|discussed|decided|did|built|fixed|added|said|agreed)\b
|\bdid\s+(?:you|u)\s+(?:already\s+)?(?:forget|miss)\b
|\bas\s+i\s+(?:said|told|asked|mentioned)\b
|\bi\s+(?:told|asked)\s+(?:you|u)\b
|\bwe\s+(?:talked|tlaked|discussed)\s+(?:about\s+)?(?:this|that|it)\b
")
});
// Item 1156 (spec: "what?"): a bare puzzled reply.
static CONFUSED: LazyLock<Regex> = LazyLock::new(|| {
    rx(
        r"(?i)^\s*(what\s*\?*|huh\s*\?*|\?+|wdym\s*\?*|what do (you|u) mean\s*\?*|what are (you|u) (talking about|on about)\s*\?*)\s*[.!]*$",
    )
});

fn numbered_lines(s: &str) -> usize {
    s.lines().filter(|l| NUMLINE.is_match(l)).count()
}

fn tail_of(s: &str, n: usize) -> &str {
    let start = s
        .char_indices()
        .rev()
        .nth(n.saturating_sub(1))
        .map_or(0, |(i, _)| i);
    &s[start..]
}

/// Item 1156: 1156a's `classify` — what his message `his` answers in the
/// reply before it (`prev`), or `None`. Same order, same thresholds.
pub fn answer_kind(his: &str, prev: &str) -> Option<&'static str> {
    let s = his.trim();
    let n = s.chars().count();
    let lines: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).collect();
    let prev_tail = tail_of(prev, 3000);
    let listed = numbered_lines(s);
    if listed >= 2
        && n < 4000
        && (numbered_lines(prev) >= 2 || QUESTIONY.is_match(prev_tail))
        && lines.iter().filter(|l| NUMLINE.is_match(l)).count() >= (lines.len() / 3).max(2)
    {
        return Some("NUMBERED_ANSWERS");
    }
    if n <= 60 && OK.is_match(s) {
        return Some("BARE_OK");
    }
    if n <= 40 && CONTINUE.is_match(s) {
        return Some("CONTINUE");
    }
    if n <= 200 && PICK.is_match(s) && (numbered_lines(prev) >= 2 || OPTION_OR.is_match(prev)) {
        return Some("PICK_OPTION");
    }
    if (n >= 600 || GRADE.is_match(s))
        && (GRADE.is_match(s) || s.contains("```") || CODE_END.is_match(s))
        && QUESTIONY.is_match(prev_tail)
    {
        return Some("PASTED_WORK_TO_GRADE");
    }
    if n <= 400 && PLANREF.is_match(s) {
        return Some("PLAN_OR_STEP_REF");
    }
    if n <= 300 && DRAFT.is_match(s) && DRAFT_PREV.is_match(prev) {
        return Some("DRAFT_EDIT");
    }
    if n <= 300 && CORRECT.is_match(s) {
        return Some("CORRECTION");
    }
    None
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Item 1156: signs that his message `his` says the reply before it
/// missed: `correction` (1156a's CORRECT, at most 300 characters),
/// `complaint` (1100's COMPLAINT), `confused` (a bare "what?"), `repeat`
/// (he sends again, word for word, one of his `earlier` messages of 20
/// characters or more — or a message holding one whole).
pub fn miss_labels(his: &str, earlier: &[&str]) -> Vec<String> {
    let s = his.trim();
    let mut out = Vec::new();
    if s.chars().count() <= 300 && CORRECT.is_match(s) {
        out.push("correction".to_string());
    }
    if COMPLAINT.is_match(s) {
        out.push("complaint".to_string());
    }
    if CONFUSED.is_match(s) {
        out.push("confused".to_string());
    }
    let me = norm(s);
    if me.chars().count() >= 20
        && earlier.iter().any(|e| {
            let e = norm(e);
            e.chars().count() >= 20 && (e == me || me.contains(&e))
        })
    {
        out.push("repeat".to_string());
    }
    out
}

/// A turn's own figures, from the engine's outcome.
#[derive(Debug, Clone, Default)]
pub struct TurnFigures {
    pub usage: Usage,
    pub last_round: Option<Usage>,
    pub cost_usd: Option<f64>,
    pub latency_ms: u64,
    pub outcome: String,
}

/// The turn line for the events a turn added (`since` = the log's length
/// before it), when the chat lives on a compaction and may be recorded.
pub fn turn_line(
    session: &Session,
    chat: &str,
    since: usize,
    figures: &TurnFigures,
    now: DateTime<Utc>,
) -> Option<TurnLine> {
    if !may_record(session.mode()) {
        return None;
    }
    let mark = session.active_compact()?;
    let start = compacted(session, mark).map(|(_, i)| i).unwrap_or(0);
    let nth = session.events()[start..]
        .iter()
        .filter(|e| matches!(e, SessionEvent::UserMessage { .. }))
        .count();
    let record_name = Path::new(&mark.record)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "record.txt".into());
    let mut line = TurnLine {
        at: now,
        chat: chat.to_string(),
        n: compaction_number(session, mark),
        nth,
        input_tokens: figures.usage.input_tokens,
        cache_read_tokens: figures.usage.cache_read_tokens.unwrap_or(0),
        cache_write_tokens: figures.usage.cache_write_tokens.unwrap_or(0),
        output_tokens: figures.usage.output_tokens,
        context: figures
            .last_round
            .as_ref()
            .map(|u| u.input_tokens + u.output_tokens)
            .unwrap_or(0),
        cost_usd: figures.cost_usd,
        latency_ms: figures.latency_ms,
        outcome: figures.outcome.clone(),
        ..Default::default()
    };
    // Item 1156: his messages and the newest reply before this turn, for
    // the labels (read here, never stored).
    let mut earlier: Vec<&str> = Vec::new();
    let mut prev = String::new();
    for e in session.events().iter().take(since) {
        match e {
            SessionEvent::UserMessage { text, .. } => {
                earlier.push(text);
                prev.clear();
            }
            SessionEvent::AssistantMessage { blocks, .. } => {
                for b in blocks {
                    if let ContentBlock::Text { text } = b {
                        if !prev.is_empty() {
                            prev.push_str("\n\n");
                        }
                        prev.push_str(text);
                    }
                }
            }
            _ => {}
        }
    }
    for e in session.events().iter().skip(since) {
        match e {
            SessionEvent::UserMessage { text, .. } => {
                line.his_chars = text.chars().count();
                line.flags = flags(text);
                line.answers = answer_kind(text, &prev).map(str::to_string);
                line.terse = line.his_chars <= TERSE_CHARS;
                line.miss = miss_labels(text, &earlier);
                line.labelled = true;
            }
            SessionEvent::AssistantMessage { blocks, .. } => {
                for b in blocks {
                    match b {
                        ContentBlock::Text { text } => {
                            if TURN_ID.is_match(text) {
                                line.cites_turn = true;
                            }
                        }
                        ContentBlock::ToolUse { name, input, .. } => {
                            let lower = name.to_ascii_lowercase();
                            if lower.contains("search_chats") || lower.contains("read_chat") {
                                line.chat_searches += 1;
                                continue;
                            }
                            let args = input.to_string();
                            if !args.contains(&mark.record) && !args.contains(&record_name) {
                                continue;
                            }
                            // Item 1302b: any engine's command, `shell` too.
                            let shell_search = crate::terminal_read::agent::is_command_tool(name)
                                && input
                                    .get("command")
                                    .and_then(|c| c.as_str())
                                    .is_some_and(|c| {
                                        c.contains("grep") || c.contains("rg ") || c.contains("ag ")
                                    });
                            if lower == "grep" || lower == "glob" || shell_search {
                                line.record_searches += 1;
                            } else {
                                line.record_reads += 1;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Some(line)
}

/// Everything compaction `n` is kept with, written once into its archive
/// folder: enough to re-run a later compaction design on the same input.
pub struct Archive<'a> {
    /// `record.txt` as it stands after this compaction (or before, on a failure).
    pub record: Option<&'a str>,
    /// This compaction's new span of the record (the request's input).
    pub span: &'a str,
    /// The exact request sent to Sonnet, and which template it used.
    pub request: &'a str,
    pub prompt_kind: &'a str,
    pub prompt_sha256: String,
    pub rule_header_sha256: String,
    /// What Sonnet returned, verbatim, and the ledger and seed it became.
    pub reply: Option<&'a str>,
    pub ledger: Option<&'a str>,
    pub seed: Option<&'a str>,
    /// Model, params, the source session, the outcome.
    pub meta: serde_json::Value,
}

/// Write `a` into `folder` (created; a file already there is kept).
pub fn write_archive(folder: &Path, a: &Archive<'_>) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let put = |name: &str, text: &str| -> std::io::Result<()> {
        let p = folder.join(name);
        if p.exists() {
            return Ok(());
        }
        std::fs::write(p, text)
    };
    if let Some(r) = a.record {
        put("record.txt", r)?;
    }
    put("span.txt", a.span)?;
    put("request.txt", a.request)?;
    if let Some(r) = a.reply {
        put("reply.txt", r)?;
    }
    if let Some(l) = a.ledger {
        put("ledger.md", l)?;
    }
    if let Some(s) = a.seed {
        put("seed.txt", s)?;
    }
    let mut meta = a.meta.clone();
    if let Some(m) = meta.as_object_mut() {
        m.insert("prompt_kind".into(), a.prompt_kind.into());
        m.insert("prompt_sha256".into(), a.prompt_sha256.clone().into());
        m.insert(
            "rule_header_sha256".into(),
            a.rule_header_sha256.clone().into(),
        );
    }
    put(
        "meta.json",
        &serde_json::to_string_pretty(&meta).map_err(std::io::Error::other)?,
    )
}

/// Every line under `dir`, oldest first, from each chat's `events.jsonl`.
/// A line that does not parse is skipped.
pub fn read_all(dir: &Path) -> Vec<Line> {
    let mut out = Vec::new();
    let Ok(chats) = std::fs::read_dir(dir.join("chats")) else {
        return out;
    };
    for chat in chats.flatten() {
        let Ok(text) = std::fs::read_to_string(chat.path().join("events.jsonl")) else {
            continue;
        };
        out.extend(
            text.lines()
                .filter_map(|l| serde_json::from_str::<Line>(l).ok()),
        );
    }
    out.sort_by_key(Line::at);
    out
}

/// `--since`: `3d`, `24h`, `90m`, or a date `2026-12-01` (local midnight).
pub fn parse_since<Tz: TimeZone>(
    text: &str,
    now: DateTime<Utc>,
    tz: &Tz,
) -> Result<DateTime<Utc>, String> {
    let t = text.trim();
    let num = |s: &str| s.parse::<i64>().map_err(|_| format!("not a span: {t}"));
    if let Some(d) = t.strip_suffix('d') {
        return Ok(now - Duration::days(num(d)?));
    }
    if let Some(h) = t.strip_suffix('h') {
        return Ok(now - Duration::hours(num(h)?));
    }
    if let Some(m) = t.strip_suffix('m') {
        return Ok(now - Duration::minutes(num(m)?));
    }
    let date = NaiveDate::parse_from_str(t, "%Y-%m-%d")
        .map_err(|_| format!("--since takes 3d, 24h, 90m or 2026-12-01, not {t}"))?;
    let midnight = date.and_hms_opt(0, 0, 0).expect("midnight");
    tz.from_local_datetime(&midnight)
        .earliest()
        .map(|d| d.with_timezone(&Utc))
        .ok_or_else(|| format!("no local midnight on {t}"))
}

/// One trigger's compactions (item 1063): `click`, `auto-cold`, `fly`.
#[derive(Default)]
struct Kind {
    ok: usize,
    failed: usize,
    retries: u32,
    /// Kept replies with all five sections.
    sections_ok: usize,
    /// Working-set sizes of the kept ones.
    working: Vec<usize>,
    /// Undos of a compaction this trigger made.
    undos: usize,
}

/// Whether `trigger` names an automatic compaction (an older line's empty
/// trigger reads as his click).
fn automatic(trigger: &str) -> bool {
    crate::auto_compact::is_auto(trigger)
}

fn trigger_name(trigger: &str) -> &str {
    if trigger.is_empty() { "click" } else { trigger }
}

#[derive(Default)]
struct Tally {
    /// The newest compaction's context, until the first turn after it
    /// (for "tokens saved").
    waiting: Option<u64>,
    compactions: usize,
    failures: usize,
    failure_reasons: Vec<String>,
    undos: usize,
    saved: Vec<u64>,
    before: Vec<u64>,
    turns: usize,
    input: u64,
    cache_read: u64,
    searches: usize,
    reads: usize,
    chat_searches: usize,
    cites: usize,
    flagged: usize,
    flags: BTreeMap<String, usize>,
    ledger_ms: Vec<u64>,
    ledger_cost: f64,
    archives: Vec<String>,
    undo_turns: Vec<usize>,
    /// Item 1063, filled by [`Tally::add`] only: each trigger's figures,
    /// the turns after manual and after automatic compactions counted
    /// apart, and the first three turns after an automatic one.
    kinds: BTreeMap<String, Kind>,
    manual: Option<Box<Tally>>,
    auto: Option<Box<Tally>>,
    auto_first: usize,
    auto_first_flagged: usize,
}

impl Tally {
    /// One chat's lines, oldest first — all of them, so a turn in the
    /// window knows the compaction it lives on even when that came
    /// before; only lines at or after `since` are counted.
    fn add(&mut self, lines: &[&Line], since: Option<DateTime<Utc>>) {
        self.waiting = None;
        for side in [&mut self.manual, &mut self.auto].into_iter().flatten() {
            side.waiting = None;
        }
        // The trigger of the compaction the chat lives on (None before the
        // first, or after an undo).
        let mut living: Option<String> = None;
        for line in lines {
            let counted = since.is_none_or(|s| line.at() >= s);
            let trigger = match line {
                Line::Compaction(c) => Some(trigger_name(&c.trigger).to_string()),
                _ => living.clone(),
            };
            if counted {
                self.count(line);
                if let Some(t) = &trigger {
                    let side = if automatic(t) {
                        &mut self.auto
                    } else {
                        &mut self.manual
                    };
                    side.get_or_insert_with(Box::default).count(line);
                    let kind = self.kinds.entry(t.clone()).or_default();
                    match line {
                        Line::Compaction(c) => {
                            kind.retries += c.retries;
                            if c.ok {
                                kind.ok += 1;
                                kind.sections_ok += usize::from(c.sections_ok);
                                kind.working.push(c.working_set);
                            } else {
                                kind.failed += 1;
                            }
                        }
                        Line::Undo(_) => kind.undos += 1,
                        Line::Turn(turn) => {
                            if automatic(t) && turn.nth <= 3 {
                                self.auto_first += 1;
                                self.auto_first_flagged += usize::from(!turn.flags.is_empty());
                            }
                        }
                    }
                }
            } else {
                // Outside the window: only the state a later line needs.
                self.pass(line);
                if let Some(t) = &trigger {
                    let side = if automatic(t) {
                        &mut self.auto
                    } else {
                        &mut self.manual
                    };
                    side.get_or_insert_with(Box::default).pass(line);
                }
            }
            match line {
                Line::Compaction(c) if c.ok => living = trigger,
                Line::Undo(_) => living = None,
                _ => {}
            }
        }
    }

    /// A line before the window: counted nowhere, but a compaction there
    /// is what the window's first turn saved against.
    fn pass(&mut self, line: &Line) {
        match line {
            Line::Compaction(c) if c.ok => self.waiting = Some(c.context_before),
            Line::Compaction(_) => {}
            Line::Undo(_) | Line::Turn(_) => self.waiting = None,
        }
    }

    /// Count one line (the figures the report always gave).
    fn count(&mut self, line: &Line) {
        let waiting = &mut self.waiting;
        {
            match line {
                Line::Compaction(c) if c.ok => {
                    self.compactions += 1;
                    self.before.push(c.context_before);
                    self.ledger_ms.push(c.request.latency_ms);
                    self.ledger_cost += c.request.cost_usd.unwrap_or(0.0);
                    if let Some(a) = &c.archive {
                        self.archives.push(a.clone());
                    }
                    *waiting = Some(c.context_before);
                }
                Line::Compaction(c) => {
                    self.failures += 1;
                    self.failure_reasons
                        .push(c.reason.clone().unwrap_or_else(|| "no reason".into()));
                    self.ledger_cost += c.request.cost_usd.unwrap_or(0.0);
                    if let Some(a) = &c.archive {
                        self.archives.push(a.clone());
                    }
                }
                Line::Undo(u) => {
                    self.undos += 1;
                    self.undo_turns.push(u.turns_while_compacted);
                    *waiting = None;
                }
                Line::Turn(t) => {
                    self.turns += 1;
                    self.input += t.input_tokens;
                    self.cache_read += t.cache_read_tokens;
                    self.searches += t.record_searches;
                    self.reads += t.record_reads;
                    self.chat_searches += t.chat_searches;
                    self.cites += usize::from(t.cites_turn);
                    if !t.flags.is_empty() {
                        self.flagged += 1;
                    }
                    for f in &t.flags {
                        *self.flags.entry(f.clone()).or_default() += 1;
                    }
                    if let Some(before) = waiting.take()
                        && t.context > 0
                    {
                        self.saved.push(before.saturating_sub(t.context));
                    }
                }
            }
        }
    }

    fn lines(&self, indent: &str) -> Vec<String> {
        let mut out = Vec::new();
        let avg = |v: &[u64]| {
            if v.is_empty() {
                0
            } else {
                v.iter().sum::<u64>() / v.len() as u64
            }
        };
        out.push(format!(
            "{indent}compactions {} (failed {}), undos {}{}",
            self.compactions,
            self.failures,
            self.undos,
            if self.undo_turns.is_empty() {
                String::new()
            } else {
                format!(
                    " after {} turns",
                    self.undo_turns
                        .iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        ));
        if self.compactions > 0 {
            out.push(format!(
                "{indent}context before {}k avg; tokens saved {}k avg (first turn after, {} measured); ledger {:.0}s avg, ${:.2} est.",
                avg(&self.before) / 1000,
                avg(&self.saved) / 1000,
                self.saved.len(),
                avg(&self.ledger_ms) as f64 / 1000.0,
                self.ledger_cost
            ));
        }
        if self.turns > 0 {
            let pct = |a: u64, b: u64| (a * 100).checked_div(b).unwrap_or(0);
            let per = |a: usize| a as f64 / self.turns as f64;
            out.push(format!(
                "{indent}turns after {}: cache hit {}%, record searches {:.2}/turn, reads {:.2}/turn, chat searches {:.2}/turn, cites a turn id {}/{}",
                self.turns,
                pct(self.cache_read, self.input),
                per(self.searches),
                per(self.reads),
                per(self.chat_searches),
                self.cites,
                self.turns
            ));
            out.push(format!(
                "{indent}dissatisfaction flags: {} of {} messages{}",
                self.flagged,
                self.turns,
                if self.flags.is_empty() {
                    String::new()
                } else {
                    format!(
                        " ({})",
                        self.flags
                            .iter()
                            .map(|(k, v)| format!("\"{k}\" ×{v}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            ));
        }
        out.extend(self.split_lines(indent));
        for r in &self.failure_reasons {
            out.push(format!("{indent}failed: {r}"));
        }
        for a in &self.archives {
            out.push(format!("{indent}archive: {a}"));
        }
        out
    }

    fn is_empty(&self) -> bool {
        self.compactions + self.failures + self.undos + self.turns == 0
    }

    /// Item 1063: each trigger's figures, then the turns after manual and
    /// after automatic compactions apart. Nothing when no line names a
    /// compaction (an older report reads as before).
    fn split_lines(&self, indent: &str) -> Vec<String> {
        let mut out = Vec::new();
        if self.kinds.is_empty() {
            return out;
        }
        out.push(format!("{indent}by trigger:"));
        for (trigger, k) in &self.kinds {
            let working = if k.working.is_empty() {
                "-".to_string()
            } else {
                format!(
                    "{:.1} files avg",
                    k.working.iter().sum::<usize>() as f64 / k.working.len() as f64
                )
            };
            let rate = (k.undos * 100).checked_div(k.ok).unwrap_or(0);
            out.push(format!(
                "{indent}  {trigger}: {} ok, {} failed; retries {}; all five sections {}/{}; working set {working}; undos {} ({rate}%)",
                k.ok, k.failed, k.retries, k.sections_ok, k.ok, k.undos
            ));
        }
        let deeper = format!("{indent}    ");
        let mut side = |name: &str, t: &Option<Box<Tally>>| {
            if let Some(t) = t.as_deref().filter(|t| !t.is_empty()) {
                out.push(format!("{indent}  {name}:"));
                out.extend(
                    t.lines(&deeper)
                        .into_iter()
                        .filter(|l| !l.contains("archive: ") && !l.contains("failed: ")),
                );
            }
        };
        side("manual (click)", &self.manual);
        side("automatic (auto-cold, fly)", &self.auto);
        if self.auto.as_deref().is_some_and(|t| !t.is_empty()) {
            out.push(format!(
                "{indent}  first 3 turns after an automatic compaction: {} flagged of {}",
                self.auto_first_flagged, self.auto_first
            ));
        }
        out
    }
}

/// The readout: per chat, then overall, then one plain line.
pub fn report(dir: &Path, since: Option<DateTime<Utc>>) -> String {
    let all = read_all(dir);
    let lines: Vec<&Line> = all
        .iter()
        .filter(|l| since.is_none_or(|s| l.at() >= s))
        .collect();
    let mut out = String::new();
    out.push_str(&format!(
        "Compact telemetry{} — {}\n",
        since
            .map(|s| format!(
                " since {}",
                s.with_timezone(&chrono::Local).format("%Y-%m-%d %-I:%M %p")
            ))
            .unwrap_or_default(),
        dir.display()
    ));
    if lines.is_empty() {
        out.push_str("Nothing recorded yet: no compaction in this window.\n");
        return out;
    }
    // Each chat with a line in the window, with all its lines: a turn in
    // the window knows the compaction it lives on (item 1063).
    let mut by_chat: BTreeMap<&str, Vec<&Line>> = BTreeMap::new();
    for l in &all {
        by_chat.entry(l.chat()).or_default().push(l);
    }
    by_chat.retain(|_, ls| ls.iter().any(|l| since.is_none_or(|s| l.at() >= s)));
    let mut total = Tally::default();
    for (chat, ls) in &by_chat {
        let workspace = ls.iter().find_map(|l| match l {
            Line::Compaction(c) if !c.workspace.is_empty() => Some(c.workspace.as_str()),
            _ => None,
        });
        out.push_str(&format!(
            "\n{chat}{}\n",
            workspace.map(|w| format!("  ({w})")).unwrap_or_default()
        ));
        let mut t = Tally::default();
        t.add(ls, since);
        for l in t.lines("  ") {
            out.push_str(&l);
            out.push('\n');
        }
        total.add(ls, since);
    }
    out.push_str("\nOverall\n");
    for l in total
        .lines("  ")
        .into_iter()
        .filter(|l| !l.contains("archive: "))
    {
        out.push_str(&l);
        out.push('\n');
    }
    let saved = if total.saved.is_empty() {
        "no turn after it yet".to_string()
    } else {
        format!(
            "each saved about {}k tokens",
            total.saved.iter().sum::<u64>() / total.saved.len() as u64 / 1000
        )
    };
    let search = if total.turns == 0 {
        String::new()
    } else {
        format!(
            "; the model looked in the record on {} of {} turns; you pushed back in {} of {} messages",
            lines
                .iter()
                .filter(|l| matches!(l, Line::Turn(t) if t.record_searches + t.record_reads > 0))
                .count(),
            total.turns,
            total.flagged,
            total.turns
        )
    };
    let auto = total
        .kinds
        .iter()
        .filter(|(t, _)| automatic(t))
        .fold((0, 0, 0), |(o, f, u), (_, k)| {
            (o + k.ok, f + k.failed, u + k.undos)
        });
    let auto = if auto == (0, 0, 0) {
        String::new()
    } else {
        format!(
            "; automatic: {} done, {} failed, {} undone, first 3 turns after them {} flagged of {}",
            auto.0, auto.1, auto.2, total.auto_first_flagged, total.auto_first
        )
    };
    out.push_str(&format!(
        "\nIn short: {} compaction{} in {} chat{}, {} failed, {} undone; {saved}{search}{auto}.\n",
        total.compactions,
        if total.compactions == 1 { "" } else { "s" },
        by_chat.len(),
        if by_chat.len() == 1 { "" } else { "s" },
        total.failures,
        total.undos,
    ));
    out
}

/// Item 1236: the newest done compactions the cold bar's price reads.
pub const PRICE_RECENT: usize = 20;
/// Under this many, the button says a plain "Compact" (his "as long as it's
/// been measured", blocker 2596).
pub const PRICE_MIN: usize = 3;
/// The seed's characters per token when no first turn was measured: the
/// service's own prose estimate (`agent::translate`), which runs high.
pub const SEED_CHARS_PER_TOKEN: u64 = 3;

/// Item 1236: what a compaction has cost here, for the cache-cold bar's
/// "Compact (≈ $X)". The ledger's own cost is measured on every compaction;
/// the next message's write is the first turn's measured prompt when one was
/// logged, else the seed's size. Medians over the newest [`PRICE_RECENT`]
/// done compactions, so the figure moves as compactions log.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PriceFacts {
    /// Done compactions with a ledger cost, among the newest [`PRICE_RECENT`].
    pub compactions: usize,
    /// Median ledger cost (dollars); `None` under [`PRICE_MIN`].
    pub ledger_usd: Option<f64>,
    /// Median tokens the first message after a compaction writes.
    pub next_tokens: Option<u64>,
    /// Of those compactions, how many had a measured first turn (the rest
    /// read the seed's size).
    pub measured_turns: usize,
}

fn median_f(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let m = v.len() / 2;
    Some(if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    })
}

/// [`PriceFacts`] from `lines` (oldest first, as [`read_all`] gives them).
pub fn price_facts_of(lines: &[Line]) -> PriceFacts {
    let done: Vec<&CompactionLine> = lines
        .iter()
        .filter_map(|l| match l {
            Line::Compaction(c) if c.ok && c.request.cost_usd.is_some() => Some(c.as_ref()),
            _ => None,
        })
        .collect();
    let recent = &done[done.len().saturating_sub(PRICE_RECENT)..];
    let mut facts = PriceFacts {
        compactions: recent.len(),
        ..Default::default()
    };
    if recent.len() < PRICE_MIN {
        return facts;
    }
    let mut tokens = Vec::with_capacity(recent.len());
    for c in recent {
        // The first turn on this compaction that went through: its whole prompt.
        let first = lines.iter().find_map(|l| match l {
            Line::Turn(t) if t.chat == c.chat && t.n == c.n && t.nth == 1 && t.outcome == "ok" => {
                let prompt = t.input_tokens + t.cache_read_tokens + t.cache_write_tokens;
                (prompt > 0).then_some(prompt)
            }
            _ => None,
        });
        if first.is_some() {
            facts.measured_turns += 1;
        }
        let t = first.unwrap_or_else(|| (c.seed_chars as u64).div_ceil(SEED_CHARS_PER_TOKEN));
        tokens.push(t as f64);
    }
    facts.ledger_usd = median_f(recent.iter().filter_map(|c| c.request.cost_usd).collect());
    facts.next_tokens = median_f(tokens).map(|t| t.round() as u64);
    facts
}

/// [`price_facts_of`] on everything under `dir`.
pub fn price_facts(dir: &Path) -> PriceFacts {
    price_facts_of(&read_all(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_catch_the_listed_phrases_only() {
        assert_eq!(
            flags("No, you forgot the cache. We already did that AGAIN"),
            vec!["you forgot", "we already", "again", "no,"]
        );
        assert_eq!(
            flags("That’s not it, wrong file"),
            vec!["wrong", "that's not"]
        );
        assert!(flags("nothing to see; another go").is_empty());
        assert!(flags("Know, gain, wronged").is_empty());
    }

    #[test]
    fn ledger_sections_count_their_lines() {
        let s = ledger_sections("intro\n## 1. Now\na\n\nb\n## 5. Open questions\nNone.\n");
        assert_eq!(
            s,
            vec![
                ("1. Now".to_string(), 2),
                ("5. Open questions".to_string(), 1)
            ]
        );
    }

    #[test]
    fn since_reads_spans_and_dates() {
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 18, 0, 0).unwrap();
        assert_eq!(
            parse_since("3d", now, &Utc).unwrap(),
            now - Duration::days(3)
        );
        assert_eq!(
            parse_since("24h", now, &Utc).unwrap(),
            now - Duration::hours(24)
        );
        assert_eq!(
            parse_since("2026-11-30", now, &Utc).unwrap(),
            Utc.with_ymd_and_hms(2026, 11, 30, 0, 0, 0).unwrap()
        );
        assert!(parse_since("soon", now, &Utc).is_err());
    }

    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!("nightloom-telemetry-{}", uuid::Uuid::new_v4()))
    }

    fn usage(input: u64, read: u64, write: u64, output: u64) -> Usage {
        Usage {
            input_tokens: input,
            output_tokens: output,
            cache_read_tokens: Some(read),
            cache_write_tokens: Some(write),
            ..Default::default()
        }
    }

    /// Spec 1062's check: a compaction, two turns and an undo produce the
    /// expected records, and the report prints them.
    #[test]
    fn a_compaction_two_turns_and_an_undo_are_recorded_and_reported() {
        let dir = scratch().join("telemetry");
        let chat = "chat-1062";
        let mut session = Session::new();
        session.record_user_message("start", vec![], vec![], false);
        session.record_agent_session("claude-code", "cli-old");
        let mark = CompactMark {
            from_session: "cli-old".into(),
            record: "/p/.nightloom/compact/chat-1062/record.txt".into(),
            turn: "T0042".into(),
            trigger: None,
        };
        session.record_compact("seed".into(), 312_000, mark.clone());
        let t0 = Utc::now();
        append(
            &dir,
            &Line::Compaction(Box::new(CompactionLine {
                at: t0,
                chat: chat.into(),
                workspace: "/p".into(),
                engine: "claude-code".into(),
                trigger: "click".into(),
                surface: "mac".into(),
                context_before: 312_000,
                record_turns: 42,
                span_turns: 42,
                ledger_sections: ledger_sections("## 1. Now\nx\n"),
                request: Request {
                    latency_ms: 70_000,
                    cost_usd: Some(0.3),
                    ..Default::default()
                },
                ok: true,
                n: 1,
                from_session: "cli-old".into(),
                turn: Some("T0042".into()),
                archive: Some("/arch/1".into()),
                ..Default::default()
            })),
        )
        .unwrap();

        // Turn 1: the seeded first; the model greps the record and cites a turn.
        let before = session.events().len();
        session.record_user_message("where were we", vec![], vec![], false);
        session.record_agent_session("claude-code", "cli-new");
        session.record_assistant_priced(
            "claude-opus",
            vec![
                ContentBlock::ToolUse {
                    id: "1".into(),
                    name: "Grep".into(),
                    input: serde_json::json!({"pattern": "cache", "path": mark.record}),
                    signature: None,
                },
                ContentBlock::Text {
                    text: "At T0031 you chose the 1h cache.".into(),
                },
            ],
            Some("end_turn".into()),
            usage(40_000, 0, 39_000, 500),
            None,
        );
        let f1 = TurnFigures {
            usage: usage(40_000, 0, 39_000, 500),
            last_round: Some(usage(40_000, 0, 39_000, 500)),
            latency_ms: 9_000,
            outcome: "ok".into(),
            ..Default::default()
        };
        let l1 = turn_line(&session, chat, before, &f1, Utc::now()).unwrap();
        assert_eq!(
            (l1.n, l1.nth, l1.record_searches, l1.record_reads),
            (1, 1, 1, 0)
        );
        assert!(l1.cites_turn);
        assert_eq!(l1.context, 40_500);
        assert_eq!(l1.his_chars, 13);
        assert!(l1.flags.is_empty());
        append(&dir, &Line::Turn(l1)).unwrap();

        // Turn 2: he pushes back; the model reads the record.
        let before = session.events().len();
        session.record_user_message("No, we already decided that", vec![], vec![], false);
        session.record_assistant_priced(
            "claude-opus",
            vec![ContentBlock::ToolUse {
                id: "2".into(),
                name: "Read".into(),
                input: serde_json::json!({"file_path": mark.record}),
                signature: None,
            }],
            Some("end_turn".into()),
            usage(42_000, 40_000, 2_000, 300),
            None,
        );
        let f2 = TurnFigures {
            usage: usage(42_000, 40_000, 2_000, 300),
            last_round: Some(usage(42_000, 40_000, 2_000, 300)),
            latency_ms: 5_000,
            outcome: "ok".into(),
            ..Default::default()
        };
        let l2 = turn_line(&session, chat, before, &f2, Utc::now()).unwrap();
        assert_eq!((l2.nth, l2.record_searches, l2.record_reads), (2, 0, 1));
        assert_eq!(l2.flags, vec!["we already", "no,"]);
        assert!(!l2.cites_turn);
        append(&dir, &Line::Turn(l2)).unwrap();

        // The undo: two messages were sent while compacted.
        let undo = undo_line(&session, chat, Utc::now()).unwrap();
        assert_eq!((undo.n, undo.turns_while_compacted), (1, 2));
        assert!(undo.after_secs.unwrap() >= 0);
        append(&dir, &Line::Undo(undo)).unwrap();
        session.undo_compact();
        // After the undo nothing more is a turn after a compaction.
        assert!(turn_line(&session, chat, session.events().len(), &f2, Utc::now()).is_none());

        let lines = read_all(&dir);
        assert_eq!(lines.len(), 4);
        let index = std::fs::read_to_string(dir.join("index.jsonl")).unwrap();
        assert_eq!(index.lines().count(), 2, "compaction and undo only");

        let text = report(&dir, None);
        eprintln!("{text}");
        assert!(text.contains("chat-1062  (/p)"), "{text}");
        assert!(
            text.contains("compactions 1 (failed 0), undos 1 after 2 turns"),
            "{text}"
        );
        assert!(text.contains("tokens saved 271k avg"), "{text}");
        assert!(text.contains("cache hit 48%"), "{text}");
        assert!(
            text.contains("record searches 0.50/turn, reads 0.50/turn"),
            "{text}"
        );
        assert!(text.contains("cites a turn id 1/2"), "{text}");
        assert!(
            text.contains("dissatisfaction flags: 1 of 2 messages"),
            "{text}"
        );
        assert!(text.contains("archive: /arch/1"), "{text}");
        assert!(
            text.contains("In short: 1 compaction in 1 chat, 0 failed, 1 undone"),
            "{text}"
        );
        // A window after everything shows nothing.
        let later = report(&dir, Some(Utc::now() + Duration::hours(1)));
        assert!(later.contains("Nothing recorded yet"), "{later}");
    }

    /// Item 1063: automatic and manual compactions are reported apart —
    /// per trigger, the turns after each kind, and the first three turns
    /// after an automatic one; a line from before 1063 still reads.
    #[test]
    fn automatic_and_manual_compactions_are_reported_apart() {
        let dir = scratch().join("telemetry");
        let t0 = Utc::now() - Duration::hours(2);
        let at = |m: i64| t0 + Duration::minutes(m);
        let compaction = |m: i64, chat: &str, trigger: &str, ok: bool, n: usize| {
            Line::Compaction(Box::new(CompactionLine {
                at: at(m),
                chat: chat.into(),
                engine: "claude-code".into(),
                trigger: trigger.into(),
                surface: "mac".into(),
                context_before: 200_000,
                ok,
                reason: (!ok).then(|| "a section was missing".into()),
                n,
                retries: if trigger == "click" { 0 } else { 1 },
                sections_ok: ok,
                working_set: if ok { 6 } else { 0 },
                ..Default::default()
            }))
        };
        let turn = |m: i64, chat: &str, n: usize, nth: usize, flagged: bool| {
            Line::Turn(TurnLine {
                at: at(m),
                chat: chat.into(),
                n,
                nth,
                input_tokens: 50_000,
                cache_read_tokens: 25_000,
                context: 50_000,
                record_searches: 1,
                flags: if flagged { vec!["no,".into()] } else { vec![] },
                outcome: "ok".into(),
                ..Default::default()
            })
        };
        // Chat a: his click, one turn after; then an automatic compaction
        // (one retry), four turns after (the 2nd flagged, the 4th flagged
        // but past the first three), undone.
        // Chat b: an automatic attempt that failed, then a fly compaction.
        for l in [
            compaction(0, "a", "click", true, 1),
            turn(1, "a", 1, 1, false),
            compaction(10, "a", "auto-cold", true, 2),
            turn(11, "a", 2, 1, false),
            turn(12, "a", 2, 2, true),
            turn(13, "a", 2, 3, false),
            turn(14, "a", 2, 4, true),
            Line::Undo(UndoLine {
                at: at(15),
                chat: "a".into(),
                n: 2,
                turns_while_compacted: 4,
                ..Default::default()
            }),
            compaction(20, "b", "auto-cold", false, 1),
            compaction(30, "b", "fly", true, 1),
            turn(31, "b", 1, 1, true),
        ] {
            append(&dir, &l).unwrap();
        }
        // A compaction line written before 1063: no retries, sections_ok,
        // working_set — it reads, with the three at their defaults.
        let old = r#"{"kind":"compaction","at":"2026-11-30T10:00:00Z","chat":"c","model":null,"engine":"claude-code","trigger":"click","surface":"mac","context_before":180000,"record_bytes":0,"record_turns":0,"span_turns":0,"ledger_chars":0,"ledger_bytes":0,"ledger_sections":[],"his_carried":0,"seed_chars":0,"request":{"model":null,"input_tokens":0,"cache_read_tokens":0,"cache_write_tokens":0,"output_tokens":0,"cost_usd":null,"latency_ms":0},"ok":true,"reason":null,"n":1,"merge":false,"from_session":"s","turn":null,"total_ms":0,"archive":null}"#;
        let parsed: Line = serde_json::from_str(old).unwrap();
        match parsed {
            Line::Compaction(c) => assert_eq!(
                (c.retries, c.sections_ok, c.working_set, c.ok),
                (0, false, 0, true)
            ),
            other => panic!("{other:?}"),
        }

        let text = report(&dir, None);
        eprintln!("{text}");
        // Overall, per trigger.
        assert!(
            text.contains("    auto-cold: 1 ok, 1 failed; retries 2; all five sections 1/1; working set 6.0 files avg; undos 1 (100%)"),
            "{text}"
        );
        assert!(
            text.contains("    click: 1 ok, 0 failed; retries 0; all five sections 1/1; working set 6.0 files avg; undos 0 (0%)"),
            "{text}"
        );
        assert!(
            text.contains("    fly: 1 ok, 0 failed; retries 1; all five sections 1/1; working set 6.0 files avg; undos 0 (0%)"),
            "{text}"
        );
        // The turns after each kind, apart.
        assert!(text.contains("  manual (click):"), "{text}");
        assert!(text.contains("  automatic (auto-cold, fly):"), "{text}");
        assert!(
            text.contains("      compactions 2 (failed 1), undos 1 after 4 turns"),
            "automatic, overall: {text}"
        );
        assert!(
            text.contains("      dissatisfaction flags: 3 of 5 messages"),
            "automatic, overall: {text}"
        );
        assert!(
            text.contains("      dissatisfaction flags: 0 of 1 messages"),
            "manual, overall: {text}"
        );
        assert!(
            text.contains("first 3 turns after an automatic compaction: 2 flagged of 4"),
            "{text}"
        );
        // Per chat too: chat a's automatic turns.
        assert!(
            text.contains("first 3 turns after an automatic compaction: 1 flagged of 3"),
            "{text}"
        );
        assert!(
            text.contains(
                "automatic: 2 done, 1 failed, 1 undone, first 3 turns after them 2 flagged of 4"
            ),
            "{text}"
        );
        // A window that starts after chat b's fly compaction still knows
        // its turn lives on an automatic one.
        let late = report(&dir, Some(at(31)));
        eprintln!("{late}");
        assert!(late.contains("automatic (auto-cold, fly):"), "{late}");
        assert!(
            late.contains("first 3 turns after an automatic compaction: 1 flagged of 1"),
            "{late}"
        );
        assert!(
            !late.contains("\na\n"),
            "chat a has nothing in the window: {late}"
        );
    }

    #[test]
    fn an_incognito_chat_records_no_turn() {
        assert!(!may_record(ChatMode::Incognito));
        assert!(!may_record(ChatMode::Ephemeral));
        assert!(may_record(ChatMode::Normal));
    }

    #[test]
    fn the_archive_keeps_every_input_and_output() {
        let tmp = scratch();
        let at = Utc.with_ymd_and_hms(2026, 12, 1, 18, 0, 0).unwrap();
        let folder = archive_dir(&tmp, "c/1", 2, true, at);
        assert!(folder.ends_with("chats/c_1/compactions/2"));
        assert!(
            archive_dir(&tmp, "c", 3, false, at).ends_with("compactions/3-failed-20261201T180000Z")
        );
        write_archive(
            &folder,
            &Archive {
                record: Some("T0001 HIM hi\n"),
                span: "T0001 HIM hi\n",
                request: "PROMPT\nT0001 HIM hi\n",
                prompt_kind: "first",
                prompt_sha256: sha256(b"PROMPT"),
                rule_header_sha256: sha256(b"H"),
                reply: Some("## 1. Now\nx"),
                ledger: Some("## 1. Now\nx\n"),
                seed: Some("H ## 1. Now"),
                meta: serde_json::json!({"model": "sonnet"}),
            },
        )
        .unwrap();
        for f in [
            "record.txt",
            "span.txt",
            "request.txt",
            "reply.txt",
            "ledger.md",
            "seed.txt",
            "meta.json",
        ] {
            assert!(folder.join(f).is_file(), "{f}");
        }
        let meta: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(folder.join("meta.json")).unwrap())
                .unwrap();
        assert_eq!(meta["prompt_kind"], "first");
        assert_eq!(meta["model"], "sonnet");
        assert_eq!(meta["prompt_sha256"].as_str().unwrap().len(), 64);
    }

    /// Spec 1156's check: a compaction line carries the last exchange's
    /// figures, and the first turns after it are labelled by 1156a's and
    /// 1100's rules (what he answers, terse, the signs of a miss).
    #[test]
    fn a_compaction_records_its_tail_and_the_turns_after_it_are_labelled() {
        let dir = scratch().join("telemetry");
        let chat = "chat-1156";
        let mut session = Session::new();
        session.record_user_message("quiz me on heaps", vec![], vec![], false);
        session.record_agent_session("claude-code", "cli-old");
        session.record_assistant_priced(
            "claude-opus",
            vec![ContentBlock::Text {
                text: "Quiz:\n1. What shape is a heap?\n2. What does insert cost?".into(),
            }],
            Some("end_turn".into()),
            usage(1, 0, 0, 1),
            None,
        );
        let mark = CompactMark {
            from_session: "cli-old".into(),
            record: "/p/.nightloom/compact/chat-1156/record.txt".into(),
            turn: "T0002".into(),
            trigger: None,
        };
        session.record_compact("seed".into(), 300_000, mark.clone());
        let tail = crate::compact_ledger::Tail {
            text: "\n\n## 8. x\nHIM (T0001):\nquiz me\n".into(),
            his_chars: 16,
            reply_chars: 58,
            cut: false,
        };
        let mut c = CompactionLine {
            at: Utc::now(),
            chat: chat.into(),
            ok: true,
            n: 1,
            ..Default::default()
        };
        c.note_tail(Some(&tail));
        assert_eq!(
            (
                c.tail_kept,
                c.tail_chars,
                c.tail_his_chars,
                c.tail_reply_chars,
                c.tail_cut
            ),
            (Some(true), tail.text.chars().count(), 16, 58, false)
        );
        append(&dir, &Line::Compaction(Box::new(c))).unwrap();
        let mut none = CompactionLine::default();
        none.note_tail(None);
        assert_eq!((none.tail_kept, none.tail_chars), (Some(false), 0));
        // A line written before the build reads as "not known", not "not kept".
        let old: CompactionLine = serde_json::from_str(
            r#"{"at":"2026-12-02T00:00:00Z","chat":"c","model":null,"engine":"","trigger":"","surface":"","context_before":0,"record_bytes":0,"record_turns":0,"span_turns":0,"ledger_chars":0,"ledger_bytes":0,"ledger_sections":[],"his_carried":0,"seed_chars":0,"request":{"model":null,"input_tokens":0,"cache_read_tokens":0,"cache_write_tokens":0,"output_tokens":0,"cost_usd":null,"latency_ms":0},"ok":true,"reason":null,"n":1,"merge":false,"from_session":"","turn":null,"total_ms":0,"archive":null}"#,
        )
        .unwrap();
        assert_eq!(old.tail_kept, None);

        let figures = TurnFigures {
            outcome: "ok".into(),
            ..Default::default()
        };
        let mut turn = |said: &str, reply: &str| -> TurnLine {
            let before = session.events().len();
            session.record_user_message(said, vec![], vec![], false);
            session.record_assistant_priced(
                "claude-opus",
                vec![ContentBlock::Text { text: reply.into() }],
                Some("end_turn".into()),
                usage(1, 0, 0, 1),
                None,
            );
            turn_line(&session, chat, before, &figures, Utc::now()).unwrap()
        };
        // Turn 1: the exam case — terse numbered answers to the quiz.
        let l1 = turn("1. a complete binary tree\n2. O(log n)", "Both right.");
        assert_eq!(l1.nth, 1);
        assert_eq!(l1.answers.as_deref(), Some("NUMBERED_ANSWERS"));
        assert!(l1.terse && l1.labelled && l1.miss.is_empty());
        // Turn 2: a bare "what?".
        let l2 = turn("what?", "I said both answers are right.");
        assert_eq!((l2.nth, l2.miss.clone()), (2, vec!["confused".to_string()]));
        // Turn 3: a correction that also says he said it already, and re-pastes it.
        let l3 = turn(
            "no, I already said: 1. a complete binary tree\n2. O(log n)",
            "Sorry.",
        );
        assert_eq!(l3.answers.as_deref(), Some("CORRECTION"));
        assert_eq!(l3.miss, vec!["correction", "complaint", "repeat"]);
        append(&dir, &Line::Turn(l1)).unwrap();
        let lines = read_all(&dir);
        assert!(matches!(&lines[0], Line::Compaction(c) if c.tail_kept == Some(true)));
        assert!(
            matches!(&lines[1], Line::Turn(t) if t.answers.as_deref() == Some("NUMBERED_ANSWERS"))
        );
    }

    /// 1156a's rules, ported: a sample of each kind and its near misses.
    #[test]
    fn answer_kinds_follow_1156a_s_rules() {
        let quiz = "1. First?\n2. Second?";
        assert_eq!(answer_kind("1. yes\n2. no", quiz), Some("NUMBERED_ANSWERS"));
        assert_eq!(answer_kind("1. yes\n2. no", "Done."), None);
        assert_eq!(answer_kind("ok do it", quiz), Some("BARE_OK"));
        assert_eq!(answer_kind("next", "x"), Some("CONTINUE"));
        assert_eq!(answer_kind("go with 2", quiz), Some("PICK_OPTION"));
        assert_eq!(
            answer_kind("step 3 again please", "x"),
            Some("PLAN_OR_STEP_REF")
        );
        assert_eq!(
            answer_kind("make it shorter", "Here is the email draft."),
            Some("DRAFT_EDIT")
        );
        assert_eq!(answer_kind("nah, the other file", "x"), Some("CORRECTION"));
        assert_eq!(answer_kind("thanks, that was helpful", "x"), None);
        assert!(miss_labels("as I said, the heap", &[]).contains(&"complaint".to_string()));
        assert!(
            miss_labels("short", &["short"]).is_empty(),
            "under 20 characters is no repeat"
        );
    }

    /// Item 1236: medians over done compactions; a measured first turn
    /// beats the seed's size; under three, no figure.
    #[test]
    fn price_facts_take_medians_of_done_compactions() {
        let at = Utc.with_ymd_and_hms(2026, 12, 9, 0, 0, 0).unwrap();
        let comp = |chat: &str, n: usize, cost: f64, seed: usize, ok: bool| {
            Line::Compaction(Box::new(CompactionLine {
                at,
                chat: chat.into(),
                n,
                ok,
                seed_chars: seed,
                request: Request {
                    cost_usd: Some(cost),
                    ..Default::default()
                },
                ..Default::default()
            }))
        };
        let mut lines = vec![
            comp("a", 1, 0.60, 30_000, true),
            comp("b", 1, 0.20, 33_000, true),
            comp("c", 1, 9.00, 1, false),
        ];
        let few = price_facts_of(&lines);
        assert_eq!(few.compactions, 2);
        assert_eq!(few.ledger_usd, None, "under three: no figure");
        lines.push(comp("a", 2, 0.10, 36_000, true));
        lines.push(Line::Turn(TurnLine {
            at,
            chat: "a".into(),
            n: 2,
            nth: 1,
            input_tokens: 5,
            cache_read_tokens: 0,
            cache_write_tokens: 40_000,
            outcome: "ok".into(),
            ..Default::default()
        }));
        // A stopped first turn is no measurement.
        lines.push(Line::Turn(TurnLine {
            at,
            chat: "b".into(),
            n: 1,
            nth: 1,
            cache_write_tokens: 99_000,
            outcome: "stopped".into(),
            ..Default::default()
        }));
        let f = price_facts_of(&lines);
        assert_eq!(f.compactions, 3, "the failed one is left out");
        assert_eq!(f.ledger_usd, Some(0.20));
        assert_eq!(f.measured_turns, 1);
        // Seeds 30k and 33k chars → 10k and 11k tokens; the measured 40,005.
        assert_eq!(f.next_tokens, Some(11_000));
    }
}
