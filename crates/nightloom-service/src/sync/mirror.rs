//! The away server's half of the sync: the mirror the Mac writes into, and
//! the outbox of chats started on the server.
//!
//! What this side writes, and nothing more:
//! - under `<home>/mirror/`: the files the Mac sends, verified against the
//!   hash it sent with them, written whole (temp file + rename) and left
//!   read-only (0444) so nothing on the server appends to one by accident;
//!   their index `mirror/.index.json`; and the removal of a copy the Mac's
//!   manifest no longer names (a chat deleted on the Mac, a project no
//!   longer marked — he unmarks it and the server's copy goes).
//! - `<home>/sync/acked.json`, and the mode bits of a server chat's log
//!   once the Mac owns it (0444: read-only from then on) — an older Mac's
//!   `ack`, or a `claim` (item 1174b).
//! - `<home>/sync/taken.json` (item 1174b): the server chats the Mac took
//!   and the version (log SHA-256) it has. A taken chat stays writable
//!   here, so the phone goes on in it; the outbox offers it again when it
//!   moved on, and the Mac swaps in the newer version while its own is
//!   untouched.
//!
//! `store::list` leaves its `.listing.json` cache in any sessions folder it
//! lists, the mirror's included; that dotfile is the server's derived data,
//! never a mirrored file, and the manifest never names it.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use nightloom_core::Session;
use serde::{Deserialize, Serialize};

use super::manifest::{self, Entry, Manifest};
use super::{Layout, fork};
use crate::agent::cli_session;
use crate::agent_turn::AGENT;
use crate::project::{PROJECTS_DIR, SESSIONS_DIR};

/// The mirror's index of what the Mac sent: path, size, hash.
const INDEX_FILE: &str = ".index.json";
/// The chats the Mac owns (taken back, or acked by an older Mac).
const ACKED_FILE: &str = "acked.json";
/// Item 1174b: the chats the Mac took, and the version it has.
const TAKEN_FILE: &str = "taken.json";

/// The server's answer to a manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestReply {
    /// The paths the Mac should send now.
    pub need: Vec<String>,
    /// How many copies were dropped because the Mac no longer names them.
    pub removed: usize,
}

/// One chat started on the server and not yet taken down by the Mac.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxEntry {
    /// The chat's id (its log's file stem).
    pub chat: String,
    /// The project it was started in, `None` for an unfiled chat. The Mac
    /// files it there; a project the Mac does not know lands in unfiled.
    pub project: Option<String>,
    pub log_size: u64,
    pub log_sha256: String,
    /// The CLI session file its log names, when there is one on the server.
    pub cli: Option<OutboxCli>,
    /// Item 1174b: the log version (SHA-256) the Mac already took of this
    /// chat, when it took one. Equal to `log_sha256` when nothing changed
    /// here since; absent for a chat the Mac never took. An older Mac
    /// ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxCli {
    pub session_id: String,
    pub size: u64,
    pub sha256: String,
}

/// The Mac's acknowledgement: these chats are now on the Mac.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AckRequest {
    pub chats: Vec<String>,
}

/// Item 1174b: the Mac has these versions of these chats now (placed, or
/// swapped in over its untouched copy). The chats stay writable here.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TookRequest {
    pub chats: Vec<Took>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Took {
    pub chat: String,
    /// The SHA-256 of the log the Mac now holds.
    pub sha256: String,
}

/// Item 1174b: the Mac changed these chats itself; they are the Mac's
/// again. One that also moved on here since the Mac took it is forked
/// first (the true conflict: both sides kept, one copy).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClaimRequest {
    pub chats: Vec<String>,
}

/// What a claim did to one chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claimed {
    pub chat: String,
    /// The copy made of the server's version, when it had moved on since
    /// the Mac took it; it comes down on the next pass.
    #[serde(default)]
    pub fork: Option<String>,
    /// Why this chat was not claimed (it is as it was; the next pass
    /// asks again).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One chat with aside exchanges asked on the server (item 1044, phase
