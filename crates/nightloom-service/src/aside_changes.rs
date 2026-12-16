//! What an aside changed on disk (nightshift item 775, 2026-11-16).
//!
//! An aside is a fork of the chat's session, and under the chat's
//! permissions it may edit files. The main chat never sees the fork, so
//! its picture of those files goes stale: his ask was "is there any way
//! to like send thsoe updates to the main agent in the next message?".
//! This module is the part that knows what changed; the window carries it
//! to the main chat as a short note at the end of his next message.
//!
//! Two sources, merged by path:
//!
//! - **The aside's own edit calls** (`Edit`, `MultiEdit`, `Write`,
//!   `NotebookEdit`) that succeeded — their paths and, for an edit, the
//!   lines it took out and put in ([`Collector`]).
//! - **A before/after look at the workspace** for what a shell command
//!   (`Bash`) did, which no input names ([`Snapshot`]): in a git work tree
//!   the files `git status` lists, each with its size and mtime, and their
//!   `git diff --numstat` against HEAD; elsewhere a capped walk of sizes
//!   and mtimes. The "after" look is taken only when the aside ran a shell
//!   command. The aside holds the chat's agent while it runs (it waits for
//!   the chat's turn, `ask_aside`), so nothing of the chat's own runs in
//!   between and what moved is the aside's — or something outside
//!   Nightloom, which is why such a file is "seen changed", not "changed".
//!
//! **Item 1291 (2026-12-15):** "between" was the whole aside — a 2h43m
//! exchange credited a file his other chat wrote in that folder meanwhile
//! ("Changed bluedot-hackathon-budget.xlsx"). A file the look sees moved
//! is now the aside's only when its mtime falls inside one of the aside's
//! own `Bash` calls (call to result, ±[`SLACK`]); a call that ran past
//! [`LONG_CALL`] (or in the background) is credited only with files its
//! command names; a deleted file (no mtime) only when a command names it.
//! Nothing a shell did outside the aside's own calls reaches the note.
use crate::turn::TurnEvent;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Slack around a shell call's window, for clock and mtime rounding (ns).
pub const SLACK: u128 = 2_000_000_000;
/// A shell call longer than this (ns) is credited only with files it names.
pub const LONG_CALL: u128 = 10 * 60 * 1_000_000_000;

pub fn now_ns() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
}

/// One of the aside's own shell calls: when it ran and what it said.
#[derive(Debug, Clone)]
struct ShellRun {
    start: u128,
    /// `None` while it runs (or when it never came back).
    end: Option<u128>,
    command: String,
    background: bool,
}

impl ShellRun {
    /// Whether the command's text names the file (its name, or a folder
    /// it sits in, as seen from the workspace).
    fn names(&self, workspace: &Path, abs: &Path) -> bool {
        let cmd = &self.command;
        if abs
            .file_name()
            .is_some_and(|n| cmd.contains(n.to_string_lossy().as_ref()))
        {
            return true;
        }
        let rel = abs.strip_prefix(workspace).unwrap_or(abs);
        rel.ancestors()
            .filter(|a| !a.as_os_str().is_empty() && *a != rel)
            .any(|a| cmd.contains(a.to_string_lossy().as_ref()))
    }

    /// Item 1292b: whether this call wrote the global file `abs` (last
    /// changed at `mtime`): inside the call's window, and named by its
    /// command — a global file is anyone's, so time alone credits nothing.
    /// Named means its path from `~/.claude` (`projects/<folder>/memory/x.md`,
    /// `practices/x.md`, `.claude/CLAUDE.md`), never its base name alone: a
    /// same-named file in another project's memory is not this call's
    /// (1292b review must-fix).
    fn wrote_named(&self, home: &Path, abs: &Path, mtime: u128, finish: u128) -> bool {
        let end = if self.background {
            finish
        } else {
            self.end.unwrap_or(finish)
        };
        let inside = mtime + SLACK >= self.start && mtime <= end + SLACK;
        let Ok(rel) = abs.strip_prefix(home.join(".claude")) else {
            return false;
        };
        let rel = rel.to_string_lossy();
        let needle = if rel == "CLAUDE.md" {
            ".claude/CLAUDE.md".to_string()
        } else {
            rel.into_owned()
        };
        inside && !needle.is_empty() && self.command.contains(&needle)
    }

    /// Whether this call plausibly wrote `abs`, last changed at `mtime`.
    /// `busy`: other chats' turns in the same workspace (start, end ns) —
    /// a call that overlapped one is credited only with files it names
    /// (item 1292 review: B's file written during A's call is not A's).
    fn wrote(
        &self,
        workspace: &Path,
        abs: &Path,
        mtime: Option<u128>,
        finish: u128,
        busy: &[(u128, u128)],
    ) -> bool {
        let Some(m) = mtime else {
            return self.names(workspace, abs);
        };
        // A background call's writes land after it returns: up to the end.
        let end = if self.background {
            finish
        } else {
            self.end.unwrap_or(finish)
        };
        let inside = m + SLACK >= self.start && m <= end + SLACK;
        let shared = busy
            .iter()
            .any(|&(s, e)| s <= end + SLACK && e + SLACK >= self.start);
        let long = self.background || end.saturating_sub(self.start) > LONG_CALL || shared;
        inside && (!long || self.names(workspace, abs))
    }
}

/// How a file came to be listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// An `Edit` / `MultiEdit` / `NotebookEdit` call.
    Edited,
    /// A `Write` call: the whole file written.
    Written,
    /// Seen changed (or new) after a shell command.
    Shell,
    /// Seen gone after a shell command.
    Deleted,
}

/// One changed file, as the window lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    /// Relative to the workspace when inside it, else absolute.
    pub path: String,
    /// Lines put in and taken out, when known.
    pub added: Option<u64>,
    pub removed: Option<u64>,
    pub how: How,
    /// Item 1292b: a global file outside any project (`~/.claude/CLAUDE.md`,
    /// the practices — [`HomeScope::Global`]): every chat hears it.
    #[serde(skip_serializing_if = "is_false")]
    pub global: bool,
    /// Item 1292b: a project's Claude Code memory file — the folder name
    /// under `~/.claude/projects/` it sits in ([`HomeScope::Memory`]); the
    /// window shares it only with that project's chats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Item 1292: the file tools of every engine — Claude Code's, the API
