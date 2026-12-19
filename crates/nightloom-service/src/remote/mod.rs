//! The phone page's listener (nightshift backlog 091, Shape B, 2026-09-16).
//!
//! A small HTTP server inside the desktop process, bound to the Mac's
//! tailnet address and nothing else, serving a phone-width page that shows
//! the open project's chats, streams a transcript, sends a message and
//! answers the Ask position's cards. Off by default; the Settings → Remote
//! card switches it on.
//!
//! # Why a trait and not the app's state
//!
//! Everything the page needs — the chat list, a transcript, "is a turn
//! running", send, approve — already exists as a Tauri command or a window
//! event in the desktop crate, which this crate cannot see. So the server
//! is written over a [`Host`] the desktop implements, and this module owns
//! only what is HTTP: the routes, the bearer check, the SSE relay, and the
//! one rule that matters — [`Server::start`] refuses to bind anywhere but a
//! tailnet address (nightshift blocker 105, its default taken). The
//! desktop's implementation hands sends and answers to its own window as
//! events, so a message from the phone runs through exactly the path a
//! typed one does; the turn runs on the Mac either way.
//!
//! # What is not here
//!
//! No LAN or public binding, no option for one. No TLS by default: the
//! tailnet is WireGuard end to end, and a certificate the phone would have
//! to trust is a setup step this page exists to not have. HTTPS is served
//! only when `tailscale cert`'s `cert.pem` + `key.pem` are in
//! `<config>/remote/` (item 246 wave 3, [`crate::tls`]; the phone's
//! microphone needs a secure page). No Tailscale identity
//! headers yet (they need `tailscale serve` in front of the port; later).

pub mod api;
// Item 1278b: the batches a chat started, for the phone.
mod batch_routes;
mod feedback_routes;
mod home_routes;
mod ref_routes;
// Item 763 H8: what the phone's Home reads (feed, scan, held blockers, Siri's needs).
pub(crate) mod home_phone_routes;
mod job_routes;
pub mod nightshift_routes;
mod push_routes;
pub mod resent;
mod rules_routes;
mod saved_prompt_routes;
mod shortcut_routes;
pub mod sync_routes;
pub mod tailnet;
mod toast_routes;
pub mod token;
mod voice_ws;
pub mod warm_compact_routes;
pub mod warm_routes;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::Stream;
use nightloom_core::SessionEvent;
use nightloom_core::message::{DocumentInput, ImageInput};
use serde::{Deserialize, Serialize};

use crate::council::CouncilRequest;
use api::{
    ActReply, AsideCancel, AsideRequest, AsideStarted, ChatAction, ContextEditRequest,
    ContextReply, LayerChange, LimitPause, NOT_AVAILABLE, NewProjectRequest, NoteText, PassStarted,
    ProjectRenameRequest, Rail, RailPatch, Running, SearchScope, StateReply, UsageReply,
};
/// Item 950's test: the phone card's reading of a skipped page.
#[cfg(test)]
pub(crate) use home_phone_routes::skipped_line as skipped_line_for_tests;
pub use home_routes::{RoutesReply, routes_reply};
pub use nightshift_routes::NightshiftProject;
use tokio::sync::{broadcast, oneshot};

/// The port the card proposes (nightshift blocker 172, its default taken).
/// Unassigned, above the well-known range, and easy to type on a phone.
pub const DEFAULT_PORT: u16 = 8642;

/// One row of the phone's chat list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatRow {
    pub id: String,
    /// The title, or the first message — `SessionSummary::label`.
    pub label: String,
    pub modified: chrono::DateTime<chrono::Utc>,
    pub user_turns: usize,
    /// `build` or `chat`, as the sidebar marks it.
    pub kind: String,
    /// `normal` or `incognito`; an ephemeral chat has no log to list.
    pub mode: String,
    /// When he last wrote in it (item 300 B8): the phone orders Recents by
    /// this, so a rename (which touches the file) does not move a chat.
    /// Absent from an older host, and for a chat with no message yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_message: Option<chrono::DateTime<chrono::Utc>>,
    /// When it was last used (item 1068, `SessionSummary::active`): its
    /// birth, his message or a reply, never a rename. What a chat with no
    /// message yet is ordered by. Absent from an older host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<chrono::DateTime<chrono::Utc>>,
    /// Who started it from outside the app (item 767, [`crate::door`]),
    /// when someone did: the list marks the row. Filled by the listener,
    /// not by the host's `chats`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<String>,
}

/// The rows with the door's "started by" on each chat that has one.
fn with_started_by(mut rows: Vec<ChatRow>) -> Vec<ChatRow> {
    let Some(config) = crate::project::config_dir() else {
        return rows;
    };
    let by = crate::door::started(&config);
    if !by.is_empty() {
        for row in &mut rows {
            row.started_by = by.get(&row.id).map(|s| s.by.clone());
        }
    }
    rows
}

/// One row of the phone's project list (item 246): the drawer groups the
/// chats under these, and a new chat can start in any of them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProjectRow {
    pub id: String,
    pub name: String,
    /// The project open on the Mac.
    pub active: bool,
    /// Home (item 763): the phone has its own Home button, so its Projects
    /// list leaves this one out (item 1016). Absent from an older host.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub home: bool,
}

/// A new chat from the phone (item 246): the first message, and the
/// project to start it in (`None`: the one open on the Mac).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewChatRequest {
    pub text: String,
    #[serde(default)]
    pub project: Option<String>,
}

/// A chat's new name, from the phone's chat-actions sheet (item 246).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameRequest {
    pub title: String,
    /// The chat's project (item 300, A13/A29): the phone keeps its own
    /// place and names it, so the rename never depends on which project
    /// the host has active. Absent from an older page: the host looks.
    #[serde(default)]
    pub project: Option<String>,
}

/// The optional body of `POST /chats/{id}/open` (item 300, A29): the
/// chat's project. An older page sends no body at all.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OpenRequest {
    #[serde(default)]
    pub project: Option<String>,
}

/// What the phone asks first and re-asks after every event: where the Mac
/// is, and whether it can take a message right now.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct RemoteState {
    /// The open project's name, or `None` for unfiled chats.
    pub project: Option<String>,
    /// The chat the desktop has open — the one a send with no chat goes to.
    pub active_chat: Option<String>,
    /// A turn (or a compaction, or an aside) holds the chat: a message sent
    /// now is queued on the phone and sent when this clears.
    pub busy: bool,
    /// Whether an engine is connected on the desktop at all; without one a
    /// send has nowhere to go.
    pub connected: bool,
    /// `claude-code`, the provider's kind, or `codex` (item 1120), for
    /// the phone's header.
    pub engine: Option<String>,
    /// The approval prompts still waiting for an answer, each the desktop's
    /// own `tool-approval` payload (`id`, `name`, `input`, `effect`).
    pub pending: Vec<serde_json::Value>,
    /// This host's voice (item 246, wave 3), or `None` when
    /// `bin/voice-setup.sh`'s programs are not there: the page then offers
    /// keyboard dictation instead of the orb. Filled by the listener from
    /// [`Host::voice`], not by the host's `state`.
    #[serde(default)]
    pub voice: Option<crate::voice::VoiceInfo>,
    /// The Mac's 1-minute load average (item 1310), for the phone's
    /// "Waiting for Claude Code on the Mac — the Mac is busy (load N)"
    /// line, the Mac's own threshold. `None` on Away (`nightloom serve`
    /// has no Mac to read) and where it cannot be read; left out of the
    /// JSON then, and absent from a Mac from before the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<f64>,
}

/// A message from the phone. Only `text` was there before item 246's
/// wave 1; every other field defaults, so an older page still sends.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SendRequest {
    pub text: String,
    /// Said aloud in voice mode (wave 3): the reply is written for the ear.
    /// Accepted and passed to the host; nothing acts on it before wave 3.
    #[serde(default)]
    pub spoken: bool,
    /// The project the chat is in, when it is not the one open on the Mac:
    /// the host opens it first, as a new chat in another project does.
    #[serde(default)]
    pub project: Option<String>,
    /// Photos, base64 with no `data:` prefix, as the Mac's composer
    /// attaches them.
    #[serde(default)]
    pub images: Vec<ImageInput>,
    #[serde(default)]
    pub documents: Vec<DocumentInput>,
    /// Send as a council turn, with these seats.
    #[serde(default)]
    pub council: Option<CouncilRequest>,
}

impl SendRequest {
    /// Only text (and perhaps `spoken`): what a host from before wave 1
    /// can take through [`Host::send`].
    pub fn is_plain(&self) -> bool {
        self.project.is_none()
            && self.images.is_empty()
            && self.documents.is_empty()
            && self.council.is_none()
    }
}

/// The largest body a send takes: photos and documents ride in it as
/// base64, which the extractor's 2 MB default would refuse for a single
/// phone photo. Every other route keeps the default.
pub const SEND_BODY_LIMIT: usize = 32 * 1024 * 1024;

/// What became of a phone's message once the desktop took it (review
/// 2026-09-17 FA2/FA3, backlog 132): the 202 used to mean only "emitted
/// to the window", and a message the window then could not send — no
/// engine, the chat busy elsewhere, a chat that would not open — was
/// dropped with the phone told it was accepted. Now the window answers,
/// and the answer is the 202's body (`{"status": "sent" | "queued"}`) or
/// a 409 with the sentence.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Handed {
    /// The turn started (or is starting) in the chat named.
    Sent,
    /// The chat is running a turn; the message is in its queue on the Mac
    /// and goes when that turn ends.
    Queued,
}

/// The 202's body.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SendReply {
    pub status: Handed,
    /// Item 1169: the chat the message went into when it is not the one
    /// named — a Mac chat continued on the away server lives on in a copy
    /// with its own id — so the phone can follow it. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
}

/// An answer to one approval prompt: the desktop's `approve_call` arguments
/// by another road. `decision` is `allow`, `always`, `deny`, or `later`
/// ("Not now — carry on", item 743: a host that takes it names the `later`
/// feature); `answer` is
/// a question form's or a plan's updated input; `then` is the plan card's
/// `ask` or `auto`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApproveRequest {
    pub id: String,
    pub name: String,
    pub decision: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub answer: Option<serde_json::Value>,
    #[serde(default)]
    pub then: Option<String>,
}

/// One event for the phone's stream: the desktop's window event by name,
/// with its payload as the JSON it was emitted with.
#[derive(Debug, Clone)]
pub struct Event {
    pub name: String,
    pub payload: String,
}

/// One file of the phone page, as the desktop's asset resolver hands it.
#[derive(Debug, Clone)]
pub struct Asset {
    pub bytes: Vec<u8>,
    pub mime: String,
}

/// What the server needs from the app around it.
#[async_trait::async_trait]
pub trait Host: Send + Sync + 'static {
    async fn state(&self) -> RemoteState;
    /// The chats of `project`, or of the project open on the Mac when `None`.
    async fn chats(&self, project: Option<&str>) -> Result<Vec<ChatRow>, String>;
    /// Every project, the open one marked (item 246).
    async fn projects(&self) -> Result<Vec<ProjectRow>, String>;
    /// A chat's log, in `project` or the open project when `None`.
    async fn transcript(
        &self,
        project: Option<&str>,
        id: &str,
    ) -> Result<Vec<SessionEvent>, String>;
    /// Send `text` to `chat`, or to the open chat when `None`. Returns once
    /// the message is handed on — sent, or queued behind a running turn
    /// in that chat — not when the turn ends; `Err` when it was not (the
    /// sentence goes to the phone as a 409, and the phone keeps the text).
    async fn send(&self, chat: Option<&str>, text: &str) -> Result<Handed, String>;
    /// Start a new chat in `project` (or the open project) with `text` as
    /// its first message — answered as `send` is (item 246).
    async fn new_chat(&self, project: Option<&str>, text: &str) -> Result<Handed, String>;
    /// Name a chat (item 246); `Err` is the desktop's sentence.
    async fn rename(&self, chat: &str, title: &str) -> Result<(), String>;
    /// Open a chat in the Mac's window (item 246), so he finds it there.
    async fn open(&self, chat: &str) -> Result<(), String>;
    /// `rename` with the chat's project named (item 300, A13/A29). The
    /// default ignores the project — a host that finds chats by id alone.
    async fn rename_in(
        &self,
        project: Option<&str>,
        chat: &str,
        title: &str,
    ) -> Result<(), String> {
        let _ = project;
        self.rename(chat, title).await
    }
    /// `open` with the chat's project named (item 300, A29); the default
    /// ignores it, as `rename_in`'s does.
    async fn open_in(&self, project: Option<&str>, chat: &str) -> Result<(), String> {
        let _ = project;
        self.open(chat).await
    }
    async fn approve(&self, req: ApproveRequest) -> Result<(), String>;
    /// Stop `chat`'s turn, or the open chat's when `None` (nightshift
    /// backlog 159, A3: two chats may run at once, and the phone's Stop
    /// is for the chat the phone is showing).
    async fn cancel(&self, chat: Option<&str>) -> Result<(), String>;
    /// Send `text` as a spoken message (the phone's voice mode, item 246
    /// wave 3): answered as `send` is, recorded `spoken`, and run with the
    /// "answer for the ear" note. A host that cannot says so.
    async fn send_spoken(&self, chat: Option<&str>, text: &str) -> Result<Handed, String> {
        let _ = (chat, text);
        Err("spoken messages are not available on this host".into())
    }
    /// The voice engine, when this host has one (`crate::voice::Engine::find`).
    fn voice(&self) -> Option<Arc<crate::voice::Engine>> {
        None
    }
    /// Item 801: `text` rewritten for the ear in under two minutes, naming
    /// what was left out (`crate::voice::listen::brief_message`). A host
    /// with no Claude Code turn to run says so.
    async fn brief(&self, text: &str) -> Result<String, String> {
        let _ = text;
        Err(NOT_AVAILABLE.into())
    }
    /// The away server's sync home, when this host is one (`serve`): the
    /// `/api/sync/*` routes ([`sync_routes`], item 268 step 3). `None` —
    /// the desktop — serves none of them.
    fn sync(&self) -> Option<Arc<crate::sync::SyncServer>> {
        None
    }
    /// This host's push state (item 739, [`crate::push`]): the key, the
    /// phones subscribed, the sender. `None` — the default — and every
    /// `/api/push` route answers [`NOT_AVAILABLE`]. The listener tells it
    /// when the phone opens, answers or writes in a chat ([`Push::seen`]);
    /// the host tells it when a turn ends or a card waits.
    ///
    /// [`Push::seen`]: crate::push::Push::seen
    fn push(&self) -> Option<Arc<crate::push::Push>> {
        None
    }
    /// Where this host keeps the rules for every chat (item 783): the
    /// config directory, which is also where the hook reads them. A test's
    /// host names a folder of its own.
    fn rules_home(&self) -> Option<std::path::PathBuf> {
        crate::project::config_dir()
    }
    /// Where the saved message prompts live (item 800,
    /// [`saved_prompt_routes`]): `<this>/saved-prompts.json`, the file the
    /// Mac's Settings writes. The config directory; a test's host names its
    /// own.
    fn saved_prompts_home(&self) -> Option<std::path::PathBuf> {
        crate::project::config_dir()
    }
    /// Where feedback from the phone is saved before it is filed (item
    /// 805): `<this>/feedback/`. The config directory; a test's host names
    /// a folder of its own.
    fn feedback_home(&self) -> Option<std::path::PathBuf> {
        crate::project::config_dir()
    }
    /// The folder Home's files live under (item 763 H8): `<this>/home/`
    /// holds the feed, `seen.json` and the scan pages the phone's Home
    /// screen reads. The config directory; a test's host names its own.
    fn home_config(&self) -> Option<std::path::PathBuf> {
        crate::project::config_dir()
    }
    /// The ask directory of `chat` (in `project`, when named) — where its
    /// approval rules live (item 743, [`rules_routes`]). The directory need
    /// not exist yet: a chat that never asked has none until a rule is
    /// made. A host that serves the `rules` feature answers this.
    async fn ask_dir(
        &self,
        project: Option<&str>,
        chat: &str,
    ) -> Result<std::path::PathBuf, String> {
        let _ = (project, chat);
        Err(NOT_AVAILABLE.into())
    }

    /// Item 808: Messages, Contacts, Reminders and the Calendar app as
    /// this host reads them (status read now, no dialog). The default — a
    /// host with no reader of the Mac's stores, the away server — answers
    /// every one "not on this Mac".
    async fn home_sources(&self) -> Vec<crate::home::sources::Row> {
        let config = self.rules_home().unwrap_or_default();
        crate::home::sources::rows(&config, None)
    }
    /// Item 808: the phone asks for `source`; the Mac shows its Allow (it
    /// never raises the macOS dialog itself). The sentence for the phone.
    async fn home_source_ask(
        &self,
        source: crate::home::sources::Source,
    ) -> Result<String, String> {
        Err(format!(
            "Only the Nightloom app on your Mac can ask for {}.",
            source.name()
        ))
    }

    /// Item 993f: whether this host runs a card's actions (the Mac does;
    /// the away server and the default do not, and every `/home/ref` route
    /// that would reach a connector answers [`NOT_AVAILABLE`]).
    fn ref_acts(&self) -> bool {
        false
    }
    /// Item 993g: the phones he allowed to send from a card, and the asks
    /// waiting for his Allow in the Mac's window ([`crate::phone_keys`]).
    /// `None` (the default, the away server): no phone can tap, so no card
    /// action runs from a phone here.
    fn phone_keys(&self) -> Option<Arc<crate::phone_keys::Keys>> {
        None
    }
    /// Item 993g: a phone asked to be allowed; the Mac shows the ask with
    /// its code. **Showing is all this does**: allowing is his click in
    /// the window, which calls [`crate::phone_keys::Keys::allow`] itself.
    fn phone_key_asked(&self, ask: &crate::phone_keys::Asked) {
        let _ = ask;
    }
    /// Item 993f: run one card action on the Mac, after
    /// [`crate::ref_gate`] redeemed his tap for exactly it. The Mac runs
    /// 993d/993e's own path (the window crate's one `mint` caller).
    async fn ref_act(
        &self,
        item: crate::ref_action::Item,
        act: crate::ref_action::Act,
    ) -> Result<crate::ref_action::Receipt, String> {
        let _ = (item, act);
        Err(NOT_AVAILABLE.into())
    }
    /// Item 993f: an email's own headers (the read-only `get_message`), so
    /// the phone's sheet shows who a mail really goes to.
    async fn ref_read(
        &self,
        item: crate::ref_action::Item,
    ) -> Result<crate::ref_action::Heads, String> {
        let _ = item;
        Err(NOT_AVAILABLE.into())
    }

    /// This host's recurring jobs (item 746, [`crate::jobs`]): the store
    /// the `/api/jobs` routes read and write, and what the listener's
    /// clock ticks. `None` — the default — and every `/api/jobs` route
    /// answers [`NOT_AVAILABLE`].
    fn jobs(&self) -> Option<Arc<crate::jobs::Jobs>> {
        None
    }
    /// He is at this host now (item 780): a job's push is not sent then —
    /// the host's own window shows the card. The Mac answers by its idle
    /// clock; a host with no screen is never "at".
    fn at_the_mac(&self) -> bool {
        false
    }
    /// Item 781: may this host run job `job`'s run due at `due`? The
    /// default — a host with no away server — always may. The Mac asks the
    /// away server's lease for a job (every project's, since item 1351);
    /// the away server claims its stand-in copies itself
    /// ([`crate::sync::lease`]).
    async fn job_claim(
        &self,
        _job: &crate::jobs::Job,
        _due: chrono::DateTime<chrono::Utc>,
        _now: chrono::DateTime<chrono::Utc>,
    ) -> crate::sync::lease::Claim {
        crate::sync::lease::Claim::Granted
    }
    /// Item 781: before each tick of the jobs' clock (the away server takes
    /// the Mac's latest list of away jobs here).
    async fn before_tick(&self, _jobs: &crate::jobs::Jobs) {}
    /// Item 1207: whether the network answers now — what a job run that
    /// failed on a dead network waits for before it runs again.
    async fn network_up(&self) -> bool {
        crate::net_retry::network_up().await
    }
    /// Before a job's run (item 746): its chat exists — made in the job's
    /// project and named for it when the job has none yet — and is
    /// read-only (the Chat policy over a Claude Code chat) or not, as the
    /// job says now. Answers the chat's id. `Err` is why the run waits.
    async fn job_prepare(&self, _prep: crate::jobs::Prep) -> Result<String, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Before a message from outside the app (item 767, [`crate::door`]):
    /// as [`Host::job_prepare`], for a chat in any project — the Mac builds
    /// the agent of a chat whose project is not the open one rather than
    /// refuse it. The default is the job's own.
    async fn outside_prepare(&self, prep: crate::jobs::Prep) -> Result<String, String> {
        self.job_prepare(prep).await
    }
    /// Item 1177: a job's run on `engine` (`"codex"`, `"gemini"`; `None` is
    /// Claude). The default runs Claude's ([`Host::job_send`]) and leaves
    /// another engine's waiting: only the Mac's window runs those CLIs.
    async fn job_send_on(
        &self,
        project: Option<&str>,
        chat: &str,
        text: &str,
        engine: Option<&str>,
    ) -> Result<Handed, String> {
        match engine {
            Some(e) => Err(crate::jobs::engine_elsewhere(e)),
            None => self.job_send(project, chat, text).await,
        }
    }
    /// A job's run: `text` into its chat, wherever the host's screen is.
    /// The default is a send that names the chat's project.
    async fn job_send(
        &self,
        project: Option<&str>,
        chat: &str,
        text: &str,
    ) -> Result<Handed, String> {
        self.send_with(
            Some(chat),
            SendRequest {
                text: text.to_string(),
                project: project.map(str::to_string),
                ..Default::default()
            },
        )
        .await
    }
    /// A fresh subscriber to the event relay.
    fn events(&self) -> broadcast::Receiver<Event>;
    /// The page's files by path (`remote.html`, `assets/remote-….js`, …).
    fn asset(&self, path: &str) -> Option<Asset>;

    // ---- item 246, wave 1: the ONE API (design §4) ----
    //
    // Every method below has a default body answering [`NOT_AVAILABLE`]
    // (a 501 to the phone), so a host adopts them one at a time; it names
    // what it serves in `features` (the names in [`api::feature`]).

    /// The route groups this host serves, from [`api::feature`]. Carried on
    /// `/api/state` so the phone greys out the rest.
    fn features(&self) -> Vec<String> {
        Vec::new()
    }
    /// Which host this is, on `/api/state` as `host` (wave 3, A1): `mac`
    /// (the desktop app's listener, the default) or `serve` (the away
    /// server). The page says "not on the away server yet" rather than
    /// "this Mac is older" when a feature is missing on `serve`.
    fn kind(&self) -> &'static str {
        "mac"
    }
    /// A send with everything the phone can attach. The default takes a
    /// plain text send through [`Host::send`] (`spoken` is ignored before
    /// wave 3) and answers [`NOT_AVAILABLE`] for the rest.
    async fn send_with(&self, chat: Option<&str>, req: SendRequest) -> Result<Handed, String> {
        if req.is_plain() {
            self.send(chat, &req.text).await
        } else {
            Err(NOT_AVAILABLE.into())
        }
    }
    /// Item 1169: the chat a message sent to `chat` goes into, when that is
    /// another chat (the away server's copy of a Mac chat); `None` when it
    /// is `chat` itself. The default: always `chat` itself.
    async fn continued_in(&self, _project: Option<&str>, _chat: &str) -> Option<String> {
        None
    }
    /// One action on `chat`'s log, as the Mac's menus offer it. `Err` is
    /// the sentence the phone shows (409), and the chat is as it was.
    async fn act(&self, _chat: &str, _action: ChatAction) -> Result<ActReply, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// `chat`'s Context page.
    async fn context(&self, _chat: &str) -> Result<ContextReply, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Item 820: a picture or a video `chat`'s reply names, by the path
    /// the reply wrote (a relative one against the chat's folder), as
    /// `(media type, bytes)` — read under the same rules as the Mac's own
    /// reply strip; `Err` with the sentence when it would not draw it.
    async fn reply_media(&self, _chat: &str, _path: &str) -> Result<(String, Vec<u8>), String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Hide or show items of `chat`'s context; the answer is the new view.
    async fn edit_context(
        &self,
        _chat: &str,
        _targets: Vec<usize>,
        _remove: bool,
    ) -> Result<nightloom_core::context::WireView, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Change `chat`'s prompt layers; the answer is its Context page after.
    async fn layers(&self, _chat: &str, _change: LayerChange) -> Result<ContextReply, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// The engine and turn settings.
    async fn rail(&self) -> Result<Rail, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Merge `patch` into the settings and reconnect; the whole rail after.
    async fn set_rail(&self, _patch: RailPatch) -> Result<Rail, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// What is running now: turns, asides, a dream, a capture.
    async fn running(&self) -> Result<Running, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// The plan's usage windows and the ledger's summary.
    async fn usage(&self) -> Result<UsageReply, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Item 951: the plan's reading, refreshed first when its newest
    /// sample is older than `max_age` where this host can (the Mac runs
    /// the shared `/usage`, at most once a minute); Home's guard asks this
    /// before it decides. Default: [`usage`](Self::usage)'s, unrefreshed.
    async fn usage_fresh(
        &self,
        _max_age: std::time::Duration,
    ) -> Result<crate::plan_usage::PlanUsage, String> {
        self.usage().await.map(|u| u.plan)
    }
    /// The cache chip's rates for `model` (wave O): `usage-rates.json`'s
    /// row, else the fit over the host's keep-warm pings; `None` with no
    /// figure (never a guess).
    async fn cache_rates(&self, _model: &str) -> Result<Option<crate::usage::CacheRates>, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Search everywhere, as the Mac's panel does.
    /// Item 1353: `from` asks for the search in parts (`store::search::search_from`): each answer carries `next`
    /// until the last. `None` is the whole search, as before.
    async fn search(
        &self,
        _q: &str,
        _scope: SearchScope,
        _from: Option<usize>,
    ) -> Result<crate::store::search::SearchResult, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// A new project in the host's projects folder.
    async fn project_new(&self, _req: NewProjectRequest) -> Result<ProjectRow, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Make `id` the open project.
    async fn project_open(&self, _id: &str) -> Result<ProjectRow, String> {
        Err(NOT_AVAILABLE.into())
    }
    async fn project_rename(&self, _id: &str, _name: &str) -> Result<ProjectRow, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Drop `id` from the list; its folder and chats stay on disk.
    async fn project_forget(&self, _id: &str) -> Result<(), String> {
        Err(NOT_AVAILABLE.into())
    }
    /// The notes of `scope` (one of [`api::NOTE_SCOPES`]). `project` is
    /// the project the phone has on screen (`?project=`, item 300 B1):
    /// the `project` and `instructions` scopes are that project's, `unfiled`
    /// is No project; `None` (an older page) is the host's open project.
    async fn notes_list(
        &self,
        _project: Option<&str>,
        _scope: &str,
    ) -> Result<Vec<crate::project::Note>, String> {
        Err(NOT_AVAILABLE.into())
    }
    async fn note_read(
        &self,
        _project: Option<&str>,
        _scope: &str,
        _name: &str,
    ) -> Result<String, String> {
        Err(NOT_AVAILABLE.into())
    }
    async fn note_write(
        &self,
        _project: Option<&str>,
        _scope: &str,
        _name: &str,
        _text: &str,
    ) -> Result<(), String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Delete a note — to the trash, never gone (the never-lose-work rule).
    async fn note_delete(
        &self,
        _project: Option<&str>,
        _scope: &str,
        _name: &str,
    ) -> Result<(), String> {
        Err(NOT_AVAILABLE.into())
    }
    /// An aside on `chat` (item 246, wave 2). Answers once the exchange
    /// exists; its text streams as `aside-event`s.
    async fn aside(&self, _chat: &str, _req: AsideRequest) -> Result<AsideStarted, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Stop exchange `seq` of an aside on `chat` while it answers.
    async fn aside_cancel(&self, _chat: &str, _seq: u64) -> Result<(), String> {
        Err(NOT_AVAILABLE.into())
    }
    /// `chat`'s aside threads (the host's own shape, passed through).
    async fn asides(&self, _chat: &str) -> Result<Vec<serde_json::Value>, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Item 1292: what `chat`'s next message (or, with `aside`, a thread's
    /// next question) tells it changed beside it — the window's rows, each
    /// with what its × drops. `req`: `{project, aside?}`. Only the Mac's
    /// window holds them; any other host has none to show.
    async fn pending_changes(
        &self,
        _chat: &str,
        _req: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Item 1292: his × on one pending change (`{recipient, kind, note, path}`).
    async fn drop_change(&self, _chat: &str, _req: serde_json::Value) -> Result<(), String> {
        Err(NOT_AVAILABLE.into())
    }

    // ---- item 246, wave 5 (wave 3 B1) ----

    /// The Nightshift projects this host may show the phone
    /// ([`nightshift_routes`], blocker 669's default: read the queue, items,
    /// mornings and blockers; answer a blocker; add an item — no diffs,
    /// reverts or launches). Empty — the default — and every
    /// `/api/nightshift` route answers [`NOT_AVAILABLE`], and `features`
    /// does not list `nightshift`.
    async fn nightshift_roots(&self) -> Vec<NightshiftProject> {
        Vec::new()
    }
    /// The desktop's chosen palette (blocker 577), for `/api/state`.
    async fn palette(&self) -> Option<String> {
        None
    }
    /// The desktop's chosen look (item 1066): `filament` (Jarvis) or
    /// `classic`, for `/api/state`; the phone follows it.
    async fn look(&self) -> Option<String> {
        None
    }
    /// A turn the plan's usage limit paused (backlog 164), for
    /// `/api/state`.
    async fn limit_pause(&self) -> Option<LimitPause> {
        None
    }
    /// Item 1240: Sleep — stop every chat's keep-warm (and the away
    /// server's) until its next send. `None` for a holder that keeps
    /// nothing warm (the door then does it on disk).
    async fn sleep_warm(&self) -> Option<Result<crate::door::Slept, String>> {
        None
    }
    /// Start one dream (the memory pass) as the Mac's Dream button does.
    /// `Ok` once it has started; how it went goes out as `pass-event`s.
    async fn dream(&self) -> Result<(), String> {
        Err(NOT_AVAILABLE.into())
    }
    /// Start one capture pass, as the Mac's Capture button does.
    async fn capture(&self) -> Result<(), String> {
        Err(NOT_AVAILABLE.into())
    }
}

