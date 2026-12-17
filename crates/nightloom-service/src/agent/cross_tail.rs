//! Live rows for a helper on another engine (nightshift item 1216, slice 2,
//! 2026-12-11).
//!
//! A cross-engine helper's own CLI writes its stream to
//! `<chat dir>/forks/<stamp>-<engine>-<key>.jsonl` ([`super::cross`]), where
//! `<key>` is [`super::cross::task_key`] of the task. The chat's turn loop —
//! Claude's (`agent/run.rs`), Codex's, Antigravity's — knows the Agent row's
//! task, so it computes the same key, finds the file and reads what has been
//! added since the last look. Each helper step becomes a
//! [`TurnEvent::Subagent`] under the Agent row: its tool calls and results,
//! and its words. Nothing here changes the report the row closes with; a
//! file never found means only that the row shows no live steps (slice 1's
//! shape).
//!
//! The stream shapes are slice 1's measured ones (`cross.rs` tests): Codex
//! `exec --json` items, Antigravity `stream-json` `step_update`s, Claude
//! Code `stream-json` messages (Claude and OpenRouter helpers).

use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::cross::{CROSS_DIR, CrossEngine, task_key};
use crate::TurnEvent;

/// How long before the row's start a stream file may be stamped and still
/// be its own (the call reaches the server a moment after the row shows;
/// the margin covers a clock read on either side).
const EARLY: Duration = Duration::from_secs(5);
/// The most read from a file in one look.
const READ_CAP: u64 = 256 * 1024;

/// The stream files some tail of this process has taken (finding 5 of the
/// 1251 review): two helpers with the same engine and task each get their
/// own file, the older one to the tail that started first.
static CLAIMED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

fn claim(path: &Path) -> bool {
    CLAIMED
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(path.to_path_buf())
}

/// One Agent row's helper stream, read as it grows.
pub struct ForkTail {
    /// The Agent row the steps go under.
    pub row: String,
    forks: PathBuf,
    engine: CrossEngine,
    suffix: String,
    since: SystemTime,
    path: Option<PathBuf>,
    offset: u64,
    /// Bytes read after the last newline: kept as bytes so a character
    /// split across two reads is decoded whole.
    partial: Vec<u8>,
    /// Inner calls announced and not finished (their ids, prefixed).
    open: HashSet<String>,
}

impl ForkTail {
    /// The tail for the Agent row `row` that asked `engine` to do `task`,
    /// in the chat whose directory (the hook's / the server's) is `dir`.
    pub fn new(dir: &Path, row: &str, engine: CrossEngine, task: &str) -> Self {
        Self {
            row: row.to_string(),
            forks: dir.join(CROSS_DIR),
            engine,
            suffix: format!("-{}-{}.jsonl", engine.agent_type(), task_key(task)),
            since: SystemTime::now()
                .checked_sub(EARLY)
                .unwrap_or(SystemTime::UNIX_EPOCH),
            path: None,
            offset: 0,
            partial: Vec::new(),
            open: HashSet::new(),
        }
    }

