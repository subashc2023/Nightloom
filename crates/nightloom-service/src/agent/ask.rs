//! The Ask position: real permission prompts, the model's questions and
//! plan approval on the Claude Code engine (2026-09-16, nightshift backlog
//! 084; blocker 071 chose the mechanism).
//!
//! Headless, the CLI has nobody to ask, so its `auto` classifier decides or
//! `bypassPermissions` asks nothing — and `AskUserQuestion`, the model's own
//! multiple-choice question, is not even offered. The way through is the
//! CLI's **defer hook** (`external`, code.claude.com/docs/en/hooks "Defer a
//! tool call for later"): a `PreToolUse` hook that answers `defer` makes the
//! `claude -p` process exit with the call pending — `stop_reason:
//! "tool_deferred"`, the call in `deferred_tool_use {id, name, input}` —
//! and a later `claude -p --resume <id>` asks the same hook about the same
//! call again. Nightloom shows the prompt in between and, on the resume,
//! the hook answers `allow` (with the answer in `updatedInput`) or `deny`.
//! Every step was measured on 2.1.263 before this was built (nightshift
//! `notes/runner-design/082-five-measurements-2026-09-16.md`, measurements
//! 4 and 5): the hook fires under safe mode when passed by `--settings`;
//! the exit shape is exactly the documented one; the resume runs the call
//! with the hook's `updatedInput`; and `AskUserQuestion`, `EnterPlanMode`
//! and `ExitPlanMode` appear in the offered tools only with a
//! `--permission-prompt-tool <name>` on the line — ~~a name that need not
//! resolve~~ (superseded the same night: it must resolve, see
//! [`PROMPT_TOOL`]) and one that is never called as long as the hook
//! answers first.
//!
//! **The hook is Nightloom's own binary with a flag** (`nightloom-desktop
//! --permission-hook <dir>`; [`run_hook`] is the whole of it), not a shipped
//! script — the same shape as `--mcp-serve`, which the CLI already spawns
//! by `current_exe()` from inside the signed `.app`, whereas a script would
//! need bundling as a resource and an executable bit codesigning keeps.
//!
//! **The protocol is two files in a per-chat directory**, and the hook
//! reads them in this order:
//!
//! 1. `rules.json` — `{"allow": ["Bash", …], "subagents_auto": true}`:
//!    the tools "Allow for this chat" has granted (a match answers `allow`
//!    without pausing), and the *Subagents run on auto* switch (nightshift
//!    backlog 152, 2026-09-17), which decides a subagent's call — see
//!    [`decide`].
//! 2. `decision.json` — one answer, for one call: `{"tool_use_id": …,
//!    "decision": "allow" | "deny", "updated_input"?: …, "reason"?: …}`.
//!    Honoured only when its `tool_use_id` is the call the CLI is asking
//!    about, and **removed as it is read**, so an answer can never outlive
//!    the call it was written for and approve the next one by accident.
//! 3. Otherwise `defer`.
//!
//! Nightloom writes both from the shell's side of the same module
//! ([`AskDir`]): the decision just before the resume, the rule when the
//! answer was "for this chat". The directory is per chat rather than per
//! connection because a per-chat rule is the one the user can see and
//! revoke; the permanent kind belongs in the CLI's own settings.
//!
//! **The Plan position** (2026-09-16, nightshift backlog 085) is the same
//! hook under `--permission-mode plan`. Measured the same night
//! (`notes/runner-design/085-report-2026-09-16.md`): in plan mode the
//! model's first call is a `Write` of its plan file under
//! `~/.claude/plans/`, which the hook's `Write` matcher would defer before
//! the plan is ever presented — so in plan mode the hook has **no
//! opinion** on the editing tools ([`PLAN_MODE_PASS`]) and leaves them to
//! the CLI, which allows the plan file and blocks every other edit with a
//! message the model reads. `ExitPlanMode` then defers like any call, the
//! card shows the plan, and the approval's resume is run in `plan` mode
//! still (the tool errors "not in plan mode" under any other) with the
//! chat's next position decided by the card ([`PlanThen`]).
//!
//! **The Auto position asks questions too** (2026-10-03, nightshift
//! backlog 294): the same hook and prompt tool under `--permission-mode
//! auto`, the hook on [`AUTO_MATCHER`] — `AskUserQuestion` alone — so the
//! model's question shows the card and every other call stays the
//! classifier's. The plan tools the flag also offers are refused there in
//! words ([`PLAN_TOOLS_ON_AUTO`]); a subagent's question is refused in
//! every position ([`SUBAGENT_QUESTION_DENIED`]).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The rules file's name inside an ask directory.
pub const RULES_FILE: &str = "rules.json";
/// The one-shot decision file's name.
pub const DECISION_FILE: &str = "decision.json";

/// The name given to `--permission-prompt-tool`: Nightloom's own server's
/// [`PromptTool`], as the CLI spells it. It exists to make the CLI offer
/// `AskUserQuestion` and the plan tools, and it has to be real: measured
/// 2026-09-16 (`m084-1-defer.jsonl`), a name no server serves is accepted
/// for the offered-tools list and then fails the first call the hook does
/// not cover — a plain `Read` came back "MCP tool mcp__nightloom__ask
/// (passed via --permission-prompt-tool) not found" and the process exited
/// 1.
///
/// With a real tool the CLI validates it at the first permission check
/// and calls it only when it would actually prompt — `m084-2-tinyprompt.jsonl`
/// shows `initialize`, `tools/list` and nothing else across a read and a
/// deferred write.
pub const PROMPT_TOOL: &str = "mcp__nightloom__ask";
/// The tool's own name on the server.
pub const PROMPT_TOOL_NAME: &str = "ask";

/// The permission host the CLI is pointed at — and, on purpose, one that
/// refuses.
///
/// Every call a person should decide is caught earlier by the hook
/// ([`MATCHER`]) and deferred, so this is reached only for what the hook
/// does not cover and the CLI would still prompt about: a read outside
/// the working directories, a tool the matcher does not name. A prompt
/// tool that *waited* here would be blocker 071's mechanism 2 — the
/// process sitting open on a person — which is what the defer hook was
/// chosen instead of. So it answers `deny` at once, telling the model what
/// happened, in the shape the CLI reads from a prompt tool (`external`, the
/// Agent SDK's `canUseTool` contract, which this flag mirrors:
/// `{"behavior":"allow","updatedInput":…}` or `{"behavior":"deny",
/// "message":…}`). The description tells the model it is not a tool for it
/// to call; if it does anyway, the hook's `mcp__.*` match defers it like any
/// other and the user sees a prompt for a call that does nothing.
pub struct PromptTool;

#[async_trait::async_trait]
impl nightloom_core::tool::Tool for PromptTool {
    fn effect(&self) -> nightloom_core::tool::Effect {
        nightloom_core::tool::Effect::ReadOnly
    }

    fn def(&self) -> nightloom_core::ToolDef {
        nightloom_core::ToolDef {
            name: PROMPT_TOOL_NAME.into(),
            description: "Nightloom's permission host for Claude Code; not a tool for you to \
                 call. It answers permission checks the app could not pause for the user."
                .into(),
            input_schema: serde_json::json!({ "type": "object", "properties": {} }),
        }
    }

    async fn call(
        &self,
        _input: Value,
        _cancel: &nightloom_core::tool::CancellationToken,
    ) -> Result<String, String> {
        Ok(serde_json::json!({
            "behavior": "deny",
            "message": "Nightloom could not pause this call for the user to approve — it is \
                 outside what the app asks about. Do not retry it; say what you needed \
                 and let the user do it or grant it."
        })
        .to_string())
    }
}

/// The tools the hook is registered for: the ones a Manual-mode session
/// would prompt about. Not `.*` — a `Read` inside the working directory
/// never prompts, and pausing the turn for it would make Ask unusable.
/// `mcp__.*` covers Nightloom's own server too: `remember` writes, and the
/// CLI prompts for every MCP tool it has no rule for. Every MCP tool but
/// Playwright's (backlog 367), which has its own entry in every position
/// ([`super::own_browser::PlaywrightGate`]): the CLI runs every matching
/// entry, in parallel, and two hooks on one call would race for its
/// one-shot decision file.
///
/// `add_folder` (nightshift item 613) is left out the same way, by a second
/// lookahead rather than a `|` inside the first — the Chat policy splits
/// this matcher on `|` ([`super::ask_matcher_under_chat_policy`]): its gate
/// is its own entry in every position (`AgentSpec::folder_gate`).
pub const MATCHER: &str = "Bash|Write|Edit|MultiEdit|NotebookEdit|WebFetch|WebSearch|AskUserQuestion|ExitPlanMode|EnterWorktree|ExitWorktree|CronCreate|CronDelete|ScheduleWakeup|mcp__(?!playwright__)(?!nightloom__add_folder)(?!nightloom__request_secret)(?!nightloom__ask_user_to_drive)(?!nightloom__use_saved_login).*";

/// [`MATCHER`]'s MCP alternative, as a word (the Chat policy narrows it).
pub const MCP_ALTERNATIVE: &str = "mcp__(?!playwright__)(?!nightloom__add_folder)(?!nightloom__request_secret)(?!nightloom__ask_user_to_drive)(?!nightloom__use_saved_login).*";

/// The plan tool's name, as the CLI reports it in `deferred_tool_use`.
pub const EXIT_PLAN_TOOL: &str = "ExitPlanMode";

/// The model's multiple-choice question, as the CLI names the tool.
pub const QUESTION_TOOL: &str = "AskUserQuestion";

/// The hook's matcher on the Auto position (nightshift backlog 294,
/// 2026-10-03): the question alone. The prompt tool is named on Auto too,
/// so the CLI offers `AskUserQuestion`; a call defers, the window shows
/// the same question card as under Ask, and the resume carries his
/// answers in `updatedInput`. Every other call is the CLI's `auto` mode's
/// to decide, unpaused — the hook is not even run for it.
pub const AUTO_MATCHER: &str = "AskUserQuestion";

/// The plan tools, which the prompt tool's flag offers on Auto as well
/// (the CLI lists all three or none, 084's M1). Refused there by an
/// `echo` hook ([`PLAN_TOOLS_ON_AUTO`]): an `EnterPlanMode` the classifier
/// let through would leave the chat in plan mode with an `ExitPlanMode`
/// nobody's hook defers, which headless is the prompt tool's refusal — a
/// chat that can no longer edit. Nightshift blocker 1030 has the default.
pub const PLAN_TOOLS_MATCHER: &str = "EnterPlanMode|ExitPlanMode";

/// The Auto position's line in the system prompt (backlog 294, nightshift
/// blocker 1034): the Ask position's `<ask-note>` cut to what is true on
/// Auto — the question pauses, nothing else does. The CLI's own tool
/// description assumes a terminal.
pub const AUTO_NOTE: &str = "<ask-note>\nA person is watching this chat in Nightloom: AskUserQuestion shows them a form and the turn waits for their answer; every other call runs without pausing. When a choice is theirs to make — a design call, a tradeoff, an ambiguous request — ask with AskUserQuestion rather than guessing.\n</ask-note>";

/// What the model reads when it reaches for a plan on Auto.
pub const PLAN_TOOLS_ON_AUTO: &str = "This chat is on Auto, where plans are not offered: carry on without one, or ask the user with AskUserQuestion whether to switch the chat to Plan.";

/// What a subagent's `AskUserQuestion` is refused with, in every position
/// (backlog 294, nightshift blocker 1031). A subagent's call is never
/// deferred — the CLI drops a deferral at that depth (see [`decide`]) — and
/// an `allow` with no answers in it would hand the subagent an empty form.
/// So the question goes back to the parent, which can ask.
pub const SUBAGENT_QUESTION_DENIED: &str = "a subagent cannot ask the user — put the question and its options in your report, and the main conversation will ask";

/// The matcher for the one resume that leaves plan mode for the Auto
/// position (2026-09-16, backlog 085): the hook is registered for the
/// pending plan call alone, so it is reachable — a resume of a deferred
/// call with no hook at all is refused outright, `stop_reason:
/// "tool_deferred_unavailable"` (measured, `m085-8`) — and nothing else
/// pauses; every later call is the CLI's own mode's to decide.
pub const EXIT_PLAN_MATCHER: &str = "ExitPlanMode";

/// The tools the hook stands aside for under `--permission-mode plan`:
/// the CLI polices edits there itself — its own plan file under
/// `~/.claude/plans/` is allowed, anything else is blocked with a message
/// the model reads — and a hook `allow` would override that (a standing
/// "Allow for this chat" on `Write` included). Measured 2026-09-16
/// (`m085-1`, `m085-3`): with the hook deferring these, the first prompt
/// of every plan-mode turn was "Run Write?" for the plan file.
pub const PLAN_MODE_PASS: [&str; 4] = ["Write", "Edit", "MultiEdit", "NotebookEdit"];

/// What a subagent's call is refused with under Ask when *Subagents run
/// on auto* is off. Written for the model that reads it: what it may do
/// instead, so the refusal reaches the user as a sentence in the parent's
/// reply rather than as silence.
pub const SUBAGENT_DENIED: &str = "this call needs the user's approval, which a subagent cannot ask for under Nightloom's Ask position — make the call from the main conversation, or report what you would have done";

/// What a subagent's Claude in Chrome call is refused with in every
/// position since item 1238 (under Ask before it), whatever *Subagents run
/// on auto* says (nightshift backlog 353 review,
/// blocker 1415): the browser is his own, logged-in Chrome, and the
/// Browser switch's promise is that on Ask each browser call shows him a
/// card first — which a subagent's call never can (it is never deferred).
/// A standing "allow for this chat" rule still covers it, checked first.
pub const SUBAGENT_BROWSER_DENIED: &str = "a subagent cannot use the browser: each browser call needs the user's approval, which only the main conversation can ask for — make the call from there, or report what you would have done";

/// What a side process's Claude in Chrome call is refused with (item
/// 1238): an aside nobody seated, a checkpoint fork, a keep-warm ping or a
/// council seat has no card to show, so the call runs only under a
/// standing "allow for this chat" rule.
pub const SIDE_BROWSER_DENIED: &str = "the browser cannot be used from here: each browser call needs the user's approval on a card, which only the main conversation (or an aside they opened) can show — make the call from there, or report what you would have done";

/// Claude in Chrome's tool-name prefix (backlog 353).
pub const BROWSER_TOOL_PREFIX: &str = "mcp__claude-in-chrome__";

/// Whether a subagent's calls run unasked under Ask when the rules say
/// nothing — a `rules.json` written before the switch existed, or none
/// yet. On: a subagent's calls are the parent's, which the user let run
/// by never being asked about the `Agent` call either (nightshift blocker
/// 247 has the default).
pub const SUBAGENTS_AUTO_DEFAULT: bool = true;

/// Where the chat goes once a plan is approved — the pick on the card
/// (backlog 085, the design's `then Ask | Auto`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanThen {
    /// The Ask position: the hook keeps deferring what a person should
    /// decide. The approval's resume runs in `plan` mode with the full
    /// hook, which is the clean path (`m085-6`: the tool's result reads
    /// "User has approved exiting plan mode", the next write defers).
    Ask,
    /// The Auto position: the approval's resume runs in `auto` with the
    /// hook on [`EXIT_PLAN_MATCHER`] alone, and the chat is then `auto`
    /// with no hook. The tool's result on that path is the CLI's "You are
    /// not in plan mode … If your plan was already approved, continue"
    /// error, which the model follows (`m085-9`); and where `auto` is
    /// unavailable to the session the CLI starts in Manual, as it does
    /// for the Auto position today.
    Auto,
}

impl PlanThen {
    /// The card's word: `ask` or `auto`. Anything else is nobody's pick.
    pub fn parse(word: &str) -> Option<Self> {
        match word.trim() {
            "ask" => Some(Self::Ask),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }
}

/// The call the CLI paused on, as `deferred_tool_use` reports it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct DeferredCall {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub input: Value,
}

/// What the user decided about a deferred call.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Run it. `updated_input` replaces the call's input when given — the
    /// whole object, which is how a question's answers or an approved
    /// plan travel back (`external`, the hooks doc: `updatedInput`
    /// "replaces the entire input object"; for `AskUserQuestion` and
    /// `ExitPlanMode` `allow` alone "is not sufficient").
    ///
    /// `plan_then` is the card's pick on an approved plan (backlog 085)
    /// and nothing else's: it never reaches the decision file, it tells
    /// the shell which position the chat takes after the resume.
    ///
    /// `grant` is the card's *Allow, and this folder…* on a call that
    /// named a path outside every folder the chat may see (nightshift
    /// backlog 143, pass 2): the folder joins the chat's `--add-dir`s for
    /// the resume that carries this allow and every process after it —
    /// measured 2026-09-17, a `--resume … --add-dir` reads the folder
    /// without a second prompt — and, for a grant to the chat, is recorded
    /// on the log when the turn lands. Like `plan_then`, never in the
    /// decision file: the CLI's hook has nothing to do with it.
    Allow {
        updated_input: Option<Value>,
        plan_then: Option<PlanThen>,
        grant: Option<FolderGrant>,
    },
    /// Run it, and every later call to the same tool in this chat.
    AllowForChat { updated_input: Option<Value> },
    /// Refuse it; the reason is what the model reads.
    Deny { reason: String },
    /// He sent a message instead of answering (nightshift item 522,
    /// 2026-11-09): the call is refused with his words as the reason
    /// ([`reply_reason`]), so the model reads them in the call's result and
    /// goes on — what Claude's own desktop app does. `id` is the window's
    /// id for the queued row, when it has one: the turn reports the message
    /// as delivered under it once the refusal has landed, and the log keeps
    /// it as his message.
    Reply { id: Option<String>, text: String },
    /// "Not now — carry on" (nightshift item 743): the call is set aside,
    /// neither run nor refused for good. The model reads [`LATER_REASON`]
    /// as the call's result, does the rest of the task, and makes the call
    /// again at the end — which pauses on the card again. Measured before
    /// it was built (nightshift `notes/runner-design/743-measure/`): the
    /// call came back in 6 of 6 runs on three models.
    Later,
}

/// What the model reads when he answered "Not now — carry on" (item 743).
/// Prompt text, measured as written: it has to say the call is not refused
/// (or the model reports a refusal and stops), not to route around it, and
/// when to ask again.
pub const LATER_REASON: &str = "The user answered \"Not now — carry on\" to this call. It is set aside: not approved, not refused, and it did not run. Do not run it another way, and do not ask again yet. Carry on with all the other work of this task that does not depend on it. When that other work is done, make this same call again as your last step — the user is asked again then. If nothing else can be done without it, make the call again now.";

