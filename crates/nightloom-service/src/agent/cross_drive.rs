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

/// The binary's flag that enters a driver: `<exe> --cross-drive
/// chatgpt|gemini <json>`.
pub const FLAG: &str = "--cross-drive";

/// The write-mode launch for ChatGPT or Gemini, or why it cannot run.
/// ChatGPT drives `codex app-server` (`untrusted` approvals, a
/// workspace-write sandbox; `cross_drive_codex`); Gemini drives `agy acp`
/// in its `default` mode (`cross_drive_agy`) — both measured 2026-12-14.
pub fn launch_write(
    engine: CrossEngine,
    prompt: &str,
    cwd: &Path,
    exe: &Path,
    t: &crate::tuning::Tuning,
) -> Result<Launch, String> {
    match engine {
        CrossEngine::ChatGpt => super::cross_drive_codex::launch_write(prompt, cwd, exe, t),
        CrossEngine::Gemini => super::cross_drive_agy::launch_write(prompt, cwd, exe, t),
        _ => Err(format!(
            "{} helpers write through Nightloom's hook, not a driver",
            engine.label()
        )),
    }
}

/// The process entry: `args` are the words after [`FLAG`] — the engine
/// word, then the driver's JSON.
pub fn run(args: &[String]) -> std::io::Result<()> {
    match args.first().map(String::as_str) {
        Some(super::cross_drive_codex::ENGINE_WORD) => {
            super::cross_drive_codex::run_drive(&args[1..])
        }
        Some(super::cross_drive_agy::ENGINE_ARG) => super::cross_drive_agy::run_drive(&args[1..]),
        other => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("--cross-drive needs chatgpt or gemini (got {other:?})"),
        )),
    }
}
