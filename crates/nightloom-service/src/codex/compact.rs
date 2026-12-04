//! Compaction on a ChatGPT chat (item 1121).
//!
//! His Compact runs `thread/compact/start {threadId}`, which answers `{}`
//! and then runs **as a turn** (`turn/started`, an item
//! `contextCompaction`, `thread/compacted`, `turn/completed` — `external`:
//! the real app-server 0.173.0, run 2026-12-03). Codex compacts on OpenAI's
//! server, so there is no summary text: the log gets a
//! [`SessionEvent::Compaction`] whose text is [`NO_SUMMARY`], then the mark
//! of the compaction turn. A failed or stopped compaction leaves the log's
//! conversation as it was and says why in words.
//!
//! Undo ([`undo`]) is the log's: the mark in force before the compaction is
//! recorded afresh, and the next turn forks the thread there
//! ([`super::thread_sync`]) — before the compaction turn. Nothing is
//! deleted and the line stays, as a Claude Code chat's divider does.
//!
//! Codex's own compaction in the middle of a reply leaves the same line
//! (`engine.rs`) and cannot be undone: the turn it happened in is the one
//! the chat stands on.

use std::time::Duration;

use nightloom_core::{Session, SessionEvent};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::client::{Client, ClientError, Incoming};
use super::engine::{self, AGENT, CodexEngine, Live};
use super::status;
use super::thread_sync::{self, Mark};
use super::translate::{self, ErrorKind};

/// The line a Codex compaction leaves where a summary would stand.
pub const NO_SUMMARY: &str =
    "Codex compacted this conversation on OpenAI's server. There is no summary text to show.";

/// What [`undo`] is refused with when there is nothing to undo.
pub const NOT_COMPACTED: &str = "This chat is not on a compaction now";

const ANSWER: Duration = Duration::from_secs(90);
const INTERRUPT_ANSWER: Duration = Duration::from_secs(5);
const INTERRUPT_GRACE: Duration = Duration::from_secs(10);

/// The compaction of his the chat is living on: the log index of the
/// newest live `Compaction` line that his Compact wrote (the compaction
/// turn's mark follows it) and that no undo has lifted, with the mark to
/// go back to.
fn active(session: &Session) -> Option<(usize, Mark)> {
    let live = session.live_events();
    let mut end = live.len();
    loop {
        let at = live[..end]
            .iter()
            .rposition(|(_, e)| matches!(e, SessionEvent::Compaction { .. }))?;
        let index = live[at].0;
        // His Compact: the compaction turn's mark is the next line.
        let his = matches!(
            live.get(at + 1),
            Some((_, SessionEvent::AgentSession { agent, .. })) if agent == AGENT
        );
        if !his {
            return None;
        }
        let before = thread_sync::mark_before(session, index)?;
        let id = before.id();
        let undone = live[at + 2..].iter().any(
            |(_, e)| matches!(e, SessionEvent::AgentSession { agent, id: later, .. } if agent == AGENT && *later == id),
        );
        if !undone {
            return Some((index, before));
        }
        end = at;
    }
}

/// Whether the chat is on a compaction his Undo can lift.
pub fn on_compaction(session: &Session) -> bool {
    active(session).is_some()
}

/// "Continue from the full chat instead": the chat goes back to where it
/// stood before its newest compaction. The next turn forks the thread
/// there. Returns the mark gone back to.
pub fn undo(session: &mut Session) -> Result<Mark, String> {
    let (_, before) = active(session).ok_or_else(|| NOT_COMPACTED.to_string())?;
    session.record_agent_session(AGENT, before.id());
    Ok(before)
}

fn refused(e: &ClientError) -> String {
    if engine::says_signed_out(e) {
        status::SIGNED_OUT.to_string()
    } else {
        format!("Codex could not compact this chat: {e}")
    }
}

impl CodexEngine {
    /// Compact the chat's thread. `Ok` once Codex says the compaction turn
    /// completed (the log has its line and mark); `Err` is a sentence — not
    /// installed, signed out, stopped, Codex's own failure — and the
    /// conversation is as it was.
    pub async fn compact(
        &self,
        session: &mut Session,
        cancel: &CancellationToken,
    ) -> Result<(), String> {
        if thread_sync::mark(session).is_none() {
            return Err("This chat has no ChatGPT reply to compact yet".into());
        }
        let spec = self.spec();
        let mut live = self.live.lock().await;
        self.touch();
        let Live { client, thread } = &mut *live;
        if client.as_mut().is_none_or(Client::is_closed) {
            *client = None;
            *thread = None;
            *client = Some(engine::start_server(&spec).await?);
        }
        let server = client.as_mut().expect("started above");
        let ran = run(server, thread, &spec, session, cancel).await;
        self.touch();
        match ran {
            Ok(()) => Ok(()),
            Err((why, gone)) => {
                if gone {
                    *client = None;
                    *thread = None;
                }
                Err(why)
            }
        }
    }
}

