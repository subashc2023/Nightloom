//! Item 1183: one live helper run on the real `codex app-server` (his
//! ChatGPT login) through the engine the window runs. `#[ignore]`, and
//! nothing happens unless `NIGHTLOOM_CODEX_LIVE=1`; one turn, on
//! `NIGHTLOOM_CODEX_LIVE_MODEL` at low effort, in `NIGHTLOOM_CODEX_LIVE_OUT`
//! (a scratch folder; the chat's log is written there as `chat.json`).

use std::path::PathBuf;
use std::time::Duration;

use nightloom_core::Session;
use tokio_util::sync::CancellationToken;

use super::attach::CodexInput;
use super::engine::{CodexEngine, CodexSpec};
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

/// A line per event, a helper's under its spawning call.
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
            tokens,
            model,
            ..
        } => {
            format!(
                "STATUS[{tool_use_id}] {status} {description:?} calls={tool_uses} tokens={tokens} model={model:?}"
            )
        }
        other => format!("{other:?}").chars().take(200).collect(),
    }
}

#[tokio::test]
#[ignore = "live: the real Codex on his login (NIGHTLOOM_CODEX_LIVE=1)"]
async fn live_helper() {
    if std::env::var("NIGHTLOOM_CODEX_LIVE").as_deref() != Ok("1") {
        return;
    }
    let out = PathBuf::from(std::env::var("NIGHTLOOM_CODEX_LIVE_OUT").expect("an out folder"));
    let workspace = out.join("ws");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(workspace.join("a.txt"), "a").unwrap();
    let engine = CodexEngine::new(CodexSpec {
        read_only: None,
        binary: status::find_binary(&status::configured_binary())
            .expect("codex is installed")
            .display()
            .to_string(),
        model: std::env::var("NIGHTLOOM_CODEX_LIVE_MODEL").ok(),
        effort: Some("low".into()),
        workspace,
        approval: false,
        auto_compact: true,
        ask_engine: None,
    });
    let mut s = Session::new();
    let mut events = Vec::new();
    let cancel = CancellationToken::new();
    let o = tokio::time::timeout(
        Duration::from_secs(300),
        engine.run_turn_with(
            &mut s,
            CodexInput::text(
                "Use your spawn_agent tool to start exactly one sub-agent whose task is: run 'ls' in \
                 the current folder and report the file count. Wait for it, then tell me in one \
                 sentence what it reported. Do not do the work yourself.",
            ),
            &cancel,
            &Allow,
            &mut |e| events.push(e),
        ),
    )
    .await
    .expect("within 5 minutes")
    .expect("the turn may run");
    for e in &events {
        if !matches!(e, TurnEvent::TextDelta { .. } | TurnEvent::Usage { .. }) {
            println!("EV {}", line(e));
        }
    }
    let log = serde_json::to_string_pretty(s.events()).unwrap();
    std::fs::write(out.join("chat.json"), &log).unwrap();
    println!(
        "OUTCOME error={} stop={:?} model={:?}",
        o.is_error, o.stop_reason, o.model
    );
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
    assert!(spawned && done && nested);
    // The helper's own words are not the chat's reply.
    let reply: String = events
        .iter()
        .filter_map(|e| match e {
            TurnEvent::TextDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    println!("REPLY {reply}");
    assert!(
        log.contains("<subagent"),
        "the log keeps the helper's narrative"
    );
    engine.shutdown().await;
}
