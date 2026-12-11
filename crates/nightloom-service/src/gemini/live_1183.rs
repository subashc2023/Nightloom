//! Item 1183: one live helper run on the real `agy acp` (his Google login)
//! through the engine the window runs. `#[ignore]`, and nothing happens
//! unless `NIGHTLOOM_GEMINI_LIVE=1`; one turn at the low thinking level in
//! `NIGHTLOOM_GEMINI_LIVE_DIR` (a scratch folder; the chat's log is written
//! there as `chat.json`).

use std::path::PathBuf;

use nightloom_core::Session;
use tokio_util::sync::CancellationToken;

use super::engine::{GeminiEngine, GeminiSpec};
use super::status;
use crate::{Approver, Decision, PendingCall, TurnEvent};

struct Allow;

#[async_trait::async_trait]
impl Approver for Allow {
    async fn approve(&self, call: &PendingCall<'_>) -> Decision {
        println!("CARD {} {}", call.name, call.input);
        Decision::Allow
    }
}

fn line(e: &TurnEvent) -> String {
    match e {
        TurnEvent::Subagent {
            parent_tool_use_id,
            event,
        } => {
            format!("SUB[{parent_tool_use_id}] {}", line(event))
        }
        TurnEvent::SubagentStatus {
            tool_use_id,
            status,
            description,
            tool_uses,
            ..
        } => {
            format!("STATUS[{tool_use_id}] {status} {description:?} calls={tool_uses}")
        }
        other => format!("{other:?}").chars().take(200).collect(),
    }
}

#[tokio::test]
#[ignore = "live: the real agy on his Google login (NIGHTLOOM_GEMINI_LIVE=1)"]
async fn live_helper() {
    if std::env::var("NIGHTLOOM_GEMINI_LIVE").as_deref() != Ok("1") {
        return;
    }
    let dir = PathBuf::from(std::env::var("NIGHTLOOM_GEMINI_LIVE_DIR").expect("a scratch dir"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "a").unwrap();
    let engine = GeminiEngine::new(GeminiSpec {
        binary: status::configured_binary(),
        model: None,
        effort: Some("low".into()),
        workspace: dir.clone(),
        approval: true,
        home: Some(dir.join("home")),
        ask_engine: None,
    });
    let mut s = Session::new();
    let mut events = Vec::new();
    let cancel = CancellationToken::new();
    let o = engine
        .run_turn(
            &mut s,
            "Start exactly one subagent (your invoke_subagent tool) whose task is: list the files in \
             the current folder and report the count. Wait for its report, then tell me in one \
             sentence what it said. Do not do the work yourself.",
            &cancel,
            &Allow,
            &mut |e| events.push(e),
        )
        .await
        .unwrap();
    for e in &events {
        if !matches!(e, TurnEvent::TextDelta { .. } | TurnEvent::Usage { .. }) {
            println!("EV {}", line(e));
        }
    }
    let log = serde_json::to_string_pretty(s.events()).unwrap();
    std::fs::write(dir.join("chat.json"), &log).unwrap();
    println!("OUTCOME stop={:?}", o.stop_reason);
    let spawned = events
        .iter()
        .any(|e| matches!(e, TurnEvent::ToolCall { name, .. } if name == "Agent"));
    let done = events
        .iter()
        .any(|e| matches!(e, TurnEvent::SubagentStatus { status, .. } if status == "completed"));
    let nested = events
        .iter()
        .any(|e| matches!(e, TurnEvent::Subagent { .. }));
    println!("SPAWNED {spawned} DONE {done} NESTED {nested}");
    assert!(spawned && done);
    engine.shutdown().await;
}
