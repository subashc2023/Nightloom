//! Item 1204 (c) through a whole turn: a stand-in CLI calls
//! `use_saved_login`; the turn shows a card; on *Allow once* the page is
//! filled (the window's fill, stood in for here: it records the call) and
//! the tool's answer holds the username only; on *Deny* nothing is filled;
//! *Always for this site* fills the next call with no card.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use nightloom_core::tool::{CancellationToken, Tool};
use nightloom_core::{ChatKind, ChatMode, Session};

use super::*;
use crate::agent::ask::{Answer, AskGate};
use crate::agent::{AgentSpec, ClaudeCodeAgent};
use crate::agent_turn::{
    AgentTurnEnd, AgentTurnRun, ApprovalPrompt, ProjectGrant, TurnEnv, run_agent_turn,
};
use crate::turn::{TurnEvent, TurnInput};
use crate::turn_timing::{self, TurnTiming};

/// What the window's fill would type: it never reaches the model.
const FAKE_PW: &str = "pwFAKE1204turnK2mN8";

/// A stand-in `claude` that asks to use a saved login for github.com
/// (once per turn: `$D/asked`), and on the resume reports the call done.
fn stand_in(root: &Path, ask_dir: &Path) -> String {
    let body = format!(
        r##"#!/bin/sh
D="{d}"
A="{a}"
printf '%s\n' '{{"type":"system","subtype":"init","cwd":"x","tools":[],"mcp_servers":[],"model":"claude-haiku-4-5","permissionMode":"default","session_id":"s-1204"}}'
if [ ! -f "$D/asked" ]; then
  touch "$D/asked"
  printf '%s\n' '{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"toolu_l","name":"mcp__nightloom__use_saved_login","input":{{"host":"github.com"}}}}]}},"parent_tool_use_id":null}}'
  printf '%s\n' '{{"type":"result","subtype":"success","stop_reason":"tool_deferred","terminal_reason":"tool_deferred","is_error":false,"num_turns":1,"result":"","permission_denials":[],"session_id":"s-1204","deferred_tool_use":{{"id":"toolu_l","name":"mcp__nightloom__use_saved_login","input":{{"host":"github.com"}}}}}}'
  exit 0
fi
cp "$A/decision.json" "$D/decision-seen.json" 2>/dev/null
printf '%s\n' '{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"text","text":"done"}}]}},"parent_tool_use_id":null}}'
printf '%s\n' '{{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"done","session_id":"s-1204","stop_reason":"end_turn","usage":{{"input_tokens":3,"output_tokens":2}}}}'
"##,
        d = root.display(),
        a = ask_dir.display(),
    );
    let path = root.join("claude-1204");
    std::fs::write(&path, body).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

/// The window: answers the card with `answer`, and stands in for the
/// browser's fill — it records each fill and "types" the fake password.
struct LoginEnv {
    ask: Arc<AskGate>,
    answer: Mutex<Option<Answer>>,
    cards: Mutex<Vec<String>>,
    fills: Mutex<Vec<(String, LoginPick)>>,
    sent: Mutex<Vec<String>>,
    typed: Mutex<Vec<String>>,
    timing: Arc<TurnTiming>,
}

#[async_trait::async_trait]
impl TurnEnv for LoginEnv {
    fn event(&self, _chat: &str, event: &TurnEvent) {
        self.sent
            .lock()
            .unwrap()
            .push(serde_json::to_string(event).unwrap());
    }
    fn notice(&self, text: String) {
        self.sent.lock().unwrap().push(text);
    }
    fn approval(&self, prompt: &ApprovalPrompt<'_>) {
        self.cards
            .lock()
            .unwrap()
            .push(format!("{} {}", prompt.name, prompt.input));
        let a = self.answer.lock().unwrap().clone().unwrap();
        self.ask.answer(prompt.id, a);
    }
    async fn grant_to_project(&self, _dir: &Path) -> ProjectGrant {
        ProjectGrant::NoProject
    }
    fn timing(&self) -> Option<Arc<TurnTiming>> {
        Some(self.timing.clone())
    }
    async fn fill_saved_login(
        &self,
        _chat: &str,
        host: &str,
        pick: &LoginPick,
    ) -> Result<FilledLogin, String> {
        self.fills
            .lock()
            .unwrap()
            .push((host.to_string(), pick.clone()));
        self.typed.lock().unwrap().push(FAKE_PW.to_string());
        Ok(FilledLogin {
            item_id: "item-1".into(),
            username: "octo".into(),
            partial: false,
        })
    }
}

struct Rig {
    root: PathBuf,
    ask_dir: PathBuf,
    session: Session,
    agent: ClaudeCodeAgent,
    env: LoginEnv,
}

fn rig(tag: &str) -> Rig {
    let root = std::env::temp_dir().join(format!("nl-1204-{tag}-{}", uuid::Uuid::new_v4()));
    let logs = root.join("sessions");
    std::fs::create_dir_all(&logs).unwrap();
    let session = Session::start(&logs, ChatMode::Normal, ChatKind::Build).unwrap();
    let ask_dir = logs.join("ask").join(&session.id);
    let mut spec = AgentSpec::new(&root);
    spec.binary = stand_in(&root, &ask_dir);
    let mut agent = ClaudeCodeAgent::new(spec);
    agent.set_ask_dir(ask_dir.clone());
    let env = LoginEnv {
        ask: Arc::new(AskGate::new()),
        answer: Mutex::new(None),
        cards: Mutex::default(),
        fills: Mutex::default(),
        sent: Mutex::default(),
        typed: Mutex::default(),
        timing: TurnTiming::begin(turn_timing::DESKTOP, None, Some(root.join("t.log"))),
    };
    Rig {
        root,
        ask_dir,
        session,
        agent,
        env,
    }
}

async fn turn(r: &mut Rig, answer: Answer) {
    *r.env.answer.lock().unwrap() = Some(answer);
    let _ = std::fs::remove_file(r.root.join("asked"));
    let _ = std::fs::remove_file(r.root.join("decision-seen.json"));
    let chat = r.session.id.clone();
    let cancel = CancellationToken::new();
    let ask = r.env.ask.clone();
    let end = run_agent_turn(
        AgentTurnRun {
            agent: &mut r.agent,
            session: &mut r.session,
            chat_id: &chat,
            input: TurnInput::from("sign in to github"),
            spoken: false,
            wire_note: None,
            council: None,
            cancel: &cancel,
            ask_dir: Some(r.ask_dir.clone()),
            ask: &ask,
        },
        &r.env,
    )
    .await;
    assert!(
        matches!(end, Ok(AgentTurnEnd::Done { .. })),
        "{:?}",
        end.err()
    );
}

fn decision(r: &Rig) -> String {
    std::fs::read_to_string(r.root.join("decision-seen.json")).unwrap_or_default()
}

async fn tool_says(r: &Rig) -> Result<String, String> {
    UseSavedLogin::new(&r.ask_dir)
        .call(json!({"host": "github.com"}), &CancellationToken::new())
        .await
}

const ALLOW: Answer = Answer::Allow {
    updated_input: None,
    plan_then: None,
    grant: None,
};

#[tokio::test]
async fn allow_fills_and_the_tool_says_the_username_only() {
    let mut r = rig("allow");
    turn(&mut r, ALLOW).await;
    let cards = r.env.cards.lock().unwrap().clone();
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert!(cards[0].contains(GATE_MATCHER) && cards[0].contains("github.com"));
    let fills = r.env.fills.lock().unwrap().clone();
    assert_eq!(
        fills,
        [("github.com".to_string(), LoginPick::Account(None))]
    );
    assert!(
        decision(&r).contains(r#""decision":"allow""#),
        "{}",
        decision(&r)
    );
    let said = tool_says(&r).await.unwrap();
    assert!(said.starts_with("Filled as octo on github.com"), "{said}");
    assert!(!said.contains(FAKE_PW));
    // The typed value reached nothing the model or the window reads.
    for s in r.env.sent.lock().unwrap().iter().chain(cards.iter()) {
        assert!(!s.contains(FAKE_PW), "{s}");
    }
    let h = history(&r.ask_dir);
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].outcome, Outcome::AllowedOnce);
    assert!(
        always(&r.ask_dir).is_empty(),
        "once keeps no standing allow"
    );
    let _ = std::fs::remove_dir_all(&r.root);
}

