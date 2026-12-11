//! Item 1251 + 1216 owed rows: live runs of `ask_engine` through the
//! engines the window runs. `#[ignore]`, and nothing happens unless
//! `NIGHTLOOM_1251_LIVE=1`. `NIGHTLOOM_1251_SERVER` is a program that
//! serves `--mcp-serve --ask-engine <json>` (the `ask_engine_serve`
//! example behind a one-line wrapper that drops `--mcp-serve`);
//! `NIGHTLOOM_1251_DIR` a scratch folder.
//!
//! - `gemini_long_helper`: a Gemini chat asks a Claude helper (his Max
//!   plan) for a task that takes more than agy's 3-minute call limit; the
//!   one Agent row must close with the report, its steps under it.
//! - `codex_live_rows`: a ChatGPT chat asks a Claude helper for a short
//!   task; its steps must come under the Agent row before the report.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use nightloom_core::Session;
use tokio_util::sync::CancellationToken;

use crate::agent::ask_engine::{AskEngineServe, Attach};
use crate::{Approver, Decision, PendingCall, TurnEvent};

struct Allow;

#[async_trait::async_trait]
impl Approver for Allow {
    async fn approve(&self, call: &PendingCall<'_>) -> Decision {
        println!("CARD {} {}", call.name, call.input);
        Decision::Allow
    }
}

fn live() -> Option<(PathBuf, String)> {
    if std::env::var("NIGHTLOOM_1251_LIVE").as_deref() != Ok("1") {
        return None;
    }
    Some((
        PathBuf::from(std::env::var("NIGHTLOOM_1251_DIR").expect("a scratch dir")),
        std::env::var("NIGHTLOOM_1251_SERVER").expect("the server program"),
    ))
}

fn attach(server: &str, chat: &std::path::Path, ws: &std::path::Path) -> Attach {
    Attach {
        command: server.to_string(),
        serve: AskEngineServe {
            dir: chat.to_path_buf(),
            cwd: ws.to_path_buf(),
            wall_s: None,
            poll: false,
        },
    }
}

/// Each event with the seconds since the turn began, printed; then what
/// the checks need: the Agent row's id, its report, and how many of the
/// helper's steps came under it before the report (and when).
fn summarise(events: &[(f64, TurnEvent)]) -> (Option<String>, Option<String>, usize, Vec<f64>) {
    let mut row = None;
    let mut report = None;
    let mut inner_before = 0;
    let mut inner_at = Vec::new();
    for (t, e) in events {
        match e {
            TurnEvent::TextDelta { .. }
            | TurnEvent::Usage { .. }
            | TurnEvent::ThinkingDelta { .. } => {}
            TurnEvent::Subagent {
                parent_tool_use_id,
                event,
            } => {
                let short: String = format!("{event:?}").chars().take(140).collect();
                println!("EV {t:7.1}s SUB[{parent_tool_use_id}] {short}");
                if row.as_deref() == Some(parent_tool_use_id.as_str()) && report.is_none() {
                    inner_before += 1;
                    inner_at.push(*t);
                }
            }
            TurnEvent::ToolCall { id, name, input } => {
                println!(
                    "EV {t:7.1}s CALL {id} {name} {}",
                    input.to_string().chars().take(160).collect::<String>()
                );
                if name == "Agent" && row.is_none() {
                    row = Some(id.clone());
                }
            }
            TurnEvent::ToolResult {
                tool_use_id,
                content,
                is_error,
                ..
            } => {
                println!(
                    "EV {t:7.1}s RESULT {tool_use_id} err={is_error} {}",
                    content.chars().take(300).collect::<String>()
                );
                if row.as_deref() == Some(tool_use_id.as_str()) {
                    report = Some(content.clone());
                }
            }
            other => {
                let short: String = format!("{other:?}").chars().take(160).collect();
                println!("EV {t:7.1}s {short}");
            }
        }
    }
    (row, report, inner_before, inner_at)
}

