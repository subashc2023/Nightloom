//! Item 1176: the question card on the real CLIs, through the engines'
//! own turn code. Never run by `cargo test`: `#[ignore]`, and nothing
//! happens unless `NIGHTLOOM_1176_LIVE=codex` or `=gemini`. One turn each
//! in `NIGHTLOOM_1176_LIVE_DIR` (a scratch folder), the cheapest model of
//! that engine; the "card" answers Blue — or, with `NIGHTLOOM_1178_REPLY`
//! set, his message in place of an answer (item 1178): "green".

use std::path::PathBuf;
use std::sync::Mutex;

use nightloom_core::Session;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::{Approver, Decision, PendingCall, TurnEvent};

const ASK: &str = "Before doing anything else, ask me which color I prefer, Red or Blue, \
                   with your question tool (as options). Then tell me what I chose in one sentence.";

struct Card(Mutex<Vec<Value>>);

#[async_trait::async_trait]
impl Approver for Card {
    async fn approve(&self, call: &PendingCall<'_>) -> Decision {
        println!("APPROVAL {} {}", call.name, call.input);
        Decision::Deny("not in this test".into())
    }
    async fn ask_user(&self, call: &PendingCall<'_>) -> Result<Value, String> {
        println!("CARD {} {} {}", call.id, call.name, call.input);
        self.0.lock().unwrap().push(call.input.clone());
        if std::env::var("NIGHTLOOM_1178_REPLY").is_ok() {
            return Ok(crate::question::reply_answers(
                Some("row-live"),
                "Neither. I like green best.",
            ));
        }
        let q = call.input["questions"][0]["question"]
            .as_str()
            .unwrap_or("")
            .to_string();
        Ok(json!({ q: "Blue" }))
    }
}

fn show(events: &[TurnEvent]) -> String {
    let mut text = String::new();
    for e in events {
        match e {
            TurnEvent::TextDelta { text: t } => text.push_str(t),
            TurnEvent::ToolCall { id, name, input } => println!("  ROW {id} {name} {input}"),
            TurnEvent::ToolResult {
                tool_use_id,
                content,
                is_error,
                ..
            } => println!("  RESULT {tool_use_id} error={is_error} {content}"),
            TurnEvent::MessageDelivered {
                id, text, after, ..
            } => {
                println!("  DELIVERED {id} [{text}] {after}")
            }
            _ => {}
        }
    }
    println!("TEXT {text}");
    text
}

#[tokio::test]
#[ignore = "live: the real codex / agy on his login (NIGHTLOOM_1176_LIVE)"]
async fn live_question_turn() {
    let which = std::env::var("NIGHTLOOM_1176_LIVE").unwrap_or_default();
    if which.is_empty() {
        return;
    }
    let dir = PathBuf::from(std::env::var("NIGHTLOOM_1176_LIVE_DIR").expect("a scratch dir"));
    let card = Card(Mutex::new(Vec::new()));
    let cancel = CancellationToken::new();
    let mut s = Session::new();
    let mut ev = Vec::new();
    if which == "codex" {
        let home = std::env::var("HOME").unwrap();
        let engine = crate::codex::CodexEngine::new(crate::codex::engine::CodexSpec {
            read_only: None,
            binary: format!("{home}/.nightloom/tools/codex/node_modules/.bin/codex"),
            model: Some("gpt-5.6-luna".into()),
            effort: Some("low".into()),
            workspace: dir.clone(),
            approval: true,
            auto_compact: true,
            ask_engine: None,
        });
        let out = engine
            .run_turn(&mut s, ASK, &cancel, &card, &mut |e| ev.push(e))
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
        let out = engine
            .run_turn(&mut s, ASK, &cancel, &card, &mut |e| ev.push(e))
            .await
            .unwrap();
        println!("OUT {out:?}");
        engine.shutdown().await;
    }
    let text = show(&ev);
    assert_eq!(card.0.lock().unwrap().len(), 1, "the card was shown once");
    if std::env::var("NIGHTLOOM_1178_REPLY").is_ok() {
        assert!(
            text.to_lowercase().contains("green"),
            "the turn went on with his message"
        );
        assert!(
            ev.iter()
                .any(|e| matches!(e, TurnEvent::MessageDelivered { id, .. } if id == "row-live"))
        );
    } else {
        assert!(text.contains("Blue"), "the turn went on with his answer");
    }
}
