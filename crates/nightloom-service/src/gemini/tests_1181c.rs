//! Item 1181 against the fake `agy acp`: the council on a Gemini chat —
//! seats on new read-only sessions (one server each) seeded with the chat;
//! the chair as the chat's turn with the chair prompt on the wire and his
//! words in the log; the seat blocks and the record in the chair's reply;
//! refused before the first reply; stopped during the seats; no seat
//! answering. Mirrors `codex::tests_1121c`.

use std::sync::Mutex;
use std::time::Duration;

use nightloom_core::{ContentBlock, Session, SessionEvent};
use tokio_util::sync::CancellationToken;

use super::NOTHING_TO_READ;
use crate::council::{CouncilMode, CouncilRequest, SEAT_CLOSE, SEAT_OPEN, Seat};
use crate::gemini::attach::GeminiInput;
use crate::gemini::engine::{GeminiEngine, GeminiOutcome, GeminiSpec};
use crate::gemini::seed;
use crate::gemini::testkit::Fake;
use crate::{Approver, Decision, PendingCall, TurnEvent};

/// Allows every card and counts them.
#[derive(Default)]
struct Allow(Mutex<u32>);

#[async_trait::async_trait]
impl Approver for Allow {
    async fn approve(&self, _call: &PendingCall<'_>) -> Decision {
        *self.0.lock().unwrap() += 1;
        Decision::Allow
    }
}

fn engine(fake: &Fake) -> GeminiEngine {
    GeminiEngine::new(GeminiSpec {
        binary: fake.binary.display().to_string(),
        model: None,
        effort: None,
        workspace: fake.dir.clone(),
        approval: true,
        home: None,
        ask_engine: None,
    })
}

async fn send(engine: &GeminiEngine, session: &mut Session, text: &str) -> GeminiOutcome {
    let cancel = CancellationToken::new();
    let mut on_event = |_e: TurnEvent| {};
    tokio::time::timeout(
        Duration::from_secs(60),
        engine.run_turn(session, text, &cancel, &Allow::default(), &mut on_event),
    )
    .await
    .expect("the turn ended")
    .expect("the turn may run")
}

fn request(models: &[&str]) -> CouncilRequest {
    CouncilRequest {
        seats: models.iter().map(|m| Seat::subscription(*m)).collect(),
        mode: CouncilMode::Answer,
        areas: Vec::new(),
    }
}

async fn council(
    engine: &GeminiEngine,
    session: &mut Session,
    text: &str,
    req: CouncilRequest,
    cancel: &CancellationToken,
    approver: &dyn Approver,
    events: &mut Vec<TurnEvent>,
) -> Result<GeminiOutcome, String> {
    let mut on_event = |e: TurnEvent| events.push(e);
    tokio::time::timeout(
        Duration::from_secs(90),
        engine.run_council(
            session,
            GeminiInput::text(text),
            req,
            cancel,
            approver,
            &mut on_event,
        ),
    )
    .await
    .expect("the council ended")
}

