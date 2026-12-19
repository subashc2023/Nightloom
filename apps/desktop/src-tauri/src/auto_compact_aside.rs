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
pub(crate) struct Tracked {
    pub(crate) chat: String,
    pub(crate) thread: String,
    /// The chat's `ask/<id>` folder (its "never auto-compact").
    chat_dir: PathBuf,
    /// The thread's own folder (its keep-warm files and [`ThreadFile`]).
    dir: PathBuf,
    /// The thread's session the answer left.
    session: String,
    reply: Reply,
    pub(crate) model: Option<String>,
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

/// Item 1271: a thread's place in the compaction lock, for the busy-stretch
/// swap's write.
pub(crate) fn claim(key: &str) -> Option<impl Drop> {
    Claim::take(key)
}

/// Item 1271: the thread's sends so far (a swap checks none went in).
pub(crate) fn sends_now(app: &AppHandle, key: &str) -> u64 {
    app.try_state::<Asides>().map_or(0, |a| a.sends_of(key))
}

/// Item 1271: make thread `t`'s busy-stretch summary.
pub(crate) async fn prepare_swap(
    app: &AppHandle,
    t: &Tracked,
    cancel: &CancellationToken,
) -> Result<Held, String> {
    prepare(app, t, cancel).await
}

/// Item 1271: tell the window an aside's compaction went in or did not
/// (the same event and toast, with its Undo, as its automatic one);
/// `at_send` when his question swapped it in (item 1355).
pub(crate) fn tell_done(app: &AppHandle, t: &Tracked, out: &Result<String, String>, at_send: bool) {
    let _ = app.emit(
        "aside-compact",
        AsideCompactEvent {
            chat: t.chat.clone(),
            thread: t.thread.clone(),
            stage: if out.is_ok() { "done" } else { "failed" },
            message: match out {
                Ok(m) => m.clone(),
                Err(e) => e.clone(),
            },
            title: keep_warm::read_aside_title(&t.dir),
            trigger: nightloom_service::busy_stretch::TRIGGER,
            at_send,
        },
    );
}

/// The thread's question is going out: nothing to compact until its answer,
/// and a compaction being written for it is dropped.
pub fn sent(app: &AppHandle, key: &str) {
    crate::busy_stretch::sent(app, key);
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
        forget_watch(dir);
        return;
    };
    // Item 1271: the busy stretch counts the answer's context.
    let floor = tuning::load(nightloom_service::project::config_dir().as_deref())
        .floor_for(model.as_deref());
    crate::busy_stretch::replied(app, key, reply.context, floor, None);
    let t = Tracked {
        chat: chat.to_string(),
        thread: thread.to_string(),
        chat_dir: chat_dir.to_path_buf(),
        dir: dir.to_path_buf(),
        session: session.to_string(),
        reply,
        model,
        follow: follow.clone(),
    };
    // Item 1341: kept in its folder too, so a relaunch watches it again.
    save_watch(dir, &Watch::of(key, &t));
    a.map().insert(key.to_string(), t);
}

/// Item 1341 (follow-up of 1336): a pinned aside's answer as the clock
/// needs it, kept in the thread's folder — the clock forgot a thread at a
/// relaunch (it was remembered only once it answered in this run), so one
/// left between an answer and its cold moment was never compacted. Only
/// what the rule and the compaction read: the answer's [`Reply`], its
/// session and model, and the four fields of its follow-up spec the
/// ledger request and the session read use (CLI, plan, safe mode,
/// workspace) — no prompt, no settings, nothing secret.
pub(crate) const WATCH_FILE: &str = keep_warm::ASIDE_WATCH_FILE;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub(crate) struct Watch {
    key: String,
    chat: String,
    thread: String,
    session: String,
    sent_ms: i64,
    context: u64,
    one_hour: bool,
    #[serde(default)]
    model: Option<String>,
    binary: String,
    workspace: PathBuf,
    #[serde(default)]
    safe_mode: bool,
    #[serde(default)]
    use_subscription: bool,
    /// 1344 review: the follow-up spec's model and effort, so a relaunch
    /// pings the thread as it would have been pinged (effort shapes no
    /// prefix print, so the gate cannot catch a different one). A file
    /// written before them (`kept_follow` false) is not re-armed.
    #[serde(default)]
    follow_model: Option<String>,
    #[serde(default)]
    follow_effort: Option<String>,
    #[serde(default)]
    kept_follow: bool,
}

