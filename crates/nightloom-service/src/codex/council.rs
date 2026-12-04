//! The council on a ChatGPT chat (item 1121 wave 2, piece c): the shape of
//! `crate::council` with Codex doing each part.
//!
//! - **Seats.** Each seat is an ephemeral fork of the chat's thread where
//!   the chat stands (`thread/fork {ephemeral: true}`, the aside's way, so
//!   nothing reaches his Codex history), in a **read-only** sandbox, asked
//!   `council::member_prompt` on its own `codex app-server` — one server
//!   serves one turn at a time in Nightloom's client, so parallel seats need
//!   one each; the process goes when the seat ends. Each carries the whole
//!   thread, as a forked Claude seat carries the CLI session.
//! - **The chair** is the chat's own next turn: his typed text in the log,
//!   `council::chair_prompt` over the anonymised answers on the wire.
//! - **The record.** The seat blocks and the `<council>` record go into the
//!   chair's reply before it closes ([`CouncilTail`], pushed by
//!   `engine::turn`), exactly as `agent_turn` writes them, so the
//!   transcript's chip, the folded seats and the next turn's areas read
//!   them unchanged.
//!
//! Seats are ChatGPT models (the window's popover lists `codex_models` on a
//! ChatGPT chat). Before the chat's first reply there is no thread to fork:
//! refused in a sentence, nothing recorded.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use nightloom_core::{ContentBlock, Session, Usage};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::attach::CodexInput;
use super::client::{Client, ClientError};
use super::engine::{self, AGENT, CodexEngine, CodexOutcome, CodexSpec};
use super::thread_sync::{self, Mark};
use crate::council::{self, CouncilRecord, CouncilRequest, SEAT_TASK_TYPE, Seat, SeatResult};
use crate::{Approver, Decision, PendingCall, TurnEvent};

/// What a council is refused with before the chat's first ChatGPT reply.
pub const NOTHING_TO_FORK: &str = "Send to the council after this chat's first ChatGPT reply: there is no conversation for its members to read yet.";

/// The seats' answers and the chair's words as they stream, for the
/// blocks the chair's reply closes with.
#[derive(Debug, Clone)]
pub struct CouncilTail {
    request: CouncilRequest,
    results: Vec<SeatResult>,
    /// The chair's reply text so far (its `TextDelta`s), for the record's
    /// areas (`council::areas_from_chair`).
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

/// A seat asks nothing: its sandbox is read-only and it never asks.
struct NoAsks;

#[async_trait::async_trait]
impl Approver for NoAsks {
    async fn approve(&self, _call: &PendingCall<'_>) -> Decision {
        Decision::Deny("a council seat only reads".into())
    }
}

/// Fork `at` for a seat: ephemeral, read-only, never asking.
async fn seat_fork(client: &Client, at: &Mark, spec: &CodexSpec) -> Result<String, ClientError> {
    let mut params = json!({
        "threadId": at.thread,
        "cwd": spec.workspace.to_string_lossy(),
        "approvalPolicy": "never",
        "sandbox": "read-only",
        "config": engine::thread_config(spec),
        "ephemeral": true,
    });
    if let Some(turn) = &at.turn {
        params["lastTurnId"] = json!(turn);
    }
    if let Some(model) = &spec.model {
        params["model"] = json!(model);
    }
    let forked = client
        .request_within("thread/fork", params, std::time::Duration::from_secs(30))
        .await?;
    forked
        .pointer("/thread/id")
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| ClientError::Rpc {
            code: 0,
            message: "Codex forked the thread without naming the fork".into(),
            data: None,
        })
}

/// One seat's run: its answer, or why there is none.
struct SeatRun {
    text: String,
    usage: Usage,
    tool_uses: u32,
    model: Option<String>,
    error: Option<String>,
}

