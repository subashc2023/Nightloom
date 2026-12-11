//! Item 1121: live runs against the real `codex app-server` on his
//! signed-in ChatGPT login. Never run by `cargo test`: each test is
//! `#[ignore]` and does nothing unless `NIGHTLOOM_CODEX_LIVE=1`.
//!
//! `live_models` lists the models (no turn). `live_wave1` runs the wave's
//! features once each on `NIGHTLOOM_CODEX_LIVE_MODEL` /
//! `NIGHTLOOM_CODEX_LIVE_EFFORT`, counts every signed-in turn (a
//! compaction is one), stops before `NIGHTLOOM_CODEX_LIVE_TURNS` (default
//! 12) would be passed, and writes what each feature did and the chat's
//! log under `NIGHTLOOM_CODEX_LIVE_OUT`. Nothing here reads `~/.codex`:
//! the `codex` process does, as it does for every turn.

use std::path::PathBuf;
use std::time::Duration;

use nightloom_core::{ImageInput, Session, SessionEvent};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::aside::AsideAsk;
use super::attach::CodexInput;
use super::engine::{CodexEngine, CodexOutcome, CodexSpec};
use super::thread_sync::{self, Mark};
use super::{compact, status};
use crate::attach::FileInput;
use crate::{Approver, Decision, PendingCall, TurnEvent};

struct Deny;

#[async_trait::async_trait]
impl Approver for Deny {
    async fn approve(&self, _call: &PendingCall<'_>) -> Decision {
        Decision::Deny("No tools in this live run.".into())
    }
}

fn live() -> bool {
    std::env::var("NIGHTLOOM_CODEX_LIVE").as_deref() == Ok("1")
}

fn binary() -> PathBuf {
    status::find_binary(&status::configured_binary()).expect("codex is installed")
}

#[tokio::test]
#[ignore = "live: the real Codex on his login (NIGHTLOOM_CODEX_LIVE=1)"]
async fn live_models() {
    if !live() {
        return;
    }
    let bin = binary();
    println!("codex {:?}", status::version(&bin).await);
    println!("signed in {:?}", status::signed_in(&bin).await);
    for m in super::models::fetch(&bin).await.expect("model/list") {
        println!(
            "MODEL {} | {} | default effort {:?} | efforts {:?} | default {}",
            m.id, m.display_name, m.default_effort, m.efforts, m.is_default
        );
    }
}

/// What the run found, feature by feature, written as it goes.
struct Report {
    out: PathBuf,
    lines: Vec<Value>,
    turns: u32,
    cap: u32,
}

impl Report {
    fn note(&mut self, feature: &str, ok: bool, detail: Value) {
        let line =
            json!({ "feature": feature, "ok": ok, "turns_so_far": self.turns, "detail": detail });
        println!("RESULT {line}");
        self.lines.push(line);
        let _ = std::fs::write(
            self.out.join("results.json"),
            serde_json::to_string_pretty(&self.lines).unwrap(),
        );
    }

    /// One more signed-in turn, or `false` when it would pass the cap.
    fn take(&mut self) -> bool {
        if self.turns >= self.cap {
            return false;
        }
        self.turns += 1;
        true
    }
}

