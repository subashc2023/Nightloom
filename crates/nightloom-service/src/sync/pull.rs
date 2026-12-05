//! Down: chats started on the away server come home (item 268 step 3,
//! §4.3).
//!
//! For each chat in the server's outbox the Mac copies the Nightloom log
//! into the chat's project (unfiled when the Mac has no such project) and
//! the CLI session file into the CLI's folder for the folder the chat will
//! run in on the Mac, its `cwd` fields rewritten for the Mac
//! ([`super::fork::rewrite_cli`]). Never over an existing file — the chat
//! id is the server's, so it is new here; a file already holding the same
//! bytes is a pass that was cut off before it acknowledged, and counts as
//! placed. ~~Then it acknowledges what it placed, and the server's copy
//! goes read-only.~~ (struck 2026-12-05, item 1174b: that made the phone's
//! next send fork the copy again — a chain of copies.)
//!
//! Item 1174b (blocker 2475): one Away copy ever. What the Mac placed it
//! reports as *taken* (`POST took`), and the server's copy stays writable,
//! so the phone goes on in it. The outbox lists each taken chat with the
//! version the Mac took; per chat the pass then:
//! - swaps the newer version in when the Mac's copy is still the bytes it
//!   took (he did not touch it here) — [`replace`], through the window's
//!   [`ReplaceHook`] so an open chat is re-read and never written by two;
//! - claims it back (`POST claim`) when he changed it here: it is the
//!   Mac's again, and if the phone also moved it on, the server forks its
//!   version once first (blocker 652: neither side's turns are lost).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use nightloom_core::{ChatKind, Session};
use serde::Serialize;

use super::Client;
use super::fork::{Placement, place_new, rewrite_cli};
use super::manifest;
use super::mirror::{AckRequest, ClaimRequest, Claimed, OutboxEntry, Took, TookRequest};
use crate::agent::cli_session;
use crate::project::Project;

/// Where the Mac keeps things, for [`place`].
#[derive(Debug, Clone)]
pub struct MacSide {
    /// Every project on the Mac (marked or not: a chat started on the
    /// server in a project comes home to it).
    pub projects: Vec<Project>,
    /// `<config>/unfiled/sessions`.
    pub unfiled_sessions: PathBuf,
    /// The CLI's projects folder (`cli_session::projects_dir()`).
    pub claude_projects: PathBuf,
    /// The folder a Chat-kind chat runs in (`prompt::chat_dir()`).
    pub chat_dir: Option<PathBuf>,
    /// The folder an unfiled Build chat runs in on the Mac (the home
    /// folder: the desktop's fallback when no project is open).
    pub unfiled_cwd: PathBuf,
}

impl MacSide {
    /// The folder a chat of `kind` in `project` runs in on the Mac — where
    /// its CLI session file must sit for `--resume` to find it.
    pub fn cwd_for(&self, project: Option<&Project>, kind: ChatKind) -> PathBuf {
        match kind {
            ChatKind::Chat => self
                .chat_dir
                .clone()
                .unwrap_or_else(|| self.unfiled_cwd.clone()),
            _ => project
                .map(Project::workspace_dir)
                .unwrap_or_else(|| self.unfiled_cwd.clone()),
        }
    }
}

/// What became of one outbox chat on the Mac.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Placed {
    pub chat: String,
    pub log: PathBuf,
    pub cli: Option<PathBuf>,
    /// Filed under unfiled because the Mac has no project of that id.
    pub unfiled_instead: bool,
}

