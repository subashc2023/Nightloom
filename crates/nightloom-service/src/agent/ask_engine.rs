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

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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
}

impl Attach {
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
            "args": self.serve.server_args(),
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
    /// The helper's wall clock is held under agy's own tool-call limit
    /// ([`GEMINI_WALL_S`]), so the runner's "stopped at its limit" report
    /// reaches the chat before agy gives up on the call (review of
    /// 0735e416, finding 2).
    pub fn acp_servers(&self) -> Value {
        let serve = AskEngineServe {
            wall_s: Some(GEMINI_WALL_S),
            ..self.serve.clone()
        };
        json!([{
            "name": crate::mcp_server::SERVER_NAME,
            "command": self.command,
            "args": serve.server_args(),
            "env": [],
        }])
    }
}

/// The key a Codex thread's `config` carries the server under.
pub const CODEX_KEY: &str = "mcp_servers.nightloom";

/// Whether an MCP call (Codex's `mcpToolCall` item's server and tool, or
/// agy's `call_mcp_tool` raw input) is this tool.
pub fn is_ask_engine(server: Option<&str>, tool: Option<&str>) -> bool {
    server == Some(crate::mcp_server::SERVER_NAME) && tool == Some(TOOL_NAME)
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

/// A Gemini chat's helper wall clock: agy's limit less a minute, so the
/// runner's own report arrives first — never past the runner's own clock.
pub const GEMINI_WALL_S: u64 = {
    let under = GEMINI_TOOL_LIMIT_S - 60;
    let own = cross::CROSS_WALL_MS / 1000;
    if under < own { under } else { own }
};

/// The tool.
pub struct AskEngine {
    serve: AskEngineServe,
}

impl AskEngine {
    pub fn new(serve: AskEngineServe) -> Self {
        Self { serve }
    }
}

/// What the model reads. Static: the tool list is part of the chat's
/// cached prefix, so no setting or login state is named here.
const DESCRIPTION: &str = "Ask a helper on another AI engine to do a task and report back. \
     engine: \"claude\" (Anthropic's Claude, his Max plan), \"chatgpt\" (OpenAI through Codex, \
     his ChatGPT plan), \"gemini\" (Google through Antigravity, his Google quota) or \
     \"openrouter\" (an OpenRouter model he picked; costs real money, capped per call). The \
     helper is read-only — it reads files in this chat's folder and reports, never edits or \
     runs commands that change anything — and starts cold with only your task, so write the \
     task in full: what to read, what to find, what to report. Use it for a second opinion \
     from a different model or a task another model is known to be better at, not for small \
     lookups. The result is its report, with a cost line last.";

#[async_trait::async_trait]
impl Tool for AskEngine {
    fn def(&self) -> ToolDef {
        ToolDef {
            name: TOOL_NAME.into(),
            description: DESCRIPTION.into(),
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
        let serve = self.serve.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let mut job = tokio::task::spawn_blocking(move || {
            let key = std::env::var_os("HOME")
                .map(PathBuf::from)
                .and_then(|h| cross::key_from_file(&h));
            let wall_ms = serve
                .wall_s
                .map_or(cross::CROSS_WALL_MS, |s| s.saturating_mul(1000));
            cross::answer_until(
                &serve.dir,
                engine,
                &task,
                &serve.cwd,
                "claude",
                key.as_deref(),
                Some(&flag),
                wall_ms,
            )
        });
        let joined = tokio::select! {
            r = &mut job => r,
            _ = cancel.cancelled() => {
                stop.store(true, Ordering::Relaxed);
                job.await
            }
        };
        joined.map_err(|e| format!("the helper's runner failed: {e}"))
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
        };
        assert_eq!(AskEngineServe::parse(&s.to_arg()).unwrap(), s);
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
            Some("mcp:docs/ask_engine")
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
            },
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
        // Gemini's helper ends before agy's own limit; Codex's keeps the
        // runner's clock (its argument carries no wall).
        let gemini =
            AskEngineServe::parse(a.acp_servers()[0]["args"][2].as_str().unwrap()).unwrap();
        assert_eq!(gemini.wall_s, Some(GEMINI_WALL_S));
        const { assert!(GEMINI_WALL_S < GEMINI_TOOL_LIMIT_S) };
        let codex =
            AskEngineServe::parse(a.codex_entry(true)["args"][2].as_str().unwrap()).unwrap();
        assert_eq!(codex.wall_s, None);
    }

    #[tokio::test]
    async fn a_bad_engine_or_an_empty_task_is_refused_before_anything_runs() {
        let t = AskEngine::new(AskEngineServe {
            dir: std::env::temp_dir(),
            cwd: std::env::temp_dir(),
            wall_s: None,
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
}
