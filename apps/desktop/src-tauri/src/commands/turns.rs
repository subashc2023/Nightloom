//! Turn commands: send, send to the agent, prewarm, compact, cancel and approve a call (moved from main.rs, item 642).

#[allow(unused_imports)]
use crate::*;

/// Run one user turn, streaming progress as `turn-event` window events.
///
/// `images` and `documents` are base64 payloads the frontend already read
/// off a paste or a drop. They go into the session log verbatim rather than
/// as file paths, so the transcript keeps rendering after the source file
/// moves — see [`nightloom_core::ImageInput`].
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn send(
    app: AppHandle,
    state: State<'_, AppState>,
    power: State<'_, power::Holder>,
    text: String,
    images: Option<Vec<ImageInput>>,
    documents: Option<Vec<DocumentInput>>,
    stop_key: Option<String>,
    // Said aloud in the phone's voice mode (item 246 wave 3, 3C): recorded
    // `spoken`, and the sidecar carries the "answer for the ear" note.
    spoken: Option<bool>,
) -> Result<TurnOutcome, String> {
    // The chat this message was typed into, read once, as `send_agent`
    // does since A3 (A4 review, 2026-09-29): ~~`lock_or_start`, reading
    // the focus after the awaits below~~ — a provider turn can run off
    // screen since A4, and a chat opened in that gap got this message.
    let target = state.chats.target();
    // The engine out of its lock (backlog 159, A4): nothing else waits on
    // this turn for it.
    let chat = state
        .chat
        .lock()
        .await
        .clone()
        .ok_or_else(|| "not connected".to_string())?;
    // One provider turn at a time, refused in words — before a New chat's
    // log is made for a turn that cannot run.
    let one = ProviderTurn::claim(&state.gate.turn, PROVIDER_TURN_BUSY)?;
    // The Mac stays awake for the turn (nightshift backlog 101): held to
    // the end of this function, whichever way it ends.
    let _awake = power.acquire();

    // Item 1043: a provider turn runs in the open project, read before the
    // chat's lock (the order `log_dir` takes them in).
    let active_project = state.active().await;
    let away_project = active_project.as_ref().map(|p| p.id.clone());
    // Item 1292: the open project's folder, where the file tools work.
    let changes_workspace = active_project.and_then(|p| p.workspace);
    let log_dir = state.log_dir().await;
    let pending = *state.pending_mode.lock().await;
    let pending_kind = *state.pending_kind.lock().await;
    let (mut held, _) = state
        .chats
        .lock_or_start_at(&target, pending, pending_kind, &log_dir)
        .await?;
    let session: &mut Session = &mut held;
    // Item 1120 review: a Codex chat's history is Codex's thread; a turn on
    // another engine would run without it and end the chat's Codex thread.
    commands::codex::refuse_in_codex_chat(session, "send with another engine")?;
    // Item 1125: nor in a Gemini chat (Antigravity holds its history).
    commands::gemini::refuse_in_gemini_chat(session, "send with another engine")?;
    state.chats.mark_turn(&session.id);
    // Item 1283: transcript reads of this chat are refused until the turn ends.
    let _running = state.chats.begin_turn(&session.id);
    let chat_id = session.id.clone();
    // The chat's id as the turn starts, as the agent engine sends it
    // (nightshift backlog 211): a New chat's sidebar row appears now, not
    // when the turn ends. An ephemeral chat has no row to show.
    if session.log_path().is_some() {
        let _ = app.emit("turn-chat", session.id.clone());
    }

    let cancel = CancellationToken::new();
    *state.cancel.lock().unwrap() = cancel.clone();
    // Its chat and its own token, for its prompts (A4 review).
    one.name(&chat_id, &cancel);
    // Stop by chat and by the window's turn key, as `send_agent` (A4): the
    // turn can run off screen now, and a Stop must name it.
    let _stop = TurnStop::register(&state.turn_cancels, &chat_id, &cancel);
    let _stop_key = stop_key
        .as_deref()
        .map(|k| TurnStop::register(&state.turn_cancels, k, &cancel));
    if let Some(k) = &stop_key
        && take_early_stop(&state.early_stops, k)
    {
        cancel.cancel();
    }

    // Each event names its chat (A4), as the agent engine's do: the window
    // routes a turn running off screen to its own tab.
    // Item 1292: what this turn changes on disk, for the project's other chats.
    let before_look = changes_workspace.clone().map(|at| {
        tokio::task::spawn_blocking(move || nightloom_service::aside_changes::Snapshot::take(&at))
    });
    let span = changes_workspace.as_deref().map(TurnSpan::begin);
    let mut collector = nightloom_service::aside_changes::Collector::new();
    let mut on_event = |e: TurnEvent| {
        collector.on_event(&e);
        let _ = app.emit("turn-event", ChatEvent::new(&chat_id, &e));
    };
    let input = TurnInput {
        text,
        images: images.unwrap_or_default(),
        documents: documents.unwrap_or_default(),
    };
    let sealed_before = session.write_failure().is_some();
    let outcome = if spoken == Some(true) {
        chat.run_spoken_turn(session, input, &cancel, &mut on_event)
            .await
    } else {
        chat.run_turn(session, input, &cancel, &mut on_event).await
    };
    // Item 1043: its chat goes up to the away server soon after, as an
    // agent turn's does.
    crate::away::after_turn(&app, away_project.as_deref());
    // Item 1292: its changed files, for the project's other chats.
    if let (Some(ws), Some(span)) = (changes_workspace, span) {
        emit_chat_changes(
            app.clone(),
            chat_id.clone(),
            away_project.clone(),
            ws,
            before_look,
            collector,
            span,
        );
    }
    // On the transition only, which needs no flag to remember: a log seals
    // once, and a turn that sealed it looks from here exactly like one that
    // did not. There is no stderr behind this window for the notice to go to,
    // and a chat that stopped being saved goes on answering as if it were.
    if !sealed_before && let Some(failure) = session.write_failure() {
        let _ = app.emit("turn-notice", failure.summary());
    }
    outcome.map_err(|e| e.to_string())
}

