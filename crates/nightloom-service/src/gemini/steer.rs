//! Send-now on a Gemini chat (item 1125 wave 2): his message into the
//! running turn.
//!
//! ACP has no steer method; Antigravity's docs say "Sending a prompt while a
//! turn runs steers that turn" (`external`: antigravity.google/docs/cli
//! /acp.md, fetched 2026-12-04, not checked against a real `agy`). So the
//! turn's own loop — it holds the server — sends a second `session/prompt`
//! on the same session, and the window is told with
//! [`TurnEvent::MessageDelivered`](crate::TurnEvent::MessageDelivered). Its
//! answer is read leniently (`engine::turn`): the turn ends when every
//! prompt it sent has answered; a refusal of the second becomes a notice
//! (his message is already in the log).
//!
//! The log records his message when it is sent — the reply so far closes,
//! his words follow — since ACP gives no sign of when the model read it.
//!
//! His text is never dropped: every way this fails is an `Err` the window
//! keeps the message queued on, and [`NOT_RUNNING`] is the one it sends the
//! message as a normal turn on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

use super::attach::GeminiInput;
use super::engine::GeminiEngine;

/// Codex's sentence, which the window matches to send the message as a
/// normal one instead.
pub const NOT_RUNNING: &str = crate::codex::steer::NOT_RUNNING;

/// One message on its way into the running turn.
pub struct Steer {
    pub(super) id: String,
    pub(super) input: GeminiInput,
    pub(super) done: oneshot::Sender<Result<(), String>>,
}

pub type Receiver = mpsc::UnboundedReceiver<Steer>;

/// The way into a chat's running turn: open only while a turn of the chat
/// itself streams (an aside takes no steers).
pub struct Inbox {
    tx: mpsc::UnboundedSender<Steer>,
    rx: tokio::sync::Mutex<Receiver>,
    open: AtomicBool,
}

impl Default for Inbox {
    fn default() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            tx,
            rx: tokio::sync::Mutex::new(rx),
            open: AtomicBool::new(false),
        }
    }
}

fn refuse_all(rx: &mut Receiver) {
    while let Ok(steer) = rx.try_recv() {
        let _ = steer.done.send(Err(NOT_RUNNING.to_string()));
    }
}

impl Inbox {
    /// A turn starts taking steers. Anything left from before is refused.
    pub(super) async fn open(&self) -> tokio::sync::MutexGuard<'_, Receiver> {
        let mut rx = self.rx.lock().await;
        refuse_all(&mut rx);
        self.open.store(true, Ordering::SeqCst);
        rx
    }

    /// The turn ended: what it did not take is refused.
    pub(super) fn close(&self, rx: &mut Receiver) {
        self.open.store(false, Ordering::SeqCst);
        refuse_all(rx);
    }

    /// A steer sent just as the turn closed is refused as soon as the
    /// closing turn lets the receiver go (Codex's 1121 review finding 5).
    async fn refuse_if_closed(&self) {
        for _ in 0..500 {
            if self.open.load(Ordering::SeqCst) {
                return;
            }
            if let Ok(mut rx) = self.rx.try_lock() {
                if !self.open.load(Ordering::SeqCst) {
                    refuse_all(&mut rx);
                }
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

impl GeminiEngine {
    /// Whether a turn of this chat takes steers now — asked before a
    /// Send-now saves its files, so one refused at once saves nothing.
    pub fn takes_steers(&self) -> bool {
        self.steers.open.load(Ordering::SeqCst)
    }

    /// Send `input` into the running turn. `Err(NOT_RUNNING)` when no turn
    /// of this chat is streaming; any other `Err` is the refusal in words.
    /// `id` is the window's id for the message.
    pub async fn steer(&self, id: &str, input: GeminiInput) -> Result<(), String> {
        if !self.takes_steers() {
            return Err(NOT_RUNNING.to_string());
        }
        let (done, answer) = oneshot::channel();
        self.steers
            .tx
            .send(Steer {
                id: id.to_string(),
                input,
                done,
            })
            .map_err(|_| NOT_RUNNING.to_string())?;
        self.steers.refuse_if_closed().await;
        answer
            .await
            .unwrap_or_else(|_| Err(NOT_RUNNING.to_string()))
    }
}

#[cfg(test)]
mod race_tests {
    use super::*;

    #[tokio::test]
    async fn a_steer_sent_just_after_the_turn_closed_is_refused_at_once() {
        let inbox = Inbox::default();
        {
            let mut rx = inbox.open().await;
            inbox.close(&mut rx);
        }
        let (done, answer) = oneshot::channel();
        inbox
            .tx
            .send(Steer {
                id: "m1".into(),
                input: GeminiInput::text("now"),
                done,
            })
            .ok()
            .unwrap();
        inbox.refuse_if_closed().await;
        let got = tokio::time::timeout(Duration::from_secs(1), answer)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(got, Err(NOT_RUNNING.to_string()));
    }
}
