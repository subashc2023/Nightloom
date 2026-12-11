//! The Mac's shell for keeping chats warm from the away server while this
//! Mac is closed (nightshift item 1063b; `nightloom_service::fly_warm` has
//! the wire, `fly_warm_server` the server's half).
//!
//! **Off unless he switches it on** (Settings, [`fw::SWITCH_FILE`]). With
//! it off, no away server set up, or a server that answers 404 (an older
//! build) or 503 (its own switch off), this module sends nothing and
//! `keep_warm` behaves exactly as before it ([`may_ping`] answers
//! [`Gate::Mac`], [`should_contact`] false). The one exception is a
//! release still owed from when it was on (below): it is sent once the
//! server answers, and then nothing more.
//!
//! **What it does, switched on:**
//! - [`replied`] (from `keep_warm::replied`, after the registry took the
//!   reply): the chat's kit is built off the runtime — its session file,
//!   the ping's command line, `claude --version`, his auto-compact
//!   switches, and `fly_warm_env::prepare`'s config files and MCP stubs
//!   (which can take ~9 s and spawns his MCP servers, so it runs on a
//!   blocking thread, one at a time per chat; on `Err` the kit goes up
//!   unarmed and the server never pings it) — and pushed.
//! - The gate ([`holds_back`], asked by `keep_warm::tick` only for a ping
//!   that is due): a chat the server holds is pinged by the Mac only after
//!   the server said yes to its claim ([`fw::Claim`]), which moves the
//!   server's schedule to that moment; no answer means no Mac ping (the
//!   double ping of 2026-12-02: a ping told only afterwards was lost with
//!   the touch when the Mac slept, and the server pinged again).
//! - After a Mac ping that read the cache: `warm_touch`.
//! - [`watch`] (every [`LOOP`]): a heartbeat while the server holds a chat
//!   (every [`fw::HEARTBEAT_MS`]), once at launch and once after a wake
//!   (so a relaunched or woken Mac learns what the server holds and stops
//!   it), and the releases owed. Each answer's ping lines go into the
//!   chats' `keep-warm.jsonl` (`Registry::fly_pinged`), a compaction the
//!   server made is offered to `fly_compact::offered`, and the held set is
//!   rebuilt from the answer.
//! - **Release** (here first, its lines applied and its compactions
//!   offered, then `warm_release` — so nothing the server did is lost): a
//!   held chat whose Mac run ended (he sent, its keep-warm switched off,
//!   Stop, its tab closed, the chat deleted or moved, a ping missed), every
//!   held chat when he turns the switch off, and a held chat this run has
//!   no keep-warm run for [`ORPHAN_GRACE_MS`] after the first answer (a
//!   relaunch's chat whose tab did not come back: while the Mac is up the
//!   server would never ping it, and the Mac does not either). A release
//!   the server did not take is kept in `<config>/fly-warm-owed.json` and
//!   sent at the next answer, after a relaunch too.
//!
//! **Not done:** nothing is pushed at sleep — no will-sleep hook exists in
//! `wake.rs`/`power.rs` (only wake detection), and the kit is already
//! current after each reply. A quit releases nothing: the server keeps the
//! chats warm while the Mac is closed, as intended.
//!
//! Never logged: the token. A logged error names the server's address at
//! most (no token is ever in it).

use nightloom_core::Session;
use nightloom_service::fly_warm::{self as fw, HereKit, Kit, KitCompact, KitInput, Touch};
use nightloom_service::keep_warm::{self, KitFacts, Policy};
use nightloom_service::{
    auto_compact, cache_miss, cli_update, compact_ledger, fly_compact, fly_warm_env, store, tuning,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// How often the loop looks.
const LOOP: Duration = Duration::from_secs(15);
/// A server that answered 404 or 503 is not asked again for this long
/// (turning the switch on again asks at once).
const OLD_FOR_MS: i64 = 3_600_000;
/// A server that does not answer is asked again at most this often.
const RETRY_MS: i64 = 60_000;
/// A chat the server holds that this run has no keep-warm run for is
/// released this long after the first answer (restored tabs offer theirs
/// within a minute of launch).
const ORPHAN_GRACE_MS: i64 = 3 * 60_000;
/// A loop pass this much later than [`LOOP`] means the Mac slept.
const WAKE_GAP_MS: i64 = 60_000;
/// Releases not yet taken by the server, in the config directory.
const OWED_FILE: &str = "fly-warm-owed.json";
/// In the owed set: release whatever the server holds (the switch went off
/// before this run heard what that is).
const OWED_ALL: &str = "*";

/// What the server holds for a chat, as its last answer (or this run's
/// push) said.
#[derive(Debug, Clone)]
struct Held {
    /// This run pushed it (so the run's end releases it at once).
    ours: bool,
    /// Blocker 2437: why the server will not ping it (an unarmed kit, or
    /// the server's own refusal); `None` = the server pings it.
    refused: Option<String>,
    /// Item 1063 (2026-12-08): what this run pushed — `Some(true)` a kit
    /// with pings, `Some(false)` one only to be compacted there (its
    /// keep-warm run missed or was stopped); `None` not pushed by this run.
    pings: Option<bool>,
}

/// Item 1063 (2026-12-08): why a compaction-only kit is not pinged.
const COMPACT_ONLY: &str =
    "keep-warm stopped or missed here, so the server only compacts it before its cache goes cold";

/// Item 1063 (2026-12-08): what a sweep does with a held chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sweep {
    Keep,
    Release,
    /// Its run ended but the server may still compact it: push it again as
    /// a compaction-only kit (mode Off), so the server stops pinging it.
    Repush,
}

/// [`sweep`]'s rule for one held chat: `on` his switch, `ended_here` this
/// run pushed it or the orphan grace is over, `pings` / `compact` whether
/// keep-warm has facts for a kit with pings / for a compaction-only kit,
/// `pushed` what this run pushed ([`Held::pings`]).
fn sweep_rule(
    on: bool,
    ended_here: bool,
    pings: bool,
    compact: bool,
    pushed: Option<bool>,
) -> Sweep {
    if !on {
        return Sweep::Release;
    }
    if !ended_here || pings {
        return Sweep::Keep;
    }
    match (compact, pushed) {
        (true, Some(false)) => Sweep::Keep,
        (true, _) => Sweep::Repush,
        (false, _) => Sweep::Release,
    }
}

/// Item 1063 (2026-12-08): a compaction-only kit goes up only when the
/// server's rule could compact it — his switches allow it and the reply is
/// over the floor for its model (Sonnet: never).
fn worth_compacting(on: bool, context: u64, model: Option<&str>) -> bool {
    worth_compacting_with(&tuning::current(), on, context, model)
}

/// [`worth_compacting`] by tuning `t` (item 1246: his floors, read at the push).
fn worth_compacting_with(t: &tuning::Tuning, on: bool, context: u64, model: Option<&str>) -> bool {
    on && !auto_compact::too_small(context, t.floor_for(model))
}

