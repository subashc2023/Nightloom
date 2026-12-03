//! The phone page's desktop half (nightshift backlog 091, Shape B,
//! 2026-09-16): the [`Host`] the service crate's listener runs over, the
//! relay that copies the window's own events onto the phone's stream, and
//! the Settings → Remote card's commands.
//!
//! # How a phone message becomes a turn
//!
//! It does not call `send` in Rust. The host emits `remote-send` to the
//! desktop window, and the window's own `send` runs it — so the transcript,
//! the composer's queue, the hand-off, the banner and the sleep watch all
//! see a phone message exactly as a typed one, and the desktop's view is
//! never a turn behind. The same for `remote-approve` (→ `resolveApproval`)
//! and `remote-cancel` (→ `cancelTurn`). The turn runs on the Mac either
//! way; the phone reads its progress off the relayed `turn-event`s.
//!
//! The window answers (review 2026-09-17 FA2/FA3, backlog 132): each
//! `remote-send` carries an id, and the window's `remoteSend` reports back
//! through [`remote_sent`] — sent, queued behind the chat's running turn,
//! or refused with a sentence (no engine, busy in another chat, a chat
//! that would not open). `Host::send` waits for that answer (`SEND_WAIT`)
//! and the phone gets a 202 that says which, or a 409 and keeps the text;
//! a window that does not answer is a 409 too. Before this the 202 meant
//! only "emitted", and a message the window dropped was gone.
//!
//! # What the phone reads and from where
//!
//! The chat list and a transcript come from the store on disk, by id, with
//! no lock taken: the log is appended and flushed per event, so a transcript
//! read mid-turn is the honest partial, and any chat is readable while
//! another runs. `busy` is whether the session lock is held (a turn holds it
//! for its length), read with `try_lock` so the phone never waits on a turn.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nightloom_core::SessionEvent;
use nightloom_service::credentials;
use nightloom_service::remote::{
    ApproveRequest, Asset, ChatRow, DEFAULT_PORT, Event, Handed, Host, NightshiftProject,
    ProjectRow, RemoteState, Server, api, tailnet, token,
};
use nightloom_service::store;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Listener, Manager, State};
use tokio::sync::broadcast;

use crate::{AppState, power};

/// The relay's depth: a phone that falls this many events behind gets a
/// `lagged` event and re-reads rather than trusting what it missed.
const RELAY_CAPACITY: usize = 256;

/// The window events the phone's stream carries, unchanged. `aside-event`
/// (item 246, wave 2) is the window's word that an exchange the phone
/// asked has ended (`remoteHandlers.ts`); the backend's `aside-delta`s go
/// out under the same name, re-shaped by [`aside_delta_event`].
/// `pass-event` (wave 5) is the window's word on a dream or a capture the
/// phone started: `{kind, state: started|done|failed, text}`.
const RELAYED: [&str; 6] = [
    "turn-event",
    "tool-approval",
    // 783: an unanswered card's reminder and set-aside.
    "approval-nudge",
    "turn-notice",
    "aside-event",
    "pass-event",
];

/// A backend `aside-delta` (`{seq, text}`) as the phone's `aside-event`
/// (`{kind: "delta", seq, text}`); `None` for a payload that is not one.
fn aside_delta_event(payload: &str) -> Option<String> {
    let mut v = serde_json::from_str::<serde_json::Value>(payload).ok()?;
    let o = v.as_object_mut()?;
    if !o.get("seq").is_some_and(|s| s.is_u64()) || !o.get("text").is_some_and(|t| t.is_string()) {
        return None;
    }
    o.insert("kind".into(), serde_json::json!("delta"));
    Some(v.to_string())
}

/// How long `Host::send` waits for the window's answer to a `remote-send`
/// before the phone is told the desktop did not take it. The window's
/// part is a chat open at most — an IPC and a file read.
const SEND_WAIT: Duration = Duration::from_secs(3);

/// A new chat from the phone may open another project first (item 246):
/// its lists are read before the chat starts, so the window gets longer.
const NEW_CHAT_WAIT: Duration = Duration::from_secs(10);

/// The desktop as the listener sees it.
pub struct DesktopHost {
    app: AppHandle,
    tx: broadcast::Sender<Event>,
    /// The open chat's id as last read while the session lock was free —
    /// what `state` answers while a turn holds it.
    last_chat: Mutex<Option<String>>,
    /// Every `tool-approval` the relay has seen, by id; `state` reports the
    /// ones the gates still hold and forgets the rest.
    seen: Mutex<HashMap<String, serde_json::Value>>,
    /// The `remote-send`s awaiting the window's answer, by id.
    replies: Mutex<HashMap<u64, tokio::sync::oneshot::Sender<Result<Handed, String>>>>,
    /// The other window calls (item 246, wave 1: `remote-act`,
    /// `remote-rail`, …) awaiting `remote_done`, by id — the same ids as
    /// `replies`, from the one counter.
    calls: Mutex<HashMap<u64, tokio::sync::oneshot::Sender<Result<serde_json::Value, String>>>>,
    next_send: AtomicU64,
    /// The voice engine (item 246 wave 3, 3C), made on first ask and kept:
    /// its programs start on a socket's `hello` and stop after
    /// [`VOICE_IDLE`] unused. `None` until `bin/voice-setup.sh` has run.
    voice: Mutex<Option<Arc<nightloom_service::voice::Engine>>>,
    /// The ids the window claimed before starting a turn (backlog 132 (d),
    /// [`remote_claim`]): a wait that runs out on a claimed id waits on,
    /// since the turn has started; an unclaimed one is abandoned, and a
    /// late claim for it is refused, so the window starts no turn.
    claimed: Mutex<std::collections::HashSet<u64>>,
    /// What the window last said of itself (wave 5): the palette (blocker
    /// 577) and a turn the usage limit paused (backlog 164), for
    /// `/api/state`. Sent by `remoteHandlers.ts` as `remote-window-state`.
    window: Mutex<WindowState>,
    /// The Nightshift projects as last detected, and when (detection
    /// reads every project's folder; `/api/state` asks on every poll).
    nightshift: Mutex<Option<(std::time::Instant, Vec<NightshiftProject>)>>,
    /// Push to the phone (item 739): the key, the subscriptions and the
    /// sender, under `~/.nightloom/remote/push/`. `None` with no home.
    push: Option<Arc<nightloom_service::push::Push>>,
    /// The recurring jobs (item 746), kept under the home like the push
    /// state; `None` with no home folder.
    jobs: Option<Arc<nightloom_service::jobs::Jobs>>,
}

/// How long a job's run waits for the window to say it started.
const JOB_WAIT: Duration = Duration::from_secs(10);

/// He is "at the Mac" (item 739) while its keyboard, mouse or trackpad was
/// touched this recently: no push goes to the phone then — the Mac's own
/// banner and the window say it.
const AT_THE_MAC: Duration = Duration::from_secs(120);

/// The window's `remote-window-state` payload.
#[derive(Debug, Clone, Default, serde::Deserialize)]
struct WindowState {
    #[serde(default)]
    palette: Option<String>,
    /// The window's look (item 1066): `filament` (Jarvis) or `classic`.
    #[serde(default)]
    look: Option<String>,
    #[serde(default)]
    limit_pause: Option<api::LimitPause>,
}

/// How long a detected Nightshift list is reused.
const NIGHTSHIFT_FRESH: Duration = Duration::from_secs(5);

/// A claimed call's wait runs on this much longer: the window said it was
/// starting, so its answer is coming (a chat open, a send).
const CLAIMED_GRACE: Duration = Duration::from_secs(20);

/// A claimed call with no answer after [`CLAIMED_GRACE`]: it started on
/// the Mac, so the phone is told so — never "did not answer", which
/// invites a second press (review B1 finding 2).
const STARTED_LATE: &str =
    "started on the Mac; its answer is late — look at the chat before doing it again";

/// The voice programs (two whisper servers and Piper, ~700 MB between
/// them) stop after this long unused; the next socket starts them again.
const VOICE_IDLE: Duration = Duration::from_secs(600);
/// Item 801: a Brief is one short Haiku turn; give it a generous minute
/// and a half.
const BRIEF_WAIT: Duration = Duration::from_secs(90);
/// How long the window has to name the rail's agent settings (993f).
const REF_AGENT_WAIT: Duration = Duration::from_secs(10);

impl DesktopHost {
    fn new(app: AppHandle) -> Arc<Self> {
        let (tx, _) = broadcast::channel(RELAY_CAPACITY);
        Arc::new(Self {
            app,
            tx,
            last_chat: Mutex::new(None),
            seen: Mutex::new(HashMap::new()),
            replies: Mutex::new(HashMap::new()),
            calls: Mutex::new(HashMap::new()),
            next_send: AtomicU64::new(1),
            voice: Mutex::new(None),
            claimed: Mutex::new(std::collections::HashSet::new()),
            window: Mutex::new(WindowState::default()),
            nightshift: Mutex::new(None),
            push: nightloom_service::project::config_dir().map(|home| {
                nightloom_service::push::Push::open(
                    nightloom_service::push::Push::dir_under(&home),
                    "mac",
                )
            }),
            jobs: nightloom_service::project::config_dir().map(|home| {
                nightloom_service::jobs::Jobs::open(nightloom_service::jobs::Jobs::dir_under(&home))
            }),
        })
    }

    /// Copy the window's events onto the relay. Registered once at set-up;
    /// `AppHandle::listen` receives every event the app emits (tauri
    /// 2.11.5, `event/listener.rs`: `emit` runs with no filter).
    fn attach(self: &Arc<Self>) {
        for name in RELAYED {
            let host = self.clone();
            self.app.listen(name, move |ev| {
                if name == "tool-approval"
                    && let Ok(v) = serde_json::from_str::<serde_json::Value>(ev.payload())
                    && let Some(id) = v.get("id").and_then(|i| i.as_str())
                {
                    host.seen
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .insert(id.to_string(), v.clone());
                }
                // 783: a card set aside for want of an answer is no longer
                // one a phone that opens later should be shown.
                if name == "approval-nudge"
                    && let Ok(v) = serde_json::from_str::<serde_json::Value>(ev.payload())
                    && matches!(
                        v.get("stage").and_then(|s| s.as_str()),
                        Some("set_aside" | "unattended")
                    )
                    && let Some(id) = v.get("id").and_then(|i| i.as_str())
                {
                    host.seen
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .remove(id);
                }
                // No subscriber is not an error: nothing is listening until
                // a phone opens the stream.
                let _ = host.tx.send(Event {
                    name: name.to_string(),
                    payload: ev.payload().to_string(),
                });
            });
        }
        // The window's palette and limit pause (wave 5), kept for
        // `/api/state`; a payload that does not read is ignored.
        let host = self.clone();
        self.app.listen("remote-window-state", move |ev| {
            if let Ok(w) = serde_json::from_str::<WindowState>(ev.payload()) {
                *host.window.lock().unwrap_or_else(|p| p.into_inner()) = w;
            }
        });
        // An aside's answer as it streams (item 246, wave 2): every one,
        // the Mac's own included — the phone keeps the `seq`s it asked.
        let host = self.clone();
        self.app.listen("aside-delta", move |ev| {
            if let Some(payload) = aside_delta_event(ev.payload()) {
                let _ = host.tx.send(Event {
                    name: "aside-event".to_string(),
                    payload,
                });
            }
        });
    }

    fn state_of(&self) -> State<'_, AppState> {
        self.app.state::<AppState>()
    }

    /// The window's answer to a `remote-send` (from `remote_sent`).
    fn answer(&self, id: u64, outcome: Result<Handed, String>) {
        let tx = self
            .replies
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);
        if let Some(tx) = tx {
            let _ = tx.send(outcome);
        }
    }

    /// The window asks, just before it starts a turn for call `id`,
    /// whether the phone is still waiting (backlog 132 (d)). Yes while the
    /// call is pending — and from then on its wait runs on; no once the
    /// wait has run out, and the window then starts nothing (the phone was
    /// told it failed and will send again).
    fn claim(&self, id: u64) -> bool {
        claim_in(&self.replies, &self.claimed, id) || claim_in(&self.calls, &self.claimed, id)
    }

    /// Forget any claim on `id` (its wait is over).
    fn forget_claim(&self, id: u64) {
        self.claimed
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);
    }

    /// The window's answer to any other call (from `remote_done`).
    fn finish(&self, id: u64, outcome: Result<serde_json::Value, String>) {
        let tx = self
            .calls
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);
        if let Some(tx) = tx {
            let _ = tx.send(outcome);
        }
    }
}

/// The window claims call `id` (backlog 132 (d)): yes, and recorded,
/// only while `id` is still in `pending` — checked and recorded under
/// `pending`'s lock, the same lock [`give_up_unless_claimed`] removes it
/// under, so a claim lands wholly before the phone is let go (its wait
/// runs on) or wholly after (refused; the window starts nothing).
/// Lock order: the pending map, then `claimed`.
fn claim_in<V>(pending: &Mutex<HashMap<u64, V>>, claimed: &Mutex<HashSet<u64>>, id: u64) -> bool {
    let pending = pending.lock().unwrap_or_else(|p| p.into_inner());
    if !pending.contains_key(&id) {
        return false;
    }
    claimed.lock().unwrap_or_else(|p| p.into_inner()).insert(id);
    true
}

/// At call `id`'s deadline: `true` when the window claimed it (the wait
/// runs on; the claim is forgotten), else the call is removed from
/// `pending` — one step under `pending`'s lock (see [`claim_in`]).
fn give_up_unless_claimed<V>(
    pending: &Mutex<HashMap<u64, V>>,
    claimed: &Mutex<HashSet<u64>>,
    id: u64,
) -> bool {
    let mut pending = pending.lock().unwrap_or_else(|p| p.into_inner());
    let was = claimed
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&id);
    if !was {
        pending.remove(&id);
    }
    was
}

