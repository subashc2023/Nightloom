//! The ChatGPT (Codex) write-mode helper's driver (nightshift item 1216,
//! slice 3, 2026-12-14).
//!
//! `codex exec` cannot hand an approval to anyone outside it, so a write
//! helper on ChatGPT runs as Nightloom's own binary, `<exe> --cross-drive
//! chatgpt <json>` ([`run_drive`]), which drives `codex app-server` — the
//! protocol the main ChatGPT chat already answers approvals on
//! (`codex::engine`) — and puts every command and file change Codex asks
//! about on his card through [`super::cross_gate::ask`]. It prints, on
//! stdout, the lines `codex exec --json` prints (`thread.started`,
//! `item.started` / `item.completed` with `command_execution` /
//! `file_change` / `agent_message` items, `turn.completed` with `usage`,
//! `turn.failed`), so [`super::cross::Tally::read`] and
//! [`super::cross_tail`] read it unchanged.
//!
//! The thread runs under `untrusted` in Codex's workspace-write sandbox
//! (measured, see the report `1216c-drive-chatgpt-report-2026-12-14.md`):
//! only Codex's known-safe reading commands run unasked; every other
//! command and every file change asks, and an allowed one runs sandboxed
//! to the chat's folder. The read-only sandbox asked too, but an allowed
//! write then failed inside it ("operation not permitted", live run 1).
//! `on-request` is not used: item 1177g measured gpt-6-luna running
//! `echo hi > f` under it without asking. The thread is
//! `ephemeral` (nothing written to `~/.codex/sessions`), its approvals go
//! to the user (never Codex's auto-reviewer), and an MCP elicitation, a
//! permissions request or a question is declined unasked: a helper gets no
//! more than commands and edits.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::cross::{CrossEngine, GATE_ENV, Launch, Limits};
use super::cross_gate::{self, Asked, Verdict};
use crate::codex::client::{Client, ClientInfo, Incoming};

/// The flag Nightloom's binary is entered with: `<exe> --cross-drive
/// chatgpt <json>`.
pub const DRIVE_ARG: &str = "--cross-drive";
/// The engine word after [`DRIVE_ARG`].
pub const ENGINE_WORD: &str = "chatgpt";

/// Codex's approval policy for the helper's thread: everything but a
/// known-safe read asks.
pub const APPROVAL_POLICY: &str = "untrusted";

/// What the driver is handed, as one JSON argument (no key in it: Codex
/// signs in from `~/.codex/auth.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriveArgs {
    /// The Codex CLI, resolved when the helper was launched.
    pub binary: PathBuf,
    /// The calling chat's folder.
    pub cwd: PathBuf,
    /// The task as the helper gets it (brief, the write line, the task).
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// ChatGPT's default model from Nightloom's cached Codex list (as
/// `cross::launch_mode`'s read-only branch reads it).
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

/// The write-mode launch for a ChatGPT helper: Nightloom's own binary
/// (`exe`) as the driver, or why it cannot run.
pub fn launch_write(
    prompt: &str,
    cwd: &Path,
    exe: &Path,
    t: &crate::tuning::Tuning,
) -> Result<Launch, String> {
    let binary = crate::codex::status::find_binary(&crate::codex::status::configured_binary())
        .ok_or_else(|| "Codex (ChatGPT's CLI) is not installed".to_string())?;
    let model = codex_default_model();
    let args = DriveArgs {
        binary,
        cwd: cwd.to_path_buf(),
        prompt: prompt.to_string(),
        model: model.clone(),
    };
    let json = serde_json::to_string(&args).map_err(|e| e.to_string())?;
    Ok(Launch {
        engine: CrossEngine::ChatGpt,
        binary: exe.to_path_buf(),
        argv: vec![DRIVE_ARG.into(), ENGINE_WORD.into(), json],
        // The four kept variables and the widened PATH; the run adds the
        // gate's. `codex::client` puts Codex's own `codex-path` (its `rg`)
        // in front for the app-server.
        env: super::cross::base_env(),
        cwd: cwd.to_path_buf(),
        model,
        scratch: None,
        secret: None,
        limits: Limits::of(t),
        key: None,
        write: Some(exe.to_path_buf()),
    })
}

