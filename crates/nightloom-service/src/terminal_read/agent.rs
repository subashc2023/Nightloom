//! The Agent commands tabs, read (item 1275's follow-up, 2026-12-15).
//!
//! An Agent commands tab (item 503) is a view-only xterm of one chat's
//! shell calls: no pty, its text a pure function of the chat's record
//! (`apps/desktop/src/lib/agentCommands.ts`). The window tells the desktop
//! which of them are open (`terminal_agent_tabs`); a read here rebuilds
//! the same rows from the chat's log on disk — the port below follows
//! `commandsOf` call for call — and renders them as plain lines through a
//! [`TabLog`], so a recorded command's colours and carriage returns read as
//! a shell tab's do.
//!
//! What the log has: every call whose turn has appended it. A call with no
//! result yet is said so ("no result yet"), since the log alone cannot tell
//! a command still running from a run that ended first.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{TabLog, TabSnapshot, TabState};

/// The strip's name for the tab.
pub const SHELL_NAME: &str = "Agent commands";

/// The calls that run a command: Claude Code's, the API engine's `bash`, and
/// (item 1302) ChatGPT's and Gemini's [`SHELL`](crate::codex::translate::SHELL)
/// — those chats' commands were missing. Keep in step with `agentCommands.ts`.
const SHELL_TOOLS: &[&str] = &["Bash", "bash", "PowerShell", crate::codex::translate::SHELL];
/// The calls that read or end a background command (Claude Code's).
const BG_TOOLS: &[&str] = &["BashOutput", "TaskOutput", "KillShell", "KillBash"];

const OPEN: &str = "<subagent parent=\"";
const CLOSE: &str = "</subagent>";

/// What the list says of an Agent commands tab beside a shell's fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentView {
    /// The chat whose calls the tab shows.
    pub chat: String,
    /// Its name, when it has one.
    pub title: Option<String>,
    /// Its shell calls so far.
    pub commands: usize,
    /// How many have no result in the log yet.
    pub open: usize,
    /// The last call's command line, first line only.
    pub last: Option<String>,
    /// Whether that call failed (a real failure, item 700's hard weight).
    pub last_failed: bool,
    /// Whether the chat's log was found at all.
    pub found: bool,
}

/// One row of the tab, as `agentCommands.ts`'s `AgentCommand`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub command: String,
    pub output: Option<String>,
    pub error: bool,
    pub soft: bool,
    pub agent: Option<String>,
    pub background: Option<String>,
    pub later: Vec<(String, bool)>,
    pub first_line_only: bool,
}

/// `shortToolName`: an MCP tool's own name, its underscores spaced.
fn short_tool_name(name: &str) -> String {
    static MCP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^mcp__[^_]+(?:_[^_]+)*__(.+)$").expect("valid"));
    match MCP.captures(name) {
        Some(c) => {
            static UNDERSCORES: LazyLock<Regex> =
                LazyLock::new(|| Regex::new("_+").expect("valid"));
            UNDERSCORES.replace_all(&c[1], " ").into_owned()
        }
        None => name.to_string(),
    }
}

/// Item 1302b: whether a call runs a command, on any engine — Claude's Bash or
/// PowerShell, the API engine's `bash`, ChatGPT's and Gemini's `shell` — by
/// its exact name. Every "is this a command" check outside the tab asks this,
/// never a literal "Bash".
pub fn is_command_tool(name: &str) -> bool {
    SHELL_TOOLS.contains(&name)
}

fn is_shell(name: &str) -> bool {
    SHELL_TOOLS.contains(&short_tool_name(name).as_str())
}

fn field(input: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| {
        input
            .get(*k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    })
}

