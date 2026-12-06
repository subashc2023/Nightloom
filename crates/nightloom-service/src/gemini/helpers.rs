//! Antigravity's own helpers in the subagents panel (item 1183,
//! 2026-12-05).
//!
//! Measured against the real `agy acp` 1.5.24 (2026-12-05,
//! `notes/runner-design/1183-report-2026-12-05.md`): the model starts a
//! helper with a `tool_call` named `invoke_subagent` (rawInput `Prompt`,
//! `Role`, `TypeName`), finished at once; the helper's own tool calls then
//! arrive in the **same session**, each `toolCallId` written
//! `<helper conversation id>:<call id>`, its permission requests too; its
//! words are not sent; the prompt's answer waits until it is done. Nothing
//! says which launch a conversation id belongs to, so the first id seen
//! after a launch is that launch's (one helper at a time: exact; several at
//! once: first come, first matched — inferred).
//!
//! The launch is an `Agent` row, the helper's calls are
//! [`TurnEvent::Subagent`] under it, its standing
//! [`TurnEvent::SubagentStatus`]: running from the launch, done when the
//! turn ends (the CLI holds the turn open until its helpers finish).

use std::collections::HashMap;
use std::time::Instant;

use nightloom_core::Usage;
use serde_json::{Value, json};

use super::translate;
use crate::TurnEvent;
use crate::codex::helpers::{AGENT_TOOL, STARTED, agent_input, describe, status_event};

/// What the panel calls an Antigravity helper's type (the window reads it
/// to know the row is no Claude Code subagent).
pub const HELPER_TYPE: &str = "Gemini helper";

/// Antigravity's helper-launching tool.
pub const LAUNCH_TOOL: &str = "invoke_subagent";

struct Launch {
    id: String,
    description: String,
    prompt: String,
    /// The helper's conversation id, once one of its calls named it.
    child: Option<String>,
    status: String,
    started: Instant,
    tool_uses: u32,
    /// Whether its launch call has been answered.
    answered: bool,
}

/// The helpers of one turn.
#[derive(Default)]
pub struct Helpers {
    launches: Vec<Launch>,
    /// A helper's calls announced and not finished: id → (launch, name).
    open: HashMap<String, (usize, String)>,
    inputs: HashMap<String, Value>,
    /// Calls already finished here.
    done: std::collections::HashSet<String>,
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// Whether a call is a helper launch.
fn is_launch(call: &Value) -> bool {
    text(call, "name") == Some(LAUNCH_TOOL)
        || text(call, "title").is_some_and(|t| t.ends_with(LAUNCH_TOOL))
}

/// The helper conversation a call id names (`<uuid>:<call>`), if any.
fn child_of(id: &str) -> Option<&str> {
    let (prefix, rest) = id.split_once(':')?;
    let uuid_like = prefix.len() == 36
        && prefix.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        && prefix.matches('-').count() == 4;
    (uuid_like && !rest.is_empty()).then_some(prefix)
}

impl Helpers {
    fn row(&self, i: usize) -> TurnEvent {
        let l = &self.launches[i];
        status_event(
            HELPER_TYPE,
            &l.id,
            l.child.as_deref().unwrap_or(&l.id),
            &l.description,
            &l.prompt,
            &l.status,
            None,
            l.started,
            Usage::default(),
            l.tool_uses,
            0,
        )
    }

    fn under(&self, i: usize, event: TurnEvent) -> TurnEvent {
        TurnEvent::Subagent {
            parent_tool_use_id: self.launches[i].id.clone(),
            event: Box::new(event),
        }
    }

    /// The launch a helper conversation belongs to: the one it already
    /// matched, else the oldest launch with no conversation yet.
    fn launch_of(&mut self, child: &str) -> Option<usize> {
        if let Some(i) = self
            .launches
            .iter()
            .position(|l| l.child.as_deref() == Some(child))
        {
            return Some(i);
        }
        let i = self.launches.iter().position(|l| l.child.is_none())?;
        self.launches[i].child = Some(child.to_string());
        Some(i)
    }

    /// A row's name and input when it is a helper's (for its approval card).
    pub fn call(&self, id: &str) -> Option<(String, Value)> {
        let (_, name) = self.open.get(id)?;
        Some((
            name.clone(),
            self.inputs.get(id).cloned().unwrap_or_else(|| json!({})),
        ))
    }