/// What one agent turn spent and where it went.
///
/// Separate from [`TurnOutcome`] because almost none of it is the same
/// question. A provider turn's outcome is about the request; this is about a
/// subscription — which plan window the turn came out of, and what the same
/// turn would have cost on the API, which is worth showing precisely because
/// it is the number *not* being charged.
#[derive(Serialize)]
pub(crate) struct AgentTurn {
    /// The model the CLI resolved to, and its window if the table knows it.
    /// Reported rather than guessed at connect: `sonnet` is an alias, and
    /// only the CLI can say which snapshot it means today.
    model: Option<String>,
    context_limit: Option<u64>,
    /// The CLI's own client-side estimate, and **not** a bill.
    cost_usd: Option<f64>,
    /// `cost_usd`'s share of the plan at the fitted rates (item 699): the
    /// cache-miss toast says it at the turn's end, before the turn's
    /// `turn-usage.jsonl` line (written at the next reading) exists.
    /// `None` before the fit has enough replies, or with no cost.
    plan_est: Option<nightloom_service::turn_usage::Estimate>,
    /// Assistant turns the CLI took internally, tool rounds included.
    rounds: Option<u32>,
    /// The plan window. Present only on an OAuth run, which makes it the one
    /// honest signal that this turn was billed to the plan and not to a key.
    plan: Option<nightloom_service::agent::RateLimitInfo>,
    /// The usage limit that stopped the turn (nightshift backlog 164):
    /// the transcript marks the turn *paused by the limit* and offers a
    /// Resume that runs after `resets_at`. `None` on every other end.
    limit: Option<nightloom_service::agent::LimitHit>,
    notices: Vec<String>,
    is_error: bool,
    /// Folders outside every tree the chat may see that the CLI refused
    /// a read in this turn (nightshift backlog 143, pass 2), each once —
    /// the rail offers each for a grant, for the chat or the project.
    refused: Vec<String>,
    /// The rail's folder list, refreshed, when the approval card granted
    /// a folder this turn; absent otherwise (the connect's list stands).
    folders: Option<Vec<FolderInfo>>,
    /// The ids of the messages he sent mid-turn that the turn took
    /// (backlog 328); any other he sent is still his queue's.
    delivered: Vec<String>,
}

