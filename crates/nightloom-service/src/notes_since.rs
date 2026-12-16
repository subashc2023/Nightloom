//! What changed in the Notes tab since a chat's last turn (nightshift item
//! 1118, 2026-12-03).
//!
//! His ask: "Can a model know automatically all the changes to its notes
//! section without me having to list them out? … as long as it doesn't
//! like fuck up their cache by changign their history obv".
//!
//! **How.** At the end of each turn the chat's [`Manifest`] records every
//! watched file as it then is — size, mtime and, for a text file, a sha256
//! whose text is kept once in a shared store ([`Places::blobs`]). At his
//! next send [`note_for`] lays the disk against that record and returns a
//! short block of what moved: which files, and their changed lines. The
//! block rides **after his words on the wire only** (`agent_turn`), past
//! everything the cache holds, so the prefix is byte-identical and only the
//! new message grows.
//!
//! **Not the model's own writes.** Whatever the chat wrote during its turn
//! is already in the end-of-turn record, so it is never told back. What is
//! told is what moved between turns: his edits in the Notes editor, Finder
//! or another editor, a phone edit, a dream, another chat — "outside this
//! chat", which is how the block words it.
//!
//! **Which files** ([`Places::roots`]): the project's notes `.agents/**`
//! (its memory and threads included), the project's `AGENTS.md`, his user
//! memory (`<config>/AGENTS.md`, `CHAT.md`, `models/*.md`) and the
//! knowledge vault (`@kb/…`). Hidden entries are skipped, as the Notes
//! panel skips them.
//!
//! **Caps** keep the block short: [`DETAILED_FILES`] files with lines,
//! [`LINES_PER_FILE`] each, [`TOTAL_LINES`] in all, [`LINE_CHARS`] per
//! line; past [`NAMED_FILES`] files only a count. A file over
//! [`TEXT_LIMIT`] bytes, or not UTF-8 text, is named without lines.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The block's tags, so a reader (or a test) can find it.
pub const OPEN: &str = "<nightloom-notes-changed>";
pub const CLOSE: &str = "</nightloom-notes-changed>";
/// The record's file name in a chat's (or an aside's) own folder.
pub const MANIFEST_FILE: &str = "notes-seen.json";
/// The shared text store under the config folder.
pub const BLOBS_DIR: &str = "notes-seen";

/// Past this size a file is named, never read.
pub const TEXT_LIMIT: u64 = 256 * 1024;
/// Files whose changed lines are shown.
pub const DETAILED_FILES: usize = 10;
/// Changed lines shown per file; a bigger change shows [`BIG_HEAD`].
pub const LINES_PER_FILE: usize = 12;
/// Lines shown of a change bigger than [`LINES_PER_FILE`].
pub const BIG_HEAD: usize = 6;
/// Changed lines shown in all.
pub const TOTAL_LINES: usize = 40;
/// A shown line is cut here.
pub const LINE_CHARS: usize = 160;
/// Files named at all; past it, "and N more".
pub const NAMED_FILES: usize = 30;
/// Files walked per folder at most.
const WALK_LIMIT: usize = 3_000;
/// Folder depth walked.
const WALK_DEPTH: usize = 6;
/// The whole look, at most; past it nothing is told and nothing recorded.
pub const BUDGET: Duration = Duration::from_secs(3);

/// [`BUDGET`], or a loaded machine's in the crate's tests (item 1313: the
/// 45-file cap test lost its look to the 3 s budget when the whole suite ran
/// beside other builds; no test is about the budget itself).
fn budget() -> Duration {
    if cfg!(test) {
        Duration::from_secs(120)
    } else {
        BUDGET
    }
}
/// A stored text not referenced for this long may be swept.
const BLOB_KEEP: Duration = Duration::from_secs(30 * 24 * 3600);
/// A referenced text is re-touched when older than this.
const BLOB_TOUCH: Duration = Duration::from_secs(24 * 3600);
/// The sweep runs at most this often.
const SWEEP_EVERY: Duration = Duration::from_secs(24 * 3600);
const VERSION: u32 = 1;

