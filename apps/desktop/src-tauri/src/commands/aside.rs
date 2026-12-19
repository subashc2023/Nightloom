//! Aside commands: asking an aside question beside a chat, and cancelling one (moved from main.rs, item 642).

#[allow(unused_imports)]
use crate::*;

/// An aside's answer (nightshift backlog 081): the model's text, what the
/// CLI estimated it would have cost, and nothing that touches the chat.
#[derive(Serialize)]
pub(crate) struct AsideResult {
    answer: String,
    /// The CLI's estimate of the API cost — not a bill under a subscription.
    /// What this answer itself added (item 675): the fork's process
    /// restores the chat's running cost, which the agent takes off.
    cost_usd: Option<f64>,
    /// The aside read the chat's prefix from cache: this many tokens.
    cache_read: u64,
    is_error: bool,
    notices: Vec<String>,
    /// The model the CLI resolved (backlog 283): the aside's answer is
    /// drawn as the chat's replies are, under the model's name.
    model: Option<String>,
    /// Summed over the answer's rounds, as `cache_read` is.
    input_tokens: u64,
    output_tokens: u64,
    /// The newest round's prompt plus its output (item 675): what the
    /// next follow-up carries. The sums above count the chat's prefix once
    /// per round, which an aside that reads before it answers has several
    /// of. `None` when no round reported.
    context_tokens: Option<u64>,
    /// When the aside's request went out, unix ms (item 677): its read of
    /// the chat's cache restarts the cache's hour from here.
    sent_ms: i64,
    /// The newest round's cache read (item 677): the share of the chat's
    /// prefix found warm, which `cache_read` (summed) overcounts.
    round_read: u64,
    /// The first round's cache read and write (item 699): the miss test
    /// reads the first, since a later round reads back what it wrote.
    /// `None` when no round reported.
    first_read: Option<u64>,
    first_write: Option<u64>,
    /// The answer's share of the plan, estimated from `cost_usd` at the
    /// rates fitted over lone chat replies (item 674): an aside takes no
    /// readings of its own. `None` before the fit has enough replies.
    plan_est: Option<nightloom_service::turn_usage::Estimate>,
    /// The plan's usage limit stopped the answer (item 674): the shared
    /// transcript draws the chat's limit card under it, with Ask again.
    limit: Option<nightloom_service::agent::LimitHit>,
    /// The files the aside changed (item 775): its edit calls, and what a
    /// shell command moved in the workspace. The window carries them to
    /// the main chat at the end of his next message there.
    changes: Vec<nightloom_service::aside_changes::Change>,
    /// Item 959: the aside ran on another model than the chat's and wrote
    /// the chat's prefix there in the chat's tool text
    /// (`AgentSpec::side_marks_chat_on_its_model`): switching the chat to
    /// that model reads it back (933b run C2, 96.3%). The window prices
    /// such a switch warm while the aside's hour lasts.
    marks_chat: bool,
    /// Item 1056 (blocker 2392): the aside's own predicted next prompt — the
    /// CLI's `prompt_suggestion` line from the aside's fork (its spec keeps
    /// the chat's `prompt_suggestions`, `aside_parity`), so the aside's box
    /// shows its own ghost line, not the chat's. `None` when none came.
    suggestion: Option<String>,
    /// Item 1056 (blocker 2392): asked with Council — the seats' blocks and
    /// the council's record, in order, as a chat's council turn records them
    /// after the chair's text (`agent_turn.rs`). Empty otherwise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    council_blocks: Vec<String>,
    /// Item 1192c: a ChatGPT chat's aside stopped by the ChatGPT plan's
    /// limit — the window draws the chat's plan-limit line under it.
    #[serde(skip_serializing_if = "Option::is_none")]
    codex_limit: Option<nightloom_service::codex::CodexLimit>,
    /// Item 1192d: the screenshots and images its tools returned, by call id
    /// — the fork writes no session file, so the window keeps these with the
    /// exchange and draws them under the tool rows as the chat draws its own.
    #[serde(skip_serializing_if = "std::collections::HashMap::is_empty")]
    tool_images:
        std::collections::HashMap<String, nightloom_service::agent::cli_session::ToolResultImages>,
    /// Items 1265 + 1266: a pinned thread's own session, where it branched,
    /// its mode, and a notice when it lost its place. `None` for an
    /// unpinned (legacy) aside, a ChatGPT or Gemini one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pin: Option<nightloom_service::agent::aside_pin::PinOut>,
    /// Blocker 2694: what the helpers this answer called spent — its
    /// footer's cost chip adds the dollars and names the rest, as a chat
    /// reply's does. Empty when none ran.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    helpers: Vec<nightloom_core::HelperRun>,
    /// Item 1296: Claude Code refused the answer because it is signed out
    /// (backlog 409's mark, `AgentOutcome::signed_out`): the window draws
    /// the chat's signed-out notice (Sign in, Retry) instead of the CLI's
    /// sentence twice. Claude Code asides only.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    signed_out: bool,
    /// Item 1297d: the stream ended before its `result` (backlog 332's
    /// `AgentOutcome::cut_off`), and why — the window writes the chat's
    /// `cut off: <why>` stop reason, so the footer says "cut off · <why>"
    /// (or, with nothing said, the chat's "No reply: <why>" stand-in).
    #[serde(skip_serializing_if = "Option::is_none")]
    cut_off: Option<String>,
}

/// A piece of an aside's answer as it streams (nightshift backlog 128):
/// the card draws the text as it arrives, the way a reply's does, instead
/// of waiting for the whole of it. `seq` is the card's own number, so a
/// delta from an aside that was cancelled or replaced is dropped by the
/// window rather than typed into the next one.
#[derive(Serialize, Clone)]
pub(crate) struct AsideDelta {
    seq: u64,
    text: String,
}

/// The rest of an aside's stream (item 403, 2026-10-20): its thinking, a
/// redacted block, a call and its result, as `aside-turn-event`, so the
/// window draws an aside's turn with the chat's own pieces — the thinking
/// block and its arrival, the activity rows, the working moon. Text stays
/// on `aside-delta` (the phone's relay reads it, `remote.rs`).
#[derive(Serialize, Clone)]
pub(crate) struct AsideTurnEvent {
    seq: u64,
    event: TurnEvent,
}

/// Where an aside stands before its first event (item 404): `queued` once
/// it has waited [`ASIDE_QUEUED_AFTER`] for the chat's agent — the chat's
/// own turn holds it, and the aside runs after that turn ends — and
/// `running` once it has the agent. The window says which on the moon's
/// row instead of showing dots that say nothing.
#[derive(Serialize, Clone)]
pub(crate) struct AsidePhase {
    seq: u64,
    phase: &'static str,
}

/// How long an aside waits for the chat's agent before the window is told
/// it is queued: a free agent is taken in microseconds.
pub(crate) const ASIDE_QUEUED_AFTER: std::time::Duration = std::time::Duration::from_millis(250);

/// The part of an aside's turn the window draws besides its text.
/// Item 1273: the turn key a pinned aside's running answer takes mid-answer
/// messages under (`AppState::inboxes`), as the chat's turn's key does.
pub(crate) fn aside_turn_key(seq: u64) -> String {
    format!("aside-{seq}")
}

/// Which events an aside draws: [`nightloom_service::aside_route`], an
/// exhaustive match in `TurnEvent`'s own crate, so a new variant must be
/// drawn or said why before it compiles (item 1297a; full review
/// 2026-12-16, S1, replaced a test that read the sources as text).
pub(crate) fn aside_drawn(e: &TurnEvent) -> bool {
    nightloom_service::aside_route::aside_drawn(e)
}

/// Item 1297d: a Claude Code aside's cut-off reason, scrubbed as the
/// chat's own stop reason is (`agent_turn.rs`).
pub(crate) fn claude_cut_off(
    why: Option<String>,
    scrub: &nightloom_service::secret::Scrub,
) -> Option<String> {
    why.map(|w| scrub.text(&w))
}

/// Item 1297d: a ChatGPT or Gemini aside's cut-off reason, from its
/// engine's stop reason (`cut off: <why>`), if it gave one.
pub(crate) fn engine_cut_off(stop_reason: Option<&str>) -> Option<String> {
    stop_reason
        .and_then(|r| r.strip_prefix("cut off: "))
        .map(str::to_string)
}

/// Item 1297a (the 1297c phone report's #20): the model's own compaction
/// inside an aside's answer, told to the phone too — as the relayed
/// `aside-event` `{kind: "turn", seq, event}` that Away's host already sends
/// for its asides (`aside_store::phone_event`) — so the phone's aside can
/// show that it compacted, and the summary. Only `Compacted`: the rest of a
/// Mac aside's live events still reach the phone with its end (`segs`).
pub(crate) fn phone_compacted_event(seq: u64, e: &TurnEvent) -> Option<serde_json::Value> {
    if !matches!(e, TurnEvent::Compacted { .. }) {
        return None;
    }
    let event = nightloom_service::aside_store::phone_event(e)?;
    Some(serde_json::json!({ "kind": "turn", "seq": seq, "event": event }))
}

fn tell_phone_compacted<R: tauri::Runtime>(app: &tauri::AppHandle<R>, seq: u64, e: &TurnEvent) {
    if let Some(payload) = phone_compacted_event(seq, e) {
        let _ = app.emit("aside-event", payload);
    }
}

/// The outcome an aside's timing line ends on (item 404): how it ended and
/// what the question carried — counts only, never names or words.
pub(crate) fn aside_outcome(end: &str, images: usize, documents: usize, files: usize) -> String {
    let mut out = end.to_string();
    for (n, one) in [(images, "image"), (documents, "document"), (files, "file")] {
        if n > 0 {
            out.push_str(&format!(", {n} {one}{}", if n == 1 { "" } else { "s" }));
        }
    }
    out
}