impl Watch {
    fn of(key: &str, t: &Tracked) -> Self {
        Watch {
            key: key.to_string(),
            chat: t.chat.clone(),
            thread: t.thread.clone(),
            session: t.session.clone(),
            sent_ms: t.reply.sent_ms,
            context: t.reply.context,
            one_hour: t.reply.one_hour,
            model: t.model.clone(),
            binary: t.follow.binary.clone(),
            workspace: t.follow.workspace.clone(),
            safe_mode: t.follow.safe_mode,
            use_subscription: t.follow.use_subscription,
            follow_model: t.follow.model.clone(),
            follow_effort: t.follow.effort.clone(),
            kept_follow: true,
        }
    }

    /// The thread as the clock remembers it, found in `dir` (its folder,
    /// `<chat's ask dir>/asides/<thread>`).
    fn tracked(self, dir: &Path) -> Option<(String, Tracked)> {
        let chat_dir = dir.parent()?.parent()?.to_path_buf();
        let mut follow = AgentSpec::new(self.workspace);
        follow.binary = self.binary;
        follow.safe_mode = self.safe_mode;
        follow.use_subscription = self.use_subscription;
        Some((
            self.key,
            Tracked {
                chat: self.chat,
                thread: self.thread,
                chat_dir,
                dir: dir.to_path_buf(),
                session: self.session,
                reply: Reply {
                    sent_ms: self.sent_ms,
                    context: self.context,
                    one_hour: self.one_hour,
                },
                model: self.model,
                follow,
            },
        ))
    }
}

fn save_watch(dir: &Path, w: &Watch) {
    let Ok(text) = serde_json::to_string(w) else {
        return;
    };
    // Its folder is made at the answer (its title, its print); one gone
    // since (the thread deleted) is not made again.
    if !dir.is_dir() {
        return;
    }
    let path = dir.join(WATCH_FILE);
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Item 1341: the thread's question is going out (or its answer left no
/// cache): a relaunch has nothing of it to watch until its next answer.
pub(crate) fn forget_watch(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(WATCH_FILE));
}

/// Item 1341 (review): whether thread `thread` is still open in its chat —
/// the window's own record of the chat's asides (`aside_store::ASIDES_FILE`
/// in `chat_dir`, its `open` list, each by the `uid` the window asks and
/// closes it by). A dismissed thread (moved to `past`, or gone) and a chat
/// with no record are not.
fn still_open(chat_dir: &Path, thread: &str) -> bool {
    nightloom_service::aside_store::read_asides(chat_dir)
        .and_then(|doc| doc.get("open").and_then(|o| o.as_array()).cloned())
        .is_some_and(|open| {
            open.iter()
                .any(|a| a.get("uid").and_then(|u| u.as_str()) == Some(thread))
        })
}

/// Item 1341 (review): the aside `thread` was closed (its ×): the clock
/// forgets it and a relaunch does not bring it back — he no longer sees it,
/// so no compaction (and no toast) for it.
pub fn closed(app: &AppHandle, thread: &str) {
    let Some(a) = app.try_state::<Asides>() else {
        return;
    };
    a.map().retain(|_, t| {
        let keep = t.thread != thread;
        if !keep {
            forget_watch(&t.dir);
        }
        keep
    });
}

/// Item 1341: the pinned asides answered at or after `since_ms`, from every
/// chat's ask folder (`<sessions>/ask/<chat>/asides/<thread>/`) in `dirs`
/// (each project's sessions folder and the unfiled one) — whether their
/// chat was written lately or not — that are still open in their chat. `exists(workspace, session)`: the
/// thread's saved session is still there (a trashed one is left alone).
pub(crate) fn recent_watches(
    dirs: &[PathBuf],
    since_ms: i64,
    exists: &dyn Fn(&Path, &str) -> bool,
) -> Vec<(String, Tracked)> {
    let mut out = Vec::new();
    for sessions in dirs {
        let Ok(chats) = std::fs::read_dir(sessions.join("ask")) else {
            continue;
        };
        for chat in chats.flatten() {
            let Ok(threads) = std::fs::read_dir(chat.path().join("asides")) else {
                continue;
            };
            for thread in threads.flatten() {
                let dir = thread.path();
                let Some(w) = std::fs::read_to_string(dir.join(WATCH_FILE))
                    .ok()
                    .and_then(|t| serde_json::from_str::<Watch>(&t).ok())
                else {
                    continue;
                };
                if w.sent_ms < since_ms
                    || !still_open(&chat.path(), &w.thread)
                    || !exists(&w.workspace, &w.session)
                {
                    continue;
                }
                out.extend(w.tracked(&dir));
            }
        }
    }
    out
}

/// Item 1344: a pinned aside of a restored chat to put back on its
/// keep-warm schedule at launch.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OpenAside {
    /// Its keep-warm key ([`keep_warm::aside_key`]).
    pub(crate) key: String,
    /// Its folder, `<chat's ask dir>/asides/<thread>`.
    pub(crate) dir: PathBuf,
    /// The thread's own CLI session its follow-ups (and pings) resume.
    pub(crate) session: String,
    pub(crate) reply: Reply,
    /// The model and effort its follow-ups (and pings) ran on.
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
}

