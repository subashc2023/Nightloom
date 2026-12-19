//! The subagent brief: the preamble reaching every subagent (2026-09-17,
//! nightshift backlog 152, piece 2).
//!
//! A subagent — the CLI's `Agent` tool, a second model run inside the
//! same process — starts with "the agent's own prompt plus environment
//! details … not the Claude Code system prompt" (`external`, the
//! sub-agents doc), so nothing Nightloom sends with `--append-system-prompt`
//! reaches it: not the project's instructions, not the engine note that
//! names the vault alias, the search rule and Nightloom's own tools.
//! Measured on 2.1.263 (nightshift `104-survey-2026-09-17.md`, M2a): a
//! parent told a code word spawned a child asked for it, and the child
//! said `NO CODE WORD`.
//!
//! **The way through is a second `PreToolUse` hook, on the `Agent` tool
//! itself.** A hook may answer `allow` with `updatedInput`, which
//! "replaces the entire input object" (`external`, the hooks doc; the
//! Ask hook already uses it for a question's answers). This one returns
//! the call's input with the brief prepended to `prompt`, so the CLI
//! spawns the child on the brief plus the task the model wrote — with no
//! reliance on the model remembering to brief it. Measured 2026-09-17
//! (nightshift `152-report-2026-09-17.md`, M-B): the `system/task_started`
//! line's `prompt` began with the injected block, the child's first
//! `user` line carried it, and the child answered the code word the
//! parent never knew — `ZEBRAFISH`. The hook's input names the tool
//! **`Agent`** (the init line's `tools` still lists `Task`; the matcher
//! takes both).
//!
//! **The same binary is the hook** (`nightloom-desktop --subagent-hook
//! <dir>`; [`run_hook`]), for the reason the Ask hook is: the CLI spawns
//! whatever path it is given, and this binary is the one always present
//! inside the signed `.app`. The brief is a file in the chat's directory
//! ([`BRIEF_FILE`] beside the Ask position's `rules.json`), written by
//! [`super::ClaudeCodeAgent::set_ask_dir`] before each turn, so the hook
//! — another process, which sees only the directory — reads the chat's
//! current preamble.
//!
//! **What the brief carries, and what it cuts.** [`compose`] keeps two of
//! the preamble's segments — the project's instructions (`AGENTS.md`)
//! and the engine note (the file tools' names, the vault alias and its
//! directory, Nightloom's own tools by their full names, the search rule,
//! `remember`) — plus the extra-folders note when the chat has one. It
//! cuts the project-notes and vault **indexes** (the largest segments;
//! they exist for the parent to choose what to read, and a child's task
//! should name what it needs), the user's and the model's standing
//! instructions (about how the assistant talks to the user — a child
//! reports to its parent), the Chat instructions (a Chat cannot spawn:
//! the policy refuses `Agent`), the library prompt (the parent's persona,
//! not the child's), and the ask-note (a subagent cannot pause for the
//! card; telling it a person answers would be false). Every child's first
//! request writes its own cache anyway (104's table: 26k for a Haiku
//! child), so the brief's few hundred to few thousand tokens ride on a
//! write that was already being paid.

use super::ask::{HookReply, shell_quote};
use nightloom_core::{SegmentKind, SystemPrompt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The brief's file name inside the chat's directory.
pub const BRIEF_FILE: &str = "subagent-brief.txt";

/// The hook's matcher. ~~`Agent|Task` — the tool's current name and its
/// older one~~ — **every tool since 2026-09-22 (nightshift backlog 165,
/// pass 2):** the one hook process now also enforces the turn's budget
/// ([`budget_verdict`]) on every call of the main thread, its subagents
/// and a council's seats, and only an `Agent`/`Task` call goes on to the
/// brief and the spawn caps ([`is_spawn`]). A JavaScript pattern, as the
/// Chat policy's is (`agent/mod.rs`, measured on 2.1.263).
pub const BRIEF_MATCHER: &str = ".*";

/// Whether a hook call is a spawn (the `Agent` tool; `Task` is its older
/// name, still what the init line lists).
pub fn is_spawn(tool_name: &str) -> bool {
    tool_name == "Agent" || tool_name == "Task"
}

/// The brief's opening tag — also the mark [`decide`] looks for at the
/// top of a task, so a task that already carries a brief (a nested
/// subagent's, spawned by a child whose own task began with one and who
/// copied it) is not given a second.
pub const BRIEF_OPEN: &str = "<nightloom-subagent-brief>";
const BRIEF_CLOSE: &str = "</nightloom-subagent-brief>";

/// How many subagents one turn may spawn (2026-09-17 ~20:40, his report:
/// a research turn spun up fourteen and "it's gonna kill my usage very
/// quickly"). The hook counts spawns in [`SPAWNS_FILE`] and refuses past
/// this with [`spawn_cap_reason`]; [`reset_spawns`] zeroes the count when
/// a turn starts (not when a deferred call resumes — that is the same
/// turn). A per-chat setting for the number is nightshift backlog 164.
pub const SPAWN_CAP: usize = 6;
/// The per-turn spawn count, beside the brief.
pub const SPAWNS_FILE: &str = "subagent-spawns.txt";
/// What a subagent's `log_run` / `write_state` call is refused with (803):
/// the chain's two files are the main chat's, like its budget.
pub const SUBAGENT_CHAIN_DENIED: &str = "Not run: only the main chat writes the run log and the state file. Put what you found in your report and carry on with your task.";

/// The refusal the model reads when the cap is reached — his wording.
/// ~~"The limit is set beside \"Subagents run on auto\""~~ — struck
/// 2026-09-18 (the review of `a4a681f`): no such setting exists; the cap
/// is this constant until backlog 165 builds the per-chat number, and a
/// sentence naming a control that is not there is one the parent repeats
/// to him.
pub fn spawn_cap_reason(cap: usize) -> String {
    format!(
        "Nightloom's limit is {cap} subagents in one turn, and this turn has spawned {cap}. \
         Wait for the running ones to finish and use their reports; if what is left is \
         small enough, do it yourself."
    )
}

/// Zero the turn's spawn count. Called when a turn starts.
pub fn reset_spawns(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(SPAWNS_FILE));
}

// ---- the family of limits (nightshift backlog 165, 2026-09-18) ---------------

/// The subagent limits, each a setting with a default, written into the
/// chat's directory as [`LIMITS_FILE`] so the hook (a separate process
/// per `Agent` call) reads them without settings plumbing.
///
/// Three are the CLI's own and are *passed*, never re-implemented
/// (`external`, read from the 2.1.263 bundle's strings on 2026-09-18):
/// `concurrent` is `CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS` (the CLI's
/// default 20; past it the Agent call is refused with *Concurrent
/// subagent limit reached. You can run N subagents at once. Do not
/// retry…* and counted under `subagent_stats.refused.concurrency_limit`);
/// `depth` is `CLAUDE_CODE_MAX_SUBAGENT_SPAWN_DEPTH` (default 3, a
/// GrowthBook value `tengu_hazel_trellis` when unset; *Subagent nesting
/// limit reached (depth d of D)…*, `refused.depth_limit`); the budget is
/// `--max-budget-usd`, already the rail's *Budget* field
/// (`AgentSpec::max_budget_usd`; *Budget limit reached ($x spent of the $y
/// maximum). New agents cannot be started…*, `refused.budget`, and the
/// turn ends `error_max_budget_usd`). The other three are Nightloom's
/// hook: `per_turn` (the 6 of `a4a681f`), `per_day` (a running count per
/// chat across turns, zeroed when the date changes), and the usage-aware
/// pair — at `slow_at` percent of the five-hour window the per-turn cap
/// drops to `slow_to`; at `stop_at` every spawn is refused with the reset
/// time in the reason. The percent is the freshest of the desktop's
/// gauge (`plan_usage::current`: the Claude app's sample and the CLI's cache
/// file, which `claude -p "/usage"` refreshes for zero tokens — 166's
/// reading) and the last `rate_limit_event` this chat's turns carried
/// ([`USAGE_FILE`], written by the translator as each arrives).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SubagentLimits {
    #[serde(default = "d_per_turn")]
    pub per_turn: usize,
    #[serde(default = "d_concurrent")]
    pub concurrent: usize,
    #[serde(default = "d_depth")]
    pub depth: usize,
    #[serde(default = "d_per_day")]
    pub per_day: usize,
    #[serde(default = "d_slow_at")]
    pub slow_at: u8,
    #[serde(default = "d_slow_to")]
    pub slow_to: usize,
    #[serde(default = "d_stop_at")]
    pub stop_at: u8,
    /// Pass 2 (2026-09-22): how much of the five-hour window one message
    /// — the main thread plus every subagent and council seat it starts
    /// — may spend before every further tool call is refused with "stop
    /// and report" ([`budget_verdict`]). Blocker 278, his answer: 35.
    #[serde(default = "d_budget_pct")]
    pub budget_pct: u8,
    /// Pass 2: the model subagents run on — the chat's own, or Sonnet for
    /// read-heavy scans. Blocker 280, his answer: the chat's own.
    #[serde(default)]
    pub model: SubagentModel,
    /// Which limits he has switched off (nightshift backlog 253,
    /// 2026-09-29: "if I don't want that limit to apply at all, then I
    /// just disable it"). The number stays as he set it, for when he
    /// switches it back on; [`SubagentLimits::effective`] is what acts.
    #[serde(default)]
    pub off: LimitsOff,
    /// Nightshift backlog 329 (2026-10-08, default applied — blocker
    /// 1290): how many subagents one subagent may start of its own. Past
    /// it the spawn is refused with a note to do the work itself or ask
    /// the main agent; each one let through is reported to the main agent.
    #[serde(default = "d_nested")]
    pub nested: usize,
}

/// One switch per limit (backlog 253); `slow` covers the `slow_at` /
/// `slow_to` pair, which only act together. All on (false) by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LimitsOff {
    pub per_turn: bool,
    pub concurrent: bool,
    pub depth: bool,
    pub per_day: bool,
    pub slow: bool,
    pub stop_at: bool,
    pub budget_pct: bool,
    pub nested: bool,
}

/// "No limit" for the CLI's own two (backlog 253, blocker 610 answered
/// "i meant truly unlimited"). The CLI has no off value for either: CLI
/// 2.1.284 reads each env var as a digits-only integer >= 1 with no upper
/// bound (`D.int({min:1,digitsOnly:!0})`), and refuses a spawn only when
/// the running count is not below it (`getConcurrentSubagents()<e`) or the
/// depth reaches it (`Tt>=kt`) — `external`, read from the binary's
/// strings on 2026-09-29. A million is past any count a chat can reach.
pub const CLI_UNLIMITED: usize = 1_000_000;

/// A percent no reading reaches (readings are 0..=100): a stop line or a
/// slow line at this value never fires, and is not shown as a line.
pub const NEVER_PCT: u8 = u8::MAX;

/// Which model a spawned subagent runs on (backlog 165, pass 2; nightshift
/// 257, blocker 584). `Choose` leaves the call's `model` as the parent
/// wrote it — the Subagents layer gives it his rule for choosing; `Same`
/// sets it to the chat's own model whatever the parent wrote; `Sonnet`
/// sets it to `sonnet` unless the parent asked for `haiku`, which is
/// cheaper still. ~~`Chat` (leave the call alone) was the default~~ —
/// 2026-09-28: a stored `chat` reads as `Choose` (blocker 585): it never
/// enforced anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubagentModel {
    #[default]
    #[serde(alias = "chat")]
    Choose,
    Same,
    Sonnet,
}

/// What the hook does to a spawn's `model` input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnModel {
    Leave,
    Set(&'static str),
    /// Drop the parent's pick so the spawn inherits the chat's model (a
    /// `Same` chat whose model the hook cannot name).
    Clear,
}

impl SubagentModel {
    /// What the spawn's input should carry, given what the parent wrote
    /// and the chat's model as an Agent-tool alias ([`agent_alias`]).
    pub fn for_spawn(self, asked: Option<&str>, chat: Option<&'static str>) -> SpawnModel {
        match (self, asked, chat) {
            (Self::Choose, _, _) => SpawnModel::Leave,
            (Self::Same, a, Some(c)) if a == Some(c) => SpawnModel::Leave,
            (Self::Same, _, Some(c)) => SpawnModel::Set(c),
            (Self::Same, None, None) => SpawnModel::Leave,
            (Self::Same, Some(_), None) => SpawnModel::Clear,
            (Self::Sonnet, Some("haiku" | "sonnet"), _) => SpawnModel::Leave,
            (Self::Sonnet, _, _) => SpawnModel::Set("sonnet"),
        }
    }
}

/// A chat's model (an alias or a full id) as the Agent tool's `model`
/// takes it: CLI 2.1.283 accepts only `sonnet`, `opus`, `haiku`, `fable`.
pub fn agent_alias(model: &str) -> Option<&'static str> {
    let m = model.to_ascii_lowercase();
    ["fable", "opus", "sonnet", "haiku"]
        .into_iter()
        .find(|a| m.contains(a))
}

fn d_per_turn() -> usize {
    SPAWN_CAP
}
// ~~20, the CLI's own default~~ — 4 since 2026-09-22 (blocker 279, his
// answer): six at once burned the window faster than any gauge could
// react (the Stuart 9 diagnosis).
fn d_concurrent() -> usize {
    4
}
fn d_budget_pct() -> u8 {
    35
}
fn d_depth() -> usize {
    3
}
// ~~30 a day; slow from 70% to 2; stop at 90%~~ — his answer to blocker
// 271 (2026-09-18): "No limit on how many a chat can spawn in a day.
// Maybe the 6 at once drop to 4. Stop at 85%." Zero is no day cap.
fn d_per_day() -> usize {
    0
}

fn d_nested() -> usize {
    2
}
fn d_slow_at() -> u8 {
    70
}
fn d_slow_to() -> usize {
    4
}
fn d_stop_at() -> u8 {
    85
}

impl Default for SubagentLimits {
    fn default() -> Self {
        Self {
            per_turn: d_per_turn(),
            concurrent: d_concurrent(),
            depth: d_depth(),
            per_day: d_per_day(),
            slow_at: d_slow_at(),
            slow_to: d_slow_to(),
            stop_at: d_stop_at(),
            budget_pct: d_budget_pct(),
            model: SubagentModel::default(),
            off: LimitsOff::default(),
            nested: d_nested(),
        }
    }
}

impl SubagentLimits {
    /// The limits as they act, with every switched-off one made inert
    /// (backlog 253): no per-turn cap (`usize::MAX`), no day cap (0, as
    /// blocker 271 already reads it), no slow or stop line
    /// ([`NEVER_PCT`]), no per-message budget (0, as `usage_line` already
    /// reads it). ~~The CLI's two (`concurrent`, `depth`) are dropped from
    /// [`Self::env`] instead: off, Nightloom passes nothing and the CLI's
    /// own default applies (blocker 610).~~ 2026-09-29, blocker 610's
    /// answer ("i meant truly unlimited"): the CLI's two are passed as
    /// [`CLI_UNLIMITED`] — passing nothing left its own 20 and 3 in force.
    /// Idempotent.
    pub fn effective(&self) -> Self {
        let mut l = *self;
        if l.off.concurrent {
            l.concurrent = CLI_UNLIMITED;
        }
        if l.off.depth {
            l.depth = CLI_UNLIMITED;
        }
        if l.off.per_turn {
            l.per_turn = usize::MAX;
        }
        if l.off.per_day {
            l.per_day = 0;
        }
        if l.off.slow {
            l.slow_at = NEVER_PCT;
        }
        if l.off.stop_at {
            l.stop_at = NEVER_PCT;
        }
        if l.off.budget_pct {
            l.budget_pct = 0;
        }
        if l.off.nested {
            l.nested = usize::MAX;
        }
        l
    }

    /// The CLI's own limits, as the environment the process is spawned
    /// with. The budget rides as a flag (`--max-budget-usd`), not here.
    /// One switched off (backlog 253) goes as [`CLI_UNLIMITED`].
    pub fn env(&self) -> Vec<(&'static str, String)> {
        let l = self.effective();
        vec![
            (
                "CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS",
                l.concurrent.to_string(),
            ),
            ("CLAUDE_CODE_MAX_SUBAGENT_SPAWN_DEPTH", l.depth.to_string()),
        ]
    }

    /// The per-turn cap in force at a window reading: lowered to
    /// `slow_to` from `slow_at` percent. `None` for no reading.
    pub fn turn_cap_at(&self, five_hour_pct: Option<u8>) -> usize {
        match five_hour_pct {
            Some(p) if p >= self.slow_at => self.per_turn.min(self.slow_to),
            _ => self.per_turn,
        }
    }
}

/// The limits, beside the brief.
pub const LIMITS_FILE: &str = "subagent-limits.json";
/// The per-chat, per-day spawn count: `YYYY-MM-DD n`.
pub const DAY_SPAWNS_FILE: &str = "subagent-spawns-day.txt";
/// The freshest wire reading of the window: `<five-hour %> <resets-at unix
/// seconds or -> <sampled-at unix ms>`.
pub const USAGE_FILE: &str = "subagent-usage.txt";

/// Writes the limits as they act ([`SubagentLimits::effective`]), so the
/// hook, which reads this file at each spawn, never sees a switched-off
/// limit's number.
pub fn write_limits(dir: &Path, limits: &SubagentLimits) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        dir.join(LIMITS_FILE),
        serde_json::to_string_pretty(&limits.effective()).unwrap_or_default(),
    )
}

/// The one-time switch of blocker 1757 (his answer, 2026-11-10: "Yes,
/// switch them"): every chat's [`LIMITS_FILE`] under `log_dir/ask/` whose
/// `model` is `same` is rewritten to `choose`, the bytes of every other
/// field left exactly as they were. A file that is not a JSON object, has
/// another model, or cannot be read is left alone. Returns how many were
/// switched. The window runs it once (its marker); it never runs again,
/// so a chat he sets back to Same stays Same.
pub fn switch_same_to_choose(log_dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(log_dir.join("ask")) else {
        return 0;
    };
    let mut switched = 0;
    for entry in entries.flatten() {
        let path = entry.path().join(LIMITS_FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Some(next) = same_to_choose(&text)
            && std::fs::write(&path, next).is_ok()
        {
            switched += 1;
        }
    }
    switched
}

/// The text of a limits file with its top-level `"model": "same"` made
/// `"choose"`, or `None` when its model is not `same`. Only that value's
/// bytes change (pure; [`switch_same_to_choose`]).
fn same_to_choose(text: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    if v.get("model").and_then(|m| m.as_str()) != Some("same") {
        return None;
    }
    // The key is a top-level one and the files hold no nested `model`
    // (the struct has none), so the single `"model"` key is it.
    const KEY: &str = "\"model\"";
    const SAME: &str = "\"same\"";
    let key = text.find(KEY)?;
    if text[key + 1..].contains(KEY) {
        return None;
    }
    let after = &text[key + KEY.len()..];
    let colon = after.find(':')?;
    if !after[..colon].trim().is_empty() {
        return None;
    }
    let rest = &after[colon + 1..];
    let value = rest.len() - rest.trim_start().len();
    if !rest[value..].starts_with(SAME) {
        return None;
    }
    let at = key + KEY.len() + colon + 1 + value;
    let out = format!("{}\"choose\"{}", &text[..at], &text[at + SAME.len()..]);
    // What is written reads back as the same limits with Choose.
    let check: serde_json::Value = serde_json::from_str(&out).ok()?;
    let mut want = v;
    want["model"] = serde_json::Value::from("choose");
    (check == want).then_some(out)
}

/// The chat's model, beside the limits, for `SubagentModel::Same` (257).
pub const CHAT_MODEL_FILE: &str = "subagent-chat-model.txt";

/// Writes the chat's model for the hook; `None` removes a stale one.
pub fn write_chat_model(dir: &Path, model: Option<&str>) {
    let path = dir.join(CHAT_MODEL_FILE);
    match model.map(str::trim).filter(|m| !m.is_empty()) {
        Some(m) => {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(path, m);
        }
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The chat's model as an Agent-tool alias, if one was written.
pub fn read_chat_alias(dir: &Path) -> Option<&'static str> {
    std::fs::read_to_string(dir.join(CHAT_MODEL_FILE))
        .ok()
        .and_then(|m| agent_alias(&m))
}

/// The chat's limits, or the defaults when none were written (a chat
/// older than the file, a directory the hook cannot read).
pub fn read_limits(dir: &Path) -> SubagentLimits {
    std::fs::read_to_string(dir.join(LIMITS_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// The window as a turn's `rate_limit_event` reported it, for the hook.
pub fn write_usage(dir: &Path, five_hour_pct: u8, resets_at: Option<i64>, at_ms: i64) {
    let _ = std::fs::create_dir_all(dir);
    let resets = resets_at
        .map(|r| r.to_string())
        .unwrap_or_else(|| "-".into());
    let _ = std::fs::write(
        dir.join(USAGE_FILE),
        format!("{five_hour_pct} {resets} {at_ms}\n"),
    );
}

/// One reading of the five-hour window: percent, reset time, when taken.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowReading {
    pub five_hour_pct: u8,
    pub resets_at: Option<i64>,
    pub sampled_at_ms: i64,
}

fn read_usage_file(dir: &Path) -> Option<WindowReading> {
    let s = std::fs::read_to_string(dir.join(USAGE_FILE)).ok()?;
    let mut it = s.split_whitespace();
    let pct: u8 = it.next()?.parse().ok()?;
    let resets_at = it.next().and_then(|r| r.parse::<i64>().ok());
    let sampled_at_ms: i64 = it.next()?.parse().ok()?;
    Some(WindowReading {
        five_hour_pct: pct,
        resets_at,
        sampled_at_ms,
    })
}

/// The oldest five-hour reading a stop decision stands on (item 955; was
/// a whole window, 5 h). Past it the hook refreshes first
/// ([`decide_usage`]); a reading still older after that is no reading.
pub const STOP_MAX_AGE_MS: i64 = 10 * 60 * 1000;

/// A reading still worth acting on: its window has not reset since, and
/// it is not older than [`STOP_MAX_AGE_MS`] (a 30-minute-old 79% must not
/// pass a call the window's real 85% would stop — 955; and a stale 92%
/// would refuse spawns into a fresh window). Pure over its inputs.
pub fn current(reading: Option<WindowReading>, now_ms: i64) -> Option<WindowReading> {
    within(reading, now_ms, STOP_MAX_AGE_MS)
}

/// [`current`] at a whole window's age: what his message's line shows and
/// the ledger's start is pinned from (nothing is decided there), with the
/// reading's age beside it.
fn shown(reading: Option<WindowReading>, now_ms: i64) -> Option<WindowReading> {
    within(reading, now_ms, 5 * 60 * 60 * 1000)
}

fn within(reading: Option<WindowReading>, now_ms: i64, max_ms: i64) -> Option<WindowReading> {
    let r = reading?;
    if let Some(reset) = r.resets_at
        && reset * 1000 <= now_ms
    {
        return None;
    }
    (now_ms - r.sampled_at_ms <= max_ms).then_some(r)
}

/// The freshest of the two readings, or none. Pure over its inputs.
pub fn freshest(
    wire: Option<WindowReading>,
    gauge: Option<WindowReading>,
) -> Option<WindowReading> {
    match (wire, gauge) {
        (Some(w), Some(g)) => Some(if w.sampled_at_ms >= g.sampled_at_ms {
            w
        } else {
            g
        }),
        (w, g) => w.or(g),
    }
}

/// The gauge's reading on hand — no refresh, no latency. What a turn's
/// start is measured from ([`begin_turn`]).
fn gauge_on_hand() -> Option<WindowReading> {
    // Max age: on hand (954); `reading_on_hand` keeps it only within 2 min.
    reading_of(crate::plan_usage::current(
        crate::plan_usage::MaxAge::OnHand,
    ))
}

fn reading_of(u: crate::plan_usage::PlanUsage) -> Option<WindowReading> {
    let pct = u.five_hour?;
    let resets_at = u.five_hour_resets_unix();
    Some(WindowReading {
        five_hour_pct: pct,
        resets_at,
        sampled_at_ms: u.sampled_at_ms.unwrap_or(0),
    })
}

/// `HH:MM` local for the reason, or "when it resets".
/// `at 5:10 AM` — his 12-hour clock (item 611; was `at 05:10`).
fn reset_words(resets_at: Option<i64>) -> String {
    match resets_at.and_then(|r| chrono::DateTime::from_timestamp(r, 0)) {
        Some(t) => {
            let local = t.with_timezone(&chrono::Local);
            format!("at {}", local.format("%-I:%M %p"))
        }
        None => "when the window resets".to_string(),
    }
}

/// The refusal when the window is past `stop_at` — the reset time in it,
/// so the parent can say when rather than retry.
pub fn window_stop_reason(pct: u8, stop_at: u8, resets_at: Option<i64>) -> String {
    format!(
        "Nightloom refuses new subagents while the plan's five-hour window is at {pct}% \
         (the limit is {stop_at}%). It resets {}. Until then do the work yourself with \
         your own tools, or tell the user what is left and stop; do not retry the spawn.",
        reset_words(resets_at)
    )
}

/// The per-turn refusal when the cap was lowered by the window.
pub fn slowed_cap_reason(cap: usize, pct: u8, slow_at: u8) -> String {
    format!(
        "Nightloom's limit is {cap} subagents in this turn while the plan's five-hour \
         window is at {pct}% (it is lowered from the usual cap past {slow_at}%), and this \
         turn has spawned {cap}. Wait for the running ones to finish and use their reports; \
         if what is left is small enough, do it yourself."
    )
}

/// The refusal of any tool call once the window is past `stop_at`
/// (pass 2): not a spawn this time — the call itself.
pub fn window_stop_all_reason(pct: u8, stop_at: u8, resets_at: Option<i64>) -> String {
    format!(
        "Nightloom refuses further tool calls: the plan's five-hour window is at {pct}% \
         (the stop line is {stop_at}%). It resets {}. Stop now and report to the user, in \
         your reply, what you have and what is left; do not retry this or any other call.",
        reset_words(resets_at)
    )
}

/// The refusal once this message has spent its share of the window.
pub fn budget_spent_reason(spent: u8, budget: u8, pct: u8, start: u8) -> String {
    format!(
        "Nightloom refuses further tool calls: this message has spent {spent}% of the plan's \
         five-hour window (from {start}% to {pct}%), and its budget is {budget}% per message. \
         Stop now and report to the user, in your reply, what you have and what is left — a \
         reply needs no tool; do not retry this or any other call."
    )
}

// ---- the usage line (nightshift backlog 249, 2026-09-27) ----
//
// The model sees its usage while it works: one line, as the hook's
// `additionalContext` on an allowed call (Step 0 of 249 measured that it
// reaches the model, a subagent's calls included). It fires at every
// spawn, at each process's first call of the message (a subagent's is its
// launch, seen from its side; the main thread's, since backlog 250, is
// where the pacing rule has it size the plan), each time this message's
// spend crosses into another 5-point band, and on
// every call once the message is past half its budget. The weekly figure
// is shown and never capped (blocker 583).

/// The band width, in window points, between two showings of the line.
pub const USAGE_BAND: u8 = 5;

/// From this weekly figure up, the week's band is one point wide (938):
/// near the plan's weekly stop each point is worth a line to a main
/// thread that waits on helpers; below it, [`USAGE_BAND`] points.
pub const WEEK_FINE_FROM: u8 = 90;

/// The weekly figure's band (938): `w / 5` below [`WEEK_FINE_FROM`], then
/// one per point — 85 → 17, 90 → 18, 97 → 25.
pub fn week_band(w: u8) -> u8 {
    if w < WEEK_FINE_FROM {
        w / USAGE_BAND
    } else {
        WEEK_FINE_FROM / USAGE_BAND + (w - WEEK_FINE_FROM)
    }
}

/// The weekly figure on hand from the gauge's files (938: the drive loop's
/// line to an idle main thread), as the hook reads it: younger than a
/// five-hour window and its week not reset since. No refresh.
pub fn week_on_hand(now_ms: i64) -> Option<u8> {
    // Max age: on hand (954), then `week_of`'s five hours.
    week_of(
        &crate::plan_usage::current(crate::plan_usage::MaxAge::OnHand),
        now_ms,
    )
}

/// Whether the line is due on this call, pure: `Some(band)` to show it and
/// record `band` for `who` (`""` the main thread, else the `agent_id`).
pub fn usage_due(b: &TurnBudget, who: &str, spawn: bool) -> Option<u8> {
    let spent = b.spent_pct();
    let band = spent.map_or(0, |s| s / USAGE_BAND);
    let last = b.usage_shown.get(who).copied();
    let first = last.is_none();
    let crossed = band > last.unwrap_or(0);
    let past_half = b.budget_pct > 0 && spent.is_some_and(|s| s as u16 * 2 >= b.budget_pct as u16);
    (spawn || first || crossed || past_half).then_some(band.max(last.unwrap_or(0)))
}

/// The line itself, from what is known — `None` when nothing is. The
/// message's part needs the ledger's start and a reading; the context part
/// is the caller's own process's, never a guess.
pub fn usage_line(
    b: Option<&TurnBudget>,
    reading: Option<WindowReading>,
    week: Option<u8>,
    context: Option<u64>,
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let (Some(b), Some(r)) = (b, reading)
        && let Some(start) = b.start_pct
    {
        let spent = r.five_hour_pct.saturating_sub(start);
        parts.push(if b.budget_pct > 0 {
            format!("this message {spent}% of its {}% budget", b.budget_pct)
        } else {
            format!("this message {spent}% (no per-message budget)")
        });
    }
    if let Some(r) = reading {
        // A stop line switched off (backlog 253) is `NEVER_PCT`: not a line.
        // A declared cap (538) is the line, named with its mode and who set it.
        match (
            b.and_then(|b| b.cap.as_ref())
                .filter(|c| c.window == super::budget::CapWindow::FiveHour),
            b.map(|b| b.stop_at).filter(|s| *s > 0 && *s <= 100),
        ) {
            (Some(cap), _) => parts.push(format!(
                "5-hour {}% (cap {}%: {}, {})",
                r.five_hour_pct,
                cap.percent,
                cap.mode.words(),
                match cap.source.as_str() {
                    "model" => "from your set_budget call",
                    "user" => "set by Swaraag in the window",
                    _ => "from his message",
                }
            )),
            (None, Some(stop)) => {
                parts.push(format!("5-hour {}% (stop line {stop}%)", r.five_hour_pct))
            }
            (None, None) => parts.push(format!("5-hour {}%", r.five_hour_pct)),
        }
    }
    // A weekly cap (935) is named beside the week's figure.
    match (
        week,
        b.and_then(|b| b.cap.as_ref())
            .filter(|c| c.window == super::budget::CapWindow::Weekly),
    ) {
        (Some(w), Some(cap)) => parts.push(format!(
            "week {w}% (cap {}%: {}, {})",
            cap.percent,
            cap.mode.words(),
            match cap.source.as_str() {
                "model" => "from your set_budget call",
                "user" => "set by Swaraag in the window",
                _ => "from his message",
            }
        )),
        (Some(w), None) => parts.push(format!("week {w}%")),
        (None, _) => {}
    }
    if let Some(c) = context {
        parts.push(if c < 1000 {
            "context <1k".to_string()
        } else {
            format!("context {}k", (c + 500) / 1000)
        });
    }
    (!parts.is_empty()).then(|| format!("Usage: {}", parts.join(" · ")))
}

/// The line with its reading's age (item 955): `Usage (2 min ago): …`, so
/// the model never takes an old figure for a current one. The age is the
/// five-hour reading's — the wire's or the gauge's, whichever the line
/// quotes; a line with no five-hour part (a hidden helper's, or a week
/// alone) is left as it is.
pub fn usage_line_aged(
    line: Option<String>,
    reading: Option<WindowReading>,
    now_ms: i64,
) -> Option<String> {
    let line = line?;
    // A reading with no sample time (a ledger figure from before 955) has
    // no age to say.
    let Some(r) = reading.filter(|r| r.sampled_at_ms > 0) else {
        return Some(line);
    };
    match line.strip_prefix("Usage: ") {
        Some(rest) => Some(format!(
            "Usage ({}): {rest}",
            age_words(now_ms - r.sampled_at_ms)
        )),
        None => Some(line),
    }
}

/// `<1 min ago`, `7 min ago`, `1 h 5 min ago`.
pub fn age_words(age_ms: i64) -> String {
    let min = age_ms.max(0) / 60_000;
    match min {
        0 => "<1 min ago".into(),
        1..=59 => format!("{min} min ago"),
        _ if min % 60 == 0 => format!("{} h ago", min / 60),
        _ => format!("{} h {} min ago", min / 60, min % 60),
    }
}

/// The weekly figure appended to a usage refusal (blocker 583: shown, not
/// capped), or the reason unchanged when there is none.
pub fn with_week(reason: String, week: Option<u8>) -> String {
    match week {
        Some(w) => format!(
            "{reason} (The plan's weekly figure is {w}% — information, not a limit Nightloom sets.)"
        ),
        None => reason,
    }
}

/// The weekly percent from the gauge, when its sample is younger than a
/// five-hour window and its week has not reset since.
fn week_of(u: &crate::plan_usage::PlanUsage, now_ms: i64) -> Option<u8> {
    const FRESH_MS: i64 = 5 * 60 * 60 * 1000;
    let at = u.sampled_at_ms?;
    if now_ms - at > FRESH_MS {
        return None;
    }
    if let Some(reset) = u.seven_day_resets_unix()
        && reset * 1000 <= now_ms
    {
        return None;
    }
    u.seven_day
}

/// The context size of the process making the call, from the CLI's own
/// session file: the last assistant message's input (fresh + cache read +
/// cache written). The main thread's file is `transcript`; a subagent's is
/// `<transcript without .jsonl>/subagents/agent-<id>.jsonl` (measured in
/// 249 Step 0). Only the file's tail is read. `None` when it is not there.
pub fn context_tokens(transcript: &Path, agent_id: Option<&str>) -> Option<u64> {
    use std::io::{Read as _, Seek as _};
    const TAIL: u64 = 512 * 1024;
    let path = match agent_id {
        Some(id) => transcript
            .with_extension("")
            .join("subagents")
            .join(format!("agent-{id}.jsonl")),
        None => transcript.to_path_buf(),
    };
    let mut f = std::fs::File::open(&path).ok()?;
    let len = f.metadata().ok()?.len();
    let from = len.saturating_sub(TAIL);
    f.seek(std::io::SeekFrom::Start(from)).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    for line in text.lines().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v.get("type").and_then(Value::as_str) != Some("assistant")
            || (agent_id.is_none() && v.get("isSidechain").and_then(Value::as_bool) == Some(true))
        {
            continue;
        }
        let Some(u) = v.pointer("/message/usage") else {
            continue;
        };
        let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
        let total =
            n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens");
        if total > 0 {
            return Some(total);
        }
    }
    None
}

// ---- the chat's earlier subagents (nightshift backlog 293 addition, 2026-10-03) ----
//
// The subagents layer tells the model to reuse a finished subagent unless
// it is past ~300k and to mind the cache's lifetime, but it never saw any
// subagent's actual state. At each launch the usage line now lists the
// chat's earlier subagents, newest first: id, what it was for, its context
// now, minutes since it last ran, its cache lifetime and whether that is
// still warm, and "past retirement" over 300k.

/// Past this much context a subagent is retired (practices §3; the
/// subagents layer's "about 300k").
pub const RETIRE_TOKENS: u64 = 300_000;
/// At most this many earlier subagents are listed.
pub const EARLIER_CAP: usize = 8;

/// One earlier subagent of this chat, as its files on disk say.
#[derive(Debug, Clone, PartialEq)]
pub struct EarlierAgent {
    pub id: String,
    /// The spawning call's description (`.meta.json`), when there is one.
    pub name: Option<String>,
    /// Its context now: its transcript's last message usage.
    pub context: Option<u64>,
    /// When its transcript was last written (unix ms): when it last ran.
    pub last_ms: i64,
    /// `subagent_type: reusable` (a 1-hour cache) by its `.meta.json`
    /// `agentType`; anything else, or no meta, is the 5-minute cache.
    pub reusable: bool,
    /// Nightloom told it to wrap up at [`STOP_TOKENS`] (707), by the
    /// chat's [`STOPS_FILE`]; set by [`mark_stops`].
    pub wrap_asked: bool,
}

/// Mark the helpers Nightloom has told to wrap up (707), so the main
/// thread's view of them says so.
pub fn mark_stops(mut agents: Vec<EarlierAgent>, dir: &Path) -> Vec<EarlierAgent> {
    let stops = read_stops(dir);
    for a in &mut agents {
        a.wrap_asked = stops.contains(&a.id);
    }
    agents
}

/// The chat's subagents beside its session file, `<transcript without
/// .jsonl>/subagents/agent-<id>.jsonl` (+ `agent-<id>.meta.json` for some:
/// `agentType`, `description` — the c6-157 report's reading of the CLI's
/// files), newest first, at most [`EARLIER_CAP`]. `skip` is the id of the
/// process asking, if it is a subagent: not listed as its own peer.
pub fn earlier_agents(transcript: &Path, skip: Option<&str>) -> Vec<EarlierAgent> {
    let dir = transcript.with_extension("").join("subagents");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<EarlierAgent> = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(id) = name
            .strip_prefix("agent-")
            .and_then(|n| n.strip_suffix(".jsonl"))
        else {
            continue;
        };
        if id.is_empty() || skip == Some(id) {
            continue;
        }
        let last_ms = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as i64);
        let meta: Option<Value> =
            std::fs::read_to_string(dir.join(format!("agent-{id}.meta.json")))
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok());
        let field = |k: &str| {
            meta.as_ref()
                .and_then(|m| m.get(k))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        out.push(EarlierAgent {
            id: id.to_string(),
            name: field("description"),
            context: context_tokens(transcript, Some(id)),
            last_ms,
            reusable: field("agentType").as_deref() == Some("reusable"),
            wrap_asked: false,
        });
    }
    out.sort_by(|a, b| b.last_ms.cmp(&a.last_ms).then_with(|| a.id.cmp(&b.id)));
    out.truncate(EARLIER_CAP);
    out
}

impl EarlierAgent {
    /// Its cache still alive: a reusable agent's hour, anything else's
    /// five minutes, since it last ran.
    pub fn warm(&self, now_ms: i64) -> bool {
        let ttl_min: i64 = if self.reusable { 60 } else { 5 };
        now_ms - self.last_ms < ttl_min * 60_000
    }

    /// Worth continuing now (item 693): warm and not past retirement.
    pub fn continuable(&self, now_ms: i64) -> bool {
        self.warm(now_ms) && !self.context.is_some_and(|c| c > RETIRE_TOKENS)
    }
}

/// The list beside a user message or a wake (item 693): only when one of
/// them could be continued now — a list of cold helpers changes nothing
/// there, and launches carry the full list anyway.
pub fn continuable_agents_lines(transcript: &Path, now_ms: i64) -> Option<String> {
    continuable_agents_lines_in(transcript, None, now_ms)
}

/// [`continuable_agents_lines`] with the chat's directory, so a helper
/// Nightloom told to wrap up is marked (707).
pub fn continuable_agents_lines_in(
    transcript: &Path,
    dir: Option<&Path>,
    now_ms: i64,
) -> Option<String> {
    let agents = earlier_agents(transcript, None);
    let agents = match dir {
        Some(d) => mark_stops(agents, d),
        None => agents,
    };
    if !agents.iter().any(|a| a.continuable(now_ms)) {
        return None;
    }
    earlier_agents_lines(&agents, now_ms)
}

/// The list as the launch's context: one line per agent, `None` when the
/// chat has none yet.
pub fn earlier_agents_lines(agents: &[EarlierAgent], now_ms: i64) -> Option<String> {
    if agents.is_empty() {
        return None;
    }
    let mut out = String::from(
        "This chat's earlier subagents, newest first (reuse one with SendMessage while its cache \
         is warm and it is under 300k; retire it past that):",
    );
    for a in agents {
        let mins = (now_ms - a.last_ms).max(0) / 60_000;
        let warm = a.warm(now_ms);
        let name = a
            .name
            .as_deref()
            .map(|n| format!(" ({n})"))
            .unwrap_or_default();
        let ctx = match a.context {
            Some(c) if c < 1000 => "context <1k".to_string(),
            Some(c) => format!("context {}k", (c + 500) / 1000),
            None => "context unknown".to_string(),
        };
        let cache = if a.reusable {
            "1 h cache"
        } else {
            "5 min cache"
        };
        let state = if warm { "warm" } else { "cold" };
        let retire = if a.context.is_some_and(|c| c > RETIRE_TOKENS) {
            " · past retirement (over 300k)"
        } else {
            ""
        };
        let asked = if a.wrap_asked {
            format!(" · asked to wrap up at {}k", STOP_TOKENS / 1000)
        } else {
            String::new()
        };
        out.push_str(&format!(
            "\n- {}{name}: {ctx} · last ran {mins} min ago · {cache}, {state}{retire}{asked}",
            a.id
        ));
    }
    Some(out)
}

// ---- a helper's size and model (nightshift backlog 553 + 540, 2026-11-10) ----
//
// 553, his words: a chat "said it was estimating 500 to 700,000 tokens being
// taken from one sub-agent ... I've never seen you do that because you
// would instead budget differently". The orchestrator sizes each helper's
// task by its context before launching it and splits one that would pass
// the retire mark (practices §3). So every launch from a chat's main thread
// states its estimated context on a line of the call, and the hook refuses
// one with none or one past [`SPLIT_TOKENS`], telling the model to split.
// 540 (blocker 1732, his answer): "Fable for the very hardest task, there
// should be a reason for why Fable is being used" — under `Choose` the
// hook makes Opus the floor and asks Fable for a written reason.

/// The most context one helper's task may be planned at: under the retire
/// mark ([`RETIRE_TOKENS`]) with room for the report (item 554: ~300k
/// stands for Opus 5.5 and Fable 5.2 alike; "past ~250k, finish the step
/// you are on and report").
pub const SPLIT_TOKENS: u64 = 250_000;

/// The line a launch states its size on, as the layers and refusals name it.
pub const ESTIMATE_LABEL: &str = "Estimated context:";

/// The line a Fable launch gives its reason on.
pub const FABLE_LABEL: &str = "Why Fable:";

/// The task text the model wrote, without the brief Nightloom prepends.
fn own_text<'a>(input: &'a Value, field: &str) -> Option<&'a str> {
    let t = input.get(field).and_then(Value::as_str)?;
    Some(match t.find(BRIEF_CLOSE) {
        Some(i) => &t[i + BRIEF_CLOSE.len()..],
        None => t,
    })
}