/// Ask a side question of the open chat without adding to it (nightshift
/// backlog 081) — the CLI's interactive `/btw`, which `-p` refuses, done as
/// a throwaway fork of the chat's session on its warm cache
/// (`AgentSpec::aside` has the shape and the measurements). Nothing is
/// recorded: not in the chat's log, not in the CLI's files (the fork is
/// run without session persistence). The agent's lock serialises it with
/// turns, so an aside waits for a running turn rather than racing it, and
/// Stop cancels it like a turn. Refused with a sentence when the chat has
/// no CLI session yet.
///
/// Cancelling (review F13, 2026-09-16): the aside's token goes into
/// `aside_cancel` before the wait for the agent, so `cancel_aside` reaches
/// an aside that is still parked behind a turn — the wait is raced
/// against it — as well as one that is running; and into `cancel` once
/// the agent is held, as before, so Stop still ends a running aside.
///
/// Streaming (nightshift backlog 128): each text delta is also forwarded
/// to the window as an `aside-delta` event carrying `seq`, the way a
/// turn's events go out as `turn-event`; the answer is still collected
/// here so the result is whole for the card's final state.
///
/// Since backlog 283 (2026-10-02) the aside's composer is the chat's: its
/// images and documents go as a turn's do (a stdin line), files the CLI
/// opens itself are saved under the workspace's `asides` folder and named
/// in the question, and `model` / `effort` are the aside's own picks —
/// absent, the chat's (`AgentSpec::aside_with`).
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn ask_aside(
    app: AppHandle,
    state: State<'_, AppState>,
    power: State<'_, power::Holder>,
    text: String,
    seq: u64,
    images: Option<Vec<ImageInput>>,
    documents: Option<Vec<DocumentInput>>,
    files: Option<Vec<nightloom_service::attach::FileInput>>,
    model: Option<String>,
    effort: Option<String>,
    aside: Option<String>,
    council: Option<nightloom_service::council::CouncilRequest>,
    fork: Option<String>,
    pin: Option<nightloom_service::agent::aside_pin::AsidePinRequest>,
    chat: Option<String>,
    project: Option<String>,
) -> Result<AsideResult, String> {
    // Its own token, by `seq` (backlog 176): the entry goes when this ends.
    let registered = state.aside_cancel.begin(seq);
    let cancel = registered.token().clone();
    // Its timing line (item 404): entered now, `turn` when the chat's agent
    // is taken, the process's stages from `drive_as`, the end below. A
    // return before the end writes it as `error` (the guard).
    use nightloom_service::turn_timing::{self, Mark, TurnTiming};
    let timing = TurnTiming::begin(turn_timing::ASIDE, None, turn_timing::log_path());
    // Item 1274 (his rule, 2026-12-14: "why would the main chat have to be
    // 'open' for this to send"): the aside's own chat, named by the window,
    // whatever is open — held, or read from its own project's folder. Never
    // the focus when a chat is named. An older call naming none is the open
    // chat's, as before.
    let target = aside_target(&state, chat.as_deref(), project.as_deref()).await?;
    if let Some(chat) = target.id() {
        timing.set_chat(chat);
    }
    // Item 1265 follow-up (review): his words as typed, for a pinned
    // thread's row in Settings' keep-warm list.
    let first_words = text.clone();
    let _ended = timing.end_guard();
    // A ChatGPT chat (item 1121): the aside is a fork of the chat's Codex
    // thread, streamed by the same events ([`ask_codex`]).
    // Item 1277: an aside never hands off; the note rides its question on
    // the wire only (after the cached prefix), on every engine.
    if commands::codex::is_codex_target(&state, &target) {
        let ask = CodexAside {
            text: nightloom_service::hand_off::aside_wire(&text),
            seq,
            images: images.unwrap_or_default(),
            documents: documents.unwrap_or_default(),
            files: files.unwrap_or_default(),
            model,
            effort,
            key: aside,
        };
        let carried = (ask.images.len(), ask.documents.len(), ask.files.len());
        let out = ask_codex(&app, &state, &power, &target, &cancel, ask).await;
        let end = match &out {
            Ok(r) if r.is_error => "error",
            Ok(_) => "done",
            Err(_) if cancel.is_cancelled() => "stopped",
            Err(_) => "error",
        };
        timing.end(&aside_outcome(end, carried.0, carried.1, carried.2));
        return out;
    }
    // A Gemini chat (item 1125 wave 2): a seeded side session of its own
    // ([`ask_gemini`]), the same events and result.
    if commands::gemini::is_gemini_target(&state, &target) {
        let ask = CodexAside {
            text: nightloom_service::hand_off::aside_wire(&text),
            seq,
            images: images.unwrap_or_default(),
            documents: documents.unwrap_or_default(),
            files: files.unwrap_or_default(),
            model,
            effort,
            key: aside,
        };
        let carried = (ask.images.len(), ask.documents.len(), ask.files.len());
        let out = ask_gemini(&app, &state, &power, &target, &cancel, ask).await;
        let end = match &out {
            Ok(r) if r.is_error => "error",
            Ok(_) => "done",
            Err(_) if cancel.is_cancelled() => "stopped",
            Err(_) => "error",
        };
        timing.end(&aside_outcome(end, carried.0, carried.1, carried.2));
        return out;
    }
    let carried = (
        images.as_ref().map_or(0, Vec::len),
        documents.as_ref().map_or(0, Vec::len),
        files.as_ref().map_or(0, Vec::len),
    );
    let ended = |end: &str| timing.end(&aside_outcome(end, carried.0, carried.1, carried.2));
    // The chat's own running turn holds its agent and the aside waits for
    // it (item 404): past a beat, the window is told, so the moon's row
    // can say what it waits for.
    // Items 1265 + 1266 (his rule 2026-12-14): a pinned aside depends only
    // on its own thread. It runs on the chat's published settings — never
    // its agent's lock — so it neither waits for a running turn nor reads
    // its state; a new thread branches at the chat's last finished reply,
    // read from the session file (`aside_pin::finished_leaf`).
    // Item 1304: the brief a chat compacted in place sends with its next
    // turn, when it has no saved session yet — a new thread starts from it.
    let mut chat_seed: Option<String> = None;
    let side = match &pin {
        Some(_) => {
            // Item 1274: a chat named from another project than the open one
            // has no settings here to make its agent from (the rail's are the
            // open project's) unless it already has an agent or a kept spec.
            // ~~`foreign` = the open project's id != the project the window
            // named~~ (2026-12-15, item 1295: the window names none after a
            // relaunch, so a chat of the open project was refused). Item
            // 1295: decided by where the chat's log is; a chat of another
            // project gets its agent's spec built from its own project
            // ([`own_project_spec`]), so it is refused only when its log
            // cannot be found or read.
            let placed = match chat.as_deref() {
                Some(id) => own_project_spec(&state, id).await,
                None => Placed::Here,
            };
            let own = pin.as_ref().and_then(|p| p.session.as_deref());
            let (agent, seed) = match pinned_agent(&state, &target, placed, own) {
                Ok(found) => found,
                Err(e) => {
                    ended("error");
                    return Err(e);
                }
            };
            chat_seed = seed;
            Some(agent)
        }
        None => None,
    };
    let agent_guard = if side.is_some() {
        agents::Guard::none()
    } else {
        let lock = lock_agent_at(&state, &target);
        tokio::pin!(lock);
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                ended("stopped");
                return Err("the aside was cancelled".to_string());
            }
            guard = &mut lock => guard,
            _ = tokio::time::sleep(ASIDE_QUEUED_AFTER) => {
                let _ = app.emit("aside-phase", AsidePhase { seq, phase: "queued" });
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        ended("stopped");
                        return Err("the aside was cancelled".to_string());
                    }
                    guard = &mut lock => guard,
                }
            }
        }
    };
    timing.mark(Mark::Started);
    // Item 677: the aside's request goes out from here on — the moment its
    // read of the chat's cache restarts the cache's hour (a little early:
    // the CLI starts first, so the hour is never overstated).
    let sent_ms = keep_warm::now();
    // Item 1057: the chat's folder, where this request's record goes —
    // found now, while the chat is quiet, in case a turn holds it at the end.
    // A pinned aside takes it from the chat's settings, never the chat's log.
    let record_dir = match &side {
        Some(a) => chat_dir_of(a.spec()),
        None => target.try_lock().ok().and_then(|open| {
            open.as_ref()
                .and_then(nightloom_service::cache_miss::ask_dir_of)
        }),
    };
    let _ = app.emit(
        "aside-phase",
        AsidePhase {
            seq,
            phase: "running",
        },
    );
    let agent = match &side {
        Some(a) => a,
        None => agent_guard
            .as_ref()
            .ok_or_else(|| "not connected".to_string())?,
    };
    // Item 766 (merge round T review): the secrets he typed for this chat
    // are scrubbed from the aside too, even before the chat's first turn
    // since launch has loaded them.
    if let Some(chat) = target.id() {
        agent.learn_secrets(chat);
    }
    // Awake while the aside runs (nightshift backlog 101).
    let _awake = power.acquire();
    // The chat's Stop token: only an aside that holds the chat's agent takes
    // it. A pinned aside runs beside a turn and keeps its own (`aside_cancel`,
    // by seq) — taking the chat's would leave the turn's Stop dead.
    if side.is_none() {
        *state.cancel.lock().unwrap() = cancel.clone();
    }
    // Item 1216d: a write helper the aside calls gets its cards in the
    // chat. A holding aside covers its helpers wherever they run (armed
    // here); a pinned aside only its own folder's (item 1216e, armed once
    // its seat is known below), so one pinned aside ending never refuses
    // another's or the turn's waiting call.
    let _helper_cards = match (record_dir.clone(), target.id(), side.is_none()) {
        (Some(dir), Some(chat), true) => {
            nightloom_service::agent::cross_gate::aside_watch(&dir, false, None)
                .map(|(d, s)| super::helper_cards::HelperCards::arm_in(&app, chat, d, s, &cancel))
        }
        _ => None,
    };
    let mut answer = String::new();
    let marks = timing.clone();
    // Item 775: what it changes on disk — its edit calls from the stream,
    // and a look at the workspace before, for what a shell command moves.
    use nightloom_service::aside_changes::{Collector, Snapshot};
    let workspace = agent.spec().workspace.clone();
    let mut collector = Collector::new();
    // Item 919: the model's words before a call, for the aside's card.
    let reasons = std::sync::Arc::new(std::sync::Mutex::new(
        nightloom_service::agent::own_browser::ReasonTracker::default(),
    ));
    let tracked = reasons.clone();
    // Item 1056: the aside's own predicted next prompt (its ghost line).
    let mut suggestion: Option<String> = None;
    let mut on_event = |e: TurnEvent| {
        collector.on_event(&e);
        tracked.lock().unwrap().push(&e);
        if let TurnEvent::PromptSuggestion { text } = &e {
            suggestion = Some(text.clone());
            return;
        }
        if let TurnEvent::TextDelta { text } = &e {
            answer.push_str(text);
            let _ = app.emit(
                "aside-delta",
                AsideDelta {
                    seq,
                    text: text.clone(),
                },
            );
            marks.mark(Mark::Emitted);
        } else if aside_drawn(&e) {
            tell_phone_compacted(&app, seq, &e);
            let _ = app.emit("aside-turn-event", AsideTurnEvent { seq, event: e });
        }
    };
    // Items 1265 + 1266: the thread's own saved session, or a saved fork
    // where it branched; its earlier exchanges go as text only when that
    // session is gone and it is re-made (`aside_pin::resolve`).
    let mut resolved = pin.as_ref().map(|req| {
        let projects = nightloom_service::agent::cli_session::projects_dir();
        nightloom_service::agent::aside_pin::resolve(
            req,
            agent.spec().resume.as_deref(),
            projects.as_deref(),
            &workspace,
        )
    });
    // No finished reply to branch from (the chat's first turn still runs):
    // the one wait left, said in words rather than waited out.
    if let Some(r) = &resolved
        && r.base_at.is_none()
        && matches!(
            r.pin,
            nightloom_service::agent::aside_pin::AsidePin::Start { from: None, .. }
        )
        && let (Some(projects), Some(chat_session)) = (
            nightloom_service::agent::cli_session::projects_dir(),
            agent.spec().resume.as_deref(),
        )
        && nightloom_service::agent::aside_pin::session_exists(&projects, &workspace, chat_session)
    {
        ended("error");
        return Err(nightloom_service::agent::aside_pin::NO_FINISHED_TURN.to_string());
    }
    // Item 1265g: the thread's own compaction (`aside_compact`), in its own
    // folder. Continuing the session a compaction read, unchanged since, it
    // starts a fresh saved session from the seed; on the seeded session it
    // carries the reminder; after his Undo it goes back to the full one.
    let thread_dir = match (&pin, aside.as_deref(), &record_dir) {
        (Some(_), Some(key), Some(dir)) => {
            Some(nightloom_service::agent::AsideSeat::dir_for(dir, key))
        }
        _ => None,
    };
    // Item 1355: a pinned thread's busy-stretch summary that is ready goes
    // in first (its thread file, read just below), so this question starts
    // from it.
    if let (Some(_), Some(chat), Some(key)) = (&thread_dir, target.id(), aside.as_deref()) {
        crate::busy_stretch::swap_at_send(&app, &state, &keep_warm::aside_key_of(chat, key)).await;
    }
    let mut compact_use = nightloom_service::aside_compact::Use::None;
    if let (Some(r), Some(tdir)) = (resolved.as_mut(), &thread_dir) {
        use nightloom_service::agent::aside_pin::{self, AsidePin};
        use nightloom_service::aside_compact::{self, ThreadFile, Use};
        let cont = match &r.pin {
            AsidePin::Continue { session } => Some(session.clone()),
            _ => None,
        };
        let leaf = cont.as_deref().and_then(|s| {
            nightloom_service::agent::cli_session::projects_dir()
                .and_then(|p| aside_pin::finished_leaf(&p, &workspace, s))
                .map(|(u, _)| u)
        });
        // The phone's answers in this thread: the away server answers on
        // its own copy, never this session file (review of 1265g).
        let away = match (&record_dir, aside.as_deref(), target.id()) {
            (Some(dir), Some(key), Some(chat)) => aside_compact::away_answers(
                &nightloom_service::aside_store::read_away(
                    &dir.join(nightloom_service::aside_store::AWAY_FILE),
                    chat,
                ),
                key,
            ),
            _ => 0,
        };
        let mut file = ThreadFile::load(tdir);
        let (used, changed) =
            aside_compact::on_send(&mut file, cont.as_deref(), leaf.as_deref(), away);
        if changed {
            let _ = file.save(tdir);
        }
        match &used {
            Use::Seed(_) => r.pin = AsidePin::Fresh,
            // A late Undo: the session the compaction left, through the same
            // resolve as any question — a pruned one is re-made where the
            // thread branched (its exchanges as text, a notice), never failed.
            Use::UndoTo(from) => {
                if let Some(req) = &pin {
                    let projects = nightloom_service::agent::cli_session::projects_dir();
                    *r = aside_pin::resolve(
                        &aside_compact::undo_request(req, from),
                        agent.spec().resume.as_deref(),
                        projects.as_deref(),
                        &workspace,
                    );
                }
            }
            _ => {}
        }
        compact_use = used;
    }
    // Item 1304: a new thread on a chat compacted in place, no reply since:
    // a fresh saved session, its first question carrying the chat's brief.
    let chat_seeded = match (resolved.as_mut(), &chat_seed) {
        (Some(r), Some(_)) => nightloom_service::agent::aside_pin::seed_from_chat_brief(&mut r.pin),
        _ => false,
    };
    // Council seats fork the chat itself: they get the thread as text.
    let seat_words = pin.as_ref().and_then(|p| p.carry.clone());
    let mut text = match (&resolved, pin.as_ref().and_then(|p| p.carry.as_ref())) {
        (Some(r), Some(carry)) if r.use_carry => carry.clone(),
        _ => text,
    };
    if chat_seeded && let Some(brief) = &chat_seed {
        text = nightloom_service::hand_off::wire_with(brief, &text);
    }
    // Item 1272: continuing its own session, a question stopped before any
    // reply text may never have been written there (stopped as the CLI
    // started): any the session lacks goes before his new words.
    // Item 1265g: a seeded question checks the session its compaction read.
    let heard_in = match (&compact_use, resolved.as_ref().map(|r| &r.pin)) {
        (nightloom_service::aside_compact::Use::Seed(p), _) => Some(p.from_session.clone()),
        (_, Some(nightloom_service::agent::aside_pin::AsidePin::Continue { session })) => {
            Some(session.clone())
        }
        _ => None,
    };
    if let (Some(session), Some(req)) = (&heard_in, &pin)
        && !req.unheard.is_empty()
        && let Some(projects) = nightloom_service::agent::cli_session::projects_dir()
    {
        let missing = nightloom_service::agent::aside_pin::unheard(
            &projects,
            &workspace,
            session,
            &req.unheard,
        );
        text = nightloom_service::agent::aside_pin::with_unheard(&missing, &text);
    }
    let files = files.unwrap_or_default();
    if !files.is_empty() {
        let paths =
            nightloom_service::attach::save_chat_files(&agent.spec().workspace, "asides", &files)?;
        let note = nightloom_service::attach::files_note_for(&paths, &files);
        text = if text.trim().is_empty() {
            note
        } else {
            format!("{text}\n\n{note}")
        };
    }
    let mut input = TurnInput {
        text,
        images: images.unwrap_or_default(),
        documents: documents.unwrap_or_default(),
    };
    let look_at = workspace.clone();
    let before = tokio::task::spawn_blocking(move || Snapshot::take(&look_at))
        .await
        .ok()
        .flatten();
    // Item 919: the aside's own place — its browser tab, its cards.
    let seat = aside
        .as_deref()
        .and_then(|key| seat_for(&app, agent.spec(), target.id(), key));
    // Item 1265 follow-up: a pinned thread's own keep-warm run, in its own
    // folder beside its seat. Its question is going out: a ping of its
    // session in flight stops, as his send in a chat stops the chat's.
    let warm_run = match (&pin, target.id(), aside.as_deref(), &record_dir) {
        (Some(_), Some(chat), Some(key), Some(dir)) => Some((
            keep_warm::aside_key_of(chat, key),
            nightloom_service::agent::AsideSeat::dir_for(dir, key),
        )),
        _ => None,
    };
    if let Some((key, dir)) = &warm_run {
        // Item 1341: nothing of it for a relaunch to watch until its answer.
        // 1344 review: gone before keep-warm hears the send, so a launch's
        // restore (`Registry::offer_aside`, which reads it under the
        // registry's lock) never installs the answer this question replaces.
        crate::auto_compact_aside::forget_watch(dir);
        keep_warm::aside_sent(&app, key, dir);
        // Item 1265g: nothing to compact until its answer; a compaction
        // being written for it is dropped.
        crate::auto_compact_aside::sent(&app, key);
    }
    // Item 1216e: a pinned aside's helper cards — its own folder only.
    let _pinned_helper_cards = match (&record_dir, target.id(), side.is_some()) {
        (Some(dir), Some(chat), true) => nightloom_service::agent::cross_gate::aside_watch(
            dir,
            true,
            seat.as_ref().map(|s| s.dir.as_path()),
        )
        .map(|(d, s)| super::helper_cards::HelperCards::arm_in(&app, chat, d, s, &cancel)),
        _ => None,
    };
    // Blocker 2694: where its helpers' spend lands — its seat when pinned.
    // A holding aside asked while the chat's turn runs finds no `record_dir`
    // (the chat is locked): its agent's own settings name the folder.
    let helpers_dir = seat
        .as_ref()
        .map(|s| s.dir.clone())
        .or(record_dir.clone())
        .or_else(|| chat_dir_of(agent.spec()));
    let _seated = seat.as_ref().map(|s| {
        Seated::register(
            seq,
            SeatedAside {
                dir: s.dir.clone(),
                chat: target.id().map(str::to_string),
                scrub: agent.scrub_list(),
            },
        )
    });
    let watch = seat
        .as_ref()
        .map(|s| watch_pending(app.clone(), seq, s.dir.clone(), reasons.clone()));
    // Item 1056 (blocker 2392): "Fork helpers from here" on this aside — the
    // exchanges up to the point he picked, in the aside's own place, where
    // `seat_aside` finds them and names them to the process for the brief
    // hook; none picked, the file goes (a helper forks from the chat's
    // checkpoint, as before).
    if let Some(s) = &seat {
        let carry = s.dir.join(nightloom_service::agent::fork::ASIDE_FORK_FILE);
        match fork.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            Some(text) => {
                let _ = std::fs::write(&carry, text);
            }
            None => {
                let _ = std::fs::remove_file(&carry);
            }
        }
    }
    // Item 1056 (blocker 2392): Council on an aside's question — the chat's
    // council (`agent_turn.rs`) with the aside's fork as the chair. The
    // seats fork the chat's session (its warm cache) as a chat turn's do,
    // on the words the aside sends (its exchanges and the question); their
    // streams go to the aside as a chat's seats go to the chat, as
    // subagents. The chat's message budget is not touched: the seats run
    // on a copy of the chat's spec without its brief, so its turn ledger
    // (`brief::begin_turn`) is left as the chat's last turn left it.
    let mut council_run: Option<(
        nightloom_service::council::CouncilRequest,
        Vec<nightloom_service::council::SeatResult>,
    )> = None;
    let mut council_notices: Vec<String> = Vec::new();
    if let Some(request) = council {
        use nightloom_service::council;
        if let Err(e) = request.validate() {
            if let Some(w) = &watch {
                w.abort();
            }
            if let Some(s) = &seat {
                release_pending(&app, seq, &s.dir);
            }
            return Err(e.to_string());
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        let mut seat_chat = agent.spec().clone();
        seat_chat.brief = None;
        let typed = input.text.clone();
        let seat_typed = seat_words.clone().unwrap_or_else(|| typed.clone());
        let seats_app = app.clone();
        let mut on_seat = |i: usize, e: TurnEvent| {
            let e = if matches!(e, TurnEvent::SubagentStatus { .. }) {
                e
            } else {
                TurnEvent::Subagent {
                    parent_tool_use_id: council::seat_key(seed, i),
                    event: Box::new(e),
                }
            };
            let _ = seats_app.emit("aside-turn-event", AsideTurnEvent { seq, event: e });
        };
        let results = council::run_seats(
            agent,
            &seat_chat,
            None,
            &request,
            &seat_typed,
            seed,
            &cancel,
            &mut on_seat,
        )
        .await;
        if cancel.is_cancelled() {
            if let Some(w) = &watch {
                w.abort();
            }
            if let Some(s) = &seat {
                release_pending(&app, seq, &s.dir);
            }
            ended("stopped");
            return Err("the aside was cancelled".to_string());
        }
        for r in results.iter().filter(|r| r.error.is_some()) {
            council_notices.push(format!(
                "council seat {} ({}) did not answer: {}",
                r.index + 1,
                r.seat.model,
                r.error.as_deref().unwrap_or("")
            ));
        }
        if results.iter().all(|r| r.error.is_some()) {
            council_notices.push("no council seat answered; answered as an ordinary aside".into());
        } else {
            let answers = council::anonymised(&results);
            input.text = council::chair_prompt(request.mode, &typed, &answers, &request.areas);
            council_run = Some((request, results));
        }
    }
    // Item 1118: what changed in the Notes tab since this aside last
    // answered (its own record), or — on its first question, a fork of the
    // chat — since the chat's last turn; after the question (and after the
    // chair's prompt), on the wire only. Recorded in the aside's own place
    // when it answers, never in the chat's.
    use nightloom_service::notes_since;
    let notes_places = notes_since::Places::for_workspace(&workspace);
    let aside_record = seat
        .as_ref()
        .map(|s| s.dir.join(notes_since::MANIFEST_FILE));
    let baseline = aside_record.clone().filter(|r| r.is_file()).or_else(|| {
        record_dir
            .as_ref()
            .map(|d| d.join(notes_since::MANIFEST_FILE))
    });
    if let Some(baseline) = baseline {
        let places = notes_places.clone();
        let skip = notes_since::aside_paths(&input.text);
        let note =
            tokio::task::spawn_blocking(move || notes_since::note_for(&baseline, &places, &skip))
                .await
                .ok()
                .flatten();
        if let Some(note) = note {
            input.text = format!("{}\n\n{note}", input.text);
        }
    }
    // Item 1277: an aside never hands off — said after its question, on the
    // wire only, so a warm aside hears it with no prefix rewrite.
    input.text = nightloom_service::hand_off::aside_wire(&input.text);
    // Item 1265g: the seed in front (the thread's first question after its
    // compaction), or the reminder after (a question on the seeded session).
    input.text = nightloom_service::aside_compact::wire(&compact_use, &input.text);
    let pinned = resolved.as_ref().map(|r| r.pin.clone()).unwrap_or_default();
    // Item 1273 (his "Can this not be fixed? Why did you stop it?"): a pinned
    // aside is its own CLI session, so what he sends while its answer runs
    // joins it on stdin as the chat's turn's messages do — the window's
    // `inject_message` / `send_now_injected` under the turn key
    // `aside-<seq>`. A legacy aside keeps its queue.
    let own_inbox = pin
        .is_some()
        .then(nightloom_service::agent::inbox::Inbox::default);
    let _inbox_reg = own_inbox
        .as_ref()
        .map(|i| crate::InboxReg::register(&state.inboxes, vec![aside_turn_key(seq)], i));
    let outcome = agent
        .ask_aside_pinned(
            input,
            model.as_deref(),
            effort.as_deref(),
            seat.as_ref(),
            &pinned,
            own_inbox.clone(),
            Some(timing.clone()),
            &cancel,
            &mut on_event,
        )
        .await;
    if let Some(w) = watch {
        w.abort();
    }
    if let Some(s) = &seat {
        release_pending(&app, seq, &s.dir);
    }
    // Item 775: the look after, only when it ran a shell command.
    let after = match (&before, collector.ran_shell()) {
        (Some(_), true) => {
            let look_at = workspace.clone();
            tokio::task::spawn_blocking(move || Snapshot::take(&look_at))
                .await
                .ok()
                .flatten()
        }
        _ => None,
    };
    // Item 1292b: and the global files (memory, CLAUDE.md, practices), which
    // the window shares with every chat in every project.
    let ran_shell = collector.ran_shell();
    let globals = tokio::task::spawn_blocking(move || {
        nightloom_service::aside_changes::Globals::after(ran_shell)
    })
    .await
    .unwrap_or_default();
    let changes = collector.finish_with(
        &workspace,
        before.as_ref().zip(after.as_ref()),
        nightloom_service::aside_changes::now_ns(),
        &[],
        &globals,
    );
    if let (Some(record), Some(Ok(o))) = (aside_record, outcome.as_ref())
        && o.session_id.is_some()
    {
        let _ = tokio::task::spawn_blocking(move || notes_since::mark_seen(&record, &notes_places))
            .await;
    }
    let mut outcome = outcome
        .ok_or_else(|| {
            "this chat has no Claude Code session to ask beside yet — send a message first"
                .to_string()
        })?
        .map_err(|e| e.to_string())?;
    // Item 1056: the council's blocks after the chair's answer, whichever
    // way the chair ended (`agent_turn.rs`'s order), and its seats' misses.
    let mut council_blocks: Vec<String> = Vec::new();
    if let Some((request, results)) = &council_run {
        use nightloom_service::council;
        let chair_text = if answer.trim().is_empty() {
            outcome.text.as_str()
        } else {
            answer.as_str()
        };
        council_blocks.extend(results.iter().map(council::seat_block));
        let record = council::CouncilRecord::new(request.mode, results, &request.areas, chair_text);
        council_blocks.push(council::council_block(&record));
    }
    outcome.notices.extend(council_notices);
    ended(if cancel.is_cancelled() {
        "stopped"
    } else if outcome.is_error {
        "error"
    } else {
        "ok"
    });
    // Item 677: the newest round's read — every round sends the chat's
    // prefix, so it is the share of the prefix the aside found warm.
    // ~~read only~~ (aside-cache research 2026-11-23): an aside on the
    // chat's own model and effort marks the chat's prefix
    // (`AgentSpec::side_cache_mark`), so what its round wrote is the chat's
    // too: a cold chat's aside leaves the chat warm (its next send read
    // 97.3%, run R2). On another model or effort its write is its own copy
    // and only the read counts, as before.
    // Item 949: whether the aside ran on the chat's model, by what the CLI
    // resolved each to (an alias pick and the chat's full id are one model);
    // only then is its read a read of the chat's cache.
    let chat_resolved = agent.resolved_model().map(String::from).or_else(|| {
        target
            .try_lock()
            .ok()
            .and_then(|open| open.as_ref().and_then(crate::commands::agent::last_model))
    });
    let same_model = same_model_aside(
        model.as_deref(),
        agent.spec().model.as_deref(),
        outcome.model.as_deref(),
        chat_resolved.as_deref(),
    );
    let own_cache = same_model
        && agent
            .spec()
            .aside_with(model.as_deref(), effort.as_deref())
            .is_some_and(|f| f.side_cache_mark && f.effort == agent.spec().effort);
    // Item 959: on another model (949's resolver), whether its write is the
    // chat's prefix on that model in the chat's tool text there, so a switch
    // of the chat to it reads it back.
    let marks_chat = !same_model
        && !outcome.is_error
        && outcome.last_round.is_some()
        && agent
            .spec()
            .aside_with(model.as_deref(), effort.as_deref())
            .is_some_and(|f| agent.spec().side_marks_chat_on_its_model(&f));
    let round_read = outcome.last_round.map_or(0, |u| {
        cached_for_chat(u.cache_read_tokens, u.cache_write_tokens, own_cache)
    });
    // Item 786: a stopped aside's read counts too, when the CLI reported it
    // on its way out (measured on 2.1.326: the interrupt's `message_delta`
    // carries the round's prompt side; a stopped aside on a warm chat had
    // read 67,172 of 67,174 before its first word).
    // Item 949: an aside on another model reads its own copy, never the
    // chat's, so it moves neither keep-warm's schedule nor the hand-off's
    // cache edge.
    // Item 1266: a pinned follow-up reads its own session, never the chat's
    // cache: it moves neither the chat's keep-warm nor its hand-off edge,
    // and its first round is not checked against the chat's newest reply.
    let reads_chat = !matches!(
        resolved.as_ref().map(|r| &r.pin),
        Some(nightloom_service::agent::aside_pin::AsidePin::Continue { .. })
            | Some(nightloom_service::agent::aside_pin::AsidePin::Start { from: Some(_), .. })
            | Some(nightloom_service::agent::aside_pin::AsidePin::Fresh)
    );
    if !outcome.is_error
        && same_model
        && reads_chat
        && outcome.last_round.is_some()
        && let Some(chat) = target.id()
    {
        keep_warm::aside_read(&app, chat, sent_ms, round_read);
        // Item 792: the automatic hand-off waits for the cache edge, and an
        // aside that read the cache moved it, keep-warm on or off. A chat
        // busy with a turn is skipped: its new reply sets a new edge.
        if let Ok(open) = target.try_lock()
            && let Some(session) = open.as_ref()
            && let Some(dir) = nightloom_service::cache_miss::ask_dir_of(session)
        {
            nightloom_service::hand_off::note_aside_read(&dir, sent_ms, round_read);
        }
    }
    // Item 727: the aside's prefix print and the cache-miss check, against
    // the chat's newest reply. Its log is read without waiting: busy (a
    // turn took the chat meanwhile) skips the check, never the answer.
    // Item 1260: built under the chat's lock, priced and checked after it.
    let mut miss_req = None;
    if !outcome.is_error
        && reads_chat
        && !cancel.is_cancelled()
        && let Some(first) = outcome.first_round
        && let Ok(open) = target.try_lock()
        && let Some(session) = open.as_ref()
        && let Some(fork) = agent.spec().aside_with(model.as_deref(), effort.as_deref())
    {
        use nightloom_service::cache_miss;
        let dir = cache_miss::ask_dir_of(session);
        if let Some(d) = &dir {
            cache_miss::record_print_quiet(d, cache_miss::Kind::Aside, sent_ms, &fork);
        }
        let spec = agent.spec();
        let other = fork.model != spec.model || fork.effort != spec.effort;
        miss_req = cache_miss::aside_request(
            session,
            dir.as_deref(),
            &spec.workspace,
            spec.resume.as_deref(),
            sent_ms,
            first.cache_read_tokens.unwrap_or(0),
            outcome.cost_usd,
            other,
        )
        .map(|req| (req, first.cache_write_tokens.unwrap_or(0)));
    }
    if let Some((mut req, write)) = miss_req {
        // Item 1260: a miss's line is priced as its toast is — the first
        // round's re-write at the aside model's cache rates, not the run.
        if (req.read as f64) < nightloom_service::cache_miss::HIT_SHARE * req.context as f64 {
            req.cost_usd = crate::commands::usage::rewrite_usd(
                &state,
                outcome.model.as_deref(),
                req.read,
                write,
            )
            .await;
        }
        crate::commands::cli::check_request(&app, req);
    }
    // Item 1265 follow-up: the thread's answer starts its own keep-warm
    // schedule, on the spec its next follow-up sends (its own session,
    // unforked; a ping forks it), timed from this answer's newest round.
    if let (Some((key, dir)), Some(session), Some(last)) =
        (&warm_run, outcome.session_id.as_deref(), outcome.last_round)
        && !outcome.is_error
        && !cancel.is_cancelled()
        && let Some(follow) = nightloom_service::agent::aside_pin::followup_spec(
            agent.spec(),
            model.as_deref(),
            effort.as_deref(),
            session,
        )
    {
        let reply = nightloom_service::keep_warm::aside_reply(sent_ms, &last);
        // Its prefix print, the baseline its pings are gated on (item 1093):
        // the request as sent — seated, pinned (review of 1265f).
        if let Some(sent) = nightloom_service::agent::aside_pin::sent_spec(
            agent.spec(),
            model.as_deref(),
            effort.as_deref(),
            seat.as_ref(),
            &pinned,
        ) {
            nightloom_service::cache_miss::record_print_quiet(
                dir,
                nightloom_service::cache_miss::Kind::Aside,
                sent_ms,
                &sent,
            );
        }
        // Its first words, for Settings' list (kept once).
        nightloom_service::keep_warm::save_aside_title(dir, &first_words);
        keep_warm::aside_replied(&app, key, dir, &follow, reply);
        // Item 1265g: the auto-compact clock counts from this answer too.
        if let (Some(chat), Some(thread), Some(chat_dir)) =
            (target.id(), aside.as_deref(), record_dir.as_ref())
        {
            crate::auto_compact_aside::replied(
                &app,
                key,
                chat,
                thread,
                chat_dir,
                dir,
                &follow,
                session,
                reply,
                outcome.model.clone(),
            );
        }
    }
    // Item 1265g: a seeded question that reached its new session makes the
    // compaction live; an Undo that answered clears it.
    if let Some(tdir) = &thread_dir
        && !matches!(compact_use, nightloom_service::aside_compact::Use::None)
    {
        let reached = match &compact_use {
            nightloom_service::aside_compact::Use::Seed(_) => {
                outcome.session_id.as_deref().is_some_and(|s| {
                    nightloom_service::agent::cli_session::projects_dir().is_some_and(|p| {
                        nightloom_service::agent::aside_pin::session_exists(&p, &workspace, s)
                    })
                })
            }
            _ => !outcome.is_error && !cancel.is_cancelled(),
        };
        let mut file = nightloom_service::aside_compact::ThreadFile::load(tdir);
        if nightloom_service::aside_compact::after_send(
            &mut file,
            &compact_use,
            outcome.session_id.as_deref(),
            reached,
        ) {
            let _ = file.save(tdir);
        }
    }
    // Items 1265 + 1266 (his ask 2026-12-14): the mode, and for a pinned
    // request what the legacy fork would have paid for the same question.
    let pin_mode = match (&resolved, &pin) {
        (Some(_), Some(_))
            if chat_seeded
                || matches!(compact_use, nightloom_service::aside_compact::Use::Seed(_)) =>
        {
            nightloom_service::agent::aside_pin::MODE_SEEDED
        }
        (Some(r), Some(req)) => r.mode(req),
        _ => nightloom_service::agent::aside_pin::MODE_LEGACY,
    };
    let legacy_est_usd = match (&resolved, &pin, outcome.first_round) {
        (Some(_), Some(req), Some(first)) if !outcome.is_error => {
            let rates = match outcome.model.clone() {
                Some(m) => crate::commands::usage::cache_rates_for(&state, m)
                    .await
                    .ok()
                    .flatten(),
                None => None,
            };
            nightloom_service::agent::aside_pin::legacy_estimate(
                outcome.cost_usd,
                rates.as_ref(),
                first.cache_read_tokens.unwrap_or(0),
                first.cache_write_tokens.unwrap_or(0),
                outcome.rounds.unwrap_or(1),
                req.main_tokens.unwrap_or(0),
                req.base_tokens.unwrap_or(0),
            )
        }
        _ => None,
    };
    let pin_out = resolved
        .as_ref()
        .map(|r| nightloom_service::agent::aside_pin::PinOut {
            session: outcome.session_id.clone(),
            base_session: r.base_session.clone(),
            base_at: r.base_at.clone(),
            mode: pin_mode.to_string(),
            notice: r.notice.clone(),
            mid_turn: r.mid_turn,
        });
    // Item 1057 (his "saving more data in general seems preferred"): every
    // aside request's record, on disk beside the chat — its tokens, the
    // first round's read and write, the thinking the API dropped, and a
    // hash of its prefix parts. Never only in the window's localStorage.
    if let Some(dir) = record_dir.or_else(|| {
        target.try_lock().ok().and_then(|open| {
            open.as_ref()
                .and_then(nightloom_service::cache_miss::ask_dir_of)
        })
    }) {
        use nightloom_service::{aside_store, cache_miss};
        let print = agent
            .spec()
            .aside_with(model.as_deref(), effort.as_deref())
            .map(|f| cache_miss::print_of(&cache_miss::parts_of(&f)))
            .unwrap_or_default();
        let rec = aside_store::RequestRecord {
            at_ms: sent_ms,
            took_ms: keep_warm::now() - sent_ms,
            seq,
            model: outcome.model.clone(),
            picked_model: model.clone(),
            effort: effort.clone(),
            same_model,
            input_tokens: outcome.usage.input_tokens,
            cache_read: outcome.usage.cache_read_tokens.unwrap_or(0),
            cache_write: outcome.usage.cache_write_tokens.unwrap_or(0),
            output_tokens: outcome.usage.output_tokens,
            first_read: outcome
                .first_round
                .map(|u| u.cache_read_tokens.unwrap_or(0)),
            first_write: outcome
                .first_round
                .map(|u| u.cache_write_tokens.unwrap_or(0)),
            first_input: outcome.first_round.map(|u| u.input_tokens),
            context_tokens: outcome.last_round.map(|u| u.input_tokens + u.output_tokens),
            rounds: outcome.rounds,
            thinking_dropped: outcome.thinking_dropped,
            prefix_hash: (!print.is_empty()).then(|| aside_store::prefix_hash(&print)),
            prefix: print,
            cost_usd: outcome.cost_usd,
            is_error: outcome.is_error,
            cancelled: cancel.is_cancelled(),
            mode: Some(pin_mode.to_string()),
            legacy_est_usd,
            main_tokens: pin.as_ref().and_then(|p| p.main_tokens),
            base_tokens: pin.as_ref().and_then(|p| p.base_tokens),
            updates: pin.as_ref().and_then(|p| p.updates),
        };
        tokio::task::spawn_blocking(move || aside_store::append_request_quiet(&dir, &rec));
    }
    // Blocker 2694: its helpers' spend — from its own folder (a pinned
    // aside's seat) or the chat's (a holding aside), its own session's only.
    let helpers = match helpers_dir {
        Some(dir) => {
            let me = outcome.session_id.as_deref().unwrap_or("\u{0}");
            nightloom_service::agent::cross::fold_runs(&dir, sent_ms, &[me])
        }
        None => Vec::new(),
    };
    Ok(AsideResult {
        helpers,
        answer: if answer.trim().is_empty() {
            outcome.text
        } else {
            answer
        },
        cost_usd: outcome.cost_usd,
        plan_est: nightloom_service::turn_usage::estimate_cost(
            outcome.cost_usd,
            outcome.model.as_deref(),
        ),
        limit: outcome.limit,
        cache_read: outcome.usage.cache_read_tokens.unwrap_or(0),
        is_error: outcome.is_error,
        notices: outcome.notices,
        model: outcome.model,
        input_tokens: outcome.usage.input_tokens,
        output_tokens: outcome.usage.output_tokens,
        context_tokens: outcome.last_round.map(|u| u.input_tokens + u.output_tokens),
        sent_ms,
        round_read,
        first_read: outcome
            .first_round
            .map(|u| u.cache_read_tokens.unwrap_or(0)),
        first_write: outcome
            .first_round
            .map(|u| u.cache_write_tokens.unwrap_or(0)),
        changes,
        marks_chat,
        suggestion,
        council_blocks,
        codex_limit: None,
        tool_images: outcome.tool_images,
        pin: pin_out,
        signed_out: outcome.signed_out,
        // Scrubbed as the chat's own stop reason is (`agent_turn.rs`).
        cut_off: claude_cut_off(outcome.cut_off, &agent.scrub_list()),
    })
}

