//! Helpers on another engine (nightshift item 1216, slice 1, 2026-12-09).
//!
//! His words (item 1216): "in the future i might want like any sort of
//! model (chatgpt, gemini, claude, openrouter, etc.) to be calling any
//! other thru subagents." Slice 1 (design
//! `notes/runner-design/1216-design-2026-12-09.md`): a **Claude** chat
//! calls a helper that runs on ChatGPT, Gemini or an OpenRouter model.
//!
//! **How.** The checkpoint fork's route ([`super::fork`]): three more
//! helper types on the chat's `--agents` roster — [`CHATGPT_AGENT`],
//! [`GEMINI_AGENT`], [`OPENROUTER_AGENT`]. The brief hook sees the spawn,
//! runs the other engine's one-shot CLI itself and answers the spawn with
//! `deny` carrying the report, which the model reads as the Agent call's
//! result (blocker 287). The command lines (measured 2026-12-09, the build
//! report has the streams):
//!
//! - ChatGPT: `codex exec --json --ephemeral -s read-only
//!   --skip-git-repo-check [-m <default>]` — his ChatGPT plan, nothing
//!   written to his Codex history.
//! - Gemini: `agy -p <task> --output-format stream-json --model
//!   gemini-4-hydrogen-low --mode plan` — his Google quota; Antigravity
//!   keeps the conversation in its own history (no ephemeral flag).
//! - OpenRouter: `claude -p` with `ANTHROPIC_BASE_URL` at OpenRouter, the
//!   key as `ANTHROPIC_AUTH_TOKEN` and an **empty** `CLAUDE_CONFIG_DIR`
//!   (without it the CLI sends his Max login and OpenRouter answers 401 —
//!   measured 2026-12-06); `--tools Read,Grep,Glob`, `--max-turns`
//!   [`OPENROUTER_MAX_TURNS`], `--max-budget-usd` [`OPENROUTER_MAX_USD`]
//!   (blocker 2617). Real money from his OpenRouter credits. The model, the
//!   cap and the turn limit are his Settings → Tuning values, read at each
//!   spawn (item 1246, [`crate::tuning`]); these constants are the defaults.
//!
//! **Read-only, every one** (blocker 2617): their tool calls never reach
//! Nightloom's approval card, so they get no way to change anything.
//!
//! **Never a silent stand-in.** When the engine cannot run (not installed,
//! no key, no result) the spawn is still denied, with a sentence that says
//! so — a fresh Claude helper answering in its place would look like a
//! second opinion and not be one (`tools/review.rs` makes the same point).
//!
//! **The environment is built, not inherited.** The hook runs inside the
//! chat's CLI process tree; the child gets `HOME`, `USER`, `LANG`,
//! `TMPDIR`, Nightloom's child `PATH` and only the variables its engine
//! needs — the chat's own CLI settings never leak into it, and the
//! OpenRouter key is in the child's environment alone.
//!
//! **Stop.** The child runs in its own process group; the hook kills the
//! group at the wall clock ([`CROSS_WALL_MS`]) and when its own parent (the
//! chat's CLI) goes away — Stop kills the CLI, and the hook would otherwise
//! wait out the wall clock with a helper still running.

use serde_json::{Map, Value, json};
#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Command, Stdio};
#[cfg(unix)]
use std::sync::mpsc;
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

/// The helper type that runs on ChatGPT (Codex).
pub const CHATGPT_AGENT: &str = "chatgpt";
/// The helper type that runs on Gemini (Antigravity).
pub const GEMINI_AGENT: &str = "gemini";
/// The helper type that runs on an OpenRouter model.
pub const OPENROUTER_AGENT: &str = "openrouter";
/// `ask_engine`'s name for Claude on his Max plan (slice 2). Its turn cap
/// is his Tuning turn limit (the same CLI as OpenRouter's helper).
pub const CLAUDE_AGENT: &str = "claude";

/// Gemini's helper model (the cheapest effort of the one family `agy
/// models` lists, 2026-12-09).
pub const GEMINI_MODEL: &str = "gemini-4-hydrogen-low";
/// OpenRouter's helper model (blocker 2617's default; measured working as
/// a Claude Code process 2026-12-06, $0.045 a small task). The default of
/// [`crate::tuning::Tuning::openrouter_model`].
pub const OPENROUTER_MODEL: &str = "z-ai/glm-5.3";
/// OpenRouter's Anthropic-shaped endpoint.
pub const OPENROUTER_BASE: &str = "https://openrouter.ai/api";
/// The dollar cap on one OpenRouter helper, checked against Claude Code's
/// own estimate (blocker 2617). Raised from 0.25 to 2.50 on 2026-12-10:
/// the estimate runs 4.6-5.8x OpenRouter's real bill (three real runs
/// billed $0.013 / $0.178 / $0.089), so $2.50 is about $0.50 of credits
/// (`notes/runner-design/2617-measure-report-2026-12-10.md`). The default of
/// [`crate::tuning::Tuning::openrouter_cap_usd`].
pub const OPENROUTER_MAX_USD: f64 = 2.50;
/// The turn cap on one OpenRouter helper (blocker 2617). Raised from 12 to
/// 40 on 2026-12-10: the longest measured run took 19 turns (same report).
/// The default of [`crate::tuning::Tuning::openrouter_max_turns`].
pub const OPENROUTER_MAX_TURNS: u32 = 40;
/// How many times Claude Code's estimate exceeds OpenRouter's bill, for the
/// cost line (measured 2026-12-10: 4.6-5.8x; 5 is the round figure).
const OPENROUTER_ESTIMATE_RATIO: f64 = 5.0;
/// How long the hook waits on a helper: the checkpoint fork's limit,
/// under the hook's registration timeout.
pub const CROSS_WALL_MS: u64 = super::fork::FORK_WALL_MS;
/// Where the helpers' streams are kept: beside the checkpoint forks'.
pub const CROSS_DIR: &str = super::fork::FORKS_DIR;

/// The engine a helper runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossEngine {
    ChatGpt,
    Gemini,
    OpenRouter,
    /// Claude on his Max plan (`claude -p`), a callee for ChatGPT and
    /// Gemini chats only (slice 2, `ask_engine`): a Claude chat has its own
    /// Agent tool, so it is never on the roster.
    Claude,
}

impl CrossEngine {
    /// The roster's three (a Claude chat's helper types).
    pub const ALL: [CrossEngine; 3] = [Self::ChatGpt, Self::Gemini, Self::OpenRouter];
    /// Every engine `ask_engine` can call (slice 2).
    pub const CALLEES: [CrossEngine; 4] =
        [Self::Claude, Self::ChatGpt, Self::Gemini, Self::OpenRouter];

    /// The engine `ask_engine`'s `engine` names.
    pub fn from_name(name: &str) -> Option<Self> {
        let n = name.trim().to_ascii_lowercase();
        Self::CALLEES.into_iter().find(|e| e.agent_type() == n)
    }

    /// The `subagent_type` that asks for it.
    pub fn agent_type(self) -> &'static str {
        match self {
            Self::ChatGpt => CHATGPT_AGENT,
            Self::Gemini => GEMINI_AGENT,
            Self::OpenRouter => OPENROUTER_AGENT,
            Self::Claude => CLAUDE_AGENT,
        }
    }

    /// What he and the model call it.
    pub fn label(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::Gemini => "Gemini",
            Self::OpenRouter => "OpenRouter",
            Self::Claude => "Claude",
        }
    }

    fn from_type(t: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.agent_type() == t)
    }

    /// Who pays: the line's opening words.
    fn payer(self) -> &'static str {
        match self {
            Self::ChatGpt => "his ChatGPT plan quota",
            Self::Gemini => "his Google (Antigravity) quota",
            Self::OpenRouter => "OpenRouter credits (real money)",
            Self::Claude => "his Claude Max plan quota",
        }
    }
}

/// The engine a spawn asks for, when it is one of these.
pub fn cross_spawn(fields: &Map<String, Value>) -> Option<CrossEngine> {
    fields
        .get("subagent_type")
        .and_then(Value::as_str)
        .and_then(CrossEngine::from_type)
}

/// What a helper may do (item 1216 slice 3, 2026-12-14): read and report
/// (slices 1–2, the default), or also edit files and run commands in the
/// chat's folder — each such call on his approval card first
/// ([`super::cross_gate`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Read,
    Write,
}

impl Mode {
    /// `ask_engine`'s `mode` argument (absent or anything else: read).
    pub fn from_name(name: Option<&str>) -> Self {
        match name.map(|n| n.trim().to_ascii_lowercase()).as_deref() {
            Some("write") => Self::Write,
            _ => Self::Read,
        }
    }

    /// A Claude chat's Agent call asks for write mode by the prompt's
    /// first line, `mode: write` (the rules layer says so, `prompt.rs`): the
    /// roster's words are part of every chat's cached prefix, and no hold
    /// covers them yet (blocker 2693). Returns the mode and the task
    /// without that line.
    pub fn from_prompt(prompt: &str) -> (Self, &str) {
        let t = prompt.trim_start();
        let (first, rest) = t.split_once('\n').unwrap_or((t, ""));
        let f = first.trim().to_ascii_lowercase().replace(' ', "");
        if f == "mode:write" {
            (Self::Write, rest)
        } else {
            (Self::Read, prompt)
        }
    }
}

/// The environment variable a write helper's driver (ChatGPT's, Gemini's)
/// reads its gate folder from ([`super::cross_gate`]).
pub const GATE_ENV: &str = "NIGHTLOOM_HELPER_GATE";

/// Why pick one of them (the rules layer's words, `prompt.rs`).
pub const CROSS_WHY: &str = "it runs on another company's model — a different prior, read-only, \
     starting cold with only the brief and your task";

