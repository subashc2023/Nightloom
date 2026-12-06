//! The council on a Gemini chat (item 1181): the shape of
//! `crate::council` with Antigravity doing each part, mirroring
//! `crate::codex::council`.
//!
//! - **Seats.** ACP has no fork, so each seat is a **new** ACP session on
//!   its own `agy acp` server (one server runs one prompt at a time in
//!   Nightloom's client, so parallel seats need one each; the process goes
//!   when the seat ends), seeded with the chat's live log as text in front
//!   of `council::member_prompt` (`crate::agent::carry_messages`, the shape
//!   a cold Claude seat carries). **Read-only:** every
//!   `session/request_permission` a seat raises is answered `reject_once`
//!   without a card ([`NoAsks`]).
//! - **The chair** is the chat's own next turn (`run_turn_with`, so its
//!   mark and re-seeding stay right): his typed text in the log,
//!   `council::chair_prompt` over the anonymised answers on the wire.
//! - **The record.** The seat blocks and the `<council>` record go into the
//!   chair's reply before it closes ([`CouncilTail`], pushed by
//!   `engine::turn`), exactly as `agent_turn` writes them.
//!
//! Seats are Gemini models (the window's popover lists the Gemini models on
//! a Gemini chat). Before the chat's first Gemini reply: refused in a
//! sentence, nothing recorded (as on ChatGPT).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use nightloom_core::{ContentBlock, Message, Session, Usage};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::attach::GeminiInput;
use super::engine::{self, GeminiEngine, GeminiOutcome, GeminiSpec, Live};
use crate::council::{self, CouncilRecord, CouncilRequest, SEAT_TASK_TYPE, Seat, SeatResult};
use crate::{Approver, Decision, PendingCall, TurnEvent};

/// What a council is refused with before the chat's first Gemini reply.
pub const NOTHING_TO_READ: &str = "Send to the council after this chat's first Gemini reply: there is no conversation for its members to read yet.";

/// The second prompt a seat that ended its first without a word is sent.
pub const WRITE_IT_OUT: &str = "You ended without writing your answer. Write it now, as text, in the output form asked for above.";

/// The seats' answers and the chair's words as they stream, for the
/// blocks the chair's reply closes with.
#[derive(Debug, Clone)]
pub struct CouncilTail {
    request: CouncilRequest,
    results: Vec<SeatResult>,
    /// The chair's reply text so far, for the record's areas.
    said: Arc<Mutex<String>>,
}

impl CouncilTail {
    /// The blocks to push before the chair's reply closes: each seat's
    /// block, then the record.
    pub fn blocks(&self) -> Vec<ContentBlock> {
        let chair = self.said.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let mut out: Vec<ContentBlock> = self
            .results
            .iter()
            .map(|r| ContentBlock::Text {
                text: council::seat_block(r),
            })
            .collect();
        let record = CouncilRecord::new(
            self.request.mode,
            &self.results,
            &self.request.areas,
            &chair,
        );
        out.push(ContentBlock::Text {
            text: council::council_block(&record),
        });
        out
    }
}

/// A seat only reads: every permission it raises is refused without a
/// card, and a question it asks has no one to answer it.
struct NoAsks;

#[async_trait::async_trait]
impl Approver for NoAsks {
    async fn approve(&self, _call: &PendingCall<'_>) -> Decision {
        Decision::Deny("a council seat only reads".into())
    }
}

/// One seat's run: its answer, or why there is none.
struct SeatRun {
    text: String,
    usage: Usage,
    tool_uses: u32,
    model: Option<String>,
    error: Option<String>,
}

