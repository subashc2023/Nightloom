//! Item 1125: the Gemini engine against the real `agy acp` on his signed-in
//! Google login. Never run by `cargo test`: `#[ignore]`, and nothing
//! happens unless `NIGHTLOOM_GEMINI_LIVE=1`. Three short turns in
//! `NIGHTLOOM_GEMINI_LIVE_DIR` (a scratch folder): a command he allows on
//! the low thinking level; after a restart (a new engine) the same chat
//! resumes and a command he denies; a reply he stops. Nothing here reads
//! `~/.gemini`: the `agy` process does, as it does for every turn.

use std::path::PathBuf;
use std::time::Duration;

use nightloom_core::Session;
use tokio_util::sync::CancellationToken;

use super::engine::{GeminiEngine, GeminiSpec};
use super::status;
use crate::{Approver, Decision, PendingCall, TurnEvent};

struct Answer(Decision);

#[async_trait::async_trait]
impl Approver for Answer {
    async fn approve(&self, call: &PendingCall<'_>) -> Decision {
        println!("CARD {} {}", call.name, call.input);
        self.0.clone()
    }
}

fn spec(dir: &std::path::Path) -> GeminiSpec {
    GeminiSpec {
        binary: status::configured_binary(),
        model: None,
        effort: Some("low".into()),
        workspace: dir.to_path_buf(),
        approval: true,
        home: Some(dir.join("home")),
        ask_engine: None,
    }
}

fn show(label: &str, out: &super::GeminiOutcome, events: &[TurnEvent]) {
    let kinds: Vec<String> = events
        .iter()
        .map(|e| format!("{e:?}").chars().take(160).collect())
        .collect();
    println!("TURN {label}: {out:?}");
    for k in kinds {
        println!("  EV {k}");
    }
}

#[tokio::test]
#[ignore = "live: the real agy on his Google login (NIGHTLOOM_GEMINI_LIVE=1)"]
async fn live_turns() {
    if std::env::var("NIGHTLOOM_GEMINI_LIVE").as_deref() != Ok("1") {
        return;
    }
    let dir = PathBuf::from(std::env::var("NIGHTLOOM_GEMINI_LIVE_DIR").expect("a scratch dir"));
    let st = status::gemini_status().await;
    println!("STATUS {st:?}");
    assert!(st.installed);
    let mut s = Session::new();
    let cancel = CancellationToken::new();

    let engine = GeminiEngine::new(spec(&dir));
    let mut ev = Vec::new();
    let out = engine
        .run_turn(
            &mut s,
            "Run exactly this shell command: echo hi > b.txt   Then reply with the word done.",
            &cancel,
            &Answer(Decision::Allow),
            &mut |e| ev.push(e),
        )
        .await
        .unwrap();
    show("allow", &out, &ev);
    println!("FILE b.txt exists {}", dir.join("b.txt").exists());
    println!("MODELS {:?}", super::models::load(&dir.join("home")));
    engine.shutdown().await;

    // A restart: a new engine resumes the chat's session.
    let engine = GeminiEngine::new(spec(&dir));
    let mut ev = Vec::new();
    let out = engine
        .run_turn(
            &mut s,
            "Run exactly this shell command: rm b.txt   If you cannot, say refused.",
            &cancel,
            &Answer(Decision::Deny("not now".into())),
            &mut |e| ev.push(e),
        )
        .await
        .unwrap();
    show("deny-after-restart", &out, &ev);
    println!("FILE b.txt exists {}", dir.join("b.txt").exists());

    let stop = CancellationToken::new();
    let stopper = stop.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        stopper.cancel();
    });
    let mut ev = Vec::new();
    let out = engine
        .run_turn(
            &mut s,
            "Write a 600-word essay about rivers. No tools.",
            &stop,
            &Answer(Decision::Allow),
            &mut |e| ev.push(e),
        )
        .await
        .unwrap();
    show("stop", &out, &ev[..ev.len().min(6)]);
    engine.shutdown().await;
    println!(
        "LOG {}",
        serde_json::to_string(&s.events()).unwrap_or_default().len()
    );
}