/// engine's (`write_file`, `edit_file`), and Codex's / Gemini's file change
/// row (`apply_patch`, `codex::translate`, `gemini::translate`).
const EDIT_TOOLS: [&str; 7] = [
    "Edit",
    "MultiEdit",
    "Write",
    "NotebookEdit",
    "write_file",
    "edit_file",
    "apply_patch",
];
/// The shell tools: Claude Code's `Bash`, the API engine's `bash`, and the
/// command row Codex and Gemini draw (`shell`).
const SHELL_TOOLS: [&str; 3] = ["Bash", "bash", "shell"];

/// Lines in a piece of text, as a diff counts them.
fn lines(s: &str) -> u64 {
    if s.is_empty() {
        0
    } else {
        s.lines().count() as u64
    }
}

/// The aside's edit calls, collected from its stream.
#[derive(Debug, Default)]
pub struct Collector {
    calls: HashMap<String, (String, serde_json::Value)>,
    edits: BTreeMap<String, (u64, u64, How)>,
    shell: bool,
    /// Item 1291: the aside's own shell calls, by call id.
    runs: Vec<(String, ShellRun)>,
}

impl Collector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the aside ran a shell command (the "after" look is wanted).
    pub fn ran_shell(&self) -> bool {
        self.shell
    }

    /// One event of the aside's stream.
    pub fn on_event(&mut self, e: &TurnEvent) {
        self.on_event_at(e, now_ns());
    }

    /// One event, at `now` (ns since the epoch).
    pub fn on_event_at(&mut self, e: &TurnEvent, now: u128) {
        match e {
            TurnEvent::ToolCall { id, name, input } => {
                if SHELL_TOOLS.contains(&name.as_str()) {
                    self.shell = true;
                    let s = |k: &str| input.get(k);
                    self.runs.push((
                        id.clone(),
                        ShellRun {
                            start: now,
                            end: None,
                            command: s("command")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            background: s("run_in_background")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false),
                        },
                    ));
                }
                if EDIT_TOOLS.contains(&name.as_str()) {
                    self.calls.insert(id.clone(), (name.clone(), input.clone()));
                }
            }
            TurnEvent::ToolResult {
                tool_use_id,
                is_error,
                ..
            } => {
                // A failed shell command may still have written: its
                // window closes either way.
                if let Some((_, r)) = self.runs.iter_mut().find(|(i, _)| i == tool_use_id) {
                    r.end.get_or_insert(now);
                }
                let Some((name, input)) = self.calls.remove(tool_use_id) else {
                    return;
                };
                if !*is_error {
                    self.record(&name, &input);
                }
            }
            _ => {}
        }
    }

    fn record(&mut self, name: &str, input: &serde_json::Value) {
        let s = |k: &str| input.get(k).and_then(|v| v.as_str()).unwrap_or("");
        match name {
            "Edit" => self.add(
                s("file_path"),
                lines(s("new_string")),
                lines(s("old_string")),
                How::Edited,
            ),
            "MultiEdit" => {
                let mut a = 0;
                let mut r = 0;
                for e in input
                    .get("edits")
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                {
                    let t = |k: &str| e.get(k).and_then(|v| v.as_str()).unwrap_or("");
                    a += lines(t("new_string"));
                    r += lines(t("old_string"));
                }
                self.add(s("file_path"), a, r, How::Edited)
            }
            "Write" => self.add(s("file_path"), lines(s("content")), 0, How::Written),
            "NotebookEdit" => self.add(s("notebook_path"), lines(s("new_source")), 0, How::Edited),
            "write_file" => self.add(s("path"), lines(s("content")), 0, How::Written),
            "edit_file" => self.add(
                s("path"),
                lines(s("new_string")),
                lines(s("old_string")),
                How::Edited,
            ),
            "apply_patch" => self.record_patch(input),
            _ => {}
        }
    }

    /// Codex's `{changes: [{path, kind, diff}]}`, or Gemini's `paths` (with
    /// a `file_path` / `path` of its raw input when it names no list).
    fn record_patch(&mut self, input: &serde_json::Value) {
        let changes = input.get("changes").and_then(|v| v.as_array());
        if let Some(list) = changes.filter(|l| !l.is_empty()) {
            for c in list {
                let t = |k: &str| c.get(k).and_then(|v| v.as_str()).unwrap_or("");
                let (mut a, mut r) = (0, 0);
                for l in t("diff").lines() {
                    if l.starts_with('+') && !l.starts_with("+++") {
                        a += 1;
                    } else if l.starts_with('-') && !l.starts_with("---") {
                        r += 1;
                    }
                }
                let how = match t("kind") {
                    "add" => How::Written,
                    "delete" => How::Deleted,
                    _ => How::Edited,
                };
                self.add(t("path"), a, r, how);
            }
            return;
        }
        let mut paths: Vec<String> = input
            .get("paths")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        if paths.is_empty() {
            for k in ["file_path", "path", "absolute_path"] {
                if let Some(p) = input.get(k).and_then(|v| v.as_str()) {
                    paths.push(p.to_string());
                    break;
                }
            }
        }
        for p in paths {
            self.add(&p, 0, 0, How::Edited);
        }
    }

    fn add(&mut self, path: &str, added: u64, removed: u64, how: How) {
        if path.is_empty() {
            return;
        }
        let entry = self.edits.entry(path.to_string()).or_insert((0, 0, how));
        entry.0 += added;
        entry.1 += removed;
        // A file written whole (or deleted) at any point reads as that.
        if matches!(how, How::Written | How::Deleted) {
            entry.2 = how;
        }
    }

    /// Everything that changed: the edit calls, then what the shell moved
    /// (`before` and `after` both present) that no call names.
    pub fn finish(self, workspace: &Path, shell: Option<(&Snapshot, &Snapshot)>) -> Vec<Change> {
        self.finish_at(workspace, shell, now_ns())
    }

    /// [`Collector::finish`] at `now` (ns): a shell call still open ends there.
    pub fn finish_at(
        self,
        workspace: &Path,
        shell: Option<(&Snapshot, &Snapshot)>,
        now: u128,
    ) -> Vec<Change> {
        self.finish_beside(workspace, shell, now, &[])
    }

    /// [`Collector::finish_at`], with `busy` the spans (start, end ns) of
    /// other chats' turns in the same workspace ([`TurnSpans`]): a shell
    /// call that overlapped one is credited only with files its command
    /// names, as a long call is (item 1291's rule, for chat turns).
    pub fn finish_beside(
        self,
        workspace: &Path,
        shell: Option<(&Snapshot, &Snapshot)>,
        now: u128,
        busy: &[(u128, u128)],
    ) -> Vec<Change> {
        self.finish_with(workspace, shell, now, busy, &Globals::home())
    }

    /// [`Collector::finish_beside`], with the global files (item 1292b):
    /// an edit call's path under them is marked [`Change::global`], and a
    /// file of `globals`' look (taken after the turn) that one of its shell
    /// calls wrote is listed — only when the command names the file, since
    /// every chat in every folder may write there.
    pub fn finish_with(
        self,
        workspace: &Path,
        shell: Option<(&Snapshot, &Snapshot)>,
        now: u128,
        busy: &[(u128, u128)],
        globals: &Globals,
    ) -> Vec<Change> {
        let home = globals.home.as_deref();
        let scope = |abs: &Path| home.and_then(|h| home_scope(h, abs));
        let is_global = |abs: &Path| scope(abs) == Some(HomeScope::Global);
        let memory = |abs: &Path| match scope(abs) {
            Some(HomeScope::Memory(f)) => Some(f),
            _ => None,
        };
        let show = |abs: &Path| match home {
            Some(h) if scope(abs).is_some() => tilde(h, abs),
            _ => shown(workspace, abs),
        };
        let mut out: Vec<Change> = Vec::new();
        let mut seen: Vec<PathBuf> = Vec::new();
        for (path, (added, removed, how)) in self.edits {
            let abs = absolute(workspace, &path);
            seen.push(abs.clone());
            out.push(Change {
                path: show(&abs),
                global: is_global(&abs),
                memory: memory(&abs),
                added: (how != How::Deleted).then_some(added),
                removed: if matches!(how, How::Written | How::Deleted) {
                    None
                } else {
                    Some(removed)
                },
                how,
            });
        }
        if let Some((before, after)) = shell {
            for c in before.diff(after) {
                let abs = absolute(workspace, &c.path);
                if seen.contains(&abs) {
                    continue;
                }
                // Item 1291: only what one of its own shell calls wrote.
                let mtime = match c.how {
                    How::Deleted => None,
                    _ => stat(&abs).map(|(_, m)| m),
                };
                if !self
                    .runs
                    .iter()
                    .any(|(_, r)| r.wrote(workspace, &abs, mtime, now, busy))
                {
                    continue;
                }
                seen.push(abs.clone());
                out.push(Change {
                    path: show(&abs),
                    global: is_global(&abs),
                    memory: memory(&abs),
                    ..c
                });
            }
        }
        if let (Some(look), Some(h)) = (&globals.seen, home) {
            for (abs, l) in &look.files {
                if seen.contains(abs) {
                    continue;
                }
                if !self
                    .runs
                    .iter()
                    .any(|(_, r)| r.wrote_named(h, abs, l.mtime, now))
                {
                    continue;
                }
                out.push(Change {
                    path: show(abs),
                    added: None,
                    removed: None,
                    how: How::Shell,
                    global: is_global(abs),
                    memory: memory(abs),
                });
            }
        }
        out
    }
}

