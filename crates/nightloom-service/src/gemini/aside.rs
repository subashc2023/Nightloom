//! Asides on a Gemini chat (item 1125): a side conversation the chat never
//! sees.
//!
//! The first question of an aside starts its own Antigravity session given
//! the chat so far as text ([`crate::carry_transcript`]) — the re-seed a
//! rewind uses, since ACP has no fork. Follow-ups continue that session
//! while this server lives; after a restart a follow-up seeds a new one.
//! The chat's log is not written: the answer is recorded into a scratch
//! log the caller may show and drop, as a Claude aside's is.

use nightloom_core::Session;
use tokio_util::sync::CancellationToken;

use super::engine::{self, GeminiEngine, GeminiOutcome, unanswered};
use crate::{Approver, TurnEvent};

/// Why an aside is refused before the chat's first reply.
pub const TOO_EARLY: &str = "Ask an aside once this Gemini chat has a reply.";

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
        if chat.messages().is_empty() {
            return Err(TOO_EARLY.into());
        }
        let spec = self.spec();
        let mut live = self.live.lock().await;
        self.touch();
        let mut out = GeminiOutcome {
            model: spec.model.clone(),
            ..GeminiOutcome::default()
        };
        scratch.record_user(question);
        if let Err(why) = self.ensure_server(&mut live, &spec).await {
            unanswered(scratch, &spec, &mut out, &why, false);
            return Ok(out);
        }
        let known = self
            .asides
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(key)
            .cloned();
        let (sid, prompt) = match known {
            Some(sid) => (sid, question.to_string()),
            None => {
                let cwd = spec.workspace.to_string_lossy().into_owned();
                match engine::new_session(&mut live, &cwd).await {
                    Ok(sid) => {
                        self.asides
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .insert(key.to_string(), sid.clone());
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
        let client = live.client.as_mut().expect("started above");
        let gone = engine::turn(
            client, &sid, &spec, scratch, &prompt, cancel, approver, on_event, &mut out,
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
