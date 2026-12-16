//! The Mac's half of the away-server sync (nightshift item 268 step 3):
//! Settings → Phone → Advanced (the away server; "Away server" before item 1060), and the background pass that pushes the
//! snapshot up and pulls server chats down (`nightloom_service::sync`).
//!
//! When it runs: ~10 s after launch, every [`INTERVAL`] while the app is
//! open (the Mac is awake by definition), when he presses Sync now, and at
//! quit — a push only, given at most [`QUIT_BUDGET`] (best effort; a slow
//! uplink is cut off and the next launch catches up). The interval and the
//! quit push are his to change (blocker 770).
//!
//! Off until he pastes the server's URL into the card. The token is read
//! from `~/.nightloom/remote/away-token` (his step-2 session writes it) at
//! each pass and goes only into the request's `Authorization` header; the
//! card is told "token found" or "no token", never the value.
//!
//! One writer per file: this module alone writes `~/.nightloom/away.json`
//! (the URL and the last pass's times and error); the "available away"
//! mark is written through the app's own registry (`AppState`), never a
//! second `Registry` (two writers of `projects.json` would lose a mark).
//! "No project" (item 275) is the card's first row, id
//! [`NO_PROJECT_ID`]; its mark lives in `away.json`, on unless he turns it off.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use nightloom_service::project;
use nightloom_service::serve::{NO_PROJECT_ID, NO_PROJECT_NAME};
use nightloom_service::sync::{self, Client, pull, push};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;

/// How often the pass runs while the app is open (blocker 770's default).
pub const INTERVAL: Duration = Duration::from_secs(15 * 60);
/// The wait after launch before the first pass, so it does not compete
/// with the window's first paint.
const FIRST_PASS_AFTER: Duration = Duration::from_secs(10);
/// The most a quit waits for its push (blocker 770's default).
pub const QUIT_BUDGET: Duration = Duration::from_secs(5);
/// Item 1043: how long after a Mac turn ends its push waits, so a run of
/// turns (a queue draining) goes up as one pass, not one each.
pub const AFTER_TURN: Duration = Duration::from_secs(5);

/// What is kept on disk: `~/.nightloom/away.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Saved {
    /// The server's URL; empty = sync off.
    #[serde(default)]
    url: String,
    #[serde(default)]
    last_push: Option<DateTime<Utc>>,
    #[serde(default)]
    last_pull: Option<DateTime<Utc>>,
    /// The last pass's failure, in words; cleared by a pass that succeeds.
    #[serde(default)]
    last_error: Option<String>,
    /// The last pass's result in a line ("12 files, 2 sent; 1 chat came down").
    #[serde(default)]
    last_summary: Option<String>,
    /// "No project" marked available away (item 275): the Mac's no-project
    /// chats go up as a marked project's do. Absent = on (his default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    no_project: Option<bool>,
}

impl Saved {
    fn no_project_on(&self) -> bool {
        self.no_project.unwrap_or(true)
    }
}

/// The managed state.
pub struct Away {
    saved: Mutex<Saved>,
    /// One pass at a time; Sync now waits for a running one.
    pass: tokio::sync::Mutex<()>,
    /// Wakes the loop early (a URL just set).
    kick: tokio::sync::Notify,
    /// Hashes of earlier pushes, so a pass reads only what changed.
    cache: Arc<Mutex<push::PushCache>>,
    running: std::sync::atomic::AtomicBool,
    /// Item 1043: the latest turn end, so only the last of a run pushes.
    after_turn: Settle,
    /// Item 1096: the timed pass ran — the outage watch checks now, inside
    /// the same machine run the pass woke (a check on its own clock would
    /// keep a stopped machine up ~2/3 of the time; item 1041's figures).
    watch_kick: tokio::sync::Notify,
}

/// Item 1043: a debounce by generation — each call takes a number, waits,
/// and goes on only if no later call took one meanwhile.
#[derive(Default)]
pub(crate) struct Settle {
    generation: std::sync::atomic::AtomicU64,
}

impl Settle {
    /// Wait `wait`; true when this call is still the latest at its end.
    pub(crate) async fn settle(&self, wait: Duration) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        let mine = self.generation.fetch_add(1, SeqCst) + 1;
        tokio::time::sleep(wait).await;
        self.generation.load(SeqCst) == mine
    }
}