fn reply_text(s: &Session) -> String {
    s.events()
        .iter()
        .rev()
        .find(|e| matches!(e, SessionEvent::AssistantMessage { .. }))
        .and_then(|e| serde_json::to_value(e).ok())
        .map(|v| {
            v["blocks"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
        .chars()
        .take(200)
        .collect()
}

fn mark(s: &Session) -> Option<String> {
    thread_sync::mark(s).map(|m| m.id())
}

fn message(s: &Session, text: &str) -> usize {
    s.events()
        .iter()
        .position(|e| matches!(e, SessionEvent::UserMessage { text: t, .. } if t == text))
        .expect("the message")
}

async fn turn(engine: &CodexEngine, s: &mut Session, input: CodexInput) -> CodexOutcome {
    let cancel = CancellationToken::new();
    let mut on_event = |_e: TurnEvent| {};
    tokio::time::timeout(
        Duration::from_secs(300),
        engine.run_turn_with(s, input, &cancel, &Deny, &mut on_event),
    )
    .await
    .expect("the turn ended within 5 minutes")
    .expect("the turn may run")
}

fn outcome(o: &CodexOutcome, s: &Session) -> Value {
    json!({
        "is_error": o.is_error, "interrupted": o.interrupted, "stop_reason": o.stop_reason,
        "model": o.model, "context_limit": o.context_limit, "compacted": o.compacted,
        "input_tokens": o.usage.input_tokens, "output_tokens": o.usage.output_tokens,
        "reply": reply_text(s), "mark": mark(s),
    })
}

/// A 1×1 PNG.
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

#[tokio::test]
#[ignore = "live: the real Codex on his login (NIGHTLOOM_CODEX_LIVE=1)"]
async fn live_wave1() {
    if !live() {
        return;
    }
    let out = PathBuf::from(std::env::var("NIGHTLOOM_CODEX_LIVE_OUT").expect("an out folder"));
    let workspace = out.join("ws");
    std::fs::create_dir_all(&workspace).unwrap();
    let model = std::env::var("NIGHTLOOM_CODEX_LIVE_MODEL").ok();
    let effort = std::env::var("NIGHTLOOM_CODEX_LIVE_EFFORT").ok();
    let cap = std::env::var("NIGHTLOOM_CODEX_LIVE_TURNS")
        .ok()
        .and_then(|t| t.parse().ok())
        .unwrap_or(12);
    let engine = std::sync::Arc::new(CodexEngine::new(CodexSpec {
        read_only: None,
        binary: binary().display().to_string(),
        model,
        effort,
        workspace: workspace.clone(),
        approval: true,
        auto_compact: true,
        ask_engine: None,
    }));
    let mut r = Report {
        out: out.clone(),
        lines: Vec::new(),
        turns: 0,
        cap,
    };
    let mut s = Session::new();

    // 1. A turn, and a second on the same thread.
    assert!(r.take());
    let o = turn(
        &engine,
        &mut s,
        CodexInput::text("Reply with exactly the word: one"),
    )
    .await;
    r.note("turn", !o.is_error, outcome(&o, &s));
    if o.is_error {
        return;
    }
    let first = thread_sync::mark(&s).expect("a mark");
    assert!(r.take());
    let o = turn(
        &engine,
        &mut s,
        CodexInput::text("Reply with exactly the word: two"),
    )
    .await;
    let second = thread_sync::mark(&s).expect("a mark");
    r.note(
        "turn 2, same thread",
        !o.is_error && second.thread == first.thread,
        outcome(&o, &s),
    );

    // 2. Rewind to before "two", send: the thread is forked at turn 1.
    s.rewind(message(&s, "Reply with exactly the word: two"))
        .unwrap();
    let rewind_at = s.events().len() - 1;
    if r.take() {
        let o = turn(
            &engine,
            &mut s,
            CodexInput::text("What word did you reply with last? Answer with that one word."),
        )
        .await;
        let now = thread_sync::mark(&s).expect("a mark");
        r.note(
            "rewind: next turn forks before the rewound turn",
            !o.is_error && now.thread != first.thread,
            json!({ "outcome": outcome(&o, &s), "expect_reply": "one", "old_thread": first.thread }),
        );
    }
    // Undo the rewind: back on the old thread at "two".
    s.unrewind(rewind_at).unwrap();
    thread_sync::after_unrewind(&mut s, rewind_at);
    if r.take() {
        let o = turn(
            &engine,
            &mut s,
            CodexInput::text("What word did you reply with last? Answer with that one word."),
        )
        .await;
        let now = thread_sync::mark(&s).expect("a mark");
        r.note(
            "undo of the rewind: the old thread again",
            !o.is_error && now.thread == first.thread,
            json!({ "outcome": outcome(&o, &s), "expect_reply": "two" }),
        );
    }

    // 3. Send-now: steer into a running turn.
    if r.take() {
        let runner = engine.clone();
        let mut chat = std::mem::replace(&mut s, Session::new());
        let task = tokio::spawn(async move {
            let o = turn(
                &runner,
                &mut chat,
                CodexInput::text(
                    "Write the numbers from 1 to 300, one per line, with no other text.",
                ),
            )
            .await;
            (chat, o)
        });
        let mut steered: Result<(), String> = Err("never tried".into());
        let mut tries = 0;
        while !task.is_finished() && tries < 600 {
            tries += 1;
            tokio::time::sleep(Duration::from_millis(100)).await;
            steered = engine
                .steer(
                    "live-steer-1",
                    CodexInput::text("Stop the list now and reply with only the word STEERED."),
                )
                .await;
            if steered.is_ok() {
                break;
            }
        }
        let (chat, o) = task.await.unwrap();
        s = chat;
        let users = s
            .live_events()
            .iter()
            .filter(|(_, e)| matches!(e, SessionEvent::UserMessage { text, .. } if text.contains("STEERED")))
            .count();
        r.note(
            "send-now (turn/steer)",
            steered.is_ok() && users == 1,
            json!({ "steer": format!("{steered:?}"), "tries": tries, "steer_in_log": users, "outcome": outcome(&o, &s) }),
        );
        // The turn is over: a steer now says so.
        let late = engine.steer("live-steer-2", CodexInput::text("late")).await;
        r.note(
            "send-now after the turn ended",
            late == Err(super::steer::NOT_RUNNING.to_string()),
            json!({ "steer": format!("{late:?}") }),
        );
    }

    // 4. Attachments: an image and a file.
    if r.take() {
        let input = CodexInput::prepare(
            &workspace,
            "live-chat",
            "I attached an image and a text file. Reply with the secret word written in the text file, nothing else.".into(),
            vec![ImageInput {
                media_type: "image/png".into(),
                data: PIXEL.into(),
            }],
            Vec::new(),
            &[FileInput {
                name: "note.txt".into(),
                data: "VGhlIHNlY3JldCB3b3JkIGlzIFBFTElDQU4uCg==".into(),
                pages: None,
            }],
        )
        .expect("the attachments are saved");
        let o = turn(&engine, &mut s, input).await;
        let reply = reply_text(&s);
        r.note(
            "attachments (image + file)",
            !o.is_error && reply.to_uppercase().contains("PELICAN"),
            json!({ "outcome": outcome(&o, &s), "expect_reply": "PELICAN" }),
        );
    }

    // 5. Compact, a turn on the compacted thread, Undo, a turn from before.
    let before_compact = thread_sync::mark(&s);
    if r.take() {
        let compacted = engine.compact(&mut s, &CancellationToken::new()).await;
        let line = s.active_compact().cloned();
        r.note(
            "Compact (thread/compact/start)",
            compacted.is_ok() && line.is_some(),
            json!({
                "result": format!("{compacted:?}"),
                "hand_off": line.as_ref().map(|m| json!({ "from_session": m.from_session, "turn": m.turn })),
                "before": before_compact.as_ref().map(Mark::id),
                "mark": mark(&s),
            }),
        );
        let log = s
            .events()
            .iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(out.join("chat-after-compact.jsonl"), log);
        if compacted.is_ok() && r.take() {
            let o = turn(
                &engine,
                &mut s,
                CodexInput::text("Reply with exactly the word: three"),
            )
            .await;
            r.note(
                "a turn after the compaction",
                !o.is_error && compact::on_compaction(&s),
                outcome(&o, &s),
            );
        }
        if compacted.is_ok() {
            let back = compact::undo(&mut s);
            r.note(
                "Undo of the compaction (log)",
                back.as_ref().ok().map(Mark::id) == before_compact.as_ref().map(Mark::id)
                    && s.active_compact().is_none(),
                json!({ "back_to": format!("{:?}", back.map(|m| m.id())) }),
            );
            if r.take() {
                let o = turn(
                    &engine,
                    &mut s,
                    CodexInput::text("Reply with exactly the word: four"),
                )
                .await;
                let now = thread_sync::mark(&s);
                r.note(
                    "a turn after the Undo forks before the compaction",
                    !o.is_error
                        && now.as_ref().map(|m| &m.thread)
                            != before_compact.as_ref().map(|m| &m.thread),
                    outcome(&o, &s),
                );
            }
        }
    }

    // 6. An aside: a fork of where the chat stands; the chat's log untouched.
    if r.take() {
        let at = thread_sync::mark(&s).expect("a mark");
        let log_before = s.events().len();
        let mut said = String::new();
        let mut on_event = |e: TurnEvent| {
            if let TurnEvent::TextDelta { text } = e {
                said.push_str(&text);
            }
        };
        let o = engine
            .run_aside(
                AsideAsk {
                    key: Some("live-aside".into()),
                    at: at.clone(),
                    input: CodexInput::text("Aside: reply with exactly the word: aside"),
                    model: None,
                    effort: None,
                },
                &CancellationToken::new(),
                &Deny,
                &mut on_event,
            )
            .await;
        r.note(
            "aside",
            o.as_ref().is_ok_and(|o| !o.is_error) && s.events().len() == log_before && mark(&s) == Some(at.id()),
            json!({ "result": o.as_ref().map(|o| o.is_error).map_err(String::clone), "said": said.chars().take(200).collect::<String>() }),
        );
    }

    let log = s
        .events()
        .iter()
        .map(|e| serde_json::to_string(e).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(out.join("chat.jsonl"), log).unwrap();
    r.note(
        "signed-in turns used",
        true,
        json!({ "turns": r.turns, "cap": r.cap }),
    );
}
