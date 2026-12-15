//! Item 1265g: the auto-compact clock for pinned asides — the chat's rule
//! (`nightloom_service::auto_compact::decide`, the same floor, the same
//! strict ledger), on the thread's own CLI session; the seed waits in the
//! thread's folder for its next question (`nightloom_service::aside_compact`
//! has the why and the use).
//!
//! [`replied`] (where `ask_aside` starts the thread's keep-warm run)
//! remembers its newest answer; [`sent`] forgets it and counts the send, so a
//! question that goes in while the ledger is being written drops that
//! compaction. [`tick`] runs inside the chat clock's tick
//! (`crate::auto_compact`), after its Settings switch is read.

use crate::AppState;
use nightloom_service::agent::AgentSpec;
use nightloom_service::agent::aside_pin;
use nightloom_service::agent::cli_session;
use nightloom_service::aside_compact::{self, Pending, ThreadFile};
use nightloom_service::auto_compact::{self, ChatFile, Decision, Facts, Last};
use nightloom_service::compact_ledger::{self, Folder};
use nightloom_service::keep_warm::{self, Reply};
use nightloom_service::{ClaudeCodeAgent, PassSpec, tuning};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
struct Tracked {
    chat: String,
    thread: String,
    /// The chat's `ask/<id>` folder (its "never auto-compact").
    chat_dir: PathBuf,
    /// The thread's own folder (its keep-warm files and [`ThreadFile`]).
    dir: PathBuf,
    /// The thread's session the answer left.
    session: String,
    reply: Reply,
    model: Option<String>,
    /// The spec its next follow-up sends: the CLI and plan the ledger
    /// request runs on, and the workspace its session file is under.
    follow: AgentSpec,
}

/// The threads whose newest answer this run knows, and each thread's sends.
#[derive(Default, Clone)]
pub struct Asides(
    Arc<Mutex<HashMap<String, Tracked>>>,
    Arc<Mutex<HashMap<String, u64>>>,
);

impl Asides {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Tracked>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn sends(&self) -> std::sync::MutexGuard<'_, HashMap<String, u64>> {
        self.1.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn sends_of(&self, key: &str) -> u64 {
        self.sends().get(key).copied().unwrap_or(0)
    }
}

/// Threads with a compaction running.
static RUNNING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

fn running(key: &str) -> bool {
    RUNNING
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(key)
}

/// A thread's place in [`RUNNING`], given up when dropped.
struct Claim(String);

impl Claim {
    fn take(key: &str) -> Option<Self> {
        let mut r = RUNNING.lock().unwrap_or_else(|p| p.into_inner());
        r.insert(key.to_string()).then(|| Claim(key.to_string()))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        RUNNING
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.0);
    }
}

/// The thread's question is going out: nothing to compact until its answer,
/// and a compaction being written for it is dropped.
pub fn sent(app: &AppHandle, key: &str) {
    if let Some(a) = app.try_state::<Asides>() {
        a.map().remove(key);
        *a.sends().entry(key.to_string()).or_default() += 1;
    }
}

