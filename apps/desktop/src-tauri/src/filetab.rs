//! A file as a tab (nightshift backlog 161, 2026-09-25): the file card's
//! *Open* under a reply shows the file inside Nightloom instead of handing
//! it to the OS. This module decides whether a path may be read for a card
//! and reads it as the pane will draw it.
//!
//! **Which files.** A card's path is the model's choice, so the read is
//! confined (backlog 161's Not-to-do): a file inside the chat's permitted
//! trees — the project's folder, the chat's own folder, the extra folders,
//! the vault — measured by [`Root::resolve`], the same two checks (lexical
//! and real, symlinks included) every file tool is held to; **or** a file
//! this chat's own tools wrote, known from its log, even outside those
//! trees (guess pass 2026-09-25, question 17: yes — his own example,
//! `acepaper.txt`, was a temp file a subagent wrote). Everything else is
//! refused in words that name Reveal. A written file is read only when the
//! path is not a symlink now and lands where the tool wrote it, so a link
//! swapped in afterwards cannot turn "the chat wrote this" into a read of
//! something it did not write.
//!
//! **What it is.** Images and PDFs come back as base64 for 145's viewer;
//! Markdown and any other UTF-8 text as text; anything else as `other`,
//! for the card to fall back to the system's opener.

use base64::Engine as _;
use nightloom_core::{ContentBlock, SessionEvent};
use nightloom_service::tools::Root;
use serde::Serialize;
use std::path::{Component, Path, PathBuf};

/// The largest text shown in a tab; past it the card says so.
const MAX_TEXT: u64 = 4 * 1024 * 1024;
/// The largest image or PDF shown in a tab.
const MAX_BINARY: u64 = 32 * 1024 * 1024;

/// The tools whose calls write a file, on either engine: the CLI's
/// (`Write`, `Edit`, `MultiEdit`, `NotebookEdit`) and Nightloom's own
/// (`write_file`, `edit_file`).
const WRITERS: &[&str] = &[
    "Write",
    "Edit",
    "MultiEdit",
    "NotebookEdit",
    "write_file",
    "edit_file",
];

/// Why a path may be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Via {
    /// Inside one of the chat's permitted trees.
    Folder,
    /// Outside them, but one of this chat's own tools wrote it.
    Written,
    /// Chosen by him, not the model: a file opened from the Finder
    /// (backlog 378) or one the model marked for him (backlog 377, confined
    /// to a chat's folder when it was marked).
    Chosen,
}

/// A file as the tab draws it.
#[derive(Debug, Serialize)]
pub struct FileTab {
    pub path: String,
    /// `text`, `markdown`, `image`, `pdf` or `other`.
    pub kind: &'static str,
    pub media_type: String,
    pub size: u64,
    /// The text, for `text` and `markdown`.
    pub text: Option<String>,
    /// Base64 bytes, for `image` and `pdf`.
    pub data: Option<String>,
    pub via: Via,
}