/// `errorWeight` (item 700): `None` for no error, `Some(true)` for a soft
/// "not run, redo it" notice, `Some(false)` for a real failure.
fn soft_error(result: Option<&(String, bool)>) -> Option<bool> {
    static SOFT: LazyLock<Vec<Regex>> = LazyLock::new(|| {
        [
            r"File has not been read yet",
            r"File has been modified since read",
            r"(?i)classifier (?:gave no verdict|unavailable)",
            r"(?i)(?:safety check|classifier)[^.]{0,80}gave no (?:verdict|result)",
            r"(?i)not a judgment that (?:the (?:action|call|message|task) |it )is unsafe",
            r"(?i)routine re-check, not an error",
            r"was not run\b[\s\S]{0,400}?(?:Re-issue the command|Send the call again|checked afresh)",
        ]
        .iter()
        .map(|p| Regex::new(p).expect("valid"))
        .collect()
    });
    let (content, is_error) = result?;
    is_error.then(|| SOFT.iter().any(|re| re.is_match(content)))
}

/// The id a result says its command went on under.
fn background_id(input: &Value, content: Option<&str>) -> Option<String> {
    static ID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\bID:?\s*([\w-]+)").expect("valid"));
    let on = match input.get("run_in_background") {
        Some(Value::Bool(b)) => *b,
        Some(Value::Null) | None => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(_) => true,
    };
    if !on {
        return None;
    }
    ID.captures(content.unwrap_or("")).map(|c| c[1].to_string())
}

#[derive(Default)]
struct Rows {
    rows: Vec<Row>,
    by_id: HashMap<String, usize>,
    bg: HashMap<String, usize>,
}

impl Rows {
    fn call(
        &mut self,
        id: &str,
        name: &str,
        input: &Value,
        result: Option<&(String, bool)>,
        agent: Option<String>,
    ) {
        if let Some(&at) = self.by_id.get(id) {
            if result.is_some() && self.rows[at].output.is_none() {
                self.settle(at, input, result);
            }
            return;
        }
        let short = short_tool_name(name);
        if SHELL_TOOLS.contains(&short.as_str()) {
            let at = self.rows.len();
            self.rows.push(Row {
                id: id.to_string(),
                command: field(input, &["command", "cmd"])
                    .unwrap_or_else(|| "(no command recorded)".into()),
                output: None,
                error: false,
                soft: false,
                agent,
                background: None,
                later: Vec::new(),
                first_line_only: false,
            });
            self.by_id.insert(id.to_string(), at);
            if result.is_some() {
                self.settle(at, input, result);
            }
            return;
        }
        if !BG_TOOLS.contains(&short.as_str()) {
            return;
        }
        let bg_id = field(input, &["bash_id", "task_id", "shell_id"]);
        let owner = bg_id.as_ref().and_then(|b| self.bg.get(b)).copied();
        let content = result.map(|r| r.0.clone()).unwrap_or_default();
        if let Some(owner) = owner {
            if let Some(r) = result {
                let hard = soft_error(Some(r)) == Some(false);
                self.rows[owner].later.push((content, hard));
            }
            self.by_id.insert(id.to_string(), owner);
            return;
        }
        let weight = soft_error(result);
        let at = self.rows.len();
        self.rows.push(Row {
            id: id.to_string(),
            command: match &bg_id {
                Some(b) => format!("({short} {b})"),
                None => format!("({short})"),
            },
            output: result.map(|_| content),
            error: weight == Some(false),
            soft: weight == Some(true),
            agent,
            background: None,
            later: Vec::new(),
            first_line_only: false,
        });
        self.by_id.insert(id.to_string(), at);
    }

    fn settle(&mut self, at: usize, input: &Value, result: Option<&(String, bool)>) {
        let weight = soft_error(result);
        let content = result.map(|r| r.0.as_str());
        let row = &mut self.rows[at];
        row.output = Some(content.unwrap_or("").to_string());
        row.error = weight == Some(false);
        row.soft = weight == Some(true);
        row.background = background_id(input, content);
        if let Some(b) = row.background.clone() {
            self.bg.insert(b, at);
        }
    }

