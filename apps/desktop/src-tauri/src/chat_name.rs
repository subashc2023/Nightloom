//! Chats name themselves (nightshift backlog 209), as the process around
//! `nightloom_service::chat_name`: after an agent turn lands, [`after_turn`]
//! asks the service whether a naming is due and, if so, spawns it — a
//! fresh Haiku CLI process with no tools and no session — and returns at
//! once. The turn has already ended and released nothing it waits on, so a
//! naming never delays or blocks a chat.
//!
//! When the title comes back, the chat's log is locked (its one writer if
//! it is held, else loaded from disk, as `rename_session` does) and the
//! title is recorded `by: model` only if the service's `may_record` still
//! holds — so a name he typed while it ran stands. The window is told by a
//! `chat-titled` event and refreshes its list. A failure keeps the old
//! title and is logged to stderr; nothing is shown.
//!
//! Only on the Claude Code engine (it is called from `send_agent` alone):
//! the API engine names its chats with its own model (`Chat::enable_titles`).
//!
//! A chat in a research thread is named as a series (item 1037,
//! `nightloom_service::chat_series`): the thread's other chats are listed
//! in the task — before the turn, for the series the namer is shown, and
//! again after it, so the number is the next one when it lands.

use crate::AppState;
use nightloom_core::{Session, TitleBy};
use nightloom_service::AgentSpec;
use nightloom_service::chat_name::{self, Exchange, NamingJob};
use nightloom_service::chat_series;
use nightloom_service::{ClaudeCodeAgent, PassSpec, store};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;

/// Chats with a naming in flight: a second reply before the first naming
/// lands does not start another.
static IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

#[derive(Serialize, Clone)]
struct ChatTitled {
    chat: String,
    title: String,
}

/// Start a naming for `session` if one is due. `chat` is the chat's own
/// agent spec, whose binary, safe mode and subscription the naming uses.
pub fn after_turn(app: &AppHandle, session: &Session, chat: &AgentSpec) {
    let Some(job) = chat_name::plan(session) else {
        return;
    };
    let id = session.id.clone();
    // Item 1037: in a thread, what the series form needs, read now while
    // the session is borrowed; the listing runs in the task.
    let thread = session.thread().map(|slug| InThread {
        slug: slug.to_string(),
        exchanges: chat_name::exchanges(session),
        dir: session
            .log_path()
            .and_then(Path::parent)
            .map(Path::to_path_buf),
    });
    {
        let mut busy = IN_FLIGHT.lock().unwrap_or_else(|p| p.into_inner());
        if !busy.insert(id.clone()) {
            return;
        }
    }
    let mut pass = PassSpec::new(chat.binary.clone(), Vec::new());
    pass.safe_mode = chat.safe_mode;
    pass.use_subscription = chat.use_subscription;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        match run(&app, &id, &job, &pass, thread.as_ref()).await {
            Ok(Some(title)) => {
                let _ = app.emit(
                    "chat-titled",
                    ChatTitled {
                        chat: id.clone(),
                        title,
                    },
                );
            }
            Ok(None) => {}
            Err(e) => eprintln!("chat {id} not named ({:?}): {e}", job.pass),
        }
        IN_FLIGHT
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);
    });
}

/// A naming of a chat in a thread (item 1037): its slug, its exchanges for
/// the series-form message, and the folder its log is in (the thread's
/// other chats are beside it).
struct InThread {
    slug: String,
    exchanges: Vec<Exchange>,
    dir: Option<PathBuf>,
}

/// The titles of the other chats bound to thread `slug` in `dir`; empty
/// when the folder cannot be listed.
fn sibling_titles(dir: &Path, slug: &str, me: &str) -> Vec<String> {
    store::list(dir)
        .map(|all| {
            all.into_iter()
                .filter(|s| s.id != me && s.thread.as_deref() == Some(slug))
                .filter_map(|s| s.title)
                .collect()
        })
        .unwrap_or_default()
}

/// The thread's name for a keyword with no series to join: its `# Thread:`
/// heading in the open project when it is there, else its slug.
async fn thread_name(app: &AppHandle, slug: &str) -> String {
    let state = app.state::<AppState>();
    if let Some(project) = state.active().await {
        let notes = project.notes_dir();
        let slug2 = slug.to_string();
        let found = tauri::async_runtime::spawn_blocking(move || {
            nightloom_service::thread::list_threads(&notes)
                .into_iter()
                .find(|t| t.slug == slug2)
                .map(|t| t.title)
        })
        .await
        .ok()
        .flatten();
        if let Some(title) = found {
            return title;
        }
    }
    slug.to_string()
}

async fn siblings_of(app: &AppHandle, t: &InThread, id: &str) -> Vec<String> {
    let dir = match &t.dir {
        Some(d) => d.clone(),
        None => app.state::<AppState>().log_dir().await,
    };
    let (slug, me) = (t.slug.clone(), id.to_string());
    tauri::async_runtime::spawn_blocking(move || sibling_titles(&dir, &slug, &me))
        .await
        .unwrap_or_default()
}

/// One naming: the turn, the cleanup, the guarded record. `Ok(None)` when
/// the chat's title changed meanwhile (his rename) and nothing was written.
async fn run(
    app: &AppHandle,
    id: &str,
    job: &NamingJob,
    pass: &PassSpec,
    thread: Option<&InThread>,
) -> Result<Option<String>, String> {
    let scratch = std::env::temp_dir().join("nightloom-chat-name");
    std::fs::create_dir_all(&scratch).map_err(|e| format!("no scratch folder: {e}"))?;
    let spec = chat_name::spec_for(pass, &scratch);
    let named_as = match thread {
        Some(t) => Some((t, thread_name(app, &t.slug).await)),
        None => None,
    };
    let message = match &named_as {
        Some((t, name)) => chat_series::thread_message(
            job.pass,
            &t.exchanges,
            job.expected.as_deref(),
            &siblings_of(app, t, id).await,
            name,
        ),
        None => job.message.clone(),
    };
    let outcome = ClaudeCodeAgent::new(spec)
        .run_turn(message.as_str(), &CancellationToken::new(), &mut |_| {})
        .await
        .map_err(|e| format!("the naming turn failed: {e}"))?;
    if outcome.is_error {
        return Err(format!("the naming turn failed: {}", outcome.text.trim()));
    }
    let title = match &named_as {
        // Listed again: a chat of the series may have landed meanwhile.
        Some((t, name)) => chat_series::thread_result(
            &outcome.text,
            job.expected.as_deref(),
            &siblings_of(app, t, id).await,
            name,
        )
        .unwrap_or_default(),
        None => chat_name::clean_title(&outcome.text),
    };
    if title.is_empty() {
        return Err(format!("no usable title in {:?}", outcome.text));
    }
    let state = app.state::<AppState>();
    let recorded = if let Some((_, log)) = state.chats.find(id) {
        let mut open = log.lock().await;
        record(&mut open, job, &title)
    } else {
        let path = store::find_by_prefix(&state.log_dir().await, id).map_err(|e| e.to_string())?;
        let mut session = Session::load(&path).map_err(|e| e.to_string())?;
        record(&mut session, job, &title)
    };
    Ok(recorded.then_some(title))
}

fn record(session: &mut Session, job: &NamingJob, title: &str) -> bool {
    if !chat_name::may_record(session, job.expected.as_deref()) {
        return false;
    }
    if session.title() == Some(title) {
        return false;
    }
    session.record_title_by(title, TitleBy::Model);
    true
}