/// The share of the chat's prefix an aside's round left in the cache
/// (item 677; aside-cache research 2026-11-23): its read, plus its write
/// when the aside marks the chat's own prefix on the chat's own model
/// (`own`), since that write is then an entry the chat's next send reads.
pub(crate) fn cached_for_chat(read: Option<u64>, write: Option<u64>, own: bool) -> u64 {
    let read = read.unwrap_or(0);
    if own {
        read.saturating_add(write.unwrap_or(0))
    } else {
        read
    }
}

/// Whether an aside ran on the chat's own model (item 949). No pick, or the
/// chat's own model string, is the chat's model by construction (that also
/// covers a model switch not sent yet: the aside runs what the next send
/// will). Another pick is compared by what the CLI resolved: the aside's
/// answer against the chat's last turn, ignoring case and a `[1m]`-style
/// suffix, so `opus` and `claude-opus-5-5` match. Either unknown: not the
/// same, so a cold chat is never painted warm.
pub(crate) fn same_model_aside(
    pick: Option<&str>,
    chat_spec: Option<&str>,
    aside_resolved: Option<&str>,
    chat_resolved: Option<&str>,
) -> bool {
    let pick = pick.map(str::trim).filter(|m| !m.is_empty());
    if pick.is_none() || pick == chat_spec.map(str::trim) {
        return true;
    }
    fn norm(m: &str) -> String {
        m.split('[').next().unwrap_or(m).trim().to_ascii_lowercase()
    }
    match (aside_resolved, chat_resolved) {
        (Some(a), Some(c)) => !norm(a).is_empty() && norm(a) == norm(c),
        _ => false,
    }
}

