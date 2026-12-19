//! The Gemini (Antigravity) write-mode helper's driver (nightshift item
//! 1216, slice 3, 2026-12-14).
//!
//! **Why a driver.** Measured 2026-12-14 against agy 1.5.29 (report
//! `notes/runner-design/1216c-drive-gemini-report-2026-12-14.md` in
//! nightshift-code): `agy -p` outside `--mode plan` writes a file without
//! asking anyone (M1), and agy's own `PreToolUse` hooks fail open on any
//! hook failure (its bundled `hooks.md`). `agy acp` in its `default` mode
//! sends ACP's `session/request_permission` before **every** file write and
//! every command, `ls` included (M2, M3), and waits for the client's
//! answer; a `reject_once` leaves the call `failed`, unrun, and ends the turn.
//!
//! **What it does.** Nightloom's own binary, entered as
//! `<exe> --cross-drive gemini <json>` ([`FLAG`], [`ENGINE_ARG`]), starts
//! `agy acp` in the chat's folder, opens a session there in `default` mode
//! (refusing to prompt when the mode cannot be put there), sends the task,
//! puts every permission request but a read on his approval card through
//! [`cross_gate::ask`] (the gate folder comes in [`cross::GATE_ENV`]) and
//! answers `allow_once` or `reject_once` — never an "always", which would
//! let later calls past the card. Its stdout is `agy -p --output-format
//! stream-json`'s shape (`init`, `step_update` tool ACTIVE/DONE/ERROR and
//! `agent_response` text deltas, `result` with `status`, `response`,
//! `usage`), so [`cross::Tally::read`] and `cross_tail` read it unchanged.
//! No gate, no card answer, the caller gone: refused, nothing runs.
//!
//! **Stop.** `agy acp` stays in the driver's process group (the runner
//! kills the group at the wall clock and at Stop); the driver also kills
//! it and exits when its own parent goes away.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::cross::{self, CrossEngine, GEMINI_MODEL, Launch, Limits};
use super::cross_gate::{self, Asked, Verdict};
use crate::gemini::translate;

/// The binary's flag that enters [`run_drive`]: `<exe> --cross-drive gemini <json>`.
pub const FLAG: &str = "--cross-drive";
/// The engine word after [`FLAG`].
pub const ENGINE_ARG: &str = "gemini";

/// The thinking level the helper asks for ([`GEMINI_MODEL`]'s `-low`).
const EFFORT: &str = "low";
/// How long `initialize`, `session/new` and a config change may take.
const START_LIMIT: Duration = Duration::from_secs(90);
/// How long `agy acp` gets to end after its stdin closes.
const EXIT_GRACE: Duration = Duration::from_secs(2);
/// ACP tool kinds that only read: allowed without a card, as read mode
/// would (agy 1.5.29 asked for none of them in M2/M3; this is a guard).
const READ_KINDS: [&str; 3] = ["read", "search", "think"];

/// What the driver is handed, as the one JSON argument after [`ENGINE_ARG`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriveArgs {
    pub prompt: String,
    pub cwd: PathBuf,
    /// The `agy` binary, resolved at launch.
    pub agy: PathBuf,
    #[serde(default = "default_effort")]
    pub effort: String,
}

fn default_effort() -> String {
    EFFORT.into()
}

/// The Gemini helper's write-mode launch: Nightloom's own binary as the
/// driver, the environment built (never inherited), nothing secret in argv.
pub fn launch_write(
    prompt: &str,
    cwd: &Path,
    exe: &Path,
    t: &crate::tuning::Tuning,
) -> Result<Launch, String> {
    let agy = crate::gemini::status::find_binary(&crate::gemini::status::configured_binary())
        .ok_or_else(|| "the Antigravity CLI (Gemini's) is not installed".to_string())?;
    launch_with(agy, prompt, cwd, exe, t)
}

/// [`launch_write`] with the `agy` binary already found.
fn launch_with(
    agy: PathBuf,
    prompt: &str,
    cwd: &Path,
    exe: &Path,
    t: &crate::tuning::Tuning,
) -> Result<Launch, String> {
    let args = DriveArgs {
        prompt: prompt.to_string(),
        cwd: cwd.to_path_buf(),
        agy,
        effort: EFFORT.into(),
    };
    let json = serde_json::to_string(&args).map_err(|e| e.to_string())?;
    Ok(Launch {
        engine: CrossEngine::Gemini,
        binary: exe.to_path_buf(),
        argv: vec![FLAG.into(), ENGINE_ARG.into(), json],
        env: cross::base_env(),
        cwd: cwd.to_path_buf(),
        model: Some(GEMINI_MODEL.into()),
        scratch: None,
        secret: None,
        limits: Limits::of(t),
        key: None,
        write: Some(exe.to_path_buf()),
    })
}

/// The process entry: `args` is the binary's argv (or its tail); the JSON
/// object among them is the [`DriveArgs`]. Prints the stream on stdout.
pub fn run_drive(args: &[String]) -> std::io::Result<()> {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let Some(a) = args
        .iter()
        .rev()
        .find_map(|s| serde_json::from_str::<DriveArgs>(s).ok())
    else {
        return Out::new(&mut out).fail("", "the driver was started without its task");
    };
    let gate = std::env::var_os(cross::GATE_ENV).map(PathBuf::from);
    #[cfg(unix)]
    let parent = unsafe { libc::getppid() };
    #[cfg(unix)]
    let alive = move || unsafe { libc::getppid() } == parent;
    #[cfg(not(unix))]
    let alive = || true;
    drive(
        &a,
        gate.as_deref(),
        &mut out,
        &alive,
        cross_gate::POLL,
        cross_gate::CARD_WAIT,
    )
}

