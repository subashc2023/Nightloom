//! The auto-compact clock (nightshift item 1063): the shell's half of
//! `nightloom_service::auto_compact`, which has the rule and the why.
//!
//! [`replied`] (called where keep-warm hears a reply) remembers each chat's
//! newest reply; [`sent`] forgets it as his message goes out. [`watch`]
//! looks every [`TICK`]: a remembered chat whose rule says
//! [`Decision::Compact`] is marked tried on disk and compacted through the
//! one path his click uses (`compact_cc::compact_chat`, trigger
//! `auto-cold`). Whether keep-warm still holds the cache is read from its
//! registry, so a chat is compacted only once its last ping has run.
//!
//! Only chats this run of the app has seen a reply in, or that it showed
//! (`auto_compact_chat` is asked for the open chat), are remembered: a
//! chat in no tab is left as it is.
//!
//! A chat with a message waiting to go is never compacted ([`queued_for`]):
//! the backend knows a chat whose agent spec is kept for a later send (a
//! scheduled message or a limit resume, `reserve_chat_agent`, backlog
//! 535), but that spec is gone after a relaunch and a message queued
//! behind a turn never reserves one; the window's own list (the scheduled
//! entries of `scheduled.svelte.ts`, the queue of `drafts.svelte.ts`) is
//! the whole truth, so the window also reports its chats with a message
//! waiting through [`auto_compact_queued`], and either source holds the
//! chat.

use crate::AppState;
use nightloom_core::{ChatMode, Session};
use nightloom_service::auto_compact::{self, ChatFile, Decision, Facts, Last};
use nightloom_service::keep_warm::{self, Reply};
use nightloom_service::tuning;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager, State};

/// How often the rule is looked at.
const TICK: Duration = Duration::from_secs(30);

#[derive(Clone)]
struct Tracked {
    project: Option<String>,
    /// The chat's `ask/<id>` folder (its keep-warm files and ours).
    dir: PathBuf,
    reply: Reply,
    /// The model the reply ran on (the per-model floor).
    model: Option<String>,
    ordinary: bool,
    claude_code: bool,
}

/// The chats whose newest reply this run knows, and the chats the window
/// last said have a message waiting to go.
#[derive(Default, Clone)]
pub struct Auto(
    Arc<Mutex<HashMap<String, Tracked>>>,
    Arc<Mutex<HashSet<String>>>,
);

impl Auto {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Tracked>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn waiting(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.1.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Whether chat `chat` has a message waiting to go: a spec kept for a later
/// send (a scheduled message or a limit resume), or a chat the window
/// reported (scheduled, queued or held).
pub(crate) fn queued_for(app: &AppHandle, state: &AppState, chat: &str) -> bool {
    state.agents.reserved(chat)
        || app
            .try_state::<Auto>()
            .is_some_and(|a| a.waiting().contains(chat))
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn config_dir() -> Option<PathBuf> {
    nightloom_service::project::config_dir()
}

fn track(app: &AppHandle, session: &Session, dir: &std::path::Path) {
    let Some(auto) = app.try_state::<Auto>() else {
        return;
    };
    let Some(reply) = keep_warm::reply_of(session) else {
        auto.map().remove(&session.id);
        return;
    };
    auto.map().insert(
        session.id.clone(),
        Tracked {
            project: nightloom_service::cache_miss::project_of(dir),
            dir: dir.to_path_buf(),
            reply,
            model: keep_warm::reply_model(session),
            ordinary: session.mode() == ChatMode::Normal,
            claude_code: crate::resume_of(session).is_some(),
        },
    );
}

/// The chat's turn ended with a reply: the rule counts from it.
pub fn replied(app: &AppHandle, session: &Session, dir: &std::path::Path) {
    track(app, session, dir);
    // Item 1271: the busy stretch counts the reply's context and requests.
    if let Some(reply) = keep_warm::reply_of(session) {
        let model = keep_warm::reply_model(session);
        let floor = tuning::load(config_dir().as_deref()).floor_for(model.as_deref());
        crate::busy_stretch::replied(
            app,
            &session.id,
            reply.context,
            floor,
            crate::busy_stretch::requests_of_last_turn(session),
        );
    }
}

/// His message is going out: nothing to compact until its reply.
pub fn sent(app: &AppHandle, chat: &str) {
    crate::busy_stretch::sent(app, chat);
    if let Some(auto) = app.try_state::<Auto>() {
        auto.map().remove(chat);
    }
}

/// Tick for the life of the app.
pub fn watch(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(TICK).await;
            tick(&app).await;
        }
    });
}