/// 2): the hash of its doc as the Mac would take it, so an unchanged one
/// is not fetched again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsideOutboxEntry {
    pub chat: String,
    pub sha256: String,
    /// How many ended exchanges it holds.
    pub turns: usize,
}

/// Why a file was refused.
#[derive(Debug, thiserror::Error)]
pub enum PutError {
    #[error("{0} is not a path the mirror keeps")]
    Path(String),
    #[error("the file's hash does not match the one sent with it")]
    Hash,
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// Answers "is this chat running a turn now" — `serve`'s turn slot.
pub type Busy = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// Told the path of each file the Mac's push wrote (item 1043): `serve`
/// tells its phones, so a chat open there re-reads it.
pub type Landed = Arc<dyn Fn(&str) + Send + Sync>;

/// The server's sync state for one Nightloom home.
pub struct SyncServer {
    layout: Layout,
    /// The server's CLI projects folder, where its chats' session files are.
    claude_projects: PathBuf,
    busy: Busy,
    landed: Landed,
    /// Where an unfiled server chat's turns run (`serve`'s
    /// `unfiled_workspace`): the folder a claim's fork resumes in.
    unfiled_workspace: PathBuf,
    /// Item 1179: the config folder whose `home/scans` Home reads here.
    home_config: PathBuf,
    /// One writer at a time on the index and the acked list.
    lock: Mutex<()>,
}

impl std::fmt::Debug for SyncServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncServer")
            .field("home", &self.layout.home())
            .finish()
    }
}

impl SyncServer {
    /// For the home `serve` runs on; `claude_projects` is
    /// `cli_session::projects_dir()` there. No chat counts as busy until
    /// [`SyncServer::with_busy`] says how to ask.
    pub fn new(home: impl Into<PathBuf>, claude_projects: impl Into<PathBuf>) -> Self {
        let layout = Layout::new(home);
        let unfiled_workspace = layout.home().join("workspaces").join("unfiled");
        let home_config = layout.home().to_path_buf();
        Self {
            layout,
            claude_projects: claude_projects.into(),
            busy: Arc::new(|_| false),
            landed: Arc::new(|_| {}),
            home_config,
            unfiled_workspace,
            lock: Mutex::new(()),
        }
    }

    /// Item 1179: the config folder Home's pages live under here
    /// (`Host::home_config`), when not the sync home.
    pub fn with_home_config(mut self, dir: impl Into<PathBuf>) -> Self {
        self.home_config = dir.into();
        self
    }

    /// Item 1179: this server's day pages.
    pub fn home_pages(&self) -> io::Result<Vec<super::home_pages::PageEntry>> {
        super::home_pages::list(&super::home_pages::scans_dir(&self.home_config))
    }

    /// Item 1179f: this server's Home feed rows, oldest first.
    pub fn home_feed(&self) -> Vec<crate::home::FeedRow> {
        crate::home::read_feed(&self.home_config)
    }

    /// Item 1179f: rows from the Mac, appended where this feed lacks them
    /// ([`crate::home::merge_rows`]: nothing here is rewritten or dropped).
    pub fn put_home_feed(&self, rows: &[crate::home::FeedRow]) -> io::Result<usize> {
        let _g = self.guard();
        crate::home::merge_rows(&self.home_config, rows)
    }

