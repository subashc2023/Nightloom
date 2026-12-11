//! Item 1181: Compact, the hand-off and the council on a Gemini chat against
//! the real `agy acp` on his signed-in Google login. Never run by
//! `cargo test`: `#[ignore]`, and nothing happens unless
//! `NIGHTLOOM_GEMINI_LIVE=1`; `NIGHTLOOM_GEMINI_LIVE_DIR` is a scratch
//! folder. Six short Gemini turns: a fact; Compact (the record rendered
//! from the log, a written ledger standing in for Sonnet's — its request
//! is Claude's and unchanged) and a question the new session answers from
//! the seed; a council of one seat and the chair; a hand-off's next chat.

use std::path::PathBuf;

use nightloom_core::{CompactMark, Session, SessionEvent};
use tokio_util::sync::CancellationToken;

use super::attach::GeminiInput;
use super::engine::{GeminiEngine, GeminiSpec};
use super::{compact, seed, status};
use crate::council::{CouncilMode, CouncilRequest, Seat};
use crate::{Approver, Decision, PendingCall, TurnEvent};

/// Every card allowed, in the scratch folder: the seed tells the model to
/// check its record before quoting it (run 1 denied that grep and the
/// reply came back empty).
struct Allow;

#[async_trait::async_trait]
impl Approver for Allow {
    async fn approve(&self, call: &PendingCall<'_>) -> Decision {
        println!("CARD {}", call.name);
        Decision::Allow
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

fn last_reply(s: &Session) -> String {
    s.events()
        .iter()
        .rev()
        .find_map(|e| match e {
            SessionEvent::AssistantMessage { blocks, .. } => Some(
                blocks
                    .iter()
                    .filter_map(|b| match b {
                        nightloom_core::ContentBlock::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            _ => None,
        })
        .unwrap_or_default()
}

async fn turn(engine: &GeminiEngine, s: &mut Session, text: &str) -> super::GeminiOutcome {
    let out = engine
        .run_turn(
            s,
            text,
            &CancellationToken::new(),
            &Allow,
            &mut |_e: TurnEvent| {},
        )
        .await
        .unwrap();
    println!(
        "TURN {text:?} -> {:?} | mark {:?} | reseeded {} | stop {:?} | in {} out {}",
        last_reply(s).chars().take(300).collect::<String>(),
        s.agent_session(), // any-engine: printed as it stands
        out.reseeded,
        out.stop_reason,
        out.usage.input_tokens,
        out.usage.output_tokens
    );
    out
}

#[tokio::test]
#[ignore = "live: the real agy on his Google login (NIGHTLOOM_GEMINI_LIVE=1)"]
async fn live_compact_council_hand_off() {
    if std::env::var("NIGHTLOOM_GEMINI_LIVE").as_deref() != Ok("1") {
        return;
    }
    let dir = PathBuf::from(std::env::var("NIGHTLOOM_GEMINI_LIVE_DIR").expect("a scratch dir"));
    let engine = GeminiEngine::new(spec(&dir));

    // 1. A fact, on the chat's first session.
    let mut s = Session::new();
    turn(
        &engine,
        &mut s,
        "Remember this: the code word is PLUM-42. Reply with just: noted.",
    )
    .await;
    let first = seed::mark(&s).expect("a mark").session;

    // 2. Compact: Nightloom's compaction over the log, then a question.
    let folder = crate::compact_ledger::compact_dir(&dir, &s.id);
    let jsonl = compact::log_jsonl(&s);
    let plan = crate::compact_ledger::plan(
        crate::compact_ledger::Folder::new(&folder),
        &jsonl,
        &chrono::Local,
    )
    .expect("a plan");
    println!("RECORD SPAN {}", plan.span.text());
    let from = compact::from_mark(&s).unwrap();
    let ledger = "## 1. Now\nHe gave a code word to remember (T0001).\n\n## 2. His standing instructions from this chat\nnone\n\n## 3. Topics\n- **code word**\n  - State now: the code word is PLUM-42 (T0001)\n\n## 4. Things said once\n- none\n\n## 5. Open questions\n- none\n";
    let done = plan
        .finish_with(ledger, &from, &s.id, false)
        .expect("finished");
    println!(
        "SEED CHARS {} TAIL {:?}",
        done.seed.chars().count(),
        done.tail.is_some()
    );
    s.record_compact(
        done.seed.clone(),
        0,
        CompactMark {
            from_session: from,
            record: done.record.to_string_lossy().into_owned(),
            turn: done.turn.clone(),
            trigger: None,
        },
    );
    let out = turn(
        &engine,
        &mut s,
        "What is the code word? Reply with just the word.",
    )
    .await;
    let second = seed::mark(&s).expect("a mark").session;
    println!(
        "COMPACT new session {} (was {first}) answer has PLUM {}",
        second != first,
        last_reply(&s).contains("PLUM")
    );
    assert!(out.reseeded && second != first && last_reply(&s).contains("PLUM"));

    // 3. A council of two Gemini seats; the chat chairs.
    let req = CouncilRequest {
        // A council needs two seats; his plan lists one Gemini model (1125-live), so it sits twice.
        seats: vec![
            Seat::subscription("gemini-4-hydrogen"),
            Seat::subscription("gemini-4-hydrogen"),
        ],
        mode: CouncilMode::Answer,
        areas: Vec::new(),
    };
    let out = engine
        .run_council(
            &mut s,
            GeminiInput::text("In one short sentence: is PLUM-42 a good code word?"),
            req,
            &CancellationToken::new(),
            &Allow,
            &mut |_e: TurnEvent| {},
        )
        .await
        .expect("the council ran");
    println!(
        "COUNCIL stop {:?} notices {:?} reply {:?}",
        out.stop_reason,
        out.notices,
        last_reply(&s).chars().take(400).collect::<String>()
    );
    assert!(!out.is_error);

    // 4. A hand-off's next chat: a new chat whose first message carries the brief.
    let mut next = Session::new();
    next.record_hand_off(
        "Hand-off brief: the previous chat's code word is PLUM-42.".into(),
        0,
        "context",
    );
    turn(
        &engine,
        &mut next,
        "From the brief: what is the code word? Reply with just the word.",
    )
    .await;
    println!(
        "HANDOFF answer has PLUM {}",
        last_reply(&next).contains("PLUM")
    );
    assert!(last_reply(&next).contains("PLUM"));
    engine.shutdown().await;
}