    /// The stream file, once it exists: the oldest of this row's name made
    /// since the row started that no other tail has taken.
    fn find(&mut self) -> Option<PathBuf> {
        if self.path.is_none() {
            let mut best: Option<(String, PathBuf)> = None;
            for e in std::fs::read_dir(&self.forks).ok()?.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if !name.ends_with(&self.suffix) {
                    continue;
                }
                let fresh = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t >= self.since);
                if fresh && best.as_ref().is_none_or(|(b, _)| name < *b) {
                    // Only a free file competes; claimed ones are skipped.
                    let taken = CLAIMED
                        .get()
                        .is_some_and(|c| c.lock().is_ok_and(|c| c.contains(&e.path())));
                    if !taken {
                        best = Some((name, e.path()));
                    }
                }
            }
            if let Some((_, p)) = best
                && claim(&p)
            {
                self.path = Some(p);
            }
        }
        self.path.clone()
    }

    /// What the helper did since the last look, each wrapped under the row.
    pub fn poll(&mut self) -> Vec<TurnEvent> {
        let Some(path) = self.find() else {
            return Vec::new();
        };
        let Ok(mut f) = std::fs::File::open(&path) else {
            return Vec::new();
        };
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }
        let mut buf = Vec::new();
        let Ok(n) = f.take(READ_CAP).read_to_end(&mut buf) else {
            return Vec::new();
        };
        self.offset += n as u64;
        self.partial.extend_from_slice(&buf);
        let mut out = Vec::new();
        while let Some(at) = self.partial.iter().position(|b| *b == b'\n') {
            let bytes: Vec<u8> = self.partial.drain(..=at).collect();
            let line = String::from_utf8_lossy(&bytes).into_owned();
            let prefix = format!("{}:", self.row);
            for e in events_of(self.engine, line.trim(), &prefix, &mut self.open) {
                out.push(TurnEvent::Subagent {
                    parent_tool_use_id: self.row.clone(),
                    event: Box::new(e),
                });
            }
        }
        out
    }

    /// The calls still open when the row closes, closed (a helper stopped
    /// mid-call leaves no spinning row).
    pub fn close(&mut self) -> Vec<TurnEvent> {
        let mut out = self.poll();
        let mut left: Vec<String> = self.open.drain().collect();
        left.sort();
        for id in left {
            out.push(TurnEvent::Subagent {
                parent_tool_use_id: self.row.clone(),
                event: Box::new(TurnEvent::ToolResult {
                    tool_use_id: id,
                    name: String::new(),
                    content: "[ended with the helper]".into(),
                    is_error: false,
                }),
            });
        }
        out
    }
}

/// A tail's event with every secret he typed (item 766) replaced, as the
/// main stream's lines are: a helper that prints one in its own steps shows
/// and logs the mark instead (finding 2 of the 1251 review).
pub fn scrub_event(scrub: &crate::secret::Scrub, event: TurnEvent) -> TurnEvent {
    if scrub.is_empty() {
        return event;
    }
    match event {
        TurnEvent::Subagent {
            parent_tool_use_id,
            event,
        } => TurnEvent::Subagent {
            parent_tool_use_id,
            event: Box::new(scrub_event(scrub, *event)),
        },
        TurnEvent::TextDelta { text } => TurnEvent::TextDelta {
            text: scrub.text(&text),
        },
        TurnEvent::ToolCall { id, name, input } => TurnEvent::ToolCall {
            id,
            name,
            input: scrub.value(&input),
        },
        TurnEvent::ToolResult {
            tool_use_id,
            name,
            content,
            is_error,
        } => TurnEvent::ToolResult {
            tool_use_id,
            name,
            content: scrub.text(&content),
            is_error,
        },
        // Full review 2026-12-16, S3: the model's own compaction may restate
        // a value; an aside's goes to the phone too (item 1297a).
        TurnEvent::Compacted { summary } => TurnEvent::Compacted {
            summary: scrub.text(&summary),
        },
        other => other,
    }
}

/// How often a turn loop looks at its open tails.
pub const TICK: Duration = Duration::from_secs(1);

/// The tails of a turn's open cross-helper Agent rows (item 1216 owed,
/// 2026-12-11): fed every event the turn shows, it starts a tail on an
/// `Agent` call whose `subagent_type` is one of `engines`, and on that
/// row's result hands back the tail's last steps (and closes its open
/// calls) to show *before* the result. Polled on [`TICK`] while any is open.
pub struct Tails {
    dir: Option<PathBuf>,
    engines: &'static [CrossEngine],
    open: Vec<ForkTail>,
    scrub: crate::secret::Scrub,
}

impl Tails {
    /// `dir`: the chat's directory whose `forks/` the helpers write to
    /// (`None`: no helper of this chat can run, so nothing is tailed).
    pub fn new(dir: Option<PathBuf>, engines: &'static [CrossEngine]) -> Self {
        Self {
            dir: dir.filter(|d| !d.as_os_str().is_empty()),
            engines,
            open: Vec::new(),
            scrub: Default::default(),
        }
    }

