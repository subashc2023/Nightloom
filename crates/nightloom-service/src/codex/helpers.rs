//! Codex's own helpers in the subagents panel (item 1183, 2026-12-05).
//!
//! With `multi_agent` on (Codex CLI 0.173's default) the model starts
//! helpers through its collab tools. The app-server reports each call as a
//! `collabAgentToolCall` item on the calling thread (`spawnAgent` names the
//! new thread in `receiverThreadIds`; `wait` carries each helper's report
//! in `agentsStates`), and **streams the helper's own thread on the same
//! connection**, every notification tagged with the helper's `threadId`
//! (measured against the real app-server, 2026-12-05,
//! `notes/runner-design/1183-report-2026-12-05.md`). Before this the turn
//! loop read every thread as the chat's own: a helper's words streamed into
//! the reply and its commands showed as the chat's rows.
//!
//! Here a helper is what a Claude Code subagent is to the window: the
//! spawning call is an `Agent` row, the helper's items arrive as
//! [`TurnEvent::Subagent`] under it (so the log keeps them as its
//! `<subagent>` narrative and a reopened chat rebuilds the row), and its
//! standing as [`TurnEvent::SubagentStatus`] keyed by that call.

use std::collections::HashMap;
use std::time::Instant;

use nightloom_core::Usage;
use serde_json::{Value, json};

use super::translate;
use crate::TurnEvent;

/// The row name a spawning call gets: Claude Code's, so the transcript's
/// helper row, the panel's link and the log's rebuild all read it.
pub const AGENT_TOOL: &str = "Agent";

/// What the panel calls a Codex helper's type; the window reads it to know
/// the row is no Claude Code subagent (its Ask box is Claude's).
pub const HELPER_TYPE: &str = "ChatGPT helper";

/// The spawning call's result: Codex starts a helper and answers at once.
pub const STARTED: &str =
    "Started a helper. It works on its own; its report comes back to the chat's agent.";

/// How many notifications of a thread not yet known are kept for it (a
/// helper's first lines can come before the call that names it ends).
const EARLY_KEEP: usize = 200;

/// A helper's panel row from its figures.
#[allow(clippy::too_many_arguments)]
pub fn status_event(
    subagent_type: &str,
    spawn_id: &str,
    task_id: &str,
    description: &str,
    prompt: &str,
    status: &str,
    model: Option<String>,
    started: Instant,
    usage: Usage,
    tool_uses: u32,
    rounds: u32,
) -> TurnEvent {
    TurnEvent::SubagentStatus {
        tool_use_id: spawn_id.to_string(),
        task_id: task_id.to_string(),
        subagent_type: subagent_type.into(),
        description: description.to_string(),
        prompt: prompt.to_string(),
        status: status.to_string(),
        background: true,
        model,
        tokens: usage.input_tokens + usage.output_tokens,
        tool_uses,
        duration_ms: started.elapsed().as_millis() as u64,
        usage,
        rounds,
    }
}

/// A helper's task in a few words: the prompt's first line, cut.
pub fn describe(prompt: &str) -> String {
    let line = prompt
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("helper")
        .trim();
    if line.chars().count() <= 60 {
        return line.to_string();
    }
    let cut: String = line.chars().take(57).collect();
    format!("{}…", cut.trim_end())
}

/// The input an `Agent` row shows (Claude Code's keys).
pub fn agent_input(kind: &str, description: &str, prompt: &str, model: Option<&str>) -> Value {
    let mut input = json!({
        "description": description,
        "subagent_type": kind,
        "prompt": prompt,
    });
    if let Some(m) = model {
        input["model"] = json!(m);
    }
    input
}

/// One helper thread.
struct Child {
    spawn_id: String,
    /// The thread that started it: the chat's, or another helper's.
    parent: String,
    description: String,
    prompt: String,
    model: Option<String>,
    status: String,
    started: Instant,
    usage: Usage,
    tool_uses: u32,
    rounds: u32,
    /// Its tool items announced and not finished.
    open: HashMap<String, String>,
    /// Its rows' inputs, for an approval card.
    inputs: HashMap<String, Value>,
}

