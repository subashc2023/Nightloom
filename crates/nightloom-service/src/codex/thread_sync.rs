//! The Codex thread follows Nightloom's log (item 1121).
//!
//! Nightloom's log is the truth of a ChatGPT chat. Each Codex turn writes
//! down which thread and turn it was — the chat's `AgentSession` id for
//! agent `codex` is a [`Mark`], `<thread>#<turn>` — and a rewind, the undo
//! of one, an edit-and-resend, a fork or the undo of a compaction change
//! the log only. **At the start of the next turn** [`follow_log`] reads the
//! newest live mark and asks Codex for the thread's newest turn
//! (`thread/turns/list`): when the thread has turns after the mark's, it is
//! forked there (`thread/fork {lastTurnId}` — the fork keeps the turns
//! through that one with their ids, the parent is untouched; both
//! `external`, the real app-server 0.173.0, run 2026-12-03) and the chat
//! carries on in the fork under a new mark.
//!
//! Why a fork and not `thread/revert`: revert destroys the later turns, so
//! the undo of a rewind could never bring Codex's memory back. With a fork
//! the old thread stays whole and the old mark, live again, names it.
//!
//! Nothing is sent to Codex at the moment of the edit, so every way out
//! (quit, crash, restart between the rewind and the next message) is safe:
//! the log alone says where the conversation is.
//!
//! Every reader of a Codex chat's agent-session id goes through
//! [`Mark::parse`]. Three forms:
//!
//! - `<thread>` — item 1120's, and the line a new thread writes before its
//!   first turn: the thread, continued at its end (no turn is known to
//!   fork at).
//! - `<thread>#<turn>` — the thread, as of that turn.
//! - `<thread>#<turn>!fork` (or `<thread>!fork`) — a chat forked from a
//!   Codex chat: its first turn forks the thread there whatever the thread
//!   holds, so two chats never write to one thread.

use std::time::Duration;

use nightloom_core::{Session, SessionEvent, is_unanswered_stand_in};
use serde_json::{Value, json};

use super::client::{Client, ClientError};
use super::engine::{AGENT, CodexSpec};

const FORK: &str = "!fork";
const LIMIT: Duration = Duration::from_secs(90);

/// Where a chat stands in Codex's history, as its log says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub thread: String,
    /// The newest turn the log has of that thread; `None` on a 1120 line.
    pub turn: Option<String>,
    /// The next turn forks the thread here even when it has no later turn.
    pub must_fork: bool,
}

impl Mark {
    /// Read an agent-session id recorded for [`AGENT`]. `None` when it
    /// names no thread.
    pub fn parse(id: &str) -> Option<Self> {
        let (rest, must_fork) = match id.strip_suffix(FORK) {
            Some(rest) => (rest, true),
            None => (id, false),
        };
        let (thread, turn) = match rest.split_once('#') {
            Some((thread, turn)) => (thread, Some(turn).filter(|t| !t.is_empty())),
            None => (rest, None),
        };
        (!thread.is_empty()).then(|| Self {
            thread: thread.to_string(),
            turn: turn.map(String::from),
            must_fork,
        })
    }

    /// The id as the log carries it.
    pub fn id(&self) -> String {
        let mut id = self.thread.clone();
        if let Some(turn) = &self.turn {
            id.push('#');
            id.push_str(turn);
        }
        if self.must_fork {
            id.push_str(FORK);
        }
        id
    }

    fn forking(mut self) -> Self {
        self.must_fork = true;
        self
    }
}

/// The chat's newest live mark.
pub fn mark(session: &Session) -> Option<Mark> {
    session
        .agent_session()
        .filter(|(agent, _)| *agent == AGENT)
        .and_then(|(_, id)| Mark::parse(id))
}

/// The newest live mark recorded before log index `at` — where the chat
/// stood when the event at `at` was written.
pub fn mark_before(session: &Session, at: usize) -> Option<Mark> {
    session
        .live_events()
        .into_iter()
        .rev()
        .filter(|(i, _)| *i < at)
        .find_map(|(_, e)| match e {
            SessionEvent::AgentSession { agent, id, .. } if agent == AGENT => Some(Mark::parse(id)),
            // Another engine's session, or an in-place hand-off: no thread.
            SessionEvent::AgentSession { .. } | SessionEvent::HandOff { .. } => Some(None),
            _ => None,
        })
        .flatten()
}