/// Run one user turn on the agent engine, streaming the same `turn-event`s
/// the provider path does.
///
/// The turn is recorded into the session log in the ordinary shape — see
/// [`Recorder`] for why, and for the pairing guarantee that keeps the log
/// replayable if the rail is later switched back to a provider. What the log
/// is *not* is the thing the next turn replays: that is the agent's own
/// session, resumed by the id recorded alongside.
///
/// `images` and `documents` are the same base64 payloads `send` takes, and
/// they land in the log the same way — the user event carries them verbatim,
/// so a chat that started on this engine projects onto a provider request
/// with its attachments intact if the rail is switched. How they reach the
/// CLI is the agent's business (`ClaudeCodeAgent::run_turn`: a stdin line
/// rather than argv, for that one turn).
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn send_agent(
    app: AppHandle,
    state: State<'_, AppState>,
    power: State<'_, power::Holder>,
    holds: State<'_, prompt_hold::Pending>,
    text: String,
    images: Option<Vec<ImageInput>>,
    documents: Option<Vec<DocumentInput>>,
    council: Option<nightloom_service::council::CouncilRequest>,
    stop_key: Option<String>,
    // Said aloud in the phone's voice mode (item 246 wave 3, 3C): the log
    // keeps his words marked `spoken`; the CLI gets them with the note.
    spoken: Option<bool>,
    // Files neither an image, a PDF nor text (nightshift item 277, layer
    // 3): copied into the chat's own folder under the workspace, and the
    // message names where, for the model to open with its tools.
    files: Option<Vec<nightloom_service::attach::FileInput>>,
    // A queued message sent in the background at its chat's own turn's
    // end (nightshift blocker 1467): the chat it was queued in and that
    // chat's project. That chat or nothing — never the focus.
    chat: Option<String>,
    project: Option<String>,
) -> Result<AgentTurn, String> {
    // The message's timing line (nightshift item 256): begun here, before
    // any lock, under the window's name for the turn — its Send, call and
    // first-paint marks arrive by `turn_timing_window`.
    let timing = nightloom_service::turn_timing::TurnTiming::begin(
        nightloom_service::turn_timing::DESKTOP,
        stop_key.clone(),
        nightloom_service::turn_timing::log_path(),
    );
    let _timing_end = timing.end_guard();
    if let Some(c) = &council {
        c.validate().map_err(|e| e.to_string())?;
    }
    // The chat this message was typed into, read once (backlog 159, A3;
    // A2 review finding 2): the agent and the log below are both its,
    // however fast he switches chats meanwhile. ~~`lock_agent` and then
    // `lock_or_start`, each reading the focus afresh~~.
    let target = match &chat {
        // Held, or read now from its own project's folder (backlog 535: a
        // scheduled message goes into its chat whatever is open).
        Some(id) => chat_target(&state, id, project.as_deref()).await?,
        None => state.chats.target(),
    };
    // Item 1355: a busy-stretch summary that is ready goes in first, so this
    // message goes out on the swapped chat, as after his Compact — before
    // the agent's lock and the chat's, which the swap takes.
    if let Some(id) = target.id() {
        crate::busy_stretch::swap_at_send(&app, &state, id).await;
    }
    let active_project = state
        .workspaces
        .lock()
        .await
        .active
        .as_ref()
        .map(|p| p.id.clone());
    let mut agent_guard = match &chat {
        // Its own agent, built for its own project (1467); a new one from
        // the rail's spec only when that spec is its project's.
        Some(id) => match state.agents.existing(id) {
            Some(slot) => agents::Guard::new(slot.lock_owned().await),
            // The spec kept for it when something was scheduled in it
            // (backlog 535): its own project's, whatever is open now.
            None if state.agents.reserved(id) => {
                let resume = target.lock().await.as_ref().and_then(resume_of);
                match state.agents.make_reserved(id, resume) {
                    Some(slot) => agents::Guard::new(slot.lock_owned().await),
                    None => agents::Guard::none(),
                }
            }
            None if project == active_project => lock_agent_at(&state, &target).await,
            None => {
                return Err("that chat's project is not open and it has no agent now — its message stays queued there".to_string());
            }
        },
        None => lock_agent_at(&state, &target).await,
    };
    // Its slot, for New chat's first turn to hand to the chat it makes.
    let agent_slot = agent_guard.is_some().then(|| agent_guard.slot().clone());
    let agent = agent_guard
        .as_mut()
        .ok_or_else(|| "not connected".to_string())?;
    // Awake for the whole turn, every resume of a deferred call included
    // (nightshift backlog 101); the guard drops with the function.
    let _awake = power.acquire();

    let log_dir = state.log_dir().await;
    // The project the turn runs in (backlog 159, A4; blocker 630: he may
    // switch projects while it runs off screen): a folder granted "for the
    // project" mid-turn goes to this one, not the one open by then.
    // A background send's is its chat's own (1467).
    let turn_project = if chat.is_some() {
        project.clone()
    } else {
        active_project
    };
    let pending = *state.pending_mode.lock().await;
    let pending_kind = *state.pending_kind.lock().await;
    // The open chat's own lock, held for the turn — no other chat's
    // (backlog 159, A1): he may open another chat meanwhile and every
    // command there answers at once.
    let (mut held, created) = state
        .chats
        .lock_or_start_at(&target, pending, pending_kind, &log_dir)
        .await?;
    let session: &mut Session = &mut held;
    if let Some(id) = &chat
        && session.id != *id
    {
        return Err("the chat named is not the chat locked — nothing was sent".to_string());
    }
    // Item 1120 review: never a Claude Code turn in a Codex chat (it would
    // start without the thread and record a session over it).
    commands::codex::refuse_in_codex_chat(session, "send with another engine")?;
    // Item 1125: nor in a Gemini chat (Antigravity holds its history).
    commands::gemini::refuse_in_gemini_chat(session, "send with another engine")?;
    // The log is the truth of what the chat may do (item 746's review):
    // an agent made from a spec built before its kind changed, or for the
    // chat on screen (a read-only job's chat made from the newest
    // connection's spec by a prewarm or an open), is held to the Chat
    // policy here, at the one place every turn passes.
    agent.hold_to_kind_policy(session.kind(), session.declared_kind());
    // A background send's log folder is its chat's, not the open project's (1467).
    let log_dir = match (&chat, session.log_path().and_then(|p| p.parent())) {
        (Some(_), Some(dir)) => dir.to_path_buf(),
        _ => log_dir,
    };
    state.chats.mark_turn(&session.id);
    // Item 1283: transcript reads of this chat are refused until the turn ends.
    let _running = state.chats.begin_turn(&session.id);
    // The chat this turn runs in, on every event it sends the window
    // (backlog 159, A2): two chats may be streaming at once.
    let chat_id = session.id.clone();
    // New chat's agent is the chat's it just made (backlog 159, A2).
    if created && let Some(slot) = &agent_slot {
        state.agents.adopt_new(&chat_id, slot);
    }
    // A connection built on New chat now belongs to the chat this turn
    // created; what it sends is that chat's hold (nightshift backlog 174).
    if created {
        holds
            .bind_new_chat(
                &session.id,
                (session.mode() != ChatMode::Ephemeral)
                    .then(|| prompt_hold::file_for(&log_dir, &session.id)),
            )
            .await;
    }
    // (Whether the log was sealed before the turn is sampled in
    // `run_agent_turn`, before its first append.)
    // The files go where the CLI can read them (its working directory),
    // under this chat's id, before the turn; the note is part of what he
    // sent, so the log and the transcript say where they went too.
    let mut text = text;
    let files = files.unwrap_or_default();
    if !files.is_empty() {
        let paths =
            nightloom_service::attach::save_chat_files(&agent.spec().workspace, &chat_id, &files)?;
        let note = nightloom_service::attach::files_note_for(&paths, &files);
        text = if text.trim().is_empty() {
            note
        } else {
            format!("{text}\n\n{note}")
        };
    }
    let input = TurnInput {
        text,
        images: images.unwrap_or_default(),
        documents: documents.unwrap_or_default(),
    };
    let cancel = CancellationToken::new();
    *state.cancel.lock().unwrap() = cancel.clone();
    // Stop by chat (backlog 159, A2); the entry goes when the turn does.
    let _stop = TurnStop::register(&state.turn_cancels, &chat_id, &cancel);
    // The window's own name for this turn (backlog 159, A3): a New chat's
    // first turn is stopped by it before its first event tells the window
    // the chat's id. A Stop that came before this line is applied now.
    let _stop_key = stop_key
        .as_deref()
        .map(|k| TurnStop::register(&state.turn_cancels, k, &cancel));
    if let Some(k) = &stop_key
        && take_early_stop(&state.early_stops, k)
    {
        cancel.cancel();
    }
    // What he sends while it runs goes into it (backlog 328).
    let inbox = agent.inbox();
    let _inbox = InboxReg::register(
        &state.inboxes,
        std::iter::once(chat_id.clone())
            .chain(stop_key.clone())
            .collect(),
        &inbox,
    );

    // The Ask position's files live beside the chat's log, per chat
    // (`agent::ask`): `<log dir>/ask/<chat id>/`. An ephemeral chat has no
    // log and no Ask (`AgentSpec::apply_mode` drops it), so nothing to
    // point at is the expected case there. Pointed *before* the council's
    // seats since 2026-09-22 (nightshift backlog 165, pass 2): the seats
    // start the message's budget ledger in this directory, so it has to
    // be the chat's — on a chat's first turn it was still empty here.
    let ask_dir = session
        .log_path()
        .and_then(|p| p.file_stem().map(|s| s.to_os_string()))
        .map(|stem| log_dir.join("ask").join(stem));
    // His message is going out: a keep-warm ping in flight stops (582).
    keep_warm::sent(&app, &session.id, ask_dir.as_deref());
    if let Some(dir) = &ask_dir {
        agent.set_ask_dir(dir.clone());
        // Claude's browser (nightshift item 508): the chat's Playwright
        // server attaches to the browser the app keeps for the chat.
        claude_browser::point(
            app.try_state::<claude_browser::Host>().as_deref(),
            agent,
            dir,
        );
        // The chat's id for the window's budget meter and stop card on a
        // chat's first turn, which it otherwise learns only at the end
        // (nightshift backlog 192; review 2026-09-23 finding 4).
        if let Some(id) = dir.file_name() {
            let _ = app.emit("turn-chat", id.to_string_lossy());
        }
        // The checkpoint and the fork's command line beside the brief
        // (nightshift backlog 104, pass 3), for a checkpoint helper this
        // turn may spawn.
        sync_checkpoint(session, agent, dir);
    }
    // Item 1216 slice 3: a write helper's edits and commands (the hook runs
    // it in this chat's `forks/`) on this chat's card.
    let _helper_cards = ask_dir
        .as_ref()
        .map(|dir| super::helper_cards::HelperCards::arm(&app, &chat_id, dir.clone(), &cancel));

    // The turn itself (nightshift item 268, step 1): the typed message on
    // the log, the council's seats, the stream rendered and recorded, the
    // Ask position's round trip and the log's end of turn now live in
    // `nightloom_service::agent_turn::run_agent_turn`, which the headless
    // `serve` runs too. What stays here is what only the window has: its
    // events, the project registry it holds, a chat name, the checkpoint,
    // and the rail's `AgentTurn`.
    // Subagent rules changed while the cache is warm (nightshift backlog
    // 293): the new rules ride after this message, on the wire only.
    let wire_note = holds.take_rules_note(&chat_id).await;
    // The notes index, Start here or vault index moved since the chat's
    // held text (item 725): what moved rides after the message too.
    let wire_note = match (wire_note, holds.take_layer_note(&chat_id).await) {
        (Some(a), Some(b)) => Some(format!("{a}\n\n{b}")),
        (a, b) => a.or(b),
    };
    // The chat's preview ended since the model last heard (item 445): it
    // is told now, on the wire, rather than by failing tool calls.
    let wire_note = preview::with_ended_note(&app, ask_dir.as_deref(), wire_note);
    // Item 1277: a chat past the old hand-off mark (practices' ~300k, held in
    // a warm chat's prefix until it goes cold) is told it compacts and never
    // hands off — on the wire, after the cached prefix, so no rewrite.
    let wire_note = nightloom_service::hand_off::chat_wire_note(
        wire_note,
        session
            .context_usage()
            .map_or(0, |u| u.input_tokens + u.output_tokens),
    );
    // Item 845 (846 §2, §7 steps 2–3): a message to Home carries the view
    // he typed from and what he did on the stage since Home last looked,
    // on the wire only (the transcript shows his words as he typed them).
    // The clicks it took come back (item 872) if the message never reaches
    // the model (below).
    let (wire_note, home_taken) = home_wire_note(&state, turn_project.as_deref(), wire_note).await;
    // The cache-miss check (item 727): this request's prefix print, and
    // how many replies the log held before it, for the check at its end.
    let miss_before = nightloom_service::cache_miss::assistant_count(session);
    if let Some(dir) = &ask_dir {
        nightloom_service::cache_miss::record_print_quiet(
            dir,
            nightloom_service::cache_miss::Kind::Turn,
            keep_warm::now(),
            agent.spec(),
        );
    }
    // Item 1043: the turn's own project, for the away push at its end.
    let away_project = turn_project.clone();
    // Item 1292: what this turn changes on disk, for the project's other
    // chats — its edit calls from the stream, and a look at the workspace
    // (taken beside the turn, never ahead of it) for its shell commands.
    let changes_workspace = agent.spec().workspace.clone();
    let before_look = {
        let at = changes_workspace.clone();
        tokio::task::spawn_blocking(move || nightloom_service::aside_changes::Snapshot::take(&at))
    };
    let span = TurnSpan::begin(&changes_workspace);
    let env = DesktopTurnEnv {
        app: &app,
        state: &state,
        turn_project,
        timing: timing.clone(),
        changes: std::sync::Mutex::new(nightloom_service::aside_changes::Collector::new()),
    };
    let end = run_agent_turn(
        AgentTurnRun {
            agent,
            session,
            chat_id: &chat_id,
            input,
            spoken: spoken == Some(true),
            wire_note,
            council,
            cancel: &cancel,
            ask_dir: ask_dir.clone(),
            ask: &state.ask,
        },
        &env,
    )
    .await;
    // Item 1043: a marked chat's log goes up to the away server seconds
    // after its turn ends (whichever way it ended), not at the next pass.
    crate::away::after_turn(&app, away_project.as_deref());
    // Item 1292: the files this turn changed go to the window (whichever way
    // it ended — they changed all the same), off the turn's return path.
    let collector = env.changes.into_inner().unwrap_or_default();
    emit_chat_changes(
        app.clone(),
        chat_id.clone(),
        away_project.clone(),
        changes_workspace,
        Some(before_look),
        collector,
        span,
    );
    // Item 872 (845 review finding 11): his stage clicks this message
    // carried are given back for Home's next look when the model never
    // read it — the turn failed outright, stopped in the council (no chair
    // ran), or the CLI ended before it named a session (a Stop or a
    // failure at its start). Once the CLI named a session the message is
    // in Home's own history, which its next turn resumes: an error, the
    // plan's limit or his Stop after that point leaves it there, and
    // giving the clicks back would show them twice (872 review).
    if let Some((config, rows)) = &home_taken {
        let unread = match &end {
            Err(_) => true,
            Ok(AgentTurnEnd::Done { outcome, .. }) => outcome.session_id.is_none(),
            Ok(AgentTurnEnd::StoppedInCouncil) => true,
        };
        if unread && let Err(e) = nightloom_service::home::tasks::requeue(config, rows) {
            eprintln!("home: clicks not given back after a failed send: {e}");
        }
    }
    let end = end?;
    let (outcome, granted_any, context_limit) = match end {
        AgentTurnEnd::StoppedInCouncil => {
            return Ok(AgentTurn {
                model: None,
                context_limit: None,
                cost_usd: None,
                plan_est: None,
                rounds: None,
                plan: None,
                limit: None,
                notices: vec!["stopped during the council's seats; no chair ran".into()],
                is_error: false,
                refused: Vec::new(),
                folders: None,
                delivered: Vec::new(),
            });
        }
        AgentTurnEnd::Done {
            outcome,
            granted_any,
            context_limit,
        } => (*outcome, granted_any, context_limit),
    };
    // Re-borrowed: the run took the guards' references for its length.
    let session: &mut Session = &mut held;
    let agent = agent_guard
        .as_mut()
        .ok_or_else(|| "not connected".to_string())?;
    // A name for the chat (nightshift backlog 209): spawned, never
    // awaited — the turn returns as it would without it.
    if !outcome.is_error && !cancel.is_cancelled() {
        chat_name::after_turn(&app, session, agent.spec());
    }
    // The checkpoint again, now that the CLI's file holds this turn
    // (backlog 104): the first exchange sets it, and its uuid resolves
    // here rather than at the next send, so the transcript's marker shows
    // at once.
    if let Some(dir) = &ask_dir {
        sync_checkpoint(session, agent, dir);
    }
    // Keep-warm starts again from this reply, if the chat's switch is on
    // (582) — not from a turn paused on his answer or by the plan's limit.
    if outcome.deferred.is_none() && outcome.limit.is_none() {
        keep_warm::replied(&app, session, agent.spec(), ask_dir.as_deref());
    }
    // Item 1270: the keep-warm check — this turn's first round read, for a
    // chat that was warm when the Mac last slept.
    if !outcome.is_error
        && !cancel.is_cancelled()
        && let Some(t) = nightloom_service::cache_miss::turn_read(session, miss_before)
    {
        crate::warm_audit::replied(
            &app,
            &session.id,
            session.title().unwrap_or("this chat"),
            t.read,
            t.context,
        );
    }
    // Item 727: a first round that read under 80% of the context it
    // resumed, neither expired nor chosen, is logged to cache-miss.jsonl —
    // off the turn's path (it reads the CLI's session file).
    if !outcome.is_error
        && !cancel.is_cancelled()
        && let Some(mut req) = nightloom_service::cache_miss::turn_request(
            session,
            miss_before,
            ask_dir.as_deref(),
            &agent.spec().workspace,
            crate::resume_of(session).as_deref(),
            outcome.cost_usd,
        )
    {
        // Item 1260: a miss's line is priced as its toast is — the first
        // round's re-write at the model's cache rates, not the whole run.
        if let Some(t) = nightloom_service::cache_miss::turn_read(session, miss_before)
            && (t.read as f64) < nightloom_service::cache_miss::HIT_SHARE * t.context as f64
        {
            req.cost_usd = crate::commands::usage::rewrite_usd(
                &state,
                outcome.model.as_deref(),
                t.read,
                t.write,
            )
            .await;
        }
        crate::commands::cli::check_request(&app, req);
    }
    // The reads the CLI refused outside the trees (backlog 143, pass 2):
    // each folder once, for the rail to offer the grant after the fact.
    let trees = agent_trees(agent);
    let mut refused: Vec<String> = Vec::new();
    for d in &outcome.denied {
        if let Some(dir) = nightloom_service::agent::outside_folder(&d.tool_input, &trees) {
            let shown = dir.to_string_lossy().into_owned();
            if !refused.contains(&shown) {
                refused.push(shown);
            }
        }
    }
    // The rail's list, refreshed, when a grant landed this turn — it
    // otherwise reads it at connect, and no reconnect happened.
    let folders = if granted_any {
        let active = state.active().await;
        Some(
            extra_folders(active.as_ref(), Some(&*session))
                .iter()
                .map(|(path, source)| FolderInfo {
                    path: path.to_string_lossy().into_owned(),
                    source: (*source).into(),
                    alias: None,
                })
                .collect(),
        )
    } else {
        None
    };
    let plan_est =
        nightloom_service::turn_usage::estimate_cost(outcome.cost_usd, outcome.model.as_deref());
    Ok(AgentTurn {
        model: outcome.model,
        context_limit,
        cost_usd: outcome.cost_usd,
        plan_est,
        rounds: outcome.rounds,
        plan: outcome.rate_limit,
        limit: outcome.limit,
        notices: outcome.notices,
        is_error: outcome.is_error,
        refused,
        folders,
        delivered: inbox.taken(),
    })
}