    /// A recorded subagent's narrative: `▸ Bash <input>`, then
    /// `  ↳ <first line>`.
    fn narrative(&mut self, body: &str, agent: &str) {
        static CALL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^▸ (\S+) (.*)$").expect("valid"));
        static NEXT: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^ {2}↳ (error: )?(.*)$").expect("valid"));
        let lines: Vec<&str> = body.split('\n').collect();
        for (i, line) in lines.iter().enumerate() {
            let Some(m) = CALL.captures(line) else {
                continue;
            };
            if !is_shell(&m[1]) {
                continue;
            }
            let next = lines.get(i + 1).and_then(|l| NEXT.captures(l));
            let input = &m[2];
            let command = match input.rfind(" · ") {
                Some(cut) if cut > 0 => &input[..cut],
                _ => input,
            };
            self.rows.push(Row {
                id: format!("{agent}:{i}:{input}"),
                command: command.to_string(),
                output: Some(next.as_ref().map(|n| n[2].to_string()).unwrap_or_default()),
                error: next.as_ref().is_some_and(|n| n.get(1).is_some()),
                soft: false,
                agent: Some(agent.to_string()),
                background: None,
                later: Vec::new(),
                first_line_only: true,
            });
        }
    }
}

fn agent_label(input: &Value) -> String {
    field(input, &["subagent_type", "description"]).unwrap_or_else(|| "subagent".into())
}

/// `parseSubagentBlock`: a recorded subagent's parent id and body.
fn subagent_block(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix(OPEN)?;
    let q = rest.find("\">")?;
    let parent = &rest[..q];
    if parent.is_empty() {
        return None;
    }
    let mut body = &rest[q + 2..];
    body = body.strip_suffix(CLOSE).unwrap_or(body);
    body = body.strip_prefix('\n').unwrap_or(body);
    body = body.strip_suffix('\n').unwrap_or(body);
    Some((parent, body))
}

/// Every shell call of a chat, in call order (`commandsOf` without a live
/// turn: the log's events, as JSON).
pub fn commands_of(events: &[Value]) -> Vec<Row> {
    let mut results: HashMap<&str, (String, bool)> = HashMap::new();
    for e in events {
        if e.get("event").and_then(Value::as_str) == Some("tool_result")
            && let Some(id) = e.get("tool_use_id").and_then(Value::as_str)
        {
            results.insert(
                id,
                (
                    e.get("content")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    e.get("is_error").and_then(Value::as_bool).unwrap_or(false),
                ),
            );
        }
    }
    let mut agents: HashMap<String, String> = HashMap::new();
    let mut rows = Rows::default();
    for e in events {
        if e.get("event").and_then(Value::as_str) != Some("assistant_message") {
            continue;
        }
        let Some(blocks) = e.get("blocks").and_then(Value::as_array) else {
            continue;
        };
        for b in blocks {
            match b.get("type").and_then(Value::as_str) {
                Some("tool_use") => {
                    let id = b.get("id").and_then(Value::as_str).unwrap_or("");
                    let name = b.get("name").and_then(Value::as_str).unwrap_or("");
                    let input = b.get("input").unwrap_or(&Value::Null);
                    if name == "Agent" || name == "Task" {
                        agents.insert(id.to_string(), agent_label(input));
                    }
                    rows.call(id, name, input, results.get(id), None);
                }
                Some("text") => {
                    let text = b.get("text").and_then(Value::as_str).unwrap_or("");
                    if let Some((parent, body)) = subagent_block(text) {
                        let agent = agents
                            .get(parent)
                            .cloned()
                            .unwrap_or_else(|| "subagent".into());
                        rows.narrative(body, &agent);
                    }
                }
                _ => {}
            }
        }
    }
    rows.rows
}