/// The thread answered: the rule counts from this answer.
#[allow(clippy::too_many_arguments)]
pub fn replied(
    app: &AppHandle,
    key: &str,
    chat: &str,
    thread: &str,
    chat_dir: &Path,
    dir: &Path,
    follow: &AgentSpec,
    session: &str,
    reply: Option<Reply>,
    model: Option<String>,
) {
    let Some(a) = app.try_state::<Asides>() else {
        return;
    };
    let Some(reply) = reply else {
        a.map().remove(key);
        return;
    };
    a.map().insert(
        key.to_string(),
        Tracked {
            chat: chat.to_string(),
            thread: thread.to_string(),
            chat_dir: chat_dir.to_path_buf(),
            dir: dir.to_path_buf(),
            session: session.to_string(),
            reply,
            model,
            follow: follow.clone(),
        },
    );
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The rule's facts for a remembered thread at `now`.
fn facts_of(
    holder: &crate::keep_warm::Holder,
    policy: &keep_warm::Policy,
    key: &str,
    t: &Tracked,
    now: i64,
) -> Facts {
    let warm = holder.0.status(key, Some(&t.dir), policy, now);
    // Item 1293: its pings on disk too (a relaunch forgets them).
    let touched_ms = crate::auto_compact::touched(warm.touched_ms, &t.dir, &t.reply);
    Facts {
        on: true,
        // His "never auto-compact this chat" covers its asides.
        never: ChatFile::load(&t.chat_dir).never,
        // An aside never hands off (item 1277).
        handed_off: false,
        claude_code: true,
        // Read from the chat's log at the attempt ([`compact`]): a private
        // chat's aside is refused there, before anything is asked.
        ordinary: true,
        reply: Some(t.reply),
        touched_ms,
        kept_warm: warm.scheduled,
        busy: running(key),
        // A question queued in an aside waits only behind a running one,
        // and a running one is not remembered ([`sent`]).
        queued: false,
        tried: ThreadFile::load(&t.dir).tried_reply_ms == Some(t.reply.sent_ms),
        floor: tuning::load(nightloom_service::project::config_dir().as_deref())
            .floor_for(t.model.as_deref()),
    }
}

/// The window's word on an aside's compaction.
#[derive(serde::Serialize, Clone)]
struct AsideCompactEvent {
    chat: String,
    thread: String,
    stage: &'static str,
    message: String,
    /// The thread's first words, to name it.
    title: Option<String>,
}

/// One look, from the chat clock's tick (its Settings switch is on).
pub async fn tick(app: &AppHandle, policy: &keep_warm::Policy, now: i64) {
    let (Some(a), Some(holder)) = (
        app.try_state::<Asides>(),
        app.try_state::<crate::keep_warm::Holder>(),
    ) else {
        return;
    };
    let threads: Vec<(String, Tracked)> = a
        .map()
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for (key, t) in threads {
        let facts = facts_of(&holder, policy, &key, &t, now);
        crate::auto_compact::guard_look(
            &format!("aside {} of chat {}", t.thread, t.chat),
            &facts,
            now,
        );
        if auto_compact::decide(&facts, now) != Decision::Compact {
            continue;
        }
        // Written before the attempt: one try per answer, whatever happens.
        let mut file = ThreadFile::load(&t.dir);
        file.tried_reply_ms = Some(t.reply.sent_ms);
        if file.save(&t.dir).is_err() {
            continue;
        }
        let Some(claim) = Claim::take(&key) else {
            continue;
        };
        let sends = a.sends_of(&key);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let out = compact(&app, &key, &t, sends).await;
            drop(claim);
            crate::wake::log(
                "auto-compact",
                &match &out {
                    Ok(_) => format!(
                        "aside {} of chat {}: compacted before its cache went cold",
                        t.thread, t.chat
                    ),
                    Err(e) => format!(
                        "aside {} of chat {}: not compacted, aside unchanged: {e}",
                        t.thread, t.chat
                    ),
                },
            );
            let mut file = ThreadFile::load(&t.dir);
            file.last = Some(Last {
                at_ms: now_ms(),
                ok: out.is_ok(),
                reason: out.as_ref().err().cloned(),
                trigger: auto_compact::TRIGGER_MAC.into(),
            });
            let _ = file.save(&t.dir);
            let _ = app.emit(
                "aside-compact",
                AsideCompactEvent {
                    chat: t.chat.clone(),
                    thread: t.thread.clone(),
                    stage: if out.is_ok() { "done" } else { "failed" },
                    message: match out {
                        Ok(m) => m,
                        Err(e) => e,
                    },
                    title: keep_warm::read_aside_title(&t.dir),
                },
            );
        });
    }
}

/// The session file's text and its newest finished reply (refused while a
/// reply runs past it).
fn read_session(workspace: &Path, session: &str) -> Result<(PathBuf, String, String), String> {
    let projects = cli_session::projects_dir().ok_or("no home folder")?;
    let path = cli_session::find(&projects, workspace, session).map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (leaf, mid) =
        aside_pin::finished_leaf_in(&text).ok_or("the aside has no finished answer yet")?;
    if mid {
        return Err("the aside's answer is still running".into());
    }
    Ok((path, text, leaf))
}