/// The window's marks for one agent turn (nightshift item 256): when Send
/// was pressed, when `send_agent` was called, and the frame that drew the
/// first text, as epoch ms (`turnTiming.ts`). `key` is the turn's stop key.
/// The line in `turn-timing.log` is written with them.
#[tauri::command]
pub(crate) fn turn_timing_window(
    key: String,
    sent: u64,
    invoked: Option<u64>,
    painted: Option<u64>,
) {
    nightloom_service::turn_timing::window_marks(
        &key,
        nightloom_service::turn_timing::WindowMarks {
            sent,
            invoked,
            painted,
        },
    );
}

/// Start the open chat's next `claude` process while he types (nightshift
/// item 256, `agent::warm`): the CLI, his hooks and the MCP servers are
/// then done by Send, and the message's first text comes ~1 s sooner
/// (measured 2026-10-03). The window calls this as the composer gets a
/// draft, and as the open chat's turn ends (blocker 1240). Nothing waits: a chat whose turn or aside holds its agent, or
/// whose log is busy, is skipped (`false`), and the turn spawns as before.
/// The ask folder is pointed as `send_agent` points it, so the chat's
/// first message after opening it is the same command too.
#[tauri::command]
pub(crate) async fn prewarm_agent(
    state: State<'_, AppState>,
    browsers: State<'_, claude_browser::Host>,
) -> Result<bool, String> {
    let target = state.chats.target();
    let slot = match state.agents.slot(target.id()) {
        agents::Found::Off => return Ok(false),
        agents::Found::Ready(slot) => slot,
        agents::Found::Make => {
            // The chat's lock taken and let go before the agent's, as in
            // `lock_agent_at`.
            let resume = match target.try_lock() {
                Ok(open) => open.as_ref().and_then(resume_of),
                Err(_) => return Ok(false),
            };
            match state.agents.make(target.id(), resume) {
                Some(slot) => slot,
                None => return Ok(false),
            }
        }
    };
    let Ok(mut agent) = slot.try_lock() else {
        return Ok(false);
    };
    let log_dir = state.log_dir().await;
    let ask_dir = match target.try_lock() {
        Ok(open) => open
            .as_ref()
            .and_then(|s| s.log_path())
            .and_then(|p| p.file_stem().map(|s| s.to_os_string()))
            .map(|stem| log_dir.join("ask").join(stem)),
        Err(_) => return Ok(false),
    };
    if let Some(dir) = ask_dir {
        let spec = agent.spec();
        let pointed = spec.ask.as_ref().is_none_or(|a| a.dir == dir)
            && spec.brief.as_ref().is_none_or(|b| b.dir == dir)
            && spec.playwright.as_ref().is_none_or(|p| p.dir == dir);
        if !pointed {
            agent.set_ask_dir(dir.clone());
        }
        // As `send_agent` points it (item 508), so the warm process is
        // the same command the turn would spawn.
        claude_browser::point(Some(&*browsers), &mut agent, &dir);
    }
    // Item 722: and a fresh usage reading, off to the side, so his
    // message's own hook shows one without running `/usage` in front of
    // the model's first request.
    nightloom_service::plan_usage::refresh_soon();
    agent.prewarm().map_err(|e| e.to_string())
}