/// The process entry: `args` are the words after `--cross-drive` (the
/// engine word is skipped if present), the last of them the JSON
/// [`DriveArgs`]. The gate folder comes from [`GATE_ENV`]. Exits when the
/// turn ends; a failure is printed as a `turn.failed` line, so the
/// runner's report says it in words.
pub fn run_drive(args: &[String]) -> std::io::Result<()> {
    let mut out = std::io::stdout();
    let mut emit = |v: Value| {
        // The runner gone (a closed pipe) ends nothing here: the group is
        // killed with it.
        let _ = writeln!(out, "{v}");
        let _ = out.flush();
    };
    let parsed = args
        .iter()
        .rev()
        .find(|a| a.trim_start().starts_with('{'))
        .ok_or_else(|| "the driver was given no arguments".to_string())
        .and_then(|a| serde_json::from_str::<DriveArgs>(a).map_err(|e| e.to_string()));
    let a = match parsed {
        Ok(a) => a,
        Err(why) => {
            emit(failed(&format!(
                "the ChatGPT helper's driver could not start: {why}"
            )));
            return Ok(());
        }
    };
    let Some(gate) = std::env::var_os(GATE_ENV).map(PathBuf::from) else {
        // Never run a writer with nowhere to ask.
        emit(failed(
            "the ChatGPT helper's driver was given no approval gate, so it did not run",
        ));
        return Ok(());
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    #[cfg(unix)]
    let parent = unsafe { libc::getppid() };
    #[cfg(unix)]
    let alive: Alive = std::sync::Arc::new(move || unsafe { libc::getppid() } == parent);
    #[cfg(not(unix))]
    let alive: Alive = std::sync::Arc::new(|| true);
    rt.block_on(drive(&a, &gate, alive, &mut emit));
    Ok(())
}

/// Whether the process that runs the helper is still there.
pub type Alive = std::sync::Arc<dyn Fn() -> bool + Send + Sync>;

fn failed(message: &str) -> Value {
    json!({ "type": "turn.failed", "error": { "message": message } })
}

/// One helper turn: start the app-server in `a.cwd`, start an ephemeral
/// thread and the turn, put each approval on the card in `gate`, and emit
/// `codex exec --json` lines until the turn ends.
pub async fn drive(a: &DriveArgs, gate: &Path, alive: Alive, emit: &mut dyn FnMut(Value)) {
    drive_within(a, gate, alive, emit, cross_gate::CARD_WAIT).await
}

/// [`drive`] with the card's wait as given (tests).
pub async fn drive_within(
    a: &DriveArgs,
    gate: &Path,
    alive: Alive,
    emit: &mut dyn FnMut(Value),
    card_wait: std::time::Duration,
) {
    // His Codex MCP servers off for this process (item 1216d review finding
    // 1): an MCP tool call is neither a command nor a file change, so it
    // would never reach his card. `app-server` has no `--ignore-user-config`.
    // Item 1216d review: an allow rule of his own (Codex's exec-policy
    // `.rules`) would run a matching command without asking his card.
    if let Some(why) = allow_rules(&codex_home(), &a.cwd) {
        emit(failed(&why));
        return;
    }
    let off = match mcp_off(&a.binary, &a.cwd).await {
        Ok(off) => off,
        Err(why) => {
            emit(failed(&why));
            return;
        }
    };
    let mut argv: Vec<&str> = vec!["app-server"];
    argv.extend(TOOLS_OFF);
    argv.extend(off.iter().map(String::as_str));
    let mut client =
        match Client::spawn(&a.binary, &argv, Some(&a.cwd), &ClientInfo::nightloom()).await {
            Ok(c) => c,
            Err(e) => {
                emit(failed(&format!("Codex's app-server did not start: {e}")));
                return;
            }
        };
    let cwd = a.cwd.to_string_lossy().into_owned();
    let mut params = thread_params(&cwd);
    if let Some(m) = &a.model {
        params["model"] = json!(m);
    }
    let thread = match client.request("thread/start", params).await {
        Ok(v) => match v.pointer("/thread/id").and_then(Value::as_str) {
            Some(id) => id.to_string(),
            None => {
                emit(failed("Codex started a thread without naming it"));
                return;
            }
        },
        Err(e) => {
            emit(failed(&format!("Codex could not start a thread: {e}")));
            return;
        }
    };
    emit(json!({ "type": "thread.started", "thread_id": thread }));
    let mut params = turn_params(&thread, &cwd, &a.prompt);
    if let Some(m) = &a.model {
        params["model"] = json!(m);
    }
    let turn = match client.request("turn/start", params).await {
        Ok(v) => v
            .pointer("/turn/id")
            .and_then(Value::as_str)
            .map(str::to_string),
        Err(e) => {
            emit(failed(&format!("Codex could not start the turn: {e}")));
            return;
        }
    };
    emit(json!({ "type": "turn.started" }));
    let mut st = Turn {
        turn,
        ..Turn::default()
    };
    loop {
        let Some(next) = client.next().await else {
            emit(failed(
                st.last_error
                    .as_deref()
                    .unwrap_or("Codex's app-server exited mid-turn"),
            ));
            return;
        };
        match next {
            Incoming::Notification { method, params } => {
                if st.notification(&method, &params, emit) {
                    return;
                }
            }
            Incoming::Request { id, method, params } => {
                let reply = match method.as_str() {
                    "item/commandExecution/requestApproval"
                    | "item/fileChange/requestApproval"
                    | "execCommandApproval"
                    | "applyPatchApproval" => {
                        let call = st.asked(&method, &params);
                        let item = call.id.clone();
                        let legacy = !method.starts_with("item/");
                        // Item 1216d review: an approval that would grant
                        // more than the card shows is refused unasked.
                        if let Some(why) = beyond_the_card(&params, &call) {
                            st.declined.insert(item, why.to_string());
                            let reply =
                                json!({ "decision": if legacy { "denied" } else { "decline" } });
                            if client.respond(id, reply).await.is_err() {
                                emit(failed("Codex's app-server exited mid-turn"));
                                return;
                            }
                            continue;
                        }
                        let g = gate.to_path_buf();
                        let al = alive.clone();
                        let verdict = tokio::task::spawn_blocking(move || {
                            cross_gate::ask(&g, &call, cross_gate::POLL, card_wait, &|| al(), None)
                        })
                        .await
                        .unwrap_or_else(|_| Verdict::Deny(cross_gate::UNANSWERED.into()));
                        match verdict {
                            Verdict::Allow => {
                                json!({ "decision": if legacy { "approved" } else { "accept" } })
                            }
                            Verdict::Deny(why) => {
                                st.declined.insert(item, why);
                                json!({ "decision": if legacy { "denied" } else { "decline" } })
                            }
                        }
                    }
                    // A helper gets commands and edits, nothing more.
                    "item/permissions/requestApproval" => json!({ "permissions": {} }),
                    "mcpServer/elicitation/request" => {
                        json!({ "action": "decline", "content": null })
                    }
                    _ => {
                        let _ = client
                            .respond_error(id, -32601, "a Nightloom helper does not answer this")
                            .await;
                        continue;
                    }
                };
                if client.respond(id, reply).await.is_err() {
                    emit(failed("Codex's app-server exited mid-turn"));
                    return;
                }
            }
        }
    }
}

/// Every tool source of a signed-in `codex app-server` that is not a command
/// or a file change, switched off for a write helper (item 1216e): those
/// calls would never reach his card. Measured 2026-12-15, codex-cli 0.173.0,
/// ChatGPT login, empty `codex mcp list`: without these the session offers
/// the ChatGPT connectors (`mcp__codex_apps__*`, e.g. `plugin_management_
/// uninstall_app`, `pets_delete_pet`; the `codex_apps` server starts with the
/// thread), `request_plugin_install`, sub-agents (`collaboration.*`), web
/// search (`web__run`) and goals; with them only `exec`/`wait` (code mode,
/// whose nested `exec_command` and `apply_patch` still ask — measured),
/// `request_user_input` (the driver answers it with an error), `sleep`,
/// `view_image`, `write_stdin` and the MCP resource readers (no server is
/// left on). Hooks, image generation and browser/computer use go too.
/// `code_mode_host` must stay on: off, every command fails (measured). An
/// unknown feature name stops `app-server` from starting (measured), so a
/// Codex that renames one refuses the helper rather than run with it on.
pub const TOOLS_OFF: &[&str] = &[
    "--disable",
    "apps",
    "--disable",
    "plugins",
    "--disable",
    "remote_plugin",
    "--disable",
    "tool_suggest",
    "--disable",
    "skill_mcp_dependency_install",
    "--disable",
    "multi_agent",
    "--disable",
    "goals",
    "--disable",
    "hooks",
    "--disable",
    "image_generation",
    "--disable",
    "browser_use",
    "--disable",
    "browser_use_external",
    "--disable",
    "computer_use",
    "--disable",
    "in_app_browser",
    "-c",
    "web_search=\"disabled\"",
    "-c",
    "agents.enabled=false",
];

/// The `-c` words that switch off every MCP server Codex would load in
/// `cwd` (his `config.toml`, a project's), from `codex mcp list --json`.
/// Measured 2026-12-15 (codex-cli 0.173.0): `-c mcp_servers={}` leaves them on,
/// `-c mcp_servers.<name>.enabled=false` turns one off, and a quoted name
/// with a dot in it fails Codex's own config load — so a name that is not
/// plain letters, digits, `-` and `_`, or a list that cannot be read,
/// refuses write mode rather than run with a server live.
async fn mcp_off(binary: &Path, cwd: &Path) -> Result<Vec<String>, String> {
    let mut cmd = tokio::process::Command::new(binary);
    cmd.args(["mcp", "list", "--json"])
        .env("PATH", crate::codex::client::path_for(binary))
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    if cwd.is_dir() {
        cmd.current_dir(cwd);
    }
    let out = tokio::time::timeout(std::time::Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| MCP_UNREAD.to_string())?
        .map_err(|e| format!("Codex did not start ({e}), so the ChatGPT helper did not run"))?;
    if !out.status.success() {
        return Err(MCP_UNREAD.into());
    }
    mcp_off_args(&String::from_utf8_lossy(&out.stdout))
}

/// Why write mode was refused when Codex's MCP list could not be read.
const MCP_UNREAD: &str = "the ChatGPT helper could not list Codex's MCP servers to switch them off, so write mode was refused";

/// [`mcp_off`]'s words from `codex mcp list --json`'s output.
pub fn mcp_off_args(list: &str) -> Result<Vec<String>, String> {
    let v: Value = serde_json::from_str(list.trim()).map_err(|_| MCP_UNREAD.to_string())?;
    let servers = v.as_array().ok_or_else(|| MCP_UNREAD.to_string())?;
    let mut out = Vec::new();
    for s in servers {
        let name = s.get("name").and_then(Value::as_str).unwrap_or("");
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(format!(
                "Codex has an MCP server named {name:?}, which Nightloom cannot switch off for one \
                 helper, so write mode was refused (rename it in Codex's config to letters, digits, \
                 - and _)"
            ));
        }
        out.push("-c".into());
        out.push(format!("mcp_servers.{name}.enabled=false"));
    }
    Ok(out)
}