#[tokio::test]
async fn deny_fills_nothing_and_the_tool_says_declined() {
    let mut r = rig("deny");
    turn(
        &mut r,
        Answer::Deny {
            reason: DECLINED.into(),
        },
    )
    .await;
    assert_eq!(r.env.cards.lock().unwrap().len(), 1);
    assert!(r.env.fills.lock().unwrap().is_empty(), "nothing filled");
    assert!(
        decision(&r).contains(r#""decision":"deny""#),
        "{}",
        decision(&r)
    );
    assert_eq!(tool_says(&r).await.unwrap_err(), DECLINED);
    assert_eq!(history(&r.ask_dir)[0].outcome, Outcome::Denied);
    let _ = std::fs::remove_dir_all(&r.root);
}

#[tokio::test]
async fn always_for_this_site_fills_the_next_call_with_no_card() {
    let mut r = rig("always");
    turn(
        &mut r,
        Answer::AllowForChat {
            updated_input: Some(json!({"host": "github.com", "username": "octo"})),
        },
    )
    .await;
    assert_eq!(
        r.env.fills.lock().unwrap()[0].1,
        LoginPick::Account(Some("octo".into()))
    );
    assert!(always_for(&r.ask_dir, "github.com").is_some());
    let _ = tool_says(&r).await.unwrap();
    // The next call: no card, the kept item filled.
    turn(
        &mut r,
        Answer::Deny {
            reason: "unused".into(),
        },
    )
    .await;
    assert_eq!(r.env.cards.lock().unwrap().len(), 1, "no second card");
    assert_eq!(
        r.env.fills.lock().unwrap()[1].1,
        LoginPick::Item("item-1".into())
    );
    assert!(tool_says(&r).await.unwrap().starts_with("Filled as octo"));
    let h = history(&r.ask_dir);
    assert_eq!(h[0].outcome, Outcome::ByAlways);
    assert_eq!(h[1].outcome, Outcome::Always);
    // Revoked: the next call asks again.
    revoke_always(&r.ask_dir, "github.com").unwrap();
    turn(&mut r, ALLOW).await;
    assert_eq!(r.env.cards.lock().unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&r.root);
}