/// What [`run_agent_turn`] needs of the window (item 268, step 1): its
/// events, and the project registry a folder granted "for the project"
/// is kept in — the turn's own project (backlog 159, A4), which may no
/// longer be the open one.
pub(crate) struct DesktopTurnEnv<'a> {
    app: &'a AppHandle,
    state: &'a AppState,
    turn_project: Option<String>,
    /// Begun at `send_agent`'s first line (item 256).
    timing: Arc<nightloom_service::turn_timing::TurnTiming>,
    /// Item 1292: the turn's edit and shell calls, for what it changed.
    changes: std::sync::Mutex<nightloom_service::aside_changes::Collector>,
}

/// Item 1292: one chat turn's changed files, for its project's other chats
/// (`chat-changes`; the window keeps them until each chat's next message).
#[derive(Serialize, Clone)]
struct ChatChanges {
    chat: String,
    project: Option<String>,
    changes: Vec<nightloom_service::aside_changes::Change>,
}

/// Item 1292 review: every chat turn's span in its workspace, so one
/// turn's shell look knows when another chat's turn wrote there meanwhile.
static TURN_SPANS: std::sync::Mutex<nightloom_service::aside_changes::TurnSpans> =
    std::sync::Mutex::new(nightloom_service::aside_changes::TurnSpans::new());

/// One chat turn's span, begun beside its before-look; ended by
/// [`emit_chat_changes`], or on drop when the turn left early.
pub(crate) struct TurnSpan(Option<u64>);

impl TurnSpan {
    pub(crate) fn begin(workspace: &Path) -> Self {
        let now = nightloom_service::aside_changes::now_ns();
        let mut t = TURN_SPANS.lock().unwrap_or_else(|p| p.into_inner());
        Self(Some(t.begin(workspace, now)))
    }

    /// Ends it now: the other chats' turns that ran beside it.
    fn finish(mut self) -> Vec<(u128, u128)> {
        let Some(id) = self.0.take() else {
            return Vec::new();
        };
        let now = nightloom_service::aside_changes::now_ns();
        let mut t = TURN_SPANS.lock().unwrap_or_else(|p| p.into_inner());
        t.end(id, now)
    }
}

impl Drop for TurnSpan {
    fn drop(&mut self) {
        if let Some(id) = self.0.take() {
            let now = nightloom_service::aside_changes::now_ns();
            let mut t = TURN_SPANS.lock().unwrap_or_else(|p| p.into_inner());
            let _ = t.end(id, now);
        }
    }
}

/// The look after (only when the turn ran a shell command), the list, and
/// the event — spawned, so the turn returns as it would without it.
/// Every engine's turn ends here (Claude Code, the API engine, Codex, Gemini).
/// A shell call that overlapped another chat's turn in the same workspace
/// is credited only with files its command names (review nit, 1291's rule).
pub(crate) fn emit_chat_changes(
    app: AppHandle,
    chat: String,
    project: Option<String>,
    workspace: std::path::PathBuf,
    before: Option<tokio::task::JoinHandle<Option<nightloom_service::aside_changes::Snapshot>>>,
    collector: nightloom_service::aside_changes::Collector,
    span: TurnSpan,
) {
    use nightloom_service::aside_changes::Snapshot;
    let busy = span.finish();
    tauri::async_runtime::spawn(async move {
        let before = match before {
            Some(b) => b.await.ok().flatten(),
            None => None,
        };
        let after = match (&before, collector.ran_shell()) {
            (Some(_), true) => {
                let at = workspace.clone();
                tokio::task::spawn_blocking(move || Snapshot::take(&at))
                    .await
                    .ok()
                    .flatten()
            }
            _ => None,
        };
        // Item 1292b: the global files (memory, CLAUDE.md, practices) —
        // its edits to them are marked, and a shell call that names one
        // is seen writing it; the window shares those with every chat.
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
            &busy,
            &globals,
        );
        if !changes.is_empty() {
            let _ = app.emit(
                "chat-changes",
                ChatChanges {
                    chat,
                    project,
                    changes,
                },
            );
        }
    });
}