/// The roster entries for `--agents`, beside the checkpoint helper's. The
/// `prompt` is what a fresh spawn would get if the hook never ran (a CLI
/// without Nightloom's hook): it says so rather than pretend.
///
/// Item 1246: the OpenRouter entry names no model and no cap. Both are his
/// Settings → Tuning values, and the roster is part of every chat's prompt
/// prefix: a number here would make each change of his rewrite the cache
/// of every chat at its next turn. The helper's report names the model it
/// ran on, and its cost line the cap.
pub fn roster_entries() -> Map<String, Value> {
    let mut out = Map::new();
    for engine in CrossEngine::ALL {
        let (who, extra) = match engine {
            CrossEngine::ChatGpt => (
                "ChatGPT (OpenAI, through Codex)".to_string(),
                "Uses his ChatGPT plan, no money.",
            ),
            CrossEngine::Gemini => (
                format!("Gemini ({GEMINI_MODEL}, through Antigravity)"),
                "Uses his Google quota, no money.",
            ),
            CrossEngine::OpenRouter => (
                "an OpenRouter model (his pick in Settings)".to_string(),
                "Costs real money (capped per call): only when another lab's view is worth it.",
            ),
            // Never on the roster (`ALL` has three).
            CrossEngine::Claude => continue,
        };
        out.insert(
            engine.agent_type().into(),
            json!({
                "description": format!(
                    "A helper that runs on {who}, not Claude: {CROSS_WHY}. Read-only — it reads \
                     files and reports, never edits. Pick it for a second opinion from a different \
                     model, or a task that model is known to be better at; not for small lookups \
                     (it starts cold). {extra} Its report comes back as this call's result."
                ),
                "prompt": format!(
                    "You were meant to run on {} through Nightloom, and that did not happen. Say \
                     so in one sentence and stop; do not do the task as a stand-in.",
                    engine.label()
                ),
            }),
        );
    }
    out
}

/// One helper's command line, built but not run.
#[derive(Clone, PartialEq)]
pub struct Launch {
    pub engine: CrossEngine,
    pub binary: PathBuf,
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    /// The model, when known before the run (ChatGPT's comes from the
    /// cached model list; Gemini's is fixed; OpenRouter's is fixed).
    pub model: Option<String>,
    /// A folder made for this run alone (OpenRouter's empty config dir),
    /// removed when the run ends.
    pub scratch: Option<PathBuf>,
    /// The key the child carries (OpenRouter's), scrubbed from its stream,
    /// its stderr and the report.
    pub secret: Option<String>,
    /// The cap and turn limit this run was given (OpenRouter's flags), for
    /// the words that name them afterwards.
    pub limits: Limits,
    /// Ends the stream file's name ([`task_key`]), so the chat's window can
    /// find the file its Agent row is reading (slice 2's live rows).
    pub key: Option<String>,
    /// Write mode (slice 3): Nightloom's own binary, which the run hands the
    /// gate — a Claude-shaped helper as its `PreToolUse` hook
    /// ([`super::cross_gate::hook_settings`]), a driver by [`GATE_ENV`].
    /// `None`: read-only.
    pub write: Option<PathBuf>,
}

/// The OpenRouter helper's cap and turn limit for one run: his Settings →
/// Tuning values when it was launched (item 1246).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub cap_usd: f64,
    pub max_turns: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            cap_usd: OPENROUTER_MAX_USD,
            max_turns: OPENROUTER_MAX_TURNS,
        }
    }
}

impl Limits {
    pub fn of(t: &crate::tuning::Tuning) -> Self {
        Self {
            cap_usd: t.openrouter_cap_usd,
            max_turns: t.openrouter_max_turns,
        }
    }
}

/// Names only for the environment: a value may be a key.
impl std::fmt::Debug for Launch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Launch")
            .field("engine", &self.engine)
            .field("binary", &self.binary)
            .field("argv", &self.argv)
            .field("env", &self.env.iter().map(|(k, _)| k).collect::<Vec<_>>())
            .field("cwd", &self.cwd)
            .field("model", &self.model)
            .field("scratch", &self.scratch)
            .field("limits", &self.limits)
            .field("key", &self.key)
            .field("write", &self.write)
            .finish()
    }
}

/// The variables every child keeps from the hook's environment.
const KEPT_ENV: [&str; 4] = ["HOME", "USER", "LANG", "TMPDIR"];

pub(crate) fn base_env() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = KEPT_ENV
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v)))
        .collect();
    env.push((
        "PATH".into(),
        super::child_path().to_string_lossy().into_owned(),
    ));
    env
}

/// The task as the helper gets it: the chat's brief (when there is one
/// and the task does not already carry it), the read-only line, the task.
pub fn helper_prompt(brief: Option<&str>, task: &str) -> String {
    helper_prompt_mode(brief, task, Mode::Read)
}

/// [`helper_prompt`] for `mode`: a write helper is told each change waits
/// for the user's approval.
pub fn helper_prompt_mode(brief: Option<&str>, task: &str, mode: Mode) -> String {
    let mut out = String::new();
    if let Some(b) = brief.map(str::trim).filter(|b| !b.is_empty())
        && !task.trim_start().starts_with(super::brief::BRIEF_OPEN)
    {
        out.push_str(b);
        out.push_str("\n\n");
    }
    out.push_str(match mode {
        Mode::Read => {
            "You are a read-only helper called from another assistant's chat: read what you need and \
             report; do not edit files or run anything that changes them. Your final message is the \
             report it receives.\n\n"
        }
        Mode::Write => {
            "You are a helper called from another assistant's chat, working in its folder. You may \
             edit files and run commands to do the task; each edit or command waits for the user's \
             approval, and a refused one did not run — do not try it another way. Your final \
             message is the report it receives: say what you changed and what was refused.\n\n"
        }
    });
    out.push_str(task.trim());
    out
}

