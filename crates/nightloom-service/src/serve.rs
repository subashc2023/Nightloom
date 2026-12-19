//! `nightloom serve`: the phone page with the desktop app closed
//! (nightshift item 268, step 1).
//!
//! A windowless [`Host`] for the phone listener ([`crate::remote`]): the
//! chat list and transcripts read from the logs on disk, and a message runs
//! a Claude Code turn in this process through
//! [`crate::agent_turn::run_agent_turn`] — the function the desktop's
//! `send_agent` runs — recorded into the same log, so the desktop shows the
//! turn when it next opens and its next message resumes the same CLI
//! session.
//!
//! # One holder (the rule step 1 must not break)
//!
//! `serve` and the desktop must never both hold a chat. The stricter option
//! is taken: they never both run on one Nightloom home. [`HomeLock`] is an
//! OS file lock on `<config>/holder.lock` that each takes at start — `serve`
//! refuses to start while the desktop holds it, and the desktop refuses to
//! open while `serve` does. The lock dies with its process, so a crash
//! leaves nothing stale. A desktop build from before the lock does not take
//! it, so `serve` on the default home also refuses while any
//! `nightloom-desktop` process runs ([`desktop_running`]).
//!
//! # The chat's actions, Context and layers (item 246 wave 4, 4A)
//!
//! `act`, `context` and `layers` run the functions the desktop's commands
//! run ([`crate::chat_ops`], [`crate::context_ops`]) on the chat's log,
//! with the CLI's history edited by copy as the desktop does; no live agent
//! is pointed anywhere, because each turn here resumes what the log
//! records. An action on a chat whose turn is running is refused (409),
//! as on the Mac. To add a route group: one Host method below, one name in
//! `features`.
//!
//! # The rest of the chat ops (item 246 wave 5, wave 3 B1)
//!
//! - **Budget** answers write the same file the Mac's card writes
//!   (`agent::brief::write_answer` under the chat's `ask/` folder, which
//!   is this host's turns' Ask folder too).
//! - **Resume after a usage limit** (backlog 164): a turn that ends on the
//!   plan's limit leaves a pause ([`ServeHost::limit_pause`], on
//!   `/api/state` as `limit_pause`); Resume sends `limit.ts`'s message at
//!   once when the window has reset, else schedules it for the reset plus
//!   30 s — never into a window still exhausted. A resumed turn that hits
//!   the limit again pauses again; nothing resumes on its own.
//! - **Compact** is refused with the Mac's own Claude Code sentence (the
//!   CLI keeps its own history; the Mac refuses it on that engine too),
//!   and **checkpoint** is "not on the away server yet": `serve` runs no
//!   checkpoint helper (`fork_mode` is off), so a checkpoint set here would
//!   do nothing. Neither is in `features`.
//! - **Nightshift** (`/api/nightshift/…`): only the contract root named by
//!   `NIGHTLOOM_NIGHTSHIFT_ROOT`, when it detects as one.
//!
//! # What step 1 leaves out
//!
//! One turn at a time (Keepsake's `CallLock` lesson, and all a phone
//! needs). No provider engine: Claude Code only. No checkpoint helper, no
//! ~~prompt hold (the preamble is built fresh each turn, so a chat's cache
//! may be cold after a layer changed on the Mac)~~ (2026-12-14: item 1261
//! holds it, `serve_prompt_hold`), no chat naming pass.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use nightloom_core::context::WireView;
use nightloom_core::{
    ChatKind, ChatMode, SegmentKind, Session, SessionEvent, SystemPrompt, TitleBy,
};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

use crate::agent::{AgentSpec, Answer, AskGate, ClaudeCodeAgent, PlanThen};
use crate::agent_turn::{
    AGENT, AgentTurnEnd, AgentTurnRun, ApprovalPrompt, ChatEvent, ProjectGrant, TurnEnv,
    run_agent_turn,
};
use crate::chat_ops::{self, OnCli};
use crate::context_ops::{self, PromptLayersInfo};
use crate::project::{self, Project, Registry};
use crate::rail_store;
use crate::remote::api::{
    ActReply, AsideRequest, AsideStarted, ChatAction, ContextReply, EditMode, LayerChange,
    NewProjectRequest, Rail, RailPatch, Running, SearchScope, UsageReply, feature,
};
use crate::remote::{
    ApproveRequest, Asset, ChatRow, Event, Handed, Host, ProjectRow, RemoteState, SendRequest,
};
use crate::serve_reads;
use crate::store;
use crate::turn::{TurnEvent, TurnInput};

/// The lock file both holders honour, in the config dir.
pub const LOCK_FILE: &str = "holder.lock";

/// How long [`HomeLock::take`] keeps asking before it names the holder,
/// and how often (a real holder costs the second process this much more
/// before its refusal; both callers take the lock once, at start).
const HOLD_RE_ASK_FOR: std::time::Duration = std::time::Duration::from_millis(500);
const HOLD_RE_ASK_EVERY: std::time::Duration = std::time::Duration::from_millis(20);

/// The process that holds a Nightloom home: the desktop app or `serve`.
/// Held for the process's life; the OS lets go when it exits.
#[derive(Debug)]
pub struct HomeLock {
    _file: File,
    path: PathBuf,
}