/// How a wait for the window ended.
#[derive(Debug)]
enum Waited<T> {
    /// The window answered (or dropped the call).
    Answer(Result<T, tokio::sync::oneshot::error::RecvError>),
    /// No answer by the deadline and no claim: given up, and a later
    /// claim is refused, so nothing starts.
    Abandoned,
    /// Claimed — the window was starting it — but still no answer after
    /// the grace. It started: never "did not answer" (132 (d), review B1
    /// finding 2), so the phone does not send it again.
    Late,
}

/// Wait `wait` for the window's answer on `rx`; past it, wait `grace`
/// more only if `keep()` says the window claimed the call (it was
/// starting the turn — backlog 132 (d)); `keep()` gives the call up
/// otherwise.
async fn await_answer<T>(
    mut rx: tokio::sync::oneshot::Receiver<T>,
    wait: Duration,
    grace: Duration,
    keep: impl FnOnce() -> bool,
) -> Waited<T> {
    if let Ok(got) = tokio::time::timeout(wait, &mut rx).await {
        return Waited::Answer(got);
    }
    if !keep() {
        return Waited::Abandoned;
    }
    match tokio::time::timeout(grace, rx).await {
        Ok(got) => Waited::Answer(got),
        Err(_) => Waited::Late,
    }
}

fn lowercase<T: Serialize>(v: T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

impl DesktopHost {
    /// Where a project's chats live: the one named by the phone's drawer
    /// (item 246), or the open project's when `None`.
    async fn dir_of(&self, project: Option<&str>) -> Result<std::path::PathBuf, String> {
        let state = self.state_of();
        let Some(id) = project else {
            return Ok(state.log_dir().await);
        };
        let found = state
            .workspaces
            .lock()
            .await
            .registry
            .projects()
            .into_iter()
            .find(|p| p.id == id);
        found
            .map(|p| p.session_dir())
            .ok_or_else(|| format!("no project {id}"))
    }

    /// Item 1120: a Codex chat runs on the Mac only in this build, so the
    /// phone's send to one is refused in one line — and so is a new chat
    /// while the Mac's rail is on Codex (`new`, or no chat named while New
    /// chat is on the Mac's screen). The window is not asked.
    async fn refuse_codex(&self, chat: Option<&str>, new: bool) -> Result<(), String> {
        let state = self.state_of();
        let named = if new {
            None
        } else {
            chat.map(str::to_string).or_else(|| state.chats.focus())
        };
        let on_codex = match named {
            None => None,
            Some(id) => Some(self.chat_on_codex(&id).await),
        };
        if codex_refuses(on_codex, crate::commands::codex::live(&state)) {
            return Err(nightloom_service::codex::PHONE_REFUSAL.into());
        }
        Ok(())
    }

    /// Whether `chat`'s log says it runs on Codex: the held chat when it
    /// is one, else its log read from the open project's folder, then the
    /// other projects'. A chat found nowhere is not one (the window's send
    /// then says what is wrong with it).
    async fn chat_on_codex(&self, chat: &str) -> bool {
        let state = self.state_of();
        if let Some(target) = state.chats.target_at(chat) {
            if crate::commands::codex::is_codex_target(&state, &target) {
                return true;
            }
            // Item 1120 review: a held chat read under its lock is the
            // answer — a Claude chat's log is not loaded again from disk on
            // every phone send.
            if let Ok(open) = target.try_lock()
                && let Some(session) = open.as_ref()
            {
                return nightloom_service::codex::is_codex_chat(session);
            }
        }
        let mut dirs = vec![state.log_dir().await];
        dirs.extend(
            state
                .workspaces
                .lock()
                .await
                .registry
                .projects()
                .into_iter()
                .map(|p| p.session_dir()),
        );
        let chat = chat.to_string();
        crate::blocking(move || -> Result<bool, String> { Ok(log_on_codex(&dirs, &chat)) })
            .await
            .unwrap_or(false)
    }

    /// Emit a `remote-send` carrying `payload` plus an id and wait up to
    /// `wait` for the window's answer (backlog 132).
    async fn hand(&self, mut payload: serde_json::Value, wait: Duration) -> Result<Handed, String> {
        let id = self.next_send.fetch_add(1, Ordering::Relaxed);
        payload["id"] = serde_json::json!(id);
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.replies
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id, tx);
        if let Err(e) = self.app.emit("remote-send", payload) {
            self.answer(id, Err(String::new()));
            return Err(format!(
                "the desktop window could not take the message: {e}"
            ));
        }
        let outcome = await_answer(rx, wait, CLAIMED_GRACE, || {
            give_up_unless_claimed(&self.replies, &self.claimed, id)
        })
        .await;
        self.forget_claim(id);
        match outcome {
            Waited::Answer(Ok(outcome)) => outcome,
            Waited::Answer(Err(_)) => Err("the desktop window dropped the message".into()),
            // Removed under the map's lock: a claim after this is refused.
            Waited::Abandoned => {
                Err("the desktop window did not answer — is Nightloom's window open?".into())
            }
            // The window claimed it — the turn is starting on the Mac. Said
            // as sent, so the phone neither keeps the text to send again
            // nor sends a held copy: its events arrive on the stream.
            Waited::Late => {
                self.replies
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&id);
                Ok(Handed::Sent)
            }
        }
    }

    /// Emit `event` carrying `body` (an object) plus an id and wait up to
    /// `wait` for the window's `remote_done` (item 246, wave 1) — `hand`'s
    /// general form: the answer is any JSON, or the window's sentence.
    async fn call(
        &self,
        event: &str,
        mut body: serde_json::Value,
        wait: Duration,
    ) -> Result<serde_json::Value, String> {
        let id = self.next_send.fetch_add(1, Ordering::Relaxed);
        body["id"] = serde_json::json!(id);
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.calls
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id, tx);
        if let Err(e) = self.app.emit(event, body) {
            self.finish(id, Err(String::new()));
            return Err(format!("the desktop window could not take it: {e}"));
        }
        let outcome = await_answer(rx, wait, CLAIMED_GRACE, || {
            give_up_unless_claimed(&self.calls, &self.claimed, id)
        })
        .await;
        self.forget_claim(id);
        match outcome {
            Waited::Answer(Ok(outcome)) => outcome,
            Waited::Answer(Err(_)) => Err("the desktop window dropped it".into()),
            Waited::Abandoned => Err(
                "the desktop window did not answer in time — is Nightloom's window open?".into(),
            ),
            Waited::Late => {
                self.calls
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&id);
                Err(STARTED_LATE.into())
            }
        }
    }

    /// The project `chat` lives in, when that is not the open one — so the
    /// window can switch to it before acting (blocker 665's default: the
    /// Mac's window follows the phone). `None` when the chat is in the
    /// open project, or found nowhere (the window's open then says so).
    async fn project_of(&self, chat: &str) -> Option<String> {
        let state = self.state_of();
        let (active, projects) = {
            let ws = state.workspaces.lock().await;
            (
                ws.active.as_ref().map(|p| p.id.clone()),
                ws.registry.projects(),
            )
        };
        let open_dir = state.log_dir().await;
        let chat = chat.to_string();
        crate::blocking(move || -> Result<Option<String>, String> {
            if store::find_by_prefix(&open_dir, &chat).is_ok() {
                return Ok(None);
            }
            Ok(projects
                .into_iter()
                .filter(|p| active.as_deref() != Some(p.id.as_str()))
                .find(|p| store::find_by_prefix(&p.session_dir(), &chat).is_ok())
                .map(|p| p.id))
        })
        .await
        .ok()
        .flatten()
    }

    /// A window call addressed to one chat: `chat` and its project (when
    /// not the open one) go with `body`.
    async fn call_chat(
        &self,
        event: &str,
        chat: &str,
        mut body: serde_json::Value,
        wait: Duration,
    ) -> Result<serde_json::Value, String> {
        body["chat"] = serde_json::json!(chat);
        body["project"] = serde_json::json!(self.project_of(chat).await);
        self.call(event, body, wait).await
    }
}

#[async_trait::async_trait]
impl Host for DesktopHost {
    async fn state(&self) -> RemoteState {
        let state = self.state_of();
        let project = state.active().await.map(|p| p.name);
        // A turn holds its chat's lock for its length (since backlog 159
        // A1, each chat has its own); `running` asks which without waiting.
        // ~~Busy meant the one open chat was locked, and the chat named was
        // the last one seen open~~ — now busy is any chat running, and the
        // chat named is the running one while a turn runs (he may have
        // opened another in the window meanwhile), else the open one.
        let running = state.chats.running();
        let (busy, active_chat) = match running.first() {
            None => {
                let id = state.chats.focus();
                *self.last_chat.lock().unwrap_or_else(|p| p.into_inner()) = id.clone();
                (false, id)
            }
            Some(id) => (true, Some(id.clone())),
        };
        // Held by a turn reads as connected: a turn cannot run without one.
        // ~~`state.agent.try_lock()`~~ — one agent per chat since backlog
        // 159 A2; the engine is live when a connection is, or a turn runs.
        let agent = state.agents.connected() || !state.agents.running().is_empty();
        let chat = state.chat.try_lock().map(|g| g.is_some()).unwrap_or(true);
        // The rail on Codex (item 1120) says so: the phone's header names
        // it, and its send is refused in one line (`refuse_codex`).
        let codex = crate::commands::codex::live(&state);
        let engine = if codex {
            Some(crate::commands::codex::ENGINE.to_string())
        } else if agent {
            Some(crate::AGENT.to_string())
        } else if chat {
            Some("provider".to_string())
        } else {
            None
        };
        // The prompts still waiting: the Ask gate's (the Claude Code
        // engine) or the window approver's (the API engine). Anything
        // answered or abandoned is dropped here rather than kept forever.
        let pending = {
            let mut seen = self.seen.lock().unwrap_or_else(|p| p.into_inner());
            let gate = state.gate.pending.lock().unwrap_or_else(|p| p.into_inner());
            seen.retain(|id, _| state.ask.has(id) || gate.contains_key(id));
            seen.values().cloned().collect()
        };
        RemoteState {
            project,
            active_chat,
            busy,
            connected: agent || chat || codex,
            engine,
            pending,
            voice: None,
        }
    }

    async fn chats(&self, project: Option<&str>) -> Result<Vec<ChatRow>, String> {
        let dir = self.dir_of(project).await?;
        let rows = crate::blocking(move || store::list(&dir)).await?;
        Ok(rows
            .into_iter()
            .map(|s| ChatRow {
                label: s.label(80),
                id: s.id,
                modified: s.modified,
                user_turns: s.user_turns,
                kind: lowercase(s.kind),
                mode: lowercase(s.mode),
                last_message: s.last_message,
                active: Some(s.active),
                started_by: None,
            })
            .collect())
    }

    async fn transcript(
        &self,
        project: Option<&str>,
        id: &str,
    ) -> Result<Vec<SessionEvent>, String> {
        let dir = self.dir_of(project).await?;
        let id = id.to_string();
        crate::blocking(move || -> Result<Vec<SessionEvent>, String> {
            let path = store::find_by_prefix(&dir, &id).map_err(|e| e.to_string())?;
            let session = nightloom_core::Session::load(path).map_err(|e| e.to_string())?;
            Ok(session.events().to_vec())
        })
        .await
    }

    async fn projects(&self) -> Result<Vec<ProjectRow>, String> {
        let state = self.state_of();
        let ws = state.workspaces.lock().await;
        let open = ws.active.as_ref().map(|p| p.id.clone());
        Ok(ws
            .registry
            .projects()
            .into_iter()
            .map(|p| ProjectRow {
                active: open.as_deref() == Some(p.id.as_str()),
                home: p.source.as_deref() == Some(nightloom_service::home::SOURCE),
                id: p.id,
                name: p.name,
            })
            .collect())
    }

    async fn send(&self, chat: Option<&str>, text: &str) -> Result<Handed, String> {
        self.refuse_codex(chat, false).await?;
        self.hand(serde_json::json!({ "chat": chat, "text": text }), SEND_WAIT)
            .await
    }

    async fn new_chat(&self, project: Option<&str>, text: &str) -> Result<Handed, String> {
        self.refuse_codex(None, true).await?;
        self.hand(
            serde_json::json!({ "chat": null, "text": text, "new": true, "project": project }),
            NEW_CHAT_WAIT,
        )
        .await
    }

    async fn rename(&self, chat: &str, title: &str) -> Result<(), String> {
        // The desktop's own command (the id is the list's full one); a
        // chat whose turn is running is refused with its sentence.
        crate::rename_session(self.state_of(), chat.to_string(), title.to_string(), None).await?;
        // The window's list re-reads so the sidebar shows the new name.
        let _ = self.app.emit("remote-renamed", chat);
        Ok(())
    }

    /// Open in the window and say whether it opened (backlog 132 (a)):
    /// the window runs `ensureChat` (blocker 665's rule — refused while a
    /// turn runs in the chat on its screen) and answers, so "Opened on the
    /// Mac" is shown only when it did.
    async fn open(&self, chat: &str) -> Result<(), String> {
        if chat.trim().is_empty() {
            return Err("no chat named".into());
        }
        self.call_chat("remote-open", chat, serde_json::json!({}), ACT_WAIT)
            .await
            .map(|_| ())
    }

    async fn approve(&self, req: ApproveRequest) -> Result<(), String> {
        self.app
            .emit("remote-approve", req)
            .map_err(|e| format!("the desktop window could not take the answer: {e}"))
    }