/// Item 1043: whether a turn in `project` (`None` = No project) is in what
/// the pass pushes — a project marked "available away", or No project
/// while its mark is on.
pub(crate) fn marked(
    projects: &[project::Project],
    no_project_on: bool,
    project: Option<&str>,
) -> bool {
    match project {
        None => no_project_on,
        Some(id) if id == NO_PROJECT_ID => no_project_on,
        Some(id) => projects.iter().any(|p| p.id == id && p.available_away),
    }
}

/// Item 1043: run `pass` once the turn ends have settled, for a marked
/// chat only. True when it ran.
pub(crate) async fn push_after<F, Fut>(
    settle: &Settle,
    marked: bool,
    wait: Duration,
    pass: F,
) -> bool
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    if !marked || !settle.settle(wait).await {
        return false;
    }
    pass().await;
    true
}

/// Item 1043: a Mac turn in `project` ended (typed on the Mac or sent from
/// the phone). A marked chat's log goes up [`AFTER_TURN`] later, push only,
/// through [`run_pass`] (one pass at a time), so the phone on Away sees it
/// in seconds, not at the next [`INTERVAL`]. The 15-minute pass stays.
pub fn after_turn(app: &AppHandle, project: Option<&str>) {
    schedule(app, Some(project.map(str::to_string)));
}

/// Item 1043 follow-up: a chat changed without a turn (an edit, a rename,
/// a move, a compaction…) — which project's is not always known (a move
/// has two), so it goes up when any chat is marked.
pub fn after_change(app: &AppHandle) {
    schedule(app, None);
}

/// `which`: `Some(project)` a turn's own project (`None` inside = No
/// project); `None` any marked chat.
fn schedule(app: &AppHandle, which: Option<Option<String>>) {
    if app.try_state::<Away>().is_none() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let away = app.state::<Away>();
        let saved = away.saved();
        if saved.url.trim().is_empty() {
            return;
        }
        let projects = {
            let state = app.state::<AppState>();
            let guard = state.workspaces.lock().await;
            guard.registry.projects()
        };
        let on = match &which {
            Some(project) => marked(&projects, saved.no_project_on(), project.as_deref()),
            None => marked_any(&projects, saved.no_project_on()),
        };
        push_after(&away.after_turn, on, AFTER_TURN, || async {
            let _ = run_pass(&app, false).await;
        })
        .await;
    });
}

/// Item 1043 follow-up: any chat goes up at all — a project marked, or No
/// project's mark on.
pub(crate) fn marked_any(projects: &[project::Project], no_project_on: bool) -> bool {
    no_project_on || projects.iter().any(|p| p.available_away)
}

/// Item 1043 follow-up: the app commands that change a chat's log, or what
/// the push sends of one (the project list's names and marks), with no turn
/// — each quick (a file written), so the push [`AFTER_TURN`] after its
/// dispatch finds it done. Turns and the provider's compaction (a model
/// call, too long for that) call [`after_turn`] at their end instead. The
/// phone's acts (edit, rewind, fork, rename, delete, …) run these same
/// commands in the window, so they are covered too.
pub(crate) const CHAT_CHANGES: &[&str] = &[
    // Edits (`commands/edits.rs`).
    "rewind",
    "unrewind",
    "edit_message",
    "remove_message",
    "restore_message",
    "remove_block",
    "restore_block",
    "fork_session",
    "continue_session",
    "continue_chat",
    // The chat list (`commands/sessions.rs`).
    "rename_session",
    "set_chapter_edit",
    "new_session",
    "delete_session",
    "restore_session",
    "move_session",
    // A chat's own settings, written to its log (`commands/chat.rs`, `threads.rs`).
    "start_chat",
    "set_chat_kind",
    "set_chat_folders",
    "set_chat_thread",
    "set_session_thread",
    // The namer's renames (`commands/thread_names.rs`).
    "retitle_chats",
    // The project list the push sends (`commands/projects.rs`, this file).
    "rename_project",
    "forget_project",
    "away_set_project",
];

/// Whether app command `cmd` changes a chat the push sends.
pub(crate) fn changes_chat(cmd: &str) -> bool {
    CHAT_CHANGES.contains(&cmd)
}

