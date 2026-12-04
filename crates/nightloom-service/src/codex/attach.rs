//! His message as Codex takes it (item 1121): the text, and its
//! attachments. The schema's `UserInput` (`external`, Codex 0.173.0) has
//! `text {text}`, `image {url}` and `localImage {path}` and no document
//! form, so an image is saved in the chat's folder and sent as a
//! `localImage`, and a PDF or any other file is saved there and named in
//! the message for Codex to open with its tools — as the Claude Code
//! engine's files are (`crate::attach::save_chat_files`).

use std::path::Path;

use nightloom_core::{DocumentInput, ImageInput};
use serde_json::{Value, json};

use crate::attach::{FileInput, files_note_for, save_chat_files};

/// One message for a Codex turn.
#[derive(Debug, Clone, Default)]
pub struct CodexInput {
    /// What he typed, with the note naming the saved files: sent and logged.
    pub text: String,
    /// The `UserInput` items after the text (the images).
    pub items: Vec<Value>,
    /// For the log, so the transcript shows the chips.
    pub images: Vec<ImageInput>,
    pub documents: Vec<DocumentInput>,
    /// The files [`prepare`](Self::prepare) saved, so a Send-now the turn
    /// refused can take them back ([`discard`](Self::discard)).
    pub saved: Vec<std::path::PathBuf>,
    /// Item 1121 wave 2 (c): what goes to Codex instead of `text` — a
    /// council's chair prompt; the log keeps `text` as he typed it.
    pub wire: Option<String>,
    /// Item 1121 wave 2 (c): a council turn's seats, for the chair's reply.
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

impl CodexInput {
    pub fn text(text: &str) -> Self {
        Self {
            text: text.to_string(),
            ..Self::default()
        }
    }

    /// The turn's `input` array.
    pub fn user_input(&self) -> Vec<Value> {
        let mut input = Vec::new();
        let text = self.wire.as_deref().unwrap_or(&self.text);
        if !text.is_empty() || self.items.is_empty() {
            input.push(json!({ "type": "text", "text": text }));
        }
        input.extend(self.items.iter().cloned());
        input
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
        let pictures: Vec<FileInput> = images
            .iter()
            .enumerate()
            .map(|(i, image)| FileInput {
                name: image_name(i, &image.media_type),
                data: image.data.clone(),
                pages: None,
            })
            .collect();
        let mut saved = save_chat_files(workspace, folder, &pictures)?;
        let items = saved
            .iter()
            .map(|path| json!({ "type": "localImage", "path": path.to_string_lossy() }))
            .collect();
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
            items,
            images,
            documents,
            saved,
            ..Self::default()
        })
    }

    /// Remove the files a message saved (its `saved`): it was not sent (1121 review,
    /// finding 11 — a Send-now refused because the reply had ended goes
    /// again as a normal message, which saves them itself).
    pub fn discard(saved: &[std::path::PathBuf]) {
        for path in saved {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_go_as_local_images_and_files_are_saved_and_named() {
        let dir = std::env::temp_dir().join(format!("nightloom-1121-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = CodexInput::prepare(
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
        let sent = input.user_input();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0]["type"], "text");
        let text = sent[0]["text"].as_str().unwrap();
        assert!(text.starts_with("look\n\n"), "{text}");
        assert!(
            text.contains("paper.pdf") && text.contains("notes.txt"),
            "{text}"
        );
        assert_eq!(sent[1]["type"], "localImage");
        let path = std::path::PathBuf::from(sent[1]["path"].as_str().unwrap());
        assert!(path.ends_with("image-1.jpg"), "{}", path.display());
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
        assert_eq!(input.images.len(), 1);
        assert_eq!(input.documents.len(), 1);
        // An image alone sends no empty text item.
        let alone = CodexInput {
            items: vec![json!({ "type": "localImage", "path": "/x.png" })],
            ..CodexInput::default()
        };
        assert_eq!(alone.user_input().len(), 1);
        assert_eq!(CodexInput::text("").user_input().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