#[async_trait::async_trait]
impl TurnEnv for DesktopTurnEnv<'_> {
    fn event(&self, chat: &str, event: &TurnEvent) {
        if let Ok(mut c) = self.changes.lock() {
            c.on_event(event);
        }
        let _ = self.app.emit("turn-event", ChatEvent::new(chat, event));
    }

    fn notice(&self, text: String) {
        let _ = self.app.emit("turn-notice", text);
    }

    fn approval(&self, prompt: &ApprovalPrompt<'_>) {
        let _ = self.app.emit("tool-approval", prompt);
    }

    /// Item 1204: the chat's own browser, filled from Bitwarden.
    async fn fill_saved_login(
        &self,
        chat: &str,
        host: &str,
        pick: &nightloom_service::saved_login::LoginPick,
    ) -> Result<nightloom_service::saved_login::FilledLogin, String> {
        let Some(h) = self.app.try_state::<claude_browser::Host>() else {
            return Err(nightloom_service::saved_login::NO_BROWSER.into());
        };
        let browsers = Arc::clone(&h.browsers);
        nightloom_service::saved_login::fill_with(self.bitwarden(), &browsers, chat, host, pick)
            .await
    }

    fn nudge(&self, nudge: &nightloom_service::agent_turn::ApprovalNudge<'_>) {
        // 783: the window pushes the phone (it knows the chat's name) and,
        // on a set-aside, takes the card down; the phone's stream carries
        // the same event.
        let _ = self.app.emit("approval-nudge", nudge);
    }

    /// Item 783's finish: nobody at the Mac and no phone connected.
    fn unattended(&self) -> bool {
        crate::remote::nobody_here(self.app)
    }

    fn timing(&self) -> Option<Arc<nightloom_service::turn_timing::TurnTiming>> {
        Some(self.timing.clone())
    }

    /// Item 784: he has left the Mac.
    fn unwatched(&self, _chat: &str) -> bool {
        crate::remote::away_from_mac()
    }

    fn job_of(&self, chat: &str) -> Option<nightloom_service::runaway::JobUsual> {
        crate::remote::job_usual(self.app, chat)
    }

    async fn grant_to_project(&self, dir: &Path) -> ProjectGrant {
        let mut guard = self.state.workspaces.lock().await;
        let written = self
            .turn_project
            .as_deref()
            .and_then(|id| guard.registry.find(id).cloned())
            .map(|p| {
                let mut list = p.extra_folders.clone();
                list.push(dir.to_path_buf());
                guard.registry.set_extra_folders(&p.id, list)
            });
        match written {
            Some(Ok(project)) => {
                if guard.active.as_ref().is_some_and(|a| a.id == project.id) {
                    guard.active = Some(project);
                }
                ProjectGrant::Kept
            }
            Some(Err(e)) => ProjectGrant::Failed(e),
            // No project to keep it: the chat keeps it instead, which is
            // the nearest thing to what was asked and still on a log.
            None => ProjectGrant::NoProject,
        }
    }
}

/// Compact the active session: earlier turns are superseded by a
/// model-written summary (recorded as a session event; the log keeps the
/// full history). Cancellable via `cancel`, which leaves the session
/// unchanged.
#[tauri::command]
pub(crate) async fn compact(
    app: AppHandle,
    state: State<'_, AppState>,
    power: State<'_, power::Holder>,
) -> Result<CompactOutcome, String> {
    not_in_agent_mode(&state, "compact").await?;
    // Out of its lock (A4), as `send`.
    let chat = state
        .chat
        .lock()
        .await
        .clone()
        .ok_or_else(|| "not connected".to_string())?;
    // Not beside another chat's provider turn (A4 review, 2026-09-29):
    // it would take over the one `AppState::cancel`, and its Stop (which
    // names no chat) would refuse that turn's open prompts. Before A4 it
    // waited for the turn on the engine's lock; now it says so.
    let _one = ProviderTurn::claim(
        &state.gate.turn,
        "a turn is running in another chat — compact this one when it ends",
    )?;
    // A compaction is a model call too (nightshift backlog 101).
    let _awake = power.acquire();
    // Item 1043 follow-up: read before the chat's lock (the order `log_dir` takes them in).
    let away_project = state.active().await.map(|p| p.id);
    let mut session_guard = state.chats.lock_focused().await;
    let session = session_guard
        .as_mut()
        .ok_or_else(|| "no active session".to_string())?;

    let cancel = CancellationToken::new();
    *state.cancel.lock().unwrap() = cancel.clone();
    let out = chat
        .compact(session, &cancel)
        .await
        .map_err(|e| e.to_string());
    // Item 1043 follow-up: a compaction writes its summary to the log —
    // a marked chat's goes up to the away server soon after, as a turn's.
    crate::away::after_turn(&app, away_project.as_deref());
    out
}

/// Interrupt the in-flight turn or compaction, if any.
///
/// `chat` (backlog 159, A2): stop that chat's agent turn and nothing else
/// — two chats may be running. Without it, the latest turn (the phone's
/// Stop, a compaction, the provider engine), as before.
#[tauri::command]
pub(crate) fn cancel(state: State<'_, AppState>, chat: Option<String>) {
    if let Some(chat) = chat {
        let (token, others) = {
            let map = state.turn_cancels.lock().unwrap_or_else(|p| p.into_inner());
            let token = map.get(&chat).cloned();
            // A turn key with no turn registered yet (backlog 159, A3): the
            // turn has not reached its registration — a New chat's first
            // turn stopped at once. Held for it, and never the fallthrough
            // below, which stops whichever turn registered last: another
            // chat's. Held *under the map's lock* (A3 review, 2026-09-25):
            // `send_agent` registers the key and then takes a held Stop,
            // so a Stop checked before the registration and held after
            // the take was lost.
            if token.is_none() && is_turn_key(&chat) {
                hold_early_stop(&state.early_stops, &chat);
                return;
            }
            (token, !map.is_empty())
        };
        if let Some(token) = token {
            // The turn refuses its own deferred call and lets go of it
            // (`send_agent`); another chat's prompt stays.
            token.cancel();
            return;
        }
        // The named chat has no turn registered (it just ended, or has not
        // registered yet) while another chat's runs: the fallthrough below
        // would stop *that* turn — `state.cancel` is the latest turn's —
        // and let go of its prompts (review 2026-09-25, finding 1).
        if others {
            return;
        }
    }
    state.cancel.lock().unwrap().cancel();
    state
        .gate
        .deny_all("the turn was interrupted before this was approved");
    // A deferred call's wait is raced against the token above, and the
    // turn refuses the call on disk itself (`send_agent`); this only lets
    // go of the receiver so nothing is left keyed by a dead call.
    state.ask.abandon_all();
}