/// Item 1043 follow-up: wraps the app's command handler — a command that
/// changes a chat ([`CHAT_CHANGES`]) schedules the push as it is handed on.
pub fn on_command(
    inner: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if changes_chat(invoke.message.command()) {
            after_change(invoke.message.webview_ref().app_handle());
        }
        inner(invoke)
    }
}

fn config() -> Option<PathBuf> {
    project::config_dir()
}

fn saved_path() -> Option<PathBuf> {
    config().map(|c| c.join("away.json"))
}

fn read_saved() -> Saved {
    saved_path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

impl Away {
    fn saved(&self) -> Saved {
        self.saved.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn update(&self, f: impl FnOnce(&mut Saved)) {
        let mut s = self.saved.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut s);
        if let (Some(path), Ok(body)) = (saved_path(), serde_json::to_vec_pretty(&*s)) {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, body);
        }
    }
}

/// One project row on the card.
#[derive(Debug, Clone, Serialize)]
pub struct AwayProject {
    pub id: String,
    pub name: String,
    pub available: bool,
}

/// What the card shows.
#[derive(Debug, Clone, Serialize)]
pub struct AwayStatus {
    /// Empty = sync off.
    pub url: String,
    /// Whether `~/.nightloom/remote/away-token` holds a token. Never the value.
    pub token_found: bool,
    /// Where the token is looked for, to tell him where to put it.
    pub token_path: String,
    pub running: bool,
    /// RFC 3339; the card writes them in 12-hour time.
    pub last_push: Option<String>,
    pub last_pull: Option<String>,
    pub last_error: Option<String>,
    pub last_summary: Option<String>,
    pub interval_minutes: u64,
    pub projects: Vec<AwayProject>,
}

async fn status_of(app: &AppHandle) -> AwayStatus {
    let away = app.state::<Away>();
    let s = away.saved();
    let no_project = s.no_project_on();
    let projects = {
        let state = app.state::<AppState>();
        let guard = state.workspaces.lock().await;
        guard.registry.projects()
    };
    let (token_found, token_path) = match config() {
        Some(c) => (
            sync::read_away_token(&c).is_some(),
            sync::away_token_path(&c).display().to_string(),
        ),
        None => (false, "~/.nightloom/remote/away-token".into()),
    };
    AwayStatus {
        url: s.url,
        token_found,
        token_path,
        running: away.running.load(std::sync::atomic::Ordering::SeqCst),
        last_push: s.last_push.map(|t| t.to_rfc3339()),
        last_pull: s.last_pull.map(|t| t.to_rfc3339()),
        last_error: s.last_error,
        last_summary: s.last_summary,
        interval_minutes: INTERVAL.as_secs() / 60,
        // "No project" first, as a row like any project's (item 275).
        projects: std::iter::once(AwayProject {
            id: NO_PROJECT_ID.into(),
            name: NO_PROJECT_NAME.into(),
            available: no_project,
        })
        .chain(
            projects
                .into_iter()
                .filter(|p| !p.is_unfiled_holder())
                .map(|p| AwayProject {
                    id: p.id,
                    name: p.name,
                    available: p.available_away,
                }),
        )
        .collect(),
    }
}

/// The away server's origin and its token, for the phone's one link
/// (item 588: Settings → Phone shows a code that opens the away server's
/// page and pairs both hosts). `None` while sync is off or the token file
/// is missing. Reads `away.json`; this module stays its only writer.
pub fn phone_host() -> Option<(String, String)> {
    let url = read_saved().url;
    let base = url.trim().trim_end_matches('/').to_string();
    if base.is_empty() {
        return None;
    }
    let token = sync::read_away_token(&config()?)?;
    Some((base, token))
}

/// Manage the state and start the loop. Called once from `setup`, after
/// `AppState` is managed.
pub fn start(app: &AppHandle) {
    app.manage(Away {
        saved: Mutex::new(read_saved()),
        pass: tokio::sync::Mutex::new(()),
        kick: tokio::sync::Notify::new(),
        cache: Arc::new(Mutex::new(push::PushCache::default())),
        running: std::sync::atomic::AtomicBool::new(false),
        after_turn: Settle::default(),
        watch_kick: tokio::sync::Notify::new(),
    });
    watch_away(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_PASS_AFTER).await;
        loop {
            // Item 1050: no timed pass in a macOS dark wake. Every request
            // marks the Mac as heard from, so a sleeping Mac that synced in
            // its dark wakes never looked silent and the away server never
            // took a run the Mac (which starts none in a dark wake) left.
            // Sync now and the quit push still run.
            let away = app.state::<Away>();
            if !nightloom_service::jobs::wake::mac_in_dark_wake() {
                let _ = run_pass(&app, true).await;
                away.watch_kick.notify_one();
            }
            tokio::select! {
                _ = tokio::time::sleep(INTERVAL) => {}
                _ = away.kick.notified() => {}
            }
        }
    });
}