// ---- what the helper is not shown (nightshift backlog 707, 2026-11-15) ----
//
// 707, measured: a helper's first message was the brief, then the main
// agent's task verbatim, starting "Estimated context: ~130k. … Aim for at
// most ~30 tool calls." — and capped helpers ended at 90–123% of their cap
// in 8 of 11 runs (they anchor on it). The estimate and the Fable reason are
// for the hook's checks and the main agent's planning; a tool-call cap is
// a number the helper steers by instead of the task. The hook reads them
// from the call as written, then hands the helper the task without them.

/// The task as the helper receives it: the `Estimated context:` sentence,
/// the `Why Fable:` line (to its end) and any tool-call budget sentence
/// ("Aim for at most ~30 tool calls.", "about 50 tool calls at most", "a
/// 40 tool-call budget") taken out; a sentence that carried other words
/// keeps them ("…, stop at 2 survivors." stays). Narrow on purpose: a
/// phrase about tool calls with no figure ("no Agent tool calls") stays.
pub fn strip_budget_lines(task: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in task.split('\n') {
        let kept = strip_line(line);
        // A line that held only what was taken out goes; a blank one stays.
        if kept.trim().is_empty() && !line.trim().is_empty() {
            continue;
        }
        out.push(kept);
    }
    out.join("\n")
}

/// One line of [`strip_budget_lines`].
fn strip_line(line: &str) -> String {
    let mut kept: Vec<String> = Vec::new();
    for sentence in sentences(line) {
        let bare = sentence
            .trim_start()
            .trim_start_matches(['-', '*', '>', ' ', '\t'])
            .to_ascii_lowercase();
        if bare.starts_with(&FABLE_LABEL.to_ascii_lowercase()) {
            // The reason runs to the line's end (the refusal asks for "a
            // line of its prompt").
            break;
        }
        if bare.starts_with(&ESTIMATE_LABEL.to_ascii_lowercase()) {
            continue;
        }
        match strip_tool_budget(sentence) {
            Some(rest) if rest.is_empty() => {}
            Some(rest) => kept.push(rest),
            None => kept.push(sentence.trim().to_string()),
        }
    }
    if kept.is_empty() {
        return String::new();
    }
    // A line that lost nothing comes back exactly as it was.
    let joined = kept.join(" ");
    if joined == line.trim() {
        return line.to_string();
    }
    let lead: String = line.chars().take_while(|c| c.is_whitespace()).collect();
    format!("{lead}{joined}")
}

/// A line's sentences: each runs to a `.`, `!` or `?` followed by
/// whitespace (so "~1.5M" does not split), the line's end included.
fn sentences(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let b = line.as_bytes();
    for i in 0..b.len() {
        if matches!(b[i], b'.' | b'!' | b'?') && b.get(i + 1).is_some_and(u8::is_ascii_whitespace) {
            out.push(&line[start..=i]);
            start = i + 1;
        }
    }
    if start < line.len() {
        out.push(&line[start..]);
    }
    out
}

/// A sentence with a tool-call budget: `None` when it has none, else what
/// is left of it once the budget is out (empty when nothing is).
fn strip_tool_budget(sentence: &str) -> Option<String> {
    use std::sync::LazyLock;
    // "a 40 tool-call budget": the sentence is the budget.
    static NOUN: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)~?\d+(?:\s*(?:-|–|to)\s*~?\d+)?[- ]tool[- ]call budget")
            .expect("budget noun regex")
    });
    // "aim for at most ~25 tool calls", "about 25 to 35 tool calls total".
    static PHRASE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)(?:\baim (?:to finish in|for)\s+)?(?:\bat most\s+)?(?:\babout\s+)?~?\d+(?:\s*(?:-|–|to)\s*~?\d+)?\s+tool[- ]calls?(?:\s+(?:at most|max|total|in all))?",
        )
        .expect("budget phrase regex")
    });
    static LABEL: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)^\s*(?:budget|be economical|be efficient|be brief)\s*:\s*")
            .expect("budget label regex")
    });
    if NOUN.is_match(sentence) {
        return Some(String::new());
    }
    if !PHRASE.is_match(sentence) {
        return None;
    }
    let rest = PHRASE.replace_all(sentence, "");
    let rest = LABEL.replace(&rest, "");
    // "stop and report when done or at that point": the point was the cap.
    let rest = rest.replace(" or at that point", "");
    let end = match sentence.trim_end().chars().last() {
        Some(c @ ('.' | '!' | '?')) => c.to_string(),
        _ => String::new(),
    };
    let mut rest = rest
        .trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':' | '.'))
        .replace(" ,", ",")
        .replace(",,", ",");
    // A lone word left ("Use" of "Use at most 12 tool calls") was the cap's.
    if rest.split_whitespace().count() < 2 {
        return Some(String::new());
    }
    // What was left a parenthesis to the cap ("(this is mostly a thinking
    // task; …)") stands as its own sentence.
    if rest.starts_with('(') && rest.ends_with(')') {
        rest = rest[1..rest.len() - 1].trim().to_string();
    }
    let mut chars = rest.chars();
    let first: String = chars
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    Some(format!("{first}{}{end}", chars.as_str()))
}

/// The token count a launch states for its helper's context, from a line
/// of its `description` or `prompt` that names an estimate ("Estimated
/// context: ~150k", "estimate 120–180k tokens", "500,000 to 700,000"):
/// the largest figure on the first such line, so a range is judged by its
/// top. `None` when no line names an estimate with a figure.
pub fn stated_estimate(input: &Value) -> Option<u64> {
    use std::sync::LazyLock;
    static FIGURE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)(\d{1,3}(?:,\d{3})+|\d+(?:\.\d+)?)\s*(k|m|thousand|million)?\b")
            .expect("figure regex")
    });
    for f in ["description", "prompt"] {
        let Some(text) = own_text(input, f) else {
            continue;
        };
        for line in text.lines() {
            if !line.to_ascii_lowercase().contains("estimat") {
                continue;
            }
            let mut top: Option<u64> = None;
            for c in FIGURE.captures_iter(line) {
                let Ok(n) = c[1].replace(',', "").parse::<f64>() else {
                    continue;
                };
                let unit = c.get(2).map(|m| m.as_str().to_ascii_lowercase());
                let tokens = match unit.as_deref() {
                    Some("k" | "thousand") => n * 1_000.0,
                    Some("m" | "million") => n * 1_000_000.0,
                    // A bare figure counts only as a whole token count
                    // ("500,000"), never a percent or a step number.
                    _ if n >= 1_000.0 => n,
                    _ => continue,
                } as u64;
                top = Some(top.map_or(tokens, |t| t.max(tokens)));
            }
            if top.is_some() {
                return top;
            }
        }
    }
    None
}

/// What a `web-fetch` launch with no stated size is planned at (921): the
/// built-in page reader starts near 60k and reads a page or two.
pub const WEB_FETCH_DEFAULT_TOKENS: u64 = 60_000;

/// The one helper type whose size the hook fills in (921). Not widened:
/// every other type still states its own, so sizing stays the habit.
pub const WEB_FETCH_TYPE: &str = "web-fetch";

/// Whether an agent called `name` is defined by the project (`.claude/agents`
/// in the working folder or any folder above it), the user
/// (`~/.claude/agents`) or a plugin (`agents/` anywhere under
/// `~/.claude/plugins`): a defined one is that agent, not the built-in, and
/// stays under the rule. A file counts by its stem or by a `name:` line of
/// its front matter.
fn agent_is_defined(name: &str, cwd: Option<&Path>, home: Option<&Path>) -> bool {
    fn names(dir: &Path, name: &str) -> bool {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return false;
        };
        rd.flatten().any(|e| {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("md") {
                return false;
            }
            if p.file_stem().and_then(|x| x.to_str()) == Some(name) {
                return true;
            }
            std::fs::read_to_string(&p).is_ok_and(|t| {
                t.lines()
                    .skip(1)
                    .take_while(|l| l.trim() != "---")
                    .any(|l| {
                        l.strip_prefix("name:")
                            .is_some_and(|v| v.trim().trim_matches(['"', '\'']) == name)
                    })
            })
        })
    }
    fn under_plugins(dir: &Path, name: &str, depth: u8) -> bool {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return false;
        };
        rd.flatten().any(|e| {
            let p = e.path();
            if !p.is_dir() {
                return false;
            }
            if p.file_name().and_then(|x| x.to_str()) == Some("agents") && names(&p, name) {
                return true;
            }
            depth > 0 && under_plugins(&p, name, depth - 1)
        })
    }
    cwd.is_some_and(|c| {
        c.ancestors()
            .any(|a| names(&a.join(".claude/agents"), name))
    }) || home.is_some_and(|h| {
        names(&h.join(".claude/agents"), name) || under_plugins(&h.join(".claude/plugins"), name, 7)
    })
}

/// The size the hook fills in for a launch that states none (921): the
/// built-in `web-fetch` reader only, and only when no agent of that name
/// is defined.
fn default_estimate(input: &Value, cwd: Option<&Path>, home: Option<&Path>) -> Option<u64> {
    (input.get("subagent_type").and_then(Value::as_str) == Some(WEB_FETCH_TYPE)
        && !agent_is_defined(WEB_FETCH_TYPE, cwd, home))
    .then_some(WEB_FETCH_DEFAULT_TOKENS)
}

/// The refusal for a launch that states no size.
pub fn estimate_missing_reason() -> String {
    format!(
        "Not launched: state this helper's estimated context first — a line in the prompt such \
         as \"{ESTIMATE_LABEL} ~150k\" (the most context it will hold at its peak: its reads, \
         searches and own output, not the tokens billed over the run; a fresh helper starts \
         near 60–100k). Keep each helper's task under {}k; split a bigger one into pieces, each \
         its own helper, launched in turn. Then launch again.",
        SPLIT_TOKENS / 1000
    )
}

/// The refusal for a launch planned past [`SPLIT_TOKENS`].
pub fn estimate_split_reason(estimate: u64) -> String {
    format!(
        "Not launched: this helper is planned at ~{}k of context, past the {}k one helper may \
         be planned at (helpers retire at {}k, where their judgement over a long transcript \
         gets worse). Split the task into pieces of under {}k each — by sub-question, source \
         or file set — and launch each as its own helper, a few at a time, with its own \
         \"{ESTIMATE_LABEL}\" line. If a finished helper under {}k covers part of it, continue \
         that one with SendMessage instead.",
        (estimate + 500) / 1000,
        SPLIT_TOKENS / 1000,
        RETIRE_TOKENS / 1000,
        SPLIT_TOKENS / 1000,
        RETIRE_TOKENS / 1000
    )
}

/// The size check on one launch, pure: `nested` is a subagent's own
/// launch, whose brief does not carry the rule, so only a stated size past
/// the mark refuses it.
pub fn estimate_verdict(estimate: Option<u64>, nested: bool) -> Result<(), String> {
    match estimate {
        Some(e) if e > SPLIT_TOKENS => Err(estimate_split_reason(e)),
        Some(_) => Ok(()),
        None if nested => Ok(()),
        None => Err(estimate_missing_reason()),
    }
}

/// Whether the call's own text has a line carrying `label` (case aside)
/// with something after it, or any of `also`.
fn has_reason(input: &Value, label: &str, also: &[&str]) -> bool {
    let label = label.to_ascii_lowercase();
    ["description", "prompt"]
        .iter()
        .filter_map(|f| own_text(input, f))
        .flat_map(str::lines)
        .map(str::to_ascii_lowercase)
        .any(|l| {
            l.find(&label).is_some_and(|i| {
                !l[i + label.len()..]
                    .trim_matches(|c: char| c.is_whitespace() || c == '-' || c == '.' || c == ':')
                    .is_empty()
            }) || also.iter().any(|a| l.contains(a))
        })
}

/// What `Choose` does with a launch's model: a launch naming no model runs
/// on opus; Fable needs a reason line or the launch is refused; opus,
/// sonnet and haiku are left as named — the Subagents layer gives the
/// model the table by kind (nightshift 1024, 918's measured table: haiku
/// for lookups and searches, sonnet for small edits and reviews, opus for
/// builds and research). ~~Opus is the floor: sonnet or haiku without "the
/// user asked for" it runs on opus, with a note (540)~~ — 2026-11-27 (1024;
/// his ack of 918's table, 2026-11-26, and "what about nightloom?"). A fork
/// and a checkpoint run the chat's own model, as before. The note slot is
/// kept for a later rule; nothing fills it now.
pub fn choose_model(input: &Value) -> Result<(SpawnModel, Option<String>), String> {
    let kind = input.get("subagent_type").and_then(Value::as_str);
    if matches!(kind, Some("fork")) || kind == Some(super::fork::CHECKPOINT_AGENT) {
        return Ok((SpawnModel::Leave, None));
    }
    let asked = input
        .get("model")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase);
    match asked.as_deref() {
        None | Some("") | Some("inherit") => Ok((SpawnModel::Set("opus"), None)),
        Some(m) if m.contains("opus") => Ok((SpawnModel::Leave, None)),
        Some(m) if m.contains("fable") => {
            if has_reason(input, FABLE_LABEL, &["fable because"]) {
                Ok((SpawnModel::Leave, None))
            } else {
                Err(format!(
                    "Not launched: Fable 5.2 is for the very hardest tasks only (a multi-file \
                     systems build, or hard research that is a hard reasoning problem; never a \
                     search, survey or read-and-summarise helper), and a Fable launch says why on \
                     a line of its \
                     prompt: \"{FABLE_LABEL} <the reason this task needs it>\". Add the line and \
                     launch again, or launch it on opus (Opus 5.5), the default — or haiku for a \
                     lookup or search, sonnet for a small edit or review."
                ))
            }
        }
        Some(_) => Ok((SpawnModel::Leave, None)),
    }
}

/// How often a process sees its own context size: each time it crosses into
/// another band of this width (553; item 554: neither Opus 5.5 nor Fable 5.2
/// is told its context size, and Fable did far better when shown it).
pub const CONTEXT_BAND: u64 = 50_000;

/// Whether a process's context earns the usage line on this call, pure:
/// `Some(band)` to show it and record `band` for the process. Due on
/// crossing into a higher [`CONTEXT_BAND`], and on every call of a helper
/// past [`SPLIT_TOKENS`] (the wrap-up note rides on it).
pub fn context_due(last: Option<u64>, context: Option<u64>, subagent: bool) -> Option<u64> {
    let c = context?;
    let band = c / CONTEXT_BAND;
    let crossed = band > last.unwrap_or(0);
    (crossed || (subagent && c > SPLIT_TOKENS)).then_some(band.max(last.unwrap_or(0)))
}

/// Where Nightloom tells a helper to wrap up, once (707; practices §3's
/// "past ~285k, finish the step you are on and report", his mark of
/// 2026-11-10, which moved 554's 250k).
pub const STOP_TOKENS: u64 = 285_000;

/// The helpers this chat has told to wrap up, one `agent_id` a line,
/// beside the brief: the notice goes once per helper, for the chat's life
/// (a helper continued in a later message is not told again).
pub const STOPS_FILE: &str = "subagent-stops.txt";

/// The one notice a helper gets on its first call past [`STOP_TOKENS`].
pub fn stop_notice(context: u64) -> String {
    format!(
        "[Nightloom] Past ~{}k of context (you are at {}k): if you are a step or two from done, \
         finish; otherwise finish the step you are on, then report, saying what is left.",
        STOP_TOKENS / 1000,
        (context + 500) / 1000
    )
}

/// What the main thread is told when Nightloom has asked one of its
/// helpers to wrap up (707): it rides the main thread's next call.
pub fn stop_main_note(id: &str, name: Option<&str>, context: u64) -> String {
    let who = match name {
        Some(n) => format!("\u{201c}{n}\u{201d} ({id})"),
        None => id.to_string(),
    };
    format!(
        "[Nightloom, not from Swaraag] Your helper {who} passed {}k of context (now {}k), so \
         Nightloom asked it to wrap up: finish the step it is on and report what is left. Expect \
         its report; give what is left to a fresh helper.",
        STOP_TOKENS / 1000,
        (context + 500) / 1000
    )
}

/// Take this helper's one notice: `true` the first time `id` is claimed in
/// the chat, `false` after (or when the file cannot be locked — no notice
/// rather than a repeated one). Under a file lock: a helper's parallel
/// calls run their hooks at once.
pub fn claim_stop(dir: &Path, id: &str) -> bool {
    use std::io::{Read as _, Seek as _, Write as _};
    if id.is_empty() || id.contains('\n') {
        return false;
    }
    let _ = std::fs::create_dir_all(dir);
    let Ok(mut file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(STOPS_FILE))
    else {
        return false;
    };
    if file.lock().is_err() {
        return false;
    }
    let mut have = String::new();
    let _ = file.read_to_string(&mut have);
    if have.lines().any(|l| l.trim() == id) {
        return false;
    }
    let _ = file.seek(std::io::SeekFrom::End(0));
    file.write_all(format!("{id}\n").as_bytes()).is_ok()
}

/// The helpers Nightloom has told to wrap up in this chat.
pub fn read_stops(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(STOPS_FILE))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// What a helper past the retire mark is told on every call (553). Under
/// [`RETIRE_TOKENS`] it says what 554's 250k note said; the hook now sends
/// it only past the retire mark, the one [`stop_notice`] covering 285k.
pub fn context_wrap_note(context: u64) -> String {
    let k = (context + 500) / 1000;
    if context > RETIRE_TOKENS {
        format!(
            "Your context is {k}k, past the {}k retire mark: start nothing new. Finish the step \
             you are on, make your written report current (what is done, what is left, \
             precisely), and hand back now; a fresh helper takes what is left.",
            RETIRE_TOKENS / 1000
        )
    } else {
        format!(
            "Your context is {k}k, past {}k: finish the step you are on, write up what you have \
             and what is left, and report. Start no new line of work.",
            SPLIT_TOKENS / 1000
        )
    }
}

/// The note on a SendMessage to a helper past the retire mark (553): its
/// work stands, but new work goes to a fresh helper.
pub fn retired_recipient_note(id: &str, context: u64) -> String {
    format!(
        "{id} is past retirement ({}k of context, over {}k): ask it only to finish the step it is \
         on and report. Give new work to a fresh helper, briefed with its report's list of what \
         is left, and have a fresh helper review its work before you rely on it.",
        (context + 500) / 1000,
        RETIRE_TOKENS / 1000
    )
}

// ---- the per-message budget (nightshift backlog 165, pass 2, 2026-09-22) ----

/// The turn's budget ledger, beside the brief: written when a turn
/// starts ([`begin_turn`]) with the window reading on hand, updated by
/// every hook call ([`note_reading`]) with the latest reading, and read
/// by the desktop for the live meter (`turn_budget`).
pub const TURN_BUDGET_FILE: &str = "turn-budget.json";

/// A seats phase older than this is not continued by the chair: a
/// council cancelled between its seats and its chair leaves a file the
/// next ordinary turn must not inherit.
const SEATS_CONTINUE_MS: i64 = 10 * 60 * 1000;

/// One message's budget ledger. `start_pct` is the window when the
/// message began — the freshest reading on hand at that moment, no
/// refresh — and is pinned by the first hook reading when none was on
/// hand (a late pin understates the spend, never overstates it).
/// `phase` is `seats` while a council's seats run, `seats-done` between
/// them and the chair, `turn` otherwise.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TurnBudget {
    pub started_at_ms: i64,
    pub budget_pct: u8,
    pub stop_at: u8,
    #[serde(default)]
    pub start_pct: Option<u8>,
    #[serde(default)]
    pub latest_pct: Option<u8>,
    #[serde(default)]
    pub latest_at_ms: Option<i64>,
    #[serde(default)]
    pub resets_at: Option<i64>,
    #[serde(default)]
    pub phase: String,
    /// The refusal, once the hook has refused a call under this ledger.
    #[serde(default)]
    pub stopped: Option<String>,
    /// How many hook calls this ledger has seen (the meter's "calls").
    #[serde(default)]
    pub calls: u64,
    /// Since when a call past the stop line has been held for his answer
    /// (nightshift backlog 189): the window shows the *Continue anyway*
    /// card while this is set. Cleared by the answer or the hold's end.
    #[serde(default)]
    pub pending_since_ms: Option<i64>,
    /// When he pressed *Continue anyway* for this message — the ledger's
    /// record of the override (backlog 189).
    #[serde(default)]
    pub override_at_ms: Option<i64>,
    /// The deadlines of the calls held right now, one per waiting hook
    /// (backlog 192; review 2026-09-23 finding 6): `pending_since_ms` is
    /// cleared only when the last one ends, so the card does not vanish
    /// under his cursor while a parallel call still waits. A hook killed
    /// mid-hold leaves its deadline behind, which the window ignores once
    /// it has passed.
    #[serde(default)]
    pub holds: Vec<i64>,
    /// When his *Wrap up* reached the model (backlog 192): the call that
    /// carried it was refused with the instruction; the rest of the
    /// message's calls go on so it can write its hand-off, spawns refused.
    #[serde(default)]
    pub wrap_at_ms: Option<i64>,
    /// The usage line's last 5-point band shown, per process of the turn
    /// (backlog 249): a main thread by its `session_id` (`""` when the
    /// hook's input has none), a subagent by its `agent_id`. A process sees the line again once this message's
    /// spend crosses into a higher band.
    #[serde(default)]
    pub usage_shown: std::collections::BTreeMap<String, u8>,
    /// The last [`CONTEXT_BAND`] of its own context each process was shown
    /// (553), keyed as `usage_shown` is.
    #[serde(default)]
    pub context_shown: std::collections::BTreeMap<String, u64>,
    /// The cap this message works under (item 538): declared by the model's
    /// `set_budget` call, read from his message as a backstop, or corrected
    /// by him in the window. `stop_at` is its percent while it is set.
    #[serde(default)]
    pub cap: Option<super::budget::Cap>,
    /// He corrected the cap in the window this message (538): the model's
    /// later `set_budget` calls change nothing.
    #[serde(default)]
    pub cap_locked: bool,
    /// The wake thresholds already crossed this message (538): each wakes
    /// the main agent once.
    #[serde(default)]
    pub wakes_fired: Vec<String>,
    /// Wakes found on a helper's call, waiting for the main thread (538):
    /// taken by the turn's drive loop when the main thread sits idle, or
    /// by the main thread's own next call.
    #[serde(default)]
    pub wakes_pending: Vec<super::budget::Wake>,
    /// The main thread's CLI transcript, as its hook calls name it (item
    /// 693): where the drive loop finds the chat's earlier subagents to
    /// list beside a wake it delivers.
    #[serde(default)]
    pub main_transcript: Option<PathBuf>,
    /// How many calls each process has made under a wrap-up (538): the
    /// first [`super::budget::WRAP_CALLS`] run with the wrap-up beside
    /// them, the rest are refused. Keyed as `usage_shown` is.
    #[serde(default)]
    pub wrap_calls: std::collections::BTreeMap<String, u8>,
    /// Each launch's expected cost, held until the reading catches up
    /// (538, 537's fix 1); dropped when no helper runs.
    #[serde(default)]
    pub reserved: Vec<super::budget::Reservation>,
    /// The main thread's key in `usage_shown` (its `session_id`, `""` when
    /// the hook's input has none), as its calls name it (938): the line
    /// the drive loop writes to an idle main thread counts as its showing.
    #[serde(default)]
    pub main_who: Option<String>,
    /// The weekly band ([`week_band`]) last shown to the main thread (938):
    /// the line goes again when the week crosses into a higher one.
    #[serde(default)]
    pub week_shown: Option<u8>,
    /// The weekly figure when the message began, and the latest (935):
    /// what a weekly cap's wakes and the cap chip judge by.
    #[serde(default)]
    pub start_week: Option<u8>,
    #[serde(default)]
    pub latest_week: Option<u8>,
}

impl TurnBudget {
    /// Window percent spent so far by this message: latest minus start,
    /// never negative (the account's figure can only rise within a
    /// window; a reset in between reads as zero).
    pub fn spent_pct(&self) -> Option<u8> {
        Some(self.latest_pct?.saturating_sub(self.start_pct?))
    }
}

/// Which start a turn is: a council's seats, a turn proper, or the
/// chair of the seats whose ledger started at the given `started_at_ms`.
/// Only a `Chair` continues a `seats-done` ledger, and only its own
/// (nightshift backlog 187): a council whose chair never ran — a Stop,
/// an error — leaves a ledger no ordinary message may inherit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnPhase {
    Seats,
    Turn,
    Chair(i64),
}

/// The ledger, read under a shared lock: the hook's writers rewrite it in
/// place under the exclusive lock (truncate, then write), so an unlocked
/// read could land between the two and see nothing (review 2026-09-23,
/// finding 1). `None` when there is no ledger or it will not parse.
pub fn read_turn_budget(dir: &Path) -> Option<TurnBudget> {
    read_ledger(dir).ok()?
}

/// [`read_turn_budget`] telling the two failures apart: `Err` when there is
/// no ledger at all, `Ok(None)` when one is there but did not parse.
fn read_ledger(dir: &Path) -> Result<Option<TurnBudget>, ()> {
    use std::io::Read as _;
    let mut file = std::fs::File::open(dir.join(TURN_BUDGET_FILE)).map_err(|_| ())?;
    let _ = file.lock_shared();
    let mut s = String::new();
    let _ = file.read_to_string(&mut s);
    Ok(serde_json::from_str(&s).ok())
}

