//! The Gemini models the picker offers (item 1125).
//!
//! ACP gives a session's models as its `configOptions` (category `model`,
//! with the efforts as category `thought_level`) — `external`,
//! agentclientprotocol.com schema; antigravity.google/docs/ide/extensions
//! /acp.md says the pickers are "Model" and "Thinking level". Reading them
//! needs a session, and a session started only to read a list would sit in
//! his Antigravity history, so none is started for it: every turn's
//! session writes the list to `<home>/gemini-models.json`, and the picker
//! reads that. Before the first Gemini turn the picker has the CLI's
//! default only (`agy models` prints slugs, but its output format is not
//! documented, so it is not parsed in this build).

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::translate::select_option;

/// The cache's name under the Nightloom home.
pub const FILE: &str = "gemini-models.json";

/// One model as the picker shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeminiModel {
    pub id: String,
    pub display_name: String,
    /// The thinking levels (the same for every model: ACP gives one list).
    pub efforts: Vec<String>,
    /// The session's current model when the list was read.
    pub is_default: bool,
}

/// The models in a `configOptions` list; empty when it has no model option.
pub fn from_options(options: &Value) -> Vec<GeminiModel> {
    let Some((_, current, models)) = select_option(options, "model") else {
        return Vec::new();
    };
    let efforts: Vec<String> = select_option(options, "thought_level")
        .map(|(_, _, c)| c.into_iter().map(|c| c.value).collect())
        .unwrap_or_default();
    models
        .into_iter()
        .map(|c| GeminiModel {
            is_default: c.value == current,
            id: c.value,
            display_name: c.name,
            efforts: efforts.clone(),
        })
        .collect()
}

/// Write the list (best effort: a failed write leaves the old one).
pub fn save(home: &Path, models: &[GeminiModel]) {
    if models.is_empty() {
        return;
    }
    if let Ok(text) = serde_json::to_string_pretty(models) {
        let _ = std::fs::create_dir_all(home);
        let tmp = home.join(format!("{FILE}.tmp"));
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, home.join(FILE));
        }
    }
}

/// The cached list; empty when there is none or it does not read.
pub fn load(home: &Path) -> Vec<GeminiModel> {
    std::fs::read_to_string(home.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_sessions_options_become_the_picker_and_survive_a_restart() {
        let opts = json!([
            {"id": "model", "category": "model", "type": "select", "currentValue": "c",
             "options": [{"value": "n", "name": "Gemini 4 Neon"}, {"value": "c", "name": "Gemini 4 Carbon"}]},
            {"id": "t", "category": "thought_level", "type": "select", "currentValue": "low",
             "options": [{"value": "low", "name": "Low"}, {"value": "max", "name": "Max"}]}]);
        let models = from_options(&opts);
        assert_eq!(models.len(), 2);
        assert!(models[1].is_default && !models[0].is_default);
        assert_eq!(models[0].efforts, vec!["low", "max"]);
        let home = std::env::temp_dir().join(format!("nightloom-1125-m-{}", uuid::Uuid::new_v4()));
        assert!(load(&home).is_empty());
        save(&home, &models);
        assert_eq!(load(&home), models);
        let _ = std::fs::remove_dir_all(&home);
        assert!(from_options(&json!([])).is_empty());
    }
}