/// `thread/start`'s params for a helper's thread in `cwd`.
pub fn thread_params(cwd: &str) -> Value {
    json!({
        "cwd": cwd,
        "approvalPolicy": APPROVAL_POLICY,
        "approvalsReviewer": "user",
        "sandbox": "workspace-write",
        "ephemeral": true,
    })
}

/// `turn/start`'s params: the sandbox and the policy ride on the turn too.
pub fn turn_params(thread: &str, cwd: &str, prompt: &str) -> Value {
    json!({
        "threadId": thread,
        "input": [{ "type": "text", "text": prompt }],
        "cwd": cwd,
        "approvalPolicy": APPROVAL_POLICY,
        "approvalsReviewer": "user",
        "sandboxPolicy": {
            "type": "workspaceWrite",
            "writableRoots": [],
            "networkAccess": false,
            "excludeTmpdirEnvVar": false,
            "excludeSlashTmp": false,
        },
    })
}

/// Codex's home folder: `CODEX_HOME`, else `~/.codex`.
fn codex_home() -> PathBuf {
    std::env::var_os("CODEX_HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".codex")))
        .unwrap_or_default()
}

/// Why write mode is refused when an exec-policy rules file of his says
/// `allow` (item 1216d review): Codex runs a command such a rule matches
/// without asking, so it would never reach his card. Looked for in
/// `<home>/rules` and the chat folder's `.codex/rules` (inferred from
/// Codex's rules feature; none existed on this Mac on 2026-12-18), and
/// refused rather than read the rule language.
pub fn allow_rules(home: &Path, cwd: &Path) -> Option<String> {
    for dir in [home.join("rules"), cwd.join(".codex").join("rules")] {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().is_some_and(|x| x == "rules")
                && std::fs::read_to_string(&path).is_ok_and(|t| t.contains("allow"))
            {
                return Some(format!(
                    "Codex has a rules file that lets commands run without asking ({}), so the \
                     ChatGPT helper's write mode was refused: its commands could skip your card",
                    path.display()
                ));
            }
        }
    }
    None
}

