//! Playwright, Nightloom's per-chat browser, in ChatGPT and Gemini chats
//! (nightshift item 1323b, blocker 2730).
//!
//! A Claude chat gets the Playwright MCP server behind a `PreToolUse` hook
//! (`own_browser`). Codex and agy run no such hook, so a ChatGPT or Gemini
//! chat gets the same server wrapped in this binary as a **gate**
//! (`<binary> --browser-gate <ask dir> <mode> -- <node> <cli> <args>`): a
//! stdio pass-through that answers every `tools/call` itself, in words, when
//! the chat's rules do not let it run. The rules are the Claude chat's own —
//! the same `rules.json` in the chat's ask directory, so the rail's
//! "Playwright for this chat" switch, the card's answers and the hold mean
//! the same on every engine.
//!
//! Where the card shows:
//!
//! | engine, position | card | mode |
//! |---|---|---|
//! | Gemini, any position | yes: agy asks `session/request_permission` for every MCP call (measured 2026-12-11) | `card` |
//! | ChatGPT, Ask / Plan (`on-request`) | yes: the server's tools are `prompt`, so Codex asks for each call (`mcpServer/elicitation/request`) | `card` |
//! | ChatGPT, Auto (`never`) | **no**: Codex cannot ask under `never` | `no-card` — runs only with "Allow for this chat" on |
//! | an aside, either engine | no: its own throwaway browser, as a Claude aside's | `side` — runs only if the chat or this reply allowed it |
//!
//! The engine looks first ([`check`]): what the rules already settle (the
//! chat's switch, this reply's answer, his hold, a password page) runs
//! without a card — and a refusal is left to the gate, so the model reads
//! Nightloom's words rather than the engine's "declined". Anything else
//! goes to the card; its answer is written to the rules ([`answered`])
//! before the engine lets the call go, and the gate reads it.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::ask::AskDir;
use super::own_browser::{self, Install};
use crate::Decision;

/// This binary's flag for the gate.
pub const FLAG: &str = "--browser-gate";

/// Codex's `config` key for the server (dotted, so his own servers stay).
pub const CODEX_KEY: &str = "mcp_servers.playwright";

/// Codex `default_tools_approval_mode` for a chat that asks: every call
/// asks, read-only ones too (Codex 0.173.0's `AppToolApproval` is `auto`,
/// `prompt`, `writes` or `approve`; read from its binary 2026-12-16).
pub const CODEX_PROMPT: &str = "prompt";

/// Where no card can show (ChatGPT's Auto position) and the chat's switch
/// is off.
pub const NO_CARD_REFUSED: &str = "Playwright was not used: this chat cannot show the user an approval card in its current position, and the user has not turned on \"Allow for this chat\" for Playwright. Answer without the browser, or tell the user you would use it if they allow it.";

/// A call that reached the gate in an asking position without his answer —
/// the engine let it through without the card (it should never).
pub const NOT_APPROVED: &str =
    "Playwright was not used: the user has not approved it in this reply.";

/// How the gate decides a call that the rules do not settle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The engine shows the card first; the gate refuses only what the
    /// rules refuse.
    Card,
    /// No card can show: only the chat's switch runs it.
    NoCard,
    /// An aside: what the chat or the reply allowed runs; nothing asks.
    Side,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Card => "card",
            Mode::NoCard => "no-card",
            Mode::Side => "side",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "card" => Some(Mode::Card),
            "no-card" => Some(Mode::NoCard),
            "side" => Some(Mode::Side),
            _ => None,
        }
    }
}

/// What the rules say of one call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Run,
    Refuse(String),
    /// Nothing settles it: the card (or, at the gate, the mode's refusal).
    Card,
}

/// The rules on `tool` (unprefixed, `browser_navigate`, or prefixed) in
/// the chat whose ask directory is `dir`: his hold, a password page, the
/// chat's switch, this reply's answer — Claude's `decide_playwright` order.
pub fn check(dir: &Path, tool: &str) -> Check {
    let ask = AskDir::new(dir);
    if ask.held_by_user() {
        return Check::Refuse(own_browser::HELD_BY_USER.into());
    }
    if super::ask::runs_script(tool) && ask.secret_page().is_some() {
        return Check::Refuse(super::ask::SECRET_PAGE_REFUSED.into());
    }
    if ask.playwright_chat() {
        return Check::Run;
    }
    match ask.playwright_reply().as_deref() {
        Some("allow") => Check::Run,
        Some("deny") => Check::Refuse(own_browser::DECLINED.into()),
        _ => Check::Card,
    }
}

