//! The away server's half of [`crate::fly_warm`] (nightshift item 1063b):
//! it keeps the kits the Mac sent, and while the Mac is silent runs each
//! one's keep-warm schedule with the unmodified `claude` CLI.
//!
//! **Where things are kept** (`<home>/warm/`, written here only):
//!
//! ```text
//! kits/<chat>/kit.json       the kit as the Mac sent it
//! kits/<chat>/state.json     last read, missed, why it is refused
//! kits/<chat>/pings.jsonl    one line per ping sent here (keep-warm.jsonl's shape)
//! kits/<chat>/session.jsonl  the chat's CLI session file
//! blobs/<sha256>             every other kit file, by its content
//! stubs/<chat>/<name>        that kit's MCP recordings, staged for a ping
//! stopped.json               every ping here is stopped, and why
//! ```
//!
//! Config, folder and stub files are kept **by content** (`blobs/`), not
//! by path: two chats' kits can name different bytes for one path (each
//! chat's `.claude.json` carries its own folder's stubs; a memory file
//! changes between replies), and a path-keyed store would run one chat's
//! ping with another's file. A blob no kit names is removed
//! ([`FlyWarm::sweep`]).
//!
//! **A ping.** [`FlyWarm::tick`] asks [`crate::keep_warm::step`] with the
//! kit's own policy, hold and switch — the Mac's rule, not a copy of it.
//! When a ping is due and the Mac has been silent for
//! [`crate::fly_warm::AWAY_AFTER_MS`] — or, whatever the Mac's presence,
//! once the hour's last call ([`LAST_CALL_MS`], item 1196) comes with no
//! claim from the Mac — the kit's files are staged at the
//! Mac's own paths (`HOME` and the chat's folder: T1 measured that the
//! request's prefix holds them), and the kit's command line runs. Its line
//! goes to `pings.jsonl`, for the Mac to pull.
//!
//! **It refuses rather than guesses.** No ping when the server's switch is
//! off ([`ENABLE_ENV`]), when its CLI version differs from the kit's (the
//! request would not match and would rewrite the whole cache), when its
//! clock is in another time zone than the Mac's (the sleep rule counts his
//! local hours), when the image was built for another home, when a file is
//! missing, or when the Mac did not vouch for the kit's config and stubs.
//! The refusal is worked out again at every look ([`FlyWarm::refusal`]),
//! so a file that arrives late or a redeploy lifts it, and a kit that
//! would be refused never keeps the machine up.
//! **One miss stops everything** ([`FlyWarm::stopped`]): a ping that read
//! under half its context means this server's requests do not match the
//! Mac's, and every further ping would pay for a rebuild — so none is sent
//! for any chat until he switches the Fly half on again.
//!
//! **The machine** stays up only while a kit still has a ping to come
//! ([`FlyWarm::keeps_up`], beside item 781's idle rule): the Mac can close
//! at any second without saying so, and nothing else would wake the
//! server in time.

use crate::fly_warm::{AWAY_AFTER_MS, FileKind, Here, HereKit, Kit, KitFile, STUBS_SLOT};
use crate::keep_warm::{self, PingLine, PingResult, Step};
use crate::sync::manifest::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// The server's own switch: `1` and it accepts kits and pings; anything
/// else and every warm route answers "off".
pub const ENABLE_ENV: &str = "NIGHTLOOM_FLY_WARM";
/// The Mac home the image was built with (`deploy/Dockerfile`'s
/// `MAC_HOME`): pings run with it as `HOME`.
pub const HOME_ENV: &str = "NIGHTLOOM_FLY_WARM_HOME";
/// The most the kits may take on the volume, megabytes.
pub const MAX_MB_ENV: &str = "NIGHTLOOM_FLY_WARM_MAX_MB";
const DEFAULT_MAX_MB: u64 = 400;
/// `<home>/warm`.
pub const DIR: &str = "warm";
/// What a ping's process always takes from the server, never from a kit.
pub const SERVER_ENV: &[&str] = &[
    "PATH",
    "NIGHTLOOM_HOME",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
];
/// The longest one ping may run.
const PING_WALL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone)]
pub struct Config {
    pub enabled: bool,
    pub mac_home: Option<PathBuf>,
    /// The `claude` binary.
    pub binary: String,
    pub max_bytes: u64,
}

impl Config {
    pub fn from_env(binary: &str) -> Self {
        Self {
            enabled: std::env::var(ENABLE_ENV).is_ok_and(|v| v.trim() == "1"),
            mac_home: std::env::var(HOME_ENV)
                .ok()
                .map(|h| h.trim().to_string())
                .filter(|h| !h.is_empty())
                .map(PathBuf::from),
            binary: binary.to_string(),
            max_bytes: std::env::var(MAX_MB_ENV)
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
                .unwrap_or(DEFAULT_MAX_MB)
                * 1024
                * 1024,
        }
    }
}

/// A ping ready to run: the kit's files are in place.
#[derive(Debug, Clone)]
pub struct Staged {
    pub binary: String,
    pub cwd: PathBuf,
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub env_remove: Vec<String>,
    pub session_file: PathBuf,
}

pub type PingFuture = Pin<Box<dyn Future<Output = Result<PingResult, String>> + Send>>;
/// What sends a staged ping: the CLI ([`run_cli`]), or a test's fake.
pub type Pinger = Arc<dyn Fn(Staged, CancellationToken) -> PingFuture + Send + Sync>;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KitState {
    /// When the cache was last read, by the Mac (as it told) or here.
    #[serde(default)]
    pub touched_ms: Option<i64>,
    #[serde(default)]
    pub missed: bool,
    /// Why this kit is not pinged, when it is not.
    #[serde(default)]
    pub refused: Option<String>,
    /// Item 1196: when the Mac's claim was answered yes ([`FlyWarm::claim`]).
    /// It holds this server's ping back only until the hour's last call
    /// ([`LAST_CALL_MS`] after the last read): a claim whose ping never
    /// read (the Mac slept or its ping failed) no longer strands the chat.
    #[serde(default)]
    pub claimed_ms: Option<i64>,
}