/// The rule's facts for a remembered chat, as they stand at `now`.
#[allow(clippy::too_many_arguments)]
fn facts_of(
    app: &AppHandle,
    state: &AppState,
    holder: &crate::keep_warm::Holder,
    policy: &keep_warm::Policy,
    on: bool,
    chat: &str,
    t: &Tracked,
    now: i64,
) -> Facts {
    let file = ChatFile::load(&t.dir);
    let warm = holder.0.status(chat, Some(&t.dir), policy, now);
    Facts {
        on,
        never: file.never,
        // Item 1113: a chat a next chat continues is never compacted.
        handed_off: keep_warm::handed_off_once(&t.dir),
        claude_code: t.claude_code,
        ordinary: t.ordinary,
        reply: Some(t.reply),
        touched_ms: warm.touched_ms,
        kept_warm: warm.scheduled,
        busy: state.agents.busy(chat) || crate::commands::compact_cc::running(chat),
        queued: queued_for(app, state, chat),
        tried: file.tried_reply_ms == Some(t.reply.sent_ms),
        // Item 1246: his Settings → Tuning floors, read at every tick.
        floor: tuning::load(config_dir().as_deref()).floor_for(t.model.as_deref()),
    }
}

async fn tick(app: &AppHandle) {
    let (Some(auto), Some(state), Some(holder)) = (
        app.try_state::<Auto>(),
        app.try_state::<AppState>(),
        app.try_state::<crate::keep_warm::Holder>(),
    ) else {
        return;
    };
    let on = auto_compact::load_default(config_dir().as_deref());
    if !on {
        return;
    }
    let chats: Vec<(String, Tracked)> = auto
        .map()
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let policy = keep_warm::Policy::load(config_dir().as_deref());
    let now = now_ms();
    // Item 1265g: pinned asides, by the same rule on their own sessions.
    crate::auto_compact_aside::tick(app, &policy, now).await;
    for (chat, t) in chats {
        let facts = facts_of(app, &state, &holder, &policy, on, &chat, &t, now);
        // Item 1271: the busy-stretch summary, by its own rule.
        crate::busy_stretch::look(app, &chat, t.project.clone(), &facts, t.model.as_deref());
        if auto_compact::decide(&facts, now) != Decision::Compact {
            continue;
        }
        // Written before the attempt: one try per reply, whatever happens.
        if auto_compact::mark_tried(&t.dir, t.reply.sent_ms).is_err() {
            continue;
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let Some(state) = app.try_state::<AppState>() else {
                return;
            };
            let out = crate::commands::compact_cc::compact_chat(
                &app,
                &state,
                chat.clone(),
                t.project.clone(),
                Some(auto_compact::TRIGGER_MAC.into()),
                Some("mac".into()),
            )
            .await;
            crate::wake::log(
                "auto-compact",
                &match &out {
                    Ok(_) => format!("chat {chat}: compacted before its cache went cold"),
                    Err(e) => format!("chat {chat}: not compacted, chat unchanged: {e}"),
                },
            );
            let _ = auto_compact::mark_outcome(
                &t.dir,
                Last {
                    at_ms: now_ms(),
                    ok: out.is_ok(),
                    reason: out.err(),
                    trigger: auto_compact::TRIGGER_MAC.into(),
                },
            );
        });
    }
}

/// His Settings switch and the floor it shows.
#[derive(serde::Serialize)]
pub struct DefaultReply {
    on: bool,
    /// The default floor (Opus, unknown models); `fable_floor` and
    /// `sonnet_never` are the per-model ones — his Settings → Tuning values
    /// (item 1246, `tuning::Tuning::floor_for`).
    floor: u64,
    fable_floor: u64,
    sonnet_never: bool,
}