/// Item 1292b: what a file under `~/.claude` is to the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HomeScope {
    /// Every chat's, in every project (blocker 2717, his words: "if it's
    /// about like global memory surely it sh be all proejcts right?"):
    /// `~/.claude/CLAUDE.md` and the practices (`~/.claude/practices/**`,
    /// its logs and git folder aside).
    Global,
    /// One project's Claude Code memory (`~/.claude/projects/<folder>/
    /// memory/**`; the folder is the project's path, each non-alphanumeric
    /// character a `-`): only that project's chats hear it, so a private
    /// project's memory stays out of unrelated chats.
    Memory(String),
}

/// [`HomeScope`] of `abs` under `home`, `None` for any other file.
pub fn home_scope(home: &Path, abs: &Path) -> Option<HomeScope> {
    let rel = abs.strip_prefix(home.join(".claude")).ok()?;
    let parts: Vec<&str> = rel
        .components()
        .map(|c| c.as_os_str().to_str().unwrap_or(""))
        .collect();
    match parts.as_slice() {
        ["CLAUDE.md"] => Some(HomeScope::Global),
        ["practices", first, ..] if !matches!(*first, "logs" | ".git") => Some(HomeScope::Global),
        ["projects", folder, "memory", _, ..] => Some(HomeScope::Memory((*folder).to_string())),
        _ => None,
    }
}