/// The shortest bearer [`Server::start_public`] accepts (a 32-byte random
/// token is 64 hex characters; this refuses a typo'd or test value).
pub const PUBLIC_TOKEN_MIN: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "{0} is not a tailnet address; the phone page binds only to the Mac's Tailscale address"
    )]
    NotTailnet(IpAddr),
    #[error(
        "a public listener needs a token of at least {PUBLIC_TOKEN_MIN} characters; this one has {0}"
    )]
    WeakToken(usize),
    #[error("could not listen on {addr}: {source}")]
    Bind {
        addr: SocketAddr,
        #[source]
        source: std::io::Error,
    },
}

struct Shared {
    host: Arc<dyn Host>,
    token: String,
    /// Cancelled by [`Server::stop`] and on drop: every open event stream
    /// ends on it. Axum runs each connection as its own task and its
    /// shutdown only asks hyper to finish the in-flight response, which an
    /// SSE stream never does — so without this, "off" (and a regenerated
    /// token, which restarts the listener) left every phone that held a
    /// stream still receiving the desktop's events (review 2026-09-17).
    closing: tokio_util::sync::CancellationToken,
    /// The sends and new chats taken lately, by the phone's nonce, so a
    /// resend after a lost reply is answered, not run again (wave 4 C1).
    sends: resent::Resent<Handed>,
    /// The same for a new Nightshift item: the item's id.
    items: resent::Resent<String>,
}

/// A running listener. Dropping it, or [`Server::stop`], closes the port;
/// open SSE streams end with it and the phone reconnects when the listener
/// is next up.
pub struct Server {
    addr: SocketAddr,
    /// Serving HTTPS with Tailscale's certificate (the page's link is then
    /// `https://<machine>.<tailnet>.ts.net:<port>/`, not the bare address).
    https: bool,
    /// The bearer this listener runs with, for a rebind that must fall
    /// back to it (the desktop's `rebind`, review 2026-09-17 FA9).
    token: String,
    shutdown: Option<oneshot::Sender<()>>,
    closing: tokio_util::sync::CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl Server {
    /// Bind `ip:port` and serve. `ip` must be a tailnet address
    /// (`100.64.0.0/10`); anything else is refused before a socket exists.
    pub async fn start(
        ip: IpAddr,
        port: u16,
        token: String,
        host: Arc<dyn Host>,
    ) -> Result<Self, Error> {
        if !tailnet::is_tailnet(ip) {
            return Err(Error::NotTailnet(ip));
        }
        let addr = SocketAddr::new(ip, port);
        // HTTPS when `tailscale cert`'s files are in `<config>/remote/`
        // (item 246 wave 3, blocker 660); plain HTTP otherwise, as before.
        // Unreadable files are an error, not a silent fall back to HTTP.
        // While it runs, the listener renews them daily (`tls::keep_fresh`).
        let tls = crate::tls::dir()
            .and_then(|d| crate::tls::Certs::load(&d))
            .transpose()
            .map_err(|e| Error::Bind {
                addr,
                source: std::io::Error::other(e),
            })?;
        Self::start_at(addr, token, host, tls).await
    }

    /// Bind `ip:port` on any address, plain HTTP: the away server on Fly
    /// (item 268 step 2, blocker 673), where Fly's proxy terminates TLS and
    /// the internet reaches the port. The bearer layer is unchanged — every
    /// `/api` route and the voice socket need the token; the page and its
    /// files do not, as on the tailnet — and the token must be long enough
    /// to face the internet ([`PUBLIC_TOKEN_MIN`]). Only `nightloom serve`
    /// with `NIGHTLOOM_SERVE_PUBLIC=1` calls this.
    pub async fn start_public(
        ip: IpAddr,
        port: u16,
        token: String,
        host: Arc<dyn Host>,
    ) -> Result<Self, Error> {
        if token.len() < PUBLIC_TOKEN_MIN {
            return Err(Error::WeakToken(token.len()));
        }
        Self::start_at(SocketAddr::new(ip, port), token, host, None).await
    }

    /// The crate's own tests bind loopback without a long token. The checks
    /// live in [`Server::start`] and [`Server::start_public`], and this
    /// stays `cfg(test)` so no caller can reach a binding they refuse.
    #[cfg(test)]
    pub(crate) async fn start_for_test(
        addr: SocketAddr,
        token: String,
        host: Arc<dyn Host>,
    ) -> Result<Self, Error> {
        // Plain HTTP always: the tests must not turn to TLS on a machine
        // whose real `<config>/remote/cert.pem` exists (3A's patch note).
        Self::start_at(addr, token, host, None).await
    }

    async fn start_at(
        addr: SocketAddr,
        token: String,
        host: Arc<dyn Host>,
        tls: Option<Arc<crate::tls::Certs>>,
    ) -> Result<Self, Error> {
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|source| Error::Bind { addr, source })?;
        let bound = listener
            .local_addr()
            .map_err(|source| Error::Bind { addr, source })?;
        let (tx, rx) = oneshot::channel();
        let closing = tokio_util::sync::CancellationToken::new();
        // The jobs' clock (item 746) lives and ends with the listener.
        if let Some(jobs) = host.jobs() {
            tokio::spawn(crate::jobs::run_loop(jobs, host.clone(), closing.clone()));
        }
        let app = router(Arc::new(Shared {
            host,
            token: token.clone(),
            closing: closing.clone(),
            sends: resent::Resent::default(),
            items: resent::Resent::default(),
        }));
        let https = tls.is_some();
        let closing_for_renewal = closing.clone();
        let task = match tls {
            Some(certs) => tokio::spawn(async move {
                // Renewal lives and ends with the listener: `closing` is
                // cancelled by `stop` and on drop.
                let config = certs.server_config();
                tokio::spawn(crate::tls::keep_fresh(
                    certs,
                    crate::tls::RENEW_EVERY,
                    closing_for_renewal,
                    crate::tls::renew_from_tailscale,
                ));
                let _ = axum::serve(crate::tls::TlsListener::new(listener, config), app)
                    .with_graceful_shutdown(async {
                        let _ = rx.await;
                    })
                    .await;
            }),
            None => tokio::spawn(async move {
                let _ = axum::serve(listener, app)
                    .with_graceful_shutdown(async {
                        let _ = rx.await;
                    })
                    .await;
            }),
        };
        Ok(Self {
            addr: bound,
            https,
            token,
            shutdown: Some(tx),
            closing,
            task,
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Whether this listener serves HTTPS (see [`crate::tls`]).
    pub fn https(&self) -> bool {
        self.https
    }

    /// The bearer this listener checks.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// Close the port and end the serve task. The graceful signal lets an
    /// in-flight request finish; the abort is what closes the port, because
    /// axum's graceful shutdown otherwise waits for every keep-alive
    /// connection the phone holds open — the SSE stream never ends on its
    /// own, so without the abort "off" would never come.
    pub async fn stop(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        self.closing.cancel();
        self.task.abort();
        let _ = (&mut self.task).await;
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        self.closing.cancel();
        self.task.abort();
    }
}

fn router(shared: Arc<Shared>) -> Router {
    let api = Router::new()
        .route("/state", get(state))
        .route("/chats", get(chats))
        .route("/projects", get(projects).post(project_new))
        .route("/projects/{id}/open", post(project_open))
        .route("/projects/{id}/rename", post(project_rename))
        .route("/projects/{id}/forget", post(project_forget))
        .route("/projects/{id}/chats", get(project_chats))
        .route(
            "/projects/{pid}/chats/{id}/transcript",
            get(project_transcript),
        )
        .route("/new", post(new_chat))
        .route("/chats/{id}/rename", post(rename))
        .route("/chats/{id}/open", post(open))
        .route("/chats/{id}/transcript", get(transcript))
        .route(
            "/chats/{id}/send",
            post(send_to).layer(DefaultBodyLimit::max(SEND_BODY_LIMIT)),
        )
        .route(
            "/send",
            post(send_active).layer(DefaultBodyLimit::max(SEND_BODY_LIMIT)),
        )
        .route("/approve", post(approve))
        .route("/secret", post(store_secret))
        // Item 1217: the phone's "Also keep it at" after a Bitwarden pick.
        .route("/secret/keep", post(keep_secret))
        // Item 766 part 2: the phone's "From Bitwarden", read on this host.
        .route("/bitwarden/ready", get(bitwarden_ready))
        .route("/bitwarden/search", post(bitwarden_search))
        .route("/bitwarden/store", post(bitwarden_store))
        .route("/cancel", post(cancel))
        .route("/chats/{id}/cancel", post(cancel_chat))
        .route("/events", get(events))
        // Item 246, wave 1: the ONE API (design §4; types in `api`).
        .route("/chats/{id}/act", post(act))
        .route("/chats/{id}/context", get(context).post(edit_context))
        .route("/chats/{id}/media", post(reply_media))
        .route("/chats/{id}/layers", post(layers))
        .route("/chats/{id}/aside", post(aside))
        .route("/chats/{id}/aside/cancel", post(aside_cancel))
        .route("/chats/{id}/asides", get(asides))
        .route("/chats/{id}/pending-changes", post(pending_changes))
        .route("/chats/{id}/pending-changes/drop", post(drop_change))
        .route("/rail", get(rail).post(set_rail))
        .route("/running", get(running))
        .route("/usage", get(usage))
        .route("/cache-rates", get(cache_rates))
        .route("/search", get(search))
        .route("/notes", get(notes_list))
        .route(
            "/notes/{scope}/{*name}",
            get(note_read).put(note_write).delete(note_delete),
        )
        .route("/dream", post(dream))
        .route("/capture", post(capture))
        // A file a reply sent (nightshift backlog 343): the chip's tap.
        .route("/sent-files/{id}/{name}", get(sent_file))
        .route("/listen", post(listen))
        .route("/listen/brief", post(listen_brief))
        .merge(nightshift_routes::router())
        .merge(feedback_routes::router())
        // Item 808: Home's sources on this Mac (status, and ask the Mac).
        .merge(home_routes::router())
        .merge(ref_routes::router())
        .merge(push_routes::router())
        .merge(rules_routes::router())
        .merge(saved_prompt_routes::router())
        .merge(job_routes::router())
        // Item 744: Siri / Action Button Shortcuts (plain-text answers).
        .merge(shortcut_routes::router())
        // Item 1075: the phone page's toasts, into the Mac's toast log.
        .merge(toast_routes::router())
        // Item 1278b: the batches a chat started, and their Stop.
        .merge(batch_routes::router())
        // Item 763 H8: the phone's Home screen and `GET /shortcut/needs`.
        .merge(home_phone_routes::router())
        .merge(sync_routes::router(shared.host.sync()))
        // Item 1063b: the warm kits of Mac chats, beside the sync routes.
        .merge(warm_routes::router(shared.host.sync()))
        .merge(warm_compact_routes::router(shared.host.sync()))
        // An explicit fallback so the bearer layer below covers a miss
        // too: without one an unknown `/api` path fell through to the
        // outer router's 404 *before* the token check, which let a caller
        // with no token tell a real route (401) from a missing one (404)
        // — a map of the API for free (review 2026-09-17, reviewer A).
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(middleware::from_fn_with_state(
            shared.clone(),
            require_token,
        ))
        // Outside the bearer check, so a preflight passes without the
        // token and a 401 still carries the header the caller can read.
        .layer(middleware::from_fn(cors));
    Router::new()
        .route("/", get(page))
        .route("/remote.html", get(page))
        .route("/assets/{*path}", get(asset_under_assets))
        .route("/remote/{*path}", get(asset_under_remote))
        // 321: where iOS looks for a Home Screen icon when the page's own
        // links are not used; no token, like the page.
        .route("/apple-touch-icon.png", get(touch_icon))
        .route("/apple-touch-icon-precomposed.png", get(touch_icon))
        // 739: the push service worker, at the root so its scope is the
        // whole page (a worker under `/remote/` could only control that
        // path); no token, like the page — it holds none and reads none.
        .route("/push-sw.js", get(push_worker))
        // Outside the bearer layer: the socket's first frame carries the
        // token (a browser WebSocket cannot send the header), checked
        // before any audio is read (voice_ws.rs).
        .route("/api/voice", get(voice_ws::voice))
        .nest("/api", api)
        .layer(middleware::from_fn(mark_used))
        .with_state(shared)
}

/// When this listener was last used, in Unix seconds (0: not yet) — item
/// 781: `nightloom serve --idle-exit` on the away server stops itself
/// after a quiet spell. One listener per `serve` process.
static LAST_USED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// When the listener was last used: any request but a bare `GET /`, which
/// is Fly's health check (the knock asks for `/?wake=job`).
pub fn last_used() -> Option<chrono::DateTime<chrono::Utc>> {
    match LAST_USED.load(std::sync::atomic::Ordering::Relaxed) {
        0 => None,
        s => chrono::DateTime::from_timestamp(s, 0),
    }
}

/// Whether a request counts as use (item 781). Pure.
pub fn counts_as_use(path: &str, query: Option<&str>) -> bool {
    path != "/" || query.is_some_and(|q| !q.is_empty())
}

async fn mark_used(req: Request, next: Next) -> Response {
    if counts_as_use(req.uri().path(), req.uri().query()) {
        LAST_USED.store(
            chrono::Utc::now().timestamp(),
            std::sync::atomic::Ordering::Relaxed,
        );
    }
    next.run(req).await
}

/// Cross-origin calls to `/api` (wave 3, A1; blocker 740, its default
/// taken): the page one host serves calls the other host too (the Mac and
/// the away server), so any origin may call — but with **no credentials**:
/// no cookies are read or allowed, and the bearer token stays the only key,
/// so a request without it is 401 whatever page sent it. A preflight
/// (`OPTIONS` with `Origin` and `Access-Control-Request-Method`) is
/// answered 204 here, before the token check, since a browser never sends
/// the token on one; it answers the same for every path, so it maps no
/// routes. Any other `OPTIONS` goes to the token check as before (review
/// 2026-09-17: 401 without the token).
async fn cors(req: Request, next: Next) -> Response {
    let preflight = req.method() == axum::http::Method::OPTIONS
        && req.headers().contains_key(header::ORIGIN)
        && req
            .headers()
            .contains_key(header::ACCESS_CONTROL_REQUEST_METHOD);
    let mut resp = if preflight {
        let mut r = StatusCode::NO_CONTENT.into_response();
        let h = r.headers_mut();
        h.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, PUT, DELETE, OPTIONS"),
        );
        h.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("authorization, content-type"),
        );
        h.insert(
            header::ACCESS_CONTROL_MAX_AGE,
            HeaderValue::from_static("600"),
        );
        r
    } else {
        next.run(req).await
    };
    resp.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    // A page on the other host reads these answer headers too (item 820's
    // media type, item 801's Brief words, item 862's part count); a browser hides from a page any
    // answer header it is not told it may read.
    resp.headers_mut().insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("x-media-type, x-brief-words, x-listen-parts"),
    );
    resp
}

/// `Authorization: Bearer <token>` on every `/api` route, or 401. The page
/// and its files are served without it: the page is not secret and the
/// token reaches the phone through the page's own URL fragment.
async fn require_token(State(shared): State<Arc<Shared>>, req: Request, next: Next) -> Response {
    let presented = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .unwrap_or("");
    if !token::matches(&shared.token, presented) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            "the token is missing or wrong — open the link from Settings → Remote again",
        )
            .into_response();
    }
    next.run(req).await
}

fn bad(e: String) -> Response {
    (StatusCode::BAD_REQUEST, e).into_response()
}

/// A host's refusal: 501 when it has no such thing ([`NOT_AVAILABLE`]),
/// 409 with its sentence when it refused this time.
fn refused(e: String) -> Response {
    if e == NOT_AVAILABLE {
        (StatusCode::NOT_IMPLEMENTED, e).into_response()
    } else {
        (StatusCode::CONFLICT, e).into_response()
    }
}

/// `Ok` as 200 with the JSON body, `Err` as [`refused`].
fn answer<T: Serialize>(r: Result<T, String>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => refused(e),
    }
}

/// `Ok(())` as 204, `Err` as [`refused`].
fn done(r: Result<(), String>) -> Response {
    match r {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => refused(e),
    }
}

/// The state, and what this host serves (item 246: `features`). The
/// listener names `nightshift` itself, while the host has a Nightshift
/// project, so the list cannot claim routes that would answer 501.
async fn state(State(shared): State<Arc<Shared>>) -> Json<StateReply> {
    let mut state = shared.host.state().await;
    state.voice = shared.host.voice().map(|v| v.info());
    let mut features = shared.host.features();
    features.retain(|f| f != api::feature::NIGHTSHIFT);
    if !shared.host.nightshift_roots().await.is_empty() {
        features.push(api::feature::NIGHTSHIFT.to_string());
    }
    // 739: named by the listener too, only while the host has push.
    features.retain(|f| f != api::feature::PUSH);
    if shared.host.push().is_some() {
        features.push(api::feature::PUSH.to_string());
    }
    // 746: the same for the jobs.
    features.retain(|f| f != api::feature::JOBS);
    if shared.host.jobs().is_some() {
        features.push(api::feature::JOBS.to_string());
    }
    Json(StateReply {
        state,
        features,
        host: shared.host.kind().to_string(),
        palette: shared.host.palette().await,
        look: shared.host.look().await,
        limit_pause: shared.host.limit_pause().await,
    })
}