    /// Every step this hands back is scrubbed of `scrub`'s secrets (item
    /// 766), as the main stream's lines are.
    pub fn with_scrub(mut self, scrub: crate::secret::Scrub) -> Self {
        self.scrub = scrub;
        self
    }

    fn scrubbed(&self, events: Vec<TurnEvent>) -> Vec<TurnEvent> {
        events
            .into_iter()
            .map(|e| scrub_event(&self.scrub, e))
            .collect()
    }

    /// A Claude chat's: the roster's three types (`claude` there is one of
    /// his own agent types, not a cross helper).
    pub fn for_claude(dir: Option<PathBuf>) -> Self {
        Self::new(dir, &CrossEngine::ALL)
    }

    /// A ChatGPT or Gemini chat's (`ask_engine`'s four callees).
    pub fn for_ask_engine(dir: Option<PathBuf>) -> Self {
        Self::new(dir, &CrossEngine::CALLEES)
    }

    pub fn active(&self) -> bool {
        !self.open.is_empty()
    }

    /// Look at one event the turn is about to show; what to show first.
    pub fn observe(&mut self, event: &TurnEvent) -> Vec<TurnEvent> {
        match event {
            TurnEvent::ToolCall { id, name, input } if crate::agent::brief::is_spawn(name) => {
                if let Some(dir) = &self.dir
                    && let Some(engine) = input
                        .get("subagent_type")
                        .and_then(Value::as_str)
                        .and_then(|t| self.engines.iter().copied().find(|e| e.agent_type() == t))
                    && let Some(task) = input.get("prompt").and_then(Value::as_str)
                    && !self.open.iter().any(|t| t.row == *id)
                {
                    self.open.push(ForkTail::new(dir, id, engine, task));
                }
                Vec::new()
            }
            TurnEvent::ToolResult { tool_use_id, .. } => {
                match self.open.iter().position(|t| t.row == *tool_use_id) {
                    Some(at) => {
                        let steps = self.open.remove(at).close();
                        self.scrubbed(steps)
                    }
                    None => Vec::new(),
                }
            }
            _ => Vec::new(),
        }
    }

    /// What every open tail's helper did since the last look.
    pub fn poll(&mut self) -> Vec<TurnEvent> {
        let steps = self.open.iter_mut().flat_map(ForkTail::poll).collect();
        self.scrubbed(steps)
    }

    /// The turn ended: every tail's last steps, its open calls closed.
    pub fn finish(&mut self) -> Vec<TurnEvent> {
        let steps = self.open.drain(..).flat_map(|mut t| t.close()).collect();
        self.scrubbed(steps)
    }
}

/// A Codex item's row name, by its type.
fn codex_name(item: &Value) -> String {
    let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "command_execution" => crate::codex::translate::SHELL.into(),
        "file_change" => crate::codex::translate::APPLY_PATCH.into(),
        "web_search" => crate::codex::translate::WEB_SEARCH.into(),
        // Item 1329: an MCP call is Claude Code's name for its tool.
        "mcp_tool_call" => {
            let part = |k: &str| item.get(k).and_then(Value::as_str).unwrap_or("?");
            format!("mcp__{}__{}", part("server"), part("tool"))
        }
        other => other.to_string(),
    }
}

