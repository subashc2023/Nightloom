//! A third engine: a ChatGPT plan through OpenAI's Codex CLI (nightshift
//! item 1120, 2026-12-03).
//!
//! Like [`crate::agent`] (Claude Code) this is **not** a `Provider`: Codex
//! owns its loop, runs its own tools and keeps its own history, so the seam
//! is [`crate::TurnEvent`] — the stream both shells already render — and the
//! session log is a record of the conversation, continued by the thread id
//! written beside it (`record_agent_session("codex", <thread id>)`).
//!
//! Where Claude Code is one process per turn, Codex is a long-lived
//! `codex app-server` speaking JSON-RPC over stdio; a chat's
//! [`CodexEngine`] keeps one and resumes its thread by id when the process
//! is new (an app restart, a crash, an idle engine let go).
//!
//! # The seam for another CLI
//!
//! His note on the item asks that a second CLI (Gemini, Antigravity) could
//! sit here later. The parts are apart for that:
//!
//! - [`client`] is the transport and knows no Codex method but the
//!   handshake: line-delimited JSON-RPC, requests answered by id, the rest
//!   handed on. Another CLI with a JSON-RPC server reuses it whole.
//! - [`translate`] is Codex's vocabulary in Nightloom's terms (items →
//!   tool rows, usage, error kinds) as pure functions. Another CLI brings
//!   its own file of these.
//! - [`engine`] is the turn: start or resume, stream, approvals, Stop,
//!   failures, the log. Its method names and params are Codex's, and that
//!   is the place a trait would be cut — `start_thread`, `resume_thread`,
//!   `start_turn`, `interrupt`, and "what is this message" — once there is a
//!   second implementation to shape it. None is cut now: with one
//!   implementation it would be a guess.
//! - [`status`] and [`models`] are the Settings → Accounts row and the
//!   picker's list, by the CLI's own commands.
//!
//! # What is read and what is not
//!
//! Nothing here reads, keeps or shows the signed-in account: `codex login
//! status` is read for its exit code alone, the app-server's stderr is
//! discarded, and no code calls `account/read`.

pub mod aside;
pub mod attach;
pub mod client;
pub mod compact;
/// Item 1121 wave 2 (c): the council on a ChatGPT chat.
pub mod council;
pub mod engine;
pub mod helpers;
pub mod limits;
pub mod login;
pub mod models;
pub mod status;
pub mod steer;
pub mod thread_sync;
pub mod translate;

pub use client::{Client, ClientError, ClientInfo, Handshake, Incoming};
pub use engine::{AGENT, CodexEngine, CodexLimit, CodexOutcome, CodexSpec, is_codex_chat};
pub use models::CodexModel;
pub use status::{CodexStatus, codex_status};

/// The one line Away (the server, `serve.rs`) refuses a ChatGPT chat's
/// send and aside with: it has no ChatGPT sign-in, and the chat's Codex
/// thread lives on the Mac. ~~"This chat runs on ChatGPT (Codex), which
/// works on the Mac only for now."~~ — item 1121 wave 2 (d): the phone
/// with the Mac reachable runs a ChatGPT chat as the window does, so the
/// refusal is Away's alone and says so.
pub const PHONE_REFUSAL: &str =
    "This chat runs on ChatGPT, which Away cannot reach — send it when your Mac is awake.";

/// Why removing or restoring one message or one block is refused in a
/// ChatGPT chat (item 1121's contract): everything else follows the log by
/// forking the thread, and a fork can only end a history early.
pub const MIDDLE_REFUSAL: &str =
    "Codex's history can only be cut from its end, so one message in the middle cannot be removed.";

/// Why something is refused in a Codex chat: Codex keeps the history, and
/// this build does not change it there that way.
pub fn not_on_codex(what: &str) -> String {
    format!(
        "cannot {what} in a ChatGPT (Codex) chat yet: Codex keeps its own history, and this log is a record of it"
    )
}

/// The stand-in CLI for this module's tests: a folder holding a `codex`
/// wrapper that runs `fake_app_server.py` with that folder as its
/// `FAKE_CODEX_DIR`.
#[cfg(all(test, unix))]
pub(crate) mod testkit {
    use std::path::PathBuf;

    pub(crate) struct Fake {
        pub dir: PathBuf,
        pub binary: PathBuf,
    }