/// Item 1096: the outage watch (`nightloom_service::sync::watch`). While the
/// app is open and the Mac awake (no check in a dark wake), and only while
/// Away is set up (a URL in `away.json`), Away's page is asked for right
/// after each timed pass (every 15 min, the machine the pass woke still up),
/// and every 2 min while it answers a gateway error; ten minutes of 502–504
/// raise one banner through `notify`, so it lands in the 1075 toast log. Its
/// end is written to the log alone (`source: "away-watch"`), no banner.
fn watch_away(app: &AppHandle) {
    use nightloom_service::sync::watch;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(http) = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
        else {
            return;
        };
        let mut w = watch::Watch::default();
        loop {
            // The first check comes with the first timed pass, not at launch.
            let away = app.state::<Away>();
            if w.down() {
                tokio::select! {
                    _ = tokio::time::sleep(watch::RECHECK_EVERY) => {}
                    _ = away.watch_kick.notified() => {}
                }
            } else {
                away.watch_kick.notified().await;
            }
            let url = away.saved().url;
            if url.trim().is_empty() {
                // Off (or switched off): forget any run, look again later.
                w = watch::Watch::default();
            } else if !nightloom_service::jobs::wake::mac_in_dark_wake() {
                let seen = watch::probe(&http, &url, watch::PROBE_TIMEOUT).await;
                match w.observe(std::time::Instant::now(), seen) {
                    Some(n @ watch::Notice::Down { .. }) => {
                        let (title, body) = watch::words(&n);
                        let _ = crate::commands::system::notify(app.clone(), title, body);
                    }
                    Some(n @ watch::Notice::Back { .. }) => {
                        let (title, body) = watch::words(&n);
                        nightloom_service::toast_log::log(
                            &body,
                            Some(nightloom_service::toast_log::Kind::Info),
                            "away-watch",
                            Some(&title),
                        );
                    }
                    None => {}
                }
            }
        }
    });
}

/// At quit (`RunEvent::Exit`): one push, waited for at most
/// [`QUIT_BUDGET`]. Nothing is pulled — a chat placed while the app closes
/// would only be found at the next launch anyway, and the next pass pulls it.
pub fn on_exit(app: &AppHandle) {
    if app.try_state::<Away>().is_none() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::block_on(async move {
        let _ = tokio::time::timeout(QUIT_BUDGET, run_pass(&app, false)).await;
    });
}

/// One pass: push, then (when `pull_too`) pull. Off (no URL) does nothing.
/// The outcome lands in `away.json` for the card.
async fn run_pass(app: &AppHandle, pull_too: bool) -> Result<(), String> {
    let away = app.state::<Away>();
    let _one = away.pass.lock().await;
    let url = away.saved().url;
    if url.trim().is_empty() {
        return Ok(());
    }
    away.running
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let outcome = pass(app, &away, &url, pull_too).await;
    away.running
        .store(false, std::sync::atomic::Ordering::SeqCst);
    match &outcome {
        Ok(summary) => away.update(|s| {
            s.last_error = None;
            s.last_summary = Some(summary.clone());
        }),
        Err(e) => away.update(|s| s.last_error = Some(e.clone())),
    }
    outcome.map(|_| ())
}