/// Run one seat on its own `agy acp`: a new session, the seat's model, the
/// seeded prompt. Its events go out through `emit`.
async fn run_seat(
    spec: GeminiSpec,
    seeded: String,
    cancel: CancellationToken,
    emit: &mut (dyn FnMut(TurnEvent) + Send),
) -> SeatRun {
    // A lock, not a borrow: whether the seat said anything is read between
    // its prompts.
    let said = Mutex::new(String::new());
    let mut tool_uses = 0u32;
    let mut on_event = |e: TurnEvent| {
        match &e {
            TurnEvent::TextDelta { text } => said
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push_str(text),
            TurnEvent::ToolCall { .. } => tool_uses += 1,
            _ => {}
        }
        emit(e);
    };
    let failed = |why: String| SeatRun {
        text: String::new(),
        usage: Usage::default(),
        tool_uses: 0,
        model: spec.model.clone(),
        error: Some(why),
    };
    let (client, answer) = match engine::start_server(&spec).await {
        Ok(started) => started,
        Err(why) => return failed(why),
    };
    let mut live = Live::default();
    live.client = Some(client);
    live.caps = answer
        .get("agentCapabilities")
        .cloned()
        .unwrap_or(Value::Null);
    let cwd = spec.workspace.to_string_lossy().into_owned();
    let sid = match engine::new_session(&mut live, &cwd).await {
        Ok(sid) => sid,
        Err(fail) => return failed(fail.why),
    };
    let mut out = GeminiOutcome {
        model: spec.model.clone(),
        ..GeminiOutcome::default()
    };
    engine::configure(&mut live, &spec, &sid, &mut out).await;
    // The seat's own log, thrown away: nothing reaches the chat's.
    let mut scratch = Session::new();
    let prompt = vec![json!({ "type": "text", "text": seeded })];
    let client = live.client.as_mut().expect("started above");
    let gone = engine::turn(
        client,
        &sid,
        &spec,
        &mut scratch,
        prompt,
        None,
        &cancel,
        &NoAsks,
        &mut on_event,
        &mut out,
    )
    .await;
    // Measured 2026-12-05 against agy 1.5.24: a seat told to search ran its
    // searches and thought, then ended its prompt `end_turn` with no message
    // text at all. Once, it is asked for the answer it worked out.
    let silent = said
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .trim()
        .is_empty();
    if silent && !cancel.is_cancelled() && !out.is_error && !gone {
        out.notices.clear();
        let again = vec![json!({ "type": "text", "text": WRITE_IT_OUT })];
        let client = live.client.as_mut().expect("started above");
        engine::turn(
            client,
            &sid,
            &spec,
            &mut scratch,
            again,
            None,
            &cancel,
            &NoAsks,
            &mut on_event,
            &mut out,
        )
        .await;
    }
    drop(live);
    let said = said.into_inner().unwrap_or_else(|p| p.into_inner());
    let text = said.trim().to_string();
    let error = if cancel.is_cancelled() {
        Some("stopped".to_string())
    } else if text.is_empty() {
        Some(if out.is_error {
            out.stop_reason
                .clone()
                .unwrap_or_else(|| "no answer".into())
                .trim_start_matches(nightloom_core::SIGNED_OUT_REASON)
                .trim_start_matches("error: ")
                .to_string()
        } else {
            match out.stop_reason.as_deref() {
                Some(r) if r != "end_turn" => format!("no answer ({r})"),
                _ => "no answer".to_string(),
            }
        })
    } else {
        None
    };
    SeatRun {
        text,
        usage: out.usage,
        tool_uses,
        model: out.model.clone().or(spec.model.clone()),
        error,
    }
}

#[allow(clippy::too_many_arguments)]
fn status(
    seed: u64,
    i: usize,
    seat: &Seat,
    status: &str,
    started: Instant,
    usage: Usage,
    tool_uses: u32,
) -> TurnEvent {
    TurnEvent::SubagentStatus {
        tool_use_id: council::seat_key(seed, i),
        task_id: council::seat_key(seed, i),
        subagent_type: SEAT_TASK_TYPE.into(),
        description: format!("Seat {} · {}", i + 1, seat.model),
        prompt: String::new(),
        status: status.into(),
        background: true,
        model: Some(seat.model.clone()),
        tokens: usage.input_tokens + usage.output_tokens,
        tool_uses,
        duration_ms: started.elapsed().as_millis() as u64,
        usage,
        rounds: 0,
    }
}