/// Compact thread `key`: the chat's record + ledger, on its own session;
/// the seed kept as its [`Pending`]. `sends` is the thread's send count when
/// the rule said compact — a question sent since drops it.
async fn compact(app: &AppHandle, key: &str, t: &Tracked, sends: u64) -> Result<String, String> {
    // Blocker 217's rule, as for the chat's own Compact: a private chat's
    // aside writes no record (an unknown mode reads as private).
    let state = app.try_state::<AppState>().ok_or("the app is closing")?;
    let (log, _) = crate::commands::aside::chat_log_and_ask_dir(&state, &t.chat).await?;
    if nightloom_service::store::mode_of_log(&log) != Some(nightloom_core::ChatMode::Normal) {
        return Err("Compact is off in a private chat's asides".into());
    }
    let workspace = t.follow.workspace.clone();
    let live = ThreadFile::load(&t.dir).live_mark(&t.session);
    let folder_dir = aside_compact::folder_dir(&workspace, &t.chat, &t.thread);
    let (ws, sid) = (workspace.clone(), t.session.clone());
    let (plan, leaf) = tokio::task::spawn_blocking(move || -> Result<_, String> {
        let (path, text, leaf) = read_session(&ws, &sid)?;
        let helpers = compact_ledger::helper_logs(&path, &text);
        let plan = compact_ledger::plan_with(
            Folder::live(folder_dir, live.as_ref()),
            &text,
            &helpers,
            &chrono::Local,
        )
        .map_err(|e| e.to_string())?;
        Ok((plan, leaf))
    })
    .await
    .map_err(|e| e.to_string())??;
    // The ledger request: the chat's — Sonnet, no tools, no session kept.
    let scratch = std::env::temp_dir().join("nightloom-compact-ledger");
    std::fs::create_dir_all(&scratch).map_err(|e| format!("no scratch folder: {e}"))?;
    let mut pass = PassSpec::new(t.follow.binary.clone(), Vec::new());
    pass.safe_mode = t.follow.safe_mode;
    pass.use_subscription = t.follow.use_subscription;
    let ledger_spec = compact_ledger::ledger_spec(&pass, &scratch);
    let request = plan.request.clone();
    let asked = auto_compact::ask_ledger(true, |n| {
        let spec = ledger_spec.clone();
        let request = compact_ledger::request_for(&request, n);
        async move {
            let outcome = ClaudeCodeAgent::new(spec)
                .run_turn(request.as_str(), &CancellationToken::new(), &mut |_| {})
                .await
                .map_err(|e| e.to_string())?;
            if outcome.is_error {
                return Err(outcome.text.trim().to_string());
            }
            Ok(outcome.text)
        }
    })
    .await;
    let reply = asked.reply?;
    // The thread as it is now: unchanged since the rule said compact, or
    // nothing is written.
    let moved = || "A message went in while compacting — nothing changed".to_string();
    let a = app.try_state::<Asides>().ok_or("the app is closing")?;
    if a.sends_of(key) != sends {
        return Err(moved());
    }
    let (ws, sid) = (workspace.clone(), t.session.clone());
    let leaf_now = tokio::task::spawn_blocking(move || read_session(&ws, &sid).map(|r| r.2))
        .await
        .map_err(|e| e.to_string())??;
    if leaf_now != leaf {
        return Err(moved());
    }
    // The phone's answers in this thread now (review of 1265g): one more by
    // the next question makes the seed stale.
    let away = aside_compact::away_answers(
        &nightloom_service::aside_store::read_away(
            &t.chat_dir.join(nightloom_service::aside_store::AWAY_FILE),
            &t.chat,
        ),
        &t.thread,
    );
    let (sid, chat) = (t.session.clone(), t.chat.clone());
    let done = tokio::task::spawn_blocking(move || {
        plan.finish_with(&reply, &sid, &chat, true)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    let mut file = ThreadFile::load(&t.dir);
    file.pending = Some(Pending {
        from_session: t.session.clone(),
        leaf,
        seed: done.seed,
        record: done.record.to_string_lossy().into_owned(),
        turn: done.turn.clone(),
        at_ms: now_ms(),
        trigger: auto_compact::TRIGGER_MAC.into(),
        away,
        in_flight: false,
        undo: false,
    });
    file.save(&t.dir)?;
    // Nothing to compact again until its next answer.
    a.map().remove(key);
    Ok(format!(
        "Compacted at {} · {}",
        done.turn,
        aside_compact::DONE
    ))
}

/// His Undo on an aside's compaction (the toast's button): before its next
/// question the seed is dropped; after it, the next question goes back to
/// the full session.
#[tauri::command]
pub async fn aside_compact_undo(
    state: State<'_, AppState>,
    holder: State<'_, crate::keep_warm::Holder>,
    chat: String,
    thread: String,
) -> Result<aside_compact::Undone, String> {
    let key = keep_warm::aside_key(&chat, &thread);
    if running(&key) {
        return Err("This aside is compacting — undo once it is done".into());
    }
    let dir = crate::keep_warm::aside_dir(&state, &holder, &key)
        .await
        .ok_or("no such aside")?;
    let mut file = ThreadFile::load(&dir);
    let undone = aside_compact::undo(&mut file)?;
    file.save(&dir)?;
    Ok(undone)
}