/// ChatGPT's default model from Nightloom's cached Codex list
/// (`~/.nightloom/codex-models.json`, `is_default`).
fn codex_default_model() -> Option<String> {
    let path = crate::codex::models::cache_path()?;
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    v.as_array()?
        .iter()
        .find(|m| m.get("is_default").and_then(Value::as_bool) == Some(true))
        .and_then(|m| m.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The command line for `engine`, or the sentence that says why it cannot
/// run. `claude` is the chat's own CLI binary (for OpenRouter); `key` is
/// OpenRouter's key, read by the caller (the hook reads Nightloom's store);
/// `t` his tuning, read by the caller at the spawn (item 1246).
pub fn launch(
    engine: CrossEngine,
    prompt: &str,
    cwd: &Path,
    claude: &str,
    key: Option<&str>,
    t: &crate::tuning::Tuning,
) -> Result<Launch, String> {
    launch_mode(engine, prompt, cwd, claude, key, t, None)
}

/// [`launch`] in write mode when `write` names Nightloom's own binary (the
/// gate's hook or the engine's driver). A Claude-shaped helper gets the
/// editing tools and Bash; the gate's hook is added by the run, which
/// knows the gate folder.
pub fn launch_mode(
    engine: CrossEngine,
    prompt: &str,
    cwd: &Path,
    claude: &str,
    key: Option<&str>,
    t: &crate::tuning::Tuning,
    write: Option<&Path>,
) -> Result<Launch, String> {
    if let Some(exe) = write {
        match engine {
            CrossEngine::ChatGpt | CrossEngine::Gemini => {
                return super::cross_drive::launch_write(engine, prompt, cwd, exe, t);
            }
            CrossEngine::OpenRouter | CrossEngine::Claude => {
                let mut l = launch_mode(engine, prompt, cwd, claude, key, t, None)?;
                let at = l
                    .argv
                    .iter()
                    .position(|a| a == "Read,Grep,Glob")
                    .ok_or_else(|| "the helper's tool list was not found".to_string())?;
                l.argv[at] = WRITE_TOOLS.into();
                l.argv.push("--permission-mode".into());
                l.argv.push("default".into());
                l.write = Some(exe.to_path_buf());
                return Ok(l);
            }
        }
    }
    let mut env = base_env();
    let limits = Limits::of(t);
    match engine {
        CrossEngine::ChatGpt => {
            let binary =
                crate::codex::status::find_binary(&crate::codex::status::configured_binary())
                    .ok_or_else(|| "Codex (ChatGPT's CLI) is not installed".to_string())?;
            let model = codex_default_model();
            let mut argv: Vec<String> = [
                "exec",
                "--json",
                "--ephemeral",
                "-s",
                "read-only",
                "--skip-git-repo-check",
                // His `~/.codex/config.toml` (MCP servers, profiles) stays
                // out; the login in `~/.codex/auth.json` is still used
                // (measured, review finding 3).
                "--ignore-user-config",
            ]
            .map(String::from)
            .to_vec();
            if let Some(m) = &model {
                argv.push("-m".into());
                argv.push(m.clone());
            }
            argv.push("-C".into());
            argv.push(cwd.to_string_lossy().into_owned());
            argv.push(prompt.to_string());
            // The private install's own `rg` (as `codex::client` does).
            if let Some(dir) = binary.parent().and_then(|b| b.parent()) {
                let tools = dir.join("codex-path");
                if tools.is_dir()
                    && let Some(p) = env.iter_mut().find(|(k, _)| k == "PATH")
                {
                    p.1 = format!("{}:{}", tools.display(), p.1);
                }
            }
            Ok(Launch {
                engine,
                binary,
                argv,
                env,
                cwd: cwd.to_path_buf(),
                model,
                scratch: None,
                secret: None,
                limits,
                key: None,
                write: None,
            })
        }
        CrossEngine::Gemini => {
            let binary =
                crate::gemini::status::find_binary(&crate::gemini::status::configured_binary())
                    .ok_or_else(|| "the Antigravity CLI (Gemini's) is not installed".to_string())?;
            let argv = vec![
                "-p".into(),
                prompt.to_string(),
                "--output-format".into(),
                "stream-json".into(),
                "--model".into(),
                GEMINI_MODEL.into(),
                "--mode".into(),
                "plan".into(),
            ];
            Ok(Launch {
                engine,
                binary,
                argv,
                env,
                cwd: cwd.to_path_buf(),
                model: Some(GEMINI_MODEL.into()),
                scratch: None,
                secret: None,
                limits,
                key: None,
                write: None,
            })
        }
        CrossEngine::OpenRouter => {
            let key = key
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .ok_or_else(|| {
                    "no OpenRouter key at ~/.config/openrouter/key (a chat's secret card can keep a copy there)"
                        .to_string()
                })?;
            let scratch = std::env::temp_dir().join(format!(
                "nightloom-cross-{}-{}",
                std::process::id(),
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
            ));
            std::fs::create_dir_all(&scratch)
                .map_err(|e| format!("could not make the helper's config folder: {e}"))?;
            env.push((
                "CLAUDE_CONFIG_DIR".into(),
                scratch.to_string_lossy().into_owned(),
            ));
            env.push(("ANTHROPIC_BASE_URL".into(), OPENROUTER_BASE.into()));
            env.push(("ANTHROPIC_AUTH_TOKEN".into(), key.to_string()));
            env.push(("ANTHROPIC_API_KEY".into(), String::new()));
            let argv = vec![
                "-p".into(),
                prompt.to_string(),
                "--model".into(),
                t.openrouter_model.clone(),
                "--output-format".into(),
                "stream-json".into(),
                "--verbose".into(),
                "--tools".into(),
                "Read,Grep,Glob".into(),
                "--strict-mcp-config".into(),
                // No settings file at all — a project's
                // `.claude/settings*.json` could set `env` (another base URL,
                // the key sent elsewhere) or hooks (review finding 4).
                "--setting-sources".into(),
                String::new(),
                "--max-turns".into(),
                limits.max_turns.to_string(),
                "--max-budget-usd".into(),
                t.cap_words(),
                "--no-session-persistence".into(),
            ];
            Ok(Launch {
                engine,
                binary: PathBuf::from(super::resolve_binary(claude)),
                argv,
                env,
                cwd: cwd.to_path_buf(),
                model: Some(t.openrouter_model.clone()),
                scratch: Some(scratch),
                secret: Some(key.to_string()),
                limits,
                key: None,
                write: None,
            })
        }
        CrossEngine::Claude => {
            // His Max plan: the CLI's own login (no key, no base URL), no
            // settings file, no MCP server, the three reading tools; the
            // turn cap is his Tuning turn limit.
            let argv = vec![
                "-p".into(),
                prompt.to_string(),
                "--output-format".into(),
                "stream-json".into(),
                "--verbose".into(),
                "--tools".into(),
                "Read,Grep,Glob".into(),
                "--strict-mcp-config".into(),
                "--setting-sources".into(),
                String::new(),
                "--max-turns".into(),
                limits.max_turns.to_string(),
                "--no-session-persistence".into(),
            ];
            Ok(Launch {
                engine,
                binary: PathBuf::from(super::resolve_binary(claude)),
                argv,
                env,
                cwd: cwd.to_path_buf(),
                model: None,
                scratch: None,
                secret: None,
                limits,
                key: None,
                write: None,
            })
        }
    }
}

/// A write helper's tools (Claude-shaped): the reading three, the editing
/// two and Bash — each of the last three behind the gate's hook.
pub const WRITE_TOOLS: &str = "Read,Grep,Glob,Edit,Write,Bash";

/// A short, stable name for a task: the stream file ends with it, and the
/// window computes the same from the Agent row's prompt to find the file.
pub fn task_key(task: &str) -> String {
    // FNV-1a, 32 bits: stable across builds (unlike `DefaultHasher`).
    let mut h: u32 = 0x811c_9dc5;
    for b in task.trim().bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

/// Where the hook reads OpenRouter's key: the copy item 1217 keeps for
/// scripts (`secret_keep`, his click). Never the keychain from the hook — a
/// keychain read from a process whose signature differs from the item's
/// can raise a password prompt on his screen (credentials.rs: "a denied
/// prompt after a re-signed build"), and nothing proves the hook's is the
/// same (review finding 6).
pub const OPENROUTER_KEY_FILE: &str = ".config/openrouter/key";

/// OpenRouter's key from [`OPENROUTER_KEY_FILE`] under `home`.
pub fn key_from_file(home: &Path) -> Option<String> {
    std::fs::read_to_string(home.join(OPENROUTER_KEY_FILE))
        .ok()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

/// Whether the chat's roster carries these helpers: the chat runs with
/// fork helpers on (`CLAUDE_CODE_FORK_SUBAGENT=1`, set beside `--agents`
/// by `spec.rs`, inherited by the hook) or its fork spec's argv names
/// `--agents`.
pub fn on_roster(fork_env: Option<&str>, spec_argv: Option<&[String]>) -> bool {
    fork_env == Some("1") || spec_argv.is_some_and(|a| a.iter().any(|w| w == "--agents"))
}

/// The answer when the chat has fork helpers off (no roster): the type
/// was asked for anyway.
pub fn off_roster(engine: CrossEngine) -> String {
    refusal(
        engine,
        "this chat has fork helpers switched off, so helpers on other engines are off too",
    )
}

/// A scratch config folder older than this is a leftover (a hook killed
/// before it could remove its own).
pub const STALE_SCRATCH: Duration = Duration::from_secs(24 * 60 * 60);
/// The scratch folders' name prefix.
const SCRATCH_PREFIX: &str = "nightloom-cross-";

/// Remove `nightloom-cross-*` folders under `tmp` older than `age`.
pub fn sweep_scratch(tmp: &Path, age: Duration) {
    let Ok(entries) = std::fs::read_dir(tmp) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|d| d > age);
        if old
            && name.to_string_lossy().starts_with(SCRATCH_PREFIX)
            && !name.to_string_lossy().starts_with("nightloom-cross-test-")
            && e.path().is_dir()
        {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// How a helper's run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossEnd {
    /// Its final line arrived.
    Done,
    /// The wall clock ran out; the group was killed.
    Timeout,
    /// The chat's CLI went away (Stop); the group was killed.
    Stopped,
    /// The process exited with no final line.
    NoResult,
}

/// What the hook learned from a helper's stream.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tally {
    pub text: String,
    pub model: Option<String>,
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    pub cost_usd: Option<f64>,
    pub tool_calls: u64,
    pub is_error: bool,
    pub error: Option<String>,
    pub done: bool,
    /// The run's cap and turn limit, for the words that name them.
    pub limits: Limits,
}

impl Tally {
    /// Read one line of `engine`'s stream (shapes measured 2026-12-09).
    pub fn read(&mut self, engine: CrossEngine, line: &str) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        let n = |v: Option<&Value>, k: &str| {
            v.and_then(|v| v.get(k))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        match engine {
            CrossEngine::ChatGpt => match v.get("type").and_then(Value::as_str) {
                Some("item.completed") => {
                    let item = &v["item"];
                    match item.get("type").and_then(Value::as_str) {
                        Some("agent_message") => {
                            if let Some(t) = s(item, "text") {
                                self.text = t;
                            }
                        }
                        Some("reasoning") | None => {}
                        Some(_) => self.tool_calls += 1,
                    }
                }
                Some("turn.completed") => {
                    let u = v.get("usage");
                    self.input += n(u, "input_tokens");
                    self.cached += n(u, "cached_input_tokens");
                    self.output += n(u, "output_tokens");
                    self.done = true;
                }
                Some("turn.failed") => {
                    self.is_error = true;
                    self.error = v["error"]
                        .get("message")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    self.done = true;
                }
                // A passing `error` (Codex's "Reconnecting… 1/5") is kept as
                // the last word but fails nothing: only `turn.failed` does
                // (review finding 2).
                Some("error") => self.error = s(&v, "message"),
                _ => {}
            },
            CrossEngine::Gemini => match v.get("event").and_then(Value::as_str) {
                Some("init") => {
                    self.model = v["init"]
                        .get("model")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                }
                Some("step_update") => {
                    let st = &v["step_update"];
                    if st.get("step_type").and_then(Value::as_str) == Some("tool")
                        && st.get("state").and_then(Value::as_str) == Some("DONE")
                    {
                        self.tool_calls += 1;
                    }
                }
                Some("result") => {
                    let r = &v["result"];
                    self.text = s(r, "response").unwrap_or_default();
                    let u = r.get("usage");
                    self.input = n(u, "input_tokens");
                    self.cached = n(u, "cache_read_tokens");
                    // agy's `output_tokens` already counts the thinking
                    // (measured 2026-12-15, item 1216d: a one-word answer
                    // read output 348, thinking 346, total = input + output);
                    // `thinking_tokens` is its share, never added again.
                    self.output = n(u, "output_tokens");
                    if r.get("status").and_then(Value::as_str) != Some("SUCCESS") {
                        self.is_error = true;
                        self.error = s(r, "status");
                    }
                    self.done = true;
                }
                _ => {}
            },
            CrossEngine::OpenRouter | CrossEngine::Claude => match v
                .get("type")
                .and_then(Value::as_str)
            {
                // Claude's own model name (OpenRouter's is the one asked for).
                Some("system")
                    if engine == CrossEngine::Claude
                        && v.get("subtype").and_then(Value::as_str) == Some("init") =>
                {
                    self.model = s(&v, "model");
                }
                Some("assistant") => {
                    if let Some(blocks) = v["message"]["content"].as_array() {
                        self.tool_calls += blocks
                            .iter()
                            .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
                            .count() as u64;
                    }
                }
                Some("result") => {
                    self.text = s(&v, "result").unwrap_or_default();
                    let u = v.get("usage");
                    self.input = n(u, "input_tokens") + n(u, "cache_creation_input_tokens");
                    self.cached = n(u, "cache_read_input_tokens");
                    self.input += self.cached;
                    self.output = n(u, "output_tokens");
                    self.cost_usd = v.get("total_cost_usd").and_then(Value::as_f64);
                    if v.get("is_error").and_then(Value::as_bool) == Some(true) {
                        self.is_error = true;
                        self.error = match v.get("subtype").and_then(Value::as_str) {
                            Some("error_max_budget_usd") => {
                                Some(format!("it reached its ${:.2} cap", self.limits.cap_usd))
                            }
                            Some("error_max_turns") => {
                                Some(format!("it reached its {}-turn cap", self.limits.max_turns))
                            }
                            _ => s(&v, "subtype"),
                        };
                    }
                    self.done = true;
                }
                _ => {}
            },
        }
    }
}

/// A finished run.
#[derive(Debug, Clone, PartialEq)]
pub struct CrossOutcome {
    pub engine: CrossEngine,
    pub model: Option<String>,
    pub tally: Tally,
    pub duration_ms: u64,
    pub end: CrossEnd,
    pub stream_path: PathBuf,
    /// The last lines of the child's stderr, for a run with no result.
    pub stderr_tail: String,
    /// It ran in write mode (slice 3): the report says so.
    pub write: bool,
}

/// How long a finished helper may take to exit on its own.
#[cfg(unix)]
const EXIT_GRACE: Duration = Duration::from_secs(2);
/// How long the hook waits for a killed process to be reaped.
#[cfg(unix)]
const REAP_LIMIT: Duration = Duration::from_secs(3);

/// Wait for `child` at most `limit`; `false` when it is still running.
#[cfg(unix)]
fn reap_within(child: &mut std::process::Child, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What stands in for a secret in anything written or reported.
pub const SCRUBBED: &str = "[key removed]";

/// `text` with every copy of `secret` replaced.
pub fn scrub(text: &str, secret: Option<&str>) -> String {
    match secret.map(str::trim).filter(|k| k.len() >= 8) {
        Some(k) => text.replace(k, SCRUBBED),
        None => text.to_string(),
    }
}

#[cfg(unix)]
fn kill_group(pgid: u32) {
    // SAFETY: killpg takes plain integers and has no memory effects.
    unsafe {
        libc::killpg(pgid as libc::pid_t, libc::SIGKILL);
    }
}

#[cfg(unix)]
fn parent_pid() -> u32 {
    // SAFETY: getppid has no arguments and cannot fail.
    unsafe { libc::getppid() as u32 }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only probes.
    pid > 1 && unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

/// The extension of the file an `ask_engine` run keeps its process group
/// in, under `<chat dir>/forks/`: `<pgid> <runner pid>`, removed at its end.
pub const PGID_EXT: &str = "pgid";

/// Kill every `ask_engine` helper still running for the chat whose
/// directory is `dir` — the chat's Stop (item 1216, review of 0735e416,
/// finding 1: Codex or agy may drop a call without telling the server, and
/// the server outlives the turn). A group is killed only while its leader
/// is still the runner's child, so a stale file (a crash) never kills a
/// stranger that reused the number. Returns how many were killed.
#[cfg(unix)]
pub fn stop_helpers(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir.join(CROSS_DIR)) else {
        return 0;
    };
    let mut killed = 0;
    for path in entries.flatten().map(|e| e.path()) {
        if path.extension().and_then(|x| x.to_str()) != Some(PGID_EXT) {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut nums = text
            .split_whitespace()
            .filter_map(|w| w.parse::<u32>().ok());
        if let (Some(pgid), Some(owner)) = (nums.next(), nums.next())
            && pgid > 1
            && owner > 1
            && parent_of(pgid) == Some(owner)
        {
            kill_group(pgid);
            killed += 1;
        }
        let _ = std::fs::remove_file(&path);
    }
    killed
}

/// [`stop_helpers`] without process groups: nothing ever runs to stop.
#[cfg(not(unix))]
pub fn stop_helpers(_dir: &Path) -> usize {
    0
}

/// `pid`'s parent, by `ps` (once, at the start of a run).
#[cfg(unix)]
fn parent_of(pid: u32) -> Option<u32> {
    let out = Command::new("/bin/ps")
        .args(["-o", "ppid=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// A watcher in the helper's own process group that kills the group once
/// `owner` (the hook) is gone — for a hook killed outright, which runs no
/// code of its own to stop the helper. It dies with the group.
#[cfg(unix)]
pub fn guard(owner: u32, pgid: u32) -> std::io::Result<std::process::Child> {
    Command::new("/bin/sh")
        .arg("-c")
        .arg(format!(
            "while kill -0 {owner} 2>/dev/null; do sleep 1; done; kill -9 -{pgid}"
        ))
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(pgid as i32)
        .spawn()
}

/// Run `launch`: cross-engine helpers run in their own process group, which
/// only a unix system has, so anywhere else the hook refuses in one sentence.
#[cfg(not(unix))]
pub fn run(_dir: &Path, _launch: &Launch, _wall_ms: u64) -> std::io::Result<CrossOutcome> {
    run_until(_dir, _launch, _wall_ms, None)
}

/// [`run`] that also ends when `stop` is set (no unix: refused the same).
#[cfg(not(unix))]
pub fn run_until(
    _dir: &Path,
    _launch: &Launch,
    _wall_ms: u64,
    _stop: Option<&std::sync::atomic::AtomicBool>,
) -> std::io::Result<CrossOutcome> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "cross-engine helpers need macOS or Linux; this system cannot run one",
    ))
}

/// Run `launch` to its end (or the wall clock, or the parent's going) and
/// read its stream; the stream is written whole under `<dir>/forks/`.
/// `Err` only when the process could not start.
#[cfg(unix)]
pub fn run(dir: &Path, launch: &Launch, wall_ms: u64) -> std::io::Result<CrossOutcome> {
    run_until(dir, launch, wall_ms, None)
}

/// [`run`] that also ends — the group killed, [`CrossEnd::Stopped`] — when
/// `stop` is set: `ask_engine`'s call cancelled (Stop in a ChatGPT or Gemini
/// chat), where the server's parent stays alive (slice 2).
#[cfg(unix)]
pub fn run_until(
    dir: &Path,
    launch: &Launch,
    wall_ms: u64,
    stop: Option<&std::sync::atomic::AtomicBool>,
) -> std::io::Result<CrossOutcome> {
    let out = run_inner(dir, launch, wall_ms, stop);
    if let Some(s) = &launch.scratch {
        let _ = std::fs::remove_dir_all(s);
    }
    out
}

#[cfg(unix)]
fn run_inner(
    dir: &Path,
    launch: &Launch,
    wall_ms: u64,
    stop: Option<&std::sync::atomic::AtomicBool>,
) -> std::io::Result<CrossOutcome> {
    let forks = dir.join(CROSS_DIR);
    std::fs::create_dir_all(&forks)?;
    static RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stamp = format!(
        "{}-{}-{}",
        chrono::Local::now().format("%Y%m%dT%H%M%S%.3f"),
        std::process::id(),
        RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let tag = match &launch.key {
        Some(k) => format!("{}-{k}", launch.engine.agent_type()),
        None => launch.engine.agent_type().to_string(),
    };
    let stream_path = forks.join(format!("{stamp}-{tag}.jsonl"));
    let stderr_path = forks.join(format!("{stamp}-{tag}.stderr.txt"));
    let mut stream = std::fs::File::create(&stream_path)?;

    let mut cmd = Command::new(&launch.binary);
    // Write mode (slice 3): the run's gate folder, beside its stream — a
    // Claude-shaped helper's hook is registered on it, a driver reads it.
    let gate = launch
        .write
        .as_ref()
        .map(|_| super::cross_gate::gate_for(&stream_path));
    if let (Some(exe), Some(g)) = (&launch.write, &gate) {
        std::fs::create_dir_all(g)?;
        if matches!(launch.engine, CrossEngine::OpenRouter | CrossEngine::Claude) {
            cmd.arg("--settings").arg(super::cross_gate::hook_settings(
                exe,
                g,
                launch.engine.agent_type(),
            ));
        }
    }
    cmd.args(&launch.argv)
        .current_dir(&launch.cwd)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&stderr_path)?)
        .process_group(0);
    for (k, v) in &launch.env {
        cmd.env(k, v);
    }
    if let Some(g) = &gate {
        cmd.env(GATE_ENV, g);
    }
    // The chat's CLI is the hook's parent, or its grandparent when the hook
    // runs under a shell: either going means Stop.
    let parent = parent_pid();
    let grandparent = parent_of(parent).filter(|&g| g > 1);
    let started = Instant::now();
    let mut child = cmd.spawn()?;
    let pgid = child.id();
    let mut watcher = guard(std::process::id(), pgid).ok();
    // An `ask_engine` run (a stop flag) names its group beside its stream,
    // so the chat's Stop can kill it even when the engine never sends
    // `notifications/cancelled` ([`stop_helpers`]; review of 0735e416).
    let pgid_file = stop.map(|_| forks.join(format!("{stamp}-{tag}.{PGID_EXT}")));
    if let Some(f) = &pgid_file {
        let _ = std::fs::write(f, format!("{pgid} {}", std::process::id()));
    }
    let stdout = child.stdout.take();
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        if let Some(out) = stdout {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        }
    });

    let deadline = started + Duration::from_millis(wall_ms);
    let mut tally = Tally {
        limits: launch.limits,
        ..Tally::default()
    };
    let mut end = CrossEnd::NoResult;
    loop {
        let now = Instant::now();
        if now >= deadline {
            kill_group(pgid);
            end = CrossEnd::Timeout;
            break;
        }
        if parent_pid() != parent
            || grandparent.is_some_and(|g| !alive(g))
            || stop.is_some_and(|s| s.load(std::sync::atomic::Ordering::Relaxed))
        {
            kill_group(pgid);
            end = CrossEnd::Stopped;
            break;
        }
        match rx.recv_timeout((deadline - now).min(Duration::from_secs(1))) {
            Ok(line) => {
                let line = scrub(&line, launch.secret.as_deref());
                let _ = writeln!(stream, "{line}");
                tally.read(launch.engine, &line);
                if tally.done {
                    // The answer is in: stop reading. A grandchild still
                    // holding stdout must not turn a finished run into a
                    // timeout (review of 5fedb7fb, finding 1).
                    end = CrossEnd::Done;
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // A finished helper gets a moment to exit on its own; then the whole
    // group goes, every time — nothing it started outlives the hook — and
    // every wait is bounded, so the hook never runs into the CLI's own
    // hook timeout (which would re-run the spawn as a plain helper).
    if end == CrossEnd::Done {
        reap_within(&mut child, EXIT_GRACE);
    }
    kill_group(pgid);
    if let Some(f) = &pgid_file {
        let _ = std::fs::remove_file(f);
    }
    // Nothing waits on the gate any more: its cards go with it.
    if let Some(g) = &gate {
        let _ = std::fs::remove_dir_all(g);
    }
    reap_within(&mut child, REAP_LIMIT);
    if let Some(w) = watcher.as_mut() {
        let _ = w.kill();
        reap_within(w, REAP_LIMIT);
    }
    let _ = stream.flush();
    let stderr_tail = std::fs::read_to_string(&stderr_path)
        .map(|t| {
            let lines: Vec<&str> = t.lines().filter(|l| !l.trim().is_empty()).collect();
            scrub(
                &lines[lines.len().saturating_sub(3)..].join("\n"),
                launch.secret.as_deref(),
            )
        })
        .unwrap_or_default();
    if let Some(key) = launch.secret.as_deref()
        && let Ok(text) = std::fs::read_to_string(&stderr_path)
        && text.contains(key)
    {
        let _ = std::fs::write(&stderr_path, scrub(&text, Some(key)));
    }
    Ok(CrossOutcome {
        engine: launch.engine,
        model: tally.model.clone().or_else(|| launch.model.clone()),
        tally,
        duration_ms: started.elapsed().as_millis() as u64,
        end,
        stream_path,
        stderr_tail,
        write: launch.write.is_some(),
    })
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The closing cost line: who paid, then the figures.
pub fn cost_line(o: &CrossOutcome) -> String {
    let t = &o.tally;
    let paid = match (o.engine, t.cost_usd) {
        // Claude Code's own estimate (`costBasis: "unknown"` for a model it
        // does not know, measured 2026-12-09) — not OpenRouter's bill, and
        // what `--max-budget-usd` is checked against. It runs about 5x the
        // bill (measured 2026-12-10), so the line shows the bill-scale figure.
        (CrossEngine::OpenRouter, Some(usd)) => {
            format!(
                "≈ ${:.2} of OpenRouter credits (Claude Code's estimate ÷ {OPENROUTER_ESTIMATE_RATIO}, \
                 measured 2026-12-10; the ${:.2} cap is on the estimate)",
                usd / OPENROUTER_ESTIMATE_RATIO,
                t.limits.cap_usd
            )
        }
        (e, _) => e.payer().to_string(),
    };
    format!(
        "[cost: {paid} — {} tokens in ({} cached), {} out; {} tool call{}; {} s]",
        thousands(t.input),
        thousands(t.cached),
        thousands(t.output),
        t.tool_calls,
        if t.tool_calls == 1 { "" } else { "s" },
        o.duration_ms / 1000
    )
}

/// The tool result's text for the model: a lead, the helper's words, the
/// cost line last.
pub fn report(o: &CrossOutcome) -> String {
    let who = match &o.model {
        Some(m) => format!("{} ({m})", o.engine.label()),
        None => format!("{} (its default model)", o.engine.label()),
    };
    let body = match o.end {
        CrossEnd::Done if !o.tally.is_error => format!(
            "{who} helper done (Nightloom): this {} ran on {who}{}, {}; \
             what follows is its report. The call is complete; do not spawn it again.\n\n{}",
            // A Claude helper is `ask_engine`'s (slice 2), called from a
            // ChatGPT or Gemini chat: "not Claude" would be false there.
            if o.engine == CrossEngine::Claude {
                "call"
            } else {
                "Agent call"
            },
            if o.engine == CrossEngine::Claude {
                ""
            } else {
                ", not Claude"
            },
            if o.write {
                "in write mode (each edit or command on the user's approval card)"
            } else {
                "read-only"
            },
            if o.tally.text.trim().is_empty() {
                "(the helper returned no text)"
            } else {
                o.tally.text.trim()
            }
        ),
        CrossEnd::Done => format!(
            "{who} helper failed (Nightloom): it ended in an error ({}). {}Its stream is on disk \
             at {}; do not spawn it again — report what is known and what is not.",
            o.tally.error.as_deref().unwrap_or("no reason given"),
            if o.tally.text.trim().is_empty() {
                String::new()
            } else {
                format!("Its last words: {} ", o.tally.text.trim())
            },
            o.stream_path.display()
        ),
        CrossEnd::Timeout => format!(
            "{who} helper stopped (Nightloom): it ran {} minutes and was stopped at its wall-clock \
             limit before it reported. Its stream is on disk at {}; do not spawn it again.",
            o.duration_ms / 60_000,
            o.stream_path.display()
        ),
        CrossEnd::Stopped => {
            format!("{who} helper stopped (Nightloom): the chat was stopped while it ran.",)
        }
        CrossEnd::NoResult => format!(
            "{who} helper ended without a report (Nightloom): it exited after {} s with no final \
             line{}. Its stream is on disk at {}; do not spawn it again.",
            o.duration_ms / 1000,
            if o.stderr_tail.is_empty() {
                String::new()
            } else {
                format!(" (its last error output: {})", o.stderr_tail)
            },
            o.stream_path.display()
        ),
    };
    format!("{body}\n\n{}", cost_line(o))
}

/// Each helper's spend, one JSON line per run, in the calling chat's
/// directory (item 1216 slice 3): the chat's telemetry of what its helpers
/// cost, read by [`spend_since`] for the message they ran under.
pub const SPEND_FILE: &str = "helper-spend.jsonl";

/// One helper run's spend.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spend {
    /// When it ended (ms since the epoch).
    pub at_ms: i64,
    pub engine: String,
    #[serde(default)]
    pub model: Option<String>,
    /// OpenRouter's bill-scale dollars (Claude Code's estimate ÷
    /// [`OPENROUTER_ESTIMATE_RATIO`]); `None` for a plan-quota helper.
    #[serde(default)]
    pub usd: Option<f64>,
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    pub write: bool,
    /// The calling Claude Code session (its hook's `session_id`), so a turn
    /// folds only its own helpers when an aside forked from it shares the
    /// folder (blocker 2694). `None` from `ask_engine`, whose server does
    /// not know its caller's thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// Append `o`'s spend to the chat's [`SPEND_FILE`].
pub fn record_spend(dir: &Path, o: &CrossOutcome) {
    record_spend_by(dir, o, None)
}

/// [`record_spend`] naming the calling session.
pub fn record_spend_by(dir: &Path, o: &CrossOutcome, by: Option<&str>) {
    let s = Spend {
        at_ms: chrono::Utc::now().timestamp_millis(),
        engine: o.engine.agent_type().into(),
        model: o.model.clone(),
        usd: match o.engine {
            CrossEngine::OpenRouter => o.tally.cost_usd.map(|u| u / OPENROUTER_ESTIMATE_RATIO),
            _ => None,
        },
        input: o.tally.input,
        cached: o.tally.cached,
        output: o.tally.output,
        write: o.write,
        by: by.filter(|b| !b.is_empty()).map(str::to_string),
    };
    if let Ok(line) = serde_json::to_string(&s) {
        use std::io::Write as _;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(SPEND_FILE))
        {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// The helper runs in `dir` that ended at or after `since_ms` (a message's
/// start): what its cost line adds.
pub fn spend_since(dir: &Path, since_ms: i64) -> Vec<Spend> {
    std::fs::read_to_string(dir.join(SPEND_FILE))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Spend>(l).ok())
        .filter(|s| s.at_ms >= since_ms)
        .collect()
}

/// Where the next fold starts (blocker 2694): the end of the chat's
/// previous turn — its newest reply, tool result or fold — so a helper that
/// ended between two turns (a Gemini chat's ticket, item 1251) counts
/// toward the next reply rather than none; `now_ms` on a chat with none.
/// Read before the turn records anything.
pub fn fold_since(events: &[nightloom_core::SessionEvent], now_ms: i64) -> i64 {
    use nightloom_core::SessionEvent as E;
    events
        .iter()
        .rev()
        .find_map(|e| match e {
            E::AssistantMessage { at, .. }
            | E::ToolResult { at, .. }
            | E::HelperSpend { at, .. } => Some(at.timestamp_millis() + 1),
            _ => None,
        })
        .map_or(now_ms, |t| t.min(now_ms))
}

/// An aside's fold mark (blocker 2694): a ChatGPT or Gemini aside shares
/// its chat's `ask_engine` folder and its runs carry no caller, so the
/// aside marks how far it took them and the chat's next turn starts after.
pub const FOLDED_FILE: &str = "helper-folded";

/// Mark the runs in `dir` up to `upto_ms` as taken by an aside.
pub fn mark_folded(dir: &Path, upto_ms: i64) {
    let _ = std::fs::write(dir.join(FOLDED_FILE), upto_ms.to_string());
}

/// [`fold_since`], past what an aside in `dir` already took.
pub fn fold_since_in(dir: &Path, events: &[nightloom_core::SessionEvent], now_ms: i64) -> i64 {
    let taken = std::fs::read_to_string(dir.join(FOLDED_FILE))
        .ok()
        .and_then(|t| t.trim().parse::<i64>().ok())
        .map_or(i64::MIN, |t| t.saturating_add(1).min(now_ms));
    fold_since(events, now_ms).max(taken)
}

/// The runs a turn folds: those in `dir` that ended at or after `since_ms`
/// and name no caller or one of `by`. An empty `by` (a turn that has no
/// session id yet) takes the untagged runs only — never an aside's.
pub fn fold_runs(dir: &Path, since_ms: i64, by: &[&str]) -> Vec<nightloom_core::HelperRun> {
    spend_since(dir, since_ms)
        .into_iter()
        .filter(|s| s.by.as_deref().is_none_or(|b| by.contains(&b)))
        .map(|s| nightloom_core::HelperRun {
            engine: s.engine,
            model: s.model,
            usd: s.usd,
            input: s.input,
            cached: s.cached,
            output: s.output,
            write: s.write,
        })
        .collect()
}

/// At a turn's end, on every engine (blocker 2694): record what its helpers
/// spent ([`fold_runs`]) on the chat's log after its last reply, where the
/// reply's cost chip reads it on the Mac and the phone. Nothing is recorded
/// when no helper ran, nor when the turn drew no reply (its last message is
/// his): no chip would show it, and the runs stay for the next turn's fold,
/// which starts at the last reply. Returns the runs recorded.
pub fn fold_into(
    session: &mut nightloom_core::Session,
    dir: &Path,
    since_ms: i64,
    by: &[&str],
) -> Vec<nightloom_core::HelperRun> {
    use nightloom_core::SessionEvent as E;
    let replied = session
        .events()
        .iter()
        .rev()
        .find_map(|e| match e {
            E::AssistantMessage { .. } => Some(true),
            E::UserMessage { .. } => Some(false),
            _ => None,
        })
        .unwrap_or(false);
    if !replied {
        return Vec::new();
    }
    let runs = fold_runs(dir, since_ms, by);
    if !runs.is_empty() {
        session.record(nightloom_core::SessionEvent::HelperSpend {
            runs: runs.clone(),
            at: chrono::Utc::now(),
        });
    }
    runs
}

/// The paid part of `runs`: OpenRouter's dollars, `None` when none was paid.
pub fn runs_usd(runs: &[nightloom_core::HelperRun]) -> Option<f64> {
    runs.iter()
        .filter_map(|r| r.usd)
        .fold(None, |a, u| Some(a.unwrap_or(0.0) + u))
}

/// The answer when the helper could not start at all.
pub fn refusal(engine: CrossEngine, why: &str) -> String {
    format!(
        "{} helper did not run (Nightloom): {why}. Nothing ran in its place; do not spawn it \
         again — do the task another way or tell the user.",
        engine.label()
    )
}

/// The hook's whole job for a cross-engine spawn: the text to deny it
/// with. `cwd` is the chat's working folder; `claude` its CLI binary;
/// `key` OpenRouter's key (read only for an OpenRouter spawn, by the
/// caller).
pub fn answer(
    dir: &Path,
    engine: CrossEngine,
    task: &str,
    cwd: &Path,
    claude: &str,
    key: Option<&str>,
) -> String {
    answer_until(dir, engine, task, cwd, claude, key, None, CROSS_WALL_MS)
}

/// [`answer`] that ends when `stop` is set (`ask_engine`, slice 2), on a
/// wall clock of `wall_ms` (a Gemini chat's is under agy's own limit).
#[allow(clippy::too_many_arguments)]
pub fn answer_until(
    dir: &Path,
    engine: CrossEngine,
    task: &str,
    cwd: &Path,
    claude: &str,
    key: Option<&str>,
    stop: Option<&std::sync::atomic::AtomicBool>,
    wall_ms: u64,
) -> String {
    answer_mode(dir, engine, task, cwd, claude, key, stop, wall_ms, None)
}

/// [`answer_until`] in write mode when `write` names Nightloom's own binary
/// (slice 3).
#[allow(clippy::too_many_arguments)]
pub fn answer_mode(
    dir: &Path,
    engine: CrossEngine,
    task: &str,
    cwd: &Path,
    claude: &str,
    key: Option<&str>,
    stop: Option<&std::sync::atomic::AtomicBool>,
    wall_ms: u64,
    write: Option<&Path>,
) -> String {
    answer_mode_by(
        dir, engine, task, cwd, claude, key, stop, wall_ms, write, None,
    )
}

/// [`answer_mode`] naming the calling Claude Code session on its spend line
/// (blocker 2694: an aside forked from the chat shares its folder).
#[allow(clippy::too_many_arguments)]
pub fn answer_mode_by(
    dir: &Path,
    engine: CrossEngine,
    task: &str,
    cwd: &Path,
    claude: &str,
    key: Option<&str>,
    stop: Option<&std::sync::atomic::AtomicBool>,
    wall_ms: u64,
    write: Option<&Path>,
    by: Option<&str>,
) -> String {
    let brief = std::fs::read_to_string(dir.join(super::brief::BRIEF_FILE)).ok();
    let mode = if write.is_some() {
        Mode::Write
    } else {
        Mode::Read
    };
    let prompt = helper_prompt_mode(brief.as_deref(), task, mode);
    sweep_scratch(&std::env::temp_dir(), STALE_SCRATCH);
    // Item 1246: his Settings → Tuning values as they are at this spawn.
    let tuning = crate::tuning::current();
    let out = match launch_mode(engine, &prompt, cwd, claude, key, &tuning, write) {
        Err(why) => refusal(engine, &why),
        Ok(mut l) => {
            // Any helper can read files, the key's included: scrub it from
            // every engine's stream and report, not only OpenRouter's.
            l.secret = key.map(str::to_string);
            // The window finds this run's stream by the task (live rows).
            l.key = Some(task_key(task));
            match run_until(dir, &l, wall_ms, stop) {
                Ok(o) => {
                    record_spend_by(dir, &o, by);
                    report(&o)
                }
                Err(e) => refusal(engine, &format!("its CLI would not start ({e})")),
            }
        }
    };
    scrub(&out, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nightloom-cross-test-{tag}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The stream `codex exec --json` printed for one small task
    /// (2026-12-09 probe, `/tmp/w1216-probe/codex1.jsonl`).
    const CODEX: &str = r#"{"type":"thread.started","thread_id":"01a25a49"}
{"type":"turn.started"}
{"type":"item.started","item":{"id":"item_0","type":"command_execution","command":"/bin/zsh -lc 'cat note.txt'","aggregated_output":"","exit_code":null,"status":"in_progress"}}
{"type":"item.completed","item":{"id":"item_0","type":"command_execution","command":"/bin/zsh -lc 'cat note.txt'","aggregated_output":"The code word is heliotrope.\n","exit_code":0,"status":"completed"}}
{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"The code word is **heliotrope**. I’m **GPT-6**."}}
{"type":"turn.completed","usage":{"input_tokens":26436,"cached_input_tokens":23808,"cache_write_input_tokens":0,"output_tokens":57,"reasoning_output_tokens":0}}"#;

    /// `agy -p … --output-format stream-json` (2026-12-09 probe, trimmed).
    const AGY: &str = r#"{"event":"init","conversation_id":"05ef","init":{"model":"gemini-4-hydrogen-low","cwd":"/tmp/w","tools":["read_file"]}}
{"event":"step_update","step_update":{"conversation_id":"05ef","step_index":2,"state":"ACTIVE","step_type":"tool","tool_name":"read_file"}}
{"event":"step_update","step_update":{"conversation_id":"05ef","step_index":2,"state":"DONE","step_type":"tool","tool_name":"read_file"}}
{"event":"step_update","step_update":{"conversation_id":"05ef","step_index":3,"state":"ACTIVE","step_type":"agent_response","text_delta":"The code word"}}
{"event":"result","result":{"conversation_id":"05ef","status":"SUCCESS","response":"The code word is `heliotrope`.\n","duration_seconds":5.9,"num_turns":1,"usage":{"input_tokens":12894,"output_tokens":266,"thinking_tokens":188,"cache_read_tokens":8567,"total_tokens":13160}}}"#;

    /// `claude -p --output-format stream-json --verbose` on OpenRouter
    /// (the 1216 test's shape: the `result` line carries OpenRouter's cost).
    const OPENROUTER: &str = r#"{"type":"system","subtype":"init","model":"z-ai/glm-5.3"}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"note.txt"}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"heliotrope"}]}}
{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"heliotrope / GLM-5.3","total_cost_usd":0.045,"usage":{"input_tokens":1200,"cache_creation_input_tokens":0,"cache_read_input_tokens":300,"output_tokens":40}}"#;

    fn tally(engine: CrossEngine, stream: &str) -> Tally {
        let mut t = Tally::default();
        for l in stream.lines() {
            t.read(engine, l);
        }
        t
    }

    /// Item 1216d (measured 2026-12-15): `agy -p` answering one word read
    /// output 348 with thinking 346 — the thinking is inside the output.
    #[test]
    fn a_gemini_helpers_thinking_is_counted_once() {
        let g = tally(
            CrossEngine::Gemini,
            r#"{"event":"result","result":{"status":"SUCCESS","response":"done\n","num_turns":1,"usage":{"input_tokens":10725,"output_tokens":348,"thinking_tokens":346,"cache_read_tokens":0,"total_tokens":11073}}}"#,
        );
        assert_eq!((g.input, g.output), (10725, 348));
        assert_eq!(g.input + g.output, 11073, "adds to agy's own total");
    }

    #[test]
    fn each_run_records_its_spend_for_the_message_it_ran_under() {
        let dir = scratch("spend");
        let mut o = CrossOutcome {
            engine: CrossEngine::OpenRouter,
            model: Some("z-ai/glm-5.3".into()),
            tally: tally(
                CrossEngine::OpenRouter,
                r#"{"type":"result","subtype":"success","is_error":false,"total_cost_usd":0.5,"result":"ok","usage":{"input_tokens":10,"output_tokens":2}}"#,
            ),
            duration_ms: 1,
            end: CrossEnd::Done,
            stream_path: PathBuf::new(),
            stderr_tail: String::new(),
            write: true,
        };
        let before = chrono::Utc::now().timestamp_millis();
        record_spend(&dir, &o);
        o.engine = CrossEngine::ChatGpt;
        record_spend(&dir, &o);
        let s = spend_since(&dir, before);
        assert_eq!(s.len(), 2);
        assert!((s[0].usd.unwrap() - 0.1).abs() < 1e-9, "bill scale");
        assert!(s[0].write && s[1].usd.is_none());
        assert!(spend_since(&dir, i64::MAX).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Blocker 2694: a turn folds its own helpers onto the log after its
    /// reply — once, only when one ran, never an aside's.
    #[test]
    fn a_turn_folds_its_own_helpers_onto_the_log_after_its_reply() {
        use nightloom_core::{Session, SessionEvent, Usage};
        let dir = scratch("fold");
        let mut o = CrossOutcome {
            engine: CrossEngine::OpenRouter,
            model: Some("z-ai/glm-5.3".into()),
            tally: tally(
                CrossEngine::OpenRouter,
                r#"{"type":"result","subtype":"success","is_error":false,"total_cost_usd":0.5,"result":"ok","usage":{"input_tokens":10,"output_tokens":2}}"#,
            ),
            duration_ms: 1,
            end: CrossEnd::Done,
            stream_path: PathBuf::new(),
            stderr_tail: String::new(),
            write: false,
        };
        let mut s = Session::new();
        // A first turn: the fold starts at the turn's start.
        let now = chrono::Utc::now().timestamp_millis();
        let since = fold_since(s.events(), now);
        assert_eq!(since, now);
        s.record_user("go");
        record_spend_by(&dir, &o, Some("main"));
        o.engine = CrossEngine::Gemini;
        record_spend_by(&dir, &o, Some("aside"));
        o.engine = CrossEngine::ChatGpt;
        record_spend_by(&dir, &o, None);
        // His message with no reply yet: nothing is recorded, the runs wait.
        assert!(fold_into(&mut s, &dir, since, &["main"]).is_empty());
        assert!(
            !s.events()
                .iter()
                .any(|e| matches!(e, SessionEvent::HelperSpend { .. }))
        );
        // No session id yet: the untagged run only, never the aside's.
        assert_eq!(
            fold_runs(&dir, since, &[])
                .iter()
                .map(|r| r.engine.as_str())
                .collect::<Vec<_>>(),
            ["chatgpt"]
        );
        s.record_assistant("m", Vec::new(), None, Usage::default());
        let runs = fold_into(&mut s, &dir, since, &["main"]);
        // Its own and the untagged one; never the aside's.
        assert_eq!(
            runs.iter().map(|r| r.engine.as_str()).collect::<Vec<_>>(),
            ["openrouter", "chatgpt"]
        );
        assert!((runs_usd(&runs).unwrap() - 0.1).abs() < 1e-9);
        // A plan helper adds no dollars.
        assert_eq!(runs_usd(&runs[1..]), None);
        let Some(SessionEvent::HelperSpend { runs: logged, .. }) = s.events().last() else {
            panic!("no helper_spend after the reply: {:?}", s.events().last());
        };
        assert_eq!(logged, &runs);
        // The next turn starts after the last one ended: nothing again, and
        // no event when no helper ran.
        let next = fold_since(s.events(), i64::MAX);
        assert!(next > since && next < i64::MAX);
        let n = s.events().len();
        assert!(fold_into(&mut s, &dir, next, &[]).is_empty());
        assert_eq!(s.events().len(), n);
        // An aside's mark: the chat's next turn starts after what it took,
        // never later than now.
        assert_eq!(fold_since_in(&dir, s.events(), i64::MAX), next);
        mark_folded(&dir, next + 1000);
        assert_eq!(fold_since_in(&dir, s.events(), i64::MAX), next + 1001);
        assert_eq!(fold_since_in(&dir, s.events(), next + 10), next + 10);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_mode_is_asked_for_by_argument_or_first_line() {
        assert_eq!(Mode::from_name(Some(" Write ")), Mode::Write);
        assert_eq!(Mode::from_name(None), Mode::Read);
        assert_eq!(
            Mode::from_prompt("mode: write\nfix a.txt"),
            (Mode::Write, "fix a.txt")
        );
        assert_eq!(Mode::from_prompt("fix a.txt").0, Mode::Read);
        let t = crate::tuning::Tuning::default();
        let l = launch_mode(
            CrossEngine::Claude,
            "p",
            Path::new("/tmp"),
            "claude",
            None,
            &t,
            Some(Path::new("/x/nl")),
        )
        .unwrap();
        assert!(l.argv.iter().any(|a| a == WRITE_TOOLS));
        assert!(
            l.argv
                .windows(2)
                .any(|w| w == ["--permission-mode", "default"])
        );
        // Item 1216e: every tool it is given that is not a read waits on his
        // card (the hook's matcher), and no MCP server or settings file
        // loads (measured: the CLI's init lists exactly these six tools and
        // `mcp_servers: []`).
        let hooked: Vec<&str> = crate::agent::cross_gate::HOOK_MATCHER.split('|').collect();
        for tool in WRITE_TOOLS.split(',') {
            assert!(
                ["Read", "Grep", "Glob"].contains(&tool) || hooked.contains(&tool),
                "{tool} reaches his card"
            );
        }
        assert!(l.argv.iter().any(|a| a == "--strict-mcp-config"));
        assert!(!l.argv.iter().any(|a| a == "--mcp-config"));
        assert!(
            l.argv
                .windows(2)
                .any(|w| w[0] == "--setting-sources" && w[1].is_empty())
        );
        assert_eq!(l.write.as_deref(), Some(Path::new("/x/nl")));
        let r = launch(
            CrossEngine::Claude,
            "p",
            Path::new("/tmp"),
            "claude",
            None,
            &t,
        )
        .unwrap();
        assert!(r.argv.iter().any(|a| a == "Read,Grep,Glob") && r.write.is_none());
    }

    #[test]
    fn the_three_streams_read_as_text_tokens_and_calls() {
        let c = tally(CrossEngine::ChatGpt, CODEX);
        assert!(c.done && !c.is_error);
        assert_eq!(c.text, "The code word is **heliotrope**. I’m **GPT-6**.");
        assert_eq!(
            (c.input, c.cached, c.output, c.tool_calls),
            (26436, 23808, 57, 1)
        );

        let g = tally(CrossEngine::Gemini, AGY);
        assert!(g.done && !g.is_error);
        assert_eq!(g.text.trim(), "The code word is `heliotrope`.");
        assert_eq!(g.model.as_deref(), Some("gemini-4-hydrogen-low"));
        assert_eq!(
            (g.input, g.cached, g.output, g.tool_calls),
            (12894, 8567, 266, 1)
        );

        let o = tally(CrossEngine::OpenRouter, OPENROUTER);
        assert!(o.done && !o.is_error);
        assert_eq!(o.text, "heliotrope / GLM-5.3");
        assert_eq!(o.cost_usd, Some(0.045));
        assert_eq!(
            (o.input, o.cached, o.output, o.tool_calls),
            (1500, 300, 40, 1)
        );
    }

    #[test]
    fn a_failed_turn_is_an_error_with_its_reason() {
        let c = tally(
            CrossEngine::ChatGpt,
            r#"{"type":"turn.failed","error":{"message":"usage limit reached"}}"#,
        );
        assert!(c.done && c.is_error);
        assert_eq!(c.error.as_deref(), Some("usage limit reached"));
        // The dollar cap binding (measured 2026-12-09 with a $0.001 cap).
        let o = tally(
            CrossEngine::OpenRouter,
            r#"{"type":"result","subtype":"error_max_budget_usd","is_error":true,"num_turns":1,"total_cost_usd":0.013266,"result":null}"#,
        );
        assert!(o.is_error);
        assert_eq!(o.error.as_deref(), Some("it reached its $2.50 cap"));
        let g = tally(
            CrossEngine::Gemini,
            r#"{"event":"result","result":{"status":"ERROR","response":""}}"#,
        );
        assert!(g.is_error);
    }

    #[test]
    fn the_roster_names_three_types_and_every_one_is_read_only_and_honest() {
        let r = roster_entries();
        for e in CrossEngine::ALL {
            let entry = &r[e.agent_type()];
            let d = entry["description"].as_str().unwrap();
            assert!(d.contains("Read-only"), "{d}");
            assert!(entry["prompt"].as_str().unwrap().contains("did not happen"));
            let mut fields = Map::new();
            fields.insert("subagent_type".into(), json!(e.agent_type()));
            assert_eq!(cross_spawn(&fields), Some(e));
        }
        assert!(
            r[OPENROUTER_AGENT]["description"]
                .as_str()
                .unwrap()
                .contains("real money")
        );
        let mut other = Map::new();
        other.insert("subagent_type".into(), json!("general-purpose"));
        assert_eq!(cross_spawn(&other), None);
    }

    #[test]
    fn openrouter_without_a_key_refuses_and_with_one_keeps_it_in_the_childs_env_only() {
        let cwd = scratch("or");
        let err = launch(
            CrossEngine::OpenRouter,
            "t",
            &cwd,
            "claude",
            None,
            &crate::tuning::Tuning::default(),
        )
        .unwrap_err();
        assert!(err.contains("no OpenRouter key"));
        assert!(refusal(CrossEngine::OpenRouter, &err).contains("Nothing ran in its place"));

        let l = launch(
            CrossEngine::OpenRouter,
            "t",
            &cwd,
            "claude",
            Some("sk-or-test"),
            &crate::tuning::Tuning::default(),
        )
        .unwrap();
        let env: std::collections::BTreeMap<_, _> = l.env.iter().cloned().collect();
        assert_eq!(env["ANTHROPIC_AUTH_TOKEN"], "sk-or-test");
        assert_eq!(env["ANTHROPIC_API_KEY"], "");
        assert_eq!(env["ANTHROPIC_BASE_URL"], OPENROUTER_BASE);
        let cfg = PathBuf::from(&env["CLAUDE_CONFIG_DIR"]);
        assert!(cfg.is_dir() && std::fs::read_dir(&cfg).unwrap().next().is_none());
        assert!(
            !l.argv.iter().any(|a| a.contains("sk-or-test")),
            "the key is never on the argv"
        );
        let joined = l.argv.join(" ");
        assert!(joined.contains("--tools Read,Grep,Glob"));
        assert!(joined.contains("--max-budget-usd 2.50"));
        assert!(joined.contains("--max-turns 40"));
        let i = l
            .argv
            .iter()
            .position(|a| a == "--setting-sources")
            .unwrap();
        assert_eq!(l.argv[i + 1], "", "no settings file is read");
        assert!(!format!("{l:?}").contains("sk-or-test"));
        assert!(joined.contains(&format!("--model {OPENROUTER_MODEL}")));
        let _ = std::fs::remove_dir_all(cfg);
    }

    /// Item 1246: the model, cap and turn limit are his tuning at the spawn.
    #[test]
    fn openrouter_takes_his_tuned_model_cap_and_turns() {
        let cwd = scratch("tuned");
        let t = crate::tuning::Tuning {
            openrouter_cap_usd: 1.0,
            openrouter_max_turns: 12,
            openrouter_model: "x-ai/some-model".into(),
            ..crate::tuning::Tuning::default()
        };
        let l = launch(CrossEngine::OpenRouter, "t", &cwd, "claude", Some("k"), &t).unwrap();
        let joined = l.argv.join(" ");
        assert!(joined.contains("--max-budget-usd 1.00"), "{joined}");
        assert!(joined.contains("--max-turns 12"));
        assert!(joined.contains("--model x-ai/some-model"));
        assert_eq!(l.model.as_deref(), Some("x-ai/some-model"));
        let mut g = Tally {
            limits: l.limits,
            ..Tally::default()
        };
        g.read(
            CrossEngine::OpenRouter,
            r#"{"type":"result","subtype":"error_max_budget_usd","is_error":true,"total_cost_usd":1.01}"#,
        );
        assert_eq!(g.error.as_deref(), Some("it reached its $1.00 cap"));
        let mut g = Tally {
            limits: l.limits,
            ..Tally::default()
        };
        g.read(
            CrossEngine::OpenRouter,
            r#"{"type":"result","subtype":"error_max_turns","is_error":true}"#,
        );
        assert_eq!(g.error.as_deref(), Some("it reached its 12-turn cap"));
    }

    #[test]
    fn the_helper_prompt_carries_the_brief_once_and_the_read_only_line() {
        let p = helper_prompt(
            Some("<nightloom-subagent-brief>\nrules\n</nightloom-subagent-brief>"),
            "do X",
        );
        assert!(p.starts_with("<nightloom-subagent-brief>"));
        assert!(p.contains("read-only helper"));
        assert!(p.ends_with("do X"));
        let again = helper_prompt(
            Some("<nightloom-subagent-brief>b</nightloom-subagent-brief>"),
            "<nightloom-subagent-brief>b</nightloom-subagent-brief>\ndo X",
        );
        assert_eq!(again.matches("<nightloom-subagent-brief>").count(), 1);
        assert!(!helper_prompt(None, "do X").contains("brief"));
    }

    #[cfg(unix)]
    fn fake(dir: &Path, engine: CrossEngine, script: &str) -> Launch {
        let bin = dir.join("fake.sh");
        std::fs::write(&bin, format!("#!/bin/sh\n{script}\n")).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        Launch {
            engine,
            binary: bin,
            argv: vec![],
            env: base_env(),
            cwd: dir.to_path_buf(),
            model: Some("m".into()),
            scratch: None,
            secret: None,
            limits: Limits::default(),
            key: None,
            write: None,
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_run_keeps_its_stream_and_ends_with_the_cost_line() {
        let dir = scratch("run");
        let codex = CODEX.replace('\'', "'\\''");
        let l = fake(
            &dir,
            CrossEngine::ChatGpt,
            &format!("printf '%s\\n' '{codex}'"),
        );
        let o = run(&dir, &l, 10_000).unwrap();
        assert_eq!(o.end, CrossEnd::Done);
        assert!(o.stream_path.starts_with(dir.join(CROSS_DIR)));
        assert_eq!(
            std::fs::read_to_string(&o.stream_path)
                .unwrap()
                .lines()
                .count(),
            6
        );
        let r = report(&o);
        assert!(r.starts_with("ChatGPT (m) helper done (Nightloom)"));
        assert!(r.contains("heliotrope"));
        let last = r.lines().last().unwrap();
        assert!(last.starts_with("[cost: his ChatGPT plan quota — 26,436 tokens in (23,808 cached), 57 out; 1 tool call;"), "{last}");
    }

    #[test]
    fn the_openrouter_cost_line_shows_the_bill_scale_figure() {
        let o = CrossOutcome {
            engine: CrossEngine::OpenRouter,
            model: None,
            tally: tally(
                CrossEngine::OpenRouter,
                r#"{"type":"result","subtype":"success","is_error":false,"num_turns":3,"total_cost_usd":0.89,"result":"ok"}"#,
            ),
            duration_ms: 4000,
            end: CrossEnd::Done,
            stream_path: PathBuf::new(),
            stderr_tail: String::new(),
            write: false,
        };
        let line = cost_line(&o);
        assert!(
            line.starts_with("[cost: ≈ $0.18 of OpenRouter credits (Claude Code's estimate ÷ 5, measured 2026-12-10; the $2.50 cap is on the estimate) —"),
            "{line}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_env_is_built_not_inherited() {
        let dir = scratch("env");
        // SAFETY: a test-only variable no other test reads.
        unsafe { std::env::set_var("NIGHTLOOM_CROSS_LEAK_TEST", "leaked") };
        let l = fake(
            &dir,
            CrossEngine::Gemini,
            r#"printf '{"event":"result","result":{"status":"SUCCESS","response":"%s"}}\n' "${NIGHTLOOM_CROSS_LEAK_TEST:-clean}""#,
        );
        let o = run(&dir, &l, 10_000).unwrap();
        assert_eq!(o.tally.text, "clean");
    }

    #[cfg(unix)]
    #[test]
    fn the_wall_clock_kills_the_whole_group_and_a_silent_exit_says_so() {
        let dir = scratch("wall");
        let pidfile = dir.join("grandchild.pid");
        let l = fake(
            &dir,
            CrossEngine::Gemini,
            &format!("sleep 30 & echo $! > {}; wait", pidfile.display()),
        );
        let o = run(&dir, &l, 1_500).unwrap();
        assert_eq!(o.end, CrossEnd::Timeout);
        std::thread::sleep(Duration::from_millis(300));
        let pid: i32 = std::fs::read_to_string(&pidfile)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        // SAFETY: signal 0 only probes.
        let alive = unsafe { libc::kill(pid, 0) == 0 };
        assert!(!alive, "the helper's own child outlived the wall clock");
        assert!(report(&o).contains("wall-clock"));

        let quiet = fake(&dir, CrossEngine::ChatGpt, "echo boom >&2; exit 3");
        let o = run(&dir, &quiet, 5_000).unwrap();
        assert_eq!(o.end, CrossEnd::NoResult);
        assert!(report(&o).contains("boom"));
    }

    #[test]
    fn a_passing_codex_error_does_not_fail_a_finished_turn() {
        let c = tally(
            CrossEngine::ChatGpt,
            &format!(
                "{}\n{CODEX}",
                r#"{"type":"error","message":"Reconnecting... 1/5"}"#
            ),
        );
        assert!(c.done && !c.is_error, "{c:?}");
        assert!(c.text.contains("heliotrope"));
    }

    #[cfg(unix)]
    #[test]
    fn a_finished_answer_is_done_even_when_a_grandchild_holds_stdout() {
        let dir = scratch("hold");
        let pidfile = dir.join("holder.pid");
        // The answer, then a background process that keeps stdout open.
        let l = fake(
            &dir,
            CrossEngine::Gemini,
            &format!(
                r#"echo '{{"event":"result","result":{{"status":"SUCCESS","response":"ok"}}}}'; sleep 30 & echo $! > {}; wait"#,
                pidfile.display()
            ),
        );
        let t = Instant::now();
        let o = run(&dir, &l, 20_000).unwrap();
        assert_eq!(o.end, CrossEnd::Done);
        assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
        std::thread::sleep(Duration::from_millis(300));
        let pid: u32 = std::fs::read_to_string(&pidfile)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(!alive(pid), "the holder outlived a finished run");
    }

    #[cfg(unix)]
    #[test]
    fn the_key_is_scrubbed_from_stream_stderr_and_report_and_debug_hides_env() {
        let dir = scratch("scrub");
        let key = "sk-or-v1-secretsecret";
        let mut l = fake(
            &dir,
            CrossEngine::Gemini,
            &format!(
                r#"echo "leak {key}" >&2; echo '{{"event":"result","result":{{"status":"SUCCESS","response":"the key is {key}"}}}}'"#
            ),
        );
        l.secret = Some(key.into());
        l.env.push(("ANTHROPIC_AUTH_TOKEN".into(), key.into()));
        assert!(!format!("{l:?}").contains(key));
        let o = run(&dir, &l, 10_000).unwrap();
        let r = report(&o);
        assert!(!r.contains(key) && r.contains(SCRUBBED), "{r}");
        for f in std::fs::read_dir(dir.join(CROSS_DIR)).unwrap().flatten() {
            assert!(!std::fs::read_to_string(f.path()).unwrap().contains(key));
        }
        assert_eq!(
            scrub("a short", Some("short")),
            "a short",
            "too short to be a key"
        );
    }

    #[cfg(unix)]
    #[test]
    fn two_runs_in_one_moment_keep_separate_streams() {
        let dir = scratch("names");
        let l = fake(&dir, CrossEngine::Gemini, "echo hi");
        let a = run(&dir, &l, 5_000).unwrap();
        let b = run(&dir, &l, 5_000).unwrap();
        assert_ne!(a.stream_path, b.stream_path);
    }

    #[test]
    fn the_key_file_the_roster_check_and_the_stale_sweep() {
        let home = scratch("home");
        assert_eq!(key_from_file(&home), None);
        std::fs::create_dir_all(home.join(".config/openrouter")).unwrap();
        std::fs::write(home.join(OPENROUTER_KEY_FILE), "  sk-or-x \n").unwrap();
        assert_eq!(key_from_file(&home).as_deref(), Some("sk-or-x"));

        assert!(on_roster(Some("1"), None));
        assert!(on_roster(
            None,
            Some(&["--agents".to_string(), "{}".into()])
        ));
        assert!(!on_roster(None, Some(&["-p".to_string()])));
        assert!(!on_roster(None, None));
        assert!(off_roster(CrossEngine::Gemini).contains("switched off"));

        let tmp = scratch("sweep");
        let stale = tmp.join("nightloom-cross-1-2");
        let fresh = tmp.join("nightloom-cross-3-4");
        let other = tmp.join("something-else");
        for d in [&stale, &fresh, &other] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::thread::sleep(Duration::from_millis(20));
        sweep_scratch(&tmp, Duration::from_millis(10));
        assert!(!stale.exists() && !fresh.exists(), "both older than 10 ms");
        assert!(other.exists());
        let newer = tmp.join("nightloom-cross-5-6");
        std::fs::create_dir_all(&newer).unwrap();
        sweep_scratch(&tmp, STALE_SCRATCH);
        assert!(newer.exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_guard_kills_the_group_when_its_owner_dies() {
        let mut helper = Command::new("/bin/sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        let mut owner = Command::new("/bin/sleep").arg("1").spawn().unwrap();
        let mut w = guard(owner.id(), helper.id()).unwrap();
        let _ = owner.wait();
        let t = Instant::now();
        let status = loop {
            if let Some(s) = helper.try_wait().unwrap() {
                break Some(s);
            }
            if t.elapsed() > Duration::from_secs(5) {
                let _ = helper.kill();
                break None;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let _ = w.wait();
        assert!(status.is_some(), "the helper outlived its owner by 5 s");
    }

    /// Item 1216 (review of 0735e416, finding 1): Stop kills a helper named
    /// in the chat's `forks/`, never a group whose leader is not the named
    /// runner's child (a stale file), and clears both files.
    #[cfg(unix)]
    #[test]
    fn stop_helpers_kills_the_named_group_and_never_a_stranger() {
        let dir = scratch("stop-helpers");
        let forks = dir.join(CROSS_DIR);
        std::fs::create_dir_all(&forks).unwrap();
        let spawn = || {
            Command::new("/bin/sleep")
                .arg("30")
                .process_group(0)
                .spawn()
                .unwrap()
        };
        let mut ours = spawn();
        let mut stranger = spawn();
        std::fs::write(
            forks.join(format!("a-claude.{PGID_EXT}")),
            format!("{} {}", ours.id(), std::process::id()),
        )
        .unwrap();
        // Named with another owner: its leader is not that process's child.
        std::fs::write(
            forks.join(format!("b-claude.{PGID_EXT}")),
            format!("{} {}", stranger.id(), parent_pid()),
        )
        .unwrap();
        assert_eq!(stop_helpers(&dir), 1);
        let t = Instant::now();
        while ours.try_wait().unwrap().is_none() {
            assert!(t.elapsed() < Duration::from_secs(5), "ours outlived Stop");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            stranger.try_wait().unwrap().is_none(),
            "a stranger was killed"
        );
        let _ = stranger.kill();
        let _ = stranger.wait();
        let left = std::fs::read_dir(&forks).unwrap().count();
        assert_eq!(left, 0, "the pgid files stay");
        assert_eq!(stop_helpers(&dir.join("missing")), 0);
    }

    /// Live, one small task per engine on his real logins (item 1216's
    /// checks): `NIGHTLOOM_CROSS_LIVE=chatgpt|gemini|openrouter`; OpenRouter
    /// also needs `NIGHTLOOM_CROSS_KEY_FILE` (the key is never printed).
    #[test]
    #[ignore = "live: a real helper run on his ChatGPT / Google quota or OpenRouter credits"]
    fn live_one_helper() {
        let which = std::env::var("NIGHTLOOM_CROSS_LIVE").expect("NIGHTLOOM_CROSS_LIVE");
        let engine = CrossEngine::from_type(&which).expect("chatgpt|gemini|openrouter");
        let dir = PathBuf::from(std::env::var("NIGHTLOOM_CROSS_DIR").expect("NIGHTLOOM_CROSS_DIR"));
        let cwd = PathBuf::from(std::env::var("NIGHTLOOM_CROSS_CWD").expect("NIGHTLOOM_CROSS_CWD"));
        let task = std::env::var("NIGHTLOOM_CROSS_TASK").expect("NIGHTLOOM_CROSS_TASK");
        let key = std::env::var("NIGHTLOOM_CROSS_KEY_FILE")
            .ok()
            .and_then(|f| std::fs::read_to_string(f).ok());
        let text = answer(&dir, engine, &task, &cwd, "claude", key.as_deref());
        println!("{text}");
    }
}
