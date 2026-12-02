//! "Keep in project" (nightshift item 306): an attachment copied into the
//! project's files folder, so any later chat in the project finds it in its
//! system prompt's file listing and reads it — or just the pages it needs —
//! without his attaching it again.
//!
//! His words (2026-10-04): "there should be an option that you can just
//! like keep it in the project". What is kept is what the model was sent:
//! an office file as the PDF item 277 already made (or its text, when the
//! converter was missing), an image, a PDF or text as is, a file for Claude
//! Code from the chat's own folder. Nothing is converted a second time.
//!
//! Never an overwrite: a name already taken by other bytes gets ` (2)`,
//! ` (3)`…; the same bytes already in the folder, under any name, are not
//! copied twice, so a second press — or a press after a restart,
//! when the chip has forgotten — answers "kept" with the file that is there.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::attach::OfficeFormat;

/// The folder inside the docspace (`<workspace>/.agents`) kept files land
/// in. The name he already used by hand in ICS 51.
pub const KEPT_DIR: &str = "files";

/// Where a kept file went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Kept {
    /// The file's full path.
    pub path: PathBuf,
    /// Its path inside the docspace, as the system prompt lists it:
    /// `files/deck.pdf`.
    pub rel: String,
    /// True when these bytes were already there and nothing was written.
    pub already: bool,
}

/// The name a kept attachment is written under. `media_type` is what the
/// bytes are now, which for an office file is not what the name says: a
/// `.pptx` that went as its PDF is kept as `.pdf`, one that went as text
/// (no LibreOffice) as `.txt`, a notebook sent as its cells as `.txt`. An
/// image with no extension gets one from its type. A path in `name` is
/// dropped to its last part, and a leading dot is dropped so the file is
/// not hidden from the listing.
pub fn kept_name(name: &str, media_type: &str) -> String {
    let leaf = Path::new(name)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let leaf = leaf.trim_start_matches('.').trim().to_string();
    let leaf = if leaf.is_empty() {
        "attachment".to_string()
    } else {
        leaf
    };
    let (stem, ext) = split_ext(&leaf);
    let ext_lc = ext.to_ascii_lowercase();
    if media_type == "application/pdf" && ext_lc != "pdf" {
        return format!("{stem}.pdf");
    }
    if media_type.starts_with("text/") && (OfficeFormat::of(&leaf).is_some() || ext_lc == "ipynb") {
        return format!("{stem}.txt");
    }
    if ext.is_empty()
        && let Some(e) = image_ext(media_type)
    {
        return format!("{stem}.{e}");
    }
    leaf
}

fn split_ext(leaf: &str) -> (&str, &str) {
    match leaf.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, e),
        _ => (leaf, ""),
    }
}

fn image_ext(media_type: &str) -> Option<&'static str> {
    match media_type {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        _ => None,
    }
}

/// Write `bytes` into `<docspace>/files/` under [`kept_name`]. A name
/// already taken by different bytes gets ` (2)`, ` (3)`…; the same bytes
/// already in the folder, under any name, come back as `already` with
/// nothing written.
pub fn keep_in_project(
    docspace: &Path,
    name: &str,
    media_type: &str,
    bytes: &[u8],
) -> Result<Kept, String> {
    keep_in_project_at(docspace, "", name, media_type, bytes)
}

/// [`keep_in_project`] into a folder under `files/` — `sub` is `bundle` or
/// `bundle/src`, the place an entry of a dropped zip goes (item 414). A
/// `sub` that is absolute, climbs out (`..`) or names a hidden folder is
/// refused: it came over the bridge, and only [`unpack_zip`]'s safe paths
/// are meant.
pub fn keep_in_project_at(
    docspace: &Path,
    sub: &str,
    name: &str,
    media_type: &str,
    bytes: &[u8],
) -> Result<Kept, String> {
    keep_in_project_from(docspace, sub, name, media_type, bytes, None)
}

/*
 * Item 428 (his bug, 2026-10-27: "i jus dragged the same identical file
 * twice into notes ... it like uploaded both times"). An office file is kept
 * as the PDF LibreOffice made of it, and LibreOffice does not make the same
 * bytes twice (his two copies of one .pptx: same size, 372,439 bytes apart),
 * so the same-bytes check never matches a converted file. The window passes
 * the office file's own SHA-256 (`attach::Prepared::source_sha256`); a hidden
 * manifest beside the kept files, `files/.kept-sources.json`, remembers which
 * kept file each source became. A dot-file: the Notes list, the prompt's
 * listing and a zip's unpack all skip it. Only this module writes it.
 */

/// The manifest's name, inside `files/`.
pub const SOURCES_MANIFEST: &str = ".kept-sources.json";