fn write_turn_budget(dir: &Path, b: &TurnBudget) {
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join(TURN_BUDGET_FILE);
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_string_pretty(b).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Start a message's ledger from the reading on hand, pure over its
/// inputs: `have` is the file as it was. A `Chair` start continues the
/// `seats-done` ledger it names, when younger than [`SEATS_CONTINUE_MS`]
/// (the chair of a council whose seats just ran); everything else — an
/// ordinary message above all — starts afresh (backlog 187).
pub fn start_turn_budget(
    have: Option<TurnBudget>,
    limits: &SubagentLimits,
    reading: Option<WindowReading>,
    now_ms: i64,
    phase: TurnPhase,
) -> TurnBudget {
    if let TurnPhase::Chair(seats_started) = phase
        && let Some(h) = have
        && h.phase == "seats-done"
        && h.started_at_ms == seats_started
        && now_ms - h.started_at_ms <= SEATS_CONTINUE_MS
    {
        return TurnBudget {
            phase: "turn".into(),
            ..h
        };
    }
    TurnBudget {
        started_at_ms: now_ms,
        budget_pct: limits.effective().budget_pct,
        stop_at: limits.effective().stop_at,
        start_pct: reading.map(|r| r.five_hour_pct),
        latest_pct: reading.map(|r| r.five_hour_pct),
        latest_at_ms: reading.map(|r| r.sampled_at_ms),
        resets_at: reading.and_then(|r| r.resets_at),
        phase: match phase {
            TurnPhase::Seats => "seats",
            TurnPhase::Turn | TurnPhase::Chair(_) => "turn",
        }
        .into(),
        stopped: None,
        calls: 0,
        pending_since_ms: None,
        override_at_ms: None,
        holds: Vec::new(),
        wrap_at_ms: None,
        usage_shown: Default::default(),
        context_shown: Default::default(),
        cap: None,
        cap_locked: false,
        wakes_fired: Vec::new(),
        wakes_pending: Vec::new(),
        main_transcript: None,
        wrap_calls: Default::default(),
        reserved: Vec::new(),
        main_who: None,
        week_shown: None,
        start_week: None,
        latest_week: None,
    }
}

/// The reading on hand for a turn's start: the chat's wire file and the
/// gauge's files, whichever is fresher and still current — no `/usage`
/// run, so no latency on the turn.
pub fn reading_on_hand(dir: &Path, now_ms: i64) -> Option<WindowReading> {
    // No older than the hook's own refresh (two minutes): an hours-old
    // start would count other chats' spend since then against this
    // message, and could refuse its first call; with none, the first hook
    // reading pins the start, which only understates (review of 44ab834).
    freshest(
        current(read_usage_file(dir), now_ms),
        current(gauge_on_hand(), now_ms),
    )
    .filter(|r| now_ms - r.sampled_at_ms <= 120_000)
}

/// A turn begins: the spawn count zeroed and the budget ledger started
/// (or, for a chair, continued). Called by `run_turn` and, for a
/// council's seats, by `council::run_seats`.
pub fn begin_turn(dir: &Path, limits: &SubagentLimits, phase: TurnPhase) {
    if dir.as_os_str().is_empty() {
        return;
    }
    reset_spawns(dir);
    super::nested::reset(dir);
    let now_ms = chrono::Utc::now().timestamp_millis();
    let b = start_turn_budget(
        read_turn_budget(dir),
        limits,
        reading_on_hand(dir, now_ms),
        now_ms,
        phase,
    );
    write_turn_budget(dir, &b);
}

/// The seats' ledger a chair about to run should continue: its
/// `started_at_ms`, when the chat's ledger is a `seats-done` one. The
/// caller arms the chair with it ([`TurnPhase::Chair`]) only once it has
/// decided the chair runs (backlog 187).
pub fn seats_ledger(dir: &Path) -> Option<i64> {
    read_turn_budget(dir)
        .filter(|b| b.phase == "seats-done")
        .map(|b| b.started_at_ms)
}

/// The seats have finished: the chair's `run_turn` continues this ledger.
pub fn finish_seats(dir: &Path) {
    if let Some(b) = read_turn_budget(dir) {
        write_turn_budget(
            dir,
            &TurnBudget {
                phase: "seats-done".into(),
                ..b
            },
        );
    }
}

/// The hook's verdict on one call under the ledger, pure: the window's
/// stop line first (a reading past it refuses everything), then the
/// message's own budget. `None` reading: nothing to judge by, allowed.
pub fn budget_verdict(b: &TurnBudget, reading: Option<WindowReading>) -> Result<(), String> {
    let Some(r) = reading else {
        return Ok(());
    };
    if r.five_hour_pct >= b.stop_at {
        return Err(window_stop_all_reason(
            r.five_hour_pct,
            b.stop_at,
            r.resets_at,
        ));
    }
    share_verdict(b, r)
}

/// The message's own share (the 35 %), alone: the brake that still binds
/// under his override (backlog 189).
fn share_verdict(b: &TurnBudget, r: WindowReading) -> Result<(), String> {
    if let Some(start) = b.start_pct {
        let spent = r.five_hour_pct.saturating_sub(start);
        if b.budget_pct > 0 && spent >= b.budget_pct {
            return Err(budget_spent_reason(
                spent,
                b.budget_pct,
                r.five_hour_pct,
                start,
            ));
        }
    }
    Ok(())
}

// ---- the override when he is present (nightshift backlog 189, 2026-09-22) ----
//
// Past the stop line every call is refused (blocker 290, kept). In a chat
// he is present in, a call past the line is **held** instead: the ledger
// says so (`pending_since_ms`), the window shows *Continue anyway* /
// *Stop here*, and the click writes [`OVERRIDE_FILE`] naming the ledger's
// turn (`started_at_ms`) and an expiry. The held hook — and every later
// call of the same message — reads it and goes on; the message's own
// share still binds. Another chat has its own directory; the next
// message starts a new ledger, so the old override names a turn that is
// gone. Held rather than refused-then-continued: a refused model stops
// and ends its reply, leaving nothing for a Continue to let through
// (blocker 292).
//
// **Pass 2 (backlog 192, his answer to blocker 292, 2026-09-22).**
// ~~Present: the chat open in a focused window within 20 s, or his message
// within 5 minutes.~~ Present is now his **Mac's** idle time — any key or
// pointer input within [`AWAY_MS`] (10 minutes), read from the HID
// system's `HIDIdleTime` ([`mac_idle_ms`], no permission needed) — or his
// message from the window within 5 minutes; the focused-window look is
// one input among them, not the gate. ~~Continue lasts to the end of the
// message.~~ *Continue anyway* now covers **the chat** until he has been
// away 10 minutes ([`continue_holds`], blocker 312): a global record of
// the Mac's activity ([`ACTIVITY_FILE`], kept by the desktop every minute
// and by the hook) says whether he went away since the click. *Stop here*
// is still this message only, and replaces the chat's Continue. *Wrap up*
// (new) is this message only: the next call of the chat's own thread is
// refused with the instruction to finish and write its hand-off, and the
// rest of the message's calls go on so it can, spawns refused (blocker
// 311).

/// His answer to a held call, beside the ledger.
pub const OVERRIDE_FILE: &str = "budget-override.json";
/// When the window last saw him in this chat, beside the ledger.
pub const PRESENCE_FILE: &str = "presence.json";
/// The Mac's activity as observed (backlog 192): one file for every chat,
/// in Nightloom's config folder, since the Mac's idle time is one figure.
pub const ACTIVITY_FILE: &str = "mac-activity.json";
/// How long a held call waits for his answer before it is refused as
/// before. Under the hook's registered timeout ([`HOOK_TIMEOUT_S`]).
pub const HOLD_MS: i64 = 5 * 60 * 1000;
/// ~~An override lasts to the end of the message, and never past this.~~
/// Since backlog 192: how long a *Stop here* or *Wrap up* names its
/// message at most; a *Continue* lasts until he is away ([`AWAY_MS`]),
/// with [`CONTINUE_TTL_MS`] as the backstop.
pub const OVERRIDE_TTL_MS: i64 = 60 * 60 * 1000;
/// A chat's *Continue anyway* never outlives this, away or not.
pub const CONTINUE_TTL_MS: i64 = 24 * 60 * 60 * 1000;
/// Present: the window saw this chat open and focused this recently
/// (the front end writes every five seconds while the turn runs) …
pub const PRESENT_SEEN_MS: i64 = 20 * 1000;
/// … or his last message in it is this recent …
pub const PRESENT_INPUT_MS: i64 = 5 * 60 * 1000;
/// … or the Mac saw his hand within this (backlog 192, his "present makes
/// sense"): and this long without it is *away*, which ends a *Continue*.
pub const AWAY_MS: i64 = 10 * 60 * 1000;
/// How often the desktop notes the Mac's activity ([`spawn_activity_watch`]).
pub const ACTIVITY_EVERY_MS: u64 = 60 * 1000;
/// The hook's timeout on its registration, in seconds: longer than a
/// hold, so the CLI never cuts a held call off by its own clock. ~~600~~
/// — 3,600 since 104 pass 3 (2026-09-22): the hook also runs a checkpoint
/// fork to completion ([`super::fork`]), capped at [`super::fork::FORK_WALL_MS`]
/// (45 min), and a hook the CLI times out "doesn't block the tool call"
/// (`external`, the hooks reference) — the spawn would then run a second
/// time as a fresh helper, after the fork had already done the work.
pub const HOOK_TIMEOUT_S: u64 = 3_600;

/// The click's record: `turn` is the ledger's `started_at_ms`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BudgetOverride {
    pub turn: i64,
    /// `continue`, `stop` or (backlog 192) `wrap`.
    pub decision: String,
    pub at_ms: i64,
    pub expires_at_ms: i64,
    /// A `wrap`'s instruction to the model, as the window composed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// His answer in force for one call (backlog 192).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// *Continue anyway*: the chat's calls go on past the line.
    Continue,
    /// *Stop here*: this message's calls past the line are refused.
    Stop,
    /// *Wrap up*: the instruction the model is to get.
    Wrap(String),
}

/// What the window last saw of him in one chat.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Presence {
    #[serde(default)]
    pub seen_at_ms: Option<i64>,
    #[serde(default)]
    pub input_at_ms: Option<i64>,
}

/// Present, pure: ~~the chat open in a focused window within
/// [`PRESENT_SEEN_MS`], or his message within [`PRESENT_INPUT_MS`]~~ —
/// since backlog 192 also, and first, the Mac's idle time under
/// [`AWAY_MS`] (`idle_ms`, `None` when it could not be read).
pub fn is_present(p: Option<Presence>, idle_ms: Option<i64>, now_ms: i64) -> bool {
    if idle_ms.is_some_and(|i| i < AWAY_MS) {
        return true;
    }
    let Some(p) = p else { return false };
    p.seen_at_ms.is_some_and(|t| now_ms - t <= PRESENT_SEEN_MS)
        || p.input_at_ms
            .is_some_and(|t| now_ms - t <= PRESENT_INPUT_MS)
}

pub fn read_presence(dir: &Path) -> Option<Presence> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(PRESENCE_FILE)).ok()?).ok()
}

/// The window saw him: the chat open and focused, or (`input`) he just
/// sent a message in it.
pub fn note_presence(dir: &Path, input: bool, now_ms: i64) -> std::io::Result<()> {
    let mut p = read_presence(dir).unwrap_or_default();
    p.seen_at_ms = Some(now_ms);
    if input {
        p.input_at_ms = Some(now_ms);
    }
    std::fs::create_dir_all(dir)?;
    let path = dir.join(PRESENCE_FILE);
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string(&p).unwrap_or_default())?;
    std::fs::rename(&tmp, path)
}

// ---- the Mac's activity (backlog 192) ----

/// What has been observed of the Mac's activity, for every chat.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Activity {
    /// The last observation.
    #[serde(default)]
    pub observed_at_ms: Option<i64>,
    /// The latest observation that found him away: idle [`AWAY_MS`] or
    /// more, the idle time unreadable, or a gap of that long with nobody
    /// observing (the Mac asleep, the app closed).
    #[serde(default)]
    pub away_at_ms: Option<i64>,
}

/// One observation, pure: `idle_ms` is the Mac's idle time now (`None`
/// when unreadable, which counts as away — a presence nobody can see is
/// not vouched for).
pub fn observe(prev: Option<Activity>, idle_ms: Option<i64>, now_ms: i64) -> Activity {
    let mut a = prev.unwrap_or_default();
    let gap = a.observed_at_ms.is_some_and(|t| now_ms - t >= AWAY_MS);
    if gap || idle_ms.is_none_or(|i| i >= AWAY_MS) {
        a.away_at_ms = Some(now_ms);
    }
    a.observed_at_ms = Some(now_ms.max(a.observed_at_ms.unwrap_or(now_ms)));
    a
}

/// A *Continue* clicked at `at_ms` still covers the chat, pure: he has not
/// been seen away since, and is not away now.
pub fn continue_holds(at_ms: i64, a: Option<Activity>, idle_ms: Option<i64>, now_ms: i64) -> bool {
    now_ms - at_ms < CONTINUE_TTL_MS
        && idle_ms.is_some_and(|i| i < AWAY_MS)
        && a.and_then(|a| a.away_at_ms).is_none_or(|t| t < at_ms)
}

pub fn read_activity(path: &Path) -> Option<Activity> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Record one observation (a per-process temporary file, then a rename:
/// the desktop and any number of hooks may write at once, and each writes
/// what it just saw of the same Mac). Returns what was written.
pub fn note_activity(path: &Path, idle_ms: Option<i64>, now_ms: i64) -> Activity {
    let a = observe(read_activity(path), idle_ms, now_ms);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&tmp, serde_json::to_string(&a).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
    a
}

/// Where [`ACTIVITY_FILE`] lives: Nightloom's config folder.
pub fn activity_path() -> Option<PathBuf> {
    crate::project::config_dir().map(|d| d.join(ACTIVITY_FILE))
}

/// Milliseconds since the Mac last saw a key or the pointer: the HID
/// system's `HIDIdleTime` (nanoseconds), through `ioreg` — no permission,
/// ~15 ms. `None` off macOS or when it cannot be read.
pub fn mac_idle_ms() -> Option<i64> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = std::process::Command::new("/usr/sbin/ioreg")
        .args(["-c", "IOHIDSystem", "-d", "4", "-r", "-k", "HIDIdleTime"])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    parse_hid_idle(&String::from_utf8_lossy(&out.stdout))
}

/// The first `"HIDIdleTime" = <ns>` in `ioreg`'s output, as milliseconds.
fn parse_hid_idle(text: &str) -> Option<i64> {
    let line = text.lines().find(|l| l.contains("\"HIDIdleTime\""))?;
    let ns: i64 = line.rsplit('=').next()?.trim().parse().ok()?;
    Some(ns / 1_000_000)
}

/// The desktop's watch on the Mac's activity: an observation every
/// [`ACTIVITY_EVERY_MS`] for as long as the app runs, so an away stretch
/// between two turns is seen and ends a chat's *Continue*. Best-effort.
pub fn spawn_activity_watch() {
    let Some(path) = activity_path() else { return };
    let _ = std::thread::Builder::new()
        .name("mac-activity".into())
        .spawn(move || {
            loop {
                note_activity(&path, mac_idle_ms(), chrono::Utc::now().timestamp_millis());
                std::thread::sleep(std::time::Duration::from_millis(ACTIVITY_EVERY_MS));
            }
        });
}

/// What the hook senses of the world beyond the chat's directory: the
/// Mac's idle time and the activity record. The suite passes its own.
pub struct Senses<'a> {
    pub idle_ms: &'a dyn Fn() -> Option<i64>,
    pub activity: Option<PathBuf>,
}

impl Senses<'static> {
    pub fn real() -> Self {
        Senses {
            idle_ms: &mac_idle_ms,
            activity: activity_path(),
        }
    }
}

impl Senses<'_> {
    /// The idle time now, with the observation recorded.
    fn look(&self, now_ms: i64) -> (Option<i64>, Option<Activity>) {
        let idle = (self.idle_ms)();
        let a = self
            .activity
            .as_deref()
            .map(|p| note_activity(p, idle, now_ms));
        (idle, a)
    }
}

pub fn read_override(dir: &Path) -> Option<BudgetOverride> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(OVERRIDE_FILE)).ok()?).ok()
}

/// The answer in force for this ledger, pure. `continue_ok` is
/// [`continue_holds`] for the record's click (backlog 192: a *Continue* is
/// the chat's, whatever turn it named). *Stop* and *Wrap* name their
/// message: another turn's, or one past its expiry, is `None`, as is a
/// word it does not know. A stale or foreign one never lets a call through.
pub fn override_for(
    b: &TurnBudget,
    ov: Option<&BudgetOverride>,
    continue_ok: bool,
    now_ms: i64,
) -> Option<Answer> {
    let ov = ov?;
    if ov.decision == "continue" {
        return continue_ok.then_some(Answer::Continue);
    }
    if ov.turn != b.started_at_ms || now_ms >= ov.expires_at_ms {
        return None;
    }
    match ov.decision.as_str() {
        "stop" => Some(Answer::Stop),
        "wrap" => Some(Answer::Wrap(
            ov.text
                .clone()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| WRAP_UP_DEFAULT.to_string()),
        )),
        _ => None,
    }
}

/// The answer on file for this ledger, the Mac looked at only when a
/// *Continue* needs it — and only past the line (`past`), where it matters.
fn answer_now(
    dir: &Path,
    b: &TurnBudget,
    past: bool,
    senses: &Senses,
    now_ms: i64,
) -> Option<Answer> {
    let ov = read_override(dir)?;
    let continue_ok = ov.decision == "continue" && past && {
        let (idle, a) = senses.look(now_ms);
        continue_holds(ov.at_ms, a, idle, now_ms)
    };
    override_for(b, Some(&ov), continue_ok, now_ms)
}

/// The instruction a *Wrap up* carries when the window sent none.
pub const WRAP_UP_DEFAULT: &str = "Finish or save whatever edit is half-done, so every file is in a \
     coherent state; write a hand-off (HANDOFF.md at the top of the project: what you were doing, \
     what is done, what is next, the files that matter); then stop.";

/// The refusal that carries his *Wrap up* to the model (backlog 192).
pub fn wrap_up_reason(text: &str) -> String {
    format!(
        "Not run: Swaraag pressed Wrap up — the 5-hour usage window is near its stop line. Do not \
         start new work or spawn subagents; your next tool calls will run so you can do this:\n\n{}",
        text.trim()
    )
}

/// What a subagent's call gets once the chat is wrapping up.
pub fn wrap_up_subagent_reason() -> String {
    "Not run: the chat you report to is wrapping up (Swaraag pressed Wrap up). Stop now and \
     report what you have."
        .into()
}

/// One call's verdict under the ledger (backlog 189).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallVerdict {
    /// Allowed; `overridden` when it is past the stop line on his word.
    Allow {
        overridden: bool,
    },
    Deny(String),
    /// Past the stop line in a chat he is present in: wait for him.
    Hold,
    /// His *Wrap up*, not yet delivered: refuse this call with the
    /// instruction and mark the ledger (backlog 192).
    WrapUp(String),
    /// Allowed under a wrap-up (item 538, 539 pieces 4 and 5): the call
    /// runs with this note beside it, and counts against the process's
    /// [`super::budget::WRAP_CALLS`]; past them its calls are refused.
    Wrapping(String),
}

/// [`budget_verdict`] with his answer and his presence, pure. *Wrap up*
/// first, at any window: the chat's own next call carries it (`WrapUp`),
/// later calls go on (spawns are refused by the hook), a subagent's are
/// refused. Past the stop line: *Continue* lets the call on to the
/// message's own share; *Stop* refuses; with no answer the call is held
/// when he is present and it is the chat's own call (a subagent's is
/// refused — its parent's next call is the one that asks), refused
/// otherwise.
pub fn call_verdict(
    b: &TurnBudget,
    reading: Option<WindowReading>,
    ans: Option<&Answer>,
    present: bool,
    subagent: bool,
) -> CallVerdict {
    call_verdict_for(b, reading, ans, present, subagent, "")
}

/// [`call_verdict`] for the process `who` (keyed as `usage_shown` is).
/// Since item 538 a helper is not refused at once where it used to be —
/// at his *Wrap up*, past the stop line, past the message's share: its
/// next [`super::budget::WRAP_CALLS`] calls run with the wrap-up beside
/// them (`Wrapping`) so it can save its work, and only then are refused;
/// under a mode-B cap the refusal names no usage figure. The chat's own
/// thread gets the same grace past a cap declared for this message.
pub fn call_verdict_for(
    b: &TurnBudget,
    reading: Option<WindowReading>,
    ans: Option<&Answer>,
    present: bool,
    subagent: bool,
    who: &str,
) -> CallVerdict {
    call_verdict_week(b, reading, None, ans, present, subagent, who)
}

/// The refusal past a weekly cap declared for this message, once the
/// grace is used (958).
pub fn week_cap_reason(week: u8, cap: u8) -> String {
    format!(
        "Nightloom refuses further tool calls: the plan's weekly usage is at {week}%, past this \
         message's cap of {cap}% of the week. Stop now and report to the user, in your reply, \
         what you have and what is left; do not retry this or any other call."
    )
}

/// [`call_verdict_for`] with the week's reading (958): past a **weekly**
/// cap declared for this message, a helper gets the same wrap-up grace a
/// 5-hour cap gives it and is then refused, and the chat's own thread gets
/// the grace with the week's words and is then refused (no hold: his
/// Continue/Stop card speaks of the 5-hour stop line; raising the cap on
/// the chip is how he lets the work go on). His *Wrap up* is handled first,
/// as ever; the 5-hour checks below still apply under a weekly cap.
pub fn call_verdict_week(
    b: &TurnBudget,
    reading: Option<WindowReading>,
    week: Option<u8>,
    ans: Option<&Answer>,
    present: bool,
    subagent: bool,
    who: &str,
) -> CallVerdict {
    use super::budget;
    let wrapping = matches!(ans, Some(Answer::Wrap(_)));
    let left = budget::wrap_left(b, who);
    let hide = subagent && budget::hides_usage(b);
    // A helper's grace: the wrap-up beside the call, then the refusal.
    let graced = |after: String, pressed: bool| {
        if left > 0 {
            CallVerdict::Wrapping(budget::helper_wrap_note(left, pressed))
        } else if hide {
            CallVerdict::Deny(budget::helper_wrapped_reason())
        } else {
            CallVerdict::Deny(after)
        }
    };
    if let Some(Answer::Wrap(text)) = ans {
        if subagent {
            return graced(wrap_up_subagent_reason(), true);
        }
        if b.wrap_at_ms.is_none() {
            return CallVerdict::WrapUp(wrap_up_reason(text));
        }
    }
    if !wrapping
        && let Some(w) = week
        && let Some(cap) = b
            .cap
            .as_ref()
            .filter(|c| c.window == budget::CapWindow::Weekly)
        && w >= cap.percent
    {
        let stop = week_cap_reason(w, cap.percent);
        if subagent {
            return graced(stop, false);
        }
        if left > 0 {
            return CallVerdict::Wrapping(budget::main_at_cap_note(b, w, left));
        }
        return CallVerdict::Deny(stop);
    }
    let Some(r) = reading else {
        return CallVerdict::Allow { overridden: false };
    };
    let mut overridden = false;
    if r.five_hour_pct >= b.stop_at {
        let stop = || window_stop_all_reason(r.five_hour_pct, b.stop_at, r.resets_at);
        match ans {
            Some(Answer::Continue) => overridden = true,
            _ if wrapping => overridden = true,
            _ if subagent => return graced(stop(), false),
            // Past a cap declared for this message, the chat's own thread
            // saves its state under the same grace (538).
            None if b
                .cap
                .as_ref()
                .is_some_and(|c| c.window == super::budget::CapWindow::FiveHour)
                && left > 0 =>
            {
                return CallVerdict::Wrapping(budget::main_at_cap_note(b, r.five_hour_pct, left));
            }
            None if present => return CallVerdict::Hold,
            _ => return CallVerdict::Deny(stop()),
        }
    }
    match share_verdict(b, r) {
        Ok(()) => CallVerdict::Allow { overridden },
        Err(reason) if subagent => graced(reason, false),
        Err(reason) => CallVerdict::Deny(reason),
    }
}

/// Open the ledger locked, change it, write it back. `None` when there
/// is no ledger or it cannot be locked or read.
pub(super) fn with_ledger<T>(dir: &Path, f: impl FnOnce(&mut TurnBudget) -> T) -> Option<T> {
    use std::io::{Read as _, Seek as _, Write as _};
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(TURN_BUDGET_FILE))
        .ok()?;
    file.lock().ok()?;
    let mut have = String::new();
    let _ = file.read_to_string(&mut have);
    let mut b = serde_json::from_str::<TurnBudget>(&have).ok()?;
    let out = f(&mut b);
    let _ = file.set_len(0);
    let _ = file.seek(std::io::SeekFrom::Start(0));
    let _ = file.write_all(
        serde_json::to_string_pretty(&b)
            .unwrap_or_default()
            .as_bytes(),
    );
    Some(out)
}

/// His click on the card: `continue` or `stop` for the message the
/// ledger is on now. Kept for its callers; [`write_answer`] is the whole.
pub fn write_override(dir: &Path, go_on: bool, now_ms: i64) -> Result<(), String> {
    write_answer(dir, if go_on { "continue" } else { "stop" }, None, now_ms)
}

/// His click on the card or the meter: `continue`, `stop` or `wrap` (with
/// the instruction), naming the message the ledger is on now. Written
/// under the file lock, the ledger's pattern; the ledger drops the pending
/// mark and, on Continue, records the override. An error when there is
/// no ledger to name or the word is unknown.
pub fn write_answer(
    dir: &Path,
    decision: &str,
    text: Option<String>,
    now_ms: i64,
) -> Result<(), String> {
    use std::io::{Seek as _, Write as _};
    if !matches!(decision, "continue" | "stop" | "wrap") {
        return Err(format!("unknown decision: {decision}"));
    }
    let turn = with_ledger(dir, |b| {
        b.pending_since_ms = None;
        if decision == "continue" {
            b.override_at_ms = Some(now_ms);
        }
        b.started_at_ms
    })
    .ok_or_else(|| "no budget ledger for this chat".to_string())?;
    let ov = BudgetOverride {
        turn,
        decision: decision.into(),
        at_ms: now_ms,
        expires_at_ms: now_ms
            + if decision == "continue" {
                CONTINUE_TTL_MS
            } else {
                OVERRIDE_TTL_MS
            },
        text: if decision == "wrap" { text } else { None },
    };
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(OVERRIDE_FILE))
        .map_err(|e| e.to_string())?;
    file.lock().map_err(|e| e.to_string())?;
    let _ = file.set_len(0);
    let _ = file.seek(std::io::SeekFrom::Start(0));
    file.write_all(serde_json::to_string(&ov).unwrap_or_default().as_bytes())
        .map_err(|e| e.to_string())
}

/// One held call has ended: its deadline leaves the ledger, and the
/// pending mark goes with the last one (review finding 6).
fn release_hold(b: &mut TurnBudget, deadline: i64, now_ms: i64) {
    if let Some(i) = b.holds.iter().position(|d| *d == deadline) {
        b.holds.remove(i);
    }
    b.holds.retain(|d| *d > now_ms);
    if b.holds.is_empty() {
        b.pending_since_ms = None;
    }
}

/// Wait for his answer to a held call, polling the override every
/// `poll_ms`, for at most `hold_ms` (to `deadline`, the one the ledger
/// holds for this call). A new message starting under the hold (the
/// ledger's turn changed), the ledger gone, or no answer in time: refused
/// as before, and the ledger records the refusal. An unreadable ledger
/// is waited through, never read as permission (review finding 1).
fn await_answer(
    dir: &Path,
    turn: i64,
    deadline: i64,
    reading: WindowReading,
    subagent: bool,
    poll_ms: u64,
    senses: &Senses,
) -> CallVerdict {
    loop {
        std::thread::sleep(std::time::Duration::from_millis(poll_ms));
        let now = chrono::Utc::now().timestamp_millis();
        let b = match read_ledger(dir) {
            Err(()) => break,
            Ok(None) if now < deadline => continue,
            Ok(None) => break,
            Ok(Some(b)) => b,
        };
        if b.started_at_ms != turn {
            break;
        }
        if let Some(ans) = answer_now(dir, &b, true, senses, now) {
            let v = call_verdict(&b, Some(reading), Some(&ans), false, subagent);
            let v = with_ledger(dir, |l| {
                if l.started_at_ms == turn {
                    release_hold(l, deadline, now);
                }
                match v {
                    // Another held call may have carried it already.
                    CallVerdict::WrapUp(reason) if l.wrap_at_ms.is_none() => {
                        l.wrap_at_ms = Some(now);
                        CallVerdict::Deny(reason)
                    }
                    CallVerdict::WrapUp(_) => CallVerdict::Allow { overridden: true },
                    CallVerdict::Deny(reason) => {
                        l.stopped = Some(reason.clone());
                        CallVerdict::Deny(reason)
                    }
                    CallVerdict::Allow { overridden } => {
                        if overridden {
                            l.override_at_ms.get_or_insert(now);
                        }
                        CallVerdict::Allow { overridden }
                    }
                    CallVerdict::Hold => CallVerdict::Hold,
                    CallVerdict::Wrapping(note) => CallVerdict::Wrapping(note),
                }
            })
            .unwrap_or_else(|| {
                CallVerdict::Deny(window_stop_all_reason(
                    reading.five_hour_pct,
                    b.stop_at,
                    reading.resets_at,
                ))
            });
            if v != CallVerdict::Hold {
                return v;
            }
        }
        if now >= deadline {
            break;
        }
    }
    let stop_at = read_turn_budget(dir).map_or(SubagentLimits::default().stop_at, |b| b.stop_at);
    let reason = window_stop_all_reason(reading.five_hour_pct, stop_at, reading.resets_at);
    let now = chrono::Utc::now().timestamp_millis();
    with_ledger(dir, |b| {
        if b.started_at_ms == turn {
            release_hold(b, deadline, now);
            b.stopped = Some(reason.clone());
        }
    });
    CallVerdict::Deny(reason)
}

/// Record a hook's reading in the ledger under the file lock (the
/// turn's hooks run at once), pin the start if none was on hand, judge
/// the call, and write the refusal into the ledger when there is one.
/// No ledger (a chat older than the file, a turn started elsewhere):
/// allowed, nothing written. Since backlog 189 the verdict weighs his
/// override and his presence, and a held call marks the ledger pending;
/// since 192 it returns the held call's deadline (0 otherwise), a *Wrap
/// up* is delivered here, and the Mac is looked at only past the line.
#[allow(clippy::too_many_arguments)]
/// The ledger takes a reading: it pins the start when none was on hand,
/// and the latest is the newest reading seen, never an older one a slower
/// hook brings in after a faster one.
fn take_reading(b: &mut TurnBudget, reading: Option<WindowReading>) {
    if let Some(r) = reading {
        if b.start_pct.is_none() {
            b.start_pct = Some(r.five_hour_pct);
        }
        if b.latest_at_ms.is_none_or(|t| r.sampled_at_ms >= t) {
            b.latest_pct = Some(r.five_hour_pct);
            b.latest_at_ms = Some(r.sampled_at_ms);
            b.resets_at = r.resets_at.or(b.resets_at);
        }
    }
}

/// A user message arrived (nightshift 561): the ledger takes the reading,
/// and the line shown with the message counts as `who`'s first showing —
/// its band and its context band recorded, so the message's first tool
/// call does not repeat it unless a band is crossed. No call is counted;
/// no ledger, nothing recorded.
fn note_prompt(
    dir: &Path,
    reading: Option<WindowReading>,
    week: Option<u8>,
    who: &str,
    context: Option<u64>,
) {
    use std::io::{Read as _, Seek as _, Write as _};
    let Ok(mut file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(TURN_BUDGET_FILE))
    else {
        return;
    };
    if file.lock().is_err() {
        return;
    }
    let mut have = String::new();
    let _ = file.read_to_string(&mut have);
    let Ok(mut b) = serde_json::from_str::<TurnBudget>(&have) else {
        return;
    };
    take_reading(&mut b, reading);
    let band = b.spent_pct().map_or(0, |s| s / USAGE_BAND);
    let last = b.usage_shown.get(who).copied().unwrap_or(0);
    b.usage_shown.insert(who.to_string(), band.max(last));
    // The week the line shows him is the main thread's baseline (938).
    if let Some(w) = week {
        b.week_shown = Some(week_band(w).max(b.week_shown.unwrap_or(0)));
        // The week the message starts at (935).
        b.start_week.get_or_insert(w);
        b.latest_week = Some(w);
    }
    if let Some(band) = context_due(b.context_shown.get(who).copied(), context, false) {
        b.context_shown.insert(who.to_string(), band);
    }
    let _ = file.set_len(0);
    let _ = file.seek(std::io::SeekFrom::Start(0));
    let _ = file.write_all(
        serde_json::to_string_pretty(&b)
            .unwrap_or_default()
            .as_bytes(),
    );
}