/// Run one seat on its own app-server. Its events go out through `emit`.
async fn run_seat(
    spec: CodexSpec,
    at: Mark,
    prompt: String,
    cancel: CancellationToken,
    emit: &mut (dyn FnMut(TurnEvent) + Send),
) -> SeatRun {
    let mut said = String::new();
    let mut tool_uses = 0u32;
    let mut on_event = |e: TurnEvent| {
        match &e {
            TurnEvent::TextDelta { text } => said.push_str(text),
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
    let mut client = match engine::start_server(&spec).await {
        Ok(c) => c,
        Err(why) => return failed(why),
    };
    let mut loaded = None;
    let made = async {
        thread_sync::load(&client, &mut loaded, &at.thread, &spec).await?;
        seat_fork(&client, &at, &spec).await
    }
    .await;
    let fork = match made {
        Ok(fork) => fork,
        Err(e) if engine::says_signed_out(&e) => {
            return failed(super::status::SIGNED_OUT.to_string());
        }
        Err(e) => return failed(format!("Codex could not fork the chat for this seat: {e}")),
    };
    let mut scratch = Session::new();
    scratch.record_agent_session(AGENT, fork.clone());
    let mut loaded = Some(fork);
    let mut out = CodexOutcome {
        model: spec.model.clone(),
        ..CodexOutcome::default()
    };
    let (_keep, mut steers) = tokio::sync::mpsc::unbounded_channel();
    let input = [json!({ "type": "text", "text": prompt })];
    engine::turn(
        &mut client,
        &mut loaded,
        &spec,
        &mut scratch,
        &input,
        &cancel,
        &NoAsks,
        &mut on_event,
        &mut out,
        &mut steers,
    )
    .await;
    drop(client);
    let text = said.trim().to_string();
    let error = if cancel.is_cancelled() {
        Some("stopped".to_string())
    } else if text.is_empty() {
        Some(if out.is_error {
            out.stop_reason
                .clone()
                .unwrap_or_else(|| "no answer".into())
                .trim_start_matches("error: ")
                .to_string()
        } else {
            "no answer".to_string()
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

/// Run every seat of `request` over `dump` in parallel, each forking the
/// chat's thread at `at`, and return their results in roster order,
/// labelled by the shuffle. `on_event(seat, event)` gets each seat's
/// stream and its Running-tasks row (`SubagentStatus`, key `seat_key`).
pub async fn run_seats(
    base: &CodexSpec,
    at: &Mark,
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
        spec.model = Some(seat.model.clone());
        // A seat answers in one go; its effort is the model's own default.
        spec.effort = None;
        let angle = Some(council::copy_position(&request.seats, i));
        let area =
            (!request.areas.is_empty()).then(|| request.areas[i % request.areas.len()].clone());
        let prompt = council::member_prompt(request.mode, dump, n - 1, angle, area.as_deref());
        let tx = tx.clone();
        let at = at.clone();
        let cancel = cancel.clone();
        async move {
            let began = Instant::now();
            let mut emit = move |e: TurnEvent| {
                let _ = tx.send((i, e));
            };
            let run = run_seat(spec, at, prompt, cancel, &mut emit).await;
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
                // A ChatGPT plan: no dollar figure.
                cost_usd: None,
                duration_ms,
                forked: true,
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

impl CodexEngine {
    /// A council turn in `session`: the seats on forks of the chat's thread,
    /// then the chair as the chat's turn (`run_turn_with`) with the chair
    /// prompt on the wire, his words in the log, and the seats' blocks and
    /// the record in its reply.
    ///
    /// `Err` (nothing recorded) when the turn may not run here or the chat
    /// has no reply to fork yet. Stopped during the seats: his message and
    /// a reply saying so with the seats' answers as far as they got, as on
    /// a Claude chat. No seat answered: an ordinary turn, with a notice.
    pub async fn run_council(
        &self,
        session: &mut Session,
        mut input: CodexInput,
        mut request: CouncilRequest,
        cancel: &CancellationToken,
        approver: &dyn Approver,
        on_event: &mut (dyn FnMut(TurnEvent) + Send),
    ) -> Result<CodexOutcome, String> {
        engine::can_run_in(session)?;
        let at = thread_sync::mark(session)
            .filter(|m| !m.thread.is_empty())
            .ok_or_else(|| NOTHING_TO_FORK.to_string())?;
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
        let results = run_seats(&spec, &at, &request, &typed, seed, cancel, &mut on_seat).await;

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
            return Ok(CodexOutcome {
                interrupted: true,
                stop_reason: Some("stopped".into()),
                model: spec.model.clone(),
                notices: vec!["stopped during the council's seats; no chair ran".into()],
                ..CodexOutcome::default()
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