    /// Item 1179: one day page's bytes.
    pub fn home_page(&self, name: &str) -> io::Result<Vec<u8>> {
        if !super::home_pages::is_day_page(name) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "not a day's page"));
        }
        fs::read(super::home_pages::scans_dir(&self.home_config).join(name))
    }

    /// Item 1179: a page from the Mac, checked against its hash and merged
    /// in ([`super::home_pages::merge_in`]: never over a page this server
    /// ran, except its own skipped one, which is kept beside).
    pub fn put_home_page(
        &self,
        name: &str,
        sha256: &str,
        bytes: &[u8],
    ) -> Result<super::home_pages::Merged, PutError> {
        if !super::home_pages::is_day_page(name) {
            return Err(PutError::Path(name.to_string()));
        }
        if manifest::sha256_hex(bytes) != sha256.trim().to_ascii_lowercase() {
            return Err(PutError::Hash);
        }
        let _g = self.guard();
        Ok(super::home_pages::merge_in(
            &super::home_pages::scans_dir(&self.home_config),
            name,
            bytes,
            super::home_pages::Side::Mac,
        )?)
    }

    /// Where an unfiled chat's turns run here (item 1174b: a claim's fork).
    pub fn with_unfiled_workspace(mut self, dir: impl Into<PathBuf>) -> Self {
        self.unfiled_workspace = dir.into();
        self
    }

    /// How to tell a chat that is running a turn: it stays in the outbox's
    /// shadow until its turn ends.
    pub fn with_busy(mut self, busy: Busy) -> Self {
        self.busy = busy;
        self
    }

    /// Who is told of each file a push wrote (item 1043).
    pub fn with_landed(mut self, landed: Landed) -> Self {
        self.landed = landed;
        self
    }

    /// Tell [`SyncServer::with_landed`]'s listener that `rel` was written.
    pub fn landed(&self, rel: &str) {
        (self.landed)(rel);
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn claude_projects(&self) -> &Path {
        &self.claude_projects
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn index_path(&self) -> PathBuf {
        self.layout.root().join(INDEX_FILE)
    }

    fn read_index(&self) -> Manifest {
        fs::read(self.index_path())
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default()
    }

    fn write_index(&self, index: &Manifest) -> io::Result<()> {
        fs::create_dir_all(self.layout.root())?;
        let body = serde_json::to_vec(index).map_err(io::Error::other)?;
        write_whole(&self.index_path(), &body, false)
    }

    /// The Mac's manifest in: the paths it should send (missing here, or a
    /// different copy, or a file the index names that is gone from disk),
    /// and every copy it no longer names removed.
    pub fn apply_manifest(&self, local: &Manifest) -> io::Result<ManifestReply> {
        let _g = self.guard();
        for e in &local.entries {
            if !Layout::allowed(&e.path) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{} is not a path the mirror keeps", e.path),
                ));
            }
        }
        let root = self.layout.root();
        let mut index = self.read_index();
        // A copy the index names but the disk lost is not had.
        index
            .entries
            .retain(|e| manifest::join(&root, &e.path).is_some_and(|p| p.is_file()));
        let need = manifest::changed(local, &index);
        let gone = manifest::gone(local, &index);
        for rel in &gone {
            if let Some(path) = manifest::join(&root, rel) {
                make_replaceable(&path);
                match fs::remove_file(&path) {
                    Ok(()) => prune_empty(&root, &path),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
        }
        let gone_set: BTreeSet<&str> = gone.iter().map(String::as_str).collect();
        index
            .entries
            .retain(|e| !gone_set.contains(e.path.as_str()));
        self.write_index(&index)?;
        Ok(ManifestReply {
            need,
            removed: gone.len(),
        })
    }

    /// One file from the Mac: checked against its hash, written whole
    /// under the mirror, read-only, and indexed.
    pub fn put(&self, rel: &str, sha256: &str, bytes: &[u8]) -> Result<(), PutError> {
        if !Layout::allowed(rel) {
            return Err(PutError::Path(rel.to_string()));
        }
        if manifest::sha256_hex(bytes) != sha256.trim().to_ascii_lowercase() {
            return Err(PutError::Hash);
        }
        let path = manifest::join(&self.layout.root(), rel)
            .ok_or_else(|| PutError::Path(rel.to_string()))?;
        let _g = self.guard();
        write_whole(&path, bytes, true)?;
        let mut index = self.read_index();
        index.entries.retain(|e| e.path != rel);
        index.entries.push(Entry {
            path: rel.to_string(),
            size: bytes.len() as u64,
            sha256: sha256.trim().to_ascii_lowercase(),
        });
        self.write_index(&index)?;
        Ok(())
    }

    /// Every server chat's log: `(project, path)`, `None` for unfiled.
    fn own_logs(&self) -> Vec<(Option<String>, PathBuf)> {
        let home = self.layout.home();
        let mut out = Vec::new();
        if let Ok(projects) = fs::read_dir(home.join(PROJECTS_DIR)) {
            for p in projects.flatten() {
                let id = p.file_name().to_string_lossy().into_owned();
                for log in logs_in(&p.path().join(SESSIONS_DIR)) {
                    out.push((Some(id.clone()), log));
                }
            }
        }
        for log in logs_in(&home.join("unfiled").join(SESSIONS_DIR)) {
            out.push((None, log));
        }
        out
    }

    fn find_own(&self, chat: &str) -> Option<(Option<String>, PathBuf)> {
        if !crate::store::is_log_id(chat) {
            return None;
        }
        let name = format!("{chat}.jsonl");
        self.own_logs()
            .into_iter()
            .find(|(_, p)| p.file_name().is_some_and(|n| n.to_string_lossy() == name))
    }

    /// The CLI session file a server log names, if it is on disk.
    fn cli_file_of(&self, log: &Path) -> Option<(String, PathBuf)> {
        let session = Session::load(log).ok()?;
        let (agent, sid) = session.agent_session()?;
        if agent != AGENT {
            return None;
        }
        let cwd = session
            .kind_workspace()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let path = cli_session::find(&self.claude_projects, &cwd, sid).ok()?;
        Some((sid.to_string(), path))
    }

    /// The chats started on the server that the Mac does not own, less
    /// any running a turn now (they wait for the next pass). Item 1174b: a
    /// chat the Mac took is listed with the version it took
    /// (`taken_sha256`), changed or not — the Mac compares it with its own
    /// copy to tell an untouched copy (swap the newer one in) from one it
    /// changed (claim it back).
    pub fn outbox(&self) -> io::Result<Vec<OutboxEntry>> {
        let acked = read_acked(&self.layout.state());
        let taken = read_taken(&self.layout.state());
        let mut out = Vec::new();
        for (project, log) in self.own_logs() {
            let chat = log
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if acked.contains(&chat) || (self.busy)(&chat) {
                continue;
            }
            let (log_size, log_sha256) = manifest::hash_file(&log)?;
            let cli = self.cli_file_of(&log).and_then(|(sid, path)| {
                let (size, sha256) = manifest::hash_file(&path).ok()?;
                Some(OutboxCli {
                    session_id: sid,
                    size,
                    sha256,
                })
            });
            let taken_sha256 = taken.get(&chat).cloned();
            out.push(OutboxEntry {
                chat,
                project,
                log_size,
                log_sha256,
                cli,
                taken_sha256,
            });
        }
        out.sort_by(|a, b| a.chat.cmp(&b.chat));
        Ok(out)
    }

    /// An outbox chat's log, as bytes.
    pub fn outbox_log(&self, chat: &str) -> io::Result<Vec<u8>> {
        let (_, log) = self.find_own(chat).ok_or_else(|| not_found(chat))?;
        fs::read(log)
    }

    /// An outbox chat's CLI session file, as bytes.
    pub fn outbox_cli(&self, chat: &str) -> io::Result<Vec<u8>> {
        let (_, log) = self.find_own(chat).ok_or_else(|| not_found(chat))?;
        let (_, path) = self
            .cli_file_of(&log)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no CLI session file"))?;
        fs::read(path)
    }

    /// Item 1174b: the Mac holds these versions now. Each is recorded as
    /// taken; the log stays writable, so the phone's next send goes on in
    /// it, and the outbox offers it again once it moves on. The version is
    /// the Mac's word for what it holds, recorded even when the log moved
    /// on meanwhile (that newer version is then simply offered next pass).
    /// A chat the Mac owns already, or not on this server, is skipped.
    /// Returns how many were recorded.
    pub fn took(&self, chats: &[Took]) -> io::Result<usize> {
        let _g = self.guard();
        let state = self.layout.state();
        let acked = read_acked(&state);
        let mut taken = read_taken(&state);
        let mut n = 0;
        for t in chats {
            if acked.contains(&t.chat) || self.find_own(&t.chat).is_none() {
                continue;
            }
            let sha = t.sha256.trim().to_ascii_lowercase();
            if taken.insert(t.chat.clone(), sha.clone()).as_deref() != Some(sha.as_str()) {
                n += 1;
            }
        }
        fs::create_dir_all(&state)?;
        let body = serde_json::to_vec_pretty(&taken).map_err(io::Error::other)?;
        write_whole(&state.join(TAKEN_FILE), &body, false)?;
        Ok(n)
    }

    /// Item 1174b: the Mac changed these chats itself, so each is the
    /// Mac's again (read-only here, as [`SyncServer::ack`] leaves it). One
    /// that also moved on here since the Mac took it — the phone and the
    /// Mac both wrote it — is then forked into a new server chat holding
    /// the server's version (blocker 652: never lose either side; one
    /// copy). A send to the original then follows into that fork
    /// ([`crate::sync::fork::continuation`]).
    ///
    /// Review fix 1: the chat is frozen first (on the acked list, saved,
    /// and 0444), and only then hashed and forked, so a phone send cannot
    /// append to it after the fork was cut; one whose turn started anyway
    /// is let go again and left for the next pass. Review fix 2: each
    /// chat's outcome is saved as it is decided, and a chat that fails is
    /// put back as it was and reported in its row (`error`), never leaving
    /// the others half-done. A chat running a turn is skipped.
    pub fn claim(&self, chats: &[String]) -> io::Result<Vec<Claimed>> {
        let _g = self.guard();
        let state = self.layout.state();
        fs::create_dir_all(&state)?;
        let mut acked = read_acked(&state);
        let mut taken = read_taken(&state);
        let mut out = Vec::new();
        for chat in chats {
            if (self.busy)(chat) {
                continue;
            }
            let Some((project, log)) = self.find_own(chat) else {
                continue;
            };
            if acked.contains(chat) {
                out.push(Claimed {
                    chat: chat.clone(),
                    fork: None,
                    error: None,
                });
                continue;
            }
            let row = match self.freeze(&state, &mut acked, chat, &log) {
                Ok(true) => self.claim_frozen(chat, project.as_deref(), &log, &taken),
                Ok(false) => Err("a turn started in it here; the next pass claims it".into()),
                Err(e) => Err(e.to_string()),
            };
            match row {
                Ok(fork) => {
                    taken.remove(chat);
                    save(&state, TAKEN_FILE, &taken)?;
                    out.push(Claimed {
                        chat: chat.clone(),
                        fork,
                        error: None,
                    });
                }
                Err(e) => {
                    self.thaw(&state, &mut acked, chat, &log)?;
                    out.push(Claimed {
                        chat: chat.clone(),
                        fork: None,
                        error: Some(e),
                    });
                }
            }
        }
        Ok(out)
    }

    /// A frozen chat's fork when its log moved on past the version the Mac
    /// took; `None` when it did not.
    fn claim_frozen(
        &self,
        chat: &str,
        project: Option<&str>,
        log: &Path,
        taken: &std::collections::BTreeMap<String, String>,
    ) -> Result<Option<String>, String> {
        let (_, now) = manifest::hash_file(log).map_err(|e| e.to_string())?;
        if taken.get(chat) == Some(&now) {
            return Ok(None);
        }
        let cwd = match project {
            Some(p) => self.layout.home().join("workspaces").join(p),
            None => self.unfiled_workspace.clone(),
        };
        fs::create_dir_all(&cwd).map_err(|e| e.to_string())?;
        self.fork(project, log, &cwd).map(|made| Some(made.chat))
    }

    /// Review fix 1: put `chat` on the acked list (saved) and its log 0444
    /// — from then on a send forks it and nothing appends to it. Its turn
    /// slot is asked again after: a turn that started in between (it may
    /// hold the log open) wins, the chat is let go (`Ok(false)`).
    fn freeze(
        &self,
        state: &Path,
        acked: &mut BTreeSet<String>,
        chat: &str,
        log: &Path,
    ) -> io::Result<bool> {
        acked.insert(chat.to_string());
        save(state, ACKED_FILE, acked)?;
        set_read_only(log)?;
        if (self.busy)(chat) {
            self.thaw(state, acked, chat, log)?;
            return Ok(false);
        }
        Ok(true)
    }

    /// Undo [`SyncServer::freeze`]: writable again, off the acked list.
    fn thaw(
        &self,
        state: &Path,
        acked: &mut BTreeSet<String>,
        chat: &str,
        log: &Path,
    ) -> io::Result<()> {
        set_writable(log)?;
        acked.remove(chat);
        save(state, ACKED_FILE, acked)
    }

    /// The Mac has these chats now: each log goes read-only and its id on
    /// the acked list, so it leaves the outbox and a later send to it from
    /// the phone forks it ([`Layout::needs_fork`]). A chat running a turn
    /// is not acknowledged (the Mac's copy would be a turn behind). Returns
    /// how many were. ~~The Mac's only answer~~ — since item 1174b an
    /// older Mac's; this build's Mac sends [`SyncServer::took`]. Review fix
    /// 1 (2026-12-05): frozen as a claim is — the list saved before the
    /// chmod, a turn that started meanwhile wins and the chat waits.
    pub fn ack(&self, chats: &[String]) -> io::Result<usize> {
        let _g = self.guard();
        let state = self.layout.state();
        fs::create_dir_all(&state)?;
        let mut acked = read_acked(&state);
        let mut n = 0;
        for chat in chats {
            if (self.busy)(chat) || acked.contains(chat) {
                continue;
            }
            let Some((_, log)) = self.find_own(chat) else {
                continue;
            };
            if self.freeze(&state, &mut acked, chat, &log)? {
                n += 1;
            }
        }
        Ok(n)
    }

    /// The chats with aside exchanges asked on this server, each ended
    /// exchange counted (item 1044, phase 2). Read from the server's own
    /// thread files ([`crate::aside_store::away_dir`]); nothing is ever
    /// acknowledged or removed — the Mac merges by exchange id.
    pub fn aside_outbox(&self) -> io::Result<Vec<AsideOutboxEntry>> {
        let dir = crate::aside_store::away_dir(&self.layout.state());
        let Ok(entries) = fs::read_dir(&dir) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for e in entries.flatten() {
            let path = e.path();
            let Some(chat) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".json"))
                .filter(|c| crate::store::is_log_id(c))
            else {
                continue;
            };
            let doc = crate::aside_store::read_away(&path, chat).ended();
            let turns = doc.turn_count();
            if turns == 0 {
                continue;
            }
            let body = serde_json::to_vec(&doc).map_err(io::Error::other)?;
            out.push(AsideOutboxEntry {
                chat: chat.to_string(),
                sha256: manifest::sha256_hex(&body),
                turns,
            });
        }
        out.sort_by(|a, b| a.chat.cmp(&b.chat));
        Ok(out)
    }

    /// One chat's ended aside exchanges, as the Mac takes them.
    pub fn aside_doc(&self, chat: &str) -> io::Result<crate::aside_store::AwayDoc> {
        if !crate::store::is_log_id(chat) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{chat:?} is not a chat id"),
            ));
        }
        let path = crate::aside_store::away_path(&self.layout.state(), chat);
        if !path.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("no asides were asked of chat {chat} here"),
            ));
        }
        Ok(crate::aside_store::read_away(&path, chat).ended())
    }

    /// The session an aside on the mirrored chat `chat` forks: a copy of
    /// the Mac's CLI session file `sid`, rewritten for `cwd`
    /// ([`fork::aside_copy`]).
    pub fn aside_session(
        &self,
        chat: &str,
        sid: &str,
        cwd: &Path,
    ) -> Result<fork::AsideCopy, String> {
        let source =
            cli_session::find(&self.layout.claude(), cwd, sid).map_err(|e| e.to_string())?;
        fork::aside_copy(
            &self.layout.state(),
            chat,
            &source,
            &self.claude_projects,
            cwd,
        )
    }

    /// Fork a mirrored chat (or a server chat the Mac already took down)
    /// into a new server-owned chat in the same project, its turns to run
    /// in `cwd`: what `serve`'s send path calls before a turn when
    /// [`Layout::needs_fork`] says so. The phone is then pointed at the
    /// returned chat.
    pub fn fork(
        &self,
        project: Option<&str>,
        source_log: &Path,
        cwd: &Path,
    ) -> Result<fork::Forked, String> {
        let home = self.layout.home();
        let dest_sessions = match project {
            Some(p) => home.join(PROJECTS_DIR).join(p).join(SESSIONS_DIR),
            None => home.join("unfiled").join(SESSIONS_DIR),
        };
        let source_claude = if source_log.starts_with(self.layout.root()) {
            self.layout.claude()
        } else {
            self.claude_projects.clone()
        };
        fork::fork(&fork::ForkPlan {
            source_log: source_log.to_path_buf(),
            source_claude,
            dest_sessions,
            dest_claude: self.claude_projects.clone(),
            cwd: cwd.to_path_buf(),
        })
    }
}