/// The tab's text, as `commandsText` writes it, in plain words (the colours
/// are the [`TabLog`]'s to drop anyway). A call with no result says so.
pub fn commands_text(rows: &[Row]) -> String {
    let mut out = String::new();
    for r in rows {
        if let Some(a) = &r.agent {
            out.push_str(&format!("[{a}] "));
        }
        out.push_str(&format!(
            "$ {}\n",
            r.command.split('\n').collect::<Vec<_>>().join("\n> ")
        ));
        let Some(output) = &r.output else {
            out.push_str("[no result yet: still running, or the run ended before it]\n\n");
            continue;
        };
        let text = output.trim_end();
        if !text.is_empty() {
            out.push_str(text);
            out.push('\n');
        }
        if r.first_line_only {
            out.push_str("[first line only: a subagent's output is not kept whole]\n");
        }
        if r.error {
            out.push_str("✗ failed\n");
        } else if r.soft {
            out.push_str("↻ not run\n");
        }
        if let Some(b) = &r.background {
            out.push_str(&format!("[left running in the background: {b}]\n"));
        }
        for (more, _) in &r.later {
            out.push_str("── later output ──\n");
            let more = more.trim_end();
            if !more.is_empty() {
                out.push_str(more);
                out.push('\n');
            }
        }
        out.push('\n');
        // A recorded program's switch to the full screen stays its own:
        // the next row starts back on the normal screen.
        out.push_str("\x1b[?1049l");
    }
    out
}