/// Item 1196: this long after the cache's last read a ping still owed is
/// sent from here **whether or not the Mac looks present** — two minutes
/// before the hour the entry lives. Waiting for [`AWAY_AFTER_MS`] of
/// silence let a Mac that went quiet at 58.7 minutes without pinging leave
/// the first ping here at ~61 (the 12-05 hand-over's timing in the item).
/// A Mac that pings itself claims first, which moves this; a claim while
/// this ping runs is refused, so there is still one writer.
pub const LAST_CALL_MS: i64 = keep_warm::TTL_MS - 2 * 60_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Stopped {
    why: String,
    at_ms: i64,
}

/// Why a kit or a file was not taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refuse {
    /// The server's switch is off.
    Off,
    /// The request is wrong (a path, a hash, an unknown kit).
    Bad(String),
    /// No room on the volume.
    Full(String),
}

impl std::fmt::Display for Refuse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Off => write!(
                f,
                "keeping Mac chats warm is off on this server ({ENABLE_ENV})"
            ),
            Self::Bad(s) | Self::Full(s) => f.write_str(s),
        }
    }
}

pub struct FlyWarm {
    home: PathBuf,
    cfg: Config,
    pinger: Pinger,
    /// The server's `claude --version`, asked once.
    version: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    version_cache: Mutex<Option<Option<String>>>,
    /// This server's offset from UTC at a moment, seconds east.
    offset: Arc<dyn Fn(i64) -> i32 + Send + Sync>,
    flying: Mutex<HashMap<String, CancellationToken>>,
    /// Item 1196: the chats in `flying` sent at the hour's last call — the
    /// Mac's heartbeat does not cancel them (the cache would lapse).
    last_calls: Mutex<std::collections::HashSet<String>>,
    /// Review fix 7: each compaction's token, cancelled by the Mac's
    /// heartbeat (the chat is the Mac's again) or the ledger's wall.
    compacting: Mutex<HashMap<String, CancellationToken>>,
    /// One writer at a time on the files under `warm/`.
    files: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn chat_ok(chat: &str) -> bool {
    !chat.is_empty()
        && chat.len() <= 128
        && chat.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn segment_ok(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', '\0'])
}

/// A kit file's path: relative, `/`-separated, no `.` or `..` segment.
/// Unlike [`crate::sync::manifest::safe_rel`] a segment may start with a
/// dot — a kit is mostly `.claude/…` — so this is checked here, and every
/// path made from one stays under the folder it is joined to.
pub fn kit_rel(rel: &str) -> bool {
    !rel.is_empty()
        && rel.len() <= 1024
        && !rel.starts_with('/')
        && !rel.contains(['\\', '\0'])
        && rel.split('/').all(segment_ok)
}

/// A stub's name: `<hex>.jsonl`, one segment.
fn stub_rel(rel: &str) -> bool {
    rel.strip_suffix(".jsonl")
        .is_some_and(|h| !h.is_empty() && h.len() <= 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Whether a home file may be kept: his Claude Code config (`.claude/…`,
/// `.claude.json`), Nightloom's vault, and a `CLAUDE.md` of a folder
/// above the chat's (the CLI loads every one up to the root) — never a
/// token or credentials file.
pub fn home_allowed(rel: &str) -> bool {
    if !kit_rel(rel) {
        return false;
    }
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let under = rel == ".claude.json"
        || rel.starts_with(".claude/")
        || rel.starts_with(".nightloom/knowledge/")
        || name == "CLAUDE.md"
        || name == "CLAUDE.local.md";
    under && !secret_name(rel) && !cli_state(rel)
}

/// A path any of whose names looks like a token, credential or key file.
pub fn secret_name(rel: &str) -> bool {
    rel.split('/').any(|seg| {
        let s = seg.to_ascii_lowercase();
        s == "oauth-token"
            || s.contains("credentials")
            || s.contains("token")
            || s.contains("secret")
            || s == ".env"
            || s.starts_with(".env.")
            || s.ends_with(".env")
            || s.ends_with(".pem")
            || s.ends_with(".key")
            // Review fix 2: key and login files the words above miss.
            || s.ends_with(".p12")
            || s.ends_with(".pfx")
            || matches!(
                s.as_str(),
                ".npmrc" | ".netrc" | ".pgpass" | "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519"
            )
    })
}

/// Review fix 2: the CLI's own state under `~/.claude` (raw backups of
/// `.claude.json`, shell snapshots with his environment, every chat's
/// transcripts and prompts) — never config; of `projects/` only a
/// project's `memory/` is. A home path only (a folder of the chat's may
/// have a `projects/` of its own).
fn cli_state(rel: &str) -> bool {
    let segs: Vec<&str> = rel.split('/').collect();
    rel == ".claude/history.jsonl"
        || (segs.first() == Some(&".claude")
            && segs.len() > 2
            && (matches!(
                segs[1],
                "backups"
                    | "shell-snapshots"
                    | "session-env"
                    | "file-history"
                    | "paste-cache"
                    | "debug"
                    | "ide"
                    | "todos"
                    | "sessions"
            ) || (segs[1] == "projects" && segs.get(3) != Some(&"memory"))))
}

/// Whether a file of the chat's folder may be kept: never a token or
/// credentials file (the Mac's own rule, `fly_warm_env`), and — when the
/// chat's folder is his home itself — only what [`home_allowed`] takes or
/// a file at the folder's top (its `CLAUDE.md`, `.mcp.json`): a `Work`
/// file must not reach a home path the `Home` rule refuses.
pub fn work_allowed(rel: &str, folder_is_home: bool) -> bool {
    if !kit_rel(rel) || secret_name(rel) {
        return false;
    }
    !folder_is_home || home_allowed(rel) || !rel.contains('/')
}

fn local_offset(now_ms: i64) -> i32 {
    use chrono::{Local, Offset, TimeZone};
    Local
        .timestamp_millis_opt(now_ms)
        .single()
        .map_or(0, |t| t.offset().fix().local_minus_utc())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension("warm.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

/// Copy `src` to `dst` unless `dst` already holds those bytes. The session
/// file (large, one per kit) is judged by length and age; every other file
/// by its hash — two versions of a config file can be the same length.
fn stage_file(src: &Path, dst: &Path, f: &KitFile) -> std::io::Result<()> {
    let s = std::fs::metadata(src)?;
    let same = match f.kind {
        FileKind::Session => std::fs::metadata(dst)
            .is_ok_and(|d| d.len() == s.len() && d.modified().ok() >= s.modified().ok()),
        _ => std::fs::read(dst).is_ok_and(|b| sha256_hex(&b) == f.sha256),
    };
    if same {
        return Ok(());
    }
    if let Some(p) = dst.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::copy(src, dst).map(|_| ())
}

impl FlyWarm {
    /// The server over `home` (the Nightloom home), sending real pings.
    pub fn new(home: impl Into<PathBuf>, cfg: Config) -> Self {
        let binary = cfg.binary.clone();
        Self {
            home: home.into(),
            cfg,
            pinger: Arc::new(|staged, cancel| Box::pin(run_cli(staged, cancel))),
            version: Arc::new(move || {
                crate::cli_update::installed_version(
                    Path::new(&crate::agent::resolve_binary(&binary)),
                    None,
                )
            }),
            version_cache: Mutex::new(None),
            offset: Arc::new(local_offset),
            flying: Mutex::default(),
            last_calls: Mutex::default(),
            compacting: Mutex::default(),
            files: Mutex::default(),
        }
    }

    /// A test's server: its own pinger, CLI version and clock offset.
    pub fn with_fakes(mut self, pinger: Pinger, version: Option<String>, offset_s: i32) -> Self {
        self.pinger = pinger;
        self.version = Arc::new(move || version.clone());
        self.offset = Arc::new(move |_| offset_s);
        self
    }

    pub fn enabled(&self) -> bool {
        self.cfg.enabled
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    /// The `claude` binary this server runs (`serve --claude`'s).
    pub fn binary(&self) -> &str {
        &self.cfg.binary
    }

    /// A new compaction's token for `chat` (an older one is cancelled).
    pub(crate) fn compaction_token(&self, chat: &str) -> CancellationToken {
        let t = CancellationToken::new();
        if let Some(old) = lock(&self.compacting).insert(chat.to_string(), t.clone()) {
            old.cancel();
        }
        t
    }

    fn root(&self) -> PathBuf {
        self.home.join(DIR)
    }

    /// `<home>/warm/kits/<chat>`.
    pub fn kit_dir(&self, chat: &str) -> PathBuf {
        self.root().join("kits").join(chat)
    }

    /// Where a kit's file is kept on the volume.
    pub fn stored(&self, chat: &str, f: &KitFile) -> PathBuf {
        match f.kind {
            FileKind::Session => self.kit_dir(chat).join("session.jsonl"),
            FileKind::Home | FileKind::Work | FileKind::Stub => {
                self.root().join("blobs").join(&f.sha256)
            }
        }
    }

    /// Remove every blob no kit names (after a kit went or was replaced).
    /// The kits are read under the lock: a kit accepted while this runs
    /// (its blobs still to come) is either seen or written after.
    fn sweep(&self) {
        let _g = lock(&self.files);
        let named: std::collections::HashSet<String> = self
            .kits()
            .into_iter()
            .flat_map(|k| k.files.into_iter().map(|f| f.sha256))
            .collect();
        let Ok(rd) = std::fs::read_dir(self.root().join("blobs")) else {
            return;
        };
        for e in rd.flatten() {
            if !named.contains(e.file_name().to_string_lossy().as_ref()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    fn has(&self, chat: &str, f: &KitFile) -> bool {
        let path = self.stored(chat, f);
        std::fs::metadata(&path).is_ok_and(|m| m.len() == f.len)
            && std::fs::read(&path).is_ok_and(|b| sha256_hex(&b) == f.sha256)
    }

    pub(crate) fn present(&self, chat: &str, f: &KitFile) -> bool {
        std::fs::metadata(self.stored(chat, f)).is_ok_and(|m| m.len() == f.len)
    }

    pub fn kit(&self, chat: &str) -> Option<Kit> {
        let text = std::fs::read_to_string(self.kit_dir(chat).join("kit.json")).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Every kit held, by chat id.
    pub fn kits(&self) -> Vec<Kit> {
        let Ok(rd) = std::fs::read_dir(self.root().join("kits")) else {
            return Vec::new();
        };
        let mut kits: Vec<Kit> = rd
            .flatten()
            .filter_map(|e| self.kit(&e.file_name().to_string_lossy()))
            .collect();
        kits.sort_by(|a, b| a.chat.cmp(&b.chat));
        kits
    }

    pub fn state(&self, chat: &str) -> KitState {
        std::fs::read_to_string(self.kit_dir(chat).join("state.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// `kit` is still the one held (not replaced, not released).
    fn holds(&self, kit: &Kit) -> bool {
        self.kit(&kit.chat).as_ref() == Some(kit)
    }

    /// Write `st` as `kit`'s state — only while `kit` is still the one
    /// held: a look that began before a newer kit (or a release) must not
    /// write the old kit's state over the new one's, or make a released
    /// chat's folder again. Call with the `files` lock held.
    fn write_state_of(&self, kit: &Kit, st: &KitState) -> bool {
        if !self.holds(kit) {
            return false;
        }
        serde_json::to_string(st).is_ok_and(|text| {
            write_atomic(&self.kit_dir(&kit.chat).join("state.json"), text.as_bytes()).is_ok()
        })
    }

    fn save_state_of(&self, kit: &Kit, st: &KitState) -> bool {
        let _g = lock(&self.files);
        self.write_state_of(kit, st)
    }

    pub fn pings(&self, chat: &str) -> Vec<PingLine> {
        std::fs::read_to_string(self.kit_dir(chat).join("pings.jsonl"))
            .map(|t| {
                t.lines()
                    .filter_map(|l| serde_json::from_str(l).ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Call with the `files` lock held, `chat`'s kit known to be held.
    fn append_ping(&self, chat: &str, line: &PingLine) {
        use std::io::Write as _;
        let dir = self.kit_dir(chat);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("pings.jsonl"))
            && let Ok(text) = serde_json::to_string(line)
        {
            let _ = writeln!(f, "{text}");
        }
    }

    /// Why every ping here is stopped, when it is.
    pub fn stopped(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.root().join("stopped.json")).ok()?;
        serde_json::from_str::<Stopped>(&text).ok().map(|s| s.why)
    }

    /// Call with the `files` lock held.
    fn write_stop(&self, why: &str, now: i64) {
        let s = Stopped {
            why: why.to_string(),
            at_ms: now,
        };
        if let Ok(text) = serde_json::to_string(&s) {
            let _ = write_atomic(&self.root().join("stopped.json"), text.as_bytes());
        }
    }

    /// The server's CLI version, asked once per process — once it is
    /// read: a failed read is asked again at the next look, so the
    /// refusal it causes lifts by itself.
    pub fn cli_version(&self) -> Option<String> {
        if let Some(v) = lock(&self.version_cache).clone().flatten() {
            return Some(v);
        }
        // Asked without the lock: `claude --version` can take seconds.
        let v = (self.version)();
        if v.is_some() {
            *lock(&self.version_cache) = Some(v.clone());
        }
        v
    }

    fn check_kit(&self, kit: &Kit) -> Result<(), Refuse> {
        let bad = |s: &str| Err(Refuse::Bad(s.to_string()));
        if !chat_ok(&kit.chat) {
            return bad("not a chat id");
        }
        if !segment_ok(&kit.session_id) || !segment_ok(&kit.session_dir) {
            return bad("not a session id");
        }
        let home = Path::new(&kit.home);
        let work = Path::new(&kit.workspace);
        let plain = |p: &Path| {
            p.is_absolute()
                && p.components().all(|c| {
                    matches!(
                        c,
                        std::path::Component::RootDir | std::path::Component::Normal(_)
                    )
                })
        };
        if !plain(home) || !plain(work) || !work.starts_with(home) {
            return bad("the chat's folder must be a plain path under the Mac's home");
        }
        let mut sessions = 0;
        let mut names = std::collections::HashSet::new();
        for f in &kit.files {
            // Two entries for one path would stage whichever came last.
            if !names.insert((f.kind, f.rel.as_str())) {
                return bad("a kit names one file twice");
            }
            if !kit_rel(&f.rel)
                || f.sha256.len() != 64
                || !f.sha256.chars().all(|c| c.is_ascii_hexdigit())
            {
                return bad("a kit file's path or hash is malformed");
            }
            match f.kind {
                FileKind::Session => {
                    sessions += 1;
                    if f.rel != format!("{}.jsonl", kit.session_id) {
                        return bad("the session file is not the kit's session");
                    }
                }
                FileKind::Home if !home_allowed(&f.rel) => {
                    return Err(Refuse::Bad(format!(
                        "{} is not a config file this server keeps",
                        f.rel
                    )));
                }
                FileKind::Stub if !stub_rel(&f.rel) => {
                    return bad("a stub's name is not <hash>.jsonl");
                }
                FileKind::Work if !work_allowed(&f.rel, work == home) => {
                    return Err(Refuse::Bad(format!(
                        "{} is not a file of the chat's folder this server keeps",
                        f.rel
                    )));
                }
                _ => {}
            }
        }
        if sessions != 1 {
            return bad("a kit carries exactly one session file");
        }
        Ok(())
    }

    /// Take the Mac's kit. The answer is the files still to send. A kit
    /// for a newer reply replaces the old one and starts its state again;
    /// one for the same reply (sent again after a Mac ping, or when he
    /// switched the Fly half on) keeps the later read and a miss; one the
    /// Mac made before the kit held is refused (two pushes crossed).
    /// `rearm` lifts a stop, and a miss with it.
    pub fn accept(&self, kit: Kit, rearm: bool) -> Result<Vec<KitFile>, Refuse> {
        if !self.cfg.enabled {
            return Err(Refuse::Off);
        }
        self.check_kit(&kit)?;
        // Review fix 6: what is needed is worked out under the lock a sweep
        // takes — else a blob seen here could be swept (another chat
        // released) before this kit names it, and never be asked for.
        let g = lock(&self.files);
        let need: Vec<KitFile> = kit
            .files
            .iter()
            .filter(|f| !self.has(&kit.chat, f))
            .cloned()
            .collect();
        // What arrives, once per stored file; a session copy replaces the
        // one this chat holds.
        let mut coming: HashMap<PathBuf, u64> = HashMap::new();
        for f in &need {
            coming.insert(self.stored(&kit.chat, f), f.len);
        }
        let replaced: u64 = coming
            .keys()
            .map(|p| std::fs::metadata(p).map_or(0, |m| m.len()))
            .sum();
        let coming: u64 = coming.values().sum();
        let held = dir_size(&self.root()).saturating_sub(replaced);
        if held + coming > self.cfg.max_bytes {
            return Err(Refuse::Full(format!(
                "no room for this chat's kit on the server ({} MB held, {} MB to come, {} MB allowed)",
                held >> 20,
                coming >> 20,
                self.cfg.max_bytes >> 20
            )));
        }
        let old = self.kit(&kit.chat);
        let same_reply = old.as_ref().is_some_and(|o| {
            o.reply.sent_ms == kit.reply.sent_ms && o.session_id == kit.session_id
        });
        if old.as_ref().is_some_and(|o| kit.pushed_ms < o.pushed_ms) {
            return Err(Refuse::Bad(
                "the server holds a kit the Mac made later for this chat".into(),
            ));
        }
        // A ping of the old kit must not land on the new one's state.
        if let Some(c) = lock(&self.flying).remove(&kit.chat) {
            c.cancel();
        }
        if rearm {
            let _ = std::fs::remove_file(self.root().join("stopped.json"));
        }
        let dir = self.kit_dir(&kit.chat);
        let text = serde_json::to_string(&kit).map_err(|e| Refuse::Bad(e.to_string()))?;
        let st = if same_reply {
            let was = self.state(&kit.chat);
            KitState {
                touched_ms: was.touched_ms.max(kit.touched_ms),
                missed: was.missed && !rearm,
                refused: None,
                claimed_ms: was.claimed_ms,
            }
        } else {
            KitState {
                touched_ms: kit.touched_ms,
                ..KitState::default()
            }
        };
        write_atomic(&dir.join("kit.json"), text.as_bytes())
            .map_err(|e| Refuse::Bad(format!("could not keep the kit: {e}")))?;
        if let Ok(text) = serde_json::to_string(&st) {
            let _ = write_atomic(&dir.join("state.json"), text.as_bytes());
        }
        drop(g);
        self.sweep();
        Ok(need)
    }

    /// Take one file of a kit: it must be one the kit names, with the hash
    /// it names.
    pub fn put(
        &self,
        chat: &str,
        kind: FileKind,
        rel: &str,
        sha256: &str,
        bytes: &[u8],
    ) -> Result<(), Refuse> {
        if !self.cfg.enabled {
            return Err(Refuse::Off);
        }
        if !chat_ok(chat) {
            return Err(Refuse::Bad("not a chat id".into()));
        }
        if sha256_hex(bytes) != sha256 || self.kit(chat).is_none() {
            // Checked before the lock (hashing a big file takes a while),
            // and again under it.
            return Err(Refuse::Bad(
                "no kit for this chat, or the file does not match its hash".into(),
            ));
        }
        let _g = lock(&self.files);
        // The kit is read under the lock: one released or replaced since
        // must not have its folder made again or a file it no longer names.
        let kit = self
            .kit(chat)
            .ok_or_else(|| Refuse::Bad("no kit for this chat".into()))?;
        let f = kit
            .files
            .iter()
            .find(|f| f.kind == kind && f.rel == rel && f.sha256 == sha256)
            .ok_or_else(|| Refuse::Bad("the kit names no such file".into()))?;
        if bytes.len() as u64 != f.len {
            return Err(Refuse::Bad("the file does not match its hash".into()));
        }
        let dst = self.stored(chat, f);
        // The cap holds for what arrives, not only for what a kit said
        // would: two kits accepted back to back each fit alone.
        let existing = std::fs::metadata(&dst).map_or(0, |m| m.len());
        let held = dir_size(&self.root()).saturating_sub(existing);
        if held + f.len > self.cfg.max_bytes {
            return Err(Refuse::Full(format!(
                "no room for {} on the server ({} MB held, {} MB allowed)",
                f.rel,
                held >> 20,
                self.cfg.max_bytes >> 20
            )));
        }
        write_atomic(&dst, bytes).map_err(|e| Refuse::Bad(format!("could not keep the file: {e}")))
    }

    /// The Mac's own ping read the cache: the schedule here counts from it.
    pub fn touch(&self, chat: &str, reply_sent_ms: i64, touched_ms: i64) {
        if !chat_ok(chat) {
            return;
        }
        let _g = lock(&self.files);
        let Some(kit) = self.kit(chat) else {
            return;
        };
        if kit.reply.sent_ms != reply_sent_ms {
            return;
        }
        let mut st = self.state(chat);
        if st.touched_ms.is_none_or(|t| touched_ms > t) {
            st.touched_ms = Some(touched_ms);
            self.write_state_of(&kit, &st);
        }
    }

    /// The Mac asks before its own ping of `chat` (the double ping of
    /// 2026-12-02: a Mac ping told only afterwards, by a touch that was
    /// lost when the Mac slept, was pinged again by this server 3 min
    /// later). `true` = the Mac may ping: this server holds its own ping
    /// back from `now` until the Mac's touch moves the schedule — but only
    /// until the hour's last call (item 1196: a claim whose ping never read
    /// used to hold it back for good, and the cache lapsed). `false` = this
    /// server is pinging the chat now, or
    /// its own schedule is not due yet (it pinged and the Mac has not
    /// pulled the line): the Mac sends nothing. A chat held here no more
    /// is the Mac's (`true`). The `heard` layer has already stamped the
    /// Mac as seen, so a tick that is staging a ping stops at its check.
    pub fn claim(&self, chat: &str, now: i64) -> bool {
        if !chat_ok(chat) {
            return false;
        }
        if lock(&self.flying).contains_key(chat) {
            return false;
        }
        let _g = lock(&self.files);
        let Some(kit) = self.kit(chat) else {
            return true;
        };
        if lock(&self.flying).contains_key(chat) {
            return false;
        }
        let mut st = self.state(chat);
        if matches!(self.step_of(&kit, &st, now), Step::Wait(_)) {
            return false;
        }
        if st.claimed_ms.is_none_or(|c| now > c) {
            st.claimed_ms = Some(now);
            self.write_state_of(&kit, &st);
        }
        true
    }

    /// These chats are the Mac's alone again: a ping in flight is
    /// cancelled, the kit and its files go.
    pub fn release(&self, chats: &[String]) {
        for chat in chats.iter().filter(|c| chat_ok(c)) {
            if let Some(c) = lock(&self.flying).remove(chat) {
                c.cancel();
            }
            let _g = lock(&self.files);
            let _ = std::fs::remove_dir_all(self.kit_dir(chat));
            let _ = std::fs::remove_dir_all(self.root().join("stubs").join(chat));
        }
        self.sweep();
    }

    /// The Mac is here (its heartbeat): every ping in flight is cancelled
    /// — the chats are the Mac's from this answer on — and it is told
    /// everything this server did.
    pub fn here(&self) -> Here {
        {
            // Item 1196: not a ping sent at the hour's last call — the Mac
            // had not pinged by then, and cancelling it lets the cache go.
            let last = lock(&self.last_calls);
            lock(&self.flying).retain(|chat, c| {
                let keep = last.contains(chat);
                if !keep {
                    c.cancel();
                }
                keep
            });
        }
        // Review fix 7: and every compaction's ledger — the Mac compacts by
        // its own rule now.
        for (_, c) in lock(&self.compacting).drain() {
            c.cancel();
        }
        Here {
            enabled: self.cfg.enabled,
            stopped: self.stopped(),
            cli_version: self.cfg.enabled.then(|| self.cli_version()).flatten(),
            kits: self
                .kits()
                .into_iter()
                .map(|kit| {
                    let now = chrono::Utc::now().timestamp_millis();
                    HereKit {
                        armed: kit.files.iter().all(|f| self.present(&kit.chat, f)),
                        refused: self.refusal(&kit, now),
                        pings: self.pings(&kit.chat),
                        compaction: crate::fly_compact::pending(self, &kit),
                        reply_sent_ms: kit.reply.sent_ms,
                        ask_dir: kit.ask_dir,
                        chat: kit.chat,
                    }
                })
                .collect(),
        }
    }

    /// Whether the Mac has been silent long enough to be taken for away.
    pub fn mac_away(&self, now: i64) -> bool {
        crate::sync::lease::mac_last_seen(&self.home)
            .is_none_or(|t| now - t.timestamp_millis() >= AWAY_AFTER_MS)
    }

    /// The kit's schedule at `now`, under its own policy and hold.
    pub fn step_of(&self, kit: &Kit, st: &KitState, now: i64) -> Step {
        let policy = kit.policy.policy();
        let policy = kit
            .hold
            .filter(|h| now < h.until_ms)
            .map_or(policy, |h| h.apply(&policy));
        // Item 1270: the cap counts from an aside that restarted the run.
        let step = keep_warm::step(
            kit.mode,
            Some(&keep_warm::run_reply(&kit.reply.reply(), kit.run_from_ms)),
            st.touched_ms,
            st.missed,
            false,
            &policy,
            now,
        );
        // Item 1196: the Mac's yes'd claim holds this ping back until its
        // touch comes — at most until the hour's last call.
        let read = st.touched_ms.unwrap_or(kit.reply.sent_ms);
        let last_call = read + LAST_CALL_MS;
        match st.claimed_ms {
            Some(c) if step == Step::Ping && c > read && now < last_call => Step::Wait(last_call),
            _ => step,
        }
    }

    /// Item 1196: `kit`'s ping is owed and the hour's last call has come —
    /// it goes out from here whether or not the Mac looks present.
    pub fn last_call(&self, kit: &Kit, st: &KitState, now: i64) -> bool {
        self.step_of(kit, st, now) == Step::Ping
            && now >= st.touched_ms.unwrap_or(kit.reply.sent_ms) + LAST_CALL_MS
    }

    /// Item 781's idle rule, this module's part: a kit still has a ping to
    /// come, so the machine stays up.
    pub fn keeps_up(&self, now: i64) -> bool {
        // Item 1063 (2026-12-08): a compaction still to come keeps it up
        // even for a kit this server will not ping (stopped or refused).
        self.cfg.enabled
            && self.kits().iter().any(|kit| {
                let st = self.state(&kit.chat);
                (self.would_ping(kit, now)
                    && matches!(self.step_of(kit, &st, now), Step::Wait(_) | Step::Ping))
                    || crate::fly_compact::to_come(self, kit, &st, now)
            })
    }

    /// Why this server will not ping `kit` now, when it will not — worked
    /// out at each look, never remembered.
    pub fn refusal(&self, kit: &Kit, now: i64) -> Option<String> {
        self.guard(kit, now).err()
    }

    /// Item 1063 (2026-12-08): this server would send `kit`'s pings — none
    /// stopped, none refused. A kit it will not ping is not kept warm by
    /// it, whatever its schedule says, so its compaction is not held back
    /// for pings that never come.
    pub fn would_ping(&self, kit: &Kit, now: i64) -> bool {
        self.stopped().is_none() && self.refusal(kit, now).is_none()
    }

    /// Why this server will not ping `kit`, when it will not.
    fn guard(&self, kit: &Kit, now: i64) -> Result<(), String> {
        let Some(home) = &self.cfg.mac_home else {
            return Err(format!(
                "this server's image was not built for a Mac home ({HOME_ENV})"
            ));
        };
        if home != Path::new(&kit.home) {
            return Err(format!(
                "this server's image was built for {}, the Mac's home is {}",
                home.display(),
                kit.home
            ));
        }
        if !kit.env_ready || kit.fly_argv.is_none() {
            return Err("the Mac sent no config files or MCP stubs with this chat".into());
        }
        match self.cli_version() {
            Some(v) if v == kit.cli_version => {}
            Some(v) => {
                return Err(format!(
                    "Claude Code here is {v}, the Mac's is {}: deploy the server with the Mac's version",
                    kit.cli_version
                ));
            }
            None => return Err("Claude Code's version could not be read here".into()),
        }
        if (self.offset)(now) != kit.utc_offset_s {
            return Err("this server's clock is in another time zone than the Mac's".into());
        }
        if let Some(f) = kit.files.iter().find(|f| !self.present(&kit.chat, f)) {
            return Err(format!("the kit's file {} has not arrived", f.rel));
        }
        Ok(())
    }

    /// Put the kit's files at the Mac's paths and make its command line.
    pub fn stage(&self, kit: &Kit) -> Result<Staged, String> {
        let home = PathBuf::from(&kit.home);
        let work = PathBuf::from(&kit.workspace);
        let session_file = home
            .join(".claude")
            .join("projects")
            .join(&kit.session_dir)
            .join(format!("{}.jsonl", kit.session_id));
        std::fs::create_dir_all(&work)
            .map_err(|e| format!("could not make the chat's folder here: {e}"))?;
        let stubs = self.root().join("stubs").join(&kit.chat);
        let mut staged: Vec<PathBuf> = Vec::new();
        for f in &kit.files {
            let dst = match f.kind {
                FileKind::Session => session_file.clone(),
                FileKind::Home => home.join(&f.rel),
                FileKind::Work => work.join(&f.rel),
                FileKind::Stub => stubs.join(&f.rel),
            };
            // Never over this server's own files (its kits, its sync home),
            // whatever the Mac's home and folder are.
            if f.kind != FileKind::Stub && dst.starts_with(&self.home) {
                return Err(format!(
                    "{} would be staged inside this server's own home",
                    f.rel
                ));
            }
            stage_file(&self.stored(&kit.chat, f), &dst, f)
                .map_err(|e| format!("could not stage {}: {e}", f.rel))?;
            staged.push(dst);
        }
        // A file an earlier ping staged that this kit does not name (he
        // removed a skill, another chat's memory) must not be read by this
        // ping: the request would differ from the Mac's.
        let list = self.root().join("staged.json");
        let before: Vec<PathBuf> = std::fs::read(&list)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        for old in before.iter().filter(|p| !staged.contains(p)) {
            let _ = std::fs::remove_file(old);
        }
        if let Ok(text) = serde_json::to_vec(&staged) {
            let _ = write_atomic(&list, &text);
        }
        // A folder the command line adds (`--add-dir`) exists on the Mac;
        // make it here too, empty, when it is under the Mac's home.
        let args = kit.fly_argv.as_ref().unwrap_or(&kit.argv);
        for pair in args.windows(2).filter(|w| w[0] == "--add-dir") {
            let dir = Path::new(&pair[1]);
            let plain = dir.components().all(|c| {
                matches!(
                    c,
                    std::path::Component::RootDir | std::path::Component::Normal(_)
                )
            });
            if plain && dir.starts_with(&home) {
                let _ = std::fs::create_dir_all(dir);
            }
        }
        let stubs = stubs.to_string_lossy().into_owned();
        let argv = kit
            .fly_argv
            .as_ref()
            .unwrap_or(&kit.argv)
            .iter()
            .map(|a| a.replace(STUBS_SLOT, &stubs))
            .collect();
        // The server's own `PATH` (the MCP stubs run `nightloom`),
        // `NIGHTLOOM_HOME` (their recordings) and login token reach the
        // CLI; a kit can neither clear nor replace them, nor the identity
        // set below.
        let ours = |k: &str| SERVER_ENV.contains(&k);
        let mut env: Vec<(String, String)> =
            kit.env.iter().filter(|(k, _)| !ours(k)).cloned().collect();
        env.push(("HOME".into(), kit.home.clone()));
        env.push(("USER".into(), kit.user.clone()));
        env.push(("LOGNAME".into(), kit.user.clone()));
        if let Some(shell) = &kit.shell {
            env.push(("SHELL".into(), shell.clone()));
        }
        Ok(Staged {
            binary: self.cfg.binary.clone(),
            cwd: work,
            argv,
            env,
            env_remove: kit
                .env_remove
                .iter()
                .filter(|k| !ours(k))
                .cloned()
                .collect(),
            session_file,
        })
    }

    /// Look at every kit once; send **one** ping that is due while the Mac
    /// is away (the next waits for the next look, ten seconds on, so each
    /// line's time is its own). Returns the chat pinged, if any.
    pub async fn tick(&self, now: i64) -> Vec<String> {
        let mut pinged = Vec::new();
        if !self.cfg.enabled {
            return pinged;
        }
        for kit in self.kits() {
            let mut st = self.state(&kit.chat);
            // Asked before every kit: a Mac that came back mid-pass stops
            // it — except for a ping at the hour's last call (item 1196).
            let last = self.last_call(&kit, &st, now);
            if !last && !self.mac_away(now) {
                continue;
            }
            let refused = self.refusal(&kit, now);
            if st.refused != refused {
                st.refused = refused;
                self.save_state_of(&kit, &st);
            }
            // Item 1063 (2026-12-08): a kit this server will not ping (all
            // pings stopped by a miss, or this one refused) may still be
            // compacted before its cache goes cold.
            if self.step_of(&kit, &st, now) != Step::Ping || !self.would_ping(&kit, now) {
                crate::fly_compact::tick(self, &kit, &st, now).await;
                continue;
            }
            let staged = match self.stage(&kit) {
                Ok(s) => s,
                Err(why) => {
                    st.refused = Some(why);
                    self.save_state_of(&kit, &st);
                    continue;
                }
            };
            let cancel = CancellationToken::new();
            if last {
                lock(&self.last_calls).insert(kit.chat.clone());
            }
            lock(&self.flying).insert(kit.chat.clone(), cancel.clone());
            // A heartbeat (or a newer kit) that came while the files were
            // staged found no ping to cancel: ask again now the token is
            // where the next one will find it. Item 1196: and a claim the
            // Mac got a yes for meanwhile (a claim after this sees the
            // token and is refused), so one of the two pings, never both.
            let claimed = {
                let _g = lock(&self.files);
                self.step_of(&kit, &self.state(&kit.chat), now) != Step::Ping
            };
            if (!last && !self.mac_away(now)) || !self.holds(&kit) || claimed {
                lock(&self.flying).remove(&kit.chat);
                lock(&self.last_calls).remove(&kit.chat);
                break;
            }
            let file = staged.session_file.clone();
            let repaired =
                tokio::task::spawn_blocking(move || crate::cache_miss::last_turn_repaired(&file))
                    .await
                    .unwrap_or(false);
            let result = if repaired {
                Ok(PingResult {
                    error: Some(keep_warm::SKIPPED_REPAIRED.to_string()),
                    ..PingResult::default()
                })
            } else {
                (self.pinger)(staged, cancel.clone()).await
            };
            let ours = lock(&self.flying).remove(&kit.chat).is_some();
            lock(&self.last_calls).remove(&kit.chat);
            // The Mac came back (or sent a newer kit, or released the chat)
            // while it ran: the chat is the Mac's, and this ping leaves no
            // line here — a cancelled ping is never a miss.
            if !ours || cancel.is_cancelled() {
                break;
            }
            let r = result.unwrap_or_else(|error| PingResult {
                error: Some(error),
                ..PingResult::default()
            });
            let hit = r.cache_read * 2 >= kit.reply.context;
            let line = PingLine {
                sent_ms: now,
                cache_read: r.cache_read,
                cache_write: r.cache_write,
                input: r.input,
                output: r.output,
                cost_usd: r.cost_usd,
                model: r.model,
                context: kit.reply.context,
                hit,
                error: r.error,
                by: Some(crate::fly_warm::BY_FLY.to_string()),
            };
            // The line, the state and a stop are written together, and
            // only while this kit is still the one held.
            let g = lock(&self.files);
            if !self.holds(&kit) {
                break;
            }
            self.append_ping(&kit.chat, &line);
            if hit {
                st.touched_ms = Some(now);
            } else {
                st.missed = true;
                if !repaired {
                    // Whatever the cause — a request that did not match, a
                    // CLI that failed, no login — the next ping would fare
                    // no better, and a mismatch pays for a whole rebuild.
                    let what = match &line.error {
                        Some(e) => format!("failed ({e})"),
                        None => format!(
                            "read {} of {} tokens, so this server's requests do not match the Mac's",
                            line.cache_read, line.context
                        ),
                    };
                    self.write_stop(
                        &format!(
                            "a ping for chat {} {what}: no further ping is sent from the server \
                             until the switch is turned on again",
                            kit.chat
                        ),
                        now,
                    );
                }
            }
            self.write_state_of(&kit, &st);
            drop(g);
            pinged.push(kit.chat.clone());
            break;
        }
        self.prune(now);
        pinged
    }

    /// A kit whose run is over needs its session copy no more: the big
    /// file goes, the kit and its ping lines stay for the Mac to pull.
    fn prune(&self, now: i64) {
        for kit in self.kits() {
            let st = self.state(&kit.chat);
            if matches!(self.step_of(&kit, &st, now), Step::Idle(_))
                && !crate::fly_compact::needs_session_at(self, &kit, now)
            {
                // A newer kit accepted since (its session copy in the same
                // place) keeps its file.
                let _g = lock(&self.files);
                if self.holds(&kit) {
                    let _ = std::fs::remove_file(self.kit_dir(&kit.chat).join("session.jsonl"));
                }
            }
        }
    }
}

/// Run a staged ping with the CLI and read its `result` line.
pub async fn run_cli(staged: Staged, cancel: CancellationToken) -> Result<PingResult, String> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    // Item 1112: the fork's `total_cost_usd` starts from the session's
    // running cost (item 675), so the ping's own cost is the total less
    // what its copy of the transcript restores, as the Mac's ping reads it.
    // Read before the CLI runs.
    let restored = {
        let file = staged.session_file.clone();
        tokio::task::spawn_blocking(move || crate::session_figures::restored_cost_of_file(&file))
            .await
            .ok()
            .flatten()
    };
    let mut cmd = tokio::process::Command::new(crate::agent::resolve_binary(&staged.binary));
    cmd.args(&staged.argv)
        .current_dir(&staged.cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    for k in &staged.env_remove {
        cmd.env_remove(k);
    }
    for (k, v) in &staged.env {
        cmd.env(k, v);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("the CLI could not start: {e}"))?;
    let stdout = child.stdout.take().ok_or("the CLI has no output")?;
    // The wait is inside the race too: a CLI that closed its output but
    // does not exit is killed at the wall like any other (dropping the
    // child kills it, `kill_on_drop`).
    let run = async {
        let mut lines = BufReader::new(stdout).lines();
        let mut result = None;
        while let Ok(Some(line)) = lines.next_line().await {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line)
                && v.get("type").and_then(|t| t.as_str()) == Some("result")
            {
                result = Some(v);
            }
        }
        let _ = child.wait().await;
        result
    };
    let result = tokio::select! {
        r = run => r,
        () = cancel.cancelled() => return Err("cancelled: the Mac is back".into()),
        () = tokio::time::sleep(PING_WALL) => return Err("the ping ran over five minutes".into()),
    };
    let v = result.ok_or("the CLI ended without a result")?;
    let mut r = parse_result(&v);
    r.cost_usd = crate::session_figures::own_cost(r.cost_usd, restored);
    Ok(r)
}

/// A CLI `result` line as a ping's figures.
pub fn parse_result(v: &serde_json::Value) -> PingResult {
    let num = |k: &str| {
        v.get("usage")
            .and_then(|u| u.get(k))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
    };
    let text = v.get("result").and_then(|r| r.as_str()).unwrap_or_default();
    PingResult {
        cache_read: num("cache_read_input_tokens"),
        cache_write: num("cache_creation_input_tokens"),
        input: num("input_tokens"),
        output: num("output_tokens"),
        cost_usd: v.get("total_cost_usd").and_then(serde_json::Value::as_f64),
        model: v
            .get("modelUsage")
            .and_then(|m| m.as_object())
            .and_then(|m| m.keys().next().cloned()),
        error: v
            .get("is_error")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
            .then(|| {
                if text.trim().is_empty() {
                    "the ping ended in an error".to_string()
                } else {
                    text.chars().take(200).collect()
                }
            }),
    }
}

/// The servers of this process, by home: the routes and `serve`'s loop
/// share one.
static SERVERS: Mutex<Vec<Arc<FlyWarm>>> = Mutex::new(Vec::new());

/// The server over `home`, made from the environment on first use.
pub fn of(home: &Path, binary: &str) -> Arc<FlyWarm> {
    let mut all = lock(&SERVERS);
    if let Some(s) = all.iter().find(|s| s.home == home) {
        return s.clone();
    }
    let s = Arc::new(FlyWarm::new(home, Config::from_env(binary)));
    all.push(s.clone());
    s
}

/// Tick `server` for the life of the process (`nightloom serve`).
pub fn watch(server: Arc<FlyWarm>) {
    if !server.enabled() {
        return;
    }
    tokio::spawn(async move {
        // `claude --version` once, off the runtime, before any look needs it.
        let s = server.clone();
        let _ = tokio::task::spawn_blocking(move || s.cli_version()).await;
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            server.tick(chrono::Utc::now().timestamp_millis()).await;
        }
    });
}

// Fly runs on a Linux server for a Mac's chats: Unix paths throughout (item 1163: Windows CI).
#[cfg(all(test, unix))]
#[path = "fly_warm_server_tests.rs"]
pub(crate) mod tests;