/// The paths this chat's tools wrote, from its log: every writer's call
/// in the chat's own replies, and every writer's row in a subagent's
/// recorded narrative (`agent/record.rs`: `▸ Write /tmp/acepaper.txt`).
/// A relative path is taken against `workspace`; an `@alias/…` path is
/// skipped (the trees it names are checked as trees).
///
/// Only a write that happened counts (review 2026-09-25): a main-thread
/// call whose logged result is not an error — a denied or failed `Write`
/// to a path wrote nothing there — and a subagent row whose `↳` result
/// line is not `error:`. A narrative counts only under an `Agent`/`Task`
/// call this log holds, so reply text that merely starts with the marker
/// grants nothing.
pub fn written_paths(events: &[SessionEvent], workspace: Option<&Path>) -> Vec<PathBuf> {
    let mut ok_results: Vec<&str> = Vec::new();
    let mut agent_calls: Vec<&str> = Vec::new();
    for e in events {
        match e {
            SessionEvent::ToolResult {
                tool_use_id,
                is_error: false,
                ..
            } => ok_results.push(tool_use_id.as_str()),
            SessionEvent::AssistantMessage { blocks, .. } => {
                for b in blocks {
                    if let ContentBlock::ToolUse { id, name, .. } = b
                        && (name == "Agent" || name == "Task")
                    {
                        agent_calls.push(id.as_str());
                    }
                }
            }
            _ => {}
        }
    }
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |raw: &str| {
        let raw = raw.trim();
        if raw.is_empty() || raw.starts_with('@') || raw.ends_with('…') {
            return;
        }
        let p = Path::new(raw);
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else if let Some(w) = workspace {
            w.join(p)
        } else {
            return;
        };
        let full = normalize(&full);
        if !out.contains(&full) {
            out.push(full);
        }
    };
    for e in events {
        let SessionEvent::AssistantMessage { blocks, .. } = e else {
            continue;
        };
        for b in blocks {
            match b {
                ContentBlock::ToolUse {
                    id, name, input, ..
                } if WRITERS.contains(&name.as_str()) && ok_results.contains(&id.as_str()) => {
                    for key in ["file_path", "notebook_path", "path"] {
                        if let Some(v) = input.get(key).and_then(|v| v.as_str()) {
                            push(v);
                            break;
                        }
                    }
                }
                ContentBlock::Text { text } if text.starts_with("<subagent parent=\"") => {
                    let parent = text["<subagent parent=\"".len()..]
                        .split('"')
                        .next()
                        .unwrap_or("");
                    if !agent_calls.contains(&parent) {
                        continue;
                    }
                    // Calls and results pair in order (`agent/record.rs`
                    // writes each result's line as it lands): a row waits
                    // for its `↳` line; `Some(path)` for a writer's row.
                    let mut waiting: std::collections::VecDeque<Option<&str>> =
                        std::collections::VecDeque::new();
                    for line in text.lines() {
                        if let Some(result) = line.strip_prefix("  ↳ ") {
                            // The pop is the pairing, error or not.
                            if let Some(Some(path)) = waiting.pop_front()
                                && !result.starts_with("error: ")
                            {
                                push(path);
                            }
                            continue;
                        }
                        let Some(rest) = line.strip_prefix("▸ ") else {
                            continue;
                        };
                        let Some((name, args)) = rest.split_once(' ') else {
                            waiting.push_back(None);
                            continue;
                        };
                        // The row is the call's input values joined by ` · `,
                        // `file_path` first (`compact_input`).
                        waiting.push_back(
                            WRITERS
                                .contains(&name)
                                .then(|| args.split(" · ").next().unwrap_or("")),
                        );
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// Whether `target` may be read for a card, and why; the refusal is the
/// sentence the card shows.
pub fn permitted(target: &Path, trees: &[PathBuf], written: &[PathBuf]) -> Result<Via, String> {
    if !target.is_absolute() {
        return Err(format!("{} is not an absolute path", target.display()));
    }
    let shown = target.to_string_lossy();
    for tree in trees {
        if Root::new(tree.clone()).resolve(&shown).is_ok() {
            return Ok(Via::Folder);
        }
    }
    let norm = normalize(target);
    let is_link = std::fs::symlink_metadata(&norm).is_ok_and(|m| m.file_type().is_symlink());
    // `read` opens `target` itself, where a `..` after a linked directory
    // climbs from the link's target, not from where `normalize` says
    // (review 2026-09-25) — so a written file is read only by a plain path.
    let climbs = target.components().any(|c| c == Component::ParentDir);
    if !is_link && !climbs && written.iter().any(|w| same_place(w, &norm)) {
        return Ok(Via::Written);
    }
    Err(format!(
        "{} is outside this chat's folders and no tool of this chat wrote it — \
         Nightloom does not read it; Reveal shows it in the Finder",
        target.display()
    ))
}

/// Two paths naming the same place: equal once `.`/`..` are resolved, or
/// equal once each parent directory is canonicalized (macOS's `/tmp` is
/// `/private/tmp`). The file name itself is never followed.
fn same_place(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let (Some(an), Some(bn)) = (a.file_name(), b.file_name()) else {
        return false;
    };
    if an != bn {
        return false;
    }
    match (
        a.parent().and_then(|p| p.canonicalize().ok()),
        b.parent().and_then(|p| p.canonicalize().ok()),
    ) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// `.` and `..` resolved without the filesystem.
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// What a file is, by extension: `(kind, media type)`; `None` when the
/// bytes decide (text or not).
fn kind_by_ext(path: &Path) -> Option<(&'static str, &'static str)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())?;
    Some(match ext.as_str() {
        "png" => ("image", "image/png"),
        "jpg" | "jpeg" => ("image", "image/jpeg"),
        "gif" => ("image", "image/gif"),
        "webp" => ("image", "image/webp"),
        "bmp" => ("image", "image/bmp"),
        "svg" => ("image", "image/svg+xml"),
        "pdf" => ("pdf", "application/pdf"),
        "md" | "markdown" => ("markdown", "text/markdown"),
        // Item 819: text, drawn as a sandboxed page (`HtmlPage.svelte`).
        "html" | "htm" => ("html", "text/html"),
        _ => return None,
    })
}

/// Read a permitted file as the tab draws it.
/// A folder as Open sees it (item 1221): `other`, which goes to its own
/// application — the Finder. Nothing is read.
pub fn folder(target: &Path) -> FileTab {
    FileTab {
        path: target.to_string_lossy().into_owned(),
        kind: "other",
        media_type: "inode/directory".into(),
        size: 0,
        text: None,
        data: None,
        via: Via::Chosen,
    }
}

pub fn read(target: &Path, via: Via) -> Result<FileTab, String> {
    let meta = std::fs::metadata(target)
        .map_err(|_| format!("{} is no longer there", target.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", target.display()));
    }
    let size = meta.len();
    let path = target.to_string_lossy().into_owned();
    let too_big = |limit: u64| {
        format!(
            "{} is {} MB — larger than a tab shows ({} MB); Reveal shows it in the Finder",
            target.display(),
            size / (1024 * 1024),
            limit / (1024 * 1024)
        )
    };
    match kind_by_ext(target) {
        Some((kind @ ("image" | "pdf"), media)) => {
            if size > MAX_BINARY {
                return Err(too_big(MAX_BINARY));
            }
            let bytes = std::fs::read(target).map_err(|e| e.to_string())?;
            Ok(FileTab {
                path,
                kind,
                media_type: media.into(),
                size,
                text: None,
                data: Some(base64::engine::general_purpose::STANDARD.encode(bytes)),
                via,
            })
        }
        by_ext => {
            if size > MAX_TEXT {
                return Err(too_big(MAX_TEXT));
            }
            let bytes = std::fs::read(target).map_err(|e| e.to_string())?;
            let text = if bytes.iter().take(8192).any(|b| *b == 0) {
                None
            } else {
                String::from_utf8(bytes).ok()
            };
            Ok(match (text, by_ext) {
                (Some(text), Some((kind, media))) => FileTab {
                    path,
                    kind,
                    media_type: media.into(),
                    size,
                    text: Some(text),
                    data: None,
                    via,
                },
                (Some(text), None) => FileTab {
                    path,
                    kind: "text",
                    media_type: "text/plain".into(),
                    size,
                    text: Some(text),
                    data: None,
                    via,
                },
                (None, _) => FileTab {
                    path,
                    kind: "other",
                    media_type: "application/octet-stream".into(),
                    size,
                    text: None,
                    data: None,
                    via,
                },
            })
        }
    }
}

/// A file that is not text, for the note view (nightshift backlog 307): an
/// image or a PDF read as [`read`] reads it, anything else — a `.pptx`, a
/// zip — as `other` with its size and no bytes read at all, so a 15 MB deck
/// gets the Open / Reveal card rather than a "too large" refusal. A PDF past
/// the tab's limit gets the same card.
pub fn read_not_text(target: &Path) -> Result<FileTab, String> {
    if let Some(("image" | "pdf", _)) = kind_by_ext(target)
        && let Ok(tab) = read(target, Via::Folder)
    {
        return Ok(tab);
    }
    let meta = std::fs::metadata(target)
        .map_err(|_| format!("{} is no longer there", target.display()))?;
    Ok(FileTab {
        path: target.to_string_lossy().into_owned(),
        kind: "other",
        media_type: "application/octet-stream".into(),
        size: meta.len(),
        text: None,
        data: None,
        via: Via::Folder,
    })
}

/// The largest image drawn inside a reply (item 820); past it the strip
/// says the size and the card's Open/Reveal still work.
pub const MAX_REPLY_IMAGE: u64 = 16 * 1024 * 1024;
/// The largest video played inside a reply (item 820).
pub const MAX_REPLY_VIDEO: u64 = 32 * 1024 * 1024;

/// A picture or a video a reply names, by extension (item 820): `(kind,
/// media type)` with kind `image` or `video`; `None` for anything else.
pub fn media_kind(path: &Path) -> Option<(&'static str, &'static str)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())?;
    Some(match ext.as_str() {
        "mp4" | "m4v" => ("video", "video/mp4"),
        "mov" => ("video", "video/quicktime"),
        "webm" => ("video", "video/webm"),
        _ => match kind_by_ext(path) {
            Some(("image", media)) => ("image", media),
            _ => return None,
        },
    })
}

/// The system's temp folders (item 820): where a script a chat runs —
/// matplotlib's `savefig`, a render — usually saves, and which no Write
/// call records. Read only for a picture or a video drawn in a reply.
pub fn temp_trees() -> Vec<PathBuf> {
    let mut out = vec![PathBuf::from("/tmp"), PathBuf::from("/private/tmp")];
    let t = std::env::temp_dir();
    if !out.contains(&t) {
        out.push(t);
    }
    out
}

/// A picture or a video as a reply draws it (item 820).
#[derive(Debug, Serialize)]
pub struct ReplyMedia {
    pub path: String,
    /// `image` or `video`.
    pub kind: &'static str,
    pub media_type: String,
    pub size: u64,
    /// Base64 bytes; `None` when the file is past the reply's limit.
    pub data: Option<String>,
}

/// Whether `target` may be drawn in a reply: what a tab may read, or a
/// picture or a video under a temp folder. Anything not a picture or a
/// video is refused here whatever its folder.
pub fn media_permitted(
    target: &Path,
    trees: &[PathBuf],
    written: &[PathBuf],
) -> Result<Via, String> {
    if media_kind(target).is_none() {
        return Err(format!("{} is not a picture or a video", target.display()));
    }
    match permitted(target, trees, written) {
        Ok(v) => Ok(v),
        Err(e) => {
            let shown = target.to_string_lossy();
            let in_temp = temp_trees()
                .into_iter()
                .any(|t| Root::new(t).resolve(&shown).is_ok());
            if in_temp { Ok(Via::Folder) } else { Err(e) }
        }
    }
}

/// Read a permitted picture or video for a reply (item 820).
pub fn read_media(target: &Path) -> Result<ReplyMedia, String> {
    let Some((kind, media)) = media_kind(target) else {
        return Err(format!("{} is not a picture or a video", target.display()));
    };
    let meta = std::fs::metadata(target)
        .map_err(|_| format!("{} is no longer on disk", target.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", target.display()));
    }
    let size = meta.len();
    let limit = if kind == "video" {
        MAX_REPLY_VIDEO
    } else {
        MAX_REPLY_IMAGE
    };
    let data = if size > limit {
        None
    } else {
        let bytes = std::fs::read(target).map_err(|e| e.to_string())?;
        Some(base64::engine::general_purpose::STANDARD.encode(bytes))
    };
    Ok(ReplyMedia {
        path: target.to_string_lossy().into_owned(),
        kind,
        media_type: media.into(),
        size,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_reads_pictures_and_video_only() {
        assert_eq!(
            media_kind(Path::new("/x/plot.PNG")),
            Some(("image", "image/png"))
        );
        assert_eq!(
            media_kind(Path::new("/x/a.svg")),
            Some(("image", "image/svg+xml"))
        );
        assert_eq!(
            media_kind(Path::new("/x/clip.mp4")),
            Some(("video", "video/mp4"))
        );
        assert_eq!(media_kind(Path::new("/x/notes.md")), None);
        assert_eq!(media_kind(Path::new("/x/a.pdf")), None);
        assert!(media_permitted(Path::new("/tmp/secret.txt"), &[], &[]).is_err());
    }

    #[test]
    fn a_picture_in_a_temp_folder_is_drawn_and_one_elsewhere_is_not() {
        let dir = scratch("media");
        let png = dir.join("plot.png");
        std::fs::write(&png, [0x89, b'P', b'N', b'G']).unwrap();
        // `scratch` is under the temp folder: allowed with no trees.
        assert_eq!(media_permitted(&png, &[], &[]), Ok(Via::Folder));
        let m = read_media(&png).unwrap();
        assert_eq!((m.kind, m.media_type.as_str()), ("image", "image/png"));
        assert_eq!(m.data.as_deref(), Some("iVBORw=="));
        // A picture outside every tree and every temp folder is refused.
        assert!(media_permitted(Path::new("/Users/nobody/Pictures/a.png"), &[], &[]).is_err());
        std::fs::remove_file(&png).unwrap();
        assert!(read_media(&png).unwrap_err().contains("no longer on disk"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A reply as the log line reads, so the test needs no clock type.
    fn reply(blocks: Vec<serde_json::Value>) -> SessionEvent {
        serde_json::from_value(serde_json::json!({
            "event": "assistant_message",
            "model": "m",
            "blocks": blocks,
            "stop_reason": null,
            "usage": {"input_tokens": 0, "output_tokens": 0},
            "at": "2026-09-25T00:00:00Z",
        }))
        .unwrap()
    }

    fn call(id: &str, name: &str, input: serde_json::Value) -> serde_json::Value {
        serde_json::json!({"type": "tool_use", "id": id, "name": name, "input": input})
    }

    /// A call's logged result.
    fn result(id: &str, is_error: bool) -> SessionEvent {
        serde_json::from_value(serde_json::json!({
            "event": "tool_result",
            "tool_use_id": id,
            "name": "n",
            "content": "c",
            "is_error": is_error,
            "at": "2026-09-25T00:00:00Z",
        }))
        .unwrap()
    }

    /// A fresh scratch directory for one test.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nightloom-filetab-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_log_names_what_the_chats_tools_wrote_its_subagents_included() {
        let events = vec![
            reply(vec![
                call(
                    "w1",
                    "Write",
                    serde_json::json!({"file_path": "/tmp/a.txt", "content": "x"}),
                ),
                call("r1", "Read", serde_json::json!({"file_path": "/etc/hosts"})),
                call(
                    "w2",
                    "write_file",
                    serde_json::json!({"path": "notes/b.md", "content": "x"}),
                ),
                call("w3", "edit_file", serde_json::json!({"path": "@kb/c.md"})),
                call(
                    "w4",
                    "Write",
                    serde_json::json!({"file_path": "/Users/s/.ssh/denied", "content": "x"}),
                ),
                call(
                    "w5",
                    "Write",
                    serde_json::json!({"file_path": "/tmp/unanswered"}),
                ),
                call("p", "Agent", serde_json::json!({"description": "d"})),
                serde_json::json!({
                    "type": "text",
                    "text": "<subagent parent=\"p\">\n▸ Read /etc/passwd\n▸ Write /etc/refused\n  ↳ root: x\n  ↳ error: denied\n▸ Write /tmp/acepaper.txt\n  ↳ ok\n</subagent>",
                }),
            ]),
            result("w1", false),
            result("r1", false),
            result("w2", false),
            result("w3", false),
            result("w4", true),
            result("p", false),
        ];
        let got = written_paths(&events, Some(Path::new("/w")));
        assert_eq!(
            got,
            vec![
                PathBuf::from("/tmp/a.txt"),
                PathBuf::from("/w/notes/b.md"),
                PathBuf::from("/tmp/acepaper.txt"),
            ]
        );
        // Reply text shaped like a narrative, under no Agent call, grants
        // nothing.
        let forged = vec![reply(vec![serde_json::json!({
            "type": "text",
            "text": "<subagent parent=\"x\">\n▸ Write /Users/s/.ssh/id_ed25519\n  ↳ ok\n</subagent>",
        })])];
        assert!(written_paths(&forged, None).is_empty());
    }

    #[test]
    fn a_written_file_is_not_read_through_a_climb() {
        let dir = scratch("climb");
        let wrote = dir.join("acepaper.txt");
        std::fs::write(&wrote, "x").unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let written = vec![wrote.clone()];
        assert_eq!(permitted(&wrote, &[], &written), Ok(Via::Written));
        assert!(permitted(&dir.join("sub/../acepaper.txt"), &[], &written).is_err());
    }

    #[test]
    fn a_path_inside_the_trees_or_written_reads_and_anything_else_is_refused_in_words() {
        let dir = scratch("permit");
        let tree = dir.join("proj");
        let outside = dir.join("elsewhere");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let inside = tree.join("a.txt");
        let wrote = outside.join("acepaper.txt");
        let other = outside.join("secret.txt");
        for p in [&inside, &wrote, &other] {
            std::fs::write(p, "hello").unwrap();
        }
        let trees = vec![tree.clone()];
        let written = vec![wrote.clone()];
        assert_eq!(permitted(&inside, &trees, &written), Ok(Via::Folder));
        assert_eq!(permitted(&wrote, &trees, &written), Ok(Via::Written));
        let refused = permitted(&other, &trees, &written).unwrap_err();
        assert!(refused.contains("outside this chat's folders"), "{refused}");
        assert!(refused.contains("Reveal"), "{refused}");
        // A `..` out of the tree is judged where it lands.
        let climb = tree.join("../elsewhere/secret.txt");
        assert!(permitted(&climb, &trees, &written).is_err());
        // Relative paths are never read.
        assert!(permitted(Path::new("a.txt"), &trees, &written).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_swapped_in_where_the_chat_wrote_is_not_read_and_a_link_out_of_a_tree_neither() {
        let dir = scratch("links");
        let tree = dir.join("proj");
        let outside = dir.join("elsewhere");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let secret = outside.join("secret.txt");
        std::fs::write(&secret, "s").unwrap();
        let wrote = outside.join("acepaper.txt");
        std::os::unix::fs::symlink(&secret, &wrote).unwrap();
        assert!(
            permitted(
                &wrote,
                std::slice::from_ref(&tree),
                std::slice::from_ref(&wrote)
            )
            .is_err()
        );
        let link_in_tree = tree.join("link.txt");
        std::os::unix::fs::symlink(&secret, &link_in_tree).unwrap();
        assert!(permitted(&link_in_tree, &[tree], &[]).is_err());
    }

    /// Backlog 307: a note that is not text — a PDF draws with its bytes, a
    /// deck comes back as `other` with its size and no bytes read.
    #[test]
    fn a_note_that_is_not_text_reads_as_media_or_a_card() {
        let dir = scratch("not-text");
        let pdf = dir.join("1.3-assembly.pdf");
        std::fs::write(&pdf, b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n").unwrap();
        let tab = read_not_text(&pdf).unwrap();
        assert_eq!(tab.kind, "pdf");
        assert!(tab.data.is_some());
        let deck = dir.join("1.3-assembly.pptx");
        std::fs::write(&deck, b"PK\x03\x04\x14\x00\x00\x00").unwrap();
        let tab = read_not_text(&deck).unwrap();
        assert_eq!(tab.kind, "other");
        assert_eq!(tab.size, 8);
        assert!(tab.data.is_none() && tab.text.is_none());
        assert!(read_not_text(&dir.join("gone.pdf")).is_err());
    }

    /// Item 819: an `.html` (or `.htm`) file reads as the `html` kind, with
    /// its text, so the tab draws it as a page; it is never a binary card.
    #[test]
    fn an_html_file_reads_as_the_html_kind() {
        let dir = scratch("html");
        let page = dir.join("visuals.html");
        std::fs::write(&page, "<!doctype html><svg><title>x</title></svg>").unwrap();
        let tab = read(&page, Via::Folder).unwrap();
        assert_eq!(tab.kind, "html");
        assert_eq!(tab.media_type, "text/html");
        assert!(tab.text.as_deref().unwrap().starts_with("<!doctype html>"));
        assert!(tab.data.is_none());
        let upper = dir.join("OLD.HTM");
        std::fs::write(&upper, "<p>hi</p>").unwrap();
        assert_eq!(read(&upper, Via::Folder).unwrap().kind, "html");
    }

    #[test]
    fn a_file_reads_as_the_kind_the_tab_draws() {
        let dir = scratch("read");
        let md = dir.join("n.md");
        std::fs::write(&md, "# Title").unwrap();
        let txt = dir.join("a.rs");
        std::fs::write(&txt, "fn main() {}").unwrap();
        let png = dir.join("i.png");
        std::fs::write(&png, [0x89, b'P', b'N', b'G']).unwrap();
        let bin = dir.join("b.bin");
        std::fs::write(&bin, [0u8, 1, 2, 3]).unwrap();
        let m = read(&md, Via::Folder).unwrap();
        assert_eq!((m.kind, m.text.as_deref()), ("markdown", Some("# Title")));
        let t = read(&txt, Via::Folder).unwrap();
        assert_eq!((t.kind, t.media_type.as_str()), ("text", "text/plain"));
        let i = read(&png, Via::Written).unwrap();
        assert_eq!((i.kind, i.data.as_deref()), ("image", Some("iVBORw==")));
        assert_eq!(read(&bin, Via::Folder).unwrap().kind, "other");
        assert!(read(&dir.join("gone.txt"), Via::Folder).is_err());
    }
}