/// A fork of `parent` cut before its event `upto` (`Session::fork_from`
/// copies no agent session): the fork starts where the parent stood there,
/// and must fork the thread before its first turn. A parent with no Codex
/// turn before the cut leaves the fork a new chat.
pub fn carry_to_fork(parent: &Session, upto: usize, fork: &mut Session) {
    if let Some(at) = mark_before(parent, upto) {
        fork.record_agent_session(AGENT, at.forking().id());
    }
}

/// After the rewind at `of` was lifted: the chat goes back to the mark in
/// force before that rewind, recorded afresh — as a Claude Code chat goes
/// back to the session id it had. The thread that mark names was never
/// written past it by this chat (what followed the rewind ran in a fork),
/// so the next turn carries on there.
pub fn after_unrewind(session: &mut Session, of: usize) {
    let before = mark_before(session, of);
    if let Some(before) = before
        && mark(session).as_ref() != Some(&before)
    {
        session.record_agent_session(AGENT, before.id());
    }
}

/// Item 1121 review (finding 1): the sentence a rewind, an edit or a fork
/// at a message sent into a running reply is refused with.
pub const MID_TURN_REFUSAL: &str = "Codex's history can only be cut where a reply starts, so a message sent into a running reply cannot be rewound to, edited or forked from — use the message that started that reply.";

/// Item 1121 review (finding 2): the sentence a cut is refused with when
/// the mark in force there names no turn and replies would be cut.
pub const UNMARKED_REFUSAL: &str = "This ChatGPT chat's earlier replies were saved without the turn marks Codex needs to go back (an older build's chat), so it cannot be rewound, edited or forked here.";

/// What a turn says when the turn its mark named was never kept by Codex
/// and the chat went on from an earlier one (finding 4).
pub const FELL_BACK: &str =
    "Codex had not kept this chat's last turn, so the reply carries on from the turn before it.";

/// Whether the message at log index `at` of a ChatGPT chat was sent into a
/// running reply (Send now) rather than starting a turn. Read off the log:
/// a turn's opening message is followed at once by its mark (or a fork's),
/// or by Nightloom's stand-in when the turn never started; a steer is
/// followed by the rest of the reply. Only where a 1121 mark (one with a
/// turn) is in force — before that no message was ever steered.
///
/// A steer Codex never reported reading is logged after the reply with
/// nothing after it, and reads as a turn's start: the cut is allowed there.
pub fn sent_mid_turn(session: &Session, at: usize) -> bool {
    let live = session.live_events();
    let Some(pos) = live.iter().position(|(i, _)| *i == at) else {
        return false;
    };
    if !matches!(live[pos].1, SessionEvent::UserMessage { .. }) {
        return false;
    }
    if !mark_before(session, at).is_some_and(|m| m.turn.is_some()) {
        return false;
    }
    for (_, e) in &live[pos + 1..] {
        match e {
            SessionEvent::AgentSession { .. }
            | SessionEvent::UserMessage { .. }
            | SessionEvent::HandOff { .. }
            | SessionEvent::AutoHandOff { .. } => return false,
            // Codex's own compaction is written where it happened, inside a
            // reply (1121 review finding 10): it does not start a turn.
            SessionEvent::Compaction { .. } => {}
            SessionEvent::AssistantMessage {
                blocks,
                stop_reason,
                usage,
                ..
            } => return !is_unanswered_stand_in(blocks, stop_reason.as_deref(), usage),
            SessionEvent::ToolResult { .. } => return true,
            _ => {}
        }
    }
    false
}

/// Whether a cut at `at` would land on a mark with no turn (item 1120's
/// `<thread>` lines, or a turn whose id Codex never gave) while a reply at
/// or after `at` would be cut: Codex cannot be taken back there, and its
/// next turn would carry on with the cut replies in its memory. A forked
/// chat's `!fork` mark is exempt — it forks the whole thread, which is
/// where that chat began.
fn unmarked_cut(session: &Session, at: usize) -> bool {
    let Some(m) = mark_before(session, at) else {
        return false;
    };
    if m.turn.is_some() || m.must_fork {
        return false;
    }
    session.live_events().into_iter().any(|(i, e)| {
        i >= at
            && matches!(e, SessionEvent::AssistantMessage { blocks, stop_reason, usage, .. }
                if !is_unanswered_stand_in(blocks, stop_reason.as_deref(), usage))
    })
}

/// Before a rewind to, an edit of or a fork at the message at `at` of a
/// ChatGPT chat: `Err` with the sentence when Codex's history cannot be
/// cut there (findings 1 and 2 of the 1121 review).
pub fn refuse_cut(session: &Session, at: usize) -> Result<(), String> {
    if sent_mid_turn(session, at) {
        return Err(MID_TURN_REFUSAL.into());
    }
    if unmarked_cut(session, at) {
        return Err(UNMARKED_REFUSAL.into());
    }
    Ok(())
}