/// Interrupt the aside, if any (review F13, 2026-09-16) — the × on the
/// aside card. Reaches an aside still parked behind a running turn as well
/// as one that is running, and never touches the turn: `ask_aside` races
/// its wait for the agent against this token, and the CLI it spawned gets
/// the same interrupt a turn gets on Stop.
/// Since backlog 176 (2026-09-23) it names the exchange (`seq`): several
/// cards may be open, and only the one clicked stops.
#[tauri::command]
pub(crate) fn cancel_aside(state: State<'_, AppState>, seq: u64) {
    state.aside_cancel.cancel(seq);
}

#[cfg(test)]
mod tests {
    use super::{ChatHome, cached_for_chat, chat_home, same_model_aside};

    /// Item 1297d: an aside whose stream ended before its `result` is told
    /// to the window as cut off (the chat's "cut off · <why>") — the Claude
    /// Code answer's reason scrubbed of his secrets, the other engines' from
    /// their stop reason. (Full review 2026-12-16, S1: this replaced a test
    /// that read this file's text for `cut_off:`.)
    #[test]
    fn an_asides_cut_off_reason_reaches_the_window() {
        use super::{claude_cut_off, engine_cut_off};
        let dir = std::env::temp_dir().join(format!("nightloom-s1-{}", uuid::Uuid::new_v4()));
        let store = nightloom_service::secret::Store::at(&dir);
        store.put("c1", "PW", "hunter2-secret").unwrap();
        let scrub = nightloom_service::secret::Scrub::default();
        for s in store.all("c1") {
            scrub.add(s);
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            claude_cut_off(Some("stream ended near hunter2-secret".into()), &scrub)
                .as_deref()
                .map(|w| w.contains("hunter2-secret")),
            Some(false)
        );
        assert_eq!(claude_cut_off(None, &scrub), None);
        assert_eq!(
            engine_cut_off(Some("cut off: the connection dropped")).as_deref(),
            Some("the connection dropped")
        );
        assert_eq!(engine_cut_off(Some("end_turn")), None);
        assert_eq!(engine_cut_off(None), None);
    }