/// The inner events one stream line makes (unwrapped). Ids are prefixed
/// with `prefix` so two helpers' calls never share one.
pub fn events_of(
    engine: CrossEngine,
    line: &str,
    prefix: &str,
    open: &mut HashSet<String>,
) -> Vec<TurnEvent> {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    let str_of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let mut out = Vec::new();
    match engine {
        CrossEngine::ChatGpt => {
            let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
            let item = &v["item"];
            let itype = item.get("type").and_then(Value::as_str).unwrap_or("");
            let id = format!("{prefix}{}", str_of(item, "id").unwrap_or_default());
            match (kind, itype) {
                ("item.completed", "agent_message") => {
                    if let Some(t) = str_of(item, "text").filter(|t| !t.trim().is_empty()) {
                        out.push(TurnEvent::TextDelta { text: t });
                    }
                }
                (_, "reasoning") | (_, "") => {}
                ("item.started", _) | ("item.completed", _) => {
                    let input = match itype {
                        "command_execution" => {
                            json!({ "command": str_of(item, "command").unwrap_or_default() })
                        }
                        // Item 1329: its arguments, as a Claude row's input.
                        "mcp_tool_call" => item
                            .get("arguments")
                            .filter(|a| a.is_object())
                            .cloned()
                            .unwrap_or_else(|| json!({})),
                        _ => {
                            let mut i = item.clone();
                            if let Some(o) = i.as_object_mut() {
                                o.remove("id");
                                o.remove("type");
                                o.remove("aggregated_output");
                                o.remove("status");
                            }
                            i
                        }
                    };
                    if open.insert(id.clone()) {
                        out.push(TurnEvent::ToolCall {
                            id: id.clone(),
                            name: codex_name(item),
                            input,
                        });
                    }
                    if kind == "item.completed" {
                        open.remove(&id);
                        out.push(TurnEvent::ToolResult {
                            tool_use_id: id,
                            name: codex_name(item),
                            content: str_of(item, "aggregated_output").unwrap_or_default(),
                            is_error: item
                                .get("exit_code")
                                .and_then(Value::as_i64)
                                .is_some_and(|c| c != 0)
                                || str_of(item, "status").as_deref() == Some("failed"),
                        });
                    }
                }
                _ => {}
            }
        }
        CrossEngine::Gemini => {
            if v.get("event").and_then(Value::as_str) != Some("step_update") {
                return out;
            }
            let st = &v["step_update"];
            match st.get("step_type").and_then(Value::as_str) {
                Some("tool") => {
                    let name = str_of(st, "tool_name").unwrap_or_else(|| "tool".into());
                    let id = format!(
                        "{prefix}{}",
                        st.get("step_index").and_then(Value::as_u64).unwrap_or(0)
                    );
                    if open.insert(id.clone()) {
                        out.push(TurnEvent::ToolCall {
                            id: id.clone(),
                            name: name.clone(),
                            input: json!({}),
                        });
                    }
                    let state = st.get("state").and_then(Value::as_str).unwrap_or("");
                    if matches!(state, "DONE" | "ERROR" | "FAILED" | "CANCELED") {
                        open.remove(&id);
                        out.push(TurnEvent::ToolResult {
                            tool_use_id: id,
                            name,
                            content: String::new(),
                            is_error: state != "DONE",
                        });
                    }
                }
                Some("agent_response") => {
                    if let Some(t) = str_of(st, "text_delta").filter(|t| !t.is_empty()) {
                        out.push(TurnEvent::TextDelta { text: t });
                    }
                }
                _ => {}
            }
        }
        CrossEngine::OpenRouter | CrossEngine::Claude => {
            let blocks = v["message"]["content"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            match v.get("type").and_then(Value::as_str) {
                Some("assistant") => {
                    for b in blocks {
                        match b.get("type").and_then(Value::as_str) {
                            Some("text") => {
                                if let Some(t) = str_of(&b, "text").filter(|t| !t.trim().is_empty())
                                {
                                    out.push(TurnEvent::TextDelta { text: t });
                                }
                            }
                            Some("tool_use") => {
                                let id =
                                    format!("{prefix}{}", str_of(&b, "id").unwrap_or_default());
                                if open.insert(id.clone()) {
                                    out.push(TurnEvent::ToolCall {
                                        id,
                                        name: str_of(&b, "name").unwrap_or_default(),
                                        input: b.get("input").cloned().unwrap_or(json!({})),
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
                Some("user") => {
                    for b in blocks {
                        if b.get("type").and_then(Value::as_str) != Some("tool_result") {
                            continue;
                        }
                        let id =
                            format!("{prefix}{}", str_of(&b, "tool_use_id").unwrap_or_default());
                        if !open.remove(&id) {
                            continue;
                        }
                        let content = match b.get("content") {
                            Some(Value::String(s)) => s.clone(),
                            Some(Value::Array(parts)) => parts
                                .iter()
                                .filter_map(|p| p.get("text").and_then(Value::as_str))
                                .collect::<Vec<_>>()
                                .join("\n"),
                            _ => String::new(),
                        };
                        out.push(TurnEvent::ToolResult {
                            tool_use_id: id,
                            name: String::new(),
                            content,
                            is_error: b.get("is_error").and_then(Value::as_bool) == Some(true),
                        });
                    }
                }
                _ => {}
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(events: &[TurnEvent]) -> Vec<String> {
        events
            .iter()
            .map(|e| match e {
                TurnEvent::Subagent {
                    parent_tool_use_id,
                    event,
                } => format!("{parent_tool_use_id}>{}", names(&[(**event).clone()])[0]),
                TurnEvent::ToolCall { id, name, .. } => format!("call {id} {name}"),
                TurnEvent::ToolResult {
                    tool_use_id,
                    is_error,
                    ..
                } => format!("result {tool_use_id} {is_error}"),
                TurnEvent::TextDelta { text } => format!("text {text}"),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn each_engines_stream_makes_calls_results_and_words() {
        let mut open = HashSet::new();
        let codex = [
            r#"{"type":"item.started","item":{"id":"item_0","type":"command_execution","command":"cat a","aggregated_output":"","exit_code":null,"status":"in_progress"}}"#,
            r#"{"type":"item.completed","item":{"id":"item_0","type":"command_execution","command":"cat a","aggregated_output":"hi\n","exit_code":0,"status":"completed"}}"#,
            r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"Done."}}"#,
        ];
        let got: Vec<TurnEvent> = codex
            .iter()
            .flat_map(|l| events_of(CrossEngine::ChatGpt, l, "r:", &mut open))
            .collect();
        assert_eq!(
            names(&got),
            ["call r:item_0 shell", "result r:item_0 false", "text Done."]
        );
        assert!(open.is_empty());
        // Item 1329: a helper's MCP call is Claude's row for its tool.
        let mcp = r#"{"type":"item.started","item":{"id":"item_2","type":"mcp_tool_call","server":"playwright","tool":"browser_navigate","status":"in_progress","arguments":{"url":"https://example.com"}}}"#;
        let got = events_of(CrossEngine::ChatGpt, mcp, "r:", &mut open);
        assert!(
            matches!(&got[..], [TurnEvent::ToolCall { name, input, .. }]
                if name == "mcp__playwright__browser_navigate"
                    && *input == json!({"url": "https://example.com"})),
            "{got:?}"
        );
        open.clear();

        let gemini = [
            r#"{"event":"step_update","step_update":{"step_index":2,"state":"ACTIVE","step_type":"tool","tool_name":"read_file"}}"#,
            r#"{"event":"step_update","step_update":{"step_index":2,"state":"DONE","step_type":"tool","tool_name":"read_file"}}"#,
            r#"{"event":"step_update","step_update":{"step_index":3,"state":"ACTIVE","step_type":"agent_response","text_delta":"The code"}}"#,
        ];
        let got: Vec<TurnEvent> = gemini
            .iter()
            .flat_map(|l| events_of(CrossEngine::Gemini, l, "g:", &mut open))
            .collect();
        assert_eq!(
            names(&got),
            ["call g:2 read_file", "result g:2 false", "text The code"]
        );

        let claude = [
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"a"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"hi"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"It says hi."}]}}"#,
        ];
        let got: Vec<TurnEvent> = claude
            .iter()
            .flat_map(|l| events_of(CrossEngine::Claude, l, "c:", &mut open))
            .collect();
        assert_eq!(
            names(&got),
            ["call c:t1 Read", "result c:t1 false", "text It says hi."]
        );
    }

    #[test]
    fn the_tail_finds_its_own_file_reads_as_it_grows_and_closes_open_calls() {
        let dir = std::env::temp_dir().join(format!(
            "nightloom-cross-tail-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let forks = dir.join(CROSS_DIR);
        std::fs::create_dir_all(&forks).unwrap();
        let task = "Read note.txt and report.";
        let mut tail = ForkTail::new(&dir, "row1", CrossEngine::Claude, task);
        assert!(tail.poll().is_empty(), "no file yet");
        // Another task's file and another engine's are not this row's.
        let other = forks.join(format!(
            "20261211T000000.000-1-0-claude-{}.jsonl",
            task_key("x")
        ));
        std::fs::write(&other, "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"no\"}]}}\n").unwrap();
        let mine = forks.join(format!(
            "20261211T000001.000-1-1-claude-{}.jsonl",
            task_key(task)
        ));
        std::fs::write(
            &mine,
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"Read\",\"input\":{}}]}}\n{\"type\":\"user\",",
        )
        .unwrap();
        assert_eq!(names(&tail.poll()), ["row1>call row1:t1 Read"]);
        // Half a line waits for its end.
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&mine)
            .unwrap();
        writeln!(f, "\"message\":{{\"content\":[]}}}}").unwrap();
        writeln!(
            f,
            "{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"tool_use\",\"id\":\"t2\",\"name\":\"Grep\",\"input\":{{}}}}]}}}}"
        )
        .unwrap();
        assert_eq!(names(&tail.poll()), ["row1>call row1:t2 Grep"]);
        // Stopped mid-call: both open calls close with the row.
        assert_eq!(
            names(&tail.close()),
            ["row1>result row1:t1 false", "row1>result row1:t2 false"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1216 owed: a turn's tails start on a cross helper's Agent row
    /// only, read its stream while it runs, and hand back its last steps
    /// before the row's result.
    #[test]
    fn tails_follow_cross_rows_only_and_close_before_the_result() {
        let dir = std::env::temp_dir().join(format!(
            "nightloom-cross-tails-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let forks = dir.join(CROSS_DIR);
        std::fs::create_dir_all(&forks).unwrap();
        let task = "Read b.txt and report.";
        let call = |id: &str, kind: &str| TurnEvent::ToolCall {
            id: id.into(),
            name: "Agent".into(),
            input: json!({"subagent_type": kind, "prompt": task}),
        };
        // A Claude chat's own `claude` agent type is not a cross helper.
        let mut claude = Tails::for_claude(Some(dir.clone()));
        assert!(claude.observe(&call("a", "claude")).is_empty());
        assert!(!claude.active());
        let mut tails = Tails::for_ask_engine(Some(dir.clone()));
        tails.observe(&call("row9", "claude"));
        assert!(tails.active());
        assert!(tails.poll().is_empty(), "no file yet");
        std::fs::write(
            forks.join(format!("20261211T000002.000-1-2-claude-{}.jsonl", task_key(task))),
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"Read\",\"input\":{}}]}}\n",
        )
        .unwrap();
        assert_eq!(names(&tails.poll()), ["row9>call row9:t1 Read"]);
        let before = tails.observe(&TurnEvent::ToolResult {
            tool_use_id: "row9".into(),
            name: "Agent".into(),
            content: "report".into(),
            is_error: false,
        });
        assert_eq!(names(&before), ["row9>result row9:t1 false"]);
        assert!(!tails.active());
        // No directory: nothing is tailed.
        let mut none = Tails::for_ask_engine(None);
        none.observe(&call("r", "gemini"));
        assert!(!none.active());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_forks(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "nightloom-cross-tail-{name}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let forks = dir.join(CROSS_DIR);
        std::fs::create_dir_all(&forks).unwrap();
        (dir, forks)
    }

    fn say(text: &str) -> String {
        format!(
            "{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"{text}\"}}]}}}}\n"
        )
    }

    /// Item 1251 review: two helpers with the same engine and task each
    /// read their own file, not the same one.
    #[test]
    fn two_tails_with_the_same_task_get_distinct_files() {
        let (dir, forks) = temp_forks("distinct");
        let task = "Read same.txt and report.";
        let name = |n: u32| {
            format!(
                "20261211T00000{n}.000-1-{n}-claude-{}.jsonl",
                task_key(task)
            )
        };
        let mut a = ForkTail::new(&dir, "rowA", CrossEngine::Claude, task);
        let mut b = ForkTail::new(&dir, "rowB", CrossEngine::Claude, task);
        std::fs::write(forks.join(name(1)), say("first")).unwrap();
        assert_eq!(names(&a.poll()), ["rowA>text first"]);
        assert!(b.poll().is_empty(), "the first file is A's");
        std::fs::write(forks.join(name(2)), say("second")).unwrap();
        assert_eq!(names(&b.poll()), ["rowB>text second"]);
        assert!(a.poll().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1251 review: a character split across two reads is whole.
    #[test]
    fn a_character_split_across_reads_is_not_broken() {
        let (dir, forks) = temp_forks("utf8");
        let task = "Read utf.txt and report.";
        let mut tail = ForkTail::new(&dir, "r", CrossEngine::Claude, task);
        let path = forks.join(format!(
            "20261211T000001.000-1-1-claude-{}.jsonl",
            task_key(task)
        ));
        let line = say("caf\u{e9} \u{4e16}");
        let bytes = line.as_bytes();
        let cut = line.find('\u{4e16}').unwrap() + 1; // inside the 3-byte char
        std::fs::write(&path, &bytes[..cut]).unwrap();
        assert!(tail.poll().is_empty());
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(&bytes[cut..]).unwrap();
        assert_eq!(names(&tail.poll()), ["r>text caf\u{e9} \u{4e16}"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1251 review: a tail's steps go through the item-766 scrub.
    #[test]
    fn a_tails_steps_are_scrubbed_of_typed_secrets() {
        let (dir, _) = temp_forks("scrub");
        let store = crate::secret::Store::at(dir.join("s"));
        store.put("c", "TOKEN", "fake-secret-value-1251").unwrap();
        let scrub = crate::secret::Scrub::default();
        scrub.add(store.get("c", "TOKEN").unwrap());
        let wrap = |e| TurnEvent::Subagent {
            parent_tool_use_id: "r".into(),
            event: Box::new(e),
        };
        let shown = format!(
            "{:?}",
            [
                wrap(TurnEvent::TextDelta {
                    text: "key fake-secret-value-1251".into()
                }),
                wrap(TurnEvent::ToolCall {
                    id: "t".into(),
                    name: "Bash".into(),
                    input: json!({"command": "curl -H fake-secret-value-1251"}),
                }),
                wrap(TurnEvent::ToolResult {
                    tool_use_id: "t".into(),
                    name: String::new(),
                    content: "fake-secret-value-1251".into(),
                    is_error: false,
                }),
            ]
            .map(|e| scrub_event(&scrub, e))
        );
        assert!(!shown.contains("fake-secret"), "{shown}");
        assert!(shown.contains("[secret TOKEN]"), "{shown}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Full review 2026-12-16, S3: the model's own compaction summary is
    /// scrubbed of a value he typed — an aside's goes to the phone.
    #[test]
    fn a_compaction_summary_is_scrubbed_of_typed_secrets() {
        let (dir, _) = temp_forks("scrub-compacted");
        let store = crate::secret::Store::at(dir.join("s"));
        store.put("c", "TOKEN", "fake-secret-value-s3").unwrap();
        let scrub = crate::secret::Scrub::default();
        scrub.add(store.get("c", "TOKEN").unwrap());
        let out = scrub_event(
            &scrub,
            TurnEvent::Compacted {
                summary: "he gave fake-secret-value-s3 for the login".into(),
            },
        );
        match out {
            TurnEvent::Compacted { summary } => {
                assert!(!summary.contains("fake-secret-value-s3"), "{summary}");
                assert!(summary.contains("for the login"), "{summary}");
            }
            other => panic!("{other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