async fn pass(app: &AppHandle, away: &Away, url: &str, pull_too: bool) -> Result<String, String> {
    let config = config().ok_or("no home folder, so no ~/.nightloom to sync")?;
    let token = sync::read_away_token(&config).ok_or_else(|| {
        format!(
            "no token at {} — the away server's deploy writes it",
            sync::away_token_path(&config).display()
        )
    })?;
    let client = Client::new(url, &token)?;
    let projects = {
        let state = app.state::<AppState>();
        let guard = state.workspaces.lock().await;
        guard.registry.projects()
    };
    let no_project = away.saved().no_project_on();

    // Item 1315 (1315f: first, before the push and the pull): the change
    // strip's events on Away (his ×, the phone's sends' notes, its copies
    // of Mac chats), into the inbox; the window applies each once. Its
    // answer says whether the server knows the strip's store (an older one
    // refuses a manifest naming it, review finding 1), and a copy's events
    // reach the window before the copy does (finding 3).
    let strip = sync::pending::exchange(&client, &config).await;
    let strip_words = match &strip {
        sync::pending::Exchange::Taken(t) if t.new > 0 => {
            let _ = app.emit("away-pending-changes", serde_json::json!({ "new": t.new }));
            format!(
                ", {} change-strip event{} came down",
                t.new,
                if t.new == 1 { "" } else { "s" }
            )
        }
        sync::pending::Exchange::Taken(_) => String::new(),
        sync::pending::Exchange::Old => {
            ", change strip waits for the away server's update".to_string()
        }
        sync::pending::Exchange::Failed(_) => ", change strip not synced this time".to_string(),
    };

    // Up.
    let snap = push::MacSnapshot {
        vault: nightloom_service::knowledge::vault_dir_in(&config),
        config: config.clone(),
        projects: projects
            .iter()
            .filter(|p| p.available_away)
            .cloned()
            .collect(),
        claude_projects: nightloom_service::agent::cli_session::projects_dir()
            .unwrap_or_else(|| config.join("claude")),
        unfiled: no_project.then(|| config.join(sync::UNFILED_DIR).join(project::SESSIONS_DIR)),
        pending: strip.store_known(),
    };
    let cache = away.cache.clone();
    let (outgoing, skipped) = crate::blocking(move || {
        let mut cache = cache.lock().unwrap_or_else(|p| p.into_inner());
        let mut skipped = Vec::new();
        let out = push::collect(&snap, &mut cache, &mut skipped);
        Ok::<_, String>((out, skipped))
    })
    .await?;
    let pushed = push::send(&client, outgoing, skipped).await?;
    away.update(|s| s.last_push = Some(Utc::now()));
    // Item 739: the away server signs its pushes with the Mac's key (a
    // phone holds one subscription, tied to one key). Best effort — a
    // server from before push, or one that does not answer, fails no pass.
    if let Some(p) = crate::remote::push_state(app) {
        let _ = nightloom_service::push::hand_key_to_away(&p, url, &token).await;
    }
    let mut summary = format!(
        "{} file{} up to date, {} sent",
        pushed.files,
        if pushed.files == 1 { "" } else { "s" },
        pushed.sent
    );
    if pushed.removed > 0 {
        summary.push_str(&format!(", {} dropped from the server", pushed.removed));
    }
    if !pushed.skipped.is_empty() {
        summary.push_str(&format!(", {} could not be read", pushed.skipped.len()));
    }
    // Item 781: the jobs of marked projects, so the server can run them
    // while the Mac sleeps. Best effort, like the key.
    if let Some(jobs) = crate::remote::jobs_store(app) {
        let all: Vec<nightloom_service::jobs::Job> =
            jobs.list().into_iter().map(|v| v.job).collect();
        if let Some(away_cfg) = nightloom_service::sync::lease::MacAway::load(&config, &projects) {
            match client.put_jobs(&away_cfg.away_jobs(&all)).await {
                Ok(()) => summary.push_str(", jobs sent"),
                Err(_) => summary.push_str(", jobs not sent this time"),
            }
        }
    }
    // Item 783: the approval rules for every chat are one set on both
    // hosts. Best effort, like the key — a server from before this, or one
    // that does not answer, fails no pass; the rules sync on the next.
    match nightloom_service::approval_rules::shared::sync(&client, &config).await {
        Ok(done) if done.notes > 0 => summary.push_str(&format!(
            ", approval rules in step ({} changed on both — see Approval rules)",
            done.notes
        )),
        Ok(_) => summary.push_str(", approval rules in step"),
        Err(_) => summary.push_str(", approval rules not synced this time"),
    }
    summary.push_str(&strip_words);
    if !pull_too {
        return Ok(summary);
    }
    if !strip.pull_safe() {
        // A copy made on Away must not reach the Mac before what it
        // inherited (finding 3); the chats come down on the next pass.
        summary.push_str("; chats not brought down this time (the change strip did not answer)");
        return Ok(summary);
    }

    // Down.
    let mac = pull::mac_side(&config, projects);
    let pulled = pull::run_with(&client, &mac, Arc::new(WindowSwap { app: app.clone() })).await?;
    away.update(|s| s.last_pull = Some(Utc::now()));
    let n = pulled.placed.len();
    summary.push_str(&format!(
        "; {n} chat{} came down from the server",
        if n == 1 { "" } else { "s" }
    ));
    // Item 1174b: the phone's newer turns in chats he left alone here, and
    // the chats he changed here taken back (one copy made where both did).
    if !pulled.replaced.is_empty() {
        let r = pulled.replaced.len();
        summary.push_str(&format!(
            ", {r} chat{} brought up to date from the phone",
            if r == 1 { "" } else { "s" }
        ));
        let _ = app.emit(
            "away-replaced",
            serde_json::json!({ "chats": pulled.replaced }),
        );
    }
    let forks = pulled.claimed.iter().filter(|c| c.fork.is_some()).count();
    if forks > 0 {
        summary.push_str(&format!(
            ", {forks} chat{} changed on both the Mac and the phone (the phone's version comes \
             down beside it as a copy)",
            if forks == 1 { "" } else { "s" }
        ));
    }
    // Item 1044, phase 2: the asides the phone asked on the server, merged
    // beside their chats by exchange id; the window folds them into its
    // threads. Best effort, like the key — a server from before this, or
    // one that does not answer, fails no pass; they come on the next.
    match pull::asides(&client, &mac).await {
        Ok(got) if got.added > 0 => {
            summary.push_str(&format!(
                ", {} aside answer{} came down",
                got.added,
                if got.added == 1 { "" } else { "s" }
            ));
            let _ = app.emit("away-asides", serde_json::json!({ "chats": got.chats }));
        }
        Ok(_) => {}
        Err(_) => summary.push_str(", asides not brought down this time"),
    }
    // Item 1179: Home's scan pages, both ways (the morning's scan ran on
    // whichever machine held the lease). Best effort, like the asides.
    match sync::home_pages::exchange(&client, &config).await {
        Ok(p) if !p.down.is_empty() => {
            summary.push_str(&format!(
                ", {} Home page{} came down",
                p.down.len(),
                if p.down.len() == 1 { "" } else { "s" }
            ));
        }
        Ok(_) => {}
        Err(_) => summary.push_str(", Home pages not synced this time"),
    }
    // Item 1179f: Home's feed rows, both ways (each row once, none dropped).
    match sync::home_feed::exchange(&client, &config).await {
        Ok(f) if f.down > 0 => {
            summary.push_str(&format!(
                ", {} Home feed row{} came down",
                f.down,
                if f.down == 1 { "" } else { "s" }
            ));
        }
        Ok(_) => {}
        Err(_) => summary.push_str(", Home feed not synced this time"),
    }
    if let Some(first) = pulled.skipped.first() {
        return Err(format!(
            "{summary}; {} left on the server: {first}",
            pulled.skipped.len()
        ));
    }
    Ok(summary)
}