    async fn cancel(&self, chat: Option<&str>) -> Result<(), String> {
        // The chat the phone shows (backlog 159, A3); `null` is the chat
        // on the Mac's screen, as before.
        self.app
            .emit("remote-cancel", serde_json::json!({ "chat": chat }))
            .map_err(|e| format!("the desktop window could not take the stop: {e}"))
    }

    fn events(&self) -> broadcast::Receiver<Event> {
        self.tx.subscribe()
    }

    /// Through the window's send, as a typed phone message goes, marked
    /// `spoken`: the window passes it to `send_agent`/`send`.
    async fn send_spoken(&self, chat: Option<&str>, text: &str) -> Result<Handed, String> {
        DesktopHost::send_to(
            self,
            chat,
            serde_json::json!({ "text": text, "spoken": true }),
        )
        .await
    }

    /// The engine over `~/.nightloom/voice/`, found on the first ask and
    /// kept with its idle reaper; looked for again while it is absent, so
    /// running the setup script needs no relaunch. Finding it starts no
    /// program — the socket's `hello` does (`Engine::warm`).
    fn push(&self) -> Option<Arc<nightloom_service::push::Push>> {
        self.push.clone()
    }

    /// Item 743: `<the chat's log folder>/ask/<log stem>`, as `send_agent`
    /// names it — found by the chat's id in the project the phone names.
    async fn ask_dir(
        &self,
        project: Option<&str>,
        chat: &str,
    ) -> Result<std::path::PathBuf, String> {
        // The project the phone names, then the open one, then no project:
        // the phone's id for "no project" is not one this host knows.
        let state = self.state_of();
        let mut dirs = Vec::new();
        if let Ok(dir) = self.dir_of(project).await {
            dirs.push(dir);
        }
        dirs.push(state.log_dir().await);
        dirs.push(state.default_log_dir.clone());
        let id = chat.to_string();
        crate::blocking(move || -> Result<std::path::PathBuf, String> {
            let path = dirs
                .iter()
                .find_map(|dir| store::find_by_prefix(dir, &id).ok())
                .ok_or_else(|| format!("no chat {id}"))?;
            nightloom_service::approval_rules::ask_dir_of_log(&path)
        })
        .await
    }

    fn jobs(&self) -> Option<Arc<nightloom_service::jobs::Jobs>> {
        self.jobs.clone()
    }

    /// Item 808: the Mac's four stores as Settings → Home shows them.
    async fn home_sources(&self) -> Vec<nightloom_service::home::sources::Row> {
        crate::mac_sources::rows().await.unwrap_or_default()
    }

    /// Item 808: the phone asked — Settings → Home opens at the row; the
    /// macOS dialog waits for his press on the Mac.
    async fn home_source_ask(
        &self,
        source: nightloom_service::home::sources::Source,
    ) -> Result<String, String> {
        crate::mac_sources::ask_from_phone(&self.app, source)
    }

    /// He touched the Mac within [`AT_THE_MAC`] (item 780): a job's push
    /// is held, as the turn-end ones are, and the chat's card shows it.
    fn at_the_mac(&self) -> bool {
        crate::wake::idle_seconds().is_some_and(|s| s < AT_THE_MAC.as_secs_f64())
    }

    /// Item 781: a job the away server keeps a copy of runs here only once
    /// the server's lease says the Mac has it (the server may have run it
    /// while the Mac slept); a failed ask waits a short window, then runs it
    /// (the Mac goes first; item 803).
    async fn job_claim(
        &self,
        job: &nightloom_service::jobs::Job,
        due: chrono::DateTime<chrono::Utc>,
        now: chrono::DateTime<chrono::Utc>,
    ) -> nightloom_service::sync::lease::Claim {
        // Item 1050: a run started in a dark wake (Nov 27, 29, 30) froze
        // when the Mac slept again; wait for a full wake, or the away
        // server's copy once the Mac has been quiet.
        if nightloom_service::jobs::wake::mac_in_dark_wake() {
            return nightloom_service::sync::lease::Claim::Wait;
        }
        let Some(config) = nightloom_service::project::config_dir() else {
            return nightloom_service::sync::lease::Claim::Granted;
        };
        let projects = {
            let state = self.state_of();
            let ws = state.workspaces.lock().await;
            ws.registry.projects()
        };
        match nightloom_service::sync::lease::MacAway::load(&config, &projects) {
            Some(away) => away.claim(job, due, now).await,
            None => nightloom_service::sync::lease::Claim::Granted,
        }
    }

    /// The job's chat and the agent its run will use (item 746, `jobs.rs`).
    async fn job_prepare(&self, prep: nightloom_service::jobs::Prep) -> Result<String, String> {
        crate::jobs::prepare(&self.state_of(), prep).await
    }

    /// Item 767: a message from outside, for a chat in any project.
    async fn outside_prepare(&self, prep: nightloom_service::jobs::Prep) -> Result<String, String> {
        crate::jobs::prepare_outside(&self.state_of(), prep).await
    }

    /// The run: the window's off-screen send into the job's chat
    /// (`remote-job`), so the chat on his screen stays where it is — not
    /// `remote-send`, which opens the chat it names.
    async fn job_send(
        &self,
        project: Option<&str>,
        chat: &str,
        text: &str,
    ) -> Result<Handed, String> {
        let body = serde_json::json!({ "chat": chat, "project": project, "text": text });
        match self.call("remote-job", body, JOB_WAIT).await {
            // Claimed and answered late: the turn is starting.
            Ok(_) => Ok(Handed::Sent),
            Err(e) if e == STARTED_LATE => Ok(Handed::Sent),
            Err(e) => Err(e),
        }
    }

    /// Item 993f: the Mac runs a card's actions for the phone's sheet.
    fn ref_acts(&self) -> bool {
        true
    }

    /// Item 993g: the phones he allowed to send, in the Keychain.
    fn phone_keys(&self) -> Option<Arc<nightloom_service::phone_keys::Keys>> {
        Some(phone_keys())
    }

    /// Item 993g: a phone asked to be allowed. The window is told to show
    /// the ask (Settings → Phone) and a notification says so. **The code is
    /// never shown on the Mac** (review 2026-11-27, finding 1): only the
    /// phone shows it, and he types it beside Allow. Nothing is allowed
    /// here: that is `phone_key_allow`, his typed code and click.
    fn phone_key_asked(&self, ask: &nightloom_service::phone_keys::Asked) {
        let _ = self.app.emit(PHONE_KEY_ASKED, &ask.id);
        use tauri_plugin_notification::NotificationExt;
        let title = "A phone asks to send from Nightloom";
        let body = format!(
            "{} asks. Settings → Phone is open at it: type the code your phone shows to allow it. If you did not just ask on your phone, press Don't allow.",
            ask.name
        );
        nightloom_service::toast_log::log(&body, None, "banner", Some(title));
        let _ = self
            .app
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show();
    }

    /// Item 993f: one action from the phone's sheet, after the listener
    /// redeemed his tap for exactly it (`ref_gate`). The window is asked
    /// only for the rail's agent binary and safe mode (`remote-ref-agent`);
    /// nothing runs there. A window that does not answer: nothing runs.
    async fn ref_act(
        &self,
        item: nightloom_service::ref_action::Item,
        act: nightloom_service::ref_action::Act,
    ) -> Result<nightloom_service::ref_action::Receipt, String> {
        let (binary, safe_mode) = self.ref_agent().await?;
        let power = self.app.state::<power::Holder>();
        crate::ref_action::run_act(&power, item, act, binary, Some(safe_mode)).await
    }

    /// Item 993f: an email's own headers for the phone's sheet.
    async fn ref_read(
        &self,
        item: nightloom_service::ref_action::Item,
    ) -> Result<nightloom_service::ref_action::Heads, String> {
        let (binary, safe_mode) = self.ref_agent().await?;
        let power = self.app.state::<power::Holder>();
        crate::ref_action::read_heads(&power, item, binary, Some(safe_mode)).await
    }

    /// Item 801: the phone's Brief, run by the window (`remote-brief`), which
    /// knows the agent binary and safe mode it runs every turn with.
    async fn brief(&self, text: &str) -> Result<String, String> {
        let v = self
            .call(
                "remote-brief",
                serde_json::json!({ "text": text }),
                BRIEF_WAIT,
            )
            .await?;
        v.as_str()
            .map(str::to_string)
            .ok_or_else(|| "the window answered the Brief with no words".to_string())
    }

    fn voice(&self) -> Option<Arc<nightloom_service::voice::Engine>> {
        let mut slot = self.voice.lock().unwrap_or_else(|p| p.into_inner());
        if slot.is_none() {
            let engine = nightloom_service::voice::Engine::find()?;
            // The listener's routes run on the runtime, where the reaper's
            // task is spawned.
            if tokio::runtime::Handle::try_current().is_ok() {
                engine.spawn_idle_reaper(VOICE_IDLE);
            }
            *slot = Some(engine);
        }
        slot.clone()
    }

    /// A file of the page from the bundle (or, under `tauri dev`, from
    /// `dist/` on disk — the resolver does that itself). The bundle's
    /// resolver answers `index.html` for any path it does not have, so a
    /// path is checked against the bundle's own listing first: the
    /// listener's "nothing outside the page's roots" holds only if a miss
    /// is a miss.
    fn asset(&self, path: &str) -> Option<Asset> {
        let resolver = self.app.asset_resolver();
        let mut bundled = resolver.iter().peekable();
        if bundled.peek().is_some() && !bundled.any(|(k, _)| k.trim_start_matches('/') == path) {
            return None;
        }
        resolver.get(format!("/{path}")).map(|a| Asset {
            bytes: a.bytes,
            mime: a.mime_type,
        })
    }

    // ---- item 246 wave 1: 1A's trait methods, forwarded to 1B's
    // inherent ones below (`DesktopHost::x(self, …)` names the inherent
    // method; inherent wins over the trait's). JSON both ways: the window
    // speaks JSON, 1A's types are the wire's.

    fn features(&self) -> Vec<String> {
        DesktopHost::features(self)
    }

    async fn send_with(
        &self,
        chat: Option<&str>,
        req: nightloom_service::remote::SendRequest,
    ) -> Result<Handed, String> {
        if req.is_plain() && !req.spoken {
            return self.send(chat, &req.text).await;
        }
        DesktopHost::send_to(self, chat, to_json(&req)?).await
    }

    async fn act(&self, chat: &str, action: api::ChatAction) -> Result<api::ActReply, String> {
        from_json(DesktopHost::act(self, chat, to_json(&action)?).await?)
    }

    async fn context(&self, chat: &str) -> Result<api::ContextReply, String> {
        from_json(DesktopHost::context(self, chat).await?)
    }

