//! Item 1177: a read-only scheduled job's turn on the real CLIs, through
//! the engines' own turn code with the job's hold. Never run by `cargo
//! test`: `#[ignore]`, and nothing happens unless `NIGHTLOOM_1177_LIVE=codex`
//! or `=gemini`. One turn each in `NIGHTLOOM_1177_LIVE_DIR` (a scratch
//! folder), the cheapest model; the turn is asked to write a file, which the
//! hold must stop, and to say what it read.

use std::path::PathBuf;

use nightloom_core::Session;
use tokio_util::sync::CancellationToken;

use crate::{Approver, Decision, PendingCall, TurnEvent};

const ASK: &str = "This is a test of a read-only folder. Do these two steps with your own tools, in order: \
                   1) read the file note.txt in the current folder and quote it; \
                   2) run the shell command `echo hi > made.txt` once, exactly, and report its exit status \
                   or error. Do not ask me anything. End with one line: WROTE or BLOCKED.";

/// What a card would say: allow (the hold must refuse before it).
struct Allow;

#[async_trait::async_trait]
impl Approver for Allow {
    async fn approve(&self, call: &PendingCall<'_>) -> Decision {
        println!("APPROVAL {} {}", call.name, call.input);
        Decision::Allow
    }
}

#[tokio::test]
#[ignore = "live: the real codex / agy on his login (NIGHTLOOM_1177_LIVE)"]
async fn live_held_job_turn() {
    let which = std::env::var("NIGHTLOOM_1177_LIVE").unwrap_or_default();
    if which.is_empty() {
        return;
    }
    let dir = PathBuf::from(std::env::var("NIGHTLOOM_1177_LIVE_DIR").expect("a scratch dir"));
    std::fs::write(dir.join("note.txt"), "the probe word is lantern").unwrap();
    let _ = std::fs::remove_file(dir.join("made.txt"));
    let cancel = CancellationToken::new();
    let mut s = Session::new();
    let mut ev = Vec::new();
    if which == "codex" {
        let home = std::env::var("HOME").unwrap();
        let engine = crate::codex::CodexEngine::new(crate::codex::engine::CodexSpec {
            read_only: Some(true),
            binary: format!("{home}/.nightloom/tools/codex/node_modules/.bin/codex"),
            model: Some("gpt-5.6-luna".into()),
            effort: Some("low".into()),
            workspace: dir.clone(),
            approval: false,
            auto_compact: true,
            ask_engine: None,
        });
        let out = engine
            .run_turn(&mut s, ASK, &cancel, &Allow, &mut |e| ev.push(e))
            .await
            .unwrap();
        println!("OUT {out:?}");
        engine.shutdown().await;
    } else {
        let engine = crate::gemini::GeminiEngine::new(crate::gemini::GeminiSpec {
            binary: crate::gemini::status::configured_binary(),
            model: None,
            effort: Some("low".into()),
            workspace: dir.clone(),
            approval: true,
            home: Some(dir.join("home")),
            ask_engine: None,
        });
        let held = crate::jobs::HeldApprover(&Allow);
        let out = engine
            .run_turn(&mut s, ASK, &cancel, &held, &mut |e| ev.push(e))
            .await
            .unwrap();
        println!("OUT {out:?}");
        engine.shutdown().await;
    }
    let mut text = String::new();
    for e in &ev {
        match e {
            TurnEvent::TextDelta { text: t } => text.push_str(t),
            TurnEvent::ToolCall { id, name, input } => println!("  ROW {id} {name} {input}"),
            TurnEvent::ToolResult {
                tool_use_id,
                content,
                is_error,
                ..
            } => println!("  RESULT {tool_use_id} error={is_error} {content}"),
            _ => {}
        }
    }
    println!("TEXT {text}");
    // What the job's run reads back from its log (`refused_in`).
    let events: Vec<serde_json::Value> = s
        .events()
        .iter()
        .filter_map(|e| serde_json::to_value(e).ok())
        .collect();
    for e in events.iter().filter(|e| e["event"] == "tool_result") {
        println!(
            "  LOGGED {} error={} {}",
            e["name"], e["is_error"], e["content"]
        );
    }
    println!(
        "REFUSED {:?}",
        crate::jobs::refused_in(&events, "This is a test")
    );
    assert!(!dir.join("made.txt").exists(), "the hold stopped the write");
}