#[derive(Default)]
struct Shell {
    on: bool,
    held: HashMap<String, Held>,
    /// The server's yes to a claim, by chat, unix ms ([`claim`]).
    claimed: HashMap<String, i64>,
    /// Claims on their way.
    claiming: HashSet<String>,
    owed: BTreeSet<String>,
    /// The last answered heartbeat, unix ms.
    contact_ms: Option<i64>,
    first_contact_ms: Option<i64>,
    /// The first failed ask since the last answer.
    failing_since: Option<i64>,
    last_try_ms: Option<i64>,
    /// A 404 or 503: not asked again before this.
    old_until: Option<i64>,
    why: Option<String>,
    no_server: bool,
    launch_done: bool,
    wake_due: bool,
    rearm: bool,
    /// The server may hold a kit of this Mac's: the switch was on at
    /// launch, or this run pushed one (review nit: an off-toggle with
    /// nothing possibly held sends nothing).
    may_hold: bool,
    stopped: Option<String>,
    server_cli: Option<String>,
    mac_cli: Option<String>,
    building: HashSet<String>,
    again: HashSet<String>,
    logged: HashSet<(String, String)>,
    told: Option<FlyStatus>,
}

impl Shell {
    fn old(&self, now: i64) -> bool {
        self.old_until.is_some_and(|t| t > now)
    }

    /// The server is in play: something may be sent.
    fn in_play(&self, now: i64) -> bool {
        (self.on || !self.owed.is_empty()) && !self.no_server && !self.old(now)
    }
}

static SHELL: LazyLock<Mutex<Shell>> = LazyLock::new(Mutex::default);
/// One `here` (and its releases) at a time.
static SETTLING: AtomicBool = AtomicBool::new(false);

/// Lock order: the keep-warm registry may be locked before this, never
/// after — so nothing here asks the registry while holding it.
fn shell() -> MutexGuard<'static, Shell> {
    SHELL.lock().unwrap_or_else(|p| p.into_inner())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn config() -> Option<PathBuf> {
    nightloom_service::project::config_dir()
}

fn log(text: &str) {
    crate::wake::log("fly-warm", text);
}

/// Log `why` for `chat` once per run (a reason that repeats every reply
/// says so once).
fn log_once(chat: &str, why: &str) {
    if shell().logged.insert((chat.to_string(), why.to_string())) {
        log(&format!("chat {chat}: {why}"));
    }
}

// ---------- the pure decisions ----------

/// May the Mac ping a chat now ([`may_ping`])?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// The server is not in it: the Mac pings as it always did, and
    /// nothing is sent.
    Mac,
    /// The server holds the chat and has just said yes to this Mac's
    /// claim ([`fw::Claim`]): the Mac pings.
    Ping,
    /// Claim first; skip this tick. Never a ping of a held chat without
    /// the server's yes (the double ping of 2026-12-02): an unreachable
    /// server may still be up and pinging it, as the Mac looks away to it.
    Ask,
}

/// How long a claim the server said yes to stays good for the Mac's next
/// tick (every 10 s).
pub const CLAIM_FRESH_MS: i64 = 30_000;

/// `in_play`: the switch is on (or a release is owed), a server is set up
/// and not old. `held`: the server holds this chat. `claim_age_ms`: since
/// the server said yes to this Mac's claim on it, if it did.
pub fn may_ping(in_play: bool, held: bool, claim_age_ms: Option<i64>) -> Gate {
    if !in_play || !held {
        return Gate::Mac;
    }
    if claim_age_ms.is_some_and(|a| (0..CLAIM_FRESH_MS).contains(&a)) {
        return Gate::Ping;
    }
    Gate::Ask
}

/// What the loop knows when it decides whether to ask the server.
#[derive(Debug, Clone, Copy, Default)]
pub struct Want {
    pub on: bool,
    pub owed: bool,
    pub has_server: bool,
    pub old: bool,
    pub held: bool,
    pub launch_done: bool,
    pub wake_due: bool,
    /// Since the last answered heartbeat.
    pub here_age_ms: Option<i64>,
    /// Since the last failed ask, while the server is failing.
    pub failed_ago_ms: Option<i64>,
}

/// Should the loop send anything now? Never with the switch off and no
/// release owed, no server, or a server that is old; else a release owed,
/// the first pass after launch or a wake, or a heartbeat due while the
/// server holds a chat. A failing server is asked at most every
/// [`RETRY_MS`].
pub fn should_contact(w: &Want) -> bool {
    if !(w.on || w.owed) || !w.has_server || w.old {
        return false;
    }
    if w.failed_ago_ms.is_some_and(|a| (0..RETRY_MS).contains(&a)) {
        return false;
    }
    if w.owed {
        return true;
    }
    !w.launch_done
        || w.wake_due
        || (w.held
            && w.here_age_ms
                .is_none_or(|a| !(0..fw::HEARTBEAT_MS).contains(&a)))
}

/// The Nightloom log folders a chat can live in: each project's
/// `session_dir()` and `<config>/projects/<id>/sessions`, and the
/// unfiled folder.
fn log_folders() -> Vec<PathBuf> {
    let Some(config) = config() else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = nightloom_service::capture::session_dirs(&config)
        .into_iter()
        .map(|d| d.dir)
        .collect();
    dirs.extend(
        nightloom_service::project::Registry::load_in(&config)
            .projects()
            .iter()
            .map(|p| p.session_dir()),
    );
    dirs
}

/// A heartbeat's `ask_dir` is written to: taken only when it is
/// `<chat log's folder>/ask/<chat>`, the chat's log is in that folder,
/// and the folder is one of Nightloom's own.
pub fn ask_dir_ok(chat: &str, ask_dir: &str) -> bool {
    ask_dir_ok_in(chat, ask_dir, &log_folders())
}

fn ask_dir_ok_in(chat: &str, ask_dir: &str, log_dirs: &[PathBuf]) -> bool {
    let p = Path::new(ask_dir);
    if chat.is_empty()
        || !chat.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        || !p.is_absolute()
        || p.file_name().is_none_or(|n| n != chat)
        || ask_dir.split('/').any(|s| s == "..")
    {
        return false;
    }
    let Some(ask) = p
        .parent()
        .filter(|a| a.file_name().is_some_and(|n| n == "ask"))
    else {
        return false;
    };
    let Some(logs) = ask.parent() else {
        return false;
    };
    log_dirs.iter().any(|d| d == logs)
        && store::find_by_prefix(logs, chat)
            .ok()
            .and_then(|f| f.file_stem().map(|s| s == chat))
            .unwrap_or(false)
}

// ---------- the status ----------