/// One Agent commands tab with its last `lines` lines (none for the list).
/// `events`: the chat's log as JSON; `None` when it was not found.
/// `scrub`: the secrets he typed for that chat (item 766,
/// [`crate::secret::chat_scrub`]) — any chat may read the tab, a ChatGPT or
/// Gemini chat too with no card, so each value he typed on a secret card
/// is masked here, not only what the key-shape pattern
/// ([`super::mask_secrets`]) knows (full review 2026-12-16, S4).
pub fn snapshot(
    id: u32,
    chat: &str,
    title: Option<&str>,
    cwd: &str,
    events: Option<&[Value]>,
    lines: usize,
    scrub: &crate::secret::Scrub,
) -> TabSnapshot {
    let mut rows = events.map(commands_of).unwrap_or_default();
    if !scrub.is_empty() {
        for r in &mut rows {
            r.command = scrub.text(&r.command);
            r.output = r.output.as_deref().map(|o| scrub.text(o));
            for (more, _) in &mut r.later {
                *more = scrub.text(more);
            }
        }
    }
    let mut log = TabLog::new(SHELL_NAME, cwd, None, None);
    log.feed(commands_text(&rows).as_bytes());
    let mut snap = log.snapshot(id, lines);
    snap.state = TabState::Idle;
    snap.full_screen = false;
    let last = rows.last();
    snap.agent = Some(AgentView {
        chat: chat.to_string(),
        title: title.map(str::to_string),
        commands: rows.len(),
        open: rows.iter().filter(|r| r.output.is_none()).count(),
        last: last.map(|r| r.command.lines().next().unwrap_or("").to_string()),
        last_failed: last.is_some_and(|r| r.error),
        found: events.is_some(),
    });
    snap
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn none() -> crate::secret::Scrub {
        crate::secret::Scrub::default()
    }

    /// Full review 2026-12-16, S4: a value he typed on a secret card in
    /// chat A (one the key-shape pattern does not know) never reaches
    /// another chat through A's Agent commands tab — not in a command, its
    /// output, its later output, nor the list's last line.
    #[test]
    fn a_typed_secret_is_masked_in_the_agent_commands_tab() {
        let store = crate::secret::Store::at(
            std::env::temp_dir().join(format!("nl-s4-{}", uuid::Uuid::new_v4())),
        );
        let pass = "correct-horse-battery-7";
        store.put("chat-a", "DB_PASSWORD", pass).unwrap();
        let scrub = crate::secret::chat_scrub_from(&store, "chat-a");
        let events = vec![
            json!({"event": "assistant_message", "blocks": [
                call("t1", "Bash", json!({"command": format!("psql -p {pass}")})),
                call("t2", "Bash", json!({"command": "npm run dev", "run_in_background": true})),
            ]}),
            result("t1", &format!("auth with {pass} ok"), false),
            result("t2", "Command running in background with ID: bash_7", false),
            json!({"event": "assistant_message", "blocks": [
                call("o1", "BashOutput", json!({"bash_id": "bash_7"})),
                call("t3", "Bash", json!({"command": format!("echo {pass}")})),
            ]}),
            result("o1", &format!("later {pass}"), false),
        ];
        let read = crate::terminal_read::render_read(&snapshot(
            2,
            "chat-a",
            None,
            "/w",
            Some(&events),
            200,
            &scrub,
        ));
        assert!(!read.contains(pass), "{read}");
        assert!(read.contains("[secret DB_PASSWORD]"), "{read}");
        let listed = snapshot(2, "chat-a", None, "/w", Some(&events), 0, &scrub);
        let list = crate::terminal_read::render_list(std::slice::from_ref(&listed));
        assert!(!list.contains(pass), "{list}");
        let _ = std::fs::remove_dir_all(store.root());
    }

    fn call(id: &str, name: &str, input: Value) -> Value {
        json!({"type": "tool_use", "id": id, "name": name, "input": input})
    }

    fn result(id: &str, content: &str, is_error: bool) -> Value {
        json!({"event": "tool_result", "tool_use_id": id, "name": "Bash",
            "content": content, "is_error": is_error})
    }

    fn log() -> Vec<Value> {
        vec![
            json!({"event": "user_message", "blocks": [{"type": "text", "text": "go"}]}),
            json!({"event": "assistant_message", "blocks": [
                {"type": "text", "text": "Running."},
                call("t1", "Bash", json!({"command": "cargo build\n  --release"})),
                call("t2", "Bash", json!({"command": "false"})),
                call("t3", "Bash", json!({"command": "rm x"})),
                call("t4", "Bash", json!({"command": "npm run dev", "run_in_background": true})),
                call("r1", "Read", json!({"file_path": "/a"})),
                call("m1", "mcp__nightloom__read_terminal", json!({"id": 1})),
                call("a1", "Agent", json!({"subagent_type": "Explore", "prompt": "look"})),
            ]}),
            result("t1", "\u{1b}[32mCompiling\u{1b}[0m x\r\nFinished", false),
            result("t2", "Exit code 1", true),
            result(
                "t3",
                "Permission check went stale, so this command was not run. Re-issue the command to have it checked afresh.",
                true,
            ),
            result("t4", "Command running in background with ID: bash_7", false),
            json!({"event": "assistant_message", "blocks": [
                call("o1", "BashOutput", json!({"bash_id": "bash_7"})),
                {"type": "text", "text": "<subagent parent=\"a1\">\n▸ Bash ls -la · List files\n  ↳ total 8\n▸ Read /b\n</subagent>"},
                call("t5", "Bash", json!({"command": "sleep 99"})),
            ]}),
            result("o1", "listening on :5173", false),
        ]
    }

    /// Item 1302b: the shared check names every engine's command tool.
    #[test]
    fn every_engines_command_tool_is_a_command() {
        for n in ["Bash", "bash", "PowerShell", "shell"] {
            assert!(is_command_tool(n), "{n}");
        }
        for n in ["Read", "apply_patch", "BashOutput", "web_search"] {
            assert!(!is_command_tool(n), "{n}");
        }
    }

    /// Item 1302: a ChatGPT or Gemini chat's commands are recorded as
    /// `shell` (Codex's `commandExecution`, Gemini's `execute`); the tab and
    /// this read showed none of them.
    #[test]
    fn chatgpt_and_gemini_shell_calls_are_commands_too() {
        let events = vec![
            json!({"event": "assistant_message", "blocks": [
                call("c1", "shell", json!({"command": "cargo test", "cwd": "/w"})),
                call("p1", "apply_patch", json!({"patch": "x"})),
            ]}),
            result("c1", "ok", false),
            json!({"event": "assistant_message", "blocks": [
                call("g1", "shell", json!({"command": "false"})),
            ]}),
            result("g1", "Exit code 1", true),
        ];
        let rows = commands_of(&events);
        let cmds: Vec<&str> = rows.iter().map(|r| r.command.as_str()).collect();
        assert_eq!(cmds, ["cargo test", "false"]);
        assert_eq!(rows[0].output.as_deref(), Some("ok"));
        assert!(rows[1].error);
    }

    /// The rows `commandsOf` would build: in call order, weights, the
    /// background command's later output under it, the subagent's
    /// narrative row, the open call; no Read, no MCP call.
    #[test]
    fn the_rows_follow_the_windows_port_call_for_call() {
        let rows = commands_of(&log());
        let cmds: Vec<&str> = rows.iter().map(|r| r.command.as_str()).collect();
        assert_eq!(
            cmds,
            [
                "cargo build\n  --release",
                "false",
                "rm x",
                "npm run dev",
                "ls -la",
                "sleep 99"
            ]
        );
        assert!(!rows[0].error && !rows[0].soft);
        assert!(rows[1].error && !rows[1].soft);
        assert!(!rows[2].error && rows[2].soft);
        assert_eq!(rows[3].background.as_deref(), Some("bash_7"));
        assert_eq!(rows[3].later, [("listening on :5173".to_string(), false)]);
        assert_eq!(rows[4].agent.as_deref(), Some("Explore"));
        assert_eq!(rows[4].output.as_deref(), Some("total 8"));
        assert!(rows[4].first_line_only);
        assert_eq!(rows[5].output, None);
    }

    /// What the tools say of the tab: listed with its chat and calls, read
    /// as plain lines (colours and carriage returns resolved, as a shell
    /// tab's), its open call said so; a missing log is said, not an error.
    #[test]
    fn the_tab_lists_and_reads_as_plain_lines() {
        let events = log();
        let listed = snapshot(9, "c-1", Some("Build fix"), "/w", Some(&events), 0, &none());
        assert!(listed.lines.is_empty());
        let list = crate::terminal_read::render_list(&[listed]);
        assert!(
            list.contains("tab 9: Agent commands of the chat \"Build fix\" (c-1)"),
            "{list}"
        );
        assert!(list.contains("6 shell commands recorded"), "{list}");
        assert!(list.contains("last: sleep 99"), "{list}");
        assert!(list.contains("1 with no result yet"), "{list}");

        let read = crate::terminal_read::render_read(&snapshot(
            9,
            "c-1",
            Some("Build fix"),
            "/w",
            Some(&events),
            200,
            &none(),
        ));
        for want in [
            "$ cargo build",
            ">   --release",
            "Finished",
            "✗ failed",
            "↻ not run",
            "[left running in the background: bash_7]",
            "── later output ──",
            "listening on :5173",
            "[Explore] $ ls -la",
            "[first line only: a subagent's output is not kept whole]",
            "$ sleep 99",
            "[no result yet: still running, or the run ended before it]",
        ] {
            assert!(read.contains(want), "{want} missing from:\n{read}");
        }
        assert!(!read.contains('\u{1b}'), "{read}");
        assert!(!read.contains("Compiling\u{1b}"), "{read}");
        assert!(read.contains("Compiling x"), "{read}");

        let gone = snapshot(3, "c-2", None, "/w", None, 50, &none());
        assert!(
            crate::terminal_read::render_list(std::slice::from_ref(&gone))
                .contains("log was not found")
        );
        assert!(
            crate::terminal_read::render_read(&gone)
                .contains("No shell commands in that chat yet.")
        );
        let empty = snapshot(4, "c-3", None, "/w", Some(&[]), 50, &none());
        assert!(crate::terminal_read::render_list(&[empty]).contains("0 shell commands recorded"));
    }

    /// A recorded program's full-screen switch hides only its own row.
    #[test]
    fn a_full_screen_switch_in_one_output_does_not_hide_the_next() {
        let events = vec![
            json!({"event": "assistant_message", "blocks": [
                call("t1", "Bash", json!({"command": "vim"})),
                call("t2", "Bash", json!({"command": "echo after"})),
            ]}),
            result("t1", "\u{1b}[?1049hscreen", false),
            result("t2", "after", false),
        ];
        let read = crate::terminal_read::render_read(&snapshot(
            1,
            "c",
            None,
            "/w",
            Some(&events),
            50,
            &none(),
        ));
        assert!(read.contains("$ echo after"), "{read}");
        assert!(!read.contains("full-screen program"), "{read}");
    }
}