/// The gate's answer for a call: `None` runs it, `Some(words)` refuses.
pub fn gate(dir: &Path, tool: &str, mode: Mode) -> Option<String> {
    match check(dir, tool) {
        Check::Run => None,
        Check::Refuse(why) => Some(why),
        Check::Card => Some(
            match mode {
                Mode::Card => NOT_APPROVED,
                Mode::NoCard => NO_CARD_REFUSED,
                Mode::Side => own_browser::SIDE_REFUSED,
            }
            .into(),
        ),
    }
}

/// His answer on the card, kept as a Claude chat's Playwright card keeps
/// it: *Allow once* for the reply, *Always* for the chat (the rail's
/// switch), *Deny* for the reply. "Not now" and a card that could not show
/// keep nothing, so the next call asks again.
pub fn answered(dir: &Path, decision: &Decision) {
    let ask = AskDir::new(dir);
    let _ = match decision {
        Decision::Allow => ask.set_playwright_reply(Some("allow")),
        Decision::AllowAlways => ask.set_playwright_chat(true),
        Decision::Deny(why)
            if why == super::ask::LATER_REASON
                || why == crate::approval::CARD_NOT_SHOWN
                || why.starts_with("the turn was interrupted") =>
        {
            Ok(())
        }
        Decision::Deny(_) => ask.set_playwright_reply(Some("deny")),
    };
}

/// The card's name for an engine's Playwright call: Claude's tool name, so
/// the window and the phone draw Playwright's own card.
pub fn card_name(tool: &str) -> String {
    if own_browser::is_playwright(tool) {
        tool.to_string()
    } else {
        format!("{}{tool}", own_browser::TOOL_PREFIX)
    }
}

/// Whether an MCP call an engine asks about is the browser's.
pub fn is_browser(server: Option<&str>) -> bool {
    server == Some(own_browser::SERVER_NAME)
}

/// One chat's browser on an engine: the install, the chat's ask directory,
/// and the app's browser for the chat (`None`: the server launches its own,
/// headless, as a side process's does).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineBrowser {
    pub install: Install,
    pub ask_dir: PathBuf,
    pub endpoint: Option<PathBuf>,
    pub output_dir: PathBuf,
    /// An aside's: its own browser, nothing asks ([`Mode::Side`]).
    pub side: bool,
}

impl EngineBrowser {
    /// The chat's browser, or `None` when Playwright is not installed.
    pub fn locate(ask_dir: &Path, endpoint: Option<PathBuf>) -> Option<Self> {
        let install = own_browser::locate()?;
        let output_dir = own_browser::default_dir()
            .map(|d| d.join("output"))
            .unwrap_or_else(|| std::env::temp_dir().join("nightloom-playwright"));
        Some(Self {
            install,
            ask_dir: ask_dir.to_path_buf(),
            endpoint,
            output_dir,
            side: false,
        })
    }

    /// The same browser for an aside: a throwaway one of its own (never the
    /// page the chat is on), every call settled by the rules.
    pub fn for_side(&self) -> Self {
        Self {
            endpoint: None,
            side: true,
            ..self.clone()
        }
    }

    fn mode(&self, card: bool) -> Mode {
        if self.side {
            Mode::Side
        } else if card {
            Mode::Card
        } else {
            Mode::NoCard
        }
    }

    /// The gate's arguments around the Playwright server's own.
    pub fn args(&self, card: bool) -> Vec<String> {
        let entry = match &self.endpoint {
            Some(e) => own_browser::server_entry_at(&self.install, &self.output_dir, e),
            None => own_browser::server_entry(&self.install, &self.output_dir),
        };
        let mut args = vec![
            FLAG.to_string(),
            self.ask_dir.to_string_lossy().into_owned(),
            self.mode(card).as_str().to_string(),
            "--".to_string(),
            entry["command"].as_str().unwrap_or_default().to_string(),
        ];
        args.extend(
            entry["args"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string),
        );
        args
    }

    /// The Codex thread's entry under [`CODEX_KEY`]. `asks`: the thread's
    /// approval policy can ask him — then every call asks ([`CODEX_PROMPT`]);
    /// under `never` Codex would block a call that needs approval, so the
    /// tools are pre-approved and the gate decides ([`Mode::NoCard`]).
    pub fn codex_entry(&self, command: &str, asks: bool) -> Value {
        json!({
            "command": command,
            "args": self.args(asks),
            "default_tools_approval_mode": if asks && !self.side { CODEX_PROMPT } else { "approve" },
            "startup_readiness": "catalog",
        })
    }

    /// The ACP `mcpServers` entry: agy asks for every call, in every
    /// position, so the card can always show.
    pub fn acp_entry(&self, command: &str) -> Value {
        json!({
            "name": own_browser::SERVER_NAME,
            "command": command,
            "args": self.args(true),
            "env": [],
        })
    }
}