/// A dream or a capture started: 202 `{status: "started"}`.
fn started(r: Result<(), String>) -> Response {
    match r {
        Ok(()) => (
            StatusCode::ACCEPTED,
            Json(PassStarted {
                status: "started".into(),
            }),
        )
            .into_response(),
        Err(e) => refused(e),
    }
}

async fn dream(State(shared): State<Arc<Shared>>) -> Response {
    started(shared.host.dream().await)
}

async fn capture(State(shared): State<Arc<Shared>>) -> Response {
    started(shared.host.capture().await)
}

async fn chats(State(shared): State<Arc<Shared>>) -> Response {
    match shared.host.chats(None).await {
        Ok(rows) => Json(with_started_by(rows)).into_response(),
        Err(e) => bad(e),
    }
}

/// Another project's chats (item 246), for the phone's drawer.
async fn project_chats(State(shared): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    match shared.host.chats(Some(&id)).await {
        Ok(rows) => Json(with_started_by(rows)).into_response(),
        Err(e) => bad(e),
    }
}

async fn projects(State(shared): State<Arc<Shared>>) -> Response {
    match shared.host.projects().await {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => bad(e),
    }
}

/// A new chat (item 246): 202 with `sent`/`queued` as a send, 409 with
/// the desktop's sentence when it could not start one.
async fn new_chat(
    State(shared): State<Arc<Shared>>,
    Json(body): Json<resent::WithNonce<NewChatRequest>>,
) -> Response {
    let resent::WithNonce { req, nonce } = body;
    if req.text.trim().is_empty() {
        return bad("nothing to send".into());
    }
    if let Some(again) = answered_before(&shared, "new", nonce.as_deref()) {
        return again;
    }
    let outcome = shared
        .host
        .new_chat(req.project.as_deref(), &req.text)
        .await;
    shared.sends.settle("new", nonce.as_deref(), &outcome);
    match outcome {
        Ok(status) => {
            (StatusCode::ACCEPTED, Json(SendReply { status, chat: None })).into_response()
        }
        Err(e) => (StatusCode::CONFLICT, e).into_response(),
    }
}

/// A resend the listener has seen (wave 4 C1): the first try's answer,
/// or — while the first still runs — "sent", which is what it is doing.
/// `None`: this is the first try, and it runs.
fn answered_before(shared: &Shared, kind: &str, nonce: Option<&str>) -> Option<Response> {
    let status = match shared.sends.claim(kind, nonce) {
        resent::Seen::First => return None,
        resent::Seen::Running => Handed::Sent,
        resent::Seen::Done(status) => status,
    };
    Some((StatusCode::ACCEPTED, Json(SendReply { status, chat: None })).into_response())
}

async fn rename(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(req): Json<RenameRequest>,
) -> Response {
    if req.title.trim().is_empty() {
        return bad("a name cannot be empty".into());
    }
    let project = req.project.as_deref().filter(|p| !p.is_empty());
    match shared.host.rename_in(project, &id, req.title.trim()).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::CONFLICT, e).into_response(),
    }
}

async fn open(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    // No body (a page from before item 300) or an unreadable one: no project.
    let req: OpenRequest = serde_json::from_slice(&body).unwrap_or_default();
    let project = req.project.as_deref().filter(|p| !p.is_empty());
    match shared.host.open_in(project, &id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::CONFLICT, e).into_response(),
    }
}

async fn transcript(State(shared): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    match shared.host.transcript(None, &id).await {
        Ok(events) => {
            // 739: the phone read it, so it no longer waits on him.
            seen_on_phone(&shared, &id);
            Json(events).into_response()
        }
        Err(e) => (StatusCode::NOT_FOUND, e).into_response(),
    }
}

/// A file a reply sent (nightshift backlog 343), by the id and name the
/// chip read out of the transcript: the copy in `send_file`'s store, with
/// the bearer check every `/api` route has. Only a copy in a store is
/// served — `locate` refuses an id or name that could walk out of one —
/// and anything else is the same 404 as a missing copy. HTML and SVG go
/// out as downloads, never rendered on this origin, where a script in
/// them could read the page's token.
async fn sent_file(Path((id, name)): Path<(String, String)>) -> Response {
    use crate::tools::send_file;
    let Some(path) = send_file::locate(&id, &name) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let bytes = match tokio::fs::read(&path).await {
        Ok(b) => b,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let mut kind = send_file::media_type(&name);
    if kind.starts_with("text/html") || kind == "image/svg+xml" {
        kind = "application/octet-stream";
    }
    let mut resp = bytes.into_response();
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    h.insert(
        header::HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    // The name for a save, ASCII-safe; the phone names its download itself.
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' {
                c
            } else {
                '_'
            }
        })
        .collect();
    // 343 review (2026-10-12): what is not a type a browser shows safely
    // goes out as an attachment, not `inline` — HTML and SVG among them —
    // and every copy carries a sandbox policy, so a file opened straight
    // from this URL runs no script on the page's origin whatever it is.
    let disposition = if kind == "application/octet-stream" {
        "attachment"
    } else {
        "inline"
    };
    if let Ok(v) = HeaderValue::from_str(&format!("{disposition}; filename=\"{ascii}\"")) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'; img-src 'self' data:; media-src 'self'; style-src 'unsafe-inline'"),
    );
    resp
}

async fn project_transcript(
    State(shared): State<Arc<Shared>>,
    Path((pid, id)): Path<(String, String)>,
) -> Response {
    match shared.host.transcript(Some(&pid), &id).await {
        Ok(events) => {
            seen_on_phone(&shared, &id);
            Json(events).into_response()
        }
        Err(e) => (StatusCode::NOT_FOUND, e).into_response(),
    }
}

async fn send_to(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(req): Json<resent::WithNonce<SendRequest>>,
) -> Response {
    send_impl(&shared, Some(&id), req).await
}

async fn send_active(
    State(shared): State<Arc<Shared>>,
    Json(req): Json<resent::WithNonce<SendRequest>>,
) -> Response {
    send_impl(&shared, None, req).await
}

async fn send_impl(
    shared: &Shared,
    chat: Option<&str>,
    body: resent::WithNonce<SendRequest>,
) -> Response {
    let resent::WithNonce { mut req, nonce } = body;
    // A photo or a document with no caption is a message (item 246); an
    // empty text alone is not.
    if req.text.trim().is_empty() && req.images.is_empty() && req.documents.is_empty() {
        return bad("nothing to send".into());
    }
    // An office file from the phone goes in as its text (item 277): the
    // server has no converter, on the Mac's host or the away one alike.
    crate::attach::normalize_documents(&mut req.documents);
    if let Some(council) = &req.council
        && let Err(e) = council.validate()
    {
        return bad(e.to_string());
    }
    if let Some(again) = answered_before(shared, "send", nonce.as_deref()) {
        return again;
    }
    let project = req.project.clone();
    let outcome = shared.host.send_with(chat, req).await;
    if let (Ok(_), Some(chat)) = (&outcome, chat) {
        seen_on_phone(shared, chat);
    }
    shared.sends.settle("send", nonce.as_deref(), &outcome);
    match outcome {
        // Accepted, not done: the turn runs on the Mac and its progress
        // comes down the event stream; the body says whether it started
        // or waits behind the running turn.
        Ok(status) => {
            let went = match chat {
                Some(c) => shared.host.continued_in(project.as_deref(), c).await,
                None => None,
            };
            (StatusCode::ACCEPTED, Json(SendReply { status, chat: went })).into_response()
        }
        Err(e) => refused(e),
    }
}

async fn approve(State(shared): State<Arc<Shared>>, Json(req): Json<ApproveRequest>) -> Response {
    match shared.host.approve(req).await {
        Ok(()) => StatusCode::OK.into_response(),
        Err(e) => bad(e),
    }
}

/// A secret he typed on the phone's `request_secret` card (nightshift
/// item 766), sent before the card's Allow: kept in its one private file
/// on this host, where the turn runs. The body is never logged or echoed;
/// an error names nothing of the value.
#[derive(Deserialize)]
struct SecretRequest {
    chat: String,
    name: String,
    value: String,
    /// Item 1217: also copy it, from its private file, to this file under
    /// `~/.config/` for good (the card's "Also keep it at", ticked).
    #[serde(default)]
    keep_at: Option<String>,
}

async fn store_secret(Json(req): Json<SecretRequest>) -> Response {
    let store = crate::secret::Store::default();
    if let Err(e) = store.put(&req.chat, &req.name, &req.value) {
        return bad(format!("not kept: {e}"));
    }
    if let Some(keep) = req.keep_at.as_deref().filter(|k| !k.trim().is_empty()) {
        let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
            return bad("stored, but not kept: no home folder".into());
        };
        if let Err(e) = crate::secret::keep_copy(
            &store,
            &req.chat,
            &req.name,
            std::path::Path::new(keep.trim()),
            &home,
        ) {
            return bad(format!(
                "stored, but not kept: {}",
                e.trim_start_matches("Not kept: ")
            ));
        }
    }
    StatusCode::OK.into_response()
}

#[derive(Deserialize)]
struct KeepRequest {
    chat: String,
    name: String,
    path: String,
}

/// Item 1217: copy a value already stored on this host (the phone's
/// Bitwarden pick) to the file under `~/.config/` the model named. The value
/// never comes back.
async fn keep_secret(Json(req): Json<KeepRequest>) -> Response {
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
        return bad("not kept: no home folder".into());
    };
    match crate::secret::keep_copy(
        &crate::secret::Store::default(),
        &req.chat,
        &req.name,
        std::path::Path::new(req.path.trim()),
        &home,
    ) {
        Ok(_) => StatusCode::OK.into_response(),
        Err(e) => bad(format!("not kept: {}", e.trim_start_matches("Not kept: "))),
    }
}

/// Item 766 part 2: whether this host can read from Bitwarden (`bw
/// status` only). The phone cannot hand a session over: a locked vault is
/// unlocked on the Mac's card.
async fn bitwarden_ready() -> Response {
    let vault = crate::bitwarden::Vault::global();
    let ready = tokio::task::spawn_blocking(move || vault.ready())
        .await
        .unwrap_or(crate::bitwarden::Ready::Missing);
    Json(serde_json::json!({ "ready": ready })).into_response()
}

#[derive(Deserialize)]
struct BitwardenSearch {
    query: String,
}

/// Items matching the phone's search: names, a host, field names — never
/// a value.
async fn bitwarden_search(Json(req): Json<BitwardenSearch>) -> Response {
    let vault = crate::bitwarden::Vault::global();
    match tokio::task::spawn_blocking(move || vault.search(&req.query)).await {
        Ok(Ok(items)) => Json(serde_json::json!({ "items": items })).into_response(),
        Ok(Err(e)) => bad(e),
        Err(e) => bad(e.to_string()),
    }
}

#[derive(Deserialize)]
struct BitwardenStore {
    chat: String,
    name: String,
    item_id: String,
    field: String,
    #[serde(default)]
    always_for: Option<String>,
}

/// The phone card's *Use once* / *Always*: the value goes from `bw` to its
/// 0600 file on this host and is never in the answer.
async fn bitwarden_store(Json(req): Json<BitwardenStore>) -> Response {
    let vault = crate::bitwarden::Vault::global();
    let done = tokio::task::spawn_blocking(move || {
        crate::bitwarden::store_from_item(
            &vault,
            &crate::secret::Store::default(),
            crate::project::config_dir().as_deref(),
            &req.chat,
            &req.name,
            &req.item_id,
            &req.field,
            req.always_for.as_deref(),
        )
    })
    .await;
    match done {
        Ok(Ok(())) => StatusCode::OK.into_response(),
        Ok(Err(e)) => bad(e),
        Err(e) => bad(e.to_string()),
    }
}

async fn cancel(State(shared): State<Arc<Shared>>) -> Response {
    match shared.host.cancel(None).await {
        Ok(()) => StatusCode::OK.into_response(),
        Err(e) => bad(e),
    }
}

/// Stop one chat's turn (backlog 159, A3): the chat the phone shows, which
/// need not be the one on the Mac's screen.
async fn cancel_chat(State(shared): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    match shared.host.cancel(Some(&id)).await {
        Ok(()) => StatusCode::OK.into_response(),
        Err(e) => bad(e),
    }
}

// ---- item 246, wave 1: the ONE API ----

/// One action on a chat's log (edit, remove, rewind, fork, delete, …):
/// 200 with the chat now showing and its log, 409 with the sentence, 400
/// for an action no host could take.
async fn act(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(action): Json<ChatAction>,
) -> Response {
    if let Err(e) = action.check() {
        return bad(e);
    }
    answer::<ActReply>(shared.host.act(&id, action).await)
}

#[derive(Deserialize)]
struct MediaRequest {
    path: String,
}

#[derive(Deserialize)]
struct ListenRequest {
    text: String,
    #[serde(default)]
    brief: bool,
    /// Item 862: one part of the reading ([`crate::voice::listen::plan`]),
    /// for a player that starts on the first while the rest are made; the
    /// count rides in `x-listen-parts`. Absent: the whole file, as before.
    #[serde(default)]
    part: Option<usize>,
}

#[derive(Deserialize)]
struct BriefRequest {
    text: String,
}

/// Item 862: the Brief's words alone, `{"words": …}`, so the page can then
/// ask for them read aloud a part at a time.
async fn listen_brief(
    State(shared): State<Arc<Shared>>,
    Json(req): Json<BriefRequest>,
) -> Response {
    match shared.host.brief(&req.text).await {
        Ok(words) => Json(serde_json::json!({ "words": words })).into_response(),
        Err(e) if e == NOT_AVAILABLE => (
            StatusCode::NOT_IMPLEMENTED,
            "Brief is not available on this host".to_string(),
        )
            .into_response(),
        Err(e) => refused(e),
    }
}

/// Item 801: `text` read aloud by this host's Piper voice as one WAV file
/// (the phone plays it in an `<audio>`, which keeps playing with the screen
/// locked); `brief` first rewrites it for the ear. The Brief's words ride
/// in `x-brief-words` (percent-encoded) for the page to show.
async fn listen(State(shared): State<Arc<Shared>>, Json(req): Json<ListenRequest>) -> Response {
    let Some(engine) = shared.host.voice() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            "this host has no voice — run bin/voice-setup.sh on it".to_string(),
        )
            .into_response();
    };
    if let Some(part) = req.part {
        if req.brief {
            return (
                StatusCode::BAD_REQUEST,
                "ask /listen/brief first, then for its words a part at a time".to_string(),
            )
                .into_response();
        }
        return match crate::voice::listen::read_part(&*engine, &req.text, part).await {
            Ok((wav, parts)) => {
                let mut resp = wav.into_response();
                let h = resp.headers_mut();
                h.insert(header::CONTENT_TYPE, HeaderValue::from_static("audio/wav"));
                h.insert(
                    header::HeaderName::from_static("x-listen-parts"),
                    HeaderValue::from(parts),
                );
                resp
            }
            Err(e) => refused(e),
        };
    }
    let text = if req.brief {
        match shared.host.brief(&req.text).await {
            Ok(t) => t,
            Err(e) if e == NOT_AVAILABLE => {
                return (
                    StatusCode::NOT_IMPLEMENTED,
                    "Brief is not available on this host".to_string(),
                )
                    .into_response();
            }
            Err(e) => return refused(e),
        }
    } else {
        req.text
    };
    match crate::voice::listen::read_aloud(&*engine, &text).await {
        Ok(wav) => {
            let mut resp = wav.into_response();
            let h = resp.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static("audio/wav"));
            if req.brief {
                let enc: String = text
                    .bytes()
                    .map(|b| {
                        if b.is_ascii_alphanumeric() || b" -_.~".contains(&b) {
                            (b as char).to_string()
                        } else {
                            format!("%{b:02X}")
                        }
                    })
                    .collect();
                if let Ok(v) = HeaderValue::from_str(&enc) {
                    h.insert(header::HeaderName::from_static("x-brief-words"), v);
                }
            }
            resp
        }
        Err(e) => refused(e),
    }
}

/// Item 820: a picture or a video a reply names, for the phone's strip
/// under the reply. Always bytes as `application/octet-stream`, an
/// attachment, `nosniff` and a sandbox policy — the type the page builds
/// its blob with rides in `x-media-type` — so the URL opened on its own
/// renders nothing and runs nothing (an SVG among them); the page draws
/// it through `<img>` or `<video>`, which never runs a script.
async fn reply_media(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(req): Json<MediaRequest>,
) -> Response {
    match shared.host.reply_media(&id, &req.path).await {
        Ok((kind, bytes)) => {
            let mut resp = bytes.into_response();
            let h = resp.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/octet-stream"),
            );
            h.insert(
                header::HeaderName::from_static("x-content-type-options"),
                HeaderValue::from_static("nosniff"),
            );
            h.insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment"),
            );
            h.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("sandbox; default-src 'none'"),
            );
            if let Ok(v) = HeaderValue::from_str(&kind) {
                h.insert(header::HeaderName::from_static("x-media-type"), v);
            }
            resp
        }
        Err(e) => refused(e),
    }
}

async fn context(State(shared): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    answer(shared.host.context(&id).await)
}

async fn edit_context(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(req): Json<ContextEditRequest>,
) -> Response {
    if req.targets.is_empty() {
        return bad("no items named".into());
    }
    answer(shared.host.edit_context(&id, req.targets, req.remove).await)
}

async fn layers(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(change): Json<LayerChange>,
) -> Response {
    answer(shared.host.layers(&id, change).await)
}

/// An aside asked (item 246, wave 2): 202 with the thread and
/// the exchange's number once it exists, 409 with the sentence, 400 for a
/// question with no words.
async fn aside(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(req): Json<AsideRequest>,
) -> Response {
    if let Err(e) = req.check() {
        return bad(e);
    }
    match shared.host.aside(&id, req).await {
        Ok(started) => (StatusCode::ACCEPTED, Json(started)).into_response(),
        Err(e) => refused(e),
    }
}

/// An aside's running exchange stopped: 204, or 409 with the sentence.
async fn aside_cancel(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(req): Json<AsideCancel>,
) -> Response {
    done(shared.host.aside_cancel(&id, req.seq).await)
}

async fn asides(State(shared): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    answer(shared.host.asides(&id).await)
}

async fn pending_changes(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(req): Json<serde_json::Value>,
) -> Response {
    answer(shared.host.pending_changes(&id, req).await)
}

async fn drop_change(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(req): Json<serde_json::Value>,
) -> Response {
    done(shared.host.drop_change(&id, req).await)
}

async fn rail(State(shared): State<Arc<Shared>>) -> Response {
    answer(shared.host.rail().await)
}

async fn set_rail(State(shared): State<Arc<Shared>>, Json(patch): Json<RailPatch>) -> Response {
    if patch.is_empty() {
        return bad("nothing to change".into());
    }
    answer(shared.host.set_rail(patch).await)
}

async fn running(State(shared): State<Arc<Shared>>) -> Response {
    answer::<Running>(shared.host.running().await)
}

async fn usage(State(shared): State<Arc<Shared>>) -> Response {
    answer::<UsageReply>(shared.host.usage().await)
}

/// `?model=` (required): the cache chip's rates on this host (wave O).
async fn cache_rates(State(shared): State<Arc<Shared>>, uri: Uri) -> Response {
    let model = api::query_param(uri.query(), "model").unwrap_or_default();
    if model.trim().is_empty() {
        return bad("no model named".into());
    }
    answer(shared.host.cache_rates(model.trim()).await)
}

/// `?q=` (required) and `?scope=this|all|notes` (default `all`).
async fn search(State(shared): State<Arc<Shared>>, uri: Uri) -> Response {
    let q = api::query_param(uri.query(), "q").unwrap_or_default();
    if q.trim().is_empty() {
        return bad("nothing to search for".into());
    }
    let scope = api::query_param(uri.query(), "scope").unwrap_or_default();
    let Some(scope) = SearchScope::parse(&scope) else {
        return bad(format!(
            "a search is `this`, `all` or `notes`, not `{scope}`"
        ));
    };
    // Item 1353: `from` — a part of the search, so the phone shows the first hits while the rest is read.
    let from = api::query_param(uri.query(), "from").and_then(|f| f.parse::<usize>().ok());
    answer(shared.host.search(q.trim(), scope, from).await)
}

async fn project_new(
    State(shared): State<Arc<Shared>>,
    Json(req): Json<NewProjectRequest>,
) -> Response {
    if req.name.trim().is_empty() {
        return bad("a project needs a name".into());
    }
    answer(shared.host.project_new(req).await)
}

async fn project_open(State(shared): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    answer(shared.host.project_open(&id).await)
}

async fn project_rename(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    Json(req): Json<ProjectRenameRequest>,
) -> Response {
    if req.name.trim().is_empty() {
        return bad("a name cannot be empty".into());
    }
    answer(shared.host.project_rename(&id, req.name.trim()).await)
}

async fn project_forget(State(shared): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    done(shared.host.project_forget(&id).await)
}

/// A scope the Mac's editor knows, or the 400's sentence.
fn note_scope(scope: &str) -> Result<(), String> {
    if api::NOTE_SCOPES.contains(&scope) {
        Ok(())
    } else {
        Err(format!(
            "`{scope}` is not a notes scope ({})",
            api::NOTE_SCOPES.join(", ")
        ))
    }
}

/// A note's name: a path under its scope, never out of it.
fn note_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.split('/').any(|seg| seg.is_empty() || seg == "..") {
        Err(format!("`{name}` is not a note's name"))
    } else {
        Ok(())
    }
}

/// `?scope=` (default `project`, as the Mac's).
async fn notes_list(State(shared): State<Arc<Shared>>, uri: Uri) -> Response {
    let scope = api::query_param(uri.query(), "scope")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "project".into());
    if let Err(e) = note_scope(&scope) {
        return bad(e);
    }
    let project = note_project(&uri);
    answer(shared.host.notes_list(project.as_deref(), &scope).await)
}

/// `?project=` on a notes route (item 300 B1): the project on the phone's
/// screen, so a note is never read from or written into the host's open
/// project when he is looking at another one.
fn note_project(uri: &Uri) -> Option<String> {
    api::query_param(uri.query(), "project").filter(|s| !s.is_empty())
}

async fn note_read(
    State(shared): State<Arc<Shared>>,
    Path((scope, name)): Path<(String, String)>,
    uri: Uri,
) -> Response {
    if let Err(e) = note_scope(&scope).and_then(|()| note_name(&name)) {
        return bad(e);
    }
    let project = note_project(&uri);
    answer(
        shared
            .host
            .note_read(project.as_deref(), &scope, &name)
            .await
            .map(|text| NoteText { text }),
    )
}

async fn note_write(
    State(shared): State<Arc<Shared>>,
    Path((scope, name)): Path<(String, String)>,
    uri: Uri,
    Json(body): Json<NoteText>,
) -> Response {
    if let Err(e) = note_scope(&scope).and_then(|()| note_name(&name)) {
        return bad(e);
    }
    let project = note_project(&uri);
    done(
        shared
            .host
            .note_write(project.as_deref(), &scope, &name, &body.text)
            .await,
    )
}

async fn note_delete(
    State(shared): State<Arc<Shared>>,
    Path((scope, name)): Path<(String, String)>,
    uri: Uri,
) -> Response {
    if let Err(e) = note_scope(&scope).and_then(|()| note_name(&name)) {
        return bad(e);
    }
    let project = note_project(&uri);
    done(
        shared
            .host
            .note_delete(project.as_deref(), &scope, &name)
            .await,
    )
}

/// The relay as SSE: `event: <name>` / `data: <payload>` per window event,
/// a `hello` first so the phone knows the stream is live, a comment every
/// 15 s so an idle connection is not cut by the phone. A subscriber that
/// falls behind the channel gets a `lagged` event and carries on — the
/// phone re-reads the state and the transcript on it rather than trusting
/// what it missed.
async fn events(
    State(shared): State<Arc<Shared>>,
) -> Sse<impl Stream<Item = Result<SseEvent, std::convert::Infallible>>> {
    let mut rx = shared.host.events();
    let closing = shared.closing.clone();
    let stream = async_stream::stream! {
        yield Ok(SseEvent::default().event("hello").data("{}"));
        loop {
            let next = tokio::select! {
                _ = closing.cancelled() => break,
                next = rx.recv() => next,
            };
            match next {
                Ok(ev) => yield Ok(SseEvent::default().event(ev.name).data(ev.payload)),
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    yield Ok(SseEvent::default().event("lagged").data(n.to_string()));
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    };
    Sse::new(stream).keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(15)))
}

