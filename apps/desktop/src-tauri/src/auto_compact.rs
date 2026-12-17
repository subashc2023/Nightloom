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
        tracked(
            dir,
            reply,
            keep_warm::reply_model(session),
            session.mode() == ChatMode::Normal,
            crate::resume_of(session).is_some(),
        ),
    );
}

fn tracked(
    dir: &std::path::Path,
    reply: Reply,
    model: Option<String>,
    ordinary: bool,
    claude_code: bool,
) -> Tracked {
    Tracked {
        project: nightloom_service::cache_miss::project_of(dir),
        dir: dir.to_path_buf(),
        reply,
        model,
        ordinary,
        claude_code,
    }
}

/// Item 1336: what a launch knows of a restored tab's chat. The clock
/// remembered only chats it heard a reply in this run or whose rail column
/// was shown, so a relaunch between a reply and its cache going cold left
/// the chat unwatched: Master Chat (280k, relaunched 6:10 PM, cold 6:47 PM
/// on 2026-12-16) sat cold until he opened it. A chat this run already
/// knows keeps its newer facts.
fn remember_into(map: &mut HashMap<String, Tracked>, chat: &str, t: Tracked) -> bool {
    if map.contains_key(chat) {
        return false;
    }
    map.insert(chat.to_string(), t);
    true
}

/// Item 1336: every restored tab's chat is under the rule from launch (the
/// window offers them to keep-warm, `keep_warm_offer_restored`), not only
/// once its rail shows; a chat found cold past its mark is then caught up
/// at the next tick.
pub(crate) fn remember_restored(
    app: &AppHandle,
    chat: &str,
    dir: &std::path::Path,
    reply: Reply,
    model: Option<String>,
    ordinary: bool,
) {
    let Some(auto) = app.try_state::<Auto>() else {
        return;
    };
    remember_into(
        &mut auto.map(),
        chat,
        tracked(dir, reply, model, ordinary, true),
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

/// Item 1271r: the reply each chat's rolling summary last looked at, so a
/// chat's session file is read at most once per reply.
static ROLLED: std::sync::LazyLock<Mutex<HashMap<String, i64>>> =
    std::sync::LazyLock::new(Mutex::default);

/// Whether the rolling summary may fold chat `t` now (`facts` as this tick
/// reads them): an ordinary Claude Code chat past the summary's start, on
/// a model that compacts, with his auto-compact switch on, not marked
/// "never", not handed off, and idle (no turn, aside, compaction or queued
/// message). Whether a fold is due (every third send) is the service's.
pub(crate) fn may_roll(f: &Facts) -> bool {
    f.on && !f.never
        && !f.handed_off
        && f.claude_code
        && f.ordinary
        && !f.busy
        && !f.queued
        && f.floor.is_some()
        && f.reply
            .is_some_and(|r| r.context >= nightloom_service::compact_ledger::rolling::START_AT)
}

/// Item 1271r: start chat `chat`'s fold in the background, once per reply.
fn roll(app: &AppHandle, chat: &str, t: &Tracked, f: &Facts) {
    if !may_roll(f) {
        return;
    }
    {
        let mut rolled = ROLLED.lock().unwrap_or_else(|p| p.into_inner());
        if rolled.get(chat) == Some(&t.reply.sent_ms) {
            return;
        }
        rolled.insert(chat.to_string(), t.reply.sent_ms);
    }
    let (app, chat, project, context, sent_ms) = (
        app.clone(),
        chat.to_string(),
        t.project.clone(),
        t.reply.context,
        t.reply.sent_ms,
    );
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        match crate::commands::compact_cc::fold(&app, &state, &chat, project.as_deref(), context)
            .await
        {
            Ok(Some(done)) => crate::wake::log(
                "rolling-summary",
                &format!(
                    "chat {chat}: fold {} ({} request{})",
                    match &done.outcome {
                        Ok(()) => "written".to_string(),
                        Err(e) => format!("not written — {e}"),
                    },
                    done.requests,
                    if done.requests == 1 { "" } else { "s" }
                ),
            ),
            // Nothing due: the next reply looks again.
            Ok(None) => {}
            // Held at that moment: this reply is tried again next tick.
            Err(e) if e == crate::commands::compact_cc::FOLD_HELD => {
                let mut rolled = ROLLED.lock().unwrap_or_else(|p| p.into_inner());
                if rolled.get(&chat) == Some(&sent_ms) {
                    rolled.remove(&chat);
                }
            }
            Err(e) => crate::wake::log("rolling-summary", &format!("chat {chat}: {e}")),
        }
    });
}