fn not_found(chat: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("no server chat {chat} in the outbox"),
    )
}

/// The acked list, or empty.
pub(crate) fn read_acked(state: &Path) -> BTreeSet<String> {
    fs::read(state.join(ACKED_FILE))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

/// Item 1174b: the taken chats and their versions, or empty.
pub(crate) fn read_taken(state: &Path) -> std::collections::BTreeMap<String, String> {
    fs::read(state.join(TAKEN_FILE))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

/// `*.jsonl` directly in `dir`, not dotfiles.
fn logs_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().is_some_and(|x| x == "jsonl")
                && p.file_name()
                    .is_some_and(|n| !n.to_string_lossy().starts_with('.'))
        })
        .collect();
    out.sort();
    out
}

/// Write `bytes` at `path` whole: a temp file beside it, then a rename
/// (which replaces an older copy, read-only or not, since the rename
/// needs only the folder's permission). `read_only` leaves it 0444.
fn write_whole(path: &Path, bytes: &[u8], read_only: bool) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("a file with no folder"))?;
    fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&tmp, bytes)?;
    if read_only && let Err(e) = set_read_only(&tmp) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    make_replaceable(path);
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Windows refuses to replace or delete a read-only file (error 5, "Access
/// is denied"), where Unix asks only the folder; so there the flag on an
/// older copy is lifted first (item 864). Nothing to do elsewhere.
#[cfg(windows)]
fn make_replaceable(path: &Path) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    let mut perms = meta.permissions();
    if perms.readonly() {
        // On Windows this clears the read-only attribute and nothing else;
        // the lint's concern (a world-writable mode) is a Unix one.
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        let _ = fs::set_permissions(path, perms);
    }
}

#[cfg(not(windows))]
fn make_replaceable(_path: &Path) {}

/// Save a state file (pretty JSON, written whole).
fn save<T: Serialize>(state: &Path, name: &str, value: &T) -> io::Result<()> {
    let body = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    write_whole(&state.join(name), &body, false)
}

/// The owner may write `path` again (a claim let go, review fix 1).
fn set_writable(path: &Path) -> io::Result<()> {
    let mut perms = fs::metadata(path)?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(perms.mode() | 0o200);
    }
    #[cfg(not(unix))]
    {
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
    }
    fs::set_permissions(path, perms)
}

fn set_read_only(path: &Path) -> io::Result<()> {
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_readonly(true);
    fs::set_permissions(path, perms)
}

/// Remove the folders a removal left empty, up to (not including) `root`.
fn prune_empty(root: &Path, removed: &Path) {
    let mut at = removed.parent();
    while let Some(dir) = at {
        if dir == root || !dir.starts_with(root) || fs::remove_dir(dir).is_err() {
            break;
        }
        at = dir.parent();
    }
}