async fn page(State(shared): State<Arc<Shared>>) -> Response {
    serve_asset(&shared, "remote.html", true)
}

async fn asset_under_assets(
    State(shared): State<Arc<Shared>>,
    Path(path): Path<String>,
) -> Response {
    serve_asset(&shared, &format!("assets/{path}"), false)
}

async fn asset_under_remote(
    State(shared): State<Arc<Shared>>,
    Path(path): Path<String>,
) -> Response {
    serve_asset(&shared, &format!("remote/{path}"), false)
}

async fn touch_icon(State(shared): State<Arc<Shared>>) -> Response {
    serve_asset(&shared, TOUCH_ICON, false)
}

/// The push service worker (739): `public/remote/push-sw.js`, served from
/// the root. `serve_asset` marks a `remote/` file `no-cache`, so a new
/// build's worker is picked up at the page's next open.
async fn push_worker(State(shared): State<Arc<Shared>>) -> Response {
    serve_asset(&shared, "remote/push-sw.js", false)
}

/// 739: the phone opened or wrote in `chat` — it stops counting toward the
/// badge. Nothing when the host has no push.
fn seen_on_phone(shared: &Shared, chat: &str) {
    if let Some(p) = shared.host.push() {
        p.seen(chat);
    }
}

/// The 180 px Home Screen icon (321).
const TOUCH_ICON: &str = "remote/apple-touch-icon.png";

/// The type a file is served as, by its name, where the host's own guess
/// is wrong or missing: the desktop's asset resolver called the manifest
/// `text/html` (321, measured over the tailnet), and a manifest iOS cannot
/// read as one is no manifest.
fn type_by_name(path: &str) -> Option<&'static str> {
    match path.rsplit('.').next()? {
        "webmanifest" => Some("application/manifest+json"),
        // 739: a service worker registers only as a script type.
        "js" => Some("text/javascript"),
        "png" => Some("image/png"),
        _ => None,
    }
}

/// Files with a fixed name (not a build's hashed asset), which a new build
/// may change: re-checked rather than kept a year.
fn fixed_name(path: &str) -> bool {
    path.starts_with("remote/")
}

