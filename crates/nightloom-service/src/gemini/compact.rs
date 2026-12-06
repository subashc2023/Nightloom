//! His Compact on a Gemini chat (item 1181).
//!
//! Nightloom's own compaction, the one a Claude Code chat gets (item 1058:
//! the record by code, the ledger by one Sonnet request, the last exchange
//! word for word, item 1156) — Antigravity keeps no transcript Nightloom
//! may read, so the record is rendered from Nightloom's log instead:
//! [`log_jsonl`] writes the live log in the CLI-session shape
//! [`crate::compact_ledger`] reads (one line per message, its id the log
//! event's index, so a second compaction skips what the first rendered).
//!
//! The compaction is a `compact` [`SessionEvent::HandOff`] whose
//! `from_session` is the Gemini mark the chat stood on. Its next turn
//! starts a **new** Antigravity session given the seed in front of his
//! message ([`super::seed`]); later turns continue that session, each
//! with the reminder line a compacted Claude chat carries. Undo
//! ([`undo`]) records the old mark again: the session the compaction left
//! simply continues (re-seeded if Antigravity lost it).

use nightloom_core::{ContentBlock, Session, SessionEvent};
use serde_json::{Value, json};

use super::engine::AGENT;
use super::seed::{self, Mark};

/// Compact refused before the chat has a Gemini reply.
pub const NOTHING_YET: &str = "This chat has no Gemini reply to compact yet";
/// What [`undo`] is refused with when there is nothing to undo.
pub const NOT_COMPACTED: &str = "This chat is not on a compaction now";
/// Nightloom's automatic compaction (a cold Claude cache) is not a Gemini chat's.
pub const NO_AUTO: &str =
    "A Gemini chat compacts by itself when its context is full, or when you click Compact";

/// The mark a compaction of the chat now would leave from.
pub fn from_mark(session: &Session) -> Result<String, String> {
    seed::mark(session)
        .map(|m| m.id())
        .ok_or_else(|| NOTHING_YET.to_string())
}

/// "Continue from the full chat instead": the chat goes back to the Gemini
/// mark its newest compaction left. Nothing is deleted.
pub fn undo(session: &mut Session) -> Result<Mark, String> {
    let from = session
        .active_compact()
        .and_then(|m| Mark::parse(&m.from_session))
        .ok_or_else(|| NOT_COMPACTED.to_string())?;
    session.record_agent_session(AGENT, from.id());
    Ok(from)
}

/// The live log in the CLI-session shape the ledger's renderer reads:
/// `{"type","uuid","timestamp","message":{"role","content"}}` per message,
/// tool results as a user line with a `tool_result` block.
pub fn log_jsonl(session: &Session) -> String {
    let mut out = String::new();
    let mut line = |i: usize, role: &str, at: String, content: Value| {
        let o = json!({
            "type": role,
            "uuid": format!("nl-{i}"),
            "timestamp": at,
            "message": { "role": role, "content": content },
        });
        out.push_str(&o.to_string());
        out.push('\n');
    };
    for (i, e) in session.live_events() {
        match e {
            SessionEvent::UserMessage { text, at, .. } => {
                line(
                    i,
                    "user",
                    at.to_rfc3339(),
                    json!([{ "type": "text", "text": text }]),
                );
            }
            SessionEvent::AssistantMessage { blocks, at, .. } => {
                let content: Vec<Value> = blocks
                    .iter()
                    .filter_map(|b| match b {
                        ContentBlock::Text { text } if !b.is_subagent_narrative() => {
                            Some(json!({ "type": "text", "text": text }))
                        }
                        ContentBlock::ToolUse {
                            id, name, input, ..
                        } => Some(json!({
                            "type": "tool_use", "id": id, "name": name, "input": tool_input(input),
                        })),
                        _ => None,
                    })
                    .collect();
                if !content.is_empty() {
                    line(i, "assistant", at.to_rfc3339(), Value::Array(content));
                }
            }
            SessionEvent::ToolResult {
                tool_use_id,
                content,
                is_error,
                at,
                ..
            } => {
                line(
                    i,
                    "user",
                    at.to_rfc3339(),
                    json!([{
                        "type": "tool_result", "tool_use_id": tool_use_id,
                        "content": content, "is_error": is_error,
                    }]),
                );
            }
            _ => {}
        }
    }
    out
}

