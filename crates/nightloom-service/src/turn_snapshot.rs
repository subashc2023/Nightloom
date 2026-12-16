//! A hidden git snapshot of the chat's folder at each turn's start and end,
//! so Rewind can put the files back too (nightshift item 765; the 762
//! survey's draft 2, after T3 Code's "restore files too / keep files").
//!
//! A snapshot is a commit of the whole work tree as it is on disk — tracked
//! files with their edits, and untracked ones the repository does not
//! ignore — built in a throwaway index, so his index, HEAD, branches and
//! stash are never touched. It is kept under
//! `refs/nightloom/turns/<chat>/<log index>/{start,end}`: not a branch, not
//! a tag, not in `git log` or `git branch` (only `--all` lists it). The
//! log index is the turn's user message's, which a rewind names.
//!
//! Guards: the whole snapshot has [`BUDGET`] (5 s) or it is dropped and the
//! turn goes on (T3 Code's most-voted bug was a 30 s hang here); a file
//! over [`BIG`] is left out (its blob would sit in his `.git` once per
//! turn) and named in the commit's message; a folder that is not in a git
//! repository has no snapshot, and Rewind says so.
//!
//! Restoring ([`plan`], [`checkout`]) touches only what the rewound turns
//! changed, and of that only what is still as the last of them left it:
//! a file he or another chat changed since is left alone and listed.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

/// The most a turn's snapshot may take before it is dropped.
pub const BUDGET: Duration = Duration::from_secs(5);
/// A file larger than this is not snapshotted.
pub const BIG: u64 = 50 * 1024 * 1024;
const REFS: &str = "refs/nightloom/turns";

/// Which end of a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

impl Edge {
    fn name(self) -> &'static str {
        match self {
            Edge::Start => "start",
            Edge::End => "end",
        }
    }
}

/// Why a snapshot was not taken.
#[derive(Debug, PartialEq, Eq)]
pub enum Skip {
    /// Not inside a git repository (or git is not installed).
    NotGit,
    /// Over [`BUDGET`].
    Slow,
    /// A folder outside git with more to copy than [`SHADOW_MAX`] bytes or
    /// [`SHADOW_FILES`] files (item 1087); the words say how much.
    TooBig(String),
    /// git refused; its words.
    Failed(String),
}

/// The most a snapshot of a folder outside git may copy at once (item
/// 1087): its blobs go to `~/.nightloom/snapshots`, not his `.git`.
pub const SHADOW_MAX: u64 = 512 * 1024 * 1024;
/// And the most files.
pub const SHADOW_FILES: usize = 50_000;
/// The most nested repositories snapshotted beside a folder's own.
pub const NESTED_MAX: usize = 8;

/// Folders a private repository leaves out when the folder has no
/// `.gitignore` of its own to say so: other tools' stores and caches.
const SHADOW_EXCLUDE: &str = "\
node_modules/
target/
.venv/
venv/
__pycache__/
*.pyc
.DS_Store
";

/// Where the private repository of a folder outside git lives (item
/// 1087): `~/.nightloom/snapshots/<name>-<hash of its path>.git`. Under
/// test, a temporary folder, never his home.
fn shadow_dir(root: &Path) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    let base = if cfg!(test) {
        std::env::temp_dir().join(format!("nightloom-shadow-test-{}", std::process::id()))
    } else {
        crate::project::config_dir()?.join("snapshots")
    };
    let hash = Sha256::digest(root.to_string_lossy().as_bytes());
    let hex: String = hash.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let name: String = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    Some(base.join(format!("{name}-{hex}.git")))
}

/// The private repository `dir` is snapshotted into: it has one, and has
/// not become a repository's top folder itself since.
fn shadow_for(dir: &Path) -> Option<PathBuf> {
    let s = shadow_dir(dir)?;
    (s.join("HEAD").is_file() && !dir.join(".git").exists()).then_some(s)
}

/// Make `dir`'s private repository (item 1087), for a folder that is in
/// no git repository. Refused for a folder that holds Nightloom's own
/// (his home, `/`): the snapshot would copy itself.
/// `p` canonical, without Windows' verbatim `\\?\` prefix (item 1163):
/// `canonicalize` adds it there, so a canonical path never `starts_with` a
/// plain one and a folder would not be seen holding his home. A no-op on Unix.
fn real(p: &Path) -> PathBuf {
    let c = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let text = c.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => c,
    }
}

/// His home: `HOME`, else Windows' `USERPROFILE` (item 1163: Windows has
/// no `HOME`, so the guard below never saw his home there).
fn his_home() -> Option<PathBuf> {
    ["HOME", "USERPROFILE"]
        .iter()
        .find_map(|k| std::env::var_os(k).filter(|h| !h.is_empty()))
        .map(PathBuf::from)
}

fn shadow_init(dir: &Path) -> Result<PathBuf, Skip> {
    let s = shadow_dir(dir).ok_or(Skip::NotGit)?;
    if s.join("HEAD").is_file() {
        return Ok(s);
    }
    let dir_real = real(dir);
    let holds = |p: Option<PathBuf>| p.is_some_and(|p| real(&p).starts_with(&dir_real));
    if holds(Some(s.clone())) || holds(crate::project::config_dir()) || holds(his_home()) {
        return Err(Skip::NotGit);
    }
    std::fs::create_dir_all(&s).map_err(|e| Skip::Failed(e.to_string()))?;
    let mut cmd = Command::new("git");
    cmd.arg("init")
        .arg("-q")
        .env("GIT_DIR", &s)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let ok = cmd.status().map(|st| st.success()).unwrap_or(false);
    if !ok || !s.join("HEAD").is_file() {
        let _ = std::fs::remove_dir_all(&s);
        return Err(Skip::NotGit);
    }
    let _ = std::fs::create_dir_all(s.join("info"));
    let _ = std::fs::write(s.join("info/exclude"), SHADOW_EXCLUDE);
    // Which folder this is, for a person reading ~/.nightloom/snapshots.
    let _ = std::fs::write(
        s.join("description"),
        format!(
            "Nightloom turn snapshots of {} (item 1087)\n",
            dir.display()
        ),
    );
    Ok(s)
}

/// The folder a turn in `workspace` is snapshotted at: its repository's
/// top, or, outside git, the folder itself with a private repository made
/// for it (item 1087).
pub fn snapshot_root(workspace: &Path) -> Result<PathBuf, Skip> {
    if let Some(root) = repo_root(workspace) {
        return Ok(root);
    }
    shadow_init(workspace)?;
    Ok(workspace.to_path_buf())
}

/// The repository's top folder holding `dir`, if it is in one — or `dir`
/// itself when it has a private repository ([`snapshot_root`]).
pub fn repo_root(dir: &Path) -> Option<PathBuf> {
    if shadow_for(dir).is_some() {
        return Some(dir.to_path_buf());
    }
    let out = git(
        dir,
        &["rev-parse", "--show-toplevel"],
        &[],
        None,
        deadline(BUDGET),
    )
    .ok()?;
    let top = out.trim();
    (!top.is_empty()).then(|| PathBuf::from(top))
}

fn deadline(d: Duration) -> Instant {
    Instant::now() + d
}

