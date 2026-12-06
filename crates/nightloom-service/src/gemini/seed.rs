//! The Antigravity session follows Nightloom's log by re-seeding (item
//! 1125).
//!
//! ACP has no fork and no rewind (`external`: agentclientprotocol.com
//! schema and antigravity.google/docs/cli/conversations.md, fetched
//! 2026-12-04 — `/rewind` and `/fork` exist in the terminal UI only). So
//! the log stays the truth, as it is for a ChatGPT chat, and when the
//! session has gone past where the log stands — a rewind, an edit, a redo,
//! a fork of the chat — the next turn starts a **new** session given the
//! live log as text ([`crate::carry_transcript`]) in front of his message.
//!
//! Each turn writes `AgentSession{agent: "gemini", id: "<session>#<k>"}`
//! after his message: the session's k-th prompt. The session has gone past
//! the log when any mark anywhere in the log — superseded ones included —
//! names the same session with a larger k. Undo of a rewind lifts it, the
//! later mark is live again, and the session simply continues. A forked
//! chat carries `…!seed`: two chats never write one session.
//!
//! Nothing is sent to the CLI when the log changes, so every way out
//! between a rewind and the next message is safe.

use nightloom_core::{Message, Role, Session, SessionEvent};

use super::engine::AGENT;

/// One recorded position: session `session`, after its `turn`-th prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub session: String,
    pub turn: u32,
    /// Must not be continued (a forked chat's copy): re-seed.
    pub seed: bool,
}

impl Mark {
    /// `<session>#<k>`, `<session>#<k>!seed`, or a bare `<session>` (a
    /// session started, its first prompt not yet sent).
    pub fn parse(id: &str) -> Option<Self> {
        let (id, seed) = match id.strip_suffix("!seed") {
            Some(rest) => (rest, true),
            None => (id, false),
        };
        let (session, turn) = match id.rsplit_once('#') {
            Some((s, k)) => (s, k.parse().ok()?),
            None => (id, 0),
        };
        (!session.is_empty()).then(|| Self {
            session: session.to_string(),
            turn,
            seed,
        })
    }

    pub fn id(&self) -> String {
        let mut id = format!("{}#{}", self.session, self.turn);
        if self.seed {
            id.push_str("!seed");
        }
        id
    }
}

/// The live mark, when the chat is on Gemini.
pub fn mark(session: &Session) -> Option<Mark> {
    session
        .agent_session()
        .filter(|(agent, _)| *agent == AGENT)
        .and_then(|(_, id)| Mark::parse(id))
}

/// What the next turn does with the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// No session yet: a new one (the chat's first Gemini turn).
    New,
    /// Continue `session`; its next prompt is number `next`.
    Continue { session: String, next: u32 },
    /// The session went past the log (or this chat is a fork): a new
    /// session given the live log as text.
    Reseed,
}

/// Where the log stands against its session.
pub fn plan(session: &Session) -> Plan {
    let Some(live) = mark(session) else {
        // A chat with earlier Gemini turns all rewound away (or a chat
        // whose earlier messages never reached a session) still has words
        // to carry: the caller renders them either way.
        return Plan::New;
    };
    if live.seed {
        return Plan::Reseed;
    }
    let furthest = session
        .events()
        .iter()
        .filter_map(|e| match e {
            SessionEvent::AgentSession { agent, id, .. } if agent == AGENT => Mark::parse(id),
            _ => None,
        })
        .filter(|m| m.session == live.session)
        .map(|m| m.turn)
        .max()
        .unwrap_or(live.turn);
    if furthest > live.turn {
        Plan::Reseed
    } else {
        Plan::Continue {
            session: live.session,
            next: live.turn + 1,
        }
    }
}

/// Write the mark for the prompt about to go.
pub fn record_turn(session: &mut Session, id: &str, turn: u32) {
    let mark = Mark {
        session: id.to_string(),
        turn,
        seed: false,
    };
    session.record_agent_session(AGENT, mark.id());
}

