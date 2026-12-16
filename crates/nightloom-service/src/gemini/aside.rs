//! Asides on a Gemini chat (item 1125): a side conversation the chat never
//! sees.
//!
//! The first question of an aside starts its own Antigravity session given
//! the chat so far as text ([`crate::carry_transcript`]) — the re-seed a
//! rewind uses, since ACP has no fork. Follow-ups continue that session
//! while this server lives and the chat is as it was seeded; after a
//! restart, or once the chat has changed — a turn, or a Rewind, Edit or
//! Remove that dropped exchanges (item 1199) — a follow-up seeds a new one
//! from the chat as it stands, as a Claude Code aside forks the chat's
//! session on every question (the aside's own exchanges travel in the
//! question's words either way).
//! The chat's log is not written: the answer is recorded into a scratch
//! log the caller may show and drop, as a Claude aside's is.

use nightloom_core::Session;
use tokio_util::sync::CancellationToken;

use super::attach::GeminiInput;
use super::engine::{self, GeminiEngine, GeminiOutcome, unanswered};
use crate::{Approver, TurnEvent};

/// Why an aside is refused before the chat's first reply.
pub const TOO_EARLY: &str = "Ask an aside once this Gemini chat has a reply.";

/// One aside question (item 1125 wave 2): its key, the message with its
/// attachments, and the aside's own picks.
#[derive(Debug, Clone, Default)]
pub struct GeminiAsk {
    /// One per aside; its follow-ups reuse it.
    pub key: String,
    pub input: GeminiInput,
    /// The aside's own model and thinking level; `None` is the chat's.
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl GeminiEngine {
    /// Ask `question` aside from `chat`, under `key` (one per aside; its
    /// follow-ups reuse it). Waits for the chat's running turn. `scratch`
    /// receives the question and the answer.
    #[allow(clippy::too_many_arguments)]
    pub async fn ask_aside(
        &self,
        chat: &Session,
        key: &str,
        question: &str,
        scratch: &mut Session,
        cancel: &CancellationToken,
        approver: &dyn Approver,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<GeminiOutcome, String> {
        let ask = GeminiAsk {
            key: key.to_string(),
            input: GeminiInput::text(question),
            ..GeminiAsk::default()
        };
        self.ask_aside_with(chat, ask, scratch, cancel, approver, on_event)
            .await
    }

    /// [`ask_aside`](Self::ask_aside) with attachments and the aside's own
    /// model and thinking level.
    pub async fn ask_aside_with(
        &self,
        chat: &Session,
        ask: GeminiAsk,
        scratch: &mut Session,
        cancel: &CancellationToken,
        approver: &dyn Approver,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<GeminiOutcome, String> {
        if chat.messages().is_empty() {
            return Err(TOO_EARLY.into());
        }
        let GeminiAsk {
            key,
            input,
            model,
            effort,
        } = ask;
        let key = key.as_str();
        let question = input.text.as_str();
        let mut spec = self.spec();
        // The server, when this aside starts it, is the chat's: started
        // with the chat's own servers, never the aside's.
        let chat_spec = spec.clone();
        // Item 1323b: an aside's browser is its own throwaway one, and its
        // calls run only where the chat or the reply allowed them.
        if let Some(a) = spec.ask_engine.as_mut() {
            a.browser = a.browser.as_ref().map(|b| b.for_side());
        }
        if model.is_some() {
            spec.model = model;
        }
        if effort.is_some() {
            spec.effort = effort;
        }
        let mut live = self.live.lock().await;
        self.touch();
        let mut out = GeminiOutcome {
            model: spec.model.clone(),
            ..GeminiOutcome::default()
        };
        scratch.record_user_with_attachments(
            question.to_string(),
            input.images.clone(),
            input.documents.clone(),
        );
        if let Err(why) = self.ensure_server(&mut live, &chat_spec).await {
            unanswered(scratch, &spec, &mut out, &why, false);
            return Ok(out);
        }
        // Item 1199: a session seeded before the chat changed still holds
        // what a Rewind, Edit or Remove dropped — never reused.
        let seeded = seed_print(chat);
        let known = self
            .asides
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(key)
            .filter(|(_, print)| *print == seeded)
            .map(|(sid, _)| sid.clone());
        let (sid, prompt) = match known {
            Some(sid) => (sid, question.to_string()),
            None => {
                let cwd = spec.workspace.to_string_lossy().into_owned();
                let mcp = spec
                    .ask_engine
                    .as_ref()
                    .map_or(serde_json::json!([]), |a| a.acp_servers());
                match engine::new_session_with(&mut live, &cwd, mcp).await {
                    Ok(sid) => {
                        self.asides
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .insert(key.to_string(), (sid.clone(), seeded));
                        (sid, crate::carry_transcript(chat, question))
                    }
                    Err(fail) => {
                        if fail.gone {
                            self.forget(&mut live);
                        }
                        unanswered(scratch, &spec, &mut out, &fail.why, fail.signed_out);
                        return Ok(out);
                    }
                }
            }
        };
        engine::configure(&mut live, &spec, &sid, &mut out).await;
        let blocks = input.blocks(&prompt, live.images_ok());
        let client = live.client.as_mut().expect("started above");
        let gone = engine::turn(
            client, &sid, &spec, scratch, blocks, None, cancel, approver, on_event, &mut out,
        )
        .await;
        if gone {
            self.forget(&mut live);
        }
        self.touch();
        Ok(out)
    }

    /// Drop an aside's session id (the aside was closed).
    pub fn forget_aside(&self, key: &str) {
        self.asides
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(key);
    }
}

/// What an aside's seed carries of the chat ([`crate::carry_transcript`]
/// without the question), as a print: equal prints, the same seed.
fn seed_print(chat: &Session) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    crate::carry_transcript(chat, "").hash(&mut h);
    h.finish()
}