#[tokio::test]
#[ignore = "live: a Gemini chat (his Google login) asks a Claude helper (his Max plan)"]
async fn gemini_long_helper() {
    let Some((dir, server)) = live() else {
        return;
    };
    let ws = dir.join("ws-gemini");
    let chat = dir.join("chat-gemini");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&chat).unwrap();
    let n = 36;
    let mut sum = 0u64;
    for i in 1..=n {
        let v = (i * 37 % 101) as u64;
        sum += v;
        let body: String = (0..120)
            .map(|l| format!("line {l}: filler text for file {i}, to be read whole.\n"))
            .collect();
        std::fs::write(
            ws.join(format!("f{i:02}.txt")),
            format!("value = {v}\n{body}"),
        )
        .unwrap();
    }
    println!("EXPECTED SUM {sum}");
    let task = format!(
        "In this folder are files f01.txt to f{n:02}.txt. Read them one at a time, in order, with \
         one Read call per message — never two files in one message, never Grep or Glob. After \
         each Read, write two sentences about that file before the next Read. Each file's first \
         line is `value = N`. At the end, report the sum of all {n} values as `SUM = <number>`."
    );
    let engine = crate::gemini::engine::GeminiEngine::new(crate::gemini::engine::GeminiSpec {
        binary: crate::gemini::status::configured_binary(),
        model: None,
        effort: Some("low".into()),
        workspace: ws.clone(),
        approval: true,
        home: Some(dir.join("home-gemini")),
        ask_engine: Some(attach(&server, &chat, &ws)),
    });
    let mut s = Session::new();
    let mut events: Vec<(f64, TurnEvent)> = Vec::new();
    let cancel = CancellationToken::new();
    let t0 = Instant::now();
    let prompt = format!(
        "Call your nightloom ask_engine tool exactly once with engine \"claude\" and this task, \
         word for word: {task}\n\nIf it answers that the helper is still running, call \
         ask_engine_result with its ticket, again and again, until the report comes. Then reply \
         with the report's SUM line and its cost line, nothing else. Do not do the work yourself."
    );
    let o = tokio::time::timeout(
        Duration::from_secs(1500),
        engine.run_turn(&mut s, &prompt, &cancel, &Allow, &mut |e| {
            events.push((t0.elapsed().as_secs_f64(), e))
        }),
    )
    .await
    .expect("within 25 minutes")
    .unwrap();
    let (row, report, inner, inner_at) = summarise(&events);
    println!(
        "OUTCOME stop={:?} secs={:.0}",
        o.stop_reason,
        t0.elapsed().as_secs_f64()
    );
    println!(
        "ROW {row:?} INNER_BEFORE_REPORT {inner} FIRST_INNER {:?} LAST_INNER {:?}",
        inner_at.first(),
        inner_at.last()
    );
    println!("REPORT {report:?}");
    engine.shutdown().await;
    assert!(row.is_some(), "an Agent row");
    assert!(
        report.is_some_and(|r| r.contains("SUM")),
        "the report closes the row"
    );
}

#[tokio::test]
#[ignore = "live: a ChatGPT chat (his ChatGPT login) asks a Claude helper (his Max plan)"]
async fn codex_live_rows() {
    let Some((dir, server)) = live() else {
        return;
    };
    let ws = dir.join("ws-codex");
    let chat = dir.join("chat-codex");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&chat).unwrap();
    for (i, w) in ["amber", "birch", "cobalt", "dune"].iter().enumerate() {
        std::fs::write(ws.join(format!("w{}.txt", i + 1)), format!("word = {w}\n")).unwrap();
    }
    let engine = crate::codex::engine::CodexEngine::new(crate::codex::engine::CodexSpec {
        read_only: None,
        binary: crate::codex::status::find_binary(&crate::codex::status::configured_binary())
            .expect("codex is installed")
            .display()
            .to_string(),
        model: None,
        effort: Some("low".into()),
        workspace: ws.clone(),
        approval: false,
        auto_compact: true,
        ask_engine: Some(attach(&server, &chat, &ws)),
    });
    let mut s = Session::new();
    let mut events: Vec<(f64, TurnEvent)> = Vec::new();
    let cancel = CancellationToken::new();
    let t0 = Instant::now();
    let prompt = "Call your nightloom ask_engine tool exactly once with engine \"claude\" and task: \
        \"Read w1.txt, w2.txt, w3.txt and w4.txt in this folder, one Read call per message, and \
        report the four words in order.\" Then reply with its report's words and its cost line, \
        nothing else. Do not do the work yourself.";
    let o = tokio::time::timeout(
        Duration::from_secs(600),
        engine.run_turn_with(
            &mut s,
            crate::codex::attach::CodexInput::text(prompt),
            &cancel,
            &Allow,
            &mut |e| events.push((t0.elapsed().as_secs_f64(), e)),
        ),
    )
    .await
    .expect("within 10 minutes")
    .unwrap();
    let (row, report, inner, inner_at) = summarise(&events);
    println!(
        "OUTCOME stop={:?} secs={:.0}",
        o.stop_reason,
        t0.elapsed().as_secs_f64()
    );
    println!(
        "ROW {row:?} INNER_BEFORE_REPORT {inner} FIRST_INNER {:?} LAST_INNER {:?}",
        inner_at.first(),
        inner_at.last()
    );
    println!("REPORT {report:?}");
    engine.shutdown().await;
    assert!(row.is_some(), "an Agent row");
    assert!(
        inner > 0,
        "the helper's steps under the row before its report"
    );
}