/// Prefix care (his rule 2026-12-14): the browser's tools join a chat's
/// tool list only at its cold moment. `true` once attached (kept in
/// `prompt-held/<chat>.browser.json` beside the log), or when the chat's
/// cache is cold now — then it is attached from here on.
pub fn may_attach(log: &Path, now_ms: i64) -> bool {
    let (Some(logs), Some(chat)) = (log.parent(), log.file_stem()) else {
        return true;
    };
    let marker = logs
        .join(crate::chat_ops::PROMPT_HELD_DIR)
        .join(format!("{}.browser.json", chat.to_string_lossy()));
    if marker.is_file() {
        return true;
    }
    if log.is_file() && crate::tool_hold::is_warm(log, now_ms) {
        return false;
    }
    if let Some(dir) = marker.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&marker, json!({ "since_ms": now_ms }).to_string());
    true
}

/// `--browser-gate <ask dir> <mode> -- <command> <args…>`: run the server,
/// pass every line through, answer a refused `tools/call` itself. Returns
/// when the client closes stdin and the server has ended.
pub fn run(argv: &[String]) -> Result<(), String> {
    let (dir, mode, cmd) = match argv {
        [dir, mode, sep, cmd @ ..] if sep == "--" && !cmd.is_empty() => (
            PathBuf::from(dir),
            Mode::parse(mode).ok_or_else(|| format!("unknown mode {mode}"))?,
            cmd,
        ),
        _ => {
            return Err(
                "usage: --browser-gate <ask dir> <card|no-card|side> -- <command> <args…>".into(),
            );
        }
    };
    let mut child = Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", cmd[0]))?;
    let mut to_server = child.stdin.take().ok_or("no stdin")?;
    let from_server = child.stdout.take().ok_or("no stdout")?;
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let out2 = Arc::clone(&out);
    let pump = std::thread::spawn(move || {
        for line in BufReader::new(from_server).lines() {
            let Ok(line) = line else { break };
            let mut o = out2.lock().unwrap_or_else(|p| p.into_inner());
            if writeln!(o, "{line}").and_then(|_| o.flush()).is_err() {
                break;
            }
        }
    });
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if let Some(reply) = refusal(&line, &dir, mode) {
            let mut o = out.lock().unwrap_or_else(|p| p.into_inner());
            let _ = writeln!(o, "{reply}").and_then(|_| o.flush());
            continue;
        }
        if writeln!(to_server, "{line}")
            .and_then(|_| to_server.flush())
            .is_err()
        {
            break;
        }
    }
    drop(to_server);
    let _ = child.wait();
    let _ = pump.join();
    Ok(())
}

