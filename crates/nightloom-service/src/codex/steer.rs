//! Send-now on a ChatGPT chat (item 1121): his message into the running
//! turn, by `turn/steer {threadId, expectedTurnId, input}` (`external`: the
//! Codex 0.173.0 schema). The turn's own loop sends it — it holds the
//! app-server — and says so with [`TurnEvent::MessageDelivered`], which the
//! window draws at once as it draws one delivered into a Claude Code turn.
//!
//! The log records it where the model read it, not where Codex took it
//! (finish of item 1121): Codex holds a steer until its next step and only
//! then puts it into the thread, saying so with a `userMessage` item
//! (`external`: openai/codex main, `record_user_prompt_and_emit_turn_item`
//! in `core/src/session/mod.rs`, read 2026-12-03). Live, a steer sent as a
//! long list began was taken before any text and read after the whole list
//! (`1121r-live/chat.jsonl` lines 18–21). [`Taken`] waits for that item; a
//! steer Codex never reports is logged at the turn's end, after the reply.
//!
//! His text is never dropped: every way this fails is an `Err` the window
//! keeps the message queued on, and [`NOT_RUNNING`] is the one it sends
//! the message as a normal turn on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use nightloom_core::{DocumentInput, ImageInput};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use super::attach::CodexInput;
use super::client::{Client, ClientError};
use super::engine::CodexEngine;
use crate::TurnEvent;

/// What a steer is refused with when the turn has ended (the contract's
/// words: the window then sends the message as a normal one).
pub const NOT_RUNNING: &str = "no reply is running";

const ANSWER: Duration = Duration::from_secs(30);

/// One message on its way into the running turn.
pub struct Steer {
    id: String,
    text: String,
    input: Vec<Value>,
    images: Vec<ImageInput>,
    documents: Vec<DocumentInput>,
    done: oneshot::Sender<Result<(), String>>,
}

pub type Receiver = mpsc::UnboundedReceiver<Steer>;

/// The way into a chat's running turn. Open only while a turn of the chat
/// itself streams (an aside's turn takes no steers).
pub struct Inbox {
    tx: mpsc::UnboundedSender<Steer>,
    rx: tokio::sync::Mutex<Receiver>,
    open: AtomicBool,
}

fn refuse_all(rx: &mut Receiver) {
    while let Ok(steer) = rx.try_recv() {
        let _ = steer.done.send(Err(NOT_RUNNING.to_string()));
    }
}

impl Inbox {
    pub(super) fn new() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            tx,
            rx: tokio::sync::Mutex::new(rx),
            open: AtomicBool::new(false),
        }
    }

    /// A turn starts taking steers. Anything left from before is refused.
    pub(super) async fn open(&self) -> tokio::sync::MutexGuard<'_, Receiver> {
        let mut rx = self.rx.lock().await;
        refuse_all(&mut rx);
        self.open.store(true, Ordering::SeqCst);
        rx
    }

    /// The turn ended: what it did not take is refused, so the window
    /// sends it as a normal message.
    pub(super) fn close(&self, rx: &mut Receiver) {
        self.open.store(false, Ordering::SeqCst);
        refuse_all(rx);
    }

    /// 1121 review finding 5: a steer sent just as the turn closed (the
    /// `open` check passed, then [`close`](Self::close) ran, then the send)
    /// would sit in the channel until the chat's next turn, the Send-now
    /// control in flight all that while. Called after a send: while the
    /// inbox is closed, refuse what is left as soon as the closing turn lets
    /// the receiver go. A turn that opens meanwhile takes it (or its
    /// `open` refuses it), so this stops at once.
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

impl CodexEngine {
    /// Whether a turn of this chat is taking steers now — asked before a
    /// Send-now saves its files, so one refused at once saves nothing.
    pub fn takes_steers(&self) -> bool {
        self.steers.open.load(Ordering::SeqCst)
    }

    /// Send `input` into the running turn. `Err(NOT_RUNNING)` when no turn
    /// of this chat is streaming; any other `Err` is Codex's refusal in
    /// words. `id` is the window's id for the message.
    pub async fn steer(&self, id: &str, input: CodexInput) -> Result<(), String> {
        if !self.steers.open.load(Ordering::SeqCst) {
            return Err(NOT_RUNNING.to_string());
        }
        let (done, answer) = oneshot::channel();
        let steer = Steer {
            id: id.to_string(),
            input: input.user_input(),
            text: input.text,
            images: input.images,
            documents: input.documents,
            done,
        };
        self.steers
            .tx
            .send(steer)
            .map_err(|_| NOT_RUNNING.to_string())?;
        self.steers.refuse_if_closed().await;
        answer
            .await
            .unwrap_or_else(|_| Err(NOT_RUNNING.to_string()))
    }
}