/// Run git in `dir`, killed at `until`. Its stdout, or why it failed.
fn git(
    dir: &Path,
    args: &[&str],
    env: &[(&str, &Path)],
    stdin: Option<&[u8]>,
    until: Instant,
) -> Result<String, Skip> {
    let mut cmd = Command::new("git");
    // A throwaway index copied from a split one would write a new
    // `sharedindex.*` into his `.git` (and may expire old ones): never.
    cmd.arg("-C")
        .arg(dir)
        .args(["-c", "core.splitIndex=false"])
        .args(args);
    // Never a prompt, a pager, an editor or a lock on his index.
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_AUTHOR_NAME", "Nightloom")
        .env("GIT_AUTHOR_EMAIL", "nightloom@localhost")
        .env("GIT_COMMITTER_NAME", "Nightloom")
        .env("GIT_COMMITTER_EMAIL", "nightloom@localhost");
    // A folder outside git: its private repository (item 1087).
    if let Some(shadow) = shadow_for(dir) {
        cmd.env("GIT_DIR", shadow).env("GIT_WORK_TREE", dir);
        // Nightloom's own copies, byte for byte: Git for Windows turns
        // `autocrlf` on system-wide, which would restore `\n` files as
        // `\r\n` (item 1163). His own repositories keep his settings.
        cmd.env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "core.autocrlf")
            .env("GIT_CONFIG_VALUE_0", "false");
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| Skip::NotGit)?;
    let mut out_pipe = child.stdout.take().expect("piped");
    let mut err_pipe = child.stderr.take().expect("piped");
    // The pipes are read on threads that report by channel, so the
    // deadline also covers a helper git started (a filter, a hook, a
    // daemon) that keeps them open after git itself has exited.
    let (tx, rx) = std::sync::mpsc::channel::<(bool, Vec<u8>)>();
    let tx_err = tx.clone();
    std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out_pipe.read_to_end(&mut b);
        let _ = tx.send((true, b));
    });
    std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = err_pipe.read_to_end(&mut b);
        let _ = tx_err.send((false, b));
    });
    if let (Some(bytes), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let bytes = bytes.to_vec();
        std::thread::spawn(move || {
            let _ = pipe.write_all(&bytes);
        });
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() >= until => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Skip::Slow);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => return Err(Skip::Failed(e.to_string())),
        }
    };
    let (mut out, mut err) = (None, None);
    while out.is_none() || err.is_none() {
        // A little grace past the deadline for pipes already at their end.
        let left = until
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(100));
        match rx.recv_timeout(left) {
            Ok((true, b)) => out = Some(b),
            Ok((false, b)) => err = Some(b),
            Err(_) => return Err(Skip::Slow),
        }
    }
    let (out, err) = (out.unwrap_or_default(), err.unwrap_or_default());
    if status.success() {
        Ok(String::from_utf8_lossy(&out).into_owned())
    } else {
        let words = String::from_utf8_lossy(&err).trim().to_string();
        if words.contains("not a git repository") {
            Err(Skip::NotGit)
        } else {
            Err(Skip::Failed(words))
        }
    }
}

/// A commit of the work tree at `root` as it is now, in a throwaway index.
/// Returns the commit's id. Files over [`BIG`] keep whatever the index had
/// (the old version, or nothing) and are named in the message.
pub fn snapshot_commit(root: &Path, until: Instant) -> Result<String, Skip> {
    snapshot_full(root, until).map(|s| s.commit)
}

/// A snapshot, and the repositories nested in the folder that it left
/// out (each relative to the root, no trailing slash).
struct Snap {
    commit: String,
    nested: Vec<String>,
}

/// [`snapshot_commit`], with the nested repositories it found (item
/// 1087): each is snapshotted in its own `.git` by [`snapshot_turn`].
fn snapshot_full(root: &Path, until: Instant) -> Result<Snap, Skip> {
    let shadow = shadow_for(root);
    let tmp = tempfile_dir()?;
    let index = tmp.join("index");
    // His index, copied: its stat cache spares hashing unchanged files.
    if let Ok(real) = git(
        root,
        &["rev-parse", "--git-path", "index"],
        &[],
        None,
        until,
    ) {
        let real = root.join(real.trim());
        if std::fs::copy(&real, &index).is_ok() && keep_index_time(&real, &index).is_err() {
            // An index without its own time would trust stale stats: none
            // at all hashes every file instead (slow, but right).
            let _ = std::fs::remove_file(&index);
        }
    }
    let env: [(&str, &Path); 1] = [("GIT_INDEX_FILE", &index)];
    let list = git(
        root,
        &["ls-files", "-z", "-m", "-d", "-o", "--exclude-standard"],
        &env,
        None,
        until,
    );
    let list = match list {
        Ok(l) => l,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(e);
        }
    };
    let mut keep = Vec::new();
    let mut big = Vec::new();
    let mut nested = Vec::new();
    let mut away = Vec::new();
    let mut bytes = 0u64;
    for p in list.split('\0').filter(|p| !p.is_empty()) {
        // A nested repository is listed as a folder: not ours to copy
        // here; it is snapshotted in its own `.git` (item 1087).
        if let Some(dir) = p.strip_suffix('/') {
            if root.join(dir).join(".git").exists() {
                nested.push(dir.to_string());
            }
            continue;
        }
        match std::fs::symlink_metadata(root.join(p)) {
            Ok(m) if m.is_file() && m.len() > BIG => big.push(p.to_string()),
            // In iCloud and not on this Mac: reading it would download
            // it (item 1087; a folder under Documents can hold gigabytes
            // of these). It keeps whatever the index had.
            Ok(m) if dataless(&m) => away.push(p.to_string()),
            Ok(m) => {
                bytes += if m.is_file() { m.len() } else { 0 };
                keep.push(p.to_string());
            }
            _ => keep.push(p.to_string()),
        }
    }
    // Outside git the copies are Nightloom's to store: a folder with more
    // to copy than this is left alone, and Rewind says so.
    if shadow.is_some() && (bytes > SHADOW_MAX || keep.len() > SHADOW_FILES) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(Skip::TooBig(format!(
            "{} files, {} MB",
            keep.len(),
            bytes / (1024 * 1024)
        )));
    }
    let result = (|| {
        if !keep.is_empty() {
            let mut input = keep.join("\0");
            input.push('\0');
            git(
                root,
                &["update-index", "-z", "--add", "--remove", "--stdin"],
                &env,
                Some(input.as_bytes()),
                until,
            )?;
        }
        let tree = git(root, &["write-tree"], &env, None, until)?;
        let mut msg = String::from("Nightloom turn snapshot (item 765)\n");
        // Where his HEAD stood (item 1087): a rewind says when the turns
        // committed, since a restore does not undo a commit.
        if shadow.is_none()
            && let Ok(head) = git(
                root,
                &["rev-parse", "--verify", "--quiet", "HEAD"],
                &[],
                None,
                until,
            )
            && !head.trim().is_empty()
        {
            msg.push_str(&format!("\nhead: {}\n", head.trim()));
        }
        if !big.is_empty() {
            msg.push_str("\nNot copied, over 50 MB:\n");
            for b in &big {
                msg.push_str(&format!("big: {b}\n"));
            }
        }
        if !away.is_empty() {
            msg.push_str("\nNot copied, in iCloud and not downloaded:\n");
            for a in &away {
                msg.push_str(&format!("away: {a}\n"));
            }
        }
        let commit = git(
            root,
            &["commit-tree", tree.trim(), "-m", &msg],
            &[],
            None,
            until,
        )?;
        Ok(commit.trim().to_string())
    })();
    // The private repository keeps the index this snapshot built, so the
    // next one hashes only what changed (a real repository lends his).
    if let (Ok(_), Some(shadow)) = (&result, &shadow) {
        let next = shadow.join(format!("index.next-{}", std::process::id()));
        let kept = std::fs::copy(&index, &next).is_ok()
            && keep_index_time(&index, &next).is_ok()
            && std::fs::rename(&next, shadow.join("index")).is_ok();
        if !kept {
            let _ = std::fs::remove_file(&next);
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    result.map(|commit| Snap { commit, nested })
}

/// A file iCloud holds and this Mac does not (macOS's `SF_DATALESS`).
#[cfg(target_os = "macos")]
fn dataless(m: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    m.st_flags() & 0x4000_0000 != 0
}
#[cfg(not(target_os = "macos"))]
fn dataless(_: &std::fs::Metadata) -> bool {
    false
}

/// Give the copy of his index `real`'s own modified time (item 1040). Git
/// re-reads a file whose time is not older than the index's ("racily
/// clean": rewritten in the second the index was written, at the same size)
/// instead of trusting its stat. A copy stamped now (Linux; a macOS clone
/// keeps the time) made such a file look clean, and the snapshot kept its
/// old text.
fn keep_index_time(real: &Path, copy: &Path) -> std::io::Result<()> {
    let t = std::fs::metadata(real)?.modified()?;
    std::fs::File::options()
        .write(true)
        .open(copy)?
        .set_modified(t)
}

fn tempfile_dir() -> Result<PathBuf, Skip> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "nightloom-snap-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).map_err(|e| Skip::Failed(e.to_string()))?;
    Ok(dir)
}

