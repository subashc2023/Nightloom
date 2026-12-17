//! The Mac's practices layer and model instructions, for Away's turns
//! (nightshift item 1352, issue 9).
//!
//! A phone chat on the away server read neither: the practices file lives
//! in the Mac's `~/.claude/practices/nightloom-chat.md` and the model
//! instructions in its `~/.nightloom/models/`, and nothing carried them up,
//! so the Context page's Itemise said "nothing to send" for both while a
//! Mac chat got them. No decision kept them off Away (grep of
//! `blockers/DECIDED.md` and `backlog/DONE.md`, 2026-12-17: only #1011, the
//! subagent rules layer, and #709, the Notes sheet's listing).
//!
//! The Mac sends them whole on every pass over `PUT /api/sync/layers`, a
//! route of its own rather than mirror files: a server from before this
//! refuses a whole manifest that names a path it does not know (item
//! 1315f's lesson), while an unknown route is one 404 that fails nothing.
//! The server keeps them in `<home>/sync/mac-layers.json` (written here
//! only); its turns read them in place, as `mirror/AGENTS.md` is read for
//! the user memory (item 274). Away's prompt hold (`serve_prompt_hold`)
//! keeps a warm chat's prefix until its cache would have died anyway.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file the server keeps the Mac's layers in, under `<home>/sync`.
pub const LAYERS_FILE: &str = "mac-layers.json";

/// The largest body the route takes: the layers are capped text files.
pub const LAYERS_LIMIT: usize = 8 * 1024 * 1024;

/// What the Mac's turns read for these two layers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacLayers {
    /// The practices file's text (`None`: no file, or empty).
    #[serde(default)]
    pub practices: Option<String>,
    /// His Settings switch for the practices layer (`practices-layer.json`).
    #[serde(default = "on")]
    pub practices_on: bool,
    /// Each model's instructions by file name (`opus.md`, the Mac's
    /// `prompt::model_instruction_file`).
    #[serde(default)]
    pub models: BTreeMap<String, String>,
}

fn on() -> bool {
    true
}

impl MacLayers {
    /// The Mac's, from its config dir (`~/.nightloom`) and practices file.
    pub fn collect(config: &Path, practices: Option<&Path>) -> Self {
        let practices = practices
            .and_then(crate::prompt::read_capped)
            .filter(|t| !t.trim().is_empty());
        let mut models = BTreeMap::new();
        if let Ok(dir) = std::fs::read_dir(config.join("models")) {
            for entry in dir.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.ends_with(".md") || name.starts_with('.') {
                    continue;
                }
                if let Some(text) = crate::prompt::read_capped(&entry.path())
                    && !text.trim().is_empty()
                {
                    models.insert(name, text);
                }
            }
        }
        Self {
            practices,
            practices_on: crate::prompt::practices_layer_on_in(config),
            models,
        }
    }

    /// The Mac's model instructions for `model`, if it has a file.
    pub fn model(&self, model: &str) -> Option<&str> {
        let model = model.trim();
        if model.is_empty() {
            return None;
        }
        self.models
            .get(&crate::prompt::model_instruction_file(model))
            .map(String::as_str)
    }

    /// The practices text a turn sends, when the switch is on.
    pub fn practices_text(&self) -> Option<&str> {
        self.practices.as_deref().filter(|_| self.practices_on)
    }
}

/// Where the server keeps them.
pub fn path(state: &Path) -> PathBuf {
    state.join(LAYERS_FILE)
}

/// The Mac's layers as last sent, or `None` (no Mac has sent any: the
/// server's own files, as before).
pub fn read(state: &Path) -> Option<MacLayers> {
    let raw = std::fs::read(path(state)).ok()?;
    serde_json::from_slice(&raw).ok()
}

/// Keep what the Mac sent (atomically: a turn may read it meanwhile).
pub fn write(state: &Path, layers: &MacLayers) -> std::io::Result<()> {
    std::fs::create_dir_all(state)?;
    let tmp = state.join(format!("{LAYERS_FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(layers)?)?;
    std::fs::rename(tmp, path(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let d = std::env::temp_dir().join(format!("nightloom-layers-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_macs_practices_and_model_files_are_collected_and_kept() {
        let config = scratch();
        std::fs::create_dir_all(config.join("models")).unwrap();
        std::fs::write(config.join("models").join("opus.md"), "be brief").unwrap();
        std::fs::write(config.join("models").join("blank.md"), "  \n").unwrap();
        std::fs::write(config.join("models").join("notes.txt"), "no").unwrap();
        let practices = config.join("nightloom-chat.md");
        std::fs::write(&practices, "how he works").unwrap();
        let got = MacLayers::collect(&config, Some(&practices));
        assert_eq!(got.practices.as_deref(), Some("how he works"));
        assert!(got.practices_on);
        assert_eq!(got.models.keys().collect::<Vec<_>>(), vec!["opus.md"]);
        assert_eq!(got.model("opus"), Some("be brief"));
        assert_eq!(got.model("sonnet"), None);

        let state = scratch();
        assert_eq!(read(&state), None);
        write(&state, &got).unwrap();
        assert_eq!(read(&state), Some(got));
    }

    #[test]
    fn his_switch_off_sends_no_practices() {
        let config = scratch();
        crate::prompt::save_practices_layer(&config, false).unwrap();
        let practices = config.join("nightloom-chat.md");
        std::fs::write(&practices, "how he works").unwrap();
        let got = MacLayers::collect(&config, Some(&practices));
        assert!(!got.practices_on);
        assert_eq!(got.practices_text(), None);
    }
}
