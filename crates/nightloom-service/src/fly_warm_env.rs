//! What a warm kit must carry beyond the session file so the away
//! server's ping sends the Mac's request (nightshift item 1063b; T1's
//! five points in `1053-keep-warm-from-fly-2026-11-30.md`): his Claude
//! Code config files, and a recorded stub for every MCP server the chat
//! loads, with the ping's command line rewritten to run the stubs.
//!
//! [`prepare`] is the Mac's half; `nightloom mcp-stub` replays a
//! recording on the server. Until [`prepare`] answers `Ok`, a kit goes up
//! with `env_ready: false` and the server never pings it
//! ([`crate::fly_warm_server`]'s guard).

use crate::agent::fork::ForkSpec;
use crate::fly_warm::KitFile;
use std::path::{Path, PathBuf};

/// The extra files of a kit and the stubbed command line.
#[derive(Debug, Clone, Default)]
pub struct Env {
    /// Each file with where it is on the Mac.
    pub files: Vec<(KitFile, PathBuf)>,
    /// The ping's argv with every MCP server a stub
    /// ([`crate::fly_warm::STUBS_SLOT`] for the recordings' folder).
    pub fly_argv: Vec<String>,
}

/// The config files and stubs for a ping of `command`, run from `home`.
/// `scratch` is a folder of the app's the recordings may be written to.
/// `Err` says why the server could not send the Mac's request for this
/// chat; the kit then goes up unarmed.
pub fn prepare(_home: &Path, _command: &ForkSpec, _scratch: &Path) -> Result<Env, String> {
    Err("the config files and MCP stubs are not built yet (item 1063b)".into())
}