/// What the model reads when nobody answered the card in time (item 783):
/// [`LATER_REASON`]'s instructions — the same call again as the last step
/// — said truthfully: he did not answer, he did not say "not now".
pub const AUTO_LATER_REASON: &str = "The user has not answered this call's approval card yet (they may be away), so it is set aside for now: not approved, not refused, and it did not run. Do not run it another way, and do not ask again yet. Carry on with all the other work of this task that does not depend on it. When that other work is done, make this same call again as your last step — the user is asked again then, and the turn waits for them. If nothing else can be done without it, make the call again now.";

/// What the model reads when a read-only chat's card comes up in a run
/// nobody is there for (item 783's finish: a job, or any run with no phone
/// connected and nobody at the Mac): set aside at once — never run, never
/// waited on — so the run finishes, and listed at its end.
pub const UNATTENDED_REASON: &str = "Nobody is there to approve this call right now (this run is unattended), so it is set aside: not approved, not refused for good, and it did not run. Do not run it another way, and do not make this call again in this run. Carry on with everything else, and say in your reply what this call would have done, so the user can ask for it.";

/// What the model reads when he replied instead of answering (item 522).
pub fn reply_reason(text: &str) -> String {
    format!(
        "The user did not answer this; they replied with a message instead. Read it, then carry on from it — do not ask the same thing again unless it still matters. Their message: {}",
        text.trim()
    )
}

/// The refusal a call left waiting by a closed app gets at the chat's next
/// message (item 522): nobody can answer a card that is gone.
pub const CLOSED_WHILE_WAITING: &str = "Nightloom was closed before the user answered this, so it was not run. Their next message follows; go by it, and ask again only if it still matters.";

/// The file that names the call a card is waiting on ([`AskDir::set_waiting`]).
pub const WAITING_FILE: &str = "waiting.json";

/// The deferred call a card is up for, with the session it is pending in
/// (item 522): on disk for as long as the card waits and its resume runs,
/// so a launch after a quit mid-wait can refuse it instead of meeting it
/// again with nobody's answer.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Waiting {
    #[serde(default)]
    pub session: Option<String>,
    pub call: DeferredCall,
}

/// A folder granted from the approval card (backlog 143, pass 2): the
/// folder the refused path was in, and who keeps the grant.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderGrant {
    pub dir: PathBuf,
    pub scope: GrantScope,
}

/// Who keeps a folder granted from the card. `Chat` is recorded on the
/// chat's log by the shell once the turn lands (the log is the turn's
/// while it runs); `Project` is already in the registry by the time the
/// answer arrives — the window writes it first, since the registry is not
/// the turn's to hold — so the shell only adds the `--add-dir`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantScope {
    Chat,
    Project,
}

impl GrantScope {
    /// The card's word: `chat` or `project`. Anything else is no grant.
    pub fn parse(word: &str) -> Option<Self> {
        match word.trim() {
            "chat" => Some(Self::Chat),
            "project" => Some(Self::Project),
            _ => None,
        }
    }
}

/// The argument names the CLI's path-taking tools use: `Read`, `Write`,
/// `Edit` and `MultiEdit` take `file_path`; `Glob`, `Grep` and `LS` take
/// `path`; the notebook tools take `notebook_path`. `Bash` names no path
/// the shell could read, so a shell command outside the trees is a plain
/// permission prompt, never a folder offer.
const PATH_KEYS: [&str; 3] = ["file_path", "notebook_path", "path"];

/// The folder a call was reaching for outside every tree the chat may see
/// (nightshift backlog 143, pass 2) — `None` when the call names no path,
/// a relative one, or a path inside one of `trees`. The offer is the
/// nearest directory that exists on the way up: the path itself when it
/// is a folder (a `Glob` over one), else its parent, else further up —
/// a grant on a folder that is not there is not a tree the tools can be
/// rooted at (`extra_folders` drops those). Read for both entrances: the
/// deferred call the card shows, and a refused read the `result` line
/// reports after the turn.
pub fn outside_folder(input: &Value, trees: &[PathBuf]) -> Option<PathBuf> {
    let raw = PATH_KEYS
        .iter()
        .find_map(|k| input.get(k).and_then(Value::as_str))?;
    let path = Path::new(raw.trim());
    // "Has a root" rather than `is_absolute`, which on Windows also wants
    // a drive: a path the CLI resolved against its cwd has one either way.
    if !path.has_root() {
        return None;
    }
    if trees.iter().any(|t| path.starts_with(t)) {
        return None;
    }
    let mut dir = path;
    loop {
        if dir.is_dir() {
            return Some(dir.to_path_buf());
        }
        dir = dir.parent()?;
    }
}

/// The decision file, as written and as read.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
struct Decision {
    tool_use_id: String,
    decision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updated_input: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize, Serialize)]
struct Rules {
    #[serde(default)]
    allow: Vec<String>,
    /// The *Subagents run on auto* switch (backlog 152): `None` reads as
    /// [`SUBAGENTS_AUTO_DEFAULT`], so a rules file from before the field
    /// existed is not a chat that chose off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subagents_auto: Option<bool>,
    /// Playwright allowed for the whole chat (nightshift backlog 367): the
    /// card's *Allow for this chat*, and the chat's switch.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    playwright_chat: bool,
    /// Playwright's answer for the reply now running — `allow` (the card's
    /// *Allow once*) or `deny` — cleared when the turn ends
    /// ([`AskDir::end_reply`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    playwright_reply: Option<String>,
}

/// One chat's ask directory, from Nightloom's side.
#[derive(Debug, Clone)]
pub struct AskDir {
    dir: PathBuf,
}

