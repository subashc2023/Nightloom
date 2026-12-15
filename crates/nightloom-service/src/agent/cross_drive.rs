//! Write-mode drivers for the helpers whose one-shot CLIs cannot ask for
//! approval (nightshift item 1216, slice 3, 2026-12-14): ChatGPT (Codex)
//! and Gemini (Antigravity).
//!
//! Contract with [`super::cross`]: [`launch_write`] returns a [`Launch`]
//! whose process prints, on stdout, the same stream the read-only helper
//! prints (`codex exec --json`'s lines for ChatGPT, `agy -p --output-format
//! stream-json`'s for Gemini), so the runner's tally, report and the
//! chat's live rows (`cross_tail`) read it unchanged; and whose every edit
//! or command first waits on [`super::cross_gate::ask`] in the gate folder
//! the run hands it in [`super::cross::GATE_ENV`]. An engine that cannot
//! route an approval refuses write mode in words — never auto-approves.

use std::path::Path;

use super::cross::{CrossEngine, Launch};

/// The write-mode launch for ChatGPT or Gemini, or why it cannot run.
pub fn launch_write(
    engine: CrossEngine,
    _prompt: &str,
    _cwd: &Path,
    _exe: &Path,
    _t: &crate::tuning::Tuning,
) -> Result<Launch, String> {
    Err(format!(
        "write mode is not available for {} helpers yet (its approvals cannot reach Nightloom's \
         card); call it in read mode, or use a claude or openrouter helper to edit",
        engine.label()
    ))
}