impl HomeLock {
    /// Take `<config>/holder.lock` for `who` (`desktop` or `serve`), or say
    /// who holds it — after asking again for [`HOLD_RE_ASK_FOR`]: any
    /// `Command` spawn in this process holds a copy of every open fd until
    /// the child execs, a just-dropped lock's included, so a take right
    /// after a drop can read the lock as held for that instant (the
    /// `a_home_has_one_holder_at_a_time` flake; `pass_lock::take` is the
    /// same fix for the same race, backlog 168).
    pub fn take(config: &Path, who: &str) -> Result<Self, String> {
        std::fs::create_dir_all(config).map_err(|e| format!("{}: {e}", config.display()))?;
        let path = config.join(LOCK_FILE);
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let deadline = std::time::Instant::now() + HOLD_RE_ASK_FOR;
        let mut locked = file.try_lock();
        while matches!(locked, Err(std::fs::TryLockError::WouldBlock))
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(HOLD_RE_ASK_EVERY);
            locked = file.try_lock();
        }
        match locked {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                let mut held = String::new();
                let _ = file.read_to_string(&mut held);
                let held = held.trim();
                return Err(format!(
                    "this Nightloom home ({}) is in use by {} — quit it first; \
                     the desktop app and `nightloom serve` never both hold the chats",
                    config.display(),
                    if held.is_empty() {
                        "another Nightloom process"
                    } else {
                        held
                    }
                ));
            }
            Err(std::fs::TryLockError::Error(e)) => {
                return Err(format!("{}: {e}", path.display()));
            }
        }
        // Who holds it, for the other one's refusal.
        let _ = file.set_len(0);
        let _ = file.rewind();
        let _ = write!(file, "{who} (pid {})", std::process::id());
        let _ = file.flush();
        Ok(Self { _file: file, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Away's one line for a chat whose engine only the Mac can reach — a
/// ChatGPT chat (item 1121 wave 2 (d)) or a Gemini chat (item 1125) — or
/// `None` for a chat Away runs.
pub fn away_refusal(session: &Session) -> Option<&'static str> {
    if crate::codex::is_codex_chat(session) {
        Some(crate::codex::PHONE_REFUSAL)
    } else if crate::gemini::is_gemini_chat(session) {
        Some(crate::gemini::PHONE_REFUSAL)
    } else {
        None
    }
}

/// Item 1169: the flags every turn passes Claude Code that its `--help`
/// lists (a few others it takes are hidden there, so they are not asked).
pub const TURN_FLAGS: &[&str] = &[
    "--output-format",
    "--input-format",
    "--include-partial-messages",
    "--replay-user-messages",
    "--forward-subagent-text",
    "--verbose",
    "--resume",
    "--model",
    "--permission-prompt-tool",
    "--mcp-config",
    "--setting-sources",
    "--append-system-prompt",
];

/// Item 1169: the start line that says whether the Claude Code at `binary`
/// can run this server's turns — its version, and the flags it lacks if
/// any — so an image built with an older CLI says so plainly in Fly's log
/// instead of every turn failing with nobody told why.
pub fn cli_check_line(binary: &Path) -> String {
    let out = |arg: &str| {
        std::process::Command::new(binary)
            .arg(arg)
            .stdin(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let Some(version) = out("--version") else {
        return format!(
            "Claude Code: {} does not run — no turn can start here",
            binary.display()
        );
    };
    let version = version.trim().to_string();
    let help = out("--help").unwrap_or_default();
    let missing: Vec<&str> = TURN_FLAGS
        .iter()
        .copied()
        .filter(|f| !help.contains(f))
        .collect();
    if missing.is_empty() {
        format!("Claude Code: {version} (takes every flag a turn passes)")
    } else {
        format!(
            "Claude Code: {version} LACKS {} — turns will fail here until the image is \
             rebuilt with the Mac's version (CC_VERSION, deploy/README.md)",
            missing.join(", ")
        )
    }
}

/// A log's chat id (its file stem).
fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Item 1169: the chat a send to (or a read of) the log at `path` reaches —
/// `path` itself, or the newest copy this server continued it in
/// ([`crate::sync::fork::continuation`] over `dirs`), followed hop by hop
/// while each one is a chat this server must not write ([`Layout::needs_fork`]).
/// A log that cannot be read ends the walk where it is.
///
/// [`Layout::needs_fork`]: crate::sync::Layout::needs_fork
pub fn follow_copies(layout: &crate::sync::Layout, dirs: &[&Path], mut path: PathBuf) -> PathBuf {
    // A bound, not a limit he meets: each hop is one more send after the
    // Mac took the last copy down.
    let mut to_mirror = true;
    for _ in 0..64 {
        if !layout.needs_fork(&path) {
            break;
        }
        let Ok(session) = Session::load(&path) else {
            break;
        };
        match crate::sync::fork::continuation(dirs, &session.id, session.events().len()) {
            Some(next) if next != path => path = next,
            _ => {
                // Item 1174b: a copy the Mac took back (it changed it
                // there) is the Mac's chat again — continued from the
                // Mac's version when the Mac sent one (a marked project),
                // so the phone's fork holds the turns he had there.
                let root = layout.root();
                let mac = path.file_name().and_then(|name| {
                    dirs.iter()
                        .map(|d| d.join(name))
                        .find(|p| p.starts_with(&root) && p.is_file())
                });
                match mac {
                    Some(m) if to_mirror && !path.starts_with(&root) => {
                        to_mirror = false;
                        path = m;
                    }
                    _ => break,
                }
            }
        }
    }
    path
}

/// Whether a `nightloom-desktop` process is running (any build, any home):
/// the check for a desktop from before [`HomeLock`], which does not take it.
pub fn desktop_running() -> bool {
    std::process::Command::new("pgrep")
        .args(["-x", "nightloom-desktop"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// `NIGHTLOOM_SERVE_IDLE_EXIT_MIN`: on the away server (item 781), `serve`
/// exits by itself after this many quiet minutes, so Fly's proxy need not
/// stop the machine — the proxy counts open connections, and a job's run
/// has none, so its auto-stop would cut a running job (`deploy/fly.toml`).
pub const IDLE_EXIT_ENV: &str = "NIGHTLOOM_SERVE_IDLE_EXIT_MIN";
/// A job due within this keeps the server up (the knock comes 15 minutes
/// early; GitHub may be late or early by a few).
pub const KEEP_UP_AHEAD_MINUTES: i64 = 20;

/// Whether `serve` may exit now: no turn running, no job running or due
/// soon ([`crate::jobs::Jobs::keeps_up`]), and nobody has used it for
/// `idle` since it started or was last used. Pure.
pub fn idle_exit_due(
    started: chrono::DateTime<chrono::Utc>,
    last_used: Option<chrono::DateTime<chrono::Utc>>,
    now: chrono::DateTime<chrono::Utc>,
    idle: chrono::Duration,
    busy: bool,
    jobs_keep_up: bool,
) -> bool {
    let quiet_since = last_used.map_or(started, |u| u.max(started));
    !busy && !jobs_keep_up && now - quiet_since >= idle
}

/// How `serve` runs its turns.
#[derive(Debug, Clone)]
pub struct ServeConfig {
    /// The `claude` binary (resolved as the desktop resolves it).
    pub binary: String,
    /// The model alias every turn asks for; `None` is the CLI's default.
    pub model: Option<String>,
    /// This binary, for the CLI's Ask hook (`permission-hook <dir>`) and
    /// Nightloom's MCP tools (`mcp-serve`). `None`: neither — the CLI runs
    /// in `auto` with no hook, and nothing is ever asked.
    pub hook_exe: Option<PathBuf>,
    /// The built phone page (`apps/desktop/dist`), or `None` for API only.
    pub assets: Option<PathBuf>,
    /// Where unfiled chats live (`<config>/unfiled/sessions`).
    pub unfiled_dir: PathBuf,
    /// `serve`'s Nightloom home (`<config>`): the away server's sync
    /// mirror lives under it (item 268 step 3).
    pub home: PathBuf,
    /// The folder an unfiled Build chat runs in (`serve`'s working
    /// directory by default).
    pub unfiled_workspace: PathBuf,
    /// A Nightshift contract root the phone may read and answer
    /// (`NIGHTLOOM_NIGHTSHIFT_ROOT`; wave 5). `None`: Nightshift is not on
    /// this host.
    pub nightshift_root: Option<PathBuf>,
}

impl ServeConfig {
    /// The defaults for `config`'s home.
    pub fn for_home(config: &Path) -> Self {
        Self {
            binary: "claude".into(),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: config.join("unfiled").join(project::SESSIONS_DIR),
            home: config.to_path_buf(),
            unfiled_workspace: unfiled_workspace_for(config),
            nightshift_root: std::env::var_os(NIGHTSHIFT_ROOT_ENV)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
        }
    }
}

/// `NIGHTLOOM_SERVE_WORKSPACE`: the folder a No-project Build chat runs in
/// (the Fly image's `/data/work`).
pub const SERVE_WORKSPACE_ENV: &str = "NIGHTLOOM_SERVE_WORKSPACE";

/// The folder a No-project Build chat runs in (H2, item 300):
/// `NIGHTLOOM_SERVE_WORKSPACE` when set, else `<home>/ws` — never the
/// folder `serve` happened to be started from, which on his Mac is a
/// repository of his (a sandboxed run listed it). Made when missing, since
/// a turn cannot start in a folder that is not there. Claude Code files a
/// chat's history by this folder, so a host whose chats ran in another
/// one sets the variable to that folder (the Fly image: `/data/work`).
pub fn unfiled_workspace_for(config: &Path) -> PathBuf {
    let dir = std::env::var_os(SERVE_WORKSPACE_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| config.join("ws"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Whether `NIGHTLOOM_HOME` names `serve`'s home (a sandbox, the Fly
/// volume) rather than the default `~/.nightloom`.
fn explicit_home() -> bool {
    std::env::var_os("NIGHTLOOM_HOME").is_some_and(|h| !h.is_empty())
}

/// Where a new project's folder goes on a home `NIGHTLOOM_HOME` names (H1,
/// item 300): the home's own setting, else the registry's hint (the
/// desktop's rule: the folder named `projects` that its newest project
/// sits in), else `<home>/projects`. The desktop's last fallback,
/// `~/Documents/Nightloom/projects`, is his real folder and never this one.
pub fn projects_folder_in_home(home: &Path, registry: &Registry) -> PathBuf {
    // The rule lives in `project` since item 335, shared with the desktop.
    project::projects_folder_in_named_home(home, registry)
}

/// The project id `serve` lists for its unfiled chats ("No project"), so
/// the phone can show and start them beside the Mac's projects (item 268,
/// wave 4 A; every project since item 1351): the phone page shows an unfiled
/// row only when the host lists no project at all, so before this a
/// server holding three marked projects hid its no-project chats, and
/// once the phone worked in a project there was no way back to them.
/// Never a real project's id (those are UUIDs).
pub const NO_PROJECT_ID: &str = "unfiled";
/// The name of that row: the desktop sidebar's words for it.
pub const NO_PROJECT_NAME: &str = "No project";

/// The environment variable naming the away server's Nightshift root.
pub const NIGHTSHIFT_ROOT_ENV: &str = "NIGHTLOOM_NIGHTSHIFT_ROOT";

/// A resume goes this long after the window resets (`limit.ts`'s
/// `RESUME_MARGIN_MS`): the clocks are two, and a resume one second early
/// is the 429 loop this guards.
pub const RESUME_MARGIN_SECS: i64 = 30;

/// A turn paused by the plan's usage limit (backlog 164).
#[derive(Debug, Clone)]
struct Pause {
    /// Which pause this is: a scheduled resume fires only for its own.
    seq: u64,
    chat: String,
    hit: crate::agent::LimitHit,
    /// Unix seconds when the limit stopped the turn (item 1294c).
    at: i64,
}

/// A resume waiting for the reset.
struct Scheduled {
    seq: u64,
    /// Unix seconds.
    at: i64,
    cancel: CancellationToken,
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

/// "in 42 min": a wait the phone can read whatever this machine's zone
/// (the away server runs in UTC).
fn wait_words(secs: i64) -> String {
    let m = (secs.max(0) + 59) / 60;
    if secs < 60 {
        "in under a minute".into()
    } else if m < 60 {
        format!("in {m} min")
    } else if m % 60 == 0 {
        format!("in {} h", m / 60)
    } else {
        format!("in {} h {} min", m / 60, m % 60)
    }
}

/// What Resume sends — `limit.ts`'s `resumeMessage`, word for word: the
/// turn was cut by the limit, the window has opened, and the subagents
/// that had not returned are continued by SendMessage to their agent ids
/// (backlog 164, pass 2), not relaunched.
pub fn resume_message(stopped: &[crate::agent::StoppedAgent]) -> String {
    let head = "The last turn was paused by the plan's usage limit and the window has now reset. Continue exactly where it stopped; everything before the limit stands.";
    if stopped.is_empty() {
        return head.to_string();
    }
    let names = stopped
        .iter()
        .map(|a| {
            let call = format!("spawned by `{}`", a.tool_use_id);
            match (a.agent_id.is_empty(), a.description.is_empty()) {
                (true, _) => format!("the one {call}"),
                (false, true) => format!("`{}` ({call})", a.agent_id),
                (false, false) => format!("`{}` ({}; {call})", a.agent_id, a.description),
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let one = stopped.len() == 1;
    format!(
        "{head} {} stopped on the limit before returning: {names}. Resume {} with SendMessage to its agent id rather than launching a new one; if that fails, read its transcript (agent-<id>.jsonl in this session's subagents folder under ~/.claude/projects; the .meta.json beside it names the spawning call) and take up from its last result instead of repeating the search.",
        if one {
            "One subagent".to_string()
        } else {
            format!("{} subagents", stopped.len())
        },
        if one { "it" } else { "each" },
    )
}

/// The card's words for a window: `limit.ts`'s `pauseLabel`.
fn window_words(window: Option<&str>) -> &'static str {
    match window {
        Some("seven_day") => "weekly",
        Some("five_hour") => "5-hour",
        _ => "usage",
    }
}

/// The turn running now.
struct Turn {
    chat: String,
    cancel: CancellationToken,
}

/// An aside exchange answering now (item 1044, phase 2).
struct LiveAside {
    chat: String,
    /// The exchange's id in the server's thread file.
    turn: String,
    /// The thread's number, as the phone's rows count it.
    thread: u64,
    question: String,
    cancel: CancellationToken,
    /// Item 1273: its answer's own inbox — a pinned aside's running answer
    /// takes what he sends from the phone on stdin, as the chat's turn does.
    inbox: crate::agent::inbox::Inbox,
}

/// Item 1297d: the model an aside asked here runs on, as its start tells
/// the phone — the chat's spec's pick (rail, `--model`, the project's),
/// else what the chat's newest reply ran on (no pick: the CLI's default,
/// which that reply resolved). `None` when neither is known.
fn away_aside_model(spec_model: Option<&str>, session: &Session) -> Option<String> {
    spec_model
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .or_else(|| crate::agent_turn::last_model(session))
}

/// Item 1297d: the `aside-event` that says an exchange started — the
/// shape the Mac's `phoneAsideStart` sends, its model left out when unknown.
fn aside_start_event(
    chat: &str,
    thread: u64,
    seq: u64,
    question: &str,
    model: Option<&str>,
) -> serde_json::Value {
    let mut v = serde_json::json!({
        "kind": "start", "chat": chat, "thread": thread, "seq": seq, "question": question,
    });
    if let Some(m) = model {
        v["model"] = serde_json::json!(m);
    }
    v
}

/// The asides asked on this host (item 1044, phase 2): the exchanges
/// answering now by their number, and the two locks that keep one writer
/// on a thread file and one aside's process at a time.
#[derive(Default)]
struct Asides {
    next: std::sync::atomic::AtomicU64,
    live: Mutex<HashMap<u64, LiveAside>>,
    /// Held across each read-change-write of a thread file.
    file: Mutex<()>,
    /// Item 1265: held only while a mirrored chat's session copy is made
    /// (before 1265, one aside answered at a time, the Mac's rule, blocker
    /// 317; a pinned aside runs beside any other).
    run: tokio::sync::Mutex<()>,
    /// A private chat's threads: memory only, as on the Mac (blocker 217).
    private: Mutex<HashMap<String, crate::aside_store::AwayDoc>>,
}

/// Item 1312: a thread's waiting continuation, as the host holds it.
struct WaitingAside {
    /// Which arming this is: a timer fires only for its own.
    arm_no: u64,
    resume: crate::aside_resume::AsideResume,
    /// Written to disk (not a private chat's).
    persist: bool,
}

/// Item 1312 review: the continuation was dropped because he asked in the
/// thread on the Mac after it was set (not a failure; nothing is told).
const MAC_ASKED: &str = "he asked in that aside on the Mac since";

/// Item 1312: arming numbers, process-wide.
static ASIDE_RESUME_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// How an aside exchange ended, for its record.
#[derive(Default)]
struct AsideEnd {
    answer: String,
    error: Option<String>,
    cancelled: bool,
    ms: i64,
    outcome: Option<crate::agent::AgentOutcome>,
    /// Item 1201: the answer's thinking and calls, as the exchange keeps them.
    segs: Option<Vec<serde_json::Value>>,
    /// Item 1265: how it was pinned, and the thread's pin after it.
    pinned: Option<AsidePinned>,
    /// Item 1320: its stream ended before its result, and why (Claude
    /// Code's `cut_off`, as the Mac aside's `AsideResult.cut_off`): the
    /// phone's sheet says "cut off · <why>" under what arrived.
    cut_off: Option<String>,
}

/// Item 1265: a pinned exchange's outcome for its thread, its record and
/// the phone.
#[derive(Default)]
struct AsidePinned {
    mode: String,
    notice: Option<String>,
    mid_turn: bool,
    /// The thread's pin after it (`session` is the CLI's for this run).
    cli: crate::aside_store::AwayCli,
    main_tokens: Option<u64>,
    base_tokens: Option<u64>,
    updates: Option<u32>,
    legacy_est_usd: Option<f64>,
}

/// Item 1265: what one phone question needs to be pinned, read under the
/// thread file's lock (the thread, its pin, the Mac's pin of the thread it
/// continues) and from the chat's log as loaded (its finished replies and
/// newest context).
struct AsideAsk {
    question: String,
    quote: Option<serde_json::Value>,
    parent: Option<serde_json::Value>,
    prior: Vec<(String, String)>,
    /// Item 1272: its questions stopped before any answer text.
    unheard: Vec<String>,
    /// The thread's pin on this host.
    own: Option<crate::aside_store::AwayCli>,
    /// The Mac's pin of the thread it continues, when the Mac pinned it.
    mac: Option<crate::aside_store::AwayCli>,
    turns: Vec<crate::aside_store::MainTurn>,
    main_tokens: u64,
    /// The phone's "add main chat updates" tick.
    add_updates: bool,
}

/// The pin request, the words, and the thread's sync point after a run.
#[derive(Debug, Clone, PartialEq)]
struct AsidePlan {
    req: crate::agent::aside_pin::AsidePinRequest,
    /// What is sent when the pin does not ask for `req.carry`.
    text: String,
    sync: u64,
    base_tokens: Option<u64>,
    /// Said under the answer, beside the pin's own notice.
    notice: Option<String>,
}

/// Said when a thread the Mac pinned is asked here and its branch point is
/// not in the chat's history here.
const ON_AWAY: &str = "This aside was branched on the Mac, and that point is not in the chat's history here, so on Away it starts from the main chat as it stands — its earlier exchanges went along as text this once.";

/// Item 1265 (his decision 2026-12-14): how one phone question is pinned.
/// A thread with its own session here continues it — his words alone, the
/// updates block first when he ticked it. A new thread forks the chat
/// where it stands (nothing to add). A thread the Mac pinned forks the
/// chat here at the Mac's branch point when that message is in the chat's
/// history here (`base_known`), the thread so far as text once; else it
/// starts from the chat as it stands, the thread as text. `chat_session`
/// is the chat's CLI session here (a mirrored chat's copy).
fn plan_aside(
    ask: &AsideAsk,
    chat_session: Option<&str>,
    base_known: &dyn Fn(&str) -> bool,
) -> AsidePlan {
    use crate::agent::aside_pin::AsidePinRequest;
    use crate::aside_store::{question_text, thread_question_text, updates_block, with_updates};
    let replies = ask.turns.len() as u64;
    // A main chat rewound below the thread's point has nothing new.
    let clamp = |s: Option<u64>| s.unwrap_or(replies).min(replies);
    let block_after = |sync: u64| {
        if ask.add_updates {
            updates_block(&ask.turns, sync)
        } else {
            None
        }
    };
    let framed = |block: Option<&str>| {
        thread_question_text(
            ask.parent.as_ref(),
            ask.quote.as_ref(),
            &ask.prior,
            &with_updates(block, &ask.question),
        )
    };
    let main_tokens = Some(ask.main_tokens);
    if let Some(own) = ask.own.as_ref().filter(|c| c.session.is_some()) {
        let sync = clamp(own.sync);
        let block = block_after(sync);
        let words = block.as_ref().map(|b| b.0.as_str());
        return AsidePlan {
            req: AsidePinRequest {
                session: own.session.clone(),
                base_session: own.base_session.clone(),
                base_at: own.base_at.clone(),
                carry: Some(framed(words)),
                updates: block.as_ref().map(|b| b.1),
                main_tokens,
                base_tokens: own.base_tokens,
                unheard: ask.unheard.clone(),
            },
            text: with_updates(words, &ask.question),
            sync: if block.is_some() { replies } else { sync },
            base_tokens: own.base_tokens,
            notice: None,
        };
    }
    if ask.prior.is_empty() && ask.parent.is_none() {
        return AsidePlan {
            req: AsidePinRequest {
                main_tokens,
                base_tokens: main_tokens,
                ..AsidePinRequest::default()
            },
            text: question_text(ask.quote.as_ref(), &[], &ask.question),
            sync: replies,
            base_tokens: main_tokens,
            notice: None,
        };
    }
    if let (Some(mac), Some(chat)) = (ask.mac.as_ref(), chat_session)
        && let Some(at) = mac.base_at.as_deref().filter(|a| base_known(a))
    {
        let sync = clamp(mac.sync);
        let block = block_after(sync);
        let carry = framed(block.as_ref().map(|b| b.0.as_str()));
        return AsidePlan {
            req: AsidePinRequest {
                session: None,
                base_session: Some(chat.to_string()),
                base_at: Some(at.to_string()),
                carry: Some(carry.clone()),
                updates: block.as_ref().map(|b| b.1),
                main_tokens,
                base_tokens: mac.base_tokens,
                unheard: Vec::new(),
            },
            // The fork holds none of the thread: it goes as text, once.
            text: carry,
            sync: if block.is_some() { replies } else { sync },
            base_tokens: mac.base_tokens,
            notice: None,
        };
    }
    // From the chat as it stands: every main reply is in it already.
    let carry = framed(None);
    AsidePlan {
        req: AsidePinRequest {
            carry: Some(carry.clone()),
            main_tokens,
            base_tokens: main_tokens,
            ..AsidePinRequest::default()
        },
        text: carry,
        sync: replies,
        base_tokens: main_tokens,
        notice: ask.mac.is_some().then(|| ON_AWAY.to_string()),
    }
}

/// Item 1265: mark the rows of open thread `number` — the one the phone's
/// next question continues — with the main-chat replies it could add
/// (`updates`) and their rough size (`updates_tokens`).
fn mark_next_thread(rows: &mut [serde_json::Value], number: u64, count: u32, tokens: u64) {
    for row in rows.iter_mut() {
        if row.get("thread").and_then(serde_json::Value::as_u64) == Some(number)
            && let Some(o) = row.as_object_mut()
        {
            o.insert("next".into(), true.into());
            o.insert("updates".into(), count.into());
            o.insert("updates_tokens".into(), tokens.into());
        }
    }
}

/// Whether the CLI's session `sid` (under `projects`, for `cwd`) holds the
/// message `at` — a branch point the Mac recorded, looked for in this
/// host's copy of the chat's history.
fn session_names(projects: &Path, cwd: &Path, sid: &str, at: &str) -> bool {
    crate::agent::cli_session::find(projects, cwd, sid)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .is_some_and(|text| text.contains(&format!("\"{at}\"")))
}

/// The windowless host.
pub struct ServeHost {
    me: Weak<ServeHost>,
    cfg: ServeConfig,
    registry: Mutex<Registry>,
    /// The project the phone last worked in (`None`: unfiled).
    active_project: Mutex<Option<String>>,
    /// The chat the phone last worked in.
    active_chat: Mutex<Option<String>>,
    turn: Mutex<Option<Turn>>,
    /// Chats a phone action is changing now (wave 3, A1): a turn does not
    /// start in one, and a second action on it waits its turn. Locked
    /// after `turn`, never before.
    acting: Mutex<HashSet<String>>,
    ask: AskGate,
    /// The approval prompts still waiting, as the window's payloads.
    pending: Mutex<HashMap<String, serde_json::Value>>,
    tx: broadcast::Sender<Event>,
    /// The away server's sync home (item 268 step 3): the Mac's mirrored
    /// projects and chats, read-only here, and the outbox it pulls.
    sync: Arc<crate::sync::SyncServer>,
    /// The turn the usage limit paused, if any (backlog 164), and the
    /// resume scheduled for its reset. Locked one at a time.
    pause: Mutex<Option<Pause>>,
    resume: Mutex<Option<Scheduled>>,
    pause_gen: std::sync::atomic::AtomicU64,
    /// The voice engine over `<home>/voice/` (item 246 wave 3), found on
    /// the first ask, as the desktop's host does; `None` until
    /// `bin/voice-setup.sh` has run there.
    voice: Mutex<Option<Arc<crate::voice::Engine>>>,
    /// Push to the phone (item 739): the key, the subscriptions and the
    /// sender, under `<home>/remote/push/`.
    push: Arc<crate::push::Push>,
    /// Item 781: this host is the Mac's background jobs runner.
    mac_runner: bool,
    /// The recurring jobs (item 746), kept under the home like the push state.
    jobs: Arc<crate::jobs::Jobs>,
    /// The asides asked here (item 1044, phase 2).
    asides: Asides,
    /// Item 1312: each thread's waiting continuation (its limit pause or
    /// its `<continue-later>`), by (chat, thread key) — kept in
    /// `<state>/aside-resumes.json` but a private chat's.
    aside_resumes: Mutex<HashMap<(String, String), WaitingAside>>,
    /// Item 1312: when each thread's last continuation went, Unix seconds
    /// (a limit met again at once waits [`crate::aside_resume::RETRY_AFTER_SECS`]).
    aside_went: Mutex<HashMap<(String, String), i64>>,
    /// Item 1312 review: held across each copy-write-rename of the file.
    aside_resume_save: Mutex<()>,
    /// The CLI's projects folder here (`~/.claude/projects`, or a test's
    /// scratch one): where a pinned aside's own session is looked for
    /// (item 1265).
    claude_projects: PathBuf,
}

/// How long the voice programs stay up with no one talking.
const VOICE_IDLE: std::time::Duration = std::time::Duration::from_secs(600);

impl ServeHost {
    pub fn new(cfg: ServeConfig, registry: Registry) -> Arc<Self> {
        Self::build(cfg, registry, false, None)
    }

    /// Item 781: the windowless host as the Mac's background jobs runner
    /// ([`crate::jobs::runner`]): the Mac's own push role and time zone,
    /// the desktop binary's flag names for its hooks, and the away
    /// server's lease asked before each run of an away job.
    pub fn new_mac_runner(cfg: ServeConfig, registry: Registry) -> Arc<Self> {
        Self::build(cfg, registry, true, None)
    }

    /// [`Self::new`] with the CLI's projects folder named (a test's
    /// scratch one, so an aside's copy of a session file never lands in
    /// the real `~/.claude`).
    pub fn new_with_claude(
        cfg: ServeConfig,
        registry: Registry,
        claude_projects: PathBuf,
    ) -> Arc<Self> {
        Self::build(cfg, registry, false, Some(claude_projects))
    }

    fn build(
        cfg: ServeConfig,
        registry: Registry,
        mac_runner: bool,
        claude_projects: Option<PathBuf>,
    ) -> Arc<Self> {
        let (tx, _) = broadcast::channel(1024);
        let claude_projects = claude_projects
            .or_else(crate::agent::cli_session::projects_dir)
            .unwrap_or_else(|| cfg.home.join("claude"));
        Arc::new_cyclic(|me| {
            let weak: Weak<ServeHost> = me.clone();
            let told: Weak<ServeHost> = me.clone();
            let sync = Arc::new(
                crate::sync::SyncServer::new(cfg.home.clone(), claude_projects.clone())
                    .with_busy(Arc::new(move |chat: &str| {
                        weak.upgrade()
                            .is_some_and(|h| lock(&h.turn).as_ref().is_some_and(|t| t.chat == chat))
                    }))
                    // Item 1043: the Mac's push landed a file — the phones
                    // here re-read the open chat and the lists (`synced`).
                    .with_landed(Arc::new(move |rel: &str| {
                        if let Some(h) = told.upgrade() {
                            h.emit("synced", serde_json::json!({ "path": rel }).to_string());
                        }
                    }))
                    // Item 1174b: a claim's fork of an unfiled chat runs where
                    // a send's fork would.
                    .with_unfiled_workspace(cfg.unfiled_workspace.clone())
                    // Item 1179: Home's pages are read from the config folder.
                    .with_home_config(
                        crate::project::config_dir().unwrap_or_else(|| cfg.home.clone()),
                    ),
            );
            Self {
                me: me.clone(),
                registry: Mutex::new(registry),
                active_project: Mutex::new(None),
                active_chat: Mutex::new(None),
                turn: Mutex::new(None),
                acting: Mutex::new(HashSet::new()),
                ask: AskGate::new(),
                pending: Mutex::new(HashMap::new()),
                tx,
                sync,
                pause: Mutex::new(None),
                resume: Mutex::new(None),
                pause_gen: std::sync::atomic::AtomicU64::new(1),
                voice: Mutex::new(None),
                push: crate::push::Push::open(
                    crate::push::Push::dir_under(&cfg.home),
                    if mac_runner { "mac" } else { "away" },
                ),
                // Item 780: no zone from this host's clock (UTC), which
                // would pin a London phone's job to UTC; the phone names
                // its own zone on its next look at the list.
                jobs: if mac_runner {
                    crate::jobs::Jobs::open(crate::jobs::Jobs::dir_under(&cfg.home))
                } else {
                    crate::jobs::Jobs::open_in(crate::jobs::Jobs::dir_under(&cfg.home), None)
                },
                mac_runner,
                asides: Asides::default(),
                aside_resumes: Mutex::new(HashMap::new()),
                aside_went: Mutex::new(HashMap::new()),
                aside_resume_save: Mutex::new(()),
                claude_projects,
                cfg,
            }
        })
    }

    fn emit(&self, name: &str, payload: String) {
        let _ = self.tx.send(Event {
            name: name.into(),
            payload,
        });
    }

    /// Item 1297d: an aside asked here, as the phones are told it started
    /// (`{kind: "start", chat, thread, seq, question, model}`, the shape the
    /// Mac's `phoneAsideStart` sends). Nothing when the exchange is gone.
    fn tell_aside_start(&self, seq: u64, model: Option<String>) {
        let event = {
            let live = lock(&self.asides.live);
            let Some(l) = live.get(&seq) else { return };
            aside_start_event(&l.chat, l.thread, seq, &l.question, model.as_deref())
        };
        self.emit("aside-event", event.to_string());
    }

    /// Tell the subscribed phones what happened in `chat` (item 739): its
    /// name and the state, nothing of the reply. Off the caller's path —
    /// the name is read from the chat list and the sends go out in a task.
    /// The away server cannot know he is at the Mac, so it always sends.
    fn push_note(&self, what: crate::push::What, chat: &str, project: Option<&str>) {
        self.push_note_with(what, chat, project, None);
    }

    /// [`Self::push_note`] with a stuck run's line (item 784).
    fn push_note_with(
        &self,
        what: crate::push::What,
        chat: &str,
        project: Option<&str>,
        detail: Option<String>,
    ) {
        // (Item 741: `notify` is reached with no phone subscribed too — it
        // keeps the home screen's feed row and then sends nothing.)
        let Some(me) = self.me.upgrade() else {
            return;
        };
        let (chat, project) = (chat.to_string(), project.map(str::to_string));
        tokio::spawn(async move {
            let label = Host::chats(&*me, project.as_deref())
                .await
                .ok()
                .and_then(|rows| rows.into_iter().find(|r| r.id == chat))
                .map(|r| r.label);
            me.push
                .notify(crate::push::Note {
                    what,
                    chat: Some(chat),
                    label,
                    project,
                    at_the_mac: false,
                    detail,
                })
                .await;
        });
    }

    fn project(&self, id: Option<&str>) -> Result<Option<Project>, String> {
        let id = match id {
            Some(NO_PROJECT_ID) => return Ok(None),
            Some(id) => Some(id.to_string()),
            None => lock(&self.active_project).clone(),
        };
        match id {
            None => Ok(None),
            Some(id) => {
                let found = lock(&self.registry).find(&id).cloned();
                match found {
                    Some(p) => Ok(Some(p)),
                    None => self.mirrored_project(&id).map(Some),
                }
            }
        }
    }

    /// A Mac project (every one is on Away since item 1351) that this
    /// server's registry lacks: a stand-in with a server folder of its own,
    /// `<home>/workspaces/<id>` (blocker 653), its chats the mirror's.
    fn mirrored_project(&self, id: &str) -> Result<Project, String> {
        let Some(m) = self
            .sync
            .layout()
            .projects()
            .into_iter()
            .find(|m| m.id == id)
        else {
            return Err(format!("no project {id}"));
        };
        let workspace = self.cfg.home.join("workspaces").join(&m.id);
        std::fs::create_dir_all(&workspace).map_err(|e| e.to_string())?;
        let now = chrono::Utc::now();
        Ok(Project {
            id: m.id,
            name: m.name,
            workspace: Some(workspace),
            // Item 1050: Home's copy is Home here too.
            source: m.source.filter(|s| s == crate::home::SOURCE),
            extra_folders: Vec::new(),
            available_away: false,
            created: now,
            last_opened: now,
        })
    }

    /// Refuse a change to a chat the Mac owns (mirrored, or taken down):
    /// nothing on the server writes under `mirror/` (item 268 step 3).
    fn refuse_mirrored(&self, path: &Path) -> Result<(), String> {
        if self.sync.layout().needs_fork(path) {
            return Err(MAC_OWNS.into());
        }
        Ok(())
    }

    fn log_dir(&self, project: Option<&Project>) -> PathBuf {
        project
            .map(Project::session_dir)
            .unwrap_or_else(|| self.cfg.unfiled_dir.clone())
    }

    /// Whether a turn is running now.
    pub fn busy(&self) -> bool {
        lock(&self.turn).is_some()
    }

    /// Where the phone's reads look: the home, the unfiled chats, the
    /// projects and the phone's current project (no lock held after).
    /// (A1's `places` is the act's search order; this is the reads'.)
    fn read_places(&self) -> Result<serve_reads::Places, String> {
        let active = lock(&self.active_project).clone();
        let mut places = {
            let registry = lock(&self.registry);
            serve_reads::Places::of(
                serve_reads::home()?,
                &self.cfg.unfiled_dir,
                &registry,
                active.as_deref(),
            )
        };
        // Item 1351: a Mac project this server's registry lacks is a project
        // here too (its stand-in), so Notes, search and the running list
        // treat it as one, not as "no project".
        let mut added = false;
        for m in self.sync.layout().projects() {
            if places.projects.iter().all(|p| p.id != m.id)
                && let Ok(p) = self.mirrored_project(&m.id)
            {
                places.projects.push(p);
                added = true;
            }
        }
        if added && places.active.is_none() {
            places.active = active
                .as_deref()
                .and_then(|id| places.projects.iter().find(|p| p.id == id).cloned());
        }
        // Item 1352 (issue 6): search reads the Mac's copies too.
        places.mirror = Some(self.sync.layout().clone());
        Ok(places)
    }

    /// Where a note call looks (item 300 B1): the project the phone has on
    /// screen when it names one (`unfiled`: No project), else the phone's
    /// current project. A project this host does not know is refused, never
    /// read as the current one.
    fn note_places(&self, project: Option<&str>) -> Result<serve_reads::Places, String> {
        let places = self.read_places()?;
        places.for_project(project)
    }

    /// The spec a turn in `session` runs under: the desktop's connect,
    /// cut to what a turn needs — the folder by the chat's kind, the vault
    /// and extra folders granted, the preamble by the chat's layers, `auto`
    /// with the Ask position when this binary can be the hook, and the
    /// chat's recorded CLI session resumed.
    /// The phone's rail (`<home>/serve/rail.json`), or the defaults.
    fn rail(&self) -> rail_store::RailSettings {
        serve_reads::home()
            .map(|h| rail_store::load_or_default(&h))
            .unwrap_or_default()
    }

    pub fn spec_for(&self, project: Option<&Project>, session: &Session) -> AgentSpec {
        let declared = session.declared_kind();
        let workspace = self.workspace_for(project, session);
        let mut spec = AgentSpec::new(workspace.clone());
        spec.binary = self.cfg.binary.clone();
        // The phone's rail (`<home>/serve/rail.json`), else `--model`.
        let rail = self.rail();
        rail.apply_model(&mut spec, self.cfg.model.as_deref());
        crate::home::apply_model(project.map(|p| p.source.as_deref()), &mut spec);
        // No checkpoint helper on this host (the desktop's `sync_checkpoint`).
        spec.fork_mode = false;
        // A chat does not compact (backlog 086).
        spec.auto_compact = false;
        let off: Vec<SegmentKind> = session.prompt_layers_off().to_vec();
        spec.auto_memory = !off.contains(&SegmentKind::CliMemory);
        // An incognito chat (backlog 405) knows nothing about him: no vault
        // and no extra folders granted, the project's layers never read.
        let incognito = session.mode().writes_nothing();
        let knowledge = crate::knowledge::vault_dir().filter(|_| !incognito);
        spec.add_dirs = knowledge.iter().cloned().collect();
        let granted = if incognito {
            Vec::new()
        } else {
            granted_folders(project, session)
        };
        spec.add_dirs.extend(granted.iter().cloned());
        let prompt = self.prompt_for(project, session, &workspace, &spec);
        // Item 1261: a changed layer waits for the chat's cold moment, as
        // on the Mac (`serve_prompt_hold`); a log the Mac owns is only read.
        let writable = !session
            .log_path()
            .is_some_and(|p| self.sync.layout().needs_fork(p));
        let held = crate::serve_prompt_hold::hold(
            prompt,
            session,
            writable,
            chrono::Utc::now().timestamp_millis(),
        );
        spec.system_prompt_snapshot_off = held.snapshot_off;
        let prompt = held.prompt;
        spec.append_system_prompt = prompt.render_flat();
        if !granted.is_empty() && !off.contains(&SegmentKind::EngineNote) {
            let list: Vec<String> = granted.iter().map(|p| p.display().to_string()).collect();
            let note = format!(
                "<extra-folders>\nBesides the working directory, this chat may read and edit \
                 these folders, by their absolute paths: {}. Notes and AGENTS.md stay in the \
                 working directory.\n</extra-folders>",
                list.join("; ")
            );
            spec.append_system_prompt = Some(match spec.append_system_prompt.take() {
                Some(s) => format!("{s}\n\n{note}"),
                None => note,
            });
        }
        spec.permission_mode = Some(AgentSpec::headless_permission_mode(true).into());
        if let Some(exe) = &self.cfg.hook_exe {
            let exe = exe.to_string_lossy().into_owned();
            // The `nightloom` CLI's subcommands; the desktop binary (the Mac
            // runner, item 781) takes the same words as flags.
            let word = |w: &str| {
                if self.mac_runner {
                    format!("--{w}")
                } else {
                    w.to_string()
                }
            };
            spec.ask = Some(crate::agent::AskSpec {
                hook: vec![exe.clone(), word("permission-hook")],
                dir: PathBuf::new(),
                mode: crate::agent::AskMode::Ask,
                subagents_auto: crate::agent::ask::SUBAGENTS_AUTO_DEFAULT,
            });
            let mut args = vec![word("mcp-serve")];
            if let Some(p) = project.filter(|_| !incognito) {
                args.push("--project".into());
                args.push(p.id.clone());
            }
            if incognito {
                // Backlog 405: no chat search, memory or Notion either —
                // but a chat with a card keeps the past-chat readers, each
                // call on its own card (item 1059, phase 3).
                args.push("--incognito".into());
                if session.mode() == nightloom_core::ChatMode::Incognito {
                    args.push(crate::incognito::CHATS_ON_ASK_ARG.into());
                }
            } else if session.mode().writes_nothing() {
                args.push("--no-remember".into());
            }
            args.push("--ask".into());
            let mut servers = serde_json::Map::new();
            servers.insert(
                crate::mcp_server::SERVER_NAME.into(),
                serde_json::json!({ "command": exe, "args": args }),
            );
            // Playwright behind its card, as the desktop gives it (backlog
            // 367); the phone shows the card.
            crate::agent::own_browser::add_to(
                &mut spec,
                &mut servers,
                vec![exe.clone(), word("permission-hook")],
            );
            spec.mcp_config = Some(serde_json::json!({ "mcpServers": servers }).to_string());
        }
        // An incognito chat keeps its hook whatever the rail says (item
        // 1059): `apply_incognito` puts it in the Ask position so each read
        // shows the phone its card.
        if !incognito {
            rail.apply_ask(&mut spec);
        }
        spec.apply_mode(session.mode());
        // Item 1059: every read on its own card (the phone shows it), or
        // none at all where no card can be shown.
        if incognito {
            spec.apply_incognito();
        }
        spec.apply_kind(declared);
        spec.apply_kind_policy(session.kind(), declared);
        // Item 804: a read-only chat of Home's gets his connectors, less
        // the ones he turned off for Home — only one that refuses the
        // connectors' writers, so there is no write path through them.
        // Item 872: Home's chats are marked, held or not — its own
        // Reminders writer is refused wherever no card gates it.
        crate::home::reach::mark(project.map(|p| p.source.as_deref()), &mut spec);
        if spec.refuses_mcp_writers() {
            crate::home::reach::apply(
                project.map(|p| p.source.as_deref()),
                Some(&self.cfg.home),
                &mut spec,
            );
        }
        if !spec.no_session_persistence
            && let Some((agent, id)) = session.agent_session()
            && agent == AGENT
        {
            spec.resume = Some(id.to_string());
        }
        spec
    }

    /// The folder a turn in `session` runs in — the one Claude Code files
    /// the chat's history under: the chat's own (a kind switch's), else the
    /// project's, else `serve`'s; a Chat's is the chat folder.
    pub fn workspace_for(&self, project: Option<&Project>, session: &Session) -> PathBuf {
        // An incognito chat runs in an empty folder of its own (backlog 405).
        if session.mode().writes_nothing() {
            return crate::incognito::workspace(Some(&session.id));
        }
        let base = session
            .kind_workspace()
            .map(Path::to_path_buf)
            .or_else(|| project.map(Project::workspace_dir))
            .unwrap_or_else(|| self.cfg.unfiled_workspace.clone());
        match session.declared_kind() {
            ChatKind::Build => base,
            ChatKind::Chat => crate::prompt::chat_dir().unwrap_or(base),
        }
    }

    /// The preamble a turn in `session` appends, by the chat's layers —
    /// what the Context page itemises (the desktop's `built.agent`).
    /// A mirror-only project's project instructions (wave 3's leftover:
    /// its turns run in an empty `<home>/workspaces/<id>`, so the walk
    /// found none of the Mac's): the server's walk from that folder, then
    /// the `AGENTS.md` the Mac sent to `mirror/projects/<id>/`, last —
    /// most specific, as it sits in the project's own folder on the Mac.
    /// Read in place on every turn, so the Mac's next push is the next
    /// turn's text, and nothing is written. `None` for a project in this
    /// server's registry (its folder holds its own), or when the Mac sent
    /// no file.
    fn mirrored_instructions(&self, project: Option<&Project>, workspace: &Path) -> Option<String> {
        let p = project?;
        if lock(&self.registry).find(&p.id).is_some() {
            return None;
        }
        let file = self
            .sync
            .layout()
            .root()
            .join(project::PROJECTS_DIR)
            .join(&p.id)
            .join("AGENTS.md");
        let mac = std::fs::read_to_string(file).ok()?;
        let mac = mac.trim();
        if mac.is_empty() {
            return None;
        }
        Some(match self.walk_text(workspace) {
            Some(walk) => format!("{walk}\n\n{mac}"),
            None => mac.to_string(),
        })
    }

    /// `serve`'s own user memory file, `<home>/AGENTS.md` (on the away
    /// server the home is also the config dir, so this is the file the
    /// library's user-memory read opens).
    fn home_memory_file(&self) -> PathBuf {
        self.cfg.home.join(crate::prompt::INSTRUCTION_FILE)
    }

    /// The user memory a turn here reads, once (item 274): the Mac's, as
    /// the sync sent it to `mirror/AGENTS.md`, whenever that file exists —
    /// an empty one is the Mac's memory being empty, not a reason to read
    /// the server's — else the server's own `<home>/AGENTS.md`. Read in
    /// place on every turn, never copied. `None`: no memory at all.
    /// Item 1352 (issue 9): the Mac's practices layer and model
    /// instructions as its last pass sent them (`sync::layers`), or `None`.
    fn mac_layers(&self) -> Option<crate::sync::layers::MacLayers> {
        crate::sync::layers::read(&self.sync.layout().state())
    }

    fn user_memory_text(&self) -> Option<String> {
        let mac = self
            .sync
            .layout()
            .root()
            .join(crate::prompt::INSTRUCTION_FILE);
        if mac.is_file() {
            return crate::prompt::read_capped(&mac);
        }
        crate::prompt::read_capped(&self.home_memory_file())
    }

    /// Whether `path` is the server's own memory file — which the
    /// `AGENTS.md` walk from a folder under the home climbs through, and
    /// which is memory, never project instructions (item 274: it was read
    /// twice). Compared as written, then resolved, so a symlinked spelling
    /// of the home still matches.
    fn is_home_memory(&self, path: &Path) -> bool {
        let home = self.home_memory_file();
        if path == home {
            return true;
        }
        match (std::fs::canonicalize(path), std::fs::canonicalize(&home)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    }

    /// The project-instructions walk from `workspace` as one text — the
    /// library's [`crate::layer_source`] for that layer, outermost first —
    /// without the server's own memory file (item 274).
    fn walk_text(&self, workspace: &Path) -> Option<String> {
        let mut bodies: Vec<String> = Vec::new();
        for dir in workspace.ancestors() {
            let path = dir.join(crate::prompt::INSTRUCTION_FILE);
            if self.is_home_memory(&path) {
                continue;
            }
            if let Some(content) = crate::prompt::read_capped(&path) {
                bodies.push(content.trim().to_string());
            }
        }
        if bodies.is_empty() {
            return None;
        }
        bodies.reverse();
        Some(bodies.join("\n\n"))
    }

    fn prompt_for(
        &self,
        project: Option<&Project>,
        session: &Session,
        workspace: &Path,
        spec: &AgentSpec,
    ) -> SystemPrompt {
        let declared = session.declared_kind();
        let mut off: Vec<SegmentKind> = session.prompt_layers_off().to_vec();
        // An incognito chat (backlog 405): never the project's layers or
        // the vault, whatever the chat's own switches say.
        let incognito = session.mode().writes_nothing();
        if incognito {
            off.extend(crate::incognito::LAYERS_OFF);
        }
        let project = project.filter(|_| !incognito);
        let mut edits = session.prompt_layer_edits().clone();
        // A mirror-only project's `AGENTS.md` is the Mac's, in the mirror:
        // it stands in for the walk (the chat's own text still wins).
        if !edits.contains_key(&SegmentKind::ProjectInstructions)
            && let Some(text) = self.mirrored_instructions(project, workspace)
        {
            edits.insert(SegmentKind::ProjectInstructions, text);
        }
        // User memory, once (item 274): the Mac's when the sync sent it,
        // else this server's; the chat's own text still wins.
        let memory = match edits.get(&SegmentKind::UserMemory) {
            Some(_) => true,
            None => match self.user_memory_text() {
                Some(text) => {
                    edits.insert(SegmentKind::UserMemory, text);
                    true
                }
                None => false,
            },
        };
        // Item 1352 (issue 9): the Mac's practices layer and model
        // instructions, as its last sync pass sent them; else this
        // server's own files, as before. The chat's own text still wins.
        let mac = self.mac_layers();
        let practices_on = match &mac {
            Some(m) => match m.practices_text() {
                Some(text) => {
                    edits
                        .entry(SegmentKind::Practices)
                        .or_insert_with(|| text.to_string());
                    true
                }
                None => false,
            },
            None => crate::prompt::practices_layer_on(),
        };
        if let Some(text) = mac
            .as_ref()
            .and_then(|m| m.model(spec.model.as_deref().unwrap_or_default()))
        {
            edits
                .entry(SegmentKind::ModelInstructions)
                .or_insert_with(|| text.to_string());
        }
        let knowledge = crate::knowledge::vault_dir().filter(|_| !incognito);
        let prompt = crate::agent_prompt_with(
            &crate::PromptConfig {
                identity: false,
                environment: false,
                project_instructions: true,
                user_memory: memory,
                model: spec.model.clone(),
                chat_instructions: declared == ChatKind::Chat,
                // The practices layer (item 738), on the Mac's terms: his
                // Settings switch, and not where the CLI reads the full
                // practices file through the folder's CLAUDE.md — so the
                // turn here sends the prefix the desktop's would.
                practices: practices_on
                    && (spec.safe_mode || !crate::prompt::practices_imported(workspace)),
                project: project.map(|p| crate::ProjectContext {
                    name: p.name.clone(),
                    notes_dir: p.notes_dir(),
                }),
                knowledge: knowledge.map(|dir| crate::KnowledgeContext { dir }),
                // The chat's research thread (backlog 271), in its project.
                thread: project
                    .zip(session.thread())
                    .and_then(|(p, slug)| crate::thread::ThreadContext::new(&p.notes_dir(), slug)),
                cwd: workspace.to_path_buf(),
                custom: None,
                edits,
            }
            .without(&off),
            None,
            crate::EngineLayers {
                engine_note: !off.contains(&SegmentKind::EngineNote),
                pacing: !off.contains(&SegmentKind::Pacing),
                subagents: !off.contains(&SegmentKind::Subagents),
                reusable: false,
                subagent_model: spec.subagent_limits.unwrap_or_default().model,
                // The subagent rules layer (backlog 291 + 293) is the
                // Mac's: the phone's rail has no rules box yet.
                subagent_rules: None,
                // Nightshift 573: <pacing> names only the limits that are on.
                limits: spec.subagent_limits,
                // Nightshift 575: the server's CLI reads the workspace's
                // AGENTS.md itself when it can; the walk then sends none.
                cli_agents_md: !incognito
                    && crate::start_context::spawned_cli_reads_agents_md(
                        &spec.binary,
                        !spec.safe_mode,
                        workspace,
                    ),
                // Backlog 405: the note names only what its server serves.
                incognito,
                // Item 993b: on this host only Home's chats get his
                // connectors (`home::reach::apply`), so only they are
                // taught the item tags.
                connectors: !incognito
                    && project.and_then(|p| p.source.as_deref()) == Some(crate::home::SOURCE),
            },
        );
        self.without_home_memory(prompt)
    }

    /// `prompt` without the walk's segment for the server's own memory
    /// file (item 274): that file is the memory layer, read above, and the
    /// walk from a folder under the home found it a second time. The cache
    /// anchor moves to the new last segment if it was on the one dropped.
    fn without_home_memory(&self, prompt: SystemPrompt) -> SystemPrompt {
        let drop = |s: &nightloom_core::Segment| {
            s.kind == SegmentKind::ProjectInstructions && self.is_home_memory(Path::new(&s.name))
        };
        if !prompt.segments().iter().any(drop) {
            return prompt;
        }
        let mut kept: Vec<nightloom_core::Segment> = prompt
            .segments()
            .iter()
            .filter(|s| !drop(s))
            .cloned()
            .collect();
        let anchored = prompt.segments().iter().any(|s| drop(s) && s.cache_anchor);
        if anchored
            && !kept.iter().any(|s| s.cache_anchor)
            && let Some(last) = kept.pop()
        {
            kept.push(last.anchored());
        }
        let mut out = SystemPrompt::new();
        for seg in kept {
            out.push(seg);
        }
        out
    }

    // ---- Item 1044, phase 2: asides asked on this host ----

    /// The threads asked of `chat` here: the server's own file, or memory
    /// for a private chat.
    fn aside_doc(&self, chat: &str, persist: bool) -> crate::aside_store::AwayDoc {
        use crate::aside_store;
        if persist {
            let path = aside_store::away_path(&self.sync.layout().state(), chat);
            aside_store::read_away(&path, chat)
        } else {
            lock(&self.asides.private)
                .get(chat)
                .cloned()
                .unwrap_or_else(|| aside_store::AwayDoc::new(chat))
        }
    }

    fn keep_aside_doc(
        &self,
        chat: &str,
        persist: bool,
        doc: &crate::aside_store::AwayDoc,
    ) -> Result<(), String> {
        use crate::aside_store;
        if persist {
            let path = aside_store::away_path(&self.sync.layout().state(), chat);
            aside_store::write_away(&path, doc)
        } else {
            lock(&self.asides.private).insert(chat.to_string(), doc.clone());
            Ok(())
        }
    }

    /// The Mac's threads for the chat whose log is `log`, as it last sent
    /// them: beside the log when the log is the mirror's, else beside the
    /// mirror's copy of the same chat (a server chat the Mac took down and
    /// now sends back). `None`: the Mac has sent none.
    fn mac_asides(
        &self,
        project: Option<&Project>,
        chat: &str,
        log: &Path,
    ) -> Option<serde_json::Value> {
        use crate::aside_store::read_asides;
        crate::approval_rules::ask_dir_of_log(log)
            .ok()
            .and_then(|dir| read_asides(&dir))
            .or_else(|| read_asides(&self.mirror_dir(project).join("ask").join(chat)))
    }

    /// Ask an aside of `chat` from the phone (the Mac's `runAsideOp`): a
    /// named thread is followed up; no thread follows up the newest
    /// answered composer thread, else opens one. The exchange is written
    /// to the server's own thread file before anything runs, so a question
    /// the phone was told is taken is on disk; its answer streams as
    /// `aside-event`s and the file gets it when it ends.
    async fn ask_aside(&self, chat: &str, req: AsideRequest) -> Result<AsideStarted, String> {
        use crate::aside_store::{self, AwayThread, AwayTurn};
        req.check()?;
        let mut req = req;
        let me = self.me.upgrade().ok_or("the host is shutting down")?;
        let (project, path) = self.locate(chat)?;
        let load = path.clone();
        let session = tokio::task::spawn_blocking(move || Session::load(load))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        // Item 1121 wave 2 (d): a ChatGPT chat's aside forks its Codex
        // thread, which only the Mac can reach — Away's one line, not the
        // "no session yet" one below.
        if let Some(refusal) = away_refusal(&session) {
            return Err(refusal.into());
        }
        match session.agent_session() {
            Some((agent, _)) if agent == AGENT => {}
            // Item 1304: compacted in place, no reply since — the aside
            // starts from the brief its next turn sends (`run_aside`).
            None if session.pending_hand_off().is_some() => {}
            _ => {
                return Err(
                    "this chat has no Claude Code session to ask beside yet — send a message first"
                        .into(),
                );
            }
        }
        let chat_id = session.id.clone();
        // Blocker 217: a private chat's asides are written nowhere.
        let persist = session.mode() == ChatMode::Normal;
        let mac = self.mac_asides(project.as_ref(), &chat_id, &path);
        // ~~Item 1297c: a limit card's Continue is the Mac's; this server's
        // asides never end on one~~ — item 1312: they do, and Continue here
        // is the Mac's (item 1290): held for the reset while its time waits,
        // else the pause's continue message goes into the thread now.
        if req.continue_limit {
            match self.continue_aside_limit(&chat_id, persist, mac.as_ref(), req.thread)? {
                Ok(held) => return Ok(held),
                Err(text) => {
                    req.text = text;
                    req.continue_limit = false;
                }
            }
        }
        let question = req.text.trim().to_string();
        // Item 1265: the main chat as it stands now, read from its log (a
        // snapshot — never the chat's agent or its turn): its finished
        // replies, for the updates block and the thread's sync point, and
        // its newest context, for the request's record.
        let turns = aside_store::main_turns(&session);
        let main_tokens = aside_store::main_prompt_tokens(&session);
        let seq = self
            .asides
            .next
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let cancel = CancellationToken::new();
        let (ask, turn_id, thread) = {
            let _file = lock(&self.asides.file);
            let mut doc = self.aside_doc(&chat_id, persist);
            let view = aside_store::open_view(mac.as_ref(), &doc);
            let target = match req.thread {
                Some(n) => Some(
                    view.iter()
                        .find(|t| t.number == n)
                        .ok_or("that aside is not open here")?,
                ),
                None => aside_store::composer_thread(&view),
            };
            if let Some(t) = target.filter(|t| t.asking()) {
                // Item 1273: into the running answer, as the chat's turn
                // takes a message (its own session's stdin, at its next
                // step); only when no process takes messages is it refused.
                let running = lock(&self.asides.live)
                    .iter()
                    .find(|(_, l)| l.chat == chat_id && l.thread == t.number)
                    .map(|(s, l)| (*s, l.inbox.clone()));
                if let Some((live_seq, inbox)) = running
                    && inbox
                        .send(&uuid::Uuid::new_v4().to_string(), &question)
                        .is_ok()
                {
                    return Ok(AsideStarted {
                        chat: chat_id.clone(),
                        thread: t.number,
                        seq: Some(live_seq),
                    });
                }
                return Err("that aside is still answering and is not taking messages yet — try again in a moment, or stop it".into());
            }
            // Item 1312: a question into the thread before its continuation's
            // time continues it — the waiting one ends (the Mac's rule).
            if let Some(k) = target.and_then(|t| t.away_key.clone()) {
                self.drop_aside_resume(&chat_id, &k);
            }
            let prior = target.map(|t| t.prior()).unwrap_or_default();
            let quote = target.and_then(|t| t.quote.clone());
            // Item 1220: a thread branched from an aside on the Mac carries that aside first.
            let parent = target.and_then(|t| t.parent.clone());
            let own = target
                .and_then(|t| t.away_key.as_deref())
                .and_then(|k| doc.threads.iter().find(|t| t.key == k))
                .and_then(|t| t.cli.clone());
            let ask = AsideAsk {
                question: question.clone(),
                quote: quote.clone(),
                parent,
                prior,
                unheard: target.map(|t| t.unheard()).unwrap_or_default(),
                own,
                mac: target.and_then(|t| t.mac_cli.clone()),
                turns,
                main_tokens,
                add_updates: req.add_updates,
            };
            let key = match target.and_then(|t| t.away_key.clone()) {
                Some(key) => key,
                None => {
                    let key = uuid::Uuid::new_v4().simple().to_string()[..16].to_string();
                    doc.threads.push(AwayThread {
                        key: key.clone(),
                        continues: target.and_then(|t| t.mac_uid.clone()),
                        quote,
                        name: target.and_then(|t| t.name.clone()),
                        created_ms: chrono::Utc::now().timestamp_millis(),
                        turns: Vec::new(),
                        cli: None,
                    });
                    key
                }
            };
            let turn_id = uuid::Uuid::new_v4().simple().to_string();
            let slot = doc
                .threads
                .iter_mut()
                .find(|t| t.key == key)
                .ok_or("that aside's thread is gone")?;
            slot.turns.push(AwayTurn {
                id: turn_id.clone(),
                question: question.clone(),
                asking: Some(aside_store::boot_id().to_string()),
                ..AwayTurn::default()
            });
            doc.v = aside_store::AWAY_VERSION;
            self.keep_aside_doc(&chat_id, persist, &doc)?;
            let thread = aside_store::open_view(mac.as_ref(), &doc)
                .iter()
                .find(|t| t.away_key.as_deref() == Some(key.as_str()))
                .map_or(0, |t| t.number);
            (ask, turn_id, thread)
        };
        lock(&self.asides.live).insert(
            seq,
            LiveAside {
                chat: chat_id.clone(),
                turn: turn_id.clone(),
                thread,
                question,
                cancel: cancel.clone(),
                inbox: crate::agent::inbox::Inbox::default(),
            },
        );
        let started = AsideStarted {
            chat: chat_id.clone(),
            thread,
            seq: Some(seq),
        };
        tokio::spawn(async move {
            let began = std::time::Instant::now();
            let mut end = me
                .run_aside(project.as_ref(), &session, &path, ask, seq, &cancel)
                .await;
            end.ms = began.elapsed().as_millis() as i64;
            me.end_aside(&chat_id, persist, seq, thread, &turn_id, end);
        });
        Ok(started)
    }

    /// Run one aside, pinned (items 1265 + 1266, his decision 2026-12-14):
    /// the thread's own saved session, or — its first question here — a
    /// saved fork of the chat ([`crate::agent::aside_pin`]). It never waits
    /// on the chat's turn or on another aside: the spec is built from the
    /// chat's log as loaded ([`Self::spec_for`]), and the chat's agent is
    /// never touched. A mirrored chat's session is the Mac's, under the
    /// Mac's folder: the fork resumes a copy rewritten for this server
    /// ([`crate::sync::SyncServer::aside_session`]); making that copy is the
    /// one step two asides take in turn.
    async fn run_aside(
        &self,
        project: Option<&Project>,
        session: &Session,
        log: &Path,
        ask: AsideAsk,
        seq: u64,
        cancel: &CancellationToken,
    ) -> AsideEnd {
        let stopped = || AsideEnd {
            cancelled: true,
            error: Some("the aside was cancelled".into()),
            ..AsideEnd::default()
        };
        let failed = |e: String| AsideEnd {
            error: Some(e),
            ..AsideEnd::default()
        };
        let chat = session.id.clone();
        if cancel.is_cancelled() {
            return stopped();
        }
        let mut spec = self.spec_for(project, session);
        // Item 1297d: the phone's start, with the model this aside runs on —
        // its 202 names no model, so the live head read the chat's until
        // the end (the Mac's `phoneAsideStart` does the same for its own).
        self.tell_aside_start(seq, away_aside_model(spec.model.as_deref(), session));
        // Item 1304: a chat compacted in place with no reply since has no
        // session to fork or copy; a new thread starts from its brief.
        let chat_seed = match spec.resume {
            None => session.pending_hand_off().map(str::to_string),
            Some(_) => None,
        };
        if log.starts_with(self.sync.layout().root())
            && chat_seed.is_some()
            && !spec.workspace.is_dir()
        {
            // Nothing to copy; the folder a send to it would run in.
            let cwd = project
                .map(Project::workspace_dir)
                .unwrap_or_else(|| self.cfg.unfiled_workspace.clone());
            let _ = std::fs::create_dir_all(&cwd);
            spec.workspace = cwd;
        } else if log.starts_with(self.sync.layout().root()) && chat_seed.is_none() {
            let Some(sid) = spec.resume.clone() else {
                return failed(
                    "this chat has no Claude Code session to ask beside yet — send a message first"
                        .into(),
                );
            };
            // The folder the fork runs in: the chat's own here, or — when
            // the log names a folder of the Mac's — where a send to it
            // would run (`send_with`'s fork).
            let cwd = if spec.workspace.is_dir() {
                spec.workspace.clone()
            } else {
                project
                    .map(Project::workspace_dir)
                    .unwrap_or_else(|| self.cfg.unfiled_workspace.clone())
            };
            let _ = std::fs::create_dir_all(&cwd);
            // Two asides never make the chat's copy at once (one could
            // remove the other's older copy as it is resumed).
            let _copying = tokio::select! {
                biased;
                _ = cancel.cancelled() => return stopped(),
                guard = self.asides.run.lock() => guard,
            };
            let sync = self.sync.clone();
            let (c, w) = (chat.clone(), cwd.clone());
            let copy = tokio::task::spawn_blocking(move || sync.aside_session(&c, &sid, &w)).await;
            match copy {
                Ok(Ok(copy)) => {
                    spec.resume = Some(copy.session);
                    spec.workspace = cwd;
                }
                Ok(Err(e)) => {
                    return failed(format!(
                        "Claude Code's own history of this chat is not on the away server ({e}) — \
                         sync from the Mac, then ask again"
                    ));
                }
                Err(e) => return failed(e.to_string()),
            }
        }
        // Item 1265: the pin, read against the CLI's files here.
        let projects = self.claude_projects.clone();
        let cwd = spec.workspace.clone();
        let chat_session = spec.resume.clone();
        let planned = tokio::task::spawn_blocking(move || {
            let known = |at: &str| {
                chat_session
                    .as_deref()
                    .is_some_and(|sid| session_names(&projects, &cwd, sid, at))
            };
            let plan = plan_aside(&ask, chat_session.as_deref(), &known);
            let resolved = crate::agent::aside_pin::resolve(
                &plan.req,
                chat_session.as_deref(),
                Some(&projects),
                &cwd,
            );
            // Item 1272: continuing its own session, the stopped questions
            // that session lacks (the Mac's `ask_aside` does the same).
            let missing = match &resolved.pin {
                crate::agent::aside_pin::AsidePin::Continue { session }
                    if !plan.req.unheard.is_empty() =>
                {
                    crate::agent::aside_pin::unheard(&projects, &cwd, session, &plan.req.unheard)
                }
                _ => Vec::new(),
            };
            (plan, resolved, ask.turns.len() as u64, missing)
        })
        .await;
        let Ok((plan, mut resolved, replies, missing)) = planned else {
            return failed("the aside could not be set up".into());
        };
        let text = match (&plan.req.carry, resolved.use_carry) {
            (Some(carry), true) => carry.clone(),
            _ => crate::agent::aside_pin::with_unheard(&missing, &plan.text),
        };
        // Item 1304: the brief before the question, as the chat's next turn.
        let text = match &chat_seed {
            Some(brief) if crate::agent::aside_pin::seed_from_chat_brief(&mut resolved.pin) => {
                crate::hand_off::wire_with(brief, &text)
            }
            _ => text,
        };
        // Item 1277: an aside never hands off — said after its question, on
        // the wire only (after the held, cached prefix), as on the Mac.
        let text = crate::hand_off::aside_wire(&text);
        // From the chat as it stands, every main reply is in its context.
        let sync = if resolved.notice.as_deref() == Some(crate::agent::aside_pin::REBASED) {
            replies
        } else {
            plan.sync
        };
        let mut agent = ClaudeCodeAgent::new(spec);
        if let Some(stem) = log.file_stem() {
            agent.set_ask_dir(self.log_dir(project).join("ask").join(stem));
        }
        agent.learn_secrets(&chat);
        let mut answer = String::new();
        // Item 1201: the answer's thinking and calls — kept with the
        // exchange, and each call sent to the phone as it happens (the
        // page folds it as the chat's turn events).
        let mut segs = crate::aside_store::SegsBuilder::default();
        // Item 1273: the inbox the phone's mid-answer messages go into.
        let own_inbox = lock(&self.asides.live)
            .get(&seq)
            .map(|l| l.inbox.clone())
            .unwrap_or_default();
        let host = self;
        let mut on_event = |e: TurnEvent| {
            segs.push(&e);
            if let TurnEvent::TextDelta { text } = &e {
                answer.push_str(text);
                host.emit(
                    "aside-event",
                    serde_json::json!({ "kind": "delta", "seq": seq, "text": text }).to_string(),
                );
            } else if let Some(event) = crate::aside_store::phone_event(&e) {
                host.emit(
                    "aside-event",
                    serde_json::json!({ "kind": "turn", "seq": seq, "event": event }).to_string(),
                );
            }
        };
        let outcome = agent
            .ask_aside_pinned(
                TurnInput {
                    text,
                    images: Vec::new(),
                    documents: Vec::new(),
                },
                None,
                None,
                None,
                &resolved.pin,
                Some(own_inbox.clone()),
                None,
                cancel,
                &mut on_event,
            )
            .await;
        let mode = resolved.mode(&plan.req).to_string();
        let mut pinned = AsidePinned {
            mode: mode.clone(),
            notice: resolved.notice.clone().or(plan.notice.clone()),
            mid_turn: false,
            cli: crate::aside_store::AwayCli {
                session: None,
                base_session: resolved.base_session.clone(),
                base_at: resolved.base_at.clone(),
                base_tokens: plan.base_tokens,
                sync: Some(sync),
            },
            main_tokens: plan.req.main_tokens,
            base_tokens: plan.req.base_tokens,
            updates: plan.req.updates,
            legacy_est_usd: None,
        };
        match outcome {
            None => failed(
                "this chat has no Claude Code session to ask beside yet — send a message first"
                    .into(),
            ),
            Some(Err(e)) => AsideEnd {
                segs: segs.finish(&answer),
                answer,
                cancelled: cancel.is_cancelled(),
                error: Some(e.to_string()),
                pinned: Some(pinned),
                ..AsideEnd::default()
            },
            Some(Ok(outcome)) => {
                let answer = if answer.trim().is_empty() {
                    outcome.text.clone()
                } else {
                    answer
                };
                let cancelled = cancel.is_cancelled();
                let error = if cancelled {
                    Some("the aside was cancelled".to_string())
                } else if outcome.is_error {
                    Some(if answer.trim().is_empty() {
                        "the aside failed".to_string()
                    } else {
                        answer.clone()
                    })
                } else {
                    None
                };
                pinned.cli.session = outcome.session_id.clone();
                // Items 1265 + 1266 (his ask 2026-12-14): what the legacy
                // fork would have paid for the same question.
                if !outcome.is_error
                    && let (Some(first), Some(model)) = (outcome.first_round, outcome.model.clone())
                {
                    let rates = self.cache_rates(&model).await.ok().flatten();
                    pinned.legacy_est_usd = crate::agent::aside_pin::legacy_estimate(
                        outcome.cost_usd,
                        rates.as_ref(),
                        first.cache_read_tokens.unwrap_or(0),
                        first.cache_write_tokens.unwrap_or(0),
                        outcome.rounds.unwrap_or(1),
                        plan.req.main_tokens.unwrap_or(0),
                        plan.req.base_tokens.unwrap_or(0),
                    );
                }
                let cut_off = outcome.cut_off.clone().filter(|_| !cancelled);
                AsideEnd {
                    segs: segs.finish(&answer),
                    answer,
                    error,
                    cancelled,
                    ms: 0,
                    outcome: Some(outcome),
                    pinned: Some(pinned),
                    cut_off,
                }
            }
        }
    }

    /// An aside ended: its exchange gets its answer in the thread file,
    /// its thread its pin (item 1265), its request a record beside it
    /// (item 1057's, kept on the server), and the phone its `done` or
    /// `error` event.
    fn end_aside(
        &self,
        chat: &str,
        persist: bool,
        seq: u64,
        thread: u64,
        turn_id: &str,
        end: AsideEnd,
    ) {
        use crate::aside_store;
        let now = chrono::Utc::now();
        let mut key: Option<String> = None;
        {
            let _file = lock(&self.asides.file);
            let mut doc = self.aside_doc(chat, persist);
            if let Some(th) = doc
                .threads
                .iter_mut()
                .find(|th| th.turns.iter().any(|t| t.id == turn_id))
            {
                key = Some(th.key.clone());
                // Item 1265: the thread keeps the session the CLI saved for
                // it, and where it branched. A run that saved none (it
                // failed before the CLI started) leaves the thread's pin
                // as it was.
                if let Some(p) = &end.pinned
                    && p.cli.session.is_some()
                {
                    th.cli = Some(p.cli.clone());
                }
                if let Some(t) = th.turns.iter_mut().find(|t| t.id == turn_id) {
                    t.answer = end.answer.clone();
                    t.segs = end.segs.clone();
                    // A stop is its own mark; the card shows what had arrived.
                    t.error = end.error.clone().filter(|_| !end.cancelled);
                    t.cancelled = end.cancelled;
                    // Item 1320: kept, so a reload's rows say it too.
                    t.cut_off = end.cut_off.clone();
                    t.asking = None;
                    t.at = Some(now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
                    t.ms = Some(end.ms);
                    if let Some(o) = &end.outcome {
                        t.model = o.model.clone();
                        t.usage = Some(aside_store::AwayUsage {
                            input_tokens: o.usage.input_tokens,
                            output_tokens: o.usage.output_tokens,
                            cache_read_tokens: o.usage.cache_read_tokens,
                        });
                        t.added = o.cost_usd;
                        t.context = o.last_round.map(|u| u.input_tokens + u.output_tokens);
                        t.first_read = o.first_round.map(|u| u.cache_read_tokens.unwrap_or(0));
                        t.first_write = o.first_round.map(|u| u.cache_write_tokens.unwrap_or(0));
                    }
                }
            }
            if let Err(e) = self.keep_aside_doc(chat, persist, &doc) {
                eprintln!("aside: the answer was not written for chat {chat}: {e}");
            }
        }
        if persist && let Some(o) = &end.outcome {
            let dir = aside_store::away_dir(&self.sync.layout().state()).join(chat);
            let p = end.pinned.as_ref();
            aside_store::append_request_quiet(
                &dir,
                &aside_store::RequestRecord {
                    at_ms: now.timestamp_millis() - end.ms,
                    took_ms: end.ms,
                    seq,
                    model: o.model.clone(),
                    same_model: true,
                    input_tokens: o.usage.input_tokens,
                    cache_read: o.usage.cache_read_tokens.unwrap_or(0),
                    cache_write: o.usage.cache_write_tokens.unwrap_or(0),
                    output_tokens: o.usage.output_tokens,
                    first_read: o.first_round.map(|u| u.cache_read_tokens.unwrap_or(0)),
                    first_write: o.first_round.map(|u| u.cache_write_tokens.unwrap_or(0)),
                    first_input: o.first_round.map(|u| u.input_tokens),
                    context_tokens: o.last_round.map(|u| u.input_tokens + u.output_tokens),
                    rounds: o.rounds,
                    thinking_dropped: o.thinking_dropped,
                    cost_usd: o.cost_usd,
                    is_error: o.is_error,
                    cancelled: end.cancelled,
                    mode: p.map(|p| p.mode.clone()),
                    legacy_est_usd: p.and_then(|p| p.legacy_est_usd),
                    main_tokens: p.and_then(|p| p.main_tokens),
                    base_tokens: p.and_then(|p| p.base_tokens),
                    updates: p.and_then(|p| p.updates),
                    ..aside_store::RequestRecord::default()
                },
            );
        }
        lock(&self.asides.live).remove(&seq);
        // Item 1312: the thread's continuation, as the Mac's turn end makes it.
        let limit = key
            .as_deref()
            .and_then(|k| self.note_aside_end(chat, persist, k, &end));
        // Item 1265: the phone's tip lines — a notice when the thread lost
        // its place, and the branch point of a thread opened mid-turn.
        let notice = end.pinned.as_ref().and_then(|p| p.notice.clone());
        let mid_turn = end.pinned.as_ref().is_some_and(|p| p.mid_turn);
        let mut event = match &end.error {
            None => serde_json::json!({
                "kind": "done", "chat": chat, "thread": thread, "seq": seq,
                "answer": end.answer, "is_error": false, "cost_usd": null,
                "segs": end.segs, "notice": notice, "mid_turn": mid_turn,
            }),
            Some(e) => serde_json::json!({
                "kind": "error", "chat": chat, "thread": thread, "seq": seq,
                "error": e, "answer": end.answer, "cancelled": end.cancelled,
                "segs": end.segs, "notice": notice, "mid_turn": mid_turn,
            }),
        };
        // Item 1297c: the answer's figures, for the phone's reply line and
        // context dial (the Mac's `phoneAsideFigures`): model, tokens, what
        // the answer itself cost, the thread's context.
        // Item 1312: the limit card, with when this server continues it.
        if let (Some(l), Some(obj)) = (limit, event.as_object_mut()) {
            obj.insert("limit".into(), l);
        }
        // Item 1320: cut off before its result — the phone's note under it.
        if let (Some(why), Some(obj)) = (&end.cut_off, event.as_object_mut()) {
            obj.insert("cut_off".into(), serde_json::json!(why));
        }
        if let (Some(o), Some(obj)) = (&end.outcome, event.as_object_mut()) {
            if let Some(m) = &o.model {
                obj.insert("model".into(), serde_json::json!(m));
            }
            obj.insert(
                "usage".into(),
                serde_json::json!({
                    "input_tokens": o.usage.input_tokens,
                    "output_tokens": o.usage.output_tokens,
                    "cache_read_tokens": o.usage.cache_read_tokens.unwrap_or(0),
                }),
            );
            if let Some(c) = o.cost_usd {
                obj.insert("added".into(), serde_json::json!(c));
            }
            if let Some(u) = o.last_round {
                obj.insert(
                    "context".into(),
                    serde_json::json!(u.input_tokens + u.output_tokens),
                );
            }
        }
        self.emit("aside-event", event.to_string());
    }

    /// Item 1312: an aside exchange here ended — on the usage limit its
    /// thread gets an entry timed for the reset; a `<continue-later>` in its
    /// answer gets an `asked` entry; any other end ends a waiting entry
    /// (`noteAsideTurnEnd`). Returns the phone's `limit` card, if any.
    fn note_aside_end(
        &self,
        chat: &str,
        persist: bool,
        key: &str,
        end: &AsideEnd,
    ) -> Option<serde_json::Value> {
        use crate::aside_resume::{self as ar, AsideResume, PauseCard};
        let k = (chat.to_string(), key.to_string());
        let now = now_secs();
        let hit = end
            .outcome
            .as_ref()
            .filter(|_| !end.cancelled)
            .and_then(|o| o.limit.clone());
        let entry = if let Some(hit) = hit {
            let last = lock(&self.aside_went).get(&k).copied();
            Some(AsideResume {
                chat: chat.to_string(),
                key: key.to_string(),
                why: "limit".into(),
                at: ar::limit_resume_time(hit.resets_at, now, last),
                text: resume_message(&hit.agents),
                ask: None,
                made_ms: chrono::Utc::now().timestamp_millis(),
                limit: Some(PauseCard {
                    resets_at: hit.resets_at,
                    window: hit.window.clone(),
                    text: hit.text.clone(),
                    paused_at: Some(now),
                    subagents: hit.subagents.clone(),
                    agents: hit
                        .agents
                        .iter()
                        .filter_map(|a| serde_json::to_value(a).ok())
                        .collect(),
                }),
            })
        } else if end.error.is_none()
            && !end.cancelled
            && let Some(ask) = ar::extract_continue(&end.answer)
        {
            let plan = crate::plan_usage::current(crate::plan_usage::MaxAge::OnHand);
            let fresh = ar::continue_time(&ask.at, ar::Resets::of(&plan), now, &ar::his_zone());
            // Item 1363: a repeated ask keeps the thread's waiting time.
            let at = {
                let held = lock(&self.aside_resumes);
                ar::keep_asked_time(held.get(&k).map(|w| &w.resume), &ask.at, fresh, now)
            };
            Some(AsideResume {
                chat: chat.to_string(),
                key: key.to_string(),
                why: "asked".into(),
                at: Some(at),
                text: ar::continue_message(&ask.text),
                ask: Some(ask.at.clone()),
                limit: None,
                made_ms: chrono::Utc::now().timestamp_millis(),
            })
        } else {
            None
        };
        match entry {
            Some(e) => {
                let card = e.phone_limit();
                self.keep_aside_resume(e, persist);
                card
            }
            None => {
                self.drop_aside_resume(chat, key);
                None
            }
        }
    }

    /// Item 1312: hold `e` (replacing the thread's older entry), keep it on
    /// disk, and arm its time.
    fn keep_aside_resume(&self, e: crate::aside_resume::AsideResume, persist: bool) {
        let arm_no = ASIDE_RESUME_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (k, at) = ((e.chat.clone(), e.key.clone()), e.at);
        eprintln!(
            "aside resume: {} {}/{} at {:?}",
            e.why,
            &e.chat[..e.chat.len().min(8)],
            e.key,
            at
        );
        lock(&self.aside_resumes).insert(
            k.clone(),
            WaitingAside {
                arm_no,
                resume: e,
                persist,
            },
        );
        self.save_aside_resumes();
        if let Some(at) = at {
            self.arm_aside_resume(k, arm_no, at);
        }
    }

    /// Item 1312: end the thread's waiting entry, if it has one.
    fn drop_aside_resume(&self, chat: &str, key: &str) {
        let gone = lock(&self.aside_resumes)
            .remove(&(chat.to_string(), key.to_string()))
            .is_some();
        if gone {
            self.save_aside_resumes();
        }
    }

    /// Write the entries. One lock is held across the copy, the write and
    /// the rename (review, item 1312): a save that copied before an entry
    /// was taken can never land after the save that dropped it.
    fn save_aside_resumes(&self) {
        let _saving = lock(&self.aside_resume_save);
        let kept: Vec<_> = lock(&self.aside_resumes)
            .values()
            .filter(|w| w.persist)
            .map(|w| w.resume.clone())
            .collect();
        let path = crate::aside_resume::path_in(&self.sync.layout().state());
        if let Err(e) = crate::aside_resume::save(&path, &kept) {
            eprintln!("aside resume: not kept on disk: {e}");
        }
    }

    /// Item 1312: at `at`, entry `k` — if it is still arming `arm_no` — goes
    /// into its thread by this server's own aside send.
    fn arm_aside_resume(&self, k: (String, String), arm_no: u64, at: i64) {
        let Some(me) = self.me.upgrade() else {
            return;
        };
        let Ok(rt) = tokio::runtime::Handle::try_current() else {
            return;
        };
        rt.spawn(async move {
            let wait = (at - now_secs()).max(0) as u64;
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
            let taken = {
                let mut m = lock(&me.aside_resumes);
                match m.get(&k) {
                    Some(w) if w.arm_no == arm_no => m.remove(&k),
                    _ => None,
                }
            };
            let Some(w) = taken else {
                return;
            };
            me.save_aside_resumes();
            lock(&me.aside_went).insert(k.clone(), now_secs());
            if let Err(e) = me.send_aside_resume(&w.resume, w.persist).await
                && e != MAC_ASKED
            {
                eprintln!("aside resume: {}/{} did not go: {e}", k.0, k.1);
                me.emit(
                    "turn-notice",
                    serde_json::to_string(&format!("an aside's continuation did not go: {e}"))
                        .unwrap_or_default(),
                );
            }
        });
    }

    /// Item 1312: the entry's message, into its thread (found by its key:
    /// its number moves as threads close).
    async fn send_aside_resume(
        &self,
        e: &crate::aside_resume::AsideResume,
        persist: bool,
    ) -> Result<AsideStarted, String> {
        let (project, path) = self.locate(&e.chat)?;
        let mac = self.mac_asides(project.as_ref(), &e.chat, &path);
        let found = {
            let _file = lock(&self.asides.file);
            let doc = self.aside_doc(&e.chat, persist);
            crate::aside_store::open_view(mac.as_ref(), &doc)
                .iter()
                .find(|t| t.away_key.as_deref() == Some(e.key.as_str()))
                .map(|t| (t.number, crate::aside_resume::mac_asked_since(t, e.made_ms)))
        };
        let (number, his) = found.ok_or("that aside is no longer open here")?;
        // Review (option a): he asked in it on the Mac after the entry was
        // made — his own message continued it; nothing goes.
        if his {
            eprintln!(
                "aside resume: {}/{} dropped — he asked on the Mac",
                e.chat, e.key
            );
            return Err(MAC_ASKED.into());
        }
        self.ask_aside(
            &e.chat,
            AsideRequest {
                text: e.text.clone(),
                thread: Some(number),
                ..Default::default()
            },
        )
        .await
    }

    /// Item 1312: the phone's limit card's Continue on thread `thread`:
    /// `Ok(held)` while its time waits (or set again when only a press would
    /// send it and the reset is still ahead), answered with `seq: None`;
    /// `Err(text)`: the pause's continue message, to go now.
    fn continue_aside_limit(
        &self,
        chat: &str,
        persist: bool,
        mac: Option<&serde_json::Value>,
        thread: Option<u64>,
    ) -> Result<Result<AsideStarted, String>, String> {
        let n = thread.ok_or("Continue needs the aside's thread")?;
        let key = {
            let _file = lock(&self.asides.file);
            let doc = self.aside_doc(chat, persist);
            crate::aside_store::open_view(mac, &doc)
                .iter()
                .find(|t| t.number == n)
                .ok_or("that aside is not open here")?
                .away_key
                .clone()
        };
        let none = || "the usage limit did not stop that aside's last answer".to_string();
        // Item 1317: the card on a thread whose last exchange the Mac asked
        // (its stored pause): this server holds no continuation for it, so
        // Continue sends the pause's message into the thread once the window
        // has reset; before then it says when.
        let held_here = key.as_ref().is_some_and(|k| {
            lock(&self.aside_resumes)
                .get(&(chat.to_string(), k.clone()))
                .is_some_and(|w| w.resume.why == "limit")
        });
        if !held_here {
            let card = {
                let _file = lock(&self.asides.file);
                let doc = self.aside_doc(chat, persist);
                let view = crate::aside_store::open_view(mac, &doc);
                let mut rows = vec![serde_json::json!({"open": true, "thread": n})];
                crate::aside_store::attach_limit_cards(&mut rows, mac, &view, chat, |_| None);
                rows.pop().and_then(|r| r.get("limit").cloned())
            };
            if let Some(card) = card {
                let resets = card.get("resets_at").and_then(serde_json::Value::as_i64);
                if let Some(r) = resets.filter(|r| r + RESUME_MARGIN_SECS > now_secs()) {
                    let at = chrono::DateTime::from_timestamp(r + RESUME_MARGIN_SECS, 0)
                        .map(|d| {
                            d.with_timezone(&chrono::Local)
                                .format("%-I:%M %p")
                                .to_string()
                        })
                        .unwrap_or_default();
                    return Err(format!(
                        "the usage window has not reset yet — Continue sends it from {at}"
                    ));
                }
                let agents: Vec<crate::agent::StoppedAgent> = card
                    .get("agents")
                    .and_then(serde_json::Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|x| {
                                let f = |k: &str| {
                                    x.get(k)
                                        .and_then(serde_json::Value::as_str)
                                        .unwrap_or_default()
                                        .to_string()
                                };
                                crate::agent::StoppedAgent {
                                    tool_use_id: f("tool_use_id"),
                                    agent_id: f("agent_id"),
                                    description: f("description"),
                                    status: f("status"),
                                }
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                return Ok(Err(resume_message(&agents)));
            }
        }
        let k = (chat.to_string(), key.ok_or_else(none)?);
        let held = AsideStarted {
            chat: chat.to_string(),
            thread: n,
            seq: None,
        };
        let now = now_secs();
        let mut m = lock(&self.aside_resumes);
        let w = m
            .get_mut(&k)
            .filter(|w| w.resume.why == "limit")
            .ok_or_else(none)?;
        if w.resume.at.is_some_and(|at| at > now) {
            return Ok(Ok(held));
        }
        let reset = w
            .resume
            .limit
            .as_ref()
            .and_then(|p| p.resets_at)
            .map(|r| r + RESUME_MARGIN_SECS)
            .filter(|at| *at > now);
        if w.resume.at.is_none()
            && let Some(at) = reset
        {
            w.resume.at = Some(at);
            let arm_no = ASIDE_RESUME_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            w.arm_no = arm_no;
            drop(m);
            self.save_aside_resumes();
            self.arm_aside_resume(k, arm_no, at);
            return Ok(Ok(held));
        }
        let text = m.remove(&k).map(|w| w.resume.text).unwrap_or_default();
        drop(m);
        self.save_aside_resumes();
        lock(&self.aside_went).insert(k, now);
        Ok(Err(text))
    }

    /// Item 1312: the continuations kept on disk, re-armed (once, at start:
    /// a restart or a redeploy loses no thread's time; one past its time
    /// goes now).
    pub fn arm_aside_resumes(&self) {
        let path = crate::aside_resume::path_in(&self.sync.layout().state());
        for e in crate::aside_resume::load(&path) {
            let k = (e.chat.clone(), e.key.clone());
            if lock(&self.aside_resumes).contains_key(&k) {
                continue;
            }
            let arm_no = ASIDE_RESUME_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let at = e.at;
            lock(&self.aside_resumes).insert(
                k.clone(),
                WaitingAside {
                    arm_no,
                    resume: e,
                    persist: true,
                },
            );
            if let Some(at) = at {
                self.arm_aside_resume(k, arm_no, at);
            }
        }
    }

    /// Item 1312: an aside's continuation waits for its time here — the
    /// idle exit stays its hand (`nightloom serve`).
    pub fn aside_resume_waiting(&self) -> bool {
        // Review (blocker default): only one that goes within 30 minutes; a
        // longer one waits on disk for the next start.
        let now = now_secs();
        lock(&self.aside_resumes)
            .values()
            .any(|w| crate::aside_resume::keeps_up(w.resume.at, now))
    }

    /// Take the one turn slot for `chat`, or say what holds it.
    fn claim(&self, chat: &str) -> Result<CancellationToken, String> {
        let mut turn = lock(&self.turn);
        if let Some(t) = turn.as_ref() {
            return Err(if t.chat == chat {
                "a turn is running in this chat; send again when it ends".into()
            } else {
                "a turn is running in another chat; send again when it ends".into()
            });
        }
        if lock(&self.acting).contains(chat) {
            return Err("this chat is being changed; send again in a moment".into());
        }
        let cancel = CancellationToken::new();
        *turn = Some(Turn {
            chat: chat.to_string(),
            cancel: cancel.clone(),
        });
        Ok(cancel)
    }

    /// Run a turn in `session`, off the request (the phone is answered as
    /// soon as it is handed on).
    fn spawn_turn(
        &self,
        project: Option<Project>,
        session: Session,
        req: SendRequest,
        cancel: CancellationToken,
    ) {
        let Some(me) = self.me.upgrade() else {
            return;
        };
        tokio::spawn(async move {
            let chat = session.id.clone();
            me.run_turn(project, session, req, cancel).await;
            *lock(&me.turn) = None;
            lock(&me.pending).retain(|_, v| v.get("chat").and_then(|c| c.as_str()) != Some(&chat));
            // The phone re-asks `/api/state` after every event: this one
            // is the one that finds the chat free.
            me.emit(
                "turn-notice",
                serde_json::to_string("the turn ended").unwrap_or_default(),
            );
        });
    }

    async fn run_turn(
        &self,
        project: Option<Project>,
        mut session: Session,
        req: SendRequest,
        cancel: CancellationToken,
    ) {
        let log_dir = self.log_dir(project.as_ref());
        let mut agent = ClaudeCodeAgent::new(self.spec_for(project.as_ref(), &session));
        let ask_dir = session
            .log_path()
            .and_then(|p| p.file_stem().map(|s| s.to_os_string()))
            .map(|stem| log_dir.join("ask").join(stem));
        if let Some(dir) = &ask_dir {
            agent.set_ask_dir(dir.clone());
        }
        let chat_id = session.id.clone();
        self.emit(
            "turn-chat",
            serde_json::to_string(&chat_id).unwrap_or_default(),
        );
        let env = ServeEnv {
            host: self,
            project: project.as_ref().map(|p| p.id.clone()),
        };
        // Item 1277: past the old hand-off mark, the chat is told it compacts
        // and never hands off — on the wire only, as on the Mac (`turns.rs`).
        let wire_note = crate::hand_off::chat_wire_note(
            None,
            session
                .context_usage()
                .map_or(0, |u| u.input_tokens + u.output_tokens),
        );
        let end = run_agent_turn(
            AgentTurnRun {
                agent: &mut agent,
                session: &mut session,
                chat_id: &chat_id,
                input: TurnInput {
                    text: req.text,
                    images: req.images,
                    documents: req.documents,
                },
                spoken: req.spoken,
                wire_note,
                council: req.council,
                cancel: &cancel,
                ask_dir,
                ask: &self.ask,
            },
            &env,
        )
        .await;
        // 739: the phone is told how the turn ended — unless he stopped
        // it, or it only paused on a card (that card's own push stands).
        let project_id = project.as_ref().map(|p| p.id.as_str());
        match end {
            Ok(AgentTurnEnd::Done { outcome, .. }) => {
                for n in outcome.notices {
                    env.notice(n);
                }
                let ended = match (&outcome.limit, &outcome.deferred) {
                    (Some(_), _) => Some(crate::push::What::Limit),
                    (None, Some(_)) => None,
                    (None, None) => Some(crate::push::What::Done),
                };
                if let Some(what) = ended.filter(|_| !cancel.is_cancelled()) {
                    self.push_note(what, &chat_id, project_id);
                }
                self.after_turn(&chat_id, outcome.limit);
            }
            Ok(AgentTurnEnd::StoppedInCouncil) => {
                env.notice("stopped during the council's seats; no chair ran".into());
            }
            Err(e) => {
                if !cancel.is_cancelled() {
                    self.push_note(crate::push::What::Failed, &chat_id, project_id);
                }
                env.notice(format!("the turn failed: {e}"))
            }
        }
    }

    /// A turn in `chat` ended: on the plan's limit it leaves a pause (a
    /// new one, so a resume scheduled for an older one does not fire);
    /// otherwise a pause in this chat is over.
    fn after_turn(&self, chat: &str, limit: Option<crate::agent::LimitHit>) {
        let mut pause = lock(&self.pause);
        // A turn ran in the paused chat (his own message, or the resume):
        // a resume still waiting for that pause has nothing to resume.
        if pause.as_ref().is_some_and(|p| p.chat == chat) {
            let mut resume = lock(&self.resume);
            if resume
                .as_ref()
                .is_some_and(|s| pause.as_ref().is_some_and(|p| p.seq == s.seq))
                && let Some(s) = resume.take()
            {
                s.cancel.cancel();
            }
        }
        match limit {
            Some(hit) => {
                let seq = self
                    .pause_gen
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let words = format!(
                    "paused by the {} limit — Resume goes 30 s after the window resets",
                    window_words(hit.window.as_deref())
                );
                *pause = Some(Pause {
                    seq,
                    chat: chat.to_string(),
                    hit,
                    at: now_secs(),
                });
                drop(pause);
                self.emit(
                    "turn-notice",
                    serde_json::to_string(&words).unwrap_or_default(),
                );
            }
            None => {
                if pause.as_ref().is_some_and(|p| p.chat == chat) {
                    *pause = None;
                }
            }
        }
    }

    /// Resume the paused turn in `chat` (backlog 164): at once when the
    /// window has reset (or the CLI gave no time — his press is the
    /// consent), else scheduled for the reset plus [`RESUME_MARGIN_SECS`].
    /// A second press while one waits says so and changes nothing (the
    /// phone never cancels it).
    async fn resume_limit(&self, chat: &str) -> Result<ActReply, String> {
        let (_, _, session) = self.load(chat).await?;
        let id = session.id.clone();
        let reply = |note: String| ActReply {
            chat: id.clone(),
            events: session.events().to_vec(),
            note: Some(note),
        };
        let Some(p) = lock(&self.pause).clone().filter(|p| p.chat == id) else {
            return Err("nothing in this chat is paused by the usage limit".into());
        };
        let now = now_secs();
        if let Some(s) = lock(&self.resume).as_ref().filter(|s| s.seq == p.seq) {
            return Ok(reply(format!(
                "a resume is already scheduled — it goes {}",
                wait_words(s.at - now)
            )));
        }
        let at = p.hit.resets_at.map(|r| r + RESUME_MARGIN_SECS);
        match at {
            Some(at) if at > now => {
                let cancel = CancellationToken::new();
                *lock(&self.resume) = Some(Scheduled {
                    seq: p.seq,
                    at,
                    cancel: cancel.clone(),
                });
                if let Some(me) = self.me.upgrade() {
                    let wait = std::time::Duration::from_secs((at - now) as u64);
                    tokio::spawn(async move {
                        tokio::select! {
                            _ = cancel.cancelled() => return,
                            _ = tokio::time::sleep(wait) => {}
                        }
                        let mine = {
                            let mut slot = lock(&me.resume);
                            let mine = slot.as_ref().is_some_and(|s| s.seq == p.seq);
                            if mine {
                                *slot = None;
                            }
                            mine
                        };
                        if !mine {
                            return;
                        }
                        if let Err(e) = me.resume_now(&p).await
                            && let Some(text) = scheduled_resume_notice(&e)
                        {
                            me.emit(
                                "turn-notice",
                                serde_json::to_string(&text).unwrap_or_default(),
                            );
                        }
                    });
                }
                Ok(reply(format!(
                    "scheduled — it goes {}, 30 s after the window resets",
                    wait_words(at - now)
                )))
            }
            _ => {
                self.resume_now(&p).await?;
                Ok(reply("resumed".into()))
            }
        }
    }

    /// Send the resume for pause `p`, if it is still the pause. The pause
    /// is taken first: a resumed turn that meets the limit again leaves a
    /// new one, and nothing resumes it but another press (never a loop).
    async fn resume_now(&self, p: &Pause) -> Result<(), String> {
        {
            let mut pause = lock(&self.pause);
            if pause.as_ref().is_none_or(|q| q.seq != p.seq) {
                return Err(PAUSE_OVER.into());
            }
            *pause = None;
        }
        let sent = self
            .send_with(
                Some(&p.chat),
                SendRequest {
                    text: resume_message(&p.hit.agents),
                    ..SendRequest::default()
                },
            )
            .await;
        if let Err(e) = sent {
            // Not sent: the pause stands, for another press.
            let mut pause = lock(&self.pause);
            if pause.is_none() {
                *pause = Some(p.clone());
            }
            return Err(e);
        }
        Ok(())
    }

    /// His answer on the budget card (backlog 189/192): the file the Mac's
    /// `budget_override` writes, under the chat's `ask/` folder — the one
    /// this host's turns run their hook with.
    async fn budget(
        &self,
        chat: &str,
        decision: &str,
        text: Option<String>,
    ) -> Result<ActReply, String> {
        if !matches!(decision, "continue" | "stop" | "wrap") {
            return Err(format!("unknown decision: {decision}"));
        }
        let (project, path, session) = self.load(chat).await?;
        let stem = path
            .file_stem()
            .map(|s| s.to_os_string())
            .ok_or("that chat's log has no name")?;
        let dir = self.log_dir(project.as_ref()).join("ask").join(stem);
        let decision = decision.to_string();
        let now = chrono::Utc::now().timestamp_millis();
        tokio::task::spawn_blocking(move || {
            crate::agent::brief::write_answer(&dir, &decision, text, now)
        })
        .await
        .map_err(|e| format!("writing the answer failed: {e}"))??;
        Ok(ActReply {
            chat: session.id.clone(),
            events: session.events().to_vec(),
            note: None,
        })
    }

    fn find_chat(&self, project: Option<&Project>, chat: &str) -> Result<PathBuf, String> {
        let own = store::find_by_prefix(&self.log_dir(project), chat).map_err(|e| e.to_string());
        match (own, project) {
            (Ok(path), _) => Ok(path),
            // A marked project's chat (or, No project marked, a
            // no-project chat) as the Mac last sent it.
            (Err(e), project) => {
                store::find_by_prefix(&self.mirror_dir(project), chat).map_err(|_| e)
            }
        }
    }

    /// Where the Mac's copies of `project`'s chats are: a marked project's
    /// mirrored sessions, or for no project the mirrored no-project chats
    /// (item 275). Read-only here.
    fn mirror_dir(&self, project: Option<&Project>) -> PathBuf {
        match project {
            Some(p) => self.sync.layout().sessions(&p.id),
            None => self.sync.layout().unfiled_sessions(),
        }
    }

    /// Item 1169: where a send to (or a read of) the chat at `path` really
    /// goes. A Mac chat continued from the phone lives on in a copy with a
    /// new id (blocker 652); the phone keeps the id it opened, so every
    /// later send and read of that id must reach the copy — else his
    /// message and its reply "vanish" from the chat on screen and the next
    /// send forks the original again, without the last exchange. Follows
    /// copies of copies; stops at a chat that is this server's own (it is
    /// continued as is) or one with no copy matching its length.
    /// Item 1315: the chat a send to `chat` reaches (it, or the copy this
    /// server continues it in), and its project.
    async fn pending_target(
        &self,
        project: Option<&str>,
        chat: &str,
    ) -> Result<(Option<Project>, String), String> {
        let (project, path) = self.chat_in(project, chat)?;
        let path = self.follow_copies(project.as_ref(), path).await;
        Ok((project, stem_of(&path)))
    }

    /// Item 1315: the Mac's pending stores as last sent, and this server's
    /// events of the last week.
    fn pending_inputs(
        &self,
    ) -> (
        crate::sync::pending::Store,
        Vec<crate::sync::pending::Event>,
    ) {
        let layout = self.sync.layout();
        (
            crate::sync::pending::mirror_store(&layout.root()),
            crate::sync::pending::server_events(&layout.state(), crate::sync::pending::now_ms()),
        )
    }

    /// Item 1315: the chat `chat` was continued from here, from its log
    /// (a copy made before the copy events).
    fn pending_parent(&self, chat: &str) -> Option<String> {
        let (_, path) = self.locate(chat).ok()?;
        crate::sync::pending::away_parent(&path)
    }

    /// Item 1315: `to` continues `from` here — recorded with what `from`
    /// had heard, so `to` hears exactly the rest.
    fn pending_copied(&self, from: &str, to: &str) {
        let (store, events) = self.pending_inputs();
        let view = crate::sync::pending::View {
            store: &store,
            events: &events,
        };
        let event = view.copy_event(
            from,
            to,
            &|c: &str| self.pending_parent(c),
            crate::sync::pending::now_ms(),
        );
        if let Err(e) = crate::sync::pending::append_event(&self.sync.layout().state(), &event) {
            eprintln!("pending changes: the copy of {from} was not recorded: {e}");
        }
    }

    /// Item 1315: the note `chat`'s message now going out ends with (the
    /// Mac's `takeAsideNote`), recorded as told; "" when none.
    fn pending_take(&self, project: Option<&Project>, chat: &str) -> String {
        let (store, events) = self.pending_inputs();
        let view = crate::sync::pending::View {
            store: &store,
            events: &events,
        };
        let now = crate::sync::pending::now_ms();
        let heard = view.heard(chat, &|c: &str| self.pending_parent(c));
        let pending = view.pending(&heard, project.map(|p| p.id.as_str()), now);
        if pending.is_empty() {
            return String::new();
        }
        if let Err(e) = crate::sync::pending::append_event(
            &self.sync.layout().state(),
            &pending.told(chat, now),
        ) {
            // Not recorded: the note is not sent, so it is not told twice.
            eprintln!("pending changes: the tell in {chat} was not recorded: {e}");
            return String::new();
        }
        pending.text()
    }

    async fn follow_copies(&self, project: Option<&Project>, path: PathBuf) -> PathBuf {
        let layout = self.sync.layout().clone();
        let own = self.log_dir(project);
        let mirror = self.mirror_dir(project);
        let fallback = path.clone();
        tokio::task::spawn_blocking(move || follow_copies(&layout, &[&own, &mirror], path))
            .await
            .unwrap_or(fallback)
    }

    /// The places a chat may live, the phone's project first: it, then the
    /// unfiled chats, then every other project (an action names a chat,
    /// not its project).
    fn places(&self) -> Vec<Option<Project>> {
        let open = self.project(None).ok().flatten();
        let mut out = vec![open.clone()];
        if open.is_some() {
            out.push(None);
        }
        for p in lock(&self.registry).projects() {
            if open.as_ref().is_none_or(|o| o.id != p.id) {
                out.push(Some(p));
            }
        }
        // And the Mac's projects the registry lacks (item 300: a chat in
        // one is found though another project is active).
        for m in self.sync.layout().projects() {
            if !out.iter().flatten().any(|p| p.id == m.id)
                && let Ok(p) = self.mirrored_project(&m.id)
            {
                out.push(Some(p));
            }
        }
        out
    }

    /// The chat `chat` (an id or its prefix): its project and its log.
    fn locate(&self, chat: &str) -> Result<(Option<Project>, PathBuf), String> {
        // An empty id is a prefix of every chat: with one chat on disk it
        // matched that one (measured in the A1 live pass, where a blank id
        // deleted the only chat, to the trash).
        if chat.trim().is_empty() {
            return Err("no chat named".into());
        }
        for place in self.places() {
            if let Ok(path) = self.find_chat(place.as_ref(), chat) {
                return Ok((place, path));
            }
        }
        Err(format!("no chat {chat}"))
    }

    /// Where `chat` is: in `project` when the phone names it, else — or
    /// when it is not there — wherever it lives ([`Self::locate`]). Item
    /// 300 (A13, A26, A29, A30): the phone keeps its own place, and a call
    /// for a chat must not depend on which project another phone, the
    /// Mac's last send or a running turn last made active here.
    fn chat_in(
        &self,
        project: Option<&str>,
        chat: &str,
    ) -> Result<(Option<Project>, PathBuf), String> {
        if let Some(id) = project
            && let Ok(p) = self.project(Some(id))
            && let Ok(path) = self.find_chat(p.as_ref(), chat)
        {
            return Ok((p, path));
        }
        self.locate(chat)
    }

    /// Hold `chat` for one action: refused while a turn runs in it
    /// (blocker 672's rule, as the Mac refuses mid-turn) or while another
    /// action changes it. Let go on drop.
    fn hold(&self, chat: &str) -> Result<Acting<'_>, String> {
        let turn = lock(&self.turn);
        if turn.as_ref().is_some_and(|t| t.chat == chat) {
            return Err(RUNNING_HERE.into());
        }
        if !lock(&self.acting).insert(chat.to_string()) {
            return Err("another change to this chat is being made; try again in a moment".into());
        }
        Ok(Acting {
            host: self,
            chat: chat.to_string(),
        })
    }

    /// Make `chat` (in `project`) the phone's chat, as the Mac's window
    /// follows a fork or a continue.
    fn follow(&self, project: Option<&Project>, chat: &str) {
        *lock(&self.active_chat) = Some(chat.to_string());
        *lock(&self.active_project) = project.map(|p| p.id.clone());
    }

    /// Edit and send: a fork cut before the turn, the new text sent as the
    /// fork's first turn — the Mac's `sendEdit` steps. The turn slot is
    /// taken before the fork is made, so a refusal makes no fork and a
    /// fork never waits without its message.
    fn edit_and_send(
        &self,
        project: Option<Project>,
        parent: &Session,
        index: usize,
        text: String,
    ) -> Result<ActReply, String> {
        let cancel = self.claim(FORKING)?;
        let log_dir = self.log_dir(project.as_ref());
        let cli = OnCli::at(self.workspace_for(project.as_ref(), parent));
        let (fork, uncut) = match chat_ops::fork_noting(parent, &log_dir, Some(cli), index, "Edit")
        {
            Ok(f) => f,
            Err(e) => {
                *lock(&self.turn) = None;
                return Err(e);
            }
        };
        if let Some(t) = lock(&self.turn).as_mut() {
            t.chat = fork.id.clone();
        }
        self.follow(project.as_ref(), &fork.id);
        let reply = ActReply {
            chat: fork.id.clone(),
            events: fork.events().to_vec(),
            note: uncut,
        };
        self.spawn_turn(
            project,
            fork,
            SendRequest {
                text,
                ..SendRequest::default()
            },
            cancel,
        );
        Ok(reply)
    }

    /// Put a deleted chat back, from whichever place's trash holds it.
    fn undelete(&self, chat: &str) -> Result<ActReply, String> {
        for place in self.places() {
            let dir = self.log_dir(place.as_ref());
            if chat_ops::in_trash(&dir, chat) {
                let id = chat_ops::restore_from_trash(&dir, chat)?;
                return Ok(ActReply {
                    chat: id,
                    events: Vec::new(),
                    note: None,
                });
            }
        }
        Err(format!("no deleted chat {chat} in the trash"))
    }

    /// One action on a held chat, on its log (blocking file work).
    fn act_on(
        &self,
        project: Option<Project>,
        path: PathBuf,
        mut session: Session,
        action: ChatAction,
    ) -> Result<ActReply, String> {
        let id = session.id.clone();
        let log_dir = self.log_dir(project.as_ref());
        let cli = || Some(OnCli::at(self.workspace_for(project.as_ref(), &session)));
        let here = |s: &Session| ActReply {
            chat: s.id.clone(),
            events: s.events().to_vec(),
            note: None,
        };
        match action {
            ChatAction::Edit {
                mode: EditMode::Send,
                block: Some(_),
                ..
            } => Err("a reply's block is saved, not sent".into()),
            // Backlog 364: every index below is the phone's, aimed by the
            // send time it sent with it (`chat_ops::aimed`), or bare when
            // an older phone sent none.
            ChatAction::Edit {
                mode: EditMode::Send,
                index,
                text,
                at,
                ..
            } => {
                let index = chat_ops::aimed(&session, index, at, None)?;
                self.edit_and_send(project, &session, index, text)
            }
            ChatAction::Edit {
                mode: EditMode::Save,
                index,
                text,
                block,
                at,
                nth,
            } => {
                let index = chat_ops::aimed(&session, index, at, nth)?;
                let c = cli();
                chat_ops::edit_saved(&mut session, c, index, text, block, None)?;
                Ok(here(&session))
            }
            ChatAction::Remove { index, at, nth } => {
                let index = chat_ops::aimed(&session, index, at, nth)?;
                let c = cli();
                chat_ops::remove_message(&mut session, c, index)?;
                Ok(here(&session))
            }
            ChatAction::Restore { index, at, nth } => {
                let index = chat_ops::aimed(&session, index, at, nth)?;
                let c = cli();
                chat_ops::restore_message(&mut session, c, index)?;
                Ok(here(&session))
            }
            ChatAction::RemoveBlock {
                index,
                block,
                at,
                nth,
            } => {
                let index = chat_ops::aimed(&session, index, at, nth)?;
                let c = cli();
                chat_ops::remove_block(&mut session, c, index, block)?;
                Ok(here(&session))
            }
            ChatAction::RestoreBlock {
                index,
                block,
                at,
                nth,
            } => {
                let index = chat_ops::aimed(&session, index, at, nth)?;
                let c = cli();
                chat_ops::restore_block(&mut session, c, index, block)?;
                Ok(here(&session))
            }
            ChatAction::Rewind { to, at } => {
                let to = chat_ops::aimed(&session, to, at, None)?;
                let c = cli();
                // Item 1264: a copy kept whole is said, on the phone too.
                let uncut = chat_ops::rewind(&mut session, c, to)?;
                Ok(ActReply {
                    note: uncut,
                    ..here(&session)
                })
            }
            ChatAction::Unrewind { of } => {
                let c = cli();
                chat_ops::unrewind(&mut session, c, of)?;
                Ok(here(&session))
            }
            ChatAction::Fork { upto, at } => {
                let upto = chat_ops::aimed(&session, upto, at, None)?;
                let (fork, uncut) = chat_ops::fork_noting(&session, &log_dir, cli(), upto, "Fork")?;
                self.follow(project.as_ref(), &fork.id);
                Ok(ActReply {
                    note: uncut,
                    ..here(&fork)
                })
            }
            ChatAction::Continue => {
                let next = chat_ops::continue_from(&session, &log_dir, None)?;
                self.follow(project.as_ref(), &next.id);
                Ok(here(&next))
            }
            ChatAction::Kind { kind } => {
                let kind = match kind.as_str() {
                    "build" => ChatKind::Build,
                    "chat" => ChatKind::Chat,
                    other => return Err(format!("no chat kind {other}")),
                };
                if session.kind() != kind {
                    chat_ops::set_kind(&mut session, kind, None);
                }
                Ok(here(&session))
            }
            ChatAction::Delete => {
                drop(session);
                chat_ops::move_to_trash(&log_dir, &path, &id)?;
                let mut active = lock(&self.active_chat);
                if active.as_deref() == Some(id.as_str()) {
                    *active = None;
                }
                Ok(ActReply {
                    chat: id,
                    events: Vec::new(),
                    note: None,
                })
            }
            ChatAction::Undelete => self.undelete(&id),
            ChatAction::Compact
            | ChatAction::Uncompact
            | ChatAction::AutoCompactNever { .. }
            | ChatAction::BusySwap { .. }
            | ChatAction::ResumeLimit
            | ChatAction::Budget { .. }
            | ChatAction::Checkpoint { .. }
            | ChatAction::DismissAsk { .. }
            | ChatAction::ReopenAsk => Err(not_yet(&action)),
        }
    }

    /// `chat`'s Context page: the preamble its next turn appends, itemised
    /// (Claude Code holds the conversation, so the view has no messages —
    /// the desktop's answer on that engine), its layers as built (each
    /// turn is built fresh from the log here, so the pairs agree), each
    /// editable layer's file text as `layers.sources`, and no held change
    /// (`serve` keeps no prompt hold).
    fn context_of(&self, project: Option<&Project>, session: &Session) -> ContextReply {
        self.context_with(&self.rail(), project, session)
    }

    /// [`Self::context_of`] under `rail`: the model (and subagent limits)
    /// a turn would run with — the rail's, else `--model`, as
    /// [`Self::spec_for`] sets them — so the page shows that model's
    /// instructions, not `--model`'s.
    fn context_with(
        &self,
        rail: &rail_store::RailSettings,
        project: Option<&Project>,
        session: &Session,
    ) -> ContextReply {
        let workspace = self.workspace_for(project, session);
        let mut spec = AgentSpec::new(workspace.clone());
        rail.apply_model(&mut spec, self.cfg.model.as_deref());
        crate::home::apply_model(project.map(|p| p.source.as_deref()), &mut spec);
        let prompt = self.prompt_for(project, session, &workspace, &spec);
        // Item 1352 (issue 8): the window, as the Mac's connect reads it
        // (`claude_code_window`: the rail's alias, read off the model the
        // chat's last reply reported) — `None` left the phone's ring empty
        // and its line "26k / ?".
        let reported = session.events().iter().rev().find_map(|e| match e {
            nightloom_core::SessionEvent::AssistantMessage { model, .. } => Some(model),
            _ => None,
        });
        let window = crate::claude_code_window(spec.model.as_deref(), reported.map(|m| m.as_str()));
        let view = WireView::assemble(Some(&prompt), &Session::new(), None, window);
        let mut layers = serde_json::to_value(PromptLayersInfo::as_built(session))
            .unwrap_or(serde_json::Value::Null);
        if let Some(obj) = layers.as_object_mut() {
            let mut sources = context_ops::layer_sources(spec.model.as_deref(), &workspace);
            // The files a turn here reads (item 274): the memory it reads
            // once, and the walk without the server's memory file.
            if sources.contains_key(&SegmentKind::UserMemory) {
                sources.insert(SegmentKind::UserMemory, self.user_memory_text());
            }
            // Item 1352 (issue 9): the Mac's, when it sent them.
            if let Some(mac) = self.mac_layers()
                && sources.contains_key(&SegmentKind::ModelInstructions)
            {
                let text = mac
                    .model(spec.model.as_deref().unwrap_or_default())
                    .map(str::to_string);
                sources.insert(SegmentKind::ModelInstructions, text);
            }
            if sources.contains_key(&SegmentKind::ProjectInstructions) {
                let walk = self
                    .mirrored_instructions(project, &workspace)
                    .or_else(|| self.walk_text(&workspace));
                sources.insert(SegmentKind::ProjectInstructions, walk);
            }
            obj.insert(
                "sources".into(),
                serde_json::to_value(sources).unwrap_or_default(),
            );
        }
        ContextReply {
            view,
            layers,
            pending: serde_json::Value::Null,
        }
    }

    /// Load `chat`'s log wherever it lives.
    async fn load(&self, chat: &str) -> Result<(Option<Project>, PathBuf, Session), String> {
        let (project, path) = self.locate(chat)?;
        let p = path.clone();
        let session = tokio::task::spawn_blocking(move || Session::load(p))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        Ok((project, path, session))
    }
}

/// The sentence for an action on a chat whose turn is running here (the
/// Mac's `RUNNING_HERE`, blocker 672's one-turn rule).
const RUNNING_HERE: &str = "a turn is running in this chat — try again when it ends";
/// [`ServeHost::resume_now`]'s refusal when the pause it was for has gone.
const PAUSE_OVER: &str = "the pause is over";

/// What a scheduled resume that could not start tells the phone: nothing
/// when its pause is already over (a turn in the chat ended it, so there
/// is nothing to press again — review B1 finding 3), else why, and to
/// press Resume again.
fn scheduled_resume_notice(err: &str) -> Option<String> {
    (err != PAUSE_OVER)
        .then(|| format!("the scheduled resume could not start: {err} — press Resume again"))
}

/// A change to a chat the Mac owns (item 268 step 3).
const MAC_OWNS: &str = "this chat is the Mac's; send a message to continue it as a copy";

/// The turn slot's holder while an edit-and-send makes its fork.
const FORKING: &str = "(forking)";

/// What `serve` does not do: compact is the Mac's own Claude Code refusal
/// (the CLI keeps its history; the Mac refuses it on that engine too); a
/// checkpoint is "not yet" (no checkpoint helper runs here).
fn not_yet(action: &ChatAction) -> String {
    let what = match action {
        ChatAction::Compact => return context_ops::not_on_claude_code("compact"),
        ChatAction::Uncompact => "undoing a compaction",
        ChatAction::AutoCompactNever { .. } => "the auto-compact switch",
        ChatAction::BusySwap { .. } => "the busy-stretch card",
        ChatAction::ResumeLimit => "resuming after a usage limit",
        ChatAction::Budget { .. } => "answering a turn's budget",
        ChatAction::Checkpoint { .. } => "setting a checkpoint",
        // Item 1032: the dismissal is the Mac's (its next message tells the model); the phone keeps its own.
        ChatAction::DismissAsk { .. } | ChatAction::ReopenAsk => "dismissing a question",
        _ => "this action",
    };
    format!("{what} is not on the away server yet — do it on the Mac")
}

/// A chat held by [`ServeHost::hold`] for one action.
struct Acting<'a> {
    host: &'a ServeHost,
    chat: String,
}

impl Drop for Acting<'_> {
    fn drop(&mut self) {
        lock(&self.host.acting).remove(&self.chat);
    }
}

/// The extra folders a turn in `session` may see: the project's, then the
/// chat's own.
fn granted_folders(project: Option<&Project>, session: &Session) -> Vec<PathBuf> {
    let mut granted: Vec<PathBuf> = project.map(|p| p.extra_folders.clone()).unwrap_or_default();
    granted.extend(session.folders().iter().cloned());
    granted
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn lowercase<T: std::fmt::Debug>(v: T) -> String {
    format!("{v:?}").to_lowercase()
}

/// What a turn on this host sends where: every event to the relay, and a
/// folder granted for the project into the registry on disk.
struct ServeEnv<'a> {
    host: &'a ServeHost,
    project: Option<String>,
}

#[async_trait::async_trait]
impl TurnEnv for ServeEnv<'_> {
    fn event(&self, chat: &str, event: &TurnEvent) {
        if let Ok(p) = serde_json::to_string(&ChatEvent { chat, event }) {
            self.host.emit("turn-event", p);
        }
    }

    fn notice(&self, text: String) {
        self.host.emit(
            "turn-notice",
            serde_json::to_string(&text).unwrap_or_default(),
        );
    }

    fn approval(&self, prompt: &ApprovalPrompt<'_>) {
        if let Ok(v) = serde_json::to_value(prompt) {
            lock(&self.host.pending).insert(prompt.id.to_string(), v.clone());
            self.host.emit("tool-approval", v.to_string());
            // 739: a card waits on him.
            if let Some(chat) = prompt.chat {
                self.host.push_note_with(
                    crate::push::What::for_prompt(prompt.name),
                    chat,
                    self.project.as_deref(),
                    // Item 784: a stuck run's push says what it ran.
                    (prompt.name == crate::runaway::STUCK_TOOL)
                        .then(|| prompt.reason.clone())
                        .flatten(),
                );
            }
        }
    }

    fn nudge(&self, nudge: &crate::agent_turn::ApprovalNudge<'_>) {
        use crate::agent::ask::Nudge;
        // 783: nobody answered. The reminder is a second push; a set-aside
        // takes the card off the phone and says so.
        if matches!(nudge.stage, Nudge::SetAside | Nudge::Unattended) {
            lock(&self.host.pending).remove(nudge.id);
        }
        if let Ok(p) = serde_json::to_string(nudge) {
            self.host.emit("approval-nudge", p);
        }
        if let Some(chat) = nudge.chat {
            self.host.push_note(
                match nudge.stage {
                    Nudge::Remind => crate::push::What::Reminder,
                    Nudge::SetAside => crate::push::What::SetAside,
                    Nudge::Unattended => crate::push::What::Unattended,
                },
                chat,
                self.project.as_deref(),
            );
        }
    }

    /// Item 783's finish: nobody has the phone page open (no subscriber
    /// to the event stream, the voice socket included), so nobody can
    /// answer a card here — a job's run at night, most often.
    fn unattended(&self) -> bool {
        self.host.tx.receiver_count() == 0
    }

    /// Item 784: nobody watches the away server's turn when no phone is
    /// connected to its event stream.
    fn unwatched(&self, _chat: &str) -> bool {
        self.host.tx.receiver_count() == 0
    }

    fn job_of(&self, chat: &str) -> Option<crate::runaway::JobUsual> {
        self.host.jobs.usual_for_chat(chat)
    }

    async fn grant_to_project(&self, dir: &Path) -> ProjectGrant {
        let Some(id) = &self.project else {
            return ProjectGrant::NoProject;
        };
        let mut registry = lock(&self.host.registry);
        let Some(p) = registry.find(id).cloned() else {
            return ProjectGrant::NoProject;
        };
        let mut list = p.extra_folders.clone();
        list.push(dir.to_path_buf());
        match registry.set_extra_folders(&p.id, list) {
            Ok(_) => ProjectGrant::Kept,
            Err(e) => ProjectGrant::Failed(e),
        }
    }
}

#[async_trait::async_trait]
impl Host for ServeHost {
    async fn state(&self) -> RemoteState {
        let running = lock(&self.turn).as_ref().map(|t| t.chat.clone());
        let project = self.project(None).ok().flatten().map(|p| p.name);
        RemoteState {
            project,
            busy: running.is_some(),
            active_chat: running.or_else(|| lock(&self.active_chat).clone()),
            connected: true,
            engine: Some(AGENT.to_string()),
            pending: lock(&self.pending).values().cloned().collect(),
            voice: None,
            // Item 1310: Away runs its own turns; there is no Mac load.
            load: None,
        }
    }

    async fn chats(&self, project: Option<&str>) -> Result<Vec<ChatRow>, String> {
        let project = self.project(project)?;
        let dir = self.log_dir(project.as_ref());
        let mirror = Some(self.mirror_dir(project.as_ref())).filter(|d| d.is_dir());
        let rows = tokio::task::spawn_blocking(move || -> Result<_, store::StoreError> {
            let own = store::list(&dir)?;
            let Some(mirror) = mirror else {
                return Ok(own);
            };
            // After a pull the Mac owns the chat and sends it back up, but
            // he may have gone on in it here since: the newer copy's row
            // wins (item 1352, issue 16), the mirror's on a tie. By use,
            // not the file's time, which a rename moves (item 1068).
            Ok(store::merge_copies(vec![store::list(&mirror)?, own]))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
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

    async fn projects(&self) -> Result<Vec<ProjectRow>, String> {
        let open = lock(&self.active_project).clone();
        let mut rows: Vec<ProjectRow> = lock(&self.registry)
            .projects()
            .into_iter()
            .map(|p| ProjectRow {
                active: open.as_deref() == Some(p.id.as_str()),
                home: p.source.as_deref() == Some(crate::home::SOURCE),
                id: p.id,
                name: p.name,
            })
            .collect();
        // The Mac's projects (every one since item 1351) that this server
        // does not hold itself (item 268 step 3).
        for m in self.sync.layout().projects() {
            if rows.iter().all(|r| r.id != m.id) {
                rows.push(ProjectRow {
                    active: open.as_deref() == Some(m.id.as_str()),
                    home: false,
                    id: m.id,
                    name: m.name,
                });
            }
        }
        // The unfiled chats, always listed (wave 4 A; see NO_PROJECT_ID).
        rows.insert(
            0,
            ProjectRow {
                active: open.is_none(),
                home: false,
                id: NO_PROJECT_ID.into(),
                name: NO_PROJECT_NAME.into(),
            },
        );
        Ok(rows)
    }

    async fn transcript(
        &self,
        project: Option<&str>,
        id: &str,
    ) -> Result<Vec<SessionEvent>, String> {
        let (project, path) = self.chat_in(project, id)?;
        // Item 1169: the phone re-reads the id it opened; a Mac chat
        // continued here is read from its copy, his message and reply in it.
        let path = self.follow_copies(project.as_ref(), path).await;
        tokio::task::spawn_blocking(move || -> Result<Vec<SessionEvent>, String> {
            let session = Session::load(path).map_err(|e| e.to_string())?;
            Ok(session.events().to_vec())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    async fn send(&self, chat: Option<&str>, text: &str) -> Result<Handed, String> {
        self.send_with(
            chat,
            SendRequest {
                text: text.to_string(),
                ..SendRequest::default()
            },
        )
        .await
    }

    async fn send_spoken(&self, chat: Option<&str>, text: &str) -> Result<Handed, String> {
        self.send_with(
            chat,
            SendRequest {
                text: text.to_string(),
                spoken: true,
                ..SendRequest::default()
            },
        )
        .await
    }

    async fn send_with(&self, chat: Option<&str>, req: SendRequest) -> Result<Handed, String> {
        if req.text.trim().is_empty() && req.images.is_empty() && req.documents.is_empty() {
            return Err("nothing to send".into());
        }
        let chat = match chat {
            Some(c) => c.to_string(),
            None => lock(&self.active_chat)
                .clone()
                .ok_or("no chat is open; start a new one")?,
        };
        let (project, path) = self.chat_in(req.project.as_deref(), &chat)?;
        // Item 1169: a Mac chat already continued here goes on in its copy.
        let mut path = self.follow_copies(project.as_ref(), path).await;
        // A chat the Mac owns (mirrored, or taken down) is continued as a
        // copy in this server's own folder (blocker 652); the original
        // stays byte-identical.
        if self.sync.layout().needs_fork(&path) {
            // A Codex chat is the Mac's alone (item 1120): refused before
            // a copy of it is made here.
            let original = path.clone();
            // Item 1125: a Gemini chat too.
            let refused = tokio::task::spawn_blocking(move || {
                Session::load(original).ok().and_then(|s| away_refusal(&s))
            })
            .await
            .unwrap_or(None);
            if let Some(refusal) = refused {
                return Err(refusal.into());
            }
            if self.busy() {
                return Err("a turn is running in another chat; send again when it ends".into());
            }
            let cwd = project
                .as_ref()
                .map(Project::workspace_dir)
                .unwrap_or_else(|| self.cfg.unfiled_workspace.clone());
            let forked = self
                .sync
                .fork(project.as_ref().map(|p| p.id.as_str()), &path, &cwd)?;
            if let Some(w) = forked.warning {
                self.emit("turn-notice", serde_json::to_string(&w).unwrap_or_default());
            }
            // Item 1315: the copy hears what its parent had not.
            self.pending_copied(&stem_of(&path), &forked.chat);
            path = forked.log;
        }
        let session = tokio::task::spawn_blocking(move || Session::load(path))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        // Item 1120: a Codex chat runs on the Mac only — never handed to
        // the Claude CLI here. Item 1125: nor a Gemini chat.
        if let Some(refusal) = away_refusal(&session) {
            return Err(refusal.into());
        }
        let cancel = self.claim(&session.id)?;
        *lock(&self.active_chat) = Some(session.id.clone());
        *lock(&self.active_project) = project.as_ref().map(|p| p.id.clone());
        // Item 1315: the changes made beside it (the Mac's strip) end his
        // message, as the Mac's send appends them.
        let mut req = req;
        let note = self.pending_take(project.as_ref(), &session.id);
        req.text = crate::sync::pending::with_note(&req.text, &note);
        self.spawn_turn(project, session, req, cancel);
        Ok(Handed::Sent)
    }

    async fn continued_in(&self, project: Option<&str>, chat: &str) -> Option<String> {
        let (project, path) = self.chat_in(project, chat).ok()?;
        let went = self.follow_copies(project.as_ref(), path).await;
        let id = went.file_stem()?.to_string_lossy().into_owned();
        (!id.starts_with(chat)).then_some(id)
    }

    async fn new_chat(&self, project: Option<&str>, text: &str) -> Result<Handed, String> {
        if text.trim().is_empty() {
            return Err("nothing to send".into());
        }
        let project = self.project(project)?;
        // Checked before a log exists, so a refused start leaves no empty chat.
        if self.busy() {
            return Err("a turn is running in another chat; send again when it ends".into());
        }
        let dir = self.log_dir(project.as_ref());
        let session = tokio::task::spawn_blocking(move || {
            Session::start(dir, ChatMode::Normal, ChatKind::Build)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        let cancel = self.claim(&session.id)?;
        *lock(&self.active_chat) = Some(session.id.clone());
        *lock(&self.active_project) = project.as_ref().map(|p| p.id.clone());
        self.spawn_turn(
            project,
            session,
            SendRequest {
                text: text.to_string(),
                ..SendRequest::default()
            },
            cancel,
        );
        Ok(Handed::Sent)
    }

    async fn rename(&self, chat: &str, title: &str) -> Result<(), String> {
        self.rename_in(None, chat, title).await
    }

    async fn rename_in(
        &self,
        project: Option<&str>,
        chat: &str,
        title: &str,
    ) -> Result<(), String> {
        let title = title.trim();
        if title.is_empty() {
            return Err("a name cannot be empty".into());
        }
        if lock(&self.turn)
            .as_ref()
            .is_some_and(|t| t.chat.starts_with(chat))
        {
            return Err("a turn is running in this chat; rename it when it ends".into());
        }
        let (_, path) = self.chat_in(project, chat)?;
        self.refuse_mirrored(&path)?;
        let title = title.to_string();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let mut session = Session::load(path).map_err(|e| e.to_string())?;
            session.record_title_by(title, TitleBy::User);
            match session.write_failure() {
                Some(f) => Err(f.summary()),
                None => Ok(()),
            }
        })
        .await
        .map_err(|e| e.to_string())?
    }

    async fn open(&self, chat: &str) -> Result<(), String> {
        self.open_in(None, chat).await
    }

    async fn open_in(&self, project: Option<&str>, chat: &str) -> Result<(), String> {
        // No window: the phone's own last chat, for a send with none named
        // — and its project with it, so the two never disagree.
        let (project, path) = self.chat_in(project, chat)?;
        let id = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| chat.to_string());
        let id = Session::load(&path).map(|s| s.id).unwrap_or(id);
        *lock(&self.active_chat) = Some(id);
        *lock(&self.active_project) = project.map(|p| p.id);
        Ok(())
    }

    async fn approve(&self, req: ApproveRequest) -> Result<(), String> {
        if !self.ask.has(&req.id) {
            return Err("nothing is waiting for that answer".into());
        }
        let answer = match req.decision.as_str() {
            "allow" => Answer::Allow {
                updated_input: req.answer,
                plan_then: req.then.as_deref().and_then(PlanThen::parse),
                grant: None,
            },
            "always" => Answer::AllowForChat {
                updated_input: req.answer,
            },
            "deny" => Answer::Deny {
                reason: req
                    .reason
                    .filter(|r| !r.trim().is_empty())
                    .unwrap_or_else(|| "the user declined this call".into()),
            },
            // "Not now — carry on" (item 743).
            "later" => Answer::Later,
            other => return Err(format!("unknown decision: {other}")),
        };
        lock(&self.pending).remove(&req.id);
        self.ask.answer(&req.id, answer);
        Ok(())
    }

    async fn cancel(&self, chat: Option<&str>) -> Result<(), String> {
        if let Some(t) = lock(&self.turn).as_ref()
            && chat.is_none_or(|c| t.chat.starts_with(c))
        {
            t.cancel.cancel();
        }
        Ok(())
    }

    fn events(&self) -> broadcast::Receiver<Event> {
        self.tx.subscribe()
    }

    fn asset(&self, path: &str) -> Option<Asset> {
        let root = self.cfg.assets.as_ref()?;
        let rel = Path::new(path.trim_start_matches('/'));
        if rel
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return None;
        }
        let bytes = std::fs::read(root.join(rel)).ok()?;
        let mime = match rel.extension().and_then(|e| e.to_str()) {
            Some("html") => "text/html",
            Some("js" | "mjs") => "text/javascript",
            Some("css") => "text/css",
            Some("svg") => "image/svg+xml",
            Some("png") => "image/png",
            Some("json" | "webmanifest") => "application/json",
            Some("woff2") => "font/woff2",
            Some("ico") => "image/x-icon",
            _ => "application/octet-stream",
        };
        Some(Asset {
            bytes,
            mime: mime.into(),
        })
    }

    async fn act(&self, chat: &str, action: ChatAction) -> Result<ActReply, String> {
        match &action {
            ChatAction::Undelete => return self.undelete(chat),
            ChatAction::ResumeLimit => return self.resume_limit(chat).await,
            ChatAction::Budget { decision, text } => {
                return self.budget(chat, decision, text.clone()).await;
            }
            ChatAction::Compact
            | ChatAction::Uncompact
            | ChatAction::AutoCompactNever { .. }
            | ChatAction::BusySwap { .. }
            | ChatAction::Checkpoint { .. }
            | ChatAction::DismissAsk { .. }
            | ChatAction::ReopenAsk => return Err(not_yet(&action)),
            _ => {}
        }
        let (project, path, session) = self.load(chat).await?;
        self.refuse_mirrored(&path)?;
        // A delete names the whole chat, never a prefix that happens to
        // match one.
        if matches!(action, ChatAction::Delete) && session.id != chat {
            return Err(format!("name the whole chat id to delete it, not `{chat}`"));
        }
        let _held = self.hold(&session.id).map_err(|e| {
            if matches!(action, ChatAction::Delete) && e == RUNNING_HERE {
                "that chat is running a turn — delete it when the turn ends".to_string()
            } else {
                e
            }
        })?;
        self.act_on(project, path, session, action)
    }

    async fn context(&self, chat: &str) -> Result<ContextReply, String> {
        let (project, _, session) = self.load(chat).await?;
        Ok(self.context_of(project.as_ref(), &session))
    }

    /// Refused, as the Mac refuses it on the Claude Code engine — the only
    /// engine `serve` runs.
    async fn edit_context(
        &self,
        chat: &str,
        _targets: Vec<usize>,
        _remove: bool,
    ) -> Result<WireView, String> {
        self.locate(chat)?;
        Err(context_ops::not_on_claude_code("edit the context"))
    }

    async fn layers(&self, chat: &str, change: LayerChange) -> Result<ContextReply, String> {
        let (project, path, mut session) = self.load(chat).await?;
        self.refuse_mirrored(&path)?;
        let _held = self.hold(&session.id)?;
        match change {
            LayerChange::Off { off } => context_ops::set_layers_off(&mut session, off),
            LayerChange::Text { kind, text } => {
                context_ops::set_layer_text(&mut session, kind, text)?
            }
            LayerChange::Choice { .. } => {
                return Err(
                    "the away server builds each turn's prompt fresh from the chat, \
                     so there is no held version to choose"
                        .into(),
                );
            }
        }
        if let Some(f) = session.write_failure() {
            return Err(f.summary());
        }
        Ok(self.context_of(project.as_ref(), &session))
    }

    async fn rail(&self) -> Result<Rail, String> {
        let saved = rail_store::load(&serve_reads::home()?)?;
        Ok(saved.to_rail(self.cfg.model.as_deref(), self.busy()))
    }

    async fn set_rail(&self, patch: RailPatch) -> Result<Rail, String> {
        let saved = rail_store::apply(&serve_reads::home()?, &patch)?;
        Ok(saved.to_rail(self.cfg.model.as_deref(), self.busy()))
    }

    /// Item 1044: the chat's aside threads in the phone's row shape — the
    /// Mac's as it last sent them (`aside_store`, mirrored beside the
    /// chat's log) with the exchanges asked on this server folded in
    /// (phase 2, `aside_store::rows_with_away`); none when there are none.
    async fn asides(&self, chat: &str) -> Result<Vec<serde_json::Value>, String> {
        let (project, path) = self.locate(chat)?;
        let id = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mac = self.mac_asides(project.as_ref(), &id, &path);
        let persist = store::mode_of_log(&path) == Some(ChatMode::Normal);
        let away = self.aside_doc(&id, persist);
        let live: HashMap<String, u64> = lock(&self.asides.live)
            .iter()
            .map(|(seq, a)| (a.turn.clone(), *seq))
            .collect();
        let mut rows = crate::aside_store::rows_with_away(mac.as_ref(), &away, &live);
        // Item 1265: the thread the phone's next question continues (the
        // composer's), and the main-chat replies it could add — the
        // sheet's "add main chat updates" tick shows only when there are.
        let view = crate::aside_store::open_view(mac.as_ref(), &away);
        // Item 1317: an open thread's last exchange the usage limit stopped
        // carries its card, as the Mac's rows do (a phone reload keeps it).
        {
            let waits = lock(&self.aside_resumes);
            crate::aside_store::attach_limit_cards(&mut rows, mac.as_ref(), &view, &id, |k| {
                waits
                    .get(&(id.clone(), k.to_string()))
                    .filter(|w| w.resume.why == "limit")
                    .and_then(|w| w.resume.phone_limit())
            });
        }
        if let Some(next) = crate::aside_store::composer_thread(&view) {
            let sync = next
                .away_key
                .as_deref()
                .and_then(|k| away.threads.iter().find(|t| t.key == k))
                .and_then(|t| t.cli.clone())
                .filter(|c| c.session.is_some())
                .or_else(|| next.mac_cli.clone())
                .and_then(|c| c.sync);
            let load = path.clone();
            let loaded = tokio::task::spawn_blocking(move || Session::load(load)).await;
            if let (Some(sync), Ok(Ok(session))) = (sync, loaded) {
                let turns = crate::aside_store::main_turns(&session);
                let sync = sync.min(turns.len() as u64);
                let (count, tokens) = crate::aside_store::updates_block(&turns, sync)
                    .map(|(b, n)| (n, crate::aside_store::rough_tokens(&b)))
                    .unwrap_or((0, 0));
                mark_next_thread(&mut rows, next.number, count, tokens);
            }
        }
        Ok(rows)
    }

    /// Item 1315: the change strip with the Mac closed — the Mac's
    /// pending changes as it last sent them, with what was dropped, told
    /// and continued here ([`crate::sync::pending`]). The rows are the chat
    /// the phone's next send reaches (a copy this server continues it in).
    /// An aside's next question carries none here: no rows (they wait for
    /// the thread on the Mac).
    async fn pending_changes(
        &self,
        chat: &str,
        req: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let (project, id) = self.pending_target(req["project"].as_str(), chat).await?;
        let (store, events) = self.pending_inputs();
        let view = crate::sync::pending::View {
            store: &store,
            events: &events,
        };
        let heard = view.heard(&id, &|c: &str| self.pending_parent(c));
        let pending = view.pending(
            &heard,
            project.as_ref().map(|p| p.id.as_str()),
            crate::sync::pending::now_ms(),
        );
        let rows = if req["aside"] == "next" {
            Vec::new()
        } else {
            pending.rows(&id)
        };
        Ok(serde_json::json!({ "rows": rows, "sharing": pending.sharing }))
    }

    /// Item 1315: his × here — kept as an event, applied on the Mac when it
    /// next syncs. The recipient must be this chat (or the copy its next
    /// send reaches), never another chat's.
    async fn drop_change(&self, chat: &str, req: serde_json::Value) -> Result<(), String> {
        let (Some(recipient), Some(note), Some(path)) = (
            req["recipient"].as_str(),
            req["note"].as_str(),
            req["path"].as_str(),
        ) else {
            return Err("no change named".into());
        };
        let (project, log) = self.chat_in(None, chat)?;
        let asked = stem_of(&log);
        let reached = stem_of(&self.follow_copies(project.as_ref(), log).await);
        if recipient != reached && recipient != asked {
            return Err("that change is not this chat's".into());
        }
        let change = if req["kind"] == "own" {
            "own"
        } else {
            "shared"
        };
        let event = crate::sync::pending::Event::new(
            crate::sync::pending::Kind::Drop {
                recipient: recipient.to_string(),
                change: change.to_string(),
                note: note.to_string(),
                path: path.to_string(),
            },
            crate::sync::pending::now_ms(),
        );
        crate::sync::pending::append_event(&self.sync.layout().state(), &event)
            .map_err(|e| e.to_string())
    }

    /// Item 1044, phase 2: an aside asked on this server.
    async fn aside(&self, chat: &str, req: AsideRequest) -> Result<AsideStarted, String> {
        self.ask_aside(chat, req).await
    }

    /// Stop exchange `seq` while it answers — or while it waits its turn.
    async fn aside_cancel(&self, chat: &str, seq: u64) -> Result<(), String> {
        match lock(&self.asides.live).get(&seq) {
            // An empty chat names no chat (it would prefix-match every one).
            Some(a)
                if !chat.is_empty() && (a.chat.starts_with(chat) || chat.starts_with(&a.chat)) =>
            {
                a.cancel.cancel();
                Ok(())
            }
            _ => Err("that aside is not answering".into()),
        }
    }

    async fn running(&self) -> Result<Running, String> {
        let chat = lock(&self.turn).as_ref().map(|t| t.chat.clone());
        let waiting = lock(&self.pending).len();
        let busy = chat
            .map(|chat| serve_reads::Busy { chat, waiting })
            .into_iter()
            .collect();
        let mut running = serve_reads::running(self.read_places()?, busy).await?;
        // Item 1044, phase 2: the asides answering here, in the Mac's shape.
        let mut asking: Vec<(u64, serde_json::Value)> = lock(&self.asides.live)
            .iter()
            .map(|(seq, a)| {
                (
                    *seq,
                    serde_json::json!({
                        "chat": a.chat, "thread": a.thread, "seq": seq, "question": a.question,
                    }),
                )
            })
            .collect();
        asking.sort_by_key(|(seq, _)| *seq);
        running.asides = asking.into_iter().map(|(_, v)| v).collect();
        Ok(running)
    }

    async fn usage(&self) -> Result<UsageReply, String> {
        serve_reads::usage().await
    }

    /// Wave O: the cache chip's rates, from every chat's pings here — the
    /// unfiled chats' and each project's `ask/` directory.
    async fn cache_rates(&self, model: &str) -> Result<Option<crate::usage::CacheRates>, String> {
        let mut asks = vec![self.cfg.unfiled_dir.join("ask")];
        asks.extend(
            lock(&self.registry)
                .projects()
                .iter()
                .map(|p| p.session_dir().join("ask")),
        );
        // Item 1351: the Mac's projects this server holds only as stand-ins.
        asks.extend(
            self.sync
                .layout()
                .projects()
                .iter()
                .filter_map(|m| self.mirrored_project(&m.id).ok())
                .map(|p| p.session_dir().join("ask")),
        );
        asks.sort();
        asks.dedup();
        let model = model.to_string();
        tokio::task::spawn_blocking(move || crate::usage::cache_rates_in(&asks, &model))
            .await
            .map_err(|e| format!("reading the cache rates failed: {e}"))
    }

    async fn search(
        &self,
        q: &str,
        scope: SearchScope,
        from: Option<usize>,
    ) -> Result<crate::store::search::SearchResult, String> {
        serve_reads::search(self.read_places()?, q, scope, from).await
    }

    async fn project_new(&self, req: NewProjectRequest) -> Result<ProjectRow, String> {
        let active = lock(&self.active_project).clone();
        let home = serve_reads::home()?;
        if !explicit_home() {
            return serve_reads::project_new(
                &home,
                &mut lock(&self.registry),
                &req,
                active.as_deref(),
            );
        }
        // H1 (item 300): a home named by `NIGHTLOOM_HOME` keeps its new
        // projects inside it, never in his real `~/Documents/Nightloom`.
        let mut registry = lock(&self.registry);
        let folder = projects_folder_in_home(&home, &registry);
        let target = project::NewProjectPath::resolve(&req.name, &folder);
        let made = registry.new_project(
            &req.name,
            project::NewProjectFolder::Resolved(target.path),
            req.instructions.as_deref(),
        )?;
        Ok(ProjectRow {
            active: active.as_deref() == Some(made.id.as_str()),
            home: false,
            id: made.id,
            name: made.name,
        })
    }

    async fn project_open(&self, id: &str) -> Result<ProjectRow, String> {
        if id == NO_PROJECT_ID {
            let mut active = lock(&self.active_project);
            if active.is_some() {
                *lock(&self.active_chat) = None;
            }
            *active = None;
            return Ok(ProjectRow {
                active: true,
                home: false,
                id: NO_PROJECT_ID.into(),
                name: NO_PROJECT_NAME.into(),
            });
        }
        let mut registry = lock(&self.registry);
        let mut active = lock(&self.active_project);
        let mut chat = lock(&self.active_chat);
        serve_reads::project_open(&mut registry, &mut active, &mut chat, id)
    }

    async fn project_rename(&self, id: &str, name: &str) -> Result<ProjectRow, String> {
        let active = lock(&self.active_project).clone();
        serve_reads::project_rename(&mut lock(&self.registry), active.as_deref(), id, name)
    }

    async fn project_forget(&self, id: &str) -> Result<(), String> {
        let mut registry = lock(&self.registry);
        let mut active = lock(&self.active_project);
        let mut chat = lock(&self.active_chat);
        serve_reads::project_forget(&mut registry, &mut active, &mut chat, id)
    }

    async fn notes_list(
        &self,
        project: Option<&str>,
        scope: &str,
    ) -> Result<Vec<crate::project::Note>, String> {
        serve_reads::notes_list(&self.note_places(project)?, scope)
    }

    async fn note_read(
        &self,
        project: Option<&str>,
        scope: &str,
        name: &str,
    ) -> Result<String, String> {
        serve_reads::note_read(&self.note_places(project)?, scope, name)
    }

    async fn note_write(
        &self,
        project: Option<&str>,
        scope: &str,
        name: &str,
        text: &str,
    ) -> Result<(), String> {
        serve_reads::note_write(&self.note_places(project)?, scope, name, text)
    }

    async fn note_delete(
        &self,
        project: Option<&str>,
        scope: &str,
        name: &str,
    ) -> Result<(), String> {
        serve_reads::note_delete(&self.note_places(project)?, scope, name)
    }

    fn sync(&self) -> Option<Arc<crate::sync::SyncServer>> {
        Some(self.sync.clone())
    }

    /// The engine over `<home>/voice/`, looked for again while it is
    /// absent so running the setup script needs no restart. Finding it
    /// starts no program — the socket's `hello` does.
    fn voice(&self) -> Option<Arc<crate::voice::Engine>> {
        let mut slot = self.voice.lock().unwrap_or_else(|p| p.into_inner());
        if slot.is_none() {
            let engine = crate::voice::Engine::find()?;
            if tokio::runtime::Handle::try_current().is_ok() {
                engine.spawn_idle_reaper(VOICE_IDLE);
            }
            *slot = Some(engine);
        }
        slot.clone()
    }

    fn kind(&self) -> &'static str {
        "serve"
    }

    fn push(&self) -> Option<Arc<crate::push::Push>> {
        Some(self.push.clone())
    }

    async fn ask_dir(&self, project: Option<&str>, chat: &str) -> Result<PathBuf, String> {
        let (_, path) = self.chat_in(project, chat)?;
        crate::approval_rules::ask_dir_of_log(&path)
    }

    fn jobs(&self) -> Option<Arc<crate::jobs::Jobs>> {
        Some(self.jobs.clone())
    }

    /// Item 781: a stand-in copy of a Mac job is claimed by the server
    /// itself (after its grace, the Mac silent); the Mac runner asks the
    /// away server for a job it has a copy of; anything else runs.
    async fn job_claim(
        &self,
        job: &crate::jobs::Job,
        due: chrono::DateTime<chrono::Utc>,
        now: chrono::DateTime<chrono::Utc>,
    ) -> crate::sync::lease::Claim {
        if job.stand_in {
            return crate::sync::lease::away_claim(&self.cfg.home, job, due, now);
        }
        if self.mac_runner {
            // Item 1050: a run started in a dark wake freezes when the Mac
            // sleeps again; wait for a full wake (or the away server).
            if crate::jobs::wake::mac_in_dark_wake() {
                return crate::sync::lease::Claim::Wait;
            }
            let projects = lock(&self.registry).projects();
            if let Some(away) = crate::sync::lease::MacAway::load(&self.cfg.home, &projects) {
                return away.claim(job, due, now).await;
            }
        }
        crate::sync::lease::Claim::Granted
    }

    /// Item 781: the server takes the Mac's latest list of away jobs.
    async fn before_tick(&self, jobs: &crate::jobs::Jobs) {
        if self.mac_runner {
            return;
        }
        if let Some(list) = crate::sync::lease::read_mac_jobs(&self.cfg.home) {
            jobs.take_mac_jobs(list);
        }
    }

    /// The job's chat (item 746): its log, made as a Claude Code chat in
    /// the job's project when it has none, and the Chat policy on it while
    /// the job is read-only — each turn here reads the kind back from the
    /// log (`apply_kind_policy`), so the run that follows is held to it.
    ///
    /// Item 746's review: the kind is read back from the file before the
    /// run (`jobs::hold_kind_on_disk`), and a chat the Mac owns — a mirrored
    /// copy, or this server's own once the Mac took it down (0444, acked) —
    /// is never written: the send would fork it from the unchanged file,
    /// so a job whose approval was taken back would run with the writers.
    /// The job goes on in a new chat of its own instead.
    async fn job_prepare(&self, prep: crate::jobs::Prep) -> Result<String, String> {
        // Item 1177: the closed-app runner and Away run Claude only; a
        // ChatGPT or Gemini job waits for the Mac's window, saying so.
        if let Some(engine) = &prep.engine {
            return Err(crate::jobs::engine_elsewhere(engine));
        }
        let project = self.project(prep.project.as_deref())?;
        // 804's review: Home's scan reads the accounts of the last
        // connector check — checked again here when old or missing (no
        // model request; a failure keeps the last good list).
        if prep.connectors && prep.read_only {
            let home = self.cfg.home.clone();
            let bin = PathBuf::from(crate::resolve_binary(&self.cfg.binary));
            let _ = tokio::task::spawn_blocking(move || {
                crate::home::reach::refresh_if_stale(&home, &bin, chrono::Utc::now())
            })
            .await;
        }
        let want = crate::jobs::kind_for(prep.read_only);
        if let Some(chat) = &prep.chat
            && let Ok(path) = self.find_chat(project.as_ref(), chat)
            && !self.sync.layout().needs_fork(&path)
        {
            let _held = self.hold(chat)?;
            let auto = prep.auto_hand_off;
            return tokio::task::spawn_blocking(move || {
                crate::jobs::hold_on_disk(&path, want, auto)
            })
            .await
            .map_err(|e| e.to_string())?;
        }
        let dir = self.log_dir(project.as_ref());
        let mut session =
            Session::start(dir, ChatMode::Normal, ChatKind::Build).map_err(|e| e.to_string())?;
        session.record_title_by(prep.title, TitleBy::User);
        if prep.read_only {
            chat_ops::set_kind(&mut session, ChatKind::Chat, None);
        }
        let path = session.log_path().map(Path::to_path_buf);
        drop(session);
        let path = path.ok_or_else(|| crate::jobs::UNHELD.to_string())?;
        let auto = prep.auto_hand_off;
        tokio::task::spawn_blocking(move || crate::jobs::hold_on_disk(&path, want, auto))
            .await
            .map_err(|e| e.to_string())?
    }

    async fn limit_pause(&self) -> Option<crate::remote::api::LimitPause> {
        let p = lock(&self.pause).clone()?;
        let resume_at = lock(&self.resume)
            .as_ref()
            .filter(|s| s.seq == p.seq)
            .map(|s| s.at);
        Some(crate::remote::api::LimitPause {
            chat: Some(p.chat),
            resets_at: p.hit.resets_at,
            window: p.hit.window,
            text: p.hit.text,
            agents: p
                .hit
                .agents
                .iter()
                .filter_map(|a| serde_json::to_value(a).ok())
                .collect(),
            subagents: p.hit.subagents,
            resume_at,
            paused_at: Some(p.at),
            // The away server's Continue sends the pause's own resume message, which the phone works out itself.
            sends: None,
            moved_from: None,
        })
    }

    async fn nightshift_roots(&self) -> Vec<crate::remote::NightshiftProject> {
        let Some(dir) = self.cfg.nightshift_root.clone() else {
            return Vec::new();
        };
        tokio::task::spawn_blocking(move || {
            crate::nightshift::detect(&dir)
                .map(|root| {
                    let name = if root.config.name.trim().is_empty() {
                        dir.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "Nightshift".into())
                    } else {
                        root.config.name.clone()
                    };
                    crate::remote::NightshiftProject {
                        id: "away".into(),
                        name,
                        root,
                    }
                })
                .into_iter()
                .collect()
        })
        .await
        .unwrap_or_default()
    }

    fn features(&self) -> Vec<String> {
        [
            feature::ACT,
            feature::CONTEXT,
            feature::LAYERS,
            feature::SEND_PROJECT,
            feature::IMAGES,
            feature::DOCUMENTS,
            feature::COUNCIL,
            feature::SPOKEN,
            feature::RAIL,
            feature::RUNNING,
            feature::USAGE,
            feature::SEARCH,
            feature::PROJECTS,
            feature::NOTES,
            feature::NOTES_PROJECT,
            // Item 1044, phase 2: ask, stop and list asides.
            feature::ASIDE,
            // Wave 5 (wave 3 B1): not compact, checkpoint, dream or
            // capture; `nightshift` the listener names itself.
            feature::BUDGET,
            feature::RESUME_LIMIT,
            // Item 743: the rules sheet, and "Not now — carry on".
            feature::RULES,
            feature::LATER,
            // Wave O: the cache chip's price.
            feature::CACHE_RATES,
        ]
        .into_iter()
        // Item 805: feedback only where it can be filed — this server's
        // own Nightshift checkout; without one the phone says "on the Mac".
        .chain(
            self.cfg
                .nightshift_root
                .is_some()
                .then_some([feature::FEEDBACK, feature::FEEDBACK_IMAGES])
                .into_iter()
                .flatten(),
        )
        .map(String::from)
        .collect()
    }
}

/// Item 1315's tests (the change strip on Away).
#[cfg(all(test, unix))]
#[path = "serve_pending_tests.rs"]
mod pending_tests;

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use crate::remote::Server;
    use std::time::{Duration, Instant};

    /// A stand-in `claude`, driven by `<dir>/mode`: `reply` answers in
    /// words; `defer` pauses on a `Write` the way 2.1.263 does under the
    /// Ask position (`tool_deferred`), and the resume that follows carries
    /// the call's result and a reply; `park` waits until interrupted and
    /// then ends the turn the way the CLI does on SIGINT; `badflag` refuses
    /// to start, as an older CLI does on a flag it lacks (item 1169).
    pub(crate) fn stand_in(dir: &Path) -> String {
        let d = dir.display();
        let body = format!(
            r##"#!/bin/sh
D="{d}"
printf '%s\n' "$@" > "$D/last-args"
echo run >> "$D/runs"
say() {{ printf '%s\n' "{{\"type\":\"stream_event\",\"event\":{{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"text_delta\",\"text\":\"$1\"}}}},\"parent_tool_use_id\":null,\"session_id\":\"s-1\"}}"; printf '%s\n' "{{\"type\":\"assistant\",\"message\":{{\"role\":\"assistant\",\"content\":[{{\"type\":\"text\",\"text\":\"$1\"}}]}},\"parent_tool_use_id\":null}}"; }}
done_() {{ printf '%s\n' "{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"num_turns\":1,\"result\":\"$1\",\"session_id\":\"s-1\",\"stop_reason\":\"end_turn\",\"usage\":{{\"input_tokens\":3,\"output_tokens\":2}}}}"; }}
if [ "$(cat "$D/mode")" = badflag ]; then
  echo "error: unknown option '--replay-user-messages'" >&2
  exit 1
fi
printf '%s\n' '{{"type":"system","subtype":"init","cwd":"x","tools":["Write"],"mcp_servers":[],"model":"claude-haiku-4-5","permissionMode":"default","session_id":"s-1"}}'
if [ -f "$D/deferred" ]; then
  rm "$D/deferred"
  printf '%s\n' '{{"type":"user","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_w","content":"File created","is_error":false}}]}},"parent_tool_use_id":null}}'
  say "wrote it"
  done_ "wrote it"
  exit 0
fi
case "$(cat "$D/mode")" in
reply)
  say "hi from the stand-in"
  done_ "hi from the stand-in"
  ;;
later)
  say "<continue-later>run 4 next</continue-later>"
  done_ "<continue-later>run 4 next</continue-later>"
  ;;
cut)
  say "half an answer"
  ;;
limit)
  R="$(cat "$D/resets")"
  printf '%s\n' "{{\"type\":\"assistant\",\"message\":{{\"id\":\"9cd2b807\",\"model\":\"<synthetic>\",\"role\":\"assistant\",\"stop_reason\":\"stop_sequence\",\"content\":[{{\"type\":\"text\",\"text\":\"You've hit your session limit · resets 11:50pm (America/Los_Angeles)\"}}],\"usage\":{{\"input_tokens\":0,\"output_tokens\":0}}}},\"parent_tool_use_id\":null,\"error\":\"rate_limit\",\"isApiErrorMessage\":true,\"apiErrorStatus\":429,\"quotaLimits\":{{\"status\":\"rejected\",\"resetsAt\":$R,\"rateLimitType\":\"five_hour\",\"overageStatus\":\"rejected\",\"isUsingOverage\":false}},\"session_id\":\"s-1\"}}"
  printf '%s\n' '{{"type":"result","subtype":"success","is_error":true,"num_turns":1,"result":"You have hit your session limit","session_id":"s-1","stop_reason":"stop_sequence","usage":{{"input_tokens":0,"output_tokens":0}}}}'
  ;;
defer)
  printf '%s\n' '{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"toolu_w","name":"Write","input":{{"file_path":"/tmp/serve-test.txt","content":"hello"}}}}]}},"parent_tool_use_id":null}}'
  touch "$D/deferred"
  printf '%s\n' '{{"type":"result","subtype":"success","stop_reason":"tool_deferred","terminal_reason":"tool_deferred","is_error":false,"num_turns":1,"result":"","permission_denials":[],"session_id":"s-1","deferred_tool_use":{{"id":"toolu_w","name":"Write","input":{{"file_path":"/tmp/serve-test.txt","content":"hello"}}}}}}'
  ;;
park)
  trap 'kill $child 2>/dev/null
printf "%s\n" "{{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,\"terminal_reason\":\"aborted_tools\",\"num_turns\":1,\"session_id\":\"s-1\",\"stop_reason\":null,\"usage\":{{\"input_tokens\":0,\"output_tokens\":0}}}}"
exit 0' INT
  sleep 30 >/dev/null 2>&1 & child=$!
  wait
  ;;
esac
"##
        );
        let path = dir.join("claude-stand-in");
        std::fs::write(&path, body).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn client() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    async fn get(c: &reqwest::Client, url: String, token: &str) -> serde_json::Value {
        let r = c.get(url).bearer_auth(token).send().await.unwrap();
        assert_eq!(r.status(), 200);
        r.json().await.unwrap()
    }

    async fn post(
        c: &reqwest::Client,
        url: String,
        token: &str,
        body: serde_json::Value,
    ) -> (u16, String) {
        let r = c
            .post(url)
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap_or_default())
    }

    /// Poll `/api/state` until `ok` holds, or fail after `limit`.
    async fn until(
        c: &reqwest::Client,
        base: &str,
        token: &str,
        limit: Duration,
        ok: impl Fn(&serde_json::Value) -> bool,
    ) -> serde_json::Value {
        let start = Instant::now();
        loop {
            let s = get(c, format!("{base}/api/state"), token).await;
            if ok(&s) {
                return s;
            }
            assert!(start.elapsed() < limit, "timed out; last state {s}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    fn texts(events: &serde_json::Value) -> String {
        events.to_string()
    }

    /// The whole step-1 path over HTTP, headless: the chat list from the
    /// logs, a turn run by the stand-in and streamed, its reply on the log
    /// with the CLI session recorded for the next turn to resume, Stop,
    /// and an Ask-position approval answered from the phone.
    #[tokio::test]
    async fn serve_lists_runs_streams_stops_and_round_trips_an_approval() {
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        let mut seeded = Session::start(&unfiled, ChatMode::Normal, ChatKind::Build).unwrap();
        seeded.record_title_by("seeded chat", TitleBy::User);
        let chat = seeded.id.clone();
        drop(seeded);

        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            // Any path: the stand-in never runs the hook; what matters is
            // that the Ask position is on, as it is under `serve`.
            hook_exe: Some(PathBuf::from("/usr/bin/true")),
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: root.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let token = "t0k3n".to_string();
        let server = Server::start_for_test(
            "127.0.0.1:0".parse().unwrap(),
            token.clone(),
            host.clone() as Arc<dyn Host>,
        )
        .await
        .unwrap();
        let base = format!("http://{}", server.addr());
        let c = client();

        // The chat list, read from the log on disk.
        let chats = get(&c, format!("{base}/api/chats"), &token).await;
        assert!(texts(&chats).contains(&chat), "{chats}");
        let state = get(&c, format!("{base}/api/state"), &token).await;
        assert_eq!(state["engine"], "claude-code");
        assert_eq!(state["busy"], false);

        // The stream, open before the turn.
        let mut sse = c
            .get(format!("{base}/api/events"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        let mut got = String::new();
        while !got.contains("event: hello") {
            let chunk = sse.chunk().await.unwrap().expect("stream open");
            got.push_str(&String::from_utf8_lossy(&chunk));
        }

        // 1. A turn: handed on at once, streamed, recorded.
        std::fs::write(root.join("mode"), "reply").unwrap();
        let (code, body) = post(
            &c,
            format!("{base}/api/chats/{chat}/send"),
            &token,
            serde_json::json!({ "text": "hello" }),
        )
        .await;
        assert_eq!(code, 202, "{body}");
        assert!(body.contains("sent"), "{body}");
        while !got.contains("hi from the stand-in") {
            let chunk = tokio::time::timeout(Duration::from_secs(10), sse.chunk())
                .await
                .unwrap_or_else(|_| panic!("an event within 10 s; so far: {got}"))
                .unwrap()
                .expect("stream open");
            got.push_str(&String::from_utf8_lossy(&chunk));
        }
        assert!(got.contains("event: turn-event"), "{got}");
        assert!(got.contains(&format!("\"chat\":\"{chat}\"")), "{got}");
        until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["busy"] == false
        })
        .await;
        let log = get(&c, format!("{base}/api/chats/{chat}/transcript"), &token).await;
        let log_text = texts(&log);
        assert!(log_text.contains("hello"), "{log_text}");
        assert!(log_text.contains("hi from the stand-in"), "{log_text}");
        // The CLI session is on the log: the desktop's next turn (and
        // this host's) resumes it.
        let path = store::find_by_prefix(&unfiled, &chat).unwrap();
        let session = Session::load(&path).unwrap();
        assert_eq!(session.agent_session(), Some((AGENT, "s-1")));
        let spec = host.spec_for(None, &session);
        assert_eq!(spec.resume.as_deref(), Some("s-1"));
        assert_eq!(spec.workspace, workspace);

        // 2. Stop: a parked turn ends on the phone's Stop.
        std::fs::write(root.join("mode"), "park").unwrap();
        let (code, body) = post(
            &c,
            format!("{base}/api/chats/{chat}/send"),
            &token,
            serde_json::json!({ "text": "wait for it" }),
        )
        .await;
        assert_eq!(code, 202, "{body}");
        until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["busy"] == true
        })
        .await;
        // A second send while it runs is refused, not lost silently.
        let (code, _) = post(
            &c,
            format!("{base}/api/chats/{chat}/send"),
            &token,
            serde_json::json!({ "text": "too soon" }),
        )
        .await;
        assert_eq!(code, 409);
        // The stand-in must be running before the interrupt can reach it.
        let start = Instant::now();
        while !root.join("last-args").exists() || start.elapsed() < Duration::from_millis(300) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let stopped_at = Instant::now();
        let (code, _) = post(
            &c,
            format!("{base}/api/chats/{chat}/cancel"),
            &token,
            serde_json::json!({}),
        )
        .await;
        assert_eq!(code, 200);
        until(&c, &base, &token, Duration::from_secs(15), |s| {
            s["busy"] == false
        })
        .await;
        assert!(
            stopped_at.elapsed() < Duration::from_secs(15),
            "Stop ended the turn"
        );

        // 3. An approval: the card reaches the phone, the phone allows,
        // the resume runs the call and the reply lands.
        std::fs::write(root.join("mode"), "defer").unwrap();
        let (code, body) = post(
            &c,
            format!("{base}/api/chats/{chat}/send"),
            &token,
            serde_json::json!({ "text": "write the file" }),
        )
        .await;
        assert_eq!(code, 202, "{body}");
        let asked = until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["pending"].as_array().is_some_and(|p| !p.is_empty())
        })
        .await;
        let card = &asked["pending"][0];
        assert_eq!(card["id"], "toolu_w");
        assert_eq!(card["name"], "Write");
        assert_eq!(card["chat"], chat.as_str());
        let (code, body) = post(
            &c,
            format!("{base}/api/approve"),
            &token,
            serde_json::json!({ "id": "toolu_w", "name": "Write", "decision": "allow" }),
        )
        .await;
        assert_eq!(code, 200, "{body}");
        let after = until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["busy"] == false
        })
        .await;
        assert!(after["pending"].as_array().unwrap().is_empty());
        let log = texts(&get(&c, format!("{base}/api/chats/{chat}/transcript"), &token).await);
        assert!(log.contains("File created"), "{log}");
        assert!(log.contains("wrote it"), "{log}");
        // The answer went where the CLI's hook reads it.
        let stem = path.file_stem().unwrap();
        assert!(unfiled.join("ask").join(stem).is_dir());
        // The resume continued the session that deferred.
        let args = std::fs::read_to_string(root.join("last-args")).unwrap();
        assert!(args.contains("--resume\ns-1"), "{args}");

        // 4. A new chat from the phone: a log is made and the turn runs.
        std::fs::write(root.join("mode"), "reply").unwrap();
        let (code, body) = post(
            &c,
            format!("{base}/api/new"),
            &token,
            serde_json::json!({ "text": "a fresh one" }),
        )
        .await;
        assert_eq!(code, 202, "{body}");
        until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["busy"] == false && s["active_chat"] != chat.as_str()
        })
        .await;
        let chats = texts(&get(&c, format!("{base}/api/chats"), &token).await);
        assert!(chats.contains("a fresh one"), "{chats}");

        server.stop().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A log's events as JSON with what differs between two writes of the
    /// same edit taken out: every `at`, and a new chat's own id.
    fn shape(events: &[SessionEvent]) -> Vec<serde_json::Value> {
        events
            .iter()
            .map(|e| {
                let mut v = serde_json::to_value(e).unwrap();
                if let Some(o) = v.as_object_mut() {
                    o.remove("at");
                    if o.get("event").and_then(|x| x.as_str()) == Some("session_created") {
                        o.remove("id");
                    }
                }
                v
            })
            .collect()
    }

    /// A copy of the log at `path` in a scratch folder of its own, loaded:
    /// what the Mac's command would act on.
    fn mirror(path: &Path, scratch: &Path) -> Session {
        let dir = scratch.join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join(path.file_name().unwrap());
        std::fs::copy(path, &copy).unwrap();
        Session::load(&copy).unwrap()
    }

    fn on_disk(unfiled: &Path, chat: &str) -> Vec<SessionEvent> {
        let path = store::find_by_prefix(unfiled, chat).unwrap();
        Session::load(&path).unwrap().events().to_vec()
    }

    /// Backlog 364: a phone action names its turn by the send time of the
    /// message that opened the exchange too, so a stale index from the
    /// phone's list removes, restores and forks the turn meant — or is
    /// refused with the log as it was.
    #[tokio::test]
    async fn serve_aims_a_phone_action_by_its_send_time() {
        use nightloom_core::{ContentBlock, Usage};
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let root =
            std::env::temp_dir().join(format!("nightloom-serve-aim-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        let text = |s: &str| ContentBlock::Text { text: s.into() };
        let mut seeded = Session::start(&unfiled, ChatMode::Normal, ChatKind::Build).unwrap();
        seeded.record_user("first"); // 1
        seeded.record_assistant("m", vec![text("a1")], None, Usage::default()); // 2
        std::thread::sleep(Duration::from_millis(2));
        seeded.record_user("second"); // 3
        seeded.record_assistant("m", vec![text("b1")], None, Usage::default()); // 4
        let chat = seeded.id.clone();
        let SessionEvent::UserMessage { at: second, .. } = seeded.events()[3].clone() else {
            panic!("event 3 is his second message")
        };
        drop(seeded);
        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: root.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let token = "t0k3n".to_string();
        let server = Server::start_for_test(
            "127.0.0.1:0".parse().unwrap(),
            token.clone(),
            host.clone() as Arc<dyn Host>,
        )
        .await
        .unwrap();
        let base = format!("http://{}", server.addr());
        let c = client();
        let act = format!("{base}/api/chats/{chat}/act");
        let last = || on_disk(&unfiled, &chat).last().cloned().unwrap();

        // The phone's list is two short: its 1 is the log's 3, its 2 the 4.
        let (code, reply) = post(
            &c,
            act.clone(),
            &token,
            serde_json::json!({"op": "remove", "index": 1, "at": second}),
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        assert!(
            matches!(last(), SessionEvent::Elide { targets, .. } if targets == [3]),
            "{:?}",
            last()
        );
        let (code, reply) = post(
            &c,
            act.clone(),
            &token,
            serde_json::json!({"op": "restore", "index": 1, "at": second}),
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        assert!(
            matches!(last(), SessionEvent::Unelide { targets, .. } if targets == [3]),
            "{:?}",
            last()
        );
        let (code, reply) = post(
            &c,
            act.clone(),
            &token,
            serde_json::json!({"op": "remove", "index": 2, "at": second, "nth": 0}),
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        assert!(
            matches!(last(), SessionEvent::Elide { targets, .. } if targets == [4]),
            "{:?}",
            last()
        );
        // No live message was sent then: refused, the log as it was.
        let before = on_disk(&unfiled, &chat).len();
        let never = second + chrono::Duration::days(1);
        let (code, reply) = post(
            &c,
            act.clone(),
            &token,
            serde_json::json!({"op": "restore", "index": 4, "at": never, "nth": 0}),
        )
        .await;
        assert_ne!(code, 200, "{reply}");
        assert_eq!(on_disk(&unfiled, &chat).len(), before);
        // A fork from the stale list cuts before the message meant.
        let (code, reply) = post(
            &c,
            act.clone(),
            &token,
            serde_json::json!({"op": "fork", "upto": 1, "at": second}),
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        let reply: ActReply = serde_json::from_str(&reply).unwrap();
        let users = on_disk(&unfiled, &reply.chat)
            .iter()
            .filter(|e| matches!(e, SessionEvent::UserMessage { .. }))
            .count();
        assert_eq!(
            users, 1,
            "the fork keeps \"first\" and cuts before \"second\""
        );
        server.stop().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Wave 3, A1: every chat action, the Context page and the layers on
    /// the away server, over HTTP with the stand-in `claude`. Each action's
    /// log is checked against the shared function the Mac's command runs
    /// (`chat_ops` / `context_ops`) applied to a copy of the log taken just
    /// before — not a copy of the function.
    #[tokio::test]
    async fn serve_answers_the_chat_actions_context_and_layers_as_the_mac_does() {
        use nightloom_core::{ContentBlock, Usage};
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let root =
            std::env::temp_dir().join(format!("nightloom-serve-ops-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        let scratch = root.join("mac");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        let text = |s: &str| ContentBlock::Text { text: s.into() };
        let mut seeded = Session::start(&unfiled, ChatMode::Normal, ChatKind::Build).unwrap();
        seeded.record_user("first"); // 1
        seeded.record_assistant("m", vec![text("a1"), text("a2")], None, Usage::default()); // 2
        seeded.record_user("second"); // 3
        seeded.record_assistant("m", vec![text("b1")], None, Usage::default()); // 4
        let chat = seeded.id.clone();
        drop(seeded);
        let path = store::find_by_prefix(&unfiled, &chat).unwrap();

        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: root.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let token = "t0k3n".to_string();
        let server = Server::start_for_test(
            "127.0.0.1:0".parse().unwrap(),
            token.clone(),
            host.clone() as Arc<dyn Host>,
        )
        .await
        .unwrap();
        let base = format!("http://{}", server.addr());
        let c = client();
        let act = format!("{base}/api/chats/{chat}/act");
        let ws = || Some(OnCli::at(workspace.clone()));

        // The host and what it serves: exactly the routes answered below.
        let state = get(&c, format!("{base}/api/state"), &token).await;
        assert_eq!(state["host"], "serve");
        assert_eq!(
            state["features"],
            serde_json::json!([
                "act",
                "context",
                "layers",
                "send_project",
                "images",
                "documents",
                "council",
                "spoken",
                "rail",
                "running",
                "usage",
                "search",
                "projects",
                "notes",
                "notes_project",
                "aside",
                "budget",
                "resume_limit",
                "rules",
                "later",
                "cache_rates",
                "push",
                // 746: named by the listener while the host has jobs.
                "jobs"
            ])
        );

        // Wave O: the cache chip's rates — no table row and no ping on this
        // model here, so no figure (`null`), never a guess.
        let rates = get(
            &c,
            format!("{base}/api/cache-rates?model=claude-none-0"),
            &token,
        )
        .await;
        assert_eq!(rates, serde_json::Value::Null);

        // Item 743: the rules routes, over the chat's own folder — an add
        // lists back, a rule that could never fire is a 409 with the reason,
        // and the remove empties the list.
        let rules = format!("{base}/api/rules?chat={chat}");
        let listed = get(&c, rules.clone(), &token).await;
        assert_eq!(listed["chat"], true);
        let (status, body) = post(
            &c,
            rules.clone(),
            &token,
            serde_json::json!({"op": "add", "scope": "chat", "action": "block", "tool": "Bash", "text": "sudo"}),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let added: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(added["rules"][0]["action"], "block");
        assert_eq!(added["rules"][0]["scope"], "chat");
        let id = added["rules"][0]["id"].as_str().unwrap().to_string();
        let (status, body) = post(
            &c,
            rules.clone(),
            &token,
            serde_json::json!({"op": "add", "scope": "chat", "action": "allow", "tool": "Read"}),
        )
        .await;
        assert_eq!(status, 409);
        assert!(
            body.contains("not a tool Nightloom is asked about"),
            "{body}"
        );
        let (status, body) = post(
            &c,
            rules.clone(),
            &token,
            serde_json::json!({"op": "remove", "id": id}),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let left = get(&c, rules, &token).await;
        assert!(
            left["rules"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["scope"] != "chat"),
            "{left}"
        );

        // Item 783: a rule for every chat, added through the away server's
        // API, is on the Mac after the Mac's sync pass — in its list, and
        // binding there (the hook, handed the Mac's home, refuses the call).
        let (status, body) = post(
            &c,
            format!("{base}/api/rules"),
            &token,
            serde_json::json!({"op": "add", "scope": "all", "action": "block", "tool": "Bash", "text": "terraform destroy"}),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let mac_home = root.join("mac-home");
        std::fs::create_dir_all(&mac_home).unwrap();
        let mac_chat = mac_home.join("sessions/ask/chat-on-the-mac");
        let call = serde_json::json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": {"command": "terraform destroy -auto-approve"},
            "tool_use_id": "toolu_783",
            "permission_mode": "default",
        })
        .to_string();
        // Before the sync the Mac knows nothing of it: the call would ask.
        let before = crate::agent::ask::decide_under(&mac_chat, Some(&mac_home), &call, false);
        assert_eq!(before.decision(), "defer");
        // A rule of the Mac's own goes the other way in the same pass.
        crate::approval_rules::edit(
            &crate::approval_rules::Places {
                all: Some(mac_home.clone()),
                chat: None,
            },
            crate::approval_rules::Edit::Add {
                scope: "all".into(),
                action: "ask".into(),
                tool: "WebFetch".into(),
                text: "pastebin".into(),
            },
        )
        .unwrap();
        let sync_client = crate::sync::Client::new(&base, &token).unwrap();
        let synced = crate::approval_rules::shared::sync(&sync_client, &mac_home)
            .await
            .unwrap();
        assert_eq!(synced.rules, 2);
        let on_mac = crate::approval_rules::list(&crate::approval_rules::Places {
            all: Some(mac_home.clone()),
            chat: Some(mac_chat.clone()),
        });
        assert!(
            on_mac.rules.iter().any(|r| r.scope == "all"
                && r.action == crate::approval_rules::Action::Block
                && r.tool == "Bash"
                && r.text == "terraform destroy"),
            "{:?}",
            on_mac.rules
        );
        let after = crate::agent::ask::decide_under(&mac_chat, Some(&mac_home), &call, false);
        assert_eq!(after.decision(), "deny");
        assert!(
            after
                .reason()
                .unwrap()
                .contains("A rule the user set blocks")
        );
        // And the Mac's rule is on the away server, by the same ids.
        let away = get(&c, format!("{base}/api/rules"), &token).await;
        let ids = |v: &serde_json::Value| {
            let mut ids: Vec<String> = v
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["id"].as_str().unwrap().to_string())
                .collect();
            ids.sort();
            ids
        };
        let mac_ids = {
            let mut v: Vec<String> = on_mac.rules.iter().map(|r| r.id.clone()).collect();
            v.sort();
            v
        };
        assert_eq!(ids(&away["rules"]), mac_ids, "{away}");
        // Left as it was found for the rest of this test.
        for id in mac_ids {
            let (status, body) = post(
                &c,
                format!("{base}/api/rules"),
                &token,
                serde_json::json!({"op": "remove", "id": id}),
            )
            .await;
            assert_eq!(status, 200, "{body}");
        }

        // Each in-place action: the log equals the shared function's.
        type Op = Box<dyn Fn(&mut Session)>;
        let w = workspace.clone();
        let cli = move || Some(OnCli::at(w.clone()));
        let cases: Vec<(serde_json::Value, Op)> = vec![
            (
                serde_json::json!({"op": "edit", "index": 1, "text": "first, better", "mode": "save"}),
                Box::new({
                    let cli = cli.clone();
                    move |s| {
                        chat_ops::edit_saved(s, cli(), 1, "first, better".into(), None, None)
                            .unwrap()
                    }
                }),
            ),
            (
                serde_json::json!({"op": "edit", "index": 2, "text": "a2 better", "mode": "save", "block": 1}),
                Box::new({
                    let cli = cli.clone();
                    move |s| {
                        chat_ops::edit_saved(s, cli(), 2, "a2 better".into(), Some(1), None)
                            .unwrap()
                    }
                }),
            ),
            (
                serde_json::json!({"op": "remove", "index": 3}),
                Box::new({
                    let cli = cli.clone();
                    move |s| chat_ops::remove_message(s, cli(), 3).unwrap()
                }),
            ),
            (
                serde_json::json!({"op": "restore", "index": 3}),
                Box::new({
                    let cli = cli.clone();
                    move |s| chat_ops::restore_message(s, cli(), 3).unwrap()
                }),
            ),
            (
                serde_json::json!({"op": "remove_block", "index": 2, "block": 0}),
                Box::new({
                    let cli = cli.clone();
                    move |s| chat_ops::remove_block(s, cli(), 2, 0).unwrap()
                }),
            ),
            (
                serde_json::json!({"op": "restore_block", "index": 2, "block": 0}),
                Box::new({
                    let cli = cli.clone();
                    move |s| chat_ops::restore_block(s, cli(), 2, 0).unwrap()
                }),
            ),
            (
                serde_json::json!({"op": "rewind", "to": 3}),
                Box::new({
                    let cli = cli.clone();
                    move |s| {
                        chat_ops::rewind(s, cli(), 3).unwrap();
                    }
                }),
            ),
            (
                serde_json::json!({"op": "kind", "kind": "chat"}),
                Box::new(|s| chat_ops::set_kind(s, ChatKind::Chat, None)),
            ),
            (
                serde_json::json!({"op": "kind", "kind": "build"}),
                Box::new(|s| chat_ops::set_kind(s, ChatKind::Build, None)),
            ),
        ];
        for (body, mac) in cases {
            let mut expected = mirror(&path, &scratch);
            mac(&mut expected);
            let (code, reply) = post(&c, act.clone(), &token, body.clone()).await;
            assert_eq!(code, 200, "{body}: {reply}");
            let reply: ActReply = serde_json::from_str(&reply).unwrap();
            assert_eq!(reply.chat, chat, "{body}");
            let got = on_disk(&unfiled, &chat);
            assert_eq!(shape(&got), shape(expected.events()), "{body}");
            assert_eq!(
                shape(&reply.events),
                shape(&got),
                "{body}: the reply is the log"
            );
        }
        // Unrewind lifts the rewind just recorded (its marker's index).
        let marker = on_disk(&unfiled, &chat)
            .iter()
            .rposition(|e| matches!(e, SessionEvent::Rewind { .. }))
            .unwrap();
        let mut expected = mirror(&path, &scratch);
        chat_ops::unrewind(&mut expected, ws(), marker).unwrap();
        let (code, reply) = post(
            &c,
            act.clone(),
            &token,
            serde_json::json!({"op": "unrewind", "of": marker}),
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        assert_eq!(shape(&on_disk(&unfiled, &chat)), shape(expected.events()));

        // A fork: the reply names the new chat, whose log is the shared
        // function's fork; the parent is untouched.
        let before = on_disk(&unfiled, &chat);
        let expected = chat_ops::fork(&mirror(&path, &scratch), &scratch, ws(), 3).unwrap();
        let (code, reply) = post(
            &c,
            act.clone(),
            &token,
            serde_json::json!({"op": "fork", "upto": 3}),
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        let reply: ActReply = serde_json::from_str(&reply).unwrap();
        assert_ne!(reply.chat, chat);
        assert_eq!(
            shape(&on_disk(&unfiled, &reply.chat)),
            shape(expected.events())
        );
        assert_eq!(shape(&on_disk(&unfiled, &chat)), shape(&before));
        let state = get(&c, format!("{base}/api/state"), &token).await;
        assert_eq!(
            state["active_chat"],
            reply.chat.as_str(),
            "the phone follows the fork"
        );

        // Continue: a new, linked chat.
        let expected = chat_ops::continue_from(&mirror(&path, &scratch), &scratch, None).unwrap();
        let (code, reply) = post(
            &c,
            act.clone(),
            &token,
            serde_json::json!({"op": "continue"}),
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        let reply: ActReply = serde_json::from_str(&reply).unwrap();
        assert_ne!(reply.chat, chat);
        assert_eq!(
            shape(&on_disk(&unfiled, &reply.chat)),
            shape(expected.events())
        );

        // Layers: switched off, a layer's own text — the log as the Mac's
        // command writes it, the Context page after in the reply.
        let layers = format!("{base}/api/chats/{chat}/layers");
        let mut expected = mirror(&path, &scratch);
        context_ops::set_layers_off(&mut expected, vec![SegmentKind::Pacing]);
        let (code, reply) = post(
            &c,
            layers.clone(),
            &token,
            serde_json::json!({"off": ["pacing"]}),
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        assert_eq!(shape(&on_disk(&unfiled, &chat)), shape(expected.events()));
        let v: serde_json::Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(v["layers"]["off"], serde_json::json!(["pacing"]));
        let mut expected = mirror(&path, &scratch);
        context_ops::set_layer_text(&mut expected, SegmentKind::UserMemory, Some("mine".into()))
            .unwrap();
        let (code, reply) = post(
            &c,
            layers.clone(),
            &token,
            serde_json::json!({"kind": "user_memory", "text": "mine"}),
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        assert_eq!(shape(&on_disk(&unfiled, &chat)), shape(expected.events()));
        // No prompt hold here: a choice is refused with a sentence.
        let (code, reply) = post(
            &c,
            layers.clone(),
            &token,
            serde_json::json!({"kind": "user_memory", "choice": "keep"}),
        )
        .await;
        assert_eq!(code, 409, "{reply}");

        // The Context page: the preamble itemised, the layers as built,
        // each editable layer's file as `sources`, no held change.
        let ctx = get(&c, format!("{base}/api/chats/{chat}/context"), &token).await;
        assert!(ctx["view"].is_object(), "{ctx}");
        assert_eq!(ctx["layers"]["off"], ctx["layers"]["built"]);
        assert!(
            ctx["layers"]["sources"]
                .as_object()
                // Five since the thread's Start here became editable (271).
                .is_some_and(|o| o.len() == 5),
            "{ctx}"
        );
        assert!(ctx["pending"].is_null());
        // Hiding items is refused on Claude Code, as on the Mac.
        let (code, reply) = post(
            &c,
            format!("{base}/api/chats/{chat}/context"),
            &token,
            serde_json::json!({"targets": [1], "remove": true}),
        )
        .await;
        assert_eq!(code, 409);
        assert!(reply.contains("Claude Code engine"), "{reply}");
        // Compact: the Mac's own refusal on the Claude Code engine (wave
        // B, B1; was "not on the away server yet"), never a 200.
        let (code, reply) = post(
            &c,
            act.clone(),
            &token,
            serde_json::json!({"op": "compact"}),
        )
        .await;
        assert_eq!(code, 409);
        assert!(reply.contains("on the Claude Code engine"), "{reply}");

        // Edit and send: a fork cut before the turn, the new text its first
        // turn, run by the stand-in.
        std::fs::write(root.join("mode"), "reply").unwrap();
        let (code, reply) = post(
            &c,
            act.clone(),
            &token,
            serde_json::json!({"op": "edit", "index": 3, "text": "second, resent", "mode": "send"}),
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        let fork: ActReply = serde_json::from_str(&reply).unwrap();
        assert_ne!(fork.chat, chat);
        until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["busy"] == false
        })
        .await;
        let log = serde_json::to_string(&on_disk(&unfiled, &fork.chat)).unwrap();
        assert!(log.contains("second, resent"), "{log}");
        assert!(log.contains("hi from the stand-in"), "{log}");

        // Mid-turn: every change to the running chat is a 409 with the
        // sentence, and the log is as it was.
        std::fs::write(root.join("mode"), "park").unwrap();
        let (code, body) = post(
            &c,
            format!("{base}/api/chats/{chat}/send"),
            &token,
            serde_json::json!({"text": "wait"}),
        )
        .await;
        assert_eq!(code, 202, "{body}");
        until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["busy"] == true
        })
        .await;
        let before = on_disk(&unfiled, &chat);
        for body in [
            serde_json::json!({"op": "remove", "index": 1}),
            serde_json::json!({"op": "delete"}),
        ] {
            let (code, reply) = post(&c, act.clone(), &token, body.clone()).await;
            assert_eq!(code, 409, "{body}: {reply}");
            assert!(
                reply.contains("running a turn") || reply.contains("turn is running"),
                "{reply}"
            );
        }
        let (code, _) = post(&c, layers.clone(), &token, serde_json::json!({"off": []})).await;
        assert_eq!(code, 409);
        // The turn records its own message; no action's marker landed.
        let markers = |es: &[SessionEvent]| {
            es.iter()
                .filter(|e| {
                    matches!(
                        e,
                        SessionEvent::Elide { .. } | SessionEvent::PromptLayers { .. }
                    )
                })
                .count()
        };
        assert_eq!(markers(&on_disk(&unfiled, &chat)), markers(&before));
        while !root.join("last-args").exists() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        post(
            &c,
            format!("{base}/api/chats/{chat}/cancel"),
            &token,
            serde_json::json!({}),
        )
        .await;
        until(&c, &base, &token, Duration::from_secs(15), |s| {
            s["busy"] == false
        })
        .await;

        // A blank id or a prefix never deletes a chat (the live pass found
        // a blank id matching the only chat).
        let (code, _) = post(
            &c,
            format!("{base}/api/chats/%20/act"),
            &token,
            serde_json::json!({"op": "delete"}),
        )
        .await;
        assert_ne!(code, 200);
        let (code, _) = post(
            &c,
            format!("{base}/api/chats/{}/act", &chat[..8]),
            &token,
            serde_json::json!({"op": "delete"}),
        )
        .await;
        assert_eq!(code, 409);
        assert!(path.exists());
        // Delete moves the log to the trash folder; undelete brings it back.
        let (code, reply) =
            post(&c, act.clone(), &token, serde_json::json!({"op": "delete"})).await;
        assert_eq!(code, 200, "{reply}");
        assert!(!path.exists());
        assert!(chat_ops::in_trash(&unfiled, &chat));
        let chats = texts(&get(&c, format!("{base}/api/chats"), &token).await);
        assert!(!chats.contains(&chat), "{chats}");
        let (code, reply) = post(
            &c,
            act.clone(),
            &token,
            serde_json::json!({"op": "undelete"}),
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        assert!(path.exists());

        server.stop().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The one-holder rule: a second holder of a home is refused, with the
    /// first named; the lock goes with its holder.
    #[test]
    fn a_scheduled_resume_whose_pause_is_over_says_nothing() {
        assert_eq!(scheduled_resume_notice(PAUSE_OVER), None);
        let said = scheduled_resume_notice("a turn is running in another chat").unwrap();
        assert!(said.contains("press Resume again"), "{said}");
    }

    /// A host on its own home, for the prompt tests below.
    fn prompt_host(model: Option<&str>) -> (Arc<ServeHost>, PathBuf) {
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        let cfg = ServeConfig {
            binary: "claude".into(),
            model: model.map(str::to_string),
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled,
            home: root.clone(),
            unfiled_workspace: workspace,
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        (host, root)
    }

    /// Serve's Context page shows the model a turn would run with: the
    /// rail's, else `--model` (wave 3's leftover: it always used
    /// `--model`). Seen through each model's instructions file.
    #[tokio::test]
    async fn the_context_page_follows_the_rails_model() {
        let tag = uuid::Uuid::new_v4().simple().to_string();
        let flag = format!("w4c-flag-{tag}");
        let railed = format!("w4c-rail-{tag}");
        let (host, root) = prompt_host(Some(&flag));
        let models = crate::prompt::model_instructions_dir().unwrap();
        std::fs::create_dir_all(&models).unwrap();
        let flag_file = models.join(crate::prompt::model_instruction_file(&flag));
        let rail_file = models.join(crate::prompt::model_instruction_file(&railed));
        std::fs::write(&flag_file, "the flag model's rules").unwrap();
        std::fs::write(&rail_file, "the rail model's rules").unwrap();

        let mut rail = rail_store::RailSettings {
            model: railed.clone(),
            ..Default::default()
        };
        let page = serde_json::to_string(&host.context_with(&rail, None, &Session::new())).unwrap();
        assert!(page.contains("the rail model's rules"), "{page}");
        assert!(!page.contains("the flag model's rules"), "{page}");

        rail.model.clear();
        let page = serde_json::to_string(&host.context_with(&rail, None, &Session::new())).unwrap();
        assert!(page.contains("the flag model's rules"), "{page}");

        let _ = std::fs::remove_file(flag_file);
        let _ = std::fs::remove_file(rail_file);
        let _ = std::fs::remove_dir_all(root);
    }

    /// A mirror-only project's `AGENTS.md` — the one the Mac sent — reaches
    /// the turn's preamble and the Context page (wave 3's leftover: its
    /// turns ran in an empty server folder and read none); a chat's own
    /// project instructions still win.
    #[tokio::test]
    async fn a_mirror_only_project_reads_the_macs_agents_md() {
        let (host, root) = prompt_host(None);
        let pid = format!("p-{}", uuid::Uuid::new_v4().simple());
        let layout = crate::sync::Layout::new(&root);
        let dir = layout.root().join(project::PROJECTS_DIR).join(&pid);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            layout.root().join("projects.json"),
            serde_json::json!([{ "id": pid, "name": "Marked away" }]).to_string(),
        )
        .unwrap();
        std::fs::write(dir.join("AGENTS.md"), "the mac's project rules\n").unwrap();

        let p = host.project(Some(&pid)).unwrap().unwrap();
        let session = Session::new();
        let prompt = host
            .spec_for(Some(&p), &session)
            .append_system_prompt
            .unwrap_or_default();
        assert!(prompt.contains("the mac's project rules"), "{prompt}");
        let page = serde_json::to_string(&host.context_of(Some(&p), &session)).unwrap();
        assert!(page.contains("the mac's project rules"), "{page}");

        let mut own = Session::new();
        own.record_user("q");
        context_ops::set_layer_text(
            &mut own,
            SegmentKind::ProjectInstructions,
            Some("the chat's own rules".into()),
        )
        .unwrap();
        let prompt = host
            .spec_for(Some(&p), &own)
            .append_system_prompt
            .unwrap_or_default();
        assert!(prompt.contains("the chat's own rules"), "{prompt}");
        assert!(!prompt.contains("the mac's project rules"), "{prompt}");

        let _ = std::fs::remove_dir_all(root);
    }

    /// Backlog 405: an incognito chat in a project the server reads the
    /// Mac's `AGENTS.md` for runs in an empty folder of its own, with no
    /// project name, project rules or vault in its preamble, no folder
    /// granted, and every folder of his refused — where the same project's
    /// ordinary chat reads the rules.
    #[tokio::test]
    async fn an_incognito_chat_on_the_server_knows_nothing_of_the_project() {
        let (host, root) = prompt_host(None);
        let pid = format!("p-{}", uuid::Uuid::new_v4().simple());
        let layout = crate::sync::Layout::new(&root);
        let dir = layout.root().join(project::PROJECTS_DIR).join(&pid);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            layout.root().join("projects.json"),
            serde_json::json!([{ "id": pid, "name": "Basket Weaving Lab" }]).to_string(),
        )
        .unwrap();
        std::fs::write(dir.join("AGENTS.md"), "Name: Testy McTestface\n").unwrap();
        let p = host.project(Some(&pid)).unwrap().unwrap();

        let normal = host.spec_for(Some(&p), &Session::new());
        let said = normal.append_system_prompt.unwrap_or_default();
        assert!(
            said.contains("Testy"),
            "the fixture leaks without 405: {said}"
        );

        let logs = root.join("inc-logs");
        std::fs::create_dir_all(&logs).unwrap();
        let inc = Session::start(&logs, ChatMode::Incognito, ChatKind::Build).unwrap();
        let spec = host.spec_for(Some(&p), &inc);
        let said = spec.append_system_prompt.clone().unwrap_or_default();
        for leak in ["Testy", "Basket Weaving Lab", &pid] {
            assert!(!said.contains(leak), "{leak} in {said}");
        }
        assert!(
            spec.workspace
                .starts_with(std::env::temp_dir().join(crate::incognito::DIR)),
            "{:?}",
            spec.workspace
        );
        assert!(spec.add_dirs.is_empty(), "{:?}", spec.add_dirs);
        assert!(spec.incognito && !spec.auto_memory);
        // Item 1059: every read on its own card, or none where no card shows.
        match &spec.ask {
            Some(ask) => {
                assert_eq!(ask.mode, crate::agent::AskMode::Ask);
                assert!(spec.denied_reads.is_empty(), "{:?}", spec.denied_reads);
            }
            None => assert_eq!(spec.denied_reads, vec![PathBuf::from("/")]),
        }
        let args = spec.args("what do you know about me?");
        assert!(!args.join(" ").contains("Basket"), "{args:?}");

        let _ = std::fs::remove_dir_all(root);
    }

    /// How often `needle` appears in `hay`.
    fn count(hay: &str, needle: &str) -> usize {
        hay.matches(needle).count()
    }

    /// A turn's preamble, the Context page's itemised view of it, and the
    /// page's `sources`, for an unfiled chat (its folder, `<home>/ws`, sits
    /// under the home, so the walk climbs through `<home>/AGENTS.md`).
    fn memory_seen(host: &ServeHost) -> (String, String, serde_json::Value) {
        let session = Session::new();
        let turn = host
            .spec_for(None, &session)
            .append_system_prompt
            .unwrap_or_default();
        let page = serde_json::to_value(host.context_of(None, &session)).unwrap();
        // The page's preamble as one text (each segment also carries a
        // preview, which would count twice).
        let view = page["view"]["system_text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        (turn, view, page["layers"]["sources"].clone())
    }

    /// Item 1352 issue 8: the phone's Context sheet read "26k / ?" with an
    /// empty ring: serve's Context page carried no window. It carries the
    /// one the Mac's connect reads, from the chat's last reported model.
    #[tokio::test]
    async fn serve_context_page_names_the_window_from_the_last_reply() {
        let (host, _root) = prompt_host(Some("opus"));
        let mut session = Session::new();
        session.record_user("q");
        session.record_assistant(
            "claude-opus-5-5",
            vec![nightloom_core::ContentBlock::Text { text: "a".into() }],
            Some("end_turn".into()),
            nightloom_core::Usage::default(),
        );
        let page = serde_json::to_value(host.context_of(None, &session)).unwrap();
        let want = crate::context_limit(crate::ProviderKind::Anthropic, "claude-opus-5-5");
        assert!(want.is_some());
        assert_eq!(
            page["view"]["context_limit"],
            serde_json::json!(want),
            "{}",
            page["view"]
        );
    }

    /// Item 1352 issue 9: Away's chats sent no practices layer and no model
    /// instructions ("nothing to send" in Itemise) though the Mac's chats
    /// read both. With the Mac's layers synced (`sync::layers`), a turn and
    /// the Context page carry them; his switch off sends no practices.
    #[tokio::test]
    async fn serve_sends_the_macs_practices_and_model_instructions_once_synced() {
        let tag = uuid::Uuid::new_v4().simple().to_string();
        let (host, root) = prompt_host(Some("opus"));
        let practices = format!("mac-practices-{tag}");
        let opus = format!("mac-opus-{tag}");
        let (turn, _, _) = memory_seen(&host);
        assert_eq!(count(&turn, &practices), 0);
        let state = crate::sync::Layout::new(&root).state();
        let mut layers = crate::sync::layers::MacLayers {
            practices: Some(practices.clone()),
            practices_on: true,
            models: [("opus.md".to_string(), opus.clone())].into(),
        };
        crate::sync::layers::write(&state, &layers).unwrap();

        let (turn, view, sources) = memory_seen(&host);
        assert_eq!(count(&turn, &practices), 1, "{turn}");
        assert_eq!(count(&turn, &opus), 1, "{turn}");
        assert_eq!(count(&view, &practices), 1, "{view}");
        assert_eq!(count(&view, &opus), 1, "{view}");
        assert_eq!(
            sources["model_instructions"],
            serde_json::json!(opus),
            "{sources}"
        );

        layers.practices_on = false;
        crate::sync::layers::write(&state, &layers).unwrap();
        let (turn, _, _) = memory_seen(&host);
        assert_eq!(count(&turn, &practices), 0, "{turn}");
        assert_eq!(count(&turn, &opus), 1, "{turn}");
    }

    /// Item 274: with the Mac's memory synced to `mirror/AGENTS.md`, a turn
    /// reads it, once, and not the server's own `<home>/AGENTS.md` (which
    /// the walk from a folder under the home used to read a second time,
    /// as project instructions); the Context page shows the same. An empty
    /// mirror copy is the Mac's memory being empty: no memory, still not
    /// the server's. A chat's own memory text still wins.
    #[tokio::test]
    async fn serve_reads_the_macs_memory_once_when_the_mirror_has_it() {
        let tag = uuid::Uuid::new_v4().simple().to_string();
        let (host, root) = prompt_host(None);
        let mac = format!("mac-memory-{tag}");
        let server = format!("server-memory-{tag}");
        std::fs::write(root.join("AGENTS.md"), &server).unwrap();
        let mirror = crate::sync::Layout::new(&root).root();
        std::fs::create_dir_all(&mirror).unwrap();
        std::fs::write(mirror.join("AGENTS.md"), &mac).unwrap();

        let (turn, view, sources) = memory_seen(&host);
        assert_eq!(count(&turn, &mac), 1, "{turn}");
        assert_eq!(count(&turn, &server), 0, "{turn}");
        assert_eq!(count(&view, &mac), 1, "{view}");
        assert_eq!(count(&view, &server), 0, "{view}");
        assert_eq!(sources["user_memory"], serde_json::json!(mac), "{sources}");
        assert!(
            !sources["project_instructions"]
                .to_string()
                .contains(&server),
            "{sources}"
        );

        // A mirror-only project's turn, in `<home>/workspaces/<id>`: the
        // same memory, once.
        let pid = format!("p-{tag}");
        std::fs::write(
            mirror.join("projects.json"),
            serde_json::json!([{ "id": pid, "name": "Marked away" }]).to_string(),
        )
        .unwrap();
        let p = host.project(Some(&pid)).unwrap().unwrap();
        let turn = host
            .spec_for(Some(&p), &Session::new())
            .append_system_prompt
            .unwrap_or_default();
        assert_eq!(count(&turn, &mac), 1, "{turn}");
        assert_eq!(count(&turn, &server), 0, "{turn}");

        // The chat's own memory text wins over the Mac's.
        let mut own = Session::new();
        own.record_user("q");
        context_ops::set_layer_text(&mut own, SegmentKind::UserMemory, Some("mine".into()))
            .unwrap();
        let turn = host
            .spec_for(None, &own)
            .append_system_prompt
            .unwrap_or_default();
        assert!(turn.contains("mine"), "{turn}");
        assert_eq!(count(&turn, &mac), 0, "{turn}");

        // An emptied mirror copy: no memory, and not the server's.
        std::fs::write(mirror.join("AGENTS.md"), "  \n").unwrap();
        let (turn, view, sources) = memory_seen(&host);
        assert_eq!(count(&turn, &server), 0, "{turn}");
        assert_eq!(count(&view, &server), 0, "{view}");
        assert!(!turn.contains("<user-instructions>"), "{turn}");
        assert!(sources["user_memory"].is_null(), "{sources}");

        let _ = std::fs::remove_dir_all(root);
    }

    /// Item 274: with no mirror copy, a turn reads the server's own
    /// `<home>/AGENTS.md` as memory, once — no longer a second time as
    /// project instructions from the walk — and a real project file in
    /// the folder still reaches the turn; the Context page agrees.
    #[tokio::test]
    async fn serve_reads_its_own_memory_once_without_a_mirror_copy() {
        let tag = uuid::Uuid::new_v4().simple().to_string();
        let (host, root) = prompt_host(None);
        let server = format!("server-memory-{tag}");
        let rules = format!("folder-rules-{tag}");
        std::fs::write(root.join("AGENTS.md"), &server).unwrap();
        std::fs::write(root.join("ws").join("AGENTS.md"), &rules).unwrap();

        let (turn, view, sources) = memory_seen(&host);
        assert_eq!(count(&turn, &server), 1, "{turn}");
        assert_eq!(count(&view, &server), 1, "{view}");
        let memory_at = turn.find("<user-instructions>").expect("memory layer");
        assert!(turn.find(&server).unwrap() > memory_at, "{turn}");
        assert_eq!(count(&turn, &rules), 1, "{turn}");
        assert_eq!(count(&view, &rules), 1, "{view}");
        assert_eq!(
            sources["user_memory"],
            serde_json::json!(server),
            "{sources}"
        );
        assert_eq!(
            sources["project_instructions"],
            serde_json::json!(rules),
            "{sources}"
        );

        let _ = std::fs::remove_dir_all(root);
    }

    /// The flake's race, made to happen: while another thread spawns
    /// processes, a take right after a drop must still win. Without the
    /// re-ask in [`HomeLock::take`] this lost 406 of 3000 rounds
    /// (measured 2026-10-01), and this test lost 99 in its 400 ms; with it,
    /// none.
    #[test]
    fn a_take_right_after_a_drop_wins_while_children_spawn() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let stop = Arc::new(AtomicBool::new(false));
        let spawning = stop.clone();
        let spawner = std::thread::spawn(move || {
            while !spawning.load(Ordering::Relaxed) {
                let _ = std::process::Command::new("/usr/bin/true").status();
            }
        });
        let home = std::env::temp_dir().join(format!("nightloom-lock-{}", uuid::Uuid::new_v4()));
        let mut lost = Vec::new();
        let start = std::time::Instant::now();
        let mut round = 0;
        while start.elapsed() < std::time::Duration::from_millis(400) {
            round += 1;
            match HomeLock::take(&home, "the Nightloom desktop app") {
                Ok(first) => drop(first),
                Err(e) => lost.push(format!("{round}: {e}")),
            }
        }
        stop.store(true, Ordering::Relaxed);
        spawner.join().unwrap();
        let _ = std::fs::remove_dir_all(&home);
        assert!(lost.is_empty(), "{} lost: {:?}", lost.len(), lost.first());
    }

    #[test]
    fn a_home_has_one_holder_at_a_time() {
        let home = std::env::temp_dir().join(format!("nightloom-lock-{}", uuid::Uuid::new_v4()));
        let first = HomeLock::take(&home, "the Nightloom desktop app").unwrap();
        let refused = HomeLock::take(&home, "nightloom serve").unwrap_err();
        assert!(
            refused.contains("the Nightloom desktop app"),
            "names the holder: {refused}"
        );
        drop(first);
        let second = HomeLock::take(&home, "nightloom serve").unwrap();
        drop(second);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The away server's side of sync (item 268 step 3, A4's patch §2): a
    /// project the Mac marked and its chat are listed from the mirror; a
    /// send to the mirrored chat forks it into the server's own folder and
    /// leaves the Mac's copy byte-identical; a change to the Mac's copy is
    /// refused.
    /// The two tests that write the shared home's `mirror/projects.json`
    /// take turns (item 1169: run side by side, one's list hid the other's).
    pub(crate) static MARKED_AWAY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// Item 1351: a Mac project this server's registry lacks — one never
    /// marked "available away" included, since every project is sent now —
    /// is listed, and is a project to the phone's reads (Notes, search, the
    /// running list): named as the current one, it is that project, not
    /// "no project …".
    #[tokio::test]
    async fn serve_reads_treat_a_mirror_only_project_as_a_project() {
        let _one_at_a_time = MARKED_AWAY.lock().await;
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let home = crate::project::config_dir().unwrap();
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        std::fs::create_dir_all(&unfiled).unwrap();
        let pid = format!("p-{}", uuid::Uuid::new_v4().simple());
        let layout = crate::sync::Layout::new(&home);
        std::fs::create_dir_all(layout.root()).unwrap();
        // The retired mark is absent, as for a project he never marked.
        std::fs::write(
            layout.root().join("projects.json"),
            serde_json::json!([{ "id": pid, "name": "Philosophy" }]).to_string(),
        )
        .unwrap();
        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: home.clone(),
            unfiled_workspace: root.join("ws"),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        assert!(
            host.projects()
                .await
                .unwrap()
                .iter()
                .any(|p| p.id == pid && p.name == "Philosophy")
        );
        let places = host.note_places(Some(&pid)).unwrap();
        assert_eq!(
            places.active.as_ref().map(|p| p.id.as_str()),
            Some(pid.as_str())
        );
        assert!(places.missing.is_none(), "{:?}", places.missing);
        *lock(&host.active_project) = Some(pid.clone());
        let places = host.read_places().unwrap();
        assert_eq!(places.active.map(|p| p.id), Some(pid.clone()));
        std::fs::remove_file(layout.root().join("projects.json")).ok();
        std::fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn serve_lists_mirrored_chats_and_forks_before_writing_one() {
        let _one_at_a_time = MARKED_AWAY.lock().await;
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let home = crate::project::config_dir().unwrap();
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(root.join("mode"), "reply").unwrap();

        // What a push from the Mac leaves: the marked project and one chat.
        let pid = format!("p-{}", uuid::Uuid::new_v4().simple());
        let layout = crate::sync::Layout::new(&home);
        std::fs::create_dir_all(layout.root()).unwrap();
        std::fs::write(
            layout.root().join("projects.json"),
            serde_json::json!([{ "id": pid, "name": "Marked away" }]).to_string(),
        )
        .unwrap();
        let mut mac =
            Session::start(layout.sessions(&pid), ChatMode::Normal, ChatKind::Build).unwrap();
        mac.record_user("asked on the mac");
        let chat = mac.id.clone();
        drop(mac);
        let original = store::find_by_prefix(&layout.sessions(&pid), &chat).unwrap();
        let before = std::fs::read(&original).unwrap();

        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: home.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));

        let projects = host.projects().await.unwrap();
        assert!(
            projects
                .iter()
                .any(|p| p.id == pid && p.name == "Marked away")
        );
        let rows = host.chats(Some(&pid)).await.unwrap();
        assert!(
            rows.iter().any(|r| r.id == chat),
            "the mirrored chat is listed"
        );
        let log = host.transcript(Some(&pid), &chat).await.unwrap();
        assert!(
            serde_json::to_string(&log)
                .unwrap()
                .contains("asked on the mac")
        );

        // A send forks first; the turn runs in the fork.
        let handed = host
            .send_with(
                Some(&chat),
                SendRequest {
                    text: "continue away".into(),
                    project: Some(pid.clone()),
                    ..SendRequest::default()
                },
            )
            .await
            .unwrap();
        assert!(matches!(handed, Handed::Sent));
        let start = Instant::now();
        while host.busy() {
            assert!(start.elapsed() < Duration::from_secs(10), "the turn ends");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(
            std::fs::read(&original).unwrap(),
            before,
            "the Mac's copy is untouched"
        );
        let fork = lock(&host.active_chat).clone().unwrap();
        assert_ne!(fork, chat);
        let forked =
            store::find_by_prefix(&home.join("projects").join(&pid).join("sessions"), &fork)
                .unwrap();
        let text = std::fs::read_to_string(&forked).unwrap();
        assert!(
            text.contains("continue away") && text.contains("hi from the stand-in"),
            "{text}"
        );
        let rows = host.chats(Some(&pid)).await.unwrap();
        assert!(rows.iter().any(|r| r.id == chat) && rows.iter().any(|r| r.id == fork));

        // A change to the Mac's copy is refused, in words.
        let err = host.rename(&chat, "renamed away").await.unwrap_err();
        assert_eq!(err, MAC_OWNS);
        assert_eq!(std::fs::read(&original).unwrap(), before);

        let _ = std::fs::remove_dir_all(home.join("mirror").join("projects").join(&pid));
        let _ = std::fs::remove_dir_all(home.join("projects").join(&pid));
        let _ = std::fs::remove_dir_all(home.join("workspaces").join(&pid));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 1169, his words: "i dont even see my own msg. its' jus gone" —
    /// a send from the phone to a Mac chat ran in a copy the phone never
    /// showed, and his second send forked the original again without the
    /// first exchange. Now the id he opened reaches the copy: its
    /// transcript holds his message and the reply, the send's reply names
    /// the copy, a second send continues that copy (no second fork), a copy
    /// the Mac took down is forked once more and still followed, and an
    /// original he went on with on the Mac forks afresh.
    #[tokio::test]
    async fn serve_follows_a_mac_chat_into_its_away_copy() {
        let _one_at_a_time = MARKED_AWAY.lock().await;
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let home = crate::project::config_dir().unwrap();
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(root.join("mode"), "reply").unwrap();
        let pid = format!("p-{}", uuid::Uuid::new_v4().simple());
        let layout = crate::sync::Layout::new(&home);
        std::fs::create_dir_all(layout.root()).unwrap();
        std::fs::write(
            layout.root().join("projects.json"),
            serde_json::json!([{ "id": pid, "name": "Marked away" }]).to_string(),
        )
        .unwrap();
        let mut mac =
            Session::start(layout.sessions(&pid), ChatMode::Normal, ChatKind::Build).unwrap();
        mac.record_user("asked on the mac");
        let chat = mac.id.clone();
        drop(mac);
        let original = store::find_by_prefix(&layout.sessions(&pid), &chat).unwrap();
        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: home.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let own = home.join("projects").join(&pid).join("sessions");
        let send = |text: &'static str| {
            let host = &host;
            let chat = chat.clone();
            let pid = pid.clone();
            async move {
                let handed = host
                    .send_with(
                        Some(&chat),
                        SendRequest {
                            text: text.into(),
                            project: Some(pid),
                            ..SendRequest::default()
                        },
                    )
                    .await
                    .unwrap();
                assert!(matches!(handed, Handed::Sent));
                let start = Instant::now();
                while host.busy() {
                    assert!(start.elapsed() < Duration::from_secs(10), "the turn ends");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                lock(&host.active_chat).clone().unwrap()
            }
        };
        let shown = |log: Vec<SessionEvent>| serde_json::to_string(&log).unwrap();

        // First send: a copy; the phone's id reads it, and the reply names it.
        let copy = send("first away").await;
        assert_ne!(copy, chat);
        let log = shown(host.transcript(Some(&pid), &chat).await.unwrap());
        assert!(
            log.contains("first away") && log.contains("hi from the stand-in"),
            "his message and the reply show under the id he opened: {log}"
        );
        assert_eq!(
            host.continued_in(Some(&pid), &chat).await.as_deref(),
            Some(copy.as_str())
        );

        // Second send: the same copy, with the first exchange in it.
        assert_eq!(send("second away").await, copy, "no second fork");
        let text = std::fs::read_to_string(store::find_by_prefix(&own, &copy).unwrap()).unwrap();
        assert!(text.contains("first away") && text.contains("second away"));
        let logs = std::fs::read_dir(&own)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
            .count();
        assert_eq!(logs, 1, "one copy, not one per send");

        // The Mac took the copy down: the next send forks the copy, and the
        // phone's id still reaches the newest one with everything in it.
        host.sync.ack(std::slice::from_ref(&copy)).unwrap();
        let second = send("third away").await;
        assert_ne!(second, copy);
        let log = shown(host.transcript(Some(&pid), &chat).await.unwrap());
        assert!(
            log.contains("first away") && log.contains("second away") && log.contains("third away"),
            "{log}"
        );
        assert_eq!(
            host.continued_in(Some(&pid), &chat).await.as_deref(),
            Some(second.as_str())
        );

        // He went on with the original on the Mac: it is the live chat
        // again, and a send forks it afresh from there.
        let mut on_mac = Session::load(&original).unwrap();
        on_mac.record_user("went on at the mac");
        drop(on_mac);
        let log = shown(host.transcript(Some(&pid), &chat).await.unwrap());
        assert!(log.contains("went on at the mac") && !log.contains("first away"));
        assert_eq!(host.continued_in(Some(&pid), &chat).await, None);
        let fresh = send("after the mac").await;
        assert!(fresh != copy && fresh != second);
        let text = std::fs::read_to_string(store::find_by_prefix(&own, &fresh).unwrap()).unwrap();
        assert!(text.contains("went on at the mac") && !text.contains("first away"));

        let _ = std::fs::remove_dir_all(home.join("mirror").join("projects").join(&pid));
        let _ = std::fs::remove_dir_all(home.join("projects").join(&pid));
        let _ = std::fs::remove_dir_all(home.join("workspaces").join(&pid));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 1174 (1172 proof, checks 3 and 3b), with 1174b's take: sends
    /// into a Mac chat make exactly one Away copy — send 1 to the original
    /// makes X; the Mac's pass takes X (the Mac awake, as on 12-04) and X
    /// stays writable; send 2 to the original and send 3 to X both go on in
    /// X, and each send's 202 names X (or is X itself); the outbox then
    /// offers X's newer version against the one the Mac took.
    #[tokio::test]
    async fn serve_keeps_one_away_copy_for_sends_to_the_original_and_the_copy() {
        let _one_at_a_time = MARKED_AWAY.lock().await;
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let home = crate::project::config_dir().unwrap();
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(root.join("mode"), "reply").unwrap();
        let pid = format!("p-{}", uuid::Uuid::new_v4().simple());
        let layout = crate::sync::Layout::new(&home);
        std::fs::create_dir_all(layout.root()).unwrap();
        std::fs::write(
            layout.root().join("projects.json"),
            serde_json::json!([{ "id": pid, "name": "Marked away" }]).to_string(),
        )
        .unwrap();
        let mut mac =
            Session::start(layout.sessions(&pid), ChatMode::Normal, ChatKind::Build).unwrap();
        mac.record_user("asked on the mac");
        let chat = mac.id.clone();
        drop(mac);
        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: home.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let own = home.join("projects").join(&pid).join("sessions");
        // One send as the route makes it: the turn, then the 202's `chat`.
        let send = |to: String, text: &'static str| {
            let host = &host;
            let pid = pid.clone();
            async move {
                let handed = host
                    .send_with(
                        Some(&to),
                        SendRequest {
                            text: text.into(),
                            project: Some(pid.clone()),
                            ..SendRequest::default()
                        },
                    )
                    .await
                    .unwrap();
                assert!(matches!(handed, Handed::Sent));
                let start = Instant::now();
                while host.busy() {
                    assert!(start.elapsed() < Duration::from_secs(10), "the turn ends");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                let ran = lock(&host.active_chat).clone().unwrap();
                let named = host.continued_in(Some(&pid), &to).await;
                (ran, named)
            }
        };
        let copies = || {
            std::fs::read_dir(&own)
                .unwrap()
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
                .count()
        };

        let (x, named) = send(chat.clone(), "one").await;
        assert_ne!(x, chat);
        assert_eq!(named.as_deref(), Some(x.as_str()), "send 1's 202 names X");
        // The Mac's pass between sends takes X (item 1174b): it records the
        // version it holds, and X stays writable here.
        let offered = host.sync.outbox().unwrap();
        let entry = offered.iter().find(|e| e.chat == x).unwrap().clone();
        assert_eq!(entry.taken_sha256, None);
        let took = host
            .sync
            .took(&[crate::sync::mirror::Took {
                chat: x.clone(),
                sha256: entry.log_sha256.clone(),
            }])
            .unwrap();
        assert_eq!(took, 1);
        let x_log = store::find_by_prefix(&own, &x).unwrap();
        assert!(!host.sync.layout().needs_fork(&x_log), "X stays writable");
        let (ran, named) = send(chat.clone(), "two").await;
        assert_eq!(ran, x, "send 2 to the original goes on in X");
        assert_eq!(named.as_deref(), Some(x.as_str()), "send 2's 202 names X");
        let (ran, named) = send(x.clone(), "three").await;
        assert_eq!(ran, x, "send 3 to X goes on in X");
        assert!(
            named.is_none_or(|n| n == x),
            "send 3's 202 names X or nothing (it was sent to X)"
        );
        assert_eq!(copies(), 1, "one copy, not a chain");
        let text = std::fs::read_to_string(&x_log).unwrap();
        assert!(text.contains("one") && text.contains("two") && text.contains("three"));
        // The Mac's next pass sees X moved on past the version it took.
        let again = host.sync.outbox().unwrap();
        let entry2 = again.iter().find(|e| e.chat == x).unwrap();
        assert_eq!(entry2.taken_sha256.as_ref(), Some(&entry.log_sha256));
        assert_ne!(entry2.log_sha256, entry.log_sha256);

        let _ = std::fs::remove_dir_all(home.join("mirror").join("projects").join(&pid));
        let _ = std::fs::remove_dir_all(home.join("projects").join(&pid));
        let _ = std::fs::remove_dir_all(home.join("workspaces").join(&pid));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 1169: the start line names a CLI that lacks a turn's flag, and
    /// passes one that has them all (fake CLIs, no network).
    #[test]
    fn the_cli_check_names_a_missing_flag() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nightloom-clicheck-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = |name: &str, flags: &[&str]| {
            let path = dir.join(name);
            let help = flags.join(" ");
            std::fs::write(
                &path,
                format!(
                    "#!/bin/sh\ncase \"$1\" in --version) echo '2.0.1 (Claude Code)';; --help) echo '{help}';; esac\n"
                ),
            )
            .unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let old: Vec<&str> = TURN_FLAGS
            .iter()
            .copied()
            .filter(|f| *f != "--forward-subagent-text")
            .collect();
        let line = cli_check_line(&fake("old", &old));
        assert!(
            line.contains("2.0.1") && line.contains("LACKS --forward-subagent-text"),
            "{line}"
        );
        let line = cli_check_line(&fake("new", TURN_FLAGS));
        assert!(line.contains("takes every flag"), "{line}");
        let line = cli_check_line(&dir.join("absent"));
        assert!(line.contains("does not run"), "{line}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1169's other half: a turn whose CLI will not start (an older
    /// Claude Code refusing a flag) keeps his message, records the CLI's
    /// own words as the reply's place, and pushes "failed" — never
    /// "finished responding".
    #[tokio::test]
    async fn serve_keeps_his_message_and_the_error_when_the_cli_will_not_start() {
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(root.join("mode"), "badflag").unwrap();
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: root.join("home"),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let handed = host.new_chat(None, "keep me").await.unwrap();
        assert!(matches!(handed, Handed::Sent));
        let start = Instant::now();
        while host.busy() {
            assert!(start.elapsed() < Duration::from_secs(10), "the turn ends");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let chat = lock(&host.active_chat).clone().unwrap();
        let log = serde_json::to_string(&host.transcript(None, &chat).await.unwrap()).unwrap();
        assert!(log.contains("keep me"), "his message stays: {log}");
        assert!(
            log.contains("unknown option"),
            "the CLI's words are shown: {log}"
        );
        let mut rows = Vec::new();
        for _ in 0..100 {
            rows = host.push.feed();
            if rows.iter().any(|r| r.chat == chat) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let row = rows.iter().find(|r| r.chat == chat).expect("a push row");
        assert!(
            matches!(row.what, crate::push::What::Failed),
            "pushed {:?}, not finished",
            row.what
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// His question after marking three projects available away (wave 4
    /// A): "I hope that means I'm still able to create new chats in the no
    /// project section." `serve` lists a "No project" row beside the marked
    /// projects; its chats list, a new chat in it lands in the unfiled
    /// folder, and the phone's place goes back to no project — also after
    /// it worked in a marked project.
    #[tokio::test]
    async fn serve_keeps_no_project_chats_beside_marked_projects() {
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(root.join("mode"), "reply").unwrap();
        let mut seeded = Session::start(&unfiled, ChatMode::Normal, ChatKind::Build).unwrap();
        seeded.record_user("an unfiled chat");
        let old = seeded.id.clone();
        drop(seeded);

        // Three projects the Mac marked, as a push leaves them.
        let layout = crate::sync::Layout::new(&root);
        std::fs::create_dir_all(layout.root()).unwrap();
        let pids: Vec<String> = (0..3)
            .map(|_| format!("p-{}", uuid::Uuid::new_v4().simple()))
            .collect();
        std::fs::write(
            layout.root().join("projects.json"),
            serde_json::json!(
                pids.iter()
                    .map(|p| serde_json::json!({ "id": p, "name": p }))
                    .collect::<Vec<_>>()
            )
            .to_string(),
        )
        .unwrap();

        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: root.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let wait = |host: Arc<ServeHost>| async move {
            let start = Instant::now();
            while host.busy() {
                assert!(start.elapsed() < Duration::from_secs(10), "the turn ends");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };

        let projects = host.projects().await.unwrap();
        assert_eq!(projects.len(), 4, "no project + the three marked");
        assert_eq!(projects[0].id, NO_PROJECT_ID);
        assert_eq!(projects[0].name, NO_PROJECT_NAME);
        assert!(
            projects[0].active,
            "nothing worked in yet: no project is open"
        );
        assert!(pids.iter().all(|p| projects.iter().any(|r| &r.id == p)));

        // The phone works in a marked project; no project is still listed
        // and its chats still read.
        host.new_chat(Some(&pids[0]), "in a marked project")
            .await
            .unwrap();
        wait(host.clone()).await;
        let projects = host.projects().await.unwrap();
        assert!(!projects[0].active && projects.iter().any(|r| r.id == pids[0] && r.active));
        let rows = host.chats(Some(NO_PROJECT_ID)).await.unwrap();
        assert!(
            rows.iter().any(|r| r.id == old),
            "the unfiled chat is listed"
        );

        // A new chat in no project lands in the unfiled folder, and no
        // project is the phone's place again.
        host.new_chat(Some(NO_PROJECT_ID), "a new no-project chat")
            .await
            .unwrap();
        wait(host.clone()).await;
        let new = lock(&host.active_chat).clone().unwrap();
        assert!(lock(&host.active_project).is_none());
        let log = store::find_by_prefix(&unfiled, &new).unwrap();
        assert!(
            std::fs::read_to_string(&log)
                .unwrap()
                .contains("a new no-project chat")
        );
        assert!(host.projects().await.unwrap()[0].active);
        assert!(host.chats(None).await.unwrap().iter().any(|r| r.id == new));

        // Opening no project from a marked one goes back too.
        host.new_chat(Some(&pids[1]), "again in a marked project")
            .await
            .unwrap();
        wait(host.clone()).await;
        let row = host.project_open(NO_PROJECT_ID).await.unwrap();
        assert!(row.active && lock(&host.active_project).is_none());
        assert!(lock(&host.active_chat).is_none());

        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 300 (A13, A26, A29, A30): a call for a chat finds it whatever
    /// project is active here — by the project the phone names, and, with
    /// none named or a wrong one, wherever the chat lives. Before, rename
    /// and open looked only in the active project and refused with the
    /// unfiled folder's path once a turn elsewhere had moved it.
    #[tokio::test]
    async fn serve_finds_a_chat_by_its_own_project_not_the_active_one() {
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(root.join("mode"), "reply").unwrap();
        let layout = crate::sync::Layout::new(&root);
        std::fs::create_dir_all(layout.root()).unwrap();
        let pid = format!("p-{}", uuid::Uuid::new_v4().simple());
        std::fs::write(
            layout.root().join("projects.json"),
            serde_json::json!([{ "id": pid, "name": "Thesis" }]).to_string(),
        )
        .unwrap();
        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: root.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let wait = |host: Arc<ServeHost>| async move {
            let start = Instant::now();
            while host.busy() {
                assert!(start.elapsed() < Duration::from_secs(10), "the turn ends");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };

        // A chat in the project, then a turn in No project moves the
        // active project away from it (A26's setup).
        host.new_chat(Some(&pid), "in the thesis").await.unwrap();
        wait(host.clone()).await;
        let thesis = lock(&host.active_chat).clone().unwrap();
        host.new_chat(Some(NO_PROJECT_ID), "elsewhere")
            .await
            .unwrap();
        wait(host.clone()).await;
        assert!(lock(&host.active_project).is_none());

        // Named, unnamed, and named wrongly: each finds it.
        host.rename_in(Some(&pid), &thesis, "Named").await.unwrap();
        host.rename_in(None, &thesis, "Unnamed").await.unwrap();
        host.rename_in(Some(NO_PROJECT_ID), &thesis, "Wrong")
            .await
            .unwrap();
        let events = host.transcript(None, &thesis).await.unwrap();
        assert!(!events.is_empty(), "the transcript reads with no project");

        // A held message's send with no project lands in its own chat.
        host.send_with(
            Some(&thesis),
            SendRequest {
                text: "held".into(),
                ..SendRequest::default()
            },
        )
        .await
        .unwrap();
        wait(host.clone()).await;
        assert_eq!(lock(&host.active_project).as_deref(), Some(pid.as_str()));
        let events = host.transcript(Some(&pid), &thesis).await.unwrap();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, SessionEvent::UserMessage { text, .. } if text == "held"))
        );

        // Open names its project back as the active one.
        host.project_open(NO_PROJECT_ID).await.unwrap();
        host.open_in(Some(&pid), &thesis).await.unwrap();
        assert_eq!(lock(&host.active_project).as_deref(), Some(pid.as_str()));
        assert_eq!(lock(&host.active_chat).as_deref(), Some(thesis.as_str()));

        let _ = std::fs::remove_dir_all(&root);
    }

    /// H1 and H2 (item 300): on a home `NIGHTLOOM_HOME` names, new projects
    /// and No-project turns stay inside it.
    #[test]
    fn a_named_home_keeps_its_projects_and_turns_inside_it() {
        let home = std::env::temp_dir().join(format!("nightloom-h1-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).unwrap();
        let registry = Registry::load_from(home.join("projects.json"));
        assert_eq!(
            projects_folder_in_home(&home, &registry),
            home.join("projects")
        );
        if std::env::var_os(SERVE_WORKSPACE_ENV).is_none() {
            let ws = unfiled_workspace_for(&home);
            assert_eq!(ws, home.join("ws"));
            assert!(ws.is_dir(), "made, so a turn can start in it");
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Item 1352 issue 16: a chat he went on with on the phone after the
    /// Mac mirrored it back listed with the mirror's old time and turn
    /// count ("1h", 5 messages, after six new sends). The newer copy's row
    /// wins, whichever side wrote it.
    #[tokio::test]
    async fn serve_lists_the_newer_copy_of_a_chat_both_sides_hold() {
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        let layout = crate::sync::Layout::new(&root);
        let mirror = layout.unfiled_sessions();
        std::fs::create_dir_all(&mirror).unwrap();
        let copy_up = |log: &Path| {
            std::fs::copy(log, mirror.join(log.file_name().unwrap())).unwrap();
        };
        // Started on Away, mirrored back by the Mac, then gone on with here.
        let mut phone = Session::start(&unfiled, ChatMode::Normal, ChatKind::Build).unwrap();
        phone.record_user("first, on the phone");
        let phone_id = phone.id.clone();
        let phone_log = phone.log_path().unwrap().to_path_buf();
        copy_up(&phone_log);
        std::thread::sleep(Duration::from_millis(5));
        phone.record_user("second, on the phone");
        phone.record_user("third, on the phone");
        drop(phone);
        // The other way: the Mac went on after Away's copy was taken.
        let mut mac = Session::start(&unfiled, ChatMode::Normal, ChatKind::Build).unwrap();
        mac.record_user("first");
        let mac_id = mac.id.clone();
        let mac_log = mac.log_path().unwrap().to_path_buf();
        drop(mac);
        copy_up(&mac_log);
        let mut later = Session::load(mirror.join(mac_log.file_name().unwrap())).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        later.record_user("went on, on the Mac");
        drop(later);

        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: root.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let rows = host.chats(Some(NO_PROJECT_ID)).await.unwrap();
        assert_eq!(rows.iter().filter(|r| r.id == phone_id).count(), 1);
        let p = rows.iter().find(|r| r.id == phone_id).unwrap();
        assert_eq!(p.user_turns, 3, "the phone's live copy, not the mirror's 1");
        let m = rows.iter().find(|r| r.id == mac_id).unwrap();
        assert_eq!(m.user_turns, 2, "the Mac's newer copy");
        assert_eq!(rows[0].id, mac_id, "newest use first");
        assert_eq!(rows[1].id, phone_id, "then the phone's, by its last send");
    }

    /// Item 275 on the server: the Mac's no-project chats, mirrored, list
    /// under "No project" beside the server's own; a send to one forks it
    /// into the server's unfiled folder and the Mac's copy stays as sent;
    /// a change to it is refused.
    #[tokio::test]
    async fn serve_lists_the_macs_no_project_chats_and_forks_before_writing_one() {
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(root.join("mode"), "reply").unwrap();
        let mut own = Session::start(&unfiled, ChatMode::Normal, ChatKind::Build).unwrap();
        own.record_user("started on the server");
        let own_id = own.id.clone();
        drop(own);
        let layout = crate::sync::Layout::new(&root);
        let mut mac =
            Session::start(layout.unfiled_sessions(), ChatMode::Normal, ChatKind::Build).unwrap();
        mac.record_user("asked on the mac");
        let chat = mac.id.clone();
        drop(mac);
        let original = store::find_by_prefix(&layout.unfiled_sessions(), &chat).unwrap();
        let before = std::fs::read(&original).unwrap();

        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: root.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));

        let rows = host.chats(Some(NO_PROJECT_ID)).await.unwrap();
        assert!(
            rows.iter().any(|r| r.id == chat),
            "the Mac's chat is listed"
        );
        assert!(rows.iter().any(|r| r.id == own_id), "the server's own too");
        let log = host.transcript(None, &chat).await.unwrap();
        assert!(
            serde_json::to_string(&log)
                .unwrap()
                .contains("asked on the mac")
        );

        let err = host.rename(&chat, "renamed away").await.unwrap_err();
        assert_eq!(err, MAC_OWNS);

        let handed = host
            .send_with(
                Some(&chat),
                SendRequest {
                    text: "continue away".into(),
                    project: Some(NO_PROJECT_ID.into()),
                    ..SendRequest::default()
                },
            )
            .await
            .unwrap();
        assert!(matches!(handed, Handed::Sent));
        let start = Instant::now();
        while host.busy() {
            assert!(start.elapsed() < Duration::from_secs(10), "the turn ends");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(
            std::fs::read(&original).unwrap(),
            before,
            "the Mac's copy is untouched"
        );
        let fork = lock(&host.active_chat).clone().unwrap();
        assert_ne!(fork, chat);
        let forked = store::find_by_prefix(&unfiled, &fork).unwrap();
        assert!(
            std::fs::read_to_string(&forked)
                .unwrap()
                .contains("continue away")
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// Backlog 164 on the away server (wave 3 B1): a turn that ends on the
    /// plan's limit leaves a pause on `/api/state`; Resume after the reset
    /// sends `limit.ts`'s message at once; before it, it is scheduled for
    /// the reset + 30 s, and a second press neither sends nor cancels; a
    /// resumed turn that meets the limit again pauses again and nothing
    /// runs on its own (never a 429 loop). The stand-in emits the CLI's
    /// 429 line (pass 1's fixture shape).
    #[tokio::test]
    async fn serve_pauses_on_the_limit_and_resumes_once_never_into_an_exhausted_window() {
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        let mut seeded = Session::start(&unfiled, ChatMode::Normal, ChatKind::Build).unwrap();
        seeded.record_title_by("limit chat", TitleBy::User);
        let chat = seeded.id.clone();
        drop(seeded);
        let mut other = Session::start(&unfiled, ChatMode::Normal, ChatKind::Build).unwrap();
        other.record_title_by("other chat", TitleBy::User);
        let other = other.id.clone();
        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: root.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let token = "t0k3n".to_string();
        let server = Server::start_for_test(
            "127.0.0.1:0".parse().unwrap(),
            token.clone(),
            host.clone() as Arc<dyn Host>,
        )
        .await
        .unwrap();
        let base = format!("http://{}", server.addr());
        let c = client();
        let runs = || {
            std::fs::read_to_string(root.join("runs"))
                .map(|t| t.lines().count())
                .unwrap_or(0)
        };
        let act = |body: serde_json::Value, id: String| {
            let c = c.clone();
            let base = base.clone();
            let token = token.clone();
            async move { post(&c, format!("{base}/api/chats/{id}/act"), &token, body).await }
        };
        let resume = serde_json::json!({"op": "resume_limit"});
        let st = get(&c, format!("{base}/api/state"), &token).await;
        assert_eq!(st["limit_pause"], serde_json::Value::Null);
        let features = st["features"].to_string();
        assert!(features.contains("resume_limit") && features.contains("budget"));
        assert!(!features.contains("compact") && !features.contains("checkpoint"));
        assert!(!features.contains("nightshift") && !features.contains("dream"));

        // Nothing paused: refused in words.
        let (code, body) = act(resume.clone(), chat.clone()).await;
        assert_eq!(code, 409, "{body}");
        assert!(body.contains("nothing in this chat is paused"), "{body}");

        // 1. The limit, with the window already reset: a pause, then a
        //    resume at once that sends limit.ts's words.
        let past = chrono::Utc::now().timestamp() - 100;
        std::fs::write(root.join("mode"), "limit").unwrap();
        std::fs::write(root.join("resets"), past.to_string()).unwrap();
        let (code, body) = post(
            &c,
            format!("{base}/api/chats/{chat}/send"),
            &token,
            serde_json::json!({"text": "scan everything"}),
        )
        .await;
        assert_eq!(code, 202, "{body}");
        let st = until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["busy"] == false && !s["limit_pause"].is_null()
        })
        .await;
        assert_eq!(st["limit_pause"]["chat"], chat.as_str());
        assert_eq!(st["limit_pause"]["resets_at"], past);
        assert_eq!(st["limit_pause"]["window"], "five_hour");
        assert_eq!(st["limit_pause"]["resume_at"], serde_json::Value::Null);
        // Item 1294c: the pause's own time, not absent (the phone's ring starts there).
        let at = st["limit_pause"]["paused_at"].as_i64().expect("paused_at");
        assert!(
            (past..=chrono::Utc::now().timestamp()).contains(&at),
            "{at}"
        );
        assert!(
            st["limit_pause"]["text"]
                .as_str()
                .unwrap()
                .starts_with("You've hit your")
        );
        assert_eq!(runs(), 1);
        // Another chat has nothing paused.
        let (code, _) = act(resume.clone(), other.clone()).await;
        assert_eq!(code, 409);

        std::fs::write(root.join("mode"), "reply").unwrap();
        let (code, body) = act(resume.clone(), chat.clone()).await;
        assert_eq!(code, 200, "{body}");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["note"], "resumed");
        until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["busy"] == false && s["limit_pause"].is_null()
        })
        .await;
        assert_eq!(runs(), 2);
        let log = get(&c, format!("{base}/api/chats/{chat}/transcript"), &token).await;
        assert!(
            texts(&log).contains(&resume_message(&[])),
            "the resume is limit.ts's message: {log}"
        );

        // 2. The limit with the window still exhausted: scheduled for the
        //    reset + 30 s; a second press says so and changes nothing.
        let future = chrono::Utc::now().timestamp() + 3600;
        std::fs::write(root.join("mode"), "limit").unwrap();
        std::fs::write(root.join("resets"), future.to_string()).unwrap();
        post(
            &c,
            format!("{base}/api/chats/{chat}/send"),
            &token,
            serde_json::json!({"text": "again"}),
        )
        .await;
        until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["busy"] == false && s["limit_pause"]["resets_at"] == future
        })
        .await;
        assert_eq!(runs(), 3);
        let (code, body) = act(resume.clone(), chat.clone()).await;
        assert_eq!(code, 200, "{body}");
        assert!(body.contains("scheduled — it goes in 1 h"), "{body}");
        let st = get(&c, format!("{base}/api/state"), &token).await;
        assert_eq!(st["limit_pause"]["resume_at"], future + RESUME_MARGIN_SECS);
        let (code, body) = act(resume.clone(), chat.clone()).await;
        assert_eq!(code, 200, "{body}");
        assert!(body.contains("already scheduled"), "{body}");
        let st = get(&c, format!("{base}/api/state"), &token).await;
        assert_eq!(
            st["limit_pause"]["resume_at"],
            future + RESUME_MARGIN_SECS,
            "never toggled off from the phone"
        );
        assert_eq!(st["busy"], false);
        assert_eq!(runs(), 3, "nothing sent into the exhausted window");

        // 3. His own message in the chat ends that pause (and the waiting
        //    resume); a resumed turn that meets the limit again pauses
        //    again, and nothing runs on its own.
        std::fs::write(root.join("resets"), past.to_string()).unwrap();
        post(
            &c,
            format!("{base}/api/chats/{chat}/send"),
            &token,
            serde_json::json!({"text": "once more"}),
        )
        .await;
        until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["busy"] == false && s["limit_pause"]["resets_at"] == past
        })
        .await;
        let st = get(&c, format!("{base}/api/state"), &token).await;
        assert_eq!(st["limit_pause"]["resume_at"], serde_json::Value::Null);
        assert_eq!(runs(), 4);
        let (code, body) = act(resume.clone(), chat.clone()).await;
        assert_eq!(code, 200, "{body}");
        tokio::time::sleep(Duration::from_millis(300)).await;
        until(&c, &base, &token, Duration::from_secs(10), |s| {
            s["busy"] == false && !s["limit_pause"].is_null()
        })
        .await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(runs(), 5, "re-paused, not looped");
        let st = get(&c, format!("{base}/api/state"), &token).await;
        assert_eq!(st["limit_pause"]["chat"], chat.as_str());
        assert_eq!(st["limit_pause"]["resume_at"], serde_json::Value::Null);

        // Budget: the Mac's file, under the chat's ask folder. With no
        // ledger there it says so, as the Mac's command does.
        let (code, body) = act(
            serde_json::json!({"op": "budget", "decision": "continue"}),
            chat.clone(),
        )
        .await;
        assert_eq!(code, 409, "{body}");
        assert!(body.contains("no budget ledger"), "{body}");
        let (code, body) = act(
            serde_json::json!({"op": "budget", "decision": "maybe"}),
            chat.clone(),
        )
        .await;
        assert_eq!(code, 409, "{body}");
        // Compact: the Mac's own Claude Code sentence; checkpoint: not yet.
        let (code, body) = act(serde_json::json!({"op": "compact"}), chat.clone()).await;
        assert_eq!(code, 409);
        assert!(body.contains("on the Claude Code engine"), "{body}");
        let (code, body) = act(
            serde_json::json!({"op": "checkpoint", "index": 0}),
            chat.clone(),
        )
        .await;
        assert_eq!(code, 409);
        assert!(body.contains("not on the away server yet"), "{body}");

        server.stop().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_resume_message_is_limit_ts_word_for_word() {
        assert_eq!(
            resume_message(&[]),
            "The last turn was paused by the plan's usage limit and the window has now reset. Continue exactly where it stopped; everything before the limit stands."
        );
        let a = |t: &str, id: &str, d: &str| crate::agent::StoppedAgent {
            tool_use_id: t.into(),
            agent_id: id.into(),
            description: d.into(),
            status: "running".into(),
        };
        let two = resume_message(&[a("toolu_a", "a1", "law scan"), a("toolu_b", "", "")]);
        assert!(
            two.contains(" 2 subagents stopped on the limit before returning: `a1` (law scan; spawned by `toolu_a`), the one spawned by `toolu_b`. Resume each with SendMessage to its agent id"),
            "{two}"
        );
        let one = resume_message(&[a("toolu_a", "a1", "")]);
        assert!(
            one.contains(" One subagent stopped on the limit before returning: `a1` (spawned by `toolu_a`). Resume it with"),
            "{one}"
        );
        assert_eq!(wait_words(30), "in under a minute");
        assert_eq!(wait_words(42 * 60), "in 42 min");
        assert_eq!(wait_words(3630), "in 1 h 1 min");
        assert_eq!(wait_words(7200), "in 2 h");
    }

    /// Nightshift on the away server is the one root the environment
    /// names, and only when it detects as one.
    #[tokio::test]
    async fn serve_offers_nightshift_only_from_the_named_root() {
        let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
        let mut cfg = ServeConfig::for_home(&root);
        cfg.nightshift_root = None;
        let none = ServeHost::new(cfg.clone(), Registry::load_from(root.join("projects.json")));
        assert!(none.nightshift_roots().await.is_empty());
        cfg.nightshift_root = Some(root.join("not-a-root"));
        let bad = ServeHost::new(cfg.clone(), Registry::load_from(root.join("projects.json")));
        assert!(bad.nightshift_roots().await.is_empty());
        cfg.nightshift_root = Some(crate::nightshift::testutil::fixture());
        let one = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let roots = one.nightshift_roots().await;
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].id, "away");
        assert_eq!(roots[0].name, "Value generalization");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Item 746's review: the away server's half of a read-only job's hold.
/// Item 1044, phase 2: an aside asked on the away server and brought home.
#[cfg(all(test, unix))]
mod aside_away_tests {
    use super::tests::stand_in;
    use super::*;
    use crate::aside_store::{self, AWAY_FILE};
    use crate::remote::Server;
    use crate::sync::pull::{self, MacSide};
    use std::time::{Duration, Instant};

    /// The aside's `done` (or `error`) event for `seq`, and its deltas.
    /// Item 1312 review: one lock across copy, write and rename — a save that
    /// copied while an entry was there can never land after the save that
    /// dropped it, so a fired entry never comes back on disk.
    #[test]
    fn a_dropped_aside_resume_never_reappears_on_disk() {
        // Its own home: the file is per home, and other tests share theirs.
        let root = std::env::temp_dir().join(format!("nightloom-1312s-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("unfiled")).unwrap();
        let cfg = ServeConfig {
            binary: "/usr/bin/false".into(),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: root.join("unfiled"),
            home: root.clone(),
            unfiled_workspace: root.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
        let chat = format!("save-race-{}", uuid::Uuid::new_v4().simple());
        let k = (chat.clone(), "k".to_string());
        let entry = crate::aside_resume::AsideResume {
            chat: chat.clone(),
            key: "k".into(),
            why: "asked".into(),
            at: Some(i64::MAX / 2),
            text: "go".into(),
            limit: None,
            ask: None,
            made_ms: 0,
        };
        let path = crate::aside_resume::path_in(&crate::sync::Layout::new(&root).state());
        for _ in 0..300 {
            lock(&host.aside_resumes).insert(
                k.clone(),
                WaitingAside {
                    arm_no: 1,
                    resume: entry.clone(),
                    persist: true,
                },
            );
            std::thread::scope(|sc| {
                for _ in 0..3 {
                    sc.spawn(|| {
                        for _ in 0..5 {
                            host.save_aside_resumes();
                        }
                    });
                }
                sc.spawn(|| {
                    host.drop_aside_resume(&k.0, &k.1);
                });
            });
            // The drop's save came last for the entry: after both, none on disk.
            let on_disk = crate::aside_resume::load(&path);
            assert!(on_disk.iter().all(|e| e.chat != chat), "{on_disk:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 1312: an aside asked here continues itself as the Mac's do — a
    /// `<continue-later>` answer leaves an `asked` entry (kept on disk, the
    /// idle exit held), a question into the thread ends it; a limit leaves
    /// an entry timed for the reset, told to the phone on its card; Continue
    /// before then is held; at its time the pause's message goes into the
    /// same thread by the server's own send.
    #[tokio::test]
    async fn an_away_aside_schedules_its_continue_later_and_its_limit() {
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let home = crate::project::config_dir().unwrap();
        let root = std::env::temp_dir().join(format!("nightloom-1312-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        let layout = crate::sync::Layout::new(&home);
        let sid = uuid::Uuid::new_v4().to_string();
        let mut mac_chat =
            Session::start(layout.unfiled_sessions(), ChatMode::Normal, ChatKind::Build).unwrap();
        mac_chat.record_user("asked on the mac");
        mac_chat.record_agent_session(AGENT, sid.clone());
        let chat = mac_chat.id.clone();
        drop(mac_chat);
        let node = |uuid: &str, parent: Option<&str>, kind: &str, text: &str| {
            serde_json::json!({
                "parentUuid": parent, "isSidechain": false, "type": kind, "uuid": uuid,
                "timestamp": "2026-12-01T10:00:00.000Z", "userType": "external",
                "cwd": "/Users/mac/code", "sessionId": sid,
                "version": crate::agent::cli_session::MEASURED_VERSION,
                "message": { "role": kind, "content": text },
            })
            .to_string()
        };
        let cli = layout
            .claude()
            .join("-Users-mac-code")
            .join(format!("{sid}.jsonl"));
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(
            &cli,
            format!(
                "{}\n{}\n",
                node("u1", None, "user", "asked on the mac"),
                node("a1", Some("u1"), "assistant", "answered on the mac")
            ),
        )
        .unwrap();
        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: home.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new_with_claude(
            cfg,
            Registry::load_from(root.join("projects.json")),
            root.join("claude-projects"),
        );
        let mut rx = host.events();
        let ask = |text: &str, thread: Option<u64>| AsideRequest {
            text: text.into(),
            thread,
            ..Default::default()
        };
        let kept = || crate::aside_resume::load(&crate::aside_resume::path_in(&layout.state()));
        let mode = |m: &str| std::fs::write(root.join("mode"), m).unwrap();

        // A <continue-later> answer: an asked entry, kept on disk, holding the idle exit.
        mode("later");
        let first = host.aside(&chat, ask("first", None)).await.unwrap();
        let (end, _) = ended(&mut rx, first.seq.unwrap()).await;
        assert_eq!(end["kind"], "done", "{end}");
        assert!(end.get("limit").is_none(), "{end}");
        let now = chrono::Utc::now().timestamp();
        let mine: Vec<_> = kept().into_iter().filter(|e| e.chat == chat).collect();
        assert_eq!(mine.len(), 1, "{mine:?}");
        assert_eq!(mine[0].why, "asked");
        assert!(mine[0].at.unwrap() >= now + crate::aside_resume::CONTINUE_MIN_SECS - 5);
        assert!(
            mine[0]
                .text
                .contains("You said what to do next: run 4 next")
        );
        // Review: it holds the server up only when it goes within 30 minutes
        // ("reset" is hours off here); a longer wait stays on disk.
        assert_eq!(
            host.aside_resume_waiting(),
            crate::aside_resume::keeps_up(mine[0].at, chrono::Utc::now().timestamp())
        );

        // A question into the thread before its time: the entry ends.
        mode("reply");
        let second = host
            .aside(&chat, ask("second", Some(first.thread)))
            .await
            .unwrap();
        assert_eq!(second.thread, first.thread);
        let (end, _) = ended(&mut rx, second.seq.unwrap()).await;
        assert_eq!(end["kind"], "done", "{end}");
        assert!(end.get("cut_off").is_none(), "{end}");
        assert!(kept().iter().all(|e| e.chat != chat));
        assert!(!host.aside_resume_waiting());

        // Item 1320: output that ends before its result — the phone's
        // sheet is told why, under what arrived.
        mode("cut");
        let cut = host
            .aside(&chat, ask("cut short", Some(first.thread)))
            .await
            .unwrap();
        let (end, _) = ended(&mut rx, cut.seq.unwrap()).await;
        assert_eq!(end["answer"], "half an answer", "{end}");
        assert!(
            end["cut_off"]
                .as_str()
                .is_some_and(|w| w.contains("ended before the reply finished")),
            "{end}"
        );

        // The usage limit: an entry timed for the reset, on the phone's card.
        mode("limit");
        let resets = chrono::Utc::now().timestamp() + 3600;
        std::fs::write(root.join("resets"), resets.to_string()).unwrap();
        let third = host
            .aside(&chat, ask("third", Some(first.thread)))
            .await
            .unwrap();
        let (end, _) = ended(&mut rx, third.seq.unwrap()).await;
        assert_eq!(end["limit"]["resets_at"], resets, "{end}");
        assert_eq!(
            end["limit"]["resume_at"],
            resets + RESUME_MARGIN_SECS,
            "{end}"
        );
        let entry = kept().into_iter().find(|e| e.chat == chat).unwrap();
        assert_eq!(entry.why, "limit");
        assert_eq!(entry.text, resume_message(&[]));

        // Continue before the reset: held, nothing asked.
        let held = host
            .aside(
                &chat,
                AsideRequest {
                    thread: Some(first.thread),
                    continue_limit: true,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(held.seq, None);
        assert_eq!(held.thread, first.thread);

        // Its time comes: the pause's message goes into the same thread.
        mode("reply");
        let k = (chat.clone(), entry.key.clone());
        let arm_no = lock(&host.aside_resumes).get(&k).unwrap().arm_no;
        host.arm_aside_resume(k.clone(), arm_no, 0);
        let start = Instant::now();
        let went = loop {
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "the continuation goes"
            );
            let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await
            else {
                continue;
            };
            let v: serde_json::Value = serde_json::from_str(&ev.payload).unwrap_or_default();
            if ev.name == "aside-event" && v["kind"] == "start" {
                break v;
            }
        };
        assert_eq!(went["thread"], first.thread, "{went}");
        assert_eq!(went["question"], resume_message(&[]).as_str(), "{went}");
        let (end, _) = ended(&mut rx, went["seq"].as_u64().unwrap()).await;
        assert_eq!(end["kind"], "done", "{end}");
        assert!(kept().iter().all(|e| e.chat != chat));
        assert!(!lock(&host.aside_resumes).contains_key(&k));
        let _ = std::fs::remove_dir_all(&root);
    }

    async fn ended(rx: &mut broadcast::Receiver<Event>, seq: u64) -> (serde_json::Value, String) {
        let start = Instant::now();
        let mut deltas = String::new();
        loop {
            assert!(start.elapsed() < Duration::from_secs(15), "the aside ends");
            let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await
            else {
                continue;
            };
            if ev.name != "aside-event" {
                continue;
            }
            let v: serde_json::Value = serde_json::from_str(&ev.payload).unwrap();
            if v["seq"] != seq {
                continue;
            }
            match v["kind"].as_str() {
                Some("delta") => deltas.push_str(v["text"].as_str().unwrap_or("")),
                // Item 1297d: the start comes first (`begun`), never an end.
                Some("start") => {}
                _ => return (v, deltas),
            }
        }
    }

    /// Item 1297d: the first `aside-event` for `seq` — its start.
    async fn begun(rx: &mut broadcast::Receiver<Event>, seq: u64) -> serde_json::Value {
        let start = Instant::now();
        loop {
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "the aside starts"
            );
            let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await
            else {
                continue;
            };
            if ev.name != "aside-event" {
                continue;
            }
            let v: serde_json::Value = serde_json::from_str(&ev.payload).unwrap();
            if v["seq"] == seq {
                return v;
            }
        }
    }

    /// Item 1297d: an aside asked here tells the phone its model at its
    /// start — the chat's pick, else the model its newest reply ran on.
    #[test]
    fn an_away_asides_start_names_the_model_it_runs_on() {
        let dir = std::env::temp_dir().join(format!("nightloom-1297d-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::start(&dir, ChatMode::Normal, ChatKind::Build).unwrap();
        assert_eq!(away_aside_model(None, &s), None, "nothing known");
        s.record_user("hi");
        s.record_assistant("claude-opus-4-7", Vec::new(), None, Default::default());
        assert_eq!(
            away_aside_model(None, &s).as_deref(),
            Some("claude-opus-4-7")
        );
        assert_eq!(
            away_aside_model(Some(""), &s).as_deref(),
            Some("claude-opus-4-7")
        );
        assert_eq!(
            away_aside_model(Some("sonnet"), &s).as_deref(),
            Some("sonnet")
        );
        let v = aside_start_event("c1", 2, 7, "why?", Some("sonnet"));
        assert_eq!(
            v,
            serde_json::json!({"kind": "start", "chat": "c1", "thread": 2, "seq": 7, "question": "why?", "model": "sonnet"})
        );
        assert!(
            aside_start_event("c1", 2, 7, "why?", None)
                .get("model")
                .is_none()
        );
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The spec's check: an aside asked on the server of a chat the Mac
    /// mirrored — its CLI session copied and rewritten, never the Mac's
    /// files touched — streams, is kept in the server's own thread file,
    /// comes down to the Mac in a pull and is merged once; a second pull
    /// adds nothing. A follow-up continues the thread; once the Mac's doc
    /// tells the exchanges the server lists each once.
    #[tokio::test]
    async fn an_aside_asked_on_the_server_comes_home_once() {
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let home = crate::project::config_dir().unwrap();
        let root = std::env::temp_dir().join(format!("nightloom-aside-{}", uuid::Uuid::new_v4()));
        let unfiled = root.join("unfiled").join("sessions");
        let workspace = root.join("ws");
        let claude = root.join("claude-projects");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(root.join("mode"), "reply").unwrap();

        // What a push from the Mac leaves: a no-project chat, the CLI
        // session its log names (under the Mac's folder), and its asides.
        let layout = crate::sync::Layout::new(&home);
        let sid = uuid::Uuid::new_v4().to_string();
        let mut mac_chat =
            Session::start(layout.unfiled_sessions(), ChatMode::Normal, ChatKind::Build).unwrap();
        mac_chat.record_user("asked on the mac");
        mac_chat.record_agent_session(AGENT, sid.clone());
        let chat = mac_chat.id.clone();
        drop(mac_chat);
        let mirrored_log = store::find_by_prefix(&layout.unfiled_sessions(), &chat).unwrap();
        let mac_cwd = "/Users/mac/code";
        let node = |uuid: &str, parent: Option<&str>, kind: &str, text: &str| {
            serde_json::json!({
                "parentUuid": parent, "isSidechain": false, "type": kind, "uuid": uuid,
                "timestamp": "2026-12-01T10:00:00.000Z", "userType": "external",
                "cwd": mac_cwd, "sessionId": sid,
                "version": crate::agent::cli_session::MEASURED_VERSION,
                "message": { "role": kind, "content": text },
            })
            .to_string()
        };
        let cli_text = format!(
            "{}\n{}\n",
            node("u1", None, "user", "asked on the mac"),
            node("a1", Some("u1"), "assistant", "answered on the mac")
        );
        let mirrored_cli = layout
            .claude()
            .join("-Users-mac-code")
            .join(format!("{sid}.jsonl"));
        std::fs::create_dir_all(mirrored_cli.parent().unwrap()).unwrap();
        std::fs::write(&mirrored_cli, &cli_text).unwrap();
        let mirror_ask = layout.unfiled_sessions().join("ask").join(&chat);
        let mac_doc = serde_json::json!({"v": 1, "past": [], "open": [
            {"quote": null, "uid": "macthread0001", "turns": [
                {"question": "first, on the mac", "answer": "the mac's answer", "error": null,
                 "cancelled": false, "at": "2026-12-01T10:00:00.000Z"}
            ]}
        ]});
        aside_store::write_asides(&mirror_ask, &mac_doc).unwrap();
        let log_before = std::fs::read(&mirrored_log).unwrap();

        let cfg = ServeConfig {
            binary: stand_in(&root),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled.clone(),
            home: home.clone(),
            unfiled_workspace: workspace.clone(),
            nightshift_root: None,
        };
        let host = ServeHost::new_with_claude(
            cfg,
            Registry::load_from(root.join("projects.json")),
            claude.clone(),
        );
        assert!(host.features().iter().any(|f| f == feature::ASIDE));
        let mut rx = host.events();

        // Asked: the 202 names the chat, the thread and the exchange.
        let started = host
            .aside(
                &chat,
                AsideRequest {
                    text: "and on the server?".into(),
                    thread: None,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(started.chat, chat);
        assert_eq!(started.thread, 1, "it continues the Mac's composer thread");
        let seq = started.seq.unwrap();
        // Item 1297d: the phone is told it started (it had only the 202).
        let start = begun(&mut rx, seq).await;
        assert_eq!(start["kind"], "start", "{start}");
        assert_eq!(start["chat"], chat.as_str(), "{start}");
        assert_eq!(start["thread"], 1, "{start}");
        assert_eq!(start["question"], "and on the server?", "{start}");
        let (end, deltas) = ended(&mut rx, seq).await;
        assert_eq!(end["kind"], "done", "{end}");
        assert_eq!(end["answer"], "hi from the stand-in");
        assert_eq!(deltas, "hi from the stand-in");
        // Item 1297c: the answer's figures ride its end (the phone's reply line).
        assert_eq!(end["usage"]["output_tokens"], 2, "{end}");
        assert_eq!(end["usage"]["input_tokens"], 3, "{end}");

        // It forked a copy of the Mac's session, rewritten for this
        // server's folder — saved now, the thread's own session (item
        // 1265); the Mac's files are byte for byte what they were.
        let args = std::fs::read_to_string(root.join("last-args")).unwrap();
        let state = layout.state();
        let copy: crate::sync::fork::AsideCopy = serde_json::from_slice(
            &std::fs::read(state.join("aside-cli").join(format!("{chat}.json"))).unwrap(),
        )
        .unwrap();
        assert!(copy.file.starts_with(&claude), "{}", copy.file.display());
        assert_ne!(copy.session, sid);
        for word in ["--resume", copy.session.as_str(), "--fork-session"] {
            assert!(args.lines().any(|l| l == word), "{word} in {args}");
        }
        assert!(
            !args.lines().any(|l| l == "--no-session-persistence"),
            "a pinned aside keeps its session: {args}"
        );
        // (The words go on stdin, not argv: `plan_aside`'s tests pin
        // them — the Mac's unpinned thread as text once, then his words.)
        assert!(end["notice"].is_null() && end["mid_turn"] == false, "{end}");
        // The thread keeps the session the CLI saved, and where it branched.
        let pin = aside_store::read_away(&aside_store::away_path(&layout.state(), &chat), &chat)
            .threads[0]
            .cli
            .clone()
            .expect("the thread's pin");
        assert_eq!(pin.session.as_deref(), Some("s-1"));
        assert_eq!(pin.base_session.as_deref(), Some(copy.session.as_str()));
        assert_eq!(pin.sync, Some(0), "the main chat has no finished reply");
        let rec = aside_store::read_requests(&aside_store::away_dir(&layout.state()).join(&chat));
        assert_eq!(rec.last().and_then(|r| r.mode.as_deref()), Some("pinned"));
        let copied = std::fs::read_to_string(&copy.file).unwrap();
        assert!(copied.contains(&workspace.to_string_lossy().into_owned()));
        assert!(!copied.contains(mac_cwd) && !copied.contains(&sid));
        assert_eq!(std::fs::read(&mirrored_log).unwrap(), log_before);
        assert_eq!(std::fs::read_to_string(&mirrored_cli).unwrap(), cli_text);
        assert_eq!(aside_store::read_asides(&mirror_ask), Some(mac_doc.clone()));

        // Listed to the phone after the Mac's exchange, in its thread.
        let rows = host.asides(&chat).await.unwrap();
        let told: Vec<(&str, &str)> = rows
            .iter()
            .map(|r| {
                (
                    r["question"].as_str().unwrap(),
                    r["answer"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            told,
            [
                ("first, on the mac", "the mac's answer"),
                ("and on the server?", "hi from the stand-in"),
            ]
        );
        assert!(
            rows.iter()
                .all(|r| r["thread"] == 1 && r["asking"] == false)
        );
        assert!(host.running().await.unwrap().asides.is_empty());
        assert_eq!(
            host.aside_cancel(&chat, seq).await.unwrap_err(),
            "that aside is not answering"
        );

        // Down to the Mac: merged once, and a second pull adds nothing.
        let token = "t0k3n".to_string();
        let server = Server::start_for_test(
            "127.0.0.1:0".parse().unwrap(),
            token.clone(),
            host.clone() as Arc<dyn Host>,
        )
        .await
        .unwrap();
        let client =
            crate::sync::Client::new(&format!("http://{}", server.addr()), &token).unwrap();
        let mac_sessions = root.join("mac").join("unfiled").join("sessions");
        std::fs::create_dir_all(&mac_sessions).unwrap();
        let mac_log = mac_sessions.join(format!("{chat}.jsonl"));
        std::fs::write(&mac_log, &log_before).unwrap();
        let mac = MacSide {
            projects: Vec::new(),
            unfiled_sessions: mac_sessions.clone(),
            claude_projects: root.join("mac").join("claude"),
            chat_dir: None,
            unfiled_cwd: root.join("mac"),
        };
        let away_file = mac_sessions.join("ask").join(&chat).join(AWAY_FILE);
        let mine =
            |pulled: &pull::AsidesPulled| pulled.chats.iter().filter(|c| **c == chat).count();
        let first = pull::asides(&client, &mac).await.unwrap();
        assert_eq!(mine(&first), 1, "{first:?}");
        let doc = aside_store::read_away(&away_file, &chat);
        assert_eq!(doc.threads.len(), 1);
        assert_eq!(doc.threads[0].continues.as_deref(), Some("macthread0001"));
        assert_eq!(doc.turn_count(), 1);
        let turn = doc.threads[0].turns[0].clone();
        assert_eq!(turn.question, "and on the server?");
        assert_eq!(turn.answer, "hi from the stand-in");
        assert!(turn.asking.is_none() && !turn.cancelled && turn.error.is_none());
        let bytes = std::fs::read(&away_file).unwrap();
        let second = pull::asides(&client, &mac).await.unwrap();
        assert_eq!(mine(&second), 0, "a second pull adds nothing: {second:?}");
        assert_eq!(std::fs::read(&away_file).unwrap(), bytes);
        assert_eq!(std::fs::read(&mac_log).unwrap(), log_before);

        // A follow-up from the phone continues the same thread on its own
        // saved session — no fork, no later chat turns, his words alone
        // (item 1265); the next pull brings just that exchange.
        let own = claude
            .join(crate::agent::cli_session::project_folder(&workspace))
            .join("s-1.jsonl");
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(&own, "{}\n").unwrap();
        let again = host
            .aside(
                &chat,
                AsideRequest {
                    text: "one more".into(),
                    thread: Some(1),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(again.thread, 1);
        let (end, _) = ended(&mut rx, again.seq.unwrap()).await;
        assert_eq!(end["kind"], "done", "{end}");
        let args = std::fs::read_to_string(root.join("last-args")).unwrap();
        let at = args
            .lines()
            .position(|l| l == "--resume")
            .expect("--resume");
        assert_eq!(args.lines().nth(at + 1), Some("s-1"), "{args}");
        assert!(!args.lines().any(|l| l == "--fork-session"), "{args}");
        assert_eq!(host.asides(&chat).await.unwrap().len(), 3);
        let third = pull::asides(&client, &mac).await.unwrap();
        assert_eq!(mine(&third), 1);
        let doc = aside_store::read_away(&away_file, &chat);
        assert_eq!((doc.threads.len(), doc.turn_count()), (1, 2));
        assert_eq!(doc.threads[0].turns[0], turn, "the first is as it was");
        assert_eq!(mine(&pull::asides(&client, &mac).await.unwrap()), 0);

        // The Mac folded them into its thread and sent its doc back: the
        // phone is told each exchange once, by the Mac's doc.
        let ids: Vec<String> = doc.threads[0].turns.iter().map(|t| t.id.clone()).collect();
        let folded = serde_json::json!({"v": 1, "past": [], "awaySeen": ids, "open": [
            {"quote": null, "uid": "macthread0001", "away": doc.threads[0].key, "turns": [
                {"question": "first, on the mac", "answer": "the mac's answer", "error": null, "cancelled": false},
                {"question": "and on the server?", "answer": "hi from the stand-in", "error": null, "cancelled": false, "awayId": ids[0]},
                {"question": "one more", "answer": "hi from the stand-in", "error": null, "cancelled": false, "awayId": ids[1]}
            ]}
        ]});
        aside_store::write_asides(&mirror_ask, &folded).unwrap();
        let rows = host.asides(&chat).await.unwrap();
        let qs: Vec<&str> = rows
            .iter()
            .map(|r| r["question"].as_str().unwrap())
            .collect();
        assert_eq!(qs, ["first, on the mac", "and on the server?", "one more"]);

        // A chat with no CLI session has nothing to ask beside.
        let mut bare = Session::start(&unfiled, ChatMode::Normal, ChatKind::Build).unwrap();
        bare.record_user("no session yet");
        let bare_id = bare.id.clone();
        drop(bare);
        let err = host
            .aside(
                &bare_id,
                AsideRequest {
                    text: "anything".into(),
                    thread: None,
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(err.contains("send a message first"), "{err}");

        // Item 1304: a chat compacted in place, no reply since, has no
        // session to fork — its aside starts a fresh one from the brief
        // (before, "send a message first").
        let mut compacted = Session::start(&unfiled, ChatMode::Normal, ChatKind::Build).unwrap();
        compacted.record_user("long talk");
        compacted.record_agent_session(AGENT, "before-compaction");
        compacted.record_hand_off("THE BRIEF".into(), 170_638, "compact");
        let compacted_id = compacted.id.clone();
        drop(compacted);
        let seeded = host
            .aside(
                &compacted_id,
                AsideRequest {
                    text: "what does this mean".into(),
                    thread: None,
                    ..Default::default()
                },
            )
            .await
            .expect("a compacted chat's aside is taken");
        let (end, _) = ended(&mut rx, seeded.seq.unwrap()).await;
        assert_eq!(end["kind"], "done", "{end}");
        assert_eq!(end["answer"], "hi from the stand-in");
        let args = std::fs::read_to_string(root.join("last-args")).unwrap();
        assert!(!args.lines().any(|l| l == "--resume"), "{args}");
        assert!(!args.lines().any(|l| l == "--fork-session"), "{args}");
        // Its follow-up, the chat still with no reply since its compaction:
        // the thread's own saved session (`s-1`, on disk from above),
        // unforked — before (full review 2026-12-16, M1) "send a message
        // first", the chat having no session of its own.
        let follow = host
            .aside(
                &compacted_id,
                AsideRequest {
                    text: "and then?".into(),
                    thread: Some(seeded.thread),
                    ..Default::default()
                },
            )
            .await
            .expect("the follow-up is taken");
        assert_eq!(follow.thread, seeded.thread);
        let (end, _) = ended(&mut rx, follow.seq.unwrap()).await;
        assert_eq!(end["kind"], "done", "{end}");
        assert_eq!(end["answer"], "hi from the stand-in");
        let args = std::fs::read_to_string(root.join("last-args")).unwrap();
        let at = args
            .lines()
            .position(|l| l == "--resume")
            .expect("--resume");
        assert_eq!(args.lines().nth(at + 1), Some("s-1"), "{args}");
        assert!(!args.lines().any(|l| l == "--fork-session"), "{args}");

        drop(server);
        let _ = std::fs::remove_file(&mirrored_log);
        let _ = std::fs::remove_dir_all(&mirror_ask);
        let _ = std::fs::remove_file(&mirrored_cli);
        let _ = std::fs::remove_file(aside_store::away_path(&state, &chat));
        let _ = std::fs::remove_dir_all(aside_store::away_dir(&state).join(&chat));
        let _ = std::fs::remove_file(state.join("aside-cli").join(format!("{chat}.json")));
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(all(test, unix))]
mod job_hold_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn host(root: &Path) -> Arc<ServeHost> {
        let unfiled = root.join("unfiled");
        let workspace = root.join("ws");
        std::fs::create_dir_all(&unfiled).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        let cfg = ServeConfig {
            binary: "/usr/bin/false".into(),
            model: None,
            hook_exe: None,
            assets: None,
            unfiled_dir: unfiled,
            home: root.to_path_buf(),
            unfiled_workspace: workspace,
            nightshift_root: None,
        };
        ServeHost::new(cfg, Registry::load_from(root.join("projects.json")))
    }

    /// Item 1043: a file the Mac's push wrote is told to the phones on
    /// this host as `synced`, so a chat open there re-reads itself.
    #[test]
    fn a_landed_sync_file_is_told_to_the_phones_as_synced() {
        let root = std::env::temp_dir().join(format!("nightloom-synced-{}", uuid::Uuid::new_v4()));
        let host = host(&root);
        let mut rx = host.events();
        host.sync()
            .expect("serve has a sync home")
            .landed("projects/p/sessions/c.jsonl");
        let ev = rx.try_recv().expect("an event");
        assert_eq!(ev.name, "synced");
        assert!(
            ev.payload.contains("projects/p/sessions/c.jsonl"),
            "{}",
            ev.payload
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 1120: a Codex chat is the Mac's alone — a phone's send to it
    /// here is refused in the one line, nothing is recorded, and its
    /// thread id is never a Claude Code `--resume`.
    #[tokio::test]
    async fn a_send_to_a_codex_chat_is_refused_and_its_thread_is_no_resume() {
        let root = std::env::temp_dir().join(format!("nightloom-codex-{}", uuid::Uuid::new_v4()));
        let host = host(&root);
        let mut session =
            Session::start(root.join("unfiled"), ChatMode::Normal, ChatKind::Build).unwrap();
        session.record_user("hello");
        session.record_agent_session(crate::codex::AGENT, "thread-1");
        let events = session.events().len();
        let chat = session.id.clone();
        let path = session.log_path().unwrap().to_path_buf();
        assert_eq!(host.spec_for(None, &session).resume, None);
        drop(session);

        let refused = host
            .send_with(
                Some(&chat),
                SendRequest {
                    text: "from the phone".into(),
                    ..SendRequest::default()
                },
            )
            .await
            .unwrap_err();
        assert_eq!(refused, crate::codex::PHONE_REFUSAL);
        assert!(!host.busy(), "no turn was claimed");
        assert_eq!(Session::load(&path).unwrap().events().len(), events);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 1125 wave 2: Away refuses a Gemini chat's send and aside in
    /// its one line, before anything is claimed or written.
    #[tokio::test]
    async fn a_send_or_an_aside_on_a_gemini_chat_away_is_refused_in_one_line() {
        let root = std::env::temp_dir().join(format!("nightloom-gemini-{}", uuid::Uuid::new_v4()));
        let host = host(&root);
        let mut session =
            Session::start(root.join("unfiled"), ChatMode::Normal, ChatKind::Build).unwrap();
        session.record_user("hello");
        session.record_agent_session(crate::gemini::AGENT, "S#1");
        let events = session.events().len();
        let chat = session.id.clone();
        let path = session.log_path().unwrap().to_path_buf();
        assert_eq!(host.spec_for(None, &session).resume, None);
        drop(session);
        let refused = host
            .send_with(
                Some(&chat),
                SendRequest {
                    text: "from the phone".into(),
                    ..SendRequest::default()
                },
            )
            .await
            .unwrap_err();
        assert_eq!(refused, crate::gemini::PHONE_REFUSAL);
        assert!(!host.busy(), "no turn was claimed");
        assert_eq!(Session::load(&path).unwrap().events().len(), events);
        let refused = host
            .ask_aside(
                &chat,
                AsideRequest {
                    text: "why?".into(),
                    thread: None,
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert_eq!(refused, crate::gemini::PHONE_REFUSAL);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 1121 wave 2 (d): an aside on a ChatGPT chat, asked on Away, is
    /// refused with Away's one line (it said "no Claude Code session to ask
    /// beside yet — send a message first", which sending could not fix).
    #[tokio::test]
    async fn an_aside_on_a_codex_chat_away_says_away_cannot_reach_chatgpt() {
        let root = std::env::temp_dir().join(format!("nightloom-codex-{}", uuid::Uuid::new_v4()));
        let host = host(&root);
        let mut session =
            Session::start(root.join("unfiled"), ChatMode::Normal, ChatKind::Build).unwrap();
        session.record_user("hello");
        session.record_agent_session(crate::codex::AGENT, "thread-1");
        let chat = session.id.clone();
        drop(session);
        let refused = host
            .ask_aside(
                &chat,
                AsideRequest {
                    text: "why?".into(),
                    thread: None,
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert_eq!(refused, crate::codex::PHONE_REFUSAL);
        assert!(
            refused.contains("Away") && refused.contains("Mac"),
            "{refused}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn prep(chat: Option<String>, read_only: bool) -> crate::jobs::Prep {
        crate::jobs::Prep {
            project: None,
            chat,
            title: "Check CI".into(),
            read_only,
            auto_hand_off: None,
            model: None,
            connectors: false,
            engine: None,
        }
    }

    fn log_of(root: &Path, chat: &str) -> PathBuf {
        root.join("unfiled").join(format!("{chat}.jsonl"))
    }

    /// The approval taken back after the Mac took the job's chat down: the
    /// chat's log is 0444 and still says Claude Code. The run must not fork
    /// that file (the send would, with the writers on): it goes on in a
    /// new chat of the server's own, held to the Chat policy, and the
    /// taken-down log stays byte-identical.
    #[tokio::test]
    async fn a_taken_down_jobs_chat_is_never_written_and_the_run_moves_to_a_held_chat() {
        let root = std::env::temp_dir().join(format!("nightloom-jobhold-{}", uuid::Uuid::new_v4()));
        let h = host(&root);
        let approved = h.job_prepare(prep(None, false)).await.unwrap();
        let log = log_of(&root, &approved);
        assert_eq!(Session::load(&log).unwrap().kind(), ChatKind::Build);
        // The Mac takes it down: read-only, and on the acked list.
        std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o444)).unwrap();
        let state = h.sync.layout().state();
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(
            state.join("acked.json"),
            serde_json::to_vec(&[&approved]).unwrap(),
        )
        .unwrap();
        assert!(h.sync.layout().needs_fork(&log));
        let before = std::fs::read(&log).unwrap();

        let next = h
            .job_prepare(prep(Some(approved.clone()), true))
            .await
            .unwrap();
        assert_ne!(next, approved, "a new chat of its own");
        let held = Session::load(log_of(&root, &next)).unwrap();
        assert_eq!(held.kind(), ChatKind::Chat);
        assert_eq!(held.declared_kind(), ChatKind::Build);
        assert!(
            h.spec_for(None, &held).chat_policy,
            "the run's spec carries the policy"
        );
        assert_eq!(
            std::fs::read(&log).unwrap(),
            before,
            "the Mac's chat untouched"
        );
        let _ = std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o644));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The server's own chat, writable: the kind goes on its log, read back.
    #[tokio::test]
    async fn the_servers_own_jobs_chat_is_held_and_released_on_its_log() {
        let root = std::env::temp_dir().join(format!("nightloom-jobhold-{}", uuid::Uuid::new_v4()));
        let h = host(&root);
        let chat = h.job_prepare(prep(None, true)).await.unwrap();
        let s = Session::load(log_of(&root, &chat)).unwrap();
        assert!(h.spec_for(None, &s).chat_policy);
        assert_eq!(
            h.job_prepare(prep(Some(chat.clone()), false))
                .await
                .unwrap(),
            chat
        );
        let s = Session::load(log_of(&root, &chat)).unwrap();
        assert!(!h.spec_for(None, &s).chat_policy, "approved: the writers");
        assert_eq!(
            h.job_prepare(prep(Some(chat.clone()), true)).await.unwrap(),
            chat
        );
        let s = Session::load(log_of(&root, &chat)).unwrap();
        assert!(h.spec_for(None, &s).chat_policy, "taken back");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 759, the away server's half: a held job's run (`spec_for`)
    /// carries the connector-write deny in its `--settings`, and the
    /// approved run does not.
    #[tokio::test]
    async fn a_held_jobs_run_refuses_connector_writes_on_the_away_server() {
        let root = std::env::temp_dir().join(format!("nightloom-jobhold-{}", uuid::Uuid::new_v4()));
        let h = host(&root);
        let denies = |spec: &crate::agent::AgentSpec| -> bool {
            let a = spec.args("hi");
            let Some(i) = a.iter().position(|x| x == "--settings") else {
                return false;
            };
            let v: serde_json::Value = serde_json::from_str(&a[i + 1]).unwrap();
            v["hooks"]["PreToolUse"].as_array().is_some_and(|pre| {
                pre.iter()
                    .any(|e| e["matcher"] == crate::agent::connector_writes::MATCHER)
            })
        };
        let chat = h.job_prepare(prep(None, true)).await.unwrap();
        let s = Session::load(log_of(&root, &chat)).unwrap();
        assert!(denies(&h.spec_for(None, &s)), "held: refused");
        h.job_prepare(prep(Some(chat.clone()), false))
            .await
            .unwrap();
        let s = Session::load(log_of(&root, &chat)).unwrap();
        assert!(!denies(&h.spec_for(None, &s)), "approved: the writers");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Item 1265: how a phone question in a thread is pinned on the away server.
#[cfg(test)]
mod aside_pin_plan_tests {
    use super::*;
    use crate::aside_store::{AwayCli, MainTurn};

    fn turns(n: usize) -> Vec<MainTurn> {
        (1..=n)
            .map(|i| MainTurn {
                user: format!("main {i}"),
                reply: format!("reply {i}"),
            })
            .collect()
    }

    fn ask(own: Option<AwayCli>, prior: usize, add: bool) -> AsideAsk {
        AsideAsk {
            question: "and then?".into(),
            quote: None,
            parent: None,
            prior: (0..prior)
                .map(|i| (format!("q{i}"), format!("a{i}")))
                .collect(),
            unheard: Vec::new(),
            own,
            mac: None,
            turns: turns(15),
            main_tokens: 149_000,
            add_updates: add,
        }
    }

    fn pinned(sync: u64) -> AwayCli {
        AwayCli {
            session: Some("aside-1".into()),
            base_session: Some("chat-1".into()),
            base_at: Some("r10".into()),
            base_tokens: Some(133_000),
            sync: Some(sync),
        }
    }

    const NEVER: &dyn Fn(&str) -> bool = &|_| false;

    /// A follow-up on the thread's own session sends his words alone — no
    /// main turns, no carried thread — unless he ticked the updates.
    #[test]
    fn a_follow_up_sends_his_words_alone_unless_he_adds_updates() {
        let p = plan_aside(&ask(Some(pinned(10)), 2, false), Some("chat-2"), NEVER);
        assert_eq!(p.text, "and then?");
        assert_eq!(p.req.session.as_deref(), Some("aside-1"));
        assert_eq!(p.req.base_at.as_deref(), Some("r10"));
        assert_eq!(p.req.updates, None);
        assert_eq!(p.sync, 10, "nothing added: the thread stays where it was");
        assert!(
            p.req.carry.as_deref().unwrap().contains("q1"),
            "the re-fork text carries the thread"
        );
        assert_eq!(
            (p.req.main_tokens, p.req.base_tokens),
            (Some(149_000), Some(133_000))
        );

        let p = plan_aside(&ask(Some(pinned(10)), 2, true), Some("chat-2"), NEVER);
        assert!(
            p.text
                .starts_with("Meanwhile in the main chat — replies 11–15:")
        );
        assert!(p.text.ends_with("\n\nand then?"));
        assert!(!p.text.contains("main 10"));
        assert_eq!(p.req.updates, Some(5));
        assert_eq!(p.sync, 15, "after updates the thread holds every reply");
        let carry = p.req.carry.unwrap();
        assert!(carry.find("q1").unwrap() < carry.find("replies 11–15").unwrap());
    }

    /// Ticked with nothing new, or with the main chat rewound below the
    /// thread's point: nothing is added, and the point is clamped.
    #[test]
    fn nothing_new_adds_nothing() {
        let p = plan_aside(&ask(Some(pinned(15)), 1, true), None, NEVER);
        assert_eq!(
            (p.text.as_str(), p.req.updates, p.sync),
            ("and then?", None, 15)
        );
        let p = plan_aside(&ask(Some(pinned(20)), 1, true), None, NEVER);
        assert_eq!(
            (p.text.as_str(), p.req.updates, p.sync),
            ("and then?", None, 15)
        );
    }

    /// A new thread forks the chat where it stands: his words, its point
    /// the main chat's replies now, its stem the main context now.
    #[test]
    fn a_new_thread_branches_where_the_chat_stands() {
        let p = plan_aside(&ask(None, 0, true), Some("chat-2"), NEVER);
        assert_eq!(p.text, "and then?");
        assert_eq!(p.req.session, None);
        assert_eq!(p.req.base_session, None);
        assert_eq!(p.req.updates, None, "a new thread has every reply already");
        assert_eq!(p.sync, 15);
        assert_eq!(p.base_tokens, Some(149_000));
    }

    /// A thread the Mac pinned forks the chat here at the Mac's branch
    /// point when this host's history holds it (the thread as text once);
    /// else it starts from the chat as it stands, and says so.
    #[test]
    fn a_thread_the_mac_pinned_keeps_its_branch_point_here() {
        let mut a = ask(None, 2, false);
        a.mac = Some(AwayCli {
            session: Some("mac-aside".into()),
            base_session: Some("mac-chat".into()),
            base_at: Some("r10".into()),
            base_tokens: Some(133_000),
            sync: Some(10),
        });
        let known: &dyn Fn(&str) -> bool = &|at| at == "r10";
        let p = plan_aside(&a, Some("copy-1"), known);
        assert_eq!(p.req.base_session.as_deref(), Some("copy-1"));
        assert_eq!(p.req.base_at.as_deref(), Some("r10"));
        assert_eq!(p.req.session, None);
        assert!(p.text.contains("q1") && p.text.ends_with("and then?"));
        assert_eq!(p.sync, 10);
        assert!(p.notice.is_none());

        let p = plan_aside(&a, Some("copy-1"), NEVER);
        assert_eq!(p.req.base_session, None);
        assert_eq!(p.sync, 15);
        assert_eq!(p.notice.as_deref(), Some(ON_AWAY));
        assert!(p.text.contains("q1"));

        // A thread from before 1265 (the Mac never pinned it): from the
        // chat as it stands, the thread as text, and no notice.
        a.mac = None;
        let p = plan_aside(&a, Some("copy-1"), known);
        assert!(p.notice.is_none() && p.text.contains("q1"));
    }
}