fn default_reply() -> DefaultReply {
    let t = tuning::load(config_dir().as_deref());
    DefaultReply {
        on: auto_compact::load_default(config_dir().as_deref()),
        floor: t.opus_floor,
        fable_floor: t.fable_floor,
        sonnet_never: t.sonnet_never,
    }
}

#[tauri::command]
pub async fn auto_compact_default() -> Result<DefaultReply, String> {
    Ok(default_reply())
}

#[tauri::command]
pub async fn auto_compact_set_default(on: bool) -> Result<DefaultReply, String> {
    let dir = config_dir().ok_or("no config folder")?;
    auto_compact::save_default(&dir, on)?;
    Ok(default_reply())
}

/// A chat's "never auto-compact".
#[derive(serde::Serialize)]
pub struct ChatReply {
    never: bool,
    /// Item 1113 (1110): the clock will compact this chat before its cache
    /// goes cold, so the away wrap-up yields to it (`will_compact`).
    takes: bool,
    /// The model the chat's newest reply ran on, when this run knows one
    /// (the phone's row shows the model's floor).
    model: Option<String>,
}

/// The model `chat`'s newest reply ran on, for a chat this run remembers.
// The `let` ends the map guard's borrow of `auto` before it drops.
#[allow(clippy::let_and_return)]
fn model_of(app: &AppHandle, chat: &str) -> Option<String> {
    let auto = app.try_state::<Auto>()?;
    let m = auto.map().get(chat)?.model.clone();
    m
}

/// Whether the clock will compact `chat` (`auto_compact::will_compact`):
/// `false` for a chat this run does not remember a reply in.
fn takes(app: &AppHandle, state: &AppState, chat: &str) -> bool {
    let (Some(auto), Some(holder)) = (
        app.try_state::<Auto>(),
        app.try_state::<crate::keep_warm::Holder>(),
    ) else {
        return false;
    };
    let Some(t) = auto.map().get(chat).cloned() else {
        return false;
    };
    let on = auto_compact::load_default(config_dir().as_deref());
    let policy = keep_warm::Policy::load(config_dir().as_deref());
    let now = now_ms();
    let facts = facts_of(app, state, &holder, &policy, on, chat, &t, now);
    auto_compact::will_compact(&facts, now)
}

/// The chat's `ask/<id>` folder; asking also remembers its newest reply,
/// so a chat shown after a restart is under the rule without a new reply.
async fn chat_dir(
    app: &AppHandle,
    state: &AppState,
    chat: &str,
    project: Option<&str>,
) -> Result<PathBuf, String> {
    let target = crate::commands::chat::chat_target(state, chat, project).await?;
    let log_dir = state.log_dir().await;
    let open = target.lock().await;
    let session = open.as_ref().ok_or("no chat is open")?;
    let dir = crate::keep_warm::ask_dir(session, &log_dir);
    let known = app
        .try_state::<Auto>()
        .is_some_and(|a| a.map().contains_key(&session.id));
    if !known && !state.agents.busy(&session.id) {
        track(app, session, &dir);
    }
    Ok(dir)
}

#[tauri::command]
pub async fn auto_compact_chat(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: String,
    project: Option<String>,
) -> Result<ChatReply, String> {
    let dir = chat_dir(&app, &state, &chat, project.as_deref()).await?;
    Ok(ChatReply {
        never: ChatFile::load(&dir).never,
        takes: takes(&app, &state, &chat),
        model: model_of(&app, &chat),
    })
}

#[tauri::command]
pub async fn auto_compact_chat_set(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: String,
    project: Option<String>,
    never: bool,
) -> Result<ChatReply, String> {
    let dir = chat_dir(&app, &state, &chat, project.as_deref()).await?;
    let never = auto_compact::set_never(&dir, never)?.never;
    Ok(ChatReply {
        never,
        takes: takes(&app, &state, &chat),
        model: model_of(&app, &chat),
    })
}

/// The window's chats with a message waiting to go — scheduled, queued
/// behind a turn, or held (the whole set each time; an empty list clears
/// it). The window calls it whenever that set changes and at start.
#[tauri::command]
pub fn auto_compact_queued(app: AppHandle, chats: Vec<String>) {
    if let Some(auto) = app.try_state::<Auto>() {
        *auto.waiting() = chats.into_iter().collect();
    }
}