/// Run every seat of `request` in parallel, each a new session seeded with
/// `history` (the chat's live log before `dump`) and its member prompt over
/// `dump`, and return their results in roster order, labelled by the
/// shuffle. `on_event(seat, event)` gets each seat's stream and its
/// Running-tasks row (`SubagentStatus`, key `seat_key`).
#[allow(clippy::too_many_arguments)]
pub async fn run_seats(
    base: &GeminiSpec,
    history: &[Message],
    request: &CouncilRequest,
    dump: &str,
    seed: u64,
    cancel: &CancellationToken,
    on_event: &mut (dyn FnMut(usize, TurnEvent) + Send),
) -> Vec<SeatResult> {
    let n = request.seats.len();
    let perm = council::shuffle(n, seed);
    let mut labels = vec![String::new(); n];
    for (p, &seat) in perm.iter().enumerate() {
        labels[seat] = council::label(p);
    }
    let started = Instant::now();
    for (i, seat) in request.seats.iter().enumerate() {
        on_event(
            i,
            status(seed, i, seat, "running", started, Usage::default(), 0),
        );
    }
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(usize, TurnEvent)>();
    let runs = request.seats.iter().enumerate().map(|(i, seat)| {
        let mut spec = base.clone();
        // An empty id is Antigravity's own default.
        spec.model = Some(seat.model.clone()).filter(|m| !m.trim().is_empty());
        // A seat answers in one go; its thinking level is the model's own.
        spec.effort = None;
        // Every permission it raises goes to `NoAsks`, which refuses it.
        spec.approval = true;
        // The chat's turns keep the model list; a seat does not write it.
        spec.home = None;
        let angle = Some(council::copy_position(&request.seats, i));
        let area =
            (!request.areas.is_empty()).then(|| request.areas[i % request.areas.len()].clone());
        let prompt = council::member_prompt(request.mode, dump, n - 1, angle, area.as_deref());
        let seeded = crate::agent::carry_messages(history, &prompt);
        let tx = tx.clone();
        let cancel = cancel.clone();
        async move {
            let began = Instant::now();
            let mut emit = move |e: TurnEvent| {
                let _ = tx.send((i, e));
            };
            let run = run_seat(spec, seeded, cancel, &mut emit).await;
            (i, began.elapsed().as_millis() as u64, run, angle, area)
        }
    });
    let all = futures::future::join_all(runs);
    drop(tx);
    tokio::pin!(all);
    let outcomes = loop {
        tokio::select! {
            biased;
            Some((i, e)) = rx.recv() => on_event(i, e),
            outcomes = &mut all => break outcomes,
        }
    };
    while let Ok((i, e)) = rx.try_recv() {
        on_event(i, e);
    }
    let mut results: Vec<SeatResult> = outcomes
        .into_iter()
        .map(|(i, duration_ms, run, angle, area)| {
            let seat = &request.seats[i];
            on_event(
                i,
                status(
                    seed,
                    i,
                    seat,
                    if run.error.is_some() {
                        "failed"
                    } else {
                        "completed"
                    },
                    started,
                    run.usage,
                    run.tool_uses,
                ),
            );
            SeatResult {
                seat: seat.clone(),
                index: i,
                label: labels[i].clone(),
                sources: council::seat_sources(&run.text, &[]),
                text: run.text,
                searches: 0,
                tool_uses: run.tool_uses,
                usage: run.usage,
                // A Google AI Pro plan: no dollar figure.
                cost_usd: None,
                duration_ms,
                // A new session given the chat as text, not a fork.
                forked: false,
                model: run.model,
                angle: angle.filter(|(_, c)| *c > 1),
                area,
                error: run.error,
            }
        })
        .collect();
    results.sort_by_key(|r| r.index);
    results
}

