//! A model with no price row of its own, said out loud (nightshift item 1129).
//!
//! `claude-fable-5-2` was priced as `claude-fable-5` by prefix for weeks and
//! nobody noticed (item 1128). The table still prices such a model by its
//! nearest row, but now every place that sets `Chat::price` asks [`note`]
//! too: the first time in a launch that a model has no row of its own (or no
//! row at all), one line goes to `<config>/logs/pricing.log` and the caller
//! gets the toast text — two short lines — to show. Never again that launch.

use crate::ProviderKind;
use std::path::PathBuf;

pub const LOG_FILE: &str = "pricing.log";

/// `<config>/logs/pricing.log`, or `None` with no config dir.
pub fn log_path() -> Option<PathBuf> {
    crate::project::config_dir().map(|c| c.join("logs").join(LOG_FILE))
}

/// The toast for `model` the first time this launch it lacks its own price
/// row, after writing one log line for it; `None` otherwise.
pub fn note(kind: ProviderKind, model: &str) -> Option<String> {
    let text = nightloom_providers::pricing::first_notice(kind, model)?;
    if let Some(path) = log_path() {
        let line = format!(
            "{} {kind:?} {model}: {}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            text.replace('\n', " ")
        );
        crate::turn_timing::append(&path, &line);
    }
    Some(text)
}