/// The stream writer: agy `stream-json` lines.
struct Out<'w> {
    w: &'w mut dyn Write,
    sid: String,
    next_step: u64,
    /// The open text step, when the last thing shown was text.
    text_step: Option<u64>,
    text: String,
    /// toolCallId → (step index, tool name, closed).
    tools: HashMap<String, (u64, String, bool)>,
    /// What his card did not let run: (what, why).
    declined: Vec<(String, String)>,
}

impl<'w> Out<'w> {
    fn new(w: &'w mut dyn Write) -> Self {
        Self {
            w,
            sid: String::new(),
            next_step: 1,
            text_step: None,
            text: String::new(),
            tools: HashMap::new(),
            declined: Vec::new(),
        }
    }

    fn line(&mut self, v: Value) -> std::io::Result<()> {
        writeln!(self.w, "{v}")?;
        self.w.flush()
    }

    fn step(&mut self, mut st: Value) -> std::io::Result<()> {
        st["conversation_id"] = json!(self.sid);
        self.line(json!({ "event": "step_update", "step_update": st }))
    }

    fn init(&mut self, model: &str, cwd: &Path) -> std::io::Result<()> {
        self.line(json!({
            "event": "init",
            "conversation_id": self.sid,
            "init": { "model": model, "cwd": cwd.to_string_lossy() },
        }))
    }

    fn text_delta(&mut self, delta: &str) -> std::io::Result<()> {
        if delta.is_empty() {
            return Ok(());
        }
        let n = match self.text_step {
            Some(n) => n,
            None => {
                let n = self.next_step;
                self.next_step += 1;
                self.text_step = Some(n);
                n
            }
        };
        self.text.push_str(delta);
        self.step(json!({
            "step_index": n, "state": "ACTIVE", "step_type": "agent_response", "text_delta": delta,
        }))
    }

    /// A tool call seen (announced once, as agy's stream does: ACTIVE).
    fn tool_seen(&mut self, call: &Value) -> std::io::Result<()> {
        let Some(id) = call.get("toolCallId").and_then(Value::as_str) else {
            return Ok(());
        };
        if self.tools.contains_key(id) {
            return Ok(());
        }
        let n = self.next_step;
        self.next_step += 1;
        self.text_step = None;
        // Item 1329: an MCP call's step is named as Claude names the tool.
        let name = translate::mcp_row_name(call).unwrap_or_else(|| agy_name(call));
        self.tools.insert(id.to_string(), (n, name.clone(), false));
        let params = call.get("rawInput").cloned().unwrap_or(json!({}));
        self.step(json!({
            "step_index": n, "state": "ACTIVE", "step_type": "tool", "tool_name": name,
            "tool_info": { "name": name, "parameters": params },
        }))
    }

    /// A tool call's update: `completed` is DONE, `failed` is ERROR.
    fn tool_update(&mut self, call: &Value) -> std::io::Result<()> {
        self.tool_seen(call)?;
        let Some(id) = call.get("toolCallId").and_then(Value::as_str) else {
            return Ok(());
        };
        let state = match call.get("status").and_then(Value::as_str) {
            Some("completed") => "DONE",
            Some("failed") => "ERROR",
            _ => return Ok(()),
        };
        let Some((n, name, closed)) = self.tools.get_mut(id) else {
            return Ok(());
        };
        if *closed {
            return Ok(());
        }
        *closed = true;
        let (n, name) = (*n, name.clone());
        self.text_step = None;
        self.step(json!({
            "step_index": n, "state": state, "step_type": "tool", "tool_name": name,
        }))
    }

    /// The last line: `result`, `SUCCESS` or the failure's words.
    fn result(&mut self, status: &str, usage: Value) -> std::io::Result<()> {
        let mut response = self.text.clone();
        for (what, why) in &self.declined {
            if !response.is_empty() {
                response.push_str("\n\n");
            }
            response.push_str(&format!(
                "[Not run — Nightloom's approval card: {what}. {why}]"
            ));
        }
        self.line(json!({
            "event": "result",
            "result": {
                "conversation_id": self.sid,
                "status": status,
                "response": response,
                "num_turns": 1,
                "usage": usage,
            },
        }))
    }

    fn fail(&mut self, sid: &str, why: &str) -> std::io::Result<()> {
        if self.sid.is_empty() {
            self.sid = sid.to_string();
        }
        self.result(&format!("ERROR: {why}"), json!({}))
    }
}

/// The tool's name as agy's own stream names it (`write_file`,
/// `run_command`), else its ACP kind.
fn agy_name(call: &Value) -> String {
    call.get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| call.get("kind").and_then(Value::as_str))
        .unwrap_or("tool")
        .to_string()
}

/// The call as his card shows it: `Bash` for a command (its command line),
/// `Write` for a new file (path and content), `Edit` for any other change,
/// else agy's own name; the input is the call's raw input plus the keys the
/// card reads.
pub fn card_call(call: &Value) -> (String, Value) {
    let mut input = translate::tool_input(call);
    // Item 1329: an MCP call is Claude's card for that tool, not `Bash`.
    if let Some(name) = translate::mcp_row_name(call) {
        return (name, input);
    }
    let raw = call.get("rawInput").cloned().unwrap_or(Value::Null);
    let path = raw
        .get("Path")
        .or_else(|| raw.get("TargetFile"))
        .and_then(Value::as_str)
        .map(String::from)
        .or_else(|| {
            call.pointer("/locations/0/path")
                .and_then(Value::as_str)
                .map(String::from)
        });
    let kind = call.get("kind").and_then(Value::as_str).unwrap_or("");
    let name = agy_name(call);
    let card = match kind {
        "execute" => "Bash".to_string(),
        "edit" if name == "write_file" => "Write".to_string(),
        "edit" => "Edit".to_string(),
        // Item 1216d review: a delete or a move says so on his card, never
        // drawn as an edit of the file it removes.
        "delete" => "Delete".to_string(),
        "move" => "Move".to_string(),
        _ => name,
    };
    if matches!(card.as_str(), "Write" | "Edit" | "Delete" | "Move") {
        if let Some(p) = path
            && input.get("file_path").is_none()
        {
            input["file_path"] = json!(p);
        }
        if let Some(c) = raw.get("Content").and_then(Value::as_str)
            && input.get("content").is_none()
        {
            input["content"] = json!(c);
        }
    }
    (card, input)
}