/// Antigravity's command calls carry `CommandLine` (1125-live); the
/// renderer and the working set read `command`.
fn tool_input(input: &Value) -> Value {
    let mut v = input.clone();
    if let Some(o) = v.as_object_mut()
        && !o.contains_key("command")
        && let Some(c) = o.get("CommandLine").cloned()
    {
        o.insert("command".into(), c);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use nightloom_core::{CompactMark, Usage};

    fn reply(s: &mut Session, text: &str) {
        s.record_assistant(
            "gemini-4-hydrogen",
            vec![
                ContentBlock::Text { text: text.into() },
                ContentBlock::ToolUse {
                    id: "c1".into(),
                    name: "run_command".into(),
                    input: json!({ "CommandLine": "ls -la" }),
                    signature: None,
                },
            ],
            Some("end_turn".into()),
            Usage::default(),
        );
    }

    #[test]
    fn the_log_renders_as_the_ledger_reads_it() {
        let mut s = Session::new();
        s.record_user("please list the folder");
        seed::record_turn(&mut s, "S", 1);
        reply(&mut s, "Here it is");
        let jsonl = log_jsonl(&s);
        let r = crate::compact_ledger::render(
            &jsonl,
            1,
            &std::collections::HashSet::new(),
            &chrono::Utc,
        );
        let text = r.text();
        assert!(text.contains("please list the folder"), "{text}");
        assert!(text.contains("Here it is"), "{text}");
        assert!(text.contains("ls -la"), "{text}");
        assert_eq!(r.ids.len(), 2);
        assert!(r.ids.iter().all(|i| i.starts_with("nl-")));
    }

    #[test]
    fn undo_goes_back_to_the_mark_the_compaction_left() {
        let mut s = Session::new();
        assert_eq!(from_mark(&s).unwrap_err(), NOTHING_YET);
        s.record_user("one");
        seed::record_turn(&mut s, "S", 1);
        reply(&mut s, "first");
        let from = from_mark(&s).unwrap();
        assert_eq!(from, "S#1");
        s.record_compact(
            "THE SEED".into(),
            10,
            CompactMark {
                from_session: from,
                record: "/tmp/r.md".into(),
                turn: "T1".into(),
                trigger: None,
            },
        );
        assert!(s.active_compact().is_some());
        assert_eq!(s.pending_hand_off(), Some("THE SEED"));
        assert_eq!(undo(&mut s).unwrap().id(), "S#1");
        assert!(s.active_compact().is_none());
        assert_eq!(
            seed::plan(&s),
            seed::Plan::Continue {
                session: "S".into(),
                next: 2
            }
        );
        assert_eq!(undo(&mut s).unwrap_err(), NOT_COMPACTED);
    }

    #[test]
    fn a_compacted_chat_stays_gemini_and_its_next_session_starts_from_the_seed() {
        let mut s = Session::new();
        s.record_user("my secret word is alpha-old");
        seed::record_turn(&mut s, "S", 1);
        reply(&mut s, "noted");
        s.record_compact(
            "THE SEED".into(),
            10,
            CompactMark {
                from_session: from_mark(&s).unwrap(),
                record: "/tmp/r.md".into(),
                turn: "T2".into(),
                trigger: None,
            },
        );
        // The hand-off hides the live session, but the chat is still Gemini's.
        assert_eq!(s.agent_session(), None);
        assert!(super::super::engine::is_gemini_chat(&s));
        assert!(super::super::engine::can_run_in(&s).is_ok());
        assert_eq!(seed::plan(&s), seed::Plan::New);
        // The first turn after it: the seed, never the turns it replaced.
        let first = seed::seeded_text(&s, "next");
        assert!(first.starts_with("THE SEED\n---"), "{first}");
        assert!(!first.contains("alpha-old"), "{first}");
        assert!(
            seed::compact_reminder(&s).is_none(),
            "the seed goes this turn"
        );
        s.record_user("next");
        seed::record_turn(&mut s, "S2", 1);
        reply(&mut s, "after");
        // Later turns continue the new session, with the reminder line.
        assert_eq!(
            seed::plan(&s),
            seed::Plan::Continue {
                session: "S2".into(),
                next: 2
            }
        );
        assert!(seed::compact_reminder(&s).unwrap().contains("T2"));
        // A re-seed after it (a rewind, say) carries the seed and what came after.
        seed::must_reseed(&mut s);
        let again = seed::seeded_text(&s, "third");
        assert!(
            again.starts_with("THE SEED") && again.contains("after"),
            "{again}"
        );
        assert!(!again.contains("alpha-old"), "{again}");
        // A Claude chat handed off is not Gemini's.
        let mut c = Session::new();
        c.record_agent_session("claude-code", "x");
        c.record_hand_off("b".into(), 0, "context");
        assert!(!super::super::engine::is_gemini_chat(&c));
    }
}