/// The compaction turn. `Err` carries the sentence and whether the server
/// is gone.
async fn run(
    client: &mut Client,
    loaded: &mut Option<String>,
    spec: &engine::CodexSpec,
    session: &mut Session,
    cancel: &CancellationToken,
) -> Result<(), (String, bool)> {
    let fail = |e: ClientError| (refused(&e), e == ClientError::Closed);
    // Where the log stands (after a rewind the thread is forked first).
    thread_sync::follow_log(client, loaded, spec, session)
        .await
        .map_err(fail)?;
    let at = thread_sync::mark(session).expect("checked by the caller");
    thread_sync::load(client, loaded, &at.thread)
        .await
        .map_err(fail)?;
    client
        .request_within(
            "thread/compact/start",
            json!({ "threadId": at.thread }),
            ANSWER,
        )
        .await
        .map_err(fail)?;

    let mut turn: Option<String> = None;
    let mut last_error: Option<Value> = None;
    let mut interrupted_at: Option<tokio::time::Instant> = None;
    let finished: Option<(String, Option<Value>)> = loop {
        let grace = interrupted_at.unwrap_or_else(tokio::time::Instant::now) + INTERRUPT_GRACE;
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled(), if interrupted_at.is_none() => {
                interrupted_at = Some(tokio::time::Instant::now());
                let mut stop = json!({ "threadId": at.thread });
                if let Some(id) = &turn {
                    stop["turnId"] = json!(id);
                }
                let _ = client.request_within("turn/interrupt", stop, INTERRUPT_ANSWER).await;
                continue;
            }
            _ = tokio::time::sleep_until(grace), if interrupted_at.is_some() => break None,
            next = client.next() => next,
        };
        match next {
            None => break None,
            Some(Incoming::Notification { method, params }) => match method.as_str() {
                "turn/started" => {
                    if let Some(id) = params.pointer("/turn/id").and_then(Value::as_str) {
                        turn.get_or_insert_with(|| id.to_string());
                    }
                }
                "error" => {
                    if let Some(e) = params.get("error").filter(|e| !e.is_null()) {
                        last_error = Some(e.clone());
                    }
                }
                "turn/completed" => {
                    let done = params.get("turn").unwrap_or(&Value::Null);
                    if let Some(id) = done.get("id").and_then(Value::as_str) {
                        turn.get_or_insert_with(|| id.to_string());
                    }
                    break Some((
                        done.get("status")
                            .and_then(Value::as_str)
                            .unwrap_or("completed")
                            .to_string(),
                        done.get("error").filter(|e| !e.is_null()).cloned(),
                    ));
                }
                _ => {}
            },
            Some(Incoming::Request { id, .. }) => {
                if client
                    .respond_error(id, -32601, "this client does not support that request")
                    .await
                    .is_err()
                {
                    break None;
                }
            }
        }
    };
    let Some((status, error)) = finished else {
        let why = if interrupted_at.is_some() {
            "Compaction stopped. The chat is as it was."
        } else {
            "Codex's app-server exited while compacting. The chat is as it was."
        };
        return Err((why.to_string(), true));
    };
    if interrupted_at.is_some() || status == "interrupted" {
        mark_turn(session, &at, turn.as_deref(), false);
        return Err(("Compaction stopped. The chat is as it was.".into(), false));
    }
    if status == "failed" {
        mark_turn(session, &at, turn.as_deref(), false);
        let error = error.or(last_error).unwrap_or(Value::Null);
        let (message, kind) = translate::turn_error(&error);
        let why = match kind {
            ErrorKind::Unauthorized => status::SIGNED_OUT.to_string(),
            _ => format!("Codex could not compact this chat: {message}"),
        };
        return Err((why, false));
    }
    mark_turn(session, &at, turn.as_deref(), true);
    Ok(())
}

/// The log after the compaction turn: its line when it compacted, and the
/// turn's mark either way — a failed or stopped compaction is still a turn
/// of the thread, and the chat stands after it.
fn mark_turn(session: &mut Session, at: &Mark, turn: Option<&str>, compacted: bool) {
    if compacted {
        session.record_compaction(NO_SUMMARY);
    }
    let after = Mark {
        thread: at.thread.clone(),
        // A server that named no turn: the thread, continued at its end.
        turn: turn.map(String::from),
        must_fork: false,
    };
    session.record_agent_session(AGENT, after.id());
}