    /// A `tool_call` / `tool_call_update` (or a permission request's call):
    /// `Some(events)` when it is a launch or a helper's call, `None` when
    /// it is the chat's own. `finish` reads its status for a result.
    pub fn take(&mut self, call: &Value, finish: bool) -> Option<Vec<TurnEvent>> {
        let id = text(call, "toolCallId")?.to_string();
        let status = text(call, "status").unwrap_or("");
        let ended = finish && matches!(status, "completed" | "failed");
        let mut out = Vec::new();
        if let Some(i) = self.launches.iter().position(|l| l.id == id) {
            if ended && !self.launches[i].answered {
                self.answer_launch(i, status == "failed", &mut out);
            }
            return Some(out);
        }
        if is_launch(call) {
            let raw = call.get("rawInput").unwrap_or(&Value::Null);
            let prompt = text(raw, "Prompt").unwrap_or("").to_string();
            let description = text(raw, "Role")
                .map(String::from)
                .unwrap_or_else(|| describe(&prompt));
            // Antigravity's own kind of helper (`research`…), beside ours.
            let kind = text(raw, "TypeName").unwrap_or("").to_string();
            let mut input = agent_input(HELPER_TYPE, &description, &prompt, None);
            if !kind.is_empty() {
                input["kind"] = json!(kind);
            }
            self.launches.push(Launch {
                id: id.clone(),
                description,
                prompt,
                child: None,
                status: "running".into(),
                started: Instant::now(),
                tool_uses: 0,
                answered: false,
            });
            out.push(TurnEvent::ToolCall {
                id,
                name: AGENT_TOOL.into(),
                input,
            });
            if ended {
                let i = self.launches.len() - 1;
                self.answer_launch(i, status == "failed", &mut out);
            }
            return Some(out);
        }
        let child = child_of(&id)?.to_string();
        if self.done.contains(&id) {
            return Some(out);
        }
        let i = match self.open.get(&id) {
            Some((i, _)) => *i,
            None => {
                let i = self.launch_of(&child)?;
                let name = translate::tool_name(call);
                let input = translate::tool_input(call);
                self.open.insert(id.clone(), (i, name.clone()));
                self.inputs.insert(id.clone(), input.clone());
                self.launches[i].tool_uses += 1;
                out.push(self.under(
                    i,
                    TurnEvent::ToolCall {
                        id: id.clone(),
                        name,
                        input,
                    },
                ));
                out.push(self.row(i));
                i
            }
        };
        if ended {
            let (_, name) = self.open.remove(&id).expect("open above");
            self.inputs.remove(&id);
            self.done.insert(id.clone());
            out.push(self.under(
                i,
                TurnEvent::ToolResult {
                    tool_use_id: id,
                    name,
                    content: translate::content_text(call),
                    is_error: status == "failed",
                },
            ));
        }
        Some(out)
    }

    fn answer_launch(&mut self, i: usize, failed: bool, out: &mut Vec<TurnEvent>) {
        self.launches[i].answered = true;
        if failed {
            self.launches[i].status = "failed".into();
        }
        out.push(TurnEvent::ToolResult {
            tool_use_id: self.launches[i].id.clone(),
            name: AGENT_TOOL.into(),
            content: if failed {
                "Antigravity could not start the helper.".into()
            } else {
                STARTED.into()
            },
            is_error: failed,
        });
        out.push(self.row(i));
    }

    /// The turn ended (`reason` as the log says it): every helper still
    /// running is done with it — Antigravity answers the prompt only once
    /// its helpers have finished.
    pub fn finish(&mut self, reason: &str) -> Vec<TurnEvent> {
        let word = match reason {
            "end_turn" | "max_tokens" | "max_turn_requests" => "completed",
            "stopped" => "stopped",
            _ => "failed",
        };
        let mut out = Vec::new();
        for i in 0..self.launches.len() {
            if self.launches[i].status == "running" {
                self.launches[i].status = word.into();
                out.push(self.row(i));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHILD: &str = "7d4b13d3-4b43-4649-b8bc-05524c64e43c";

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
                _ => "other".into(),
            })
            .collect()
    }

    /// The updates the real `agy acp` sent on 2026-12-05 (probe `acp1.log`).
    #[test]
    fn a_launch_is_an_agent_row_and_the_helpers_calls_go_under_it() {
        let mut h = Helpers::default();
        let launch = json!({ "toolCallId": "call_48", "name": "invoke_subagent", "kind": "other",
            "status": "in_progress", "title": "Run invoke_subagent",
            "rawInput": { "Prompt": "List the files and report the count.", "Role": "File Lister",
                "TypeName": "research" } });
        let mut seen = h.take(&launch, true).expect("a launch");
        let mut done = launch.clone();
        done["status"] = json!("completed");
        seen.extend(h.take(&done, true).expect("a launch"));
        let TurnEvent::ToolCall { input, .. } = &seen[0] else {
            panic!("the launch row")
        };
        assert_eq!(input["kind"], "research");
        assert_eq!(input["subagent_type"], HELPER_TYPE);
        // The chat's own call is not a helper's.
        assert!(
            h.take(&json!({ "toolCallId": "call_9", "kind": "execute" }), true)
                .is_none()
        );
        let id = format!("{CHILD}:call_51");
        let cmd = json!({ "toolCallId": id, "name": "run_command", "kind": "execute",
            "status": "pending", "title": "ls -la", "rawInput": { "CommandLine": "ls -la" } });
        seen.extend(h.take(&cmd, false).expect("the helper's"));
        assert_eq!(h.call(&id).expect("open").0, "shell");
        let mut ran = cmd.clone();
        ran["status"] = json!("completed");
        ran["content"] =
            json!([{ "type": "content", "content": { "type": "text", "text": "total 0" } }]);
        seen.extend(h.take(&ran, true).expect("the helper's"));
        seen.extend(h.finish("end_turn"));
        assert_eq!(
            names(&seen),
            vec![
                "call Agent",
                "result Agent",
                "status running",
                "sub call_48 call shell",
                "status running",
                "sub call_48 result shell",
                "status completed",
            ]
        );
    }

    #[test]
    fn a_colon_id_that_is_no_conversation_stays_the_chats() {
        assert_eq!(child_of(&format!("{CHILD}:c")), Some(CHILD));
        assert_eq!(child_of("mcp:server/tool"), None);
        assert_eq!(child_of("call_1"), None);
        let mut h = Helpers::default();
        // A helper's call with no launch seen: the chat's row, as before.
        assert!(
            h.take(&json!({ "toolCallId": format!("{CHILD}:c") }), true)
                .is_none()
        );
    }
}