/// Keep a secret he typed on a `request_secret` card (nightshift item
/// 766), before the card's Allow: the value goes to its one private file
/// and nowhere else — this command logs nothing and its error names
/// nothing of the value. The turn reads it back when the Allow arrives.
#[tauri::command]
pub(crate) fn store_secret(chat: String, name: String, value: String) -> Result<(), String> {
    nightloom_service::secret::Store::default()
        .put(&chat, &name, &value)
        .map(|_| ())
}

/// Item 1217: "Also keep it at <path>" on a `request_secret` card — the
/// value he just stored (typed or from Bitwarden) is copied, from its
/// private file, to the file under `~/.config/` the model named, 0600. The
/// value never comes back to the window, and the error names none of it.
#[tauri::command]
pub(crate) fn keep_secret(chat: String, name: String, path: String) -> Result<String, String> {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "Not kept: no home folder.".to_string())?;
    nightloom_service::secret::keep_copy(
        &nightloom_service::secret::Store::default(),
        &chat,
        &name,
        std::path::Path::new(&path),
        &home,
    )
    .map(|p| p.display().to_string())
}

/// Item 766 part 2: whether the card can read from Bitwarden —
/// `missing`, `unauthenticated`, `locked` or `unlocked`. Runs `bw status`
/// only (never unlock, never login), when a card asks; nothing at launch.
#[tauri::command]
pub(crate) async fn bitwarden_ready() -> nightloom_service::bitwarden::Ready {
    let vault = nightloom_service::bitwarden::Vault::global();
    tauri::async_runtime::spawn_blocking(move || vault.ready())
        .await
        .unwrap_or(nightloom_service::bitwarden::Ready::Missing)
}

/// The key he pasted from `bw unlock --raw`: held in memory only, never
/// logged; the state it leaves.
#[tauri::command]
pub(crate) async fn bitwarden_use_session(
    key: String,
) -> Result<nightloom_service::bitwarden::Ready, String> {
    let vault = nightloom_service::bitwarden::Vault::global();
    tauri::async_runtime::spawn_blocking(move || vault.use_session(&key))
        .await
        .map_err(|e| e.to_string())?
}

/// Forget the held Bitwarden session now (Settings).
#[tauri::command]
pub(crate) fn bitwarden_forget_session() {
    nightloom_service::bitwarden::Vault::global().forget_session();
}

/// Vault items matching `query`: names, a host and field names — never a
/// value.
#[tauri::command]
pub(crate) async fn bitwarden_search(
    query: String,
) -> Result<Vec<nightloom_service::bitwarden::ItemView>, String> {
    let vault = nightloom_service::bitwarden::Vault::global();
    tauri::async_runtime::spawn_blocking(move || vault.search(&query))
        .await
        .map_err(|e| e.to_string())?
}