/// Place one chat: the CLI file first (an orphan session file is harmless;
/// a log whose session is missing is not), then the log.
pub fn place(
    mac: &MacSide,
    entry: &OutboxEntry,
    log: &[u8],
    cli: Option<&[u8]>,
) -> Result<Placed, String> {
    if !crate::store::is_log_id(&entry.chat) {
        return Err(format!("{:?} is not a chat id", entry.chat));
    }
    if manifest::sha256_hex(log) != entry.log_sha256 {
        return Err(format!(
            "chat {} changed on the server while it was copied; it comes next time",
            entry.chat
        ));
    }
    let project = entry
        .project
        .as_deref()
        .and_then(|id| mac.projects.iter().find(|p| p.id == id));
    let unfiled_instead = entry.project.is_some() && project.is_none();
    let dir = project
        .map(Project::session_dir)
        .unwrap_or_else(|| mac.unfiled_sessions.clone());
    let dest_log = dir.join(format!("{}.jsonl", entry.chat));

    // The kind decides the folder the CLI file belongs under; read off the
    // bytes in hand, through a scratch copy (`Session::load` reads a path).
    let kind = {
        let scratch = std::env::temp_dir().join(format!(
            "nightloom-pull-{}-{}.jsonl",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&scratch, log).map_err(|e| e.to_string())?;
        let kind = Session::load(&scratch).map(|s| s.declared_kind());
        let _ = std::fs::remove_file(&scratch);
        kind.map_err(|e| format!("chat {}'s log could not be read: {e}", entry.chat))?
    };

    let mut cli_dest = None;
    if let (Some(meta), Some(bytes)) = (&entry.cli, cli) {
        if manifest::sha256_hex(bytes) != meta.sha256 {
            return Err(format!(
                "chat {}'s Claude Code file changed on the server while it was copied; it comes \
                 next time",
                entry.chat
            ));
        }
        if !meta
            .session_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
            || meta.session_id.is_empty()
        {
            return Err(format!("{:?} is not a session id", meta.session_id));
        }
        let text = String::from_utf8(bytes.to_vec())
            .map_err(|_| format!("chat {}'s Claude Code file is not text", entry.chat))?;
        let cwd = mac.cwd_for(project, kind);
        let moved = rewrite_cli(&text, &cwd, None).map_err(|e| e.to_string())?;
        let dest = mac
            .claude_projects
            .join(cli_session::project_folder(&cwd))
            .join(format!("{}.jsonl", meta.session_id));
        place_new(&dest, moved.as_bytes()).map_err(|e| e.to_string())?;
        cli_dest = Some(dest);
    }
    match place_new(&dest_log, log).map_err(|e| e.to_string())? {
        Placement::Written | Placement::AlreadyThere => {}
    }
    Ok(Placed {
        chat: entry.chat.clone(),
        log: dest_log,
        cli: cli_dest,
        unfiled_instead,
    })
}

/// What a pull did.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct PullReport {
    pub placed: Vec<Placed>,
    /// Chats left on the server this time, in words.
    pub skipped: Vec<String>,
    /// Item 1174b: chats whose newer server version replaced the Mac's
    /// untouched copy.
    pub replaced: Vec<String>,
    /// Item 1174b: chats he changed on the Mac, now the Mac's again; with
    /// the fork the server made of its own version when both changed.
    pub claimed: Vec<Claimed>,
}

/// Item 1174b: what the pass does with one outbox chat, from the version
/// the Mac took (`entry.taken_sha256`), the server's (`entry.log_sha256`)
/// and the Mac's own log's (`local`, `None` when the Mac has no copy).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Not on the Mac (or never taken): place it new.
    Place,
    /// The Mac already holds the server's version: say so.
    Took,
    /// The Mac's copy is the version it took and the server's moved on:
    /// swap the newer one in.
    Replace,
    /// He changed it on the Mac: it is the Mac's again (the server forks
    /// its own version first when that moved on too).
    Claim,
    /// Nothing to do.
    Nothing,
}

pub fn step(entry: &OutboxEntry, local: Option<&str>) -> Step {
    let server = entry.log_sha256.as_str();
    match (entry.taken_sha256.as_deref(), local) {
        // Never taken: new here, or a cut-off pass that placed it.
        (None, None) => Step::Place,
        (None, Some(l)) if l == server => Step::Took,
        // Never taken, and the Mac holds other bytes under its id: place
        // refuses to write over them and says so (as before 1174b).
        (None, Some(_)) => Step::Place,
        // Deleted on the Mac: the phone's newer turns come back; an
        // unchanged one stays away.
        (Some(t), None) if t != server => Step::Place,
        (Some(_), None) => Step::Nothing,
        (Some(t), Some(l)) if l == server => {
            if t == server {
                Step::Nothing
            } else {
                Step::Took
            }
        }
        (Some(t), Some(l)) if l == t => Step::Replace,
        (Some(_), Some(_)) => Step::Claim,
    }
}

/// How the window swaps a chat's log (item 1174b): `write` replaces the
/// files and returns the log's path; the window runs it while it holds
/// the chat (so no turn of its own appends to the old bytes) and then
/// re-reads the chat. `Err` leaves the chat for a later pass — a turn
/// running in it here, most often.
pub trait ReplaceHook: Send + Sync {
    fn replace(
        &self,
        chat: &str,
        write: Box<dyn FnOnce() -> Result<PathBuf, String> + Send>,
    ) -> Result<(), String>;
}