/// Whether `abs` is a global file under `home` ([`HomeScope::Global`]).
pub fn global_in(home: &Path, abs: &Path) -> bool {
    home_scope(home, abs) == Some(HomeScope::Global)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// A global file as every chat reads it: `~/.claude/…`.
fn tilde(home: &Path, abs: &Path) -> String {
    abs.strip_prefix(home)
        .map(|r| format!("~/{}", r.display()))
        .unwrap_or_else(|_| abs.display().to_string())
}

/// Item 1292b: the home the global files sit under, and (when the turn ran
/// a shell command) a look at them after it.
#[derive(Debug, Default)]
pub struct Globals {
    pub home: Option<PathBuf>,
    pub seen: Option<Snapshot>,
}

impl Globals {
    /// The real home, no look (no shell command ran).
    pub fn home() -> Self {
        Self {
            home: home_dir(),
            seen: None,
        }
    }

    /// The real home and, when `ran_shell`, a look at its global files
    /// (taken after the turn; blocking — call off the async runtime).
    pub fn after(ran_shell: bool) -> Self {
        let home = home_dir();
        let seen = if ran_shell {
            home.as_deref().and_then(Snapshot::take_global)
        } else {
            None
        };
        Self { home, seen }
    }
}

/// Item 1292 review: the chat turns running (or lately ended), by
/// workspace — so a turn's shell look can tell when another chat's turn
/// was writing in the same folder meanwhile.
#[derive(Debug, Default)]
pub struct TurnSpans {
    next: u64,
    spans: Vec<(u64, PathBuf, u128, Option<u128>)>,
}

/// An ended span is kept this long (ns) for turns that overlapped it.
const SPAN_KEEP: u128 = 24 * 3600 * 1_000_000_000;

impl TurnSpans {
    pub const fn new() -> Self {
        Self {
            next: 0,
            spans: Vec::new(),
        }
    }

    /// A turn in `workspace` begins at `now`; its id for [`TurnSpans::end`].
    pub fn begin(&mut self, workspace: &Path, now: u128) -> u64 {
        self.next += 1;
        self.spans
            .retain(|s| s.3.is_none_or(|e| now.saturating_sub(e) <= SPAN_KEEP));
        self.spans
            .push((self.next, workspace.to_path_buf(), now, None));
        self.next
    }

    /// Turn `id` ends at `now`: the other turns in its workspace that
    /// overlapped it, as (start, end) — one still running ends at `now`.
    pub fn end(&mut self, id: u64, now: u128) -> Vec<(u128, u128)> {
        let Some(mine) = self.spans.iter_mut().find(|s| s.0 == id) else {
            return Vec::new();
        };
        mine.3 = Some(now);
        let (ws, start) = (mine.1.clone(), mine.2);
        self.spans
            .iter()
            .filter(|s| s.0 != id && s.1 == ws)
            .map(|s| (s.2, s.3.unwrap_or(now)))
            .filter(|&(s, e)| s <= now && e >= start)
            .collect()
    }
}

fn absolute(workspace: &Path, p: &str) -> PathBuf {
    let p = Path::new(p);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        workspace.join(p)
    }
}

fn shown(workspace: &Path, abs: &Path) -> String {
    abs.strip_prefix(workspace)
        .map(|r| r.display().to_string())
        .unwrap_or_else(|_| abs.display().to_string())
}

/// One file's look: size, mtime (ns) and, in git, its numstat against HEAD.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Look {
    size: u64,
    mtime: u128,
    numstat: Option<(u64, u64)>,
    untracked: bool,
}

/// The workspace at one moment: the files worth comparing, by absolute path.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    files: BTreeMap<PathBuf, Look>,
    /// In git, only the dirty files are listed: a file listed before and
    /// not after was committed or reverted, and its mtime tells which.
    git: bool,
}

/// The cap on a walk outside git: past it there is no shell tracking.
const WALK_MAX: usize = 20_000;
const WALK_TIME: Duration = Duration::from_secs(2);
const SKIP_DIRS: [&str; 5] = ["node_modules", "target", "dist", "build", "__pycache__"];

fn stat(p: &Path) -> Option<(u64, u128)> {
    let m = std::fs::metadata(p).ok()?;
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    Some((m.len(), mtime))
}

fn git(ws: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(ws)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

impl Snapshot {
    /// A look at `ws`, or `None` when it cannot be taken (a walk past its cap).
    pub fn take(ws: &Path) -> Option<Snapshot> {
        if let Some(top) = git(ws, &["rev-parse", "--show-toplevel"]) {
            let top = PathBuf::from(String::from_utf8_lossy(&top).trim().to_string());
            return Some(Self::take_git(ws, &top));
        }
        Self::take_walk(ws)
    }

    fn take_git(ws: &Path, top: &Path) -> Snapshot {
        // Git names paths from its top, which it gives canonical (on macOS
        // `/private/var/…` for a `/var/…` workspace): a path under the
        // workspace is put back in the workspace's own spelling, so the
        // edit calls' paths and these match.
        let ws_c = ws.canonicalize().unwrap_or_else(|_| ws.to_path_buf());
        let top_c = top.canonicalize().unwrap_or_else(|_| top.to_path_buf());
        let at = |rel: &str| -> PathBuf {
            let abs = top_c.join(rel);
            match abs.strip_prefix(&ws_c) {
                Ok(r) => ws.join(r),
                Err(_) => abs,
            }
        };
        let mut files = BTreeMap::new();
        let status = git(
            ws,
            &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
        )
        .unwrap_or_default();
        let mut parts = status.split(|b| *b == 0).filter(|p| !p.is_empty());
        while let Some(rec) = parts.next() {
            if rec.len() < 4 {
                continue;
            }
            let code = &rec[..2];
            let rel = String::from_utf8_lossy(&rec[3..]).to_string();
            // A rename's record is followed by its old path.
            if code[0] == b'R' || code[0] == b'C' {
                parts.next();
            }
            let abs = at(&rel);
            let (size, mtime) = stat(&abs).unwrap_or((0, 0));
            files.insert(
                abs,
                Look {
                    size,
                    mtime,
                    numstat: None,
                    untracked: code == b"??",
                },
            );
        }
        let numstat = git(ws, &["diff", "--numstat", "-z", "HEAD"]).unwrap_or_default();
        for rec in numstat.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            let s = String::from_utf8_lossy(rec);
            let mut f = s.splitn(3, '\t');
            let (Some(a), Some(r), Some(rel)) = (f.next(), f.next(), f.next()) else {
                continue;
            };
            if let (Ok(a), Ok(r)) = (a.parse::<u64>(), r.parse::<u64>())
                && let Some(look) = files.get_mut(&at(rel))
            {
                look.numstat = Some((a, r));
            }
        }
        Snapshot { files, git: true }
    }

    /// Item 1292b: the global files under `home` ([`global_in`]) — sizes
    /// and mtimes, capped as a walk is; `None` past the cap.
    pub fn take_global(home: &Path) -> Option<Snapshot> {
        let started = Instant::now();
        let root = home.join(".claude");
        let mut files = BTreeMap::new();
        let md = root.join("CLAUDE.md");
        if let Some((size, mtime)) = stat(&md) {
            files.insert(
                md,
                Look {
                    size,
                    mtime,
                    numstat: None,
                    untracked: false,
                },
            );
        }
        let mut dirs = vec![root.join("practices")];
        if let Ok(rd) = std::fs::read_dir(root.join("projects")) {
            dirs.extend(rd.flatten().map(|e| e.path().join("memory")));
        }
        for d in dirs {
            if !walk_into(&mut files, d, started) {
                return None;
            }
        }
        files.retain(|p, _| home_scope(home, p).is_some());
        Some(Snapshot { files, git: false })
    }

    fn take_walk(ws: &Path) -> Option<Snapshot> {
        let mut files = BTreeMap::new();
        walk_into(&mut files, ws.to_path_buf(), Instant::now())
            .then_some(Snapshot { files, git: false })
    }

    /// What moved between `self` (before) and `after`, paths absolute.
    pub fn diff(&self, after: &Snapshot) -> Vec<Change> {
        let mut out = Vec::new();
        for (p, now) in &after.files {
            let was = self.files.get(p);
            if was.is_some_and(|w| w.size == now.size && w.mtime == now.mtime) {
                continue;
            }
            let (added, removed) = match (was, now.numstat) {
                // Clean before (or not listed): its diff against HEAD is the aside's.
                (None, Some((a, r))) => (Some(a), Some(r)),
                // New since the look before: all its lines are put in.
                (None, None) if now.untracked || !self.git => {
                    let n = std::fs::read_to_string(p).ok().map(|t| lines(&t));
                    (n, n.map(|_| 0))
                }
                _ => (None, None),
            };
            out.push(Change {
                path: p.display().to_string(),
                added,
                removed,
                how: How::Shell,
                global: false,
                memory: None,
            });
        }
        for (p, w) in &self.files {
            if after.files.contains_key(p) {
                continue;
            }
            match stat(p) {
                None => out.push(Change {
                    path: p.display().to_string(),
                    added: None,
                    removed: None,
                    how: How::Deleted,
                    global: false,
                    memory: None,
                }),
                // In git: no longer dirty — reverted (mtime moved) or committed.
                Some((size, mtime)) if self.git && (size != w.size || mtime != w.mtime) => out
                    .push(Change {
                        path: p.display().to_string(),
                        added: None,
                        removed: None,
                        how: How::Shell,
                        global: false,
                        memory: None,
                    }),
                Some(_) => {}
            }
        }
        out
    }
}