/// Why an approval request may not go on his card (item 1216d review),
/// or `None` when the card shows all an allow would let run. Codex's
/// `accept` on these grants more than the one command or change drawn:
/// a host reached through the network (the helper's sandbox has none), input
/// typed into a command already running (the request does not carry the
/// input), any other request kind, or a standing write root
/// (`grantRoot`); and a card with no command or no change would ask him
/// to allow what it does not show. Measured fields: `codex app-server
/// generate-json-schema`, codex-cli 0.173.0, 2026-12-18.
pub fn beyond_the_card(params: &Value, call: &Asked) -> Option<&'static str> {
    let set = |k: &str| params.get(k).is_some_and(|v| !v.is_null());
    if set("networkApprovalContext") || set("proposedNetworkPolicyAmendments") {
        return Some(REFUSED_NETWORK);
    }
    if params
        .get("kind")
        .and_then(Value::as_str)
        .is_some_and(|k| k != "command")
    {
        return Some(REFUSED_KIND);
    }
    if set("grantRoot") {
        return Some(REFUSED_ROOT);
    }
    let empty = |k: &str| match call.input.get(k) {
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        _ => true,
    };
    if (call.name == "Bash" && empty("command")) || (call.name != "Bash" && empty("changes")) {
        return Some(REFUSED_BLANK);
    }
    None
}

/// What the helper's model reads for each [`beyond_the_card`] refusal.
pub const REFUSED_NETWORK: &str = "Not run: a Nightloom helper has no network access, and the user is never asked for it. Do not try it another way; carry on without it.";
pub const REFUSED_KIND: &str = "Not run: a Nightloom helper may only run new commands and edit files, each on the user's card; this kind of request is refused. Do not try it another way; carry on without it.";
pub const REFUSED_ROOT: &str = "Not run: a Nightloom helper writes only inside the chat's folder, and a standing write grant is never asked for. Do not try it another way; carry on without it.";
pub const REFUSED_BLANK: &str = "Not run: the request did not say what would run or change, so it could not be shown to the user. Do not try it another way; carry on without it.";

/// One turn's state while its notifications arrive.
#[derive(Default)]
struct Turn {
    turn: Option<String>,
    /// Each tool item as `item/started` showed it: an approval names only
    /// the item id, the card shows its command or changes.
    items: HashMap<String, Value>,
    /// Items he refused, with the words the helper's model read.
    declined: HashMap<String, String>,
    /// The thread's running total (`thread/tokenUsage/updated`).
    usage: Option<Value>,
    last_error: Option<String>,
}

impl Turn {
    /// Emit what `method` makes; `true` when the turn ended.
    fn notification(&mut self, method: &str, params: &Value, emit: &mut dyn FnMut(Value)) -> bool {
        match method {
            "turn/started" => {
                if let Some(id) = params.pointer("/turn/id").and_then(Value::as_str) {
                    self.turn.get_or_insert_with(|| id.to_string());
                }
            }
            "item/started" => {
                let item = params.get("item").unwrap_or(&Value::Null);
                if let Some(id) = item.get("id").and_then(Value::as_str) {
                    self.items.insert(id.to_string(), item.clone());
                }
                // `codex exec` prints a message only when it is complete (a
                // started one would be a tool row in `cross_tail`).
                if let Some(line) = exec_item(item, None).filter(|l| l["type"] != "agent_message") {
                    emit(json!({ "type": "item.started", "item": line }));
                }
            }
            "item/completed" => {
                let item = params.get("item").unwrap_or(&Value::Null);
                let id = item.get("id").and_then(Value::as_str).unwrap_or("");
                self.items.remove(id);
                let why = self.declined.remove(id);
                if let Some(line) = exec_item(item, why.as_deref()) {
                    emit(json!({ "type": "item.completed", "item": line }));
                }
            }
            "thread/tokenUsage/updated" => {
                let u = params.get("tokenUsage").unwrap_or(params);
                if let Some(total) = u
                    .get("total")
                    .filter(|t| t.is_object())
                    .or_else(|| u.get("last").filter(|l| l.is_object()))
                {
                    self.usage = Some(total.clone());
                }
            }
            "error" => {
                if let Some(m) = params.pointer("/error/message").and_then(Value::as_str) {
                    self.last_error = Some(m.to_string());
                    emit(json!({ "type": "error", "message": m }));
                }
            }
            "turn/completed" => {
                let turn = params.get("turn").unwrap_or(&Value::Null);
                if let (Some(ours), Some(theirs)) =
                    (self.turn.as_deref(), turn.get("id").and_then(Value::as_str))
                    && ours != theirs
                {
                    return false;
                }
                match turn.get("status").and_then(Value::as_str) {
                    Some("completed") | None => emit(
                        json!({ "type": "turn.completed", "usage": exec_usage(self.usage.as_ref()) }),
                    ),
                    Some(other) => {
                        let message = turn
                            .pointer("/error/message")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or_else(|| self.last_error.clone())
                            .unwrap_or_else(|| format!("the turn ended {other}"));
                        emit(failed(&message));
                    }
                }
                return true;
            }
            _ => {}
        }
        false
    }