/// Item 1174b: the window's side of swapping a chat's newer server
/// version in. A chat whose turn runs here is left for a later pass; a
/// chat the window holds (open, or kept for a tab) is written while its
/// lock is held — so no turn of the window's appends to the old bytes —
/// and then re-read in place, so its next turn carries the phone's turns.
/// The window re-reads an open chat on `away-replaced`.
struct WindowSwap {
    app: AppHandle,
}

impl pull::ReplaceHook for WindowSwap {
    fn replace(
        &self,
        chat: &str,
        write: Box<dyn FnOnce() -> Result<PathBuf, String> + Send>,
    ) -> Result<(), String> {
        const RUNNING: &str = "a turn is running in it on the Mac; the next pass brings it";
        let state = self.app.state::<AppState>();
        if state.agents.busy(chat) {
            return Err(RUNNING.into());
        }
        let held = state.chats.find(chat).filter(|(id, _)| id == chat);
        let Some((_, log)) = held else {
            return write().map(|_| ());
        };
        let Ok(mut session) = log.try_lock() else {
            return Err(RUNNING.into());
        };
        let path = write()?;
        // Item 1283: in place, keeping the chat's lock-free readers on it.
        session.replace_with(nightloom_core::Session::load(&path).map_err(|e| e.to_string())?);
        Ok(())
    }
}