/// No window: write at once (tests, the CLI).
pub struct WriteNow;

impl ReplaceHook for WriteNow {
    fn replace(
        &self,
        _chat: &str,
        write: Box<dyn FnOnce() -> Result<PathBuf, String> + Send>,
    ) -> Result<(), String> {
        write().map(|_| ())
    }
}

/// Write `bytes` over `dest` whole: a temp file beside it, then a rename.
fn write_over(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let dir = dest
        .parent()
        .ok_or_else(|| "a destination with no folder".to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.part", uuid::Uuid::new_v4()));
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, dest)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written.map_err(|e| e.to_string())
}

/// Item 1174b: swap the server's newer version of a taken chat in over the
/// Mac's copy at `local` — only while that copy is still the version the
/// Mac took (checked again here, just before the write). The CLI file
/// first (rewritten for the Mac's folder, over the Mac's older one), then
/// the log.
pub fn replace(
    mac: &MacSide,
    entry: &OutboxEntry,
    local: &Path,
    log: &[u8],
    cli: Option<&[u8]>,
) -> Result<PathBuf, String> {
    let Some(taken) = entry.taken_sha256.as_deref() else {
        return Err(format!("chat {} was never taken", entry.chat));
    };
    if manifest::sha256_hex(log) != entry.log_sha256 {
        return Err(format!(
            "chat {} changed on the server while it was copied; it comes next time",
            entry.chat
        ));
    }
    let (_, now) = manifest::hash_file(local).map_err(|e| e.to_string())?;
    if now != taken {
        return Err(format!(
            "chat {} changed on the Mac meanwhile; the next pass decides",
            entry.chat
        ));
    }
    let project = local
        .parent()
        .and_then(|dir| mac.projects.iter().find(|p| p.session_dir() == dir));
    if let (Some(meta), Some(bytes)) = (&entry.cli, cli) {
        if manifest::sha256_hex(bytes) != meta.sha256 {
            return Err(format!(
                "chat {}'s Claude Code file changed on the server while it was copied; it comes \
                 next time",
                entry.chat
            ));
        }
        if meta.session_id.is_empty()
            || !meta
                .session_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Err(format!("{:?} is not a session id", meta.session_id));
        }
        let kind = Session::load(local)
            .map(|s| s.declared_kind())
            .map_err(|e| format!("chat {}'s log could not be read: {e}", entry.chat))?;
        let text = String::from_utf8(bytes.to_vec())
            .map_err(|_| format!("chat {}'s Claude Code file is not text", entry.chat))?;
        let cwd = mac.cwd_for(project, kind);
        let moved = rewrite_cli(&text, &cwd, None).map_err(|e| e.to_string())?;
        let dest = mac
            .claude_projects
            .join(cli_session::project_folder(&cwd))
            .join(format!("{}.jsonl", meta.session_id));
        // Review fix 3: the Mac's own session file is kept beside it when
        // it differs (`<sid>.pre-1174b`, no `.jsonl`, so the CLI never lists
        // it). The CLI file goes first on purpose: a pass cut off before the
        // log is written leaves the Mac's log the taken version, so the next
        // pass replaces both again; log first would leave a newer log over
        // an older session file that no pass repairs.
        if let Ok(mine) = std::fs::read(&dest)
            && mine != moved.as_bytes()
        {
            write_over(&dest.with_extension("pre-1174b"), &mine)?;
        }
        write_over(&dest, moved.as_bytes())?;
    }
    write_over(local, log)?;
    Ok(local.to_path_buf())
}

/// Read the outbox, place each chat, acknowledge what was placed.
pub async fn run(client: &Client, mac: &MacSide) -> Result<PullReport, String> {
    run_with(client, mac, Arc::new(WriteNow)).await
}