/// Whether his card for `name` would show nothing of what runs: a command
/// with no command line, or a file action with no file.
pub fn blank_card(name: &str, input: &Value) -> bool {
    let empty = |k: &str| {
        input
            .get(k)
            .and_then(Value::as_str)
            .is_none_or(|s| s.trim().is_empty())
    };
    match name {
        "Bash" => empty("command"),
        "Write" | "Edit" | "Delete" | "Move" => empty("file_path"),
        _ => false,
    }
}

/// What the helper's model reads when [`blank_card`] refused a call.
pub const BLANK_CARD: &str = "Not run: the request did not say what would run or change, so it could not be shown to the user. Do not try it another way; carry on without it.";

/// ACP's prompt-answer `usage` in agy stream-json's words. Both count the
/// thinking inside the output (ACP's `outputTokens`, translate::prompt_usage;
/// `agy -p`'s `output_tokens`, measured 2026-12-15), `thinking_tokens`
/// being its share — so the output passes as is (item 1216d).
pub fn stream_usage(answer: &Value) -> Value {
    let u = answer.get("usage").cloned().unwrap_or(Value::Null);
    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    let thought = n("thoughtTokens").min(n("outputTokens"));
    json!({
        "input_tokens": n("inputTokens"),
        "output_tokens": n("outputTokens"),
        "thinking_tokens": thought,
        "cache_read_tokens": n("cachedReadTokens"),
        "total_tokens": n("totalTokens"),
    })
}

/// ACP's `stopReason` as agy stream-json's `status`.
fn status_of(stop: Option<&str>) -> String {
    match stop {
        Some("end_turn" | "max_tokens" | "max_turn_requests") | None => "SUCCESS".into(),
        Some("cancelled") => "CANCELED".into(),
        Some(other) => other.to_ascii_uppercase(),
    }
}

/// One line from `agy acp`, or its end.
enum Got {
    Line(String),
    Gone,
    Waiting,
}

/// The JSON-RPC connection to `agy acp`.
struct Rpc {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<String>,
    next_id: u64,
}

impl Rpc {
    fn spawn(a: &DriveArgs) -> std::io::Result<Self> {
        let mut child = Command::new(&a.agy)
            .arg("acp")
            .current_dir(&a.cwd)
            .env_remove(cross::GATE_ENV)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let stdin = child.stdin.take();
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
        Ok(Self {
            child,
            stdin,
            rx,
            next_id: 0,
        })
    }