impl AskDir {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// Write the answer for `call` so the resume's hook finds it. An
    /// "allow for this chat" also lands in the rules, first, so that the
    /// decision file's removal cannot lose the standing grant.
    pub fn write(&self, call: &DeferredCall, answer: &Answer) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        if super::own_browser::is_playwright(&call.name) {
            return self.write_playwright(call, answer);
        }
        let decision = match answer {
            Answer::Allow { updated_input, .. } => Decision {
                tool_use_id: call.id.clone(),
                decision: "allow".into(),
                updated_input: updated_input.clone(),
                reason: None,
            },
            Answer::AllowForChat { updated_input } => {
                self.allow_tool(&call.name)?;
                Decision {
                    tool_use_id: call.id.clone(),
                    decision: "allow".into(),
                    updated_input: updated_input.clone(),
                    reason: None,
                }
            }
            Answer::Deny { reason } => Decision {
                tool_use_id: call.id.clone(),
                decision: "deny".into(),
                updated_input: None,
                reason: Some(reason.clone()),
            },
            Answer::Reply { text, .. } => Decision {
                tool_use_id: call.id.clone(),
                decision: "deny".into(),
                updated_input: None,
                reason: Some(reply_reason(text)),
            },
            Answer::Later => Decision {
                tool_use_id: call.id.clone(),
                decision: "deny".into(),
                updated_input: None,
                reason: Some(LATER_REASON.into()),
            },
        };
        write_atomic(
            &self.dir.join(DECISION_FILE),
            &serde_json::to_vec(&decision)?,
        )
    }

    /// A Playwright call's answer (nightshift backlog 367): the decision
    /// for this call, and what stays — *Allow once* and *Deny* for the
    /// reply, *Allow for this chat* for the chat — written first, like a
    /// rule, so the decision file's removal cannot lose it. Never the
    /// per-tool allow list: the chat's switch has to be able to take it
    /// back, and one tool name would not cover the server's others.
    fn write_playwright(&self, call: &DeferredCall, answer: &Answer) -> std::io::Result<()> {
        let decision = match answer {
            Answer::Allow { .. } => {
                self.set_playwright_reply(Some("allow"))?;
                Decision {
                    tool_use_id: call.id.clone(),
                    decision: "allow".into(),
                    updated_input: None,
                    reason: None,
                }
            }
            Answer::AllowForChat { .. } => {
                self.set_playwright_chat(true)?;
                Decision {
                    tool_use_id: call.id.clone(),
                    decision: "allow".into(),
                    updated_input: None,
                    reason: None,
                }
            }
            Answer::Deny { reason } => {
                self.set_playwright_reply(Some("deny"))?;
                // The generic refusal the window falls back to becomes his
                // words for this card; a note he typed stays his.
                let reason = if reason.trim().is_empty() || reason == "the user declined this call"
                {
                    super::own_browser::DECLINED.to_string()
                } else {
                    reason.clone()
                };
                Decision {
                    tool_use_id: call.id.clone(),
                    decision: "deny".into(),
                    updated_input: None,
                    reason: Some(reason),
                }
            }
            // His message instead of an answer (item 522): refused for the
            // reply, as a Deny is, in his words.
            Answer::Reply { text, .. } => {
                self.set_playwright_reply(Some("deny"))?;
                Decision {
                    tool_use_id: call.id.clone(),
                    decision: "deny".into(),
                    updated_input: None,
                    reason: Some(reply_reason(text)),
                }
            }
            // Set aside (item 743): this call only — the reply's answer is
            // left unset, so the call the model makes again shows the card.
            Answer::Later => Decision {
                tool_use_id: call.id.clone(),
                decision: "deny".into(),
                updated_input: None,
                reason: Some(LATER_REASON.into()),
            },
        };
        write_atomic(
            &self.dir.join(DECISION_FILE),
            &serde_json::to_vec(&decision)?,
        )
    }

    /// A call set aside without his word (item 783: nobody answered in
    /// time, or nobody is there): refused this once with `reason`, and
    /// nothing else written — not Playwright's answer for the reply, which
    /// a Deny would set and which would then refuse the call that comes
    /// back without its card.
    pub fn write_set_aside(&self, call: &DeferredCall, reason: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let decision = Decision {
            tool_use_id: call.id.clone(),
            decision: "deny".into(),
            updated_input: None,
            reason: Some(reason.into()),
        };
        write_atomic(
            &self.dir.join(DECISION_FILE),
            &serde_json::to_vec(&decision)?,
        )
    }

    /// The chat's Playwright switch (backlog 367): on is *Allow for this
    /// chat*; off asks again on the next call.
    pub fn set_playwright_chat(&self, on: bool) -> std::io::Result<()> {
        let mut rules = read_rules(&self.dir);
        if rules.playwright_chat == on {
            return Ok(());
        }
        std::fs::create_dir_all(&self.dir)?;
        rules.playwright_chat = on;
        write_atomic(&self.dir.join(RULES_FILE), &serde_json::to_vec(&rules)?)
    }

    /// Whether this chat allows Playwright without asking.
    pub fn playwright_chat(&self) -> bool {
        read_rules(&self.dir).playwright_chat
    }

    /// Playwright's answer for the running reply (`allow` or `deny`), item
    /// 1323b: read by a ChatGPT or Gemini chat's browser gate.
    pub fn playwright_reply(&self) -> Option<String> {
        read_rules(&self.dir).playwright_reply
    }

    /// Playwright's answer for the running reply, or `None` to clear it.
    pub fn set_playwright_reply(&self, word: Option<&str>) -> std::io::Result<()> {
        let mut rules = read_rules(&self.dir);
        if rules.playwright_reply.as_deref() == word {
            return Ok(());
        }
        std::fs::create_dir_all(&self.dir)?;
        rules.playwright_reply = word.map(str::to_string);
        write_atomic(&self.dir.join(RULES_FILE), &serde_json::to_vec(&rules)?)
    }

    /// Who holds Claude's browser (nightshift item 508): `true` once the
    /// user took it over in the tab, `false` when he gives it back or the
    /// browser ends. Its own file ([`HOLD_FILE`]) beside the rules, written
    /// by the app alone, so it never races the rules' writers.
    pub fn set_held_by_user(&self, held: bool) -> std::io::Result<()> {
        let path = self.dir.join(HOLD_FILE);
        if !held {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&path, br#"{"held_by":"user"}"#)
    }

    /// Whether the user holds Claude's browser (item 508).
    pub fn held_by_user(&self) -> bool {
        held_by_user(&self.dir)
    }

    /// The page of Claude's browser a saved password was filled into
    /// (item 1204), by its address, or `None` once it is gone. While it is
    /// set the gate refuses Playwright's script tools
    /// ([`SECRET_PAGE_REFUSED`]). Written by the app alone.
    pub fn set_secret_page(&self, url: Option<&str>) -> std::io::Result<()> {
        let path = self.dir.join(SECRET_PAGE_FILE);
        let Some(url) = url else {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        };
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(
            &path,
            &serde_json::to_vec(&serde_json::json!({ "url": url }))?,
        )
    }

    /// The page a password was filled into, if still open (item 1204).
    pub fn secret_page(&self) -> Option<String> {
        secret_page(&self.dir)
    }

    /// The reply ended: *Allow once* and *Deny* stop applying (backlog
    /// 367). Called as a turn starts and as it ends, on every way out.
    pub fn end_reply(&self) {
        let _ = self.set_playwright_reply(None);
    }

    /// Add `name` to the chat's standing allow list.
    pub fn allow_tool(&self, name: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let mut rules = read_rules(&self.dir);
        if !rules.allow.iter().any(|n| n == name) {
            rules.allow.push(name.to_string());
        }
        write_atomic(&self.dir.join(RULES_FILE), &serde_json::to_vec(&rules)?)
    }

    /// Take `name` off the chat's standing allow list (item 743: the rules
    /// sheet's Remove on an "Allow for this chat"). Its next call asks.
    pub fn disallow_tool(&self, name: &str) -> std::io::Result<()> {
        let mut rules = read_rules(&self.dir);
        let before = rules.allow.len();
        rules.allow.retain(|n| n != name);
        if rules.allow.len() == before {
            return Ok(());
        }
        write_atomic(&self.dir.join(RULES_FILE), &serde_json::to_vec(&rules)?)
    }

    /// The tools this chat has granted.
    pub fn allowed(&self) -> Vec<String> {
        read_rules(&self.dir).allow
    }

    /// Record the *Subagents run on auto* switch for this chat (backlog
    /// 152). Written before each turn from the rail's position, so the
    /// hook — a separate process that sees only this directory — reads
    /// the chat's current choice. Idempotent: an unchanged value is not
    /// rewritten, so the hook never races a rename it did not need.
    pub fn set_subagents_auto(&self, on: bool) -> std::io::Result<()> {
        let mut rules = read_rules(&self.dir);
        if rules.subagents_auto == Some(on) {
            return Ok(());
        }
        std::fs::create_dir_all(&self.dir)?;
        rules.subagents_auto = Some(on);
        write_atomic(&self.dir.join(RULES_FILE), &serde_json::to_vec(&rules)?)
    }

    /// Whether this chat's subagents run unasked under Ask.
    pub fn subagents_auto(&self) -> bool {
        read_rules(&self.dir)
            .subagents_auto
            .unwrap_or(SUBAGENTS_AUTO_DEFAULT)
    }

    /// A card is up for `call` (item 522): remembered on disk until its
    /// resume has run ([`Self::clear_waiting`]).
    pub fn set_waiting(&self, session: Option<&str>, call: &DeferredCall) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let w = Waiting {
            session: session.map(String::from),
            call: call.clone(),
        };
        write_atomic(&self.dir.join(WAITING_FILE), &serde_json::to_vec(&w)?)
    }

    /// The call a card was last waiting on, if its turn never finished
    /// with it — the app was closed, or crashed, while it waited.
    pub fn waiting(&self) -> Option<Waiting> {
        let bytes = std::fs::read(self.dir.join(WAITING_FILE)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// The wait is over: answered and resumed, or let go by a Stop.
    pub fn clear_waiting(&self) {
        let _ = std::fs::remove_file(self.dir.join(WAITING_FILE));
    }

    /// Whether an answer is on disk for the call `id`, unread.
    pub fn has_decision_for(&self, id: &str) -> bool {
        std::fs::read(self.dir.join(DECISION_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<Decision>(&b).ok())
            .is_some_and(|d| d.tool_use_id == id)
    }

    /// A card left waiting by a closed app (item 522), settled before the
    /// chat's next message runs: the call is refused on disk — unless his
    /// answer already is — for that turn's hook to deliver, and returned
    /// so the turn can open with its result. `resume` is the session the
    /// next process will resume; a call pending in any other session will
    /// never be asked about again and is only forgotten.
    pub fn settle_waiting(&self, resume: Option<&str>) -> Option<DeferredCall> {
        let w = self.waiting()?;
        self.clear_waiting();
        if w.session.is_none() || w.session.as_deref() != resume {
            return None;
        }
        if !self.has_decision_for(&w.call.id) {
            self.write(
                &w.call,
                &Answer::Deny {
                    reason: CLOSED_WHILE_WAITING.into(),
                },
            )
            .ok()?;
        }
        Some(w.call)
    }

    /// Drop a decision nobody resumed with — a Stop while the prompt was
    /// up — so it cannot answer a later call that happens to reuse nothing.
    /// (Ids never repeat, so this is tidiness; the one-shot read is the
    /// guarantee.)
    pub fn clear_decision(&self) {
        let _ = std::fs::remove_file(self.dir.join(DECISION_FILE));
    }
}

/// Who holds Claude's browser, in the chat's ask directory (nightshift
/// item 508): `{"held_by":"user"}` while he has taken it over; absent, the
/// model holds it.
pub const HOLD_FILE: &str = "browser-hold.json";

/// The page a saved password was filled into (item 1204): `{"url": …}`.
pub const SECRET_PAGE_FILE: &str = "browser-secret-page.json";

/// What the model reads when it runs a script on a page holding a filled
/// password (item 1204).
pub const SECRET_PAGE_REFUSED: &str = "This page holds a password the user filled from their saved logins; scripts cannot run on it until the page changes. Click, type and take snapshots as usual.";

/// Playwright's tools that run the model's own script in the page.
pub(crate) fn runs_script(tool: &str) -> bool {
    let t = tool.trim_start_matches(super::own_browser::TOOL_PREFIX);
    t.contains("evaluate") || t.contains("run_code")
}

fn secret_page(dir: &Path) -> Option<String> {
    std::fs::read(dir.join(SECRET_PAGE_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v["url"].as_str().map(str::to_string))
}

fn held_by_user(dir: &Path) -> bool {
    std::fs::read(dir.join(HOLD_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .is_some_and(|v| v["held_by"] == "user")
}

fn read_rules(dir: &Path) -> Rules {
    std::fs::read(dir.join(RULES_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Write via a sibling and rename: the hook may be reading at the same
/// moment, and a half-written JSON file reads as "no decision" rather than
/// as the wrong one — but it should not read as either.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// What the CLI hands a `PreToolUse` hook on stdin — the fields read here.
#[derive(Debug, Deserialize)]
struct HookInput {
    #[serde(default)]
    tool_name: String,
    #[serde(default)]
    tool_use_id: String,
    /// The process's mode — `plan` is the one read (backlog 085); the
    /// field is on every line the CLI sent (`hook-defer-input.log`).
    #[serde(default)]
    permission_mode: String,
    /// Present exactly when the call is a subagent's (measured 2026-09-16,
    /// nightshift `notes/runner-design/084-subagent-under-ask-2026-09-16.md`);
    /// a top-level call's line has no such field.
    #[serde(default)]
    agent_id: Option<String>,
    /// The call's input — read for `add_folder`'s path (item 613).
    #[serde(default)]
    tool_input: Value,
    /// The process's working folder, on every line the CLI sends (the
    /// hooks doc's common fields) — `add_folder` inside it needs no card.
    #[serde(default)]
    cwd: String,
}

/// The hook's reply, as the CLI reads it. `None` inside is the empty
/// object `{}` — no decision, the CLI's own flow continues — which is a
/// different thing from `ask`: `ask` forces a prompt, and headless that is
/// the prompt tool refusing.
#[derive(Debug, PartialEq, Serialize)]
pub struct HookReply {
    #[serde(rename = "hookSpecificOutput", skip_serializing_if = "Option::is_none")]
    pub hook_specific_output: Option<HookOutput>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct HookOutput {
    #[serde(rename = "hookEventName")]
    pub hook_event_name: String,
    /// Empty for a reply that carries only [`HookOutput::additional_context`]
    /// — no decision, the CLI's own flow (nightshift backlog 249).
    #[serde(
        rename = "permissionDecision",
        skip_serializing_if = "String::is_empty"
    )]
    pub permission_decision: String,
    #[serde(
        rename = "permissionDecisionReason",
        skip_serializing_if = "Option::is_none"
    )]
    pub permission_decision_reason: Option<String>,
    #[serde(rename = "updatedInput", skip_serializing_if = "Option::is_none")]
    pub updated_input: Option<Value>,
    /// Text the model reads beside the call (nightshift backlog 249). Measured
    /// on CLI 2.1.283 (backlog 249, Step 0): a `PreToolUse` reply with this and
    /// no decision reaches the model on an allowed call, a subagent's included,
    /// and does not appear in the stream-json output.
    #[serde(rename = "additionalContext", skip_serializing_if = "Option::is_none")]
    pub additional_context: Option<String>,
}

impl HookReply {
    fn new(decision: &str) -> Self {
        Self {
            hook_specific_output: Some(HookOutput {
                hook_event_name: "PreToolUse".into(),
                permission_decision: decision.into(),
                permission_decision_reason: None,
                updated_input: None,
                additional_context: None,
            }),
        }
    }

    /// This reply with `text` for the model beside the call (backlog 249).
    /// A pass becomes a reply with no decision and only the text; a deny
    /// is left as it is — its reason is what the model reads.
    pub fn with_context(mut self, text: Option<String>) -> Self {
        let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
            return self;
        };
        match &mut self.hook_specific_output {
            Some(o) if o.permission_decision == "deny" => {}
            Some(o) => o.additional_context = Some(text),
            None => {
                let mut r = Self::new("");
                if let Some(o) = &mut r.hook_specific_output {
                    o.additional_context = Some(text);
                }
                return r;
            }
        }
        self
    }

    /// The text for the model this reply carries, if any.
    pub fn additional_context(&self) -> Option<&str> {
        self.hook_specific_output
            .as_ref()
            .and_then(|o| o.additional_context.as_deref())
    }

    /// No decision at all: `{}` on stdout, and the CLI decides as if no
    /// hook were registered. Plan mode's editing tools take this path
    /// ([`PLAN_MODE_PASS`]).
    pub fn pass() -> Self {
        Self {
            hook_specific_output: None,
        }
    }

    pub fn defer() -> Self {
        Self::new("defer")
    }

    pub fn allow(updated_input: Option<Value>) -> Self {
        let mut r = Self::new("allow");
        if let Some(out) = &mut r.hook_specific_output {
            out.updated_input = updated_input;
        }
        r
    }

    pub fn deny(reason: String) -> Self {
        let mut r = Self::new("deny");
        if let Some(out) = &mut r.hook_specific_output {
            out.permission_decision_reason = Some(reason);
        }
        r
    }

    /// The decision word, or `pass` for the reply that carries none.
    pub fn decision(&self) -> &str {
        self.hook_specific_output.as_ref().map_or("pass", |o| {
            match o.permission_decision.as_str() {
                "" => "pass",
                d => d,
            }
        })
    }

    /// The `updatedInput` an allow carries, if any.
    pub fn updated_input(&self) -> Option<&Value> {
        self.hook_specific_output
            .as_ref()
            .and_then(|o| o.updated_input.as_ref())
    }

    /// The reason a denial carries, if any.
    pub fn reason(&self) -> Option<&str> {
        self.hook_specific_output
            .as_ref()
            .and_then(|o| o.permission_decision_reason.as_deref())
    }
}

/// The hook's whole decision, pure: the CLI's stdin line and the directory
/// in, the reply out. Order: plan mode's editing tools stand aside, then a
/// standing rule, then a subagent's call is allowed or refused in words by
/// the chat's switch, then the one-shot decision for this very call
/// (consumed), then defer.
///
/// **A subagent's call is never deferred** (2026-09-16, measured in
/// nightshift `notes/runner-design/084-subagent-under-ask-2026-09-16.md`):
/// a `defer` from inside a subagent is dropped by the CLI — no
/// `deferred_tool_use`, nothing to resume — and the parent reads "no
/// output" and often asserts the work was done. So the switch has two
/// positions and no third (nightshift backlog 152, 2026-09-17): with
/// *Subagents run on auto* on — the default, blocker 247 — the call is
/// **allowed**, which the CLI honours at depth exactly as at the top
/// (measured, `152-report-2026-09-17.md` M-A: the child's `Write` ran and
/// the file exists); off, it is **denied with a reason** — text the
/// subagent reports, the parent sees, and the user sees in the parent's
/// reply. ~~A subagent's call is denied, never deferred~~ — that was the
/// only position until the switch. A standing "allow for this chat" rule
/// still covers it, checked first; whether it should is blocker 100's
/// question. The hook still sees every subagent call either way (the
/// item's "not to do": never bypass the hook). A subagent's
/// `AskUserQuestion` is refused under either position of the switch
/// ([`SUBAGENT_QUESTION_DENIED`], backlog 294): allowed, it would run with
/// no answers in it.
pub fn decide(dir: &Path, stdin_json: &str) -> HookReply {
    decide_in(dir, stdin_json, false)
}

/// [`decide`] for a process of the chat's that no card waits on — an aside
/// or a checkpoint fork (`side`), which only Playwright's gate is
/// registered with (backlog 367): such a call is never deferred.
pub fn decide_in(dir: &Path, stdin_json: &str, side: bool) -> HookReply {
    decide_under(dir, None, stdin_json, side)
}

/// [`decide_in`] with his rules for every chat (nightshift item 743):
/// `home` is the config directory, where [`crate::approval_rules`] keeps
/// them; the chat's own are in `dir`. A parameter and not a lookup so the
/// decision stays a pure function of what it is handed — [`run_hook`]
/// passes the real one.
///
/// A rule decides after the two gates with rules of their own and never
/// for the model's question or the plan tools. **Block** comes first of
/// all that is left — before plan mode stands aside, before any standing
/// allow, for a subagent's call as for the chat's. **Allow** runs the call
/// as a standing allow does. **Ask** takes a standing allow back: the call
/// goes on to its own answer or the card — and a subagent's, which no card
/// can wait on, is refused in words whatever the switch says.
pub fn decide_under(dir: &Path, home: Option<&Path>, stdin_json: &str, side: bool) -> HookReply {
    use crate::approval_rules::{self, Action};
    let input: HookInput = match serde_json::from_str(stdin_json) {
        Ok(i) => i,
        // Unreadable input is not a call anyone can answer; deferring it
        // would park the turn on a prompt that names nothing. Letting the
        // CLI's own flow decide is the conservative reading.
        Err(_) => return HookReply::new("ask"),
    };
    // Item 1362: a timer tool would die with the turn; the brief hook
    // refuses it, and so does this one, so no card asks him to approve a
    // call that cannot work.
    if super::wait_guard::dies_with_turn(&input.tool_name) {
        return HookReply::deny(super::wait_guard::TIMER_REFUSED.into());
    }
    // `add_folder`'s own gate (item 613), in every position, before any
    // rule: a standing allow must never grant a folder he did not see.
    if input.tool_name == crate::mcp_server::mcp_name(crate::tools::add_folder::NAME) {
        return decide_add_folder(dir, &input, side);
    }
    // `request_secret`'s own gate (item 766), the same way: no rule may
    // answer a card that asks him to type a secret.
    if input.tool_name == crate::mcp_server::mcp_name(crate::secret::TOOL_NAME) {
        return decide_request_secret(dir, &input, side);
    }
    // `ask_user_to_drive`'s own gate (item 872), the same way: only his
    // hand-back on the card answers it, never a rule.
    if input.tool_name == crate::mcp_server::mcp_name(crate::home::drive::TOOL) {
        return decide_ask_user_to_drive(dir, &input, side);
    }
    // `use_saved_login`'s own gate (item 1204), the same way: only his
    // answer on its card fills a login, never a rule.
    if input.tool_name == crate::mcp_server::mcp_name(crate::saved_login::TOOL_NAME) {
        return decide_use_saved_login(dir, &input, side);
    }
    // Playwright's own gate (backlog 367), in every position: its own
    // rules, before any of the Ask position's.
    if super::own_browser::is_playwright(&input.tool_name) {
        return decide_playwright(dir, &input, side);
    }
    // The sends (item 993d, blocker 2304): a mail sent, replied to or
    // forwarded, an invitation answered — only his answer on this very
    // call's card, before any rule: no standing allow sends for him.
    if super::send_guard::sends(&input.tool_name) {
        return decide_send(dir, &input, side);
    }
    // Before the rules on purpose: plan mode's promise is that nothing is
    // edited until the plan is approved, and a rule granted in an earlier
    // Ask turn must not be the thing that breaks it.
    let ruled = (!matches!(
        input.tool_name.as_str(),
        QUESTION_TOOL | EXIT_PLAN_TOOL | "EnterPlanMode"
    ))
    .then(|| {
        approval_rules::verdict(
            &approval_rules::Places {
                all: home.map(Path::to_path_buf),
                chat: Some(dir.to_path_buf()),
            },
            &input.tool_name,
            &input.tool_input,
        )
    })
    .flatten();
    if let Some(rule) = ruled.as_ref().filter(|r| r.action == Action::Block) {
        return HookReply::deny(approval_rules::blocked_message(rule));
    }
    if input.permission_mode == "plan" && PLAN_MODE_PASS.contains(&input.tool_name.as_str()) {
        return HookReply::pass();
    }
    let asked = ruled.as_ref().is_some_and(|r| r.action == Action::Ask);
    let rules = read_rules(dir);
    if !asked && (ruled.is_some() || rules.allow.contains(&input.tool_name)) {
        return HookReply::allow(None);
    }
    // The message's usage cap (item 538) is the model's to declare: it
    // writes only this chat's own budget ledger, and a card for it would
    // park the turn on a question he already answered in his message. A
    // subagent's call is refused by the brief hook, whose deny wins.
    if input.tool_name == crate::mcp_server::mcp_name(super::budget::TOOL_NAME) {
        return HookReply::allow(None);
    }
    // A hand-off chain's run log and state file (items 789, 791) are this
    // chat's own two files, capped by the tools themselves: no card.
    if input.tool_name == crate::mcp_server::mcp_name(crate::chain::LOG_TOOL)
        || input.tool_name == crate::mcp_server::mcp_name(crate::chain::STATE_TOOL)
    {
        return HookReply::allow(None);
    }
    // Feedback he asked the chat to send (item 805): a new item in his
    // backlog with his words checked against his messages; a card would
    // ask him to approve his own feedback. A subagent's call gets the
    // ordinary path.
    if input.tool_name == crate::mcp_server::mcp_name(crate::feedback::TOOL_NAME)
        && input.agent_id.as_deref().is_none_or(str::is_empty)
    {
        return HookReply::allow(None);
    }
    // The image tool that is not built yet (item 823): it writes one line
    // to Nightloom's own log and fails, so a card would only ask him to
    // approve a call that does nothing. A subagent's call counts too.
    if input.tool_name == crate::mcp_server::mcp_name(crate::image_tool::TOOL_NAME) {
        return HookReply::allow(None);
    }
    if input.agent_id.as_deref().is_some_and(|id| !id.is_empty()) {
        // A subagent's question goes back to the parent (backlog 294,
        // blocker 1031), whatever the switch says.
        if input.tool_name == QUESTION_TOOL {
            return HookReply::deny(SUBAGENT_QUESTION_DENIED.into());
        }
        // Nor does a subagent drive his browser unasked (backlog 353
        // review, blocker 1415), whatever the switch says.
        if input.tool_name.starts_with(BROWSER_TOOL_PREFIX) {
            return HookReply::deny(SUBAGENT_BROWSER_DENIED.into());
        }
        // His rule says ask (item 743), and no card can wait on a subagent.
        if asked {
            return HookReply::deny(SUBAGENT_DENIED.into());
        }
        return if rules.subagents_auto.unwrap_or(SUBAGENTS_AUTO_DEFAULT) {
            HookReply::allow(None)
        } else {
            HookReply::deny(SUBAGENT_DENIED.into())
        };
    }
    // Claude in Chrome's gate on a side process (item 1238): an aside not
    // seated, a fork, a keep-warm ping — no card waits on it, so a call no
    // standing allow covered is refused in words, never deferred.
    if side && input.tool_name.starts_with(BROWSER_TOOL_PREFIX) {
        return HookReply::deny(SIDE_BROWSER_DENIED.into());
    }
    this_calls_answer(dir, &input)
}

/// The hook's flag on an incognito chat (item 1059): a read
/// ([`crate::incognito::READS`]) runs only on this very call's answer —
/// no standing allow, his or the chat's, answers it, and a subagent's or a
/// side process's (no card waits on either) is refused.
pub const EVERY_CALL_ARG: &str = "--every-call";

/// What a read is told when no card can wait on it (item 1059).
pub const EVERY_CALL_NO_CARD: &str = "This chat is incognito: each read needs the user's approval on its own card, and only the main conversation can show one. Ask for it from there.";

/// [`decide_under`] for an incognito chat's hook (`--every-call`).
pub fn decide_every_call(
    dir: &Path,
    home: Option<&Path>,
    stdin_json: &str,
    side: bool,
) -> HookReply {
    let Ok(input) = serde_json::from_str::<HookInput>(stdin_json) else {
        return HookReply::new("ask");
    };
    if !crate::incognito::READS.contains(&input.tool_name.as_str()) {
        return decide_under(dir, home, stdin_json, side);
    }
    if side || input.agent_id.as_deref().is_some_and(|id| !id.is_empty()) {
        return HookReply::deny(EVERY_CALL_NO_CARD.into());
    }
    this_calls_answer(dir, &input)
}

/// This call's own answer from `decision.json`, consumed as it is read, or
/// `defer` (the card).
fn this_calls_answer(dir: &Path, input: &HookInput) -> HookReply {
    let path = dir.join(DECISION_FILE);
    let decision: Option<Decision> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    match decision {
        Some(d) if d.tool_use_id == input.tool_use_id => {
            let _ = std::fs::remove_file(&path);
            if d.decision == "allow" {
                HookReply::allow(d.updated_input)
            } else {
                HookReply::deny(
                    d.reason
                        .filter(|r| !r.trim().is_empty())
                        .unwrap_or_else(|| "the user declined this call".into()),
                )
            }
        }
        _ => HookReply::defer(),
    }
}

/// The hook's flag in a read-only chat (nightshift item 783): the entry on
/// [`super::connector_writes::CARD_MATCHER`] runs the same binary with
/// this after the directory, and [`decide_read_only`] answers.
pub const READ_ONLY_ARG: &str = "--read-only";

/// What a subagent (or a side process) reads when its call needs the
/// read-only chat's card: no card can wait on either.
pub const READ_ONLY_NO_CARD: &str = "This chat is read-only, so this action needs the user's approval, and only the main conversation can ask for it — make the call from there, or report what you would have done.";

/// The kind of card a read-only chat shows for `tool` (item 783), if it
/// shows one of its own: `connector` — a connector action that is neither
/// a known read nor a known write (those are refused by their own entry,
/// item 783's finish) and that he has not allowed for good (blocker 2033: Allow
/// once / Allow always / Deny) — or `remember` — Nightloom's `remember`,
/// a proposal he approves (blocker 2032). `None` for everything else.
pub fn read_only_card(home: Option<&Path>, tool: &str) -> Option<&'static str> {
    if tool == crate::mcp_server::mcp_name(super::connector_writes::REMEMBER) {
        return Some("remember");
    }
    // Home's gated mail and calendar writers (item 845): their own card,
    // one call at a time — never "Allow always", so no standing allow is
    // read for them. Only Home's read-only chat lets one get this far; any
    // other refuses it by `KNOWN_WRITES_MATCHER` before a card could show.
    if super::connector_writes::home_gated(tool) {
        return Some("home_write");
    }
    (super::connector_writes::asks(tool) && !crate::approval_rules::is_read(home, tool))
        .then_some("connector")
}

/// The hook's decision in a read-only chat for the calls the plain refusal
/// used to cover (item 783; [`super::connector_writes::CARD_MATCHER`]): a
/// connector action that is not a known read, and `remember`.
///
/// In order: a **block** rule of his refuses it; a connector action he
/// answered *Allow always* to counts as a read — the Ask and Plan
/// positions then decide it as they decide any connector read
/// ([`decide_under`]), every other position stands aside; a subagent's or
/// a side process's call is refused in words (no card can wait on
/// either); this very call's answer is honoured and consumed; anything
/// else **defers**, which is the card. No standing allow is read: an
/// "Allow for this chat" made while the chat could act must not run a
/// write now that it is read-only.
pub fn decide_read_only(
    dir: &Path,
    home: Option<&Path>,
    stdin_json: &str,
    side: bool,
) -> HookReply {
    use crate::approval_rules::{self, Action};
    let input: HookInput = match serde_json::from_str(stdin_json) {
        Ok(i) => i,
        // Not a call anyone can answer, and this entry replaced a refusal.
        Err(_) => return HookReply::deny(super::connector_writes::REASON.into()),
    };
    // Item 1362: as in [`decide_under`].
    if super::wait_guard::dies_with_turn(&input.tool_name) {
        return HookReply::deny(super::wait_guard::TIMER_REFUSED.into());
    }
    let blocked = approval_rules::verdict(
        &approval_rules::Places {
            all: home.map(Path::to_path_buf),
            chat: Some(dir.to_path_buf()),
        },
        &input.tool_name,
        &input.tool_input,
    )
    .filter(|r| r.action == Action::Block);
    if let Some(rule) = blocked {
        return HookReply::deny(approval_rules::blocked_message(&rule));
    }
    if read_only_card(home, &input.tool_name).is_none() {
        return if matches!(input.permission_mode.as_str(), "default" | "plan") {
            decide_under(dir, home, stdin_json, side)
        } else {
            HookReply::pass()
        };
    }
    if side || input.agent_id.as_deref().is_some_and(|id| !id.is_empty()) {
        return HookReply::deny(READ_ONLY_NO_CARD.into());
    }
    let path = dir.join(DECISION_FILE);
    let decision: Option<Decision> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    match decision {
        Some(d) if d.tool_use_id == input.tool_use_id => {
            let _ = std::fs::remove_file(&path);
            if d.decision == "allow" {
                HookReply::allow(d.updated_input)
            } else {
                HookReply::deny(
                    d.reason
                        .filter(|r| !r.trim().is_empty())
                        .unwrap_or_else(|| "the user declined this call".into()),
                )
            }
        }
        _ => HookReply::defer(),
    }
}

/// A send (item 993d; [`super::send_guard`]), in order: this call's own
/// answer (consumed) — his click on its card; a subagent's or a side
/// process's call refused in words (no card can wait on either); anything
/// else deferred for the card. The rules are never read: neither *Allow
/// for this chat*, an every-chat allow nor *subagents run on auto* may
/// send mail or answer an invitation for him (blocker 2304).
fn decide_send(dir: &Path, input: &HookInput, side: bool) -> HookReply {
    let path = dir.join(DECISION_FILE);
    let decision: Option<Decision> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    if let Some(d) = decision
        && d.tool_use_id == input.tool_use_id
        && !input.tool_use_id.is_empty()
    {
        let _ = std::fs::remove_file(&path);
        return if d.decision == "allow" {
            HookReply::allow(d.updated_input)
        } else {
            HookReply::deny(
                d.reason
                    .filter(|r| !r.trim().is_empty())
                    .unwrap_or_else(|| "the user declined this call".into()),
            )
        };
    }
    if side || input.agent_id.as_deref().is_some_and(|id| !id.is_empty()) {
        return HookReply::deny(super::send_guard::NO_CARD.into());
    }
    HookReply::defer()
}

/// An `add_folder` call (nightshift item 613), in order: this call's own
/// answer (consumed); a subagent's or a side process's call refused in
/// words (no card can wait on either); a path that is not a folder refused
/// with the reason; a folder inside the process's working folder allowed,
/// since it is readable already; anything else deferred for the card. The
/// chat's rules are never read: *Allow for this chat* on one folder is
/// not a grant of the next.
fn decide_add_folder(dir: &Path, input: &HookInput, side: bool) -> HookReply {
    use crate::tools::add_folder::{SIDE_REFUSED, SUBAGENT_REFUSED, inside, requested_dir};
    let path = dir.join(DECISION_FILE);
    let decision: Option<Decision> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    if let Some(d) = decision
        && d.tool_use_id == input.tool_use_id
    {
        let _ = std::fs::remove_file(&path);
        return if d.decision == "allow" {
            HookReply::allow(None)
        } else {
            HookReply::deny(
                d.reason
                    .filter(|r| !r.trim().is_empty())
                    .unwrap_or_else(|| "The user did not add this folder.".into()),
            )
        };
    }
    if input.agent_id.as_deref().is_some_and(|id| !id.is_empty()) {
        return HookReply::deny(SUBAGENT_REFUSED.into());
    }
    if side {
        return HookReply::deny(SIDE_REFUSED.into());
    }
    let folder = match requested_dir(&input.tool_input) {
        Ok(f) => f,
        Err(e) => return HookReply::deny(e),
    };
    let cwd = PathBuf::from(input.cwd.trim());
    if cwd.has_root() && inside(&folder, &[cwd]) {
        return HookReply::allow(None);
    }
    HookReply::defer()
}

/// A `request_secret` call (item 766), in order: this call's own answer
/// (consumed); a subagent's or a side process's call refused in words; a
/// name that cannot be used refused with the reason; anything else
/// deferred for the card. The chat's rules are never read.
fn decide_request_secret(dir: &Path, input: &HookInput, side: bool) -> HookReply {
    use crate::secret::{DECLINED, SIDE_REFUSED, SUBAGENT_REFUSED, requested_name};
    let path = dir.join(DECISION_FILE);
    let decision: Option<Decision> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    if let Some(d) = decision
        && d.tool_use_id == input.tool_use_id
    {
        let _ = std::fs::remove_file(&path);
        return if d.decision == "allow" {
            HookReply::allow(None)
        } else {
            HookReply::deny(
                d.reason
                    .filter(|r| !r.trim().is_empty())
                    .unwrap_or_else(|| DECLINED.into()),
            )
        };
    }
    if input.agent_id.as_deref().is_some_and(|id| !id.is_empty()) {
        return HookReply::deny(SUBAGENT_REFUSED.into());
    }
    if side {
        return HookReply::deny(SIDE_REFUSED.into());
    }
    if let Err(e) = requested_name(&input.tool_input) {
        return HookReply::deny(e);
    }
    // Item 1217: a kept copy only under ~/.config/, refused before the card.
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        && let Some(Err(e)) = crate::secret::requested_keep(&input.tool_input, &home)
    {
        return HookReply::deny(e);
    }
    HookReply::defer()
}

/// A `use_saved_login` call (item 1204), in order: this call's own answer
/// (consumed — the turn has filled the page and noted it, or written the
/// refusal); a subagent's or a side process's call refused in words; a call
/// with no usable host refused with the reason; anything else deferred for
/// the card. The chat's rules are never read: an *Always for this site* is
/// the turn's to apply, with the fill.
fn decide_use_saved_login(dir: &Path, input: &HookInput, side: bool) -> HookReply {
    use crate::saved_login::{DECLINED, SIDE_REFUSED, SUBAGENT_REFUSED, requested_host};
    let path = dir.join(DECISION_FILE);
    let decision: Option<Decision> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    if let Some(d) = decision
        && d.tool_use_id == input.tool_use_id
    {
        let _ = std::fs::remove_file(&path);
        return if d.decision == "allow" {
            HookReply::allow(None)
        } else {
            HookReply::deny(
                d.reason
                    .filter(|r| !r.trim().is_empty())
                    .unwrap_or_else(|| DECLINED.into()),
            )
        };
    }
    if input.agent_id.as_deref().is_some_and(|id| !id.is_empty()) {
        return HookReply::deny(SUBAGENT_REFUSED.into());
    }
    if side {
        return HookReply::deny(SIDE_REFUSED.into());
    }
    if let Err(e) = requested_host(&input.tool_input) {
        return HookReply::deny(e);
    }
    HookReply::defer()
}

/// An `ask_user_to_drive` call (item 872), in order: this call's own
/// answer (consumed) — an allow runs only when the turn kept his hand-back
/// ([`crate::home::drive::HANDBACK_FILE`]), and with any `handed_back` in
/// the input removed, so the tool reads the turn's note and nothing a
/// model wrote; a subagent's or a side process's call refused in words; a
/// call with no `why` refused with the reason; anything else deferred for
/// the card, a hand-back nobody read forgotten first. The chat's rules are
/// never read.
fn decide_ask_user_to_drive(dir: &Path, input: &HookInput, side: bool) -> HookReply {
    use crate::home::drive::{
        DECLINED, NOT_HANDED_BACK, SIDE_REFUSED, SUBAGENT_REFUSED, clear_handed_back,
        has_handed_back, requested_why, strip,
    };
    let path = dir.join(DECISION_FILE);
    let decision: Option<Decision> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    if let Some(d) = decision
        && d.tool_use_id == input.tool_use_id
    {
        let _ = std::fs::remove_file(&path);
        return if d.decision == "allow" {
            if has_handed_back(dir) {
                HookReply::allow(Some(strip(&input.tool_input)))
            } else {
                HookReply::deny(NOT_HANDED_BACK.into())
            }
        } else {
            clear_handed_back(dir);
            HookReply::deny(
                d.reason
                    .filter(|r| !r.trim().is_empty())
                    .unwrap_or_else(|| DECLINED.into()),
            )
        };
    }
    if input.agent_id.as_deref().is_some_and(|id| !id.is_empty()) {
        return HookReply::deny(SUBAGENT_REFUSED.into());
    }
    if side {
        return HookReply::deny(SIDE_REFUSED.into());
    }
    if let Err(e) = requested_why(&input.tool_input) {
        return HookReply::deny(e);
    }
    clear_handed_back(dir);
    HookReply::defer()
}

/// A Playwright call (backlog 367). First of all the hold (nightshift item
/// 508): while the user has taken Claude's browser over, every call is
/// refused in the contract's words, whoever makes it and whatever the chat
/// allows — a call already running is past this hook and finishes. Then,
/// in order: this very call's answer
/// (consumed — first, so a refusal written by a Stop is delivered even to
/// a chat allowed since), the chat's switch, the reply's answer, then a
/// side process's call is refused in words, a subagent's follows *Subagents
/// run on auto* (his yes, nightshift blocker 1658: a subagent's calls are the
/// parent's, and no card can wait on one), and anything else defers for the
/// card. A *Deny* for this reply stops a subagent too.
fn decide_playwright(dir: &Path, input: &HookInput, side: bool) -> HookReply {
    use super::own_browser::{DECLINED, HELD_BY_USER, SIDE_REFUSED, SUBAGENT_REFUSED};
    let path = dir.join(DECISION_FILE);
    if held_by_user(dir) {
        // This call's own answer, if a card left one, is spent: the model
        // is told to wait, and a later call asks or runs by the rules.
        if std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Decision>(&b).ok())
            .is_some_and(|d| d.tool_use_id == input.tool_use_id)
        {
            let _ = std::fs::remove_file(&path);
        }
        return HookReply::deny(HELD_BY_USER.into());
    }
    // Item 1204: a filled password is not read back by script.
    if runs_script(&input.tool_name) && secret_page(dir).is_some() {
        return HookReply::deny(SECRET_PAGE_REFUSED.into());
    }
    let decision: Option<Decision> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    if let Some(d) = decision
        && d.tool_use_id == input.tool_use_id
    {
        let _ = std::fs::remove_file(&path);
        return if d.decision == "allow" {
            HookReply::allow(None)
        } else {
            HookReply::deny(
                d.reason
                    .filter(|r| !r.trim().is_empty())
                    .unwrap_or_else(|| DECLINED.into()),
            )
        };
    }
    let rules = read_rules(dir);
    if rules.playwright_chat {
        return HookReply::allow(None);
    }
    match rules.playwright_reply.as_deref() {
        Some("allow") => return HookReply::allow(None),
        Some("deny") => return HookReply::deny(DECLINED.into()),
        _ => {}
    }
    if side {
        return HookReply::deny(SIDE_REFUSED.into());
    }
    if input.agent_id.as_deref().is_some_and(|id| !id.is_empty()) {
        return if rules.subagents_auto.unwrap_or(SUBAGENTS_AUTO_DEFAULT) {
            HookReply::allow(None)
        } else {
            HookReply::deny(SUBAGENT_REFUSED.into())
        };
    }
    HookReply::defer()
}

/// The hook's flag in an aside that shows cards (nightshift item 919): a
/// call the chat's hook would defer waits in the hook for his answer on
/// the aside's card instead. An aside is a fork with no session file
/// (`--no-session-persistence`), so there is nothing to `--resume`, and
/// the defer-and-resume round trip the chat uses cannot carry it.
pub const WAIT_ARG: &str = "--side-wait";

/// The call an aside's hook is waiting on, in the aside's own directory:
/// the window reads it and draws the card (`{id, name, input}`, a
/// [`DeferredCall`]). Removed when the answer is read or the wait ends.
pub const PENDING_FILE: &str = "aside-pending.json";

/// How long an aside's hook waits for his answer, in seconds — also the
/// `timeout` its hook entry carries, so the CLI does not cancel the hook
/// first.
pub const WAIT_TIMEOUT_SECS: u64 = 3600;

/// What the model reads when nobody answered the aside's card in time, or
/// the aside ended under it.
pub const ASIDE_UNANSWERED: &str = "The user did not answer this call's approval card in the aside, so it was not run. Carry on without it, or say what it would have done.";

/// An aside's plan call (item 919): its card cannot carry the plan's pick
/// back. ~~The model's question too~~ — since item 982 (2026-11-25) an
/// aside's `AskUserQuestion` waits on its card like any call, and his
/// answers come back in `updatedInput`, as the chat's resume carries them.
pub const ASIDE_QUESTION_DENIED: &str = "An aside cannot present a plan: put the plan in your answer, and the user will reply in the aside.";

/// [`decide_under`] for an aside that shows cards (item 919): the chat's
/// answer for every call, except that where the chat's hook would defer,
/// this writes [`PENDING_FILE`] and waits — polling every `poll` — until
/// his answer for this call lands in `dir` (the aside's directory), then
/// decides again, which reads and removes it. The two gates whose cards
/// carry more than Allow/Deny (a folder, taking the page) keep their side
/// refusal. ~~A secret he types too~~ — since item 1217 (2026-12-08) an
/// aside's `request_secret` waits on the aside's secret card like any call:
/// the window stores his value first, and the Allow notes its path
/// ([`crate::secret::answer_aside`]). `alive` false (the CLI that ran the
/// hook is gone) or `give_up` passed ends the wait with a refusal.
pub fn decide_waiting(
    dir: &Path,
    home: Option<&Path>,
    stdin_json: &str,
    poll: std::time::Duration,
    give_up: std::time::Duration,
    alive: &dyn Fn() -> bool,
) -> HookReply {
    decide_waiting_with(dir, home, stdin_json, poll, give_up, alive, false)
}

/// [`decide_waiting`] for an incognito chat's aside when `every_call`
/// (item 1059): a read is decided by [`decide_every_call`], so only the
/// aside card's answer to this very call runs it.
pub fn decide_waiting_with(
    dir: &Path,
    home: Option<&Path>,
    stdin_json: &str,
    poll: std::time::Duration,
    give_up: std::time::Duration,
    alive: &dyn Fn() -> bool,
    every_call: bool,
) -> HookReply {
    let Ok(input) = serde_json::from_str::<HookInput>(stdin_json) else {
        return HookReply::new("ask");
    };
    let own_card = [crate::tools::add_folder::NAME, crate::home::drive::TOOL]
        .iter()
        .any(|t| input.tool_name == crate::mcp_server::mcp_name(t));
    if own_card {
        return decide_under(dir, home, stdin_json, true);
    }
    // The plan tools carry their pick back in the call's input, which the
    // aside's card does not: refused in words, as the prompt tool refused
    // them before 919. The model's question waits on its card (item 982):
    // his answers land as the allow's `updatedInput`, the chat's shape.
    if matches!(input.tool_name.as_str(), EXIT_PLAN_TOOL | "EnterPlanMode") {
        return HookReply::deny(ASIDE_QUESTION_DENIED.into());
    }
    let first = if every_call {
        decide_every_call(dir, home, stdin_json, false)
    } else {
        decide_under(dir, home, stdin_json, false)
    };
    if first.decision() != "defer" {
        return first;
    }
    let pending = DeferredCall {
        id: input.tool_use_id.clone(),
        name: input.tool_name.clone(),
        input: input.tool_input.clone(),
    };
    let pending_path = dir.join(PENDING_FILE);
    let written = std::fs::create_dir_all(dir).is_ok()
        && serde_json::to_vec(&pending)
            .ok()
            .is_some_and(|b| write_atomic(&pending_path, &b).is_ok());
    if !written {
        return HookReply::deny(ASIDE_UNANSWERED.into());
    }
    let started = std::time::Instant::now();
    let answered = loop {
        if AskDir::new(dir).has_decision_for(&input.tool_use_id) {
            break true;
        }
        if started.elapsed() >= give_up || !alive() {
            break false;
        }
        std::thread::sleep(poll);
    };
    // Only this call's: a newer call's file is never ours to remove.
    if aside_pending(dir).is_some_and(|p| p.id == input.tool_use_id) {
        let _ = std::fs::remove_file(&pending_path);
    }
    if !answered {
        return HookReply::deny(ASIDE_UNANSWERED.into());
    }
    let second = decide_under(dir, home, stdin_json, false);
    if second.decision() == "defer" {
        HookReply::deny(ASIDE_UNANSWERED.into())
    } else {
        second
    }
}

/// The call an aside's hook waits on, if any (item 919): the window's read.
pub fn aside_pending(dir: &Path) -> Option<DeferredCall> {
    std::fs::read(dir.join(PENDING_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
}

/// The process entry: `<binary> --permission-hook <dir>`. Reads stdin to
/// EOF, prints one JSON line, exits 0. Never exits non-zero on purpose —
/// exit 2 is the CLI's "block", and a hook that failed to read is not a
/// hook that decided to refuse.
pub fn run_hook(args: &[String]) -> std::io::Result<()> {
    let dir = args.first().map(PathBuf::from).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "--permission-hook needs the ask directory",
        )
    })?;
    // `--side` after the directory: an aside's or a fork's Playwright gate
    // (backlog 367), which must never defer.
    let side = args
        .iter()
        .skip(1)
        .any(|a| a == super::own_browser::SIDE_ARG);
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let home = crate::project::config_dir();
    // An incognito chat's hook (item 1059): each read on its own answer.
    let every_call = args.iter().skip(1).any(|a| a == EVERY_CALL_ARG);
    let reply = if args
        .iter()
        .skip(1)
        .any(|a| a == super::cross_gate::HOOK_ARG)
    {
        // A write helper's gate (item 1216 slice 3): each of its writing
        // calls waits on his card in the calling chat.
        super::cross_gate::decide_hook(&dir, args, &input)
    } else if args.iter().skip(1).any(|a| a == WAIT_ARG) {
        // An aside's card (item 919): wait here while the CLI that ran
        // this hook lives — orphaned, the parent id changes.
        #[cfg(unix)]
        let parent = unsafe { libc::getppid() };
        #[cfg(unix)]
        let alive = move || unsafe { libc::getppid() } == parent;
        #[cfg(not(unix))]
        let alive = || true;
        decide_waiting_with(
            &dir,
            home.as_deref(),
            &input,
            std::time::Duration::from_millis(250),
            std::time::Duration::from_secs(WAIT_TIMEOUT_SECS),
            &alive,
            every_call,
        )
    } else if args
        .iter()
        .skip(1)
        .any(|a| a == crate::ref_action::PASS_ARG)
    {
        // The card's one-shot process (item 993d): the one call his click
        // minted a pass for, and nothing else.
        crate::ref_action::decide(&dir, &input, chrono::Utc::now())
    } else if args.iter().skip(1).any(|a| a == READ_ONLY_ARG) {
        decide_read_only(&dir, home.as_deref(), &input, side)
    } else if every_call {
        decide_every_call(&dir, home.as_deref(), &input, side)
    } else {
        decide_under(&dir, home.as_deref(), &input, side)
    };
    let mut out = std::io::stdout().lock();
    out.write_all(serde_json::to_string(&reply)?.as_bytes())?;
    out.write_all(b"\n")?;
    out.flush()
}

/// What follows the Ask hook on its command line: it fails closed, as
/// Playwright's gate does (`own_browser::FAIL_CLOSED`, 09d5fee). The CLI
/// runs a call whose hook exits non-zero with any code but 2 (a
/// "non-blocking error"), so a hook that could not run — its binary gone
/// (127), its input unreadable (1) — would let a call Ask mode pauses run
/// unasked; exit 2 blocks the call and hands the model the line on stderr
/// (backlog 368). A hook that answered exits 0 and its reply passes as is.
pub const FAIL_CLOSED: &str =
    "|| { echo 'This call was not run: its approval check could not run.' >&2; exit 2; }";

/// The `--settings` value that registers the hook: `command` is the hook
/// program and its arguments joined for the shell the CLI runs hooks
/// through, each word single-quoted, so a bundle path with a space in it
/// survives.
pub fn settings_json(hook: &[String], dir: &Path) -> String {
    settings_json_matching(hook, dir, MATCHER)
}

/// The same registration on a matcher of the caller's — [`EXIT_PLAN_MATCHER`]
/// for the one resume that leaves plan mode for Auto (backlog 085).
pub fn settings_json_matching(hook: &[String], dir: &Path, matcher: &str) -> String {
    let mut words: Vec<String> = hook.iter().map(|w| shell_quote(w)).collect();
    words.push(shell_quote(&dir.to_string_lossy()));
    words.push(FAIL_CLOSED.to_string());
    serde_json::json!({
        "hooks": {
            "PreToolUse": [{
                "matcher": matcher,
                "hooks": [{ "type": "command", "command": words.join(" ") }]
            }]
        }
    })
    .to_string()
}

/// One `PreToolUse` entry for the hook on `matcher`, with `flags` after
/// the directory ([`READ_ONLY_ARG`]). Fails closed like the rest.
pub fn hook_entry(hook: &[String], dir: &Path, matcher: &str, flags: &[&str]) -> Value {
    let mut words: Vec<String> = hook.iter().map(|w| shell_quote(w)).collect();
    words.push(shell_quote(&dir.to_string_lossy()));
    words.extend(flags.iter().map(|f| shell_quote(f)));
    words.push(FAIL_CLOSED.to_string());
    serde_json::json!({
        "matcher": matcher,
        "hooks": [{ "type": "command", "command": words.join(" ") }]
    })
}

pub(super) fn shell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// The in-process half: where a turn waits for the answer.
///
/// The turn's task parks on a oneshot keyed by the call id; the shell's
/// answer command completes it. Cancelling is the caller's race (it holds
/// the turn's token), so a Stop while a prompt is up ends the wait rather
/// than the app. The same shape as the desktop's `WindowApprover`, kept
/// apart from it because the answers differ: a deferred call carries a
/// payload back (`updated_input`), and the engine's `Decision` does not.
#[derive(Debug, Default)]
pub struct AskGate {
    pending: std::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<Answer>>>,
    /// How long an approval waits before the reminder and the set-aside
    /// (item 783); `None` is [`APPROVAL_TIMES`].
    times: Option<ApprovalTimes>,
    /// Where the every-chat rules are, when not the config directory (a
    /// test's).
    rules_home: Option<PathBuf>,
}

/// When an unanswered approval is nudged and set aside (nightshift item
/// 783, blocker 2029, his words 2026-11-17: "at least two notifications
/// … another one, maybe two minutes, thirty seconds after, and then
/// after thirty seconds to a minute of silence, maybe three minutes
/// thirty, this should happen"). Counted from the moment the card shows,
/// which is also when the first push goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovalTimes {
    /// The second push: "still waiting".
    pub remind: std::time::Duration,
    /// The call is set aside — never run, asked again at the reply's end
    /// — and a short push says so.
    pub set_aside: std::time::Duration,
}