    /// Item 1304 (9:28 PM, 2026-12-15): "Moral realism and terminal goals"
    /// was compacted in place at 7:05 PM (a hand-off after its last saved
    /// session); his 9:25 PM message was stopped before a reply landed, so
    /// it had no session and every aside was refused ("send a message
    /// first"). It now starts from the brief the chat's next turn sends;
    /// a chat with a session forks it; one with neither says why in words.
    #[test]
    fn an_aside_on_a_chat_compacted_in_place_starts_from_its_brief() {
        use super::{NO_SESSION, NO_SESSION_TURN_RUNS, side_base};
        let mut s = nightloom_core::session::Session::new();
        s.record_user_message("q", vec![], vec![], false);
        s.record_agent_session("claude-code", "before-compaction");
        s.record_hand_off("THE BRIEF".into(), 170_638, "compact");
        let resume = crate::commands::sessions::resume_of(&s);
        assert_eq!(resume, None, "the hand-off ends the saved session");
        assert_eq!(
            side_base(resume.as_deref(), Some(Some(&s)), false),
            Ok(Some("THE BRIEF".to_string()))
        );
        // A reply landed since: its session is forked as before.
        s.record_agent_session("claude-code", "after");
        let resume = crate::commands::sessions::resume_of(&s);
        assert_eq!(
            side_base(resume.as_deref(), Some(Some(&s)), false),
            Ok(None)
        );
        // Never sent, New chat, or the log held by a running turn: words.
        let fresh = nightloom_core::session::Session::new();
        assert_eq!(
            side_base(None, Some(Some(&fresh)), false),
            Err(NO_SESSION.to_string())
        );
        assert_eq!(
            side_base(None, Some(None), false),
            Err(NO_SESSION.to_string())
        );
        assert_eq!(
            side_base(None, None, false),
            Err(NO_SESSION_TURN_RUNS.to_string())
        );
    }

    /// Full review 2026-12-16 (aside.rs:1690): a follow-up in a thread that
    /// continues its own saved session is not refused while the compacted
    /// chat's first new reply runs (its log held, no chat session yet) —
    /// nor on a chat that never had one. A new thread still is.
    #[test]
    fn a_thread_continuing_its_own_session_is_not_refused_while_the_chat_runs() {
        use super::{NO_SESSION, NO_SESSION_TURN_RUNS, side_base};
        assert_eq!(side_base(None, None, true), Ok(None));
        assert_eq!(side_base(None, Some(None), true), Ok(None));
        assert_eq!(
            side_base(None, None, false),
            Err(NO_SESSION_TURN_RUNS.to_string())
        );
        assert_eq!(
            side_base(None, Some(None), false),
            Err(NO_SESSION.to_string())
        );
    }