    fn send(&mut self, v: &Value) -> bool {
        match self.stdin.as_mut() {
            Some(s) => writeln!(s, "{v}").and_then(|_| s.flush()).is_ok(),
            None => false,
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Option<u64> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .then_some(id)
    }

    fn respond(&mut self, id: &Value, result: Value) -> bool {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    fn next(&self, wait: Duration) -> Got {
        match self.rx.recv_timeout(wait) {
            Ok(l) => Got::Line(l),
            Err(RecvTimeoutError::Timeout) => Got::Waiting,
            Err(RecvTimeoutError::Disconnected) => Got::Gone,
        }
    }

    /// Close stdin, give it [`EXIT_GRACE`], then kill it.
    fn end(mut self) {
        self.stdin = None;
        let until = Instant::now() + EXIT_GRACE;
        while Instant::now() < until {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// How a wait for an answer ended.
enum Waited {
    Answer(Value),
    Error(String),
    Gone,
    Stopped,
    TimedOut,
}

/// Everything the turn needs besides the connection.
struct Turn<'a, 'w> {
    out: Out<'w>,
    gate: &'a Path,
    alive: &'a dyn Fn() -> bool,
    poll: Duration,
    card_wait: Duration,
}

impl Turn<'_, '_> {
    /// Read until the answer to `id` (handling updates and permission
    /// requests on the way), the server's end, the caller's, or `limit`.
    fn wait(&mut self, rpc: &mut Rpc, id: u64, limit: Option<Duration>) -> std::io::Result<Waited> {
        let started = Instant::now();
        loop {
            if !(self.alive)() {
                return Ok(Waited::Stopped);
            }
            if limit.is_some_and(|l| started.elapsed() >= l) {
                return Ok(Waited::TimedOut);
            }
            let line = match rpc.next(self.poll) {
                Got::Line(l) => l,
                Got::Waiting => continue,
                Got::Gone => return Ok(Waited::Gone),
            };
            let Ok(m) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let method = m.get("method").and_then(Value::as_str);
            match (method, m.get("id")) {
                (None, Some(rid)) if rid.as_u64() == Some(id) => {
                    if let Some(e) = m.get("error") {
                        let words = e
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("an error without words")
                            .to_string();
                        return Ok(Waited::Error(words));
                    }
                    return Ok(Waited::Answer(
                        m.get("result").cloned().unwrap_or(Value::Null),
                    ));
                }
                (None, _) => {}
                (Some("session/update"), None) => self.update(&m["params"])?,
                (Some("session/request_permission"), Some(rid)) => {
                    let rid = rid.clone();
                    let outcome = self.permission(&m["params"])?;
                    if !rpc.respond(&rid, json!({ "outcome": outcome })) {
                        return Ok(Waited::Gone);
                    }
                }
                (Some(_), Some(rid)) => {
                    // `fs/*`, `terminal/*`: not offered in `initialize`.
                    let rid = rid.clone();
                    rpc.send(&json!({ "jsonrpc": "2.0", "id": rid,
                        "error": { "code": -32601, "message": "this client does not serve that request" } }));
                }
                (Some(_), None) => {}
            }
        }
    }

    fn update(&mut self, params: &Value) -> std::io::Result<()> {
        if params.get("sessionId").and_then(Value::as_str) != Some(self.out.sid.as_str()) {
            return Ok(());
        }
        let u = &params["update"];
        match u.get("sessionUpdate").and_then(Value::as_str) {
            Some("agent_message_chunk") => {
                let t = u
                    .pointer("/content/text")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                self.out.text_delta(t)
            }
            Some("tool_call" | "tool_call_update") => self.out.tool_update(u),
            _ => Ok(()),
        }
    }

    /// One permission request: a read passes; anything else waits on his
    /// card. ACP's outcome for the answer.
    fn permission(&mut self, params: &Value) -> std::io::Result<Value> {
        let call = params.get("toolCall").unwrap_or(&Value::Null);
        let options = params.get("options").unwrap_or(&Value::Null);
        let pick = |kind: &str| match translate::option_for(options, &[kind]) {
            Some(o) => json!({ "outcome": "selected", "optionId": o }),
            None => json!({ "outcome": "cancelled" }),
        };
        let kind = call.get("kind").and_then(Value::as_str).unwrap_or("");
        if READ_KINDS.contains(&kind) {
            return Ok(pick("allow_once"));
        }
        self.out.tool_seen(call)?;
        let (name, input) = card_call(call);
        let what = call
            .get("title")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| agy_name(call));
        // Item 1216d review: a card that cannot show what would run or
        // change is never put to him.
        if blank_card(&name, &input) {
            self.out.declined.push((what, BLANK_CARD.into()));
            return Ok(pick("reject_once"));
        }
        let id = call
            .get("toolCallId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("call")
            .to_string();
        let asked = Asked {
            id,
            name,
            input,
            engine: CrossEngine::Gemini.agent_type().to_string(),
            pid: std::process::id(),
        };
        match cross_gate::ask(
            self.gate,
            &asked,
            self.poll,
            self.card_wait,
            self.alive,
            None,
        ) {
            // Only ever "once": an "always" would let later calls past
            // the card. No allow-once offered: refused.
            Verdict::Allow => {
                let o = pick("allow_once");
                if o["outcome"] == "cancelled" {
                    self.out.declined.push((
                        what,
                        "Antigravity offered no allow-once answer, so it was refused.".into(),
                    ));
                }
                Ok(o)
            }
            Verdict::Deny(why) => {
                self.out.declined.push((what, why));
                Ok(pick("reject_once"))
            }
        }
    }
}

/// The driver's turn, testable: `gate` is the gate folder (none: refused
/// before anything starts), `alive` false means the caller is gone.
pub fn drive(
    a: &DriveArgs,
    gate: Option<&Path>,
    w: &mut dyn Write,
    alive: &dyn Fn() -> bool,
    poll: Duration,
    card_wait: Duration,
) -> std::io::Result<()> {
    let mut out = Out::new(w);
    let Some(gate) = gate else {
        return out.fail(
            "",
            "no approval gate was handed to the Gemini driver, so it may not edit anything",
        );
    };
    // Item 1216e: tools from his Antigravity config would not be on the
    // helper's card — refused unless none is on.
    if let Err(why) = extras_off(&a.agy, &a.cwd) {
        return out.fail("", &why);
    }
    let mut rpc = match Rpc::spawn(a) {
        Ok(r) => r,
        Err(e) => return out.fail("", &format!("Antigravity's ACP server did not start: {e}")),
    };
    let mut turn = Turn {
        out,
        gate,
        alive,
        poll,
        card_wait,
    };
    let r = run_turn(a, &mut rpc, &mut turn);
    rpc.end();
    r
}

/// Item 1216e: write mode only when Antigravity has no MCP server and no
/// plugin of his switched on, as `agy mcp list` and `agy plugin list --json`
/// report them in the chat's folder. Measured 2026-12-15 (agy 1.5.31, his
/// login): with none, a default-mode session's own tools are `run_command`,
/// `write_file`, `edit_file`, `run_workflow`, sub-agents (`invoke_subagent`
/// …), `swarm`, `schedule`, `search_web`, `read_file` and task/step tools;
/// a command, a workflow script, and a sub-agent's command each sent
/// `session/request_permission` (all three refused, nothing written), and
/// `search_web` (kind `search`, a read) ran without one. Whether a tool of
/// an MCP server or plugin asks was not measured, and `session/new`'s empty
/// `mcpServers` does not cover the ones in his config, so one switched on
/// refuses write mode; an unreadable list does too. The read-only helper
/// is unchanged.
fn extras_off(agy: &Path, cwd: &Path) -> Result<(), String> {
    let mcp = quick(agy, &["mcp", "list"], cwd).ok_or_else(|| EXTRAS_UNREAD.to_string())?;
    mcp_all_off(&mcp)?;
    let plugins =
        quick(agy, &["plugin", "list", "--json"], cwd).ok_or_else(|| EXTRAS_UNREAD.to_string())?;
    plugins_all_off(&plugins)
}

/// Why write mode was refused when agy's lists could not be read.
const EXTRAS_UNREAD: &str = "the Gemini helper could not list Antigravity's MCP servers and plugins to check they are off, so write mode was refused";

/// `agy <args>`'s stdout in `cwd` within 30 s, or `None` (did not start,
/// failed, timed out).
fn quick(agy: &Path, args: &[&str], cwd: &Path) -> Option<String> {
    let mut cmd = Command::new(agy);
    cmd.args(args)
        .env_remove(cross::GATE_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if cwd.is_dir() {
        cmd.current_dir(cwd);
    }
    let mut child = cmd.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut out, &mut s)
            .ok()
            .map(|_| s)
    });
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(st)) if st.success() => return reader.join().ok().flatten(),
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if Instant::now() >= until => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// `agy mcp list`'s words: none configured, or a table whose every row's
/// STATUS is `disabled` (measured format, agy 1.5.31:
/// `NAME TYPE STATUS COMMAND/URL`).
pub fn mcp_all_off(list: &str) -> Result<(), String> {
    let t = list.trim();
    if t == "No MCP servers configured." {
        return Ok(());
    }
    let mut lines = t.lines();
    let head: Vec<&str> = lines.next().unwrap_or("").split_whitespace().collect();
    if head.get(..3) != Some(&["NAME", "TYPE", "STATUS"][..]) {
        return Err(EXTRAS_UNREAD.into());
    }
    for l in lines.filter(|l| !l.trim().is_empty()) {
        let cols: Vec<&str> = l.split_whitespace().collect();
        if cols.get(2) != Some(&"disabled") {
            let name = cols.first().copied().unwrap_or("?");
            return Err(format!(
                "Antigravity has the MCP server '{name}' switched on, and its tools might act \
                 without asking you, so write mode was refused (`agy mcp disable {name}` turns it off)"
            ));
        }
    }
    Ok(())
}

/// `agy plugin list --json`'s words: an array whose every entry is
/// `"enabled": false` (none installed measured as `[]`).
pub fn plugins_all_off(list: &str) -> Result<(), String> {
    let v: Value = serde_json::from_str(list.trim()).map_err(|_| EXTRAS_UNREAD.to_string())?;
    let all = v.as_array().ok_or_else(|| EXTRAS_UNREAD.to_string())?;
    for p in all {
        if p.get("enabled").and_then(Value::as_bool) != Some(false) {
            let name = p.get("name").and_then(Value::as_str).unwrap_or("?");
            return Err(format!(
                "Antigravity has the plugin '{name}' switched on, and its tools might act \
                 without asking you, so write mode was refused (`agy plugin disable {name}` turns it off)"
            ));
        }
    }
    Ok(())
}

fn run_turn(a: &DriveArgs, rpc: &mut Rpc, turn: &mut Turn<'_, '_>) -> std::io::Result<()> {
    let info = crate::codex::ClientInfo::nightloom();
    let init = json!({
        "protocolVersion": crate::gemini::engine::PROTOCOL_VERSION,
        "clientCapabilities": {
            "fs": { "readTextFile": false, "writeTextFile": false },
            "terminal": false,
        },
        "clientInfo": { "name": info.name, "title": info.title, "version": info.version },
    });
    let session = match call(rpc, turn, "initialize", init) {
        Ok(_) => call(
            rpc,
            turn,
            "session/new",
            json!({ "cwd": a.cwd.to_string_lossy(), "mcpServers": [] }),
        ),
        Err(e) => Err(e),
    };
    let session = match session {
        Ok(s) => s,
        Err(why) => return turn.out.fail("", &why),
    };
    let Some(sid) = session
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return turn
            .out
            .fail("", "Antigravity started a conversation without naming it");
    };
    turn.out.sid = sid.to_string();
    let mut options = session.get("configOptions").cloned().unwrap_or(Value::Null);
    // The asking mode, or no prompt at all — an agy that offers no mode
    // choice cannot be put there, so it is refused too (item 1216d: never a
    // writer in a mode nobody checked).
    let Some((cid, current, _)) = translate::select_option(&options, "mode") else {
        return turn.out.fail(
            sid,
            "Antigravity offered no mode to choose, so Nightloom could not make it ask before \
             every edit, and write mode was refused",
        );
    };
    if current != "default" {
        let set = call(
            rpc,
            turn,
            "session/set_config_option",
            json!({ "sessionId": sid, "configId": cid, "value": "default" }),
        );
        let now = set
            .ok()
            .and_then(|r| r.get("configOptions").cloned())
            .and_then(|o| translate::select_option(&o, "mode"))
            .map(|(_, c, _)| c);
        if now.as_deref() != Some("default") {
            return turn.out.fail(
                sid,
                &format!(
                    "Antigravity stayed in its '{current}' mode, which does not ask before every \
                     edit, so write mode was refused"
                ),
            );
        }
    }
    // The cheap thinking level; a refusal keeps Antigravity's own.
    if let Some((cid, current, _)) = translate::select_option(&options, "thought_level")
        && current != a.effort
        && let Ok(r) = call(
            rpc,
            turn,
            "session/set_config_option",
            json!({ "sessionId": sid, "configId": cid, "value": a.effort }),
        )
        && let Some(o) = r.get("configOptions").filter(|o| !o.is_null())
    {
        options = o.clone();
    }
    let model = match (
        translate::select_option(&options, "model"),
        translate::select_option(&options, "thought_level"),
    ) {
        (Some((_, m, _)), Some((_, l, _))) if !m.is_empty() && !l.is_empty() => format!("{m}-{l}"),
        _ => GEMINI_MODEL.to_string(),
    };
    turn.out.init(&model, &a.cwd)?;
    let Some(id) = rpc.request(
        "session/prompt",
        json!({ "sessionId": sid, "prompt": [{ "type": "text", "text": a.prompt }] }),
    ) else {
        return turn
            .out
            .fail(sid, "Antigravity's ACP server closed its input");
    };
    match turn.wait(rpc, id, None)? {
        Waited::Answer(ans) => {
            let status = status_of(ans.get("stopReason").and_then(Value::as_str));
            turn.out.result(&status, stream_usage(&ans))
        }
        Waited::Error(e) => turn.out.fail(sid, &e),
        Waited::Gone => turn
            .out
            .fail(sid, "Antigravity's ACP server ended before the turn did"),
        Waited::Stopped => turn
            .out
            .fail(sid, "the chat that called this helper went away"),
        Waited::TimedOut => turn.out.fail(sid, "the turn timed out"),
    }
}

/// One request and its answer within [`START_LIMIT`], or why not in words.
fn call(
    rpc: &mut Rpc,
    turn: &mut Turn<'_, '_>,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let Some(id) = rpc.request(method, params) else {
        return Err("Antigravity's ACP server closed its input".into());
    };
    match turn.wait(rpc, id, Some(START_LIMIT)) {
        Ok(Waited::Answer(v)) => Ok(v),
        Ok(Waited::Error(e)) => Err(format!("Antigravity refused {method}: {e}")),
        Ok(Waited::Gone) => Err(format!("Antigravity's ACP server ended during {method}")),
        Ok(Waited::Stopped) => Err("the chat that called this helper went away".into()),
        Ok(Waited::TimedOut) => Err(format!("Antigravity did not answer {method} in time")),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::agent::cross::Tally;
    use crate::gemini::testkit::Fake;

    fn chat(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "nightloom-drive-agy-{tag}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(d.join("forks")).unwrap();
        d
    }

    fn args(fake: &Fake, cwd: &Path) -> DriveArgs {
        DriveArgs {
            prompt: "remove build.log".into(),
            cwd: cwd.to_path_buf(),
            agy: fake.binary.clone(),
            effort: "low".into(),
        }
    }

    /// Answer every card of `chat` with `allow` until `n` were answered.
    fn answer(chat: PathBuf, allow: bool, n: usize) -> std::thread::JoinHandle<Vec<Asked>> {
        std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..500 {
                for p in cross_gate::pending(&chat) {
                    cross_gate::answer(&p, allow, None).unwrap();
                    seen.push(p.call);
                }
                if seen.len() >= n {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            seen
        })
    }

    fn run(a: &DriveArgs, gate: Option<&Path>) -> String {
        let mut buf = Vec::new();
        drive(
            a,
            gate,
            &mut buf,
            &|| true,
            Duration::from_millis(20),
            Duration::from_secs(10),
        )
        .unwrap();
        String::from_utf8(buf).unwrap()
    }

    fn tally(stream: &str) -> Tally {
        let mut t = Tally::default();
        for l in stream.lines() {
            t.read(CrossEngine::Gemini, l);
        }
        t
    }

    fn decisions(fake: &Fake) -> Vec<Value> {
        fake.calls()
            .into_iter()
            .filter_map(|c| c.get("decision").cloned())
            .collect()
    }

    /// Item 1216e: an MCP server or plugin of his switched on in
    /// Antigravity, or lists that cannot be read, refuse write mode before
    /// `agy acp` starts; switched off, the helper runs.
    #[test]
    fn his_agy_mcp_servers_and_plugins_must_be_off() {
        let chat = chat("extras");
        let gate = cross_gate::gate_for(&chat.join("forks/r-gemini.jsonl"));
        for (file, body, refused) in [
            (
                "agy_mcp.txt",
                "NAME   TYPE   STATUS   COMMAND/URL\nfiles  stdio  enabled  /bin/echo hi",
                true,
            ),
            (
                "agy_mcp.txt",
                "NAME   TYPE   STATUS    COMMAND/URL\nfiles  stdio  disabled  /bin/echo hi",
                false,
            ),
            ("agy_mcp.txt", "something new", true),
            (
                "agy_plugins.json",
                r#"[{"name":"swarm2","enabled":true}]"#,
                true,
            ),
            (
                "agy_plugins.json",
                r#"[{"name":"swarm2","enabled":false}]"#,
                false,
            ),
            ("extras_fail", "", true),
        ] {
            let fake = Fake::new("approve");
            std::fs::write(fake.dir.join(file), body).unwrap();
            let h = answer(chat.clone(), true, if refused { 0 } else { 1 });
            let s = run(&args(&fake, &chat), Some(&gate));
            h.join().unwrap();
            let t = tally(&s);
            let started = fake.calls().iter().any(|c| c.get("pid").is_some());
            if refused {
                assert!(t.is_error, "{file} {body}: {s}");
                assert!(
                    t.error
                        .unwrap_or_default()
                        .contains("write mode was refused"),
                    "{s}"
                );
                assert!(!started, "{file}: agy acp never started");
            } else {
                assert!(started && !t.is_error, "{file} {body}: {s}");
            }
        }
        assert!(mcp_all_off("No MCP servers configured.\n").is_ok());
        assert!(plugins_all_off("[]").is_ok());
        assert!(plugins_all_off("not json").is_err());
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn an_allowed_command_runs_once_and_the_stream_tallies() {
        let fake = Fake::new("approve");
        let chat = chat("allow");
        let gate = cross_gate::gate_for(&chat.join("forks/r-gemini.jsonl"));
        let h = answer(chat.clone(), true, 1);
        let s = run(&args(&fake, &chat), Some(&gate));
        let cards = h.join().unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].name, "Bash");
        assert_eq!(cards[0].input["command"], "rm build.log");
        assert_eq!(cards[0].engine, "gemini");
        assert_eq!(
            decisions(&fake),
            vec![json!({"outcome": "selected", "optionId": "allow"})]
        );
        // The thinking level was put at low, the mode left at default.
        let set = fake.requests("session/set_config_option");
        assert_eq!(set.len(), 1);
        assert_eq!(set[0]["params"]["configId"], "thought_level");
        let t = tally(&s);
        assert!(t.done && !t.is_error, "{s}");
        assert_eq!(t.text, "Removed it.");
        assert_eq!(t.tool_calls, 1);
        assert_eq!(t.model.as_deref(), Some("gemini-4-neon-low"));
        // ACP's 42 out (21 of them thinking) is 42, never 63.
        assert_eq!((t.input, t.cached, t.output), (900, 100, 42));
        assert!(
            std::fs::read_dir(&gate).unwrap().next().is_none(),
            "no card left"
        );
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn a_denied_command_is_refused_and_the_caller_reads_why() {
        let fake = Fake::new("approve");
        fake.flag("offer-always");
        let chat = chat("deny");
        let gate = cross_gate::gate_for(&chat.join("forks/r-gemini.jsonl"));
        let h = answer(chat.clone(), false, 1);
        let s = run(&args(&fake, &chat), Some(&gate));
        assert_eq!(h.join().unwrap().len(), 1);
        assert_eq!(
            decisions(&fake),
            vec![json!({"outcome": "selected", "optionId": "deny"})]
        );
        let t = tally(&s);
        assert!(t.done && !t.is_error);
        assert_eq!(t.tool_calls, 0, "an ERROR step is not a call that ran");
        assert!(t.text.starts_with("Left it alone."));
        assert!(
            t.text
                .contains("Not run — Nightloom's approval card: rm build.log.")
        );
        assert!(t.text.contains(cross_gate::DECLINED));
        assert!(s.contains(r#""state":"ERROR""#));
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn an_allow_never_answers_always_even_when_offered() {
        let fake = Fake::new("approve");
        fake.flag("offer-always");
        let chat = chat("always");
        let gate = cross_gate::gate_for(&chat.join("forks/r-gemini.jsonl"));
        let h = answer(chat.clone(), true, 1);
        run(&args(&fake, &chat), Some(&gate));
        h.join().unwrap();
        assert_eq!(
            decisions(&fake),
            vec![json!({"outcome": "selected", "optionId": "allow"})]
        );
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn no_answer_in_time_refuses_and_nothing_runs() {
        let fake = Fake::new("approve");
        let chat = chat("none");
        let gate = cross_gate::gate_for(&chat.join("forks/r-gemini.jsonl"));
        let mut buf = Vec::new();
        drive(
            &args(&fake, &chat),
            Some(&gate),
            &mut buf,
            &|| true,
            Duration::from_millis(10),
            Duration::from_millis(100),
        )
        .unwrap();
        let t = tally(&String::from_utf8(buf).unwrap());
        assert_eq!(
            decisions(&fake),
            vec![json!({"outcome": "selected", "optionId": "deny"})]
        );
        assert!(t.text.contains(cross_gate::UNANSWERED));
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn without_a_gate_nothing_starts() {
        let fake = Fake::new("approve");
        let chat = chat("nogate");
        let t = tally(&run(&args(&fake, &chat), None));
        assert!(t.is_error && t.done);
        assert!(t.error.unwrap().contains("no approval gate"));
        assert_eq!(fake.processes(), 0);
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn a_plain_answer_streams_text_and_a_signed_out_one_fails_in_words() {
        let fake = Fake::new("text");
        let chat = chat("text");
        let gate = cross_gate::gate_for(&chat.join("forks/r-gemini.jsonl"));
        let t = tally(&run(&args(&fake, &chat), Some(&gate)));
        assert_eq!(t.text, "Hello there.");
        assert!(!t.is_error);
        fake.set("signed-out");
        let t = tally(&run(&args(&fake, &chat), Some(&gate)));
        assert!(t.is_error);
        assert!(t.error.unwrap().contains("Authentication required"));
        let _ = std::fs::remove_dir_all(&chat);
    }

    /// Item 1216d review: a delete or a move is named so on the card, and
    /// a card that would show nothing of what runs is never put to him.
    #[test]
    fn a_delete_says_delete_and_a_blank_card_is_refused() {
        let d = json!({"toolCallId": "d1", "name": "delete_file", "kind": "delete",
            "rawInput": {"Path": "/tmp/x/a.txt"}});
        let (n, i) = card_call(&d);
        assert_eq!(
            (n.as_str(), i["file_path"].as_str()),
            ("Delete", Some("/tmp/x/a.txt"))
        );
        assert!(!blank_card(&n, &i));
        let m = json!({"toolCallId": "m1", "name": "move_file", "kind": "move",
            "locations": [{"path": "/tmp/x/b.txt"}]});
        assert_eq!(card_call(&m).0, "Move");
        let nothing = json!({"toolCallId": "e1", "name": "edit_file", "kind": "edit"});
        let (n, i) = card_call(&nothing);
        assert!(blank_card(&n, &i), "an edit of no file");
        assert!(blank_card("Bash", &json!({ "command": " " })));
        assert!(!blank_card("Bash", &json!({ "command": "ls" })));
    }

    #[test]
    fn the_card_names_a_write_an_edit_and_a_command() {
        let w = json!({"toolCallId": "c1", "name": "write_file", "kind": "edit", "title": "File a.txt",
            "rawInput": {"Content": "hi", "Overwrite": true, "Path": "/tmp/x/a.txt"},
            "locations": [{"path": "/private/tmp/x/a.txt"}]});
        let (n, i) = card_call(&w);
        assert_eq!(
            (n.as_str(), i["file_path"].as_str(), i["content"].as_str()),
            ("Write", Some("/tmp/x/a.txt"), Some("hi"))
        );
        let e = json!({"toolCallId": "c2", "name": "replace_file_content", "kind": "edit",
            "rawInput": {"TargetFile": "/tmp/x/b.txt"}});
        assert_eq!(card_call(&e).0, "Edit");
        assert_eq!(card_call(&e).1["file_path"], "/tmp/x/b.txt");
        let c = json!({"toolCallId": "c3", "name": "run_command", "kind": "execute", "title": "ls",
            "rawInput": {"CommandLine": "ls"}});
        assert_eq!(
            card_call(&c),
            (
                "Bash".to_string(),
                json!({"CommandLine": "ls", "command": "ls", "title": "ls"})
            )
        );
        // Item 1329: agy's MCP call (recorded shape, 1216b) is Claude's card.
        let m = json!({"toolCallId": "c4", "name": "call_mcp_tool", "kind": "execute",
            "title": "MCP Tool browser_navigate", "rawInput": {"ServerName": "playwright",
            "ToolName": "browser_navigate", "Arguments": {"url": "https://example.com"}}});
        assert_eq!(
            card_call(&m),
            (
                "mcp__playwright__browser_navigate".to_string(),
                json!({"url": "https://example.com"})
            )
        );
        assert_eq!(status_of(Some("end_turn")), "SUCCESS");
        assert_eq!(status_of(Some("refusal")), "REFUSAL");
    }

    #[test]
    fn an_agy_with_no_mode_choice_is_refused_before_the_task() {
        let fake = Fake::new("approve");
        fake.flag("no_mode");
        let chat = chat("nomode");
        let gate = cross_gate::gate_for(&chat.join("forks/r-gemini.jsonl"));
        let s = run(&args(&fake, &chat), Some(&gate));
        let t = tally(&s);
        assert!(t.is_error, "{s}");
        assert!(s.contains("write mode was refused"), "{s}");
        assert!(
            fake.requests("session/prompt").is_empty(),
            "the task never went"
        );
        assert!(cross_gate::pending(&chat).is_empty());
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn launch_write_runs_nightloom_itself_with_the_task_in_one_json_argument() {
        let fake = Fake::new("text");
        let l = launch_with(
            fake.binary.clone(),
            "do X",
            Path::new("/tmp/c"),
            Path::new("/A/nightloom"),
            &crate::tuning::Tuning::default(),
        )
        .unwrap();
        assert_eq!(l.binary, Path::new("/A/nightloom"));
        assert_eq!(&l.argv[..2], &[FLAG.to_string(), ENGINE_ARG.to_string()]);
        let a: DriveArgs = serde_json::from_str(&l.argv[2]).unwrap();
        assert_eq!(
            (a.prompt.as_str(), a.cwd.as_path(), a.agy.as_path()),
            ("do X", Path::new("/tmp/c"), fake.binary.as_path())
        );
        assert_eq!(l.write.as_deref(), Some(Path::new("/A/nightloom")));
        assert!(
            l.env
                .iter()
                .all(|(k, _)| ["HOME", "USER", "LANG", "TMPDIR", "PATH"].contains(&k.as_str()))
        );
    }

    /// The live check (item 1216 slice 3): the real `agy acp` in
    /// `LIVE_AGY_DIR`, cards in `LIVE_AGY_GATE` (answered by hand or a
    /// watcher); prints the stream. Costs Antigravity quota turns.
    #[test]
    #[ignore]
    fn live_drive_agy() {
        let (Ok(dir), Ok(gate)) = (
            std::env::var("LIVE_AGY_DIR"),
            std::env::var("LIVE_AGY_GATE"),
        ) else {
            return;
        };
        let agy = crate::gemini::status::find_binary("agy").expect("agy installed");
        let a = DriveArgs {
            prompt: std::env::var("LIVE_AGY_PROMPT").unwrap_or_else(|_| {
                "Create a.txt containing hi, then create b.txt containing bye, each with your \
                 file-writing tool, then say which files exist."
                    .into()
            }),
            cwd: dir.into(),
            agy,
            effort: EFFORT.into(),
        };
        let mut buf = Vec::new();
        drive(
            &a,
            Some(Path::new(&gate)),
            &mut buf,
            &|| true,
            cross_gate::POLL,
            Duration::from_secs(120),
        )
        .unwrap();
        let s = String::from_utf8(buf).unwrap();
        println!("{s}");
        let t = tally(&s);
        println!(
            "TALLY text={:?} calls={} in={} cached={} out={} done={} err={:?}",
            t.text, t.tool_calls, t.input, t.cached, t.output, t.done, t.error
        );
    }

    /// Run by [`a_group_kill_leaves_no_engine_process`] in a child process
    /// of its own group (`DRIVE_AGY_CHILD` holds the args).
    #[test]
    #[ignore]
    fn driver_child() {
        let Ok(a) = std::env::var("DRIVE_AGY_CHILD") else {
            return;
        };
        let a: DriveArgs = serde_json::from_str(&a).unwrap();
        let gate =
            std::env::temp_dir().join(format!("nightloom-drive-agy-child-{}", std::process::id()));
        let mut out = std::io::stdout();
        let _ = drive(
            &a,
            Some(&gate),
            &mut out,
            &|| true,
            Duration::from_millis(20),
            Duration::from_secs(60),
        );
    }

    #[test]
    fn a_group_kill_leaves_no_engine_process() {
        use std::os::unix::process::CommandExt;
        let fake = Fake::new("hang");
        let chat = chat("stop");
        let a = serde_json::to_string(&args(&fake, &chat)).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "agent::cross_drive_agy::tests::driver_child",
                "--ignored",
                "--nocapture",
            ])
            .env("DRIVE_AGY_CHILD", a)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        // Wait until the fake has the prompt (it is hanging on it).
        let mut agy_pid = None;
        for _ in 0..500 {
            if !fake.requests("session/prompt").is_empty() {
                agy_pid = fake
                    .calls()
                    .iter()
                    .find_map(|c| c.get("pid").and_then(Value::as_i64));
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let agy_pid = agy_pid.expect("the fake engine started") as libc::pid_t;
        // SAFETY: signals only.
        unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) };
        let _ = child.wait();
        let mut gone = false;
        for _ in 0..200 {
            // A zombie still answers signal 0 until reaped by its parent
            // (here init, after the driver died): look at its state too.
            let alive = unsafe { libc::kill(agy_pid, 0) } == 0;
            let zombie = Command::new("ps")
                .args(["-o", "stat=", "-p", &agy_pid.to_string()])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().starts_with('Z'))
                .unwrap_or(false);
            if !alive || zombie {
                gone = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(gone, "the engine outlived the group kill");
        let _ = std::fs::remove_dir_all(&chat);
    }
}
