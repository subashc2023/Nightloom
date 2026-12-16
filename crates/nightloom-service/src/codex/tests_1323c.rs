//! Item 1323c against the fake app-server: Codex 0.173 offers a turn only
//! the MCP servers ready when it starts (measured 2026-12-16 with a server
//! held back 1–35 s: absent from the thread's first turn, present in the
//! next). So a thread opened in a call — started, resumed, or forked where
//! the log stands — waits for Nightloom's servers before its first turn.

use std::time::Duration;

use nightloom_core::{Session, SessionEvent};
use tokio_util::sync::CancellationToken;

use super::engine::{CodexEngine, CodexSpec};
use super::testkit::Fake;
use crate::agent::ask_engine::{AskEngineServe, Attach};
use crate::{Approver, Decision, PendingCall, TurnEvent};

struct Allow;

#[async_trait::async_trait]
impl Approver for Allow {
    async fn approve(&self, _call: &PendingCall<'_>) -> Decision {
        Decision::Allow
    }
}

fn engine(fake: &Fake) -> CodexEngine {
    CodexEngine::new(CodexSpec {
        read_only: None,
        binary: fake.binary.display().to_string(),
        model: Some("gpt-fake-large".into()),
        effort: None,
        workspace: fake.dir.clone(),
        approval: false,
        auto_compact: true,
        ask_engine: Some(Attach {
            command: "/nonexistent/nightloom".into(),
            serve: AskEngineServe {
                dir: fake.dir.join("ask"),
                cwd: fake.dir.clone(),
                wall_s: None,
                poll: false,
            },
            scrub: Default::default(),
            terminals: None,
            readers: None,
            browser: None,
        }),
    })
}

async fn send(engine: &CodexEngine, session: &mut Session, text: &str) {
    let cancel = CancellationToken::new();
    let mut on_event = |_e: TurnEvent| {};
    let out = tokio::time::timeout(
        Duration::from_secs(60),
        engine.run_turn(session, text, &cancel, &Allow, &mut on_event),
    )
    .await
    .expect("the turn ended")
    .expect("the turn may run");
    assert!(!out.is_error, "{:?}", out.stop_reason);
}

/// The servers each turn saw, in order.
fn turn_tools(fake: &Fake) -> Vec<Vec<String>> {
    fake.calls()
        .into_iter()
        .filter_map(|c| c.get("turn_tools").cloned())
        .map(|t| serde_json::from_value(t).unwrap())
        .collect()
}

#[tokio::test]
async fn a_new_threads_first_turn_waits_for_a_slow_nightloom_server() {
    let fake = Fake::new("slow_servers");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    assert_eq!(turn_tools(&fake), [vec!["nightloom".to_string()]]);
}

#[tokio::test]
async fn a_resumed_or_forked_thread_waits_too() {
    let fake = Fake::new("plain");
    let mut s = Session::new();
    {
        let first = engine(&fake);
        send(&first, &mut s, "one").await;
        send(&first, &mut s, "two").await;
        first.shutdown().await;
    }
    // A new process resumes the thread: its servers start anew.
    fake.set("slow_servers");
    let second = engine(&fake);
    send(&second, &mut s, "three").await;
    assert_eq!(fake.requests("thread/resume").len(), 1);
    // A rewind: the next turn runs in a fork, whose servers start anew.
    let two = s
        .events()
        .iter()
        .position(|e| matches!(e, SessionEvent::UserMessage { text, .. } if text == "two"))
        .unwrap();
    s.rewind(two).unwrap();
    send(&second, &mut s, "two again").await;
    assert_eq!(fake.requests("thread/fork").len(), 1);
    let seen = turn_tools(&fake);
    assert_eq!(seen.len(), 4);
    for (i, tools) in seen.iter().enumerate() {
        assert_eq!(tools, &["nightloom".to_string()], "turn {}", i + 1);
    }
}

#[tokio::test]
async fn an_asides_new_fork_waits_too() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    fake.set("slow_servers");
    let at = super::thread_sync::mark(&s).expect("a mark");
    let cancel = CancellationToken::new();
    let mut on_event = |_e: TurnEvent| {};
    let out = engine
        .run_aside(
            super::aside::AsideAsk {
                key: Some("aside-1".into()),
                at,
                input: super::attach::CodexInput::text("what was that?"),
                model: None,
                effort: None,
            },
            &cancel,
            &Allow,
            &mut on_event,
        )
        .await
        .expect("the aside ran");
    assert!(!out.is_error);
    assert_eq!(fake.requests("thread/fork").len(), 1);
    assert_eq!(
        turn_tools(&fake),
        [vec!["nightloom".to_string()], vec!["nightloom".to_string()]]
    );
}