fn ref_name(chat: &str, index: usize, edge: Edge) -> String {
    let chat: String = chat
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{REFS}/{chat}/{index}/{}", edge.name())
}

/// Snapshot `workspace` for `chat`'s turn whose message is at log `index`,
/// within [`BUDGET`].
pub fn snapshot_turn(workspace: &Path, chat: &str, index: usize, edge: Edge) -> Result<(), Skip> {
    snapshot_turn_by(workspace, chat, index, edge, deadline(BUDGET))
}

/// [`snapshot_turn`] with its own deadline. The folder's repository (or,
/// outside git, its private one) first, then each repository nested in it,
/// in that repository's own `.git` (item 1087: a project folder outside
/// git whose `.agents` is a repository).
fn snapshot_turn_by(
    workspace: &Path,
    chat: &str,
    index: usize,
    edge: Edge,
    until: Instant,
) -> Result<(), Skip> {
    let root = snapshot_root(workspace)?;
    let name = ref_name(chat, index, edge);
    let snap = snapshot_full(&root, until)?;
    git(
        &root,
        &["update-ref", &name, &snap.commit],
        &[],
        None,
        until,
    )?;
    for dir in distinct_nested(&root, &snap.nested, until) {
        let inner = root.join(&dir);
        match snapshot_full(&inner, until) {
            Ok(s) => {
                git(&inner, &["update-ref", &name, &s.commit], &[], None, until)?;
                nested_seen(&root, Some(&inner));
            }
            Err(Skip::Slow) => return Err(Skip::Slow),
            // A nested repository git cannot read is left out.
            Err(_) => {}
        }
    }
    Ok(())
}

/// The repository store (`--git-common-dir`) `dir` writes its refs to.
fn common_dir(dir: &Path, until: Instant) -> Option<PathBuf> {
    let out = git(dir, &["rev-parse", "--git-common-dir"], &[], None, until).ok()?;
    let p = PathBuf::from(out.trim());
    let p = if p.is_absolute() { p } else { dir.join(p) };
    Some(real(&p))
}

/// The repositories nested in `root` that keep refs of their own (review
/// of item 1087): a linked worktree of `root`'s repository — or of
/// another nested one — shares its refs, so its snapshot under the same
/// ref name would replace theirs. The first of each store is kept; one
/// whose store cannot be read is left out. At most [`NESTED_MAX`].
fn distinct_nested(root: &Path, nested: &[String], until: Instant) -> Vec<String> {
    let mut seen: BTreeSet<PathBuf> = common_dir(root, until).into_iter().collect();
    let mut out = Vec::new();
    for dir in nested {
        if out.len() >= NESTED_MAX {
            break;
        }
        if let Some(c) = common_dir(&root.join(dir), until)
            && seen.insert(c)
        {
            out.push(dir.clone());
        }
    }
    out
}

/// The nested repositories snapshotted this run, by their folder's
/// repository (review of item 1087): the daily prune drops their old
/// snapshots too, or their `.git` would keep every one. `None` only reads.
fn nested_seen(root: &Path, add: Option<&Path>) -> Vec<PathBuf> {
    static SEEN: std::sync::Mutex<std::collections::BTreeMap<PathBuf, BTreeSet<PathBuf>>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());
    let mut m = SEEN.lock().unwrap_or_else(|p| p.into_inner());
    let set = m.entry(root.to_path_buf()).or_default();
    if let Some(a) = add {
        set.insert(a.to_path_buf());
    }
    set.iter().cloned().collect()
}

/// The paths a snapshot did not read (review of item 1087): over [`BIG`]
/// or in iCloud and not downloaded. The snapshot holds the index's
/// version of each, not what was on disk, so it can neither vouch that
/// one is unchanged nor put one back.
pub fn unread_in(root: &Path, commit: &str) -> BTreeSet<String> {
    git(
        root,
        &["log", "-1", "--format=%B", commit],
        &[],
        None,
        deadline(Duration::from_secs(30)),
    )
    .unwrap_or_default()
    .lines()
    .filter_map(|l| l.strip_prefix("big: ").or_else(|| l.strip_prefix("away: ")))
    .map(str::to_string)
    .collect()
}

/// One file the rewound turns changed.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Changed {
    /// Relative to the repository's top folder.
    pub path: String,
    /// `added`, `modified` or `deleted` by the turns.
    pub how: &'static str,
    /// Changed again after the last rewound turn ended (by him, another
    /// chat, or a turn whose end was not saved): left alone by a restore.
    pub since: bool,
}

/// What a restore of the rewound turns' files would do.
#[derive(Clone, Debug, Serialize, Default)]
pub struct Plan {
    /// The chat's folder is in a git repository.
    pub git: bool,
    /// The repository's top folder.
    pub root: Option<String>,
    /// The snapshot before the first rewound turn, and after the last
    /// one that saved its end. `None` when either is missing.
    pub start: Option<String>,
    pub end: Option<String>,
    /// The snapshot of the folder now, taken by the plan: a restore's
    /// changes can be undone back to it.
    pub now: Option<String>,
    pub files: Vec<Changed>,
    /// Why there is nothing to restore, in a sentence, when there is not.
    pub note: Option<String>,
    /// His HEAD moved while the turns ran (item 1087): they committed, and
    /// a restore puts files back but does not undo a commit.
    pub moved: Option<HeadMove>,
    /// The same for each repository nested in the folder that the turns
    /// changed (item 1087); each has its own `root`, and its files are
    /// relative to that.
    pub nested: Vec<Plan>,
}

/// Where HEAD stood before the first rewound turn and after the last.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct HeadMove {
    pub from: String,
    pub to: String,
    /// The commits between them, when `to` descends from `from`.
    pub commits: Option<usize>,
}

/// The `head:` line a snapshot's message carries, if it has one.
fn head_of(root: &Path, commit: &str, until: Instant) -> Option<String> {
    git(
        root,
        &["log", "-1", "--format=%B", commit],
        &[],
        None,
        until,
    )
    .ok()?
    .lines()
    .find_map(|l| l.strip_prefix("head: "))
    .map(|h| h.trim().to_string())
    .filter(|h| !h.is_empty())
}