/// A file of the page. Only the three roots above are reachable, so the
/// desktop's own `index.html` and anything else in the bundle stay
/// unserved; a path with `..` in it is refused before the resolver sees it.
fn serve_asset(shared: &Shared, path: &str, is_page: bool) -> Response {
    if path.split('/').any(|seg| seg == "..") {
        return StatusCode::NOT_FOUND.into_response();
    }
    match shared.host.asset(path) {
        Some(asset) => {
            let mut resp = Response::new(Body::from(asset.bytes));
            let headers = resp.headers_mut();
            let mime = type_by_name(path).unwrap_or(&asset.mime);
            if let Ok(v) = HeaderValue::from_str(mime) {
                headers.insert(header::CONTENT_TYPE, v);
            }
            // The page is re-fetched each open so a new build lands; its
            // hashed files can be kept.
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(if is_page || fixed_name(path) {
                    "no-cache"
                } else {
                    "public, max-age=31536000, immutable"
                }),
            );
            resp
        }
        None => (StatusCode::NOT_FOUND, "not part of the phone page").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Item 1016: `home` marks Home on the wire only when true; an older
    /// host's row (no field) reads as not Home.
    #[test]
    fn a_project_row_flags_home_only_when_it_is_home() {
        let row = |home| ProjectRow {
            id: "p".into(),
            name: "n".into(),
            active: false,
            home,
        };
        assert!(serde_json::to_string(&row(false)).is_ok_and(|j| !j.contains("home")));
        assert!(serde_json::to_string(&row(true)).is_ok_and(|j| j.contains("\"home\":true")));
        let old: ProjectRow =
            serde_json::from_str(r#"{"id":"p","name":"n","active":false}"#).unwrap();
        assert!(!old.home);
    }

    /// Item 604: the Home Screen icon's pairing rides a `data:` manifest the
    /// page builds on the phone (`homeScreen.ts`), so no host ever sees it.
    /// The static manifest the hosts serve stays token-free, and neither the
    /// phone listener nor the away server logs a request line (no trace
    /// layer, no request printing) that a token could land in.
    #[test]
    fn remote_home_screen_pairing_never_reaches_a_host_or_a_log() {
        let m: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../apps/desktop/public/remote/manifest.webmanifest"
        ))
        .unwrap();
        assert_eq!(m["start_url"], "/");
        let html = include_str!("../../../../apps/desktop/remote.html");
        assert!(
            !html.contains("rel=\"manifest\""),
            "main.ts adds the manifest link"
        );
        // The needles are built, so this test's own text does not match.
        let needles = [
            ["Trace", "Layer"].concat(),
            ["on_", "request"].concat(),
            ["tracing::", "info!"].concat(),
        ];
        for (name, src) in [
            ("remote/mod.rs", include_str!("mod.rs")),
            ("serve.rs", include_str!("../serve.rs")),
        ] {
            for n in &needles {
                assert!(!src.contains(n.as_str()), "{name} logs requests ({n})");
            }
        }
    }

    /// A host that records what it was asked and answers from fixtures.
    /// The fake's note key for a scope: a named project's notes are kept
    /// apart from the open project's (item 300 B1).
    fn fake_scope(project: Option<&str>, scope: &str) -> String {
        project.map_or_else(|| scope.to_string(), |p| format!("{p}:{scope}"))
    }

    struct FakeHost {
        sent: Mutex<Vec<(Option<String>, String)>>,
        approved: Mutex<Vec<ApproveRequest>>,
        cancelled: Mutex<usize>,
        cancelled_chats: Mutex<Vec<Option<String>>>,
        /// `(project, text)` of each new chat; `(chat, title)` of each
        /// rename; each chat opened; each project whose chats were listed.
        started: Mutex<Vec<(Option<String>, String)>>,
        renamed: Mutex<Vec<(String, String)>>,
        opened: Mutex<Vec<String>>,
        listed: Mutex<Vec<Option<String>>>,
        /// Item 246, wave 1: sends with attachments or a project; each
        /// action by chat; each layer change; the rail; notes by
        /// `(scope, name)`; projects forgotten.
        extras: Mutex<Vec<(Option<String>, SendRequest)>>,
        acted: Mutex<Vec<(String, ChatAction)>>,
        layered: Mutex<Vec<(String, LayerChange)>>,
        rail: Mutex<Rail>,
        notes: Mutex<std::collections::BTreeMap<(String, String), String>>,
        forgotten: Mutex<Vec<String>>,
        tx: broadcast::Sender<Event>,
        /// Wave 5: a scratch copy of the service crate's Nightshift
        /// fixture (never the real repo), and each dream/capture started.
        nightshift: std::path::PathBuf,
        passes: Mutex<Vec<String>>,
    }

    impl FakeHost {
        fn new() -> (Arc<Self>, broadcast::Sender<Event>) {
            let (tx, _) = broadcast::channel(16);
            let host = Arc::new(Self {
                sent: Mutex::new(Vec::new()),
                approved: Mutex::new(Vec::new()),
                cancelled: Mutex::new(0),
                cancelled_chats: Mutex::new(Vec::new()),
                started: Mutex::new(Vec::new()),
                renamed: Mutex::new(Vec::new()),
                opened: Mutex::new(Vec::new()),
                listed: Mutex::new(Vec::new()),
                extras: Mutex::new(Vec::new()),
                acted: Mutex::new(Vec::new()),
                layered: Mutex::new(Vec::new()),
                rail: Mutex::new(Rail {
                    engine: "claude-code".into(),
                    model: "opus".into(),
                    ..Default::default()
                }),
                notes: Mutex::new(
                    [(
                        ("project".to_string(), "plans/today.md".to_string()),
                        "# Today".to_string(),
                    )]
                    .into_iter()
                    .collect(),
                ),
                forgotten: Mutex::new(Vec::new()),
                tx: tx.clone(),
                nightshift: crate::nightshift::testutil::scratch(),
                passes: Mutex::new(Vec::new()),
            });
            (host, tx)
        }
    }

    /// The fixture copy goes with the host.
    impl Drop for FakeHost {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.nightshift);
        }
    }

    #[async_trait::async_trait]
    impl Host for FakeHost {
        async fn state(&self) -> RemoteState {
            RemoteState {
                project: Some("nightloom".into()),
                active_chat: Some("abc".into()),
                busy: false,
                connected: true,
                engine: Some("claude-code".into()),
                pending: vec![serde_json::json!({"id": "t1", "name": "Bash"})],
                voice: None,
                load: None,
            }
        }
        async fn chats(&self, project: Option<&str>) -> Result<Vec<ChatRow>, String> {
            self.listed.lock().unwrap().push(project.map(String::from));
            Ok(vec![ChatRow {
                id: "abc".into(),
                label: "first".into(),
                modified: chrono::Utc::now(),
                user_turns: 2,
                kind: "build".into(),
                mode: "normal".into(),
                last_message: None,
                active: None,
                started_by: None,
            }])
        }
        async fn transcript(
            &self,
            project: Option<&str>,
            id: &str,
        ) -> Result<Vec<SessionEvent>, String> {
            if id == "abc" && matches!(project, None | Some("p2")) {
                Ok(vec![SessionEvent::UserMessage {
                    text: "hello".into(),
                    images: vec![],
                    documents: vec![],
                    spoken: false,
                    at: chrono::Utc::now(),
                }])
            } else {
                Err(format!("no chat {id}"))
            }
        }
        async fn send(&self, chat: Option<&str>, text: &str) -> Result<Handed, String> {
            // The window's three answers, by the text (review 2026-09-17
            // FA2/FA3): refused, queued, or sent.
            if text.contains("refuse me") {
                return Err("the desktop is busy in another chat".into());
            }
            self.sent
                .lock()
                .unwrap()
                .push((chat.map(String::from), text.to_string()));
            Ok(if text.contains("queue me") {
                Handed::Queued
            } else {
                Handed::Sent
            })
        }
        async fn projects(&self) -> Result<Vec<ProjectRow>, String> {
            Ok(vec![
                ProjectRow {
                    id: "p1".into(),
                    name: "nightloom".into(),
                    active: true,
                    home: false,
                },
                ProjectRow {
                    id: "p2".into(),
                    name: "keepsake".into(),
                    active: false,
                    home: false,
                },
            ])
        }
        async fn new_chat(&self, project: Option<&str>, text: &str) -> Result<Handed, String> {
            if text.contains("refuse me") {
                return Err("the desktop is busy in another chat".into());
            }
            self.started
                .lock()
                .unwrap()
                .push((project.map(String::from), text.to_string()));
            Ok(Handed::Sent)
        }
        async fn rename(&self, chat: &str, title: &str) -> Result<(), String> {
            if chat == "running" {
                return Err("that chat is running a turn".into());
            }
            self.renamed
                .lock()
                .unwrap()
                .push((chat.to_string(), title.to_string()));
            Ok(())
        }
        async fn open(&self, chat: &str) -> Result<(), String> {
            self.opened.lock().unwrap().push(chat.to_string());
            Ok(())
        }
        async fn approve(&self, req: ApproveRequest) -> Result<(), String> {
            self.approved.lock().unwrap().push(req);
            Ok(())
        }
        async fn cancel(&self, chat: Option<&str>) -> Result<(), String> {
            *self.cancelled.lock().unwrap() += 1;
            self.cancelled_chats
                .lock()
                .unwrap()
                .push(chat.map(String::from));
            Ok(())
        }
        fn events(&self) -> broadcast::Receiver<Event> {
            self.tx.subscribe()
        }
        fn asset(&self, path: &str) -> Option<Asset> {
            match path {
                "remote.html" => Some(Asset {
                    bytes: b"<!doctype html><title>phone</title>".to_vec(),
                    mime: "text/html".into(),
                }),
                "assets/remote-1.js" => Some(Asset {
                    bytes: b"console.log(1)".to_vec(),
                    mime: "text/javascript".into(),
                }),
                // As the desktop's resolver answered them (321): the
                // manifest's type wrong.
                "remote/manifest.webmanifest" => Some(Asset {
                    bytes: b"{}".to_vec(),
                    mime: "text/html".into(),
                }),
                "remote/apple-touch-icon.png" => Some(Asset {
                    bytes: b"\x89PNG".to_vec(),
                    mime: "image/png".into(),
                }),
                _ => None,
            }
        }

        // ---- item 246, wave 1 ----
        //
        // Each refuses with a sentence on a chat named `running` (or an
        // input the Mac would refuse), as the window would.

        fn features(&self) -> Vec<String> {
            api::feature::ALL.iter().map(|s| s.to_string()).collect()
        }
        /// Item 805: never his real config dir.
        fn feedback_home(&self) -> Option<std::path::PathBuf> {
            Some(self.nightshift.join("feedback-home"))
        }
        /// Item 763 H8: never his real Home folder.
        fn home_config(&self) -> Option<std::path::PathBuf> {
            Some(self.nightshift.join("home-config"))
        }
        /// Item 800: never his real saved prompts.
        fn saved_prompts_home(&self) -> Option<std::path::PathBuf> {
            Some(self.nightshift.join("saved-prompts-home"))
        }
        async fn nightshift_roots(&self) -> Vec<NightshiftProject> {
            crate::nightshift::detect(&self.nightshift)
                .map(|root| NightshiftProject {
                    id: "p1".into(),
                    name: root.config.name.clone(),
                    root,
                })
                .into_iter()
                .collect()
        }
        async fn palette(&self) -> Option<String> {
            Some("C".into())
        }
        async fn look(&self) -> Option<String> {
            Some("classic".into())
        }
        async fn limit_pause(&self) -> Option<LimitPause> {
            Some(LimitPause {
                chat: Some("abc".into()),
                resets_at: Some(1_789_714_200),
                window: Some("five_hour".into()),
                text: "You've hit your session limit".into(),
                subagents: vec![],
                resume_at: None,
                paused_at: Some(1_789_696_200),
                agents: vec![],
                sends: None,
                moved_from: None,
            })
        }
        async fn dream(&self) -> Result<(), String> {
            let mut p = self.passes.lock().unwrap();
            if p.iter().any(|x| x == "dream") {
                return Err("a dream is already running".into());
            }
            p.push("dream".into());
            Ok(())
        }
        async fn capture(&self) -> Result<(), String> {
            self.passes.lock().unwrap().push("capture".into());
            Ok(())
        }
        async fn send_with(&self, chat: Option<&str>, req: SendRequest) -> Result<Handed, String> {
            if req.is_plain() {
                return self.send(chat, &req.text).await;
            }
            if chat == Some("running") {
                return Err("a turn is running in the chat the Mac has open".into());
            }
            self.extras
                .lock()
                .unwrap()
                .push((chat.map(String::from), req));
            Ok(Handed::Sent)
        }
        async fn act(&self, chat: &str, action: ChatAction) -> Result<ActReply, String> {
            if chat == "running" {
                return Err("a turn is running in that chat — stop it first".into());
            }
            self.acted
                .lock()
                .unwrap()
                .push((chat.to_string(), action.clone()));
            Ok(ActReply {
                chat: match action {
                    ChatAction::Fork { .. } => "forked".into(),
                    _ => chat.to_string(),
                },
                events: self.transcript(None, "abc").await?,
                note: None,
            })
        }
        async fn context(&self, chat: &str) -> Result<ContextReply, String> {
            if chat == "running" {
                return Err("a turn is running in that chat".into());
            }
            Ok(ContextReply {
                view: empty_view(),
                layers: serde_json::json!({"off": []}),
                pending: serde_json::Value::Null,
            })
        }
        async fn edit_context(
            &self,
            chat: &str,
            targets: Vec<usize>,
            remove: bool,
        ) -> Result<nightloom_core::context::WireView, String> {
            if chat == "running" {
                return Err("a turn is running in that chat".into());
            }
            // The fake's tell: the view counts the items it hid.
            let mut view = empty_view();
            view.totals.unestimated = if remove { targets.len() } else { 0 };
            Ok(view)
        }
        async fn layers(&self, chat: &str, change: LayerChange) -> Result<ContextReply, String> {
            if chat == "running" {
                return Err("a turn is running in that chat".into());
            }
            self.layered
                .lock()
                .unwrap()
                .push((chat.to_string(), change));
            self.context(chat).await
        }
        async fn rail(&self) -> Result<Rail, String> {
            Ok(self.rail.lock().unwrap().clone())
        }
        async fn set_rail(&self, patch: RailPatch) -> Result<Rail, String> {
            if patch.engine.as_deref().is_some_and(|e| e == "bogus") {
                return Err("there is no engine called bogus".into());
            }
            let mut rail = self.rail.lock().unwrap();
            if let Some(m) = patch.model {
                rail.model = m;
            }
            if let Some(e) = patch.effort {
                rail.effort = e;
            }
            Ok(rail.clone())
        }
        async fn aside(&self, chat: &str, req: AsideRequest) -> Result<AsideStarted, String> {
            if chat == "running" {
                return Err("an aside runs on the Claude Code engine".into());
            }
            Ok(AsideStarted {
                chat: chat.into(),
                thread: req.thread.unwrap_or(1),
                seq: Some(7),
            })
        }
        async fn aside_cancel(&self, _chat: &str, seq: u64) -> Result<(), String> {
            if seq == 7 {
                Ok(())
            } else {
                Err("that aside is not answering".into())
            }
        }
        async fn asides(&self, chat: &str) -> Result<Vec<serde_json::Value>, String> {
            Ok(vec![
                serde_json::json!({ "id": 1, "open": true, "chat": chat }),
            ])
        }
        async fn running(&self) -> Result<Running, String> {
            Ok(Running {
                chats: vec![api::RunningChat {
                    chat: Some("abc".into()),
                    project: Some("p1".into()),
                    title: "first".into(),
                    since: Some(1_790_000_000_000),
                    on_screen: true,
                    waiting: 0,
                }],
                ..Default::default()
            })
        }
        async fn usage(&self) -> Result<UsageReply, String> {
            Ok(UsageReply {
                plan: crate::plan_usage::PlanUsage {
                    five_hour: Some(12),
                    source: "cli-cache".into(),
                    ..Default::default()
                },
                ledger: serde_json::Value::Null,
                pace: serde_json::Value::Null,
                engines: serde_json::Value::Null,
            })
        }
        async fn cache_rates(
            &self,
            model: &str,
        ) -> Result<Option<crate::usage::CacheRates>, String> {
            // A model with a figure, one without, and a failed read.
            match model {
                "claude-opus-5-5" => Ok(Some(crate::usage::CacheRates {
                    model: model.into(),
                    read: 0.5,
                    write_1h: 10.0,
                    write_5m: 6.25,
                    source: "rates",
                    pings: 0,
                    ratio_from: None,
                })),
                "broken" => Err("reading the cache rates failed".into()),
                _ => Ok(None),
            }
        }
        async fn search(
            &self,
            q: &str,
            scope: SearchScope,
            from: Option<usize>,
        ) -> Result<crate::store::search::SearchResult, String> {
            if scope == SearchScope::This && q == "nothing open" {
                return Err("no project is open".into());
            }
            // Item 1353: a part's `from` comes through; the fake answers the next one up to 2.
            Ok(crate::store::search::SearchResult {
                matches: q.len(),
                next: from.filter(|f| *f < 2).map(|f| f + 1),
                ..Default::default()
            })
        }
        async fn project_new(&self, req: NewProjectRequest) -> Result<ProjectRow, String> {
            if req.name == "nightloom" {
                return Err("a project called nightloom exists".into());
            }
            Ok(ProjectRow {
                id: "p3".into(),
                name: req.name,
                active: false,
                home: false,
            })
        }
        async fn project_open(&self, id: &str) -> Result<ProjectRow, String> {
            if id != "p2" {
                return Err(format!("no project {id}"));
            }
            Ok(ProjectRow {
                id: id.into(),
                name: "keepsake".into(),
                active: true,
                home: false,
            })
        }
        async fn project_rename(&self, id: &str, name: &str) -> Result<ProjectRow, String> {
            if id != "p2" {
                return Err(format!("no project {id}"));
            }
            Ok(ProjectRow {
                id: id.into(),
                name: name.into(),
                active: false,
                home: false,
            })
        }
        async fn project_forget(&self, id: &str) -> Result<(), String> {
            if id == "p1" {
                return Err("close the project before forgetting it".into());
            }
            self.forgotten.lock().unwrap().push(id.to_string());
            Ok(())
        }
        async fn notes_list(
            &self,
            project: Option<&str>,
            scope: &str,
        ) -> Result<Vec<crate::project::Note>, String> {
            let scope = fake_scope(project, scope);
            Ok(self
                .notes
                .lock()
                .unwrap()
                .iter()
                .filter(|((s, _), _)| *s == scope)
                .map(|((_, name), text)| crate::project::Note {
                    name: name.clone(),
                    bytes: text.len() as u64,
                    modified: chrono::Utc::now(),
                    summary: text.lines().next().map(String::from),
                    kind: None,
                })
                .collect())
        }
        async fn note_read(
            &self,
            project: Option<&str>,
            scope: &str,
            name: &str,
        ) -> Result<String, String> {
            self.notes
                .lock()
                .unwrap()
                .get(&(fake_scope(project, scope), name.to_string()))
                .cloned()
                .ok_or_else(|| format!("no note {name}"))
        }
        async fn note_write(
            &self,
            project: Option<&str>,
            scope: &str,
            name: &str,
            text: &str,
        ) -> Result<(), String> {
            self.notes.lock().unwrap().insert(
                (fake_scope(project, scope), name.to_string()),
                text.to_string(),
            );
            Ok(())
        }
        async fn note_delete(
            &self,
            project: Option<&str>,
            scope: &str,
            name: &str,
        ) -> Result<(), String> {
            self.notes
                .lock()
                .unwrap()
                .remove(&(fake_scope(project, scope), name.to_string()))
                .map(|_| ())
                .ok_or_else(|| format!("no note {name}"))
        }
    }

    fn empty_view() -> nightloom_core::context::WireView {
        serde_json::from_value(serde_json::json!({
            "system": [], "system_text": null, "messages": [],
            "totals": {"tokens": 0, "bytes": 0, "unestimated": 0},
            "context_limit": null
        }))
        .unwrap()
    }

    /// A host from before wave 1: only the required methods, every new
    /// one left to its default — what the away server's headless host is
    /// until it adopts them.
    struct BareHost(Arc<FakeHost>);

    #[async_trait::async_trait]
    impl Host for BareHost {
        async fn state(&self) -> RemoteState {
            self.0.state().await
        }
        async fn chats(&self, project: Option<&str>) -> Result<Vec<ChatRow>, String> {
            self.0.chats(project).await
        }
        async fn projects(&self) -> Result<Vec<ProjectRow>, String> {
            self.0.projects().await
        }
        async fn transcript(
            &self,
            project: Option<&str>,
            id: &str,
        ) -> Result<Vec<SessionEvent>, String> {
            self.0.transcript(project, id).await
        }
        async fn send(&self, chat: Option<&str>, text: &str) -> Result<Handed, String> {
            self.0.send(chat, text).await
        }
        async fn new_chat(&self, project: Option<&str>, text: &str) -> Result<Handed, String> {
            self.0.new_chat(project, text).await
        }
        async fn rename(&self, chat: &str, title: &str) -> Result<(), String> {
            self.0.rename(chat, title).await
        }
        async fn open(&self, chat: &str) -> Result<(), String> {
            self.0.open(chat).await
        }
        async fn approve(&self, req: ApproveRequest) -> Result<(), String> {
            self.0.approve(req).await
        }
        async fn cancel(&self, chat: Option<&str>) -> Result<(), String> {
            self.0.cancel(chat).await
        }
        fn events(&self) -> broadcast::Receiver<Event> {
            self.0.events()
        }
        fn asset(&self, path: &str) -> Option<Asset> {
            self.0.asset(path)
        }
    }

    /// Item 993f: the Mac's card runner as a stub — never a connector. Each
    /// call it was asked to run is counted; an item id starting `unknown`
    /// answers as a mail let through with no success back.
    struct RefHost {
        inner: Arc<FakeHost>,
        ran: Mutex<Vec<(String, String)>>,
        /// Item 993g: the allowed phones, in memory (never the Keychain).
        keys: Arc<crate::phone_keys::Keys>,
        /// The asks the Mac was told to show.
        asks: Mutex<Vec<String>>,
    }

    impl RefHost {
        /// A phone he allowed: the ask, then what the Mac window's own
        /// command does on his Allow click.
        fn allowed_phone(&self) -> crate::phone_keys::test_phone::Phone {
            let p = crate::phone_keys::test_phone::Phone::new();
            let now = chrono::Utc::now();
            let (_, ask) = self.keys.ask(&p.public(), "iPhone · Safari", now).unwrap();
            self.keys.allow(&p.id(), &ask.unwrap().code, now).unwrap();
            p
        }
    }

    /// The phone's signature for the tap `/tap` answered with.
    fn ref_sig(p: &crate::phone_keys::test_phone::Phone, t: &serde_json::Value) -> String {
        p.sign(&crate::phone_keys::tap_message(
            t["tap"].as_str().unwrap(),
            t["challenge"].as_str().unwrap(),
        ))
    }

    #[async_trait::async_trait]
    impl Host for RefHost {
        async fn state(&self) -> RemoteState {
            self.inner.state().await
        }
        async fn chats(&self, project: Option<&str>) -> Result<Vec<ChatRow>, String> {
            self.inner.chats(project).await
        }
        async fn projects(&self) -> Result<Vec<ProjectRow>, String> {
            self.inner.projects().await
        }
        async fn transcript(
            &self,
            project: Option<&str>,
            id: &str,
        ) -> Result<Vec<SessionEvent>, String> {
            self.inner.transcript(project, id).await
        }
        async fn send(&self, chat: Option<&str>, text: &str) -> Result<Handed, String> {
            self.inner.send(chat, text).await
        }
        async fn new_chat(&self, project: Option<&str>, text: &str) -> Result<Handed, String> {
            self.inner.new_chat(project, text).await
        }
        async fn rename(&self, chat: &str, title: &str) -> Result<(), String> {
            self.inner.rename(chat, title).await
        }
        async fn open(&self, chat: &str) -> Result<(), String> {
            self.inner.open(chat).await
        }
        async fn approve(&self, req: ApproveRequest) -> Result<(), String> {
            self.inner.approve(req).await
        }
        async fn cancel(&self, chat: Option<&str>) -> Result<(), String> {
            self.inner.cancel(chat).await
        }
        fn events(&self) -> broadcast::Receiver<Event> {
            self.inner.events()
        }
        fn asset(&self, path: &str) -> Option<Asset> {
            self.inner.asset(path)
        }
        fn home_config(&self) -> Option<std::path::PathBuf> {
            self.inner.home_config()
        }
        fn ref_acts(&self) -> bool {
            true
        }
        fn phone_keys(&self) -> Option<Arc<crate::phone_keys::Keys>> {
            Some(self.keys.clone())
        }
        fn phone_key_asked(&self, ask: &crate::phone_keys::Asked) {
            self.asks.lock().unwrap().push(ask.code.clone());
        }
        async fn ref_act(
            &self,
            item: crate::ref_action::Item,
            act: crate::ref_action::Act,
        ) -> Result<crate::ref_action::Receipt, String> {
            let what = match &act {
                crate::ref_action::Act::Send { body, .. } => format!("send:{body}"),
                crate::ref_action::Act::Rsvp { answer, .. } => format!("rsvp:{answer}"),
                crate::ref_action::Act::SaveDraft { .. } => "draft".into(),
                crate::ref_action::Act::NewSend { body, .. } => format!("new:{body}"),
                crate::ref_action::Act::NewDraft { .. } => "new-draft".into(),
            };
            self.ran.lock().unwrap().push((item.id.clone(), what));
            Ok(crate::ref_action::Receipt {
                outcome: if item.id.starts_with("unknown") {
                    "unknown"
                } else {
                    "done"
                },
                text: "Sent to client@co.example".into(),
            })
        }
    }

    async fn ref_up() -> (Server, Arc<RefHost>, String) {
        let (inner, _tx) = FakeHost::new();
        let host = Arc::new(RefHost {
            inner,
            ran: Mutex::new(Vec::new()),
            keys: Arc::new(crate::phone_keys::Keys::new(Box::<
                crate::phone_keys::MemoryStore,
            >::default())),
            asks: Mutex::new(Vec::new()),
        });
        let token = token::generate();
        let server =
            Server::start_for_test("127.0.0.1:0".parse().unwrap(), token.clone(), host.clone())
                .await
                .unwrap();
        (server, host, token)
    }

    fn ref_mail(id: &str) -> serde_json::Value {
        serde_json::json!({ "kind": "email", "id": id, "src": "claude.ai Gmail 2117773e", "name": "Speaker confirmation" })
    }
    fn ref_reply(body: &str) -> serde_json::Value {
        serde_json::json!({ "type": "send", "mode": "reply", "to": "Client Co", "body": body,
            "recipients": { "to": ["client@co.example"], "cc": [] } })
    }

    /// Item 993f (blocker 2304): the listener runs no card action without a
    /// tap of his minted for exactly it — none, a made-up one, one for other
    /// words, one let go before the hold ended, one he undid, one spent.
    #[tokio::test]
    async fn the_listener_refuses_a_send_without_a_pass_minted_from_his_tap() {
        let (server, host, token) = ref_up().await;
        let base = format!("http://{}/api/home/ref", server.addr());
        let c = client();
        let id = format!("m-{}", uuid::Uuid::new_v4().simple());
        let item = ref_mail(&id);
        let reply = ref_reply("Yes, Thursday works.");
        let phone = host.allowed_phone();
        // No tap, and a made-up one.
        for tap in [serde_json::Value::Null, serde_json::json!("made-up")] {
            let (status, v) = post_json(
                &c,
                format!("{base}/act"),
                &token,
                serde_json::json!({ "tap": tap, "item": item, "act": reply }),
            )
            .await;
            assert_eq!(status, 403, "{v}");
        }
        // His tap for these words; let go at once (the hold has not ended).
        let (status, t) = post_json(
            &c,
            format!("{base}/tap"),
            &token,
            serde_json::json!({ "item": item, "act": reply, "key": phone.id() }),
        )
        .await;
        assert_eq!(status, 200, "{t}");
        assert_eq!(t["hold_ms"], 5000);
        let tap = t["tap"].as_str().unwrap().to_string();
        // Every let-go below carries his phone's signature, so each refusal
        // is the tap rule's own (993g's are tested beside this).
        let sig = ref_sig(&phone, &t);
        let (status, _) = post_json(
            &c,
            format!("{base}/act"),
            &token,
            serde_json::json!({ "tap": tap, "item": item, "act": reply, "sig": sig }),
        )
        .await;
        assert_eq!(status, 403, "before the hold ended");
        // Other words under his tap.
        let (status, _) = post_json(
            &c,
            format!("{base}/act"),
            &token,
            serde_json::json!({ "tap": tap, "item": item, "act": ref_reply("Yes, Friday works."), "sig": sig }),
        )
        .await;
        assert_eq!(status, 403, "not what he tapped");
        // A second tap for the item while his is held.
        let (status, _) = post_json(
            &c,
            format!("{base}/tap"),
            &token,
            serde_json::json!({ "item": item, "act": reply, "key": phone.id() }),
        )
        .await;
        assert_eq!(status, 403, "one hold per item");
        // His Undo: the tap goes, and nothing can use it afterwards.
        let (status, _) = post_json(
            &c,
            format!("{base}/undo"),
            &token,
            serde_json::json!({ "tap": tap }),
        )
        .await;
        assert_eq!(status, 204);
        let (status, _) = post_json(
            &c,
            format!("{base}/act"),
            &token,
            serde_json::json!({ "tap": tap, "item": item, "act": reply, "sig": sig }),
        )
        .await;
        assert_eq!(status, 403, "undone");
        assert!(
            host.ran.lock().unwrap().is_empty(),
            "nothing ran: {:?}",
            host.ran.lock().unwrap()
        );
        server.stop().await;
    }

    /// Item 993f: an answer to an invitation from the phone runs once on its
    /// tap; the same tap again runs nothing.
    #[tokio::test]
    async fn a_phone_rsvp_runs_once_on_its_tap() {
        let (server, host, token) = ref_up().await;
        let base = format!("http://{}/api/home/ref", server.addr());
        let c = client();
        let id = format!("e-{}", uuid::Uuid::new_v4().simple());
        let item = serde_json::json!({ "kind": "event", "id": id, "src": "claude.ai Google Calendar", "name": "COAST Meeting" });
        let act = serde_json::json!({ "type": "rsvp", "answer": "accepted", "note": "" });
        let phone = host.allowed_phone();
        let (status, t) = post_json(
            &c,
            format!("{base}/tap"),
            &token,
            serde_json::json!({ "item": item, "act": act, "key": phone.id() }),
        )
        .await;
        assert_eq!(status, 200, "{t}");
        assert_eq!(t["hold_ms"], 0);
        let body = serde_json::json!({ "tap": t["tap"], "item": item, "act": act, "sig": ref_sig(&phone, &t) });
        let (status, r) = post_json(&c, format!("{base}/act"), &token, body.clone()).await;
        assert_eq!(status, 200, "{r}");
        assert_eq!(r["outcome"], "done");
        let (status, _) = post_json(&c, format!("{base}/act"), &token, body).await;
        assert_eq!(status, 403, "a tap is one press");
        assert_eq!(
            *host.ran.lock().unwrap(),
            vec![(id, "rsvp:accepted".to_string())]
        );
        server.stop().await;
    }

    /// Item 993f: a mail whose fate is unknown locks Send for the item on
    /// both screens until he says he checked.
    #[tokio::test]
    async fn an_unknown_outcome_locks_the_item_until_he_checked() {
        let (server, _host, token) = ref_up().await;
        let base = format!("http://{}/api/home/ref", server.addr());
        let c = client();
        let id = format!("unknown-{}", uuid::Uuid::new_v4().simple());
        let key = format!("email:claude.ai Gmail 2117773e:{id}");
        let config = _host.home_config().unwrap();
        crate::ref_gate::maybe_mark(&config, &key, "It may have gone.");
        let (status, v) = post_json(
            &c,
            format!("{base}/lock"),
            &token,
            serde_json::json!({ "key": key }),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v["maybe"], "It may have gone.");
        // A new tap for a mail on a locked item is refused.
        let (status, _) = post_json(
            &c,
            format!("{base}/tap"),
            &token,
            serde_json::json!({ "item": ref_mail(&id), "act": ref_reply("again"), "key": _host.allowed_phone().id() }),
        )
        .await;
        assert_eq!(status, 403);
        // Review 2026-11-27 finding 3: the bearer alone clears nothing —
        // not bare, not with a made-up challenge, not with a phone he never
        // allowed, not with his phone's signature over another item.
        let phone = _host.allowed_phone();
        let stranger = crate::phone_keys::test_phone::Phone::new();
        let challenge = |who: String| {
            let (c, base, token) = (c.clone(), base.clone(), token.clone());
            let key = key.clone();
            async move {
                let (status, v) = post_json(
                    &c,
                    format!("{base}/checking"),
                    &token,
                    serde_json::json!({ "key": key, "phone": who }),
                )
                .await;
                (
                    status,
                    v["challenge"].as_str().unwrap_or_default().to_string(),
                )
            }
        };
        assert_eq!(
            challenge(stranger.id()).await.0,
            403,
            "not an allowed phone"
        );
        let (_, ch) = challenge(phone.id()).await;
        let other = crate::phone_keys::checked_message("email:other", &ch);
        for body in [
            serde_json::json!({ "key": key }),
            serde_json::json!({ "key": key, "phone": phone.id(), "challenge": "made-up",
                "sig": phone.sign(&crate::phone_keys::checked_message(&key, "made-up")) }),
            serde_json::json!({ "key": key, "phone": phone.id(), "challenge": ch, "sig": phone.sign(&other) }),
        ] {
            let (status, v) = post_json(&c, format!("{base}/checked"), &token, body).await;
            assert_eq!(status, 403, "{v}");
        }
        let (_, ch) = challenge(phone.id()).await;
        let (status, _) = post_json(
            &c,
            format!("{base}/checked"),
            &token,
            serde_json::json!({ "key": key, "phone": phone.id(), "challenge": ch,
                "sig": stranger.sign(&crate::phone_keys::checked_message(&key, &ch)) }),
        )
        .await;
        assert_eq!(status, 403, "another key's signature");
        // A mark over the bearer only adds; the lock still stands.
        let (_, v) = post_json(
            &c,
            format!("{base}/lock"),
            &token,
            serde_json::json!({ "key": key, "mark": "" }),
        )
        .await;
        assert_eq!(v["maybe"], "It may have gone.", "{v}");
        // His allowed phone's own signature over this item and a fresh challenge.
        let (_, ch) = challenge(phone.id()).await;
        let body = serde_json::json!({ "key": key, "phone": phone.id(), "challenge": ch,
            "sig": phone.sign(&crate::phone_keys::checked_message(&key, &ch)) });
        let (status, _) = post_json(&c, format!("{base}/checked"), &token, body.clone()).await;
        assert_eq!(status, 204);
        let (_, v) = post_json(
            &c,
            format!("{base}/lock"),
            &token,
            serde_json::json!({ "key": key }),
        )
        .await;
        assert!(v["maybe"].is_null(), "{v}");
        // The same signed check again is spent.
        crate::ref_gate::maybe_mark(&config, &key, "It may have gone.");
        let (status, _) = post_json(&c, format!("{base}/checked"), &token, body).await;
        assert_eq!(status, 403, "a challenge is one check");
        server.stop().await;
    }

    /// Review 2026-11-27 finding 1: over the listener a bearer gets one new
    /// ask a minute (429 after), and the waiting ask is never pushed out.
    #[tokio::test]
    async fn asks_over_the_listener_are_rate_limited_and_never_push_one_out() {
        let (server, host, token) = ref_up().await;
        let base = format!("http://{}/api/home/ref", server.addr());
        let c = client();
        let mine = crate::phone_keys::test_phone::Phone::new();
        let (status, v) = post_json(
            &c,
            format!("{base}/enroll"),
            &token,
            serde_json::json!({ "public": mine.public(), "name": "iPhone · Safari" }),
        )
        .await;
        assert_eq!(status, 200, "{v}");
        for _ in 0..5 {
            let spam = crate::phone_keys::test_phone::Phone::new();
            let (status, _) = post_json(
                &c,
                format!("{base}/enroll"),
                &token,
                serde_json::json!({ "public": spam.public(), "name": "iPhone · Home Screen app" }),
            )
            .await;
            assert_eq!(status, 429);
        }
        let waiting = host.keys.asked(chrono::Utc::now());
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].id, mine.id());
        assert_eq!(host.asks.lock().unwrap().len(), 1, "the Mac was told once");
        server.stop().await;
    }

    fn ref_event(id: &str) -> serde_json::Value {
        serde_json::json!({ "kind": "event", "id": id, "src": "claude.ai Google Calendar", "name": "COAST Meeting" })
    }
    fn ref_rsvp() -> serde_json::Value {
        serde_json::json!({ "type": "rsvp", "answer": "accepted", "note": "" })
    }

    /// Item 993g (blocker 2359): the bearer is shared and kept on the Mac,
    /// so a request carrying only it taps nothing and runs nothing. No key,
    /// a made-up key, a phone that asked but was not allowed: no tap. A tap
    /// let go with no signature, another key's, or one over other words:
    /// nothing runs.
    #[tokio::test]
    async fn a_tap_or_act_with_only_the_bearer_is_refused() {
        let (server, host, token) = ref_up().await;
        let base = format!("http://{}/api/home/ref", server.addr());
        let c = client();
        let id = format!("e-{}", uuid::Uuid::new_v4().simple());
        let (item, act) = (ref_event(&id), ref_rsvp());
        // A phone that asked and was never allowed on the Mac.
        let asked = crate::phone_keys::test_phone::Phone::new();
        let (status, v) = post_json(
            &c,
            format!("{base}/enroll"),
            &token,
            serde_json::json!({ "public": asked.public(), "name": "a script" }),
        )
        .await;
        assert_eq!(status, 200, "{v}");
        for key in [
            serde_json::Value::Null,
            serde_json::json!(""),
            serde_json::json!("made-up"),
            serde_json::json!(asked.id()),
        ] {
            let (status, v) = post_json(
                &c,
                format!("{base}/tap"),
                &token,
                serde_json::json!({ "item": item, "act": act, "key": key }),
            )
            .await;
            assert_eq!(status, 403, "{key}: {v}");
        }
        // The same for a mail.
        let (status, _) = post_json(
            &c,
            format!("{base}/tap"),
            &token,
            serde_json::json!({ "item": ref_mail("m-bearer"), "act": ref_reply("hi") }),
        )
        .await;
        assert_eq!(status, 403);
        // His allowed phone taps; whoever lets the tap go must be it.
        let phone = host.allowed_phone();
        let (status, t) = post_json(
            &c,
            format!("{base}/tap"),
            &token,
            serde_json::json!({ "item": item, "act": act, "key": phone.id() }),
        )
        .await;
        assert_eq!(status, 200, "{t}");
        let tap = t["tap"].as_str().unwrap();
        let challenge = t["challenge"].as_str().unwrap();
        let other = crate::phone_keys::test_phone::Phone::new();
        for sig in [
            serde_json::Value::Null,
            serde_json::json!(""),
            serde_json::json!("AAAA"),
            // Another key's signature over the right words.
            serde_json::json!(ref_sig(&other, &t)),
            // The asked-but-not-allowed key's.
            serde_json::json!(ref_sig(&asked, &t)),
            // His phone's signature over other words.
            serde_json::json!(phone.sign(&crate::phone_keys::tap_message(tap, "another"))),
            serde_json::json!(phone.sign(&crate::phone_keys::tap_message("another", challenge))),
            serde_json::json!(phone.sign(tap)),
        ] {
            let (status, v) = post_json(
                &c,
                format!("{base}/act"),
                &token,
                serde_json::json!({ "tap": tap, "item": item, "act": act, "sig": sig }),
            )
            .await;
            assert_eq!(status, 403, "{sig}: {v}");
        }
        assert!(host.ran.lock().unwrap().is_empty(), "nothing ran");
        // The refusals were the signature's: his phone's own lets it go.
        let (status, r) = post_json(
            &c,
            format!("{base}/act"),
            &token,
            serde_json::json!({ "tap": tap, "item": item, "act": act, "sig": ref_sig(&phone, &t) }),
        )
        .await;
        assert_eq!(status, 200, "{r}");
        assert_eq!(host.ran.lock().unwrap().len(), 1);
        server.stop().await;
    }

    /// Item 993g: a signature works once, for one tap. The same request
    /// again runs nothing; a signature made for one tap, or over one tap's
    /// challenge, does not let another tap go. (A tap past its life, and
    /// its challenge with it: `ref_gate`'s own test, by the clock.)
    #[tokio::test]
    async fn a_replayed_signature_or_a_stale_challenge_is_refused() {
        let (server, host, token) = ref_up().await;
        let base = format!("http://{}/api/home/ref", server.addr());
        let c = client();
        let id = format!("e-{}", uuid::Uuid::new_v4().simple());
        let (item, act) = (ref_event(&id), ref_rsvp());
        let phone = host.allowed_phone();
        let tap_body = serde_json::json!({ "item": item, "act": act, "key": phone.id() });
        let (status, t1) = post_json(&c, format!("{base}/tap"), &token, tap_body.clone()).await;
        assert_eq!(status, 200, "{t1}");
        let sig1 = ref_sig(&phone, &t1);
        let body = serde_json::json!({ "tap": t1["tap"], "item": item, "act": act, "sig": sig1 });
        let (status, _) = post_json(&c, format!("{base}/act"), &token, body.clone()).await;
        assert_eq!(status, 200);
        // Replayed whole.
        let (status, _) = post_json(&c, format!("{base}/act"), &token, body).await;
        assert_eq!(status, 403, "a spent tap");
        // A new tap: a new challenge. The old signature, and a signature
        // over the new tap with the old (stale) challenge, let nothing go.
        let (status, t2) = post_json(&c, format!("{base}/tap"), &token, tap_body).await;
        assert_eq!(status, 200, "{t2}");
        assert_ne!(t1["challenge"], t2["challenge"]);
        let stale = phone.sign(&crate::phone_keys::tap_message(
            t2["tap"].as_str().unwrap(),
            t1["challenge"].as_str().unwrap(),
        ));
        for sig in [sig1, stale] {
            let (status, v) = post_json(
                &c,
                format!("{base}/act"),
                &token,
                serde_json::json!({ "tap": t2["tap"], "item": item, "act": act, "sig": sig }),
            )
            .await;
            assert_eq!(status, 403, "{v}");
        }
        assert_eq!(host.ran.lock().unwrap().len(), 1, "one press, one run");
        server.stop().await;
    }

    /// Item 993g: a phone becomes allowed only by the Mac window's own
    /// command (`Keys::allow`, his Allow click). Over the listener, with the
    /// bearer, a key can ask and be shown, and that is all: no route allows
    /// it, and asking again or claiming to be allowed changes nothing.
    #[tokio::test]
    async fn a_phone_is_allowed_only_by_the_macs_own_command() {
        let (server, host, token) = ref_up().await;
        let base = format!("http://{}/api/home/ref", server.addr());
        let c = client();
        let phone = crate::phone_keys::test_phone::Phone::new();
        let me = serde_json::json!({ "public": phone.public(), "name": "iPhone · Safari" });
        let (status, v) = post_json(&c, format!("{base}/key"), &token, me.clone()).await;
        assert_eq!((status, v["state"].as_str()), (200, Some("none")), "{v}");
        let (status, v) = post_json(&c, format!("{base}/enroll"), &token, me.clone()).await;
        assert_eq!((status, v["state"].as_str()), (200, Some("waiting")), "{v}");
        let code = v["code"].as_str().unwrap().to_string();
        // The Mac was told to show the ask, with the code the phone shows.
        assert_eq!(*host.asks.lock().unwrap(), vec![code.clone()]);
        // Asking again, and asking while claiming the answer: still waiting.
        for body in [
            me.clone(),
            serde_json::json!({ "public": phone.public(), "name": "x", "state": "allowed", "allow": true, "allowed": true, "code": code }),
        ] {
            let (_, v) = post_json(&c, format!("{base}/enroll"), &token, body).await;
            assert_eq!(v["state"], "waiting", "{v}");
            assert_eq!(v["code"], code.as_str());
        }
        assert_eq!(host.asks.lock().unwrap().len(), 1, "one ask shown");
        // No road over the listener finishes it.
        for path in [
            "allow",
            "key/allow",
            "enroll/allow",
            "enroll/confirm",
            "approve",
            "keys",
        ] {
            let body =
                serde_json::json!({ "id": phone.id(), "public": phone.public(), "code": code });
            let (status, v) = post_json(&c, format!("{base}/{path}"), &token, body).await;
            assert_eq!(status, 404, "{path}: {v}");
        }
        let (_, v) = post_json(&c, format!("{base}/key"), &token, me.clone()).await;
        assert_eq!(v["state"], "waiting");
        let tap = serde_json::json!({ "item": ref_event("e-enroll"), "act": ref_rsvp(), "key": phone.id() });
        let (status, _) = post_json(&c, format!("{base}/tap"), &token, tap.clone()).await;
        assert_eq!(status, 403, "asked is not allowed");
        // What the Mac window's command does on his click.
        host.keys
            .allow(&phone.id(), &code, chrono::Utc::now())
            .unwrap();
        let (_, v) = post_json(&c, format!("{base}/key"), &token, me).await;
        assert_eq!(v["state"], "allowed");
        let (status, _) = post_json(&c, format!("{base}/tap"), &token, tap).await;
        assert_eq!(status, 200);
        // Not a key at all.
        let (status, _) = post_json(
            &c,
            format!("{base}/enroll"),
            &token,
            serde_json::json!({ "public": "AAAA", "name": "x" }),
        )
        .await;
        assert_eq!(status, 400);
        server.stop().await;
    }

    /// Item 993g: a phone he removed on the Mac sends nothing, a mail
    /// already in its hold included.
    #[tokio::test]
    async fn a_phone_removed_during_a_hold_sends_nothing() {
        let (server, host, token) = ref_up().await;
        let base = format!("http://{}/api/home/ref", server.addr());
        let c = client();
        let id = format!("e-{}", uuid::Uuid::new_v4().simple());
        let (item, act) = (ref_event(&id), ref_rsvp());
        let phone = host.allowed_phone();
        let (status, t) = post_json(
            &c,
            format!("{base}/tap"),
            &token,
            serde_json::json!({ "item": item, "act": act, "key": phone.id() }),
        )
        .await;
        assert_eq!(status, 200, "{t}");
        host.keys.revoke(&phone.id()).unwrap();
        let (status, v) = post_json(
            &c,
            format!("{base}/act"),
            &token,
            serde_json::json!({ "tap": t["tap"], "item": item, "act": act, "sig": ref_sig(&phone, &t) }),
        )
        .await;
        assert_eq!(status, 403, "{v}");
        let (status, _) = post_json(
            &c,
            format!("{base}/tap"),
            &token,
            serde_json::json!({ "item": ref_event("e-after"), "act": act, "key": phone.id() }),
        )
        .await;
        assert_eq!(status, 403);
        assert!(host.ran.lock().unwrap().is_empty());
        server.stop().await;
    }

    /// Item 993f: a host without the Mac's runner (the away server) taps,
    /// reads and runs nothing.
    #[tokio::test]
    async fn the_away_server_runs_no_card_action() {
        let (host, _) = FakeHost::new();
        let token = token::generate();
        let server = Server::start_for_test(
            "127.0.0.1:0".parse().unwrap(),
            token.clone(),
            Arc::new(BareHost(host)),
        )
        .await
        .unwrap();
        let base = format!("http://{}/api/home/ref", server.addr());
        let c = client();
        let item = ref_mail("m-away");
        for (path, body) in [
            (
                "tap",
                serde_json::json!({ "item": item, "act": ref_reply("hi") }),
            ),
            (
                "act",
                serde_json::json!({ "tap": "t", "item": item, "act": ref_reply("hi") }),
            ),
            ("read", serde_json::json!({ "item": item })),
        ] {
            let (status, v) = post_json(&c, format!("{base}/{path}"), &token, body).await;
            assert_eq!(status, 501, "{path}: {v}");
        }
        server.stop().await;
    }

    async fn up() -> (Server, Arc<FakeHost>, broadcast::Sender<Event>, String) {
        let (host, tx) = FakeHost::new();
        let token = token::generate();
        let server =
            Server::start_for_test("127.0.0.1:0".parse().unwrap(), token.clone(), host.clone())
                .await
                .unwrap();
        (server, host, tx, token)
    }

    fn client() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    #[tokio::test]
    async fn a_non_tailnet_address_is_refused_before_any_socket_exists() {
        let (host, _) = FakeHost::new();
        for ip in ["127.0.0.1", "0.0.0.0", "192.168.1.20", "::"] {
            let err = Server::start(ip.parse().unwrap(), 0, "t".into(), host.clone())
                .await
                .err()
                .expect(ip);
            assert!(matches!(err, Error::NotTailnet(_)), "{ip}: {err}");
        }
    }

    #[tokio::test]
    async fn a_public_listener_needs_a_long_token_and_still_guards_the_api() {
        let (host, _) = FakeHost::new();
        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        let err = Server::start_public(lo, 0, "short".into(), host.clone())
            .await
            .err()
            .expect("a short token is refused");
        assert!(matches!(err, Error::WeakToken(5)), "{err}");
        let token = "a".repeat(PUBLIC_TOKEN_MIN);
        let server = Server::start_public(lo, 0, token.clone(), host)
            .await
            .unwrap();
        assert!(!server.https());
        let base = format!("http://{}", server.addr());
        let c = client();
        let r = c.get(format!("{base}/api/state")).send().await.unwrap();
        assert_eq!(r.status(), 401);
        let r = c
            .get(format!("{base}/api/state"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        server.stop().await;
    }

    #[tokio::test]
    async fn the_api_needs_the_bearer_and_the_page_does_not() {
        let (server, _host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        // No token: 401 on the API.
        let r = c.get(format!("{base}/api/state")).send().await.unwrap();
        assert_eq!(r.status(), 401);
        // A wrong token: 401.
        let r = c
            .get(format!("{base}/api/state"))
            .bearer_auth("nope")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 401);
        // The right one: the state.
        let r = c
            .get(format!("{base}/api/state"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let st: RemoteState = r.json().await.unwrap();
        assert_eq!(st.active_chat.as_deref(), Some("abc"));
        assert_eq!(st.pending.len(), 1);
        // The page and its files need nothing.
        let r = c.get(format!("{base}/")).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert!(
            r.headers()[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/html")
        );
        assert_eq!(r.headers()[header::CACHE_CONTROL], "no-cache");
        let r = c
            .get(format!("{base}/assets/remote-1.js"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        // 321: the manifest as a manifest, the Home Screen icon at the
        // root under both names iOS asks for, none of it needing the token.
        let r = c
            .get(format!("{base}/remote/manifest.webmanifest"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(
            r.headers()[header::CONTENT_TYPE],
            "application/manifest+json"
        );
        assert_eq!(r.headers()[header::CACHE_CONTROL], "no-cache");
        for icon in ["apple-touch-icon.png", "apple-touch-icon-precomposed.png"] {
            let r = c.get(format!("{base}/{icon}")).send().await.unwrap();
            assert_eq!(r.status(), 200, "{icon}");
            assert_eq!(r.headers()[header::CONTENT_TYPE], "image/png", "{icon}");
            assert_eq!(r.bytes().await.unwrap().as_ref(), b"\x89PNG");
        }
        // Nothing outside the page's roots, and no walking up.
        let r = c.get(format!("{base}/index.html")).send().await.unwrap();
        assert_eq!(r.status(), 404);
        let r = c
            .get(format!("{base}/assets/../index.html"))
            .send()
            .await
            .unwrap();
        assert_ne!(r.status(), 200);
        server.stop().await;
    }

    /// Review 2026-09-17 (reviewer A): the bearer check is a layer over the
    /// whole `/api` router, so it runs before the route table answers — an
    /// unknown path, a wrong method, `OPTIONS` and `HEAD` all say 401 with
    /// no token rather than 404 or 405, and an oversized body is refused
    /// by the extractor's default limit once the token is right.
    #[tokio::test]
    async fn every_api_road_needs_the_bearer_before_anything_else() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let reqs = [
            c.request(reqwest::Method::OPTIONS, format!("{base}/api/send")),
            c.head(format!("{base}/api/state")),
            c.get(format!("{base}/api/not-a-route")),
            c.get(format!("{base}/api/send")),
            c.post(format!("{base}/api/state")),
            // The phone's per-chat Stop (backlog 159, A3; review 2026-09-25).
            c.post(format!("{base}/api/chats/abc/cancel")),
        ];
        for r in reqs {
            let r = r.build().unwrap();
            let what = format!("{} {}", r.method(), r.url().path());
            let resp = c.execute(r).await.unwrap();
            assert_eq!(resp.status(), 401, "{what}");
        }
        // A message past the send limit with the right token is refused
        // (item 246 raised a send's limit to `SEND_BODY_LIMIT` for photos;
        // it was the extractor's 2 MB default). The server answers before
        // the body is all read and hyper then closes the connection, so
        // the client sees either the 413 or a reset while still writing —
        // which of the two is a race on loopback. The property is that the
        // host never sees the message.
        let big = SendRequest {
            text: "x".repeat(SEND_BODY_LIMIT + 1024 * 1024),
            ..Default::default()
        };
        match c
            .post(format!("{base}/api/send"))
            .bearer_auth(&token)
            .json(&big)
            .send()
            .await
        {
            Ok(r) => assert_eq!(r.status(), 413),
            Err(e) => assert!(e.is_request(), "{e}"),
        }
        // Every other route keeps the 2 MB default: a 3 MB edit is refused.
        let edit = serde_json::json!({
            "op": "edit", "index": 0, "mode": "save", "text": "x".repeat(3 * 1024 * 1024)
        });
        match c
            .post(format!("{base}/api/chats/abc/act"))
            .bearer_auth(&token)
            .json(&edit)
            .send()
            .await
        {
            Ok(r) => assert_eq!(r.status(), 413),
            Err(e) => assert!(e.is_request(), "{e}"),
        }
        assert!(host.acted.lock().unwrap().is_empty());
        assert!(host.sent.lock().unwrap().is_empty());
        // A fresh client: the server closes a connection it refused a body
        // on, and a pooled one may be that connection.
        let c = client();
        // An asset path that starts with `/` after the root is still a
        // relative lookup, not an absolute one.
        let r = c
            .get(format!("{base}/assets//etc/passwd"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 404);
        server.stop().await;
    }

    #[tokio::test]
    async fn projects_new_chat_rename_and_open_reach_the_host() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let rows: Vec<ProjectRow> = c
            .get(format!("{base}/api/projects"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].active && !rows[1].active);
        // A project named on the list is passed through; none is the open one.
        let r = c
            .get(format!("{base}/api/projects/p2/chats"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let r = c
            .get(format!("{base}/api/chats"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(
            *host.listed.lock().unwrap(),
            vec![Some("p2".to_string()), None]
        );
        let r = c
            .get(format!("{base}/api/projects/p2/chats/abc/transcript"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let r = c
            .get(format!("{base}/api/projects/p9/chats/abc/transcript"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 404);

        let r = c
            .post(format!("{base}/api/new"))
            .bearer_auth(&token)
            .json(&NewChatRequest {
                text: "a fresh start".into(),
                project: Some("p2".into()),
            })
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 202);
        assert_eq!(r.json::<SendReply>().await.unwrap().status, Handed::Sent);
        let r = c
            .post(format!("{base}/api/new"))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "text": "refuse me" }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 409);
        let r = c
            .post(format!("{base}/api/new"))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "text": "  " }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 400);
        assert_eq!(
            *host.started.lock().unwrap(),
            vec![(Some("p2".to_string()), "a fresh start".to_string())]
        );

        let r = c
            .post(format!("{base}/api/chats/abc/rename"))
            .bearer_auth(&token)
            .json(&RenameRequest {
                title: "  a new name ".into(),
                project: None,
            })
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 204);
        let r = c
            .post(format!("{base}/api/chats/running/rename"))
            .bearer_auth(&token)
            .json(&RenameRequest {
                title: "x".into(),
                project: None,
            })
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 409);
        let r = c
            .post(format!("{base}/api/chats/abc/rename"))
            .bearer_auth(&token)
            .json(&RenameRequest {
                title: " ".into(),
                project: None,
            })
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 400);
        assert_eq!(
            *host.renamed.lock().unwrap(),
            vec![("abc".to_string(), "a new name".to_string())]
        );

        let r = c
            .post(format!("{base}/api/chats/abc/open"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 204);
        assert_eq!(*host.opened.lock().unwrap(), vec!["abc".to_string()]);
        // And none of them without the bearer.
        let r = c.get(format!("{base}/api/projects")).send().await.unwrap();
        assert_eq!(r.status(), 401);
        server.stop().await;
    }

    /// A lost reply's resend (wave 4 C1): the same nonce again is answered
    /// with the first answer and reaches the host once; another nonce, or
    /// none, is another message; a refused try is tried again for real.
    #[tokio::test]
    async fn a_resend_with_the_same_nonce_reaches_the_host_once() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let post = |path: &str, body: serde_json::Value| {
            c.post(format!("{base}/api{path}"))
                .bearer_auth(&token)
                .json(&body)
                .send()
        };
        for _ in 0..3 {
            let r = post(
                "/chats/abc/send",
                serde_json::json!({ "text": "queue me once", "nonce": "n-1" }),
            )
            .await
            .unwrap();
            assert_eq!(r.status(), 202);
            // The first answer, every time — queued, not a fresh "sent".
            assert_eq!(r.json::<SendReply>().await.unwrap().status, Handed::Queued);
        }
        let r = post(
            "/send",
            serde_json::json!({ "text": "queue me once", "nonce": "n-2" }),
        )
        .await
        .unwrap();
        assert_eq!(r.status(), 202);
        let r = post("/send", serde_json::json!({ "text": "queue me once" }))
            .await
            .unwrap();
        assert_eq!(r.status(), 202);
        let sent = host.sent.lock().unwrap().clone();
        assert_eq!(
            sent.iter().filter(|(_, t)| t == "queue me once").count(),
            3,
            "n-1 once, n-2 once, no nonce once: {sent:?}"
        );

        // A refusal forgets the nonce: the next try reaches the host.
        for _ in 0..2 {
            let r = post(
                "/chats/abc/send",
                serde_json::json!({ "text": "refuse me", "nonce": "n-3" }),
            )
            .await
            .unwrap();
            assert_eq!(r.status(), 409);
        }

        // A new chat: once per nonce.
        for _ in 0..2 {
            let r = post(
                "/new",
                serde_json::json!({ "text": "start once", "project": "p1", "nonce": "n-4" }),
            )
            .await
            .unwrap();
            assert_eq!(r.status(), 202);
        }
        let started = host.started.lock().unwrap().clone();
        assert_eq!(
            started.iter().filter(|(_, t)| t == "start once").count(),
            1,
            "{started:?}"
        );
        server.stop().await;
    }

    /// Item 744: the Shortcut routes — behind the token, a send by name or
    /// to the open chat with a sentence back, and "what is running" spoken.
    #[tokio::test]
    async fn shortcut_routes_send_by_name_and_say_what_runs() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let r = c
            .post(format!("{base}/api/shortcut/send"))
            .json(&serde_json::json!({ "text": "hi" }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 401, "the token is required");
        let r = c
            .post(format!("{base}/api/shortcut/send"))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "text": "dictated", "chat": "FIRST" }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 202);
        assert_eq!(r.text().await.unwrap(), "Sent to first.");
        let r = c
            .post(format!("{base}/api/shortcut/send"))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "text": "queue me please" }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 202);
        assert!(r.text().await.unwrap().starts_with("Queued in first"));
        let r = c
            .post(format!("{base}/api/shortcut/send"))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "text": "x", "chat": "budget" }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 404);
        let sent = host.sent.lock().unwrap().clone();
        assert!(
            sent.contains(&(Some("abc".into()), "dictated".into())),
            "{sent:?}"
        );
        let r = c
            .get(format!("{base}/api/shortcut/running"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert!(
            r.headers()[reqwest::header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/plain")
        );
        let said = r.text().await.unwrap();
        assert!(said.starts_with("1 chat is running: first, "), "{said}");
        server.stop().await;
    }

    /// Item 763 H8: Siri's "what needs me?", and the Home screen's reads.
    #[tokio::test]
    async fn shortcut_needs_speaks_what_waits_and_home_routes_read_the_folder() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let r = c
            .get(format!("{base}/api/shortcut/needs"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 401, "the token is required");
        let root = crate::nightshift::detect(&host.nightshift).unwrap().root;
        std::fs::write(
            root.join("blockers").join("9990-held-one.md"),
            "---\nid: 9990\nstatus: open\nraised: 2026-11-17\nitem: 763\ndefault: held\n---\n\n## Question\nWhich first-screen layout?\n\n## What I would have done, and why\nx\n\n## What it blocks\ny\n\n## Answer\n",
        )
        .unwrap();
        let r = c
            .get(format!("{base}/api/shortcut/needs"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert!(
            r.headers()[reqwest::header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/plain")
        );
        let said = r.text().await.unwrap();
        // Item 995: the sentence counts what the Mac's pill counts — the
        // held blocker included (before 995 it was left out, item 945).
        assert!(said.contains("one held blocker"), "{said}");
        assert!(said.ends_with('.'), "{said}");
        let held: serde_json::Value = c
            .get(format!("{base}/api/home/held"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(held["blockers"][0]["id"], "9990", "{held}");
        // Item 995: the pending proposals' count rides along (none here).
        assert_eq!(held["proposals"], 0, "{held}");
        assert_eq!(
            held["blockers"][0]["question"],
            "Which first-screen layout?"
        );
        let scan: serde_json::Value = c
            .get(format!("{base}/api/home/scan"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(scan["scan"].is_null(), "no page yet: {scan}");
        let r = c
            .post(format!("{base}/api/home/seen"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let feed: serde_json::Value = c
            .get(format!("{base}/api/home/feed"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(feed["rows"].as_array().unwrap().is_empty());
        assert!(feed["seen_at"].is_string(), "{feed}");
        // Item 1050: the press is kept on disk as `home/seen.json`, the file
        // "Done since you looked" reads (absent on his Mac on 2026-11-30),
        // and the time it holds is the one the feed answers with.
        let home_cfg = host.nightshift.join("home-config");
        let seen_file = crate::home::dir_in(&home_cfg).join("seen.json");
        assert!(seen_file.is_file(), "{}", seen_file.display());
        assert_eq!(
            crate::home::seen_at(&home_cfg).map(|t| t.to_rfc3339()),
            feed["seen_at"].as_str().map(String::from)
        );

        // Item 845: Home's stage on the phone — the tasks, a click Home reads at its next look, and the tab's ×.
        let cfg = host.nightshift.join("home-config");
        crate::home::tasks::update(
            &cfg,
            &serde_json::json!({ "task": "Sorting what arrived", "view": "triage", "doing": "Reading mail" }),
            chrono::Utc::now(),
        )
        .unwrap();
        let tasks: serde_json::Value = c
            .get(format!("{base}/api/home/tasks"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(tasks[0]["id"], "sorting-what-arrived", "{tasks}");
        assert_eq!(tasks[0]["view"], "triage");
        let r = c
            .post(format!("{base}/api/home/tasks/event"))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "task": "Sorting what arrived", "view": "triage", "line": "you moved Mom's message to Needs you" }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let pending = crate::home::tasks::pending(&cfg);
        assert_eq!(pending.len(), 1, "the click is kept for Home's next look");
        let r = c
            .post(format!("{base}/api/home/tasks/sorting-what-arrived/close"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let tasks: serde_json::Value = c
            .get(format!("{base}/api/home/tasks"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(
            tasks.as_array().unwrap().is_empty(),
            "the closed tab is gone: {tasks}"
        );
        // Item 872: Home's steps — none while the host has no Home chat.
        let steps: serde_json::Value = c
            .get(format!("{base}/api/home/steps"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(steps, serde_json::json!([]), "{steps}");
        server.stop().await;
    }

    #[tokio::test]
    async fn chats_transcript_send_approve_and_cancel_reach_the_host() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let rows: Vec<ChatRow> = c
            .get(format!("{base}/api/chats"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(rows[0].label, "first");
        let events: Vec<serde_json::Value> = c
            .get(format!("{base}/api/chats/abc/transcript"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(events[0]["event"], "user_message");
        let r = c
            .get(format!("{base}/api/chats/zzz/transcript"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 404);

        let r = c
            .post(format!("{base}/api/chats/abc/send"))
            .bearer_auth(&token)
            .json(&SendRequest {
                text: "from the phone".into(),
                ..Default::default()
            })
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 202);
        assert_eq!(r.json::<SendReply>().await.unwrap().status, Handed::Sent);
        // The window's answer travels: queued behind a turn is a 202 that
        // says so; a refusal is a 409 with the sentence, and the message
        // is not recorded as sent (review 2026-09-17 FA2/FA3).
        let r = c
            .post(format!("{base}/api/chats/abc/send"))
            .bearer_auth(&token)
            .json(&SendRequest {
                text: "queue me please".into(),
                ..Default::default()
            })
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 202);
        assert_eq!(r.json::<SendReply>().await.unwrap().status, Handed::Queued);
        let r = c
            .post(format!("{base}/api/chats/abc/send"))
            .bearer_auth(&token)
            .json(&SendRequest {
                text: "refuse me".into(),
                ..Default::default()
            })
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 409);
        assert_eq!(
            r.text().await.unwrap(),
            "the desktop is busy in another chat"
        );
        let r = c
            .post(format!("{base}/api/send"))
            .bearer_auth(&token)
            .json(&SendRequest {
                text: "to the open chat".into(),
                ..Default::default()
            })
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 202);
        let r = c
            .post(format!("{base}/api/send"))
            .bearer_auth(&token)
            .json(&SendRequest {
                text: "   ".into(),
                ..Default::default()
            })
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 400, "a blank message is refused, not queued");
        assert_eq!(
            *host.sent.lock().unwrap(),
            vec![
                (Some("abc".to_string()), "from the phone".to_string()),
                (Some("abc".to_string()), "queue me please".to_string()),
                (None, "to the open chat".to_string()),
            ]
        );

        let r = c
            .post(format!("{base}/api/approve"))
            .bearer_auth(&token)
            .json(&serde_json::json!({"id": "t1", "name": "Bash", "decision": "deny", "reason": "not now"}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        // Scoped so the guard is gone before the next await (clippy's
        // `await_holding_lock`; an explicit `drop` does not satisfy it).
        {
            let approved = host.approved.lock().unwrap();
            assert_eq!(approved[0].decision, "deny");
            assert_eq!(approved[0].reason.as_deref(), Some("not now"));
            assert!(approved[0].answer.is_none());
        }

        // Item 766: the phone's secret card keeps the value on this host,
        // and an unusable name is refused without it.
        let chat = format!("remote-766-{}", uuid::Uuid::new_v4());
        let r = c
            .post(format!("{base}/api/secret"))
            .bearer_auth(&token)
            .json(&serde_json::json!({"chat": chat, "name": "API_KEY", "value": "fake-766-phone-value"}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let store = crate::secret::Store::default();
        assert_eq!(
            store.get(&chat, "API_KEY").map(|s| s.value().to_string()),
            Some("fake-766-phone-value".to_string())
        );
        store.forget_chat(&chat);
        let r = c
            .post(format!("{base}/api/secret"))
            .bearer_auth(&token)
            .json(&serde_json::json!({"chat": chat, "name": "no good", "value": "fake-766-phone-value"}))
            .send()
            .await
            .unwrap();
        assert_ne!(r.status(), 200);
        assert!(!r.text().await.unwrap().contains("fake-766"));

        let r = c
            .post(format!("{base}/api/cancel"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(*host.cancelled.lock().unwrap(), 1);

        // The phone's Stop for the chat it shows (backlog 159, A3).
        let r = c
            .post(format!("{base}/api/chats/abc/cancel"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(
            *host.cancelled_chats.lock().unwrap(),
            vec![None, Some("abc".to_string())]
        );
        server.stop().await;
    }

    #[tokio::test]
    async fn the_event_stream_relays_window_events_by_name() {
        let (server, _host, tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let mut r = c
            .get(format!("{base}/api/events"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert!(
            r.headers()[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/event-stream")
        );
        // The hello first, then a relayed turn-event.
        let mut got = String::new();
        while !got.contains("event: hello") {
            let chunk = r.chunk().await.unwrap().expect("stream open");
            got.push_str(&String::from_utf8_lossy(&chunk));
        }
        tx.send(Event {
            name: "turn-event".into(),
            payload: r#"{"type":"text_delta","text":"hi"}"#.into(),
        })
        .unwrap();
        while !got.contains("event: turn-event") {
            let chunk = r.chunk().await.unwrap().expect("stream open");
            got.push_str(&String::from_utf8_lossy(&chunk));
        }
        assert!(
            got.contains(r#"data: {"type":"text_delta","text":"hi"}"#),
            "{got}"
        );
        server.stop().await;
    }

    /// Review 2026-09-17 (reviewer A): `stop` closed the port but not the
    /// streams already open on it — axum spawns each connection as its own
    /// task and shutdown only asks hyper to finish the in-flight response,
    /// which an SSE stream never does. So "off", and a regenerated token
    /// (which is a restart), left every phone that held a stream still
    /// receiving the desktop's events. The stream must end with the
    /// listener.
    #[tokio::test]
    async fn stopping_ends_an_open_event_stream() {
        let (server, _host, tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let mut r = c
            .get(format!("{base}/api/events"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        let mut got = String::new();
        while !got.contains("event: hello") {
            let chunk = r.chunk().await.unwrap().expect("stream open");
            got.push_str(&String::from_utf8_lossy(&chunk));
        }
        server.stop().await;
        // The relay is still alive (the desktop is), so an event sent now
        // must not reach a stream the listener no longer owns.
        let _ = tx.send(Event {
            name: "turn-event".into(),
            payload: "{}".into(),
        });
        // Read to the end: the stream must close, not deliver the event.
        // Bounded so a stream that never closes fails the test rather than
        // hanging it — the bound is generous, not a timing assumption.
        let rest = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut rest = String::new();
            while let Ok(Some(chunk)) = r.chunk().await {
                rest.push_str(&String::from_utf8_lossy(&chunk));
            }
            rest
        })
        .await
        .expect("the stream ends with the listener");
        assert!(!rest.contains("event: turn-event"), "{rest}");
    }

    #[tokio::test]
    async fn stopping_closes_the_port() {
        let (server, _host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        assert_eq!(
            c.get(format!("{base}/api/state"))
                .bearer_auth(&token)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        server.stop().await;
        assert!(c.get(format!("{base}/api/state")).send().await.is_err());
    }

    // ---- item 246, wave 1: the ONE API ----

    /// Every new route says 401 with no token, before the route table or
    /// the body is looked at.
    #[tokio::test]
    async fn every_wave_1_route_needs_the_bearer() {
        let (server, host, _tx, _token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let reqs = [
            c.post(format!("{base}/api/chats/abc/act"))
                .json(&serde_json::json!({"op": "delete"})),
            c.get(format!("{base}/api/chats/abc/context")),
            c.post(format!("{base}/api/chats/abc/context")),
            c.post(format!("{base}/api/chats/abc/layers")),
            c.get(format!("{base}/api/rail")),
            c.post(format!("{base}/api/rail")),
            c.get(format!("{base}/api/running")),
            c.get(format!("{base}/api/usage")),
            c.get(format!("{base}/api/search?q=x")),
            c.post(format!("{base}/api/projects")),
            c.post(format!("{base}/api/projects/p2/open")),
            c.post(format!("{base}/api/projects/p2/rename")),
            c.post(format!("{base}/api/projects/p2/forget")),
            c.get(format!("{base}/api/notes")),
            c.get(format!("{base}/api/notes/project/plans/today.md")),
            c.put(format!("{base}/api/notes/project/plans/today.md")),
            c.delete(format!("{base}/api/notes/project/plans/today.md")),
        ];
        for r in reqs {
            let r = r.build().unwrap();
            let what = format!("{} {}", r.method(), r.url().path());
            let resp = c.execute(r).await.unwrap();
            assert_eq!(resp.status(), 401, "{what}");
        }
        assert!(host.acted.lock().unwrap().is_empty());
        assert!(host.forgotten.lock().unwrap().is_empty());
        server.stop().await;
    }

    /// Tiny helpers for the tests below: a request with the bearer.
    /// Backlog 343: a sent file is served to the bearer only, by the id and
    /// name the chip read, with its media type; a wrong token, a name that
    /// is not the copy's, a malformed id and a name that tries to climb out
    /// are all refused, the last three as the same 404.
    #[tokio::test]
    async fn a_sent_file_is_served_to_the_token_alone() {
        use crate::tools::send_file;
        let (server, _host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let id = uuid::Uuid::new_v4().simple().to_string();
        let dir = send_file::scratch_store().join(&id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("report.pdf"), b"%PDF-1.4 x").unwrap();
        let url = format!("{base}/api/sent-files/{id}/report.pdf");

        let r = c.get(&url).send().await.unwrap();
        assert_eq!(r.status(), 401, "no token");
        let r = c.get(&url).bearer_auth("wrong").send().await.unwrap();
        assert_eq!(r.status(), 401, "a wrong token");

        let r = c.get(&url).bearer_auth(&token).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "application/pdf");
        assert_eq!(r.bytes().await.unwrap().as_ref(), b"%PDF-1.4 x");

        // 343 review: a page or a picture that can carry script goes out
        // as an attachment, never inline, and every copy is sandboxed.
        assert!(
            r_headers_ok(&c, &url, &token, "inline").await,
            "a PDF is shown in place, sandboxed"
        );
        for name in ["page.html", "pic.svg"] {
            std::fs::write(dir.join(name), b"<script>1</script>").unwrap();
            let u = format!("{base}/api/sent-files/{id}/{name}");
            assert!(r_headers_ok(&c, &u, &token, "attachment").await, "{name}");
        }

        for bad in [
            format!("{base}/api/sent-files/{id}/other.pdf"),
            format!("{base}/api/sent-files/not-an-id/report.pdf"),
            format!("{base}/api/sent-files/{id}/..%2F..%2Fsecret"),
        ] {
            let r = c.get(&bad).bearer_auth(&token).send().await.unwrap();
            assert_eq!(r.status(), 404, "{bad}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A sent file's response is 200, sandboxed, and has the disposition
    /// `how` (backlog 343's review).
    async fn r_headers_ok(c: &reqwest::Client, url: &str, token: &str, how: &str) -> bool {
        let r = c.get(url).bearer_auth(token).send().await.unwrap();
        let h = r.headers();
        r.status() == 200
            && h[header::CONTENT_DISPOSITION]
                .to_str()
                .unwrap()
                .starts_with(how)
            && h[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .starts_with("sandbox")
            && (how == "inline" || h[header::CONTENT_TYPE] == "application/octet-stream")
    }

    async fn get_json(c: &reqwest::Client, url: String, token: &str) -> (u16, serde_json::Value) {
        let r = c.get(url).bearer_auth(token).send().await.unwrap();
        let status = r.status().as_u16();
        let text = r.text().await.unwrap();
        (
            status,
            serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text)),
        )
    }

    async fn post_json(
        c: &reqwest::Client,
        url: String,
        token: &str,
        body: serde_json::Value,
    ) -> (u16, serde_json::Value) {
        let r = c
            .post(url)
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = r.status().as_u16();
        let text = r.text().await.unwrap();
        (
            status,
            serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text)),
        )
    }

    #[tokio::test]
    async fn state_lists_what_the_host_serves() {
        let (server, _host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let (status, v) = get_json(&client(), format!("{base}/api/state"), &token).await;
        assert_eq!(status, 200);
        assert_eq!(v["active_chat"], "abc", "the state is still flat");
        let features: Vec<String> = serde_json::from_value(v["features"].clone()).unwrap();
        assert_eq!(features.len(), api::feature::ALL.len());
        assert!(features.iter().any(|f| f == "act"));
        server.stop().await;
    }

    /// Wave 3, A1: `/api/state` says which host answered; the desktop's
    /// listener is `mac` by the trait's default.
    #[tokio::test]
    async fn state_names_the_host() {
        let (server, _host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let (status, v) = get_json(&client(), format!("{base}/api/state"), &token).await;
        assert_eq!(status, 200);
        assert_eq!(v["host"], "mac");
        server.stop().await;
    }

    /// Blocker 740's default: a preflight is answered without the token,
    /// any origin may call, nothing about credentials is allowed — and a
    /// cross-origin call without the token is still 401, readable by the
    /// caller.
    #[tokio::test]
    async fn cross_origin_calls_need_the_token_and_nothing_else() {
        let (server, _host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let r = c
            .request(
                reqwest::Method::OPTIONS,
                format!("{base}/api/chats/abc/act"),
            )
            .header("Origin", "https://away.example.ts.net")
            .header("Access-Control-Request-Method", "POST")
            .header(
                "Access-Control-Request-Headers",
                "authorization, content-type",
            )
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 204);
        let h = r.headers();
        assert_eq!(h["access-control-allow-origin"], "*");
        let allowed = h["access-control-allow-headers"].to_str().unwrap();
        assert!(allowed.contains("authorization"), "{allowed}");
        assert!(allowed.contains("content-type"), "{allowed}");
        assert!(
            h["access-control-allow-methods"]
                .to_str()
                .unwrap()
                .contains("POST")
        );
        assert!(h.get("access-control-allow-credentials").is_none());
        // No token from another origin: 401, with the header so the page
        // can read why.
        let r = c
            .get(format!("{base}/api/state"))
            .header("Origin", "https://away.example.ts.net")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 401);
        assert_eq!(r.headers()["access-control-allow-origin"], "*");
        assert!(
            r.headers()
                .get("access-control-allow-credentials")
                .is_none()
        );
        // With it: 200.
        let r = c
            .get(format!("{base}/api/state"))
            .header("Origin", "https://away.example.ts.net")
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(r.headers()["access-control-allow-origin"], "*");
        server.stop().await;
    }

    #[tokio::test]
    async fn an_action_answers_the_log_or_the_sentence() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let url = |chat: &str| format!("{base}/api/chats/{chat}/act");
        let (status, v) = post_json(
            &c,
            url("abc"),
            &token,
            serde_json::json!({"op": "edit", "index": 0, "text": "better", "mode": "save"}),
        )
        .await;
        assert_eq!(status, 200, "{v}");
        let reply: ActReply = serde_json::from_value(v).unwrap();
        assert_eq!(reply.chat, "abc");
        assert_eq!(reply.events.len(), 1);
        // A fork answers with the new chat, so the phone follows it.
        let (status, v) = post_json(
            &c,
            url("abc"),
            &token,
            serde_json::json!({"op": "fork", "upto": 0}),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v["chat"], "forked");
        // The host's refusal is a 409 with its sentence.
        let (status, v) = post_json(
            &c,
            url("running"),
            &token,
            serde_json::json!({"op": "rewind", "to": 0}),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(v, "a turn is running in that chat — stop it first");
        // What no host could take is a 400 and never reaches the host.
        let (status, _) = post_json(
            &c,
            url("abc"),
            &token,
            serde_json::json!({"op": "kind", "kind": "novel"}),
        )
        .await;
        assert_eq!(status, 400);
        let (status, _) = post_json(
            &c,
            url("abc"),
            &token,
            serde_json::json!({"op": "edit", "index": 0, "text": " ", "mode": "send"}),
        )
        .await;
        assert_eq!(status, 400);
        // An op the API does not have is the extractor's 422.
        let (status, _) =
            post_json(&c, url("abc"), &token, serde_json::json!({"op": "explode"})).await;
        assert_eq!(status, 422);
        let acted = host.acted.lock().unwrap().clone();
        assert_eq!(
            acted,
            vec![
                (
                    "abc".to_string(),
                    ChatAction::Edit {
                        index: 0,
                        text: "better".into(),
                        mode: api::EditMode::Save,
                        block: None,
                        at: None,
                        nth: None,
                    }
                ),
                ("abc".to_string(), ChatAction::Fork { upto: 0, at: None }),
            ]
        );
        server.stop().await;
    }

    #[tokio::test]
    async fn context_layers_and_rail_reach_the_host() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let (status, v) = get_json(&c, format!("{base}/api/chats/abc/context"), &token).await;
        assert_eq!(status, 200);
        let reply: ContextReply = serde_json::from_value(v).unwrap();
        assert!(reply.view.messages.is_empty());
        assert_eq!(reply.layers["off"], serde_json::json!([]));
        let (status, v) = get_json(&c, format!("{base}/api/chats/running/context"), &token).await;
        assert_eq!(
            (status, v.as_str()),
            (409, Some("a turn is running in that chat"))
        );

        let (status, v) = post_json(
            &c,
            format!("{base}/api/chats/abc/context"),
            &token,
            serde_json::json!({"targets": [1, 2], "remove": true}),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v["totals"]["unestimated"], 2, "the new view");
        let (status, _) = post_json(
            &c,
            format!("{base}/api/chats/abc/context"),
            &token,
            serde_json::json!({"targets": [], "remove": true}),
        )
        .await;
        assert_eq!(status, 400);

        let (status, _) = post_json(
            &c,
            format!("{base}/api/chats/abc/layers"),
            &token,
            serde_json::json!({"off": ["identity"]}),
        )
        .await;
        assert_eq!(status, 200);
        let (status, _) = post_json(
            &c,
            format!("{base}/api/chats/running/layers"),
            &token,
            serde_json::json!({"kind": "identity", "text": "be brief"}),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(host.layered.lock().unwrap().len(), 1);

        let (status, v) = get_json(&c, format!("{base}/api/rail"), &token).await;
        assert_eq!(status, 200);
        assert_eq!(v["model"], "opus");
        let (status, v) = post_json(
            &c,
            format!("{base}/api/rail"),
            &token,
            serde_json::json!({"model": "sonnet", "effort": "high"}),
        )
        .await;
        assert_eq!(status, 200);
        let rail: Rail = serde_json::from_value(v).unwrap();
        assert_eq!(
            (rail.model.as_str(), rail.effort.as_str()),
            ("sonnet", "high")
        );
        assert_eq!(
            rail.engine, "claude-code",
            "a patch changes only what it names"
        );
        let (status, _) = post_json(
            &c,
            format!("{base}/api/rail"),
            &token,
            serde_json::json!({}),
        )
        .await;
        assert_eq!(status, 400);
        let (status, v) = post_json(
            &c,
            format!("{base}/api/rail"),
            &token,
            serde_json::json!({"engine": "bogus"}),
        )
        .await;
        assert_eq!(
            (status, v.as_str()),
            (409, Some("there is no engine called bogus"))
        );
        server.stop().await;
    }

    /// Item 808: a host with no reader of the Mac's stores lists all four
    /// as "not on this Mac", and an ask says only the Mac can.
    #[tokio::test]
    async fn home_sources_on_a_host_without_the_macs_stores() {
        let (server, _host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let (status, v) = get_json(&c, format!("{base}/api/home/sources"), &token).await;
        assert_eq!(status, 200, "{v}");
        let ids: Vec<&str> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["messages", "contacts", "reminders", "calendar"]);
        assert!(
            v.as_array()
                .unwrap()
                .iter()
                .all(|r| r["status"] == "not_on_this_mac")
        );
        let (status, v) = post_json(
            &c,
            format!("{base}/api/home/sources/contacts/ask"),
            &token,
            serde_json::json!({}),
        )
        .await;
        assert_eq!(status, 409, "{v}");
        let (status, _) = post_json(
            &c,
            format!("{base}/api/home/sources/photos/ask"),
            &token,
            serde_json::json!({}),
        )
        .await;
        assert_eq!(status, 400);
        server.stop().await;
    }

    #[tokio::test]
    async fn an_aside_is_accepted_refused_or_listed() {
        let (server, _host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let (status, v) = post_json(
            &c,
            format!("{base}/api/chats/abc/aside"),
            &token,
            serde_json::json!({"text": "why?"}),
        )
        .await;
        assert_eq!(status, 202, "{v}");
        assert_eq!(
            serde_json::from_value::<AsideStarted>(v).unwrap(),
            AsideStarted {
                chat: "abc".into(),
                thread: 1,
                seq: Some(7)
            }
        );
        let r = c
            .post(format!("{base}/api/chats/abc/aside/cancel"))
            .bearer_auth(&token)
            .json(&serde_json::json!({"seq": 7}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 204);
        let (status, v) = post_json(
            &c,
            format!("{base}/api/chats/abc/aside/cancel"),
            &token,
            serde_json::json!({"seq": 8}),
        )
        .await;
        assert_eq!(
            (status, v.as_str()),
            (409, Some("that aside is not answering"))
        );
        let (status, _) = post_json(
            &c,
            format!("{base}/api/chats/abc/aside"),
            &token,
            serde_json::json!({"text": "  "}),
        )
        .await;
        assert_eq!(status, 400);
        let (status, v) = post_json(
            &c,
            format!("{base}/api/chats/running/aside"),
            &token,
            serde_json::json!({"text": "q"}),
        )
        .await;
        assert_eq!(
            (status, v.as_str()),
            (409, Some("an aside runs on the Claude Code engine"))
        );
        let (status, v) = get_json(&c, format!("{base}/api/chats/abc/asides"), &token).await;
        assert_eq!((status, v[0]["chat"].as_str()), (200, Some("abc")));
        // Without the token, nothing.
        let r = c
            .get(format!("{base}/api/chats/abc/asides"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 401);
        server.stop().await;
    }

    /// Wave O: the phone's cache price — the chip's rates for a model, `null`
    /// with no figure, 400 without a model, the host's error as a refusal,
    /// and behind the token like every route.
    #[tokio::test]
    async fn cache_rates_answer_for_a_model() {
        let (server, _host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let (status, v) = get_json(
            &c,
            format!("{base}/api/cache-rates?model=claude-opus-5-5"),
            &token,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v["model"], "claude-opus-5-5");
        assert_eq!(v["read"], 0.5);
        assert_eq!(v["write_1h"], 10.0);
        assert_eq!(v["source"], "rates");
        let (status, v) = get_json(
            &c,
            format!("{base}/api/cache-rates?model=claude-fable-5-2"),
            &token,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v, serde_json::Value::Null);
        let (status, _) = get_json(&c, format!("{base}/api/cache-rates"), &token).await;
        assert_eq!(status, 400);
        let (status, _) =
            get_json(&c, format!("{base}/api/cache-rates?model=broken"), &token).await;
        assert!(status >= 400, "{status}");
        let r = c
            .get(format!("{base}/api/cache-rates?model=claude-opus-5-5"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 401);
        server.stop().await;
    }

    #[tokio::test]
    async fn running_usage_and_search_answer() {
        let (server, _host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let (status, v) = get_json(&c, format!("{base}/api/running"), &token).await;
        assert_eq!(status, 200);
        assert_eq!(v["chats"][0]["chat"], "abc");
        assert_eq!(v["asides"], serde_json::json!([]));
        let (status, v) = get_json(&c, format!("{base}/api/usage"), &token).await;
        assert_eq!(status, 200);
        assert_eq!(v["plan"]["five_hour"], 12);
        // `q` decoded (`hello there`, 11 characters: the fake's count).
        let (status, v) = get_json(
            &c,
            format!("{base}/api/search?q=hello%20there&scope=notes"),
            &token,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v["matches"], 11);
        assert!(v.get("next").is_none(), "a whole search has no next: {v}");
        // Item 1353: `from` asks for a part; the answer says where to go on.
        let (status, v) = get_json(
            &c,
            format!("{base}/api/search?q=hi&scope=all&from=1"),
            &token,
        )
        .await;
        assert_eq!((status, v["next"].as_u64()), (200, Some(2)));
        let (status, _) = get_json(&c, format!("{base}/api/search"), &token).await;
        assert_eq!(status, 400, "no query");
        let (status, _) = get_json(&c, format!("{base}/api/search?q=a&scope=moon"), &token).await;
        assert_eq!(status, 400, "no such scope");
        let (status, v) = get_json(
            &c,
            format!("{base}/api/search?q=nothing+open&scope=this"),
            &token,
        )
        .await;
        assert_eq!((status, v.as_str()), (409, Some("no project is open")));
        server.stop().await;
    }

    #[tokio::test]
    async fn projects_can_be_made_opened_renamed_and_forgotten() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let (status, v) = post_json(
            &c,
            format!("{base}/api/projects"),
            &token,
            serde_json::json!({"name": "garden"}),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v["id"], "p3");
        let (status, v) = post_json(
            &c,
            format!("{base}/api/projects"),
            &token,
            serde_json::json!({"name": "nightloom"}),
        )
        .await;
        assert_eq!(
            (status, v.as_str()),
            (409, Some("a project called nightloom exists"))
        );
        let (status, _) = post_json(
            &c,
            format!("{base}/api/projects"),
            &token,
            serde_json::json!({"name": " "}),
        )
        .await;
        assert_eq!(status, 400);
        let (status, v) = post_json(
            &c,
            format!("{base}/api/projects/p2/open"),
            &token,
            serde_json::json!(null),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v["active"], true);
        let (status, _) = post_json(
            &c,
            format!("{base}/api/projects/p9/open"),
            &token,
            serde_json::json!(null),
        )
        .await;
        assert_eq!(status, 409);
        let (status, v) = post_json(
            &c,
            format!("{base}/api/projects/p2/rename"),
            &token,
            serde_json::json!({"name": "  keepsake two "}),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v["name"], "keepsake two");
        let r = c
            .post(format!("{base}/api/projects/p2/forget"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 204);
        let r = c
            .post(format!("{base}/api/projects/p1/forget"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 409);
        assert_eq!(*host.forgotten.lock().unwrap(), vec!["p2".to_string()]);
        server.stop().await;
    }

    /// Item 300 B1: a note route carrying `?project=` reaches that
    /// project's notes and never the host's open project's.
    #[tokio::test]
    async fn a_note_route_names_the_project_on_the_phone_screen() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let named = format!("{base}/api/notes/instructions/AGENTS.md?project=p2");
        let r = c
            .put(&named)
            .bearer_auth(&token)
            .json(&NoteText {
                text: "Use metric units.".into(),
            })
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 204);
        assert!(
            host.notes
                .lock()
                .unwrap()
                .contains_key(&("p2:instructions".to_string(), "AGENTS.md".to_string())),
            "written under the named project"
        );
        let (status, _) = get_json(
            &c,
            format!("{base}/api/notes/instructions/AGENTS.md"),
            &token,
        )
        .await;
        assert_eq!(status, 409, "the open project's instructions are untouched");
        let (status, v) = get_json(&c, named.clone(), &token).await;
        assert_eq!(
            (status, v["text"].as_str()),
            (200, Some("Use metric units."))
        );
        let (status, v) = get_json(
            &c,
            format!("{base}/api/notes?scope=project&project=p2"),
            &token,
        )
        .await;
        assert_eq!(
            (status, v),
            (200, serde_json::json!([])),
            "p2 has no notes of its own"
        );
        let r = c
            .delete(format!(
                "{base}/api/notes/project/plans/today.md?project=p2"
            ))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(
            r.status(),
            409,
            "the open project's note is not p2's to delete"
        );
        let (status, _) = get_json(
            &c,
            format!("{base}/api/notes/project/plans/today.md"),
            &token,
        )
        .await;
        assert_eq!(status, 200, "and it is still there");
        server.stop().await;
    }

    #[tokio::test]
    async fn notes_are_listed_read_written_and_deleted() {
        let (server, _host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let (status, v) = get_json(&c, format!("{base}/api/notes"), &token).await;
        assert_eq!(status, 200, "the scope defaults to project");
        assert_eq!(v[0]["name"], "plans/today.md");
        let (status, v) = get_json(&c, format!("{base}/api/notes?scope=knowledge"), &token).await;
        assert_eq!((status, v), (200, serde_json::json!([])));
        let (status, _) = get_json(&c, format!("{base}/api/notes?scope=attic"), &token).await;
        assert_eq!(status, 400);

        let note = format!("{base}/api/notes/project/plans/today.md");
        let (status, v) = get_json(&c, note.clone(), &token).await;
        assert_eq!(status, 200);
        assert_eq!(v["text"], "# Today");
        let r = c
            .put(&note)
            .bearer_auth(&token)
            .json(&NoteText {
                text: "# Today\n\nwalk".into(),
            })
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 204);
        let (_, v) = get_json(&c, note.clone(), &token).await;
        assert_eq!(v["text"], "# Today\n\nwalk");
        let r = c.delete(&note).bearer_auth(&token).send().await.unwrap();
        assert_eq!(r.status(), 204);
        let (status, v) = get_json(&c, note.clone(), &token).await;
        assert_eq!((status, v.as_str()), (409, Some("no note plans/today.md")));
        // A bad scope or an empty segment never reaches the host. (A `..`
        // segment is folded away by the URL before it is sent; `note_name`
        // refuses it too, checked below.)
        let (status, _) = get_json(&c, format!("{base}/api/notes/attic/x.md"), &token).await;
        assert_eq!(status, 400);
        let (status, _) =
            get_json(&c, format!("{base}/api/notes/project/plans//x.md"), &token).await;
        assert_eq!(status, 400);
        assert!(note_name("a/../b").is_err());
        assert!(note_name("..").is_err());
        assert!(note_name("a/b.md").is_ok());
        server.stop().await;
    }

    #[tokio::test]
    async fn a_send_carries_photos_a_project_and_a_council() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        // A 4 MB photo with no caption: past the old 2 MB limit, and a
        // message without text.
        let photo = "A".repeat(4 * 1024 * 1024);
        let r = c
            .post(format!("{base}/api/chats/abc/send"))
            .bearer_auth(&token)
            .json(&serde_json::json!({
                "text": "",
                "images": [{"media_type": "image/jpeg", "data": photo}],
                "project": "p2",
                "spoken": true
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 202);
        {
            let extras = host.extras.lock().unwrap();
            assert_eq!(extras.len(), 1);
            let (chat, req) = &extras[0];
            assert_eq!(chat.as_deref(), Some("abc"));
            assert_eq!(req.project.as_deref(), Some("p2"));
            assert_eq!(req.images[0].data.len(), 4 * 1024 * 1024);
            assert!(req.spoken);
        }
        // A plain send still goes through `send`, `spoken` or not.
        let (status, _) = post_json(
            &c,
            format!("{base}/api/send"),
            &token,
            serde_json::json!({"text": "hi", "spoken": true}),
        )
        .await;
        assert_eq!(status, 202);
        assert_eq!(host.sent.lock().unwrap().len(), 1);
        // The host's refusal: 409 with the sentence.
        let (status, v) = post_json(
            &c,
            format!("{base}/api/chats/running/send"),
            &token,
            serde_json::json!({"text": "x", "project": "p2"}),
        )
        .await;
        assert_eq!(
            (status, v.as_str()),
            (409, Some("a turn is running in the chat the Mac has open"))
        );
        // A council of one is refused before the host sees it.
        let (status, v) = post_json(
            &c,
            format!("{base}/api/send"),
            &token,
            serde_json::json!({"text": "x", "council": {"seats": [{"model": "opus"}]}}),
        )
        .await;
        assert_eq!(status, 400, "{v}");
        let (status, _) = post_json(
            &c,
            format!("{base}/api/send"),
            &token,
            serde_json::json!({"text": "x", "council": {"seats": [{"model": "opus"}, {"model": "sonnet"}]}}),
        )
        .await;
        assert_eq!(status, 202);
        assert_eq!(host.extras.lock().unwrap().len(), 2);
        server.stop().await;
    }

    /// A host that has not adopted wave 1 (the away server's today): every
    /// new route is a 501 with the sentence, a plain send still works, and
    /// `/api/state` lists no features.
    #[tokio::test]
    async fn a_host_from_before_wave_1_says_not_available() {
        let (fake, _tx) = FakeHost::new();
        let token = token::generate();
        let server = Server::start_for_test(
            "127.0.0.1:0".parse().unwrap(),
            token.clone(),
            Arc::new(BareHost(fake.clone())),
        )
        .await
        .unwrap();
        let base = format!("http://{}", server.addr());
        let c = client();
        let (status, v) = get_json(&c, format!("{base}/api/state"), &token).await;
        assert_eq!(status, 200);
        assert_eq!(v["features"], serde_json::json!([]));
        for (status, v) in [
            post_json(
                &c,
                format!("{base}/api/chats/abc/act"),
                &token,
                serde_json::json!({"op": "delete"}),
            )
            .await,
            get_json(&c, format!("{base}/api/chats/abc/context"), &token).await,
            get_json(&c, format!("{base}/api/rail"), &token).await,
            get_json(&c, format!("{base}/api/running"), &token).await,
            get_json(&c, format!("{base}/api/usage"), &token).await,
            get_json(&c, format!("{base}/api/cache-rates?model=m"), &token).await,
            get_json(&c, format!("{base}/api/search?q=x"), &token).await,
            get_json(&c, format!("{base}/api/notes"), &token).await,
            post_json(
                &c,
                format!("{base}/api/projects"),
                &token,
                serde_json::json!({"name": "garden"}),
            )
            .await,
            post_json(
                &c,
                format!("{base}/api/send"),
                &token,
                serde_json::json!({"text": "x", "images": [{"media_type": "image/png", "data": "AA=="}]}),
            )
            .await,
        ] {
            assert_eq!((status, v.as_str()), (501, Some(NOT_AVAILABLE)));
        }
        let (status, _) = post_json(
            &c,
            format!("{base}/api/send"),
            &token,
            serde_json::json!({"text": "plain", "spoken": true}),
        )
        .await;
        assert_eq!(status, 202);
        assert_eq!(fake.sent.lock().unwrap().len(), 1);
        server.stop().await;
    }

    /// The API check script (`scripts/remote-api-check.sh`, which later
    /// waves run against the Mac, `nightloom-cli serve` and the Fly
    /// machine) passes against both fakes: everything on the full host,
    /// and on the bare one the new routes reported as lacking, not failed.
    /// Skipped where bash, curl or jq is missing. Unix only: on Windows
    /// `bash` resolves to System32's WSL launcher ahead of PATH (CI's runner
    /// has no distribution, item 864), and the script is for Unix hosts.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_api_check_script_passes_against_both_hosts() {
        let have = |tool: &str| {
            std::process::Command::new("sh")
                .args(["-c", &format!("command -v {tool}")])
                .output()
                .is_ok_and(|o| o.status.success())
        };
        if !["bash", "curl", "jq"].into_iter().all(have) {
            eprintln!("skipped: needs bash, curl and jq");
            return;
        }
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/remote-api-check.sh");
        let run = |base: String, token: String| {
            let script = script.clone();
            async move {
                tokio::process::Command::new("bash")
                    .arg(script)
                    .args([base, token, "--write".into()])
                    .env("NO_PROXY", "*")
                    .output()
                    .await
                    .unwrap()
            }
        };
        let (server, _host, _tx, token) = up().await;
        let out = run(format!("http://{}", server.addr()), token).await;
        let text = String::from_utf8_lossy(&out.stdout);
        eprintln!("{text}");
        assert!(
            out.status.success(),
            "{text}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!text.contains("LACKS"), "{text}");
        assert!(text.contains("PASS  DELETE the scratch note"), "{text}");
        assert!(text.contains("PASS  GET its open blockers"), "{text}");
        server.stop().await;

        let (fake, _tx) = FakeHost::new();
        let token = token::generate();
        let server = Server::start_for_test(
            "127.0.0.1:0".parse().unwrap(),
            token.clone(),
            Arc::new(BareHost(fake)),
        )
        .await
        .unwrap();
        let out = run(format!("http://{}", server.addr()), token).await;
        let text = String::from_utf8_lossy(&out.stdout);
        eprintln!("{text}");
        assert!(out.status.success(), "{text}");
        assert!(
            text.contains("LACKS GET /api/rail (feature rail)"),
            "{text}"
        );
        assert!(
            text.contains("LACKS GET /api/nightshift (feature nightshift)"),
            "{text}"
        );
        server.stop().await;
    }

    // ---- item 246 wave 5 (wave 3 B1): Nightshift, Dream/Capture, state ----

    /// The body of `text` with its `## Answer` section taken out, and its
    /// front matter's lines but `status` — what an answer must not touch.
    fn without_answer(text: &str) -> (Vec<String>, String) {
        let split = crate::nightshift::frontmatter::split(text);
        let fm: Vec<String> = split
            .raw
            .iter()
            .filter(|l| !l.starts_with("status:"))
            .cloned()
            .collect();
        let body = split.body;
        let Some(start) = body.find("## Answer") else {
            return (fm, body);
        };
        let rest = &body[start + 2..];
        let end = rest
            .find("\n## ")
            .map(|i| start + 2 + i + 1)
            .unwrap_or(body.len());
        (fm, format!("{}{}", &body[..start], &body[end..]))
    }

    /// Item 800: the phone reads the live saved prompts, name and body, in
    /// the file's order — none before the Mac wrote any, never a trashed one.
    #[tokio::test]
    async fn phone_reads_the_live_saved_prompts() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let (status, empty) = get_json(&c, format!("{base}/api/saved-prompts"), &token).await;
        assert_eq!(status, 200);
        assert_eq!(empty, serde_json::json!({ "prompts": [] }));
        let dir = host.saved_prompts_home().unwrap();
        let doc = crate::saved_prompts::Doc {
            prompts: vec![
                crate::saved_prompts::Prompt {
                    id: "a".into(),
                    name: "spec".into(),
                    body: "Launch {item}".into(),
                    ..Default::default()
                },
                crate::saved_prompts::Prompt {
                    id: "b".into(),
                    name: "gone".into(),
                    body: "x".into(),
                    deleted: Some(1),
                    ..Default::default()
                },
            ],
        };
        crate::saved_prompts::write(&dir, &doc).unwrap();
        let (status, listed) = get_json(&c, format!("{base}/api/saved-prompts"), &token).await;
        assert_eq!(status, 200);
        assert_eq!(
            listed,
            serde_json::json!({ "prompts": [{ "name": "spec", "body": "Launch {item}" }] })
        );
    }

    /// Item 805: the phone's feedback is one backlog item, his words
    /// verbatim, saved first; a resend with the same nonce is the same item.
    #[tokio::test]
    async fn phone_feedback_files_one_item_with_his_words_verbatim() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let r = c
            .post(format!("{base}/api/feedback"))
            .json(&serde_json::json!({"text": "x"}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 401);
        let words = "From the phone: the  send button\nhides behind the keyboard.";
        let body = serde_json::json!({
            "text": words, "chat": "abc", "chat_title": "Phone", "project": "nightloom", "nonce": "n805"
        });
        let (status, sent) =
            post_json(&c, format!("{base}/api/feedback"), &token, body.clone()).await;
        assert_eq!(status, 201, "{sent}");
        let file = sent["filed"]["file"].as_str().unwrap().to_string();
        let item = std::fs::read_to_string(host.nightshift.join(&file)).unwrap();
        assert!(
            item.contains(&format!("## What Swaraag said\n{words}\n")),
            "{item}"
        );
        assert!(item.contains("feedback_from: \"the phone page\""), "{item}");
        assert!(item.contains("- Chat: `abc` \"Phone\" in project nightloom"));
        // The same try again: the same answer, no second item.
        let (status, again) = post_json(&c, format!("{base}/api/feedback"), &token, body).await;
        assert_eq!(status, 201);
        assert_eq!(again["filed"]["item"], sent["filed"]["item"]);
        let count = std::fs::read_dir(host.nightshift.join("backlog"))
            .unwrap()
            .filter(|e| {
                e.as_ref().is_ok_and(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .contains("feedback-from-the-phone")
                })
            })
            .count();
        assert_eq!(count, 1);
        // Saved first, then marked filed.
        assert!(crate::feedback::pending(&host.nightshift.join("feedback-home")).is_empty());
        let (status, _) = post_json(
            &c,
            format!("{base}/api/feedback"),
            &token,
            serde_json::json!({"text": "  "}),
        )
        .await;
        assert_eq!(status, 400);
        server.stop().await;
    }

    /// Item 815: the phone's photo button — an image with no words files
    /// as an item with the image beside it; a big body is refused by size.
    #[tokio::test]
    async fn phone_feedback_takes_an_image() {
        use base64::Engine as _;
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let jpeg = [0xFFu8, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4];
        let data = base64::engine::general_purpose::STANDARD.encode(jpeg);
        let (status, sent) = post_json(
            &c,
            format!("{base}/api/feedback"),
            &token,
            serde_json::json!({"text": "", "images": [{"data": data, "kind": "paste"}]}),
        )
        .await;
        assert_eq!(status, 201, "{sent}");
        let file = sent["filed"]["file"].as_str().unwrap().to_string();
        let item = std::fs::read_to_string(host.nightshift.join(&file)).unwrap();
        let at = item.find("](shots/").expect("linked") + 2;
        let rel = &item[at..at + item[at..].find(')').unwrap()];
        assert_eq!(
            std::fs::read(host.nightshift.join("backlog").join(rel)).unwrap(),
            jpeg
        );
        let (status, why) = post_json(
            &c,
            format!("{base}/api/feedback"),
            &token,
            serde_json::json!({"text": "x", "images": [{"data": "PHN2Zz4="}]}),
        )
        .await;
        assert_eq!(status, 409, "{why}");
        let filed = || std::fs::read_dir(host.nightshift.join("backlog")).map_or(0, |d| d.count());
        let before = filed();
        let huge = "A".repeat(60 * 1024 * 1024);
        // The server answers before the body is all read and then closes,
        // so the client sees the 413 or a reset while still writing — a
        // race on loopback that Windows loses (error 10053, item 864), as
        // `/api/send`'s limit test says. Either way nothing is filed.
        match c
            .post(format!("{base}/api/feedback"))
            .bearer_auth(&token)
            .json(&serde_json::json!({"text": "x", "images": [{"data": huge}]}))
            .send()
            .await
        {
            Ok(r) => assert_eq!(r.status(), 413),
            Err(e) => assert!(e.is_request(), "{e}"),
        }
        assert_eq!(filed(), before, "nothing filed");
        server.stop().await;
    }

    #[tokio::test]
    async fn nightshift_routes_read_the_queue_mornings_and_blockers_and_take_an_answer() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();

        // Every route needs the bearer.
        for (m, path) in [
            ("GET", "/api/nightshift"),
            ("GET", "/api/nightshift/p1/queue"),
            ("GET", "/api/nightshift/p1/items/017"),
            ("POST", "/api/nightshift/p1/items"),
            ("GET", "/api/nightshift/p1/blockers"),
            ("GET", "/api/nightshift/p1/blockers/021"),
            ("POST", "/api/nightshift/p1/blockers/021/answer"),
            ("GET", "/api/nightshift/p1/mornings"),
            ("GET", "/api/nightshift/p1/mornings/2026-09-11.md"),
            ("POST", "/api/dream"),
            ("POST", "/api/capture"),
        ] {
            let r = c
                .request(m.parse().unwrap(), format!("{base}{path}"))
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), 401, "{m} {path}");
        }

        // The state names it, with the palette and the pause.
        let (_, st) = get_json(&c, format!("{base}/api/state"), &token).await;
        let features: Vec<String> = serde_json::from_value(st["features"].clone()).unwrap();
        assert_eq!(features.iter().filter(|f| *f == "nightshift").count(), 1);
        assert_eq!(st["palette"], "C");
        assert_eq!(st["look"], "classic");
        assert_eq!(st["limit_pause"]["chat"], "abc");
        assert_eq!(st["limit_pause"]["window"], "five_hour");
        // Item 1294c: when it paused, so the phone's ring fills from the real pause.
        assert_eq!(st["limit_pause"]["paused_at"], 1_789_696_200);

        let (code, v) = get_json(&c, format!("{base}/api/nightshift"), &token).await;
        assert_eq!(code, 200, "{v}");
        assert_eq!(v[0]["id"], "p1");
        assert_eq!(v[0]["name"], "Value generalization");
        assert_eq!(v[0]["kind"], "research");
        assert_eq!(v[0]["live"], false);
        assert_eq!(v[0]["items"], 1);
        assert_eq!(v[0]["open_blockers"], 1);
        assert_eq!(v[0]["newest_morning"], "2026-09-11.md");

        let (code, q) = get_json(&c, format!("{base}/api/nightshift/p1/queue"), &token).await;
        assert_eq!(code, 200, "{q}");
        assert_eq!(q["items"][0]["id"], "017");
        assert_eq!(q["items"][0]["order"], 0);

        let (code, item) =
            get_json(&c, format!("{base}/api/nightshift/p1/items/017"), &token).await;
        assert_eq!(code, 200, "{item}");
        assert!(
            item["title"].as_str().unwrap().contains("Stuart Armstrong"),
            "{item}"
        );
        assert!(item["body"].as_str().unwrap().contains("## "), "{item}");
        assert!(!item["body"].as_str().unwrap().starts_with("---"));
        let (code, _) = get_json(&c, format!("{base}/api/nightshift/p1/items/999"), &token).await;
        assert_eq!(code, 404);
        let (code, _) = get_json(&c, format!("{base}/api/nightshift/p9/queue"), &token).await;
        assert_eq!(code, 404);

        let (code, bl) = get_json(&c, format!("{base}/api/nightshift/p1/blockers"), &token).await;
        assert_eq!(code, 200, "{bl}");
        assert_eq!(bl["blockers"][0]["id"], "021");
        assert!(
            bl["blockers"][0]["question"]
                .as_str()
                .unwrap()
                .contains("METHOD")
        );
        let (code, b) =
            get_json(&c, format!("{base}/api/nightshift/p1/blockers/021"), &token).await;
        assert_eq!(code, 200, "{b}");
        assert!(b["guess"].as_str().unwrap().contains("narrow curl"), "{b}");
        assert_eq!(b["status"], "open");

        let (code, m) = get_json(&c, format!("{base}/api/nightshift/p1/mornings"), &token).await;
        assert_eq!(code, 200, "{m}");
        assert_eq!(m[0]["name"], "2026-09-11.md");
        assert_eq!(
            m.as_array().unwrap().len(),
            1,
            "LATEST.md is the same page twice"
        );
        let (code, page) = get_json(
            &c,
            format!("{base}/api/nightshift/p1/mornings/2026-09-11.md"),
            &token,
        )
        .await;
        assert_eq!(code, 200, "{page}");
        assert!(!page["text"].as_str().unwrap().is_empty());
        let (code, _) = get_json(
            &c,
            format!("{base}/api/nightshift/p1/mornings/nope.md"),
            &token,
        )
        .await;
        assert_eq!(code, 404);

        // An answer writes the Answer section and the status, nothing else.
        let file = host.nightshift.join("blockers");
        let file = std::fs::read_dir(&file)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.to_string_lossy().contains("021-"))
            .unwrap();
        let before = std::fs::read_to_string(&file).unwrap();
        let (code, _) = post_json(
            &c,
            format!("{base}/api/nightshift/p1/blockers/021/answer"),
            &token,
            serde_json::json!({"answer": "   "}),
        )
        .await;
        assert_eq!(code, 400);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        let (code, v) = post_json(
            &c,
            format!("{base}/api/nightshift/p1/blockers/021/answer"),
            &token,
            serde_json::json!({"answer": "Grant the narrow curl."}),
        )
        .await;
        assert_eq!(code, 200, "{v}");
        assert_eq!(v["status"], "answered");
        assert_eq!(v["answer"], "Grant the narrow curl.");
        let after = std::fs::read_to_string(&file).unwrap();
        assert!(after.contains("status: answered"), "{after}");
        assert!(
            after.contains("## Answer\nGrant the narrow curl."),
            "{after}"
        );
        assert_eq!(without_answer(&before), without_answer(&after));
        let (_, bl) = get_json(&c, format!("{base}/api/nightshift/p1/blockers"), &token).await;
        assert_eq!(bl["blockers"], serde_json::json!([]), "no longer open");

        // A new item: his words under his heading, appended to the queue.
        let (code, v) = post_json(
            &c,
            format!("{base}/api/nightshift/p1/items"),
            &token,
            serde_json::json!({"title": "  ", "said": "x"}),
        )
        .await;
        assert_eq!(code, 400, "{v}");
        // A newline in the title would write a front-matter key of its own.
        let (code, v) = post_json(
            &c,
            format!("{base}/api/nightshift/p1/items"),
            &token,
            serde_json::json!({"title": "Sneaky\nstatus: done", "said": "x"}),
        )
        .await;
        assert_eq!(code, 400, "{v}");
        let (code, v) = post_json(
            &c,
            format!("{base}/api/nightshift/p1/items"),
            &token,
            serde_json::json!({"title": "Answer blockers from the phone", "said": "most answers are one word", "nonce": "item-n1"}),
        )
        .await;
        assert_eq!(code, 201, "{v}");
        let id = v["id"].as_str().unwrap().to_string();
        assert!(id.parse::<u32>().unwrap() > 17, "{id}");
        // The phone's Create again after a lost reply (wave 4 C1): the same
        // nonce gets the same id, and no second item is written.
        let (code, again) = post_json(
            &c,
            format!("{base}/api/nightshift/p1/items"),
            &token,
            serde_json::json!({"title": "Answer blockers from the phone", "said": "most answers are one word", "nonce": "item-n1"}),
        )
        .await;
        assert_eq!(code, 201, "{again}");
        assert_eq!(again["id"], v["id"]);
        let (_, item) = get_json(&c, format!("{base}/api/nightshift/p1/items/{id}"), &token).await;
        assert_eq!(item["kind"], "research", "the project's kind");
        assert_eq!(item["status"], "todo");
        assert!(
            item["body"]
                .as_str()
                .unwrap()
                .contains("## What Swaraag said\n\nmost answers are one word\n"),
            "{item}"
        );
        let (_, q) = get_json(&c, format!("{base}/api/nightshift/p1/queue"), &token).await;
        let ids: Vec<&str> = q["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["017", id.as_str()], "appended to the queue");
        server.stop().await;
        let _ = std::fs::remove_dir_all(&host.nightshift);
    }

    #[tokio::test]
    async fn a_host_without_nightshift_says_not_on_this_host_and_lists_no_feature() {
        let (fake, _tx) = FakeHost::new();
        let scratch = fake.nightshift.clone();
        let token = token::generate();
        let server = Server::start_for_test(
            "127.0.0.1:0".parse().unwrap(),
            token.clone(),
            Arc::new(BareHost(fake)),
        )
        .await
        .unwrap();
        let base = format!("http://{}", server.addr());
        let c = client();
        let (_, st) = get_json(&c, format!("{base}/api/state"), &token).await;
        assert!(
            !st["features"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f == "nightshift")
        );
        assert_eq!(st["palette"], serde_json::Value::Null);
        assert_eq!(st["look"], serde_json::Value::Null);
        assert_eq!(st["limit_pause"], serde_json::Value::Null);
        for path in [
            "/api/nightshift",
            "/api/nightshift/p1/queue",
            "/api/nightshift/p1/blockers/021",
        ] {
            let (code, v) = get_json(&c, format!("{base}{path}"), &token).await;
            assert_eq!((code, v.as_str()), (501, Some(NOT_AVAILABLE)), "{path}");
        }
        let (code, v) = post_json(
            &c,
            format!("{base}/api/nightshift/p1/blockers/021/answer"),
            &token,
            serde_json::json!({"answer": "yes"}),
        )
        .await;
        assert_eq!((code, v.as_str()), (501, Some(NOT_AVAILABLE)));
        for path in ["/api/dream", "/api/capture"] {
            let (code, v) =
                post_json(&c, format!("{base}{path}"), &token, serde_json::json!({})).await;
            assert_eq!((code, v.as_str()), (501, Some(NOT_AVAILABLE)), "{path}");
        }
        server.stop().await;
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[tokio::test]
    async fn dream_and_capture_start_with_202_or_say_why_not() {
        let (server, host, _tx, token) = up().await;
        let base = format!("http://{}", server.addr());
        let c = client();
        let (code, v) = post_json(
            &c,
            format!("{base}/api/dream"),
            &token,
            serde_json::json!({}),
        )
        .await;
        assert_eq!(code, 202, "{v}");
        assert_eq!(v["status"], "started");
        let (code, v) = post_json(
            &c,
            format!("{base}/api/dream"),
            &token,
            serde_json::json!({}),
        )
        .await;
        assert_eq!(
            (code, v.as_str()),
            (409, Some("a dream is already running"))
        );
        let (code, _) = post_json(
            &c,
            format!("{base}/api/capture"),
            &token,
            serde_json::json!({}),
        )
        .await;
        assert_eq!(code, 202);
        assert_eq!(*host.passes.lock().unwrap(), vec!["dream", "capture"]);
        server.stop().await;
    }
}