fn last_reply_texts(session: &Session) -> Vec<String> {
    let Some(SessionEvent::AssistantMessage { blocks, .. }) = session
        .events()
        .iter()
        .rev()
        .find(|e| matches!(e, SessionEvent::AssistantMessage { .. }))
    else {
        panic!("a reply");
    };
    blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::Text { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn prompt_text(call: &serde_json::Value) -> String {
    call["params"]["prompt"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

#[tokio::test]
async fn a_council_seats_new_read_only_sessions_and_the_chat_chairs() {
    let fake = Fake::new("text");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    let main = seed::mark(&s).expect("a mark").session;
    let processes_before = fake.processes();
    let sessions_before = fake.requests("session/new").len();
    // Every prompt from here asks to run a command: a seat's is refused
    // without a card, the chair's goes to the chat's approver.
    fake.set("approve");
    let cancel = CancellationToken::new();
    let allow = Allow::default();
    let mut events = Vec::new();
    let out = council(
        &engine,
        &mut s,
        "what now?",
        request(&["gemini-4-carbon", "gemini-4-neon"]),
        &cancel,
        &allow,
        &mut events,
    )
    .await
    .expect("the council ran");
    assert!(!out.is_error, "{out:?}");
    assert!(
        out.notices.iter().all(|n| !n.starts_with("council seat")),
        "{:?}",
        out.notices
    );

    // Two seats: each a new session on its own server, seeded with the
    // chat, asked the member prompt; one switched to its model.
    assert_eq!(fake.processes(), processes_before + 2);
    assert_eq!(fake.requests("session/new").len(), sessions_before + 2);
    let prompts = fake.requests("session/prompt");
    assert_eq!(prompts.len(), 4, "the first turn, two seats, the chair");
    let seat_prompts: Vec<&serde_json::Value> = prompts
        .iter()
        .filter(|p| prompt_text(p).contains("You are one member of a council"))
        .collect();
    assert_eq!(seat_prompts.len(), 2);
    for p in &seat_prompts {
        assert_ne!(p["params"]["sessionId"], main.as_str());
        let t = prompt_text(p);
        assert!(t.contains("one"), "the chat's log carried: {t}");
        assert!(t.contains("what now?"), "{t}");
    }
    assert!(
        fake.requests("session/set_config_option")
            .iter()
            .any(|c| c["params"]["value"] == "gemini-4-carbon"),
        "the carbon seat switched to its model"
    );
    // Read-only: both seats' requests were refused without a card; the
    // chair's went to his approver once and was allowed.
    let decisions: Vec<String> = fake
        .calls()
        .iter()
        .filter_map(|c| c["decision"]["optionId"].as_str().map(String::from))
        .collect();
    assert_eq!(decisions.iter().filter(|d| *d == "deny").count(), 2);
    assert_eq!(decisions.iter().filter(|d| *d == "allow").count(), 1);
    assert_eq!(*allow.0.lock().unwrap(), 1);

    // The chair: on the chat's own session, the chair prompt over the
    // seats' answers on the wire.
    let chair = prompts.last().unwrap();
    assert_eq!(chair["params"]["sessionId"], main.as_str());
    let wire = prompt_text(chair);
    assert!(wire.contains("what now?"), "{wire}");
    assert!(
        wire.contains("Left it alone."),
        "the seats' answers: {wire}"
    );

    // The log: his words as typed, and the chair's reply with each seat's
    // block and the record after its text.
    assert!(
        s.events()
            .iter()
            .any(|e| matches!(e, SessionEvent::UserMessage { text, .. } if text == "what now?"))
    );
    assert!(!s.events().iter().any(
        |e| matches!(e, SessionEvent::UserMessage { text, .. } if text.contains("one member of a council"))
    ));
    let texts = last_reply_texts(&s);
    assert_eq!(texts[0], "Removed it.");
    let seats: Vec<&String> = texts.iter().filter(|t| t.starts_with(SEAT_OPEN)).collect();
    assert_eq!(seats.len(), 2);
    assert!(seats.iter().all(|t| t.trim_end().ends_with(SEAT_CLOSE)));
    let record = texts.last().unwrap();
    let parsed = crate::council::parse_council_block(record).expect("the record");
    assert_eq!(parsed.seats.len(), 2);

    // Each seat's Running-tasks row went running → completed.
    let done = events
        .iter()
        .filter(|e| matches!(e, TurnEvent::SubagentStatus { status, .. } if status == "completed"))
        .count();
    assert_eq!(done, 2);

    // The chat's next turn is an ordinary one on its own session.
    fake.set("text");
    send(&engine, &mut s, "thanks").await;
    assert_eq!(fake.requests("session/new").len(), sessions_before + 2);
    let last = fake.requests("session/prompt");
    assert_eq!(last.last().unwrap()["params"]["sessionId"], main.as_str());
    assert_eq!(prompt_text(last.last().unwrap()), "thanks");
}

#[tokio::test]
async fn before_the_first_reply_a_council_is_refused_and_nothing_is_recorded() {
    let fake = Fake::new("text");
    let engine = engine(&fake);
    let mut s = Session::new();
    let before = s.events().len();
    let cancel = CancellationToken::new();
    let mut events = Vec::new();
    let err = council(
        &engine,
        &mut s,
        "hi",
        request(&["gemini-4-neon", "gemini-4-neon"]),
        &cancel,
        &Allow::default(),
        &mut events,
    )
    .await
    .expect_err("refused");
    assert_eq!(err, NOTHING_TO_READ);
    assert_eq!(s.events().len(), before);
    assert!(fake.requests("session/prompt").is_empty());
}

#[tokio::test]
async fn stopped_during_the_seats_no_chair_runs_and_the_log_says_so() {
    let fake = Fake::new("text");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    fake.set("hang");
    let cancel = CancellationToken::new();
    // Stop once both seats' prompts have gone.
    let stopper = async {
        let until = std::time::Instant::now() + Duration::from_secs(30);
        while fake.requests("session/prompt").len() < 3 && std::time::Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancel.cancel();
    };
    let allow = Allow::default();
    let mut events = Vec::new();
    let (out, ()) = tokio::join!(
        council(
            &engine,
            &mut s,
            "what now?",
            request(&["gemini-4-neon", "gemini-4-carbon"]),
            &cancel,
            &allow,
            &mut events,
        ),
        stopper
    );
    let out = out.expect("ran");
    assert!(out.interrupted);
    assert_eq!(out.stop_reason.as_deref(), Some("stopped"));
    let texts = last_reply_texts(&s);
    assert_eq!(texts[0], crate::council::STOPPED_REPLY);
    assert_eq!(texts.iter().filter(|t| t.starts_with(SEAT_OPEN)).count(), 2);
    // No chair: the prompts are the first and the two seats.
    assert_eq!(fake.requests("session/prompt").len(), 3);
    assert!(
        s.events()
            .iter()
            .any(|e| matches!(e, SessionEvent::UserMessage { text, .. } if text == "what now?"))
    );
}

#[tokio::test]
async fn no_seat_answering_is_an_ordinary_turn_with_a_notice() {
    let fake = Fake::new("text");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    // Signed out from here: no seat gets a session; the chair (an ordinary
    // turn on the chat's open session) fails as signed out too.
    fake.set("signed-out");
    let cancel = CancellationToken::new();
    let mut events = Vec::new();
    let out = council(
        &engine,
        &mut s,
        "what now?",
        request(&["gemini-4-neon", "gemini-4-neon"]),
        &cancel,
        &Allow::default(),
        &mut events,
    )
    .await
    .expect("ran");
    assert!(
        out.notices
            .iter()
            .any(|n| n == "no council seat answered; answered as an ordinary turn"),
        "{:?}",
        out.notices
    );
    assert_eq!(
        out.notices
            .iter()
            .filter(|n| n.starts_with("council seat "))
            .count(),
        2
    );
    // The chair's prompt went with his words alone.
    let prompts = fake.requests("session/prompt");
    assert_eq!(prompt_text(prompts.last().unwrap()), "what now?");
    let texts = last_reply_texts(&s);
    assert!(!texts.iter().any(|t| t.starts_with(SEAT_OPEN)));
}

/// Item 1181 follow-up: one real seat, every event printed (1 Gemini turn).
#[tokio::test]
#[ignore]
async fn live_probe_one_seat() {
    if std::env::var("NIGHTLOOM_GEMINI_LIVE").is_err() {
        return;
    }
    let dir = std::path::PathBuf::from(std::env::var("NIGHTLOOM_GEMINI_LIVE_DIR").unwrap());
    let spec = GeminiSpec {
        binary: crate::gemini::status::configured_binary(),
        model: None,
        effort: Some("low".into()),
        workspace: dir.clone(),
        approval: true,
        home: None,
        ask_engine: None,
    };
    let mut s = Session::new();
    s.record_user("Remember the code word PLUM-42.");
    let history = s.messages();
    let req = request(&["gemini-4-hydrogen"]);
    let mut on = |i: usize, e: TurnEvent| {
        let line = format!("{e:?}");
        println!("SEAT{i} {}", line.chars().take(400).collect::<String>());
    };
    let results = super::run_seats(
        &spec,
        &history,
        &req,
        "Is PLUM-42 a good code word? One sentence.",
        7,
        &CancellationToken::new(),
        &mut on,
    )
    .await;
    for r in &results {
        println!(
            "RESULT text={:?} error={:?} model={:?}",
            r.text, r.error, r.model
        );
    }
}

#[tokio::test]
async fn a_seat_that_ends_without_a_word_is_asked_once_to_write_it_out() {
    let fake = Fake::new("text");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    fake.set("silent-seat");
    let cancel = CancellationToken::new();
    let mut events = Vec::new();
    let out = council(
        &engine,
        &mut s,
        "what now?",
        request(&["gemini-4-neon", "gemini-4-carbon"]),
        &cancel,
        &Allow::default(),
        &mut events,
    )
    .await
    .expect("ran");
    assert!(
        out.notices.iter().all(|n| !n.starts_with("council seat")),
        "{:?}",
        out.notices
    );
    let prompts = fake.requests("session/prompt");
    // The first turn, two seats asked twice each, the chair.
    assert_eq!(prompts.len(), 6);
    assert_eq!(
        prompts
            .iter()
            .filter(|p| prompt_text(p) == super::WRITE_IT_OUT)
            .count(),
        2
    );
    let wire = prompt_text(prompts.last().unwrap());
    assert!(wire.contains("Written out."), "{wire}");
    let texts = last_reply_texts(&s);
    assert_eq!(texts.iter().filter(|t| t.starts_with(SEAT_OPEN)).count(), 2);
}