/// Item 1336: a chat file written this long ago or later may still be in
/// its warm hour or its catch-up window at launch.
const SWEEP_MS: i64 = auto_compact::COLD_CATCHUP_MS + keep_warm::TTL_MS;

/// Item 1336: the chat logs (`<id>.jsonl`) in `dirs` changed at or after
/// `since_ms` — the chats a relaunch may have left between a reply and its
/// cache going cold, or cold inside the catch-up window.
fn recent_logs(dirs: &[PathBuf], since_ms: i64) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in rd.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("jsonl") {
                continue;
            }
            let fresh = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .is_some_and(|d| d.as_millis() as i64 >= since_ms);
            if fresh {
                out.push(path);
            }
        }
    }
    out
}

/// Item 1336: every project's chats folder (and the unfiled chats').
fn session_dirs(config: &std::path::Path) -> Vec<PathBuf> {
    let mut dirs = vec![nightloom_service::chain::log_dir_for(config, None)];
    if let Ok(rd) = std::fs::read_dir(config.join(nightloom_service::project::PROJECTS_DIR)) {
        for e in rd.flatten() {
            dirs.push(e.path().join(nightloom_service::project::SESSIONS_DIR));
        }
    }
    dirs
}

/// Item 1336 (his bug, Master Chat 2026-12-16): at launch, every chat
/// written in the last day comes under the rule, in whatever project or
/// tab, shown or not — a quit between a reply and its cold moment no
/// longer leaves a chat over its mark unwatched. The rule's own gates
/// (his switch, "never", hand-off, floor, 1-hour cache, tried once) decide
/// the rest; a chat found cold inside the catch-up compacts at once.
async fn sweep(app: &AppHandle) {
    let Some(config) = config_dir() else {
        return;
    };
    let since = now_ms() - SWEEP_MS;
    let aside_config = config.clone();
    let found = crate::blocking(move || {
        let mut out = Vec::new();
        for path in recent_logs(&session_dirs(&config), since) {
            if let Ok(s) = Session::load(&path)
                && let Some(f) = crate::keep_warm::restored_facts(&s)
            {
                out.push(f);
            }
        }
        Ok::<_, String>(out)
    })
    .await
    .unwrap_or_default();
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let n = found.len();
    for f in found {
        if !state.agents.busy(&f.full) {
            remember_restored(app, &f.full, &f.dir, f.reply, f.model, f.ordinary);
        }
    }
    crate::wake::log(
        "auto-compact-check",
        &format!("launch: {n} chats written in the last 25 h put under the rule"),
    );
    // Item 1341: the pinned asides answered in the same 25 h, in every
    // project, whatever their chat — the aside clock forgot them too.
    let asides = crate::blocking(move || {
        let projects = nightloom_service::agent::cli_session::projects_dir();
        let exists = |ws: &std::path::Path, s: &str| {
            projects
                .as_deref()
                .is_some_and(|p| nightloom_service::agent::aside_pin::session_exists(p, ws, s))
        };
        Ok::<_, String>(crate::auto_compact_aside::recent_watches(
            &session_dirs(&aside_config),
            since,
            &exists,
        ))
    })
    .await
    .unwrap_or_default();
    let m = crate::auto_compact_aside::remember_restored(app, asides);
    crate::wake::log(
        "auto-compact-check",
        &format!("launch: {m} pinned asides answered in the last 25 h put under the rule"),
    );
}