/// Where the watched files are, and where the texts are kept.
#[derive(Debug, Clone)]
pub struct Places {
    /// The chat's workspace (its `.agents` and `AGENTS.md`).
    pub workspace: PathBuf,
    /// Nightloom's config folder (his user memory); `None` leaves it out.
    pub config: Option<PathBuf>,
    /// The knowledge vault; `None` leaves it out.
    pub vault: Option<PathBuf>,
    /// The shared text store; `None` keeps no texts (names and counts only).
    pub blobs: Option<PathBuf>,
}

/// One watched tree or file: its label prefix and where it is.
enum Root {
    /// A folder walked; files labelled `<prefix><relative>`.
    Tree(String, PathBuf),
    /// One file; labelled as given.
    File(String, PathBuf),
}

impl Places {
    /// The places for a chat in `workspace`, from this host's config.
    pub fn for_workspace(workspace: &Path) -> Self {
        #[cfg(not(test))]
        let config = crate::project::config_dir();
        #[cfg(test)]
        let config = crate::project::config_override();
        Self {
            workspace: workspace.to_path_buf(),
            vault: config
                .as_deref()
                .map(crate::knowledge::vault_dir_in)
                .filter(|v| v.is_dir()),
            blobs: config.as_ref().map(|c| c.join(BLOBS_DIR)),
            config,
        }
    }

    fn roots(&self) -> Vec<Root> {
        let mut out = vec![
            Root::Tree(
                format!("{}/", crate::project::AGENTS_DIR),
                self.workspace.join(crate::project::AGENTS_DIR),
            ),
            Root::File("AGENTS.md".into(), self.workspace.join("AGENTS.md")),
        ];
        if let Some(c) = &self.config {
            let shown = shown_dir(c);
            for f in ["AGENTS.md", "CHAT.md"] {
                out.push(Root::File(format!("{shown}/{f}"), c.join(f)));
            }
            out.push(Root::Tree(format!("{shown}/models/"), c.join("models")));
        }
        if let Some(v) = &self.vault {
            out.push(Root::Tree(
                format!("{}/", crate::tools::VAULT_ALIAS),
                v.clone(),
            ));
        }
        out
    }
}

/// `~/…` for a folder under his home, else the path as is.
fn shown_dir(dir: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        && let Ok(rest) = dir.strip_prefix(&home)
    {
        return format!("~/{}", rest.display());
    }
    dir.display().to_string()
}

/// One file as a turn's end left it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub size: u64,
    /// Modified, ms since the epoch.
    pub mtime: i64,
    /// The text's sha256 (hex); `None` for a file not read as text (too
    /// big, not UTF-8, or not on this Mac).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    /// Lines in the text, when read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<usize>,
}

/// What a chat had seen of the watched files at its last turn's end.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    /// The workspace it was taken of: a record of another folder is ignored.
    pub workspace: String,
    pub files: BTreeMap<String, Entry>,
}

fn mtime_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64)
}

fn hidden(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy().starts_with('.')
}