/// The card's *Use once* / *Always for this command*: Nightloom reads the
/// one value through `bw` and writes it to the same 0600 file a typed
/// value goes to; `always_for` (the command the model named) also keeps
/// the rule. The value never comes back to the window.
#[tauri::command]
pub(crate) async fn bitwarden_store(
    chat: String,
    name: String,
    item_id: String,
    field: String,
    always_for: Option<String>,
) -> Result<(), String> {
    let vault = nightloom_service::bitwarden::Vault::global();
    tauri::async_runtime::spawn_blocking(move || {
        nightloom_service::bitwarden::store_from_item(
            &vault,
            &nightloom_service::secret::Store::default(),
            nightloom_service::project::config_dir().as_deref(),
            &chat,
            &name,
            &item_id,
            &field,
            always_for.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The "always" rules, for Settings, with whether a session is held.
#[tauri::command]
pub(crate) fn bitwarden_rules() -> serde_json::Value {
    let rules = nightloom_service::project::config_dir()
        .map(|h| nightloom_service::bitwarden::rules(&h))
        .unwrap_or_default();
    // Item 825: rules dropped on load (a wrapper prefix), until he presses OK.
    let dropped = nightloom_service::project::config_dir()
        .map(|h| nightloom_service::bitwarden::dropped(&h))
        .unwrap_or_default();
    serde_json::json!({
        "rules": rules,
        "dropped": dropped,
        "session": nightloom_service::bitwarden::Vault::global().holds_session(),
    })
}

/// Item 826: Touch ID unlock set up or not, the session, the pre-arm.
#[tauri::command]
pub(crate) fn bitwarden_touch_status() -> nightloom_service::bitwarden_unlock::TouchStatus {
    let home = nightloom_service::project::config_dir();
    nightloom_service::bitwarden_unlock::status(
        &nightloom_service::bitwarden::Vault::global(),
        home.as_deref(),
    )
}

/// Item 826, set up once: `bw unlock` with the password he typed; kept in
/// the Keychain only if `bw` accepts it. The password is never logged.
#[tauri::command]
pub(crate) async fn bitwarden_touch_setup(
    password: String,
) -> Result<nightloom_service::bitwarden::Ready, String> {
    let home =
        nightloom_service::project::config_dir().ok_or_else(|| "no settings folder".to_string())?;
    tokio::task::spawn_blocking(move || {
        nightloom_service::bitwarden_unlock::set_up(
            &nightloom_service::bitwarden::Vault::global(),
            &nightloom_service::bitwarden_unlock::KeychainMaster,
            &home,
            &password,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Item 826: *Unlock with Touch ID*.
#[tauri::command]
pub(crate) async fn bitwarden_touch_unlock() -> Result<nightloom_service::bitwarden::Ready, String>
{
    tokio::task::spawn_blocking(|| {
        nightloom_service::bitwarden_unlock::unlock(
            &nightloom_service::bitwarden::Vault::global(),
            &crate::bitwarden_touch::TouchId,
            &nightloom_service::bitwarden_unlock::KeychainMaster,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Item 826: forget the stored master password (Settings).
#[tauri::command]
pub(crate) fn bitwarden_touch_forget() -> Result<(), String> {
    let home =
        nightloom_service::project::config_dir().ok_or_else(|| "no settings folder".to_string())?;
    nightloom_service::bitwarden_unlock::forget(
        &nightloom_service::bitwarden_unlock::KeychainMaster,
        &home,
    )
}

/// Item 826, the pre-arm: the Always rules picked, until `until` (RFC 3339).
#[tauri::command]
pub(crate) async fn bitwarden_arm(
    rule_ids: Vec<String>,
    until: String,
) -> Result<nightloom_service::bitwarden::ArmView, String> {
    let home =
        nightloom_service::project::config_dir().ok_or_else(|| "no settings folder".to_string())?;
    let until = chrono::DateTime::parse_from_rfc3339(&until)
        .map_err(|_| "That end time could not be read.".to_string())?;
    let until: std::time::SystemTime = until.with_timezone(&chrono::Utc).into();
    tokio::task::spawn_blocking(move || {
        nightloom_service::bitwarden_unlock::arm(
            &nightloom_service::bitwarden::Vault::global(),
            &crate::bitwarden_touch::TouchId,
            &nightloom_service::bitwarden_unlock::KeychainMaster,
            &home,
            &rule_ids,
            until,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Item 826: *End now* on a pre-arm.
#[tauri::command]
pub(crate) fn bitwarden_disarm() {
    nightloom_service::bitwarden::Vault::global().disarm();
}

/// He pressed OK on the dropped-rule notes (item 825).
#[tauri::command]
pub(crate) fn bitwarden_clear_dropped() -> Result<(), String> {
    let home =
        nightloom_service::project::config_dir().ok_or_else(|| "no settings folder".to_string())?;
    nightloom_service::bitwarden::clear_dropped(&home)
}

/// Remove one "always" rule (Settings).
#[tauri::command]
pub(crate) fn bitwarden_remove_rule(
    id: String,
) -> Result<Vec<nightloom_service::bitwarden::Rule>, String> {
    let home =
        nightloom_service::project::config_dir().ok_or_else(|| "no settings folder".to_string())?;
    nightloom_service::bitwarden::remove_rule(&home, &id)
}

/// Answer one `tool-approval` prompt.
///
/// `decision` is "allow", "always" or "deny"; a `reason` on a denial is
/// handed to the model, which is the point — it is what lets it try something
/// else instead of repeating the same call.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) fn approve_call(
    state: State<'_, AppState>,
    id: String,
    name: String,
    decision: String,
    reason: Option<String>,
    answer: Option<serde_json::Value>,
    then: Option<String>,
    grant_dir: Option<String>,
    grant_scope: Option<String>,
    reply: Option<String>,
    reply_id: Option<String>,
) -> Result<(), String> {
    // A call the CLI deferred (nightshift backlog 084) is answered on its
    // own gate, and "always" there is a rule for this chat, not the
    // process-wide policy: `agent::ask::Answer::AllowForChat`. `answer` is
    // the `updatedInput` a question or a plan sends back with an allow;
    // `then` is the plan card's pick, `ask` or `auto` (backlog 085);
    // `grant_dir` and `grant_scope` (`chat` or `project`) are the card's
    // *Allow, and let … see this folder* on a call outside the trees
    // (backlog 143, pass 2) — the turn takes the grant from the answer.
    if state.ask.has(&id) {
        use nightloom_service::agent::{Answer, FolderGrant, GrantScope, PlanThen};
        let grant = match (
            grant_dir,
            grant_scope.as_deref().and_then(GrantScope::parse),
        ) {
            (Some(dir), Some(scope)) if !dir.trim().is_empty() => Some(FolderGrant {
                dir: PathBuf::from(dir.trim()),
                scope,
            }),
            _ => None,
        };
        let answer = match decision.as_str() {
            "allow" => Answer::Allow {
                updated_input: answer,
                plan_then: then.as_deref().and_then(PlanThen::parse),
                grant,
            },
            "always" => Answer::AllowForChat {
                updated_input: answer,
            },
            // His message in place of an answer (nightshift item 522): the
            // refusal carries his words, and the turn reports the message
            // delivered under `reply_id`, the window's id for its queued row.
            "deny" if reply.as_deref().is_some_and(|t| !t.trim().is_empty()) => Answer::Reply {
                id: reply_id.filter(|i| !i.trim().is_empty()),
                text: reply.unwrap_or_default(),
            },
            "deny" => Answer::Deny {
                reason: reason
                    .filter(|r| !r.trim().is_empty())
                    .unwrap_or_else(|| "the user declined this call".into()),
            },
            // "Not now — carry on" (item 743): set aside, asked again at
            // the end of the reply.
            "later" => Answer::Later,
            other => return Err(format!("unknown decision: {other}")),
        };
        // Nothing took it (item 522): the turn let go of the call between
        // the check above and here. Said, so the window can put the card
        // back or say the turn is over — never a card that silently left.
        if !state.ask.answer(&id, answer) {
            return Err("that prompt is no longer waiting: its turn has ended".into());
        }
        return Ok(());
    }
    // His message while a ChatGPT or Gemini question waits (item 1178): the
    // question is answered with it, as Claude's is (item 522) — the gate
    // hands the turn the marked answer (`question::reply_answers`), and the
    // turn reports the message delivered under `reply_id`.
    if let Some(text) = reply.as_deref().filter(|t| !t.trim().is_empty())
        && decision == "deny"
        && name == nightloom_service::question::QUESTION_TOOL
        && commands::codex::is_codex_call(&state, &id)
        && state
            .gate
            .pending
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains_key(&id)
    {
        let answers = nightloom_service::question::reply_answers(reply_id.as_deref(), text);
        state
            .gate
            .answers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id.clone(), serde_json::json!({ "answers": answers }));
        state.gate.resolve(&id, Decision::Allow);
        return Ok(());
    }
    // A reply to a prompt nothing is waiting on must not be dropped as a
    // refusal of some other engine's call: the window keeps the message.
    if reply.is_some() {
        return Err("that prompt is no longer waiting: its turn has ended".into());
    }
    let decision = match decision.as_str() {
        "allow" => Decision::Allow,
        "always" => {
            // Recorded on the policy, not the pending call: it has to outlive
            // this turn and every later re-connect.
            // A Codex turn's "always" (item 1120) is kept by its engine
            // (item 1305b; it was Codex's own `acceptForSession`), never a
            // rule for the provider engine's tool of the same name.
            if !commands::codex::is_codex_call(&state, &id) {
                state.approval.always_allow(&name);
            }
            Decision::AllowAlways
        }
        "deny" => Decision::Deny(
            reason
                .filter(|r| !r.trim().is_empty())
                .unwrap_or_else(|| "the user declined this call".into()),
        ),
        // "Not now — carry on" (item 743) on the built-in engine: a refusal
        // is a tool result and the turn goes on, so the same words do the
        // same job — the model does the rest and calls again, and that call
        // asks again.
        "later" => Decision::Deny(nightloom_service::agent::ask::LATER_REASON.to_string()),
        other => return Err(format!("unknown decision: {other}")),
    };
    // A question card's answers (item 1176), for the Codex or Gemini turn
    // that asked: taken with the allow.
    if decision == Decision::Allow
        && let Some(answer) = answer
    {
        state
            .gate
            .answers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id.clone(), answer);
    }
    state.gate.resolve(&id, decision);
    Ok(())
}

/// [`nightloom_service::home::tasks::wire_note`] after `note`, for a turn
/// in Home's project; `note` unchanged for any other.
#[allow(clippy::type_complexity)]
async fn home_wire_note(
    state: &State<'_, AppState>,
    turn_project: Option<&str>,
    note: Option<String>,
) -> (
    Option<String>,
    Option<(
        std::path::PathBuf,
        Vec<nightloom_service::home::tasks::Event>,
    )>,
) {
    let Some(project) = turn_project else {
        return (note, None);
    };
    let is_home = state
        .workspaces
        .lock()
        .await
        .registry
        .find_by_source(nightloom_service::home::SOURCE)
        .is_some_and(|p| p.id == project);
    let Some(config) = nightloom_service::project::config_dir().filter(|_| is_home) else {
        return (note, None);
    };
    let (home, taken) = nightloom_service::home::tasks::wire_note_kept(&config, chrono::Utc::now());
    let note = match (note, home) {
        (Some(a), Some(b)) => Some(format!("{a}\n\n{b}")),
        (a, b) => a.or(b),
    };
    let taken = (!taken.is_empty()).then_some((config, taken));
    (note, taken)
}