/// Tick for the life of the app.
pub fn watch(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        sweep(&app).await;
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
    let touched_ms = touched(warm.touched_ms, &t.dir, &t.reply);
    Facts {
        on,
        never: file.never,
        // Item 1113: a chat a next chat continues is never compacted.
        handed_off: keep_warm::handed_off_once(&t.dir),
        claude_code: t.claude_code,
        ordinary: t.ordinary,
        reply: Some(t.reply),
        touched_ms,
        kept_warm: warm.scheduled,
        busy: state.agents.busy(chat) || crate::commands::compact_cc::running(chat),
        queued: queued_for(app, state, chat),
        tried: file.tried_reply_ms == Some(t.reply.sent_ms),
        // Item 1246: his Settings → Tuning floors, read at every tick.
        floor: tuning::load(config_dir().as_deref()).floor_for(t.model.as_deref()),
    }
}

/// Item 1293: when the cache was last read — keep-warm's word, or the
/// chat's folder when that is later. The registry forgets its pings and
/// aside reads at a relaunch; the folder keeps them, so a relaunch inside
/// the warm hour no longer makes a warm chat look cold to this clock.
pub(crate) fn touched(warm: Option<i64>, dir: &std::path::Path, reply: &Reply) -> Option<i64> {
    match (warm, keep_warm::last_read_on_disk(dir, reply)) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

/// A miss older than this is not the clock's (the app was not running).
const GUARD_WINDOW_MS: i64 = 24 * 3_600_000;
/// How often the guard logs its tally (item 1293).
const CHECK_EVERY_MS: i64 = 24 * 3_600_000;
/// The first tally, this long after launch (tabs have offered their chats).
const CHECK_FIRST_MS: i64 = 10 * 60_000;

/// Item 1293's guard: chats over their mark that went cold with no
/// automatic compaction tried (`auto_compact::missed`) are logged at once,
/// each reply once, to `schedule.log` and `logs/auto-compact-missed.jsonl`;
/// and once a day a tally line is logged, so a clock that stopped shows as
/// a missing line as well as a missed chat.
#[derive(Default)]
pub(crate) struct Check {
    warned: HashSet<(String, i64)>,
    next_tally_ms: Option<i64>,
    watched: usize,
    over: usize,
    missed: usize,
    /// Item 1336: chats compacted only after their cache went cold (the
    /// catch-up) since the last tally — each one a missed pre-cold moment,
    /// which the per-tick counts never show (it is compacted by then).
    caught_up: usize,
}

static CHECK: std::sync::LazyLock<Mutex<Check>> =
    std::sync::LazyLock::new(|| Mutex::new(Check::default()));

fn check() -> std::sync::MutexGuard<'static, Check> {
    CHECK.lock().unwrap_or_else(|p| p.into_inner())
}

/// One chat (or pinned aside, `who`) looked at by the guard this tick.
pub(crate) fn guard_look(who: &str, f: &Facts, now: i64) {
    let mut c = check();
    c.watched += 1;
    let over = f
        .reply
        .is_some_and(|r| !auto_compact::too_small(r.context, f.floor));
    if over {
        c.over += 1;
    }
    if !auto_compact::missed(f, now) {
        return;
    }
    let Some(r) = f.reply else {
        return;
    };
    let cold = auto_compact::cold_at(&r, f.touched_ms);
    // Older than the catch-up window: the app was not running, or it is a
    // chat from before; not this clock's miss.
    if now >= cold + GUARD_WINDOW_MS {
        return;
    }
    c.missed += 1;
    if !c.warned.insert((who.to_string(), r.sent_ms)) {
        return;
    }
    let text = format!(
        "{who}: MISSED — {} tokens, over its mark, went cold at {} with no automatic compaction; \
         held (busy, queued or kept warm) — the catch-up compacts it at its next safe moment within 24 h \
         of going cold, else his click on the cold card (blocker 2718)",
        r.context,
        chrono::DateTime::from_timestamp_millis(cold)
            .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
            .unwrap_or_default()
    );
    crate::wake::log("auto-compact-check", &text);
    if let Some(dir) = config_dir() {
        let line = serde_json::json!({
            "at_ms": now,
            "who": who,
            "reply_ms": r.sent_ms,
            "context": r.context,
            "cold_ms": cold,
        });
        let path = dir.join("logs").join("auto-compact-missed.jsonl");
        if let Ok(mut fh) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            use std::io::Write;
            let _ = writeln!(fh, "{line}");
        }
    }
}