/// Whether Codex refused the steer because the turn it named is over.
fn turn_is_over(e: &ClientError) -> bool {
    let ClientError::Rpc { message, .. } = e else {
        return false;
    };
    let m = message.to_ascii_lowercase();
    [
        "no active turn",
        "not active",
        "not in progress",
        "expected turn",
        "expectedturnid",
        "no turn",
        "not running",
    ]
    .iter()
    .any(|p| m.contains(p))
}

/// A steer Codex took: its event, for the window now and for the log when
/// Codex puts it into the thread.
pub(super) struct Taken {
    pub(super) event: TurnEvent,
    words: String,
}

impl Taken {
    /// Whether `item` is Codex putting this steer into the thread: a
    /// `userMessage` item whose words are the ones sent.
    pub(super) fn is(&self, item: &Value) -> bool {
        item.get("type").and_then(Value::as_str) == Some("userMessage")
            && item
                .get("content")
                .and_then(Value::as_array)
                .is_some_and(|c| words(c) == self.words)
    }
}

/// The text parts of a `UserInput` list, joined.
fn words(input: &[Value]) -> String {
    input
        .iter()
        .filter(|i| i.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|i| i.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Hand one steer to Codex, answer its sender, and return it taken (`None`
/// when it was not).
pub(super) async fn deliver(
    client: &Client,
    thread: &str,
    turn: Option<&str>,
    steer: Steer,
) -> Option<Taken> {
    let Steer {
        id,
        text,
        input,
        images,
        documents,
        done,
    } = steer;
    let Some(turn) = turn else {
        let _ = done.send(Err(NOT_RUNNING.to_string()));
        return None;
    };
    let sent = words(&input);
    let asked = client
        .request_within(
            "turn/steer",
            json!({ "threadId": thread, "expectedTurnId": turn, "input": input }),
            ANSWER,
        )
        .await;
    match asked {
        Ok(_) => {
            let _ = done.send(Ok(()));
            Some(Taken {
                words: sent,
                event: TurnEvent::MessageDelivered {
                    id,
                    text,
                    after: "into the running reply".into(),
                    images,
                    documents,
                },
            })
        }
        Err(e) => {
            let why = if turn_is_over(&e) || e == ClientError::Closed {
                NOT_RUNNING.to_string()
            } else {
                format!("Codex did not take the message: {e}")
            };
            let _ = done.send(Err(why));
            None
        }
    }
}

#[cfg(test)]
mod race_tests {
    use super::*;

    fn steer() -> (Steer, oneshot::Receiver<Result<(), String>>) {
        let (done, answer) = oneshot::channel();
        (
            Steer {
                id: "m1".into(),
                text: "now".into(),
                input: Vec::new(),
                images: Vec::new(),
                documents: Vec::new(),
                done,
            },
            answer,
        )
    }

    #[tokio::test]
    async fn a_steer_sent_just_after_the_turn_closed_is_refused_at_once() {
        let inbox = Inbox::new();
        {
            let mut rx = inbox.open().await;
            inbox.close(&mut rx);
        }
        // The race: the open check passed before close, the send lands after it.
        let (s, answer) = steer();
        inbox.tx.send(s).ok().unwrap();
        inbox.refuse_if_closed().await;
        let got = tokio::time::timeout(Duration::from_secs(1), answer)
            .await
            .expect("answered at once, not at the next turn")
            .unwrap();
        assert_eq!(got, Err(NOT_RUNNING.to_string()));
    }

    #[tokio::test]
    async fn one_sent_while_the_closing_turn_still_holds_the_receiver_waits_for_it() {
        let inbox = std::sync::Arc::new(Inbox::new());
        let mut rx = inbox.open().await;
        inbox.close(&mut rx);
        let (s, answer) = steer();
        inbox.tx.send(s).ok().unwrap();
        let held = inbox.clone();
        let reaper = tokio::spawn(async move { held.refuse_if_closed().await });
        tokio::time::sleep(Duration::from_millis(60)).await;
        drop(rx);
        reaper.await.unwrap();
        let got = tokio::time::timeout(Duration::from_secs(1), answer)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(got, Err(NOT_RUNNING.to_string()));
    }

    #[tokio::test]
    async fn an_open_turn_keeps_the_steer() {
        let inbox = Inbox::new();
        let mut rx = inbox.open().await;
        let (s, mut answer) = steer();
        inbox.tx.send(s).ok().unwrap();
        inbox.refuse_if_closed().await;
        assert!(
            answer.try_recv().is_err(),
            "not answered: the turn takes it"
        );
        assert!(rx.try_recv().is_ok());
    }
}