// One call site; the ten are the hook's separate readings, kept flat rather than bundled for it.
#[allow(clippy::too_many_arguments)]
fn note_reading(
    dir: &Path,
    reading: Option<WindowReading>,
    week: Option<u8>,
    subagent: bool,
    who: &str,
    spawn: bool,
    context: Option<u64>,
    now_ms: i64,
    hold_ms: i64,
    senses: &Senses,
) -> (CallVerdict, i64, i64, bool, Option<String>) {
    use std::io::{Read as _, Seek as _, Write as _};
    let allowed = (CallVerdict::Allow { overridden: false }, 0, 0, false, None);
    let Ok(mut file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(TURN_BUDGET_FILE))
    else {
        return allowed;
    };
    if file.lock().is_err() {
        return allowed;
    }
    let mut have = String::new();
    let _ = file.read_to_string(&mut have);
    let Ok(mut b) = serde_json::from_str::<TurnBudget>(&have) else {
        return allowed;
    };
    b.calls += 1;
    take_reading(&mut b, reading);
    let past = reading.is_some_and(|r| r.five_hour_pct >= b.stop_at);
    let ans = answer_now(dir, &b, past, senses, now_ms);
    // His presence only matters for a call that would otherwise be held.
    let present = past
        && ans.is_none()
        && !subagent
        && is_present(read_presence(dir), senses.look(now_ms).0, now_ms);
    let mut verdict = call_verdict_week(&b, reading, week, ans.as_ref(), present, subagent, who);
    let mut deadline = 0;
    match &verdict {
        CallVerdict::Deny(reason) => b.stopped = Some(reason.clone()),
        // One more of this process's calls under the wrap-up (538).
        CallVerdict::Wrapping(_) => {
            let n = b.wrap_calls.entry(who.to_string()).or_insert(0);
            *n = n.saturating_add(1);
        }
        CallVerdict::Hold => {
            deadline = now_ms + hold_ms;
            b.pending_since_ms.get_or_insert(now_ms);
            b.holds.retain(|d| *d > now_ms);
            b.holds.push(deadline);
        }
        CallVerdict::WrapUp(reason) => {
            b.wrap_at_ms = Some(now_ms);
            verdict = CallVerdict::Deny(reason.clone());
        }
        CallVerdict::Allow { overridden } => {
            if *overridden && ans == Some(Answer::Continue) {
                b.override_at_ms.get_or_insert(now_ms);
            }
        }
    }
    // The usage line (backlog 249), judged on an allowed call only: a
    // refusal's own reason already carries the figures.
    // Never on a helper's call under a mode-B cap (538): it is shown no
    // usage figure at all.
    let hide = subagent && super::budget::hides_usage(&b);
    let mut show = false;
    if matches!(verdict, CallVerdict::Allow { .. })
        && !hide
        && let Some(band) = usage_due(&b, who, spawn)
    {
        b.usage_shown.insert(who.to_string(), band);
        show = true;
    }
    // The week (938): the main thread's line goes again when the week
    // crosses into a higher band, and a line shown records the week's.
    if matches!(verdict, CallVerdict::Allow { .. })
        && !subagent
        && let Some(w) = week
    {
        let band = week_band(w);
        show |= b.week_shown.is_some_and(|s| band > s);
        if show {
            b.week_shown = Some(band.max(b.week_shown.unwrap_or(0)));
        }
    }
    // Its own context (553): each 50k band, and every call of a helper
    // past the split mark.
    if matches!(verdict, CallVerdict::Allow { .. })
        && let Some(band) = context_due(b.context_shown.get(who).copied(), context, subagent)
    {
        b.context_shown.insert(who.to_string(), band);
        show = true;
    }
    // The wakes this reading brings (538): the main thread's own call
    // carries them — a call that runs — and a helper's leaves them in the
    // ledger for the turn's drive loop.
    let runs = matches!(
        verdict,
        CallVerdict::Allow { .. } | CallVerdict::Wrapping(_)
    );
    let wakes = super::budget::wakes_for_call(&mut b, reading, week, !subagent && runs, now_ms);
    let wake = super::budget::wake_text(&wakes, None);
    let _ = file.set_len(0);
    let _ = file.seek(std::io::SeekFrom::Start(0));
    let _ = file.write_all(
        serde_json::to_string_pretty(&b)
            .unwrap_or_default()
            .as_bytes(),
    );
    (verdict, b.started_at_ms, deadline, show, wake)
}

/// The per-chat, per-day refusal.
pub fn day_cap_reason(cap: usize) -> String {
    format!(
        "Nightloom's limit is {cap} subagents in this chat today, and this chat has spawned \
         {cap}. Use the reports you have; do what is left yourself, or ask the user to \
         raise the limit or continue in a new chat."
    )
}

/// Take one spawn of the chat's daily allowance, or say it is spent.
/// The same lock as [`claim_spawn`]; the count restarts when the date
/// (local) changes, so the file holds the date it counts.
fn claim_day_spawn(dir: &Path, cap: usize, today: &str) -> Result<(), usize> {
    use std::io::{Read as _, Seek as _, Write as _};
    let _ = std::fs::create_dir_all(dir);
    let Ok(mut file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(DAY_SPAWNS_FILE))
    else {
        return Ok(());
    };
    if file.lock().is_err() {
        return Ok(());
    }
    let mut have = String::new();
    let _ = file.read_to_string(&mut have);
    let mut it = have.split_whitespace();
    let n: usize = match (it.next(), it.next()) {
        (Some(d), Some(n)) if d == today => n.parse().unwrap_or(0),
        _ => 0,
    };
    if n >= cap {
        return Err(n);
    }
    let _ = file.set_len(0);
    let _ = file.seek(std::io::SeekFrom::Start(0));
    let _ = file.write_all(format!("{today} {}", n + 1).as_bytes());
    Ok(())
}

/// The hook's verdict on one spawn, pure over what it read: the window
/// first (a stop needs no count), then the turn's cap at that window,
/// then the day's. `Ok(cap)` is the per-turn cap in force.
pub fn window_verdict(
    limits: &SubagentLimits,
    reading: Option<WindowReading>,
) -> Result<usize, String> {
    if let Some(r) = reading
        && r.five_hour_pct >= limits.stop_at
    {
        return Err(window_stop_reason(
            r.five_hour_pct,
            limits.stop_at,
            r.resets_at,
        ));
    }
    Ok(limits.turn_cap_at(reading.map(|r| r.five_hour_pct)))
}

/// Take one spawn of the turn's allowance, or say how many were taken.
///
/// One hook process runs per `Agent` call, and a turn that fans out puts
/// its calls in one assistant message, which the CLI runs — hooks
/// included — at once. The first shape (2026-09-17, `a4a681f`) read the
/// count and wrote it back with no lock, so fourteen hooks at once each
/// read 0 and wrote 1, and the cap held only for a model that spawned one
/// at a time — the opposite of the report that raised it (the review of
/// 2026-09-18). So: the file is opened, locked exclusively for the
/// read-and-write (`File::lock`, an advisory lock the other hooks wait
/// on), and released with the handle. A directory or file that cannot be
/// opened counts as no spawns taken: the brief still goes in, the cap
/// does not bind — the failure is logged nowhere the model reads, and a
/// refusal for a bookkeeping error would be worse than an uncounted
/// spawn.
fn claim_spawn(dir: &Path, cap: usize) -> Result<(), usize> {
    use std::io::{Read as _, Seek as _, Write as _};
    let _ = std::fs::create_dir_all(dir);
    let Ok(mut file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(SPAWNS_FILE))
    else {
        return Ok(());
    };
    if file.lock().is_err() {
        return Ok(());
    }
    let mut have = String::new();
    let _ = file.read_to_string(&mut have);
    let n: usize = have.trim().parse().unwrap_or(0);
    if n >= cap {
        return Err(n);
    }
    let _ = file.set_len(0);
    let _ = file.seek(std::io::SeekFrom::Start(0));
    let _ = file.write_all((n + 1).to_string().as_bytes());
    Ok(())
}

/// The sentence at the top of the brief, so the child knows what the
/// block is and what it is not.
const BRIEF_LEAD: &str = "You are a subagent of a chat running in Nightloom. What follows reached the \
     main conversation as its system prompt and reaches you here, in front of your \
     task: the project's instructions, and how the tools and names read on this \
     engine. You see nothing else of the conversation — only your task below.";

/// The segment kinds the brief keeps, in the preamble's own order. The
/// pacing rule since 2026-09-27 (nightshift backlog 250): a subagent's calls
/// carry the usage line too (249), and the rule is what says what to do
/// with it. The subagents layer is the parent's and stays out.
const KEPT: [SegmentKind; 3] = [
    SegmentKind::ProjectInstructions,
    SegmentKind::EngineNote,
    SegmentKind::Pacing,
];

/// What a connection carries for the brief (mirrors [`super::AskSpec`]).
#[derive(Debug, Clone)]
pub struct BriefSpec {
    /// The hook program and its leading arguments — `[<this binary>,
    /// "--subagent-hook"]`; the directory is appended per turn.
    pub hook: Vec<String>,
    /// The chat's directory, where [`BRIEF_FILE`] is written; empty until
    /// the shell points it at the open chat.
    pub dir: PathBuf,
    /// The brief's text, composed once per connection by [`compose`].
    pub text: String,
}

/// The brief from the chat's preamble: the kept segments and `notes`
/// (the extra-folders note, when there is one), wrapped and led. `None`
/// when nothing of it exists — a chat with the preamble off — so no hook
/// is registered for nothing.
pub fn compose(prompt: &SystemPrompt, notes: &[String]) -> Option<String> {
    let mut parts: Vec<&str> = prompt
        .segments()
        .iter()
        .filter(|s| KEPT.contains(&s.kind))
        .map(|s| s.text.as_str())
        .collect();
    parts.extend(
        notes
            .iter()
            .map(String::as_str)
            .filter(|n| !n.trim().is_empty()),
    );
    if parts.is_empty() {
        return None;
    }
    Some(format!(
        "{BRIEF_OPEN}\n{BRIEF_LEAD}\n\n{}\n{BRIEF_CLOSE}",
        parts.join("\n\n")
    ))
}

/// The `PreToolUse` entry that registers the hook, for the one
/// `--settings` JSON beside the Ask hook's entry: the command quoted word
/// by word as [`super::ask::settings_json`] quotes its own.
pub fn hook_entry(hook: &[String], dir: &Path) -> Value {
    let mut words: Vec<String> = hook.iter().map(|w| shell_quote(w)).collect();
    words.push(shell_quote(&dir.to_string_lossy()));
    serde_json::json!({
        "matcher": BRIEF_MATCHER,
        "hooks": [{ "type": "command", "command": words.join(" "), "timeout": HOOK_TIMEOUT_S }]
    })
}

/// The CLI's hook event for a user message, before the model answers it.
pub const PROMPT_EVENT: &str = "UserPromptSubmit";

/// The `UserPromptSubmit` entry (nightshift 561): the same command as
/// [`hook_entry`]'s — the hook tells the two events apart by its input's
/// `hook_event_name` — so each new message brings a fresh usage line
/// before the model answers, not only with its first tool call. No
/// matcher: the event has none.
pub fn prompt_hook_entry(hook: &[String], dir: &Path) -> Value {
    let mut entry = hook_entry(hook, dir);
    if let Value::Object(o) = &mut entry {
        o.remove("matcher");
    }
    entry
}

/// [`prompt_hook_entry`] for a chat that cannot read his history (item
/// 1027: an incognito chat): [`super::recall::NO_HISTORY_ARG`] after the
/// directory, so the hook adds no recall line.
pub fn prompt_hook_entry_without_history(hook: &[String], dir: &Path) -> Value {
    let mut entry = prompt_hook_entry(hook, dir);
    if let Some(Value::String(cmd)) = entry.pointer_mut("/hooks/0/command") {
        cmd.push(' ');
        cmd.push_str(&shell_quote(super::recall::NO_HISTORY_ARG));
    }
    entry
}

/// Write the brief into `dir`, only when it differs from what is there —
/// the hook may be reading at the same moment, and an unchanged file is
/// not rewritten under it.
pub fn write(dir: &Path, text: &str) -> std::io::Result<()> {
    let path = dir.join(BRIEF_FILE);
    if std::fs::read_to_string(&path).is_ok_and(|have| have == text) {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let tmp = path.with_extension("txt.tmp");
    std::fs::write(&tmp, text.as_bytes())?;
    std::fs::rename(&tmp, path)
}

/// The fields of the hook's stdin line read here.
#[derive(Debug, Deserialize)]
struct HookInput {
    /// `PreToolUse`, or [`PROMPT_EVENT`] for a user message (561).
    #[serde(default)]
    hook_event_name: String,
    #[serde(default)]
    tool_name: String,
    #[serde(default)]
    tool_input: Value,
    /// Set on a subagent's call (measured in 165 pass 2: `agent_id`
    /// beside `agent_type` on the child's `Read`).
    #[serde(default)]
    agent_id: Option<String>,
    /// Beside `agent_id` on a child's call: its type, for the main
    /// thread's nested-spawn note (backlog 329).
    #[serde(default)]
    agent_type: Option<String>,
    /// The call's id (backlog 295: a steering note records the call it
    /// rode on, so the window draws it after that call).
    #[serde(default)]
    tool_use_id: String,
    /// The main thread's session file (backlog 249: the context size).
    #[serde(default)]
    transcript_path: Option<PathBuf>,
    /// The calling process's session (backlog 249): a checkpoint fork is a
    /// second main thread on the same ledger, told apart from the chat's
    /// own by this, so its first call gets the usage line too.
    #[serde(default)]
    session_id: Option<String>,
    /// The chat's working folder: where a project's own agents are defined
    /// (921).
    #[serde(default)]
    cwd: Option<PathBuf>,
}

/// The hook's whole decision, pure: the CLI's stdin line and the chat's
/// directory in, the reply out. `{}` — no opinion, the CLI's own flow —
/// whenever there is nothing to add: no brief on disk, torn input, a
/// call whose `prompt` is not a string, or a task that already begins
/// with the brief's tag. Otherwise `allow` with the whole input back and
/// `prompt` prefixed. `allow` rather than a decision-less update because
/// `updatedInput` rides on a permission decision (`external`, the hooks
/// doc), and `Agent` is a call every mode runs unasked — the Chat
/// policy's own `deny` on it still stands, since the CLI runs every
/// matching entry and any deny wins (measured, backlog 147).
pub fn decide(dir: &Path, stdin_json: &str) -> HookReply {
    // Every tool call runs this hook since pass 2, so a `/usage` refresh
    // (seconds, blocking the call) is paid only when the chat's own wire
    // reading is older than the refresh's two minutes; a fresher one wins
    // in `freshest` anyway (review of 44ab834).
    let now_ms = chrono::Utc::now().timestamp_millis();
    let wire = read_usage_file(dir);
    let wire_fresh = wire.is_some_and(|r| now_ms - r.sampled_at_ms <= 120_000);
    // One read of the gauge for both figures: the five-hour reading and
    // the weekly one the usage line and the refusals show (backlog 249).
    // Fresh through print-mode `/usage` when the files are over ~two
    // minutes old (blocker 264, his yes 2026-09-18; pass 2 widened 60 s
    // to 120 s and made the throttle cross-process): every hook is its
    // own process, so the one-a-minute rule lives in a stamp and a lock
    // in the temp directory (`plan_usage::read_fresh_shared`), and a hook
    // that finds the lock held reads the stamp rather than waiting ~12 s.
    // Item 526: the re-run of a call a card was up for comes before the
    // resume's first API reply, so the wire reading is as old as the wait
    // and the refresh below would always run — 15 s of his Skip, measured.
    // That call takes the reading there is instead; the resume's next call
    // has the reply's fresh wire reading.
    // Item 722: his message's own hook (`UserPromptSubmit`) never runs it
    // either. The CLI sends nothing to the model until this hook returns,
    // and after any pause of two minutes the wire reading is stale — so
    // nearly every message waited on a whole `/usage` run (11.3 s and
    // 22.0 s measured in his session 53146e33, 2026-11-16) before its
    // first request. The line shows the reading there is; the window asks
    // for a fresh one as he starts typing (`plan_usage::refresh_soon`),
    // and the first reply brings the wire's own.
    let source = usage_source(wire_fresh, || {
        is_prompt_event(stdin_json) || is_resumed_call(dir, stdin_json)
    });
    let usage = decide_usage(
        source,
        wire,
        is_prompt_event(stdin_json),
        now_ms,
        &crate::plan_usage::current,
    );
    let week = week_of(&usage, now_ms);
    decide_with_week(dir, stdin_json, reading_of(usage), week)
}

/// The plan's reading [`decide`] acts on, with the reader passed in so the
/// suite can drive it. Max age (954): on hand when the chat's wire reading
/// is fresh (it wins) or the call must not wait; else two minutes, through
/// the shared `/usage`. Then item 955: unless this is his message (nothing
/// is decided there), a best reading — wire or gauge — older than
/// [`STOP_MAX_AGE_MS`] is refreshed, waiting on a run already under way,
/// rather than passed or stopped on; a 30-minute-old 79% must not pass a
/// call when the window is really at 85%.
fn decide_usage(
    source: UsageSource,
    wire: Option<WindowReading>,
    prompt: bool,
    now_ms: i64,
    read: &dyn Fn(crate::plan_usage::MaxAge) -> crate::plan_usage::PlanUsage,
) -> crate::plan_usage::PlanUsage {
    use crate::plan_usage::MaxAge;
    let usage = read(match source {
        UsageSource::Files | UsageSource::NoRefresh => MaxAge::OnHand,
        UsageSource::Refresh => MaxAge::Within(std::time::Duration::from_secs(120)),
    });
    if prompt {
        return usage;
    }
    let best = freshest(wire, reading_of(usage.clone()));
    if best.is_some_and(|r| now_ms - r.sampled_at_ms <= STOP_MAX_AGE_MS) {
        return usage;
    }
    read(MaxAge::Wait(std::time::Duration::from_millis(
        STOP_MAX_AGE_MS as u64,
    )))
}

/// Where [`decide`] takes the plan's reading from.
#[derive(Debug, PartialEq, Eq)]
enum UsageSource {
    /// The files as they are: the chat's wire reading is fresh and wins.
    Files,
    /// The files or the last refresh's stamp, never a `/usage` run: a
    /// call that must not wait on one.
    NoRefresh,
    /// A `/usage` run when the files are stale (shared, once a minute).
    Refresh,
}

/// `must_not_wait` is asked only when the wire reading is stale.
fn usage_source(wire_fresh: bool, must_not_wait: impl FnOnce() -> bool) -> UsageSource {
    if wire_fresh {
        UsageSource::Files
    } else if must_not_wait() {
        UsageSource::NoRefresh
    } else {
        UsageSource::Refresh
    }
}

/// Whether the hook's input is a user message's ([`PROMPT_EVENT`]).
fn is_prompt_event(stdin_json: &str) -> bool {
    serde_json::from_str::<HookInput>(stdin_json).is_ok_and(|i| i.hook_event_name == PROMPT_EVENT)
}

/// Whether this call is the one a card is waiting on in `dir` (item 522's
/// `waiting.json`, on disk until its resume has run): the resume re-running
/// a deferred call — a question, a plan, an approval, a browser card.
fn is_resumed_call(dir: &Path, stdin_json: &str) -> bool {
    let Some(id) = serde_json::from_str::<Value>(stdin_json)
        .ok()
        .and_then(|v| v.get("tool_use_id")?.as_str().map(String::from))
    else {
        return false;
    };
    super::ask::AskDir::new(dir)
        .waiting()
        .is_some_and(|w| w.call.id == id)
}

/// [`decide_with`] with the weekly figure too (backlog 249).
pub fn decide_with_week(
    dir: &Path,
    stdin_json: &str,
    gauge: Option<WindowReading>,
    week: Option<u8>,
) -> HookReply {
    decide_holding(dir, stdin_json, gauge, week, HOLD_MS, 500, &Senses::real())
}

/// [`decide`] with the desktop's gauge reading passed in, so the suite
/// runs against a fixed window rather than this machine's files.
pub fn decide_with(dir: &Path, stdin_json: &str, gauge: Option<WindowReading>) -> HookReply {
    decide_holding(dir, stdin_json, gauge, None, HOLD_MS, 500, &Senses::real())
}

/// [`decide_with`] with the hold's length and poll interval passed in,
/// so the suite holds for milliseconds rather than minutes — and (backlog
/// 192) what the hook senses of the Mac, so it runs against a fixed one.
pub(super) fn decide_holding(
    dir: &Path,
    stdin_json: &str,
    gauge: Option<WindowReading>,
    week: Option<u8>,
    hold_ms: i64,
    poll_ms: u64,
    senses: &Senses,
) -> HookReply {
    // Item 825: a Bitwarden "always" value is released here, at run time,
    // only into a command that runs its rule — never from what the model
    // declared. Every call first takes back a copy an earlier one was given.
    crate::secret::rehold(dir);
    let gate = serde_json::from_str::<HookInput>(stdin_json)
        .ok()
        .filter(|i| i.hook_event_name != PROMPT_EVENT)
        .map(|i| {
            let main = i.agent_id.as_deref().is_none_or(str::is_empty);
            crate::secret::release_gate(dir, &i.tool_name, &i.tool_input, main)
        })
        .unwrap_or(crate::secret::Gate::Pass);
    if let crate::secret::Gate::Deny(reason) = gate {
        return HookReply::deny(reason);
    }
    let reply = decide_holding_unheld(dir, stdin_json, gauge, week, hold_ms, poll_ms, senses);
    if let crate::secret::Gate::Release(notes) = gate
        && reply.decision() != "deny"
    {
        for note in &notes {
            // A copy that cannot be made leaves the command without it:
            // it fails as a missing file would, and nothing else is told.
            let _ = crate::secret::release(note);
        }
    }
    reply
}

/// [`decide_holding`] past the held-secret gate: the brief, the caps, the
/// usage line.
fn decide_holding_unheld(
    dir: &Path,
    stdin_json: &str,
    gauge: Option<WindowReading>,
    week: Option<u8>,
    hold_ms: i64,
    poll_ms: u64,
    senses: &Senses,
) -> HookReply {
    let Ok(input) = serde_json::from_str::<HookInput>(stdin_json) else {
        return HookReply::pass();
    };
    // Item 1333: a long wait in the foreground would hold his messages
    // until it returns; the main thread's is refused, to be run again in
    // the background. Before the caps: it costs nothing and counts nothing.
    if input.hook_event_name != PROMPT_EVENT
        && input.tool_name == "Bash"
        && input.agent_id.as_deref().is_none_or(str::is_empty)
        && super::wait_guard::holds_messages(&input.tool_input)
    {
        return HookReply::deny(super::wait_guard::REFUSED.into());
    }
    // Item 1362: a timer tool lives only in the CLI's process, which ends
    // with the reply here — refused for every thread, pointed at
    // `<continue-later>`, Nightloom's own timer, which survives compaction.
    if input.hook_event_name != PROMPT_EVENT && super::wait_guard::dies_with_turn(&input.tool_name)
    {
        return HookReply::deny(super::wait_guard::TIMER_REFUSED.into());
    }
    // The caps first, before the brief: a torn brief must not lift them.
    // The claims are under a file lock, since the turn's hooks run at once.
    // Order (backlog 165): the window (a stop needs no count), the turn's
    // cap at that window, the chat's day.
    let limits = read_limits(dir);
    let now_ms = chrono::Utc::now().timestamp_millis();
    let reading = freshest(
        current(read_usage_file(dir), now_ms),
        current(gauge, now_ms),
    );
    // His message's line (955): the reading there is, up to a window old,
    // its age shown — nothing is decided on it.
    let prompt_reading = freshest(shown(read_usage_file(dir), now_ms), shown(gauge, now_ms));
    // Pass 2: the message's budget, on every call of every process in
    // the turn — the main thread's, a subagent's, a council seat's. The
    // ledger takes the reading either way (the live meter reads it).
    // Backlog 189: past the stop line, a chat he is present in holds the
    // call for his answer rather than refusing it.
    let subagent = input.agent_id.as_deref().is_some_and(|s| !s.is_empty());
    // Whose line this is: a subagent by its id, a main thread by its
    // session (the chat's own, or a checkpoint fork's), else the one main.
    let who = if subagent {
        input.agent_id.as_deref().unwrap_or_default()
    } else {
        input.session_id.as_deref().unwrap_or_default()
    };
    let spawn = is_spawn(&input.tool_name);
    // The calling process's own context (553): read on every call now, so
    // a helper sees its size as it grows, not only at its first call.
    let context = input
        .transcript_path
        .as_deref()
        .and_then(|t| context_tokens(t, subagent.then_some(who)));
    // A user message (561): the line before the model answers, from this
    // message's reading — never only an older message's — recorded as its
    // first showing. Nothing is refused here; the calls are judged as ever.
    // The main thread's transcript, kept for the drive loop's wakes (693).
    // Its key too (938), so the drive loop's line counts as its showing.
    if !subagent && let Some(have) = read_turn_budget(dir) {
        let t = input
            .transcript_path
            .as_deref()
            .filter(|t| have.main_transcript.as_deref() != Some(*t));
        if t.is_some() || have.main_who.as_deref() != Some(who) {
            with_ledger(dir, |b| {
                if let Some(t) = t {
                    b.main_transcript = Some(t.to_path_buf());
                }
                b.main_who = Some(who.to_string());
            });
        }
    }
    if input.hook_event_name == PROMPT_EVENT {
        let reading = prompt_reading;
        note_prompt(dir, reading, week, who, context);
        let line = usage_line_aged(
            usage_line(read_turn_budget(dir).as_ref(), reading, week, context),
            reading,
            now_ms,
        );
        // A helper still warm beside his message (693): "go on", "another
        // 25%" — the main agent can continue it rather than start afresh.
        let earlier = (!subagent)
            .then_some(input.transcript_path.as_deref())
            .flatten()
            .and_then(|t| continuable_agents_lines_in(t, Some(dir), now_ms));
        let line = match (line, earlier) {
            (Some(l), Some(e)) => Some(format!("{l}\n{e}")),
            (l, e) => l.or(e),
        };
        let mut reply = HookReply::pass().with_context(line);
        if let Some(o) = &mut reply.hook_specific_output {
            o.hook_event_name = PROMPT_EVENT.into();
        }
        return reply;
    }
    let (mut verdict, turn, deadline, show, wake) = note_reading(
        dir, reading, week, subagent, who, spawn, context, now_ms, hold_ms, senses,
    );
    // Under a mode-B cap a helper is shown no usage figure (538): not the
    // line, not the weekly figure, not a refusal that quotes the window.
    let hide = subagent
        && read_turn_budget(dir)
            .as_ref()
            .is_some_and(super::budget::hides_usage);
    let week = if hide { None } else { week };
    if verdict == CallVerdict::Hold
        && let Some(r) = reading
    {
        verdict = await_answer(dir, turn, deadline, r, subagent, poll_ms, senses);
    }
    let (overridden, wrap_note) = match verdict {
        CallVerdict::Deny(reason) | CallVerdict::WrapUp(reason) => {
            return HookReply::deny(with_week(reason, week));
        }
        CallVerdict::Allow { overridden } => (overridden, None),
        // Runs under a wrap-up (538): the note rides the call.
        CallVerdict::Wrapping(note) => (true, Some(note)),
        CallVerdict::Hold => (false, None),
    };
    // The cap is the main chat's to declare (538): a helper is shown no
    // budget, and must not set one.
    if subagent && input.tool_name == crate::mcp_server::mcp_name(super::budget::TOOL_NAME) {
        return HookReply::deny(
            "Not run: only the main chat sets the budget. Carry on with your task.".into(),
        );
    }
    // A hand-off chain's run log and state file (items 789, 791; 803) are
    // the main chat's: a helper's write would replace the state file whole
    // or log a run that is not the chat's. Its findings go in its report.
    if subagent
        && (input.tool_name == crate::mcp_server::mcp_name(crate::chain::LOG_TOOL)
            || input.tool_name == crate::mcp_server::mcp_name(crate::chain::STATE_TOOL))
    {
        return HookReply::deny(SUBAGENT_CHAIN_DENIED.into());
    }
    // The usage line for this call, when due (backlog 249): read after the
    // verdict, so the ledger it quotes is the one this call just updated.
    let line = if show {
        let usage = if hide {
            usage_line(None, None, None, context)
        } else {
            usage_line_aged(
                usage_line(read_turn_budget(dir).as_ref(), reading, week, context),
                reading,
                now_ms,
            )
        };
        // A helper past the retire mark is told to hand back on every call
        // (553); its one notice at 285k (707) leads the line below.
        let usage = match (usage, context) {
            (Some(u), Some(c)) if subagent && c > RETIRE_TOKENS => {
                Some(format!("{u}\n{}", context_wrap_note(c)))
            }
            (u, _) => u,
        };
        // At a launch, the chat's earlier subagents (backlog 293 addition).
        let earlier = spawn
            .then_some(input.transcript_path.as_deref())
            .flatten()
            .and_then(|t| {
                earlier_agents_lines(
                    &mark_stops(earlier_agents(t, subagent.then_some(who)), dir),
                    now_ms,
                )
            });
        match (usage, earlier) {
            (Some(u), Some(e)) => Some(format!("{u}\n{e}")),
            (u, e) => u.or(e),
        }
    } else {
        None
    };
    // A wake on the main thread carries the chat's helpers when one is
    // still warm (693) — not on a launch that lists them already.
    let wake = if wake.is_some() && !subagent && !(spawn && show) {
        super::budget::with_earlier(
            wake,
            input
                .transcript_path
                .as_deref()
                .and_then(|t| continuable_agents_lines_in(t, Some(dir), now_ms)),
        )
    } else {
        wake
    };
    // A helper's one notice past 285k (707), on the first of its calls
    // that runs there; the main thread hears of it on its next call.
    let stop = match context {
        Some(c) if subagent && c > STOP_TOKENS && claim_stop(dir, who) => {
            let name = input.transcript_path.as_deref().and_then(|t| {
                earlier_agents(t, None)
                    .into_iter()
                    .find(|a| a.id == who)
                    .and_then(|a| a.name)
            });
            let _ = super::steer::queue(
                dir,
                super::steer::MAIN,
                super::steer::Queued {
                    id: format!("stop-{who}"),
                    text: stop_main_note(who, name.as_deref(), c),
                    at_ms: now_ms,
                    about: None,
                    raw: true,
                },
            );
            Some(stop_notice(c))
        }
        _ => None,
    };
    // The wrap-up and the wake (538) lead what the model reads beside the
    // call; the usage line follows.
    let line = [wrap_note.clone(), stop, wake, line]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    let line = (!line.is_empty()).then(|| line.join("\n"));
    // His steering notes (backlog 295): whatever he queued for this
    // process — a subagent by its `agent_id`, the main thread under
    // `steer::MAIN` — goes with this call, once. Taken only on a call that
    // is let through (a deny's reason is all the model reads), so a
    // refused call leaves them for the next.
    let steered = |line: Option<String>| -> Option<String> {
        let whose = if subagent { who } else { super::steer::MAIN };
        let note = super::steer::take(dir, whose, &input.tool_name, &input.tool_use_id, now_ms);
        match (line, note) {
            (Some(l), Some(n)) => Some(format!("{l}\n\n{n}")),
            (l, n) => l.or(n),
        }
    };
    if !spawn {
        // A message to a helper past retirement (553): let through, with
        // the rule beside it — the message may be the one telling it to
        // hand back.
        let line = match (input.tool_name.as_str(), input.transcript_path.as_deref()) {
            ("SendMessage", Some(t)) => {
                let to = ["to", "recipient"]
                    .iter()
                    .find_map(|k| input.tool_input.get(*k).and_then(Value::as_str))
                    .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()));
                match to.and_then(|id| Some((id, context_tokens(t, Some(id))?))) {
                    Some((id, c)) if c > RETIRE_TOKENS => {
                        let note = retired_recipient_note(id, c);
                        Some(line.map_or(note.clone(), |l| format!("{l}\n{note}")))
                    }
                    _ => line,
                }
            }
            _ => line,
        };
        return HookReply::pass().with_context(steered(line));
    }
    // Nor does a process under a wrap-up's grace (538): its helper would
    // be stopped as it started.
    if wrap_note.is_some() {
        return HookReply::deny(
            "Not run: no new subagents while the chat wraps up. Save your own work instead.".into(),
        );
    }
    // A chat wrapping up starts nothing new (backlog 192).
    if read_turn_budget(dir).is_some_and(|b| b.wrap_at_ms.is_some() && b.started_at_ms == turn) {
        return HookReply::deny(
            "Not run: no new subagents while the chat wraps up (Swaraag pressed Wrap up). \
             Finish the hand-off yourself."
                .into(),
        );
    }
    // A subagent's own spawn (backlog 329): counted against its parent,
    // refused past the cap, and reported to the main thread either way —
    // before the turn's count, so a refused one does not use it up.
    if subagent {
        let cap = limits.effective().nested;
        let parent = input
            .agent_type
            .as_deref()
            .filter(|t| !t.is_empty())
            .unwrap_or(who)
            .to_string();
        let task = super::nested::task_of(&input.tool_input);
        let claimed = super::nested::claim(dir, who, cap);
        let turn_spawns = std::fs::read_to_string(dir.join(SPAWNS_FILE))
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let (refused, count, total) = match claimed {
            Ok((n, t)) => (false, n, t),
            Err(n) => (true, n, 0),
        };
        let note = super::steer::Queued {
            id: format!("nested-{}", input.tool_use_id),
            text: super::nested::main_note(
                &parent,
                &task,
                refused,
                count,
                cap,
                total,
                // This spawn is claimed into the turn's count just below.
                turn_spawns + usize::from(!refused),
            ),
            at_ms: now_ms,
            about: None,
            raw: true,
        };
        let _ = super::steer::queue(dir, super::steer::MAIN, note);
        if refused {
            return HookReply::deny(super::nested::refused_reason(cap));
        }
    }
    // Under his override the stop line does not refuse the spawn either;
    // the turn's cap at that window still counts.
    let cap = if overridden {
        limits.turn_cap_at(reading.map(|r| r.five_hour_pct))
    } else {
        match window_verdict(&limits, reading) {
            Ok(cap) => cap,
            Err(_) if hide => return HookReply::deny(super::budget::helper_launch_reason()),
            Err(reason) => return HookReply::deny(with_week(reason, week)),
        }
    };
    // The helper's size (553), after the window (a stop says more) and
    // before the turn's and the day's counts, so a refused launch uses
    // neither up (a subagent's own launch was counted against its parent
    // above; only one stated past the mark is refused here).
    // A call with no string task is no launch the hook has an opinion on.
    let task = input.tool_input.get("prompt").is_some_and(Value::is_string);
    // A task this hook already briefed passed its checks then, and its
    // estimate and Fable lines are gone from it now (707).
    let briefed = input
        .tool_input
        .get("prompt")
        .and_then(Value::as_str)
        .is_some_and(|p| p.trim_start().starts_with(BRIEF_OPEN) && p.contains(BRIEF_CLOSE));
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let stated = stated_estimate(&input.tool_input);
    // 921: a page reader with no stated size gets the default, written
    // into the prompt below (the helper never sees it, 707).
    let fill = (task && !briefed && stated.is_none())
        .then(|| default_estimate(&input.tool_input, input.cwd.as_deref(), home.as_deref()))
        .flatten();
    if task
        && !briefed
        && let Err(reason) = estimate_verdict(stated.or(fill), subagent)
    {
        return HookReply::deny(reason);
    }
    // Its model under Choose (540): a Fable launch with no reason is
    // refused before it counts, too.
    let chosen = match limits.model {
        SubagentModel::Choose if task && !briefed => match choose_model(&input.tool_input) {
            Ok(c) => Some(c),
            Err(reason) => return HookReply::deny(reason),
        },
        _ => None,
    };
    // The launch's expected cost, held against the cap (538; 537's fix 1):
    // under a "finish within" cap one that would not fit is refused, before
    // the counts so it uses neither up; otherwise it is only held, which
    // moves the wake earlier — and that wake, when this launch brings it,
    // rides this very call.
    let asked_model = input.tool_input.get("model").and_then(Value::as_str);
    let alias = match chosen.as_ref().map_or_else(
        || limits.model.for_spawn(asked_model, read_chat_alias(dir)),
        |(pick, _)| *pick,
    ) {
        SpawnModel::Set(m) => Some(m),
        SpawnModel::Leave => asked_model.and_then(agent_alias).or(read_chat_alias(dir)),
        SpawnModel::Clear => read_chat_alias(dir),
    };
    let points = super::budget::points_for(alias);
    let mut held = false;
    let mut mode = None;
    let mut launch_wake = None;
    if task {
        let claim = with_ledger(dir, |b| {
            mode = b.cap.as_ref().map(|c| c.mode);
            super::budget::claim_reservation(b, reading, points).map(|()| {
                let wakes = super::budget::wakes_for_call(b, reading, week, !subagent, now_ms);
                super::budget::wake_text(&wakes, None)
            })
        });
        match claim {
            Some(Ok(w)) => {
                held = true;
                launch_wake = w;
            }
            Some(Err(reason)) => return HookReply::deny(reason),
            None => {}
        }
    }
    let release = |held: bool| {
        if held {
            with_ledger(dir, |b| super::budget::release_reservation(b, points));
        }
    };
    let line = match (launch_wake, line) {
        (Some(w), Some(l)) => Some(format!("{w}\n{l}")),
        (w, l) => w.or(l),
    };
    if claim_spawn(dir, cap).is_err() {
        release(held);
        return HookReply::deny(match reading {
            Some(_) if hide => super::budget::helper_launch_reason(),
            Some(r) if cap < limits.per_turn => with_week(
                slowed_cap_reason(cap, r.five_hour_pct, limits.slow_at),
                week,
            ),
            _ => spawn_cap_reason(cap),
        });
    }
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    // A day cap of zero is no cap (his answer to blocker 271).
    if limits.per_day > 0 && claim_day_spawn(dir, limits.per_day, &today).is_err() {
        release(held);
        return HookReply::deny(day_cap_reason(limits.per_day));
    }
    let Value::Object(mut fields) = input.tool_input.clone() else {
        return HookReply::pass().with_context(steered(line));
    };
    // A checkpoint fork (backlog 104, pass 3; `super::fork`): the spawn
    // asked for the `checkpoint` helper, and the chat's directory holds
    // its command line and a resolved checkpoint. The hook runs the fork
    // — a second CLI process on the chat's session, from that message —
    // and answers the spawn with `deny` carrying the report, which is the
    // Agent call's result as the model reads it (blocker 287; the hooks
    // reference gives a hook no other way to supply one — blocker 296).
    // Counted as a spawn by the caps above, as it should be. Anything
    // missing — no spec, no uuid yet, a binary that will not start — and
    // the spawn goes on as a fresh helper under the roster's own prompt,
    // briefed like any other.
    // Item 1056 (blocker 2392): asked from an aside where he picked "Fork
    // helpers from here", the fork starts from the chat's whole session (the
    // aside's own base) with the aside's exchanges up to that point in front
    // of the task (`fork::ASIDE_FORK_ENV`, set on the aside's process only).
    if super::fork::is_checkpoint_spawn(&fields)
        && let Some(Value::String(task)) = fields.get("prompt")
        && let Some(carry) = super::fork::aside_fork_carry(
            std::env::var(super::fork::ASIDE_FORK_ENV).ok().as_deref(),
        )
        && let Some(fs) = super::fork::read_fork_spec(dir)
        && let Ok(out) = super::fork::run_fork_at(
            dir,
            &fs,
            None,
            &super::fork::aside_fork_prompt(&carry, task),
            super::fork::FORK_WALL_MS,
        )
    {
        // 1244: it ran synchronously and is done; a hook-run helper never
        // starts as a CLI subagent, so nothing else gives this back.
        release(held);
        return HookReply::deny(super::fork::report(&out));
    }
    if super::fork::is_checkpoint_spawn(&fields)
        && let Some(Value::String(task)) = fields.get("prompt")
        && let Some(fs) = super::fork::read_fork_spec(dir)
        && let Some(cp) = super::fork::read_checkpoint(dir)
        && let Some(uuid) = cp.uuid.as_deref()
        && let Ok(out) = super::fork::run_fork(dir, &fs, uuid, task, super::fork::FORK_WALL_MS)
    {
        // 1244: it ran synchronously and is done; a hook-run helper never
        // starts as a CLI subagent, so nothing else gives this back.
        release(held);
        return HookReply::deny(super::fork::report(&out));
    }
    // Item 1216 (slice 1): a helper on another engine — ChatGPT, Gemini or
    // an OpenRouter model (`super::cross`). Run by the hook like a
    // checkpoint fork and answered with `deny` carrying its report; never
    // let through as a fresh Claude helper, even when it cannot run (the
    // answer then says why). In the chat's working folder (the fork spec's,
    // else the CLI's cwd). A chat with fork helpers off has no roster, so
    // the type is refused there in a sentence. OpenRouter's key from
    // `~/.config/openrouter/key` (review of 5fedb7fb, finding 6).
    if let Some(engine) = super::cross::cross_spawn(&fields)
        && let Some(Value::String(task)) = fields.get("prompt")
    {
        let fs = super::fork::read_fork_spec(dir);
        let cwd = fs
            .as_ref()
            .map(|f| f.workspace.clone())
            .or_else(|| input.cwd.clone())
            .unwrap_or_else(|| dir.to_path_buf());
        let claude = fs
            .as_ref()
            .map(|f| f.binary.clone())
            .unwrap_or_else(|| "claude".into());
        if !super::cross::on_roster(
            std::env::var("CLAUDE_CODE_FORK_SUBAGENT").ok().as_deref(),
            fs.as_ref().map(|f| f.argv.as_slice()),
        ) {
            release(held);
            return HookReply::deny(super::cross::off_roster(engine));
        }
        // From the file item 1217 keeps, never the keychain: a keychain read
        // from the hook could raise a password prompt (`cross::OPENROUTER_KEY_FILE`).
        // Read for every engine, so every helper's report is scrubbed of it.
        let key = std::env::var_os("HOME")
            .map(PathBuf::from)
            .and_then(|h| super::cross::key_from_file(&h));
        // Slice 3: `mode: write` as the prompt's first line lets the helper
        // edit and run commands, each on his card in this chat
        // (`cross_gate`, through this binary as its hook or driver). The
        // whole prompt stays the task: the live row finds the stream by it.
        let write = match super::cross::Mode::from_prompt(task).0 {
            super::cross::Mode::Write => std::env::current_exe().ok(),
            super::cross::Mode::Read => None,
        };
        // Blocker 2694: the calling session on the spend line, so the
        // chat's turn and an aside forked from it each fold their own.
        let answer = super::cross::answer_mode_by(
            dir,
            engine,
            task,
            &cwd,
            &claude,
            key.as_deref(),
            None,
            super::cross::CROSS_WALL_MS,
            write.as_deref(),
            input.session_id.as_deref(),
        );
        release(held);
        return HookReply::deny(answer);
    }
    // Item 761: the second and later spawns of one type and model in this
    // turn wait for the first's first reply, so they read its cached
    // prompt; last of the checks, so a refused spawn never leads a group.
    let line = if task {
        // The caller by its own id (a helper's agent id, a main thread's
        // session — an aside or a checkpoint fork sharing this folder is
        // its own session, with its own subagents folder to watch) and
        // the turn, so a group never spans two sessions or two turns.
        let caller = format!("{who}@{turn}");
        let note = super::stagger::hold(
            dir,
            input.transcript_path.as_deref(),
            &caller,
            &input.tool_input,
            alias,
            &input.tool_use_id,
            // Now, not the call's start: a `/usage` refresh above can take
            // seconds, which would cut a follower's wait short.
            chrono::Utc::now().timestamp_millis(),
            super::stagger::HOLD_MAX_MS.min(hold_ms),
            super::stagger::POLL_MS.min(poll_ms),
        );
        match (note, line) {
            (Some(n), Some(l)) => Some(format!("{l}\n{n}")),
            (n, l) => n.or(l),
        }
    } else {
        line
    };
    let brief = std::fs::read_to_string(dir.join(BRIEF_FILE)).unwrap_or_default();
    // What the helper is told of the budget (538, 539's table): under
    // "work to the cap" nothing — the brief goes in without its pacing
    // section; under "finish within" its share, in front of its task.
    let brief = match mode {
        Some(super::budget::BudgetMode::WorkToCapThenContinue) => {
            super::budget::without_pacing(&brief)
        }
        _ => brief,
    };
    let share = (mode == Some(super::budget::BudgetMode::FinishWithin))
        .then(|| super::budget::share_line(points));
    let mut changed = false;
    if let Some(tokens) = fill
        && let Some(Value::String(prompt)) = fields.get("prompt")
    {
        let line = format!("{ESTIMATE_LABEL} ~{}k\n{prompt}", tokens / 1000);
        fields.insert("prompt".into(), Value::String(line));
        changed = true;
    }
    if let Some(Value::String(prompt)) = fields.get("prompt")
        && !prompt.trim_start().starts_with(BRIEF_OPEN)
    {
        // The helper's task without the main agent's budget lines (707);
        // every check above read the call as written. Only with the brief
        // or a share going in: with neither the hook keeps no opinion.
        let task = strip_budget_lines(prompt);
        let mut parts: Vec<&str> = Vec::new();
        if !brief.trim().is_empty() {
            parts.push(brief.trim_end());
        }
        if let Some(share) = &share {
            parts.push(share);
        }
        if !parts.is_empty() {
            parts.push(&task);
            let briefed = parts.join("\n\n");
            fields.insert("prompt".into(), Value::String(briefed));
            changed = true;
        }
    }
    // The subagents' model (pass 2, blocker 280; 257, blocker 584): the
    // switch on the rail sets the spawn's `model` input, which the Agent
    // tool takes.
    let asked = fields.get("model").and_then(Value::as_str);
    let (pick, note) = match chosen {
        Some((pick, note)) => (pick, note),
        None => (limits.model.for_spawn(asked, read_chat_alias(dir)), None),
    };
    let line = match note {
        Some(n) => Some(line.map_or(n.clone(), |l| format!("{l}\n{n}"))),
        None => line,
    };
    match pick {
        SpawnModel::Leave => {}
        SpawnModel::Set(model) => {
            fields.insert("model".into(), Value::String(model.into()));
            changed = true;
        }
        SpawnModel::Clear => {
            fields.remove("model");
            changed = true;
        }
    }
    if !changed {
        return HookReply::pass().with_context(steered(line));
    }
    HookReply::allow(Some(Value::Object(fields))).with_context(steered(line))
}

