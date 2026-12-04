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

use nightloom_core::{Session, SessionEvent};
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
pub(super) async fn follow_log(
    client: &Client,
    loaded: &mut Option<String>,
    spec: &CodexSpec,
    session: &mut Session,
) -> Result<(), ClientError> {
    let Some(at) = mark(session) else {
        return Ok(());
    };
    if at.turn.is_none() && !at.must_fork {
        return Ok(());
    }
    match load(client, loaded, &at.thread, spec).await {
        Ok(()) => {}
        Err(e) if super::engine::never_written(&e) => return Ok(()),
        Err(e) => return Err(e),
    }
    if !at.must_fork {
        match newest_turn(client, &at.thread).await {
            Ok(tip) if tip == at.turn => return Ok(()),
            Ok(_) => {}
            Err(ClientError::Closed) => return Err(ClientError::Closed),
            // A server that cannot list turns: carry on at the thread's
            // end, as item 1120 did, rather than refuse the turn.
            Err(_) => return Ok(()),
        }
    }
    let forked = fork(client, &at, spec, false).await?;
    let next = Mark {
        thread: forked.clone(),
        turn: at.turn,
        must_fork: false,
    };
    session.record_agent_session(AGENT, next.id());
    *loaded = Some(forked);
    Ok(())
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