/// The card's read.
#[tauri::command]
pub async fn away_status(app: AppHandle) -> Result<AwayStatus, String> {
    Ok(status_of(&app).await)
}

/// Set the server's URL (empty switches sync off). A URL that is set
/// starts a pass at once.
#[tauri::command]
pub async fn away_set_url(
    app: AppHandle,
    away: State<'_, Away>,
    url: String,
) -> Result<AwayStatus, String> {
    let url = url.trim().trim_end_matches('/').to_string();
    if !url.is_empty() && !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("the address must start with https://".into());
    }
    away.update(|s| {
        s.url = url.clone();
        if url.is_empty() {
            s.last_error = None;
        }
    });
    if !url.is_empty() {
        away.kick.notify_one();
    }
    Ok(status_of(&app).await)
}

/// Sync now: a whole pass, waited for; the card gets the outcome.
#[tauri::command]
pub async fn away_sync_now(app: AppHandle) -> Result<AwayStatus, String> {
    if app.state::<Away>().saved().url.trim().is_empty() {
        return Err("paste the away server's address first".into());
    }
    let _ = run_pass(&app, true).await;
    Ok(status_of(&app).await)
}

/// Item 1315: the window's pending-change stores (other chats' changes,
/// its asides' own), whole, so the push takes them to Away
/// (`sync::pending::for_mirror` cuts them first). Pushed soon after when a
/// chat is marked.
#[tauri::command]
pub async fn away_pending_store(app: AppHandle, store: serde_json::Value) -> Result<(), String> {
    let config = config().ok_or("no home folder")?;
    crate::blocking(move || {
        sync::pending::write_mac_file(&config, &store).map_err(|e| e.to_string())
    })
    .await?;
    after_change(&app);
    Ok(())
}

/// Item 1315: the events taken down from Away (his × and the phone's
/// sends there); the window applies each once.
#[tauri::command]
pub async fn away_pending_inbox() -> Result<Vec<sync::pending::Event>, String> {
    let Some(config) = config() else {
        return Ok(Vec::new());
    };
    crate::blocking(move || Ok::<_, String>(sync::pending::read_inbox(&config))).await
}