/// A fork of a Gemini chat cut before event `upto` of `parent`: the fork
/// carries the parent's mark in force at the cut, flagged to re-seed.
/// Call after the fork is made ([`Session::fork_from`] copies no
/// `AgentSession` handle — wave 1 read the fork's own mark, which was never
/// there, so a fork's first turn was refused as another engine's chat);
/// nothing is written when the parent was not on Gemini there.
pub fn carry_to_fork(parent: &Session, upto: usize, fork: &mut Session) {
    let at = parent
        .live_events()
        .into_iter()
        .filter(|(i, _)| *i < upto)
        .filter_map(|(_, e)| match e {
            SessionEvent::AgentSession { agent, id, .. } if agent == AGENT => Mark::parse(id),
            _ => None,
        })
        .next_back();
    if let Some(mut at) = at {
        at.seed = true;
        fork.record_agent_session(AGENT, at.id());
    }
}

/// The log changed in the middle (item 1125 wave 2: a message or block
/// removed or restored, a message's Save): the session no longer holds what
/// the log says, so the next turn re-seeds. The live mark is written again
/// flagged `!seed`; nothing is written on a chat with no live Gemini mark.
/// A rewind past this line takes the flag with it, and an earlier mark of
/// the same session then re-seeds anyway (the session is past it).
pub fn must_reseed(session: &mut Session) {
    if let Some(mut at) = mark(session) {
        at.seed = true;
        session.record_agent_session(AGENT, at.id());
    }
}

/// What a re-seeded session's first prompt says before his message, when
/// there is history to carry. `session` must not yet hold his message.
///
/// Item 1181: a chat living on his Compact carries the compaction's seed
/// and only what was said after it, never the turns the ledger replaced;
/// a hand-off still waiting for its first message carries its brief.
pub fn seeded_text(session: &Session, text: &str) -> String {
    if let Some((brief, at)) = compact_seed(session) {
        let after: Vec<Message> = session
            .live_events()
            .into_iter()
            .filter(|(i, _)| *i > at)
            .filter_map(|(_, e)| match e {
                SessionEvent::UserMessage { text, .. } => Some(Message::user(text.clone())),
                SessionEvent::AssistantMessage { blocks, .. } => Some(Message {
                    role: Role::Assistant,
                    content: blocks.clone(),
                }),
                _ => None,
            })
            .collect();
        return crate::hand_off::wire_with(&brief, &crate::agent::carry_messages(&after, text));
    }
    if let Some(brief) = session.pending_hand_off() {
        return crate::hand_off::wire_with(brief, text);
    }
    crate::carry_transcript(session, text)
}

/// Item 1181: the live compaction's seed and the index of its line.
fn compact_seed(session: &Session) -> Option<(String, usize)> {
    let live = session.active_compact()?.clone();
    session
        .live_events()
        .into_iter()
        .rev()
        .find_map(|(i, e)| match e {
            SessionEvent::HandOff {
                brief,
                compact: Some(m),
                ..
            } if *m == live => Some((brief.clone(), i)),
            _ => None,
        })
}

