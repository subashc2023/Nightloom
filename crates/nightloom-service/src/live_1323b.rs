//! Item 1323b: live turns of a ChatGPT and a Gemini chat using the
//! Playwright browser behind its gate. `#[ignore]`, and nothing happens
//! unless `NIGHTLOOM_1323B_LIVE=1`. `NIGHTLOOM_1323B_GATE` is a built
//! `nightloom-desktop` (it serves `--browser-gate`); `NIGHTLOOM_1323B_DIR`
//! a scratch folder. Each test is one turn on his plan (blocker 2730: at
//! most 6 per engine): one navigate and one read of example.com.
//!
//! - `codex_ask`: an asking ChatGPT chat — the card must show.
//! - `codex_auto_off` / `codex_auto_on`: Auto — no card; refused in
//!   Nightloom's words with the switch off, runs with it on.
//! - `gemini_auto` / `gemini_ask`: the card shows in both positions.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nightloom_core::Session;
use tokio_util::sync::CancellationToken;

use crate::agent::ask_engine::{AskEngineServe, Attach};
use crate::agent::engine_browser::EngineBrowser;
use crate::{Approver, Decision, PendingCall, TurnEvent};

#[derive(Default)]
struct Cards(Mutex<Vec<String>>);

#[async_trait::async_trait]
impl Approver for Cards {
    async fn approve(&self, call: &PendingCall<'_>) -> Decision {
        println!("CARD {} {}", call.name, call.input);
        self.0.lock().unwrap().push(call.name.to_string());
        Decision::Allow
    }
}

const PROMPT: &str = "Use your playwright browser tools: call browser_navigate with url \
    https://example.com, then call browser_snapshot once. Then reply with the page's main heading \
    only. If a browser tool is refused, reply with the refusal's words exactly and stop.";

fn live(name: &str) -> Option<(PathBuf, PathBuf, String)> {
    if std::env::var("NIGHTLOOM_1323B_LIVE").as_deref() != Ok("1") {
        return None;
    }
    let dir =
        PathBuf::from(std::env::var("NIGHTLOOM_1323B_DIR").expect("a scratch dir")).join(name);
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    Some((
        dir.join("ask"),
        ws,
        std::env::var("NIGHTLOOM_1323B_GATE").expect("the gate binary"),
    ))
}

fn attach(gate: &str, ask: &Path, ws: &Path) -> Attach {
    Attach {
        command: gate.to_string(),
        serve: AskEngineServe {
            dir: ask.to_path_buf(),
            cwd: ws.to_path_buf(),
            wall_s: None,
            poll: false,
        },
        scrub: Default::default(),
        terminals: None,
        readers: None,
        browser: Some(EngineBrowser::locate(ask, None).expect("Playwright is installed")),
    }
}