/// What Settings shows, and the `fly-warm` event.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FlyStatus {
    pub on: bool,
    /// `off` | `no-server` | `old` | `unreachable` | `checking` | `ok`.
    pub server: &'static str,
    /// Why, for `old` and `unreachable`.
    pub why: Option<String>,
    /// The server stopped all its pings after a miss (lifted by turning
    /// the switch on again).
    pub stopped: Option<String>,
    pub server_cli: Option<String>,
    pub mac_cli: Option<String>,
    /// The chats the server holds and will ping.
    pub held: Vec<String>,
    /// Blocker 2437: chats the server holds but will not ping, and the
    /// first one's reason — never counted in `held`.
    pub not_pinged: Vec<String>,
    pub not_pinged_why: Option<String>,
    /// Releases the server has not taken yet.
    pub owed: usize,
    pub last_contact_ms: Option<i64>,
}

fn status_of(s: &Shell, now: i64) -> FlyStatus {
    let server = if !s.on {
        "off"
    } else if s.no_server {
        "no-server"
    } else if s.old(now) {
        "old"
    } else if s.failing_since.is_some() {
        "unreachable"
    } else if s.contact_ms.is_some() {
        "ok"
    } else {
        "checking"
    };
    // Item 1063 (2026-12-08): a kit sent only to be compacted is held,
    // never pinged.
    let why_of = |h: &Held| -> Option<String> {
        h.refused
            .clone()
            .or_else(|| (h.pings == Some(false)).then(|| COMPACT_ONLY.to_string()))
    };
    let mut held: Vec<String> = s
        .held
        .iter()
        .filter(|(_, h)| why_of(h).is_none())
        .map(|(c, _)| c.clone())
        .collect();
    held.sort();
    let whys: Vec<(String, String)> = s
        .held
        .iter()
        .filter_map(|(c, h)| why_of(h).map(|r| (c.clone(), r)))
        .collect();
    let mut refused: Vec<(&String, &String)> = whys.iter().map(|(c, r)| (c, r)).collect();
    refused.sort();
    let not_pinged_why = refused.first().map(|(_, r)| (*r).clone());
    let not_pinged: Vec<String> = refused.into_iter().map(|(c, _)| c.clone()).collect();
    FlyStatus {
        on: s.on,
        server,
        why: if matches!(server, "old" | "unreachable") {
            s.why.clone()
        } else {
            None
        },
        stopped: s.stopped.clone(),
        server_cli: s.server_cli.clone(),
        mac_cli: s.mac_cli.clone(),
        held,
        not_pinged,
        not_pinged_why,
        owed: s.owed.len(),
        last_contact_ms: s.contact_ms,
    }
}

/// Tell the window when the status changed.
fn tell(app: &AppHandle) {
    let now = now_ms();
    let st = {
        let mut s = shell();
        let st = status_of(&s, now);
        if s.told.as_ref() == Some(&st) {
            return;
        }
        s.told = Some(st.clone());
        st
    };
    let _ = app.emit("fly-warm", &st);
}

// ---------- the owed releases ----------

#[derive(Serialize, Deserialize, Default)]
struct OwedFile {
    chats: Vec<String>,
}

fn load_owed() -> BTreeSet<String> {
    config()
        .and_then(|d| std::fs::read(d.join(OWED_FILE)).ok())
        .and_then(|b| serde_json::from_slice::<OwedFile>(&b).ok())
        .map(|f| f.chats.into_iter().collect())
        .unwrap_or_default()
}