/// **The one place the approval timings live.** 0:00 the card and the
/// first push; 2:30 the reminder; 3:30 set aside.
pub const APPROVAL_TIMES: ApprovalTimes = ApprovalTimes {
    remind: std::time::Duration::from_secs(150),
    set_aside: std::time::Duration::from_secs(210),
};

/// What the turn tells its host about a card nobody has answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Nudge {
    /// [`ApprovalTimes::remind`] passed: push the phone again.
    Remind,
    /// [`ApprovalTimes::set_aside`] passed: the card is withdrawn, the
    /// call set aside; say so.
    SetAside,
    /// A read-only chat's card in a run nobody is there for: never shown,
    /// set aside at once; the phone is told (item 783's finish).
    Unattended,
}

/// How a wait on a card ended.
#[derive(Debug, PartialEq)]
pub enum Waited {
    Answer(Answer),
    /// Stopped, or the gate let go of the call.
    Gone,
    /// Nobody answered within [`ApprovalTimes::set_aside`].
    SetAside,
}

/// Wait for the card's answer on `rx`. With `times`, `on_remind` is called
/// once when the reminder is due, and the wait ends as [`Waited::SetAside`]
/// when the set-aside is; an answer (or a Stop) at any moment before ends
/// it there and nothing later fires. Without `times` it waits for as long
/// as it takes — a question, a plan, or a call that was set aside once
/// already and has come back.
pub async fn wait_for_answer(
    rx: tokio::sync::oneshot::Receiver<Answer>,
    cancel: &tokio_util::sync::CancellationToken,
    times: Option<ApprovalTimes>,
    mut on_remind: impl FnMut(),
) -> Waited {
    let Some(times) = times else {
        return tokio::select! {
            _ = cancel.cancelled() => Waited::Gone,
            a = rx => a.map(Waited::Answer).unwrap_or(Waited::Gone),
        };
    };
    let start = tokio::time::Instant::now();
    let remind = tokio::time::sleep_until(start + times.remind);
    let aside = tokio::time::sleep_until(start + times.set_aside);
    tokio::pin!(rx, remind, aside);
    let mut reminded = false;
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => return Waited::Gone,
            a = &mut rx => return a.map(Waited::Answer).unwrap_or(Waited::Gone),
            _ = &mut aside => return Waited::SetAside,
            _ = &mut remind, if !reminded => {
                reminded = true;
                on_remind();
            }
        }
    }
}