/// The text of a file, if it is one: under [`TEXT_LIMIT`], UTF-8, no NUL,
/// and on this Mac (an iCloud-evicted file is never opened).
fn read_text(path: &Path, meta: &fs::Metadata) -> Option<String> {
    if meta.len() > TEXT_LIMIT || crate::project::dataless(meta) {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn sha(text: &str) -> String {
    let d = Sha256::digest(text.as_bytes());
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// Every watched file now: label → (path, metadata). `None` past [`BUDGET`].
fn list(places: &Places, until: Instant) -> Option<BTreeMap<String, (PathBuf, fs::Metadata)>> {
    let mut out = BTreeMap::new();
    for root in places.roots() {
        match root {
            Root::File(label, path) => {
                if let Ok(meta) = fs::metadata(&path)
                    && meta.is_file()
                {
                    out.insert(label, (path, meta));
                }
            }
            Root::Tree(prefix, dir) => {
                let mut count = 0;
                walk(&dir, &dir, 0, &prefix, &mut count, &mut out, until)?;
            }
        }
    }
    Some(out)
}

fn walk(
    base: &Path,
    dir: &Path,
    depth: usize,
    prefix: &str,
    count: &mut usize,
    out: &mut BTreeMap<String, (PathBuf, fs::Metadata)>,
    until: Instant,
) -> Option<()> {
    if depth > WALK_DEPTH || *count >= WALK_LIMIT {
        return Some(());
    }
    if Instant::now() > until {
        return None;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return Some(());
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        if hidden(&e.file_name()) {
            continue;
        }
        let path = e.path();
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            walk(base, &path, depth + 1, prefix, count, out, until)?;
        } else if meta.is_file() {
            let Ok(rel) = path.strip_prefix(base) else {
                continue;
            };
            let label = format!("{prefix}{}", rel.to_string_lossy().replace('\\', "/"));
            out.insert(label, (path, meta));
            *count += 1;
            if *count >= WALK_LIMIT {
                return Some(());
            }
        }
    }
    Some(())
}

/// The watched files as they are now, reusing `prior`'s hash where size and
/// mtime are unchanged; each text read is kept in the store (`keep`).
fn take(places: &Places, prior: Option<&Manifest>, keep: bool) -> Option<Manifest> {
    let until = Instant::now() + budget();
    let now = list(places, until)?;
    let mut files = BTreeMap::new();
    for (label, (path, meta)) in now {
        let size = meta.len();
        let mtime = mtime_ms(&meta);
        if let Some(p) = prior.and_then(|m| m.files.get(&label))
            && p.size == size
            && p.mtime == mtime
        {
            if keep && let (Some(h), Some(b)) = (&p.hash, &places.blobs) {
                touch(&b.join(h));
            }
            files.insert(label, p.clone());
            continue;
        }
        if Instant::now() > until {
            return None;
        }
        let text = read_text(&path, &meta);
        let hash = text.as_deref().map(sha);
        if keep && let (Some(t), Some(h), Some(b)) = (&text, &hash, &places.blobs) {
            store(b, h, t);
        }
        files.insert(
            label,
            Entry {
                size,
                mtime,
                hash,
                lines: text.as_deref().map(|t| t.lines().count()),
            },
        );
    }
    Some(Manifest {
        version: VERSION,
        workspace: places.workspace.to_string_lossy().into_owned(),
        files,
    })
}

fn store(blobs: &Path, hash: &str, text: &str) {
    let path = blobs.join(hash);
    if path.is_file() {
        touch(&path);
        return;
    }
    if fs::create_dir_all(blobs).is_err() {
        return;
    }
    let tmp = blobs.join(format!(".{hash}.{}", std::process::id()));
    if fs::write(&tmp, text).is_ok() && fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

fn touch(path: &Path) {
    let old = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age > BLOB_TOUCH);
    if old && let Ok(f) = fs::File::options().append(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// Texts no record has touched in [`BLOB_KEEP`] go, at most once a day.
fn sweep(blobs: &Path) {
    let mark = blobs.join(".swept");
    let due = fs::metadata(&mark)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_none_or(|age| age > SWEEP_EVERY);
    if !due {
        return;
    }
    let _ = fs::write(&mark, b"");
    let Ok(rd) = fs::read_dir(blobs) else { return };
    for e in rd.flatten() {
        if hidden(&e.file_name()) {
            continue;
        }
        let stale = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age > BLOB_KEEP);
        if stale {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// The record at `file`, if it is one of `places`' workspace.
pub fn load(file: &Path, places: &Places) -> Option<Manifest> {
    let m: Manifest = serde_json::from_str(&fs::read_to_string(file).ok()?).ok()?;
    (m.version == VERSION && Path::new(&m.workspace) == places.workspace).then_some(m)
}

/// Record the watched files as they are now into `file` (a turn ended).
/// Best-effort: a look past [`BUDGET`] leaves the old record.
pub fn mark_seen(file: &Path, places: &Places) {
    let prior = load(file, places);
    let Some(m) = take(places, prior.as_ref(), true) else {
        return;
    };
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string(&m) {
        let tmp = file.with_extension("json.tmp");
        if fs::write(&tmp, text).is_ok() {
            let _ = fs::rename(&tmp, file);
        }
    }
    if let Some(b) = &places.blobs {
        sweep(b);
    }
}

/// One file's change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    New { lines: Option<usize> },
    Deleted,
    Renamed { from: String },
    Edited,
}

/// The block for this message: what moved since the record at `file`, the
/// paths in `skip` left out (an aside's block already told them). `None`
/// when there is no record (a new chat) or nothing moved.
pub fn note_for(file: &Path, places: &Places, skip: &BTreeSet<String>) -> Option<String> {
    let before = load(file, places)?;
    let now = take(places, Some(&before), false)?;
    let mut changed: Vec<(String, Change)> = Vec::new();
    let mut gone: Vec<&String> = before
        .files
        .keys()
        .filter(|k| !now.files.contains_key(*k))
        .collect();
    for (label, e) in &now.files {
        match before.files.get(label) {
            Some(b) if b.size == e.size && b.mtime == e.mtime => {}
            Some(b) if b.hash.is_some() && b.hash == e.hash => {}
            Some(_) => changed.push((label.clone(), Change::Edited)),
            None => {
                // A rename: a file gone whose text this one has.
                let from = e.hash.as_ref().and_then(|h| {
                    gone.iter()
                        .position(|g| before.files[*g].hash.as_ref() == Some(h))
                });
                match from {
                    Some(i) => {
                        let from = gone.remove(i).clone();
                        changed.push((label.clone(), Change::Renamed { from }));
                    }
                    None => changed.push((label.clone(), Change::New { lines: e.lines })),
                }
            }
        }
    }
    for g in gone {
        changed.push((g.clone(), Change::Deleted));
    }
    changed.retain(|(l, c)| {
        !skip.contains(l) && !matches!(c, Change::Renamed { from } if skip.contains(from))
    });
    if changed.is_empty() {
        return None;
    }
    changed.sort_by(|a, b| a.0.cmp(&b.0));
    Some(render(&changed, &before, &now, places))
}

/// Lines `old` lost and `new` gained, as a multiset: a moved line alone says
/// nothing; order is each side's own.
pub fn line_diff(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let mut count: HashMap<&str, i64> = HashMap::new();
    for l in new.lines() {
        *count.entry(l).or_default() += 1;
    }
    let mut removed = Vec::new();
    for l in old.lines() {
        let c = count.entry(l).or_default();
        if *c > 0 {
            *c -= 1;
        } else {
            removed.push(l.to_string());
        }
    }
    let mut left: HashMap<&str, i64> = HashMap::new();
    for l in old.lines() {
        *left.entry(l).or_default() += 1;
    }
    let mut added = Vec::new();
    for l in new.lines() {
        let c = left.entry(l).or_default();
        if *c > 0 {
            *c -= 1;
        } else {
            added.push(l.to_string());
        }
    }
    (removed, added)
}

fn cut(line: &str) -> String {
    let t = line.trim_end();
    if t.chars().count() <= LINE_CHARS {
        return t.to_string();
    }
    let mut s: String = t.chars().take(LINE_CHARS - 1).collect();
    s.push('…');
    s
}

fn blob(places: &Places, hash: Option<&String>) -> Option<String> {
    fs::read_to_string(places.blobs.as_ref()?.join(hash?)).ok()
}

fn current(places: &Places, label: &str) -> Option<String> {
    let path = places.roots().into_iter().find_map(|r| match r {
        Root::File(l, p) if l == label => Some(p),
        Root::Tree(prefix, dir) => label.strip_prefix(&prefix).map(|rest| dir.join(rest)),
        _ => None,
    })?;
    let meta = fs::metadata(&path).ok()?;
    read_text(&path, &meta)
}

fn render(
    changed: &[(String, Change)],
    before: &Manifest,
    now: &Manifest,
    places: &Places,
) -> String {
    let mut out = vec![
        OPEN.to_string(),
        format!(
            "Nightloom note: since your last turn, {} the user sees in the Notes tab changed outside this chat (the user's edits, or another chat's or a tool's). `-` is a line taken out, `+` a line put in. Re-read a file before relying on what you remember of it.",
            if changed.len() == 1 {
                "1 file".to_string()
            } else {
                format!("{} files", changed.len())
            }
        ),
    ];
    let mut shown_lines = 0usize;
    let mut detailed = 0usize;
    for (i, (label, change)) in changed.iter().enumerate() {
        if i >= NAMED_FILES {
            out.push(format!("- and {} more", changed.len() - NAMED_FILES));
            break;
        }
        let name = format!("`{label}`");
        let entry = now.files.get(label);
        let text_now = || current(places, label);
        let (head, removed, added): (String, Vec<String>, Vec<String>) = match change {
            Change::Deleted => (format!("- {name} (deleted)"), vec![], vec![]),
            Change::Renamed { from } => (
                format!("- {name} (renamed from `{from}`, text unchanged)"),
                vec![],
                vec![],
            ),
            Change::New { lines: None } => {
                (format!("- {name} (new; not a text note)"), vec![], vec![])
            }
            Change::New { lines: Some(n) } => {
                let added: Vec<String> = text_now()
                    .map(|t| {
                        t.lines()
                            .filter(|l| !l.trim().is_empty())
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                let unit = if *n == 1 { "line" } else { "lines" };
                (format!("- {name} (new, {n} {unit})"), vec![], added)
            }
            Change::Edited => {
                let old_hash = before.files.get(label).and_then(|e| e.hash.as_ref());
                match (
                    entry.and_then(|e| e.hash.as_ref()),
                    blob(places, old_hash),
                    text_now(),
                ) {
                    (None, _, _) => (
                        format!("- {name} (changed; not a text note)"),
                        vec![],
                        vec![],
                    ),
                    (Some(_), Some(old), Some(new)) => {
                        let (r, a) = line_diff(&old, &new);
                        let r: Vec<String> =
                            r.into_iter().filter(|l| !l.trim().is_empty()).collect();
                        let a: Vec<String> =
                            a.into_iter().filter(|l| !l.trim().is_empty()).collect();
                        (format!("- {name} (+{} −{})", a.len(), r.len()), r, a)
                    }
                    _ => (
                        format!(
                            "- {name} (changed, now {} lines; its earlier text was not kept)",
                            entry.and_then(|e| e.lines).unwrap_or(0)
                        ),
                        vec![],
                        vec![],
                    ),
                }
            }
        };
        out.push(head);
        let total = removed.len() + added.len();
        if total == 0 {
            continue;
        }
        if detailed >= DETAILED_FILES || shown_lines >= TOTAL_LINES {
            continue;
        }
        detailed += 1;
        let room = (TOTAL_LINES - shown_lines).min(if total > LINES_PER_FILE {
            BIG_HEAD
        } else {
            LINES_PER_FILE
        });
        let all = removed
            .iter()
            .map(|l| format!("  - {}", cut(l)))
            .chain(added.iter().map(|l| format!("  + {}", cut(l))));
        let lines: Vec<String> = all.take(room).collect();
        shown_lines += lines.len();
        let left = total - lines.len();
        out.extend(lines);
        if left > 0 {
            out.push(format!("  … {left} more changed lines — re-read the file"));
        }
    }
    out.push(CLOSE.to_string());
    out.join("\n")
}

/// The paths an aside's block (item 775, `<nightloom-aside-changes>`) in
/// `text` already names, so this note does not tell them twice.
pub fn aside_paths(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(start) = text.find("<nightloom-aside-changes>") else {
        return out;
    };
    let body = &text[start..];
    let body = body
        .find("</nightloom-aside-changes>")
        .map_or(body, |e| &body[..e]);
    for piece in body.split('`').skip(1).step_by(2) {
        out.insert(piece.to_string());
    }
    out
}

#[cfg(test)]
#[path = "notes_since_tests.rs"]
mod tests;
