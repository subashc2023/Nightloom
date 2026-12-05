//! His message as Antigravity takes it (item 1125 wave 2): the text and its
//! attachments.
//!
//! ACP's `ContentBlock` has `image {mimeType, data}` (`external`:
//! agentclientprotocol.com/protocol/schema, fetched 2026-12-04), offered
//! when `initialize` answers `agentCapabilities.promptCapabilities.image:
//! true`. So an image goes as an image block when the server takes them;
//! otherwise — and for a PDF or any other file — it is saved under the
//! chat's attachments folder and named in the message for the CLI to open
//! with its own tools, as a Codex chat's files are
//! ([`crate::codex::attach`]).
//!
//! Every attachment is saved when the message is prepared: whether the
//! server takes images is known only once it has started.

use std::path::{Path, PathBuf};

use nightloom_core::{DocumentInput, ImageInput};
use serde_json::{Value, json};

use crate::attach::{FileInput, files_note_for, save_chat_files};

/// One message for a Gemini turn, a Send-now or an aside.
#[derive(Debug, Clone, Default)]
pub struct GeminiInput {
    /// What he typed, with the note naming the saved documents and files:
    /// sent and logged.
    pub text: String,
    /// For the log (the transcript's chips) and the image blocks.
    pub images: Vec<ImageInput>,
    pub documents: Vec<DocumentInput>,
    /// The note naming the saved images, added to the text when the server
    /// does not take image blocks. Empty without images.
    pub image_note: String,
    /// Every file [`prepare`](Self::prepare) saved, so a Send-now the turn
    /// refused can take them back ([`discard`](Self::discard)).
    pub saved: Vec<PathBuf>,
    /// Item 1181: what goes to Antigravity instead of `text` — a council's
    /// chair prompt; the log keeps `text` as he typed it.
    pub wire: Option<String>,
    /// Item 1181: a council turn's seats, for the chair's reply.
    pub council: Option<super::council::CouncilTail>,
}

fn image_name(i: usize, media_type: &str) -> String {
    let ext = match media_type {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    };
    format!("image-{}.{ext}", i + 1)
}

impl GeminiInput {
    pub fn text(text: &str) -> Self {
        Self {
            text: text.to_string(),
            ..Self::default()
        }
    }

    /// Save the attachments under `<workspace>/.nightloom/attachments/
    /// <folder>/` and build the message. `Err` when one cannot be saved —
    /// nothing is sent then, and the draft keeps them.
    pub fn prepare(
        workspace: &Path,
        folder: &str,
        text: String,
        images: Vec<ImageInput>,
        documents: Vec<DocumentInput>,
        files: &[FileInput],
    ) -> Result<Self, String> {
        let mut text = text;
        let mut saved = Vec::new();
        let mut image_note = String::new();
        if !images.is_empty() {
            let pictures: Vec<FileInput> = images
                .iter()
                .enumerate()
                .map(|(i, image)| FileInput {
                    name: image_name(i, &image.media_type),
                    data: image.data.clone(),
                    pages: None,
                })
                .collect();
            let paths = save_chat_files(workspace, folder, &pictures)?;
            image_note = files_note_for(&paths, &pictures);
            saved.extend(paths);
        }
        let mut named: Vec<FileInput> = documents
            .iter()
            .map(|d| FileInput {
                name: d.name.clone(),
                data: d.data.clone(),
                pages: None,
            })
            .collect();
        named.extend(files.iter().cloned());
        if !named.is_empty() {
            let paths = save_chat_files(workspace, folder, &named)?;
            let note = files_note_for(&paths, &named);
            saved.extend(paths);
            text = if text.trim().is_empty() {
                note
            } else {
                format!("{text}\n\n{note}")
            };
        }
        Ok(Self {
            text,
            images,
            documents,
            image_note,
            saved,
            ..Self::default()
        })
    }

    /// The `prompt` array of a `session/prompt`: `wire` (the text, or a
    /// re-seed's text carrying it) and the images — as image blocks when
    /// the server takes them (`images_ok`), else named in the text.
    pub fn blocks(&self, wire: &str, images_ok: bool) -> Vec<Value> {
        let mut text = wire.to_string();
        let as_blocks = images_ok && !self.images.is_empty();
        if !as_blocks && !self.image_note.is_empty() {
            text = if text.trim().is_empty() {
                self.image_note.clone()
            } else {
                format!("{text}\n\n{}", self.image_note)
            };
        }
        let mut blocks = Vec::new();
        if !text.is_empty() || !as_blocks {
            blocks.push(json!({ "type": "text", "text": text }));
        }
        if as_blocks {
            blocks.extend(
                self.images
                    .iter()
                    .map(|i| json!({ "type": "image", "mimeType": i.media_type, "data": i.data })),
            );
        }
        blocks
    }

    /// Remove the files a message saved: it was not sent (a Send-now
    /// refused because the reply ended goes again as a normal message,
    /// which saves them itself).
    pub fn discard(saved: &[PathBuf]) {
        for path in saved {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nightloom-1125-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn images_go_as_blocks_when_taken_else_named_and_files_are_always_named() {
        let dir = dir();
        let input = GeminiInput::prepare(
            &dir,
            "chat-1",
            "look".into(),
            vec![ImageInput {
                media_type: "image/jpeg".into(),
                data: "aGVsbG8=".into(),
            }],
            vec![DocumentInput {
                media_type: "application/pdf".into(),
                name: "paper.pdf".into(),
                data: "aGVsbG8=".into(),
            }],
            &[FileInput {
                name: "notes.txt".into(),
                data: "aGVsbG8=".into(),
                pages: None,
            }],
        )
        .unwrap();
        assert!(input.text.starts_with("look\n\n"), "{}", input.text);
        assert!(input.text.contains("paper.pdf") && input.text.contains("notes.txt"));
        assert!(
            !input.text.contains("image-1"),
            "the log's text names no image"
        );
        assert_eq!(input.saved.len(), 3);
        assert!(input.saved.iter().all(|p| p.exists()));

        let taken = input.blocks(&input.text, true);
        assert_eq!(taken.len(), 2);
        assert_eq!(taken[1]["type"], "image");
        assert_eq!(taken[1]["mimeType"], "image/jpeg");
        assert_eq!(taken[1]["data"], "aGVsbG8=");

        let named = input.blocks(&input.text, false);
        assert_eq!(named.len(), 1);
        assert!(named[0]["text"].as_str().unwrap().contains("image-1.jpg"));

        GeminiInput::discard(&input.saved);
        assert!(input.saved.iter().all(|p| !p.exists()));
        // An image alone sends no empty text block; nothing at all sends one.
        let alone = GeminiInput {
            images: input.images.clone(),
            ..GeminiInput::default()
        };
        assert_eq!(alone.blocks("", true).len(), 1);
        assert_eq!(GeminiInput::text("").blocks("", true).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