/// Item 1336: one cold chat (or pinned aside) caught up, for the tally.
pub(crate) fn caught_up() {
    check().caught_up += 1;
}

/// The end of a tick: the daily tally, when due.
fn guard_tally(now: i64) {
    let mut c = check();
    let due = *c.next_tally_ms.get_or_insert(now + CHECK_FIRST_MS);
    if now >= due {
        crate::wake::log(
            "auto-compact-check",
            &format!(
                "daily: {} chats and pinned asides watched, {} over their mark, {} went cold uncompacted, \
                 {} caught up after going cold since the last tally",
                c.watched, c.over, c.missed, c.caught_up
            ),
        );
        c.next_tally_ms = Some(now + CHECK_EVERY_MS);
        c.caught_up = 0;
    }
    c.watched = 0;
    c.over = 0;
    c.missed = 0;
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
    // Item 1293: the last tick's counts, once a day.
    guard_tally(now);
    // Item 1265g: pinned asides, by the same rule on their own sessions.
    crate::auto_compact_aside::tick(app, &policy, now).await;
    for (chat, t) in chats {
        let facts = facts_of(app, &state, &holder, &policy, on, &chat, &t, now);
        guard_look(&format!("chat {chat}"), &facts, now);
        // Item 1271: the busy-stretch summary, by its own rule.
        crate::busy_stretch::look(app, &chat, t.project.clone(), &facts, t.model.as_deref());
        if auto_compact::decide(&facts, now) != Decision::Compact {
            // Item 1271r: the rolling summary's fold, when one may run.
            roll(app, &chat, &t, &facts);
            continue;
        }
        let cold = auto_compact::is_cold(&facts, now);
        // Written before the attempt: one try per reply, whatever happens.
        if auto_compact::mark_tried(&t.dir, t.reply.sent_ms).is_err() {
            continue;
        }
        if cold {
            caught_up();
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
                    Ok(_) if cold => format!(
                        "chat {chat}: compacted after its cache went cold (missed, caught up)"
                    ),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Item 1293: after a relaunch keep-warm's registry knows no ping
    /// (`None`); the clock still counts the cache from the Mac's last ping
    /// on disk, so a warm chat is not judged cold — his PoC 7 chat, pinged
    /// at 07:00Z and relaunched at 07:33Z, was never compacted.
    #[test]
    fn the_clock_counts_from_the_last_ping_on_disk_after_a_relaunch() {
        let dir = std::env::temp_dir().join(format!("nl-1293-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let reply = Reply {
            sent_ms: 1_000,
            context: 251_815,
            one_hour: true,
        };
        assert_eq!(touched(None, &dir, &reply), None);
        std::fs::write(
            dir.join("keep-warm.jsonl"),
            "{\"sent_ms\":7200000,\"cache_read\":251813,\"cache_write\":219,\"input\":4,\"output\":4,\"model\":\"claude-opus-5-5\",\"context\":251815,\"hit\":true}\n",
        )
        .unwrap();
        assert_eq!(touched(None, &dir, &reply), Some(7_200_000));
        assert_eq!(touched(Some(9_000_000), &dir, &reply), Some(9_000_000));
        let f = auto_compact::Facts {
            on: true,
            never: false,
            handed_off: false,
            claude_code: true,
            ordinary: true,
            reply: Some(reply),
            touched_ms: touched(None, &dir, &reply),
            kept_warm: false,
            busy: false,
            queued: false,
            tried: false,
            floor: Some(175_000),
        };
        // Five minutes before the ping's hour ends: compact, not "cold".
        let at = 7_200_000 + keep_warm::TTL_MS - auto_compact::LEAD_MS;
        assert_eq!(auto_compact::decide(&f, at), Decision::Compact);
        assert!(!auto_compact::is_cold(&f, at));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1336: a restored tab's chat is watched from launch; a chat this
    /// run already heard a reply in keeps that newer reply.
    #[test]
    fn a_restored_chat_is_watched_from_launch_and_never_overwrites_a_newer_reply() {
        let dir = std::path::Path::new("/tmp/nl-1336/ask/c");
        let r = |sent_ms| Reply {
            sent_ms,
            context: 280_257,
            one_hour: true,
        };
        let mut map = HashMap::new();
        assert!(remember_into(
            &mut map,
            "c",
            tracked(dir, r(1), None, true, true)
        ));
        assert_eq!(map["c"].reply.sent_ms, 1);
        assert!(!remember_into(
            &mut map,
            "c",
            tracked(dir, r(0), None, true, true)
        ));
        assert_eq!(map["c"].reply.sent_ms, 1);
        // Cold for 28 minutes after a relaunch (his 6:47 → 7:15 PM): the
        // catch-up compacts it at the first tick that sees it.
        let f = auto_compact::Facts {
            on: true,
            never: false,
            handed_off: false,
            claude_code: map["c"].claude_code,
            ordinary: map["c"].ordinary,
            reply: Some(map["c"].reply),
            touched_ms: None,
            kept_warm: false,
            busy: false,
            queued: false,
            tried: false,
            floor: Some(175_000),
        };
        let cold = auto_compact::cold_at(&map["c"].reply, None);
        assert_eq!(auto_compact::decide(&f, cold + 60_000), Decision::Compact);
    }

    /// Item 1336: the launch sweep finds chat logs in every project's chats
    /// folder and the unfiled one, and only the ones written recently.
    #[test]
    fn the_launch_sweep_finds_recent_chat_logs_in_every_project() {
        let cfg = std::env::temp_dir().join(format!("nl-1336-{}", uuid::Uuid::new_v4()));
        let dirs = session_dirs(&cfg);
        assert_eq!(dirs.len(), 1, "no projects yet: the unfiled folder only");
        let a = cfg.join("projects").join("p1").join("sessions");
        let b = cfg.join("projects").join("p2").join("sessions");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("c1.jsonl"), "").unwrap();
        std::fs::write(b.join("c2.jsonl"), "").unwrap();
        std::fs::write(b.join(".index.json"), "{}").unwrap();
        let dirs = session_dirs(&cfg);
        assert_eq!(dirs.len(), 3);
        let mut got: Vec<String> = recent_logs(&dirs, now_ms() - 60_000)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        got.sort();
        assert_eq!(got, ["c1.jsonl", "c2.jsonl"]);
        assert!(recent_logs(&dirs, now_ms() + 3_600_000).is_empty());
        let _ = std::fs::remove_dir_all(&cfg);
    }

    /// Item 1271r: the rolling summary folds only an idle, ordinary Claude
    /// Code chat past 50k on a model that compacts, with auto-compact on.
    #[test]
    fn the_rolling_summary_folds_only_an_idle_chat_past_50k() {
        let at = |context| Reply {
            sent_ms: 1_000,
            context,
            one_hour: true,
        };
        let f = auto_compact::Facts {
            on: true,
            never: false,
            handed_off: false,
            claude_code: true,
            ordinary: true,
            reply: Some(at(60_000)),
            touched_ms: None,
            kept_warm: true,
            busy: false,
            queued: false,
            tried: false,
            floor: Some(175_000),
        };
        assert!(may_roll(&f), "past 50k, under the floor, kept warm: folds");
        let no = |g: &dyn Fn(&mut auto_compact::Facts)| {
            let mut x = f;
            g(&mut x);
            !may_roll(&x)
        };
        assert!(no(&|x| x.reply = Some(at(49_999))), "under 50k");
        assert!(no(&|x| x.on = false), "auto-compact off");
        assert!(no(&|x| x.never = true), "never auto-compact");
        assert!(no(&|x| x.handed_off = true), "handed off");
        assert!(no(&|x| x.claude_code = false), "not Claude Code");
        assert!(no(&|x| x.ordinary = false), "incognito or ephemeral");
        assert!(no(&|x| x.busy = true), "a turn or aside runs");
        assert!(no(&|x| x.queued = true), "a message waits");
        assert!(no(&|x| x.floor = None), "a model never compacted");
    }
}