fn save_owed(owed: &BTreeSet<String>) {
    let Some(dir) = config() else { return };
    let path = dir.join(OWED_FILE);
    if owed.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    let file = OwedFile {
        chats: owed.iter().cloned().collect(),
    };
    let tmp = path.with_extension("json.tmp");
    if let Ok(text) = serde_json::to_string(&file)
        && std::fs::write(&tmp, text).is_ok()
    {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// Owe a release for `chat` when the server holds it (its Mac run ended).
/// Sent at the loop's next pass.
pub fn release_later(chat: &str) {
    let mut s = shell();
    if s.held.contains_key(chat) && s.owed.insert(chat.to_string()) {
        save_owed(&s.owed);
    }
}

/// Item 1240 (Sleep): every chat the away server holds is owed a release
/// (whatever it holds at its next answer, too), sent now rather than at
/// the loop's next pass. Returns the chats it held as last heard; `None`
/// with no away server in play (switch off, none set up, an old server).
pub fn sleep_all(app: &AppHandle) -> Option<Vec<String>> {
    let held = {
        let mut s = shell();
        if !s.on || s.no_server || s.old(now_ms()) {
            return None;
        }
        let mut held: Vec<String> = s.held.keys().cloned().collect();
        held.sort();
        s.owed.extend(held.iter().cloned());
        s.owed.insert(OWED_ALL.to_string());
        save_owed(&s.owed);
        held
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move { settle(&app).await });
    Some(held)
}

/// Item 1240: Sleep's Undo woke `chat`: a release not yet sent is taken
/// back; one already sent is undone by pushing its kit again (the server
/// keeps it warm while the Mac is closed, as before the Sleep).
pub fn woken(app: &AppHandle, chat: &str) {
    let pushed = {
        let mut s = shell();
        // merge10 review: "*" is expanded to the chats held now before this
        // one is taken out — left as "*", `settle` would expand it to every
        // held chat, this woken one included, and release it after all.
        if s.owed.remove(OWED_ALL) {
            let held: Vec<String> = s.held.keys().filter(|c| *c != chat).cloned().collect();
            s.owed.extend(held);
        }
        let owed = s.owed.remove(chat);
        save_owed(&s.owed);
        if owed && s.held.contains_key(chat) {
            return;
        }
        s.on && !s.no_server && !s.old(now_ms())
    };
    if pushed {
        start_push(app, chat, None);
    }
}

// ---------- the hooks keep_warm calls ----------

/// The chat's reply landed and the registry took it: push its kit.
pub fn replied(app: &AppHandle, session: &Session) {
    {
        let s = shell();
        if !s.on || s.no_server || s.old(now_ms()) {
            return;
        }
    }
    start_push(
        app,
        &session.id,
        Some(nightloom_service::fly_compact::counts(session)),
    );
}

/// Push `chat`'s kit in a task; one at a time per chat (a reply that
/// lands meanwhile pushes again after it, from the registry's newest).
fn start_push(app: &AppHandle, chat: &str, counts: Option<(usize, usize)>) {
    {
        let mut s = shell();
        if s.building.contains(chat) {
            s.again.insert(chat.to_string());
            return;
        }
        s.building.insert(chat.to_string());
        s.may_hold = true;
    }
    let (app, chat) = (app.clone(), chat.to_string());
    tauri::async_runtime::spawn(async move {
        let mut counts = counts;
        loop {
            push_kit(&app, &chat, counts).await;
            let more = {
                let mut s = shell();
                let more = s.again.remove(&chat);
                if !more {
                    s.building.remove(&chat);
                }
                more
            };
            if !more {
                break;
            }
            counts = None;
        }
        tell(&app);
    });
}

/// The gate, asked by `keep_warm::tick` for a ping that is due (under the
/// registry's lock: this takes only the shell's). `true` holds the ping
/// back this tick while the server is asked.
pub fn holds_back(app: &AppHandle, chat: &str) -> bool {
    let now = now_ms();
    let gate = {
        let mut s = shell();
        let gate = may_ping(
            s.in_play(now),
            s.held.contains_key(chat) || s.owed.contains(chat),
            s.claimed.get(chat).map(|t| now - t),
        );
        if gate == Gate::Ping {
            // One yes, one ping.
            s.claimed.remove(chat);
        }
        gate
    };
    match gate {
        Gate::Mac | Gate::Ping => false,
        Gate::Ask => {
            let (app, chat) = (app.clone(), chat.to_string());
            tauri::async_runtime::spawn(async move { claim(&app, &chat).await });
            true
        }
    }
}

/// Ask the server before the Mac's own ping of a held `chat`. A yes is
/// kept for the next tick; a no (the server is pinging it, or pinged it
/// and the Mac has not pulled the line) pulls the server's lines; no
/// answer sends nothing — the server pings it if the Mac stays silent.
async fn claim(app: &AppHandle, chat: &str) {
    if !shell().claiming.insert(chat.to_string()) {
        return;
    }
    let client = config().and_then(|c| fw::away_client(&c));
    let answer = match client {
        Some(Ok(c)) => c.warm_claim(chat).await,
        Some(Err(e)) => Err(e),
        None => Err("no away server is set up".into()),
    };
    let now = now_ms();
    let refused = {
        let mut s = shell();
        s.claiming.remove(chat);
        match &answer {
            Ok(true) => {
                s.claimed.insert(chat.to_string(), now);
                s.contact_ms = Some(now);
                s.failing_since = None;
                false
            }
            Ok(false) => true,
            Err(_) => false,
        }
    };
    match answer {
        Ok(_) if refused => {
            log_once(chat, "claim refused: the away server has this round");
            settle(app).await;
        }
        Ok(_) => {}
        Err(e) => {
            log_once(
                chat,
                &format!("claim not answered, so this Mac does not ping it: {e}"),
            );
            note_failure(&e, now);
        }
    }
}

/// Item 1196: an aside in `chat`, sent at `sent_ms`, moved keep-warm's
/// schedule (it read the chat's cache). The server holding the chat is
/// told, as after a Mac ping — else it kept counting from the reply and
/// pinged early (12-05: at 2:16 PM for a cache an aside had read at 1:55).
/// A chat it does not hold (its run had stopped at a ping that rebuilt,
/// and the aside started it again) gets its kit pushed.
pub fn aside_read(app: &AppHandle, chat: &str, sent_ms: i64) {
    let held = {
        let s = shell();
        if !s.on || s.no_server || s.old(now_ms()) {
            return;
        }
        s.held.contains_key(chat)
    };
    if held {
        mac_pinged(app, chat, sent_ms);
    } else {
        start_push(app, chat, None);
    }
}

/// The Mac's own ping of `chat`, sent at `sent_ms`, ended: when it read
/// the cache and the server holds the chat, tell the server.
pub fn mac_pinged(app: &AppHandle, chat: &str, sent_ms: i64) {
    if !shell().held.contains_key(chat) {
        return;
    }
    let Some(holder) = app.try_state::<crate::keep_warm::Holder>() else {
        return;
    };
    let Some(facts) = holder.0.kit_facts(chat) else {
        return;
    };
    let Some(touched) = facts.touched_ms.filter(|t| *t >= sent_ms) else {
        return;
    };
    let Some(Ok(client)) = config().and_then(|c| fw::away_client(&c)) else {
        return;
    };
    let touch = Touch {
        chat: chat.to_string(),
        reply_sent_ms: facts.reply.sent_ms,
        touched_ms: touched,
    };
    tauri::async_runtime::spawn(async move {
        if let Err(e) = client.warm_touch(&touch).await {
            log(&format!("chat {}: touch not sent: {e}", touch.chat));
        }
    });
}

// ---------- the kit ----------

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// The chat's log on disk (`facts.dir` is `<log dir>/ask/<chat>`).
fn log_on_disk(dir: &Path, chat: &str) -> Result<Session, String> {
    let log_dir = dir
        .parent()
        .and_then(Path::parent)
        .ok_or("the chat's folder has no log folder")?;
    let path = store::find_by_prefix(log_dir, chat).map_err(|e| e.to_string())?;
    Session::load(path).map_err(|e| e.to_string())
}

/// A kit, its files' sources (same order as `kit.files`), and why it goes
/// up unarmed, if it does. Blocking: hashes the session file, asks
/// `claude --version`, and may spawn his MCP servers (`prepare`).
fn make_kit(
    chat: &str,
    facts: &KitFacts,
    policy: &Policy,
    counts: Option<(usize, usize)>,
) -> Result<(Kit, Vec<PathBuf>, Option<String>), String> {
    let home = home().ok_or("no home folder")?;
    fw::eligible(&facts.spec, &home).map_err(str::to_string)?;
    let command = facts
        .spec
        .ping_command(keep_warm::PING_PROMPT)
        .ok_or("the chat's agent has no ping")?;
    let session_file = cache_miss::cli_file(&facts.spec.workspace, facts.spec.resume.as_deref())
        .filter(|p| p.is_file())
        .ok_or("the chat's Claude Code session file was not found")?;
    let bytes = std::fs::read(&session_file)
        .map_err(|e| format!("could not read the session file: {e}"))?;
    let session = (
        nightloom_service::sync::manifest::sha256_hex(&bytes),
        bytes.len() as u64,
    );
    // Item 1101: the helpers' logs, whose file calls the server's working
    // set counts as the Mac's compaction does (the kit carries the calls).
    let helpers = compact_ledger::helper_logs(&session_file, &String::from_utf8_lossy(&bytes));
    drop(bytes);
    let cli_version = cli_update::cached_version(Path::new(&command.binary))
        .ok_or("claude --version gave no version")?;
    // `(replies, his messages)`, and (item 1114) the compaction the chat
    // lives on, from its log on disk; unread with counts given, the newest.
    let log = log_on_disk(&facts.dir, chat);
    let counts = match (counts, &log) {
        (Some(c), _) => c,
        (None, Ok(s)) => fly_compact::counts(s),
        (None, Err(e)) => return Err(e.clone()),
    };
    let folder_dir = compact_ledger::compact_dir(&facts.spec.workspace, chat);
    let folder = match &log {
        Ok(s) => compact_ledger::Folder::live(folder_dir, s.active_compact()),
        Err(_) => compact_ledger::Folder::new(folder_dir),
    };
    let config = config();
    // Item 1246: his Settings → Tuning floors as they are at this push.
    let tuned = tuning::load(config.as_deref());
    let compact = KitCompact {
        on: auto_compact::load_default(config.as_deref())
            && !auto_compact::ChatFile::load(&facts.dir).never
            // Item 1113: nor on the away server, a chat already handed off.
            && !keep_warm::handed_off_once(&facts.dir),
        floor: tuned.opus_floor,
        floors: Some(fw::KitFloors::of(&tuned)),
        replies: counts.0,
        his_messages: counts.1,
        extra: fly_compact::kit_extra_on(
            folder,
            &helpers,
            facts.spec.safe_mode,
            facts.spec.use_subscription,
        ),
    };
    let scratch = config
        .unwrap_or_else(std::env::temp_dir)
        .join("fly-warm")
        .join("env");
    let mut sources = vec![session_file.clone()];
    let (env, unarmed) = match fly_warm_env::prepare(&home, &command, &scratch) {
        Ok(e) => {
            let (files, paths): (Vec<_>, Vec<_>) = e.files.into_iter().unzip();
            sources.extend(paths);
            (Some((files, e.fly_argv)), None)
        }
        Err(why) => (None, Some(why)),
    };
    let user = std::env::var("USER").unwrap_or_default();
    let kit = fw::build_kit(KitInput {
        chat,
        facts,
        policy,
        command: &command,
        session_file: &session_file,
        session,
        home: &home,
        user: &user,
        shell: std::env::var("SHELL").ok(),
        utc_offset_s: chrono::Local::now().offset().local_minus_utc(),
        cli_version: &cli_version,
        compact,
        env,
        now_ms: now_ms(),
    })?;
    Ok((kit, sources, unarmed))
}

async fn push_kit(app: &AppHandle, chat: &str, counts: Option<(usize, usize)>) {
    let Some(holder) = app.try_state::<crate::keep_warm::Holder>() else {
        return;
    };
    // No run here (keep-warm off, or no reply): nothing is sent. Item 1063
    // (2026-12-08): a run that missed or was stopped goes up to be
    // compacted only (mode Off; the server never pings it).
    let Some(facts) = holder.0.compact_facts(chat) else {
        return;
    };
    let pings = facts.mode != keep_warm::Mode::Off;
    let client = match config().and_then(|c| fw::away_client(&c)) {
        Some(Ok(c)) => c,
        Some(Err(e)) => {
            log_once(chat, &e);
            return;
        }
        None => {
            shell().no_server = true;
            return;
        }
    };
    let rearm = shell().rearm;
    let policy = Policy::load(config().as_deref());
    let c = chat.to_string();
    let made =
        tauri::async_runtime::spawn_blocking(move || make_kit(&c, &facts, &policy, counts)).await;
    let (kit, sources, unarmed) = match made {
        Ok(Ok(x)) => x,
        Ok(Err(why)) => {
            log_once(chat, &format!("no kit, the Mac alone keeps it warm: {why}"));
            return;
        }
        Err(e) => {
            log_once(chat, &format!("no kit: {e}"));
            return;
        }
    };
    if !pings && !worth_compacting(kit.compact.on, kit.reply.context, kit.model.as_deref()) {
        // Nothing for the server to do with it: a kit it held with pings
        // is released (its run ended).
        let mut s = shell();
        if s.held.contains_key(chat) {
            s.owed.insert(chat.to_string());
            save_owed(&s.owed);
        }
        return;
    }
    if let Some(why) = &unarmed {
        log_once(
            chat,
            &format!("kit goes up unarmed (the server will not ping it): {why}"),
        );
    }
    match fw::push(&client, &kit, &sources, rearm).await {
        Ok(sent) => {
            let mut s = shell();
            s.held.insert(
                chat.to_string(),
                Held {
                    ours: true,
                    refused: unarmed,
                    pings: Some(pings),
                },
            );
            s.owed.remove(chat);
            if !s.on {
                // Switched off while it went up.
                s.owed.insert(chat.to_string());
                save_owed(&s.owed);
            }
            if rearm {
                s.rearm = false;
            }
            s.mac_cli = Some(kit.cli_version.clone());
            drop(s);
            log(&format!(
                "chat {chat}: kit pushed ({} files, {sent} sent{}{})",
                kit.files.len(),
                if kit.env_ready { "" } else { ", unarmed" },
                if pings { "" } else { ", to compact only" }
            ));
        }
        Err(e) => {
            note_failure(&e, now_ms());
            log_once(chat, &format!("kit not pushed: {e}"));
            // A compaction-only kit that did not replace the server's kit
            // with pings: release that one rather than leave it pinging.
            if !pings {
                let mut s = shell();
                if s.held.get(chat).is_some_and(|h| h.pings != Some(false)) {
                    s.owed.insert(chat.to_string());
                    save_owed(&s.owed);
                }
            }
        }
    }
}

// ---------- here, apply, release ----------

fn note_failure(e: &str, now: i64) {
    let mut s = shell();
    if failed(&mut s, e, now) {
        save_owed(&s.owed);
    }
}

/// [`note_failure`]'s decision; `true` when the owed releases changed.
/// Review fix 1: a server without the warm routes (404) holds no kit, so
/// every release owed to it is done — else the Mac would wake it every
/// hour for ever with the switch off.
fn failed(s: &mut Shell, e: &str, now: i64) -> bool {
    s.last_try_ms = Some(now);
    let mut changed = false;
    if fw::server_is_old(e) {
        changed = !s.owed.is_empty();
        s.owed.clear();
        s.held.clear();
        s.old_until = Some(now + OLD_FOR_MS);
        s.why = Some("the away server is an older build, without this".into());
    } else if fw::server_is_off(e) {
        s.old_until = Some(now + OLD_FOR_MS);
        s.why = Some("the away server's own switch for this is off".into());
    } else {
        s.failing_since.get_or_insert(now);
        s.why = Some(e.chars().take(200).collect());
    }
    changed
}

/// The switch turned off: every held chat is owed a release (and, before
/// the server's first answer, whatever it may hold). `true` when there is
/// a release to send.
fn switch_off(s: &mut Shell) -> bool {
    let held: Vec<String> = s.held.keys().cloned().collect();
    s.owed.extend(held);
    if !s.launch_done && s.may_hold {
        s.owed.insert(OWED_ALL.to_string());
    }
    !s.owed.is_empty()
}

/// The server's lines into each chat's file; the held set rebuilt from
/// the answer. Returns the kits with a compaction waiting.
fn apply(app: &AppHandle, here: &fw::Here, now: i64) -> Vec<HereKit> {
    let holder = app.try_state::<crate::keep_warm::Holder>();
    let mut offered = Vec::new();
    for k in &here.kits {
        if !ask_dir_ok(&k.chat, &k.ask_dir) {
            log(&format!(
                "chat {}: the server's folder for it is not a chat folder; its lines are not written",
                k.chat
            ));
            continue;
        }
        if let Some(h) = &holder
            && !k.pings.is_empty()
        {
            let dir = Path::new(&k.ask_dir);
            let have: Vec<i64> = keep_warm::read_pings(dir)
                .iter()
                .filter(|l| l.by_fly())
                .map(|l| l.sent_ms)
                .collect();
            let fresh: Vec<_> = k
                .pings
                .iter()
                .filter(|l| !have.contains(&l.sent_ms))
                .collect();
            let n = h.0.fly_pinged(&k.chat, dir, k.reply_sent_ms, &k.pings);
            if n > 0 {
                crate::keep_warm::tell_chat(app, &k.chat);
                let cost: f64 = fresh.iter().filter_map(|l| l.cost_usd).sum();
                let read: u64 = fresh.iter().map(|l| l.cache_read).sum();
                log(&format!(
                    "chat {}: {n} pings by the away server pulled in",
                    k.chat
                ));
                let _ = app.emit(
                    "fly-warm-pings",
                    serde_json::json!({
                        "chat": k.chat, "pings": n, "cost_usd": cost, "cache_read": read,
                    }),
                );
            }
        }
        if !k.compaction.is_null() {
            offered.push(k.clone());
        }
    }
    let mut s = shell();
    let before = std::mem::take(&mut s.held);
    for k in here.kits.iter().filter(|k| ask_dir_ok(&k.chat, &k.ask_dir)) {
        s.held.insert(
            k.chat.clone(),
            Held {
                ours: before.get(&k.chat).is_some_and(|h| h.ours),
                pings: before.get(&k.chat).and_then(|h| h.pings),
                // The Mac's own reason for an unarmed kit says more than
                // the server's ("sent no config files").
                refused: k.refused.as_ref().map(|r| {
                    before
                        .get(&k.chat)
                        .and_then(|h| h.refused.clone())
                        .unwrap_or_else(|| r.clone())
                }),
            },
        );
    }
    s.contact_ms = Some(now);
    s.first_contact_ms.get_or_insert(now);
    s.failing_since = None;
    s.last_try_ms = Some(now);
    s.why = None;
    s.launch_done = true;
    s.wake_due = false;
    s.stopped = here.stopped.clone();
    s.server_cli = here.cli_version.clone();
    if !here.enabled {
        s.old_until = Some(now + OLD_FOR_MS);
        s.why = Some("the away server's own switch for this is off".into());
    }
    offered
}

/// Owe a release for each held chat whose Mac run ended (or every held
/// chat, with the switch off). Takes the registry's lock with the shell's
/// released.
fn sweep(app: &AppHandle, now: i64) {
    let (on, chats, grace_over) = {
        let s = shell();
        let grace_over = s
            .first_contact_ms
            .is_some_and(|f| now - f >= ORPHAN_GRACE_MS);
        let chats: Vec<(String, bool, Option<bool>)> = s
            .held
            .iter()
            .map(|(c, h)| (c.clone(), h.ours, h.pings))
            .collect();
        (s.on, chats, grace_over)
    };
    if chats.is_empty() {
        return;
    }
    let holder = app.try_state::<crate::keep_warm::Holder>();
    let mut ended = Vec::new();
    for (chat, ours, pushed) in chats {
        let (pings, compact) = holder.as_ref().map_or((false, false), |h| {
            (
                h.0.kit_facts(&chat).is_some(),
                h.0.compact_facts(&chat).is_some(),
            )
        });
        match sweep_rule(on, ours || grace_over, pings, compact, pushed) {
            Sweep::Keep => {}
            Sweep::Release => ended.push(chat),
            Sweep::Repush => {
                // Tried once: marked as compaction-only now; a push that
                // fails or is not worth it owes the release itself.
                if let Some(h) = shell().held.get_mut(&chat) {
                    h.pings = Some(false);
                }
                start_push(app, &chat, None);
            }
        }
    }
    if ended.is_empty() {
        return;
    }
    let mut s = shell();
    let before = s.owed.len();
    s.owed.extend(ended);
    if s.owed.len() != before {
        save_owed(&s.owed);
    }
}

/// One heartbeat: `here`, its lines applied, its compactions offered,
/// then the releases owed. One at a time.
async fn settle(app: &AppHandle) {
    if SETTLING.swap(true, Ordering::SeqCst) {
        return;
    }
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            SETTLING.store(false, Ordering::SeqCst);
        }
    }
    let _done = Done;
    let now = now_ms();
    let client = match config().and_then(|c| fw::away_client(&c)) {
        Some(Ok(c)) => c,
        Some(Err(e)) => {
            log_once("-", &e);
            shell().no_server = true;
            tell(app);
            return;
        }
        None => {
            shell().no_server = true;
            tell(app);
            return;
        }
    };
    shell().no_server = false;
    let here = match client.warm_here().await {
        Ok(h) => h,
        Err(e) => {
            note_failure(&e, now);
            tell(app);
            return;
        }
    };
    let compactions = apply(app, &here, now_ms());
    for kit in &compactions {
        crate::fly_compact::offered(app, &client, kit).await;
    }
    {
        let mut s = shell();
        if s.owed.remove(OWED_ALL) {
            let held: Vec<String> = s.held.keys().cloned().collect();
            s.owed.extend(held);
            save_owed(&s.owed);
        }
    }
    sweep(app, now_ms());
    let release: Vec<String> = shell().owed.iter().cloned().collect();
    if !release.is_empty() {
        match client.warm_release(&release).await {
            Ok(()) => {
                let mut s = shell();
                for c in &release {
                    s.owed.remove(c);
                    s.held.remove(c);
                }
                save_owed(&s.owed);
                drop(s);
                log(&format!(
                    "released {} chats to the Mac alone: {}",
                    release.len(),
                    release.join(", ")
                ));
            }
            Err(e) => {
                note_failure(&e, now_ms());
                log(&format!(
                    "release not taken (sent again at the next answer): {e}"
                ));
            }
        }
    }
    tell(app);
}