    /// The card's call for an approval request (v2 `item/…/requestApproval`
    /// or the legacy `execCommandApproval` / `applyPatchApproval`).
    fn asked(&self, method: &str, params: &Value) -> Asked {
        let id = params
            .get("itemId")
            .or_else(|| params.get("callId"))
            .and_then(Value::as_str)
            .filter(|i| !i.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("codex-approval-{}", uuid::Uuid::new_v4()));
        let command = matches!(
            method,
            "item/commandExecution/requestApproval" | "execCommandApproval"
        );
        let item = self.items.get(&id);
        let mut input = if command {
            let cmd = params
                .get("command")
                .filter(|c| !c.is_null())
                .or_else(|| item.and_then(|i| i.get("command")));
            json!({ "command": crate::codex::translate::command_text(cmd) })
        } else {
            let changes = match item {
                Some(i) => crate::codex::translate::changes(i),
                // The legacy request carries the changes as a path map.
                None => Value::Array(
                    params
                        .get("fileChanges")
                        .and_then(Value::as_object)
                        .map(|m| {
                            m.keys()
                                .map(|p| json!({ "path": p, "kind": "change", "diff": "" }))
                                .collect()
                        })
                        .unwrap_or_default(),
                ),
            };
            let first = changes
                .pointer("/0/path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            json!({ "file_path": first, "changes": changes })
        };
        for (to, from) in [
            ("cwd", "cwd"),
            ("reason", "reason"),
            ("grant_root", "grantRoot"),
        ] {
            if let Some(v) = params.get(from).filter(|v| !v.is_null()) {
                input[to] = v.clone();
            }
        }
        Asked {
            id,
            name: if command { "Bash" } else { "Edit" }.into(),
            input,
            engine: ENGINE_WORD.into(),
            pid: std::process::id(),
        }
    }
}

/// An app-server item as `codex exec --json` prints it, or `None` for one
/// it does not print (the user's message, reasoning, a compaction). A
/// refused item (`declined`: the words its model read) prints as failed,
/// those words as its output.
pub fn exec_item(item: &Value, declined: Option<&str>) -> Option<Value> {
    let s = |k: &str| {
        item.get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let id = s("id");
    let status = match (declined, item.get("status").and_then(Value::as_str)) {
        (Some(_), _) | (_, Some("declined")) | (_, Some("failed")) => "failed",
        (_, Some("inProgress")) => "in_progress",
        _ => "completed",
    };
    Some(match item.get("type").and_then(Value::as_str)? {
        "agentMessage" => json!({ "id": id, "type": "agent_message", "text": s("text") }),
        "commandExecution" => {
            let output = match declined {
                Some(why) => why.to_string(),
                None => s("aggregatedOutput"),
            };
            json!({
                "id": id,
                "type": "command_execution",
                "command": crate::codex::translate::command_text(item.get("command")),
                "aggregated_output": output,
                "exit_code": item.get("exitCode").cloned().unwrap_or(Value::Null),
                "status": status,
            })
        }
        "fileChange" => {
            let changes: Vec<Value> = crate::codex::translate::changes(item)
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|c| json!({ "path": c["path"], "kind": c["kind"] }))
                .collect();
            let mut v =
                json!({ "id": id, "type": "file_change", "changes": changes, "status": status });
            if let Some(why) = declined {
                v["aggregated_output"] = json!(why);
            }
            v
        }
        "webSearch" => {
            json!({ "id": id, "type": "web_search", "query": s("query"), "status": status })
        }
        // Item 1329: its arguments ride along, the helper's row shows them.
        "mcpToolCall" => json!({
            "id": id, "type": "mcp_tool_call", "server": s("server"), "tool": s("tool"), "status": status,
            "arguments": item.get("arguments").cloned().unwrap_or_else(|| json!({})),
        }),
        _ => return None,
    })
}

/// The thread's token total as `turn.completed`'s `usage`.
pub fn exec_usage(total: Option<&Value>) -> Value {
    let n = |k: &str| {
        total
            .and_then(|t| t.get(k))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    json!({
        "input_tokens": n("inputTokens"),
        "cached_input_tokens": n("cachedInputTokens"),
        "output_tokens": n("outputTokens"),
        "reasoning_output_tokens": n("reasoningOutputTokens"),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::codex::testkit::Fake;
    use std::sync::Arc;
    use std::time::Duration;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "nightloom-1216c-codex-{tag}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(d.join("forks")).unwrap();
        d
    }

    fn args(fake: &Fake, cwd: &Path) -> DriveArgs {
        DriveArgs {
            binary: fake.binary.clone(),
            cwd: cwd.to_path_buf(),
            prompt: "make a.txt".into(),
            model: None,
        }
    }

    /// Answer every card of `chat` with `allow` until `n` were answered.
    fn answer_cards(chat: PathBuf, allow: bool, n: usize) -> std::thread::JoinHandle<Vec<Asked>> {
        std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..1000 {
                for p in cross_gate::pending(&chat) {
                    cross_gate::answer(&p, allow, None).unwrap();
                    seen.push(p.call);
                }
                if seen.len() >= n {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            seen
        })
    }

    fn run_in_process(fake: &Fake, chat: &Path, allow: bool) -> (Vec<Value>, Vec<Asked>) {
        let gate = cross_gate::gate_for(&chat.join("forks/r-chatgpt.jsonl"));
        let h = answer_cards(chat.to_path_buf(), allow, 1);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut lines = Vec::new();
        rt.block_on(drive(
            &args(fake, chat),
            &gate,
            Arc::new(|| true),
            &mut |v| lines.push(v),
        ));
        (lines, h.join().unwrap())
    }

    fn tally(lines: &[Value]) -> super::super::cross::Tally {
        let mut t = super::super::cross::Tally::default();
        for l in lines {
            t.read(CrossEngine::ChatGpt, &l.to_string());
        }
        t
    }

    fn completed<'a>(lines: &'a [Value], kind: &str) -> &'a Value {
        lines
            .iter()
            .find(|l| l["type"] == "item.completed" && l["item"]["type"] == kind)
            .unwrap_or_else(|| panic!("no completed {kind} in {lines:?}"))
    }

    #[test]
    fn an_allowed_command_runs_and_the_stream_tallies() {
        let fake = Fake::new("approval");
        let chat = scratch("allow");
        let (lines, cards) = run_in_process(&fake, &chat, true);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].name, "Bash");
        assert_eq!(cards[0].engine, "chatgpt");
        assert_eq!(cards[0].input["command"], "touch made-by-codex.txt");
        assert_eq!(cards[0].input["reason"], "writes a file");
        assert!(fake.calls().iter().any(|c| c["decision"] == "accept"));
        let cmd = completed(&lines, "command_execution");
        assert_eq!(cmd["item"]["status"], "completed");
        assert_eq!(cmd["item"]["aggregated_output"], "ran\n");
        assert!(
            !lines
                .iter()
                .any(|l| l["type"] == "item.started" && l["item"]["type"] == "agent_message"),
            "a message is printed only when complete"
        );
        let t = tally(&lines);
        assert!(t.done && !t.is_error, "{lines:?}");
        assert_eq!(t.text, "Done.");
        assert_eq!(
            (t.input, t.cached, t.output, t.tool_calls),
            (1200, 1000, 30, 1)
        );
        // The thread asked for: untrusted in the workspace sandbox, his own
        // approvals, nothing kept on disk.
        let start = &fake.requests("thread/start")[0]["params"];
        assert_eq!(start["approvalPolicy"], "untrusted");
        assert_eq!(start["sandbox"], "workspace-write");
        assert_eq!(start["approvalsReviewer"], "user");
        assert_eq!(start["ephemeral"], true);
        let turn = &fake.requests("turn/start")[0]["params"];
        assert_eq!(turn["approvalPolicy"], "untrusted");
        assert_eq!(turn["sandboxPolicy"]["type"], "workspaceWrite");
        assert_eq!(turn["sandboxPolicy"]["networkAccess"], false);
        assert_eq!(turn["input"][0]["text"], "make a.txt");
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn a_denied_command_or_patch_does_not_run_and_its_model_is_told() {
        for (scenario, kind, name) in [
            ("approval", "command_execution", "Bash"),
            ("patch", "file_change", "Edit"),
        ] {
            let fake = Fake::new(scenario);
            let chat = scratch("deny");
            let (lines, cards) = run_in_process(&fake, &chat, false);
            assert_eq!(cards.len(), 1);
            assert_eq!(cards[0].name, name);
            assert!(fake.calls().iter().any(|c| c["decision"] == "decline"));
            assert!(!fake.calls().iter().any(|c| c["decision"] == "accept"));
            let item = completed(&lines, kind);
            assert_eq!(item["item"]["status"], "failed");
            assert_eq!(item["item"]["aggregated_output"], cross_gate::DECLINED);
            let t = tally(&lines);
            assert!(t.done && !t.is_error);
            assert_eq!(t.text, "Skipped: you declined it.");
            let _ = std::fs::remove_dir_all(&chat);
        }
    }