fn head_move(root: &Path, start: &str, end: &str, until: Instant) -> Option<HeadMove> {
    let from = head_of(root, start, until)?;
    let to = head_of(root, end, until)?;
    if from == to {
        return None;
    }
    let commits = git(
        root,
        &["merge-base", "--is-ancestor", &from, &to],
        &[],
        None,
        until,
    )
    .ok()
    .and_then(|_| {
        git(
            root,
            &["rev-list", "--count", &format!("{from}..{to}")],
            &[],
            None,
            until,
        )
        .ok()
    })
    .and_then(|n| n.trim().parse().ok());
    let short = |s: &str| s.chars().take(7).collect::<String>();
    Some(HeadMove {
        from: short(&from),
        to: short(&to),
        commits,
    })
}

/// When a snapshot commit was made, in seconds (item 1153).
fn commit_time(root: &Path, sha: &str, until: Instant) -> Option<i64> {
    git(root, &["show", "-s", "--format=%ct", sha], &[], None, until)
        .ok()?
        .trim()
        .parse()
        .ok()
}

fn rev(root: &Path, name: &str, until: Instant) -> Option<String> {
    git(
        root,
        &["rev-parse", "--verify", "--quiet", name],
        &[],
        None,
        until,
    )
    .ok()
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
}

/// The turns' indices with a saved `edge`, for `chat`.
fn saved(root: &Path, chat: &str, edge: Edge, until: Instant) -> Vec<usize> {
    let prefix = ref_name(chat, 0, edge);
    let prefix = prefix
        .trim_end_matches(&format!("0/{}", edge.name()))
        .to_string();
    let out = git(
        root,
        &["for-each-ref", "--format=%(refname)", &prefix],
        &[],
        None,
        until,
    )
    .unwrap_or_default();
    let mut v: Vec<usize> = out
        .lines()
        .filter_map(|l| l.strip_prefix(&prefix))
        .filter_map(|rest| rest.strip_suffix(&format!("/{}", edge.name())))
        .filter_map(|n| n.parse().ok())
        .collect();
    v.sort_unstable();
    v
}

fn diff(root: &Path, a: &str, b: &str, until: Instant) -> Result<Vec<(char, String)>, Skip> {
    let out = git(
        root,
        &[
            "diff-tree",
            "-r",
            "-z",
            "--no-renames",
            "--name-status",
            a,
            b,
        ],
        &[],
        None,
        until,
    )?;
    let mut parts = out.split('\0').filter(|s| !s.is_empty());
    let mut v = Vec::new();
    while let (Some(st), Some(p)) = (parts.next(), parts.next()) {
        v.push((st.chars().next().unwrap_or('M'), p.to_string()));
    }
    Ok(v)
}

/// What rewinding `chat` to the turn whose message is at log `first`
/// would restore. `first` is the first rewound user message.
pub fn plan(workspace: &Path, chat: &str, first: usize) -> Plan {
    let until = deadline(Duration::from_secs(30));
    let Some(root) = repo_root(workspace) else {
        return Plan {
            note: Some(
                "No file snapshot of this folder (it is not in a git repository, and the turn ran before Nightloom kept its own), so its files cannot be restored."
                    .into(),
            ),
            ..Plan::default()
        };
    };
    let (mut p, nested) = plan_at(&root, chat, first, until);
    // Repositories nested in the folder, each from its own snapshots; one
    // the turns left alone is not listed.
    if p.start.is_some() {
        p.nested = distinct_nested(&root, &nested, until)
            .iter()
            .map(|dir| plan_at(&root.join(dir), chat, first, until).0)
            .filter(|n| n.start.is_some() && (!n.files.is_empty() || n.moved.is_some()))
            .collect();
        if p.files.is_empty() && !p.nested.is_empty() {
            p.note = None;
        }
    }
    p
}

/// [`plan`] for one repository, and the repositories nested in it now.
fn plan_at(root: &Path, chat: &str, first: usize, until: Instant) -> (Plan, Vec<String>) {
    let root = root.to_path_buf();
    let mut nested = Vec::new();
    let p = (|| {
        let mut p = Plan {
            git: true,
            root: Some(root.to_string_lossy().into_owned()),
            ..Plan::default()
        };
        let start = rev(&root, &ref_name(chat, first, Edge::Start), until);
        let ends = saved(&root, chat, Edge::End, until);
        let end = ends
            .iter()
            .rfind(|&&i| i >= first)
            .and_then(|&i| rev(&root, &ref_name(chat, i, Edge::End), until))
            // Item 1153: a message taken mid-turn (backlog 328) has no turn
            // of its own; the turn it joined ended under an earlier index.
            // That end counts when it was taken after this message's start.
            .or_else(|| {
                let start = start.as_deref()?;
                let i = *ends.iter().rfind(|&&i| i < first)?;
                let sha = rev(&root, &ref_name(chat, i, Edge::End), until)?;
                (commit_time(&root, &sha, until)? >= commit_time(&root, start, until)?)
                    .then_some(sha)
            });
        let (Some(start), Some(end)) = (start, end) else {
            p.note = Some(
            "No file snapshot for this turn (it ran before snapshots, or its snapshot was skipped), so its files cannot be restored."
                .into(),
        );
            return p;
        };
        let now = match snapshot_full(&root, until) {
            Ok(s) => {
                nested = s.nested;
                s.commit
            }
            Err(e) => {
                p.note = Some(format!("Could not read the folder as it is now: {e:?}"));
                return p;
            }
        };
        p.moved = head_move(&root, &start, &end, until);
        let changed = match diff(&root, &start, &end, until) {
            Ok(c) => c,
            Err(e) => {
                p.note = Some(format!("Could not compare the snapshots: {e:?}"));
                return p;
            }
        };
        // A file the snapshot of now could not read may have changed:
        // it counts as changed since (review of item 1087).
        let since: BTreeSet<String> = diff(&root, &end, &now, until)
            .unwrap_or_default()
            .into_iter()
            .map(|(_, p)| p)
            .chain(unread_in(&root, &now))
            .collect();
        p.files = changed
            .into_iter()
            .map(|(st, path)| Changed {
                since: since.contains(&path),
                how: match st {
                    'A' => "added",
                    'D' => "deleted",
                    _ => "modified",
                },
                path,
            })
            .collect();
        if p.files.is_empty() {
            p.note = Some("The rewound turns changed no files.".into());
        }
        p.start = Some(start);
        p.end = Some(end);
        p.now = Some(now);
        p
    })();
    (p, nested)
}