fn report(events: &[TurnEvent], cards: &Cards) -> (usize, Vec<String>) {
    let mut results = Vec::new();
    for e in events {
        match e {
            TurnEvent::ToolCall { name, input, .. } => println!("CALL {name} {input}"),
            TurnEvent::ToolResult {
                name,
                content,
                is_error,
                ..
            } => {
                let short: String = content.chars().take(220).collect();
                println!("RESULT {name} error={is_error} {short:?}");
                results.push(short);
            }
            TurnEvent::ToolDenied { name, reason, .. } => println!("DENIED {name} {reason}"),
            _ => {}
        }
    }
    let text: String = events
        .iter()
        .filter_map(|e| match e {
            TurnEvent::TextDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    println!("TEXT {text:?}");
    let n = cards.0.lock().unwrap().len();
    println!("CARDS {n} {:?}", cards.0.lock().unwrap());
    (n, results)
}

async fn codex(name: &str, approval: bool, switch_on: bool) -> Option<(usize, Vec<String>)> {
    let (ask, ws, gate) = live(name)?;
    crate::agent::ask::AskDir::new(&ask)
        .set_playwright_chat(switch_on)
        .unwrap();
    let engine = crate::codex::engine::CodexEngine::new(crate::codex::engine::CodexSpec {
        read_only: None,
        binary: crate::codex::status::find_binary(&crate::codex::status::configured_binary())
            .expect("codex is installed")
            .display()
            .to_string(),
        model: None,
        effort: Some("low".into()),
        workspace: ws.clone(),
        approval,
        auto_compact: true,
        ask_engine: Some(attach(&gate, &ask, &ws)),
    });
    let cards = Cards::default();
    let mut events = Vec::new();
    let cancel = CancellationToken::new();
    let t0 = Instant::now();
    let o = tokio::time::timeout(
        Duration::from_secs(300),
        engine.run_turn_with(
            &mut Session::new(),
            crate::codex::attach::CodexInput::text(PROMPT),
            &cancel,
            &cards,
            &mut |e| events.push(e),
        ),
    )
    .await
    .expect("within 5 minutes")
    .unwrap();
    println!(
        "OUTCOME {name} stop={:?} error={} secs={:.0} notices={:?}",
        o.stop_reason,
        o.is_error,
        t0.elapsed().as_secs_f64(),
        o.notices
    );
    engine.shutdown().await;
    Some(report(&events, &cards))
}

async fn gemini(name: &str, approval: bool) -> Option<(usize, Vec<String>)> {
    let (ask, ws, gate) = live(name)?;
    let engine = crate::gemini::engine::GeminiEngine::new(crate::gemini::engine::GeminiSpec {
        binary: crate::gemini::status::configured_binary(),
        model: None,
        effort: None,
        workspace: ws.clone(),
        approval,
        home: None,
        ask_engine: Some(attach(&gate, &ask, &ws)),
    });
    let cards = Cards::default();
    let mut events = Vec::new();
    let cancel = CancellationToken::new();
    let t0 = Instant::now();
    let o = tokio::time::timeout(
        Duration::from_secs(300),
        engine.run_turn_with(
            &mut Session::new(),
            crate::gemini::attach::GeminiInput::text(PROMPT),
            &cancel,
            &cards,
            &mut |e| events.push(e),
        ),
    )
    .await
    .expect("within 5 minutes")
    .unwrap();
    println!(
        "OUTCOME {name} stop={:?} error={} secs={:.0} notices={:?}",
        o.stop_reason,
        o.is_error,
        t0.elapsed().as_secs_f64(),
        o.notices
    );
    engine.shutdown().await;
    Some(report(&events, &cards))
}

#[tokio::test]
#[ignore = "live: one ChatGPT turn on his plan"]
async fn codex_ask() {
    if let Some((cards, _)) = codex("codex-ask", true, false).await {
        assert!(cards >= 1, "the card showed");
    }
}

#[tokio::test]
#[ignore = "live: one ChatGPT turn on his plan"]
async fn codex_auto_off() {
    if let Some((cards, results)) = codex("codex-auto-off", false, false).await {
        assert_eq!(cards, 0);
        assert!(
            results
                .iter()
                .any(|r| r.contains("Playwright was not used")),
            "{results:?}"
        );
    }
}

#[tokio::test]
#[ignore = "live: one ChatGPT turn on his plan"]
async fn codex_auto_on() {
    if let Some((cards, _)) = codex("codex-auto-on", false, true).await {
        assert_eq!(cards, 0);
    }
}

#[tokio::test]
#[ignore = "live: one Gemini turn on his plan"]
async fn gemini_auto() {
    if let Some((cards, _)) = gemini("gemini-auto", false).await {
        assert!(cards >= 1, "the card showed");
    }
}

#[tokio::test]
#[ignore = "live: one Gemini turn on his plan"]
async fn gemini_ask() {
    if let Some((cards, _)) = gemini("gemini-ask", true).await {
        assert!(cards >= 1, "the card showed");
    }
}