/// The helpers of one turn.
#[derive(Default)]
pub struct Helpers {
    /// The chat's own thread.
    main: String,
    children: HashMap<String, Child>,
    /// Spawning calls still open: call id → the calling thread.
    spawning: HashMap<String, String>,
    /// Notifications of threads not yet named by a spawn, in order.
    early: HashMap<String, Vec<(String, Value)>>,
}

impl Helpers {
    pub fn new(main: &str) -> Self {
        Self {
            main: main.to_string(),
            ..Self::default()
        }
    }

    /// The chat's own thread.
    pub fn main(&self) -> &str {
        &self.main
    }

    /// The helper thread a notification is about, or `None` for the
    /// chat's own (or one that names no thread).
    pub fn other_thread<'a>(&self, params: &'a Value) -> Option<&'a str> {
        let thread = params.get("threadId").and_then(Value::as_str)?;
        (!self.main.is_empty() && thread != self.main).then_some(thread)
    }

    /// Whether an item id is one of a helper's rows (its approval belongs
    /// under the helper, not the chat).
    pub fn owns_item(&self, item: &str) -> bool {
        self.children.values().any(|c| c.open.contains_key(item))
    }

    /// A helper's row input, for its approval card.
    pub fn item_input(&self, item: &str) -> Option<Value> {
        self.children
            .values()
            .find_map(|c| c.inputs.get(item).cloned())
    }

    /// `event`, as it reads from the chat: wrapped once per helper level
    /// between `thread` and the chat's thread.
    fn wrap(&self, thread: &str, event: TurnEvent) -> TurnEvent {
        let mut event = event;
        let mut at = thread.to_string();
        // A bounded walk: a parent loop in Codex's ids cannot hang the turn.
        for _ in 0..16 {
            if at == self.main {
                return event;
            }
            let Some(c) = self.children.get(&at) else {
                return event;
            };
            event = TurnEvent::Subagent {
                parent_tool_use_id: c.spawn_id.clone(),
                event: Box::new(event),
            };
            at = c.parent.clone();
        }
        event
    }

    fn status_of(&self, thread: &str) -> Option<TurnEvent> {
        let c = self.children.get(thread)?;
        Some(status_event(
            HELPER_TYPE,
            &c.spawn_id,
            thread,
            &c.description,
            &c.prompt,
            &c.status,
            c.model.clone(),
            c.started,
            c.usage,
            c.tool_uses,
            c.rounds,
        ))
    }

    /// A `collabAgentToolCall` item on `thread` (the chat's or a helper's):
    /// the events it makes, wrapped for the chat.
    pub fn collab(&mut self, thread: &str, item: &Value, completed: bool) -> Vec<TurnEvent> {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() {
            return Vec::new();
        }
        let tool = item.get("tool").and_then(Value::as_str).unwrap_or("");
        let status = item.get("status").and_then(Value::as_str).unwrap_or("");
        let failed = matches!(status, "failed" | "interrupted");
        let prompt = item.get("prompt").and_then(Value::as_str).unwrap_or("");
        let model = item
            .get("model")
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty());
        let mut out = Vec::new();
        let opened = self.spawning.contains_key(id) || self.collab_open(thread, id);
        if !opened {
            let (name, input) = if tool == "spawnAgent" {
                (
                    AGENT_TOOL.to_string(),
                    agent_input(HELPER_TYPE, &describe(prompt), prompt, model),
                )
            } else {
                (collab_name(tool).to_string(), self.collab_input(item))
            };
            self.spawning.insert(id.to_string(), thread.to_string());
            out.push(self.wrap(
                thread,
                TurnEvent::ToolCall {
                    id: id.to_string(),
                    name: name.clone(),
                    input,
                },
            ));
        }
        if !completed {
            return out;
        }
        self.spawning.remove(id);
        let name = if tool == "spawnAgent" {
            AGENT_TOOL
        } else {
            collab_name(tool)
        };
        // The helpers' standing, as the call last saw them.
        let states = item
            .get("agentsStates")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let content = if tool == "spawnAgent" {
            if failed {
                "Codex could not start the helper.".to_string()
            } else {
                STARTED.to_string()
            }
        } else {
            self.states_text(&states)
        };
        out.push(self.wrap(
            thread,
            TurnEvent::ToolResult {
                tool_use_id: id.to_string(),
                name: name.to_string(),
                content,
                is_error: failed,
            },
        ));
        if tool == "spawnAgent" && !failed {
            let receivers: Vec<String> = item
                .get("receiverThreadIds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect();
            for child in receivers {
                if self.children.contains_key(&child) || child == self.main {
                    continue;
                }
                self.children.insert(
                    child.clone(),
                    Child {
                        spawn_id: id.to_string(),
                        parent: thread.to_string(),
                        description: describe(prompt),
                        prompt: prompt.to_string(),
                        model: model.map(String::from),
                        status: "running".into(),
                        started: Instant::now(),
                        usage: Usage::default(),
                        tool_uses: 0,
                        rounds: 0,
                        open: HashMap::new(),
                        inputs: HashMap::new(),
                    },
                );
                out.extend(self.status_of(&child));
                // What it said before the call that names it ended.
                for (method, params) in self.early.remove(&child).unwrap_or_default() {
                    out.extend(self.helper_notification(&child, &method, &params));
                }
            }
        }
        // A finished state the call reports closes the helper's row.
        for (child, state) in states {
            let word = match state.get("status").and_then(Value::as_str) {
                Some("completed") => "completed",
                Some("errored") => "failed",
                Some("interrupted" | "shutdown") => "stopped",
                _ => continue,
            };
            if let Some(c) = self.children.get_mut(&child)
                && c.status == "running"
            {
                c.status = word.into();
                out.extend(self.status_of(&child));
            }
        }
        out
    }

    fn collab_open(&self, thread: &str, id: &str) -> bool {
        self.children
            .get(thread)
            .is_some_and(|c| c.open.contains_key(id))
    }

    /// A non-spawning collab call's row input: the helpers it names.
    fn collab_input(&self, item: &Value) -> Value {
        let targets: Vec<String> = item
            .get("receiverThreadIds")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|t| {
                self.children
                    .get(t)
                    .map(|c| c.description.clone())
                    .unwrap_or_else(|| t.to_string())
            })
            .collect();
        let mut input = json!({ "helpers": targets });
        if let Some(p) = item
            .get("prompt")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
        {
            input["message"] = json!(p);
        }
        input
    }

    /// Each helper a call names, its standing and its last words.
    fn states_text(&self, states: &serde_json::Map<String, Value>) -> String {
        if states.is_empty() {
            return "Done.".into();
        }
        states
            .iter()
            .map(|(t, s)| {
                let who = self
                    .children
                    .get(t)
                    .map(|c| c.description.clone())
                    .unwrap_or_else(|| t.clone());
                let word = s.get("status").and_then(Value::as_str).unwrap_or("?");
                match s
                    .get("message")
                    .and_then(Value::as_str)
                    .filter(|m| !m.is_empty())
                {
                    Some(m) => format!("{who}: {word}\n{m}"),
                    None => format!("{who}: {word}"),
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// A notification on a helper's thread: the events it makes for the
    /// chat. A thread no spawn has named yet is kept for when one does.
    pub fn notification(&mut self, thread: &str, method: &str, params: &Value) -> Vec<TurnEvent> {
        if !self.children.contains_key(thread) {
            let kept = self.early.entry(thread.to_string()).or_default();
            if kept.len() < EARLY_KEEP {
                kept.push((method.to_string(), params.clone()));
            }
            return Vec::new();
        }
        self.helper_notification(thread, method, params)
    }

    fn helper_notification(
        &mut self,
        thread: &str,
        method: &str,
        params: &Value,
    ) -> Vec<TurnEvent> {
        let item = params.get("item").unwrap_or(&Value::Null);
        let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        let mut out = Vec::new();
        match method {
            "turn/started" => {
                let restarted = self.children.get_mut(thread).is_some_and(|c| {
                    let was = c.status != "running";
                    c.status = "running".into();
                    was
                });
                if restarted {
                    out.extend(self.status_of(thread));
                }
            }
            "turn/completed" => {
                let word = match params.pointer("/turn/status").and_then(Value::as_str) {
                    Some("interrupted") => "stopped",
                    Some("failed") => "failed",
                    _ => "completed",
                };
                if let Some(c) = self.children.get_mut(thread) {
                    c.status = word.into();
                }
                out.extend(self.status_of(thread));
            }
            "thread/tokenUsage/updated" => {
                if let (Some(u), _) = translate::usage_of(params)
                    && let Some(c) = self.children.get_mut(thread)
                {
                    c.usage = Usage {
                        input_tokens: u.input_tokens,
                        cache_read_tokens: u.cache_read_tokens,
                        output_tokens: c.usage.output_tokens + u.output_tokens,
                        ..Usage::default()
                    };
                    c.rounds += 1;
                    out.extend(self.status_of(thread));
                }
            }
            "item/started" | "item/completed" if kind == "collabAgentToolCall" => {
                out = self.collab(thread, item, method == "item/completed");
            }
            "item/started" => {
                if let Some(name) = translate::tool_name(item)
                    && !id.is_empty()
                {
                    out.extend(self.helper_call(thread, id, &name, item));
                }
            }
            "item/completed" => {
                if let Some(name) = translate::tool_name(item) {
                    if id.is_empty() {
                        return out;
                    }
                    out.extend(self.helper_call(thread, id, &name, item));
                    if let Some(c) = self.children.get_mut(thread) {
                        c.open.remove(id);
                        c.inputs.remove(id);
                    }
                    let (content, is_error) = translate::tool_result(item);
                    out.push(self.wrap(
                        thread,
                        TurnEvent::ToolResult {
                            tool_use_id: id.to_string(),
                            name,
                            content,
                            is_error,
                        },
                    ));
                    return out;
                }
                let event = match kind {
                    "agentMessage" => item
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|t| !t.trim().is_empty())
                        .map(|t| TurnEvent::TextDelta {
                            text: t.to_string(),
                        }),
                    "reasoning" => {
                        let s = translate::reasoning_summary(item);
                        (!s.trim().is_empty()).then_some(TurnEvent::ThinkingDelta { text: s })
                    }
                    _ => None,
                };
                if let Some(e) = event {
                    out.push(self.wrap(thread, e));
                }
            }
            _ => {}
        }
        out
    }

    /// A helper's tool row, announced once.
    fn helper_call(&mut self, thread: &str, id: &str, name: &str, item: &Value) -> Vec<TurnEvent> {
        let Some(c) = self.children.get_mut(thread) else {
            return Vec::new();
        };
        if c.open.contains_key(id) {
            return Vec::new();
        }
        let input = translate::tool_input(item);
        c.open.insert(id.to_string(), name.to_string());
        c.inputs.insert(id.to_string(), input.clone());
        c.tool_uses += 1;
        let call = self.wrap(
            thread,
            TurnEvent::ToolCall {
                id: id.to_string(),
                name: name.to_string(),
                input,
            },
        );
        let mut out = vec![call];
        out.extend(self.status_of(thread));
        out
    }
}

/// A collab call's row name (no colon: a log name any provider accepts).
fn collab_name(tool: &str) -> &'static str {
    match tool {
        "spawnAgent" => AGENT_TOOL,
        "wait" => "wait_agent",
        "sendInput" => "send_input",
        "resumeAgent" => "resume_agent",
        "closeAgent" => "close_agent",
        "sendMessage" => "send_message",
        "followupTask" => "followup_task",
        "interruptAgent" => "interrupt_agent",
        "listAgents" => "list_agents",
        _ => "collab_agent",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "main-thread";
    const CHILD: &str = "child-thread";

    fn spawn(completed: bool) -> Value {
        json!({
            "type": "collabAgentToolCall", "id": "exec-spawn", "tool": "spawnAgent",
            "status": if completed { "completed" } else { "inProgress" },
            "senderThreadId": MAIN,
            "receiverThreadIds": if completed { json!([CHILD]) } else { json!([]) },
            "prompt": "Run 'ls' and report the file count.", "model": "gpt-5.6-luna",
            "agentsStates": {},
        })
    }

    fn names(events: &[TurnEvent]) -> Vec<String> {
        events
            .iter()
            .map(|e| match e {
                TurnEvent::ToolCall { name, .. } => format!("call {name}"),
                TurnEvent::ToolResult { name, .. } => format!("result {name}"),
                TurnEvent::SubagentStatus { status, .. } => format!("status {status}"),
                TurnEvent::Subagent {
                    parent_tool_use_id,
                    event,
                } => {
                    format!(
                        "sub {parent_tool_use_id} {}",
                        names(&[(**event).clone()])[0]
                    )
                }
                TurnEvent::TextDelta { text } => format!("text {text}"),
                _ => "other".into(),
            })
            .collect()
    }

    /// The order the real app-server sent on 2026-12-05 (probe
    /// `codex1.log`): the spawn, the child's turn before the spawn ends,
    /// its items, its end, then `wait` with its report.
    #[test]
    fn a_spawned_helper_is_an_agent_row_with_its_own_items_under_it() {
        let mut h = Helpers::new(MAIN);
        let child = json!({ "threadId": CHILD });
        assert!(h.other_thread(&json!({ "threadId": MAIN })).is_none());
        assert_eq!(h.other_thread(&child), Some(CHILD));

        let mut seen = h.collab(MAIN, &spawn(false), false);
        // Early: the child's turn starts before the spawn item ends.
        seen.extend(h.notification(CHILD, "turn/started", &json!({ "threadId": CHILD })));
        seen.extend(h.collab(MAIN, &spawn(true), true));
        let cmd = json!({ "type": "commandExecution", "id": "exec-ls", "command": "ls",
            "status": "inProgress" });
        seen.extend(h.notification(CHILD, "item/started", &json!({ "item": cmd })));
        assert!(h.owns_item("exec-ls"));
        let mut done = cmd.clone();
        done["status"] = json!("completed");
        done["aggregatedOutput"] = json!("");
        done["exitCode"] = json!(0);
        seen.extend(h.notification(CHILD, "item/completed", &json!({ "item": done })));
        let said = json!({ "type": "agentMessage", "id": "m1", "text": "0 files." });
        seen.extend(h.notification(CHILD, "item/completed", &json!({ "item": said })));
        seen.extend(h.notification(
            CHILD,
            "turn/completed",
            &json!({ "turn": { "id": "t2", "status": "completed" } }),
        ));
        let wait = json!({ "type": "collabAgentToolCall", "id": "exec-wait", "tool": "wait",
            "status": "completed", "receiverThreadIds": [CHILD],
            "agentsStates": { CHILD: { "status": "completed", "message": "0 files." } } });
        seen.extend(h.collab(MAIN, &wait, true));

        assert_eq!(
            names(&seen),
            vec![
                "call Agent",
                "result Agent",
                "status running",
                "sub exec-spawn call shell",
                "status running",
                "sub exec-spawn result shell",
                "sub exec-spawn text 0 files.",
                "status completed",
                "call wait_agent",
                "result wait_agent",
            ]
        );
        let TurnEvent::ToolResult { content, .. } = &seen[9] else {
            panic!("wait's result")
        };
        assert!(content.contains("0 files."), "{content}");
        let TurnEvent::SubagentStatus {
            model,
            tool_uses,
            task_id,
            ..
        } = &seen[7]
        else {
            panic!("status")
        };
        assert_eq!(model.as_deref(), Some("gpt-5.6-luna"));
        assert_eq!(*tool_uses, 1);
        assert_eq!(task_id, CHILD);
    }

    #[test]
    fn a_helpers_own_helper_is_wrapped_twice() {
        let mut h = Helpers::new(MAIN);
        h.collab(MAIN, &spawn(true), true);
        let inner = json!({ "type": "collabAgentToolCall", "id": "exec-inner", "tool": "spawnAgent",
            "status": "completed", "receiverThreadIds": ["grandchild"], "prompt": "inner",
            "agentsStates": {} });
        let out = h.notification(CHILD, "item/completed", &json!({ "item": inner }));
        assert_eq!(names(&out)[0], "sub exec-spawn call Agent");
        let said = json!({ "type": "agentMessage", "id": "g1", "text": "hi" });
        let out = h.notification("grandchild", "item/completed", &json!({ "item": said }));
        let TurnEvent::Subagent {
            parent_tool_use_id,
            event,
        } = &out[0]
        else {
            panic!("wrapped")
        };
        assert_eq!(parent_tool_use_id, "exec-spawn");
        assert!(
            matches!(&**event, TurnEvent::Subagent { parent_tool_use_id, .. } if parent_tool_use_id == "exec-inner")
        );
    }

    #[test]
    fn a_long_prompt_is_described_by_its_first_line_cut() {
        assert_eq!(describe("\n  Find the bug\nmore"), "Find the bug");
        let long = "x".repeat(80);
        assert_eq!(describe(&long).chars().count(), 58);
    }
}