    #[test]
    fn an_allowed_patch_shows_its_changes_on_the_card() {
        let fake = Fake::new("patch");
        let chat = scratch("patch");
        let (lines, cards) = run_in_process(&fake, &chat, true);
        assert_eq!(cards[0].name, "Edit");
        assert_eq!(cards[0].input["file_path"], "/tmp/a.txt");
        assert_eq!(cards[0].input["changes"][0]["kind"], "add");
        let item = completed(&lines, "file_change");
        assert_eq!(item["item"]["status"], "completed");
        assert_eq!(item["item"]["changes"][0]["path"], "/tmp/a.txt");
        assert!(tally(&lines).done);
        let _ = std::fs::remove_dir_all(&chat);
    }

    fn drive_lines(fake: &Fake, chat: &Path) -> Vec<Value> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut lines = Vec::new();
        rt.block_on(drive(
            &args(fake, chat),
            &chat.join("g.gate"),
            Arc::new(|| true),
            &mut |v| lines.push(v),
        ));
        lines
    }

    /// Item 1216d review finding 1: his Codex MCP servers are off in a
    /// write helper (an MCP call never reaches his card); a name that cannot
    /// be switched off, or a list that cannot be read, refuses write mode.
    #[test]
    fn his_codex_mcp_servers_are_off_or_write_mode_is_refused() {
        let fake = Fake::new("approval");
        let chat = scratch("mcp");
        std::fs::write(
            fake.dir.join("mcp.json"),
            r#"[{"name":"files","enabled":true},{"name":"web-2","enabled":true}]"#,
        )
        .unwrap();
        let h = answer_cards(chat.clone(), true, 1);
        let gate = cross_gate::gate_for(&chat.join("forks/r-chatgpt.jsonl"));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut lines = Vec::new();
        rt.block_on(drive(
            &args(&fake, &chat),
            &gate,
            Arc::new(|| true),
            &mut |v| lines.push(v),
        ));
        h.join().unwrap();
        let flags: Vec<Value> = fake
            .calls()
            .into_iter()
            .filter_map(|c| c.get("flags").cloned())
            .collect();
        let mut want: Vec<&str> = TOOLS_OFF.to_vec();
        want.extend([
            "-c",
            "mcp_servers.files.enabled=false",
            "-c",
            "mcp_servers.web-2.enabled=false",
        ]);
        assert_eq!(flags, vec![json!(want)]);
        // Item 1216e: the measured tool sources beyond MCP are off too.
        for f in [
            "apps",
            "plugins",
            "multi_agent",
            "hooks",
            "web_search=\"disabled\"",
        ] {
            assert!(want.contains(&f), "{f} is switched off");
        }
        assert!(
            !want.contains(&"code_mode_host"),
            "commands need the code-mode host"
        );
        assert!(tally(&lines).done && !tally(&lines).is_error, "{lines:?}");

        for (file, body) in [
            ("mcp.json", r#"[{"name":"we.ird","enabled":true}]"#),
            ("mcp_list_fails", ""),
        ] {
            let fake = Fake::new("approval");
            std::fs::write(fake.dir.join(file), body).unwrap();
            let lines = drive_lines(&fake, &chat);
            let t = tally(&lines);
            assert!(t.done && t.is_error, "{lines:?}");
            assert!(t.error.unwrap().contains("write mode was refused"));
            assert_eq!(fake.processes(), 0, "no app-server started");
        }
        assert_eq!(mcp_off_args("[]").unwrap(), Vec::<String>::new());
        assert!(mcp_off_args("not json").is_err());
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn a_failed_turn_and_a_missing_codex_end_in_turn_failed() {
        let fake = Fake::new("failed");
        let chat = scratch("failed");
        let (lines, _) = {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let mut lines = Vec::new();
            let gate = chat.join("g.gate");
            rt.block_on(drive(
                &args(&fake, &chat),
                &gate,
                Arc::new(|| true),
                &mut |v| lines.push(v),
            ));
            (lines, ())
        };
        let t = tally(&lines);
        assert!(t.done && t.is_error, "{lines:?}");
        let mut missing = args(&fake, &chat);
        missing.binary = chat.join("no-codex");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut lines = Vec::new();
        rt.block_on(drive(
            &missing,
            &chat.join("g.gate"),
            Arc::new(|| true),
            &mut |v| lines.push(v),
        ));
        let t = tally(&lines);
        assert!(t.done && t.is_error);
        assert!(t.error.unwrap().contains("did not start"));
        let _ = std::fs::remove_dir_all(&chat);
    }

    /// Item 1216d review: an approval that would grant more than the card
    /// shows is refused unasked (field names: codex-cli 0.173.0's schema).
    #[test]
    fn an_approval_beyond_the_card_is_refused_unasked() {
        let bash = |cmd: &str| Asked {
            id: "i".into(),
            name: "Bash".into(),
            input: json!({ "command": cmd }),
            engine: ENGINE_WORD.into(),
            pid: 1,
        };
        let edit = |changes: Value| Asked {
            id: "i".into(),
            name: "Edit".into(),
            input: json!({ "file_path": "a", "changes": changes }),
            engine: ENGINE_WORD.into(),
            pid: 1,
        };
        let plain = json!({"itemId": "i", "command": "touch a", "networkApprovalContext": null});
        assert_eq!(beyond_the_card(&plain, &bash("touch a")), None);
        let net = json!({"networkApprovalContext": {"host": "x.com", "protocol": "https"}});
        assert_eq!(
            beyond_the_card(&net, &bash("curl x.com")),
            Some(REFUSED_NETWORK)
        );
        let amend =
            json!({"proposedNetworkPolicyAmendments": [{"action": "allow", "host": "x.com"}]});
        assert_eq!(
            beyond_the_card(&amend, &bash("curl x.com")),
            Some(REFUSED_NETWORK)
        );
        for kind in ["writeStdin", "humanCommand", "somethingNew"] {
            let p = json!({ "kind": kind });
            assert_eq!(
                beyond_the_card(&p, &bash("cat")),
                Some(REFUSED_KIND),
                "{kind}"
            );
        }
        assert_eq!(
            beyond_the_card(&json!({"kind": "command"}), &bash("ls -la")),
            None
        );
        let root = json!({"grantRoot": "/"});
        let one = json!([{"path": "a", "kind": "add", "diff": "+x"}]);
        assert_eq!(
            beyond_the_card(&root, &edit(one.clone())),
            Some(REFUSED_ROOT)
        );
        assert_eq!(beyond_the_card(&json!({}), &edit(one)), None);
        assert_eq!(
            beyond_the_card(&json!({}), &edit(json!([]))),
            Some(REFUSED_BLANK)
        );
        assert_eq!(
            beyond_the_card(&json!({}), &bash("  ")),
            Some(REFUSED_BLANK)
        );
    }

    /// Item 1216d review: an allow rule of his in Codex's exec policy
    /// refuses write mode; none, or a rule that only forbids, does not.
    #[test]
    fn an_allow_rule_of_his_refuses_write_mode() {
        let home = scratch("rules-home");
        let cwd = scratch("rules-cwd");
        assert_eq!(allow_rules(&home, &cwd), None, "no rules folder");
        std::fs::create_dir_all(home.join("rules")).unwrap();
        std::fs::write(
            home.join("rules/a.rules"),
            "prefix_rule(pattern=[\"rm\"], decision=\"forbidden\")\n",
        )
        .unwrap();
        assert_eq!(allow_rules(&home, &cwd), None, "forbid only");
        std::fs::create_dir_all(cwd.join(".codex/rules")).unwrap();
        std::fs::write(
            cwd.join(".codex/rules/b.rules"),
            "prefix_rule(pattern=[\"git\"], decision=\"allow\")\n",
        )
        .unwrap();
        assert!(allow_rules(&home, &cwd).is_some_and(|w| w.contains("b.rules")));
        let _ = std::fs::remove_dir_all(&home);
        let _ = std::fs::remove_dir_all(&cwd);
    }

    #[test]
    fn the_exec_shapes_tally_like_codex_exec() {
        let item = json!({"type": "commandExecution", "id": "c1", "command": ["ls", "-a"],
            "aggregatedOutput": "x\n", "exitCode": 0, "status": "completed"});
        let v = exec_item(&item, None).unwrap();
        assert_eq!(v["command"], "ls -a");
        assert_eq!(v["status"], "completed");
        // Item 1329: an MCP call keeps its arguments for the helper's row.
        let m = json!({"type": "mcpToolCall", "id": "m1", "server": "playwright",
            "tool": "browser_navigate", "status": "completed", "arguments": {"url": "https://a.b"}});
        assert_eq!(
            exec_item(&m, None).unwrap()["arguments"]["url"],
            "https://a.b"
        );
        assert!(exec_item(&json!({"type": "userMessage", "id": "u"}), None).is_none());
        assert!(exec_item(&json!({"type": "reasoning", "id": "r"}), None).is_none());
        let u = exec_usage(Some(
            &json!({"inputTokens": 5, "cachedInputTokens": 2, "outputTokens": 3}),
        ));
        assert_eq!(u["input_tokens"], 5);
        assert_eq!(u["cached_input_tokens"], 2);
        assert_eq!(exec_usage(None)["output_tokens"], 0);
    }

    #[test]
    fn the_launch_is_nightlooms_binary_with_built_env_and_no_key() {
        if crate::codex::status::find_binary(&crate::codex::status::configured_binary()).is_none() {
            return;
        }
        let exe = Path::new("/Apps/Nightloom/nl");
        let l = launch_write(
            "hi",
            Path::new("/w"),
            exe,
            &crate::tuning::Tuning::default(),
        )
        .unwrap();
        assert_eq!(l.binary, exe);
        assert_eq!(l.write.as_deref(), Some(exe));
        assert_eq!(
            &l.argv[..2],
            &[DRIVE_ARG.to_string(), ENGINE_WORD.to_string()]
        );
        let a: DriveArgs = serde_json::from_str(&l.argv[2]).unwrap();
        assert_eq!(
            (a.prompt.as_str(), a.cwd.as_path()),
            ("hi", Path::new("/w"))
        );
        let names: Vec<&str> = l.env.iter().map(|(k, _)| k.as_str()).collect();
        assert!(
            names
                .iter()
                .all(|n| ["HOME", "USER", "LANG", "TMPDIR", "PATH"].contains(n))
        );
        assert!(l.secret.is_none());
    }

    // ---- the whole path, as the runner runs it: this test binary is the
    // driver (re-entered through `driver_entry`), the fake is Codex ----

    const ENTRY_ENV: &str = "NIGHTLOOM_TEST_CROSS_DRIVE";

    /// Not a test: the driver's process when [`ENTRY_ENV`] is set.
    #[test]
    fn driver_entry() {
        if let Ok(json) = std::env::var(ENTRY_ENV) {
            let _ = run_drive(&[ENGINE_WORD.into(), json]);
            std::process::exit(0);
        }
    }

    fn reentry(chat: &Path, fake: &Fake) -> Launch {
        let exe = std::env::current_exe().unwrap();
        let mut env = super::super::cross::base_env();
        env.push((
            ENTRY_ENV.into(),
            serde_json::to_string(&args(fake, chat)).unwrap(),
        ));
        Launch {
            engine: CrossEngine::ChatGpt,
            binary: exe.clone(),
            argv: vec![
                "--exact".into(),
                "agent::cross_drive_codex::tests::driver_entry".into(),
                "--nocapture".into(),
                "--test-threads=1".into(),
            ],
            env,
            cwd: chat.to_path_buf(),
            model: None,
            scratch: None,
            secret: None,
            limits: Limits::default(),
            key: None,
            write: Some(exe),
        }
    }

    fn fake_pid(fake: &Fake) -> Option<i32> {
        fake.calls()
            .iter()
            .find_map(|c| c.get("pid").and_then(Value::as_i64))
            .map(|p| p as i32)
    }

    #[test]
    fn the_runner_runs_the_driver_and_reads_its_stream() {
        let fake = Fake::new("approval");
        let chat = scratch("e2e");
        let h = answer_cards(chat.clone(), true, 1);
        let o = super::super::cross::run(&chat, &reentry(&chat, &fake), 60_000).unwrap();
        assert_eq!(h.join().unwrap().len(), 1);
        assert_eq!(o.end, super::super::cross::CrossEnd::Done, "{o:?}");
        assert_eq!(o.tally.text, "Done.");
        assert_eq!(o.tally.tool_calls, 1);
        assert!(o.write);
        assert!(fake.calls().iter().any(|c| c["decision"] == "accept"));
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn stop_with_a_card_open_kills_codex_and_nothing_runs() {
        let fake = Fake::new("approval");
        let chat = scratch("stop");
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (c2, s2) = (chat.clone(), stop.clone());
        let stopper = std::thread::spawn(move || {
            for _ in 0..1000 {
                if !cross_gate::pending(&c2).is_empty() {
                    s2.store(true, std::sync::atomic::Ordering::Relaxed);
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        });
        let o = super::super::cross::run_until(&chat, &reentry(&chat, &fake), 60_000, Some(&stop))
            .unwrap();
        assert!(stopper.join().unwrap(), "a card was shown");
        assert_eq!(o.end, super::super::cross::CrossEnd::Stopped);
        assert!(!fake.calls().iter().any(|c| c.get("decision").is_some()));
        let pid = fake_pid(&fake).expect("the fake started");
        let mut gone = false;
        for _ in 0..200 {
            if unsafe { libc::kill(pid, 0) } != 0 {
                gone = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(gone, "Codex outlived the stop");
        let _ = std::fs::remove_dir_all(&chat);
    }
}
