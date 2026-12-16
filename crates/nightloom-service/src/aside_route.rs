//! Which of a chat's live events an aside draws too (items 403, 1297a).
//!
//! An exhaustive `match` over [`TurnEvent`] in the enum's own crate (it is
//! `#[non_exhaustive]` outside it): a new variant does not compile until it
//! is either drawn in asides or given the reason it is the chat's alone.
//! This replaced a test that read `turn.rs` and `aside.rs` as text to find
//! the same thing (full review 2026-12-16, S1; item 980).

use crate::turn::TurnEvent;

/// Where an aside's event goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsideRoute {
    /// Sent to the window as the aside's turn event (`aside-turn-event`).
    Drawn,
    /// Not sent that way, and why.
    NotForwarded(&'static str),
}

/// The route of `e` in an aside's answer.
pub fn aside_route(e: &TurnEvent) -> AsideRoute {
    use AsideRoute::{Drawn, NotForwarded};
    match e {
        TurnEvent::ThinkingDelta { .. }
        | TurnEvent::RedactedThinking
        | TurnEvent::ToolCall { .. }
        | TurnEvent::ToolResult { .. }
        | TurnEvent::ToolDenied { .. }
        // Item 649: an aside's running command passes its output too.
        | TurnEvent::ToolOutput { .. }
        // Item 1091: a message reaching it mid-answer ends its text.
        | TurnEvent::TextBoundary
        // Item 1195: its subagents — their rows in the Running-tasks
        // panel and their calls under the spawning call — as the chat's.
        | TurnEvent::Subagent { .. }
        | TurnEvent::SubagentStatus { .. }
        // Item 1273: his message joined the running answer.
        | TurnEvent::MessageDelivered { .. }
        // Item 1297a: the chat's live lines, drawn by the same
        // `applyLiveNotice` (`lib/state/liveNotices.ts`): the CLI retrying,
        // helpers still running at the reply's end, a message passed on to
        // a helper, Nightloom waking the main agent, the tool round limit,
        // the model's own compaction.
        | TurnEvent::Retry { .. }
        | TurnEvent::StillRunning { .. }
        | TurnEvent::Relayed { .. }
        | TurnEvent::Woke { .. }
        | TurnEvent::BudgetWake { .. }
        | TurnEvent::RoundLimit { .. }
        | TurnEvent::Compacted { .. } => Drawn,
        TurnEvent::TextDelta { .. } => NotForwarded(
            "sent on its own as `aside-delta` (item 128; the phone relay reads it)",
        ),
        TurnEvent::PromptSuggestion { .. } => {
            NotForwarded("taken in `ask_aside` as the aside's own ghost line (item 1056)")
        }
        TurnEvent::Usage { .. } => NotForwarded(
            "the chat's live usage; a fork's CLI figure is the whole chat's (asides.svelte.ts, the cost note)",
        ),
        TurnEvent::FirstRound { .. } => {
            NotForwarded("read by the chat's router alone (item 1260); nothing drawn")
        }
        TurnEvent::ContextLive { .. } => NotForwarded(
            "the chat's context dial (item 590); a fork's reading would overwrite the chat's",
        ),
        TurnEvent::AgentInit { .. } => NotForwarded(
            "the chat's init line, Context page and model (item 077); a fork's would overwrite the chat's",
        ),
    }
}

/// Whether an aside draws `e` (`aside-turn-event`).
pub fn aside_drawn(e: &TurnEvent) -> bool {
    aside_route(e) == AsideRoute::Drawn
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::turn::TurnEvent;

    /// The six events the chat keeps to itself are each said why, and text
    /// goes its own way; the rest are drawn.
    #[test]
    fn what_an_aside_leaves_to_the_chat_says_why() {
        let usage = nightloom_core::Usage::default();
        let kept = [
            TurnEvent::TextDelta { text: "x".into() },
            TurnEvent::PromptSuggestion { text: "x".into() },
            TurnEvent::Usage { usage },
            TurnEvent::FirstRound { usage },
            TurnEvent::ContextLive {
                exact_tokens: 1,
                estimate_tokens: 1,
                rough: false,
                steps: 0,
                writing_chars: 0,
            },
            TurnEvent::AgentInit {
                session_id: None,
                model: None,
                version: None,
                permission_mode: None,
                tools: vec![],
                mcp_servers: vec![],
                slash_commands: vec![],
                skills: vec![],
                agents: vec![],
            },
        ];
        for e in &kept {
            match aside_route(e) {
                AsideRoute::NotForwarded(why) => assert!(!why.trim().is_empty(), "{e:?}"),
                AsideRoute::Drawn => panic!("{e:?} is the chat's alone"),
            }
        }
        for e in [
            TurnEvent::ToolResult {
                tool_use_id: "t".into(),
                name: "Bash".into(),
                content: "ok".into(),
                is_error: false,
            },
            TurnEvent::ToolDenied {
                tool_use_id: "t".into(),
                name: "Bash".into(),
                reason: "no".into(),
            },
            TurnEvent::Compacted {
                summary: "s".into(),
            },
            TurnEvent::RoundLimit { rounds: 2 },
            TurnEvent::TextBoundary,
        ] {
            assert!(aside_drawn(&e), "{e:?}");
        }
    }
}
