//! An aside on a ChatGPT chat (item 1121): a fork of the chat's thread at
//! its newest mark, the question a turn there, streamed by the same events
//! a turn's are. A follow-up continues that aside's fork while the chat
//! still stands where the fork was cut; once the chat has moved — a turn,
//! or a Rewind, Edit or Remove that dropped exchanges (item 1199) — it
//! forks the chat again where it stands now, as a Claude Code aside forks
//! the chat's session on every question (the aside's own exchanges travel
//! in the question's words either way). The chat's own
//! thread and the chat's log are never touched: the aside's turn records
//! into a scratch session that is dropped.
//!
//! It runs on the chat's own app-server, so — as a Claude Code aside waits
//! for the chat's agent — it waits for a running turn of the chat, and a
//! turn waits for it.

use nightloom_core::Session;
use tokio_util::sync::CancellationToken;

use super::attach::CodexInput;
use super::client::{Client, ClientError};
use super::engine::{self, AGENT, CodexEngine, CodexOutcome, Live};
use super::status;
use super::thread_sync::{self, Mark};
use crate::{Approver, TurnEvent};

/// What an aside is refused with before the chat's first Codex turn.
pub const NOTHING_TO_READ: &str =
    "Ask an aside after this chat's first ChatGPT reply: there is nothing for it to read yet.";

/// One aside question.
pub struct AsideAsk {
    /// The aside's own key (the window's): a follow-up under the same key
    /// continues the same fork while this app-server lives and the chat
    /// still stands at the fork's mark (item 1199).
    pub key: Option<String>,
    /// Where the chat stands ([`thread_sync::mark`] of its log).
    pub at: Mark,
    pub input: CodexInput,
    /// The aside's own picks; `None` is the chat's.
    pub model: Option<String>,
    pub effort: Option<String>,
}

fn refused(e: &ClientError) -> String {
    if engine::says_signed_out(e) {
        status::SIGNED_OUT.to_string()
    } else {
        format!("Codex could not start the aside: {e}")
    }
}

impl CodexEngine {
    /// Ask an aside. `Err` is a sentence when it could not start at all;
    /// otherwise the outcome is a turn's (a failure mid-answer is
    /// `is_error` with the reason in `stop_reason`).
    pub async fn run_aside(
        &self,
        ask: AsideAsk,
        cancel: &CancellationToken,
        approver: &dyn Approver,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<CodexOutcome, String> {
        let mut spec = self.spec();
        // Item 1323b: an aside's browser is its own throwaway one, and its
        // calls run only where the chat or the reply allowed them.
        if let Some(a) = spec.ask_engine.as_mut() {
            a.browser = a.browser.as_ref().map(|b| b.for_side());
        }
        if ask.model.is_some() {
            spec.model = ask.model.clone();
        }
        if ask.effort.is_some() {
            spec.effort = ask.effort.clone();
        }
        let mut live = self.live.lock().await;
        self.touch();
        let Live { client, thread } = &mut *live;
        if client.as_mut().is_none_or(Client::is_closed) {
            *client = None;
            *thread = None;
            self.forget_asides();
            *client = Some(engine::start_server(&spec).await?);
        }
        let server = client.as_mut().expect("started above");

        // The aside's thread: its earlier fork while the chat stands where
        // that fork was cut, else a new fork of the chat's thread where the
        // chat stands now. Item 1199: a fork cut before a Rewind, Edit or
        // Remove still holds the exchanges the chat dropped — never reused.
        let at = ask.at.id();
        let known = ask.key.as_deref().and_then(|k| self.aside_thread(k, &at));
        let fresh = known.is_none();
        let fork = match known {
            Some(fork) => fork,
            None => {
                let made = async {
                    thread_sync::load(server, thread, &ask.at.thread, &spec).await?;
                    // Ephemeral (1121 review, finding 9): an aside's fork
                    // is not saved to his Codex history; its follow-ups
                    // run in this process, which keeps it loaded. The
                    // chat's own forks (rewind, edit, a forked chat) stay
                    // saved — they are the chat.
                    thread_sync::fork(server, &ask.at, &spec, true).await
                }
                .await;
                match made {
                    Ok(fork) => fork,
                    Err(e) => {
                        if e == ClientError::Closed {
                            *client = None;
                            *thread = None;
                            self.forget_asides();
                        }
                        return Err(refused(&e));
                    }
                }
            }
        };
        if let Some(key) = &ask.key {
            self.remember_aside(key, &fork, &at);
        }
        // Item 1323c: a new fork starts its MCP servers anew, and Codex
        // leaves out of a turn any that is not ready yet.
        if fresh {
            engine::await_own_servers(server, &spec).await;
        }

        // The turn, on the fork, into a log of its own.
        let mut scratch = Session::new();
        scratch.record_agent_session(AGENT, fork.clone());
        let mut loaded = Some(fork);
        let mut out = CodexOutcome {
            model: spec.model.clone(),
            ..CodexOutcome::default()
        };
        // No send-now into an aside: its own channel, never written.
        let (_keep, mut steers) = tokio::sync::mpsc::unbounded_channel();
        let gone = engine::turn(
            server,
            &mut loaded,
            &spec,
            &mut scratch,
            &ask.input.user_input(),
            cancel,
            approver,
            on_event,
            &mut out,
            &mut steers,
        )
        .await;
        if gone {
            *client = None;
            *thread = None;
            self.forget_asides();
        }
        self.touch();
        Ok(out)
    }

    /// The aside's fork, when it was cut where the chat stands now (`at`,
    /// the chat's [`Mark::id`]).
    fn aside_thread(&self, key: &str, at: &str) -> Option<String> {
        self.asides
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(key)
            .filter(|(_, cut)| cut == at)
            .map(|(fork, _)| fork.clone())
    }

    fn remember_aside(&self, key: &str, fork: &str, at: &str) {
        self.asides
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(key.to_string(), (fork.to_string(), at.to_string()));
    }

    /// A new app-server has none of the old one's forks loaded: a
    /// follow-up then starts from a new fork of the chat.
    pub(super) fn forget_asides(&self) {
        self.asides
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }
}