/// The gate's own answer to one client line, when it is a `tools/call` the
/// rules refuse: a tool result with `isError` and the words (a result, not
/// a protocol error, so the model reads them).
pub fn refusal(line: &str, dir: &Path, mode: Mode) -> Option<String> {
    let msg: Value = serde_json::from_str(line).ok()?;
    if msg.get("method").and_then(Value::as_str) != Some("tools/call") {
        return None;
    }
    let id = msg.get("id")?.clone();
    let tool = msg
        .pointer("/params/name")
        .and_then(Value::as_str)
        .unwrap_or("");
    let why = gate(dir, tool, mode)?;
    Some(
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "content": [{ "type": "text", "text": why }], "isError": true },
        })
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own, removed after.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let d = std::env::temp_dir().join(format!("nl-1323b-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn call(id: u64, tool: &str) -> String {
        json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":tool,"arguments":{}}})
            .to_string()
    }

    #[test]
    fn the_rules_settle_a_call_as_a_claude_chats_hook_does() {
        let t = Scratch::new();
        let dir = t.path();
        assert_eq!(check(dir, "browser_navigate"), Check::Card);
        let ask = AskDir::new(dir);
        ask.set_playwright_reply(Some("deny")).unwrap();
        assert_eq!(
            check(dir, "browser_navigate"),
            Check::Refuse(own_browser::DECLINED.into())
        );
        ask.set_playwright_reply(Some("allow")).unwrap();
        assert_eq!(check(dir, "browser_navigate"), Check::Run);
        ask.end_reply();
        ask.set_playwright_chat(true).unwrap();
        assert_eq!(check(dir, "browser_snapshot"), Check::Run);
        ask.set_held_by_user(true).unwrap();
        assert_eq!(
            check(dir, "browser_snapshot"),
            Check::Refuse(own_browser::HELD_BY_USER.into())
        );
        ask.set_held_by_user(false).unwrap();
        ask.set_secret_page(Some("https://example.com/login"))
            .unwrap();
        assert!(matches!(check(dir, "browser_evaluate"), Check::Refuse(_)));
        assert_eq!(check(dir, "browser_click"), Check::Run);
    }

    #[test]
    fn the_gate_refuses_in_words_by_mode_and_passes_everything_else() {
        let t = Scratch::new();
        let dir = t.path();
        // Not a call: passed through.
        let list = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}).to_string();
        assert_eq!(refusal(&list, dir, Mode::NoCard), None);
        assert_eq!(refusal("not json", dir, Mode::NoCard), None);
        // ChatGPT Auto, switch off: refused in Nightloom's words.
        let r: Value = serde_json::from_str(
            &refusal(&call(7, "browser_navigate"), dir, Mode::NoCard).unwrap(),
        )
        .unwrap();
        assert_eq!(r["id"], 7);
        assert_eq!(r["result"]["isError"], true);
        assert_eq!(r["result"]["content"][0]["text"], NO_CARD_REFUSED);
        let side = refusal(&call(8, "browser_navigate"), dir, Mode::Side).unwrap();
        assert!(side.contains("side process"));
        assert!(
            refusal(&call(9, "browser_navigate"), dir, Mode::Card)
                .unwrap()
                .contains(NOT_APPROVED)
        );
        // The switch on: every mode runs it.
        AskDir::new(dir).set_playwright_chat(true).unwrap();
        for m in [Mode::Card, Mode::NoCard, Mode::Side] {
            assert_eq!(refusal(&call(10, "browser_navigate"), dir, m), None);
        }
    }

    #[test]
    fn the_cards_answers_are_kept_as_claudes_and_not_now_keeps_nothing() {
        let t = Scratch::new();
        let dir = t.path();
        let ask = AskDir::new(dir);
        answered(dir, &Decision::Deny(super::super::ask::LATER_REASON.into()));
        assert_eq!(ask.playwright_reply(), None);
        answered(dir, &Decision::Deny(crate::approval::CARD_NOT_SHOWN.into()));
        assert_eq!(ask.playwright_reply(), None);
        answered(dir, &Decision::Deny("no".into()));
        assert_eq!(ask.playwright_reply().as_deref(), Some("deny"));
        answered(dir, &Decision::Allow);
        assert_eq!(ask.playwright_reply().as_deref(), Some("allow"));
        assert!(!ask.playwright_chat());
        answered(dir, &Decision::AllowAlways);
        assert!(ask.playwright_chat());
    }

    fn install() -> Install {
        Install {
            node: "/opt/node".into(),
            cli: "/x/cli.js".into(),
        }
    }

    #[test]
    fn the_entries_wrap_the_server_in_the_gate_with_the_positions_mode() {
        let b = EngineBrowser {
            install: install(),
            ask_dir: "/l/ask/c1".into(),
            endpoint: Some("/s/cb.sock".into()),
            output_dir: "/o".into(),
            side: false,
        };
        let ask = b.codex_entry("/app/nl", true);
        assert_eq!(ask["command"], "/app/nl");
        assert_eq!(ask["default_tools_approval_mode"], CODEX_PROMPT);
        let a: Vec<&str> = ask["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(&a[..5], &[FLAG, "/l/ask/c1", "card", "--", "/opt/node"]);
        assert!(a.contains(&"--endpoint") && a.contains(&"/s/cb.sock") && a.contains(&"webkit"));
        assert!(!a.contains(&"--headless"));
        let auto = b.codex_entry("/app/nl", false);
        assert_eq!(auto["default_tools_approval_mode"], "approve");
        assert_eq!(auto["args"][2], "no-card");
        let acp = b.acp_entry("/app/nl");
        assert_eq!(acp["name"], "playwright");
        assert_eq!(acp["args"][2], "card");
        // An aside: its own headless browser, nothing asks.
        let side = b.for_side();
        let s = side.codex_entry("/app/nl", true);
        assert_eq!(s["args"][2], "side");
        assert_eq!(s["default_tools_approval_mode"], "approve");
        let sa: Vec<&str> = s["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(sa.contains(&"--headless") && !sa.contains(&"--endpoint"));
        assert_eq!(side.acp_entry("/app/nl")["args"][2], "side");
    }

    #[test]
    fn card_names_are_claudes_tool_names() {
        assert_eq!(
            card_name("browser_navigate"),
            "mcp__playwright__browser_navigate"
        );
        assert_eq!(
            card_name("mcp__playwright__browser_click"),
            "mcp__playwright__browser_click"
        );
        assert!(
            is_browser(Some("playwright")) && !is_browser(Some("nightloom")) && !is_browser(None)
        );
    }

    #[test]
    fn a_cold_or_new_chat_attaches_and_stays_attached() {
        let t = Scratch::new();
        let log = t.path().join("c1.jsonl");
        // No log yet: attached, and remembered.
        assert!(may_attach(&log, 1_000));
        assert!(
            t.path()
                .join(crate::chat_ops::PROMPT_HELD_DIR)
                .join("c1.browser.json")
                .is_file()
        );
        assert!(may_attach(&log, 2_000));
    }
}