/// The loop, for the life of the app. Never blocks the start: the first
/// look is a [`LOOP`] after launch.
pub fn watch(app: AppHandle) {
    {
        let mut s = shell();
        s.on = fw::load_switch(config().as_deref());
        s.owed = load_owed();
        s.may_hold = s.on || !s.owed.is_empty();
    }
    tauri::async_runtime::spawn(async move {
        let mut last = now_ms();
        loop {
            tokio::time::sleep(LOOP).await;
            let now = now_ms();
            let slept = now - last > LOOP.as_millis() as i64 + WAKE_GAP_MS;
            last = now;
            {
                let mut s = shell();
                if slept {
                    s.wake_due = true;
                }
                if !s.on && s.owed.is_empty() && s.held.is_empty() {
                    // Off, as before this module: nothing read, nothing sent.
                    continue;
                }
            }
            sweep(&app, now);
            let has_server = config()
                .and_then(|c| fw::away_client(&c))
                .is_some_and(|c| c.is_ok());
            let want = {
                let mut s = shell();
                s.no_server = !has_server;
                Want {
                    on: s.on,
                    owed: !s.owed.is_empty(),
                    has_server,
                    old: s.old(now),
                    held: !s.held.is_empty(),
                    launch_done: s.launch_done,
                    wake_due: s.wake_due,
                    here_age_ms: s.contact_ms.map(|c| now - c),
                    failed_ago_ms: s.failing_since.and(s.last_try_ms).map(|t| now - t),
                }
            };
            if should_contact(&want) {
                settle(&app).await;
            }
            tell(&app);
        }
    });
}

