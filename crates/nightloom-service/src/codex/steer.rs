//! Send-now on a ChatGPT chat (item 1121): his message into the running
//! turn, by `turn/steer {threadId, expectedTurnId, input}` (`external`: the
//! Codex 0.173.0 schema). The turn's own loop sends it — it holds the
//! app-server — and says so with [`TurnEvent::MessageDelivered`], which the
//! log records as his message after the reply so far and the window draws
//! as it draws one delivered into a Claude Code turn.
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
}

impl CodexEngine {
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

/// Hand one steer to Codex, answer its sender, and return the event that
/// says it was delivered (`None` when it was not).
pub(super) async fn deliver(
    client: &Client,
    thread: &str,
    turn: Option<&str>,
    steer: Steer,
) -> Option<TurnEvent> {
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
            Some(TurnEvent::MessageDelivered {
                id,
                text,
                after: "into the running reply".into(),
                images,
                documents,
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