/// Item 1344: the pinned asides of the chat whose ask folder is `chat_dir`
/// that keep-warm takes back at launch — the same watch file and open-list
/// gate as [`recent_watches`] (answered, no question out since, still open
/// in the window, its saved session there: `exists(workspace, session)`),
/// and warm at `now` by its folder (the answer or a hitting ping inside
/// the hour). A dismissed one and a cold one are not.
pub(crate) fn open_warm_asides(
    chat_dir: &Path,
    now: i64,
    exists: &dyn Fn(&Path, &str) -> bool,
) -> Vec<OpenAside> {
    let Ok(threads) = std::fs::read_dir(chat_dir.join("asides")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for thread in threads.flatten() {
        let dir = thread.path();
        let Some(w) = std::fs::read_to_string(dir.join(WATCH_FILE))
            .ok()
            .and_then(|t| serde_json::from_str::<Watch>(&t).ok())
        else {
            continue;
        };
        let reply = Reply {
            sent_ms: w.sent_ms,
            context: w.context,
            one_hour: w.one_hour,
        };
        if !w.kept_follow
            || !reply.one_hour
            || !keep_warm::warm_in_dir(&dir, &reply, now)
            || !still_open(chat_dir, &w.thread)
            || !exists(&w.workspace, &w.session)
        {
            continue;
        }
        out.push(OpenAside {
            key: w.key,
            dir,
            session: w.session,
            reply,
            model: w.follow_model,
            effort: w.follow_effort,
        });
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

/// Item 1341: at launch, the pinned asides of [`recent_watches`] come under
/// the rule, as 1336's sweep puts the chats; one this run already heard
/// answer is never overwritten. The rule's gates decide the rest (his
/// switch, the chat's "never" and hand-off, the floor, tried once); one
/// found cold inside the catch-up compacts at the first tick. Returns how
/// many it put under the rule.
pub(crate) fn remember_restored(app: &AppHandle, found: Vec<(String, Tracked)>) -> usize {
    let Some(a) = app.try_state::<Asides>() else {
        return 0;
    };
    put_new(&mut a.map(), found)
}

/// [`remember_restored`] on `map`: each found thread the map does not know.
fn put_new(map: &mut HashMap<String, Tracked>, found: Vec<(String, Tracked)>) -> usize {
    let mut n = 0;
    for (key, t) in found {
        if let std::collections::hash_map::Entry::Vacant(e) = map.entry(key) {
            e.insert(t);
            n += 1;
        }
    }
    n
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
    facts_for(
        &t.chat_dir,
        t.reply,
        touched_ms,
        warm.scheduled,
        running(key),
        ThreadFile::load(&t.dir).tried_reply_ms == Some(t.reply.sent_ms),
        tuning::load(nightloom_service::project::config_dir().as_deref())
            .floor_for(t.model.as_deref()),
    )
}

/// The aside's facts from its chat's `ask/<id>` folder `chat_dir` (what
/// the chat says of all its asides) and what this tick read of the thread.
fn facts_for(
    chat_dir: &Path,
    reply: Reply,
    touched_ms: Option<i64>,
    kept_warm: bool,
    busy: bool,
    tried: bool,
    floor: Option<u64>,
) -> Facts {
    Facts {
        on: true,
        // His "never auto-compact this chat" covers its asides.
        never: ChatFile::load(chat_dir).never,
        // Item 1324 (his rule 2026-12-16: never compact a chat that has
        // been handed off): an aside never hands off itself (item 1277),
        // but its chat's hand-off covers it — ~~`false` always~~.
        handed_off: keep_warm::handed_off_once(chat_dir),
        claude_code: true,
        // Read from the chat's log at the attempt ([`compact`]): a private
        // chat's aside is refused there, before anything is asked.
        ordinary: true,
        reply: Some(reply),
        touched_ms,
        kept_warm,
        busy,
        // A question queued in an aside waits only behind a running one,
        // and a running one is not remembered ([`sent`]).
        queued: false,
        tried,
        floor,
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
    /// Item 1271: `auto-cold`, or `busy-stretch` for his swap.
    trigger: &'static str,
    /// Item 1355: the busy-stretch swap went in at his question.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    at_send: bool,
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
        // Item 1271: the busy-stretch summary, by its own rule.
        crate::busy_stretch::look_aside(app, &key, &t, &facts);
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
        // Item 1336: a catch-up after the cache went cold, for the tally.
        if auto_compact::is_cold(&facts, now) {
            crate::auto_compact::caught_up();
        }
        let sends = a.sends_of(&key);
        let app = app.clone();
        crate::busy_stretch::emit_hold(&app, &t.chat, Some(&t.thread), true);
        tauri::async_runtime::spawn(async move {
            let out = compact(&app, &key, &t, sends).await;
            drop(claim);
            crate::busy_stretch::emit_hold(&app, &t.chat, Some(&t.thread), false);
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
                    trigger: auto_compact::TRIGGER_MAC,
                    at_send: false,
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
    let held = prepare(app, t, &CancellationToken::new()).await?;
    finish(app, key, t, sends, held, auto_compact::TRIGGER_MAC)
        .await
        .map(|(m, _)| m)
}

/// Item 1271: a thread's ledger asked for and not yet written.
pub(crate) struct Held {
    plan: compact_ledger::Plan,
    reply: String,
    leaf: String,
    /// What the ledger requests cost (dollars), and how long they took.
    pub(crate) ledger_usd: f64,
    pub(crate) ledger_ms: u64,
}

/// The first half of [`compact`]: the plan and the ledger (`cancel` stops
/// the request), nothing written.
async fn prepare(app: &AppHandle, t: &Tracked, cancel: &CancellationToken) -> Result<Held, String> {
    let started = std::time::Instant::now();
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
    let cost: Mutex<f64> = Mutex::default();
    let asked = auto_compact::ask_ledger(true, |n| {
        let (spec, cost) = (ledger_spec.clone(), &cost);
        let request = compact_ledger::request_for(&request, n);
        async move {
            if cancel.is_cancelled() {
                return Err(crate::commands::compact_cc::CANCELLED.to_string());
            }
            let outcome = ClaudeCodeAgent::new(spec)
                .run_turn(request.as_str(), cancel, &mut |_| {})
                .await
                .map_err(|e| e.to_string())?;
            *cost.lock().unwrap_or_else(|p| p.into_inner()) += outcome.cost_usd.unwrap_or(0.0);
            if outcome.is_error {
                return Err(outcome.text.trim().to_string());
            }
            Ok(outcome.text)
        }
    })
    .await;
    let reply = asked.reply?;
    if cancel.is_cancelled() {
        return Err(crate::commands::compact_cc::CANCELLED.into());
    }
    Ok(Held {
        plan,
        reply,
        leaf,
        ledger_usd: cost.into_inner().unwrap_or_else(|p| p.into_inner()),
        ledger_ms: started.elapsed().as_millis() as u64,
    })
}

/// The second half: the seed written as the thread's [`Pending`] (its next
/// question starts from it), if the thread has not moved since `sends`;
/// the message and the compaction's turn.
pub(crate) async fn finish(
    app: &AppHandle,
    key: &str,
    t: &Tracked,
    sends: u64,
    held: Held,
    trigger: &str,
) -> Result<(String, String), String> {
    let Held {
        plan, reply, leaf, ..
    } = held;
    let workspace = t.follow.workspace.clone();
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
        trigger: trigger.into(),
        away,
        in_flight: false,
        undo: false,
    });
    file.save(&t.dir)?;
    // Nothing to compact again until its next answer.
    a.map().remove(key);
    Ok((
        format!("Compacted at {} · {}", done.turn, aside_compact::DONE),
        done.turn,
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

/// Item 1297 (#7): the thread's newest compaction, for its divider and
/// Summary in the window (as a chat's `hand_off` draws its own). `None`:
/// none, or the thread has no folder.
#[tauri::command]
pub async fn aside_compact_state(
    state: State<'_, AppState>,
    holder: State<'_, crate::keep_warm::Holder>,
    chat: String,
    thread: String,
) -> Result<Option<aside_compact::View>, String> {
    let key = keep_warm::aside_key(&chat, &thread);
    let Some(dir) = crate::keep_warm::aside_dir(&state, &holder, &key).await else {
        return Ok(None);
    };
    tokio::task::spawn_blocking(move || aside_compact::view(&ThreadFile::load(&dir)))
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod handed_off_1324 {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "nl-1324-{name}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// An aside over its floor whose cache is about to go cold.
    fn facts(chat_dir: &Path, now: i64) -> Facts {
        let reply = Reply {
            sent_ms: now - 58 * 60_000,
            context: 300_000,
            one_hour: true,
        };
        facts_for(chat_dir, reply, None, false, false, false, Some(175_000))
    }

    #[test]
    fn an_aside_of_a_handed_off_chat_is_never_compacted() {
        let now = 1_800_000_000_000;
        let d = dir("handed");
        std::fs::write(d.join(keep_warm::HANDOFF_FILE), "{\"ms\":1}").unwrap();
        let f = facts(&d, now);
        assert!(f.handed_off);
        assert_eq!(
            auto_compact::decide(&f, now),
            Decision::No(auto_compact::Why::HandedOff)
        );
        assert!(!auto_compact::will_compact(&f, now));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_aside_of_a_chat_not_handed_off_still_compacts() {
        let now = 1_800_000_000_000;
        let d = dir("live");
        let f = facts(&d, now);
        assert!(!f.handed_off);
        assert_eq!(auto_compact::decide(&f, now), Decision::Compact);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod restored_1341 {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;
    const HOUR: i64 = 3_600_000;

    fn sessions(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "nl-1341-{name}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A pinned aside of chat `c1` answered at `sent_ms`, as `replied` keeps it.
    fn answered(sessions: &Path, sent_ms: i64) -> PathBuf {
        let chat_dir = sessions.join("ask").join("c1");
        let dir = nightloom_service::agent::AsideSeat::dir_for(&chat_dir, "t-1");
        // 1344 review: the follow-up spec as `ask_aside` builds it, on the
        // aside's own model and effort.
        let follow = nightloom_service::agent::aside_pin::followup_spec(
            &test_chat(),
            Some("claude-opus-5-5"),
            Some("low"),
            "s-1",
        )
        .unwrap();
        let t = Tracked {
            chat: "c1".into(),
            thread: "t-1".into(),
            chat_dir,
            dir: dir.clone(),
            session: "s-1".into(),
            reply: Reply {
                sent_ms,
                context: 300_000,
                one_hour: true,
            },
            model: Some("claude-opus-5-5".into()),
            follow,
        };
        std::fs::create_dir_all(&dir).unwrap();
        save_watch(&dir, &Watch::of("c1__t-1", &t));
        set_open(&t.chat_dir, true);
        dir
    }

    /// The window's record of chat `c1`'s asides: `t-1` open, or dismissed.
    fn set_open(chat_dir: &Path, open: bool) {
        let t = serde_json::json!({ "uid": "t-1", "turns": [] });
        let doc = if open {
            serde_json::json!({ "v": 1, "open": [t], "past": [] })
        } else {
            serde_json::json!({ "v": 1, "open": [], "past": [t] })
        };
        nightloom_service::aside_store::write_asides(chat_dir, &doc).unwrap();
    }

    fn found(sessions: &Path, exists: bool) -> Vec<(String, Tracked)> {
        recent_watches(&[sessions.to_path_buf()], NOW - 25 * HOUR, &|_, _| exists)
    }

    fn rule(t: &Tracked) -> Facts {
        facts_for(
            &t.chat_dir,
            t.reply,
            None,
            false,
            false,
            ThreadFile::load(&t.dir).tried_reply_ms == Some(t.reply.sent_ms),
            Some(175_000),
        )
    }

    #[test]
    fn a_pinned_aside_answered_before_a_relaunch_is_under_the_rule_at_launch() {
        let s = sessions("warm");
        let dir = answered(&s, NOW - 58 * 60_000);
        let got = found(&s, true);
        assert_eq!(got.len(), 1);
        let (key, t) = &got[0];
        assert_eq!(key, "c1__t-1");
        assert_eq!(
            (t.chat.as_str(), t.thread.as_str(), t.session.as_str()),
            ("c1", "t-1", "s-1")
        );
        assert_eq!(t.chat_dir, s.join("ask").join("c1"));
        assert_eq!(t.dir, dir);
        assert_eq!(t.reply.context, 300_000);
        assert_eq!(t.model.as_deref(), Some("claude-opus-5-5"));
        // What the ledger request and the session read use.
        assert_eq!(t.follow.binary, "/bin/claude");
        assert_eq!(t.follow.workspace, PathBuf::from("/work/space"));
        assert!(t.follow.use_subscription);
        // No new answer needed: the rule compacts it before its cold moment.
        assert_eq!(auto_compact::decide(&rule(t), NOW), Decision::Compact);
        let _ = std::fs::remove_dir_all(&s);
    }

    #[test]
    fn one_gone_cold_while_the_app_was_closed_is_caught_up_at_the_first_tick() {
        let s = sessions("cold");
        answered(&s, NOW - 3 * HOUR);
        let got = found(&s, true);
        assert_eq!(got.len(), 1);
        let f = rule(&got[0].1);
        assert!(auto_compact::is_cold(&f, NOW));
        assert_eq!(auto_compact::decide(&f, NOW), Decision::Compact);
        let _ = std::fs::remove_dir_all(&s);
    }

    #[test]
    fn old_trashed_tried_or_unanswered_threads_are_left_alone() {
        let s = sessions("skip");
        answered(&s, NOW - 26 * HOUR);
        assert!(found(&s, true).is_empty(), "older than 25 h");
        let dir = answered(&s, NOW - 58 * 60_000);
        assert!(found(&s, false).is_empty(), "its saved session is gone");
        // Tried once for this answer already: found, never tried again.
        let mut file = ThreadFile::load(&dir);
        file.tried_reply_ms = Some(NOW - 58 * 60_000);
        file.save(&dir).unwrap();
        let got = found(&s, true);
        assert_ne!(
            auto_compact::decide(&rule(&got[0].1), NOW),
            Decision::Compact
        );
        // A question went out: nothing to watch until its answer.
        forget_watch(&dir);
        assert!(found(&s, true).is_empty());
        let _ = std::fs::remove_dir_all(&s);
    }

    #[test]
    fn a_dismissed_aside_is_not_re_watched_after_a_relaunch() {
        let s = sessions("closed");
        let dir = answered(&s, NOW - 58 * 60_000);
        let chat_dir = s.join("ask").join("c1");
        set_open(&chat_dir, false);
        assert!(found(&s, true).is_empty(), "dismissed: in past, not open");
        std::fs::remove_file(chat_dir.join(nightloom_service::aside_store::ASIDES_FILE)).unwrap();
        assert!(found(&s, true).is_empty(), "no record of the chat's asides");
        set_open(&chat_dir, true);
        assert_eq!(found(&s, true).len(), 1, "open again");
        // A deleted thread's folder is not made again by a late answer.
        std::fs::remove_dir_all(&dir).unwrap();
        let mut t = found_in_memory();
        t.dir = dir.clone();
        save_watch(&dir, &Watch::of("c1__t-1", &t));
        assert!(!dir.exists());
        let _ = std::fs::remove_dir_all(&s);
    }

    fn found_in_memory() -> Tracked {
        let s = sessions("mem");
        answered(&s, NOW - 60_000);
        let t = found(&s, true).remove(0).1;
        let _ = std::fs::remove_dir_all(&s);
        t
    }

    #[test]
    fn a_thread_this_run_heard_answer_is_never_overwritten() {
        let s = sessions("newer");
        answered(&s, NOW - 58 * 60_000);
        let mut map = HashMap::new();
        let mut newer = found(&s, true).remove(0).1;
        newer.reply.sent_ms = NOW - 60_000;
        map.insert("c1__t-1".to_string(), newer);
        assert_eq!(put_new(&mut map, found(&s, true)), 0);
        assert_eq!(map["c1__t-1"].reply.sent_ms, NOW - 60_000);
        map.clear();
        assert_eq!(put_new(&mut map, found(&s, true)), 1);
        let _ = std::fs::remove_dir_all(&s);
    }

    // ---- item 1344: keep-warm runs of open pinned asides at launch ----

    /// The chat's agent at launch, and the thread's own request's print
    /// (the baseline its pings are gated on), as its answer recorded it.
    /// The chat's agent: its own model and effort, not the aside's.
    fn test_chat() -> AgentSpec {
        let mut chat = AgentSpec::new("/work/space");
        chat.binary = "/bin/claude".into();
        chat.use_subscription = true;
        chat.resume = Some("chat-session".into());
        chat.model = Some("claude-sonnet-5".into());
        chat.effort = Some("high".into());
        chat
    }

    /// The chat's agent at launch, and the thread's own request's print
    /// (the baseline its pings are gated on) as `ask_aside` records it at
    /// the answer: the seated, pinned spec it was sent on
    /// (`aside_pin::sent_spec`, 1344 review), not the follow-up spec.
    fn chat_spec_and_print(dir: &Path) -> AgentSpec {
        let chat = test_chat();
        let seat = nightloom_service::agent::AsideSeat {
            dir: dir.to_path_buf(),
            endpoint: Some(dir.join("browser.sock")),
        };
        let pin = nightloom_service::agent::aside_pin::AsidePin::Continue {
            session: "s-1".into(),
        };
        let sent = nightloom_service::agent::aside_pin::sent_spec(
            &chat,
            Some("claude-opus-5-5"),
            Some("low"),
            Some(&seat),
            &pin,
        )
        .unwrap();
        nightloom_service::cache_miss::record_print_quiet(
            dir,
            nightloom_service::cache_miss::Kind::Aside,
            NOW - 58 * 60_000,
            &sent,
        );
        chat
    }

    /// A simulated launch: a fresh registry (the quit forgot every run)
    /// takes what `keep_warm_offer_restored` offers for chat `c1`.
    fn launch(s: &Path, chat: &AgentSpec) -> keep_warm::Registry {
        let reg = keep_warm::Registry::default();
        for a in open_warm_asides(&s.join("ask").join("c1"), NOW, &|_, _| true) {
            let spec = crate::keep_warm::aside_ping_spec(chat, &a).unwrap();
            assert!(reg.offer_aside(&a.key, &a.dir, &spec, a.reply));
        }
        reg
    }

    fn scheduled(reg: &keep_warm::Registry, dir: &Path) -> bool {
        reg.status("c1__t-1", Some(dir), &keep_warm::Policy::default(), NOW)
            .scheduled
    }

    #[test]
    fn an_open_pinned_aside_is_back_on_keep_warm_after_a_relaunch() {
        let s = sessions("kw-open");
        let dir = answered(&s, NOW - 30 * 60_000);
        let chat = chat_spec_and_print(&dir);
        let reg = launch(&s, &chat);
        // No new answer: its run is back, the next ping due on time.
        assert!(scheduled(&reg, &dir));
        assert_eq!(reg.on(), vec!["c1__t-1".to_string()]);
        let st = reg.status("c1__t-1", Some(&dir), &keep_warm::Policy::default(), NOW);
        assert_eq!(
            st.next_ping_ms,
            Some(NOW - 30 * 60_000 + keep_warm::PING_EVERY_MS)
        );
        // The ping resumes the thread's own session.
        let jobs = reg.due(
            &keep_warm::Policy::default(),
            NOW - 30 * 60_000 + keep_warm::PING_EVERY_MS,
            |_| false,
        );
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].spec.resume.as_deref(), Some("s-1"));
        // On the aside's own model and effort, not the chat's.
        assert_eq!(jobs[0].spec.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(jobs[0].spec.effort.as_deref(), Some("low"));
        let _ = std::fs::remove_dir_all(&s);
    }

    #[test]
    fn a_dismissed_or_cold_aside_is_not_pinged_after_a_relaunch() {
        // Dismissed (its × moved it to past): not taken.
        let s = sessions("kw-closed");
        let dir = answered(&s, NOW - 30 * 60_000);
        let chat = chat_spec_and_print(&dir);
        set_open(&s.join("ask").join("c1"), false);
        let reg = launch(&s, &chat);
        assert!(!scheduled(&reg, &dir));
        assert!(reg.on().is_empty());
        let _ = std::fs::remove_dir_all(&s);
        // Cold (answered over an hour ago, no ping since): not taken.
        let s = sessions("kw-cold");
        let dir = answered(&s, NOW - 61 * 60_000);
        let chat = chat_spec_and_print(&dir);
        let reg = launch(&s, &chat);
        assert!(!scheduled(&reg, &dir));
        assert!(reg.on().is_empty());
        let _ = std::fs::remove_dir_all(&s);
        // A question went out before the quit (mid-reply): nothing to keep.
        let s = sessions("kw-asked");
        let dir = answered(&s, NOW - 10 * 60_000);
        let chat = chat_spec_and_print(&dir);
        forget_watch(&dir);
        assert!(launch(&s, &chat).on().is_empty());
        let _ = std::fs::remove_dir_all(&s);
    }

    #[test]
    fn a_relaunch_keeps_every_gate_and_spends_nothing_extra() {
        let line = |sent_ms: i64, hit: bool| {
            serde_json::to_string(&keep_warm::PingLine {
                sent_ms,
                cache_read: if hit { 300_000 } else { 10 },
                cache_write: 0,
                input: 1,
                output: 1,
                cost_usd: None,
                model: None,
                context: 300_000,
                hit,
                error: None,
                by: None,
            })
            .unwrap()
                + "\n"
        };
        // Old answer kept warm by a ping 20 min ago: taken, timed from the ping.
        let s = sessions("kw-pinged");
        let dir = answered(&s, NOW - 2 * HOUR);
        let chat = chat_spec_and_print(&dir);
        std::fs::write(
            dir.join(keep_warm::PINGS_FILE),
            line(NOW - 20 * 60_000, true),
        )
        .unwrap();
        let reg = launch(&s, &chat);
        let st = reg.status("c1__t-1", Some(&dir), &keep_warm::Policy::default(), NOW);
        assert!(st.scheduled);
        assert_eq!(
            st.next_ping_ms,
            Some(NOW - 20 * 60_000 + keep_warm::PING_EVERY_MS)
        );
        let _ = std::fs::remove_dir_all(&s);
        // Its last ping read too little: stopped before the quit, stays so.
        let s = sessions("kw-missed");
        let dir = answered(&s, NOW - 30 * 60_000);
        let chat = chat_spec_and_print(&dir);
        std::fs::write(
            dir.join(keep_warm::PINGS_FILE),
            line(NOW - 5 * 60_000, false),
        )
        .unwrap();
        assert!(!scheduled(&launch(&s, &chat), &dir));
        let _ = std::fs::remove_dir_all(&s);
        // Switched off for this aside, or stopped (Sleep, Settings' Stop):
        // its folder says so and the offer is refused.
        let s = sessions("kw-off");
        let dir = answered(&s, NOW - 30 * 60_000);
        let chat = chat_spec_and_print(&dir);
        keep_warm::Registry::default().set_mode("c1__t-1", &dir, keep_warm::Mode::Off, None, NOW);
        let reg = keep_warm::Registry::default();
        let a = open_warm_asides(&s.join("ask").join("c1"), NOW, &|_, _| true).remove(0);
        assert!(!reg.wants_facts(&a.key, &a.dir));
        let spec = crate::keep_warm::aside_ping_spec(&chat, &a).unwrap();
        assert!(!reg.offer_aside(&a.key, &a.dir, &spec, a.reply));
        let _ = std::fs::remove_dir_all(&s);
        // `--chat sleep` with the app closed holds a warm aside stopped.
        let s = sessions("kw-sleep");
        let dir = answered(&s, NOW - 30 * 60_000);
        let chat = chat_spec_and_print(&dir);
        keep_warm::sleep_on_disk(std::slice::from_ref(&s), true, NOW);
        assert!(keep_warm::stopped_on_disk(&dir));
        let reg = keep_warm::Registry::default();
        let a = open_warm_asides(&s.join("ask").join("c1"), NOW, &|_, _| true).remove(0);
        let spec = crate::keep_warm::aside_ping_spec(&chat, &a).unwrap();
        assert!(!reg.offer_aside(&a.key, &a.dir, &spec, a.reply));
        let _ = std::fs::remove_dir_all(&s);
        // His Settings default off: an aside he never switched is not kept.
        let s = sessions("kw-default-off");
        let dir = answered(&s, NOW - 30 * 60_000);
        let chat = chat_spec_and_print(&dir);
        let reg = keep_warm::Registry::default();
        reg.set_default(false);
        let a = open_warm_asides(&s.join("ask").join("c1"), NOW, &|_, _| true).remove(0);
        let spec = crate::keep_warm::aside_ping_spec(&chat, &a).unwrap();
        assert!(!reg.offer_aside(&a.key, &a.dir, &spec, a.reply));
        assert!(!scheduled(&reg, &dir));
        let _ = std::fs::remove_dir_all(&s);
    }

    #[test]
    fn an_old_watch_file_or_a_stale_answer_is_not_re_armed() {
        // Written before 1344's review: no follow-up model and effort kept.
        let s = sessions("kw-oldfile");
        let dir = answered(&s, NOW - 30 * 60_000);
        let chat = chat_spec_and_print(&dir);
        let path = dir.join(WATCH_FILE);
        let mut v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for k in ["follow_model", "follow_effort", "kept_follow"] {
            v.as_object_mut().unwrap().remove(k);
        }
        std::fs::write(&path, v.to_string()).unwrap();
        assert!(open_warm_asides(&s.join("ask").join("c1"), NOW, &|_, _| true).is_empty());
        assert!(launch(&s, &chat).on().is_empty());
        let _ = std::fs::remove_dir_all(&s);
        // Read at launch, then a question went out before the offer: the
        // watch file is gone (or a newer answer replaced it), so refused.
        let s = sessions("kw-stale");
        let dir = answered(&s, NOW - 30 * 60_000);
        let chat = chat_spec_and_print(&dir);
        let a = open_warm_asides(&s.join("ask").join("c1"), NOW, &|_, _| true).remove(0);
        let spec = crate::keep_warm::aside_ping_spec(&chat, &a).unwrap();
        forget_watch(&dir);
        let reg = keep_warm::Registry::default();
        assert!(!reg.offer_aside(&a.key, &a.dir, &spec, a.reply));
        assert!(reg.on().is_empty());
        answered(&s, NOW - 60_000);
        assert!(!reg.offer_aside(&a.key, &a.dir, &spec, a.reply));
        assert!(reg.on().is_empty());
        let _ = std::fs::remove_dir_all(&s);
    }

    #[test]
    fn a_ping_spec_that_would_not_read_the_threads_cache_is_not_taken() {
        let s = sessions("kw-gate");
        let dir = answered(&s, NOW - 30 * 60_000);
        let _ = chat_spec_and_print(&dir);
        // The rail's agent is another chat's (another system prompt) and
        // the thread's folder keeps no prompt of its own.
        let mut rail = test_chat();
        rail.system_prompt = Some("another chat's prompt".into());
        rail.append_system_prompt = Some("another chat's notes".into());
        let a = open_warm_asides(&s.join("ask").join("c1"), NOW, &|_, _| true).remove(0);
        assert!(crate::keep_warm::aside_ping_spec(&rail, &a).is_err());
        let _ = std::fs::remove_dir_all(&s);
    }
}