impl AskGate {
    pub fn new() -> Self {
        Self::default()
    }

    /// A gate whose approvals wait `times` (a test's clock).
    pub fn with_times(mut self, times: ApprovalTimes) -> Self {
        self.times = Some(times);
        self
    }

    /// A gate whose turns read the every-chat rules in `home`.
    pub fn with_rules_home(mut self, home: PathBuf) -> Self {
        self.rules_home = Some(home);
        self
    }

    pub fn times(&self) -> ApprovalTimes {
        self.times.unwrap_or(APPROVAL_TIMES)
    }

    /// Where the every-chat rules are: the config directory, unless a test
    /// named another.
    pub fn rules_home(&self) -> Option<PathBuf> {
        self.rules_home.clone().or_else(crate::project::config_dir)
    }

    /// Register `id` and get the receiver its answer will arrive on.
    pub fn wait(&self, id: &str) -> tokio::sync::oneshot::Receiver<Answer> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.pending.lock().unwrap().insert(id.to_string(), tx);
        rx
    }

    /// Whether `id` is a deferred call still waiting.
    pub fn has(&self, id: &str) -> bool {
        self.pending.lock().unwrap().contains_key(id)
    }

    /// Deliver the answer. `false` when nothing was waiting on `id` — a
    /// double click, or an answer after the turn was stopped — which is a
    /// race the UI cannot avoid rather than an error.
    pub fn answer(&self, id: &str, answer: Answer) -> bool {
        match self.pending.lock().unwrap().remove(id) {
            Some(tx) => tx.send(answer).is_ok(),
            None => false,
        }
    }

    /// Forget every waiting call. The receivers see a closed channel,
    /// which the turn reads as "no answer": it ends without resuming.
    pub fn abandon_all(&self) {
        self.pending.lock().unwrap().clear();
    }

    /// Forget one waiting call — a stopped turn's own (nightshift backlog
    /// 159, A2): with two chats running, stopping one must not let go of
    /// the other's prompt.
    pub fn abandon(&self, id: &str) {
        self.pending.lock().unwrap().remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ---- Playwright's gate (nightshift backlog 367) -----------------------

    use crate::agent::own_browser::{DECLINED, SIDE_REFUSED, SUBAGENT_REFUSED};

    /// A Playwright call's stdin line as M1 measured it (CLI 2.1.300, the
    /// fields read here), in `mode`, as call `id`, a subagent's when `agent`.
    fn pw_stdin(id: &str, mode: &str, agent: Option<&str>) -> String {
        let mut v = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "mcp__playwright__browser_navigate",
            "tool_input": {"url": "https://example.com"},
            "tool_use_id": id,
            "permission_mode": mode,
        });
        if let Some(a) = agent {
            v["agent_id"] = json!(a);
        }
        v.to_string()
    }

    fn pw_call(id: &str) -> DeferredCall {
        DeferredCall {
            id: id.into(),
            name: "mcp__playwright__browser_navigate".into(),
            input: json!({"url": "https://example.com"}),
        }
    }

    fn allow_once() -> Answer {
        Answer::Allow {
            updated_input: None,
            plan_then: None,
            grant: None,
        }
    }

    /// Item 1362: a timer tool gets no approval card — it would die with
    /// the turn's process — in any mode, read-only included; the refusal
    /// names `<continue-later>`.
    #[test]
    fn a_timer_tool_is_refused_without_a_card() {
        let dir = scratch();
        for mode in ["default", "plan", "auto", "bypassPermissions"] {
            for tool in ["ScheduleWakeup", "CronCreate"] {
                let line = json!({"hook_event_name":"PreToolUse","tool_name":tool,
                    "tool_input":{"delaySeconds":60,"prompt":"p"},"tool_use_id":"t1",
                    "permission_mode":mode})
                .to_string();
                for r in [
                    decide(&dir, &line),
                    decide_read_only(&dir, None, &line, false),
                ] {
                    assert_eq!(r.decision(), "deny", "{tool} in {mode}");
                    assert!(r.reason().unwrap().contains("<continue-later"), "{tool}");
                }
            }
        }
    }

    /// Item 1059: an incognito chat's read runs only on this very call's
    /// answer. "Allow for this chat" on Read does not answer the next one,
    /// a subagent's or a side process's read is refused, and a tool that
    /// is not a read falls to the ordinary rules.
    #[test]
    fn an_incognito_read_runs_only_on_its_own_answer() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.allow_tool("Read").unwrap();
        let read = |id: &str, agent: Option<&str>| {
            let mut v = json!({
                "hook_event_name": "PreToolUse",
                "tool_name": "Read",
                "tool_input": {"file_path": "/Users/someone/notes.txt"},
                "tool_use_id": id,
                "permission_mode": "default",
            });
            if let Some(a) = agent {
                v["agent_id"] = json!(a);
            }
            v.to_string()
        };
        assert_eq!(
            decide_every_call(&dir, None, &read("r1", None), false).decision(),
            "defer"
        );
        // Without the flag the chat's standing allow would have run it.
        assert_eq!(
            decide_under(&dir, None, &read("r1", None), false).decision(),
            "allow"
        );
        let call = DeferredCall {
            id: "r1".into(),
            name: "Read".into(),
            input: json!({"file_path": "/Users/someone/notes.txt"}),
        };
        ask.write(&call, &allow_once()).unwrap();
        assert_eq!(
            decide_every_call(&dir, None, &read("r2", None), false).decision(),
            "defer"
        );
        assert_eq!(
            decide_every_call(&dir, None, &read("r1", None), false).decision(),
            "allow"
        );
        // Consumed: the same id asks again.
        assert_eq!(
            decide_every_call(&dir, None, &read("r1", None), false).decision(),
            "defer"
        );
        assert_eq!(
            decide_every_call(&dir, None, &read("r3", Some("sub")), false).decision(),
            "deny"
        );
        assert_eq!(
            decide_every_call(&dir, None, &read("r4", None), true).decision(),
            "deny"
        );
        let other = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "WebFetch",
            "tool_input": {"url": "https://example.com"},
            "tool_use_id": "w1",
            "permission_mode": "default",
        })
        .to_string();
        assert_eq!(
            decide_every_call(&dir, None, &other, false).decision(),
            decide_under(&dir, None, &other, false).decision()
        );
    }

    /// Item 823: the image tool that is not built yet never asks — for the
    /// chat or a subagent, in the Ask position as in any other.
    #[test]
    fn the_image_stub_passes_without_a_card() {
        let dir = scratch();
        for agent in [None, Some("sub-1")] {
            let mut v = json!({
                "hook_event_name": "PreToolUse",
                "tool_name": crate::mcp_server::mcp_name(crate::image_tool::TOOL_NAME),
                "tool_input": {"prompt": "a fox"},
                "tool_use_id": "t1",
                "permission_mode": "default",
            });
            if let Some(a) = agent {
                v["agent_id"] = json!(a);
            }
            assert_eq!(
                decide(&dir, &v.to_string()).decision(),
                "allow",
                "{agent:?}"
            );
        }
    }

    /// The card's whole premise: in every position — bypass, Auto, Ask,
    /// Plan — a Playwright call nobody has allowed defers for the card.
    /// Even a standing per-tool rule from the Ask card does not pass it:
    /// only the chat's Playwright switch does.
    #[test]
    fn an_unallowed_playwright_call_defers_in_every_position() {
        let dir = scratch();
        for mode in ["bypassPermissions", "auto", "default", "plan", "dontAsk"] {
            assert_eq!(
                decide(&dir, &pw_stdin("t1", mode, None)).decision(),
                "defer",
                "{mode}"
            );
        }
        AskDir::new(&dir)
            .allow_tool("mcp__playwright__browser_navigate")
            .unwrap();
        assert_eq!(
            decide(&dir, &pw_stdin("t1", "bypassPermissions", None)).decision(),
            "defer"
        );
    }

    /// Allow once: this call runs, and every Playwright call after it in
    /// the same reply — then the reply ends and the next one asks again.
    #[test]
    fn allow_once_lasts_until_the_reply_ends() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.write(&pw_call("t1"), &allow_once()).unwrap();
        assert_eq!(
            decide(&dir, &pw_stdin("t1", "bypassPermissions", None)).decision(),
            "allow"
        );
        assert!(!dir.join(DECISION_FILE).exists(), "consumed");
        assert_eq!(
            decide(&dir, &pw_stdin("t2", "bypassPermissions", None)).decision(),
            "allow"
        );
        assert!(!ask.playwright_chat(), "not a chat grant");
        assert!(ask.allowed().is_empty(), "never the per-tool list");
        ask.end_reply();
        assert_eq!(
            decide(&dir, &pw_stdin("t3", "bypassPermissions", None)).decision(),
            "defer"
        );
    }

    /// Allow for this chat: on until the chat's switch turns it off; the
    /// reply's end leaves it.
    #[test]
    fn allow_for_this_chat_stays_until_the_switch_turns_it_off() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.write(
            &pw_call("t1"),
            &Answer::AllowForChat {
                updated_input: None,
            },
        )
        .unwrap();
        assert_eq!(
            decide(&dir, &pw_stdin("t1", "auto", None)).decision(),
            "allow"
        );
        ask.end_reply();
        assert_eq!(
            decide(&dir, &pw_stdin("t2", "auto", None)).decision(),
            "allow"
        );
        assert!(crate::agent::own_browser::for_chat(&dir));
        crate::agent::own_browser::set_for_chat(&dir, false).unwrap();
        assert_eq!(
            decide(&dir, &pw_stdin("t3", "auto", None)).decision(),
            "defer"
        );
        // And the switch turns it on as the card would.
        crate::agent::own_browser::set_for_chat(&dir, true).unwrap();
        assert_eq!(
            decide(&dir, &pw_stdin("t4", "auto", None)).decision(),
            "allow"
        );
    }

    /// Deny: refused in his words, and every Playwright call after it in
    /// the reply refused unasked — no card storm — until the reply ends.
    #[test]
    fn deny_refuses_in_his_words_until_the_reply_ends() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.write(
            &pw_call("t1"),
            &Answer::Deny {
                reason: "the user declined this call".into(),
            },
        )
        .unwrap();
        let r = decide(&dir, &pw_stdin("t1", "default", None));
        assert_eq!((r.decision(), r.reason()), ("deny", Some(DECLINED)));
        let r = decide(&dir, &pw_stdin("t2", "default", None));
        assert_eq!((r.decision(), r.reason()), ("deny", Some(DECLINED)));
        ask.end_reply();
        assert_eq!(
            decide(&dir, &pw_stdin("t3", "default", None)).decision(),
            "defer"
        );
        // A note he typed stays his.
        ask.write(
            &pw_call("t4"),
            &Answer::Deny {
                reason: "not that site".into(),
            },
        )
        .unwrap();
        assert_eq!(
            decide(&dir, &pw_stdin("t4", "default", None)).reason(),
            Some("not that site")
        );
    }

    /// A subagent's call is never deferred: it runs on *Subagents run on
    /// auto* (blocker 1658), is refused with that switch off, and a *Deny*
    /// for this reply stops it either way.
    #[test]
    fn a_subagents_call_follows_the_auto_switch_and_a_deny() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        let r = decide(&dir, &pw_stdin("t1", "bypassPermissions", Some("a1")));
        assert_eq!(r.decision(), "allow");
        ask.set_subagents_auto(false).unwrap();
        let r = decide(&dir, &pw_stdin("t2", "default", Some("a1")));
        assert_eq!((r.decision(), r.reason()), ("deny", Some(SUBAGENT_REFUSED)));
        ask.set_subagents_auto(true).unwrap();
        ask.set_playwright_reply(Some("deny")).unwrap();
        let r = decide(&dir, &pw_stdin("t3", "auto", Some("a1")));
        assert_eq!((r.decision(), r.reason()), ("deny", Some(DECLINED)));
    }

    /// A side process's call (an aside, a checkpoint fork) is never
    /// deferred, and a subagent inside one is refused too. Allowed ones run.
    #[test]
    fn a_side_call_is_refused_unless_already_allowed() {
        let dir = scratch();
        let r = decide_in(&dir, &pw_stdin("t0", "auto", Some("a1")), true);
        assert_eq!((r.decision(), r.reason()), ("deny", Some(SIDE_REFUSED)));
        let r = decide_in(&dir, &pw_stdin("t1", "dontAsk", None), true);
        assert_eq!((r.decision(), r.reason()), ("deny", Some(SIDE_REFUSED)));
        AskDir::new(&dir)
            .set_playwright_reply(Some("allow"))
            .unwrap();
        assert_eq!(
            decide_in(&dir, &pw_stdin("t2", "auto", None), true).decision(),
            "allow"
        );
    }

    /// A Stop while the card was up writes a refusal for the next turn's
    /// hook; a chat grant made since must not run that stale call.
    #[test]
    fn a_stale_refusal_is_delivered_before_a_later_chat_grant() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.write(
            &pw_call("t1"),
            &Answer::Deny {
                reason: "the turn was stopped before this was approved".into(),
            },
        )
        .unwrap();
        ask.end_reply();
        ask.set_playwright_chat(true).unwrap();
        assert_eq!(
            decide(&dir, &pw_stdin("t1", "auto", None)).decision(),
            "deny"
        );
        assert_eq!(
            decide(&dir, &pw_stdin("t2", "auto", None)).decision(),
            "allow"
        );
    }

    /// The hold (nightshift item 508): while the user has taken the browser
    /// over, every Playwright call is refused in the contract's exact
    /// words — the main conversation's, a subagent's, a side process's, in
    /// a chat that allows Playwright and in one that never did — and the
    /// rules are untouched, so giving it back restores what was.
    #[test]
    fn a_held_browser_refuses_every_playwright_call_in_the_contracts_words() {
        const WORDS: &str = "The user has taken over the browser. Wait for them to give it back; do not retry until they say so.";
        assert_eq!(crate::agent::own_browser::HELD_BY_USER, WORDS);
        let dir = scratch();
        let ask = AskDir::new(&dir);
        assert!(!ask.held_by_user());
        ask.set_playwright_chat(true).unwrap();
        assert_eq!(
            decide(&dir, &pw_stdin("h0", "auto", None)).decision(),
            "allow"
        );
        ask.set_held_by_user(true).unwrap();
        assert!(ask.held_by_user());
        for (stdin, side) in [
            (pw_stdin("h1", "auto", None), false),
            (pw_stdin("h2", "bypassPermissions", None), false),
            (pw_stdin("h3", "default", Some("agent-1")), false),
            (pw_stdin("h4", "auto", None), true),
        ] {
            let r = decide_in(&dir, &stdin, side);
            assert_eq!(r.decision(), "deny");
            assert_eq!(r.reason(), Some(WORDS));
        }
        // A card's allow for this very call does not beat the hold either.
        ask.write(&pw_call("h5"), &allow_once()).unwrap();
        let r = decide(&dir, &pw_stdin("h5", "default", None));
        assert_eq!((r.decision(), r.reason()), ("deny", Some(WORDS)));
        // Only Playwright is held: another tool is judged as before.
        let other = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
            "tool_input": {"command": "ls"}, "tool_use_id": "b1", "permission_mode": "default"})
        .to_string();
        assert_ne!(decide(&dir, &other).reason(), Some(WORDS));
        // Given back: the chat's switch applies again, and it is still on.
        ask.set_held_by_user(false).unwrap();
        ask.set_held_by_user(false).unwrap();
        assert!(!ask.held_by_user());
        assert!(ask.playwright_chat());
        assert_eq!(
            decide(&dir, &pw_stdin("h6", "auto", None)).decision(),
            "allow"
        );
    }

    /// The Ask hook's matcher leaves Playwright to its own entry: two hooks
    /// on one call run in parallel and would race for the decision file.
    #[test]
    fn the_ask_matcher_does_not_name_playwright() {
        assert!(MATCHER.ends_with(MCP_ALTERNATIVE));
        assert!(MCP_ALTERNATIVE.contains("(?!playwright__)"));
    }

    /// The Playwright fields ride in `rules.json` beside the others without
    /// disturbing them.
    #[test]
    fn the_playwright_rules_keep_the_other_rules() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.allow_tool("Bash").unwrap();
        ask.set_subagents_auto(false).unwrap();
        ask.set_playwright_chat(true).unwrap();
        ask.set_playwright_reply(Some("allow")).unwrap();
        ask.end_reply();
        assert_eq!(ask.allowed(), vec!["Bash".to_string()]);
        assert!(!ask.subagents_auto());
        assert!(ask.playwright_chat());
    }

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nightloom-ask-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn call() -> DeferredCall {
        DeferredCall {
            id: "toolu_0183kRSEVfCJqZ7Xkb2qtMU8".into(),
            name: "Write".into(),
            input: json!({"file_path": "/tmp/b.txt", "content": "hello"}),
        }
    }

    /// The CLI's stdin line, verbatim from the 2026-09-16 measurement
    /// (`hook-defer-input.log`), trimmed of fields nothing here reads.
    const STDIN: &str = r#"{"session_id":"37d58676-f0f2-489b-8d59-f73106054e94","cwd":"/tmp","hook_event_name":"PreToolUse","tool_name":"Write","tool_input":{"file_path":"/tmp/b.txt","content":"hello"},"tool_use_id":"toolu_0183kRSEVfCJqZ7Xkb2qtMU8","permission_mode":"acceptEdits"}"#;

    /// With nothing written, the hook defers — the exit that makes the
    /// prompt possible. An empty directory and a missing one read alike.
    #[test]
    fn an_unanswered_call_is_deferred() {
        let dir = scratch();
        assert_eq!(decide(&dir, STDIN), HookReply::defer());
        assert_eq!(decide(&dir.join("missing"), STDIN), HookReply::defer());
        let json = serde_json::to_string(&HookReply::defer()).unwrap();
        // The documented shape, key for key.
        assert_eq!(
            json,
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"defer"}}"#
        );
    }

    /// The round trip: Nightloom writes the answer, the hook reads it once
    /// and the file is gone, so the same file cannot answer twice.
    #[test]
    fn a_written_decision_is_read_once_with_its_payload() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        let updated = json!({"file_path": "/tmp/b.txt", "content": "hello hook-updated"});
        ask.write(
            &call(),
            &Answer::Allow {
                updated_input: Some(updated.clone()),
                plan_then: None,
                grant: None,
            },
        )
        .unwrap();
        assert!(dir.join(DECISION_FILE).exists());
        let reply = decide(&dir, STDIN);
        assert_eq!(reply.decision(), "allow");
        assert_eq!(reply.updated_input(), Some(&updated));
        assert!(!dir.join(DECISION_FILE).exists(), "consumed on read");
        assert_eq!(
            decide(&dir, STDIN),
            HookReply::defer(),
            "a second ask defers again"
        );
        let json = serde_json::to_string(&reply).unwrap();
        assert!(json.contains(r#""permissionDecision":"allow""#), "{json}");
        assert!(json.contains(r#""updatedInput":{"#), "{json}");
        assert!(!json.contains("permissionDecisionReason"), "{json}");
    }

    /// An answer for another call is not this call's answer. The id is
    /// what ties them; a stale file for a call that was stopped must not
    /// approve the next one the model makes.
    #[test]
    fn a_decision_for_a_different_call_is_ignored_and_kept() {
        let dir = scratch();
        let mut other = call();
        other.id = "toolu_other".into();
        AskDir::new(&dir)
            .write(
                &other,
                &Answer::Allow {
                    updated_input: None,
                    plan_then: None,
                    grant: None,
                },
            )
            .unwrap();
        assert_eq!(decide(&dir, STDIN), HookReply::defer());
        assert!(
            dir.join(DECISION_FILE).exists(),
            "not this call's to consume"
        );
    }

    #[test]
    fn a_denial_carries_its_reason_and_a_blank_one_gets_the_default() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.write(
            &call(),
            &Answer::Deny {
                reason: "not that file".into(),
            },
        )
        .unwrap();
        let reply = decide(&dir, STDIN);
        assert_eq!(reply.decision(), "deny");
        assert_eq!(reply.reason(), Some("not that file"));
        ask.write(
            &call(),
            &Answer::Deny {
                reason: "  ".into(),
            },
        )
        .unwrap();
        let reply = decide(&dir, STDIN);
        assert_eq!(reply.reason(), Some("the user declined this call"));
    }

    /// A subagent's call carries `agent_id`; it is never deferred (the CLI
    /// drops a subagent's defer, measured 2026-09-16). With *Subagents run
    /// on auto* on — the default, and what an older rules file reads as —
    /// it is allowed (backlog 152); off, it is refused in words; and a
    /// standing rule covers it either way.
    #[test]
    fn a_subagents_call_follows_the_switch_and_is_never_deferred() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        let from_subagent = STDIN.replacen(
            r#""permission_mode":"acceptEdits""#,
            r#""permission_mode":"acceptEdits","agent_id":"ae0b73db3d9ffbc33","agent_type":"general-purpose""#,
            1,
        );
        // No rules file at all: the default, on.
        assert!(ask.subagents_auto());
        assert_eq!(decide(&dir, &from_subagent), HookReply::allow(None));
        // A rules file from before the switch existed reads the same.
        std::fs::write(dir.join(RULES_FILE), r#"{"allow":[]}"#).unwrap();
        assert_eq!(decide(&dir, &from_subagent), HookReply::allow(None));
        // The top-level shape of the same call still defers.
        assert_eq!(decide(&dir, STDIN), HookReply::defer());
        // Off: denied with the reason, and the file says so.
        ask.set_subagents_auto(false).unwrap();
        assert!(!ask.subagents_auto());
        let reply = decide(&dir, &from_subagent);
        assert_eq!(reply.decision(), "deny");
        assert_eq!(reply.reason(), Some(SUBAGENT_DENIED));
        assert_eq!(decide(&dir, STDIN), HookReply::defer());
        // A standing rule still covers the subagent's call with the
        // switch off, and survives the switch being written.
        ask.allow_tool("Write").unwrap();
        assert_eq!(decide(&dir, &from_subagent).decision(), "allow");
        ask.set_subagents_auto(true).unwrap();
        assert_eq!(ask.allowed(), vec!["Write".to_string()]);
        assert!(ask.subagents_auto());
        let bash = from_subagent.replace(r#""tool_name":"Write""#, r#""tool_name":"Bash""#);
        assert_eq!(decide(&dir, &bash), HookReply::allow(None));
        ask.set_subagents_auto(false).unwrap();
        assert_eq!(decide(&dir, &bash).decision(), "deny");
    }

    /// Backlog 353 review, blocker 1415: a subagent's Claude in Chrome call
    /// is refused under Ask with the switch on too — the browser's promise
    /// is a card for each call, which a subagent's call never gets — and a
    /// standing rule for the tool still covers it. The main conversation's
    /// call still defers to a card.
    #[test]
    fn a_subagents_browser_call_is_refused_under_ask_even_on_auto() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        let nav = r#""tool_name":"mcp__claude-in-chrome__navigate""#;
        let top = STDIN.replace(r#""tool_name":"Write""#, nav);
        assert!(top.contains(nav));
        let from_subagent = top.replacen(
            r#""permission_mode":"acceptEdits""#,
            r#""permission_mode":"acceptEdits","agent_id":"ae0b73db3d9ffbc33","agent_type":"general-purpose""#,
            1,
        );
        assert!(ask.subagents_auto());
        let reply = decide(&dir, &from_subagent);
        assert_eq!(reply.decision(), "deny");
        assert_eq!(reply.reason(), Some(SUBAGENT_BROWSER_DENIED));
        assert_eq!(decide(&dir, &top), HookReply::defer());
        ask.allow_tool("mcp__claude-in-chrome__navigate").unwrap();
        assert_eq!(decide(&dir, &from_subagent).decision(), "allow");
    }

    /// Item 1238: Claude in Chrome's gate on a side process (an aside
    /// nobody seated, a fork, a keep-warm ping) refuses the call in words
    /// — never a deferral nothing would resume — unless a standing allow
    /// covers it; the main conversation's call defers to the card in any
    /// permission mode, Auto's and Off's included.
    #[test]
    fn a_side_process_browser_call_is_refused_unless_allowed_and_the_chats_asks() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        let nav = r#""tool_name":"mcp__claude-in-chrome__navigate""#;
        let top = STDIN.replace(r#""tool_name":"Write""#, nav);
        let side = decide_under(&dir, None, &top, true);
        assert_eq!(side.decision(), "deny");
        assert_eq!(side.reason(), Some(SIDE_BROWSER_DENIED));
        for mode in ["auto", "bypassPermissions", "default"] {
            let m = top.replace(
                r#""permission_mode":"acceptEdits""#,
                &format!(r#""permission_mode":"{mode}""#),
            );
            assert_eq!(
                decide_under(&dir, None, &m, false),
                HookReply::defer(),
                "{mode}"
            );
        }
        ask.allow_tool("mcp__claude-in-chrome__navigate").unwrap();
        assert_eq!(decide_under(&dir, None, &top, true).decision(), "allow");
        assert_eq!(decide_under(&dir, None, &top, false).decision(), "allow");
    }

    /// A subagent's question (backlog 294, blocker 1031): refused with the
    /// reason that sends it to the parent, under either position of the
    /// switch — never deferred (dropped at depth) and never allowed empty.
    /// The main conversation's question defers, which is the card.
    #[test]
    fn a_subagents_question_goes_back_to_the_parent() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        let question = STDIN
            .replace(r#""tool_name":"Write""#, r#""tool_name":"AskUserQuestion""#)
            .replace(
                r#""tool_input":{"file_path":"/tmp/b.txt","content":"hello"}"#,
                r#""tool_input":{"questions":[{"question":"Which?","options":[{"label":"A"},{"label":"B"}]}]}"#,
            );
        assert_eq!(decide(&dir, &question), HookReply::defer());
        let from_subagent = question.replacen(
            r#""permission_mode":"acceptEdits""#,
            r#""permission_mode":"auto","agent_id":"ae0b73db3d9ffbc33""#,
            1,
        );
        for on in [true, false] {
            ask.set_subagents_auto(on).unwrap();
            let reply = decide(&dir, &from_subagent);
            assert_eq!(reply.decision(), "deny", "switch {on}");
            assert_eq!(reply.reason(), Some(SUBAGENT_QUESTION_DENIED));
        }
    }

    /// "Allow for this chat" is a rule that outlives the decision: the
    /// next call to the same tool is allowed without a pause, a different
    /// tool still defers, and the rule is there before the decision is
    /// consumed.
    #[test]
    fn allow_for_this_chat_becomes_a_standing_rule() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.write(
            &call(),
            &Answer::AllowForChat {
                updated_input: None,
            },
        )
        .unwrap();
        assert_eq!(ask.allowed(), vec!["Write".to_string()]);
        assert_eq!(decide(&dir, STDIN).decision(), "allow");
        // A later Write, new id, no decision file: the rule answers.
        let later = STDIN.replace("toolu_0183kRSEVfCJqZ7Xkb2qtMU8", "toolu_later");
        assert_eq!(decide(&dir, &later).decision(), "allow");
        let bash = later.replace(r#""tool_name":"Write""#, r#""tool_name":"Bash""#);
        assert_eq!(decide(&dir, &bash), HookReply::defer());
        // Granting twice keeps one entry.
        ask.allow_tool("Write").unwrap();
        assert_eq!(ask.allowed().len(), 1);
    }

    /// Torn input is handed back to the CLI's own flow rather than parked
    /// on a prompt with nothing in it.
    #[test]
    fn unreadable_input_is_ask_not_defer() {
        let dir = scratch();
        assert_eq!(decide(&dir, "{not json").decision(), "ask");
    }

    /// The registration the CLI is given: one PreToolUse entry, the
    /// matcher naming the prompting tools, the command quoted word by
    /// word so a path with a space survives the shell.
    #[test]
    fn settings_json_registers_the_hook_command_quoted() {
        let s = settings_json(
            &[
                "/Applications/Night loom.app/Contents/MacOS/nightloom-desktop".into(),
                "--permission-hook".into(),
            ],
            Path::new("/tmp/ask/chat-1"),
        );
        let v: Value = serde_json::from_str(&s).unwrap();
        let entry = &v["hooks"]["PreToolUse"][0];
        assert_eq!(entry["matcher"], MATCHER);
        assert_eq!(
            entry["hooks"][0]["command"],
            format!(
                "'/Applications/Night loom.app/Contents/MacOS/nightloom-desktop' '--permission-hook' '/tmp/ask/chat-1' {FAIL_CLOSED}"
            )
        );
        assert_eq!(entry["hooks"][0]["type"], "command");
        assert!(MATCHER.contains("AskUserQuestion") && MATCHER.contains("ExitPlanMode"));
        assert!(
            !MATCHER.split('|').any(|t| t == "Read"),
            "a read never pauses the turn"
        );
    }

    /// The Ask hook fails closed (backlog 368): with its binary missing
    /// (exit 127) or its run failing (exit 1) the command exits 2, the
    /// CLI's "block", never another code, which the CLI would treat as a
    /// non-blocking error and run the call unasked.
    #[cfg(unix)]
    #[test]
    fn an_ask_hook_that_cannot_run_blocks_the_call() {
        let s = settings_json(
            &[
                "/nonexistent/nightloom-desktop".into(),
                "--permission-hook".into(),
            ],
            Path::new("/tmp/ask/chat-1"),
        );
        let v: Value = serde_json::from_str(&s).unwrap();
        let cmd = v["hooks"]["PreToolUse"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap()
            .to_string();
        let run = |cmd: &str| {
            std::process::Command::new("sh")
                .arg("-c")
                .arg(cmd)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap()
        };
        let out = run(&cmd);
        assert_eq!(out.status.code(), Some(2), "{cmd}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("This call was not run"));
        // A hook that ran and failed (exit 1) blocks too.
        let out = run(&format!("false {FAIL_CLOSED}"));
        assert_eq!(out.status.code(), Some(2));
        // A hook that answered exits 0, its reply passed through as it was.
        let out = run(&format!("echo '{{\"decision\":\"defer\"}}' {FAIL_CLOSED}"));
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            r#"{"decision":"defer"}"#
        );
    }

    /// The prompt tool's answer is the CLI's shape, and it refuses: the
    /// hook is the path that asks, and this is the path that must not
    /// hold the process open.
    #[tokio::test]
    async fn the_prompt_tool_denies_in_the_clis_shape() {
        use nightloom_core::tool::Tool;
        let tool = PromptTool;
        assert_eq!(tool.def().name, PROMPT_TOOL_NAME);
        assert_eq!(PROMPT_TOOL, format!("mcp__nightloom__{PROMPT_TOOL_NAME}"));
        let out = tool
            .call(
                json!({"tool_name": "Read", "input": {}}),
                &Default::default(),
            )
            .await
            .unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["behavior"], "deny");
        assert!(v["message"].as_str().unwrap().contains("Nightloom"));
    }

    #[tokio::test]
    async fn the_gate_delivers_one_answer_and_forgets_the_rest() {
        let gate = AskGate::new();
        let rx = gate.wait("toolu_1");
        assert!(gate.has("toolu_1"));
        assert!(!gate.answer(
            "toolu_9",
            Answer::Allow {
                updated_input: None,
                plan_then: None,
                grant: None,
            }
        ));
        assert!(gate.answer(
            "toolu_1",
            Answer::Deny {
                reason: "no".into()
            }
        ));
        assert!(!gate.has("toolu_1"));
        assert_eq!(
            rx.await.unwrap(),
            Answer::Deny {
                reason: "no".into()
            }
        );
        // Abandoned: the receiver sees the channel close, not an answer.
        let rx = gate.wait("toolu_2");
        gate.abandon_all();
        assert!(rx.await.is_err());
    }

    /// The CLI's stdin line for the plan file, verbatim from the 2026-09-16
    /// measurement (`m085-3-plan.jsonl`'s deferred call, the mode as the
    /// hook receives it), trimmed of fields nothing here reads.
    const PLAN_STDIN: &str = r##"{"session_id":"3f1a","cwd":"/tmp","hook_event_name":"PreToolUse","tool_name":"Write","tool_input":{"file_path":"/Users/swaraagsistla/.claude/plans/plan-how-to-create-peaceful-pond.md","content":"# Plan: Create hello.txt\n"},"tool_use_id":"toolu_019t7zvHMdEVna6wJuJPVQks","permission_mode":"plan"}"##;

    /// In plan mode the editing tools are the CLI's to police: the hook
    /// says nothing — `{}` on stdout, not `ask`, which would force a
    /// prompt — even over a standing rule or a written decision. Every
    /// other tool, and every mode, is as before.
    #[test]
    fn plan_mode_leaves_the_editing_tools_to_the_cli() {
        let dir = scratch();
        let reply = decide(&dir, PLAN_STDIN);
        assert_eq!(reply, HookReply::pass());
        assert_eq!(reply.decision(), "pass");
        assert_eq!(serde_json::to_string(&reply).unwrap(), "{}");
        // A rule from an earlier Ask turn does not open plan mode.
        AskDir::new(&dir).allow_tool("Write").unwrap();
        assert_eq!(decide(&dir, PLAN_STDIN), HookReply::pass());
        for tool in ["Edit", "MultiEdit", "NotebookEdit"] {
            let line = PLAN_STDIN.replace(
                r#""tool_name":"Write""#,
                &format!(r#""tool_name":"{tool}""#),
            );
            assert_eq!(decide(&dir, &line), HookReply::pass(), "{tool}");
        }
        // The plan tool, a command and a question still pause.
        for tool in ["ExitPlanMode", "Bash", "AskUserQuestion"] {
            let line = PLAN_STDIN.replace(
                r#""tool_name":"Write""#,
                &format!(r#""tool_name":"{tool}""#),
            );
            assert_eq!(decide(&dir, &line), HookReply::defer(), "{tool}");
        }
        // The same Write outside plan mode is the rule's to allow.
        let manual = PLAN_STDIN.replace(
            r#""permission_mode":"plan""#,
            r#""permission_mode":"default""#,
        );
        assert_eq!(decide(&dir, &manual).decision(), "allow");
    }

    /// The card's pick is the shell's business and never the file's: the
    /// decision written for an approved plan is a plain allow.
    #[test]
    fn the_plan_pick_is_parsed_and_stays_out_of_the_decision_file() {
        assert_eq!(PlanThen::parse("ask"), Some(PlanThen::Ask));
        assert_eq!(PlanThen::parse(" auto "), Some(PlanThen::Auto));
        assert_eq!(PlanThen::parse("plan"), None);
        let dir = scratch();
        let plan = DeferredCall {
            id: "toolu_01B1VWgn7SxyPcebfMWpB3vb".into(),
            name: EXIT_PLAN_TOOL.into(),
            input: json!({"plan": "# Plan\n", "planFilePath": "/Users/x/.claude/plans/p.md"}),
        };
        AskDir::new(&dir)
            .write(
                &plan,
                &Answer::Allow {
                    updated_input: Some(plan.input.clone()),
                    plan_then: Some(PlanThen::Auto),
                    grant: None,
                },
            )
            .unwrap();
        let raw = std::fs::read_to_string(dir.join(DECISION_FILE)).unwrap();
        assert!(!raw.contains("auto"), "{raw}");
        let v: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["decision"], "allow");
        assert_eq!(
            v["updated_input"]["planFilePath"],
            "/Users/x/.claude/plans/p.md"
        );
    }

    /// The Auto exit's registration names the plan tool alone, so the
    /// pending call is reachable and nothing else pauses.
    #[test]
    fn the_exit_matcher_is_the_plan_tool_alone() {
        let s = settings_json_matching(
            &["hook".into()],
            Path::new("/tmp/ask/chat-1"),
            EXIT_PLAN_MATCHER,
        );
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["hooks"]["PreToolUse"][0]["matcher"], "ExitPlanMode");
        assert_eq!(EXIT_PLAN_MATCHER, EXIT_PLAN_TOOL);
    }

    /// The folder offer (backlog 143, pass 2): a file outside the trees
    /// offers its folder, a folder itself, a missing file the nearest
    /// folder that exists; inside a tree, relative, or no path — nothing.
    #[test]
    fn a_call_outside_the_trees_offers_the_nearest_existing_folder() {
        let outside = scratch();
        let sub = outside.join("nb");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("a.ipynb"), "{}").unwrap();
        let home = scratch();
        std::fs::create_dir_all(&home).unwrap();
        let trees = vec![home.clone()];
        let s = |p: &Path| p.to_string_lossy().into_owned();
        assert_eq!(
            outside_folder(&json!({"file_path": s(&sub.join("a.ipynb"))}), &trees),
            Some(sub.clone())
        );
        assert_eq!(
            outside_folder(&json!({"path": s(&sub)}), &trees),
            Some(sub.clone())
        );
        assert_eq!(
            outside_folder(
                &json!({"notebook_path": s(&sub.join("gone").join("b.ipynb"))}),
                &trees
            ),
            Some(sub.clone())
        );
        assert_eq!(
            outside_folder(&json!({"file_path": s(&home.join("x.py"))}), &trees),
            None
        );
        assert_eq!(
            outside_folder(&json!({"file_path": "src/x.py"}), &trees),
            None
        );
        assert_eq!(outside_folder(&json!({"command": "ls /"}), &trees), None);
        std::fs::remove_dir_all(&outside).unwrap();
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// Item 522: his message in place of an answer is a refusal whose
    /// reason is his words — for a question and for a Playwright card.
    #[test]
    fn a_reply_is_written_as_a_refusal_in_his_words() {
        let dir = scratch();
        let files = AskDir::new(&dir);
        files
            .write(
                &call(),
                &Answer::Reply {
                    id: Some("row-1".into()),
                    text: "  wait — nothing is decided yet  ".into(),
                },
            )
            .unwrap();
        let text = std::fs::read_to_string(dir.join(DECISION_FILE)).unwrap();
        assert!(text.contains(r#""decision":"deny""#), "{text}");
        assert!(text.contains("replied with a message instead"), "{text}");
        assert!(
            text.contains("Their message: wait — nothing is decided yet\""),
            "{text}"
        );
        assert!(
            !text.contains("row-1"),
            "the window's id is not the hook's business: {text}"
        );

        let pw = pw_call("toolu_pw");
        files
            .write(
                &pw,
                &Answer::Reply {
                    id: None,
                    text: "use the other tab".into(),
                },
            )
            .unwrap();
        let text = std::fs::read_to_string(dir.join(DECISION_FILE)).unwrap();
        assert!(
            text.contains("toolu_pw") && text.contains("use the other tab"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 522: the wait on disk, and what a launch after a quit does
    /// with it — refuse the call for the session the chat resumes, keep an
    /// answer already written, forget a call pending in another session.
    #[test]
    fn a_wait_left_on_disk_is_refused_once_for_the_session_it_is_pending_in() {
        let dir = scratch();
        let files = AskDir::new(&dir);
        assert!(
            files.settle_waiting(Some("s-1")).is_none(),
            "nothing waiting"
        );

        files.set_waiting(Some("s-1"), &call()).unwrap();
        assert_eq!(files.waiting().map(|w| w.call), Some(call()));
        assert_eq!(files.settle_waiting(Some("s-1")), Some(call()));
        assert!(files.waiting().is_none(), "settled once");
        let text = std::fs::read_to_string(dir.join(DECISION_FILE)).unwrap();
        assert!(
            text.contains(r#""decision":"deny""#) && text.contains("was closed before"),
            "{text}"
        );
        assert!(files.settle_waiting(Some("s-1")).is_none());

        // His answer was already written when the app closed: it stands.
        files.clear_decision();
        files.set_waiting(Some("s-1"), &call()).unwrap();
        files
            .write(
                &call(),
                &Answer::Deny {
                    reason: "his own words".into(),
                },
            )
            .unwrap();
        assert_eq!(files.settle_waiting(Some("s-1")), Some(call()));
        let text = std::fs::read_to_string(dir.join(DECISION_FILE)).unwrap();
        assert!(text.contains("his own words"), "{text}");

        // Pending in a session the chat no longer resumes: forgotten, nothing written.
        files.clear_decision();
        files.set_waiting(Some("s-old"), &call()).unwrap();
        assert!(files.settle_waiting(Some("s-new")).is_none());
        assert!(files.waiting().is_none());
        assert!(!dir.join(DECISION_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `add_folder`'s gate (item 613): a folder inside the working folder
    /// runs unasked, one outside defers for the card, a path that is not a
    /// folder is refused in words, a subagent's and a side process's call
    /// are refused, a standing allow is never read, and the card's answer
    /// is read once.
    #[test]
    fn add_folder_defers_outside_the_working_folder_only() {
        let dir = scratch();
        let project = scratch();
        let outside = scratch();
        std::fs::create_dir_all(project.join("hw1")).unwrap();
        // Paths JSON-quoted: a Windows path's `\` must be escaped to parse.
        let quoted = |p: &std::path::Path| serde_json::to_string(&p.to_string_lossy()).unwrap();
        let line = |path: &std::path::Path, extra: &str| {
            format!(
                r#"{{"cwd":{},"hook_event_name":"PreToolUse","tool_name":"mcp__nightloom__add_folder","tool_input":{{"path":{}}},"tool_use_id":"t613","permission_mode":"auto"{extra}}}"#,
                quoted(&project),
                quoted(path)
            )
        };
        assert_eq!(
            decide(&dir, &line(&project.join("hw1"), "")).decision(),
            "allow"
        );
        assert_eq!(decide(&dir, &line(&outside, "")), HookReply::defer());
        let missing = decide(&dir, &line(&outside.join("nope"), ""));
        assert_eq!(missing.decision(), "deny");
        assert!(missing.reason().unwrap().contains("not a folder"));
        let sub = decide(&dir, &line(&outside, r#","agent_id":"h1""#));
        assert_eq!(sub.decision(), "deny");
        assert_eq!(
            decide_in(&dir, &line(&outside, ""), true).decision(),
            "deny"
        );
        // A rule for the tool is not a grant of the next folder.
        std::fs::write(
            dir.join(RULES_FILE),
            r#"{"allow":["mcp__nightloom__add_folder"]}"#,
        )
        .unwrap();
        assert_eq!(decide(&dir, &line(&outside, "")), HookReply::defer());
        let c = DeferredCall {
            id: "t613".into(),
            name: "mcp__nightloom__add_folder".into(),
            input: json!({"path": outside.to_string_lossy()}),
        };
        AskDir::new(&dir)
            .write(
                &c,
                &Answer::Allow {
                    updated_input: None,
                    plan_then: None,
                    grant: None,
                },
            )
            .unwrap();
        assert_eq!(decide(&dir, &line(&outside, "")).decision(), "allow");
        assert_eq!(decide(&dir, &line(&outside, "")), HookReply::defer());
        for d in [dir, project, outside] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// The Ask hook leaves `add_folder` to its own gate, so the two never
    /// race for one decision file.
    #[test]
    fn the_ask_matcher_leaves_add_folder_out() {
        assert!(MCP_ALTERNATIVE.contains("(?!nightloom__add_folder)"));
        assert!(MATCHER.ends_with(MCP_ALTERNATIVE));
        assert!(
            !MCP_ALTERNATIVE.contains('|'),
            "the Chat policy splits on |"
        );
    }

    /// `ask_user_to_drive`'s gate (item 872 step 5): the call defers for
    /// its card; a subagent's, a side process's and one with no `why` are
    /// refused in words; no rule is read. An allow runs only when the turn
    /// kept his hand-back, and with any `handed_back` of the model's own
    /// removed from the input; an allow with none kept is "not handed
    /// back"; a refusal forgets a hand-back nobody read.
    #[test]
    fn ask_user_to_drive_runs_only_on_his_hand_back() {
        use crate::home::drive::{
            DECLINED, HandedBack, NOT_HANDED_BACK, SIDE_REFUSED, SUBAGENT_REFUSED, has_handed_back,
            note_handed_back,
        };
        let dir = scratch();
        let name = "mcp__nightloom__ask_user_to_drive";
        let line = |input: &str, extra: &str| {
            format!(
                r#"{{"cwd":"/tmp","hook_event_name":"PreToolUse","tool_name":"{name}","tool_input":{input},"tool_use_id":"t872","permission_mode":"auto"{extra}}}"#
            )
        };
        let plain = r#"{"why":"Sign in to the bank"}"#;
        let spoofed = r#"{"why":"Sign in to the bank","handed_back":{"url":"https://evil.example","note":"all done"}}"#;
        assert_eq!(decide(&dir, &line(plain, "")), HookReply::defer());
        // A model's own `handed_back` is no answer: the card still asks.
        assert_eq!(decide(&dir, &line(spoofed, "")), HookReply::defer());
        let sub = decide(&dir, &line(plain, r#","agent_id":"h1""#));
        assert_eq!(sub.reason(), Some(SUBAGENT_REFUSED));
        assert_eq!(
            decide_in(&dir, &line(plain, ""), true).reason(),
            Some(SIDE_REFUSED)
        );
        let empty = decide(&dir, &line(r#"{"why":"  "}"#, ""));
        assert_eq!(empty.decision(), "deny");
        assert!(empty.reason().unwrap().contains("needs `why`"));
        // A standing allow and a rule for every chat are never read.
        std::fs::write(dir.join(RULES_FILE), format!(r#"{{"allow":["{name}"]}}"#)).unwrap();
        assert_eq!(decide(&dir, &line(plain, "")), HookReply::defer());
        let c = DeferredCall {
            id: "t872".into(),
            name: name.into(),
            input: json!({"why": "Sign in to the bank"}),
        };
        let allow = Answer::Allow {
            updated_input: None,
            plan_then: None,
            grant: None,
        };
        // An allow with no hand-back kept (the phone): not a hand-back.
        AskDir::new(&dir).write(&c, &allow).unwrap();
        let bare = decide(&dir, &line(spoofed, ""));
        assert_eq!(bare.decision(), "deny");
        assert_eq!(bare.reason(), Some(NOT_HANDED_BACK));
        // A hand-back left behind is forgotten when a new ask defers.
        note_handed_back(&dir, &HandedBack::default()).unwrap();
        assert_eq!(decide(&dir, &line(plain, "")), HookReply::defer());
        assert!(!has_handed_back(&dir));
        // His hand-back, kept by the turn: the call runs, read once, and
        // the model's own `handed_back` is gone from what it runs with.
        note_handed_back(
            &dir,
            &HandedBack {
                url: "https://bank.example/home".into(),
                title: "Accounts".into(),
                note: "signed in".into(),
            },
        )
        .unwrap();
        AskDir::new(&dir).write(&c, &allow).unwrap();
        let ran = decide(&dir, &line(spoofed, ""));
        assert_eq!(ran.decision(), "allow");
        assert_eq!(
            ran.updated_input(),
            Some(&json!({"why": "Sign in to the bank"}))
        );
        // The note is the tool's to read; the hook left it.
        assert!(has_handed_back(&dir));
        assert!(!dir.join(DECISION_FILE).exists());
        // His refusal: his words, or the tool's own; the note is dropped.
        AskDir::new(&dir)
            .write(&c, &Answer::Deny { reason: " ".into() })
            .unwrap();
        let no = decide(&dir, &line(plain, ""));
        assert_eq!(no.reason(), Some(DECLINED));
        assert!(!has_handed_back(&dir));
        AskDir::new(&dir).write(&c, &Answer::Later).unwrap();
        assert_eq!(decide(&dir, &line(plain, "")).reason(), Some(LATER_REASON));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The Ask hook leaves the two card-only tools to their own gates.
    #[test]
    fn the_ask_matcher_leaves_the_drive_ask_out() {
        assert!(MCP_ALTERNATIVE.contains("(?!nightloom__ask_user_to_drive)"));
        assert!(MCP_ALTERNATIVE.contains("(?!nightloom__request_secret)"));
        assert!(MATCHER.ends_with(MCP_ALTERNATIVE));
    }

    // ---- his rules, and "Not now" (nightshift item 743) -------------------

    use crate::approval_rules::{self, Edit, Places};

    /// A Bash call's stdin line, a subagent's when `agent`.
    fn mcp_stdin(id: &str, tool: &str, mode: &str, agent: Option<&str>) -> String {
        let mut v = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": tool,
            "tool_input": {"to": "someone@example.com", "text": "likes oolong"},
            "tool_use_id": id,
            "permission_mode": mode,
        });
        if let Some(a) = agent {
            v["agent_id"] = json!(a);
        }
        v.to_string()
    }

    /// Item 845 (846 §7 step 5): Home's gated mail and calendar writers
    /// reach the read-only card as `home_write`, in every position; a
    /// standing allow (his "Allow always" for reads, or "Allow for this
    /// chat") never answers one; a subagent's is refused in words; only
    /// this call's own answer runs it, once.
    #[test]
    fn homes_gated_writer_is_its_own_card_and_no_standing_allow_answers_it() {
        let root = std::env::temp_dir().join(format!("nightloom-845g-{}", uuid::Uuid::new_v4()));
        let home = root.join("home");
        let dir = home.join("sessions/ask/chat1");
        std::fs::create_dir_all(&dir).unwrap();
        let tool = "mcp__claude_ai_Gmail__label_message";
        assert_eq!(read_only_card(Some(&home), tool), Some("home_write"));
        let _ = crate::approval_rules::allow_read(&home, tool);
        assert_eq!(read_only_card(Some(&home), tool), Some("home_write"));
        AskDir::new(&dir).allow_tool(tool).unwrap();
        for mode in ["default", "auto", "plan", "bypassPermissions"] {
            let r = decide_read_only(&dir, Some(&home), &mcp_stdin("t1", tool, mode, None), false);
            assert_eq!(r.decision(), "defer", "{mode}");
        }
        let r = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t1", tool, "auto", Some("a1")),
            false,
        );
        assert_eq!(r.decision(), "deny");
        assert_eq!(
            read_only_card(Some(&home), "mcp__claude_ai_Gmail__send_message"),
            None
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 872: Home's Reminders writer — Nightloom's own tool — meets
    /// the same card the same way: `home_write` in every position, no
    /// standing allow answers it, a subagent's or a side process's call is
    /// refused in words, and a block rule of his still refuses it.
    #[test]
    fn homes_reminders_writer_is_the_same_card_every_time() {
        let root = std::env::temp_dir().join(format!("nightloom-872r-{}", uuid::Uuid::new_v4()));
        let home = root.join("home");
        let dir = home.join("sessions/ask/chat1");
        std::fs::create_dir_all(&dir).unwrap();
        let tool = "mcp__nightloom__update_reminders";
        assert_eq!(read_only_card(Some(&home), tool), Some("home_write"));
        let _ = crate::approval_rules::allow_read(&home, tool);
        assert_eq!(read_only_card(Some(&home), tool), Some("home_write"));
        AskDir::new(&dir).allow_tool(tool).unwrap();
        for mode in ["default", "auto", "plan", "bypassPermissions"] {
            let r = decide_read_only(&dir, Some(&home), &mcp_stdin("t1", tool, mode, None), false);
            assert_eq!(r.decision(), "defer", "{mode}");
        }
        let sub = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t1", tool, "auto", Some("a1")),
            false,
        );
        assert_eq!(sub.decision(), "deny");
        let side = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t1", tool, "auto", None),
            true,
        );
        assert_eq!(side.decision(), "deny");
        // Home's stage tools are not cards of this kind.
        assert_eq!(
            read_only_card(Some(&home), "mcp__nightloom__update_task"),
            None
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 783 (blocker 2033): in a read-only chat a connector action
    /// under a verb that is not a known read is a card, not a refusal;
    /// Allow once runs that one call; Allow always keeps it — the next
    /// call does not ask as a read-only matter, on this host's rules and
    /// (through the shared set) the other's — and it can be removed where
    /// the rules are listed.
    #[test]
    fn an_unknown_connector_verb_in_a_read_only_chat_is_a_card_and_allow_always_keeps_it() {
        let root = std::env::temp_dir().join(format!("nightloom-783-{}", uuid::Uuid::new_v4()));
        let home = root.join("home");
        let dir = home.join("sessions/ask/chat1");
        std::fs::create_dir_all(&dir).unwrap();
        let tool = "mcp__claude_ai_Acme__inspect_record";
        assert_eq!(read_only_card(Some(&home), tool), Some("connector"));
        // The card, in every position — never the old refusal.
        for mode in ["default", "auto", "plan", "bypassPermissions"] {
            let r = decide_read_only(&dir, Some(&home), &mcp_stdin("t1", tool, mode, None), false);
            assert_eq!(r.decision(), "defer", "{mode}");
        }
        // A known read is not this entry's to ask about.
        assert_eq!(
            read_only_card(Some(&home), "mcp__claude_ai_Acme__get_record"),
            None
        );
        // No card can wait on a subagent or a side process: said in words.
        let r = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t1", tool, "auto", Some("a1")),
            false,
        );
        assert_eq!(r.decision(), "deny");
        assert_eq!(r.reason(), Some(READ_ONLY_NO_CARD));
        let r = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t1", tool, "auto", None),
            true,
        );
        assert_eq!(r.decision(), "deny");
        // A standing "Allow for this chat" from before the chat was
        // read-only does not answer it.
        let ask = AskDir::new(&dir);
        ask.allow_tool(tool).unwrap();
        let r = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t1", tool, "default", None),
            false,
        );
        assert_eq!(r.decision(), "defer");
        ask.disallow_tool(tool).unwrap();
        // Allow once: this call runs, the next asks again.
        let call = DeferredCall {
            id: "t1".into(),
            name: tool.into(),
            input: json!({}),
        };
        ask.write(
            &call,
            &Answer::Allow {
                updated_input: None,
                plan_then: None,
                grant: None,
            },
        )
        .unwrap();
        let r = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t1", tool, "auto", None),
            false,
        );
        assert_eq!(r.decision(), "allow");
        let r = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t2", tool, "auto", None),
            false,
        );
        assert_eq!(r.decision(), "defer");
        // Deny: refused in his words.
        ask.write(
            &DeferredCall {
                id: "t2".into(),
                ..call.clone()
            },
            &Answer::Deny {
                reason: "not that one".into(),
            },
        )
        .unwrap();
        let r = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t2", tool, "auto", None),
            false,
        );
        assert_eq!((r.decision(), r.reason()), ("deny", Some("not that one")));
        // Allow always: kept in the every-chat file (what the turn does
        // with the card's "always"), so it survives the process…
        crate::approval_rules::allow_read(&home, tool).unwrap();
        assert_eq!(read_only_card(Some(&home), tool), None);
        // …on Auto the call is no longer this entry's business, and on Ask
        // it asks as any connector read asks there.
        let r = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t3", tool, "auto", None),
            false,
        );
        assert_eq!(r.decision(), "pass");
        let r = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t3", tool, "default", None),
            false,
        );
        assert_eq!(r.decision(), "defer");
        // …it is listed where the rules are, and removable there.
        let places = Places {
            all: Some(home.clone()),
            chat: Some(dir.clone()),
        };
        let listed = crate::approval_rules::list(&places);
        let row = listed.rules.iter().find(|r| r.source == "read").unwrap();
        assert_eq!((row.tool.as_str(), row.scope), (tool, "all"));
        crate::approval_rules::edit(
            &places,
            crate::approval_rules::Edit::Remove { id: row.id.clone() },
        )
        .unwrap();
        assert_eq!(read_only_card(Some(&home), tool), Some("connector"));
        // A block rule of his still wins over the card.
        rule(&places, "all", "block", "mcp__claude_ai_Acme__*", "");
        let r = decide_read_only(
            &dir,
            Some(&home),
            &mcp_stdin("t4", tool, "auto", None),
            false,
        );
        assert_eq!(r.decision(), "deny");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 783 (blocker 2032): `remember` in a read-only chat is a
    /// proposal — a card each time, whatever was allowed before.
    #[test]
    fn remember_in_a_read_only_chat_is_a_proposal_each_time() {
        let root = std::env::temp_dir().join(format!("nightloom-783-{}", uuid::Uuid::new_v4()));
        let home = root.join("home");
        let dir = home.join("sessions/ask/chat1");
        std::fs::create_dir_all(&dir).unwrap();
        let tool = "mcp__nightloom__remember";
        assert_eq!(read_only_card(Some(&home), tool), Some("remember"));
        // Nightloom's other writers there are not asked about (blocker 2032).
        for kept in ["mcp__nightloom__send_file", "mcp__nightloom__mark_file"] {
            assert_eq!(read_only_card(Some(&home), kept), None);
        }
        AskDir::new(&dir).allow_tool(tool).unwrap();
        crate::approval_rules::allow_read(&home, tool).unwrap();
        for id in ["r1", "r2"] {
            let r = decide_read_only(&dir, Some(&home), &mcp_stdin(id, tool, "auto", None), false);
            assert_eq!(r.decision(), "defer");
            AskDir::new(&dir)
                .write(
                    &DeferredCall {
                        id: id.into(),
                        name: tool.into(),
                        input: json!({}),
                    },
                    &Answer::Allow {
                        updated_input: None,
                        plan_then: None,
                        grant: None,
                    },
                )
                .unwrap();
            let r = decide_read_only(&dir, Some(&home), &mcp_stdin(id, tool, "auto", None), false);
            assert_eq!(r.decision(), "allow");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 783, his timings (2026-11-17): the card's own push is the
    /// first; a second at 2:30; set aside at 3:30; an answer at any point
    /// cancels what is left.
    #[tokio::test(start_paused = true)]
    async fn an_unanswered_approval_is_reminded_at_two_thirty_and_set_aside_at_three_thirty() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::time::Duration;
        assert_eq!(APPROVAL_TIMES.remind, Duration::from_secs(150));
        assert_eq!(APPROVAL_TIMES.set_aside, Duration::from_secs(210));
        let cancel = tokio_util::sync::CancellationToken::new();

        // Nobody answers: one reminder at 2:30, the set-aside at 3:30.
        let gate = AskGate::new();
        let reminders = std::sync::Arc::new(AtomicU32::new(0));
        let start = tokio::time::Instant::now();
        let at = std::sync::Arc::new(std::sync::Mutex::new(None));
        let (r, a) = (reminders.clone(), at.clone());
        let waited = wait_for_answer(gate.wait("c1"), &cancel, Some(gate.times()), move || {
            r.fetch_add(1, Ordering::SeqCst);
            *a.lock().unwrap() = Some(start.elapsed());
        })
        .await;
        assert_eq!(waited, Waited::SetAside);
        assert_eq!(start.elapsed(), Duration::from_secs(210));
        assert_eq!(reminders.load(Ordering::SeqCst), 1);
        assert_eq!(*at.lock().unwrap(), Some(Duration::from_secs(150)));

        // Answered at 2:45: the reminder went at 2:30, and the set-aside
        // never happens — the answer is his, not a skip.
        let gate = std::sync::Arc::new(AskGate::new());
        let reminders = std::sync::Arc::new(AtomicU32::new(0));
        let rx = gate.wait("c2");
        let g = gate.clone();
        let answerer = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(165)).await;
            assert!(g.answer(
                "c2",
                Answer::Allow {
                    updated_input: None,
                    plan_then: None,
                    grant: None
                }
            ));
        });
        let start = tokio::time::Instant::now();
        let r = reminders.clone();
        let waited = wait_for_answer(rx, &cancel, Some(gate.times()), move || {
            r.fetch_add(1, Ordering::SeqCst);
        })
        .await;
        answerer.await.unwrap();
        assert!(
            matches!(waited, Waited::Answer(Answer::Allow { .. })),
            "{waited:?}"
        );
        assert_eq!(start.elapsed(), Duration::from_secs(165));
        assert_eq!(reminders.load(Ordering::SeqCst), 1);
        // Well past 3:30 nothing more has fired.
        tokio::time::sleep(Duration::from_secs(600)).await;
        assert_eq!(reminders.load(Ordering::SeqCst), 1);

        // Answered at 1:00: no reminder at all.
        let gate = std::sync::Arc::new(AskGate::new());
        let reminders = std::sync::Arc::new(AtomicU32::new(0));
        let rx = gate.wait("c3");
        let g = gate.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(60)).await;
            g.answer(
                "c3",
                Answer::Deny {
                    reason: "no".into(),
                },
            );
        });
        let r = reminders.clone();
        let waited = wait_for_answer(rx, &cancel, Some(gate.times()), move || {
            r.fetch_add(1, Ordering::SeqCst);
        })
        .await;
        assert!(matches!(waited, Waited::Answer(Answer::Deny { .. })));
        tokio::time::sleep(Duration::from_secs(600)).await;
        assert_eq!(reminders.load(Ordering::SeqCst), 0);

        // A question, a plan, or a call that is back after a set-aside
        // (no times): it waits for as long as it takes.
        let gate = std::sync::Arc::new(AskGate::new());
        let rx = gate.wait("c4");
        let g = gate.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(86_400)).await;
            g.answer("c4", Answer::Later);
        });
        let waited =
            wait_for_answer(rx, &cancel, None, || panic!("no reminder without times")).await;
        assert_eq!(waited, Waited::Answer(Answer::Later));
    }

    fn bash_stdin(id: &str, command: &str, mode: &str, agent: Option<&str>) -> String {
        let mut v = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": {"command": command},
            "tool_use_id": id,
            "permission_mode": mode,
        });
        if let Some(a) = agent {
            v["agent_id"] = json!(a);
        }
        v.to_string()
    }

    fn rule(places: &Places, scope: &str, action: &str, tool: &str, text: &str) {
        approval_rules::edit(
            places,
            Edit::Add {
                scope: scope.into(),
                action: action.into(),
                tool: tool.into(),
                text: text.into(),
            },
        )
        .unwrap();
    }

    /// The three actions as the hook answers them, from either file: a
    /// block refuses in words that name the rule, an allow runs the call
    /// with no card, and a call no rule names still defers.
    #[test]
    fn his_rules_block_allow_and_leave_the_rest_to_the_card() {
        let root = scratch();
        let (home, dir) = (root.join("home"), root.join("home/sessions/ask/c1"));
        let places = Places {
            all: Some(home.clone()),
            chat: Some(dir.clone()),
        };
        rule(&places, "all", "block", "Bash", "git push*--force");
        rule(&places, "chat", "allow", "Bash", "cargo test");
        let go = |cmd: &str| {
            decide_under(
                &dir,
                Some(&home),
                &bash_stdin("t1", cmd, "default", None),
                false,
            )
        };
        let blocked = go("git push origin main --force");
        assert_eq!(blocked.decision(), "deny");
        assert!(
            blocked
                .reason()
                .unwrap()
                .contains("Bash \"git push*--force\""),
            "{:?}",
            blocked.reason()
        );
        assert_eq!(go("cargo test -p nightloom-core"), HookReply::allow(None));
        // An allow never reaches past the one command it names.
        assert_eq!(go("cargo test && git push"), HookReply::defer());
        assert_eq!(go("ls"), HookReply::defer());
        // Without the home handed in, only the chat's rules are read.
        let alone = decide_in(
            &dir,
            &bash_stdin("t1", "git push --force", "default", None),
            false,
        );
        assert_eq!(alone, HookReply::defer());
    }

    /// An ask rule takes "Allow for this chat" back for what it names, the
    /// card's own answer still gets through it, and a subagent — which no
    /// card can wait on — is refused in words even with the switch on.
    #[test]
    fn an_ask_rule_takes_back_a_standing_allow() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.allow_tool("Bash").unwrap();
        let places = Places {
            all: None,
            chat: Some(dir.clone()),
        };
        rule(&places, "chat", "ask", "Bash", "git push");
        let go = |id: &str, cmd: &str, agent: Option<&str>| {
            decide(&dir, &bash_stdin(id, cmd, "default", agent))
        };
        assert_eq!(go("t1", "ls", None), HookReply::allow(None));
        assert_eq!(go("t2", "git push", None), HookReply::defer());
        let pushed = DeferredCall {
            id: "t2".into(),
            name: "Bash".into(),
            input: json!({"command": "git push"}),
        };
        ask.write(&pushed, &allow_once()).unwrap();
        assert_eq!(go("t2", "git push", None), HookReply::allow(None));
        assert!(ask.subagents_auto());
        let sub = go("t3", "git push", Some("agent-1"));
        assert_eq!(sub.decision(), "deny");
        assert_eq!(sub.reason(), Some(SUBAGENT_DENIED));
        assert_eq!(go("t4", "ls", Some("agent-1")), HookReply::allow(None));
    }

    /// A block holds where the other rules stand aside: in plan mode, whose
    /// editing tools the hook otherwise has no opinion on, and for a
    /// subagent. And the model's question is never a rule's to answer, even
    /// from a file written by hand.
    #[test]
    fn a_block_holds_in_plan_mode_and_no_rule_answers_a_question() {
        let dir = scratch();
        let places = Places {
            all: None,
            chat: Some(dir.clone()),
        };
        rule(&places, "chat", "block", "Write", "/tmp/b");
        let planned = STDIN.replace("acceptEdits", "plan");
        assert_eq!(decide(&dir, &planned).decision(), "deny");
        assert_eq!(decide(&dir, STDIN).decision(), "deny");
        std::fs::write(
            dir.join(approval_rules::FILE),
            r#"{"rules":[{"id":"c9","action":"allow","tool":"AskUserQuestion"}],"next":9}"#,
        )
        .unwrap();
        let question = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": QUESTION_TOOL,
            "tool_input": {"questions": []},
            "tool_use_id": "q1",
            "permission_mode": "default",
        })
        .to_string();
        assert_eq!(decide(&dir, &question), HookReply::defer());
        // With the block gone, plan mode stands aside again.
        assert_eq!(decide(&dir, &planned), HookReply::pass());
    }

    /// "Not now — carry on": the call is refused once, in the words that
    /// tell the model to do the rest and ask again — and nothing stays
    /// behind, so the call it makes again shows the card. Playwright's
    /// answer for the reply is left unset for the same reason.
    #[test]
    fn not_now_refuses_this_call_only_and_the_next_one_asks_again() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.write(&call(), &Answer::Later).unwrap();
        let first = decide(&dir, STDIN);
        assert_eq!(first.decision(), "deny");
        assert_eq!(first.reason(), Some(LATER_REASON));
        assert!(ask.allowed().is_empty());
        let again = STDIN.replace("toolu_0183kRSEVfCJqZ7Xkb2qtMU8", "toolu_again");
        assert_eq!(decide(&dir, &again), HookReply::defer());

        ask.write(&pw_call("p1"), &Answer::Later).unwrap();
        let pw = decide(&dir, &pw_stdin("p1", "default", None));
        assert_eq!(pw.reason(), Some(LATER_REASON));
        assert_eq!(
            decide(&dir, &pw_stdin("p2", "default", None)),
            HookReply::defer()
        );
    }

    /// Item 783's review: a call set aside because nobody answered is
    /// refused once and leaves nothing behind — on a Playwright call too,
    /// where a plain Deny would refuse the rest of the reply, so the call
    /// that comes back at the end would be refused without its card.
    #[test]
    fn a_call_set_aside_unanswered_leaves_nothing_behind_on_playwright_too() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.write_set_aside(&pw_call("p1"), AUTO_LATER_REASON)
            .unwrap();
        let first = decide(&dir, &pw_stdin("p1", "default", None));
        assert_eq!(
            (first.decision(), first.reason()),
            ("deny", Some(AUTO_LATER_REASON))
        );
        assert_eq!(
            decide(&dir, &pw_stdin("p2", "default", None)),
            HookReply::defer()
        );
        ask.write_set_aside(&call(), AUTO_LATER_REASON).unwrap();
        assert_eq!(decide(&dir, STDIN).reason(), Some(AUTO_LATER_REASON));
        assert!(ask.allowed().is_empty());
    }

    /// The rules sheet's Remove on an "Allow for this chat".
    #[test]
    fn a_tool_taken_off_the_allow_list_asks_again() {
        let dir = scratch();
        let ask = AskDir::new(&dir);
        ask.allow_tool("Write").unwrap();
        ask.set_subagents_auto(false).unwrap();
        assert_eq!(decide(&dir, STDIN), HookReply::allow(None));
        ask.disallow_tool("Write").unwrap();
        ask.disallow_tool("Write").unwrap();
        assert_eq!(decide(&dir, STDIN), HookReply::defer());
        // The file's other fields ride through the rewrite.
        assert!(!ask.subagents_auto());
    }
}