// ---------- commands ----------

/// Settings' row: the switch and the server's state.
#[tauri::command]
pub fn fly_warm_status() -> FlyStatus {
    status_of(&shell(), now_ms())
}

/// His switch. On: the next kit lifts a stop the server set after a miss,
/// every chat with a run here gets its kit now, and an old mark is
/// forgotten (he may have just deployed). Off: every held chat is released
/// after a last `here`; one the server did not take is retried at its
/// next answer (`fly-warm-owed.json`, across relaunches).
#[tauri::command]
pub async fn fly_warm_set(app: AppHandle, on: bool) -> Result<FlyStatus, String> {
    let dir = config().ok_or("no config folder to keep the setting in")?;
    fw::save_switch(&dir, on)?;
    let release = {
        let mut s = shell();
        s.on = on;
        if on {
            s.rearm = true;
            s.old_until = None;
            s.failing_since = None;
            s.launch_done = false;
            false
        } else {
            let release = switch_off(&mut s);
            save_owed(&s.owed);
            release
        }
    };
    if on && let Some(holder) = app.try_state::<crate::keep_warm::Holder>() {
        let chats: Vec<String> = holder
            .0
            .on()
            .into_iter()
            .filter(|c| holder.0.kit_facts(c).is_some())
            .collect();
        for chat in chats {
            start_push(&app, &chat, None);
        }
    }
    if on {
        let a = app.clone();
        tauri::async_runtime::spawn(async move { settle(&a).await });
    } else if release {
        // Review fix 4: the release goes before this answers (a lid closed
        // right after must not leave the server pinging); one not taken
        // stays owed and shows in the row.
        let _ = tokio::time::timeout(Duration::from_secs(10), settle(&app)).await;
    }
    tell(&app);
    Ok(status_of(&shell(), now_ms()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review fix 1: a 404 server holds nothing, so what was owed to it is
    /// done; other failures keep it owed.
    #[test]
    fn an_older_server_clears_what_is_owed_and_a_failing_one_keeps_it() {
        let mut s = Shell::default();
        s.owed.insert(OWED_ALL.into());
        assert!(!failed(&mut s, "answered 500", 1));
        assert!(!s.owed.is_empty(), "a failing server is asked again");
        assert!(failed(
            &mut s,
            "the server at x has no sync routes — is it",
            2
        ));
        assert!(s.owed.is_empty() && s.held.is_empty());
    }

    /// Review nit and fix 4: turning off with nothing held and nothing
    /// pushed sends nothing; with a chat held, its release is owed.
    #[test]
    fn turning_off_sends_only_when_the_server_may_hold_something() {
        let mut s = Shell::default();
        assert!(!switch_off(&mut s), "nothing held, nothing pushed");
        assert!(s.owed.is_empty());
        let mut s = Shell {
            may_hold: true,
            ..Shell::default()
        };
        assert!(switch_off(&mut s));
        assert!(s.owed.contains(OWED_ALL), "not heard from yet: all of it");
        let mut s = Shell {
            launch_done: true,
            ..Shell::default()
        };
        s.held.insert(
            "c".into(),
            Held {
                ours: true,
                refused: None,
                pings: None,
            },
        );
        assert!(switch_off(&mut s));
        assert_eq!(s.owed.iter().collect::<Vec<_>>(), vec!["c"]);
    }

    #[test]
    fn the_gate_sends_nothing_unless_the_server_is_in_play_and_holds_the_chat() {
        // Switch off (or no server, or an old one): the Mac as before.
        assert_eq!(may_ping(false, true, None), Gate::Mac);
        assert_eq!(may_ping(false, true, Some(10)), Gate::Mac);
        // On, but the server does not hold this chat.
        assert_eq!(may_ping(true, false, None), Gate::Mac);
        // Held: a ping only on the server's fresh yes to a claim.
        assert_eq!(may_ping(true, true, Some(0)), Gate::Ping);
        assert_eq!(may_ping(true, true, Some(CLAIM_FRESH_MS - 1)), Gate::Ping);
        assert_eq!(may_ping(true, true, Some(CLAIM_FRESH_MS)), Gate::Ask);
        assert_eq!(
            may_ping(true, true, Some(-5)),
            Gate::Ask,
            "the clock went back"
        );
        // No yes (no claim, or the server unreachable however long): never
        // a ping of a held chat — the double ping of 2026-12-02.
        assert_eq!(may_ping(true, true, None), Gate::Ask);
    }

    #[test]
    fn with_the_switch_off_and_nothing_owed_nothing_is_sent() {
        let base = Want {
            has_server: true,
            held: true,
            wake_due: true,
            ..Want::default()
        };
        assert!(!should_contact(&base), "off, nothing owed");
        assert!(
            should_contact(&Want { owed: true, ..base }),
            "a release owed"
        );
        let on = Want { on: true, ..base };
        assert!(should_contact(&on));
        assert!(
            !should_contact(&Want {
                has_server: false,
                ..on
            }),
            "no server"
        );
        assert!(
            !should_contact(&Want {
                old: true,
                owed: true,
                ..on
            }),
            "404/503"
        );
    }

    #[test]
    fn the_heartbeat_runs_only_while_something_is_held_beyond_launch_and_wake() {
        let on = Want {
            on: true,
            has_server: true,
            launch_done: true,
            ..Want::default()
        };
        assert!(!should_contact(&on), "nothing held, launch done, no wake");
        assert!(
            should_contact(&Want {
                launch_done: false,
                ..on
            }),
            "once at launch"
        );
        assert!(
            should_contact(&Want {
                wake_due: true,
                ..on
            }),
            "once after a wake"
        );
        let held = Want { held: true, ..on };
        assert!(should_contact(&held), "never answered");
        assert!(!should_contact(&Want {
            here_age_ms: Some(fw::HEARTBEAT_MS - 1),
            ..held
        }));
        assert!(should_contact(&Want {
            here_age_ms: Some(fw::HEARTBEAT_MS),
            ..held
        }));
        // A failing server is asked at most every RETRY_MS.
        assert!(!should_contact(&Want {
            failed_ago_ms: Some(RETRY_MS - 1),
            ..held
        }));
        assert!(should_contact(&Want {
            failed_ago_ms: Some(RETRY_MS),
            ..held
        }));
    }

    #[test]
    fn a_heartbeat_writes_only_into_the_chats_own_folder() {
        let tmp = std::env::temp_dir().join(format!("fw-askdir-{}", std::process::id()));
        let logs = tmp.join("projects/p1/sessions");
        let other = tmp.join("elsewhere");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(logs.join("abc-1.jsonl"), "").unwrap();
        std::fs::write(other.join("abc-1.jsonl"), "").unwrap();
        let dirs = vec![logs.clone()];
        let ask = |d: &Path, c: &str| d.join("ask").join(c).to_string_lossy().into_owned();
        assert!(ask_dir_ok_in("abc-1", &ask(&logs, "abc-1"), &dirs));
        // Another chat's folder, or a chat with no log beside the ask folder.
        assert!(!ask_dir_ok_in("abc-1", &ask(&logs, "other"), &dirs));
        assert!(!ask_dir_ok_in("abc-2", &ask(&logs, "abc-2"), &dirs));
        // A folder that is not one of Nightloom's log folders, even with the log in it.
        assert!(!ask_dir_ok_in("abc-1", &ask(&other, "abc-1"), &dirs));
        assert!(!ask_dir_ok_in("abc-1", &ask(&tmp, "abc-1"), &dirs));
        assert!(!ask_dir_ok_in("abc-1", &ask(&logs, "abc-1"), &[]));
        assert!(!ask_dir_ok_in("abc-1", "relative/ask/abc-1", &dirs));
        let dotdot = format!("{}/x/../ask/abc-1", logs.display());
        assert!(!ask_dir_ok_in("abc-1", &dotdot, &dirs));
        assert!(!ask_dir_ok_in("../x", "/Users/x/ask/../x", &dirs));
        assert!(!ask_dir_ok_in("", "/ask/", &dirs));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Item 1063 (2026-12-08): a held chat whose keep-warm run missed or
    /// was stopped is no longer released (the server could compact it
    /// before its cache goes cold): it goes up again once, as a kit only to
    /// be compacted, and stays held; his message (no facts at all) or his
    /// switch still releases it.
    #[test]
    fn a_chat_whose_run_ended_stays_for_its_compaction_and_is_pushed_again_once() {
        use Sweep::*;
        // Running: kept.
        assert_eq!(sweep_rule(true, true, true, true, Some(true)), Keep);
        // Missed or stopped, pushed with pings: pushed again to compact only.
        assert_eq!(sweep_rule(true, true, false, true, Some(true)), Repush);
        assert_eq!(sweep_rule(true, true, false, true, None), Repush);
        // Already pushed to compact only: kept.
        assert_eq!(sweep_rule(true, true, false, true, Some(false)), Keep);
        // He sent (no reply now) or switched keep-warm off: released.
        assert_eq!(sweep_rule(true, true, false, false, Some(false)), Release);
        assert_eq!(sweep_rule(true, true, false, false, Some(true)), Release);
        // His switch off: always released.
        assert_eq!(sweep_rule(false, true, true, true, Some(true)), Release);
        // Not this run's and the grace not over: left alone.
        assert_eq!(sweep_rule(true, false, false, false, None), Keep);
    }

    /// Item 1063 (2026-12-08): a compaction-only kit goes up only over the
    /// model's floor with his switches on; it shows as not pinged.
    #[test]
    fn a_compaction_only_kit_goes_up_over_the_floor_and_shows_as_not_pinged() {
        const OPUS: Option<&str> = Some("claude-opus-4-5");
        // The built-in floors (his own file may say otherwise, item 1246).
        let t = tuning::Tuning::default();
        let worth_compacting = |on, ctx, m| worth_compacting_with(&t, on, ctx, m);
        let over = auto_compact::FLOOR + 1;
        assert!(worth_compacting(true, over, OPUS));
        assert!(
            !worth_compacting(true, auto_compact::FLOOR, OPUS),
            "at the floor: not"
        );
        assert!(!worth_compacting(false, over, OPUS), "his switch");
        assert!(
            !worth_compacting(true, over, Some("claude-sonnet-4-5")),
            "Sonnet never auto-compacts"
        );
        // Item 1246: a tuned floor is the one the push uses.
        let tuned = tuning::Tuning {
            opus_floor: over + 10,
            ..tuning::Tuning::default()
        };
        assert!(!worth_compacting_with(&tuned, true, over, OPUS));

        let mut s = Shell {
            on: true,
            contact_ms: Some(1),
            ..Shell::default()
        };
        s.held.insert(
            "c".into(),
            Held {
                ours: true,
                refused: None,
                pings: Some(false),
            },
        );
        let st = status_of(&s, 0);
        assert!(st.held.is_empty());
        assert_eq!(st.not_pinged, vec!["c".to_string()]);
        assert_eq!(st.not_pinged_why.as_deref(), Some(COMPACT_ONLY));
    }

    /// Blocker 2437: a kit the server will not ping is never counted as
    /// held; it shows apart, with its reason.
    #[test]
    fn an_unarmed_kit_is_held_but_not_counted_as_pinged() {
        let mut s = Shell {
            on: true,
            contact_ms: Some(1),
            ..Shell::default()
        };
        s.held.insert(
            "a".into(),
            Held {
                ours: true,
                refused: None,
                pings: None,
            },
        );
        s.held.insert(
            "b".into(),
            Held {
                ours: true,
                refused: Some("a link leads outside".into()),
                pings: None,
            },
        );
        let st = status_of(&s, 0);
        assert_eq!(st.held, vec!["a".to_string()]);
        assert_eq!(st.not_pinged, vec!["b".to_string()]);
        assert_eq!(st.not_pinged_why.as_deref(), Some("a link leads outside"));
    }

    #[test]
    fn the_status_names_the_servers_state_in_one_word() {
        let mut s = Shell::default();
        assert_eq!(status_of(&s, 0).server, "off");
        s.on = true;
        assert_eq!(status_of(&s, 0).server, "checking");
        s.contact_ms = Some(1);
        assert_eq!(status_of(&s, 0).server, "ok");
        s.failing_since = Some(1);
        s.why = Some("down".into());
        let st = status_of(&s, 0);
        assert_eq!(
            (st.server, st.why.as_deref()),
            ("unreachable", Some("down"))
        );
        s.old_until = Some(10);
        assert_eq!(status_of(&s, 5).server, "old");
        assert_eq!(status_of(&s, 10).server, "unreachable", "the hour passed");
        s.no_server = true;
        assert_eq!(status_of(&s, 0).server, "no-server");
        // In play: off with a release owed still is.
        let mut off = Shell::default();
        assert!(!off.in_play(0));
        off.owed.insert("c".into());
        assert!(off.in_play(0));
        off.old_until = Some(5);
        assert!(!off.in_play(0));
    }
}