    /// Item 820: the Mac's own reply-strip read (`reply_media_in`); past
    /// the reply's size limit a refusal that names the size.
    async fn reply_media(&self, chat: &str, path: &str) -> Result<(String, Vec<u8>), String> {
        use base64::Engine as _;
        let state = self.state_of();
        let m = crate::commands::system::reply_media_in(&state, path, Some(chat)).await?;
        let Some(data) = m.data else {
            return Err(format!(
                "{} is {} MB — too large to show in a reply",
                m.path,
                m.size / (1024 * 1024)
            ));
        };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|e| e.to_string())?;
        Ok((m.media_type, bytes))
    }

    async fn edit_context(
        &self,
        chat: &str,
        targets: Vec<usize>,
        remove: bool,
    ) -> Result<nightloom_core::context::WireView, String> {
        from_json(DesktopHost::edit_context(self, chat, targets, remove).await?)
    }

    async fn layers(
        &self,
        chat: &str,
        change: api::LayerChange,
    ) -> Result<api::ContextReply, String> {
        from_json(DesktopHost::layers(self, chat, to_json(&change)?).await?)
    }

    async fn rail(&self) -> Result<api::Rail, String> {
        from_json(DesktopHost::rail(self).await?)
    }

    async fn set_rail(&self, patch: api::RailPatch) -> Result<api::Rail, String> {
        from_json(DesktopHost::set_rail(self, to_json(&patch)?).await?)
    }

    async fn running(&self) -> Result<api::Running, String> {
        from_json(DesktopHost::running(self).await?)
    }

    async fn aside(&self, chat: &str, req: api::AsideRequest) -> Result<api::AsideStarted, String> {
        from_json(DesktopHost::aside(self, chat, to_json(&req)?).await?)
    }

    async fn aside_cancel(&self, chat: &str, seq: u64) -> Result<(), String> {
        DesktopHost::aside_cancel(self, chat, seq).await
    }

    async fn asides(&self, chat: &str) -> Result<Vec<serde_json::Value>, String> {
        from_json(DesktopHost::asides(self, chat).await?)
    }

    async fn usage(&self) -> Result<api::UsageReply, String> {
        from_json(DesktopHost::usage(self).await?)
    }

    /// Item 951: Home's guard reads through the shared `/usage` refresh.
    async fn usage_fresh(
        &self,
        max_age: std::time::Duration,
    ) -> Result<nightloom_service::plan_usage::PlanUsage, String> {
        // Max age: the caller's (954) — Home's guard asks for 2 minutes.
        crate::blocking(move || {
            Ok::<_, String>(nightloom_service::plan_usage::current(
                nightloom_service::plan_usage::MaxAge::Within(max_age),
            ))
        })
        .await
    }

    /// Wave O: the cache chip's rates, the Mac's own `cache_rates` read.
    async fn cache_rates(
        &self,
        model: &str,
    ) -> Result<Option<nightloom_service::usage::CacheRates>, String> {
        let state = self.app.state::<crate::AppState>();
        crate::commands::usage::cache_rates_for(&state, model.to_string()).await
    }

    async fn search(
        &self,
        q: &str,
        scope: api::SearchScope,
    ) -> Result<store::search::SearchResult, String> {
        let scope = match scope {
            api::SearchScope::This => crate::SearchScope::This,
            api::SearchScope::All => crate::SearchScope::All,
            api::SearchScope::Notes => crate::SearchScope::Notes,
        };
        crate::search_everywhere(self.state_of(), q.to_string(), scope).await
    }

    async fn project_new(&self, req: api::NewProjectRequest) -> Result<ProjectRow, String> {
        let made = DesktopHost::project_new(self, &req.name, req.instructions.as_deref()).await?;
        self.row_of(&made).await
    }

    async fn project_open(&self, id: &str) -> Result<ProjectRow, String> {
        let opened = DesktopHost::project_open(self, id).await?;
        self.row_of(&opened).await
    }

    async fn project_rename(&self, id: &str, name: &str) -> Result<ProjectRow, String> {
        let renamed = DesktopHost::project_rename(self, id, name).await?;
        self.row_of(&renamed).await
    }

    async fn project_forget(&self, id: &str) -> Result<(), String> {
        DesktopHost::project_forget(self, id).await.map(|_| ())
    }

    async fn notes_list(
        &self,
        project: Option<&str>,
        scope: &str,
    ) -> Result<Vec<nightloom_service::Note>, String> {
        let scope = serde_json::from_value(serde_json::json!(scope))
            .map_err(|_| format!("no note scope {scope}"))?;
        crate::list_notes(self.state_of(), Some(scope), project.map(String::from)).await
    }

    async fn note_read(
        &self,
        project: Option<&str>,
        scope: &str,
        name: &str,
    ) -> Result<String, String> {
        DesktopHost::note_read(self, project, scope, name).await
    }

    async fn note_write(
        &self,
        project: Option<&str>,
        scope: &str,
        name: &str,
        text: &str,
    ) -> Result<(), String> {
        DesktopHost::note_write(self, project, scope, name, text)
            .await
            .map(|_| ())
    }

    async fn note_delete(
        &self,
        project: Option<&str>,
        scope: &str,
        name: &str,
    ) -> Result<(), String> {
        DesktopHost::note_delete(self, project, scope, name).await
    }

    // ---- wave 5 (wave 3 B1) ----

    /// Every registered project whose folder detects as a Nightshift
    /// root, by its project id — what the Mac's Nightshift list shows.
    async fn nightshift_roots(&self) -> Vec<NightshiftProject> {
        if let Some((at, list)) = self
            .nightshift
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            && at.elapsed() < NIGHTSHIFT_FRESH
        {
            return list.clone();
        }
        let projects = self.state_of().workspaces.lock().await.registry.projects();
        let list = crate::blocking(move || {
            Ok::<_, String>(
                projects
                    .into_iter()
                    .filter_map(|p| {
                        let root = p
                            .workspace
                            .as_deref()
                            .and_then(nightloom_service::nightshift::detect)?;
                        Some(NightshiftProject {
                            id: p.id,
                            name: p.name,
                            root,
                        })
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .await
        .unwrap_or_default();
        *self.nightshift.lock().unwrap_or_else(|p| p.into_inner()) =
            Some((std::time::Instant::now(), list.clone()));
        list
    }

    async fn palette(&self) -> Option<String> {
        self.window
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .palette
            .clone()
    }

    async fn look(&self) -> Option<String> {
        self.window
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .look
            .clone()
    }

    async fn limit_pause(&self) -> Option<api::LimitPause> {
        self.window
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .limit_pause
            .clone()
    }

    /// The Mac's Dream button, from the phone: the window starts
    /// `runDream` with the rail's settings and answers once it has begun.
    async fn dream(&self) -> Result<(), String> {
        self.call(
            "remote-pass",
            serde_json::json!({ "kind": "dream" }),
            READ_WAIT,
        )
        .await
        .map(|_| ())
    }

    async fn capture(&self) -> Result<(), String> {
        self.call(
            "remote-pass",
            serde_json::json!({ "kind": "capture" }),
            READ_WAIT,
        )
        .await
        .map(|_| ())
    }
}

/// How long a chat action may take in the window: the chat opened (in
/// another project, its lists read) and the command run — on Claude Code
/// a copy of the CLI's file.
const ACT_WAIT: Duration = Duration::from_secs(20);

/// A compaction is a model call; the phone waits for the summary.
const COMPACT_WAIT: Duration = Duration::from_secs(420);

/// A read the window answers from its own state.
const READ_WAIT: Duration = Duration::from_secs(5);

/// The rail's change reconnects the engine before it answers.
const RAIL_WAIT: Duration = Duration::from_secs(30);

/// What this host serves of §4 (item 246 design), for `/api/state`'s
/// `features`: the phone greys out what a host lacks. (`nightshift` the
/// listener adds itself, while a project has it.)
pub const FEATURES: [&str; 28] = [
    "act",
    "context",
    "layers",
    "rail",
    "running",
    "usage",
    "search",
    "projects",
    "notes",
    // Item 300 B1: the notes routes take `?project=`.
    "notes_project",
    "send_project",
    "images",
    "documents",
    "council",
    "spoken",
    // Wave 2 (2A): `POST /api/chats/{id}/aside`, `GET …/asides`.
    "aside",
    // Wave 5 (wave 3 B1): the Dream and Capture buttons, and the act ops
    // by name (the away server lacks some of them).
    "dream",
    "capture",
    "compact",
    "checkpoint",
    "budget",
    "resume_limit",
    // Item 743: `/api/rules`, and `decision: "later"` on `/api/approve`.
    "rules",
    "later",
    // Wave O: `GET /api/cache-rates`, the cache chip's price.
    "cache_rates",
    // Item 805: `POST /api/feedback`, the phone's feedback sheet.
    "feedback",
    // Item 815: `POST /api/feedback` takes `images`.
    "feedback_images",
    // Item 820: `POST /api/chats/{id}/media`, pictures under a reply.
    "reply_media",
];

/// The phone's note deletes go here, never gone (the never-lose-work
/// rule; blocker 685): `~/.nightloom/trash/notes/<when>/<scope>/<name>`.
fn note_trash(scope: &str, name: &str) -> Option<std::path::PathBuf> {
    let home = std::env::var("HOME").ok().filter(|h| !h.is_empty())?;
    let when = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
    Some(
        std::path::PathBuf::from(home)
            .join(nightloom_service::project::DOT_DIR)
            .join("trash")
            .join("notes")
            .join(when)
            .join(scope)
            .join(name.trim().trim_start_matches('/')),
    )
}

fn to_json<T: Serialize>(t: &T) -> Result<serde_json::Value, String> {
    serde_json::to_value(t).map_err(|e| e.to_string())
}

fn from_json<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("the window's answer did not read: {e}"))
}

impl DesktopHost {
    /// The rail's agent binary and safe mode, as the window holds them
    /// (item 993f): the only thing the window is asked for a phone's card
    /// action. Safe mode unknown is no answer, so nothing runs.
    async fn ref_agent(&self) -> Result<(Option<String>, bool), String> {
        let v = self
            .call("remote-ref-agent", serde_json::json!({}), REF_AGENT_WAIT)
            .await?;
        let safe = v
            .get("safeMode")
            .and_then(serde_json::Value::as_bool)
            .ok_or("the window did not say whether safe mode is on, so nothing was sent")?;
        let binary = v
            .get("binary")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        Ok((binary, safe))
    }

    /// A project as the phone lists it, from the window's answer (the
    /// desktop's `ProjectInfo`: its `id`), with `active` read fresh.
    async fn row_of(&self, project: &serde_json::Value) -> Result<ProjectRow, String> {
        let id = project
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or("the window did not say which project")?;
        self.projects()
            .await?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| format!("project {id} is not on the list"))
    }
}

/// §4's new `Host` methods, the Mac's way (item 246, wave 1, agent 1B).
///
/// `impl Host for DesktopHost` forwards 1A's typed trait methods here
/// (JSON both ways, `to_json`/`from_json`); search and the notes list are
/// served there directly, since their replies are the service crate's own
/// types.
///
/// Every chat-addressed one runs in the window, like `send`: the window
/// opens the chat when it is not the open one (another project's first),
/// refused with a sentence while a turn runs in the chat on screen
/// (blocker 665's default), runs the same state function the Mac's button
/// runs, and answers through [`remote_done`]. Reads that need no window
/// (usage, search, notes) are served here.
impl DesktopHost {
    pub fn features(&self) -> Vec<String> {
        FEATURES.iter().map(|s| s.to_string()).collect()
    }

    /// One message action (`ChatAction`, tagged by `op`) → `ActReply`
    /// (`{chat, events}`: the chat now showing — a fork's new id — and its
    /// log). `Err` is the window's sentence (the 409).
    pub async fn act(
        &self,
        chat: &str,
        action: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let op = action.get("op").and_then(|o| o.as_str());
        if matches!(op, Some("delete" | "undelete")) {
            self.whole_id(chat).await?;
        }
        let wait = match op {
            Some("compact") => COMPACT_WAIT,
            _ => ACT_WAIT,
        };
        self.call_chat(
            "remote-act",
            chat,
            serde_json::json!({ "action": action }),
            wait,
        )
        .await
    }

    /// A delete or its undo names a whole chat id, never a blank or a
    /// prefix that happens to match one (132's prefix finding; `serve`'s
    /// `locate` since 090b1f1): an empty id is a prefix of every chat.
    async fn whole_id(&self, chat: &str) -> Result<(), String> {
        if !store::is_log_id(chat) {
            return Err("no chat named".into());
        }
        let state = self.state_of();
        let mut dirs = vec![state.log_dir().await];
        dirs.extend(
            state
                .workspaces
                .lock()
                .await
                .registry
                .projects()
                .into_iter()
                .map(|p| p.session_dir()),
        );
        let id = chat.to_string();
        let stem = crate::blocking(move || {
            Ok::<_, String>(dirs.iter().find_map(|d| {
                store::find_by_prefix(d, &id)
                    .ok()
                    .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            }))
        })
        .await?;
        match stem {
            Some(s) if s != chat => {
                Err(format!("name the whole chat id to delete it, not `{chat}`"))
            }
            _ => Ok(()),
        }
    }

    /// `{ view, layers, pending }` of `chat` — the Context page's reads.
    pub async fn context(&self, chat: &str) -> Result<serde_json::Value, String> {
        self.call_chat("remote-context", chat, serde_json::json!({}), ACT_WAIT)
            .await
    }

    /// Remove or restore the content of log events → the new view.
    pub async fn edit_context(
        &self,
        chat: &str,
        targets: Vec<usize>,
        remove: bool,
    ) -> Result<serde_json::Value, String> {
        self.call_chat(
            "remote-edit-context",
            chat,
            serde_json::json!({ "targets": targets, "remove": remove }),
            ACT_WAIT,
        )
        .await
    }

    /// `{off:[kind]}`, `{kind, text|null}` or `{kind, choice}` → the
    /// context as `context` reads it.
    pub async fn layers(
        &self,
        chat: &str,
        change: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.call_chat(
            "remote-layers",
            chat,
            serde_json::json!({ "change": change }),
            RAIL_WAIT,
        )
        .await
    }

    /// The rail as the Mac shows it: engine, model, effort, fallback,
    /// limits, ask, plan, fork mode, council seats (blocker 666: no keys,
    /// no folders).
    pub async fn rail(&self) -> Result<serde_json::Value, String> {
        self.call(
            "remote-rail",
            serde_json::json!({ "patch": null }),
            READ_WAIT,
        )
        .await
    }

    /// Merge `patch` into the rail and reconnect, as a click on the Mac's
    /// rail does → the rail after.
    pub async fn set_rail(&self, patch: serde_json::Value) -> Result<serde_json::Value, String> {
        self.call(
            "remote-rail",
            serde_json::json!({ "patch": patch }),
            RAIL_WAIT,
        )
        .await
    }

    /// An aside on `chat` (item 246, wave 2): `{text, thread?}` →
    /// `{chat, thread, seq}` once the exchange exists. The answer streams
    /// on the relay as `aside-event`s. The window opens the chat first (an
    /// aside forks the open chat).
    pub async fn aside(
        &self,
        chat: &str,
        req: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.call_chat(
            "remote-aside",
            chat,
            serde_json::json!({ "aside": req }),
            ACT_WAIT,
        )
        .await
    }

    /// Stop exchange `seq` of an aside on `chat`, as the card's × does
    /// while it asks; nothing is opened.
    pub async fn aside_cancel(&self, chat: &str, seq: u64) -> Result<(), String> {
        self.call(
            "remote-aside",
            serde_json::json!({ "chat": chat, "aside": { "cancel": seq } }),
            READ_WAIT,
        )
        .await
        .map(|_| ())
    }

    /// `chat`'s aside exchanges, newest last: the closed threads' under
    /// Past, then the open cards' — read from the window without opening
    /// the chat.
    pub async fn asides(&self, chat: &str) -> Result<serde_json::Value, String> {
        self.call(
            "remote-asides",
            serde_json::json!({ "chat": chat }),
            READ_WAIT,
        )
        .await
    }

    /// The chats running now and the open chat's subagents, from the
    /// window's Running tasks.
    pub async fn running(&self) -> Result<serde_json::Value, String> {
        self.call("remote-running", serde_json::json!({}), READ_WAIT)
            .await
    }

    /// `{ plan, ledger, pace }`: the plan window (5 h, week, resets), the
    /// ledger's summary, read off disk, and (item 824) the plan's pace for
    /// the phone's dials — the Mac's own `plan_pace`.
    pub async fn usage(&self) -> Result<serde_json::Value, String> {
        // Max age: on hand (954) — the phone's line and Home's page show
        // the reading's age; a job's "limited" wait and spend read it here
        // too, and Home's guard refreshes on its own (`usage_fresh`).
        let plan = crate::blocking(|| {
            Ok::<_, String>(nightloom_service::plan_usage::current(
                nightloom_service::plan_usage::MaxAge::OnHand,
            ))
        })
        .await?;
        let ledger =
            crate::blocking(|| Ok::<_, String>(nightloom_service::usage::summary())).await?;
        let pace = crate::blocking(|| Ok::<_, String>(nightloom_service::pace::read())).await?;
        Ok(serde_json::json!({ "plan": plan, "ledger": ledger, "pace": pace }))
    }

    /// A new project by name (its folder under the projects folder, as
    /// the Mac's form without a picked folder) → its row.
    pub async fn project_new(
        &self,
        name: &str,
        instructions: Option<&str>,
    ) -> Result<serde_json::Value, String> {
        self.call(
            "remote-project",
            serde_json::json!({ "op": "new", "name": name, "instructions": instructions }),
            ACT_WAIT,
        )
        .await
    }

    /// Open a project in the Mac's window.
    pub async fn project_open(&self, id: &str) -> Result<serde_json::Value, String> {
        self.call(
            "remote-project",
            serde_json::json!({ "op": "open", "pid": id }),
            ACT_WAIT,
        )
        .await
    }

    pub async fn project_rename(&self, id: &str, name: &str) -> Result<serde_json::Value, String> {
        self.call(
            "remote-project",
            serde_json::json!({ "op": "rename", "pid": id, "name": name }),
            ACT_WAIT,
        )
        .await
    }

    /// Forget, never delete: the folder, notes and chats stay on disk.
    pub async fn project_forget(&self, id: &str) -> Result<serde_json::Value, String> {
        self.call(
            "remote-project",
            serde_json::json!({ "op": "forget", "pid": id }),
            ACT_WAIT,
        )
        .await
    }

    /// `project`: the project on the phone's screen (item 300 B1), `None`
    /// for the window's open one.
    pub async fn note_read(
        &self,
        project: Option<&str>,
        scope: &str,
        name: &str,
    ) -> Result<String, String> {
        let scope = serde_json::from_value(serde_json::json!(scope))
            .map_err(|_| format!("no note scope {scope}"))?;
        crate::read_note(
            self.state_of(),
            Some(scope),
            name.to_string(),
            project.map(String::from),
        )
        .await
    }

    /// Write a note (a new one too); the window's lists re-read.
    pub async fn note_write(
        &self,
        project: Option<&str>,
        scope: &str,
        name: &str,
        text: &str,
    ) -> Result<serde_json::Value, String> {
        let parsed = serde_json::from_value(serde_json::json!(scope))
            .map_err(|_| format!("no note scope {scope}"))?;
        let note = crate::save_note(
            self.state_of(),
            Some(parsed),
            name.to_string(),
            text.to_string(),
            project.map(String::from),
        )
        .await?;
        let _ = self.app.emit(
            "remote-notes-changed",
            serde_json::json!({ "scope": scope, "name": name }),
        );
        serde_json::to_value(note).map_err(|e| e.to_string())
    }

    /// Delete a note: its text is copied to the trash folder first
    /// (`note_trash`), and only then is the file removed.
    pub async fn note_delete(
        &self,
        project: Option<&str>,
        scope: &str,
        name: &str,
    ) -> Result<(), String> {
        let text = self.note_read(project, scope, name).await?;
        let trash = note_trash(scope, name)
            .ok_or_else(|| "no home folder to keep the deleted note in".to_string())?;
        crate::blocking(move || -> Result<(), String> {
            if let Some(dir) = trash.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&trash, text).map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| {
            format!("could not keep a copy of the note in the trash, so it was not deleted: {e}")
        })?;
        let parsed = serde_json::from_value(serde_json::json!(scope))
            .map_err(|_| format!("no note scope {scope}"))?;
        crate::delete_note(
            self.state_of(),
            Some(parsed),
            name.to_string(),
            project.map(String::from),
        )
        .await?;
        let _ = self.app.emit(
            "remote-notes-changed",
            serde_json::json!({ "scope": scope, "name": name, "deleted": true }),
        );
        Ok(())
    }

    /// `send` with §4's `SendRequest`: `project` opens that project first,
    /// `images`/`documents`/`council` go with the message as the Mac's
    /// composer sends them; `spoken` marks a message said aloud (wave 3).
    pub async fn send_to(
        &self,
        chat: Option<&str>,
        req: serde_json::Value,
    ) -> Result<Handed, String> {
        let mut payload = req;
        let new = payload.get("new").and_then(|n| n.as_bool()) == Some(true);
        self.refuse_codex(chat, new).await?;
        payload["chat"] = serde_json::json!(chat);
        let wait = if payload.get("project").is_some_and(|p| !p.is_null()) {
            NEW_CHAT_WAIT
        } else {
            SEND_WAIT
        };
        self.hand(payload, wait).await
    }
}

/// Item 1120: whether a phone's send is refused as Codex's. `on_codex` is
/// what the chat's log says, `None` for a chat that does not exist yet —
/// that one would start on whatever the Mac's rail is on.
pub(crate) fn codex_refuses(on_codex: Option<bool>, rail_on_codex: bool) -> bool {
    on_codex.unwrap_or(rail_on_codex)
}

/// Whether the log of `chat` (an id or its prefix), in the first of `dirs`
/// that has it, is a Codex chat's. Reads the log; `false` when it is found
/// nowhere or does not load.
pub(crate) fn log_on_codex(dirs: &[std::path::PathBuf], chat: &str) -> bool {
    dirs.iter()
        .find_map(|dir| store::find_by_prefix(dir, chat).ok())
        .and_then(|path| nightloom_core::Session::load(path).ok())
        .is_some_and(|session| nightloom_service::codex::is_codex_chat(&session))
}

/// The listener's switch and its settings, managed beside `AppState`.
pub struct Remote {
    host: Arc<DesktopHost>,
    server: tokio::sync::Mutex<Option<Server>>,
    port: Mutex<u16>,
    keep_awake: Mutex<bool>,
    /// The switch as he set it (item 588), apart from whether a listener
    /// runs: on while Tailscale is not up yet, so the keeper brings the
    /// listener up the moment it can and the card says "waiting".
    wanted: Mutex<bool>,
    /// The phone link's Mac half as last bound (`https://<name>:<port>`),
    /// kept so the one code still pairs the Mac while Tailscale is off.
    mac_base: Mutex<Option<String>>,
    /// The keep-awake task's stop. The task holds a `power::Holder` guard
    /// across its wait; a guard borrows the holder, so it lives in a task
    /// rather than in this struct.
    awake: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

/// The switch as last set, on disk, so a relaunch brings the listener back
/// (his ask, 2026-09-18: "make sure the phone section is still on" after
/// the update installs — until now the listener lived only in memory and
/// every relaunch left the phone unable to connect, backlog 154's likely
/// cause). `~/.nightloom/remote.json` — or `remote.json` in the home
/// `NIGHTLOOM_HOME` names, so a dev build on a scratch home keeps its own
/// switch and never reads his (nightshift item 447: the 429 run's dev
/// build tried to take his phone listener on 8642).
#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
struct Persisted {
    #[serde(default)]
    on: bool,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    keep_awake: bool,
    /// The file's form: [`PERSISTED_V`] since item 588. Older files are
    /// read as on (below).
    #[serde(default)]
    v: u32,
    /// The Mac half of the phone link as last bound (item 588).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mac_base: Option<String>,
}

/// Item 588 (his words, 2026-11-10: "every time i refersh the phone ability
/// on nightloom is disabled … i want to fully switch to it"): the switch is
/// on by default. A file from before (no `v`) — whose `on: false` was most
/// likely written by the keep-awake box after a failed restore, not by
/// him — is read once as on; from then on his switch is kept as he sets it.
const PERSISTED_V: u32 = 2;

/// The saved switch as this launch reads it, and whether it changed (so
/// the new form is written back once).
fn settle_persisted(raw: Option<Persisted>) -> (Persisted, bool) {
    match raw {
        Some(p) if p.v >= PERSISTED_V => (p, false),
        Some(p) => (
            Persisted {
                on: true,
                v: PERSISTED_V,
                ..p
            },
            true,
        ),
        None => (
            Persisted {
                on: true,
                port: DEFAULT_PORT,
                v: PERSISTED_V,
                ..Persisted::default()
            },
            true,
        ),
    }
}

/// How often the keeper looks for a listener that should be up and is not
/// (item 588): Tailscale coming up after launch, or after a wake.
const KEEPER_EVERY: Duration = Duration::from_secs(30);

fn persisted_path() -> Option<std::path::PathBuf> {
    persisted_path_in(
        std::env::var("NIGHTLOOM_HOME").ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
    )
}

/// `remote.json` under the named home when `NIGHTLOOM_HOME` is set (item
/// 447), else under `~/.nightloom`.
fn persisted_path_in(
    nightloom_home: Option<&str>,
    home: Option<&str>,
) -> Option<std::path::PathBuf> {
    if let Some(named) = nightloom_home.filter(|h| !h.is_empty()) {
        return Some(std::path::PathBuf::from(named).join("remote.json"));
    }
    let home = home.filter(|h| !h.is_empty())?;
    Some(
        std::path::PathBuf::from(home)
            .join(nightloom_service::project::DOT_DIR)
            .join("remote.json"),
    )
}

/// Whether this launch may bring the listener back from the saved switch
/// (item 447): a release build always; a debug build only on a home
/// `NIGHTLOOM_HOME` names — a dev build on his real `~/.nightloom` would
/// read his switch and take his phone's port.
fn may_restore_listener(debug: bool, named_home: bool) -> bool {
    !debug || named_home
}

fn read_persisted() -> Option<Persisted> {
    persisted_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
}

fn write_persisted(p: &Persisted) {
    let Some(path) = persisted_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(t) = serde_json::to_string_pretty(p) {
        let _ = std::fs::write(path, t);
    }
}

impl Remote {
    /// Build the host, attach the relay, and manage the state. Called once
    /// from `setup`, after `AppState` is managed. Then, off the setup
    /// thread, the listener comes back up if the switch was on when the
    /// app last ran; a failure (no Tailscale yet, the port taken) is
    /// logged and the card shows the listener off, as before.
    pub fn install(app: &AppHandle) {
        let host = DesktopHost::new(app.clone());
        host.attach();
        let (saved, changed) = settle_persisted(read_persisted());
        if changed {
            write_persisted(&saved);
        }
        app.manage(Remote {
            host,
            server: tokio::sync::Mutex::new(None),
            port: Mutex::new(if saved.port > 0 {
                saved.port
            } else {
                DEFAULT_PORT
            }),
            keep_awake: Mutex::new(saved.keep_awake),
            wanted: Mutex::new(saved.on),
            mac_base: Mutex::new(saved.mac_base.clone()),
            awake: Mutex::new(None),
        });
        // Item 767: the door — `nightloom chat …` and `mcp-serve --outside`
        // reach this app through a socket in the home. A dev build on his
        // real home opens none (item 447's rule): it would take the
        // installed app's.
        if may_restore_listener(
            cfg!(debug_assertions),
            nightloom_service::project::named_home(),
        ) && let Some(config) = nightloom_service::project::config_dir()
        {
            let host: Arc<dyn Host> = app.state::<Remote>().host.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = nightloom_service::door::server::open(&config, host) {
                    eprintln!("door: not open: {e}");
                }
            });
        }
        if saved.on
            && !may_restore_listener(
                cfg!(debug_assertions),
                nightloom_service::project::named_home(),
            )
        {
            eprintln!(
                "remote: a dev build on the real home leaves the phone listener off (item 447); set NIGHTLOOM_HOME to give it its own"
            );
        } else {
            // Item 588: one try at launch was not enough — Tailscale is
            // often not up yet then, and the listener stayed off until he
            // switched it again. The keeper tries now and every
            // [`KEEPER_EVERY`] while the switch is on and nothing listens.
            let app = app.clone();
            tauri::async_runtime::spawn(keep_listening(app));
        }
    }

    /// Item 801: the host's voice engine, for the window's Listen.
    pub(crate) fn voice_engine(&self) -> Option<Arc<nightloom_service::voice::Engine>> {
        self.host.voice()
    }

    fn persist(&self) {
        write_persisted(&Persisted {
            on: self.wanted(),
            port: self.port(),
            keep_awake: self.keep_awake(),
            v: PERSISTED_V,
            mac_base: self.mac_base(),
        });
    }

    fn wanted(&self) -> bool {
        *self.wanted.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn set_wanted(&self, on: bool) {
        *self.wanted.lock().unwrap_or_else(|p| p.into_inner()) = on;
    }

    fn mac_base(&self) -> Option<String> {
        self.mac_base
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn port(&self) -> u16 {
        *self.port.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn keep_awake(&self) -> bool {
        *self.keep_awake.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Hold the 101 guard while the listener is on and the switch is set;
    /// release it otherwise. The guard spawns `caffeinate` only when the
    /// Sleep card's own switch is on — the holder's rule, not changed here.
    fn apply_awake(&self, app: &AppHandle, on: bool) {
        let mut slot = self.awake.lock().unwrap_or_else(|p| p.into_inner());
        if on && slot.is_none() {
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let holder = app.state::<power::Holder>();
                let _guard = holder.acquire();
                let _ = rx.await;
            });
            *slot = Some(tx);
        } else if !on {
            // Dropping the sender ends the task's wait and its guard.
            slot.take();
        }
    }
}

/// The keeper (item 588): while the switch is on and no listener runs,
/// try to start one — at launch, then every [`KEEPER_EVERY`]. A failure is
/// logged once per distinct reason, not every 30 s.
async fn keep_listening(app: AppHandle) {
    let mut last_error: Option<String> = None;
    let mut first = true;
    loop {
        if !first {
            tokio::time::sleep(KEEPER_EVERY).await;
        }
        first = false;
        let remote = app.state::<Remote>();
        if !remote.wanted() || remote.server.lock().await.is_some() {
            continue;
        }
        match start_listener(&app, &remote, None).await {
            Ok(st) => {
                last_error = None;
                if remote.wanted() {
                    remote.persist();
                    eprintln!("remote: listener up at {:?}", st.address);
                } else {
                    // Switched off while this start ran: honour the switch.
                    if let Some(server) = remote.server.lock().await.take() {
                        server.stop().await;
                    }
                    remote.apply_awake(&app, false);
                }
            }
            Err(e) => {
                if last_error.as_deref() != Some(e.as_str()) {
                    eprintln!("remote: listener not up yet, retrying every 30 s: {e}");
                    last_error = Some(e);
                }
            }
        }
    }
}

/// What the card shows.
#[derive(Serialize, Clone, Debug, Default)]
pub struct RemoteStatus {
    pub on: bool,
    /// The switch as he set it (item 588): on while the listener waits for
    /// Tailscale, so the card says "waiting" rather than "off".
    pub wanted: bool,
    /// The one link for the phone (item 588): the away server's page that
    /// pairs both hosts when the away server is set up, else the Mac's own.
    pub phone_url: Option<String>,
    /// `phone_url` as a QR.
    pub phone_qr_svg: Option<String>,
    /// What `phone_url` pairs: "both", "away" or "mac".
    pub phone_kind: Option<String>,
    /// The tailnet address the listener is (or would be) bound to; `None`
    /// when Tailscale is not up.
    pub address: Option<String>,
    pub port: u16,
    pub keep_awake: bool,
    pub has_token: bool,
    /// The token as text, for the card and for a paste on the phone.
    pub token: Option<String>,
    /// `http://<address>:<port>/#token=<token>` — the QR's contents.
    pub setup_url: Option<String>,
    /// The QR as an SVG string.
    pub qr_svg: Option<String>,
}

const NO_TAILSCALE: &str =
    "Tailscale is not up on this Mac — open the Tailscale app and sign in, then try again";

/// `bound` is the running listener's address, or `None` when it is off.
/// While it is on the card shows *that* address, not whatever Tailscale
/// answers now: the two differ after a re-login or a reset changes the
/// node's address, and a QR built from the new one would point the phone
/// at a port nothing listens on (review 2026-09-17, reviewer A).
///
/// Plain values in, so it can run off the runtime: the Tailscale CLI (two
/// processes, each waited for at most `tailnet::CLI_TIMEOUT`), the keychain
/// and the QR render all block, and on a runtime worker they held a
/// streaming turn with them (review 2026-09-17 FA7). `status` is the
/// `spawn_blocking` wrapper every command uses.
///
/// `https_name` is the machine's `<machine>.<tailnet>.ts.net` when the
/// running listener serves HTTPS (item 246 wave 3, blocker 660): the
/// certificate is for that name, so the QR carries it, not the address.
fn status_of(
    port: u16,
    keep_awake: bool,
    bound: Option<std::net::SocketAddr>,
    https_name: Option<String>,
    wanted: bool,
    mac_base: Option<String>,
    away: Option<(String, String)>,
) -> RemoteStatus {
    let on = bound.is_some();
    let address = match bound {
        Some(addr) => Some(addr.ip()),
        None => tailnet::address().map(IpAddr::V4),
    };
    let port = bound.map(|a| a.port()).unwrap_or(port);
    let token = credentials::remote_token();
    let setup_url = match (&address, &token, &https_name) {
        (_, Some(t), Some(name)) if on => Some(https_setup_url(name, port, t)),
        (Some(ip), Some(t), _) => Some(token::setup_url(&ip.to_string(), port, t)),
        _ => None,
    };
    let qr_svg = setup_url.as_deref().and_then(|u| token::qr_svg(u).ok());
    let mac_half = match (&setup_url, &token) {
        (Some(u), Some(t)) if on => Some((base_of_setup_url(u), t.clone())),
        (_, Some(t)) => mac_base.map(|b| (b, t.clone())),
        _ => None,
    };
    let (phone_url, phone_kind) = match phone_link(away.as_ref(), mac_half.as_ref()) {
        Some((u, k)) => (Some(u), Some(k.to_string())),
        None if on => (
            setup_url.clone(),
            setup_url.as_ref().map(|_| "mac".to_string()),
        ),
        None => (None, None),
    };
    let phone_qr_svg = phone_url.as_deref().and_then(|u| token::qr_svg(u).ok());
    RemoteStatus {
        on,
        wanted,
        phone_url,
        phone_qr_svg,
        phone_kind,
        address: address.map(|a| a.to_string()),
        port,
        keep_awake,
        has_token: token.is_some(),
        token,
        setup_url,
        qr_svg,
    }
}

/// `https://name:port/#token=…` → `https://name:port`.
fn base_of_setup_url(u: &str) -> String {
    u.split('#')
        .next()
        .unwrap_or(u)
        .trim_end_matches('/')
        .to_string()
}

/// The fragment's percent-encoding: everything but unreserved characters.
fn fragment_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The phone's one link (item 588): the away server's page with its token,
/// and the Mac's HTTPS address and token beside it, so one scan pairs both
/// and the page falls over to the away server whenever the Mac does not
/// answer (lid closed). A plain-HTTP Mac cannot be called from the away
/// server's HTTPS page, so then the link pairs the away server alone. No
/// away server: `None` (the caller falls back to the Mac's own link).
fn phone_link(
    away: Option<&(String, String)>,
    mac: Option<&(String, String)>,
) -> Option<(String, &'static str)> {
    let (away_base, away_token) = away?;
    match mac {
        Some((mac_base, mac_token)) if mac_base.starts_with("https://") => Some((
            format!(
                "{away_base}/#token={away_token}&mac={}&mt={mac_token}",
                fragment_encode(mac_base)
            ),
            "both",
        )),
        _ => Some((format!("{away_base}/#token={away_token}"), "away")),
    }
}

/// The QR's link on an HTTPS listener: the certificate's name, not the
/// address, so the phone's browser accepts it.
fn https_setup_url(name: &str, port: u16, token: &str) -> String {
    format!("https://{name}:{port}/#token={token}")
}

/// `status_of` off the runtime, with the card's settings read first.
async fn status(
    remote: &Remote,
    bound: Option<std::net::SocketAddr>,
) -> Result<RemoteStatus, String> {
    let port = remote.port();
    let keep_awake = remote.keep_awake();
    let https = bound.is_some()
        && remote
            .server
            .lock()
            .await
            .as_ref()
            .is_some_and(Server::https);
    let https_name = if https { tailnet_name().await } else { None };
    let wanted = remote.wanted();
    let mac_base = remote.mac_base();
    let st = crate::blocking(move || {
        let away = crate::away::phone_host();
        Ok::<_, String>(status_of(
            port, keep_awake, bound, https_name, wanted, mac_base, away,
        ))
    })
    .await?;
    // Keep the Mac half of the phone link once the listener is bound.
    if st.on
        && let Some(u) = st.setup_url.as_deref()
    {
        let base = base_of_setup_url(u);
        if remote.mac_base().as_deref() != Some(base.as_str()) {
            *remote.mac_base.lock().unwrap_or_else(|p| p.into_inner()) = Some(base);
            remote.persist();
        }
    }
    Ok(st)
}

/// The machine's `<machine>.<tailnet>.ts.net`, or `None` — also when
/// `tailscale status` does not answer within [`tailnet::CLI_TIMEOUT`]
/// (132's FA7 variant: a hung CLI left the card spinning, or the start
/// hanging, with no end).
async fn tailnet_name() -> Option<String> {
    tokio::time::timeout(
        tailnet::CLI_TIMEOUT,
        nightloom_service::tls::tailnet_domain(),
    )
    .await
    .ok()
    .flatten()
}

/// The card's read: is the listener up, where, and the token.
#[tauri::command]
pub async fn remote_status(remote: State<'_, Remote>) -> Result<RemoteStatus, String> {
    let bound = remote.server.lock().await.as_ref().map(Server::addr);
    status(&remote, bound).await
}

/// The window's answer to a `remote-send` (backlog 132): `queued` when the
/// message waits behind the chat's running turn, `error` when it was not
/// taken, else sent.
#[tauri::command]
pub fn remote_sent(remote: State<'_, Remote>, id: u64, queued: bool, error: Option<String>) {
    let outcome = match error {
        Some(e) => Err(e),
        None if queued => Ok(Handed::Queued),
        None => Ok(Handed::Sent),
    };
    remote.host.answer(id, outcome);
}

/// The window's word that something happened in a chat the phone should
/// hear of (item 739): a turn ended, failed or was paused by the plan's
/// limit; an approval or a question waits. The window knows the chat's
/// name and how the turn ended (`notify.ts`); this decides whether he is
/// at the Mac — no push then — and sends. Nothing of the reply is passed
/// in, so nothing of it can go out. Returns at once; the sends run on.
#[tauri::command]
pub fn push_note(
    remote: State<'_, Remote>,
    what: nightloom_service::push::What,
    chat: Option<String>,
    label: Option<String>,
    project: Option<String>,
    // Item 784: a stuck run's line ("Looks stuck: ran `…` 3 times, same
    // result"); the push carries it for that kind alone.
    detail: Option<String>,
) {
    let Some(push) = remote.host.push.clone() else {
        return;
    };
    let at_the_mac = crate::wake::idle_seconds().is_some_and(|s| s < AT_THE_MAC.as_secs_f64());
    tauri::async_runtime::spawn(async move {
        // Item 1075: each push, and what became of it, in the toast log.
        let about = format!(
            "{}{}{}",
            what.words(),
            label
                .as_deref()
                .map(|l| format!(" — {l}"))
                .unwrap_or_default(),
            detail
                .as_deref()
                .map(|d| format!(": {d}"))
                .unwrap_or_default()
        );
        let sent = push
            .notify(nightloom_service::push::Note {
                what,
                chat,
                label,
                project,
                at_the_mac,
                detail,
            })
            .await;
        let outcome = match (sent.skipped, sent.failed) {
            (Some(why), _) => format!("not pushed ({why})"),
            (None, 0) => format!("pushed to {} phone(s)", sent.sent),
            (None, n) => format!("push failed on {n} phone(s), sent to {}", sent.sent),
        };
        // A delivery that failed is an error; else the words decide (a turn
        // that failed files as one, a finished turn as routine).
        let kind = (sent.skipped.is_none() && sent.failed > 0)
            .then_some(nightloom_service::toast_log::Kind::Error);
        nightloom_service::toast_log::log(&format!("{about} — {outcome}"), kind, "push", None);
    });
}

/// The Mac's jobs store (item 780), for the chat's approval card
/// (`jobs.rs`'s commands): the one the listener's clock ticks, so an answer
/// here and a tick there never save over each other. `None` with no home.
pub fn jobs_store(app: &AppHandle) -> Option<Arc<nightloom_service::jobs::Jobs>> {
    app.try_state::<Remote>()?.host.jobs.clone()
}

/// Item 2105: his Run now on a Home job row on the Mac — the phone's
/// `POST /api/jobs/{id}/run` (`Jobs::press_run`, item 812) with this Mac's
/// host for the usage reading, so past the spend guard it raises the same
/// Run anyway card.
pub async fn press_job(
    app: &AppHandle,
    id: &str,
) -> Result<nightloom_service::jobs::JobView, String> {
    let remote = app.try_state::<Remote>().ok_or("this Mac keeps no jobs")?;
    let host = remote.host.clone();
    let jobs = host.jobs.clone().ok_or("this Mac keeps no jobs")?;
    jobs.press_run(host.as_ref(), id, chrono::Utc::now()).await
}

/// Item 763 H5: Home's Start cards and the chats it started, after a
/// look of the routes' clock with this Mac's host — so a queued read-only
/// start goes while the window is asking, phone listener on or off.
pub async fn home_routes(
    app: &AppHandle,
) -> Result<nightloom_service::remote::RoutesReply, String> {
    let config = nightloom_service::project::config_dir().ok_or("no Nightloom home")?;
    if let Some(remote) = app.try_state::<Remote>() {
        let host = remote.host.clone();
        nightloom_service::home::route::tick(host.as_ref(), chrono::Utc::now()).await;
    }
    Ok(nightloom_service::remote::routes_reply(&config))
}

/// Item 763 H5: his tap on a Start card on the Mac — the phone's
/// `POST /api/home/routes/{id}/start`, with this Mac's host.
pub async fn home_route_start(
    app: &AppHandle,
    id: &str,
    prompt: Option<&str>,
    pick: Option<nightloom_service::home::route::Pick>,
) -> Result<nightloom_service::home::route::Route, String> {
    let remote = app
        .try_state::<Remote>()
        .ok_or("this Mac cannot start chats yet")?;
    let host = remote.host.clone();
    nightloom_service::home::route::confirm_and_run(
        host.as_ref(),
        id,
        prompt,
        pick,
        chrono::Utc::now(),
    )
    .await
}

/// Nobody to answer a card on the Mac (item 783's finish): no input at
/// the Mac for [`AT_THE_MAC`] and no phone page connected to the relay.
/// An idle time it cannot read counts as someone there: the card waits.
pub fn nobody_here(app: &AppHandle) -> bool {
    let at_the_mac = !crate::wake::idle_seconds().is_some_and(|s| s >= AT_THE_MAC.as_secs_f64());
    let phone = app
        .try_state::<Remote>()
        .is_some_and(|r| r.host.tx.receiver_count() > 0);
    !at_the_mac && !phone
}

/// Item 784: the job `chat` runs for, from the jobs store — its name and
/// its recent runs' tool calls, for the runaway guard.
pub fn job_usual(app: &AppHandle, chat: &str) -> Option<nightloom_service::runaway::JobUsual> {
    app.try_state::<Remote>()?
        .host
        .jobs
        .as_ref()?
        .usual_for_chat(chat)
}

/// Item 784: he has left the Mac — no key, mouse or trackpad for
/// [`AT_THE_MAC`] — so nobody watches a running chat here.
pub fn away_from_mac() -> bool {
    crate::wake::idle_seconds().is_some_and(|s| s >= AT_THE_MAC.as_secs_f64())
}

/// The Mac's push state, for the away pass to hand its key to the away
/// server (`away.rs`); `None` with no home folder.
pub fn push_state(app: &AppHandle) -> Option<Arc<nightloom_service::push::Push>> {
    app.try_state::<Remote>()?.host.push.clone()
}

/// The window, just before it starts a turn for a phone's call `id`: is
/// the phone still waiting? `false` once the wait ran out — the phone was
/// told it failed and may send again, so the window starts nothing
/// (backlog 132 (d); a re-send was a second turn).
#[tauri::command]
pub fn remote_claim(remote: State<'_, Remote>, id: u64) -> bool {
    remote.host.claim(id)
}

/// The window's answer to any other call (item 246, wave 1: `remote-act`,
/// `remote-rail`, `remote-context`, …) — `remote_sent`'s general form.
/// `ok` with `json` the reply (absent is `null`); not `ok` with `json`
/// the sentence the phone is shown.
#[tauri::command]
pub fn remote_done(remote: State<'_, Remote>, id: u64, ok: bool, json: Option<serde_json::Value>) {
    remote.host.finish(id, done_outcome(ok, json));
}

fn done_outcome(ok: bool, json: Option<serde_json::Value>) -> Result<serde_json::Value, String> {
    if ok {
        return Ok(json.unwrap_or(serde_json::Value::Null));
    }
    Err(match json {
        Some(serde_json::Value::String(s)) if !s.trim().is_empty() => s,
        _ => "the desktop did not do it".to_string(),
    })
}

/// The token the keychain holds, or a sentence when it could not say
/// (review 2026-09-17 FA4): a locked or refusing keychain must not read
/// as "no token" — that minted a new one and un-paired every phone.
/// The window's event when a phone asks to be allowed (item 993g).
const PHONE_KEY_ASKED: &str = "phone-key-asked";
/// The window's event when the allowed phones or the asks changed.
const PHONE_KEYS_CHANGED: &str = "phone-keys-changed";

/// The phones allowed to send from a card (item 993g): one set for the
/// listener's routes and the window's commands. The Keychain is read at
/// first use, not here.
pub(crate) fn phone_keys() -> Arc<nightloom_service::phone_keys::Keys> {
    static KEYS: std::sync::OnceLock<Arc<nightloom_service::phone_keys::Keys>> =
        std::sync::OnceLock::new();
    KEYS.get_or_init(|| Arc::new(nightloom_service::phone_keys::Keys::for_this_mac()))
        .clone()
}

/// A phone in Settings → Phone's list.
#[derive(Serialize, Clone, Debug)]
pub struct PhoneRow {
    pub id: String,
    pub name: String,
    /// When it asked, or when he allowed it. (No code: the Mac never shows
    /// an ask's code; he types the one his phone shows.)
    pub at: String,
}

/// Settings → Phone's two lists (item 993g).
#[derive(Serialize, Clone, Debug, Default)]
pub struct PhoneKeys {
    pub asked: Vec<PhoneRow>,
    pub allowed: Vec<PhoneRow>,
    /// Why the allowed phones could not be read (a locked Keychain): no
    /// phone can send until they can.
    pub error: Option<String>,
}

fn phone_rows() -> PhoneKeys {
    let keys = phone_keys();
    let asked = keys
        .asked(chrono::Utc::now())
        .into_iter()
        .map(|a| PhoneRow {
            id: a.id,
            name: a.name,
            at: a.asked.to_rfc3339(),
        })
        .collect();
    let (allowed, error) = match keys.allowed() {
        Ok(list) => (
            list.into_iter()
                .map(|k| PhoneRow {
                    id: k.id,
                    name: k.name,
                    at: k.added.to_rfc3339(),
                })
                .collect(),
            None,
        ),
        Err(e) => (Vec::new(), Some(e)),
    };
    PhoneKeys {
        asked,
        allowed,
        error,
    }
}

/// The phones asking and the phones allowed, for Settings → Phone.
#[tauri::command]
pub async fn phone_keys_list() -> Result<PhoneKeys, String> {
    crate::blocking(|| Ok::<_, String>(phone_rows())).await
}

/// **His Allow click in the Mac's window**, with the code he typed from
/// his phone's screen (item 993g, blocker 2359; review 2026-11-27): the
/// one caller of `Keys::allow`. A window command, so nothing outside the
/// window (a model's shell, the listener's routes) can reach it. A wrong
/// code is refused (three drop the ask).
#[tauri::command]
pub async fn phone_key_allow(
    app: AppHandle,
    id: String,
    code: String,
) -> Result<PhoneKeys, String> {
    let out = crate::blocking(move || {
        phone_keys().allow(&id, &code, chrono::Utc::now())?;
        Ok::<_, String>(phone_rows())
    })
    .await;
    let _ = app.emit(PHONE_KEYS_CHANGED, ());
    out
}

/// His "Don't allow": the ask goes.
#[tauri::command]
pub async fn phone_key_deny(app: AppHandle, id: String) -> Result<PhoneKeys, String> {
    let out = crate::blocking(move || {
        phone_keys().deny(&id);
        Ok::<_, String>(phone_rows())
    })
    .await;
    let _ = app.emit(PHONE_KEYS_CHANGED, ());
    out
}

/// He removed an allowed phone: it can read, and send nothing, until he
/// allows it again.
#[tauri::command]
pub async fn phone_key_revoke(app: AppHandle, id: String) -> Result<PhoneKeys, String> {
    let out = crate::blocking(move || {
        phone_keys().revoke(&id)?;
        Ok::<_, String>(phone_rows())
    })
    .await;
    let _ = app.emit(PHONE_KEYS_CHANGED, ());
    out
}

/// A regenerated token un-pairs every phone; the phones allowed to send go
/// with it (each pairs, then asks, again). Best effort: a Keychain that
/// refused the write leaves them, and they hold a dead token anyway.
fn forget_phones(app: &AppHandle) {
    let _ = phone_keys().clear();
    let _ = app.emit(PHONE_KEYS_CHANGED, ());
}

fn stored_token() -> Result<Option<String>, String> {
    credentials::try_remote_token()
        .map_err(|e| format!("could not read the phone token from the keychain ({e}); the one you have is kept — try again"))
}

/// Switch the listener on at `port` on the Mac's tailnet address. Refused
/// with a sentence naming Tailscale when there is none; a token is made
/// and stored on the first start.
#[tauri::command]
pub async fn remote_start(
    app: AppHandle,
    remote: State<'_, Remote>,
    port: Option<u16>,
) -> Result<RemoteStatus, String> {
    // Item 588: the switch is his before the start, so a start that fails
    // (Tailscale not up) stays on and the keeper finishes it.
    remote.set_wanted(true);
    remote.persist();
    let st = start_listener(&app, &remote, port).await.map_err(|e| {
        format!("{e}. The switch stays on: the phone page comes up by itself once that is fixed.")
    })?;
    remote.persist();
    Ok(st)
}

/// The start itself, shared by the command and the relaunch.
async fn start_listener(
    app: &AppHandle,
    remote: &Remote,
    port: Option<u16>,
) -> Result<RemoteStatus, String> {
    let port = port.unwrap_or_else(|| remote.port());
    if port == 0 {
        return Err("the port must be between 1 and 65535".into());
    }
    // Item 1003: a dev home never serves under the installed app's token.
    if let Some(why) = credentials::remote_listener_refusal() {
        return Err(why);
    }
    // The CLI and the keychain off the runtime (FA7); a keychain that
    // could not be read keeps the token (FA4).
    let (ip, stored) = crate::blocking(move || -> Result<_, String> {
        let ip: Ipv4Addr = tailnet::address().ok_or_else(|| NO_TAILSCALE.to_string())?;
        Ok((ip, stored_token()?))
    })
    .await?;
    let token = match stored {
        Some(t) => t,
        None => {
            let t = token::generate();
            credentials::set_remote_token(&t).map_err(|e| e.to_string())?;
            t
        }
    };
    renew_certificate().await;
    let bound = rebind(remote, IpAddr::V4(ip), port, token).await?;
    remote.apply_awake(app, remote.keep_awake());
    status(remote, Some(bound)).await
}

/// Renew Tailscale's certificate at each start (item 246 wave 3, design
/// §2.7) — only where HTTPS is already set up, i.e. `tailscale cert`'s
/// files are in `~/.nightloom/remote/` (blocker 660 is his switch; nothing
/// runs without them). Tailscale replaces the files only near expiry. A
/// failure is logged and the listener starts on the files it has.
async fn renew_certificate() {
    use nightloom_service::tls;
    let Some(dir) = tls::dir() else { return };
    let (cert, key) = tls::files(&dir);
    if !cert.is_file() || !key.is_file() {
        return;
    }
    let Some(name) = tailnet_name().await else {
        return;
    };
    if let Err(e) = tls::refresh(&dir, &name).await {
        eprintln!("remote: could not renew the HTTPS certificate: {e}");
    }
}

/// Start the listener at `ip:port` with `token`, in place of the one
/// running. Bind first and stop second when the port differs, so a bind
/// that fails leaves the old listener up; on the same port the old one
/// must go first, and if the new bind then fails the old address and
/// token are tried again so the switch is not left off with nothing
/// listening (review 2026-09-17 FA9). Either way an error names what
/// failed, and the card shows the listener as it is.
async fn rebind(
    remote: &Remote,
    ip: IpAddr,
    port: u16,
    token: String,
) -> Result<std::net::SocketAddr, String> {
    let host: Arc<dyn Host> = remote.host.clone();
    let mut slot = remote.server.lock().await;
    let old = slot.as_ref().map(|s| (s.addr(), s.token().to_string()));
    let same_port = old.as_ref().is_some_and(|(a, _)| a.port() == port);
    if !same_port {
        let server = Server::start(ip, port, token, host)
            .await
            .map_err(|e| e.to_string())?;
        if let Some(previous) = slot.replace(server) {
            previous.stop().await;
        }
    } else {
        if let Some(previous) = slot.take() {
            previous.stop().await;
        }
        match Server::start(ip, port, token, host.clone()).await {
            Ok(server) => {
                *slot = Some(server);
            }
            Err(e) => {
                // Best effort: the listener as it was, so a mistyped
                // setting does not switch remote off.
                if let Some((addr, old_token)) = old
                    && let Ok(server) = Server::start(addr.ip(), addr.port(), old_token, host).await
                {
                    *slot = Some(server);
                }
                return Err(e.to_string());
            }
        }
    }
    *remote.port.lock().unwrap_or_else(|p| p.into_inner()) = port;
    Ok(slot.as_ref().map(Server::addr).expect("just bound"))
}

/// Switch the listener off: the port closes, open phone streams end, the
/// keep-awake guard (if held) goes.
#[tauri::command]
pub async fn remote_stop(
    app: AppHandle,
    remote: State<'_, Remote>,
) -> Result<RemoteStatus, String> {
    // First, so the keeper does not bring it back while it stops.
    remote.set_wanted(false);
    if let Some(server) = remote.server.lock().await.take() {
        server.stop().await;
    }
    // The voice programs go with the listener (item 246 wave 3).
    let voice = remote
        .host
        .voice
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    if let Some(engine) = voice {
        engine.stop().await;
    }
    remote.apply_awake(&app, false);
    remote.persist();
    status(&remote, None).await
}

/// The "keep the Mac awake while remote is on" switch: the guard is held
/// only while the listener is up.
#[tauri::command]
pub async fn remote_set_keep_awake(
    app: AppHandle,
    remote: State<'_, Remote>,
    on: bool,
) -> Result<RemoteStatus, String> {
    *remote.keep_awake.lock().unwrap_or_else(|p| p.into_inner()) = on;
    let bound = remote.server.lock().await.as_ref().map(Server::addr);
    remote.apply_awake(&app, on && bound.is_some());
    // Item 588: the switch as he set it, never "is a listener up" — that
    // wrote `on: false` after a failed restore and every relaunch was off.
    remote.persist();
    status(&remote, bound).await
}

/// The token, made and stored if there is none; `regenerate` replaces it
/// (every phone must be set up again) and restarts a running listener with
/// the new one. A keychain that could not be read keeps the token (FA4);
/// with the listener up, the new token is stored only once the listener
/// runs with it, so a restart that fails leaves the phones paired (FA9).
#[tauri::command]
pub async fn remote_token(
    app: AppHandle,
    remote: State<'_, Remote>,
    regenerate: bool,
) -> Result<RemoteStatus, String> {
    let stored = crate::blocking(stored_token).await?;
    let fresh = regenerate || stored.is_none();
    let bound = remote.server.lock().await.as_ref().map(Server::addr);
    if !fresh {
        return status(&remote, bound).await;
    }
    let new = token::generate();
    if let Some(addr) = bound {
        let bound = rebind(&remote, addr.ip(), addr.port(), new.clone()).await?;
        credentials::set_remote_token(&new).map_err(|e| e.to_string())?;
        if regenerate {
            forget_phones(&app);
        }
        remote.apply_awake(&app, remote.keep_awake());
        return status(&remote, Some(bound)).await;
    }
    credentials::set_remote_token(&new).map_err(|e| e.to_string())?;
    if regenerate {
        forget_phones(&app);
    }
    status(&remote, None).await
}

/// What "Test from this Mac" found (backlog 154's Mac half).
#[derive(Serialize, Clone, Debug)]
pub struct SelfTest {
    pub ok: bool,
    /// The round trip, when it answered.
    pub ms: Option<u64>,
    /// The line the card shows: "answers in N ms" or the reason it does not.
    pub message: String,
}

/// The URL the self-test asks: the running listener's own address and
/// port (`/api/state`), or on an HTTPS listener the certificate's name —
/// the same place the phone's link points.
fn self_test_url(addr: std::net::SocketAddr, https_name: Option<&str>) -> String {
    match https_name {
        Some(name) => format!("https://{name}:{}/api/state", addr.port()),
        None => format!("http://{addr}/api/state"),
    }
}

/// The self-test's line from the probe's answer.
fn self_test_of(url: &str, answer: Result<u128, String>) -> SelfTest {
    match answer {
        Ok(ms) => SelfTest {
            ok: true,
            ms: Some(u64::try_from(ms).unwrap_or(u64::MAX)),
            message: format!("answers in {ms} ms at {url}"),
        },
        Err(e) => SelfTest {
            ok: false,
            ms: None,
            message: e,
        },
    }
}

/// "Test from this Mac": connect to the listener's own address and port
/// from this process, with the listener's own token, and say how long it
/// took or why it did not answer. Never shows the token.
#[tauri::command]
pub async fn remote_self_test(remote: State<'_, Remote>) -> Result<SelfTest, String> {
    let (addr, token, https) = {
        let slot = remote.server.lock().await;
        match slot.as_ref() {
            Some(s) => (s.addr(), s.token().to_string(), s.https()),
            None => {
                return Ok(SelfTest {
                    ok: false,
                    ms: None,
                    message: "the listener is off — switch it on above, then test".into(),
                });
            }
        }
    };
    let name = if https { tailnet_name().await } else { None };
    let url = self_test_url(addr, name.as_deref());
    let answer = nightloom_service::sync::probe(&url, Some(&token)).await;
    Ok(self_test_of(&url, answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Item 1120: the phone's send to a Codex chat is refused, and so is a
    /// chat that does not exist yet while the Mac's rail is on Codex; a
    /// Claude Code chat is sent whatever the rail is on.
    #[test]
    fn a_phone_send_is_refused_for_a_codex_chat_and_a_new_chat_on_codex() {
        assert!(codex_refuses(Some(true), false));
        assert!(codex_refuses(Some(true), true));
        assert!(!codex_refuses(Some(false), true));
        assert!(!codex_refuses(Some(false), false));
        assert!(codex_refuses(None, true), "a new chat while on Codex");
        assert!(!codex_refuses(None, false));
    }

    /// Item 1120: the log on disk is what says a chat is Codex's — in the
    /// open folder or another project's, by id or by prefix.
    #[test]
    fn a_chats_log_says_whether_it_runs_on_codex() {
        use nightloom_core::{ChatKind, ChatMode, Session};
        let root = std::env::temp_dir().join(format!(
            "nightloom-1120-phone-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let (open, other) = (root.join("open"), root.join("other"));
        let mut codex = Session::start(&other, ChatMode::Normal, ChatKind::Build).unwrap();
        codex.record_user("hello");
        codex.record_agent_session(nightloom_service::codex::AGENT, "thread-1");
        let mut claude = Session::start(&open, ChatMode::Normal, ChatKind::Build).unwrap();
        claude.record_user("hello");
        claude.record_agent_session(crate::AGENT, "s-1");
        let dirs = [open.clone(), other.clone()];
        assert!(log_on_codex(&dirs, &codex.id));
        assert!(log_on_codex(&dirs, &codex.id[..8]));
        assert!(!log_on_codex(&dirs, &claude.id));
        assert!(!log_on_codex(&dirs, "no-such-chat"));
        assert!(!log_on_codex(&[open], &codex.id), "not in that folder");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 588: no file, or a file from before, reads as on; a file in the
    /// new form keeps his switch as he set it.
    #[test]
    fn the_phone_switch_is_on_by_default_and_then_kept_as_he_set_it() {
        let (p, changed) = settle_persisted(None);
        assert!(p.on && changed && p.port == DEFAULT_PORT && p.v == PERSISTED_V);
        let old: Persisted =
            serde_json::from_str(r#"{"on":false,"port":8642,"keep_awake":true}"#).unwrap();
        let (p, changed) = settle_persisted(Some(old));
        assert!(p.on && changed && p.keep_awake && p.port == 8642);
        let off = Persisted {
            on: false,
            port: 8642,
            v: PERSISTED_V,
            ..Persisted::default()
        };
        let (p, changed) = settle_persisted(Some(off));
        assert!(!p.on && !changed);
        let round: Persisted = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(round.v, PERSISTED_V);
    }

    /// Item 588: one link pairs both hosts when the Mac serves HTTPS; the
    /// away server alone when it does not; nothing without an away server.
    #[test]
    fn the_phone_link_pairs_both_hosts_when_it_can() {
        let away = ("https://a.fly.dev".to_string(), "aa11".to_string());
        let mac = (
            "https://mac.tail0.ts.net:8642".to_string(),
            "bb22".to_string(),
        );
        let (u, k) = phone_link(Some(&away), Some(&mac)).unwrap();
        assert_eq!(k, "both");
        assert_eq!(
            u,
            "https://a.fly.dev/#token=aa11&mac=https%3A%2F%2Fmac.tail0.ts.net%3A8642&mt=bb22"
        );
        let plain = ("http://100.1.2.3:8642".to_string(), "bb22".to_string());
        let (u, k) = phone_link(Some(&away), Some(&plain)).unwrap();
        assert_eq!((u.as_str(), k), ("https://a.fly.dev/#token=aa11", "away"));
        assert!(phone_link(None, Some(&mac)).is_none());
        assert_eq!(
            base_of_setup_url("https://mac.tail0.ts.net:8642/#token=bb22"),
            "https://mac.tail0.ts.net:8642"
        );
    }

    /// Item 447: a named home keeps its own switch, and a dev build on the
    /// real home never brings his listener back.
    #[test]
    fn a_named_home_keeps_its_own_switch_and_a_dev_build_leaves_his_listener_alone() {
        assert_eq!(
            persisted_path_in(Some("/tmp/nl429"), Some("/Users/s")),
            Some(std::path::PathBuf::from("/tmp/nl429/remote.json"))
        );
        assert_eq!(
            persisted_path_in(Some(""), Some("/Users/s")),
            Some(std::path::PathBuf::from("/Users/s/.nightloom/remote.json"))
        );
        assert_eq!(
            persisted_path_in(None, Some("/Users/s")),
            Some(std::path::PathBuf::from("/Users/s/.nightloom/remote.json"))
        );
        assert_eq!(persisted_path_in(None, None), None);
        assert!(may_restore_listener(false, false), "the installed app");
        assert!(may_restore_listener(false, true));
        assert!(
            may_restore_listener(true, true),
            "a dev build on its own home"
        );
        assert!(
            !may_restore_listener(true, false),
            "a dev build on his home"
        );
    }

    #[test]
    fn the_self_test_asks_the_listeners_own_address_and_says_what_it_found() {
        let addr: std::net::SocketAddr = "100.64.0.7:8642".parse().unwrap();
        assert_eq!(
            self_test_url(addr, None),
            "http://100.64.0.7:8642/api/state"
        );
        assert_eq!(
            self_test_url(addr, Some("mac.tail1.ts.net")),
            "https://mac.tail1.ts.net:8642/api/state"
        );
        let ok = self_test_of("u", Ok(12));
        assert!(ok.ok && ok.ms == Some(12) && ok.message.starts_with("answers in 12 ms"));
        let no = self_test_of("u", Err("nothing answers at u".into()));
        assert!(!no.ok && no.ms.is_none() && no.message == "nothing answers at u");
    }

    #[test]
    fn an_https_listeners_link_names_the_certificates_machine() {
        assert_eq!(
            https_setup_url("mac.tail1234.ts.net", 8642, "tok"),
            "https://mac.tail1234.ts.net:8642/#token=tok"
        );
    }

    #[test]
    fn a_done_answer_is_the_reply_or_the_windows_sentence() {
        let reply = serde_json::json!({ "chat": "c2", "events": [] });
        assert_eq!(done_outcome(true, Some(reply.clone())), Ok(reply));
        assert_eq!(done_outcome(true, None), Ok(serde_json::Value::Null));
        assert_eq!(
            done_outcome(
                false,
                Some(serde_json::json!("that chat is running a turn"))
            ),
            Err("that chat is running a turn".to_string())
        );
        // A refusal with no words still reads as one, never as success.
        assert_eq!(
            done_outcome(false, None),
            Err("the desktop did not do it".to_string())
        );
        assert_eq!(
            done_outcome(false, Some(serde_json::json!(""))),
            Err("the desktop did not do it".to_string())
        );
    }

    #[test]
    fn a_deleted_note_is_kept_under_the_trash_by_scope_and_name() {
        let Some(path) = note_trash("project", "/plans/today.md") else {
            return; // no HOME in this environment
        };
        let s = path.to_string_lossy();
        assert!(s.contains("/.nightloom/trash/notes/"), "{s}");
        assert!(s.ends_with("/project/plans/today.md"), "{s}");
    }

    #[test]
    fn an_aside_delta_goes_to_the_phone_as_an_aside_event() {
        let out = aside_delta_event(r#"{"seq":4,"text":"hel"}"#).unwrap();
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(
            v,
            serde_json::json!({ "kind": "delta", "seq": 4, "text": "hel" })
        );
        assert!(aside_delta_event("[1]").is_none());
        assert!(aside_delta_event(r#"{"text":"x"}"#).is_none());
        assert!(RELAYED.contains(&"aside-event"));
    }

    #[tokio::test]
    async fn a_call_past_its_deadline_waits_on_only_when_the_window_claimed_it() {
        // Answered in time: the answer.
        let (tx, rx) = tokio::sync::oneshot::channel::<u8>();
        tx.send(1).unwrap();
        let got = await_answer(
            rx,
            Duration::from_millis(50),
            Duration::from_secs(5),
            || panic!("no claim asked for an answer in time"),
        )
        .await;
        assert!(matches!(got, Waited::Answer(Ok(1))));
        // Not claimed by the deadline: abandoned, even if the answer
        // would have come later.
        let (tx, rx) = tokio::sync::oneshot::channel::<u8>();
        let late = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let _ = tx.send(2);
        });
        let got = await_answer(
            rx,
            Duration::from_millis(50),
            Duration::from_secs(5),
            || false,
        )
        .await;
        assert!(matches!(got, Waited::Abandoned));
        late.await.unwrap();
        // Claimed: the turn started, so the wait runs on to its answer.
        let (tx, rx) = tokio::sync::oneshot::channel::<u8>();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let _ = tx.send(3);
        });
        let got = await_answer(
            rx,
            Duration::from_millis(50),
            Duration::from_secs(5),
            || true,
        )
        .await;
        assert!(matches!(got, Waited::Answer(Ok(3))));
        // Claimed and still silent after the grace: late, never "did not
        // answer" (review B1 finding 2).
        let (_tx, rx) = tokio::sync::oneshot::channel::<u8>();
        let got = await_answer(
            rx,
            Duration::from_millis(20),
            Duration::from_millis(50),
            || true,
        )
        .await;
        assert!(matches!(got, Waited::Late));
    }

    /// Review B1 finding 1: a claim and the deadline's give-up are one step
    /// each under the pending map's lock, so they never both win.
    #[test]
    fn a_claim_and_a_give_up_never_both_win() {
        // The claim first: the give-up keeps the call, and forgets the claim.
        let pending: Mutex<HashMap<u64, ()>> = Mutex::new(HashMap::from([(7, ())]));
        let claimed = Mutex::new(HashSet::new());
        assert!(claim_in(&pending, &claimed, 7));
        assert!(give_up_unless_claimed(&pending, &claimed, 7));
        assert!(
            pending.lock().unwrap().contains_key(&7),
            "kept for its answer"
        );
        assert!(claimed.lock().unwrap().is_empty(), "no claim left behind");
        // The give-up first: the call is gone and a late claim is refused,
        // and records nothing.
        let pending: Mutex<HashMap<u64, ()>> = Mutex::new(HashMap::from([(8, ())]));
        let claimed = Mutex::new(HashSet::new());
        assert!(!give_up_unless_claimed(&pending, &claimed, 8));
        assert!(!pending.lock().unwrap().contains_key(&8));
        assert!(!claim_in(&pending, &claimed, 8));
        assert!(claimed.lock().unwrap().is_empty());
        // Raced from many threads: every outcome is one of the two orders —
        // the claim won and the call is kept, or it lost and the call is
        // gone — never a claim granted on a call that was given up.
        for _ in 0..500 {
            let pending: std::sync::Arc<Mutex<HashMap<u64, ()>>> =
                std::sync::Arc::new(Mutex::new(HashMap::from([(9, ())])));
            let claimed = std::sync::Arc::new(Mutex::new(HashSet::new()));
            let (p, c) = (pending.clone(), claimed.clone());
            let window = std::thread::spawn(move || claim_in(&p, &c, 9));
            let kept = give_up_unless_claimed(&pending, &claimed, 9);
            let granted = window.join().unwrap();
            let still = pending.lock().unwrap().contains_key(&9);
            assert!(
                !(granted && !kept),
                "a claim was granted on a call already given up"
            );
            assert_eq!(kept, still, "kept exactly when the claim came first");
        }
    }

    #[test]
    fn features_name_every_route_this_host_serves() {
        for f in [
            "act",
            "rail",
            "running",
            "usage",
            "notes",
            "images",
            "aside",
            "cache_rates",
            "reply_media",
        ] {
            assert!(FEATURES.contains(&f), "{f}");
        }
    }
}