/// Write down the turn that just started in `thread`.
pub(super) fn record_turn(session: &mut Session, thread: &str, turn: &str) {
    let at = Mark {
        thread: thread.to_string(),
        turn: Some(turn.to_string()),
        must_fork: false,
    };
    session.record_agent_session(AGENT, at.id());
}

/// The id of `thread`'s newest turn, as Codex has it.
async fn newest_turn(client: &Client, thread: &str) -> Result<Option<String>, ClientError> {
    let listed = client
        .request_within(
            "thread/turns/list",
            json!({ "threadId": thread, "sortDirection": "desc", "limit": 1 }),
            LIMIT,
        )
        .await?;
    Ok(listed
        .pointer("/data/0/id")
        .and_then(Value::as_str)
        .map(String::from))
}

/// Fork `at.thread` at `at.turn` (the whole thread when no turn is known)
/// and return the fork's id.
pub(super) async fn fork(
    client: &Client,
    at: &Mark,
    spec: &CodexSpec,
    ephemeral: bool,
) -> Result<String, ClientError> {
    let mut params = json!({
        "threadId": at.thread,
        "cwd": spec.workspace.to_string_lossy(),
        "approvalPolicy": if spec.approval { "on-request" } else { "never" },
        "sandbox": "workspace-write",
        // A fork is configured as start and resume are.
        "config": super::engine::thread_config(spec),
    });
    if let Some(turn) = &at.turn {
        params["lastTurnId"] = json!(turn);
    }
    if let Some(model) = &spec.model {
        params["model"] = json!(model);
    }
    if ephemeral {
        params["ephemeral"] = json!(true);
    }
    let forked = client.request_within("thread/fork", params, LIMIT).await?;
    forked
        .pointer("/thread/id")
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| ClientError::Rpc {
            code: 0,
            message: "Codex forked the thread without naming the fork".into(),
            data: None,
        })
}

/// Load `thread` into this process when it is not (`thread/resume`).
pub(super) async fn load(
    client: &Client,
    loaded: &mut Option<String>,
    thread: &str,
    spec: &CodexSpec,
) -> Result<(), ClientError> {
    if loaded.as_deref() == Some(thread) {
        return Ok(());
    }
    client
        .request_within(
            "thread/resume",
            json!({
                "threadId": thread,
                "excludeTurns": true,
                "config": super::engine::thread_config(spec),
            }),
            LIMIT,
        )
        .await?;
    *loaded = Some(thread.to_string());
    Ok(())
}

/// Before a turn: make the thread the log's newest live mark names end
/// where the mark says, forking it when it runs on (a rewind, an undone
/// compaction) or when the mark says it must (a forked chat). The fork is
/// recorded as the chat's new mark and is the loaded thread on return.
///
/// Nothing to do — and nothing asked of Codex — for a chat with no mark
/// (the engine starts a thread) or a 1120 mark without a turn (the engine
/// resumes the thread at its end). A thread that was never written to disk
/// is left to the engine too, which starts a new one.
///
/// `Ok(Some(sentence))` when the mark's turn was one Codex never kept and
/// the chat went on from an earlier mark ([`FELL_BACK`]).
pub(super) async fn follow_log(
    client: &Client,
    loaded: &mut Option<String>,
    spec: &CodexSpec,
    session: &mut Session,
) -> Result<Option<String>, ClientError> {
    let Some(at) = mark(session) else {
        return Ok(None);
    };
    if at.turn.is_none() && !at.must_fork {
        return Ok(None);
    }
    match load(client, loaded, &at.thread, spec).await {
        Ok(()) => {}
        Err(e) if super::engine::never_written(&e) => return Ok(None),
        Err(e) => return Err(e),
    }
    if !at.must_fork {
        match newest_turn(client, &at.thread).await {
            Ok(tip) if tip == at.turn => return Ok(None),
            Ok(_) => {}
            Err(ClientError::Closed) => return Err(ClientError::Closed),
            // A server that cannot list turns (review finding 3): fork at
            // the mark, which is right whatever the thread holds — at its
            // end it only costs a new thread id. Carrying on at the end
            // would keep a rewound reply in Codex's memory, unsaid.
            Err(_) => {}
        }
    }
    match fork(client, &at, spec, false).await {
        Ok(forked) => {
            let next = Mark {
                thread: forked.clone(),
                turn: at.turn,
                must_fork: false,
            };
            session.record_agent_session(AGENT, next.id());
            *loaded = Some(forked);
            Ok(None)
        }
        Err(e) if e == ClientError::Closed || super::engine::says_signed_out(&e) => Err(e),
        // Review finding 4: the mark names a turn Codex never kept (the
        // server died as it started, or it failed before anything was
        // written). Refusing would refuse every later message too, since
        // the mark never changes; the chat goes on from an earlier mark.
        Err(e) => match fall_back(client, loaded, spec, session, &at).await? {
            true => Ok(Some(FELL_BACK.to_string())),
            false => Err(e),
        },
    }
}

