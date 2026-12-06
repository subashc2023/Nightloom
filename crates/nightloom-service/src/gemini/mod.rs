//! A fourth engine: Gemini on a Google AI Pro plan through Google's
//! Antigravity CLI (`agy`), nightshift item 1125, wave 1 (2026-12-04).
//!
//! Like [`crate::codex`] this is not a `Provider`: the CLI owns its loop,
//! its tools and its history, and the seam is [`crate::TurnEvent`]. The
//! CLI runs as `agy acp`, an Agent Client Protocol server (JSON-RPC over
//! stdio), on [`crate::codex::Client`] — the transport 1120 left apart
//! for "a second CLI" — with ACP's greeting ([`crate::codex::Handshake`]).
//!
//! - [`engine`]: the turn — start, open or reopen the session, model and
//!   thinking level, stream, approvals, Stop, failures, the log.
//! - [`seed`]: the session follows the log by re-seeding (ACP has no fork
//!   or rewind).
//! - [`aside`]: asides as seeded side sessions.
//! - [`translate`]: ACP's shapes in Nightloom's terms.
//! - [`status`], [`models`]: the Accounts row and the picker's list.
//!
//! Nothing here opens `~/.gemini` or reads the signed-in account; the
//! server's stderr is discarded.
//!
//! The design and what is greyed: nightshift-code
//! `notes/runner-design/1125-usage-pass-2026-12-04.md`.

pub mod aside;
pub mod attach;
pub mod compact;
/// Item 1181: the council on a Gemini chat.
pub mod council;
pub mod engine;
pub mod helpers;
pub mod models;
pub mod seed;
pub mod status;
pub mod steer;
pub mod translate;
/// Item 1182: the Google AI Pro plan's quota (`agy usage --json`).
pub mod usage;

pub use aside::GeminiAsk;
pub use attach::GeminiInput;
pub use engine::{AGENT, GeminiEngine, GeminiLimit, GeminiOutcome, GeminiSpec, is_gemini_chat};
pub use models::GeminiModel;
pub use status::{GeminiStatus, gemini_status};

/// The one line Away refuses a Gemini chat's send with.
pub const PHONE_REFUSAL: &str =
    "This chat runs on Gemini, which Away cannot reach — send it when your Mac is awake.";

/// Why Compact is greyed on a Gemini chat in this build.
pub const COMPACT_GREYED: &str = "Compaction on a Gemini chat comes later — Antigravity compacts by itself when the context is full.";

/// The stand-in CLI for this module's tests: a folder holding an `agy`
/// wrapper that runs `fake_acp_server.py` with that folder as its
/// `FAKE_GEMINI_DIR`.
#[cfg(all(test, unix))]
pub(crate) mod testkit {
    use std::path::PathBuf;

    pub(crate) struct Fake {
        pub dir: PathBuf,
        pub binary: PathBuf,
    }

    impl Fake {
        pub(crate) fn new(scenario: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("nightloom-1125-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let script = concat!(env!("CARGO_MANIFEST_DIR"), "/src/gemini/fake_acp_server.py");
            let binary = dir.join("agy");
            std::fs::write(
                &binary,
                format!(
                    "#!/bin/sh\nFAKE_GEMINI_DIR='{}' exec python3 '{script}' \"$@\"\n",
                    dir.display()
                ),
            )
            .unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
            let fake = Self { dir, binary };
            fake.set(scenario);
            fake
        }

        pub(crate) fn set(&self, scenario: &str) {
            std::fs::write(self.dir.join("scenario"), scenario).unwrap();
        }

        pub(crate) fn flag(&self, name: &str) {
            std::fs::write(self.dir.join(name), "").unwrap();
        }

        pub(crate) fn calls(&self) -> Vec<serde_json::Value> {
            std::fs::read_to_string(self.dir.join("calls.jsonl"))
                .unwrap_or_default()
                .lines()
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect()
        }

        pub(crate) fn requests(&self, method: &str) -> Vec<serde_json::Value> {
            self.calls()
                .into_iter()
                .filter(|c| c["method"] == method)
                .collect()
        }

        pub(crate) fn processes(&self) -> usize {
            self.calls()
                .iter()
                .filter(|c| c.get("pid").is_some())
                .count()
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

#[cfg(all(test, unix))]
mod live_1125;
/// Item 1183: one live helper run, `#[ignore]` and env-gated.
#[cfg(all(test, unix))]
mod live_1183;
#[cfg(all(test, unix))]
mod live_1181;
#[cfg(all(test, unix))]
mod tests;