/// [`run`], swapping a taken chat's newer version in through `hook`.
pub async fn run_with(
    client: &Client,
    mac: &MacSide,
    hook: Arc<dyn ReplaceHook>,
) -> Result<PullReport, String> {
    let outbox: Vec<OutboxEntry> = client.get_json("outbox").await?;
    let mut report = PullReport::default();
    let mut took: Vec<Took> = Vec::new();
    let mut claims: Vec<String> = Vec::new();
    for entry in outbox {
        if !crate::store::is_log_id(&entry.chat) {
            report
                .skipped
                .push(format!("{:?} is not a chat id", entry.chat));
            continue;
        }
        let (m, chat) = (mac.clone(), entry.chat.clone());
        let local = tokio::task::spawn_blocking(move || {
            let path = mac_log(&m, &chat)?;
            let sha = manifest::hash_file(&path).ok()?.1;
            Some((path, sha))
        })
        .await
        .map_err(|e| e.to_string())?;
        let todo = step(&entry, local.as_ref().map(|(_, s)| s.as_str()));
        match todo {
            Step::Nothing => continue,
            Step::Took => {
                took.push(Took {
                    chat: entry.chat.clone(),
                    sha256: entry.log_sha256.clone(),
                });
                continue;
            }
            Step::Claim => {
                claims.push(entry.chat.clone());
                continue;
            }
            Step::Place | Step::Replace => {}
        }
        let log = match client
            .get_bytes(&format!("outbox/{}/log", entry.chat))
            .await
        {
            Ok(b) => b,
            Err(e) => {
                report.skipped.push(format!("chat {}: {e}", entry.chat));
                continue;
            }
        };
        let cli = match &entry.cli {
            None => None,
            Some(_) => match client
                .get_bytes(&format!("outbox/{}/cli", entry.chat))
                .await
            {
                Ok(b) => Some(b),
                Err(e) => {
                    report.skipped.push(format!("chat {}: {e}", entry.chat));
                    continue;
                }
            },
        };
        let sha = entry.log_sha256.clone();
        let chat = entry.chat.clone();
        if let (Step::Replace, Some((path, _))) = (todo, local) {
            let (m, hook) = (mac.clone(), hook.clone());
            let done = tokio::task::spawn_blocking(move || {
                let c = entry.chat.clone();
                hook.replace(
                    &c,
                    Box::new(move || replace(&m, &entry, &path, &log, cli.as_deref())),
                )
            })
            .await
            .map_err(|e| e.to_string())?;
            match done {
                Ok(()) => {
                    report.replaced.push(chat.clone());
                    took.push(Took { chat, sha256: sha });
                }
                Err(e) => report.skipped.push(format!("chat {chat}: {e}")),
            }
            continue;
        }
        let mac = mac.clone();
        let placed = tokio::task::spawn_blocking(move || {
            place(&mac, &entry, &log, cli.as_deref()).map_err(|e| (entry.chat.clone(), e))
        })
        .await
        .map_err(|e| e.to_string())?;
        match placed {
            Ok(p) => {
                report.placed.push(p);
                took.push(Took { chat, sha256: sha });
            }
            Err((chat, e)) => report.skipped.push(format!("chat {chat}: {e}")),
        }
    }
    if !took.is_empty() {
        let said = client
            .post_empty(
                "took",
                &TookRequest {
                    chats: took.clone(),
                },
            )
            .await;
        // An Away from before item 1174b has no `took`: the old
        // acknowledgement (its copy goes read-only there, as it did).
        if let Err(e) = said {
            if !e.contains("has no sync routes") {
                return Err(e);
            }
            client
                .post_empty(
                    "ack",
                    &AckRequest {
                        chats: took.into_iter().map(|t| t.chat).collect(),
                    },
                )
                .await?;
        }
    }
    if !claims.is_empty() {
        let rows: Vec<Claimed> = client
            .post_json("claim", &ClaimRequest { chats: claims })
            .await?;
        for row in rows {
            match &row.error {
                Some(e) => report.skipped.push(format!("chat {}: {e}", row.chat)),
                None => report.claimed.push(row),
            }
        }
    }
    Ok(report)
}

/// What a pull of the server's asides did (item 1044, phase 2).
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct AsidesPulled {
    /// The chats that gained exchanges, and how many came in all.
    pub chats: Vec<String>,
    pub added: usize,
    /// Chats left for a later pass, in words.
    pub skipped: Vec<String>,
}

/// The log of `chat` on the Mac: in a project's sessions, else unfiled.
fn mac_log(mac: &MacSide, chat: &str) -> Option<PathBuf> {
    if !crate::store::is_log_id(chat) {
        return None;
    }
    let name = format!("{chat}.jsonl");
    mac.projects
        .iter()
        .map(Project::session_dir)
        .chain(std::iter::once(mac.unfiled_sessions.clone()))
        .map(|dir| dir.join(&name))
        .find(|p| p.is_file())
}

/// Whether the Mac's copy of `chat`'s asides already took in the server
/// doc with this hash (so it need not be fetched).
fn asides_current(mac: &MacSide, chat: &str, sha256: &str) -> bool {
    mac_log(mac, chat)
        .and_then(|log| crate::approval_rules::ask_dir_of_log(&log).ok())
        .map(|dir| crate::aside_store::read_away(&dir.join(crate::aside_store::AWAY_FILE), chat))
        .is_some_and(|d| d.pulled_sha256.as_deref() == Some(sha256))
}