/// Walk `top` into `files` (hidden and [`SKIP_DIRS`] folders aside); false
/// past [`WALK_MAX`] / [`WALK_TIME`], counted from `started`.
fn walk_into(files: &mut BTreeMap<PathBuf, Look>, top: PathBuf, started: Instant) -> bool {
    let mut stack = vec![top];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            if files.len() >= WALK_MAX || started.elapsed() > WALK_TIME {
                return false;
            }
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if !SKIP_DIRS.contains(&name.as_ref()) {
                    stack.push(e.path());
                }
            } else if ft.is_file()
                && let Some((size, mtime)) = stat(&e.path())
            {
                files.insert(
                    e.path(),
                    Look {
                        size,
                        mtime,
                        numstat: None,
                        untracked: false,
                    },
                );
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nl-aside-changes-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn call(c: &mut Collector, id: &str, name: &str, input: serde_json::Value, ok: bool) {
        c.on_event(&TurnEvent::ToolCall {
            id: id.into(),
            name: name.into(),
            input,
        });
        c.on_event(&TurnEvent::ToolResult {
            tool_use_id: id.into(),
            name: name.into(),
            content: String::new(),
            is_error: !ok,
        });
    }

    /// A shell call opened now; `close` ends it.
    fn bash_open(c: &mut Collector, id: &str, input: serde_json::Value) {
        c.on_event(&TurnEvent::ToolCall {
            id: id.into(),
            name: "Bash".into(),
            input,
        });
    }

    fn bash_close(c: &mut Collector, id: &str) {
        c.on_event(&TurnEvent::ToolResult {
            tool_use_id: id.into(),
            name: "Bash".into(),
            content: String::new(),
            is_error: false,
        });
    }

    #[test]
    fn edit_calls_are_listed_with_their_lines_and_a_failed_one_is_not() {
        let ws = Path::new("/w");
        let mut c = Collector::new();
        call(
            &mut c,
            "1",
            "Edit",
            json!({"file_path": "/w/src/a.ts", "old_string": "x\ny", "new_string": "x\ny\nz"}),
            true,
        );
        call(
            &mut c,
            "2",
            "Edit",
            json!({"file_path": "/w/src/a.ts", "old_string": "q", "new_string": ""}),
            true,
        );
        call(
            &mut c,
            "3",
            "Write",
            json!({"file_path": "/w/new.md", "content": "a\nb\n"}),
            true,
        );
        call(
            &mut c,
            "4",
            "Edit",
            json!({"file_path": "/w/failed.rs", "old_string": "a", "new_string": "b"}),
            false,
        );
        call(
            &mut c,
            "5",
            "Read",
            json!({"file_path": "/w/read.rs"}),
            true,
        );
        assert!(!c.ran_shell());
        let out = c.finish(ws, None);
        assert_eq!(
            out,
            vec![
                Change {
                    path: "new.md".into(),
                    added: Some(2),
                    removed: None,
                    how: How::Written,
                    global: false,
                    memory: None,
                },
                Change {
                    path: "src/a.ts".into(),
                    added: Some(3),
                    removed: Some(3),
                    how: How::Edited,
                    global: false,
                    memory: None,
                },
            ]
        );
    }

    #[test]
    fn a_path_outside_the_workspace_stays_absolute_and_multiedit_sums() {
        let mut c = Collector::new();
        call(
            &mut c,
            "1",
            "MultiEdit",
            json!({"file_path": "/elsewhere/n.txt", "edits": [
                {"old_string": "a", "new_string": "b\nc"},
                {"old_string": "d\ne", "new_string": "f"}
            ]}),
            true,
        );
        let out = c.finish(Path::new("/w"), None);
        assert_eq!(out[0].path, "/elsewhere/n.txt");
        assert_eq!((out[0].added, out[0].removed), (Some(3), Some(3)));
    }

    #[test]
    fn a_shell_change_outside_git_is_seen_by_the_walk() {
        let ws = scratch("walk");
        std::fs::write(ws.join("kept.txt"), "same").unwrap();
        std::fs::write(ws.join("gone.txt"), "x").unwrap();
        std::fs::write(ws.join("moved.txt"), "one").unwrap();
        std::fs::create_dir_all(ws.join("node_modules")).unwrap();
        let before = Snapshot::take(&ws).expect("a small folder is walked");
        assert!(!before.git);
        let mut c = Collector::new();
        bash_open(&mut c, "1", json!({"command": "rm gone.txt; ./update"}));
        std::fs::remove_file(ws.join("gone.txt")).unwrap();
        std::fs::write(ws.join("moved.txt"), "one\ntwo\nthree").unwrap();
        std::fs::write(ws.join("made.txt"), "a\nb").unwrap();
        std::fs::write(ws.join("node_modules/skip.js"), "x").unwrap();
        bash_close(&mut c, "1");
        let after = Snapshot::take(&ws).unwrap();
        assert!(c.ran_shell());
        let mut out = c.finish(&ws, Some((&before, &after)));
        out.sort_by(|a, b| a.path.cmp(&b.path));
        let got: Vec<(&str, How, Option<u64>)> = out
            .iter()
            .map(|c| (c.path.as_str(), c.how, c.added))
            .collect();
        assert_eq!(
            got,
            vec![
                ("gone.txt", How::Deleted, None),
                ("made.txt", How::Shell, Some(2)),
                ("moved.txt", How::Shell, None),
            ]
        );
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn a_shell_change_in_git_carries_its_numstat_and_an_edit_wins_its_path() {
        let ws = scratch("git");
        let g = |args: &[&str]| {
            let ok = Command::new("git")
                .arg("-C")
                .arg(&ws)
                .args(args)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        g(&["init", "-q"]);
        g(&["config", "user.email", "t@t"]);
        g(&["config", "user.name", "t"]);
        std::fs::write(ws.join("a.txt"), "1\n2\n3\n").unwrap();
        std::fs::write(ws.join("b.txt"), "x\n").unwrap();
        std::fs::write(ws.join("dirty.txt"), "d\n").unwrap();
        g(&["add", "."]);
        g(&["commit", "-qm", "init"]);
        std::fs::write(ws.join("dirty.txt"), "d\ne\n").unwrap();
        let before = Snapshot::take(&ws).unwrap();
        assert!(before.git);
        let mut c = Collector::new();
        bash_open(&mut c, "1", json!({"command": "…"}));
        // The shell: a.txt +1 −1, b.txt edited by a call too, a new file.
        std::fs::write(ws.join("a.txt"), "1\n2\nthree\n").unwrap();
        std::fs::write(ws.join("b.txt"), "y\n").unwrap();
        std::fs::write(ws.join("new.txt"), "n1\nn2\n").unwrap();
        bash_close(&mut c, "1");
        let after = Snapshot::take(&ws).unwrap();
        let b = ws.join("b.txt").display().to_string();
        call(
            &mut c,
            "2",
            "Edit",
            json!({"file_path": b, "old_string": "x", "new_string": "y"}),
            true,
        );
        let mut out = c.finish(&ws, Some((&before, &after)));
        out.sort_by(|a, b| a.path.cmp(&b.path));
        let got: Vec<(&str, How, Option<u64>, Option<u64>)> = out
            .iter()
            .map(|c| (c.path.as_str(), c.how, c.added, c.removed))
            .collect();
        assert_eq!(
            got,
            vec![
                ("a.txt", How::Shell, Some(1), Some(1)),
                ("b.txt", How::Edited, Some(1), Some(1)),
                ("new.txt", How::Shell, Some(2), Some(0)),
            ]
        );
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// Item 1291: a file another chat wrote while the aside ran — but not
    /// inside any of the aside's own shell calls — is never the aside's.
    #[test]
    fn a_file_changed_outside_the_asides_own_shell_calls_is_not_credited() {
        let ws = scratch("other-chat");
        std::fs::write(ws.join("budget.xlsx"), "v1").unwrap();
        std::fs::write(ws.join("mine.txt"), "a").unwrap();
        let before = Snapshot::take(&ws).unwrap();
        let mut c = Collector::new();
        // His other chat writes in the same folder before the aside's call…
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(ws.join("budget.xlsx"), "v2, longer").unwrap();
        let other_at = stat(&ws.join("budget.xlsx")).unwrap().1;
        // …the aside's own call runs well after (past the slack)…
        let t0 = other_at + SLACK + 1_000_000_000;
        c.on_event_at(
            &TurnEvent::ToolCall {
                id: "1".into(),
                name: "Bash".into(),
                input: json!({"command": "./tool"}),
            },
            t0,
        );
        c.on_event_at(
            &TurnEvent::ToolResult {
                tool_use_id: "1".into(),
                name: "Bash".into(),
                content: String::new(),
                is_error: false,
            },
            t0 + 5_000_000_000,
        );
        let after = Snapshot::take(&ws).unwrap();
        let out = c.finish_at(&ws, Some((&before, &after)), t0 + 6_000_000_000);
        assert!(
            out.iter().all(|x| x.path != "budget.xlsx"),
            "another chat's file was credited: {out:?}"
        );
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// Item 1292 review: another chat's turn writing in the same folder
    /// during this turn's own shell call — the call is credited only with
    /// files its command names; without the other turn, both are its.
    #[test]
    fn a_call_beside_another_chats_turn_credits_only_files_it_names() {
        let ws = scratch("beside");
        std::fs::write(ws.join("named.txt"), "a").unwrap();
        std::fs::write(ws.join("budget.xlsx"), "v1").unwrap();
        let before = Snapshot::take(&ws).unwrap();
        std::fs::write(ws.join("named.txt"), "ab").unwrap();
        std::fs::write(ws.join("budget.xlsx"), "v2, longer").unwrap();
        let after = Snapshot::take(&ws).unwrap();
        let at = stat(&ws.join("budget.xlsx")).unwrap().1;
        let run = || {
            let mut c = Collector::new();
            c.on_event_at(
                &TurnEvent::ToolCall {
                    id: "1".into(),
                    name: "Bash".into(),
                    input: json!({"command": "sed -i '' x named.txt"}),
                },
                at - 1_000_000_000,
            );
            c.on_event_at(
                &TurnEvent::ToolResult {
                    tool_use_id: "1".into(),
                    name: "Bash".into(),
                    content: String::new(),
                    is_error: false,
                },
                at + 1_000_000_000,
            );
            c
        };
        let paths = |out: Vec<Change>| {
            let mut p: Vec<String> = out.into_iter().map(|c| c.path).collect();
            p.sort();
            p
        };
        let alone = run().finish_beside(&ws, Some((&before, &after)), at + 2_000_000_000, &[]);
        assert_eq!(paths(alone), vec!["budget.xlsx", "named.txt"]);
        let other = [(at - 3_000_000_000, at + 3_000_000_000)];
        let beside = run().finish_beside(&ws, Some((&before, &after)), at + 2_000_000_000, &other);
        assert_eq!(paths(beside), vec!["named.txt"]);
        // A turn that ended well before the call does not count.
        let earlier = [(at - 60_000_000_000, at - 30_000_000_000)];
        let after_it =
            run().finish_beside(&ws, Some((&before, &after)), at + 2_000_000_000, &earlier);
        assert_eq!(paths(after_it), vec!["budget.xlsx", "named.txt"]);
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// Item 1292 review: the spans a turn sees at its end — other turns in
    /// its workspace that overlapped it, a running one up to now.
    #[test]
    fn turn_spans_name_the_other_turns_beside_one() {
        let mut t = TurnSpans::new();
        let a = Path::new("/w/a");
        let b = Path::new("/w/b");
        let early = t.begin(a, 10);
        assert_eq!(t.end(early, 20), Vec::<(u128, u128)>::new());
        let mine = t.begin(a, 30);
        let running = t.begin(a, 40);
        let elsewhere = t.begin(b, 45);
        let done = t.begin(a, 50);
        assert_eq!(t.end(done, 60), vec![(30, 60), (40, 60)]);
        let _ = elsewhere;
        assert_eq!(t.end(mine, 100), vec![(40, 100), (50, 60)]);
        let _ = running;
        assert_eq!(t.end(999, 100), Vec::<(u128, u128)>::new());
    }

    /// A long call credits only files its command names; a deleted file
    /// (no mtime) only when some command names it.
    #[test]
    fn a_long_call_and_a_deletion_need_the_command_to_name_the_file() {
        let ws = scratch("long");
        std::fs::write(ws.join("named.txt"), "a").unwrap();
        std::fs::write(ws.join("stranger.txt"), "a").unwrap();
        std::fs::write(ws.join("gone.txt"), "a").unwrap();
        std::fs::write(ws.join("vanished.txt"), "a").unwrap();
        let before = Snapshot::take(&ws).unwrap();
        std::fs::write(ws.join("named.txt"), "ab").unwrap();
        std::fs::write(ws.join("stranger.txt"), "ab").unwrap();
        std::fs::remove_file(ws.join("gone.txt")).unwrap();
        std::fs::remove_file(ws.join("vanished.txt")).unwrap();
        let after = Snapshot::take(&ws).unwrap();
        let at = stat(&ws.join("named.txt")).unwrap().1;
        let mut c = Collector::new();
        let start = at - LONG_CALL;
        c.on_event_at(
            &TurnEvent::ToolCall {
                id: "1".into(),
                name: "Bash".into(),
                input: json!({"command": "make && sed -i '' x named.txt && rm gone.txt"}),
            },
            start,
        );
        c.on_event_at(
            &TurnEvent::ToolResult {
                tool_use_id: "1".into(),
                name: "Bash".into(),
                content: String::new(),
                is_error: true,
            },
            at + 1_000_000_000,
        );
        let mut out = c.finish_at(&ws, Some((&before, &after)), at + 2_000_000_000);
        out.sort_by(|a, b| a.path.cmp(&b.path));
        let got: Vec<(&str, How)> = out.iter().map(|x| (x.path.as_str(), x.how)).collect();
        assert_eq!(
            got,
            vec![("gone.txt", How::Deleted), ("named.txt", How::Shell)]
        );
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// Item 1292b (1292's leftover): a long Codex shell call, its command an
    /// argv list as the app-server may send it, is credited with the file
    /// it names — the row's input is the joined line, which `names` reads —
    /// and not with one it does not name.
    #[test]
    fn a_long_codex_argv_call_credits_the_file_it_names() {
        let ws = scratch("codex-long");
        std::fs::write(ws.join("named.txt"), "a").unwrap();
        std::fs::write(ws.join("stranger.txt"), "a").unwrap();
        let before = Snapshot::take(&ws).unwrap();
        std::fs::write(ws.join("named.txt"), "ab").unwrap();
        std::fs::write(ws.join("stranger.txt"), "ab").unwrap();
        let after = Snapshot::take(&ws).unwrap();
        let at = stat(&ws.join("named.txt")).unwrap().1;
        let item = json!({"type": "commandExecution", "id": "c1",
            "command": ["bash", "-lc", "sleep 900; echo b >> named.txt"]});
        let mut c = Collector::new();
        c.on_event_at(
            &TurnEvent::ToolCall {
                id: "c1".into(),
                name: crate::codex::translate::SHELL.into(),
                input: crate::codex::translate::tool_input(&item),
            },
            at - LONG_CALL,
        );
        c.on_event_at(
            &TurnEvent::ToolResult {
                tool_use_id: "c1".into(),
                name: crate::codex::translate::SHELL.into(),
                content: String::new(),
                is_error: false,
            },
            at + 1_000_000_000,
        );
        let out = c.finish_at(&ws, Some((&before, &after)), at + 2_000_000_000);
        let got: Vec<(&str, How)> = out.iter().map(|x| (x.path.as_str(), x.how)).collect();
        assert_eq!(got, vec![("named.txt", How::Shell)]);
        let _ = std::fs::remove_dir_all(&ws);
    }

    /// Item 1292: the API engine's, Codex's and Gemini's file calls count.
    #[test]
    fn other_engines_file_calls_are_listed() {
        let mut c = Collector::new();
        call(
            &mut c,
            "1",
            "write_file",
            json!({"path": "/w/a.md", "content": "x\ny"}),
            true,
        );
        call(
            &mut c,
            "2",
            "edit_file",
            json!({"path": "/w/b.rs", "old_string": "q", "new_string": "r\ns"}),
            true,
        );
        call(
            &mut c,
            "3",
            "apply_patch",
            json!({"changes": [
                {"path": "/w/c.ts", "kind": "update", "diff": "--- a\n+++ b\n-x\n+y\n+z"},
                {"path": "/w/gone.ts", "kind": "delete", "diff": ""}
            ]}),
            true,
        );
        call(
            &mut c,
            "4",
            "apply_patch",
            json!({"paths": ["/w/d.py"], "title": "Edit d.py"}),
            true,
        );
        call(&mut c, "5", "shell", json!({"command": "ls"}), true);
        assert!(c.ran_shell());
        let got: Vec<(String, How, Option<u64>, Option<u64>)> = c
            .finish(Path::new("/w"), None)
            .into_iter()
            .map(|x| (x.path, x.how, x.added, x.removed))
            .collect();
        assert_eq!(
            got,
            vec![
                ("a.md".into(), How::Written, Some(2), None),
                ("b.rs".into(), How::Edited, Some(2), Some(1)),
                ("c.ts".into(), How::Edited, Some(2), Some(1)),
                ("d.py".into(), How::Edited, Some(0), Some(0)),
                ("gone.ts".into(), How::Deleted, None, None),
            ]
        );
    }

    /// Item 1292b: CLAUDE.md and practices are global; a project's memory
    /// is that project's (its folder named); the practices' logs and git,
    /// a project's session logs and settings are neither.
    #[test]
    fn claude_md_and_practices_are_global_and_memory_is_its_projects() {
        let h = Path::new("/h");
        let g = |p: &str| global_in(h, Path::new(p));
        let s = |p: &str| home_scope(h, Path::new(p));
        assert!(g("/h/.claude/CLAUDE.md"));
        assert!(g("/h/.claude/practices/practices.md"));
        assert!(g("/h/.claude/practices/notes/x.md"));
        assert!(!g("/h/.claude/projects/-Users-a-b/memory/MEMORY.md"));
        assert_eq!(
            s("/h/.claude/projects/-Users-a-b/memory/MEMORY.md"),
            Some(HomeScope::Memory("-Users-a-b".into()))
        );
        assert_eq!(
            s("/h/.claude/projects/-Users-a-b/memory/sub/x.md"),
            Some(HomeScope::Memory("-Users-a-b".into()))
        );
        assert_eq!(s("/h/.claude/projects/-Users-a-b/s.jsonl"), None);
        assert!(!g("/h/.claude/practices/logs/hook.log"));
        assert!(!g("/h/.claude/practices/.git/HEAD"));
        assert!(!g("/h/.claude/projects/-Users-a-b/s.jsonl"));
        assert!(!g("/h/.claude/projects/-Users-a-b/memory"));
        assert!(!g("/h/.claude/settings.json"));
        assert!(!g("/h/code/CLAUDE.md"));
        assert!(!g("/other/.claude/CLAUDE.md"));
    }

    /// Item 1292b: an edit call to a global file is marked global, one to a
    /// project's memory names that project's folder; both named from home,
    /// whatever the workspace; the workspace's own stay local.
    #[test]
    fn an_edit_to_a_global_file_is_marked_and_named_from_home() {
        let mut c = Collector::new();
        call(
            &mut c,
            "1",
            "Write",
            json!({"file_path": "/h/.claude/projects/p/memory/m.md", "content": "x\n"}),
            true,
        );
        call(
            &mut c,
            "3",
            "Edit",
            json!({"file_path": "/h/.claude/CLAUDE.md", "old_string": "a", "new_string": "b"}),
            true,
        );
        call(
            &mut c,
            "2",
            "Edit",
            json!({"file_path": "/w/a.rs", "old_string": "a", "new_string": "b"}),
            true,
        );
        let globals = Globals {
            home: Some(PathBuf::from("/h")),
            seen: None,
        };
        let got: Vec<(String, bool, Option<String>)> = c
            .finish_with(Path::new("/w"), None, now_ns(), &[], &globals)
            .into_iter()
            .map(|x| (x.path, x.global, x.memory))
            .collect();
        assert_eq!(
            got,
            vec![
                ("~/.claude/CLAUDE.md".into(), true, None),
                (
                    "~/.claude/projects/p/memory/m.md".into(),
                    false,
                    Some("p".into())
                ),
                ("a.rs".into(), false, None),
            ]
        );
    }

    /// Item 1292b: a global file a shell call wrote is listed only when the
    /// command names it; one written beside it unnamed, and a log, are not.
    #[test]
    fn a_shell_write_to_a_global_file_needs_the_command_to_name_it() {
        let home = scratch("global-home");
        let mem = home.join(".claude/projects/p/memory");
        let other = home.join(".claude/projects/q/memory");
        let practices = home.join(".claude/practices");
        std::fs::create_dir_all(&mem).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::create_dir_all(practices.join("logs")).unwrap();
        let mut c = Collector::new();
        bash_open(
            &mut c,
            "1",
            json!({"command": "echo hi >> ~/.claude/projects/p/memory/note.md"}),
        );
        std::fs::write(mem.join("note.md"), "hi\n").unwrap();
        // Review must-fix: a same-named file in another project's memory,
        // written meanwhile, is not this call's.
        std::fs::write(other.join("note.md"), "other project\n").unwrap();
        std::fs::write(practices.join("practices.md"), "other chat\n").unwrap();
        std::fs::write(practices.join("logs/hook.log"), "log\n").unwrap();
        bash_close(&mut c, "1");
        let globals = Globals {
            home: Some(home.clone()),
            seen: Snapshot::take_global(&home),
        };
        let out = c.finish_with(&scratch("global-ws"), None, now_ns(), &[], &globals);
        assert_eq!(
            out,
            vec![Change {
                path: "~/.claude/projects/p/memory/note.md".into(),
                added: None,
                removed: None,
                how: How::Shell,
                global: false,
                memory: Some("p".into()),
            }]
        );
        // A turn that ran no shell call credits nothing it did not edit.
        let none = Collector::new().finish_with(&home, None, now_ns(), &[], &globals);
        assert!(none.is_empty());
    }
}