/// One writer at a time: two keeps at once must not each read the old
/// manifest and drop the other's line.
static SOURCES_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Debug, Default, serde::Deserialize, serde::Serialize)]
struct SourcesManifest {
    /// Source SHA-256 (lowercase hex) → the kept file's rel (`files/x.pdf`).
    #[serde(default)]
    sources: std::collections::BTreeMap<String, String>,
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The manifest, or an empty one when it is missing or unreadable: a broken
/// manifest only means the content check alone decides, as before 428.
fn read_sources(files_dir: &Path) -> SourcesManifest {
    std::fs::read(files_dir.join(SOURCES_MANIFEST))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Record `sha → rel`, written whole to a temporary dot-file and renamed
/// over. A failure is not the keep's: the file is kept either way.
fn record_source(files_dir: &Path, sha: &str, rel: &str) {
    let mut m = read_sources(files_dir);
    if m.sources.get(sha).map(String::as_str) == Some(rel) {
        return;
    }
    m.sources.insert(sha.to_string(), rel.to_string());
    let Ok(json) = serde_json::to_vec_pretty(&m) else {
        return;
    };
    let tmp = files_dir.join(format!("{SOURCES_MANIFEST}.{}.tmp", std::process::id()));
    if std::fs::write(&tmp, json).is_ok()
        && std::fs::rename(&tmp, files_dir.join(SOURCES_MANIFEST)).is_err()
    {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// [`keep_in_project_at`], told the SHA-256 of the file these bytes were
/// made from (`source`, item 428): when that source was kept before and its
/// file is still there, the answer is `already` with that file and nothing
/// is written. A source given for a zip's entry (`sub` not empty) is not
/// looked up — an entry belongs in its zip's folder. A `source` that is not
/// a SHA-256 is ignored.
pub fn keep_in_project_from(
    docspace: &Path,
    sub: &str,
    name: &str,
    media_type: &str,
    bytes: &[u8],
    source: Option<&str>,
) -> Result<Kept, String> {
    let source = source
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| sub.is_empty() && is_sha256_hex(s));
    let Some(sha) = source else {
        return keep_bytes(docspace, sub, name, media_type, bytes);
    };
    let files_dir = docspace.join(KEPT_DIR);
    let _guard = SOURCES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(hit) = source_hit(&files_dir, &sha) {
        return Ok(hit);
    }
    let kept = keep_bytes(docspace, sub, name, media_type, bytes)?;
    record_source(&files_dir, &sha, &kept.rel);
    Ok(kept)
}

/// The kept file the manifest names for source `sha`, when it is still
/// there. Split out of [`keep_in_project_from`] for item 492.
fn source_hit(files_dir: &Path, sha: &str) -> Option<Kept> {
    let rel = read_sources(files_dir).sources.get(sha)?.clone();
    let leaf = rel.strip_prefix(&format!("{KEPT_DIR}/"))?;
    // Only a file directly in `files/`, by a plain name: the manifest
    // is a file on disk, and a line in it must not point anywhere else.
    if leaf.is_empty()
        || leaf.contains('/')
        || leaf.contains('\\')
        || leaf.starts_with('.')
        || !files_dir.join(leaf).is_file()
    {
        return None;
    }
    Some(Kept {
        path: files_dir.join(leaf),
        rel: rel.clone(),
        already: true,
    })
}

fn keep_bytes(
    docspace: &Path,
    sub: &str,
    name: &str,
    media_type: &str,
    bytes: &[u8],
) -> Result<Kept, String> {
    let sub = if sub.is_empty() {
        String::new()
    } else {
        match safe_entry_path(&format!("{sub}/x")) {
            EntryPath::Keep(p) => p.trim_end_matches("/x").to_string(),
            _ => return Err(format!("{sub}: not a folder Nightloom will keep files in")),
        }
    };
    let (dir, prefix) = if sub.is_empty() {
        (docspace.join(KEPT_DIR), format!("{KEPT_DIR}/"))
    } else {
        (
            docspace.join(KEPT_DIR).join(&sub),
            format!("{KEPT_DIR}/{sub}/"),
        )
    };
    keep_bytes_into(&dir, &prefix, &kept_name(name, media_type), bytes)
}

/// Write `bytes` into `dir` as `leaf` (`prefix` + the name is its rel):
/// the same bytes already there under any name are that file; a name taken
/// by other bytes gets ` (2)`, ` (3)`…. Split out of [`keep_bytes`] for
/// item 492's [`keep_in_folder`].
fn keep_bytes_into(dir: &Path, prefix: &str, leaf: &str, bytes: &[u8]) -> Result<Kept, String> {
    let leaf = leaf.to_string();
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // The same bytes under any name in the folder are that file: a sent
    // image is named `image-1.png` where the composer had its real name,
    // and pressing Keep on both must not make two copies.
    if let Some(file) = same_bytes_in(dir, bytes) {
        return Ok(Kept {
            path: dir.join(&file),
            rel: format!("{prefix}{file}"),
            already: true,
        });
    }
    let (stem, ext) = split_ext(&leaf);
    let dot_ext = if ext.is_empty() {
        String::new()
    } else {
        format!(".{ext}")
    };
    let mut n = 1;
    loop {
        let file = if n == 1 {
            leaf.clone()
        } else {
            format!("{stem} ({n}){dot_ext}")
        };
        let path = dir.join(&file);
        let rel = format!("{prefix}{file}");
        match std::fs::metadata(&path) {
            Ok(meta) => {
                if meta.len() == bytes.len() as u64
                    && std::fs::read(&path).is_ok_and(|have| have == bytes)
                {
                    return Ok(Kept {
                        path,
                        rel,
                        already: true,
                    });
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // `create_new`: a file that appeared since the check is
                // not overwritten; the next name is tried instead.
                match std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                {
                    Ok(mut f) => {
                        use std::io::Write as _;
                        f.write_all(bytes)
                            .map_err(|e| format!("{}: {e}", path.display()))?;
                        return Ok(Kept {
                            path,
                            rel,
                            already: false,
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(format!("{}: {e}", path.display())),
                }
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
        n += 1;
        if n > 10_000 {
            return Err(format!("{}: too many files named {leaf}", dir.display()));
        }
    }
}

/*
 * Item 492 (his words, 2026-11-01: "if i upload a file into notes i can't
 * put it into like a specific folder"): a file lands in the notes folder he
 * points at — a folder row he drops on, or the + on it — not only in
 * `files/`. The folder is docspace-relative (`people`, `files/bundle`); it
 * came over the bridge, so it must be a plain path inside the docspace: no
 * `..`, nothing absolute, no hidden part (the trash is `.trash/`), and it
 * must not lead out through a symlink. A name taken by other bytes asks
 * (`OnClash::Ask` answers `Taken`, nothing written); Keep both numbers it
 * as before; Replace moves the old file to the notes trash first
 * ([`crate::project::delete_note`]) — never an unlink.
 */

/// What to do when the file's name is taken in the folder by other bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnClash {
    /// Write nothing; answer [`Landing::Taken`] so the window can ask.
    Ask,
    /// ` (2)`, ` (3)`… — what Keep has always done.
    Both,
    /// The old file to the notes trash, the new one under its name.
    Replace,
}

impl OnClash {
    /// `"ask"`, `"replace"`; anything else (or nothing) is Keep both.
    pub fn parse(s: Option<&str>) -> Self {
        match s {
            Some("ask") => OnClash::Ask,
            Some("replace") => OnClash::Replace,
            _ => OnClash::Both,
        }
    }
}

/// What came of a keep into a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Landing {
    /// Written (or the same bytes were there). `replaced`: where the old
    /// file went, inside the notes trash, when Replace moved one.
    Kept {
        #[serde(flatten)]
        kept: Kept,
        #[serde(skip_serializing_if = "Option::is_none")]
        replaced: Option<String>,
    },
    /// The name is taken by other bytes and nothing was written: `rel` is
    /// the file there, `both` the name Keep both would use.
    Taken { rel: String, both: String },
}

/// A docspace-relative folder the window names, checked: `""` is the
/// docspace itself; otherwise `/`-separated parts, none empty after
/// trimming, none `..`, hidden or holding `:`. Returns the folder's path
/// and its rel. Containment through symlinks is checked once it exists
/// ([`confined`]).
pub fn note_folder(docspace: &Path, folder: &str) -> Result<(PathBuf, String), String> {
    let t = folder.trim().trim_end_matches('/');
    if t.is_empty() {
        return Ok((docspace.to_path_buf(), String::new()));
    }
    match safe_entry_path(&format!("{t}/x")) {
        EntryPath::Keep(p) => {
            let rel = p.trim_end_matches("/x").to_string();
            Ok((docspace.join(&rel), rel))
        }
        _ => Err(format!("{folder}: not a folder in these notes")),
    }
}

/// Whether `dir` (existing) is inside `docspace` once symlinks resolve.
fn confined(docspace: &Path, dir: &Path) -> Result<(), String> {
    let root = docspace
        .canonicalize()
        .map_err(|e| format!("{}: {e}", docspace.display()))?;
    let real = dir
        .canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    if real.starts_with(&root) {
        Ok(())
    } else {
        Err(format!("{}: leads outside the notes folder", dir.display()))
    }
}

/// The first of `stem (2).ext`, `stem (3).ext`… free in `dir`.
fn numbered_free(dir: &Path, leaf: &str) -> String {
    let (stem, ext) = split_ext(leaf);
    let dot_ext = if ext.is_empty() {
        String::new()
    } else {
        format!(".{ext}")
    };
    (2..10_000)
        .map(|n| format!("{stem} ({n}){dot_ext}"))
        .find(|f| std::fs::symlink_metadata(dir.join(f)).is_err())
        .unwrap_or_else(|| leaf.to_string())
}

/// Keep `bytes` in the notes folder `folder` (docspace-relative; item
/// 492). `source` (an office file's SHA-256, item 428) is looked up and
/// recorded only for `files/` itself, where the manifest lives.
pub fn keep_in_folder(
    docspace: &Path,
    folder: &str,
    name: &str,
    media_type: &str,
    bytes: &[u8],
    source: Option<&str>,
    on_clash: OnClash,
) -> Result<Landing, String> {
    let (dir, rel) = note_folder(docspace, folder)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    confined(docspace, &dir)?;
    let prefix = if rel.is_empty() {
        String::new()
    } else {
        format!("{rel}/")
    };
    let sha = source
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| rel == KEPT_DIR && is_sha256_hex(s));
    let _guard = sha
        .as_ref()
        .map(|_| SOURCES_LOCK.lock().unwrap_or_else(|e| e.into_inner()));
    if let Some(sha) = &sha
        && let Some(hit) = source_hit(&dir, sha)
    {
        return Ok(Landing::Kept {
            kept: hit,
            replaced: None,
        });
    }
    let leaf = kept_name(name, media_type);
    let target = dir.join(&leaf);
    let taken_file = target.is_file() && same_bytes_in(&dir, bytes).is_none();
    let mut replaced = None;
    if taken_file {
        match on_clash {
            OnClash::Ask => {
                return Ok(Landing::Taken {
                    rel: format!("{prefix}{leaf}"),
                    both: format!("{prefix}{}", numbered_free(&dir, &leaf)),
                });
            }
            OnClash::Replace => {
                let to = crate::project::delete_note(docspace, &format!("{prefix}{leaf}"))?;
                replaced = Some(crate::project::trash_name(docspace, &to));
            }
            OnClash::Both => {}
        }
    }
    let kept = keep_bytes_into(&dir, &prefix, &leaf, bytes)?;
    if let Some(sha) = &sha {
        record_source(&dir, sha, &kept.rel);
    }
    Ok(Landing::Kept { kept, replaced })
}

/// A file directly in `dir` holding exactly `bytes`: sizes compared first,
/// so only a same-sized file is read.
fn same_bytes_in(dir: &Path, bytes: &[u8]) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            // Not the source manifest (item 428), nor any hidden file.
            !e.file_name().to_string_lossy().starts_with('.')
                && e.metadata()
                    .is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
        })
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
        .into_iter()
        .find(|n| std::fs::read(dir.join(n)).is_ok_and(|have| have == bytes))
}

/// Keep a file the Claude Code engine saved in a chat's folder
/// ([`crate::attach::save_chat_files`]) — a sent message names it by path.
/// Only a file under `<workspace>/.nightloom/attachments/` is taken: the
/// path came from a message's text, and a copy out of anywhere else is not
/// what Keep means.
pub fn keep_chat_file(workspace: &Path, docspace: &Path, path: &Path) -> Result<Kept, String> {
    let root = workspace
        .join(crate::project::DOT_DIR)
        .join("attachments")
        .canonicalize()
        .map_err(|_| format!("{}: this project has no saved chat files", path.display()))?;
    let real = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if !real.starts_with(&root) || !real.is_file() {
        return Err(format!(
            "{} is not a file this project's chats saved, so Nightloom will not copy it",
            path.display()
        ));
    }
    let bytes = std::fs::read(&real).map_err(|e| format!("{}: {e}", real.display()))?;
    let name = real
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    keep_in_project(docspace, &name, "application/octet-stream", &bytes)
}

// ---- a dropped zip (item 414) ----
//
// His words (2026-10-26): "Why cant i drop a zip file into the notes
// section... bro". A chat cannot read inside a .zip, so a zip dropped on
// the Notes panel is unpacked into `files/<zip name>/` (blocker 1526). This
// half reads the archive and says which entries are safe to keep; the
// window then puts each through the same rules a dropped file meets (caps,
// office → PDF, refusals) and keeps it with [`keep_in_project_at`].

/// More files than this in one zip are not kept (the Notes list shows 200).
pub const ZIP_MAX_FILES: usize = 500;
/// An entry bigger than this, unpacked, is skipped — the cap a dropped file
/// meets on the Claude Code engine (`MAX_FILE_BYTES` in `attachKinds.ts`).
pub const ZIP_MAX_ENTRY: u64 = 50 * 1024 * 1024;
/// All entries together, unpacked: past this the rest are skipped, so a
/// small zip that inflates to gigabytes (a "zip bomb") stops here.
pub const ZIP_MAX_TOTAL: u64 = 200 * 1024 * 1024;

/// One file out of a zip: its path under the zip's folder (`src/main.rs`,
/// always `/`-separated) and its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipFileOut {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// An entry not kept, and why, in a few words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ZipSkip {
    pub name: String,
    pub why: String,
}

/// What a zip holds that may be kept, and the folder it goes in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unpacked {
    /// The folder under `files/`: the zip's name without `.zip`, or that
    /// name with ` (2)`, ` (3)`… when a file or folder already has it.
    pub folder: String,
    pub files: Vec<ZipFileOut>,
    pub skipped: Vec<ZipSkip>,
}

/// What an entry's path in a zip means for keeping it.
#[derive(Debug, PartialEq, Eq)]
enum EntryPath {
    /// A safe relative path, `/`-separated, no empty or `.` parts.
    Keep(String),
    /// macOS's `__MACOSX/` resource forks, `.DS_Store`, any dot-file or
    /// file in a dot-folder: left out, counted as a system file.
    System,
    /// Absolute, a drive letter, or a `..` part: it would land outside the
    /// folder (a "zip slip"), so it is refused.
    Escapes,
}

fn safe_entry_path(raw: &str) -> EntryPath {
    let raw = raw.replace('\\', "/");
    if raw.starts_with('/') {
        return EntryPath::Escapes;
    }
    let mut parts = Vec::new();
    for part in raw.split('/') {
        let part = part.trim();
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') || part.contains('\0') {
            return EntryPath::Escapes;
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return EntryPath::Escapes;
    }
    if parts[0] == "__MACOSX" || parts.iter().any(|p| p.starts_with('.')) {
        return EntryPath::System;
    }
    EntryPath::Keep(parts.join("/"))
}

/// The folder a zip unpacks into: its name, `.zip` dropped (a leading dot
/// too, so it is not hidden), with ` (2)`, ` (3)`… while `files/` already
/// has something by that name. Nothing is ever unpacked over what is there.
pub fn zip_folder(docspace: &Path, zip_name: &str) -> String {
    zip_folder_in(&docspace.join(KEPT_DIR), zip_name)
}

/// [`zip_folder`] for a zip dropped into the notes folder `dir` (item
/// 492): its name, free in that folder.
pub fn zip_folder_in(dir: &Path, zip_name: &str) -> String {
    let leaf = Path::new(zip_name)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let leaf = leaf.trim();
    // `get`, not slicing: a name ending in "é" has no char boundary there.
    let cut = leaf.len().saturating_sub(4);
    let stem = match (leaf.get(cut..), leaf.get(..cut)) {
        (Some(ext), Some(s)) if ext.eq_ignore_ascii_case(".zip") => s,
        _ => leaf,
    };
    let stem = stem.trim_start_matches('.').trim();
    let stem = if stem.is_empty() { "archive" } else { stem };
    free_folder(dir, stem)
}

/// `stem`, or `stem (2)`, `stem (3)`… while `dir` has something by it.
fn free_folder(dir: &Path, stem: &str) -> String {
    let mut n = 1;
    loop {
        let name = if n == 1 {
            stem.to_string()
        } else {
            format!("{stem} ({n})")
        };
        if std::fs::symlink_metadata(dir.join(&name)).is_err() {
            return name;
        }
        n += 1;
    }
}

/// Read a dropped zip: every entry safe to keep, with its bytes, and every
/// one left out with why. A file that is not a readable zip is an error
/// whose words say so. Nothing is written here.
pub fn unpack_zip(docspace: &Path, zip_name: &str, bytes: &[u8]) -> Result<Unpacked, String> {
    use std::io::Read as _;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("{zip_name} is not a readable zip ({e})"))?;
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    let mut total: u64 = 0;
    let mut skip = |name: &str, why: &str| {
        skipped.push(ZipSkip {
            name: name.to_string(),
            why: why.to_string(),
        })
    };
    for i in 0..zip.len() {
        let name = zip
            .name_for_index(i)
            .map(str::to_string)
            .unwrap_or_else(|| format!("entry {}", i + 1));
        let mut entry = match zip.by_index(i) {
            Ok(e) => e,
            Err(e) => {
                skip(&name, &format!("could not be read ({e})"));
                continue;
            }
        };
        let raw = entry.name().to_string();
        if entry.is_dir() {
            continue;
        }
        let path = match safe_entry_path(&raw) {
            EntryPath::Keep(p) => p,
            EntryPath::System => {
                skip(&raw, "system file");
                continue;
            }
            EntryPath::Escapes => {
                skip(&raw, "path leads outside the folder");
                continue;
            }
        };
        // A symlink entry: its "bytes" are a path somewhere else.
        if entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            skip(&raw, "symlink");
            continue;
        }
        if files.len() >= ZIP_MAX_FILES {
            skip(&raw, &format!("over {ZIP_MAX_FILES} files"));
            continue;
        }
        if entry.size() > ZIP_MAX_ENTRY {
            skip(&raw, "too large");
            continue;
        }
        // Read at most one byte past the cap: the size in the header may lie.
        let mut out = Vec::new();
        let read = (&mut entry).take(ZIP_MAX_ENTRY + 1).read_to_end(&mut out);
        if let Err(e) = read {
            skip(&raw, &format!("could not be read ({e})"));
            continue;
        }
        if out.len() as u64 > ZIP_MAX_ENTRY {
            skip(&raw, "too large");
            continue;
        }
        if total + out.len() as u64 > ZIP_MAX_TOTAL {
            skip(&raw, "zip too large unpacked");
            continue;
        }
        total += out.len() as u64;
        files.push(ZipFileOut { path, bytes: out });
    }
    Ok(Unpacked {
        folder: zip_folder(docspace, zip_name),
        files,
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nightloom-keep-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_kept_file_is_named_for_what_its_bytes_are() {
        assert_eq!(
            kept_name("1.3-assembly.pptx", "application/pdf"),
            "1.3-assembly.pdf"
        );
        assert_eq!(kept_name("report.docx", "text/plain"), "report.txt");
        assert_eq!(kept_name("lab.ipynb", "text/plain"), "lab.txt");
        assert_eq!(kept_name("notes.PDF", "application/pdf"), "notes.PDF");
        assert_eq!(kept_name("main.rs", "text/plain"), "main.rs");
        assert_eq!(kept_name("shot.png", "image/png"), "shot.png");
        assert_eq!(kept_name("pasted image", "image/jpeg"), "pasted image.jpg");
        assert_eq!(kept_name("../../etc/passwd", "text/plain"), "passwd");
        assert_eq!(kept_name(".env", "text/plain"), "env");
        assert_eq!(kept_name("", "application/octet-stream"), "attachment");
        assert_eq!(
            kept_name("bundle.zip", "application/octet-stream"),
            "bundle.zip"
        );
    }

    #[test]
    fn keeping_never_overwrites_and_never_copies_the_same_bytes_twice() {
        let docs = scratch("clash");
        let a = keep_in_project(&docs, "deck.pptx", "application/pdf", b"%PDF-one").unwrap();
        assert_eq!(a.rel, "files/deck.pdf");
        assert!(!a.already);
        // The same bytes again: the file that is there, nothing written.
        let again = keep_in_project(&docs, "deck.pptx", "application/pdf", b"%PDF-one").unwrap();
        assert_eq!(again.path, a.path);
        assert!(again.already);
        // Other bytes under the same name: a suffix, the first untouched.
        let b = keep_in_project(&docs, "deck.pdf", "application/pdf", b"%PDF-two").unwrap();
        assert_eq!(b.rel, "files/deck (2).pdf");
        assert_eq!(std::fs::read(&a.path).unwrap(), b"%PDF-one");
        assert_eq!(std::fs::read(&b.path).unwrap(), b"%PDF-two");
        // The suffixed copy is found again too.
        let b2 = keep_in_project(&docs, "deck.pdf", "application/pdf", b"%PDF-two").unwrap();
        assert_eq!(b2.rel, "files/deck (2).pdf");
        assert!(b2.already);
        let c = keep_in_project(&docs, "deck.pdf", "application/pdf", b"%PDF-three").unwrap();
        assert_eq!(c.rel, "files/deck (3).pdf");
        // The same bytes under another name: still that one file.
        let renamed = keep_in_project(&docs, "image-1.png", "image/png", b"%PDF-three").unwrap();
        assert_eq!(renamed.rel, "files/deck (3).pdf");
        assert!(renamed.already);
        assert_eq!(std::fs::read_dir(docs.join("files")).unwrap().count(), 3);
        let _ = std::fs::remove_dir_all(docs);
    }

    // ---- item 428: the same office file kept twice, its PDFs different ----

    const SRC: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

    fn kept_files(docs: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(docs.join(KEPT_DIR))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn the_same_source_kept_twice_is_one_file_though_its_pdfs_differ() {
        let docs = scratch("source-twice");
        let name = "ICS51-Combinational-Logic-Design (1).pptx";
        let a = keep_in_project_from(&docs, "", name, "application/pdf", b"%PDF-run-1", Some(SRC))
            .unwrap();
        assert!(!a.already);
        assert_eq!(a.rel, "files/ICS51-Combinational-Logic-Design (1).pdf");
        // The second conversion made other bytes: still that one file.
        let b = keep_in_project_from(&docs, "", name, "application/pdf", b"%PDF-run-2", Some(SRC))
            .unwrap();
        assert!(b.already);
        assert_eq!(b.rel, a.rel);
        assert_eq!(b.path, a.path);
        assert_eq!(kept_files(&docs), vec![a.rel[6..].to_string()]);
        assert_eq!(std::fs::read(&a.path).unwrap(), b"%PDF-run-1");
        // Upper-case hex is the same source.
        let c = keep_in_project_from(
            &docs,
            "",
            name,
            "application/pdf",
            b"%PDF-run-3",
            Some(&SRC.to_ascii_uppercase()),
        )
        .unwrap();
        assert!(c.already);
        // Another source of the same name is a second file, as before.
        let other = "a".repeat(64);
        let d = keep_in_project_from(
            &docs,
            "",
            name,
            "application/pdf",
            b"%PDF-other",
            Some(&other),
        )
        .unwrap();
        assert!(!d.already);
        assert_eq!(d.rel, "files/ICS51-Combinational-Logic-Design (1) (2).pdf");
        // The manifest is hidden, so the prompt's listing does not show it.
        assert!(docs.join(KEPT_DIR).join(SOURCES_MANIFEST).is_file());
        let seg = crate::prompt::project_notes_segment(&crate::prompt::ProjectContext {
            name: "ICS 51".into(),
            notes_dir: docs.clone(),
        });
        assert!(!format!("{seg:?}").contains("kept-sources"));
        let _ = std::fs::remove_dir_all(docs);
    }

    #[test]
    fn a_missing_or_corrupt_manifest_keeps_as_before() {
        let docs = scratch("source-corrupt");
        let a = keep_in_project_from(
            &docs,
            "",
            "deck.pptx",
            "application/pdf",
            b"%PDF-1",
            Some(SRC),
        )
        .unwrap();
        let manifest = docs.join(KEPT_DIR).join(SOURCES_MANIFEST);
        // Missing: the content check alone, as before 428 — a second copy.
        std::fs::remove_file(&manifest).unwrap();
        let b = keep_in_project_from(
            &docs,
            "",
            "deck.pptx",
            "application/pdf",
            b"%PDF-2",
            Some(SRC),
        )
        .unwrap();
        assert!(!b.already);
        assert_eq!(b.rel, "files/deck (2).pdf");
        // ... and from then on it is remembered again.
        let b2 = keep_in_project_from(
            &docs,
            "",
            "deck.pptx",
            "application/pdf",
            b"%PDF-3",
            Some(SRC),
        )
        .unwrap();
        assert!(b2.already);
        assert_eq!(b2.rel, b.rel);
        // Corrupt: never a failed keep; same bytes still found by content.
        std::fs::write(&manifest, b"{not json").unwrap();
        let c = keep_in_project_from(
            &docs,
            "",
            "deck.pptx",
            "application/pdf",
            b"%PDF-1",
            Some(SRC),
        )
        .unwrap();
        assert!(c.already);
        assert_eq!(c.rel, a.rel);
        // A line pointing out of files/ is not followed.
        std::fs::write(
            &manifest,
            format!("{{\"sources\":{{\"{SRC}\":\"files/../../etc/passwd\"}}}}"),
        )
        .unwrap();
        let d = keep_in_project_from(
            &docs,
            "",
            "deck.pptx",
            "application/pdf",
            b"%PDF-4",
            Some(SRC),
        )
        .unwrap();
        assert!(!d.already);
        assert_eq!(d.rel, "files/deck (3).pdf");
        // Not a SHA-256: ignored, the keep goes on.
        let e = keep_in_project_from(
            &docs,
            "",
            "deck.pptx",
            "application/pdf",
            b"%PDF-4",
            Some("x"),
        )
        .unwrap();
        assert!(e.already);
        assert_eq!(e.rel, d.rel);
        let _ = std::fs::remove_dir_all(docs);
    }

    #[test]
    fn a_source_whose_file_was_deleted_is_kept_again() {
        let docs = scratch("source-deleted");
        let a = keep_in_project_from(
            &docs,
            "",
            "deck.pptx",
            "application/pdf",
            b"%PDF-1",
            Some(SRC),
        )
        .unwrap();
        std::fs::remove_file(&a.path).unwrap();
        let b = keep_in_project_from(
            &docs,
            "",
            "deck.pptx",
            "application/pdf",
            b"%PDF-2",
            Some(SRC),
        )
        .unwrap();
        assert!(!b.already);
        assert_eq!(b.rel, "files/deck.pdf");
        assert_eq!(std::fs::read(&b.path).unwrap(), b"%PDF-2");
        let c = keep_in_project_from(
            &docs,
            "",
            "deck.pptx",
            "application/pdf",
            b"%PDF-3",
            Some(SRC),
        )
        .unwrap();
        assert!(c.already);
        assert_eq!(kept_files(&docs), vec!["deck.pdf".to_string()]);
        // A zip's entry with that source is kept in its folder regardless.
        let z = keep_in_project_from(
            &docs,
            "lab3",
            "deck.pptx",
            "application/pdf",
            b"%PDF-9",
            Some(SRC),
        )
        .unwrap();
        assert!(!z.already);
        assert_eq!(z.rel, "files/lab3/deck.pdf");
        let _ = std::fs::remove_dir_all(docs);
    }

    /// The point of keeping: the next chat in the project lists it, by kind,
    /// with the page-range hint 307 added for a file that is not text.
    #[test]
    fn a_kept_pdf_is_listed_in_the_next_chats_prompt() {
        let ws = scratch("listed");
        let docs = ws.join(".agents");
        keep_in_project(
            &docs,
            "1.3-assembly.pptx",
            "application/pdf",
            b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n1 0 obj\n",
        )
        .unwrap();
        let seg = crate::prompt::project_notes_segment(&crate::prompt::ProjectContext {
            name: "ICS 51".into(),
            notes_dir: docs.clone(),
        });
        let text = format!("{seg:?}");
        assert!(
            text.contains("files/1.3-assembly.pdf (PDF) — not text"),
            "{text}"
        );
        assert!(text.contains("page range"), "{text}");
        // The path to type, said outright (a live Haiku turn missed `.agents/`).
        assert!(
            text.contains("here, .agents/files/1.3-assembly.pdf."),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(ws);
    }

    #[test]
    fn a_chat_file_is_kept_only_from_the_chats_folder() {
        let ws = scratch("chatfile");
        let docs = ws.join(".agents");
        let saved = crate::attach::save_chat_files(
            &ws,
            "c1",
            &[crate::attach::FileInput {
                name: "data.parquet".into(),
                data: "AAEC".into(),
                pages: None,
            }],
        )
        .unwrap();
        let kept = keep_chat_file(&ws, &docs, &saved[0]).unwrap();
        assert_eq!(kept.rel, "files/data.parquet");
        assert_eq!(std::fs::read(&kept.path).unwrap(), vec![0u8, 1, 2]);
        // Anything outside the chats' folder is refused, a `..` way out too.
        let outside = ws.join("secret.txt");
        std::fs::write(&outside, "no").unwrap();
        assert!(keep_chat_file(&ws, &docs, &outside).is_err());
        let sneaky = ws.join(".nightloom/attachments/c1/../../../secret.txt");
        assert!(keep_chat_file(&ws, &docs, &sneaky).is_err());
        let _ = std::fs::remove_dir_all(ws);
    }

    /// A zip of `(name, bytes)` entries; a name ending in `/` is a folder.
    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write as _;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            for (name, bytes) in entries {
                if name.ends_with('/') {
                    z.add_directory(*name, o).unwrap();
                } else {
                    z.start_file(*name, o).unwrap();
                    z.write_all(bytes).unwrap();
                }
            }
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn a_zip_unpacks_its_files_and_keeps_nested_folders_as_folders() {
        let docs = scratch("zip-nested");
        let bytes = zip_of(&[
            ("a.txt", b"one"),
            ("sub/", b""),
            ("sub/b.md", b"# two"),
            ("sub/deeper/c.pdf", b"%PDF-three"),
            ("./d.txt", b"four"),
        ]);
        let u = unpack_zip(&docs, "Bundle.zip", &bytes).unwrap();
        assert_eq!(u.folder, "Bundle");
        let paths: Vec<_> = u.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["a.txt", "sub/b.md", "sub/deeper/c.pdf", "d.txt"]);
        assert_eq!(u.files[2].bytes, b"%PDF-three");
        assert!(u.skipped.is_empty(), "{:?}", u.skipped);
        // Kept where its path says, under the zip's folder.
        let k = keep_in_project_at(
            &docs,
            "Bundle/sub/deeper",
            "c.pdf",
            "application/pdf",
            &u.files[2].bytes,
        )
        .unwrap();
        assert_eq!(k.rel, "files/Bundle/sub/deeper/c.pdf");
        assert_eq!(
            std::fs::read(docs.join("files/Bundle/sub/deeper/c.pdf")).unwrap(),
            b"%PDF-three"
        );
        let _ = std::fs::remove_dir_all(docs);
    }

    #[test]
    fn a_zip_entry_that_climbs_out_is_refused_and_nothing_lands_outside() {
        let docs = scratch("zip-slip");
        let bytes = zip_of(&[
            ("../evil.txt", b"x"),
            ("ok/../../evil2.txt", b"x"),
            ("/etc/evil3", b"x"),
            ("C:/evil4.txt", b"x"),
            ("..\\evil5.txt", b"x"),
            ("fine.txt", b"y"),
        ]);
        let u = unpack_zip(&docs, "slip.zip", &bytes).unwrap();
        assert_eq!(u.files.len(), 1);
        assert_eq!(u.files[0].path, "fine.txt");
        assert_eq!(u.skipped.len(), 5, "{:?}", u.skipped);
        assert!(
            u.skipped
                .iter()
                .all(|s| s.why == "path leads outside the folder")
        );
        // The keep refuses such a folder too, whoever asks.
        for sub in ["..", "a/../..", "/abs", "a/.hidden"] {
            assert!(
                keep_in_project_at(&docs, sub, "x.txt", "text/plain", b"x").is_err(),
                "{sub}"
            );
        }
        assert!(!docs.parent().unwrap().join("evil.txt").exists());
        let _ = std::fs::remove_dir_all(docs);
    }

    #[test]
    fn mac_system_files_and_dot_files_in_a_zip_are_left_out() {
        let docs = scratch("zip-macosx");
        let bytes = zip_of(&[
            ("notes/a.txt", b"a"),
            ("__MACOSX/notes/._a.txt", b"fork"),
            ("notes/.DS_Store", b"ds"),
            (".env", b"SECRET"),
            (".git/config", b"cfg"),
        ]);
        let u = unpack_zip(&docs, "notes.zip", &bytes).unwrap();
        let paths: Vec<_> = u.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["notes/a.txt"]);
        assert_eq!(u.skipped.len(), 4);
        assert!(u.skipped.iter().all(|s| s.why == "system file"));
        let _ = std::fs::remove_dir_all(docs);
    }

    #[test]
    fn a_zip_whose_name_is_taken_unpacks_into_a_numbered_sibling() {
        let docs = scratch("zip-clash");
        let bytes = zip_of(&[("a.txt", b"one")]);
        std::fs::create_dir_all(docs.join("files/report")).unwrap();
        std::fs::write(docs.join("files/report/a.txt"), b"mine").unwrap();
        // A plain file of that name counts too.
        std::fs::write(docs.join("files/report (2)"), b"file").unwrap();
        let u = unpack_zip(&docs, "report.ZIP", &bytes).unwrap();
        assert_eq!(u.folder, "report (3)");
        keep_in_project_at(&docs, &u.folder, "a.txt", "text/plain", b"one").unwrap();
        assert_eq!(
            std::fs::read(docs.join("files/report/a.txt")).unwrap(),
            b"mine"
        );
        assert_eq!(
            std::fs::read(docs.join("files/report (3)/a.txt")).unwrap(),
            b"one"
        );
        assert_eq!(zip_folder(&docs, ".zip"), "archive");
        assert_eq!(zip_folder(&docs, "../x/data.tar.zip"), "data.tar");
        assert_eq!(zip_folder(&docs, "résumé"), "résumé");
        assert_eq!(zip_folder(&docs, "Lecture é.zip"), "Lecture é");
        let _ = std::fs::remove_dir_all(docs);
    }

    #[test]
    fn an_empty_zip_unpacks_to_nothing_and_a_corrupt_one_says_so() {
        let docs = scratch("zip-empty");
        let u = unpack_zip(&docs, "empty.zip", &zip_of(&[])).unwrap();
        assert!(u.files.is_empty() && u.skipped.is_empty());
        let only_folders =
            unpack_zip(&docs, "f.zip", &zip_of(&[("a/", b""), ("a/b/", b"")])).unwrap();
        assert!(only_folders.files.is_empty() && only_folders.skipped.is_empty());
        let e = unpack_zip(&docs, "broken.zip", b"PK\x03\x04 not really a zip").unwrap_err();
        assert!(e.starts_with("broken.zip is not a readable zip"), "{e}");
        let mut cut = zip_of(&[("a.txt", b"hello world")]);
        cut.truncate(cut.len() / 2);
        assert!(unpack_zip(&docs, "cut.zip", &cut).is_err());
        // Nothing was written for any of them.
        assert!(!docs.join("files").exists());
        let _ = std::fs::remove_dir_all(docs);
    }

    // ---- item 492: into the folder he points at ----

    fn kept(l: Landing) -> (Kept, Option<String>) {
        match l {
            Landing::Kept { kept, replaced } => (kept, replaced),
            Landing::Taken { rel, .. } => panic!("taken: {rel}"),
        }
    }

    #[test]
    fn a_file_lands_in_the_folder_named_nested_or_top() {
        let docs = scratch("492-into");
        let (a, _) = kept(
            keep_in_folder(
                &docs,
                "people",
                "a.txt",
                "text/plain",
                b"one",
                None,
                OnClash::Ask,
            )
            .unwrap(),
        );
        assert_eq!(a.rel, "people/a.txt");
        assert!(docs.join("people/a.txt").is_file());
        let (b, _) = kept(
            keep_in_folder(
                &docs,
                "files/bundle/src/",
                "b.txt",
                "text/plain",
                b"two",
                None,
                OnClash::Ask,
            )
            .unwrap(),
        );
        assert_eq!(b.rel, "files/bundle/src/b.txt");
        let (c, _) = kept(
            keep_in_folder(
                &docs,
                "",
                "c.txt",
                "text/plain",
                b"three",
                None,
                OnClash::Ask,
            )
            .unwrap(),
        );
        assert_eq!(c.rel, "c.txt");
        let _ = std::fs::remove_dir_all(docs);
    }

    #[test]
    fn a_folder_outside_the_notes_is_refused() {
        let docs = scratch("492-confine");
        for bad in [
            "..",
            "../x",
            "a/../../x",
            "/etc",
            ".trash/notes",
            "people/.hidden",
            "C:/x",
        ] {
            assert!(
                keep_in_folder(&docs, bad, "a.txt", "text/plain", b"x", None, OnClash::Both)
                    .is_err(),
                "{bad} should be refused"
            );
        }
        assert!(!docs.join(".trash").exists());
        // A symlinked folder that leads out is refused too (Unix: a
        // Windows symlink needs Developer Mode or an admin runner).
        #[cfg(unix)]
        {
            let out = scratch("492-outside");
            std::os::unix::fs::symlink(&out, docs.join("link")).unwrap();
            assert!(
                keep_in_folder(
                    &docs,
                    "link",
                    "a.txt",
                    "text/plain",
                    b"x",
                    None,
                    OnClash::Both
                )
                .is_err()
            );
            assert!(std::fs::read_dir(&out).unwrap().next().is_none());
            let _ = std::fs::remove_dir_all(out);
        }
        let _ = std::fs::remove_dir_all(docs);
    }

    #[test]
    fn a_clash_asks_then_keeps_both_or_replaces_to_the_trash() {
        let docs = scratch("492-clash");
        kept(
            keep_in_folder(
                &docs,
                "people",
                "a.txt",
                "text/plain",
                b"old",
                None,
                OnClash::Ask,
            )
            .unwrap(),
        );
        // The same bytes again: no question, the file that is there.
        let (same, _) = kept(
            keep_in_folder(
                &docs,
                "people",
                "a.txt",
                "text/plain",
                b"old",
                None,
                OnClash::Ask,
            )
            .unwrap(),
        );
        assert!(same.already);
        // Other bytes: asked, nothing written.
        let asked = keep_in_folder(
            &docs,
            "people",
            "a.txt",
            "text/plain",
            b"new",
            None,
            OnClash::Ask,
        )
        .unwrap();
        assert_eq!(
            asked,
            Landing::Taken {
                rel: "people/a.txt".into(),
                both: "people/a (2).txt".into()
            }
        );
        assert_eq!(std::fs::read(docs.join("people/a.txt")).unwrap(), b"old");
        // Keep both: the numbered name.
        let (both, _) = kept(
            keep_in_folder(
                &docs,
                "people",
                "a.txt",
                "text/plain",
                b"new",
                None,
                OnClash::Both,
            )
            .unwrap(),
        );
        assert_eq!(both.rel, "people/a (2).txt");
        // Replace: the old one goes to the notes trash, never unlinked.
        let (rep, replaced) = kept(
            keep_in_folder(
                &docs,
                "people",
                "a.txt",
                "text/plain",
                b"newer",
                None,
                OnClash::Replace,
            )
            .unwrap(),
        );
        assert_eq!(rep.rel, "people/a.txt");
        assert_eq!(std::fs::read(docs.join("people/a.txt")).unwrap(), b"newer");
        assert_eq!(replaced.as_deref(), Some("people/a.txt"));
        assert_eq!(
            std::fs::read(docs.join(".trash/notes/people/a.txt")).unwrap(),
            b"old"
        );
        let _ = std::fs::remove_dir_all(docs);
    }

    #[test]
    fn a_zip_dropped_on_a_folder_gets_a_free_name_there() {
        let docs = scratch("492-zip");
        std::fs::create_dir_all(docs.join("people/bundle")).unwrap();
        assert_eq!(
            zip_folder_in(&docs.join("people"), "bundle.zip"),
            "bundle (2)"
        );
        assert_eq!(zip_folder_in(&docs.join("other"), "bundle.zip"), "bundle");
        let _ = std::fs::remove_dir_all(docs);
    }

    #[test]
    fn the_clash_word_parses() {
        assert_eq!(OnClash::parse(Some("ask")), OnClash::Ask);
        assert_eq!(OnClash::parse(Some("replace")), OnClash::Replace);
        assert_eq!(OnClash::parse(Some("both")), OnClash::Both);
        assert_eq!(OnClash::parse(None), OnClash::Both);
    }
}