/// Mark a project "available away", or unmark it — through the app's own
/// registry. Unmarking takes effect at the next pass, which drops the
/// server's copies of it.
#[tauri::command]
pub async fn away_set_project(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    on: bool,
) -> Result<AwayStatus, String> {
    if id == NO_PROJECT_ID {
        // Kept in away.json (this module's file), not projects.json: No
        // project is not in the registry. Unmarking drops the server's
        // copies of the Mac's no-project chats at the next pass.
        app.state::<Away>().update(|s| s.no_project = Some(on));
        return Ok(status_of(&app).await);
    }
    {
        let mut guard = state.workspaces.lock().await;
        let project = guard.registry.set_available_away(&id, on)?;
        if guard.active.as_ref().is_some_and(|p| p.id == id) {
            guard.active = Some(project);
        }
    }
    Ok(status_of(&app).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn proj(id: &str, away: bool) -> project::Project {
        let mut p: project::Project = serde_json::from_value(serde_json::json!({
            "id": id, "name": id,
            "created": "2026-11-29T00:00:00Z", "last_opened": "2026-11-29T00:00:00Z"
        }))
        .expect("a project from its fields");
        p.available_away = away;
        p
    }

    #[test]
    fn away_marked_reads_the_project_s_mark_and_no_project_s() {
        let ps = vec![proj("philosophy", true), proj("other", false)];
        assert!(marked(&ps, false, Some("philosophy")));
        assert!(!marked(&ps, true, Some("other")));
        assert!(!marked(&ps, true, Some("gone")));
        assert!(marked(&ps, true, None));
        assert!(!marked(&ps, false, None));
        assert!(marked(&ps, true, Some(NO_PROJECT_ID)));
    }

    const WAIT: Duration = Duration::from_millis(120);

    async fn turn_ends(settle: Arc<Settle>, marked: bool, gaps: &[u64], runs: Arc<AtomicUsize>) {
        let mut tasks = Vec::new();
        for gap in gaps {
            tokio::time::sleep(Duration::from_millis(*gap)).await;
            let (settle, runs) = (settle.clone(), runs.clone());
            tasks.push(tokio::spawn(async move {
                push_after(&settle, marked, WAIT, || async {
                    runs.fetch_add(1, Ordering::SeqCst);
                })
                .await
            }));
        }
        for t in tasks {
            t.await.expect("the task ran");
        }
    }

    #[tokio::test]
    async fn away_a_turn_end_in_a_marked_project_pushes_once_within_the_debounce() {
        let (settle, runs) = (Arc::new(Settle::default()), Arc::new(AtomicUsize::new(0)));
        let started = std::time::Instant::now();
        turn_ends(settle, true, &[0], runs.clone()).await;
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert!(started.elapsed() < WAIT * 3, "{:?}", started.elapsed());
    }

    #[tokio::test]
    async fn away_three_quick_turn_ends_push_once() {
        let (settle, runs) = (Arc::new(Settle::default()), Arc::new(AtomicUsize::new(0)));
        turn_ends(settle, true, &[0, 20, 20], runs.clone()).await;
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn away_turn_ends_far_apart_push_each() {
        let (settle, runs) = (Arc::new(Settle::default()), Arc::new(AtomicUsize::new(0)));
        turn_ends(settle, true, &[0, 300], runs.clone()).await;
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    /// The follow-up's triggers, one by one: each is a registered command,
    /// and with a chat marked its dispatch pushes once within the debounce;
    /// with none marked, none.
    #[tokio::test]
    async fn away_every_chat_changing_command_pushes_once_when_a_chat_is_marked() {
        let main = include_str!("main.rs");
        let marked_ps = vec![proj("philosophy", true)];
        let none = vec![proj("other", false)];
        for cmd in CHAT_CHANGES {
            assert!(
                main.contains(&format!("::{cmd},")),
                "{cmd} is not a registered command"
            );
            assert!(changes_chat(cmd), "{cmd}");
            let settle = Settle::default();
            let runs = AtomicUsize::new(0);
            let on = changes_chat(cmd) && marked_any(&marked_ps, false);
            push_after(&settle, on, Duration::from_millis(5), || async {
                runs.fetch_add(1, Ordering::SeqCst);
            })
            .await;
            assert_eq!(runs.load(Ordering::SeqCst), 1, "{cmd}");
            let on = changes_chat(cmd) && marked_any(&none, false);
            assert!(
                !push_after(&settle, on, Duration::from_millis(5), || async {}).await,
                "{cmd}"
            );
        }
        // No project's mark alone is enough.
        assert!(marked_any(&none, true));
    }

    #[test]
    fn away_reads_and_unrelated_commands_push_nothing() {
        for cmd in [
            "list_sessions",
            "transcript",
            "open_session",
            "peek_session",
            "search_sessions",
            "chat_history_meta",
            "away_status",
            "list_projects",
        ] {
            assert!(!changes_chat(cmd), "{cmd}");
        }
    }

    /// Turn kinds that end in a function, not at a dispatch: an agent turn,
    /// a provider turn, the provider's compaction — each calls `after_turn`.
    #[test]
    fn away_every_turn_kind_pushes_at_its_end() {
        let turns = include_str!("commands/turns.rs");
        for f in ["fn send(", "fn send_agent(", "fn compact("] {
            let at = turns.find(f).unwrap_or_else(|| panic!("{f} not found"));
            let rest = &turns[at..];
            let end = rest[1..]
                .find("\npub(crate) ")
                .map_or(rest.len(), |e| e + 1);
            assert!(
                rest[..end].contains("crate::away::after_turn("),
                "{f} does not push at its end"
            );
        }
        let main = include_str!("main.rs");
        assert!(
            main.contains("away::on_command("),
            "the handler is not wrapped"
        );
    }

    #[tokio::test]
    async fn away_a_turn_end_in_an_unmarked_project_pushes_nothing() {
        let (settle, runs) = (Arc::new(Settle::default()), Arc::new(AtomicUsize::new(0)));
        turn_ends(settle, false, &[0], runs.clone()).await;
        assert_eq!(runs.load(Ordering::SeqCst), 0);
    }
}