    /// Item 1295 (2:19 PM, 2026-12-15): the window named no project for the
    /// aside's chat after a relaunch; the old rule (`open project's id !=
    /// named project`) called a chat of the open project foreign and refused
    /// it. Where its log is decides now: the open folder's chat is never
    /// foreign; another project's is found (its spec is then built from it);
    /// only a chat with no log anywhere is `Nowhere`.
    #[test]
    fn an_aside_chat_is_placed_by_its_log_not_by_the_project_the_window_named() {
        let root = std::env::temp_dir().join(format!("nightloom-1295-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let open = root.join("open/sessions");
        let other = root.join("other/sessions");
        let unfiled = root.join("unfiled");
        for d in [&open, &other, &unfiled] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(open.join("in-open.jsonl"), "{}\n").unwrap();
        std::fs::write(other.join("in-other.jsonl"), "{}\n").unwrap();
        let others = [other.clone(), unfiled.clone()];
        // The measured case: named project None, the chat in the open one.
        let named: Option<&str> = None;
        let open_id = Some("open");
        assert!(
            named != open_id,
            "the old rule would have refused this chat"
        );
        assert_eq!(chat_home("in-open", &open, &others), ChatHome::Open);
        assert_eq!(chat_home("in-other", &open, &others), ChatHome::Other(0));
        assert_eq!(chat_home("gone", &open, &others), ChatHome::Nowhere);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 949: an Opus aside on a Fable chat is another model; no pick,
    /// the chat's own string, or an alias that resolved to the chat's model
    /// is the same; an unknown resolution is not.
    #[test]
    fn only_an_aside_on_the_chats_resolved_model_is_the_chats_cache() {
        let fable = Some("claude-fable-5-2");
        let opus = Some("claude-opus-5-5");
        assert!(!same_model_aside(Some("opus"), fable, opus, fable));
        assert!(same_model_aside(None, fable, fable, fable));
        assert!(same_model_aside(Some(" "), fable, opus, fable));
        assert!(same_model_aside(
            Some("claude-fable-5-2"),
            fable,
            None,
            None
        ));
        // An alias against the chat's full id, nothing resolved: unknown.
        assert!(!same_model_aside(
            Some("opus"),
            Some("claude-opus-5-5"),
            None,
            None
        ));
        assert!(same_model_aside(
            Some("opus"),
            None,
            Some("claude-opus-5-5"),
            Some("Claude-Opus-5-5[1m]")
        ));
        assert!(!same_model_aside(Some("opus"), None, opus, None));
        assert!(!same_model_aside(Some("opus"), None, None, opus));
    }

    /// Aside-cache research 2026-11-23, run R2: a cold chat's aside read
    /// 27,014 (system and tools) and wrote 40,771 (the chat's messages);
    /// on the chat's own model both are the chat's cache now.
    #[test]
    fn an_own_model_asides_write_is_the_chats_cache() {
        assert_eq!(cached_for_chat(Some(27_014), Some(40_771), true), 67_785);
        assert_eq!(cached_for_chat(Some(27_014), Some(40_771), false), 27_014);
        assert_eq!(cached_for_chat(None, Some(5), true), 5);
        assert_eq!(cached_for_chat(None, None, false), 0);
    }
}

/// The asides that are seated now (item 919), by the card's `seq`: where
/// [`answer_aside_ask`] writes his answer. Gone when the aside ends.
static SEATED: std::sync::LazyLock<std::sync::Mutex<HashMap<u64, SeatedAside>>> =
    std::sync::LazyLock::new(Default::default);

/// A seated aside's place (item 919), with what its secret card's Allow
/// needs (item 1217): the chat its value is stored under, and the scrub
/// list its run reads.
#[derive(Clone)]
pub(crate) struct SeatedAside {
    dir: PathBuf,
    chat: Option<String>,
    scrub: nightloom_service::secret::Scrub,
}

pub(crate) struct Seated(u64);

impl Seated {
    fn register(seq: u64, seat: SeatedAside) -> Self {
        SEATED.lock().unwrap().insert(seq, seat);
        Self(seq)
    }
}

impl Drop for Seated {
    fn drop(&mut self) {
        SEATED.lock().unwrap().remove(&self.0);
    }
}

/// Start an aside's next `claude` process while he types in its box
/// (nightshift item 1192c — the aside's half of `prewarm_agent`, item 256):
/// the command `ask_aside` would spawn for the same model, effort and seat,
/// so Send finds the CLI, his hooks and the MCP servers done. Skipped
/// (`false`) while anything holds the chat's agent — its turn, another
/// aside — or the chat is not on Claude Code; the aside then spawns as
/// before.
#[tauri::command]
pub(crate) async fn prewarm_aside(
    app: AppHandle,
    state: State<'_, AppState>,
    model: Option<String>,
    effort: Option<String>,
    aside: Option<String>,
    session: Option<String>,
    chat: Option<String>,
) -> Result<bool, String> {
    // Item 1274: the aside's own chat when the window names it (held only —
    // a warm-up never loads a log), whatever is open.
    let target = match chat.as_deref() {
        Some(id) => match state.chats.target_at(id) {
            Some(t) => t,
            None => return Ok(false),
        },
        None => state.chats.target(),
    };
    if commands::codex::is_codex_target(&state, &target)
        || commands::gemini::is_gemini_target(&state, &target)
    {
        return Ok(false);
    }
    // Item 1265: on the chat's published settings, as the pinned aside runs —
    // never the chat's agent, so a running turn no longer skips it. The side
    // agent shares the chat's aside slot, where the ask takes the process.
    let Some(agent) = target
        .id()
        .and_then(|c| state.agents.published(c))
        .and_then(|p| p.side_agent())
    else {
        return Ok(false);
    };
    let seat = aside
        .as_deref()
        .and_then(|key| seat_for(&app, agent.spec(), target.id(), key));
    // Item 1265: a pinned thread's follow-up resumes its own session; its
    // first question is a saved fork of the chat's tip.
    use nightloom_service::agent::aside_pin::AsidePin;
    let pin = match session.filter(|s| !s.trim().is_empty()) {
        Some(session) => AsidePin::Continue { session },
        None => AsidePin::Start {
            from: None,
            at: None,
        },
    };
    agent
        .prewarm_aside_pinned(model.as_deref(), effort.as_deref(), seat.as_ref(), &pin)
        .map_err(|e| e.to_string())
}

/// Delete of a past aside (item 1265): its saved Claude Code session goes to
/// Nightloom's trash (`<chat's sessions folder>/trash/aside-sessions/`),
/// never deleted. `false` when there was no file.
#[tauri::command]
pub(crate) async fn trash_aside_session(
    app: AppHandle,
    state: State<'_, AppState>,
    session: String,
    chat: Option<String>,
) -> Result<bool, String> {
    use nightloom_service::agent::{aside_pin, cli_session};
    let projects = cli_session::projects_dir().ok_or("no home folder")?;
    let log_dir = state.log_dir().await;
    // Item 1274: the aside's own chat's folder when named, not the open one's.
    let cwd = chat
        .or_else(|| state.chats.focus())
        .and_then(|c| state.agents.published(&c))
        .and_then(|p| p.spec())
        .map(|s| s.workspace)
        .unwrap_or_default();
    // Item 1265 follow-up: nothing keeps a deleted thread's session warm.
    crate::keep_warm::stop_session(&app, &session);
    tokio::task::spawn_blocking(move || {
        aside_pin::trash_session(&projects, &cwd, &session, &aside_pin::trash_dir(&log_dir))
            .map(|m| m.is_some())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The chat's ask directory from its settings (item 1265): where a pinned
/// aside's record and seat go, found without the chat's log.
fn chat_dir_of(spec: &nightloom_service::agent::AgentSpec) -> Option<std::path::PathBuf> {
    spec.ask
        .as_ref()
        .map(|a| a.dir.clone())
        .or_else(|| spec.playwright.as_ref().map(|p| p.dir.clone()))
        .or_else(|| spec.brief.as_ref().map(|b| b.dir.clone()))
        .filter(|d| !d.as_os_str().is_empty())
}

/// Item 1274: why an aside of a chat in a closed project cannot ask yet —
/// Nightloom holds no Claude Code settings for that chat until its project
/// has been open once in this launch (the folder, tools and model are the
/// project's).
pub(crate) const FOREIGN_PROJECT: &str = "Not sent — this aside's chat is in a project Nightloom has not opened since launch, so it has no settings for that chat yet (its folder, tools and model). Open that project once; the aside then sends whatever chat is open. Your words stay in the box.";

/// Item 1274: the chat an aside asks of — the one the window names (held, or
/// read from its own project's folder), never the focus then; none named is
/// the open chat (an older call). A chat with no log is refused in words.
pub(crate) async fn aside_target(
    state: &AppState,
    chat: Option<&str>,
    project: Option<&str>,
) -> Result<crate::chats::Target, String> {
    match chat {
        Some(id) => aside_chat_target(state, id, project).await,
        None => Ok(state.chats.target()),
    }
}

/// Item 1284 (regression, 11:33 PM: "Not sent — this aside's chat could not be read from disk" on a chat that
/// exists): the aside's chat, found wherever its log is. The window may name no project, or the wrong one (its
/// note of a chat's project is empty after a relaunch), so after the named place it looks again once (a read
/// refused under load), then in every project's folder and the default one. Each failure's real error goes to
/// `logs/frontend-errors.log` (`aside_target: …`); only a chat with no log anywhere is refused.
async fn aside_chat_target(
    state: &AppState,
    id: &str,
    project: Option<&str>,
) -> Result<crate::chats::Target, String> {
    let first = match commands::chat::chat_target(state, id, project).await {
        Ok(t) => return Ok(t),
        Err(e) => e,
    };
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    if let Ok(t) = commands::chat::chat_target(state, id, project).await {
        return Ok(t);
    }
    let projects: Vec<String> = state
        .workspaces
        .lock()
        .await
        .registry
        .projects()
        .into_iter()
        .map(|p| p.id.clone())
        .collect();
    let mut tried = vec![format!(
        "{}: {first}",
        project.unwrap_or("(default folder)")
    )];
    for p in projects
        .iter()
        .map(|p| Some(p.as_str()))
        .chain(std::iter::once(None))
    {
        if p == project {
            continue;
        }
        match commands::chat::chat_target(state, id, p).await {
            Ok(t) => {
                aside_target_log(&format!(
                    "aside_target: chat {id} found in {} after {} (named: {:?})",
                    p.unwrap_or("(default folder)"),
                    tried.join("; "),
                    project
                ));
                return Ok(t);
            }
            Err(e) => tried.push(format!("{}: {e}", p.unwrap_or("(default folder)"))),
        }
    }
    aside_target_log(&format!(
        "aside_target: chat {id} not found — {}",
        tried.join("; ")
    ));
    Err("Not sent — this aside's chat could not be read from disk (deleted, or never saved). Your words stay in the box.".to_string())
}

fn aside_target_log(line: &str) {
    crate::commands::system::frontend_error_log(line.to_string());
}

/// A pinned aside's agent (items 1265 + 1266): a side agent on the chat's
/// published settings ([`agents::Agents::published`]). Never the chat's
/// agent lock, never its turn: a chat with no agent yet (none made since
/// launch, so no turn runs) gets one made from its log, read without
/// waiting. Refused in words when there is nothing to branch from.
///
/// Item 1274: `target` is the aside's own chat, whatever is open; its saved
/// session is read from its own log. `foreign`: that chat is in a project
/// other than the open one — its agent is made only from a spec kept for it,
/// never the rail's (another project's folder and settings); with neither,
/// the refusal says why in words.
///
/// Item 1304 (his "the fuck i it now bro", 2026-12-15): a chat compacted in
/// place (a [`SessionEvent::HandOff`](nightloom_core::session::SessionEvent)
/// after its last saved session) has no session to fork until its next reply
/// lands — ~~refused as "no session yet"~~. Its aside starts a fresh side
/// session seeded with the hand-off's brief, what the chat's next turn
/// sends ([`side_base`]); the second value is that brief.
pub(crate) fn pinned_agent(
    state: &AppState,
    target: &crate::chats::Target,
    placed: Placed,
    own_session: Option<&str>,
) -> Result<(nightloom_service::agent::ClaudeCodeAgent, Option<String>), String> {
    let chat = target.id().ok_or_else(|| NO_SESSION.to_string())?;
    // Read without waiting: `Busy` while the chat's turn runs.
    let open = target.try_lock().ok();
    let session = open.as_ref().map(|o| o.as_ref());
    // A thread that continues its own saved session needs nothing of the
    // chat's (full review 2026-12-16, aside.rs:1690): its follow-up is not
    // refused while a compacted chat's first new reply runs.
    let own = own_session.filter(|s| !s.trim().is_empty());
    let continues_own = |workspace: &std::path::Path| {
        own.is_some_and(|s| {
            nightloom_service::agent::cli_session::projects_dir().is_some_and(|p| {
                nightloom_service::agent::aside_pin::session_exists(&p, workspace, s)
            })
        })
    };
    pinned_agent_in(&state.agents, chat, session, placed, &continues_own)
}

/// [`pinned_agent`] on `agents`, for chat `chat` whose log is `session`
/// (`None` while its turn holds it). Synchronous and lock-free: it reads
/// the chat's published settings, never its agent's lock or busy state, so
/// it returns while the chat's turn runs (items 1265 + 1266).
/// `continues_own(workspace)`: the thread's own saved session is there.
pub(crate) fn pinned_agent_in(
    agents: &crate::agents::Agents,
    chat: &str,
    session: Option<Option<&nightloom_core::session::Session>>,
    placed: Placed,
    continues_own: &dyn Fn(&std::path::Path) -> bool,
) -> Result<(nightloom_service::agent::ClaudeCodeAgent, Option<String>), String> {
    let none = || NO_SESSION.to_string();
    let published = match agents.published(chat) {
        Some(p) => p,
        None => {
            let resume = session
                .flatten()
                .and_then(crate::commands::sessions::resume_of);
            if agents.reserved(chat) {
                agents.make_reserved(chat, resume).ok_or_else(none)?;
            } else {
                match placed {
                    Placed::Foreign => return Err(FOREIGN_PROJECT.to_string()),
                    // Item 1295: its own project's settings, kept on its
                    // agent alone — never as a reservation (M2).
                    Placed::Own(spec) => {
                        agents.make_own(chat, *spec, resume);
                    }
                    Placed::Here => {
                        agents.make(Some(chat), resume).ok_or_else(none)?;
                    }
                }
            }
            agents.published(chat).ok_or_else(none)?
        }
    };
    let agent = published.side_agent().ok_or_else(none)?;
    let own = continues_own(&agent.spec().workspace);
    let seed = side_base(agent.spec().resume.as_deref(), session, own)?;
    Ok((agent, seed))
}

/// A pinned aside asked of a chat with no saved Claude Code session.
pub(crate) const NO_SESSION: &str =
    "this chat has no Claude Code session to ask beside yet — send a message first";
/// Item 1304: no saved session, and the chat's log is held by its running
/// turn, so whether it was compacted cannot be read without waiting.
pub(crate) const NO_SESSION_TURN_RUNS: &str = "this chat has no saved Claude Code session yet and its reply is still running — ask again when that reply ends";

/// Item 1304: what a pinned aside branches from. `Ok(None)`: the chat's
/// saved session (`resume`). `Ok(Some(brief))`: none, because the chat was
/// compacted or handed off in place and no reply has landed since — a fresh
/// session seeded with the brief its next turn sends. `Err` in words when
/// there is nothing at all. `session`: the chat's log, `None` while its turn
/// holds it; `Some(None)` on New chat. `continues_own`: the thread resumes
/// its own saved session, which needs nothing of the chat's — `Ok(None)`
/// whatever the chat's log says or whether a turn holds it.
pub(crate) fn side_base(
    resume: Option<&str>,
    session: Option<Option<&nightloom_core::session::Session>>,
    continues_own: bool,
) -> Result<Option<String>, String> {
    if resume.is_some() || continues_own {
        return Ok(None);
    }
    match session {
        None => Err(NO_SESSION_TURN_RUNS.to_string()),
        Some(s) => s
            .and_then(|s| s.pending_hand_off())
            .map(|brief| Some(brief.to_string()))
            .ok_or_else(|| NO_SESSION.to_string()),
    }
}

/// Item 1295: where an aside's chat's log is — in the open project's folder
/// (the rail's settings are its own), in another project's (index into
/// `others`), or nowhere found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ChatHome {
    Open,
    Other(usize),
    Nowhere,
}

/// Item 1295: [`ChatHome`] of chat `chat`, by its log file: `open_dir` is the
/// open project's session folder (the default one when none is open),
/// `others` every other place a chat log may be.
pub(crate) fn chat_home(chat: &str, open_dir: &Path, others: &[PathBuf]) -> ChatHome {
    let file = format!("{chat}.jsonl");
    if open_dir.join(&file).is_file() {
        return ChatHome::Open;
    }
    match others.iter().position(|d| d.join(&file).is_file()) {
        Some(i) => ChatHome::Other(i),
        None => ChatHome::Nowhere,
    }
}

/// Where a pinned aside's chat's agent comes from (item 1295).
pub(crate) enum Placed {
    /// The open project's chat, or one with an agent or a kept spec: the
    /// rail's settings (or what is kept).
    Here,
    /// Another project's chat: its agent from this spec, its own project's.
    Own(Box<nightloom_service::agent::AgentSpec>),
    /// No log found, or no spec could be built: refused in words.
    Foreign,
}

/// Item 1295 (his chat refused with [`FOREIGN_PROJECT`] while its tab was
/// open): where a pinned aside's chat `chat` gets its agent. A chat with an
/// agent or a kept spec is [`Placed::Here`]; one whose log is in the open
/// project's folder runs on the rail's settings; one of another project (or
/// the unfiled folder while a project is open) gets a spec built from its
/// own project and log, as a job's chat in a closed project does
/// (`jobs::chat_spec`) — ~~kept for it~~ (2026-12-16, M2: a kept spec reads
/// as a queued message and held its auto-compaction off) made into its
/// agent alone. [`Placed::Foreign`] only when no log is found or no spec can
/// be built from it.
async fn own_project_spec(state: &AppState, chat: &str) -> Placed {
    if state.agents.published(chat).is_some() || state.agents.reserved(chat) {
        return Placed::Here;
    }
    let (active, projects) = {
        let ws = state.workspaces.lock().await;
        (ws.active.clone(), ws.registry.projects())
    };
    let open_dir = active
        .as_ref()
        .map_or_else(|| state.default_log_dir.clone(), |p| p.session_dir());
    // Every other place: each other project's folder, then the default one.
    let mut places: Vec<(Option<nightloom_service::project::Project>, PathBuf)> = projects
        .into_iter()
        .filter(|p| active.as_ref().is_none_or(|a| a.id != p.id))
        .map(|p| {
            let dir = p.session_dir();
            (Some(p), dir)
        })
        .collect();
    if active.is_some() {
        places.push((None, state.default_log_dir.clone()));
    }
    let dirs: Vec<PathBuf> = places.iter().map(|(_, d)| d.clone()).collect();
    let home = {
        let chat = chat.to_string();
        let open_dir = open_dir.clone();
        tokio::task::spawn_blocking(move || chat_home(&chat, &open_dir, &dirs))
            .await
            .unwrap_or(ChatHome::Nowhere)
    };
    let (project, dir) = match home {
        ChatHome::Open => return Placed::Here,
        ChatHome::Nowhere => {
            aside_target_log(&format!(
                "aside 1295: chat {chat} has no log in the open folder or any project's"
            ));
            return Placed::Foreign;
        }
        ChatHome::Other(i) => places.swap_remove(i),
    };
    let log = dir.join(format!("{chat}.jsonl"));
    let spec = tokio::task::spawn_blocking(move || crate::jobs::chat_spec(project.as_ref(), &log))
        .await
        .ok()
        .flatten();
    match spec {
        Some(spec) => Placed::Own(Box::new(spec)),
        None => {
            aside_target_log(&format!(
                "aside 1295: chat {chat}'s own project settings could not be built from {}",
                dir.display()
            ));
            Placed::Foreign
        }
    }
}

/// The aside's seat (item 919): its own directory under the chat's ask
/// directory, given the chat's standing answers, and the app's browser for
/// it — its own tab in the pane, keyed by
/// [`nightloom_service::claude_browser::aside_session`]. `None` when the
/// chat has no ask directory yet (nothing would read the seat).
fn seat_for(
    app: &AppHandle,
    spec: &nightloom_service::agent::AgentSpec,
    chat: Option<&str>,
    key: &str,
) -> Option<nightloom_service::agent::AsideSeat> {
    use nightloom_service::agent::AsideSeat;
    let chat_dir = spec
        .ask
        .as_ref()
        .map(|a| a.dir.clone())
        .filter(|d| !d.as_os_str().is_empty())
        .or_else(|| {
            spec.playwright
                .as_ref()
                .map(|p| p.dir.clone())
                .filter(|d| !d.as_os_str().is_empty())
        })
        // Item 1195: a chat with only the subagent brief still seats its
        // asides, so their subagents are briefed.
        .or_else(|| {
            spec.brief
                .as_ref()
                .map(|b| b.dir.clone())
                .filter(|d| !d.as_os_str().is_empty())
        })?;
    // Only the Unix branch below sets the endpoint.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut seat = AsideSeat::prepare(&chat_dir, key, None).ok()?;
    #[cfg(unix)]
    if let (Some(chat), Some(host)) = (
        chat.map(str::to_string).or_else(|| {
            chat_dir
                .file_name()
                .map(|c| c.to_string_lossy().into_owned())
        }),
        app.try_state::<crate::claude_browser::Host>(),
    ) && spec.playwright.as_ref().is_some_and(|p| !p.no_card)
    {
        let session = nightloom_service::claude_browser::aside_session(&chat, key);
        seat.endpoint = host.browsers.endpoint(&session, &seat.dir).ok();
    }
    #[cfg(not(unix))]
    let _ = (app, chat);
    Some(seat)
}

/// A call an aside's hook waits on (item 919), as the window's card reads
/// it: `call` is `null` once it is answered or gone.
#[derive(Serialize, Clone)]
pub(crate) struct AsideAsk {
    seq: u64,
    call: Option<nightloom_service::agent::ask::DeferredCall>,
    reason: Option<String>,
}

/// Watch the aside's directory for the call its hook waits on, and tell
/// the window each time it changes: the card shows in the aside.
fn watch_pending(
    app: AppHandle,
    seq: u64,
    dir: PathBuf,
    reasons: std::sync::Arc<std::sync::Mutex<nightloom_service::agent::own_browser::ReasonTracker>>,
) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        let mut last: Option<String> = None;
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let call = nightloom_service::agent::ask::aside_pending(&dir);
            let id = call.as_ref().map(|c| c.id.clone());
            if id != last {
                let reason = call.as_ref().and_then(|_| reasons.lock().unwrap().reason());
                let _ = app.emit("aside-ask", AsideAsk { seq, call, reason });
                last = id;
            }
        }
    })
}

/// The aside ended (item 919): a hook still waiting is answered with a
/// refusal so it ends, and the card goes.
fn release_pending(app: &AppHandle, seq: u64, dir: &Path) {
    use nightloom_service::agent::ask::{self, Answer, AskDir};
    if let Some(call) = ask::aside_pending(dir) {
        let _ = AskDir::new(dir).write(
            &call,
            &Answer::Deny {
                reason: ask::ASIDE_UNANSWERED.into(),
            },
        );
        let _ = std::fs::remove_file(dir.join(ask::PENDING_FILE));
    }
    let _ = app.emit(
        "aside-ask",
        AsideAsk {
            seq,
            call: None,
            reason: None,
        },
    );
}

/// His answer on an aside's card (item 919): `allow` or `deny`, for the
/// call `id` the aside `seq` waits on. Written to the aside's own
/// directory only, so nothing is approved in the chat. `answer` is the
/// `updatedInput` an allow carries — the question card's answers (item
/// 982), the same value the chat's `approve_call` takes.
#[tauri::command]
pub(crate) fn answer_aside_ask(
    seq: u64,
    id: String,
    decision: String,
    reason: Option<String>,
    answer: Option<serde_json::Value>,
) -> Result<(), String> {
    use nightloom_service::agent::ask::{self, Answer, AskDir};
    let seat = SEATED
        .lock()
        .unwrap()
        .get(&seq)
        .cloned()
        .ok_or_else(|| "this aside is no longer asking".to_string())?;
    let dir = seat.dir.clone();
    let call = ask::aside_pending(&dir)
        .filter(|c| c.id == id)
        .ok_or_else(|| "this card was already answered".to_string())?;
    // Item 1217: an aside's secret card — the window stored his value
    // first; the Allow notes its path where the chat's tool reads it and
    // adds it to the aside's scrub, or is refused when nothing arrived.
    let secret_refused = (decision == "allow"
        && call.name
            == nightloom_service::mcp_server::mcp_name(nightloom_service::secret::TOOL_NAME))
    .then(|| aside_secret_allow(&seat, &call.input).err())
    .flatten();
    let answer = if let Some(reason) = secret_refused {
        Answer::Deny { reason }
    } else if decision == "allow" {
        Answer::Allow {
            updated_input: answer,
            plan_then: None,
            grant: None,
        }
    } else {
        let fallback = if nightloom_service::agent::own_browser::is_playwright(&call.name) {
            nightloom_service::agent::own_browser::DECLINED
        } else {
            "the user declined this call"
        };
        Answer::Deny {
            reason: reason
                .filter(|r| !r.trim().is_empty())
                .unwrap_or_else(|| fallback.into()),
        }
    };
    AskDir::new(&dir)
        .write(&call, &answer)
        .map_err(|e| e.to_string())
}

/// His Allow on an aside's secret card (item 1217): `Err` is the refusal
/// the aside's model reads.
fn aside_secret_allow(seat: &SeatedAside, input: &serde_json::Value) -> Result<(), String> {
    use nightloom_service::secret;
    let name = secret::requested_name(input)?;
    let chat = seat
        .chat
        .clone()
        .or_else(|| {
            secret::chat_dir_of_seat(&seat.dir)
                .and_then(|d| d.file_name().map(|f| f.to_string_lossy().into_owned()))
        })
        .ok_or_else(|| secret::DECLINED.to_string())?;
    let chat_dir =
        secret::chat_dir_of_seat(&seat.dir).ok_or_else(|| secret::DECLINED.to_string())?;
    secret::answer_aside(
        &secret::Store::default(),
        &chat,
        &chat_dir,
        &name,
        Some(&seat.scrub),
    )
}

// ---- items 1044 + 1057: the chat's asides and records on disk ----

/// A chat's folder (`<log dir>/ask/<log stem>`), by its id, wherever its
/// log lives on the Mac: the open project's sessions, no project's, then
/// every registered project's.
async fn chat_ask_dir(state: &AppState, chat: &str) -> Result<PathBuf, String> {
    chat_log_and_ask_dir(state, chat).await.map(|(_, dir)| dir)
}

/// [`chat_ask_dir`] and the chat's log.
pub(crate) async fn chat_log_and_ask_dir(
    state: &AppState,
    chat: &str,
) -> Result<(PathBuf, PathBuf), String> {
    if !nightloom_service::store::is_log_id(chat) {
        return Err(format!("no chat {chat}"));
    }
    let mut dirs = vec![state.log_dir().await, state.default_log_dir.clone()];
    dirs.extend(
        state
            .workspaces
            .lock()
            .await
            .registry
            .projects()
            .into_iter()
            .map(|p| p.session_dir()),
    );
    let id = chat.to_string();
    blocking(move || -> Result<(PathBuf, PathBuf), String> {
        let path = dirs
            .iter()
            .find_map(|dir| store::find_by_prefix(dir, &id).ok())
            .ok_or_else(|| format!("no chat {id}"))?;
        let dir = nightloom_service::approval_rules::ask_dir_of_log(&path)?;
        Ok((path, dir))
    })
    .await
}

/// Item 1044: write a chat's aside threads whole, beside the chat
/// (`aside_store::ASIDES_FILE`), in the window's stored form — the copy the
/// away server mirrors with the chat. The window never sends a private
/// chat's.
#[tauri::command]
pub(crate) async fn save_chat_asides(
    state: State<'_, AppState>,
    chat: String,
    doc: serde_json::Value,
) -> Result<(), String> {
    let (log, dir) = chat_log_and_ask_dir(&state, &chat).await?;
    blocking(move || {
        // Blocker 217's rule, kept on disk too: an incognito chat's asides
        // are written nowhere, whatever the window sends.
        if store::mode_of_log(&log) != Some(nightloom_core::ChatMode::Normal) {
            return Err("a private chat's asides are not written".to_string());
        }
        nightloom_service::aside_store::write_asides(&dir, &doc)
    })
    .await
}

/// Item 1044: a chat's aside threads as written beside it; `None` when it
/// has none on disk.
#[tauri::command]
pub(crate) async fn load_chat_asides(
    state: State<'_, AppState>,
    chat: String,
) -> Result<Option<serde_json::Value>, String> {
    let dir = chat_ask_dir(&state, &chat).await?;
    blocking(move || -> Result<_, String> { Ok(nightloom_service::aside_store::read_asides(&dir)) })
        .await
}

/// Item 1044, phase 2: the away server's aside exchanges for a chat, as the
/// sync's pull brought them down beside it (`aside_store::AWAY_FILE`, which
/// only the pull writes); `None` when none came. The window folds them
/// into its own threads (`asideAway.ts`).
#[tauri::command]
pub(crate) async fn load_away_asides(
    state: State<'_, AppState>,
    chat: String,
) -> Result<Option<serde_json::Value>, String> {
    let dir = chat_ask_dir(&state, &chat).await?;
    blocking(move || -> Result<_, String> {
        let path = dir.join(nightloom_service::aside_store::AWAY_FILE);
        if !path.is_file() {
            return Ok(None);
        }
        let doc = nightloom_service::aside_store::read_away(&path, &chat);
        serde_json::to_value(doc)
            .map(Some)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Item 1057 (1052's fix 2): the open chat's prefix parts that changed
/// since its newest turn — non-empty when the context figure is a reading
/// from before a prompt change (a Nightloom update drops earlier thinking,
/// so the next send comes in lower). Empty when unchanged, unknown (its
/// turn holds the agent, no spec yet) or with no turn recorded.
#[tauri::command]
pub(crate) async fn prompt_changed_since_reply(
    state: State<'_, AppState>,
    chat: String,
) -> Result<Vec<String>, String> {
    let target = state.chats.target();
    if target.id() != Some(chat.as_str()) {
        return Ok(Vec::new());
    }
    let Some(dir) = target.try_lock().ok().and_then(|open| {
        open.as_ref()
            .and_then(nightloom_service::cache_miss::ask_dir_of)
    }) else {
        return Ok(Vec::new());
    };
    let Some(spec) = state.agents.spec_of(&chat, true) else {
        return Ok(Vec::new());
    };
    blocking(move || -> Result<Vec<String>, String> {
        use nightloom_service::cache_miss;
        let now = cache_miss::print_of(&cache_miss::parts_of(&spec));
        Ok(nightloom_service::aside_store::turn_prefix_changed(
            &dir, &now,
        ))
    })
    .await
}

/// One aside question for a ChatGPT chat ([`ask_codex`]).
pub(crate) struct CodexAside {
    text: String,
    seq: u64,
    images: Vec<ImageInput>,
    documents: Vec<DocumentInput>,
    files: Vec<nightloom_service::attach::FileInput>,
    model: Option<String>,
    effort: Option<String>,
    key: Option<String>,
}

/// An aside on a ChatGPT chat (item 1121): a fork of the chat's Codex
/// thread where the chat stands, the question a turn there
/// (`CodexEngine::run_aside`). The same `aside-phase`, `aside-delta` and
/// `aside-turn-event` a Claude Code aside sends, the same [`AsideResult`]
/// with the cost and cache fields empty (Codex reports neither). Nothing
/// is recorded in the chat's log, and the chat's thread is not written.
///
/// It waits for the chat's running turn, as a Claude Code aside waits for
/// the chat's agent, and says `queued` past a beat. Stop and
/// `cancel_aside` reach it while it waits and while it runs. Its files are
/// saved under the workspace's `asides` folder, as a Claude Code aside's.
async fn ask_codex(
    app: &AppHandle,
    state: &AppState,
    power: &power::Holder,
    target: &chats::Target,
    cancel: &CancellationToken,
    ask: CodexAside,
) -> Result<AsideResult, String> {
    use nightloom_service::codex::{aside::AsideAsk, attach::CodexInput, thread_sync};
    let seq = ask.seq;
    let stopped = || "the aside was cancelled".to_string();
    // Read before the chat's lock is taken, as `send_codex` reads it.
    let log_dir = state.log_dir().await;
    // Where the chat stands, read once its turn (if one runs) lets go.
    let lock = target.lock();
    tokio::pin!(lock);
    let open = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(stopped()),
        open = &mut lock => open,
        _ = tokio::time::sleep(ASIDE_QUEUED_AFTER) => {
            let _ = app.emit("aside-phase", AsidePhase { seq, phase: "queued" });
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(stopped()),
                open = &mut lock => open,
            }
        }
    };
    let (chat, at, auto_compact) = {
        let session = open.as_ref().ok_or("no chat is open")?;
        let at =
            thread_sync::mark(session).ok_or(nightloom_service::codex::aside::NOTHING_TO_READ)?;
        let auto_compact = commands::codex::auto_compact_of(session, &log_dir);
        (session.id.clone(), at, auto_compact)
    };
    drop(open);
    let engine = commands::codex::engine_of(state, &chat, auto_compact).ok_or("not connected")?;
    let _ = app.emit(
        "aside-phase",
        AsidePhase {
            seq,
            phase: "running",
        },
    );
    let sent_ms = keep_warm::now();
    let _awake = power.acquire();
    *state.cancel.lock().unwrap_or_else(|p| p.into_inner()) = cancel.clone();
    let input = CodexInput::prepare(
        &engine.spec().workspace,
        "asides",
        ask.text,
        ask.images,
        ask.documents,
        &ask.files,
    )?;
    let approver = commands::codex::CodexApprover {
        pending: &state.gate.pending,
        calls: &state.codex_calls,
        answers: &state.gate.answers,
        chat: &chat,
        cancel,
        show: |request: ApprovalRequest<'_>| app.emit("tool-approval", request).is_ok(),
    };
    // Item 1216d: a write helper the aside calls gets its cards in the chat.
    let _helper_cards = engine.spec().ask_engine.as_ref().map(|a| {
        super::helper_cards::HelperCards::arm_in(
            app,
            &chat,
            a.serve.dir.clone(),
            nightloom_service::agent::cross_gate::Scope::ALL,
            cancel,
        )
    });
    let mut answer = String::new();
    let mut on_event = |e: TurnEvent| {
        if let TurnEvent::TextDelta { text } = &e {
            answer.push_str(text);
            let _ = app.emit(
                "aside-delta",
                AsideDelta {
                    seq,
                    text: text.clone(),
                },
            );
        } else if aside_drawn(&e) {
            tell_phone_compacted(app, seq, &e);
            let _ = app.emit("aside-turn-event", AsideTurnEvent { seq, event: e });
        }
    };
    let out = engine
        .run_aside(
            AsideAsk {
                key: ask.key,
                at,
                input,
                model: ask.model,
                effort: ask.effort,
            },
            cancel,
            &approver,
            &mut on_event,
        )
        .await?;
    // A failure with nothing said reads in words where the answer would.
    if out.is_error && answer.trim().is_empty() {
        answer = out
            .stop_reason
            .as_deref()
            .map(|r| r.strip_prefix("error: ").unwrap_or(r).to_string())
            .unwrap_or_else(|| "The aside failed without saying why.".into());
    }
    // Blocker 2694: its helpers' spend; the chat's next turn starts after.
    let helpers = match engine.spec().ask_engine.as_ref() {
        Some(a) => {
            let runs = nightloom_service::agent::cross::fold_runs(&a.serve.dir, sent_ms, &[]);
            nightloom_service::agent::cross::mark_folded(&a.serve.dir, keep_warm::now());
            runs
        }
        None => Vec::new(),
    };
    Ok(AsideResult {
        helpers,
        signed_out: false,
        // Item 1297d: their engines' own word for a stream that ended early.
        cut_off: engine_cut_off(out.stop_reason.as_deref()),
        answer,
        cost_usd: None,
        cache_read: 0,
        is_error: out.is_error,
        notices: out.notices,
        model: out.model,
        input_tokens: out.usage.input_tokens,
        output_tokens: out.usage.output_tokens,
        context_tokens: (out.usage.input_tokens > 0)
            .then_some(out.usage.input_tokens + out.usage.output_tokens),
        sent_ms,
        round_read: 0,
        first_read: None,
        first_write: None,
        plan_est: None,
        limit: None,
        changes: Vec::new(),
        marks_chat: false,
        suggestion: None,
        council_blocks: Vec::new(),
        codex_limit: out.limit,
        tool_images: Default::default(),
        pin: None,
    })
}

/// An aside on a Gemini chat (item 1125 wave 2): the question goes to its
/// own Antigravity session given the chat so far as text
/// (`GeminiEngine::ask_aside_with`); follow-ups under the same key continue
/// it while the server lives, and `close_aside` lets it go. The same
/// `aside-phase`, `aside-delta` and `aside-turn-event` a ChatGPT aside sends
/// ([`ask_codex`]), the same [`AsideResult`] with the cost and cache fields
/// empty. The chat's log is not written: the exchange goes into a scratch
/// log dropped here.
///
/// It waits for the chat's running turn (the engine's own lock) and says
/// `queued` past a beat; Stop and `cancel_aside` reach it while it waits
/// and while it runs. Its files are saved under the workspace's `asides`
/// folder, as a ChatGPT aside's.
async fn ask_gemini(
    app: &AppHandle,
    state: &AppState,
    power: &power::Holder,
    target: &chats::Target,
    cancel: &CancellationToken,
    ask: CodexAside,
) -> Result<AsideResult, String> {
    use nightloom_service::gemini::{GeminiAsk, GeminiInput};
    let seq = ask.seq;
    let stopped = || "the aside was cancelled".to_string();
    // The chat as it stands, read once its turn (if one runs) lets go.
    let lock = target.lock();
    tokio::pin!(lock);
    let open = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(stopped()),
        open = &mut lock => open,
        _ = tokio::time::sleep(ASIDE_QUEUED_AFTER) => {
            let _ = app.emit("aside-phase", AsidePhase { seq, phase: "queued" });
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(stopped()),
                open = &mut lock => open,
            }
        }
    };
    // A copy of the chat's events: the aside reads it while the chat is
    // free to take its next turn.
    let (chat, copy) = {
        let session = open.as_ref().ok_or("no chat is open")?;
        let mut copy = Session::new();
        for event in session.events() {
            copy.record(event.clone());
        }
        (session.id.clone(), copy)
    };
    drop(open);
    let engine = commands::gemini::engine_of(state, &chat).ok_or("not connected")?;
    let _ = app.emit(
        "aside-phase",
        AsidePhase {
            seq,
            phase: "running",
        },
    );
    let sent_ms = keep_warm::now();
    let _awake = power.acquire();
    *state.cancel.lock().unwrap_or_else(|p| p.into_inner()) = cancel.clone();
    let input = GeminiInput::prepare(
        &engine.spec().workspace,
        "asides",
        ask.text,
        ask.images,
        ask.documents,
        &ask.files,
    )?;
    let approver = commands::codex::CodexApprover {
        pending: &state.gate.pending,
        calls: &state.codex_calls,
        answers: &state.gate.answers,
        chat: &chat,
        cancel,
        show: |request: ApprovalRequest<'_>| app.emit("tool-approval", request).is_ok(),
    };
    // Item 1216d: a write helper the aside calls gets its cards in the chat.
    let _helper_cards = engine.spec().ask_engine.as_ref().map(|a| {
        super::helper_cards::HelperCards::arm_in(
            app,
            &chat,
            a.serve.dir.clone(),
            nightloom_service::agent::cross_gate::Scope::ALL,
            cancel,
        )
    });
    let mut answer = String::new();
    let mut on_event = |e: TurnEvent| {
        if let TurnEvent::TextDelta { text } = &e {
            answer.push_str(text);
            let _ = app.emit(
                "aside-delta",
                AsideDelta {
                    seq,
                    text: text.clone(),
                },
            );
        } else if aside_drawn(&e) {
            tell_phone_compacted(app, seq, &e);
            let _ = app.emit("aside-turn-event", AsideTurnEvent { seq, event: e });
        }
    };
    let mut scratch = Session::new();
    let ask = GeminiAsk {
        key: ask.key.unwrap_or_else(|| format!("seq-{seq}")),
        input,
        model: ask.model,
        effort: ask.effort,
    };
    let out = engine
        .ask_aside_with(&copy, ask, &mut scratch, cancel, &approver, &mut on_event)
        .await?;
    if out.is_error && answer.trim().is_empty() {
        answer = out
            .stop_reason
            .as_deref()
            .map(|r| {
                r.strip_prefix("error: ")
                    .or_else(|| r.strip_prefix(nightloom_core::SIGNED_OUT_REASON))
                    .unwrap_or(r)
                    .to_string()
            })
            .unwrap_or_else(|| "The aside failed without saying why.".into());
    }
    // Blocker 2694: its helpers' spend; the chat's next turn starts after.
    let helpers = match engine.spec().ask_engine.as_ref() {
        Some(a) => {
            let runs = nightloom_service::agent::cross::fold_runs(&a.serve.dir, sent_ms, &[]);
            nightloom_service::agent::cross::mark_folded(&a.serve.dir, keep_warm::now());
            runs
        }
        None => Vec::new(),
    };
    Ok(AsideResult {
        helpers,
        signed_out: false,
        // Item 1297d: their engines' own word for a stream that ended early.
        cut_off: engine_cut_off(out.stop_reason.as_deref()),
        answer,
        cost_usd: None,
        cache_read: 0,
        is_error: out.is_error,
        notices: out.notices,
        model: out.model,
        input_tokens: out.usage.input_tokens,
        output_tokens: out.usage.output_tokens,
        context_tokens: (out.usage.input_tokens > 0)
            .then_some(out.usage.input_tokens + out.usage.output_tokens),
        sent_ms,
        round_read: 0,
        first_read: None,
        first_write: None,
        plan_est: None,
        limit: None,
        changes: Vec::new(),
        marks_chat: false,
        suggestion: None,
        council_blocks: Vec::new(),
        codex_limit: None,
        tool_images: Default::default(),
        pin: None,
    })
}