/// Item 1181: the line a continued turn of a compacted chat carries after
/// his words (where the earlier turns are), as a Claude chat's does;
/// `None` when the chat is not on a compaction or the seed goes this turn.
pub fn compact_reminder(session: &Session) -> Option<String> {
    if session.pending_hand_off().is_some() {
        return None;
    }
    let mark = session.active_compact()?;
    Some(crate::compact_ledger::reminder(&mark.turn, &mark.record))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nightloom_core::{ContentBlock, Session, SessionEvent};

    fn reply(s: &mut Session, text: &str) {
        s.record_assistant(
            "gemini-4-neon",
            vec![ContentBlock::Text { text: text.into() }],
            Some("end_turn".into()),
            nightloom_core::Usage {
                input_tokens: 10,
                output_tokens: 5,
                ..Default::default()
            },
        );
    }

    #[test]
    fn a_mark_reads_all_three_forms_and_writes_them_back() {
        let m = Mark::parse("abc#3").unwrap();
        assert_eq!((m.session.as_str(), m.turn, m.seed), ("abc", 3, false));
        assert_eq!(m.id(), "abc#3");
        let f = Mark::parse("abc#3!seed").unwrap();
        assert!(f.seed);
        assert_eq!(f.id(), "abc#3!seed");
        assert_eq!(Mark::parse("abc").unwrap().turn, 0);
        assert_eq!(Mark::parse(""), None);
        assert_eq!(Mark::parse("abc#x"), None);
    }

    #[test]
    fn a_rewind_reseeds_and_its_undo_continues_the_session() {
        let mut s = Session::new();
        assert_eq!(plan(&s), Plan::New);
        s.record_user("one");
        record_turn(&mut s, "S", 1);
        reply(&mut s, "first");
        assert_eq!(
            plan(&s),
            Plan::Continue {
                session: "S".into(),
                next: 2
            }
        );
        let second = s.events().len();
        s.record_user("two");
        record_turn(&mut s, "S", 2);
        reply(&mut s, "second");
        // Rewind to his second message: the mark before it is live, but
        // the session already holds a second prompt.
        s.rewind(second).unwrap();
        assert_eq!(plan(&s), Plan::Reseed);
        // Undo: the later mark is live again and the session goes on.
        let rewind_at = s.events().len() - 1;
        s.unrewind(rewind_at).unwrap();
        assert_eq!(
            plan(&s),
            Plan::Continue {
                session: "S".into(),
                next: 3
            }
        );
    }

    #[test]
    fn a_forked_chat_reseeds_and_another_engines_chat_has_no_mark() {
        let mut s = Session::new();
        s.record_user("one");
        record_turn(&mut s, "S", 1);
        reply(&mut s, "first");
        let cut = s.events().len();
        s.record_user("two");
        record_turn(&mut s, "S", 2);
        reply(&mut s, "second");
        // A fork cut before "two": the mark in force there, flagged.
        let dir = std::env::temp_dir().join(format!("nightloom-1125-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut fork = s.fork_from(&dir, cut).unwrap();
        assert_eq!(mark(&fork), None, "fork_from copies no handle");
        carry_to_fork(&s, cut, &mut fork);
        assert_eq!(mark(&fork).unwrap().id(), "S#1!seed");
        assert_eq!(plan(&fork), Plan::Reseed);
        assert!(super::super::engine::can_run_in(&fork).is_ok());
        let _ = std::fs::remove_dir_all(&dir);

        let mut c = Session::new();
        c.record_user("x");
        c.record_agent_session("codex", "T#u1");
        assert_eq!(mark(&c), None);
        let mut other = Session::new();
        carry_to_fork(&c, c.events().len(), &mut other);
        assert_eq!(other.agent_session(), None);
    }

    #[test]
    fn a_removed_message_or_a_save_reseeds_and_undoing_it_still_reseeds() {
        let mut s = Session::new();
        s.record_user("alpha-words");
        record_turn(&mut s, "S", 1);
        reply(&mut s, "first");
        s.record_user("two");
        record_turn(&mut s, "S", 2);
        reply(&mut s, "second");
        let first = s
            .events()
            .iter()
            .position(|e| matches!(e, SessionEvent::UserMessage { .. }))
            .unwrap();
        // Remove one message in the middle: the mark alone says Continue.
        s.elide([first]).unwrap();
        assert!(matches!(plan(&s), Plan::Continue { .. }));
        must_reseed(&mut s);
        assert_eq!(plan(&s), Plan::Reseed);
        // The seed carries the log without the removed message.
        let text = seeded_text(&s, "three");
        assert!(
            !text.contains("alpha-words") && text.contains("second"),
            "{text}"
        );
        // Its Restore: the session still never saw the removal undone in
        // order, so the next turn re-seeds again (cheap and always right).
        s.unelide([first]).unwrap();
        must_reseed(&mut s);
        assert_eq!(plan(&s), Plan::Reseed);
        // The next turn's new session is continued after it.
        s.record_user("three");
        record_turn(&mut s, "S2", 1);
        reply(&mut s, "third");
        assert_eq!(
            plan(&s),
            Plan::Continue {
                session: "S2".into(),
                next: 2
            }
        );
        // A chat with no Gemini mark gets nothing written.
        let mut c = Session::new();
        c.record_user("hi");
        let n = c.events().len();
        must_reseed(&mut c);
        assert_eq!(c.events().len(), n);
    }

    #[test]
    fn the_seed_carries_the_live_log_before_his_message() {
        let mut s = Session::new();
        s.record_user("my name is Ada");
        record_turn(&mut s, "S", 1);
        reply(&mut s, "Hello Ada");
        let text = seeded_text(&s, "what is my name?");
        assert!(text.contains("my name is Ada") && text.contains("Hello Ada"));
        assert!(text.trim_end().ends_with("what is my name?"));
        assert_eq!(seeded_text(&Session::new(), "hi"), "hi");
    }
}