/// How many earlier marks [`fall_back`] tries before it gives up.
const FALL_BACK_TRIES: usize = 8;

/// The live marks recorded before the newest one, newest first, each once,
/// leaving out the ones that name `skip`'s turn.
fn earlier_marks(session: &Session, skip: &Mark) -> Vec<Mark> {
    let mut seen: Vec<Mark> = Vec::new();
    for (_, e) in session.live_events().into_iter().rev() {
        match e {
            SessionEvent::AgentSession { agent, id, .. } if agent == AGENT => {
                if let Some(m) = Mark::parse(id)
                    && !(m.thread == skip.thread && m.turn == skip.turn)
                    && !seen.contains(&m)
                {
                    seen.push(m);
                }
            }
            // Another engine's session or an in-place hand-off: what came
            // before it is not this thread's.
            SessionEvent::AgentSession { .. } | SessionEvent::HandOff { .. } => break,
            _ => {}
        }
    }
    seen
}

/// The fork at `bad` was refused: go on from the newest earlier mark Codex
/// still has — the thread as it is when that mark is its newest turn, else
/// a fork there — and record it as the chat's mark. `false` when none
/// served (the caller then refuses the turn, as before).
async fn fall_back(
    client: &Client,
    loaded: &mut Option<String>,
    spec: &CodexSpec,
    session: &mut Session,
    bad: &Mark,
) -> Result<bool, ClientError> {
    for older in earlier_marks(session, bad)
        .into_iter()
        .take(FALL_BACK_TRIES)
    {
        // A mark with no turn names nothing Codex can be cut to.
        if older.turn.is_none() {
            break;
        }
        match load(client, loaded, &older.thread, spec).await {
            Ok(()) => {}
            Err(ClientError::Closed) => return Err(ClientError::Closed),
            Err(_) => continue,
        }
        if !older.must_fork
            && let Ok(tip) = newest_turn(client, &older.thread).await
            && tip == older.turn
        {
            session.record_agent_session(AGENT, older.id());
            return Ok(true);
        }
        match fork(client, &older, spec, false).await {
            Ok(forked) => {
                let next = Mark {
                    thread: forked.clone(),
                    turn: older.turn,
                    must_fork: false,
                };
                session.record_agent_session(AGENT, next.id());
                *loaded = Some(forked);
                return Ok(true);
            }
            Err(ClientError::Closed) => return Err(ClientError::Closed),
            Err(_) => continue,
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_reads_all_three_forms_and_writes_them_back() {
        for (id, thread, turn, must_fork) in [
            ("thr_1", "thr_1", None, false),
            ("thr_1#turn_9", "thr_1", Some("turn_9"), false),
            ("thr_1#turn_9!fork", "thr_1", Some("turn_9"), true),
            ("thr_1!fork", "thr_1", None, true),
        ] {
            let m = Mark::parse(id).expect(id);
            assert_eq!(m.thread, thread, "{id}");
            assert_eq!(m.turn.as_deref(), turn, "{id}");
            assert_eq!(m.must_fork, must_fork, "{id}");
            assert_eq!(m.id(), id);
        }
        assert_eq!(Mark::parse(""), None);
        assert_eq!(Mark::parse("#turn"), None);
        assert_eq!(Mark::parse("thr#").unwrap().turn, None);
    }

    #[test]
    fn a_rewind_brings_back_the_mark_before_the_turn_and_its_undo_the_later_one() {
        let mut s = Session::new();
        s.record_user("one");
        record_turn(&mut s, "thr", "t1");
        let second = s.events().len();
        s.record_user("two");
        record_turn(&mut s, "thr", "t2");
        assert_eq!(mark(&s).unwrap().id(), "thr#t2");
        s.rewind(second).unwrap();
        let rewind_at = s.events().len() - 1;
        assert_eq!(mark(&s).unwrap().id(), "thr#t1");
        // A turn after the rewind ran in a fork.
        s.record_user("two again");
        s.record_agent_session(AGENT, "fork#t1");
        record_turn(&mut s, "fork", "t3");
        s.unrewind(rewind_at).unwrap();
        after_unrewind(&mut s, rewind_at);
        assert_eq!(mark(&s).unwrap().id(), "thr#t2");
    }

    fn reply(s: &mut Session, text: &str) {
        s.record_assistant(
            "gpt-fake-large",
            vec![nightloom_core::ContentBlock::Text { text: text.into() }],
            Some("end_turn".into()),
            nightloom_core::Usage {
                input_tokens: 10,
                output_tokens: 5,
                ..Default::default()
            },
        );
    }

    #[test]
    fn a_message_sent_into_a_running_reply_refuses_a_cut_and_a_turns_opening_does_not() {
        let mut s = Session::new();
        let first = s.events().len();
        s.record_user("count to 400");
        s.record_agent_session(AGENT, "thr");
        record_turn(&mut s, "thr", "t1");
        reply(&mut s, "1 2 3");
        let steer = s.events().len();
        s.record_user("stop and say BANANA");
        reply(&mut s, "BANANA");
        let next = s.events().len();
        s.record_user("again");
        record_turn(&mut s, "thr", "t2");
        reply(&mut s, "ok");
        // A turn that never started: its stand-in follows his message.
        let failed = s.events().len();
        s.record_user("this one fails");
        crate::agent_turn::record_unanswered(&mut s, "gpt-fake-large".into(), Some("no server"));
        assert!(sent_mid_turn(&s, steer));
        assert_eq!(refuse_cut(&s, steer).unwrap_err(), MID_TURN_REFUSAL);
        for at in [first, next, failed] {
            assert!(!sent_mid_turn(&s, at), "{at}");
            assert_eq!(refuse_cut(&s, at), Ok(()), "{at}");
        }
        // Not a user message: never mid-turn.
        assert!(!sent_mid_turn(&s, steer + 1));
    }

    #[test]
    fn a_mark_with_no_turn_refuses_a_cut_that_drops_replies() {
        // Item 1120's chat: one `<thread>` line, no turn marks.
        let mut s = Session::new();
        let first = s.events().len();
        s.record_user("one");
        s.record_agent_session(AGENT, "thr");
        reply(&mut s, "first");
        let second = s.events().len();
        s.record_user("two");
        reply(&mut s, "second");
        // Before the thread: a new thread, allowed.
        assert_eq!(refuse_cut(&s, first), Ok(()));
        assert_eq!(refuse_cut(&s, second).unwrap_err(), UNMARKED_REFUSAL);
        // No 1120 message was ever steered.
        assert!(!sent_mid_turn(&s, second));
        // Nothing answered after the cut: nothing to drop.
        let third = s.events().len();
        s.record_user("three");
        assert_eq!(refuse_cut(&s, third), Ok(()));
        // A chat forked from it forks the whole thread, which is where it began.
        let mut fork = Session::new();
        fork.record_agent_session(AGENT, "thr!fork");
        let four = fork.events().len();
        fork.record_user("four");
        reply(&mut fork, "fourth");
        let at = fork.events().len();
        fork.record_user("five");
        reply(&mut fork, "fifth");
        assert_eq!(refuse_cut(&fork, four), Ok(()));
        assert_eq!(refuse_cut(&fork, at), Ok(()));
    }

    #[test]
    fn the_marks_before_the_newest_come_newest_first_without_its_turn() {
        let mut s = Session::new();
        s.record_user("one");
        s.record_agent_session(AGENT, "thr");
        record_turn(&mut s, "thr", "t1");
        s.record_user("two");
        record_turn(&mut s, "thr", "t2");
        let bad = mark(&s).unwrap();
        let ids: Vec<String> = earlier_marks(&s, &bad).iter().map(Mark::id).collect();
        assert_eq!(ids, ["thr#t1", "thr"]);
    }

    #[test]
    fn a_fork_carries_a_must_fork_mark_and_a_claude_chat_carries_none() {
        let mut parent = Session::new();
        parent.record_user("one");
        record_turn(&mut parent, "thr", "t1");
        let second = parent.events().len();
        parent.record_user("two");
        record_turn(&mut parent, "thr", "t2");
        let mut fork = Session::new();
        carry_to_fork(&parent, second, &mut fork);
        assert_eq!(mark(&fork).unwrap().id(), "thr#t1!fork");
        // Cut before the first turn: a new chat.
        let mut first = Session::new();
        carry_to_fork(&parent, 1, &mut first);
        assert_eq!(mark(&first), None);
        let mut claude = Session::new();
        claude.record_agent_session("claude-code", "abc");
        assert_eq!(mark(&claude), None);
        assert_eq!(mark_before(&claude, 99), None);
    }
}