impl GeminiEngine {
    /// A council turn in `session`: the seats on new sessions seeded with
    /// the chat, then the chair as the chat's turn (`run_turn_with`) with
    /// the chair prompt on the wire, his words in the log, and the seats'
    /// blocks and the record in its reply.
    ///
    /// `Err` (nothing recorded) when the turn may not run here or the chat
    /// has no Gemini reply yet. Stopped during the seats: his message and
    /// a reply saying so with the seats' answers as far as they got, as on
    /// a Claude or ChatGPT chat. No seat answered: an ordinary turn, with a
    /// notice.
    pub async fn run_council(
        &self,
        session: &mut Session,
        mut input: GeminiInput,
        mut request: CouncilRequest,
        cancel: &CancellationToken,
        approver: &dyn Approver,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<GeminiOutcome, String> {
        engine::can_run_in(session)?;
        if !engine::is_gemini_chat(session) {
            return Err(NOTHING_TO_READ.to_string());
        }
        request.validate().map_err(|e| e.to_string())?;
        if request.areas.is_empty() {
            request.areas = council::areas_for_next(session);
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        let typed = input.text.clone();
        let spec = self.spec();
        // The live log before his message (not yet recorded): the seats'
        // own prompt holds his words.
        let history = session.messages();
        // A seat's stream goes out as a subagent's does (backlog 169).
        let mut on_seat = |seat: usize, e: TurnEvent| {
            let e = if matches!(e, TurnEvent::SubagentStatus { .. }) {
                e
            } else {
                TurnEvent::Subagent {
                    parent_tool_use_id: council::seat_key(seed, seat),
                    event: Box::new(e),
                }
            };
            on_event(e);
        };
        let results = run_seats(
            &spec,
            &history,
            &request,
            &typed,
            seed,
            cancel,
            &mut on_seat,
        )
        .await;

        if cancel.is_cancelled() {
            session.record_user_with_attachments(
                typed.clone(),
                input.images.clone(),
                input.documents.clone(),
            );
            let model = engine::label(&spec, None);
            let mut rec = crate::Recorder::new(session, model);
            rec.default_cache_ttl(None);
            rec.push_block(ContentBlock::Text {
                text: council::STOPPED_REPLY.into(),
            });
            for r in &results {
                rec.push_block(ContentBlock::Text {
                    text: council::seat_block(r),
                });
            }
            rec.finish(Some("end_turn"));
            return Ok(GeminiOutcome {
                interrupted: true,
                stop_reason: Some("stopped".into()),
                model: spec.model.clone(),
                notices: vec!["stopped during the council's seats; no chair ran".into()],
                ..GeminiOutcome::default()
            });
        }

        let mut notices: Vec<String> = results
            .iter()
            .filter(|r| r.error.is_some())
            .map(|r| {
                format!(
                    "council seat {} ({}) did not answer: {}",
                    r.index + 1,
                    r.seat.model,
                    r.error.as_deref().unwrap_or("")
                )
            })
            .collect();
        let answered = results.iter().filter(|r| r.error.is_none()).count();
        let said = Arc::new(Mutex::new(String::new()));
        if answered == 0 {
            notices.push("no council seat answered; answered as an ordinary turn".into());
        } else {
            let answers = council::anonymised(&results);
            input.wire = Some(council::chair_prompt(
                request.mode,
                &typed,
                &answers,
                &request.areas,
            ));
            input.council = Some(CouncilTail {
                request,
                results,
                said: said.clone(),
            });
        }
        let mut on_chair = |e: TurnEvent| {
            if let TurnEvent::TextDelta { text } = &e {
                said.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push_str(text);
            }
            on_event(e);
        };
        let mut out = self
            .run_turn_with(session, input, cancel, approver, &mut on_chair)
            .await?;
        out.notices.extend(notices);
        Ok(out)
    }
}

#[cfg(all(test, unix))]
#[path = "tests_1181c.rs"]
mod tests;