/// Write `paths` (relative to `root`) as they are in commit `from`, without
/// touching his index or HEAD. Returns the paths that could not be written,
/// with git's words.
pub fn checkout(root: &Path, from: &str, paths: &[String]) -> Vec<(String, String)> {
    let until = deadline(Duration::from_secs(60));
    let Ok(tmp) = tempfile_dir() else {
        return paths
            .iter()
            .map(|p| (p.clone(), "no temporary folder".into()))
            .collect();
    };
    let index = tmp.join("index");
    let env: [(&str, &Path); 1] = [("GIT_INDEX_FILE", &index)];
    let mut failed = Vec::new();
    match git(root, &["read-tree", from], &env, None, until) {
        Err(e) => failed.extend(paths.iter().map(|p| (p.clone(), format!("{e:?}")))),
        Ok(_) => {
            for p in paths {
                let out = git(
                    root,
                    &["checkout-index", "-f", "-q", "--", p],
                    &env,
                    None,
                    until,
                );
                if let Err(e) = out {
                    failed.push((
                        p.clone(),
                        match e {
                            Skip::Failed(w) => w,
                            other => format!("{other:?}"),
                        },
                    ));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    failed
}

/// The files that differ now from commit `guard`, or `None` when the
/// folder could not be read. A restore leaves these alone.
pub fn changed_since(root: &Path, guard: &str) -> Option<BTreeSet<String>> {
    let until = deadline(Duration::from_secs(30));
    let now = snapshot_commit(root, until).ok()?;
    Some(
        diff(root, guard, &now, until)
            .ok()?
            .into_iter()
            .map(|(_, p)| p)
            .collect(),
    )
}

/// The files that differ between two snapshots (item 1087: a restore
/// reads the folder once, as its own undo point, and guards against that).
pub fn changed_between(root: &Path, a: &str, b: &str) -> Option<BTreeSet<String>> {
    Some(
        diff(root, a, b, deadline(Duration::from_secs(30)))
            .ok()?
            .into_iter()
            .map(|(_, p)| p)
            .collect(),
    )
}

/// Which of `paths` commit `from` holds (the rest it does not have: a
/// restore to it moves them aside rather than writing them).
pub fn present_in(root: &Path, from: &str, paths: &[String]) -> BTreeSet<String> {
    if paths.is_empty() {
        return BTreeSet::new();
    }
    let mut args = vec![
        "ls-tree",
        "-r",
        "-z",
        "--name-only",
        "--full-tree",
        from,
        "--",
    ];
    args.extend(paths.iter().map(String::as_str));
    git(root, &args, &[], None, deadline(Duration::from_secs(30)))
        .unwrap_or_default()
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// A fresh snapshot of `root` now, for a restore's undo.
pub fn now(root: &Path) -> Option<String> {
    snapshot_commit(root, deadline(Duration::from_secs(30))).ok()
}

/// The folders whose snapshot ran over [`BUDGET`] this run: not
/// snapshotted again until Nightloom restarts (a folder slow once is slow
/// every turn), and said once.
static SLOW: std::sync::Mutex<BTreeSet<PathBuf>> = std::sync::Mutex::new(BTreeSet::new());

fn slow() -> std::sync::MutexGuard<'static, BTreeSet<PathBuf>> {
    SLOW.lock().unwrap_or_else(|p| p.into_inner())
}

/// How long a turn's snapshots are kept. A rewind further back has no
/// file restore; the snapshots' objects become his `git gc`'s to drop.
pub const KEEP: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// Drop the repository's turn snapshots (every chat's) older than `keep`.
/// How many it dropped.
pub fn prune(root: &Path, keep: Duration) -> usize {
    let until = deadline(Duration::from_secs(600));
    let cutoff = std::time::SystemTime::now()
        .checked_sub(keep)
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let list = git(
        root,
        &[
            "for-each-ref",
            "--format=%(refname) %(committerdate:unix)",
            REFS,
        ],
        &[],
        None,
        until,
    )
    .unwrap_or_default();
    let old: Vec<&str> = list
        .lines()
        .filter_map(|l| l.rsplit_once(' '))
        .filter(|(_, t)| t.parse::<u64>().is_ok_and(|t| t < cutoff))
        .map(|(r, _)| r)
        .collect();
    if old.is_empty() {
        return 0;
    }
    let input: String = old.iter().map(|r| format!("delete {r}\n")).collect();
    git(
        root,
        &["update-ref", "--stdin"],
        &[],
        Some(input.as_bytes()),
        until,
    )
    .map_or(0, |_| old.len())
}

/// The folders pruned this run, and when: at most once a day each.
static PRUNED: std::sync::Mutex<std::collections::BTreeMap<PathBuf, Instant>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

fn prune_due(workspace: &Path) -> bool {
    let mut m = PRUNED.lock().unwrap_or_else(|p| p.into_inner());
    let due = m
        .get(workspace)
        .is_none_or(|t| t.elapsed() > Duration::from_secs(24 * 60 * 60));
    if due {
        m.insert(workspace.to_path_buf(), Instant::now());
    }
    due
}

/// Item 1153: the folder as a message taken mid-turn (backlog 328) found
/// it, saved as that message's start, off the turn's path. Before this, a
/// rewind to such a message had no snapshot to restore from (his rewind of
/// 2026-12-04 12:00 AM: "No file snapshot for this turn").
pub fn snapshot_mid(workspace: PathBuf, chat: String, index: usize) {
    if slow().contains(&workspace) {
        return;
    }
    std::thread::spawn(move || {
        let _ = snapshot_turn(&workspace, &chat, index, Edge::Start);
    });
}

/// Snapshot a turn's edge off the async runtime. `Some(sentence)` when the
/// turn should be told it was skipped (once per slow folder per run).
pub async fn snapshot_edge(
    workspace: PathBuf,
    chat: String,
    index: usize,
    edge: Edge,
) -> Option<String> {
    if slow().contains(&workspace) {
        return None;
    }
    let ws = workspace.clone();
    let r = tokio::task::spawn_blocking(move || snapshot_turn(&ws, &chat, index, edge))
        .await
        .ok()?;
    if r.is_ok() && edge == Edge::Start && prune_due(&workspace) {
        // Off the turn's path, and never killed: a ref deletion cut short
        // could leave a lock on his refs.
        std::thread::spawn(move || {
            if let Some(root) = repo_root(&workspace) {
                prune(&root, KEEP);
                // Repositories nested in it keep snapshots in their own
                // `.git` (review of item 1087): theirs go too.
                for inner in nested_seen(&root, None) {
                    prune(&inner, KEEP);
                }
                // The private repository's dropped snapshots are
                // Nightloom's to clear (git's own two-week grace holds).
                if shadow_for(&root).is_some() {
                    let _ = git(
                        &root,
                        &["gc", "--auto", "--quiet"],
                        &[],
                        None,
                        deadline(Duration::from_secs(600)),
                    );
                }
            }
        });
        return None;
    }
    match r {
        // Outside git, the first snapshot copies the whole folder (item
        // 1087): past 5 s it goes on off the turn's path, and the folder's
        // snapshots come back on once it is done.
        Err(Skip::Slow) if shadow_for(&workspace).is_some() => {
            slow().insert(workspace.clone());
            std::thread::spawn(move || {
                let until = deadline(Duration::from_secs(300));
                if snapshot_full(&workspace, until).is_ok() {
                    slow().remove(&workspace);
                }
            });
            Some(
                "Nightloom is copying this folder for its first file snapshot (it is not in git); Rewind cannot restore this turn's files."
                    .into(),
            )
        }
        Err(Skip::Slow) => {
            slow().insert(workspace);
            Some(
                "File snapshots are off for this folder until Nightloom restarts: one took over 5 s, so Rewind cannot restore this turn's files."
                    .into(),
            )
        }
        Err(Skip::TooBig(size)) => {
            slow().insert(workspace);
            Some(format!(
                "File snapshots are off for this folder: it is not in git and has too much to copy ({size}), so Rewind cannot restore its files."
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Item 1313: a loaded machine's deadline for the tests' snapshots. The
    /// real 5 s [`BUDGET`] tripped (`Err(Slow)`) when the whole suite ran
    /// beside other builds; no test here is about the budget — the ones
    /// about the deadline pass their own (`Instant::now()`, a short one).
    const LOADED: Duration = Duration::from_secs(120);

    /// [`super::snapshot_turn`] on [`LOADED`]; shadows the glob import.
    fn snapshot_turn(workspace: &Path, chat: &str, index: usize, edge: Edge) -> Result<(), Skip> {
        snapshot_turn_by(workspace, chat, index, edge, deadline(LOADED))
    }

    fn sh(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .unwrap();
        assert!(
            ok.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&ok.stderr)
        );
    }

    fn out(dir: &Path, args: &[&str]) -> String {
        let o = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).into_owned()
    }

    fn repo(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nightloom-765-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        sh(&d, &["init", "-q"]);
        // Byte-for-byte checkouts: Windows runners set core.autocrlf, which
        // would restore "v1\r\n" (item 864).
        sh(&d, &["config", "core.autocrlf", "false"]);
        std::fs::write(d.join("kept.txt"), "v1\n").unwrap();
        std::fs::write(d.join("gone.txt"), "here\n").unwrap();
        std::fs::write(d.join(".gitignore"), "ignored/\n").unwrap();
        sh(&d, &["add", "kept.txt", "gone.txt", ".gitignore"]);
        sh(&d, &["commit", "-q", "-m", "base"]);
        d
    }

    /// Item 1153: a message taken mid-turn has its own start; a rewind to
    /// it restores what came after it, from the end of the turn it joined,
    /// and leaves what the turn did before it alone.
    #[test]
    fn a_rewind_to_a_message_taken_mid_turn_restores_only_what_followed_it() {
        let d = repo("mid");
        snapshot_turn(&d, "chat-m", 4, Edge::Start).unwrap();
        std::fs::write(d.join("kept.txt"), "before his message\n").unwrap();
        snapshot_turn(&d, "chat-m", 8, Edge::Start).unwrap();
        std::fs::write(d.join("thread.md"), "after\n").unwrap();
        snapshot_turn(&d, "chat-m", 4, Edge::End).unwrap();
        let p = plan(&d, "chat-m", 8);
        assert!(p.note.is_none(), "{p:?}");
        let files: Vec<(&str, &str)> = p.files.iter().map(|f| (f.path.as_str(), f.how)).collect();
        assert_eq!(files, [("thread.md", "added")], "{p:?}");
        // No start of its own (before this build): still no snapshot.
        let q = plan(&d, "chat-m", 6);
        assert!(q.note.unwrap().contains("No file snapshot"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_rewind_restores_what_the_turns_changed_and_leaves_his_repo_alone() {
        let d = repo("restore");
        // His own uncommitted edit, before the turn: kept through it all.
        std::fs::write(d.join("dirty.txt"), "his\n").unwrap();
        let head = out(&d, &["rev-parse", "HEAD"]);
        snapshot_turn(&d, "chat-1", 4, Edge::Start).unwrap();
        // The turn: edits one, deletes one, makes one, writes an ignored one.
        std::fs::write(d.join("kept.txt"), "v2\n").unwrap();
        std::fs::remove_file(d.join("gone.txt")).unwrap();
        std::fs::write(d.join("new.txt"), "made\n").unwrap();
        std::fs::create_dir_all(d.join("ignored")).unwrap();
        std::fs::write(d.join("ignored/x"), "build\n").unwrap();
        snapshot_turn(&d, "chat-1", 4, Edge::End).unwrap();
        // After the turn he edits the new file himself.
        std::fs::write(d.join("new.txt"), "his now\n").unwrap();

        let p = plan(&d, "chat-1", 4);
        assert!(p.git && p.note.is_none(), "{p:?}");
        let got: Vec<_> = p
            .files
            .iter()
            .map(|c| (c.path.as_str(), c.how, c.since))
            .collect();
        assert_eq!(
            got,
            [
                ("gone.txt", "deleted", false),
                ("kept.txt", "modified", false),
                ("new.txt", "added", true)
            ]
        );
        let root = PathBuf::from(p.root.unwrap());
        let failed = checkout(
            &root,
            p.start.as_deref().unwrap(),
            &["kept.txt".into(), "gone.txt".into()],
        );
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(std::fs::read_to_string(d.join("kept.txt")).unwrap(), "v1\n");
        assert_eq!(
            std::fs::read_to_string(d.join("gone.txt")).unwrap(),
            "here\n"
        );
        assert_eq!(
            std::fs::read_to_string(d.join("new.txt")).unwrap(),
            "his now\n"
        );
        assert_eq!(
            std::fs::read_to_string(d.join("dirty.txt")).unwrap(),
            "his\n"
        );
        // HEAD, his index and branches untouched; the refs are hidden.
        assert_eq!(out(&d, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            out(&d, &["status", "--porcelain"]),
            "?? dirty.txt\n?? new.txt\n"
        );
        assert_eq!(
            out(&d, &["branch", "--format=%(refname)"]).lines().count(),
            1
        );
        assert!(!out(&d, &["log", "--oneline"]).contains("Nightloom"));
        assert!(out(&d, &["stash", "list"]).is_empty());
        // The restore can be undone back to the plan's "now".
        let failed = checkout(&root, p.now.as_deref().unwrap(), &["kept.txt".into()]);
        assert!(failed.is_empty());
        assert_eq!(std::fs::read_to_string(d.join("kept.txt")).unwrap(), "v2\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn no_git_and_no_snapshot_each_say_so() {
        let d = std::env::temp_dir().join(format!("nightloom-765-plain-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // The temp folder may sit inside a repository on some machines.
        // Item 1087: a folder outside git has no snapshot until a turn
        // runs there (then it gets a private repository; see below).
        if repo_root(&d).is_none() {
            let p = plan(&d, "c", 0);
            assert!(!p.git && p.note.unwrap().contains("not in a git repository"));
        }
        let r = repo("none");
        let p = plan(&r, "c", 3);
        assert!(p.git && p.files.is_empty());
        assert!(p.note.unwrap().contains("No file snapshot"));
        let _ = std::fs::remove_dir_all(&r);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_big_file_is_left_out_and_named() {
        let d = repo("big");
        let f = std::fs::File::create(d.join("huge.bin")).unwrap();
        f.set_len(BIG + 1).unwrap();
        let c = snapshot_commit(&d, deadline(LOADED)).unwrap();
        let msg = out(&d, &["log", "-1", "--format=%B", &c]);
        assert!(msg.contains("big: huge.bin"), "{msg}");
        let tree = out(&d, &["ls-tree", "-r", "--name-only", &c]);
        assert!(!tree.contains("huge.bin"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_split_index_gets_no_new_shared_index_from_a_snapshot() {
        let d = repo("split");
        sh(&d, &["config", "core.splitIndex", "true"]);
        sh(&d, &["update-index", "--split-index"]);
        let shared = || {
            std::fs::read_dir(d.join(".git"))
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().starts_with("sharedindex."))
                .count()
        };
        let before = shared();
        assert!(before >= 1);
        std::fs::write(d.join("kept.txt"), "v2\n").unwrap();
        std::fs::write(d.join("new.txt"), "new\n").unwrap();
        snapshot_turn(&d, "c", 1, Edge::Start).unwrap();
        assert_eq!(shared(), before);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_helper_holding_gits_pipes_open_cannot_outlast_the_deadline() {
        let d = repo("hold");
        let t = Instant::now();
        let r = git(
            &d,
            &["-c", "alias.hold=!sleep 4 & true", "hold"],
            &[],
            None,
            t + Duration::from_millis(500),
        );
        assert_eq!(r, Err(Skip::Slow));
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn snapshots_older_than_two_weeks_are_pruned() {
        let d = repo("prune");
        snapshot_turn(&d, "c", 2, Edge::Start).unwrap();
        // One from two months ago, as its commit date says.
        let tree = out(&d, &["write-tree"]);
        let o = Command::new("git")
            .arg("-C")
            .arg(&d)
            .args(["commit-tree", tree.trim(), "-m", "old"])
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .env("GIT_COMMITTER_DATE", "@1000000000 +0000")
            .output()
            .unwrap();
        let old = String::from_utf8_lossy(&o.stdout).trim().to_string();
        sh(&d, &["update-ref", &ref_name("other", 1, Edge::End), &old]);
        assert_eq!(prune(&d, KEEP), 1);
        let refs = out(&d, &["for-each-ref", "--format=%(refname)", REFS]);
        assert_eq!(refs.trim(), ref_name("c", 2, Edge::Start));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_merge_in_progress_is_snapshotted_and_left_unmerged() {
        let d = repo("merge");
        sh(&d, &["checkout", "-q", "-b", "side"]);
        std::fs::write(d.join("kept.txt"), "side\n").unwrap();
        sh(&d, &["commit", "-q", "-am", "side"]);
        sh(&d, &["checkout", "-q", "-"]);
        std::fs::write(d.join("kept.txt"), "main\n").unwrap();
        sh(&d, &["commit", "-q", "-am", "main"]);
        // The merge stops on a conflict; his index holds it unmerged.
        let _ = Command::new("git")
            .arg("-C")
            .arg(&d)
            .args(["merge", "-q", "side"])
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .unwrap();
        let status = out(&d, &["status", "--porcelain"]);
        assert_eq!(status, "UU kept.txt\n");
        let index = std::fs::read(d.join(".git/index")).unwrap();
        snapshot_turn(&d, "c", 1, Edge::Start).unwrap();
        assert_eq!(std::fs::read(d.join(".git/index")).unwrap(), index);
        assert_eq!(out(&d, &["status", "--porcelain"]), status);
        assert!(d.join(".git/MERGE_HEAD").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_snapshot_past_its_deadline_is_dropped() {
        let d = repo("slow");
        assert_eq!(snapshot_commit(&d, Instant::now()), Err(Skip::Slow));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn set_mtime(path: &Path, t: std::time::SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    /// Item 1040: CI (Ubuntu) once saw a snapshot keep a file's old text
    /// when the test wrote it, committed it and rewrote it at the same size
    /// all within one second. His index then holds a racily-clean entry
    /// (file time not older than the index's own): git re-reads such a file
    /// rather than trust its stat. A copy of the index with a fresh time made
    /// the entry look safely clean. Made deterministic here: whole-second
    /// stat only (as a git without nanosecond times compares), and the file
    /// and the index stamped with one time.
    #[test]
    fn a_same_second_same_size_rewrite_is_snapshotted() {
        let d = repo("racy");
        sh(&d, &["config", "core.checkStat", "minimal"]);
        sh(&d, &["config", "core.trustCtime", "false"]);
        let t = std::time::SystemTime::now() - Duration::from_secs(100);
        set_mtime(&d.join("kept.txt"), t);
        sh(&d, &["update-index", "--refresh"]);
        // His index written in the same second as the file: racily clean.
        set_mtime(&d.join(".git/index"), t);
        assert!(out(&d, &["--no-optional-locks", "status", "--porcelain"]).is_empty());
        std::fs::write(d.join("kept.txt"), "t2\n").unwrap();
        set_mtime(&d.join("kept.txt"), t);
        // Git itself sees the rewrite in his index.
        assert_eq!(
            out(&d, &["--no-optional-locks", "status", "--porcelain"]),
            " M kept.txt\n"
        );
        let c = snapshot_commit(&d, deadline(Duration::from_secs(30))).unwrap();
        assert_eq!(out(&d, &["show", &format!("{c}:kept.txt")]), "t2\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_end_is_the_last_saved_turn_at_or_after_the_rewind() {
        let d = repo("two");
        // Item 1040: the three texts of kept.txt are one size, and on a clock
        // that ticks coarsely (Linux CI) they were written within one tick
        // of his index: racily clean, so only a snapshot that keeps the
        // index's time re-reads them. Made the same on every machine: the
        // file and the index carry one time, whatever the clock.
        let t = std::time::SystemTime::now() - Duration::from_secs(100);
        sh(&d, &["config", "core.checkStat", "minimal"]);
        sh(&d, &["config", "core.trustCtime", "false"]);
        set_mtime(&d.join("kept.txt"), t);
        sh(&d, &["update-index", "--refresh"]);
        set_mtime(&d.join(".git/index"), t);
        snapshot_turn(&d, "c", 2, Edge::Start).unwrap();
        std::fs::write(d.join("kept.txt"), "t1\n").unwrap();
        set_mtime(&d.join("kept.txt"), t);
        snapshot_turn(&d, "c", 2, Edge::End).unwrap();
        snapshot_turn(&d, "c", 10, Edge::Start).unwrap();
        std::fs::write(d.join("kept.txt"), "t2\n").unwrap();
        set_mtime(&d.join("kept.txt"), t);
        std::fs::write(d.join("b.txt"), "t2\n").unwrap();
        snapshot_turn(&d, "c", 10, Edge::End).unwrap();
        let p = plan(&d, "c", 2);
        let got: Vec<_> = p
            .files
            .iter()
            .map(|c| (c.path.as_str(), c.how, c.since))
            .collect();
        assert_eq!(
            got,
            [("b.txt", "added", false), ("kept.txt", "modified", false)]
        );
        // Rewinding only the second turn.
        let p = plan(&d, "c", 10);
        assert_eq!(p.files.len(), 2);
        let failed = checkout(
            Path::new(p.root.as_deref().unwrap()),
            p.start.as_deref().unwrap(),
            &["kept.txt".into()],
        );
        assert!(failed.is_empty());
        assert_eq!(std::fs::read_to_string(d.join("kept.txt")).unwrap(), "t1\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A folder in no repository (item 1087).
    fn plain(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nightloom-1087-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_folder_outside_git_is_snapshotted_in_a_private_repository() {
        let d = plain("shadow");
        if repo_root(&d).is_some() {
            return; // the temp folder sits inside a repository here
        }
        std::fs::write(d.join("kept.txt"), "v1\n").unwrap();
        std::fs::write(d.join("gone.txt"), "here\n").unwrap();
        std::fs::create_dir_all(d.join("node_modules/x")).unwrap();
        std::fs::write(d.join("node_modules/x/i.js"), "1\n").unwrap();
        snapshot_turn(&d, "c", 4, Edge::Start).unwrap();
        // Nothing of git's in his folder; the copies are Nightloom's.
        assert!(!d.join(".git").exists());
        let shadow = shadow_for(&d).expect("a private repository");
        assert!(shadow.join("index").is_file(), "the index is kept");
        // The turn: a shell edit no tool names, a delete, a new file.
        std::fs::write(d.join("kept.txt"), "v2\n").unwrap();
        std::fs::remove_file(d.join("gone.txt")).unwrap();
        std::fs::write(d.join("new.txt"), "made\n").unwrap();
        std::fs::write(d.join("node_modules/x/i.js"), "2\n").unwrap();
        snapshot_turn(&d, "c", 4, Edge::End).unwrap();
        // After the turn he edits one of them himself.
        std::fs::write(d.join("new.txt"), "his now\n").unwrap();
        let p = plan(&d, "c", 4);
        assert!(p.git && p.note.is_none() && p.moved.is_none(), "{p:?}");
        let got: Vec<_> = p
            .files
            .iter()
            .map(|c| (c.path.as_str(), c.how, c.since))
            .collect();
        assert_eq!(
            got,
            [
                ("gone.txt", "deleted", false),
                ("kept.txt", "modified", false),
                ("new.txt", "added", true)
            ]
        );
        let root = PathBuf::from(p.root.clone().unwrap());
        let failed = checkout(
            &root,
            p.start.as_deref().unwrap(),
            &["kept.txt".into(), "gone.txt".into()],
        );
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(std::fs::read(d.join("kept.txt")).unwrap(), b"v1\n");
        assert_eq!(std::fs::read(d.join("gone.txt")).unwrap(), b"here\n");
        assert_eq!(std::fs::read(d.join("new.txt")).unwrap(), b"his now\n");
        assert!(!d.join(".git").exists());
        // Undone back to the plan's "now".
        let failed = checkout(&root, p.now.as_deref().unwrap(), &["kept.txt".into()]);
        assert!(failed.is_empty());
        assert_eq!(std::fs::read(d.join("kept.txt")).unwrap(), b"v2\n");
        let _ = std::fs::remove_dir_all(&shadow);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The PoC 6 shape (2026-12-01): a project folder outside git whose
    /// `.agents` is a repository; a shell command edited a file in it.
    #[test]
    fn a_repository_nested_in_the_folder_is_snapshotted_in_its_own_git() {
        let d = plain("nested");
        if repo_root(&d).is_some() {
            return;
        }
        let inner = d.join(".agents");
        std::fs::create_dir_all(inner.join("threads")).unwrap();
        sh(&inner, &["init", "-q"]);
        sh(&inner, &["config", "core.autocrlf", "false"]);
        std::fs::write(inner.join("threads/thread.md"), "1. He: a\n").unwrap();
        sh(&inner, &["add", "."]);
        sh(&inner, &["commit", "-q", "-m", "base"]);
        std::fs::write(d.join("notes.md"), "n1\n").unwrap();
        let head = out(&inner, &["rev-parse", "HEAD"]);
        snapshot_turn(&d, "c", 7, Edge::Start).unwrap();
        std::fs::write(inner.join("threads/thread.md"), "1. He: a\n4. Q-38\n").unwrap();
        std::fs::write(inner.join("log.md"), "wrap-up\n").unwrap();
        snapshot_turn(&d, "c", 7, Edge::End).unwrap();
        let p = plan(&d, "c", 7);
        assert!(p.files.is_empty() && p.note.is_none(), "{p:?}");
        assert_eq!(p.nested.len(), 1, "{p:?}");
        let n = &p.nested[0];
        let inner_root = PathBuf::from(n.root.clone().unwrap());
        assert!(inner_root.ends_with(".agents"), "{inner_root:?}");
        let got: Vec<_> = n.files.iter().map(|c| (c.path.as_str(), c.how)).collect();
        assert_eq!(
            got,
            [("log.md", "added"), ("threads/thread.md", "modified")]
        );
        let failed = checkout(
            &inner_root,
            n.start.as_deref().unwrap(),
            &["threads/thread.md".into()],
        );
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(
            std::fs::read(inner.join("threads/thread.md")).unwrap(),
            b"1. He: a\n"
        );
        // His nested repository: HEAD and branches as they were.
        assert_eq!(out(&inner, &["rev-parse", "HEAD"]), head);
        assert!(out(&inner, &["stash", "list"]).is_empty());
        // A turn that leaves the nested repository alone does not list it.
        snapshot_turn(&d, "c", 9, Edge::Start).unwrap();
        std::fs::write(d.join("notes.md"), "n2\n").unwrap();
        snapshot_turn(&d, "c", 9, Edge::End).unwrap();
        let p = plan(&d, "c", 9);
        assert_eq!(p.files.len(), 1);
        assert!(p.nested.is_empty(), "{p:?}");
        if let Some(s) = shadow_for(&d) {
            let _ = std::fs::remove_dir_all(s);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_commit_by_the_turn_is_named_since_a_restore_does_not_undo_it() {
        let d = repo("moved");
        snapshot_turn(&d, "c", 1, Edge::Start).unwrap();
        std::fs::write(d.join("kept.txt"), "v2\n").unwrap();
        sh(&d, &["commit", "-q", "-am", "the turn's"]);
        snapshot_turn(&d, "c", 1, Edge::End).unwrap();
        let p = plan(&d, "c", 1);
        let m = p.moved.expect("HEAD moved");
        assert_eq!(m.commits, Some(1));
        assert_eq!(m.to, out(&d, &["rev-parse", "--short=7", "HEAD"]).trim());
        assert_eq!(p.files.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn his_home_never_gets_a_private_repository() {
        // The root of his home's drive (`/` on a Mac, `C:\` on Windows)
        // holds his home and Nightloom's own folder: refused before
        // anything is made. (Item 1163: Windows CI ran from `D:\`, whose
        // `/` holds neither.)
        let home = his_home().expect("a home");
        let root = home.ancestors().last().unwrap();
        assert_eq!(shadow_init(root).err(), Some(Skip::NotGit));
        assert!(shadow_for(root).is_none());
    }

    /// Review of item 1087, blocker 2: a file the turn changed that he
    /// then grew past 50 MB is not read by the snapshot of now, which
    /// holds the index's (the turn's) version; it must count as changed
    /// since, or a restore would write over his edit with no copy.
    #[test]
    fn a_file_grown_past_the_big_limit_after_the_turn_counts_as_changed_since() {
        let d = plain("big-since");
        if repo_root(&d).is_some() {
            return; // the temp folder sits inside a repository here
        }
        std::fs::write(d.join("data.csv"), "v1\n").unwrap();
        snapshot_turn(&d, "c", 2, Edge::Start).unwrap();
        std::fs::write(d.join("data.csv"), "v2 by the turn\n").unwrap();
        snapshot_turn(&d, "c", 2, Edge::End).unwrap();
        // His later edit, past the limit: the snapshot cannot read it.
        let f = std::fs::File::create(d.join("data.csv")).unwrap();
        f.set_len(BIG + 1).unwrap();
        drop(f);
        let p = plan(&d, "c", 2);
        let c = p
            .files
            .iter()
            .find(|c| c.path == "data.csv")
            .expect("listed");
        assert!(c.since, "{p:?}");
        assert!(unread_in(&d, p.now.as_deref().unwrap()).contains("data.csv"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Review of item 1087, should-fix 3: a linked worktree of his
    /// repository sitting in its folder shares the repository's refs; its
    /// snapshot under the same name replaced the folder's own.
    #[test]
    fn a_worktree_nested_in_the_repository_does_not_replace_its_snapshots() {
        let d = repo("worktree");
        sh(&d, &["worktree", "add", "-q", "wt"]);
        snapshot_turn(&d, "c", 3, Edge::Start).unwrap();
        std::fs::write(d.join("kept.txt"), "v2\n").unwrap();
        snapshot_turn(&d, "c", 3, Edge::End).unwrap();
        let p = plan(&d, "c", 3);
        let got: Vec<_> = p.files.iter().map(|c| (c.path.as_str(), c.how)).collect();
        assert_eq!(got, [("kept.txt", "modified")], "{p:?}");
        assert!(p.nested.is_empty(), "{p:?}");
        // The worktree's own work tree was never snapshotted as the
        // repository's: the start ref holds the folder's files.
        let tree = out(
            &d,
            &["ls-tree", "--name-only", &ref_name("c", 3, Edge::Start)],
        );
        assert!(tree.lines().any(|l| l == "kept.txt"), "{tree}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