/// The process entry: `<binary> --subagent-hook <dir>`. Reads stdin to
/// EOF, prints one JSON line, exits 0 — never non-zero on purpose, for
/// the reason [`super::ask::run_hook`] gives.
pub fn run_hook(args: &[String]) -> std::io::Result<()> {
    let dir = args.first().map(PathBuf::from).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "--subagent-hook needs the chat directory",
        )
    })?;
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    // Item 1027: a message of his that points at earlier talk gets the
    // recall line, unless the chat cannot read its history (the flag
    // after the directory, [`super::recall::NO_HISTORY_ARG`]).
    let history = !args[1..].iter().any(|a| a == super::recall::NO_HISTORY_ARG);
    let reply = super::recall::with_note(decide(&dir, &input), &input, history);
    let mut out = std::io::stdout().lock();
    out.write_all(serde_json::to_string(&reply)?.as_bytes())?;
    out.write_all(b"\n")?;
    out.flush()
}

#[cfg(test)]
mod tests {
    /// Item 1362: a timer tool dies with the turn's process here (measured:
    /// a `ScheduleWakeup` never fired once the stdin closed at the reply),
    /// so every thread's call is refused in words that name
    /// `<continue-later>`; a `Monitor` and a background command, which keep
    /// the process and the turn open, pass.
    #[test]
    fn a_timer_tool_is_refused_and_pointed_at_continue_later() {
        let dir = std::env::temp_dir().join(format!("nightloom-1362-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let call = |tool: &str, input: serde_json::Value, agent: Option<&str>| {
            let mut v = serde_json::json!({"session_id":"s1","hook_event_name":"PreToolUse",
                "tool_name":tool,"tool_input":input});
            if let Some(a) = agent {
                v["agent_id"] = a.into();
            }
            super::decide_with(&dir, &v.to_string(), None)
        };
        let wake = serde_json::json!({"delaySeconds":60,"prompt":"WOKE-UP","reason":"r"});
        let cron = serde_json::json!({"cron":"*/5 * * * *","prompt":"check","recurring":true});
        for r in [
            call("ScheduleWakeup", wake.clone(), None),
            call("ScheduleWakeup", wake, Some("agent-1")),
            call("CronCreate", cron, None),
        ] {
            assert_eq!(r.decision(), "deny");
            assert_eq!(r.reason(), Some(super::super::wait_guard::TIMER_REFUSED));
            assert!(r.reason().unwrap().contains("<continue-later at="));
        }
        for passes in [
            call(
                "Monitor",
                serde_json::json!({"command":"sleep 25; echo done","description":"d"}),
                None,
            ),
            call(
                "Bash",
                serde_json::json!({"command":"sleep 540","run_in_background":true}),
                None,
            ),
            call("CronDelete", serde_json::json!({"id":"c1"}), None),
        ] {
            assert_ne!(passes.decision(), "deny", "{:?}", passes.reason());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1333: the main thread's foreground long wait is refused in
    /// words that send it to the background; the same call backgrounded,
    /// a short wait, and a subagent's long wait are not.
    #[test]
    fn a_long_foreground_wait_is_sent_to_the_background() {
        let dir = std::env::temp_dir().join(format!("nightloom-1333-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let call = |input: serde_json::Value, agent: Option<&str>| {
            let mut v = serde_json::json!({"session_id":"s1","hook_event_name":"PreToolUse",
                "tool_name":"Bash","tool_input":input});
            if let Some(a) = agent {
                v["agent_id"] = a.into();
            }
            super::decide_with(&dir, &v.to_string(), None)
        };
        let r = call(serde_json::json!({"command":"sleep 540"}), None);
        assert_eq!(r.decision(), "deny");
        assert_eq!(r.reason(), Some(super::super::wait_guard::REFUSED));
        assert!(r.reason().unwrap().contains("run_in_background: true"));
        let r = call(
            serde_json::json!({"command":"until grep -q built roll.log; do sleep 20; done","timeout":600000}),
            None,
        );
        assert_eq!(r.decision(), "deny");
        for passes in [
            call(
                serde_json::json!({"command":"sleep 540","run_in_background":true}),
                None,
            ),
            call(serde_json::json!({"command":"sleep 3"}), None),
            call(serde_json::json!({"command":"sleep 540"}), Some("agent-1")),
        ] {
            assert_ne!(passes.decision(), "deny", "{:?}", passes.reason());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 722: his message's hook never waits on a `/usage` run — the
    /// CLI holds the model's first request until the hook returns. A tool
    /// call's hook with a stale wire reading still refreshes, as before.
    #[test]
    fn a_user_message_never_waits_on_a_usage_refresh() {
        use super::{UsageSource, is_prompt_event, usage_source};
        let prompt = r#"{"session_id":"s1","hook_event_name":"UserPromptSubmit","prompt":"hi"}"#;
        let call = r#"{"session_id":"s1","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{}}"#;
        assert!(is_prompt_event(prompt));
        assert!(!is_prompt_event(call));
        assert!(!is_prompt_event("not json"));
        let source = |fresh, json: &str| usage_source(fresh, || is_prompt_event(json));
        assert_eq!(source(false, prompt), UsageSource::NoRefresh);
        assert_eq!(source(false, call), UsageSource::Refresh);
        assert_eq!(source(true, prompt), UsageSource::Files);
        assert_eq!(source(true, call), UsageSource::Files);
    }

    /// Item 722's measurement with the real CLI and his real usage files
    /// (`cargo test -p nightloom-service --lib measure_the_prompt_hook --
    /// --ignored --nocapture`): what a user message's hook waited on
    /// before (a `/usage` run whenever the reading was stale — forced
    /// here with a zero max age; no model call) against the hook now, in
    /// a scratch chat directory with no wire reading. Prints only times.
    #[test]
    #[ignore]
    fn measure_the_prompt_hook_against_a_usage_refresh() {
        let dir = std::env::temp_dir().join(format!("nightloom-722-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let prompt = r#"{"session_id":"s1","hook_event_name":"UserPromptSubmit","prompt":"hi"}"#;
        for round in 0..3 {
            let t = std::time::Instant::now();
            let reply = super::decide(&dir, prompt);
            let now = t.elapsed();
            let has_line = serde_json::to_string(&reply).is_ok_and(|s| s.contains("Usage:"));
            println!(
                "722 row {round}: hook now {} ms (usage line: {has_line})",
                now.as_millis()
            );
        }
        let t = std::time::Instant::now();
        let _ = crate::plan_usage::read_fresh_shared(std::time::Duration::ZERO);
        println!(
            "722 before: the refresh the hook ran when stale took {} ms",
            t.elapsed().as_millis()
        );
    }

    /// Blocker 1757: each chat on Same is switched to Choose, the bytes of
    /// every other field untouched; Choose, Sonnet, an old `chat`, a broken
    /// file and a chat with no file are left as they were.
    #[test]
    fn the_1757_switch_makes_same_choose_and_touches_nothing_else() {
        let log = std::env::temp_dir().join(format!("nightloom-1757-{}", uuid::Uuid::new_v4()));
        let ask = log.join("ask");
        // As the real files are written: pretty, with u64::MAX for an off cap.
        let same = "{\n  \"per_turn\": 18446744073709551615,\n  \"depth\": 2,\n  \"model\": \"same\",\n  \"off\": {\n    \"per_turn\": true\n  },\n  \"nested\": 2\n}";
        let files = [
            ("a", same.to_string()),
            ("b", same.replace("\"same\"", "\"sonnet\"")),
            ("c", same.replace("\"same\"", "\"choose\"")),
            ("d", same.replace("\"same\"", "\"chat\"")),
            ("e", "{ not json \"model\": \"same\"".to_string()),
        ];
        for (chat, text) in &files {
            std::fs::create_dir_all(ask.join(chat)).unwrap();
            std::fs::write(ask.join(chat).join(super::LIMITS_FILE), text).unwrap();
        }
        std::fs::create_dir_all(ask.join("f")).unwrap();
        assert_eq!(super::switch_same_to_choose(&log), 1);
        let read = |c: &str| std::fs::read_to_string(ask.join(c).join(super::LIMITS_FILE)).unwrap();
        assert_eq!(read("a"), same.replace("\"same\"", "\"choose\""));
        assert_eq!(
            super::read_limits(&ask.join("a")).model,
            super::SubagentModel::Choose
        );
        assert_eq!(super::read_limits(&ask.join("a")).depth, 2);
        for (chat, text) in &files[1..] {
            assert_eq!(&read(chat), text, "chat {chat} changed");
        }
        assert!(!ask.join("f").join(super::LIMITS_FILE).exists());
        // Run again (it never is — the window's marker — but harmless): nothing.
        assert_eq!(super::switch_same_to_choose(&log), 0);
        // A log folder with no `ask` at all.
        assert_eq!(super::switch_same_to_choose(&log.join("nowhere")), 0);
        std::fs::remove_dir_all(&log).ok();
    }

    #[test]
    fn the_seventh_spawn_of_a_turn_is_refused_and_a_new_turn_starts_over() {
        let dir = std::env::temp_dir().join(format!("nightloom-spawn-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        super::write(
            &dir,
            "<nightloom-subagent-brief>x</nightloom-subagent-brief>",
        )
        .unwrap();
        let call = r#"{"tool_name":"Agent","tool_input":{"prompt":"Estimated context: 100k\ngo"}}"#;
        for _ in 0..super::SPAWN_CAP {
            assert_eq!(super::decide_with(&dir, call, None).decision(), "allow");
        }
        let r = super::decide_with(&dir, call, None);
        assert_eq!(r.decision(), "deny");
        assert!(r.reason().is_some_and(|s| s.contains("do it yourself")));
        super::reset_spawns(&dir);
        assert_eq!(super::decide_with(&dir, call, None).decision(), "allow");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 803 (merge round P): a helper cannot write the chain's run log
    /// or replace its state file; the main chat still can.
    #[test]
    fn a_subagents_log_run_and_write_state_are_refused_and_the_main_chats_run() {
        let dir =
            std::env::temp_dir().join(format!("nightloom-chain-sub-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        super::write(
            &dir,
            "<nightloom-subagent-brief>x</nightloom-subagent-brief>",
        )
        .unwrap();
        for tool in [crate::chain::LOG_TOOL, crate::chain::STATE_TOOL] {
            let name = crate::mcp_server::mcp_name(tool);
            let sub = format!(
                r#"{{"tool_name":"{name}","tool_input":{{"text":"x"}},"agent_id":"a1","tool_use_id":"t1"}}"#
            );
            let r = super::decide_with(&dir, &sub, None);
            assert_eq!(r.decision(), "deny", "{tool}");
            assert_eq!(r.reason(), Some(super::SUBAGENT_CHAIN_DENIED), "{tool}");
            let main = format!(
                r#"{{"tool_name":"{name}","tool_input":{{"text":"x"}},"tool_use_id":"t2"}}"#
            );
            assert_ne!(
                super::decide_with(&dir, &main, None).decision(),
                "deny",
                "{tool}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 526: the call a card is waiting on is known as the resume's
    /// re-run (so its hook skips the blocking `/usage` refresh); any other
    /// call, torn input, or a directory with no wait is not.
    #[test]
    fn the_call_a_card_waits_on_is_the_resumed_one() {
        let dir = std::env::temp_dir().join(format!("nightloom-526-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let call = |id: &str| format!(r#"{{"tool_name":"AskUserQuestion","tool_use_id":"{id}"}}"#);
        assert!(!super::is_resumed_call(&dir, &call("t1")), "no wait");
        let files = super::super::ask::AskDir::new(&dir);
        files
            .set_waiting(
                Some("s-1"),
                &super::super::ask::DeferredCall {
                    id: "t1".into(),
                    name: "AskUserQuestion".into(),
                    input: serde_json::json!({}),
                },
            )
            .unwrap();
        assert!(super::is_resumed_call(&dir, &call("t1")));
        assert!(!super::is_resumed_call(&dir, &call("t2")), "another call");
        assert!(!super::is_resumed_call(&dir, "{not json"), "torn input");
        files.clear_waiting();
        assert!(!super::is_resumed_call(&dir, &call("t1")), "wait over");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Backlog 329: a subagent's own spawns — two allowed (the default),
    /// the third refused with "do this part of the work yourself", and
    /// every one, refused or not, reported to the main thread's next call.
    #[test]
    fn a_subagents_own_spawns_are_capped_and_reported_to_the_main_thread() {
        let dir = std::env::temp_dir().join(format!("nightloom-nested-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        super::write(
            &dir,
            "<nightloom-subagent-brief>x</nightloom-subagent-brief>",
        )
        .unwrap();
        let call = |n: u32| {
            format!(
                r#"{{"tool_name":"Agent","tool_input":{{"description":"scan part {n}","prompt":"go"}},"agent_id":"a1","agent_type":"Explore","tool_use_id":"t{n}"}}"#
            )
        };
        assert_eq!(super::decide_with(&dir, &call(1), None).decision(), "allow");
        assert_eq!(super::decide_with(&dir, &call(2), None).decision(), "allow");
        let r = super::decide_with(&dir, &call(3), None);
        assert_eq!(r.decision(), "deny");
        assert!(
            r.reason().is_some_and(|s| s.contains("yourself")),
            "{:?}",
            r.reason()
        );
        // Another subagent has its own two.
        let other = r#"{"tool_name":"Agent","tool_input":{"description":"x"},"agent_id":"a2","tool_use_id":"t9"}"#;
        assert_ne!(super::decide_with(&dir, other, None).decision(), "deny");
        // The main thread's next call carries the reports.
        let main =
            super::super::steer::take(&dir, super::super::steer::MAIN, "Read", "m1", 0).unwrap();
        assert!(
            main.contains(
                "\u{201c}Explore\u{201d} started a subagent of its own: \u{201c}scan part 1\u{201d}"
            ),
            "{main}"
        );
        assert!(main.contains("2 of the 2 it may start"), "{main}");
        assert!(main.contains("was refused"), "{main}");
        assert!(main.contains("TaskStop"), "{main}");
        assert!(!main.contains("Swaraag (the user) sent"), "{main}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The case he reported (a research turn spawning fourteen at once):
    /// the hooks run concurrently, and exactly `SPAWN_CAP` of them are
    /// allowed — the claim is under the file lock, so no two read the
    /// same count (the review of 2026-09-18; before it, all fourteen read
    /// 0). Threads stand in for the hook processes: `File::lock` is per
    /// open handle, so separate opens in one process contend as separate
    /// processes do.
    #[test]
    fn fourteen_spawns_at_once_get_exactly_the_cap() {
        let dir =
            std::env::temp_dir().join(format!("nightloom-spawn-race-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        super::write(
            &dir,
            "<nightloom-subagent-brief>x</nightloom-subagent-brief>",
        )
        .unwrap();
        let call = r#"{"tool_name":"Agent","tool_input":{"prompt":"Estimated context: 100k\ngo"}}"#;
        let gate = std::sync::Arc::new(std::sync::Barrier::new(14));
        let handles: Vec<_> = (0..14)
            .map(|_| {
                let dir = dir.clone();
                let gate = gate.clone();
                std::thread::spawn(move || {
                    gate.wait();
                    super::decide_with(&dir, call, None).decision() == "allow"
                })
            })
            .collect();
        let allowed = handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|ok| *ok)
            .count();
        assert_eq!(allowed, super::SPAWN_CAP);
        assert_eq!(
            std::fs::read_to_string(dir.join(super::SPAWNS_FILE))
                .unwrap()
                .trim(),
            super::SPAWN_CAP.to_string()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;
    use nightloom_core::Segment;
    use serde_json::json;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nightloom-brief-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The parent's `Agent` call as the CLI handed it to the hook on
    /// 2026-09-17 (`152-evidence-2026-09-17/mb-hook.log`), the fields
    /// nothing here reads trimmed.
    const STDIN: &str = r#"{"session_id":"0ec12560","cwd":"/tmp","hook_event_name":"PreToolUse","tool_name":"Agent","tool_input":{"description":"Check for code word in task","prompt":"Estimated context: 20k; user asked for haiku. Reply with the code word if your task text states one.","subagent_type":"general-purpose","model":"haiku","run_in_background":false},"tool_use_id":"toolu_01Bs4UKADSZoWWJ73dAkY3aG","permission_mode":"default"}"#;

    fn preamble() -> SystemPrompt {
        let mut p = SystemPrompt::new();
        p.push(Segment::new(
            SegmentKind::ProjectInstructions,
            "project-instructions",
            "<project-instructions>\nWrite notes under notes/.\n</project-instructions>",
        ));
        p.push(Segment::new(
            SegmentKind::Knowledge,
            "knowledge",
            "<knowledge>\n@kb/a.md\n@kb/b.md\n</knowledge>",
        ));
        p.push(Segment::new(
            SegmentKind::UserMemory,
            "user-memory",
            "<user-memory>\nBe terse.\n</user-memory>",
        ));
        p.push(Segment::new(
            SegmentKind::EngineNote,
            "engine-note",
            "<engine-note>\n@kb stands for the vault directory /v.\n</engine-note>",
        ));
        p.push(Segment::new(SegmentKind::Custom, "custom", "You are Rex."));
        p
    }

    /// The brief keeps the project's instructions and the engine note,
    /// takes the notes it is given, and cuts the indexes, the standing
    /// instructions and the library prompt.
    #[test]
    fn the_brief_keeps_two_segments_and_the_notes() {
        let text = compose(
            &preamble(),
            &["<extra-folders>\n/x\n</extra-folders>".into()],
        )
        .unwrap();
        assert!(text.starts_with(BRIEF_OPEN), "{text}");
        assert!(text.ends_with(BRIEF_CLOSE), "{text}");
        assert!(text.contains("Write notes under notes/."));
        assert!(text.contains("@kb stands for the vault directory /v."));
        assert!(text.contains("<extra-folders>"));
        for cut in ["@kb/a.md", "Be terse.", "You are Rex."] {
            assert!(!text.contains(cut), "{cut} should be cut: {text}");
        }
        let p = text.find("<project-instructions>").unwrap();
        let e = text.find("<engine-note>").unwrap();
        let x = text.find("<extra-folders>").unwrap();
        assert!(p < e && e < x, "the preamble's order, the notes last");
        // Nothing to brief with: no brief, so no hook is registered.
        assert_eq!(compose(&SystemPrompt::new(), &[]), None);
        assert_eq!(compose(&SystemPrompt::from_text("You are Rex."), &[]), None);
        assert_eq!(compose(&SystemPrompt::new(), &["  ".into()]), None);
    }

    /// The pacing rule rides the brief to subagents (backlog 250) — their
    /// calls carry the usage line too; the subagents layer is the parent's.
    #[test]
    fn the_brief_keeps_the_pacing_rule_and_not_the_subagents_layer() {
        let mut p = preamble();
        p.push(Segment::new(
            SegmentKind::Pacing,
            "pacing",
            "<pacing>\nPace.\n</pacing>",
        ));
        p.push(Segment::new(
            SegmentKind::Subagents,
            "subagents",
            "<subagents>\nReuse.\n</subagents>",
        ));
        let text = compose(&p, &[]).unwrap();
        assert!(text.contains("<pacing>\nPace."), "{text}");
        assert!(!text.contains("<subagents>"), "{text}");
    }

    /// The hook prepends the brief to the task and hands the whole input
    /// back; without a brief on disk, or on a task already briefed, it
    /// has no opinion. Run against fixed gauge readings — none, and a
    /// low window — never this machine's live usage, which refused the
    /// call whenever the five-hour window stood above the stop line
    /// (backlog 227).
    #[test]
    fn the_hook_prepends_the_brief_once() {
        let now = chrono::Utc::now().timestamp_millis();
        prepends_the_brief_once(None);
        prepends_the_brief_once(Some(super::WindowReading {
            five_hour_pct: 20,
            resets_at: Some(now / 1000 + 3600),
            sampled_at_ms: now,
        }));
    }

    fn prepends_the_brief_once(gauge: Option<super::WindowReading>) {
        let decide = |dir: &std::path::Path, stdin: &str| super::decide_with(dir, stdin, gauge);
        let dir = scratch();
        assert_eq!(decide(&dir, STDIN), HookReply::pass());
        let brief = compose(&preamble(), &[]).unwrap();
        write(&dir, &brief).unwrap();
        let reply = decide(&dir, STDIN);
        assert_eq!(reply.decision(), "allow");
        let updated = reply.updated_input().unwrap();
        let prompt = updated["prompt"].as_str().unwrap();
        assert!(prompt.starts_with(BRIEF_OPEN), "{prompt}");
        assert!(
            // The estimate's sentence is the hook's, not the helper's (707).
            prompt.ends_with("\n\nReply with the code word if your task text states one."),
            "{prompt}"
        );
        // The rest of the input rides along untouched.
        assert_eq!(updated["subagent_type"], "general-purpose");
        assert_eq!(updated["model"], "haiku");
        assert_eq!(updated["run_in_background"], false);
        // A second pass over the briefed task adds nothing.
        let again = STDIN.replace(
            r#""prompt":"Estimated context: 20k; user asked for haiku. Reply with the code word if your task text states one.""#,
            &format!(r#""prompt":{}"#, Value::String(prompt.to_string())),
        );
        assert_eq!(decide(&dir, &again), HookReply::pass());
        // Torn input and a call with no string prompt: no opinion.
        assert_eq!(decide(&dir, "{not json"), HookReply::pass());
        let no_prompt = STDIN.replace(r#""prompt":"Estimated"#, r#""task":"Estimated"#);
        assert_eq!(decide(&dir, &no_prompt), HookReply::pass());
        // The documented reply shape, key for key.
        let json = serde_json::to_string(&reply).unwrap();
        assert!(json.contains(r#""permissionDecision":"allow""#), "{json}");
        assert!(json.contains(r#""updatedInput":{"#), "{json}");
        // Writing the same brief again leaves the file as it is; a new one
        // replaces it.
        write(&dir, &brief).unwrap();
        write(&dir, "other").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join(BRIEF_FILE)).unwrap(),
            "other"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A checkpoint spawn (backlog 104, pass 3): with the chat's fork
    /// command line and a resolved checkpoint on disk, the hook runs the
    /// fork — a fake CLI here, echoing its argv and printing a `result`
    /// line — and answers `deny` with the report as the reason; the task
    /// reaches the fork as written (no brief: it has the context), after
    /// the chat's own arguments, with the uuid last. Before either file
    /// exists, or while the uuid is unresolved, the spawn goes through as
    /// a fresh helper, briefed like any other.
    #[cfg(unix)]
    #[test]
    fn a_gemini_spawn_runs_on_antigravity_and_is_never_let_through_as_claude() {
        // Item 1216: a cross-engine spawn is answered by the hook — the
        // helper's report as the deny reason, with the cost line last; the
        // fake `agy` stands in for the real one (AGY_BINARY, read by no
        // other test).
        let dir = scratch();
        write(&dir, &compose(&preamble(), &[]).unwrap()).unwrap();
        let stdin = STDIN.replace(
            r#""subagent_type":"general-purpose""#,
            r#""subagent_type":"gemini""#,
        );
        let fake = dir.join("fake-agy.sh");
        std::fs::write(
            &fake,
            format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", dir.join("agy-args.txt").display())
                + "echo '{\"event\":\"init\",\"init\":{\"model\":\"gemini-4-hydrogen-low\"}}'\n\
             echo '{\"event\":\"result\",\"result\":{\"status\":\"SUCCESS\",\"response\":\"Code word: PLUM\",\"usage\":{\"input_tokens\":100,\"output_tokens\":5,\"cache_read_tokens\":0}}}'\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        // No roster on this chat (no fork spec, no fork env): refused.
        // (Skipped where the test itself runs under a fork-mode CLI.)
        if std::env::var("CLAUDE_CODE_FORK_SUBAGENT").as_deref() != Ok("1") {
            let off = super::decide_with(&dir, &stdin, None);
            assert_eq!(off.decision(), "deny");
            assert!(
                off.hook_specific_output
                    .as_ref()
                    .and_then(|o| o.permission_decision_reason.clone())
                    .unwrap()
                    .contains("fork helpers switched off")
            );
        }
        // The roster is on: the chat's command line names `--agents`.
        super::super::fork::write_fork_spec(
            &dir,
            &super::super::fork::ForkSpec {
                binary: "claude".into(),
                workspace: dir.clone(),
                argv: vec!["-p".into(), String::new(), "--agents".into(), "{}".into()],
                env: vec![],
                env_remove: vec![],
            },
        )
        .unwrap();
        // SAFETY: AGY_BINARY is read by no other test.
        unsafe { std::env::set_var(crate::gemini::status::BINARY_ENV, &fake) };
        let reply = super::decide_with(&dir, &stdin, None);
        unsafe { std::env::remove_var(crate::gemini::status::BINARY_ENV) };
        assert_eq!(reply.decision(), "deny");
        let reason = reply
            .hook_specific_output
            .as_ref()
            .and_then(|o| o.permission_decision_reason.clone())
            .unwrap();
        assert!(
            reason.starts_with("Gemini (gemini-4-hydrogen-low) helper done (Nightloom)"),
            "{reason}"
        );
        assert!(reason.contains("Code word: PLUM"), "{reason}");
        assert!(
            reason
                .lines()
                .last()
                .unwrap()
                .starts_with("[cost: his Google (Antigravity) quota"),
            "{reason}"
        );
        // The helper got the brief and the read-only line, in plan mode.
        let args = std::fs::read_to_string(dir.join("agy-args.txt")).unwrap();
        assert!(args.contains(BRIEF_OPEN), "{args}");
        assert!(args.contains("read-only helper"));
        assert!(args.contains("--mode\nplan"));
    }

    #[cfg(unix)]
    #[test]
    #[cfg(unix)]
    fn a_checkpoint_spawn_runs_the_fork_and_denies_with_its_report() {
        use super::super::fork::{self, Checkpoint, CheckpointSetBy, ForkSpec};
        let dir = scratch();
        write(&dir, &compose(&preamble(), &[]).unwrap()).unwrap();
        let stdin = STDIN.replace(
            r#""subagent_type":"general-purpose""#,
            r#""subagent_type":"checkpoint""#,
        );
        // No fork spec yet: a fresh helper, briefed.
        let reply = super::decide_with(&dir, &stdin, None);
        assert_eq!(reply.decision(), "allow");
        assert!(
            reply.updated_input().unwrap()["prompt"]
                .as_str()
                .unwrap()
                .starts_with(BRIEF_OPEN)
        );
        let fake = dir.join("fake-claude.sh");
        let args_file = dir.join("args.txt");
        std::fs::write(
            &fake,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$FORK_ARGS\"\n\
             echo '{\"type\":\"result\",\"result\":\"Code word A: APPLE\",\"session_id\":\"fork-9\",\"num_turns\":1,\"is_error\":false,\"usage\":{\"cache_read_input_tokens\":35034,\"cache_creation_input_tokens\":231}}'\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        fork::write_fork_spec(
            &dir,
            &ForkSpec {
                binary: fake.to_string_lossy().into_owned(),
                workspace: dir.clone(),
                argv: vec![
                    "-p".into(),
                    String::new(),
                    "--resume".into(),
                    "sess-1".into(),
                    "--fork-session".into(),
                ],
                env: vec![("FORK_ARGS".into(), args_file.to_string_lossy().into_owned())],
                env_remove: vec![],
            },
        )
        .unwrap();
        // A checkpoint whose uuid is not resolved yet: still a fresh helper.
        let mut cp = Checkpoint {
            index: 1,
            uuid: None,
            resolved_in: None,
            set_by: CheckpointSetBy::Auto,
            at_ms: 1,
        };
        fork::write_checkpoint(&dir, &cp).unwrap();
        assert_eq!(super::decide_with(&dir, &stdin, None).decision(), "allow");
        assert!(!args_file.exists(), "no fork ran");
        // Resolved: the fork runs and its report is the call's result.
        cp.uuid = Some("s2".into());
        cp.resolved_in = Some("sess-1".into());
        fork::write_checkpoint(&dir, &cp).unwrap();
        let reply = super::decide_with(&dir, &stdin, None);
        assert_eq!(reply.decision(), "deny");
        let reason = reply
            .hook_specific_output
            .as_ref()
            .and_then(|o| o.permission_decision_reason.clone())
            .unwrap();
        assert!(reason.starts_with(fork::REPORT_LEAD), "{reason}");
        assert!(reason.ends_with("Code word A: APPLE"), "{reason}");
        assert!(
            reason.contains("cache read 35034 / written 231"),
            "{reason}"
        );
        let args = std::fs::read_to_string(&args_file).unwrap();
        assert_eq!(
            args.lines().collect::<Vec<_>>(),
            [
                "-p",
                "Estimated context: 20k; user asked for haiku. Reply with the code word if your task text states one.",
                "--resume",
                "sess-1",
                "--fork-session",
                "--resume-session-at",
                "s2"
            ]
        );
        // The stream is kept under the chat's directory.
        assert_eq!(
            std::fs::read_dir(dir.join(fork::FORKS_DIR))
                .unwrap()
                .count(),
            2,
            "the stream and the stderr file"
        );
        // A fork subagent (`fork`) or a general-purpose one is not this
        // path: briefed and allowed as before.
        let plain = STDIN.replace(
            r#""subagent_type":"general-purpose""#,
            r#""subagent_type":"fork""#,
        );
        assert_eq!(super::decide_with(&dir, &plain, None).decision(), "allow");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 1244: a spawn the hook answers itself (checkpoint fork, cross-engine
    /// helper) gives its budget reservation back; one that falls through to
    /// a fresh helper keeps it.
    #[cfg(unix)]
    #[test]
    fn a_hook_answered_spawn_leaves_no_reservation_behind() {
        use super::super::fork::{self, Checkpoint, CheckpointSetBy, ForkSpec};
        let dir = scratch();
        write(&dir, &compose(&preamble(), &[]).unwrap()).unwrap();
        super::write_turn_budget(
            &dir,
            &super::TurnBudget {
                started_at_ms: 1,
                ..Default::default()
            },
        );
        let held = |d: &std::path::Path| super::read_turn_budget(d).unwrap().reserved.len();
        // A cross-engine type in a chat with no roster: refused in a sentence.
        let cross = STDIN.replace(
            r#""subagent_type":"general-purpose""#,
            r#""subagent_type":"chatgpt""#,
        );
        let reply = super::decide_with(&dir, &cross, None);
        assert_eq!(reply.decision(), "deny");
        assert_eq!(held(&dir), 0, "cross-engine spawn left a reservation");
        // A checkpoint spawn with no fork spec is a fresh helper: it holds.
        let stdin = STDIN.replace(
            r#""subagent_type":"general-purpose""#,
            r#""subagent_type":"checkpoint""#,
        );
        assert_eq!(super::decide_with(&dir, &stdin, None).decision(), "allow");
        assert_eq!(held(&dir), 1, "a fresh helper keeps its reservation");
        // A resolved checkpoint: the fork runs, denies with its report, and
        // adds nothing to what is held.
        let fake = dir.join("fake-claude.sh");
        std::fs::write(
            &fake,
            "#!/bin/sh\necho '{\"type\":\"result\",\"result\":\"ok\",\"session_id\":\"f\",\"num_turns\":1,\"is_error\":false,\"usage\":{}}'\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        fork::write_fork_spec(
            &dir,
            &ForkSpec {
                binary: fake.to_string_lossy().into_owned(),
                workspace: dir.clone(),
                argv: vec!["-p".into(), String::new(), "--resume".into(), "s".into()],
                env: vec![],
                env_remove: vec![],
            },
        )
        .unwrap();
        fork::write_checkpoint(
            &dir,
            &Checkpoint {
                index: 1,
                uuid: Some("s2".into()),
                resolved_in: Some("s".into()),
                set_by: CheckpointSetBy::Auto,
                at_ms: 1,
            },
        )
        .unwrap();
        assert_eq!(super::decide_with(&dir, &stdin, None).decision(), "deny");
        assert_eq!(held(&dir), 1, "checkpoint fork left a reservation");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The registration: the matcher names both spellings of the tool,
    /// the command is quoted word by word.
    #[test]
    fn the_hook_entry_is_quoted_and_matches_both_names() {
        let entry = hook_entry(
            &[
                "/Applications/Night loom.app/Contents/MacOS/nightloom-desktop".into(),
                "--subagent-hook".into(),
            ],
            Path::new("/tmp/ask/chat-1"),
        );
        assert_eq!(entry["matcher"], BRIEF_MATCHER);
        assert_eq!(
            entry["hooks"][0]["command"],
            "'/Applications/Night loom.app/Contents/MacOS/nightloom-desktop' '--subagent-hook' '/tmp/ask/chat-1'"
        );
        assert_eq!(entry["hooks"][0]["type"], "command");
        // ~~`Agent|Task`~~ — every tool since pass 2 of backlog 165; the
        // spawn branch is chosen by the call's name instead.
        assert_eq!(json!(BRIEF_MATCHER), ".*");
        assert!(is_spawn("Agent") && is_spawn("Task") && !is_spawn("Read"));
    }

    // The per-message budget (nightshift backlog 165, pass 2, 2026-09-22).

    fn reading(pct: u8, at_ms: i64) -> Option<super::WindowReading> {
        Some(super::WindowReading {
            five_hour_pct: pct,
            // An hour ahead: a reading whose window has reset is no reading.
            resets_at: Some(chrono::Utc::now().timestamp() + 3600),
            sampled_at_ms: at_ms,
        })
    }

    /// The verdict, pure: the stop line refuses everything; the budget
    /// refuses once latest − start reaches it; no start (nothing on hand
    /// when the turn began) and no reading judge nothing.
    #[test]
    fn the_budget_verdict_stops_at_the_line_and_at_the_message_share() {
        let l = super::SubagentLimits::default();
        let b = super::start_turn_budget(None, &l, reading(21, 1), 1_000, super::TurnPhase::Turn);
        assert_eq!(
            (b.start_pct, b.budget_pct, b.stop_at, b.phase.as_str()),
            (Some(21), 35, 85, "turn")
        );
        assert_eq!(super::budget_verdict(&b, None), Ok(()));
        assert_eq!(super::budget_verdict(&b, reading(55, 2)), Ok(()));
        let spent = super::budget_verdict(&b, reading(56, 2)).unwrap_err();
        assert!(
            spent.contains("spent 35%")
                && spent.contains("from 21% to 56%")
                && spent.contains("do not retry"),
            "{spent}"
        );
        let line = super::budget_verdict(&b, reading(85, 2)).unwrap_err();
        assert!(
            line.contains("stop line is 85%") && line.contains("It resets at "),
            "{line}"
        );
        // A budget of zero is no budget; the stop line still holds.
        let none = super::start_turn_budget(
            None,
            &super::SubagentLimits { budget_pct: 0, ..l },
            reading(21, 1),
            1_000,
            super::TurnPhase::Turn,
        );
        assert_eq!(super::budget_verdict(&none, reading(84, 2)), Ok(()));
        // No reading on hand at the start: nothing to judge until one is pinned.
        let blind = super::start_turn_budget(None, &l, None, 1_000, super::TurnPhase::Turn);
        assert_eq!(blind.start_pct, None);
        assert_eq!(super::budget_verdict(&blind, reading(99 - 15, 2)), Ok(()));
    }

    /// The chair continues the seats' ledger (its start is the message's
    /// start, before the seats spent), an ordinary turn after a stale one
    /// does not, and a fresh `seats` start is never a continuation.
    #[test]
    fn a_chair_continues_its_seats_ledger_and_nothing_else_does() {
        let l = super::SubagentLimits::default();
        let seats =
            super::start_turn_budget(None, &l, reading(20, 1), 1_000, super::TurnPhase::Seats);
        assert_eq!(seats.phase, "seats");
        let done = super::TurnBudget {
            phase: "seats-done".into(),
            latest_pct: Some(30),
            ..seats.clone()
        };
        let chair = super::start_turn_budget(
            Some(done.clone()),
            &l,
            reading(30, 2),
            5_000,
            super::TurnPhase::Chair(1_000),
        );
        assert_eq!(
            (chair.phase.as_str(), chair.start_pct, chair.started_at_ms),
            ("turn", Some(20), 1_000)
        );
        let stale = super::start_turn_budget(
            Some(done.clone()),
            &l,
            reading(30, 2),
            1_000 + 11 * 60 * 1000,
            super::TurnPhase::Chair(1_000),
        );
        assert_eq!((stale.phase.as_str(), stale.start_pct), ("turn", Some(30)));
        let again = super::start_turn_budget(
            Some(done.clone()),
            &l,
            reading(30, 2),
            5_000,
            super::TurnPhase::Seats,
        );
        assert_eq!((again.phase.as_str(), again.start_pct), ("seats", Some(30)));
        let plain = super::start_turn_budget(
            Some(chair),
            &l,
            reading(31, 3),
            9_000,
            super::TurnPhase::Turn,
        );
        assert_eq!((plain.start_pct, plain.started_at_ms), (Some(31), 9_000));
        // A chair armed for another council's seats does not continue these.
        let other = super::start_turn_budget(
            Some(done.clone()),
            &l,
            reading(30, 2),
            5_000,
            super::TurnPhase::Chair(777),
        );
        assert_eq!((other.start_pct, other.started_at_ms), (Some(30), 5_000));
    }

    /// Backlog 187: the seats ran and spent, the chair never did (a Stop,
    /// an error); an ordinary message a minute later starts its own ledger
    /// at 0 % spent — through the files, as the turns write them.
    #[test]
    fn seats_whose_chair_never_ran_leave_nothing_on_the_next_message() {
        let dir = std::env::temp_dir().join(format!(
            "nightloom-187-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let l = super::SubagentLimits::default();
        // The seats' ledger, as `run_seats` leaves it: started at 20 %,
        // the seats spent 10, then `finish_seats`.
        let seats = super::TurnBudget {
            latest_pct: Some(30),
            calls: 12,
            ..super::start_turn_budget(None, &l, reading(20, 1), 1_000, super::TurnPhase::Seats)
        };
        super::write_turn_budget(&dir, &seats);
        super::finish_seats(&dir);
        assert_eq!(super::seats_ledger(&dir), Some(1_000));
        // No chair: the next message is an ordinary turn.
        let have = super::read_turn_budget(&dir);
        let next =
            super::start_turn_budget(have, &l, reading(30, 2), 61_000, super::TurnPhase::Turn);
        assert_eq!(next.spent_pct(), Some(0));
        assert_eq!(
            (next.phase.as_str(), next.started_at_ms, next.calls),
            ("turn", 61_000, 0)
        );
        // And through `begin_turn` itself: the seats' ledger is replaced.
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        let b = super::read_turn_budget(&dir).unwrap();
        assert_ne!(b.started_at_ms, 1_000);
        assert_eq!((b.phase.as_str(), b.calls), ("turn", 0));
        assert_eq!(super::seats_ledger(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Through the hook: a `Read` (not a spawn) is allowed under budget,
    /// refused past it with the ledger recording the refusal, and a start
    /// no reading was on hand for is pinned by the first reading. The
    /// ledger's latest never goes backwards under a slower hook.
    #[test]
    fn every_tool_call_is_judged_by_the_budget_and_the_ledger_keeps_the_latest() {
        let dir = limits_dir("budget");
        let now = chrono::Utc::now().timestamp_millis();
        let l = super::SubagentLimits::default();
        super::write_limits(&dir, &l).unwrap();
        super::write_usage(&dir, 40, Some(now / 1000 + 3600), now);
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        let read = r#"{"tool_name":"Read","tool_input":{"file_path":"/x"}}"#;
        assert_eq!(super::decide_with(&dir, read, None).decision(), "pass");
        let b = super::read_turn_budget(&dir).unwrap();
        assert_eq!(
            (b.start_pct, b.latest_pct, b.calls, b.spent_pct()),
            (Some(40), Some(40), 1, Some(0))
        );
        // The gauge, fresher, says 60: twenty spent of thirty-five, allowed.
        assert_eq!(
            super::decide_with(&dir, read, reading(60, now + 1)).decision(),
            "pass"
        );
        assert_eq!(super::read_turn_budget(&dir).unwrap().spent_pct(), Some(20));
        // An older reading a slower hook brings in does not move it back.
        assert_eq!(
            super::decide_with(&dir, read, reading(50, now - 5)).decision(),
            "pass"
        );
        assert_eq!(super::read_turn_budget(&dir).unwrap().latest_pct, Some(60));
        // 75: thirty-five spent — refused, and a spawn is refused the same.
        let r = super::decide_with(&dir, read, reading(75, now + 2));
        assert_eq!(r.decision(), "deny");
        assert!(r.reason().is_some_and(|s| s.contains("spent 35%")));
        let b = super::read_turn_budget(&dir).unwrap();
        assert!(
            b.stopped
                .as_deref()
                .is_some_and(|s| s.contains("spent 35%"))
        );
        assert_eq!(
            super::decide_with(&dir, CALL, reading(75, now + 3)).decision(),
            "deny"
        );
        // A new turn starts over from the reading on hand (the wire file's 40).
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        let b = super::read_turn_budget(&dir).unwrap();
        assert_eq!(
            (b.start_pct, b.stopped.is_none(), b.calls),
            (Some(40), true, 0)
        );
        assert_eq!(
            super::decide_with(&dir, read, reading(74, now + 4)).decision(),
            "pass"
        );
        // No reading on hand at the start: the first hook reading pins it.
        let _ = std::fs::remove_file(dir.join(super::USAGE_FILE));
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        // (This machine's own gauge may supply one; either way the ledger exists.)
        assert!(
            super::read_turn_budget(&dir).unwrap().start_pct.is_none()
                || super::gauge_on_hand().is_some()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The override when he is present (nightshift backlog 189, 2026-09-22;
    // pass 2, backlog 192).

    fn ov(turn: i64, decision: &str, expires_at_ms: i64) -> super::BudgetOverride {
        super::BudgetOverride {
            turn,
            decision: decision.into(),
            at_ms: 0,
            expires_at_ms,
            text: None,
        }
    }

    /// The pure check: *Stop* and *Wrap* name their message — another
    /// turn's, an expired one or a word it does not know is nothing; a
    /// *Continue* is the chat's, whatever turn it named, while it holds.
    /// No answer holds only a present chat's own call; the 35 % share
    /// still binds under the override; a *Wrap* is carried once by the
    /// chat's own call, refuses a subagent's, and lets later calls on.
    #[test]
    fn the_override_lets_this_turn_through_and_nothing_else() {
        use super::Answer;
        use super::CallVerdict::*;
        let l = super::SubagentLimits::default();
        let b = super::start_turn_budget(None, &l, reading(60, 1), 1_000, super::TurnPhase::Turn);
        let now = 5_000;
        let of = |o: super::BudgetOverride, ok: bool| super::override_for(&b, Some(&o), ok, now);
        assert_eq!(
            of(ov(1_000, "continue", now + 1), true),
            Some(Answer::Continue)
        );
        // Backlog 192: another turn's Continue is still the chat's …
        assert_eq!(
            of(ov(999, "continue", now + 1), true),
            Some(Answer::Continue)
        );
        // … until he has been away (`continue_holds` said no).
        assert_eq!(of(ov(1_000, "continue", now + 1), false), None);
        assert_eq!(of(ov(1_000, "yes", now + 1), true), None);
        assert_eq!(of(ov(1_000, "stop", now + 1), true), Some(Answer::Stop));
        assert_eq!(of(ov(999, "stop", now + 1), true), None, "another turn");
        assert_eq!(of(ov(1_000, "stop", now), true), None, "expired");
        assert_eq!(
            of(ov(1_000, "wrap", now + 1), false),
            Some(Answer::Wrap(super::WRAP_UP_DEFAULT.into()))
        );
        assert_eq!(super::override_for(&b, None, true, now), None);
        let go = Some(&Answer::Continue);
        // 90 %: past the line, 30 spent of 35 — Continue lets it through.
        assert_eq!(
            super::call_verdict(&b, reading(90, 2), go, false, false),
            Allow { overridden: true }
        );
        // The same from a subagent: the parent's chat is overridden.
        assert_eq!(
            super::call_verdict(&b, reading(90, 2), go, false, true),
            Allow { overridden: true }
        );
        // Stop, or nothing and nobody there: refused as before.
        for (o, present) in [(Some(&Answer::Stop), true), (None, false)] {
            let v = super::call_verdict(&b, reading(90, 2), o, present, false);
            assert!(
                matches!(&v, Deny(r) if r.contains("stop line is 85%")),
                "{v:?}"
            );
        }
        // Nothing yet and he is there: held — but a subagent's call is refused.
        assert_eq!(
            super::call_verdict(&b, reading(90, 2), None, true, false),
            Hold
        );
        // (Since item 538 a subagent past the line is not refused at once:
        // its next calls run with the wrap-up beside them, then are refused.)
        assert!(matches!(
            super::call_verdict(&b, reading(90, 2), None, true, true),
            Wrapping(_)
        ));
        let mut used = b.clone();
        used.wrap_calls
            .insert(String::new(), super::super::budget::WRAP_CALLS);
        assert!(matches!(
            super::call_verdict(&used, reading(90, 2), None, true, true),
            Deny(r) if r.contains("90%")
        ));
        // Under the line nothing changes: no hold, no override needed.
        assert_eq!(
            super::call_verdict(&b, reading(80, 2), None, true, false),
            Allow { overridden: false }
        );
        // The message's 35 % still binds under the override: 95 − 60.
        let v = super::call_verdict(&b, reading(95, 2), go, true, false);
        assert!(matches!(&v, Deny(r) if r.contains("spent 35%")), "{v:?}");
        // Wrap up, at any window: carried by the chat's own call …
        let wrap = Answer::Wrap("write HANDOFF.md".into());
        for r in [reading(50, 2), reading(90, 2), None] {
            let v = super::call_verdict(&b, r, Some(&wrap), true, false);
            assert!(
                matches!(&v, WrapUp(t) if t.contains("Wrap up") && t.ends_with("write HANDOFF.md")),
                "{v:?}"
            );
        }
        // … a subagent's call is told to wrap up, and runs (item 538; it was
        // refused, which lost what it had not written down) — its first
        // WRAP_CALLS calls, then refused as before …
        assert!(matches!(
            super::call_verdict(&b, reading(90, 2), Some(&wrap), true, true),
            Wrapping(r) if r.contains("wrapping up") && r.contains("Wrap up")
        ));
        assert!(matches!(
            super::call_verdict(&used, reading(90, 2), Some(&wrap), true, true),
            Deny(r) if r.contains("wrapping up")
        ));
        // … and once carried, the chat's calls go on past the line to write it.
        let mut carried = b.clone();
        carried.wrap_at_ms = Some(4_000);
        assert_eq!(
            super::call_verdict(&carried, reading(90, 2), Some(&wrap), false, false),
            Allow { overridden: true }
        );
    }

    /// Presence (backlog 192): the Mac's input within 10 minutes, or — as
    /// before — seen in a focused window within 20 s, or his message within
    /// 5 minutes; nothing readable and nothing on file is absent.
    #[test]
    fn presence_is_the_macs_activity_or_a_recent_look_or_message() {
        let now = 1_000_000_000;
        let p = |seen: Option<i64>, input: Option<i64>| {
            Some(super::Presence {
                seen_at_ms: seen,
                input_at_ms: input,
            })
        };
        let away = super::AWAY_MS;
        assert!(!super::is_present(None, None, now));
        // The Mac alone decides it, with nothing from the window.
        assert!(super::is_present(None, Some(away - 1), now));
        assert!(!super::is_present(None, Some(away), now));
        // The window's inputs still count when the Mac says away.
        assert!(super::is_present(
            p(Some(now - 20_000), None),
            Some(away),
            now
        ));
        assert!(!super::is_present(
            p(Some(now - 20_001), None),
            Some(away),
            now
        ));
        assert!(super::is_present(
            p(Some(now - 60_000), Some(now - 300_000)),
            None,
            now
        ));
        assert!(!super::is_present(
            p(Some(now - 60_000), Some(now - 300_001)),
            None,
            now
        ));
    }

    /// `HIDIdleTime` out of `ioreg`'s text, nanoseconds to milliseconds.
    #[test]
    fn the_macs_idle_time_is_read_from_ioreg() {
        let text = "+-o IOHIDSystem  <class IOHIDSystem>\n  |   \"HIDIdleTime\" = 2148615587208\n";
        assert_eq!(super::parse_hid_idle(text), Some(2_148_615));
        assert_eq!(super::parse_hid_idle("nothing here"), None);
    }

    /// A *Continue* lasts while he stays (backlog 192): an observation
    /// finding him away 10 minutes ends it, and so does a gap of 10 minutes
    /// nobody observed (the Mac asleep, the app closed); an away stretch
    /// before the click does not; an unreadable idle time never vouches.
    #[test]
    fn a_continue_lasts_until_he_has_been_away_ten_minutes() {
        let away = super::AWAY_MS;
        let click = 100 * away;
        let hold = |a: super::Activity, idle: Option<i64>, now: i64| {
            super::continue_holds(click, Some(a), idle, now)
        };
        // Watched every minute, active: holds for hours.
        let mut a = super::observe(None, Some(1_000), click - 60_000);
        for m in 1..=180 {
            a = super::observe(Some(a), Some(30_000), click + m * 60_000);
        }
        assert!(hold(a, Some(30_000), click + 180 * 60_000));
        // He walks away: the watcher's next look past 10 minutes ends it,
        // and his return does not bring it back.
        let t = click + 200 * 60_000;
        let gone = super::observe(Some(a), Some(away), t);
        assert!(!hold(gone, Some(away), t));
        let back = super::observe(Some(gone), Some(2_000), t + 60_000);
        assert!(!hold(back, Some(2_000), t + 60_000));
        // A gap nobody observed (asleep): away, even if he is at the keys now.
        let woke = super::observe(Some(a), Some(1_000), click + 181 * 60_000 + away);
        assert!(!hold(woke, Some(1_000), click + 181 * 60_000 + away));
        // Away before the click is not away after it.
        let before = super::observe(None, Some(away), click - 60_000);
        let after = super::observe(Some(before), Some(1_000), click + 30_000);
        assert!(hold(after, Some(1_000), click + 30_000));
        // Unreadable idle: not vouched for.
        assert!(!hold(after, None, click + 30_000));
        let blind = super::observe(Some(after), None, click + 60_000);
        assert!(!hold(blind, Some(1_000), click + 90_000));
        // The backstop.
        assert!(!super::continue_holds(
            click,
            None,
            Some(0),
            click + super::CONTINUE_TTL_MS
        ));
    }

    /// The suite's senses: the Mac's idle time from a cell the test sets,
    /// the activity record in the test's own directory.
    fn senses<'a>(idle: &'a dyn Fn() -> Option<i64>, dir: &std::path::Path) -> super::Senses<'a> {
        super::Senses {
            idle_ms: idle,
            activity: Some(dir.join(super::ACTIVITY_FILE)),
        }
    }

    /// Wait (bounded) for the ledger to show a held call, then answer it.
    fn answer_when_held(
        dir: PathBuf,
        decision: &'static str,
        text: Option<String>,
    ) -> std::thread::JoinHandle<bool> {
        std::thread::spawn(move || {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(5));
                if super::read_turn_budget(&dir).is_some_and(|b| b.pending_since_ms.is_some()) {
                    let at = chrono::Utc::now().timestamp_millis();
                    super::write_answer(&dir, decision, text, at).unwrap();
                    return true;
                }
            }
            false
        })
    }

    /// Through the hook, past the line at 90 %: unattended it is refused
    /// without a hold; present, the call is held and the ledger says so;
    /// his Continue lets it (and a spawn) through and is recorded; since
    /// backlog 192 it carries to the chat's next message while he stays,
    /// and ends when he has been away; another chat's directory never sees
    /// it; Stop refuses a held call. Pass 2 (backlog 192) made it robust:
    /// ~~the unattended call must return in under 300 ms~~ (it missed that
    /// under a loaded machine, 2026-09-23) — "not held" is now read from
    /// the ledger, never from a clock; the held-and-clicked call waits up
    /// to 20 s for its click rather than racing a 400 ms hold.
    #[test]
    fn a_held_call_goes_on_by_his_click_for_this_message_only() {
        let dir = limits_dir("override");
        let other = limits_dir("override-other");
        let now = chrono::Utc::now().timestamp_millis();
        let l = super::SubagentLimits::default();
        for d in [&dir, &other] {
            super::write_limits(d, &l).unwrap();
            super::write_usage(d, 70, Some(now / 1000 + 3600), now);
            super::begin_turn(d, &l, super::TurnPhase::Turn);
        }
        let idle_ms = std::sync::atomic::AtomicI64::new(-1);
        let idle = || match idle_ms.load(std::sync::atomic::Ordering::SeqCst) {
            -1 => None,
            v => Some(v),
        };
        let s = senses(&idle, &dir);
        let s_other = senses(&idle, &other);
        let read = r#"{"tool_name":"Read","tool_input":{"file_path":"/x"}}"#;
        let hold_for = |d: &std::path::Path, stdin: &str, at: i64, ms: i64, s: &super::Senses| {
            super::decide_holding(d, stdin, reading(90, at), None, ms, 5, s)
        };
        // Nobody there (the Mac unread, nothing from the window): refused,
        // and never held — the ledger shows no hold was taken.
        assert_eq!(hold_for(&dir, read, now + 1, 60_000, &s).decision(), "deny");
        let b = super::read_turn_budget(&dir).unwrap();
        assert!(b.holds.is_empty() && b.pending_since_ms.is_none(), "{b:?}");
        // The Mac idle 10 minutes: away, refused the same way.
        idle_ms.store(super::AWAY_MS, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(hold_for(&dir, read, now + 2, 60_000, &s).decision(), "deny");
        assert!(super::read_turn_budget(&dir).unwrap().holds.is_empty());
        // He is at the Mac, and says nothing: held for the hold, then refused,
        // and the hold leaves the ledger.
        idle_ms.store(5_000, std::sync::atomic::Ordering::SeqCst);
        // Timed on the clock the hold keeps — the wall clock in whole ms
        // (backlog 232): ~~a monotonic `Instant`~~ read 99.990 ms of a
        // 100 ms hold whose two ends were truncated to the ms.
        let t = chrono::Utc::now().timestamp_millis();
        assert_eq!(hold_for(&dir, read, now + 3, 100, &s).decision(), "deny");
        let held = chrono::Utc::now().timestamp_millis() - t;
        assert!(held >= 100, "held {held} ms, not the whole hold");
        let b = super::read_turn_budget(&dir).unwrap();
        assert!(b.pending_since_ms.is_none() && b.holds.is_empty(), "{b:?}");
        // Held, and he clicks Continue while it waits: it goes on.
        let clicker = answer_when_held(dir.clone(), "continue", None);
        assert_eq!(hold_for(&dir, read, now + 4, 20_000, &s).decision(), "pass");
        assert!(
            clicker.join().unwrap(),
            "the ledger showed the call pending"
        );
        let b = super::read_turn_budget(&dir).unwrap();
        assert!(b.override_at_ms.is_some() && b.pending_since_ms.is_none());
        // The rest of this message goes through without asking — a spawn too.
        assert_eq!(hold_for(&dir, read, now + 5, 60_000, &s).decision(), "pass");
        assert_ne!(hold_for(&dir, CALL, now + 6, 60_000, &s).decision(), "deny");
        // Another chat's calls: its own directory, no override — refused
        // (away there, so at once).
        idle_ms.store(-1, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            hold_for(&other, read, now + 7, 60_000, &s_other).decision(),
            "deny"
        );
        // The next message of this chat, him still at the Mac: the chat's
        // Continue carries (backlog 192), and the ledger records it.
        idle_ms.store(5_000, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(2));
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        assert_eq!(hold_for(&dir, read, now + 8, 60_000, &s).decision(), "pass");
        assert!(
            super::read_turn_budget(&dir)
                .unwrap()
                .override_at_ms
                .is_some()
        );
        // He is away 10 minutes: the Continue has ended, and the next call is
        // refused (nobody there to ask) — and stays ended when he is back:
        // that call is held again for a new answer.
        idle_ms.store(super::AWAY_MS, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(hold_for(&dir, read, now + 9, 60_000, &s).decision(), "deny");
        idle_ms.store(1_000, std::sync::atomic::Ordering::SeqCst);
        let t = chrono::Utc::now().timestamp_millis();
        assert_eq!(hold_for(&dir, read, now + 10, 100, &s).decision(), "deny");
        let held = chrono::Utc::now().timestamp_millis() - t;
        assert!(held >= 100, "held {held} ms, not passed");
        // Stop here, with him there: refused at once, recorded.
        super::write_override(&dir, false, chrono::Utc::now().timestamp_millis()).unwrap();
        assert_eq!(
            hold_for(&dir, read, now + 11, 60_000, &s).decision(),
            "deny"
        );
        assert!(super::read_turn_budget(&dir).unwrap().stopped.is_some());
        // The registration gives the hook longer than a hold.
        let entry = super::hook_entry(&["x".into()], &dir);
        assert!(entry["hooks"][0]["timeout"].as_i64().unwrap() * 1000 > super::HOLD_MS);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    /// *Wrap up* (backlog 192) on a held call: the call is refused with his
    /// instruction, the model's next calls run (past the line) so it can
    /// write the hand-off, a spawn is refused, a subagent is told to wrap
    /// up and then stopped (538); from the meter with nothing held, the
    /// next call carries it.
    #[test]
    fn wrap_up_is_carried_once_then_the_hand_off_may_be_written() {
        let dir = limits_dir("wrap");
        let now = chrono::Utc::now().timestamp_millis();
        let l = super::SubagentLimits::default();
        super::write_limits(&dir, &l).unwrap();
        super::write_usage(&dir, 70, Some(now / 1000 + 3600), now);
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        let idle = || Some(1_000);
        let s = senses(&idle, &dir);
        let read = r#"{"tool_name":"Read","tool_input":{"file_path":"/x"}}"#;
        let write = r#"{"tool_name":"Write","tool_input":{"file_path":"/p/HANDOFF.md"}}"#;
        let sub = r#"{"tool_name":"Read","tool_input":{},"agent_id":"a1"}"#;
        let go = |stdin: &str, at: i64| {
            super::decide_holding(&dir, stdin, reading(90, at), None, 20_000, 5, &s)
        };
        let clicker = answer_when_held(dir.clone(), "wrap", Some("write HANDOFF.md now".into()));
        let r = go(read, now + 1);
        assert!(clicker.join().unwrap());
        assert_eq!(r.decision(), "deny");
        let words = serde_json::to_string(&r).unwrap();
        assert!(
            words.contains("Wrap up") && words.contains("write HANDOFF.md now"),
            "{words}"
        );
        let b = super::read_turn_budget(&dir).unwrap();
        assert!(b.wrap_at_ms.is_some() && b.pending_since_ms.is_none() && b.holds.is_empty());
        assert_eq!(go(write, now + 2).decision(), "pass");
        assert_eq!(go(CALL, now + 3).decision(), "deny");
        // A subagent (item 538): its next calls run with the wrap-up beside
        // them so it can save its work — it was refused at once — and past
        // WRAP_CALLS of them it is refused as before.
        for n in 0..super::super::budget::WRAP_CALLS {
            let r = go(sub, now + 4);
            assert_ne!(r.decision(), "deny", "call {n}");
            assert!(
                r.additional_context()
                    .is_some_and(|c| c.contains("Swaraag pressed Wrap up")),
                "{r:?}"
            );
        }
        let r = go(sub, now + 4);
        assert_eq!(r.decision(), "deny");
        assert!(r.reason().is_some_and(|c| c.contains("wrapping up")));
        // The next message: the wrap named the last one; nothing carries.
        std::thread::sleep(std::time::Duration::from_millis(2));
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        let b = super::read_turn_budget(&dir).unwrap();
        assert!(b.wrap_at_ms.is_none());
        // From the meter, under the line and nothing held: the next call
        // carries it, the one after runs.
        super::write_answer(&dir, "wrap", None, chrono::Utc::now().timestamp_millis()).unwrap();
        let under = |stdin: &str, at: i64| {
            super::decide_holding(&dir, stdin, reading(50, at), None, 20_000, 5, &s)
        };
        let r = under(read, now + 5);
        assert_eq!(r.decision(), "deny");
        assert!(serde_json::to_string(&r).unwrap().contains("HANDOFF.md"));
        assert_eq!(under(write, now + 6).decision(), "pass");
        assert!(super::write_answer(&dir, "maybe", None, 0).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two calls held at once (review finding 6): the card stays until the
    /// last one ends; a torn ledger mid-hold is waited through, not read as
    /// permission (finding 1).
    #[test]
    fn parallel_holds_keep_the_card_and_a_torn_ledger_never_lets_a_call_through() {
        let dir = limits_dir("holds");
        let now = chrono::Utc::now().timestamp_millis();
        let l = super::SubagentLimits::default();
        super::write_limits(&dir, &l).unwrap();
        super::write_usage(&dir, 70, Some(now / 1000 + 3600), now);
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        let read = r#"{"tool_name":"Read","tool_input":{"file_path":"/x"}}"#;
        let spawn_hold = |at: i64, ms: i64| {
            let d = dir.clone();
            std::thread::spawn(move || {
                let idle = || Some(1_000);
                let s = senses(&idle, &d);
                super::decide_holding(&d, read, reading(90, at), None, ms, 5, &s)
                    .decision()
                    .to_string()
            })
        };
        let holds = || super::read_turn_budget(&dir).map_or(0, |b| b.holds.len());
        let wait_for = |n: usize| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while holds() != n && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            holds() == n
        };
        // The long hold first, and only once the ledger shows it, the short.
        let long = spawn_hold(now + 1, 60_000);
        assert!(wait_for(1));
        let short = spawn_hold(now + 2, 100);
        assert_eq!(short.join().unwrap(), "deny");
        // The short hold has ended; the long one still waits: the card stays.
        let b = super::read_turn_budget(&dir).unwrap();
        assert!(b.pending_since_ms.is_some() && b.holds.len() == 1, "{b:?}");
        // A torn ledger under the hold: empty for a moment, as a writer's
        // truncate leaves it, with the long hook polling every 5 ms.
        {
            use std::io::Write as _;
            let path = dir.join(super::TURN_BUDGET_FILE);
            let good = std::fs::read(&path).unwrap();
            std::fs::write(&path, b"").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(50));
            let mut f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            f.write_all(&good).unwrap();
        }
        // Still held (a torn read let nothing through); Stop ends it.
        assert!(!long.is_finished(), "a torn ledger ended the hold");
        super::write_override(&dir, false, chrono::Utc::now().timestamp_millis()).unwrap();
        assert_eq!(long.join().unwrap(), "deny");
        let b = super::read_turn_budget(&dir).unwrap();
        assert!(b.pending_since_ms.is_none() && b.holds.is_empty(), "{b:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The subagents' model (blocker 280; 257): `choose` leaves the spawn
    /// alone; `sonnet` sets the call's `model` unless the parent asked for
    /// haiku.
    #[test]
    fn the_sonnet_switch_sets_the_spawns_model_and_haiku_is_left_cheaper() {
        use super::{SpawnModel, SubagentModel};
        let opus = Some("opus");
        assert_eq!(
            SubagentModel::Choose.for_spawn(None, opus),
            SpawnModel::Leave
        );
        assert_eq!(
            SubagentModel::Choose.for_spawn(Some("sonnet"), opus),
            SpawnModel::Leave
        );
        assert_eq!(
            SubagentModel::Sonnet.for_spawn(None, opus),
            SpawnModel::Set("sonnet")
        );
        assert_eq!(
            SubagentModel::Sonnet.for_spawn(Some("opus"), opus),
            SpawnModel::Set("sonnet")
        );
        assert_eq!(
            SubagentModel::Sonnet.for_spawn(Some("haiku"), opus),
            SpawnModel::Leave
        );
        assert_eq!(
            SubagentModel::Sonnet.for_spawn(Some("sonnet"), opus),
            SpawnModel::Leave
        );
        let dir = limits_dir("model");
        super::write_limits(
            &dir,
            &super::SubagentLimits {
                model: super::SubagentModel::Sonnet,
                ..Default::default()
            },
        )
        .unwrap();
        let r = super::decide_with(
            &dir,
            r#"{"tool_name":"Agent","tool_input":{"prompt":"Estimated context: 100k\ngo","model":"opus"}}"#,
            None,
        );
        assert_eq!(r.decision(), "allow");
        let out = r
            .hook_specific_output
            .as_ref()
            .and_then(|o| o.updated_input.clone())
            .unwrap();
        assert_eq!(out["model"], "sonnet");
        assert!(out["prompt"].as_str().unwrap().starts_with(BRIEF_OPEN));
        // With the brief already on the prompt, the model alone changes the input.
        let r = super::decide_with(
            &dir,
            r#"{"tool_name":"Agent","tool_input":{"prompt":"<nightloom-subagent-brief>x</nightloom-subagent-brief>\n\nEstimated context: 100k\ngo"}}"#,
            None,
        );
        assert_eq!(r.decision(), "allow");
        let out = r
            .hook_specific_output
            .as_ref()
            .and_then(|o| o.updated_input.clone())
            .unwrap();
        assert_eq!(out["model"], "sonnet");
        assert!(out["prompt"].as_str().unwrap().starts_with(BRIEF_OPEN));
        assert_eq!(
            out["prompt"].as_str().unwrap().matches(BRIEF_OPEN).count(),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 257 (blocker 584): `same` puts the chat's model on every spawn,
    /// whatever the parent named — Stuart 9's scans named `sonnet` under
    /// an Opus chat; a stored `chat` (the old default) reads as `choose`
    /// (blocker 585).
    #[test]
    fn same_puts_the_chats_model_on_every_spawn_and_old_chat_reads_as_choose() {
        use super::{SpawnModel, SubagentModel};
        let opus = Some("opus");
        assert_eq!(
            SubagentModel::Same.for_spawn(Some("sonnet"), opus),
            SpawnModel::Set("opus")
        );
        assert_eq!(
            SubagentModel::Same.for_spawn(None, opus),
            SpawnModel::Set("opus")
        );
        assert_eq!(
            SubagentModel::Same.for_spawn(Some("opus"), opus),
            SpawnModel::Leave
        );
        assert_eq!(
            SubagentModel::Same.for_spawn(Some("haiku"), None),
            SpawnModel::Clear
        );
        assert_eq!(SubagentModel::Same.for_spawn(None, None), SpawnModel::Leave);
        assert_eq!(super::agent_alias("claude-opus-5-5"), Some("opus"));
        assert_eq!(super::agent_alias("fable"), Some("fable"));
        assert_eq!(
            super::agent_alias("claude-haiku-4-5-20251001"),
            Some("haiku")
        );
        assert_eq!(super::agent_alias("gpt-5"), None);
        let old: super::SubagentLimits = serde_json::from_str(r#"{"model":"chat"}"#).unwrap();
        assert_eq!(old.model, SubagentModel::Choose);

        let dir = limits_dir("same");
        let same = super::SubagentLimits {
            model: SubagentModel::Same,
            ..Default::default()
        };
        super::write_limits(&dir, &same).unwrap();
        super::write_chat_model(&dir, Some("claude-opus-5-5"));
        let call = r#"{"tool_name":"Agent","tool_input":{"prompt":"<nightloom-subagent-brief>x</nightloom-subagent-brief>\n\nEstimated context: 100k\ngo","model":"sonnet"}}"#;
        let r = super::decide_with(&dir, call, None);
        assert_eq!(r.decision(), "allow");
        let out = r
            .hook_specific_output
            .as_ref()
            .and_then(|o| o.updated_input.clone())
            .unwrap();
        assert_eq!(out["model"], "opus");
        // No model written: the parent's pick is dropped, so it inherits.
        super::write_chat_model(&dir, None);
        let r = super::decide_with(&dir, call, None);
        let out = r
            .hook_specific_output
            .as_ref()
            .and_then(|o| o.updated_input.clone())
            .unwrap();
        assert!(out.get("model").is_none(), "{out}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The family of limits (nightshift backlog 165).
    fn limits_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nightloom-165-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        super::write(
            &dir,
            "<nightloom-subagent-brief>x</nightloom-subagent-brief>",
        )
        .unwrap();
        dir
    }
    const CALL: &str =
        r#"{"tool_name":"Agent","tool_input":{"prompt":"Estimated context: 100k\ngo"}}"#;

    #[test]
    fn limits_round_trip_and_a_partial_file_keeps_the_defaults() {
        let dir = limits_dir("rt");
        let l = super::SubagentLimits {
            per_turn: 4,
            stop_at: 95,
            ..Default::default()
        };
        super::write_limits(&dir, &l).unwrap();
        assert_eq!(super::read_limits(&dir), l);
        std::fs::write(dir.join(super::LIMITS_FILE), r#"{"per_day": 5}"#).unwrap();
        let back = super::read_limits(&dir);
        assert_eq!(back.per_day, 5);
        assert_eq!(back.per_turn, super::SPAWN_CAP);
        // 4 at once since pass 2 (blocker 279, his answer); 35 % a message
        // (278); ~~the chat's own model (280)~~ the main agent chooses by
        // his rule (257, blocker 584).
        assert_eq!(back.concurrent, 4);
        assert_eq!(back.depth, 3);
        assert_eq!(back.budget_pct, 35);
        assert_eq!(back.model, super::SubagentModel::Choose);
        let json = serde_json::to_string(&super::SubagentLimits::default()).unwrap();
        assert!(json.contains(r#""model":"choose""#), "{json}");
        assert_eq!(
            super::read_limits(Path::new("/nonexistent/x")),
            super::SubagentLimits::default()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_clis_own_limits_go_out_as_environment() {
        let l = super::SubagentLimits {
            concurrent: 4,
            depth: 2,
            ..Default::default()
        };
        assert_eq!(
            l.env(),
            vec![
                ("CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS", "4".to_string()),
                ("CLAUDE_CODE_MAX_SUBAGENT_SPAWN_DEPTH", "2".to_string()),
            ]
        );
    }

    #[test]
    fn a_switched_off_limit_does_not_apply_at_all() {
        // Backlog 253: each switch makes its limit inert; the number he set
        // is kept for when he switches it back on.
        let off = super::LimitsOff {
            per_turn: true,
            concurrent: true,
            depth: true,
            per_day: true,
            slow: true,
            stop_at: true,
            budget_pct: true,
            nested: true,
        };
        let l = super::SubagentLimits {
            per_day: 5,
            off,
            ..Default::default()
        };
        // Blocker 610: truly unlimited, not the CLI's own 20 and 3.
        assert_eq!(
            l.env(),
            vec![
                (
                    "CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS",
                    "1000000".to_string()
                ),
                (
                    "CLAUDE_CODE_MAX_SUBAGENT_SPAWN_DEPTH",
                    "1000000".to_string()
                ),
            ]
        );
        assert_eq!(l.effective().env(), l.env(), "idempotent");
        let r = |pct| {
            Some(super::WindowReading {
                five_hour_pct: pct,
                resets_at: None,
                sampled_at_ms: 1,
            })
        };
        let e = l.effective();
        assert_eq!(super::window_verdict(&e, r(100)), Ok(usize::MAX));
        assert_eq!(e.per_day, 0);
        assert_eq!(e.budget_pct, 0);
        assert_eq!(e.effective(), e, "idempotent");
        // The numbers survive in the setting itself.
        assert_eq!(
            (l.per_turn, l.per_day, l.stop_at),
            (super::SPAWN_CAP, 5, 85)
        );
        // The hook reads the file: it sees the inert values.
        let dir = limits_dir("off");
        super::write_limits(&dir, &l).unwrap();
        let back = super::read_limits(&dir);
        assert_eq!(super::window_verdict(&back, r(99)), Ok(usize::MAX));
        assert_eq!(back.per_day, 0);
        let _ = std::fs::remove_dir_all(&dir);
        // A switched-off stop line is not shown as a line.
        let b = super::start_turn_budget(None, &l, r(40), 1, super::TurnPhase::Turn);
        let line = super::usage_line(Some(&b), r(40), None, None).unwrap();
        assert!(!line.contains("stop line"), "{line}");
        assert!(line.contains("no per-message budget"), "{line}");
        // One switch alone leaves the others acting.
        let only_slow = super::SubagentLimits {
            off: super::LimitsOff {
                slow: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let e = only_slow.effective();
        assert_eq!(super::window_verdict(&e, r(80)), Ok(super::SPAWN_CAP));
        assert!(
            super::window_verdict(&e, r(90)).is_err(),
            "stop still at 85"
        );
        assert_eq!(only_slow.env().len(), 2);
    }

    #[test]
    fn a_limits_file_from_before_the_switches_reads_all_on() {
        let dir = limits_dir("pre253");
        std::fs::write(
            dir.join(super::LIMITS_FILE),
            r#"{"per_turn": 3, "off": {"depth": true}}"#,
        )
        .unwrap();
        let back = super::read_limits(&dir);
        assert!(back.off.depth && !back.off.per_turn);
        std::fs::write(dir.join(super::LIMITS_FILE), r#"{"per_turn": 3}"#).unwrap();
        assert_eq!(super::read_limits(&dir).off, super::LimitsOff::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_window_slows_then_stops_with_the_reset_time_in_the_reason() {
        let l = super::SubagentLimits::default();
        let r = |pct| {
            Some(super::WindowReading {
                five_hour_pct: pct,
                resets_at: Some(1789714200),
                sampled_at_ms: 1,
            })
        };
        assert_eq!(super::window_verdict(&l, None), Ok(6));
        assert_eq!(super::window_verdict(&l, r(69)), Ok(6));
        // His numbers (blocker 271): to 4 at 70, stop at 85.
        assert_eq!(super::window_verdict(&l, r(70)), Ok(4));
        assert_eq!(super::window_verdict(&l, r(84)), Ok(4));
        let stop = super::window_verdict(&l, r(85)).unwrap_err();
        assert!(
            stop.contains("85%") && stop.contains("It resets at ") && stop.contains("do not retry")
        );
        let none = super::window_verdict(
            &l,
            Some(super::WindowReading {
                five_hour_pct: 95,
                resets_at: None,
                sampled_at_ms: 1,
            }),
        )
        .unwrap_err();
        assert!(none.contains("when the window resets"));
        // The fresher reading wins, whichever side it came from.
        let wire = super::WindowReading {
            five_hour_pct: 10,
            resets_at: None,
            sampled_at_ms: 5,
        };
        let gauge = super::WindowReading {
            five_hour_pct: 80,
            resets_at: None,
            sampled_at_ms: 9,
        };
        assert_eq!(super::freshest(Some(wire), Some(gauge)), Some(gauge));
        assert_eq!(super::freshest(Some(wire), None), Some(wire));
        assert_eq!(super::freshest(None, None), None);
        // A reading whose window has reset, or one older than a window, is no reading.
        let now = 10_000_000_000i64;
        let past = super::WindowReading {
            five_hour_pct: 92,
            resets_at: Some(now / 1000 - 1),
            sampled_at_ms: now - 1,
        };
        assert_eq!(super::current(Some(past), now), None);
        let old = super::WindowReading {
            five_hour_pct: 92,
            resets_at: None,
            sampled_at_ms: now - 6 * 3600 * 1000,
        };
        assert_eq!(super::current(Some(old), now), None);
        let fresh = super::WindowReading {
            five_hour_pct: 92,
            resets_at: None,
            sampled_at_ms: now - 1000,
        };
        assert_eq!(super::current(Some(fresh), now), Some(fresh));
        // Item 955: ten minutes, not a window, for a decision.
        let half_hour = super::WindowReading {
            sampled_at_ms: now - 30 * 60 * 1000,
            ..fresh
        };
        assert_eq!(super::current(Some(half_hour), now), None);
        assert_eq!(super::shown(Some(half_hour), now), Some(half_hour));
        let nine = super::WindowReading {
            sampled_at_ms: now - 9 * 60 * 1000,
            ..fresh
        };
        assert_eq!(super::current(Some(nine), now), Some(nine));
    }

    /// Item 955: a 30-minute-old 79% is refreshed before the stop decision
    /// — waiting on a run under way — and the fresh 86% stops the spawn;
    /// it is never passed on the old figure. A fresh reading, a fresh wire
    /// reading, and his message (nothing decided) read once.
    #[test]
    fn a_stale_reading_is_refreshed_before_the_stop_decision_not_passed() {
        use crate::plan_usage::{MaxAge, PlanUsage};
        use std::cell::RefCell;
        let now = chrono::Utc::now().timestamp_millis();
        let at = |pct: u8, age_min: i64| PlanUsage {
            five_hour: Some(pct),
            seven_day: Some(90),
            sampled_at_ms: Some(now - age_min * 60_000),
            age_seconds: Some((age_min * 60) as f64),
            stale: age_min > 20,
            source: "cli-cache".into(),
            ..PlanUsage::default()
        };
        let asked: RefCell<Vec<MaxAge>> = RefCell::new(Vec::new());
        let reader = |old: PlanUsage, fresh: PlanUsage| {
            let asked = &asked;
            move |m: MaxAge| {
                asked.borrow_mut().push(m);
                if matches!(m, MaxAge::Wait(_)) {
                    fresh.clone()
                } else {
                    old.clone()
                }
            }
        };
        let ten = MaxAge::Wait(std::time::Duration::from_secs(600));
        let two = MaxAge::Within(std::time::Duration::from_secs(120));
        // A call: the 79% from 30 minutes ago (the shared refresh found a
        // run under way) is not stood on; the wait brings 86%.
        let read = reader(at(79, 30), at(86, 0));
        let u = super::decide_usage(super::UsageSource::Refresh, None, false, now, &read);
        assert_eq!(u.five_hour, Some(86));
        assert_eq!(*asked.borrow(), vec![two, ten]);
        let limits = super::SubagentLimits {
            stop_at: 85,
            ..super::SubagentLimits::default()
        };
        assert!(super::window_verdict(&limits, super::reading_of(u)).is_err());
        // Without the refresh the old figure would have passed.
        assert!(super::window_verdict(&limits, super::reading_of(at(79, 30))).is_ok());
        // A resumed call (no `/usage` for a young reading) still refreshes
        // a 30-minute-old one.
        asked.borrow_mut().clear();
        let u = super::decide_usage(super::UsageSource::NoRefresh, None, false, now, &read);
        assert_eq!(u.five_hour, Some(86));
        assert_eq!(*asked.borrow(), vec![MaxAge::OnHand, ten]);
        // A reading 3 minutes old stands; so does a fresh wire reading.
        asked.borrow_mut().clear();
        let read = reader(at(79, 3), at(86, 0));
        let u = super::decide_usage(super::UsageSource::Refresh, None, false, now, &read);
        assert_eq!(u.five_hour, Some(79));
        assert_eq!(*asked.borrow(), vec![two]);
        asked.borrow_mut().clear();
        let read = reader(at(79, 30), at(86, 0));
        let wire = Some(super::WindowReading {
            five_hour_pct: 80,
            resets_at: None,
            sampled_at_ms: now - 30_000,
        });
        super::decide_usage(super::UsageSource::Files, wire, false, now, &read);
        assert_eq!(*asked.borrow(), vec![MaxAge::OnHand]);
        // His message decides nothing: no wait on it.
        asked.borrow_mut().clear();
        let u = super::decide_usage(super::UsageSource::NoRefresh, None, true, now, &read);
        assert_eq!(u.five_hour, Some(79));
        assert_eq!(*asked.borrow(), vec![MaxAge::OnHand]);
    }

    /// Item 955: the line says how old its figure is.
    #[test]
    fn the_usage_line_says_how_old_its_reading_is() {
        let now = 10_000_000_000i64;
        let r = |age_ms: i64| {
            Some(super::WindowReading {
                five_hour_pct: 52,
                resets_at: None,
                sampled_at_ms: now - age_ms,
            })
        };
        let line = || super::usage_line(None, r(0), Some(74), None);
        assert_eq!(
            super::usage_line_aged(line(), r(2 * 60_000 + 5_000), now).as_deref(),
            Some("Usage (2 min ago): 5-hour 52% · week 74%")
        );
        assert_eq!(
            super::usage_line_aged(line(), r(20_000), now).as_deref(),
            Some("Usage (<1 min ago): 5-hour 52% · week 74%")
        );
        assert_eq!(
            super::usage_line_aged(line(), r(65 * 60_000), now).as_deref(),
            Some("Usage (1 h 5 min ago): 5-hour 52% · week 74%")
        );
        assert_eq!(super::age_words(2 * 3_600_000), "2 h ago");
        // No reading, or one with no sample time: the line as it is.
        assert_eq!(
            super::usage_line_aged(Some("Usage: week 74%".into()), None, now).as_deref(),
            Some("Usage: week 74%")
        );
        assert_eq!(
            super::usage_line_aged(line(), r(now), now).as_deref(),
            Some("Usage: 5-hour 52% · week 74%")
        );
        assert_eq!(super::usage_line_aged(None, r(0), now), None);
    }

    #[test]
    fn at_a_simulated_92_percent_window_the_spawn_is_refused_and_at_75_the_turn_holds_four() {
        let dir = limits_dir("window");
        let now = chrono::Utc::now().timestamp_millis();
        super::write_usage(&dir, 92, Some(now / 1000 + 3600), now);
        let r = super::decide_with(&dir, CALL, None);
        assert_eq!(r.decision(), "deny");
        assert!(
            r.reason()
                .is_some_and(|s| s.contains("92%") && s.contains("It resets at "))
        );
        // The gauge, fresher, says 75: the cap is four (blocker 271, his
        // number), and the fifth is refused in those words.
        let gauge = Some(super::WindowReading {
            five_hour_pct: 75,
            resets_at: None,
            sampled_at_ms: now + 1,
        });
        for _ in 0..4 {
            assert_eq!(super::decide_with(&dir, CALL, gauge).decision(), "allow");
        }
        let third = super::decide_with(&dir, CALL, gauge);
        assert_eq!(third.decision(), "deny");
        assert!(
            third
                .reason()
                .is_some_and(|s| s.contains("75%") && s.contains("lowered"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_chats_daily_count_runs_across_turns_and_restarts_with_the_date() {
        let dir = limits_dir("day");
        super::write_limits(
            &dir,
            &super::SubagentLimits {
                per_day: 3,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(super::decide_with(&dir, CALL, None).decision(), "allow");
        assert_eq!(super::decide_with(&dir, CALL, None).decision(), "allow");
        super::reset_spawns(&dir); // a new turn: the day's count stands
        assert_eq!(super::decide_with(&dir, CALL, None).decision(), "allow");
        let r = super::decide_with(&dir, CALL, None);
        assert_eq!(r.decision(), "deny");
        assert!(r.reason().is_some_and(|s| s.contains("in this chat today")));
        // Another date in the file: the count restarts.
        std::fs::write(dir.join(super::DAY_SPAWNS_FILE), "2000-01-01 3").unwrap();
        super::reset_spawns(&dir);
        assert_eq!(super::decide_with(&dir, CALL, None).decision(), "allow");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- the usage line (nightshift backlog 249) ----

    fn ledger(start: u8, latest: u8, budget: u8) -> super::TurnBudget {
        super::TurnBudget {
            budget_pct: budget,
            stop_at: 85,
            start_pct: Some(start),
            latest_pct: Some(latest),
            ..Default::default()
        }
    }

    /// When the line fires: every spawn; each process's first call of the
    /// message; each new 5-point band of this message's spend, once per
    /// process; every call past half the budget. Not otherwise.
    #[test]
    fn the_usage_line_fires_at_spawns_first_calls_new_bands_and_past_half() {
        let mut b = ledger(40, 42, 35);
        assert_eq!(super::usage_due(&b, "", false), Some(0));
        b.usage_shown.insert("".into(), 0);
        assert_eq!(super::usage_due(&b, "", false), None);
        assert_eq!(super::usage_due(&b, "", true), Some(0));
        assert_eq!(super::usage_due(&b, "a1", false), Some(0));
        b.usage_shown.insert("a1".into(), 0);
        assert_eq!(super::usage_due(&b, "a1", false), None);
        // 47: seven spent, band 1 — each process sees it once.
        b.latest_pct = Some(47);
        assert_eq!(super::usage_due(&b, "", false), Some(1));
        b.usage_shown.insert("".into(), 1);
        assert_eq!(super::usage_due(&b, "", false), None);
        assert_eq!(super::usage_due(&b, "a1", false), Some(1));
        // 58: eighteen of thirty-five — past half, so every call.
        b.latest_pct = Some(58);
        b.usage_shown.insert("".into(), 3);
        assert_eq!(super::usage_due(&b, "", false), Some(3));
        assert_eq!(super::usage_due(&b, "", false), Some(3));
        // No per-message budget: bands only, never "past half".
        let mut z = ledger(40, 58, 0);
        z.usage_shown.insert("".into(), 3);
        assert_eq!(super::usage_due(&z, "", false), None);
    }

    #[test]
    fn the_usage_line_says_what_is_known_and_nothing_else() {
        let r = reading(52, 0);
        assert_eq!(
            super::usage_line(Some(&ledger(40, 52, 35)), r, Some(74), Some(180_400)).as_deref(),
            Some(
                "Usage: this message 12% of its 35% budget · 5-hour 52% (stop line 85%) · week 74% · context 180k"
            )
        );
        assert_eq!(
            super::usage_line(Some(&ledger(40, 52, 0)), r, None, None).as_deref(),
            Some("Usage: this message 12% (no per-message budget) · 5-hour 52% (stop line 85%)")
        );
        // No start pinned: no message part; no ledger: no stop line.
        let mut unpinned = ledger(40, 52, 35);
        unpinned.start_pct = None;
        assert_eq!(
            super::usage_line(Some(&unpinned), r, None, Some(400)).as_deref(),
            Some("Usage: 5-hour 52% (stop line 85%) · context <1k")
        );
        assert_eq!(
            super::usage_line(None, None, Some(74), None).as_deref(),
            Some("Usage: week 74%")
        );
        assert_eq!(super::usage_line(None, None, None, None), None);
        assert_eq!(super::with_week("Stop.".into(), None), "Stop.");
        assert!(super::with_week("Stop.".into(), Some(74)).contains("weekly figure is 74%"));
    }

    /// The context size from the CLI's session files: the last assistant
    /// message's whole input, the main thread's sidechain lines skipped, a
    /// subagent's from its own file under `subagents/`.
    #[test]
    fn the_context_size_is_read_from_the_last_assistant_message_of_the_callers_file() {
        let dir = scratch();
        let main = dir.join("s1.jsonl");
        let line = |side: bool, i: u64, r: u64, w: u64| {
            serde_json::json!({"type":"assistant","isSidechain":side,"message":{"usage":{
                "input_tokens":i,"cache_read_input_tokens":r,"cache_creation_input_tokens":w}}})
            .to_string()
        };
        std::fs::write(
            &main,
            [
                line(false, 10, 1000, 200),
                line(false, 10, 20_000, 1_800),
                line(true, 1, 1, 1),
                r#"{"type":"user","message":{}}"#.to_string(),
            ]
            .join("\n"),
        )
        .unwrap();
        assert_eq!(super::context_tokens(&main, None), Some(21_810));
        let sub = dir.join("s1").join("subagents");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("agent-a9.jsonl"), line(true, 10, 0, 11_300)).unwrap();
        assert_eq!(super::context_tokens(&main, Some("a9")), Some(11_310));
        assert_eq!(super::context_tokens(&main, Some("nope")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Backlog 293 addition: a launch lists the chat's earlier subagents
    /// from their files — newest first, at most eight, the asker skipped —
    /// with context, minutes since, cache lifetime, warm or cold, and
    /// "past retirement" over 300k.
    #[test]
    fn a_launch_lists_the_chats_earlier_subagents_newest_first() {
        let dir = scratch();
        let main = dir.join("s1.jsonl");
        std::fs::write(&main, "").unwrap();
        let sub = dir.join("s1").join("subagents");
        std::fs::create_dir_all(&sub).unwrap();
        let usage = |r: u64| {
            serde_json::json!({"type":"assistant","isSidechain":true,"message":{"usage":{
                "input_tokens":0,"cache_read_input_tokens":r,"cache_creation_input_tokens":0}}})
            .to_string()
        };
        let base = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000);
        let base_ms = 1_800_000_000_000i64;
        let put = |id: &str, ctx: u64, mins_ago: u64, meta: Option<&str>| {
            let f = sub.join(format!("agent-{id}.jsonl"));
            std::fs::write(&f, usage(ctx)).unwrap();
            let t = base - std::time::Duration::from_secs(mins_ago * 60);
            std::fs::File::options()
                .write(true)
                .open(&f)
                .unwrap()
                .set_modified(t)
                .unwrap();
            if let Some(m) = meta {
                std::fs::write(sub.join(format!("agent-{id}.meta.json")), m).unwrap();
            }
        };
        put(
            "a1",
            84_000,
            12,
            Some(r#"{"agentType":"reusable","description":"Survey the hold code"}"#),
        );
        put(
            "a2",
            320_000,
            2,
            Some(r#"{"agentType":"general-purpose","description":"Scan logs"}"#),
        );
        put("a3", 500, 30, None);
        let agents = super::earlier_agents(&main, None);
        assert_eq!(
            agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["a2", "a1", "a3"]
        );
        let text = super::earlier_agents_lines(&agents, base_ms).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 4, "{text}");
        assert!(lines[0].contains("newest first"), "{text}");
        assert_eq!(
            lines[1],
            "- a2 (Scan logs): context 320k · last ran 2 min ago · 5 min cache, warm · past retirement (over 300k)"
        );
        assert_eq!(
            lines[2],
            "- a1 (Survey the hold code): context 84k · last ran 12 min ago · 1 h cache, warm"
        );
        assert_eq!(
            lines[3],
            "- a3: context <1k · last ran 30 min ago · 5 min cache, cold"
        );
        // Item 693: beside a message or a wake only while one could be
        // continued — a1 is warm and under 300k (a2 is past retirement).
        assert!(agents[1].continuable(base_ms) && !agents[0].continuable(base_ms));
        assert_eq!(
            super::continuable_agents_lines(&main, base_ms).as_deref(),
            Some(text.as_str())
        );
        assert_eq!(
            super::continuable_agents_lines(&main, base_ms + 2 * 3_600_000),
            None
        );
        // The asker is not its own peer; none at all says nothing.
        assert!(
            super::earlier_agents(&main, Some("a2"))
                .iter()
                .all(|a| a.id != "a2")
        );
        assert_eq!(super::earlier_agents_lines(&[], base_ms), None);
        assert!(super::earlier_agents(&dir.join("none.jsonl"), None).is_empty());
        // At most eight.
        for i in 0..10 {
            put(&format!("b{i}"), 1_000, 40 + i, None);
        }
        assert_eq!(super::earlier_agents(&main, None).len(), super::EARLIER_CAP);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Through the hook: the line rides an allowed call as
    /// `additionalContext` with no decision, reaches a subagent's first call,
    /// and a refusal carries the weekly figure instead.
    #[test]
    fn the_hook_carries_the_usage_line_as_additional_context() {
        let dir = limits_dir("usage-line");
        let now = chrono::Utc::now().timestamp_millis();
        let l = super::SubagentLimits::default();
        super::write_limits(&dir, &l).unwrap();
        super::write_usage(&dir, 40, Some(now / 1000 + 3600), now);
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        let t = dir.join("sess.jsonl");
        std::fs::write(
            &t,
            serde_json::json!({"type":"assistant","message":{"usage":{
                "input_tokens":5,"cache_read_input_tokens":90_000,"cache_creation_input_tokens":5_000}}})
            .to_string(),
        )
        .unwrap();
        let read = serde_json::json!({"tool_name":"Read","tool_input":{"file_path":"/x"},
            "transcript_path": t})
        .to_string();
        // The message's first call: the line, band 0.
        let r = super::decide_with_week(&dir, &read, reading(42, now + 1), Some(74));
        assert_eq!(r.decision(), "pass");
        assert!(
            r.additional_context()
                .is_some_and(|c| c.starts_with("Usage (<1 min ago): this message 2%"))
        );
        // Band 0 again: nothing to say.
        let r = super::decide_with_week(&dir, &read, reading(43, now + 1), Some(74));
        assert_eq!(r.additional_context(), None);
        // 47: a new band — the line, and no decision beside it.
        let r = super::decide_with_week(&dir, &read, reading(47, now + 2), Some(74));
        assert_eq!(r.decision(), "pass");
        assert_eq!(
            r.additional_context(),
            Some(
                "Usage (<1 min ago): this message 7% of its 35% budget · 5-hour 47% (stop line 85%) · week 74% · context 95k"
            )
        );
        let wire = serde_json::to_value(&r).unwrap();
        assert!(
            wire["hookSpecificOutput"]
                .get("permissionDecision")
                .is_none(),
            "{wire}"
        );
        assert_eq!(wire["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        // Same band again: silent.
        let r = super::decide_with_week(&dir, &read, reading(48, now + 3), Some(74));
        assert_eq!(r.additional_context(), None);
        // A subagent's first call: its own line, without a context it has no file for.
        let child = serde_json::json!({"tool_name":"Read","tool_input":{"file_path":"/x"},
            "transcript_path": t, "agent_id":"a1", "agent_type":"general-purpose"})
        .to_string();
        let r = super::decide_with_week(&dir, &child, reading(48, now + 4), Some(74));
        assert_eq!(
            r.additional_context(),
            Some(
                "Usage (<1 min ago): this message 8% of its 35% budget · 5-hour 48% (stop line 85%) · week 74%"
            )
        );
        // A spawn: allowed with the brief-less input untouched, and the line.
        let r = super::decide_with_week(&dir, CALL, reading(48, now + 5), Some(74));
        assert!(
            r.additional_context()
                .is_some_and(|c| c.starts_with("Usage (<1 min ago): this message 8%"))
        );
        // Backlog 293 addition: a spawn in a chat with an earlier subagent
        // lists it under the line; a plain call does not.
        let sub = dir.join("sess").join("subagents");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(
            sub.join("agent-e1.jsonl"),
            serde_json::json!({"type":"assistant","message":{"usage":{
                "input_tokens":0,"cache_read_input_tokens":42_000,"cache_creation_input_tokens":0}}})
            .to_string(),
        )
        .unwrap();
        let mut spawn: serde_json::Value = serde_json::from_str(CALL).unwrap();
        spawn["transcript_path"] = serde_json::json!(t);
        let r = super::decide_with_week(&dir, &spawn.to_string(), reading(48, now + 5), Some(74));
        let c = r.additional_context().unwrap_or_default().to_string();
        assert!(c.starts_with("Usage (<1 min ago): this message 8%"), "{c}");
        assert!(
            c.contains("\n- e1: context 42k · last ran 0 min ago · 5 min cache, warm"),
            "{c}"
        );
        let r = super::decide_with_week(&dir, &read, reading(51, now + 5), Some(74));
        assert!(!r.additional_context().unwrap_or_default().contains("e1"));
        // Past the budget: refused, the weekly figure in the reason, no context.
        let r = super::decide_with_week(&dir, &read, reading(75, now + 6), Some(74));
        assert_eq!(r.decision(), "deny");
        assert!(
            r.reason()
                .is_some_and(|s| s.contains("spent 35%") && s.contains("weekly figure is 74%"))
        );
        assert_eq!(r.additional_context(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Nightshift 561: a user message brings its own usage line before the
    /// model answers (the `UserPromptSubmit` hook's `additionalContext`), and
    /// that showing is the message's first, so its first tool call does not
    /// repeat it; a band crossed later still shows. The next message's line
    /// carries the new figure, not the old one.
    #[test]
    fn a_new_message_brings_a_fresh_usage_line_before_any_tool_call() {
        let dir = limits_dir("usage-prompt");
        let now = chrono::Utc::now().timestamp_millis();
        let l = super::SubagentLimits::default();
        super::write_limits(&dir, &l).unwrap();
        super::write_usage(&dir, 40, Some(now / 1000 + 3600), now);
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        let t = dir.join("sess.jsonl");
        std::fs::write(
            &t,
            serde_json::json!({"type":"assistant","message":{"usage":{
                "input_tokens":5,"cache_read_input_tokens":90_000,"cache_creation_input_tokens":5_000}}})
            .to_string(),
        )
        .unwrap();
        let prompt = serde_json::json!({"session_id":"s1","hook_event_name":"UserPromptSubmit",
            "prompt":"how is the window?","transcript_path": t})
        .to_string();
        let r = super::decide_with_week(&dir, &prompt, reading(42, now + 1), Some(74));
        assert_eq!(
            r.additional_context(),
            Some(
                "Usage (<1 min ago): this message 2% of its 35% budget · 5-hour 42% (stop line 85%) · week 74% · context 95k"
            )
        );
        let wire = serde_json::to_value(&r).unwrap();
        assert_eq!(
            wire["hookSpecificOutput"]["hookEventName"],
            "UserPromptSubmit"
        );
        assert!(
            wire["hookSpecificOutput"]
                .get("permissionDecision")
                .is_none(),
            "{wire}"
        );
        let b = super::read_turn_budget(&dir).unwrap();
        assert_eq!(b.calls, 0, "a message is not a call");
        assert_eq!(b.usage_shown.get("s1"), Some(&0));
        // The message's first tool call, same band: no repeat.
        let read = serde_json::json!({"session_id":"s1","hook_event_name":"PreToolUse",
            "tool_name":"Read","tool_input":{"file_path":"/x"},"transcript_path": t})
        .to_string();
        let r = super::decide_with_week(&dir, &read, reading(43, now + 2), Some(74));
        assert_eq!(r.decision(), "pass");
        assert_eq!(r.additional_context(), None);
        // A band crossed: the line again, on the call.
        let r = super::decide_with_week(&dir, &read, reading(47, now + 3), Some(74));
        assert!(
            r.additional_context()
                .is_some_and(|c| c.starts_with("Usage (<1 min ago): this message 7%")),
            "{:?}",
            r.additional_context()
        );
        // The next message, hours on: its own figure before any call.
        super::write_usage(&dir, 78, Some(now / 1000 + 3600), now + 4);
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        let r = super::decide_with_week(&dir, &prompt, reading(78, now + 5), Some(74));
        let c = r.additional_context().unwrap_or_default();
        assert!(
            c.starts_with("Usage (<1 min ago): this message 0% of its 35% budget · 5-hour 78%"),
            "{c}"
        );
        let r = super::decide_with_week(&dir, &read, reading(78, now + 6), Some(74));
        assert_eq!(r.additional_context(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Backlog 295: a note he queued for a running subagent rides that
    /// subagent's next allowed call as `additionalContext`, once; the
    /// parent's call does not take it, a refused call leaves it, and a
    /// note for the main thread rides the main thread's next call.
    #[test]
    fn a_steering_note_rides_its_agents_next_call_once() {
        let dir = limits_dir("steer");
        let l = super::SubagentLimits::default();
        super::write_limits(&dir, &l).unwrap();
        super::begin_turn(&dir, &l, super::TurnPhase::Turn);
        let n = |id: &str, text: &str| super::super::steer::Queued {
            id: id.into(),
            text: text.into(),
            at_ms: chrono::Utc::now().timestamp_millis(),
            about: Some("Survey".into()),
            raw: false,
        };
        super::super::steer::queue(&dir, "a1", n("n1", "also check the docs")).unwrap();
        let main = r#"{"tool_name":"Read","tool_input":{},"tool_use_id":"t0"}"#;
        let r = super::decide_with(&dir, main, None);
        assert!(
            !r.additional_context()
                .unwrap_or_default()
                .contains("also check the docs")
        );
        let sub = r#"{"tool_name":"Read","tool_input":{},"tool_use_id":"t1","agent_id":"a1"}"#;
        let r = super::decide_with(&dir, sub, None);
        assert_eq!(r.decision(), "pass");
        assert!(
            r.additional_context()
                .unwrap_or_default()
                .contains("also check the docs")
        );
        let r = super::decide_with(&dir, sub, None);
        assert!(
            !r.additional_context()
                .unwrap_or_default()
                .contains("also check the docs")
        );
        let s = super::super::steer::read(&dir);
        assert_eq!(s.delivered.len(), 1);
        assert_eq!(s.delivered[0].tool_use_id, "t1");
        // The main thread's copy.
        super::super::steer::queue(&dir, super::super::steer::MAIN, n("n2", "skip e2e")).unwrap();
        let r = super::decide_with(&dir, sub, None);
        assert!(
            !r.additional_context()
                .unwrap_or_default()
                .contains("skip e2e")
        );
        let r = super::decide_with(&dir, main, None);
        assert!(
            r.additional_context()
                .unwrap_or_default()
                .contains("skip e2e")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- 553 + 540: a helper's size and model ----

    fn sized_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nightloom-553-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn agent_call(input: serde_json::Value) -> String {
        serde_json::json!({"tool_name": "Agent", "tool_input": input}).to_string()
    }

    /// The figures a launch can state its size in: the top of a range, a
    /// thousands-separated count, millions; a line that names no estimate,
    /// or figures too small to be token counts, is no estimate.
    #[test]
    fn a_stated_estimate_reads_the_top_of_its_line() {
        use serde_json::json;
        let est = |p: &str| super::stated_estimate(&json!({"prompt": p}));
        assert_eq!(est("Estimated context: ~150k\nGo."), Some(150_000));
        assert_eq!(est("go\nestimate 120–180k tokens"), Some(180_000));
        assert_eq!(est("Estimated at 500k to 700k tokens"), Some(700_000));
        assert_eq!(est("estimated 500,000 to 700,000 tokens"), Some(700_000));
        assert_eq!(est("Estimate: 1.2M"), Some(1_200_000));
        assert_eq!(est("Estimated context: 90 thousand"), Some(90_000));
        assert_eq!(
            est("Read 300k of logs, then report."),
            None,
            "no estimate named"
        );
        assert_eq!(
            est("Estimate the 3 options in step 2"),
            None,
            "no token figure"
        );
        // The description counts too, and Nightloom's own brief never does.
        assert_eq!(
            super::stated_estimate(
                &json!({"description": "Survey (estimate 80k)", "prompt": "go"})
            ),
            Some(80_000)
        );
        assert_eq!(
            super::stated_estimate(&json!({
                "prompt": "<nightloom-subagent-brief>Estimated context: 999k</nightloom-subagent-brief>\n\ngo"
            })),
            None
        );
    }

    /// 553's definition of done, scripted: a helper estimated at 600k is
    /// refused with an instruction to split it; the same work split into
    /// pieces of ~150k launches; a launch with no estimate is refused and
    /// told the line's form; a subagent's own launch, whose brief does not
    /// carry the rule, is refused only past the mark.
    #[test]
    fn a_launch_past_the_split_mark_or_unsized_is_refused_and_told_to_split() {
        use serde_json::json;
        let dir = sized_dir("split");
        let big = agent_call(json!({
            "description": "School-year opportunities",
            "prompt": "Estimated context: 500k to 600k tokens.\nSurvey everything."
        }));
        let r = super::decide_with(&dir, &big, None);
        assert_eq!(r.decision(), "deny");
        let why = r.reason().unwrap();
        assert!(
            why.contains("~600k") && why.contains("Split the task"),
            "{why}"
        );
        assert!(why.contains("250k"), "{why}");
        // Nothing was counted for the refused launch.
        assert!(!dir.join(super::SPAWNS_FILE).exists());
        for part in [
            "clubs",
            "campus jobs",
            "fellowships",
            "research assistant posts",
        ] {
            let piece = agent_call(json!({
                "description": part,
                "prompt": format!("Estimated context: ~150k\nSurvey {part}.")
            }));
            assert_eq!(
                super::decide_with(&dir, &piece, None).decision(),
                "allow",
                "{part}"
            );
        }
        let bare = agent_call(json!({"prompt": "Survey everything."}));
        let r = super::decide_with(&dir, &bare, None);
        assert_eq!(r.decision(), "deny");
        assert!(
            r.reason().unwrap().contains("Estimated context:"),
            "{:?}",
            r.reason()
        );
        // A subagent's own launch: unsized goes; past the mark does not.
        let nested = |p: &str| {
            json!({"tool_name": "Agent", "tool_input": {"prompt": p, "model": "opus"},
                   "agent_id": "a1", "tool_use_id": "t1"})
            .to_string()
        };
        assert_ne!(
            super::decide_with(&dir, &nested("go"), None).decision(),
            "deny"
        );
        assert_eq!(
            super::decide_with(&dir, &nested("Estimated context: 400k\ngo"), None).decision(),
            "deny"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 540 under Choose: no model named runs on opus; opus is left; fable
    /// without a "Why Fable:" line is refused and with one is left; a fork
    /// keeps the chat's model. `Same` still pins the chat's. ~~sonnet is
    /// raised to opus with a note unless the user asked for it~~ — 1024
    /// (918's table): sonnet and haiku are left as named, with no note.
    #[test]
    fn choose_defaults_to_opus_and_asks_fable_for_a_reason() {
        use super::SpawnModel::*;
        use serde_json::json;
        let pick = |v: serde_json::Value| super::choose_model(&v);
        assert_eq!(pick(json!({"prompt": "go"})), Ok((Set("opus"), None)));
        assert_eq!(
            pick(json!({"prompt": "go", "model": "opus"})),
            Ok((Leave, None))
        );
        let refused = pick(json!({"prompt": "go", "model": "fable"})).unwrap_err();
        assert!(refused.contains("Why Fable:"), "{refused}");
        assert!(
            pick(json!({"prompt": "Why Fable:", "model": "fable"})).is_err(),
            "an empty reason"
        );
        assert_eq!(
            pick(json!({"prompt": "Why Fable: a twelve-file systems build\ngo", "model": "fable"})),
            Ok((Leave, None))
        );
        // 1024: a lookup on haiku and a small edit on sonnet run as named.
        assert_eq!(
            pick(json!({"prompt": "go", "model": "sonnet"})),
            Ok((Leave, None))
        );
        assert_eq!(
            pick(json!({"prompt": "go", "model": "haiku"})),
            Ok((Leave, None))
        );
        assert_eq!(
            pick(json!({"prompt": "User asked for haiku\ngo", "model": "haiku"})),
            Ok((Leave, None))
        );
        let refused = pick(json!({"prompt": "go", "model": "fable"})).unwrap_err();
        assert!(
            refused.contains("haiku for a lookup or search"),
            "{refused}"
        );
        assert_eq!(
            pick(json!({"prompt": "go", "subagent_type": "fork"})),
            Ok((Leave, None))
        );

        // Through the hook: the rewrite and the refusal.
        let dir = sized_dir("model");
        let r = super::decide_with(
            &dir,
            &agent_call(json!({"prompt": "Estimated context: 100k\ngo"})),
            None,
        );
        assert_eq!(r.decision(), "allow");
        assert_eq!(r.updated_input().unwrap()["model"], "opus");
        let r = super::decide_with(
            &dir,
            &agent_call(json!({"prompt": "Estimated context: 100k\ngo", "model": "fable"})),
            None,
        );
        assert_eq!(r.decision(), "deny");
        // The refused Fable launch took no count: only the first one did.
        let spawns = std::fs::read_to_string(dir.join(super::SPAWNS_FILE)).unwrap_or_default();
        assert_eq!(spawns.trim(), "1");
        // 1024: a haiku lookup goes through on haiku, not raised to opus.
        let r = super::decide_with(
            &dir,
            &agent_call(json!({"prompt": "Estimated context: 100k\ngo", "model": "haiku"})),
            None,
        );
        assert_ne!(r.decision(), "deny");
        assert!(
            r.updated_input()
                .is_none_or(|i| i.get("model").and_then(|m| m.as_str()) == Some("haiku")),
            "a haiku launch stays on haiku"
        );
        // Same pins the chat's model whatever was asked, as before.
        let limits = super::SubagentLimits {
            model: super::SubagentModel::Same,
            ..Default::default()
        };
        super::write_limits(&dir, &limits).unwrap();
        std::fs::write(dir.join(super::CHAT_MODEL_FILE), "claude-fable-5-2").unwrap();
        let r = super::decide_with(
            &dir,
            &agent_call(json!({"prompt": "Estimated context: 100k\ngo", "model": "opus"})),
            None,
        );
        assert_eq!(r.decision(), "allow");
        assert_eq!(r.updated_input().unwrap()["model"], "fable");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 553: a process sees its own context each 50k band, and a helper past
    /// 250k on every call; the main thread is not told to wrap up.
    #[test]
    fn a_helper_sees_its_context_grow_and_is_told_to_wrap_past_the_mark() {
        use super::context_due as due;
        assert_eq!(due(None, None, true), None);
        assert_eq!(
            due(None, Some(30_000), true),
            None,
            "band 0, first shown by usage_due"
        );
        assert_eq!(due(None, Some(60_000), true), Some(1));
        assert_eq!(due(Some(1), Some(90_000), true), None);
        assert_eq!(due(Some(1), Some(110_000), true), Some(2));
        assert_eq!(
            due(Some(5), Some(260_000), true),
            Some(5),
            "every call past 250k"
        );
        assert_eq!(
            due(Some(5), Some(260_000), false),
            None,
            "the main thread: bands only"
        );
        assert!(super::context_wrap_note(260_000).contains("finish the step"));
        assert!(super::context_wrap_note(320_000).contains("retire mark"));
        assert!(super::retired_recipient_note("a1", 340_000).contains("fresh helper"));
    }

    /// 553 through the hook: a helper's transcript at 270k gets the usage
    /// line with its context and the wrap-up note on an ordinary call; a
    /// SendMessage to a helper past 300k carries the retirement note.
    #[test]
    fn the_hook_shows_a_helper_its_context_and_flags_a_retired_recipient() {
        use serde_json::json;
        let dir = sized_dir("ctx");
        let t = dir.join("session.jsonl");
        std::fs::write(&t, "").unwrap();
        let subs = dir.join("session").join("subagents");
        std::fs::create_dir_all(&subs).unwrap();
        let usage = |n: u64| {
            json!({"type": "assistant", "message": {"usage": {"input_tokens": 1,
                "cache_read_input_tokens": n - 1, "cache_creation_input_tokens": 0}}})
            .to_string()
        };
        std::fs::write(subs.join("agent-a1.jsonl"), usage(270_000)).unwrap();
        std::fs::write(subs.join("agent-a2.jsonl"), usage(340_000)).unwrap();
        // A turn's ledger, so the line has somewhere to be judged.
        super::write_turn_budget(
            &dir,
            &super::TurnBudget {
                started_at_ms: 1,
                ..Default::default()
            },
        );
        let call = |tool: &str, input: serde_json::Value, agent: Option<&str>| {
            let mut v = json!({"tool_name": tool, "tool_input": input,
                "transcript_path": t.to_string_lossy(), "tool_use_id": "t1", "session_id": "s"});
            if let Some(a) = agent {
                v["agent_id"] = json!(a);
            }
            v.to_string()
        };
        let read = call("Read", json!({"file_path": "/x"}), Some("a1"));
        for _ in 0..2 {
            let r = super::decide_with(&dir, &read, None);
            let ctx = r.additional_context().unwrap_or_default().to_string();
            // 707: under 285k it sees its size on every call, no wrap-up.
            assert!(
                ctx.contains("context 270k") && !ctx.contains("finish the step"),
                "{ctx}"
            );
        }
        // Past the retire mark the hand-back note rides every call (553).
        let read2 = call("Read", json!({"file_path": "/x"}), Some("a2"));
        for _ in 0..2 {
            let r = super::decide_with(&dir, &read2, None);
            let ctx = r.additional_context().unwrap_or_default().to_string();
            assert!(ctx.contains("retire mark"), "{ctx}");
        }
        let send = call(
            "SendMessage",
            json!({"to": "a2", "message": "one more"}),
            None,
        );
        let ctx = super::decide_with(&dir, &send, None)
            .additional_context()
            .unwrap_or_default()
            .to_string();
        assert!(ctx.contains("a2 is past retirement (340k"), "{ctx}");
        let send = call(
            "SendMessage",
            json!({"to": "a1", "message": "one more"}),
            None,
        );
        let ctx = super::decide_with(&dir, &send, None)
            .additional_context()
            .unwrap_or_default()
            .to_string();
        assert!(!ctx.contains("past retirement"), "{ctx}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 707: the budget lines the main agent writes for the hook and itself
    /// are not the helper's — the variants seen in his chats' launches.
    #[test]
    fn the_helper_is_not_shown_the_estimate_fable_reason_or_a_tool_call_cap() {
        let s = super::strip_budget_lines;
        assert_eq!(
            s(
                "Estimated context: ~130k. You may NOT start subagents of your own. Aim for at \
               most ~30 tool calls. No em dashes in your output. Today is 2026-11-15."
            ),
            "You may NOT start subagents of your own. No em dashes in your output. Today is \
             2026-11-15."
        );
        assert_eq!(
            s("Task line one.\nAim for at most ~45 tool calls.\n\nThe rest."),
            "Task line one.\n\nThe rest."
        );
        assert_eq!(
            s(
                "Aim for at most ~25 tool calls (this is mostly a thinking task; use the web only \
               to check that a scenario is realistic). No em dashes."
            ),
            "This is mostly a thinking task; use the web only to check that a scenario is \
             realistic. No em dashes."
        );
        assert_eq!(
            s("Why Fable: a multi-file systems build. Needs the whole crate.\nBuild it."),
            "Build it."
        );
        assert_eq!(s("- **Estimated context:** ~150k\nGo."), "Go.");
        for (have, want) in [
            ("Be economical: about 50 tool calls at most.", ""),
            (
                "Be economical: about 70 tool calls at most, stop at 2 survivors.",
                "Stop at 2 survivors.",
            ),
            (
                "Be economical: stop once the questions below are settled, about 60 tool calls \
                 at most.",
                "Stop once the questions below are settled.",
            ),
            ("Be efficient: aim for ~20-30 tool calls max.", ""),
            ("About 25 to 35 tool calls.", ""),
            ("Aim to finish in ~25 tool calls.", ""),
            (
                "Budget: aim for at most ~35 tool calls; stop and report when done or at that \
                 point.",
                "Stop and report when done.",
            ),
            ("You have a 40 tool-call budget.", ""),
            ("Use at most 12 tool calls.", ""),
        ] {
            assert_eq!(
                s(&format!("Keep.\n{have}")).trim_end(),
                format!("Keep.\n{want}").trim_end(),
                "{have}"
            );
        }
        // Narrow: tool calls with no figure, and a task with nothing to take,
        // come back exactly as written.
        for same in [
            "HARD RULE: Do NOT spawn any subagents of your own (no Agent tool calls).",
            "Everything is designed for text agents (LLMs with tool calls, scored by log-probs).",
            "  Indented line.\n\n- a bullet\nRead ~1.5M rows. Then 3 files.",
        ] {
            assert_eq!(s(same), same);
        }
    }

    /// 707 through the hook: the checks read the call as written (no
    /// estimate, or Fable with no reason, is still refused), and the
    /// helper's task arrives without the lines.
    #[test]
    fn the_hook_checks_the_lines_then_strips_them_from_the_helpers_task() {
        use serde_json::json;
        let dir = sized_dir("strip");
        std::fs::write(
            dir.join(super::BRIEF_FILE),
            "<nightloom-subagent-brief>b</nightloom-subagent-brief>",
        )
        .unwrap();
        let r = super::decide_with(
            &dir,
            &agent_call(json!({"prompt": "Read a.rs. Aim for at most ~30 tool calls."})),
            None,
        );
        assert_eq!(r.decision(), "deny", "no estimate: still refused");
        let r = super::decide_with(
            &dir,
            &agent_call(json!({"prompt": "Estimated context: ~300k\nRead a.rs."})),
            None,
        );
        assert_eq!(r.decision(), "deny", "past 250k: still refused");
        let r = super::decide_with(
            &dir,
            &agent_call(json!({"prompt": "Estimated context: ~100k\nGo.", "model": "fable"})),
            None,
        );
        assert_eq!(r.decision(), "deny", "Fable with no reason: still refused");
        let r = super::decide_with(
            &dir,
            &agent_call(
                json!({"prompt": "Estimated context: ~130k. Read a.rs and fix the \
                bug. Aim for at most ~30 tool calls.\nWhy Fable: a multi-file systems build.\n\
                Done is a green test.", "model": "fable", "description": "Estimated context: \
                ~130k"}),
            ),
            None,
        );
        assert_eq!(r.decision(), "allow");
        let up = r.updated_input().unwrap();
        assert!(
            up["prompt"].as_str().unwrap().ends_with(
                "</nightloom-subagent-brief>\n\nRead a.rs and fix the bug.\nDone is a green test."
            ),
            "{up}"
        );
        assert_eq!(up["model"], "fable");
        // The description (his row's label) is the call's, untouched.
        assert_eq!(up["description"], "Estimated context: ~130k");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 921: the built-in page reader launches with no stated size (the
    /// default is written into its prompt); every other type is refused as
    /// before, and a `web-fetch` that a project, the user or a plugin
    /// defines is that agent, so it too must state its size.
    #[test]
    fn a_page_reader_gets_a_default_size_and_nothing_else_does() {
        use serde_json::json;
        let web = json!({"subagent_type": "web-fetch"});
        let home = sized_dir("921-home");
        let cwd = sized_dir("921-cwd");
        let (c, h) = (Some(cwd.as_path()), Some(home.as_path()));
        assert_eq!(super::default_estimate(&web, c, h), Some(60_000));
        assert_eq!(
            super::default_estimate(&json!({"subagent_type": "Explore"}), c, h),
            None
        );
        assert_eq!(super::default_estimate(&json!({}), c, h), None);
        // Defined by the project (a parent folder counts), the user, a plugin.
        let agents = cwd.join(".claude/agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(agents.join("web-fetch.md"), "x").unwrap();
        let deep = cwd.join("a/b");
        std::fs::create_dir_all(&deep).unwrap();
        assert_eq!(super::default_estimate(&web, Some(&deep), h), None);
        std::fs::remove_dir_all(&agents).unwrap();
        assert_eq!(super::default_estimate(&web, c, h), Some(60_000));
        let ua = home.join(".claude/agents");
        std::fs::create_dir_all(&ua).unwrap();
        std::fs::write(ua.join("reader.md"), "---\nname: web-fetch\n---\nbody").unwrap();
        assert_eq!(super::default_estimate(&web, c, h), None);
        std::fs::remove_dir_all(&ua).unwrap();
        let pa = home.join(".claude/plugins/cache/p/1.0/agents");
        std::fs::create_dir_all(&pa).unwrap();
        std::fs::write(pa.join("web-fetch.md"), "x").unwrap();
        assert_eq!(super::default_estimate(&web, c, h), None);

        // Through the hook: general-purpose still refused; a project's own
        // web-fetch still refused; the built-in goes through with the line.
        let dir = sized_dir("921");
        let call = |input: serde_json::Value, cwd: &std::path::Path| {
            serde_json::json!({"tool_name": "Agent", "cwd": cwd, "tool_input": input}).to_string()
        };
        let r = super::decide_with(
            &dir,
            &call(
                json!({"prompt": "Read a page.", "subagent_type": "general-purpose"}),
                &cwd,
            ),
            None,
        );
        assert_eq!(r.decision(), "deny", "other types still state a size");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(agents.join("web-fetch.md"), "x").unwrap();
        let r = super::decide_with(
            &dir,
            &call(
                json!({"prompt": "Read a page.", "subagent_type": "web-fetch"}),
                &cwd,
            ),
            None,
        );
        assert_eq!(
            r.decision(),
            "deny",
            "a defined web-fetch is not the built-in"
        );
        std::fs::remove_dir_all(&agents).unwrap();
        // The real home may define one on some machine: only then skip.
        let real = std::env::var_os("HOME").map(PathBuf::from);
        if super::default_estimate(&web, Some(&cwd), real.as_deref()).is_some() {
            let r = super::decide_with(
                &dir,
                &call(
                    json!({"prompt": "Read a page.", "subagent_type": "web-fetch"}),
                    &cwd,
                ),
                None,
            );
            assert_eq!(r.decision(), "allow");
            let up = r.updated_input().unwrap();
            assert_eq!(up["prompt"], "Estimated context: ~60k\nRead a page.");
        }
        for d in [&dir, &home, &cwd] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// 707: a helper's first call past 285k carries one notice; later calls
    /// do not; the main thread is told on its next call, and its list of
    /// helpers marks the one asked to wrap up.
    #[test]
    fn a_helper_past_285k_is_told_once_and_the_main_thread_hears_of_it() {
        use serde_json::json;
        let dir = sized_dir("stop");
        let t = dir.join("session.jsonl");
        std::fs::write(&t, "").unwrap();
        let subs = dir.join("session").join("subagents");
        std::fs::create_dir_all(&subs).unwrap();
        let usage = |n: u64| {
            json!({"type": "assistant", "message": {"usage": {"input_tokens": 1,
                "cache_read_input_tokens": n - 1, "cache_creation_input_tokens": 0}}})
            .to_string()
        };
        std::fs::write(subs.join("agent-a3.jsonl"), usage(280_000)).unwrap();
        std::fs::write(
            subs.join("agent-a3.meta.json"),
            json!({"agentType": "general-purpose", "description": "survey the logs"}).to_string(),
        )
        .unwrap();
        super::write_turn_budget(
            &dir,
            &super::TurnBudget {
                started_at_ms: 1,
                ..Default::default()
            },
        );
        let call = |tool: &str, input: serde_json::Value, agent: Option<&str>| {
            let mut v = json!({"tool_name": tool, "tool_input": input,
                "transcript_path": t.to_string_lossy(), "tool_use_id": "t1", "session_id": "s"});
            if let Some(a) = agent {
                v["agent_id"] = json!(a);
            }
            v.to_string()
        };
        let read = call("Read", json!({"file_path": "/x"}), Some("a3"));
        let ctx = |r: HookReply| r.additional_context().unwrap_or_default().to_string();
        // Under the mark: nothing.
        let c = ctx(super::decide_with(&dir, &read, None));
        assert!(!c.contains("Past ~285k"), "{c}");
        std::fs::write(subs.join("agent-a3.jsonl"), usage(290_000)).unwrap();
        let c = ctx(super::decide_with(&dir, &read, None));
        assert!(
            c.contains(
                "Past ~285k of context (you are at 290k): if you are a step or two from done, \
                 finish; otherwise finish the step you are on, then report, saying what is left."
            ),
            "{c}"
        );
        for _ in 0..2 {
            let c = ctx(super::decide_with(&dir, &read, None));
            assert!(!c.contains("Past ~285k"), "once only: {c}");
        }
        // The main thread's next call carries the note, once.
        let main = call("Read", json!({"file_path": "/y"}), None);
        let c = ctx(super::decide_with(&dir, &main, None));
        assert!(
            c.contains("Your helper \u{201c}survey the logs\u{201d} (a3) passed 285k")
                && c.contains("asked it to wrap up"),
            "{c}"
        );
        let c = ctx(super::decide_with(&dir, &main, None));
        assert!(!c.contains("asked it to wrap up"), "{c}");
        // Its view of the helper says so.
        let lines = super::earlier_agents_lines(
            &super::mark_stops(super::earlier_agents(&t, None), &dir),
            0,
        )
        .unwrap();
        assert!(
            lines.contains("a3 (survey the logs): context 290k"),
            "{lines}"
        );
        assert!(lines.contains("asked to wrap up at 285k"), "{lines}");
        assert!(!super::claim_stop(&dir, "a3"));
        assert!(super::claim_stop(&dir, "a4"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_words_reads_12_hour_am_pm_item_611() {
        use chrono::TimeZone;
        for (h, m, want) in [
            (0, 5, "at 12:05 AM"),
            (5, 10, "at 5:10 AM"),
            (12, 0, "at 12:00 PM"),
            (23, 30, "at 11:30 PM"),
        ] {
            let t = chrono::Local
                .with_ymd_and_hms(2026, 11, 11, h, m, 0)
                .single()
                .expect("a local time");
            assert_eq!(reset_words(Some(t.timestamp())), want);
        }
        assert_eq!(reset_words(None), "when the window resets");
    }
}