    impl Fake {
        pub(crate) fn new(scenario: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("nightloom-1120-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let script = concat!(env!("CARGO_MANIFEST_DIR"), "/src/codex/fake_app_server.py");
            let binary = dir.join("codex");
            std::fs::write(
                &binary,
                format!(
                    "#!/bin/sh\nFAKE_CODEX_DIR='{}' exec python3 '{script}' \"$@\"\n",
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

        /// What the next turn does.
        pub(crate) fn set(&self, scenario: &str) {
            std::fs::write(self.dir.join("scenario"), scenario).unwrap();
        }

        /// Every line the fake logged: the messages it received, a
        /// `{"pid"}` per process, a `{"decision"}` per approval answered.
        pub(crate) fn calls(&self) -> Vec<serde_json::Value> {
            std::fs::read_to_string(self.dir.join("calls.jsonl"))
                .unwrap_or_default()
                .lines()
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect()
        }

        /// The requests it got for `method`, in order.
        pub(crate) fn requests(&self, method: &str) -> Vec<serde_json::Value> {
            self.calls()
                .into_iter()
                .filter(|c| c["method"] == method)
                .collect()
        }

        /// How many app-server processes have started.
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
mod tests_1121;

#[cfg(all(test, unix))]
mod tests_1121c;

/// Item 1323c: Nightloom's own MCP servers reach a thread's first turn.
#[cfg(all(test, unix))]
mod tests_1323c;

/// Item 1121: live runs on his login, `#[ignore]` and env-gated.
#[cfg(all(test, unix))]
mod live_1121;

/// Item 1183: one live helper run, `#[ignore]` and env-gated.
#[cfg(all(test, unix))]
mod live_1183;

/// Item 1120's pin: a Codex thread id must never reach `claude --resume`.
#[cfg(test)]
mod claude_resume_pin {
    use std::path::{Path, PathBuf};

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Every reader of a chat's recorded agent session, in the service and
    /// the desktop shell, names the engine it wants within a few lines —
    /// `AGENT` (Claude Code's, outside this module) or the literal. A
    /// reader that takes whatever id is there would hand a Codex thread id
    /// to the Claude CLI. Test code is not read: a file is cut at its
    /// first `#[cfg(test)]` / `#[cfg(all(test`, and test files are skipped.
    ///
    /// If this fails on a new reader: filter it on the agent name, or, if
    /// it truly wants any engine's id, say so on the line with
    /// `any-engine:` and a reason.
    #[test]
    fn every_reader_of_the_agent_session_names_its_engine() {
        let service = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let desktop =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src-tauri/src");
        assert!(desktop.is_dir(), "the desktop shell's source moved");
        let mut files = Vec::new();
        rust_files(&service, &mut files);
        rust_files(&desktop, &mut files);
        let mut readers = 0;
        let mut unnamed = Vec::new();
        for file in files {
            // `/` on every OS: Windows paths use `\`, and the skips below
            // name folders by `/` (item 1163: Windows CI flagged src\codex\).
            let shown = file.display().to_string().replace('\\', "/");
            // This module reads its own engine's id (`engine::thread_of`).
            if shown.contains("/src/codex/")
                || shown.contains("/tests/")
                || shown.ends_with("tests.rs")
            {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            let lines: Vec<&str> = text
                .lines()
                .take_while(|l| {
                    let l = l.trim_start();
                    !(l.starts_with("#[cfg(test)]") || l.starts_with("#[cfg(all(test"))
                })
                .collect();
            for (i, line) in lines.iter().enumerate() {
                let reads = line.contains(".agent_session()")
                    || line.contains("SessionEvent::AgentSession {");
                if !reads || line.trim_start().starts_with("//") {
                    continue;
                }
                readers += 1;
                let near = lines[i..lines.len().min(i + 5)].join("\n");
                let named = near.contains("AGENT")
                    || near.contains("\"claude-code\"")
                    || near.contains("any-engine:");
                if !named {
                    unnamed.push(format!("{shown}:{}", i + 1));
                }
            }
        }
        assert!(
            readers >= 10,
            "only {readers} readers found — the scan no longer sees them"
        );
        assert!(
            unnamed.is_empty(),
            "these read a chat's agent session without naming the engine: {unnamed:?}"
        );
    }
}