/// Merge one chat's server asides into the Mac's copy beside the chat
/// ([`crate::aside_store::AWAY_FILE`], written only here), by exchange id:
/// what the copy holds is left as it is and a new exchange is appended, so
/// taking the same doc twice adds nothing. `Ok(None)` when the chat is not
/// on this Mac (it has not come down yet, or was deleted here); a private
/// chat's asides are written nowhere (blocker 217). Returns how many
/// exchanges were added.
pub fn place_asides(
    mac: &MacSide,
    doc: &crate::aside_store::AwayDoc,
    sha256: &str,
) -> Result<Option<usize>, String> {
    use crate::aside_store;
    let Some(log) = mac_log(mac, &doc.chat) else {
        return Ok(None);
    };
    if crate::store::mode_of_log(&log) != Some(nightloom_core::ChatMode::Normal) {
        return Ok(None);
    }
    let path = crate::approval_rules::ask_dir_of_log(&log)?.join(aside_store::AWAY_FILE);
    let mut mine = aside_store::read_away(&path, &doc.chat);
    let added = aside_store::merge_away(&mut mine, doc);
    if added == 0 && mine.pulled_sha256.as_deref() == Some(sha256) {
        return Ok(Some(0));
    }
    mine.v = aside_store::AWAY_VERSION;
    mine.pulled_sha256 = Some(sha256.to_string());
    aside_store::write_away(&path, &mine)?;
    Ok(Some(added))
}

/// Bring down the asides asked on the server (item 1044, phase 2): for
/// each chat whose doc changed since the last pass, fetch it and merge it
/// in ([`place_asides`]). Nothing is acknowledged — the server keeps its
/// threads, and the merge is by exchange id.
pub async fn asides(client: &Client, mac: &MacSide) -> Result<AsidesPulled, String> {
    use super::mirror::AsideOutboxEntry;
    let outbox: Vec<AsideOutboxEntry> = client.get_json("asides").await?;
    let mut report = AsidesPulled::default();
    for entry in outbox {
        if !crate::store::is_log_id(&entry.chat) {
            continue;
        }
        // Not fetched: a chat that is not on this Mac (it comes down with
        // its chat, or was deleted here), and a doc already taken in.
        let (m, chat, sha) = (mac.clone(), entry.chat.clone(), entry.sha256.clone());
        let skip = tokio::task::spawn_blocking(move || {
            mac_log(&m, &chat).is_none() || asides_current(&m, &chat, &sha)
        })
        .await
        .map_err(|e| e.to_string())?;
        if skip {
            continue;
        }
        let doc: crate::aside_store::AwayDoc =
            match client.get_json(&format!("asides/{}", entry.chat)).await {
                Ok(d) => d,
                Err(e) => {
                    report.skipped.push(format!("chat {}: {e}", entry.chat));
                    continue;
                }
            };
        if doc.chat != entry.chat {
            report.skipped.push(format!(
                "chat {}: the server sent another chat's asides",
                entry.chat
            ));
            continue;
        }
        // The hash of what was fetched, not of what the list promised: an
        // exchange that ended in between is then fetched once, not twice.
        let sha = serde_json::to_vec(&doc)
            .map(|b| manifest::sha256_hex(&b))
            .unwrap_or_default();
        let m = mac.clone();
        let placed = tokio::task::spawn_blocking(move || place_asides(&m, &doc, &sha))
            .await
            .map_err(|e| e.to_string())?;
        match placed {
            Ok(Some(n)) if n > 0 => {
                report.added += n;
                report.chats.push(entry.chat);
            }
            Ok(_) => {}
            Err(e) => report.skipped.push(format!("chat {}: {e}", entry.chat)),
        }
    }
    Ok(report)
}

/// The Mac's [`MacSide`] for a config dir and its projects.
pub fn mac_side(config: &Path, projects: Vec<Project>) -> MacSide {
    MacSide {
        projects,
        unfiled_sessions: config.join("unfiled").join(crate::project::SESSIONS_DIR),
        claude_projects: cli_session::projects_dir().unwrap_or_else(|| config.join("claude")),
        chat_dir: crate::prompt::chat_dir(),
        unfiled_cwd: std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| config.to_path_buf()),
    }
}
