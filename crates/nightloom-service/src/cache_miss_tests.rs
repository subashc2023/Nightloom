//! Item 727's tests: the prefix print holds across every legitimate
//! between-request change, the verdict, and tonight's two real misses
//! (2026-11-15) replayed through the detector from redacted copies of the
//! CLI's `api-request-shape` lines (every text line replaced by a
//! same-length string of its own hash: equal lines stay equal, lengths
//! hold, none of his notes is in the fixture).

use super::*;
use crate::prompt::{EngineLayers, ProjectContext, PromptConfig, agent_prompt_with};
use crate::thread::ThreadContext;
use chrono::{TimeZone, Utc};
use nightloom_core::Usage;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nightloom-727-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A project: a workspace with its notes folder, two notes and a thread
/// whose `thread.md` has a Start here and open questions.
fn project(tag: &str) -> (PathBuf, PathBuf) {
    let ws = scratch(tag);
    let notes = ws.join(".agents");
    let thread = notes.join("threads").join("poc");
    std::fs::create_dir_all(&thread).unwrap();
    std::fs::write(notes.join("plan.md"), "# Plan\n\nThe plan.\n").unwrap();
    std::fs::write(notes.join("ideas.md"), "# Ideas\n\nSome ideas.\n").unwrap();
    std::fs::write(
        thread.join("thread.md"),
        "# Thread: Proof of concept\n\n## Start here\n\nRead the log first.\n\n## Open questions\n\n1. Q-29: is vignette 2 overdue?\n2. Q-30: how many paragraphs?\n\n## Queue\n\n- draft\n",
    )
    .unwrap();
    std::fs::write(
        thread.join("log.md"),
        "# Log: Proof of concept\n\n- began\n",
    )
    .unwrap();
    (ws, notes)
}

/// The spec a chat's connection builds: the same assembly
/// `connect_agent_body` runs (no user files: memory and the model's file
/// off, no vault), rendered onto `--append-system-prompt`.
fn spec_for(ws: &Path, notes: &Path, thread: Option<&str>) -> AgentSpec {
    let prompt = agent_prompt_with(
        &PromptConfig {
            identity: false,
            environment: false,
            project_instructions: true,
            user_memory: false,
            model: None,
            chat_instructions: false,
            practices: false,
            project: Some(ProjectContext {
                name: "Proof".into(),
                notes_dir: notes.to_path_buf(),
            }),
            knowledge: None,
            thread: thread.and_then(|s| ThreadContext::new(notes, s)),
            cwd: ws.to_path_buf(),
            custom: None,
            edits: BTreeMap::new(),
        },
        None,
        EngineLayers {
            engine_note: true,
            pacing: true,
            subagents: true,
            reusable: false,
            subagent_model: Default::default(),
            subagent_rules: None,
            limits: None,
            cli_agents_md: false,
            incognito: false,
            connectors: false,
        },
    );
    let mut s = AgentSpec::new(ws.to_path_buf());
    s.model = Some("opus".into());
    s.resume = Some("sess-1".into());
    s.append_system_prompt = prompt.render_flat();
    s.mcp_config =
        Some(r#"{"mcpServers":{"nightloom":{"command":"nl","args":["mcp-serve"]}}}"#.into());
    s
}

/// The print's cache-relevant half.
fn cache_print(spec: &AgentSpec) -> BTreeMap<String, String> {
    print_of(&parts_of(spec))
        .into_iter()
        .filter(|(k, _)| CACHE_PARTS.contains(&k.as_str()))
        .collect()
}

fn assert_holds(before: &AgentSpec, after: &AgentSpec, what: &str) {
    let (a, b) = (cache_print(before), cache_print(after));
    let names = changed(&a, &b, None);
    if !names.is_empty() {
        let (pa, pb) = (parts_of(before), parts_of(after));
        let n = &names[0];
        let (w, now) = line_diff(&pa[n], &pb[n]);
        panic!("{what}: the prefix print changed in {names:?}\n was: {w:#?}\n now: {now:#?}");
    }
}

#[test]
fn fnv_is_the_published_function() {
    assert_eq!(fnv64(""), "cbf29ce484222325");
    assert_eq!(fnv64("a"), "af63dc4c8601ec8c");
}

#[test]
fn the_print_leaves_out_the_prompt_and_the_session_plumbing() {
    let (ws, notes) = project("plumbing");
    let s = spec_for(&ws, &notes, Some("poc"));
    let mut other = s.clone();
    other.resume = Some("sess-2".into());
    other.fork_session = true;
    other.no_session_persistence = true;
    other.max_turns = Some(1);
    assert_eq!(print_of(&parts_of(&s)), print_of(&parts_of(&other)));
    let parts = parts_of(&s);
    for name in [
        "append",
        "model",
        "mcp",
        "mcp_servers",
        "tools",
        "argv",
        "settings",
    ] {
        assert!(
            parts.contains_key(name),
            "{name} missing from {:?}",
            parts.keys()
        );
    }
    assert_eq!(parts["mcp_servers"], "nightloom");
    assert!(!parts["argv"].contains("sess-1"));
}

#[test]
fn the_print_holds_when_nothing_changed_and_time_passes() {
    let (ws, notes) = project("time");
    let a = spec_for(&ws, &notes, Some("poc"));
    // Past a second: anything stamped with the clock would move.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let b = spec_for(&ws, &notes, Some("poc"));
    assert_holds(&a, &b, "time passing");
}

// The six cases a note's write moves (size, mtime order, a new note, the
// thread's open questions, a second chat's writes) were `#[ignore = "fixed
// by 725"]` here: built straight from `agent_prompt_with`, with no hold,
// they can never pass, since 725's fix is the connect's hold. They run
// through the hold in the desktop crate, `prompt_hold_727_tests.rs`, with
// a cold-connect control showing the print does move without it.

#[test]
fn the_print_holds_for_a_ping_an_aside_and_a_rewind() {
    let (ws, notes) = project("forks");
    let s = spec_for(&ws, &notes, Some("poc"));
    assert_holds(&s, &s.keep_warm_ping().unwrap(), "a keep-warm ping");
    assert_holds(&s, &s.aside().unwrap(), "an aside");
    assert_holds(
        &s,
        &s.aside_with(None, None).unwrap(),
        "an aside on the chat's model",
    );
    // A rewind resumes a fork of the session: only the id moves.
    let mut rewound = s.clone();
    rewound.resume = Some("sess-fork".into());
    assert_holds(&s, &rewound, "a rewind");
    // A turn after a keep-warm ping: nothing was rebuilt in between.
    let again = spec_for(&ws, &notes, Some("poc"));
    assert_holds(&s, &again, "the turn after a ping");
    // What does differ for a fork is outside the cached parts, by design:
    // the aside's `dontAsk` (measured to read the cache, item 081 M3).
    let (p, f) = (
        print_of(&parts_of(&s)),
        print_of(&parts_of(&s.aside().unwrap())),
    );
    assert!(
        changed(&p, &f, None)
            .iter()
            .all(|n| !CACHE_PARTS.contains(&n.as_str()))
    );
}

#[test]
fn an_aside_on_another_model_changes_the_print() {
    let (ws, notes) = project("model");
    let s = spec_for(&ws, &notes, None);
    let other = s.aside_with(Some("sonnet"), None).unwrap();
    assert_eq!(
        changed(&cache_print(&s), &cache_print(&other), None),
        vec!["model".to_string()]
    );
}

#[test]
fn prints_are_recorded_beside_the_chat_with_their_texts() {
    let (ws, notes) = project("record");
    let dir = scratch("record-ask");
    let s = spec_for(&ws, &notes, None);
    record_print(&dir, Kind::Turn, 1_000, &parts_of(&s)).unwrap();
    record_print(
        &dir,
        Kind::Ping,
        2_000,
        &parts_of(&s.keep_warm_ping().unwrap()),
    )
    .unwrap();
    let lines = read_prints(&dir);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1].kind, Kind::Ping);
    let h = &lines[0].print["append"];
    assert_eq!(
        part_text(&dir, h).as_deref(),
        s.append_system_prompt.as_deref()
    );
}

// ---- the verdict ----

#[test]
fn the_verdict_follows_cachecheck_and_the_two_explanations() {
    let min = 60_000;
    assert_eq!(judge(80, 100, Some(min), true, None), Verdict::Hit);
    assert_eq!(judge(79, 100, Some(min), true, None), Verdict::Unexplained);
    assert_eq!(judge(0, 0, Some(min), true, None), Verdict::Unjudged);
    assert_eq!(judge(10, 100, None, true, None), Verdict::Unjudged);
    assert_eq!(judge(10, 100, Some(61 * min), true, None), Verdict::Expired);
    assert_eq!(
        judge(10, 100, Some(59 * min), true, None),
        Verdict::Unexplained
    );
    assert_eq!(judge(10, 100, Some(6 * min), false, None), Verdict::Expired);
    assert_eq!(
        judge(10, 100, Some(min), true, Some("a edit marker")),
        Verdict::Chosen("a edit marker".into())
    );
}

fn reply(s: &mut Session, read: u64, write: u64, input: u64, sent_ms: i64) {
    s.record_assistant_timed(
        "claude-opus-5-5",
        Vec::new(),
        Some("end_turn".into()),
        Usage {
            input_tokens: input,
            output_tokens: 10,
            cache_read_tokens: Some(read),
            cache_write_tokens: Some(write),
            ..Default::default()
        },
        None,
        Utc.timestamp_millis_opt(sent_ms).unwrap(),
        Some(CacheTtl::OneHour),
    );
}

#[test]
fn a_turn_is_read_off_the_log_against_the_reply_before_it() {
    let mut s = Session::new();
    s.record_user("one");
    reply(&mut s, 0, 70_000, 70_000, 1_000_000);
    let before = assistant_count(&s);
    s.record_user("two");
    reply(&mut s, 12_781, 61_000, 74_000, 1_900_000);
    reply(&mut s, 74_000, 500, 74_600, 1_950_000);
    let t = turn_read(&s, before).unwrap();
    assert_eq!(
        (t.read, t.context, t.at_ms, t.last_ms),
        (12_781, 70_000, Some(1_900_000), Some(1_000_000))
    );
    assert!(t.one_hour && !t.rewound && t.chosen.is_none());
    // The chat's first turn has nothing to read against.
    assert!(turn_read(&s, 0).is_none());
}

#[test]
fn a_compaction_between_replies_is_his_choice() {
    let mut s = Session::new();
    s.record_user("one");
    reply(&mut s, 0, 70_000, 70_000, 1_000_000);
    let before = assistant_count(&s);
    s.record_compaction("summary");
    s.record_user("two");
    reply(&mut s, 0, 5_000, 5_000, 1_900_000);
    let t = turn_read(&s, before);
    // A compaction supersedes what came before it, so either there is no
    // live reply to judge against, or the marker names the choice.
    assert!(t.as_ref().is_none_or(|t| t.chosen.is_some()), "{t:?}");
}

// ---- the shapes ----

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/cache-miss")
        .join(name)
}

fn ms(iso: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(iso)
        .unwrap()
        .timestamp_millis()
}

#[test]
fn shapes_are_read_and_diffed_by_block() {
    let shapes = read_shapes(&fixture("turn-53146e33.jsonl"));
    assert_eq!(shapes.len(), 3);
    // 4fe1 -> c4b8: deferred tools added mid-turn (no miss); c4b8 -> 5c66:
    // system block 2 (the file list and open questions).
    let d = diff_shapes(&shapes[0].shape, &shapes[1].shape).unwrap();
    assert_eq!(d.changed, vec!["tools".to_string()]);
    let d = diff_shapes(&shapes[1].shape, &shapes[2].shape).unwrap();
    assert_eq!(d.part, "system block 2");
    assert_eq!(d.changed, vec!["system block 2".to_string()]);
    // Two lines came in (re-sized, re-ordered), two went; the open
    // question's lines likewise.
    assert!(!d.was.is_empty() && !d.now.is_empty(), "{d:?}");
    assert!(d.was.len() <= DIFF_LINES && d.now.len() <= DIFF_LINES);
    let bytes: usize = d.was.iter().chain(&d.now).map(String::len).sum();
    assert!(bytes <= DIFF_BYTES);
    assert!(diff_shapes(&shapes[2].shape, &shapes[2].shape).is_none());
}

/// Tonight's turn miss: chat 8e2f20a1, CLI session 53146e33, the 11:31:40 PM
/// turn read 12,781 of 73,956, 15 min after the reply before it.
#[test]
fn tonights_turn_miss_is_unexplained_in_system_block_2() {
    let req = Request {
        kind: Kind::Turn,
        chat: "8e2f20a1-a261-41f7-8d06-420b367f6255".into(),
        project: Some("513c3418-df79-48f9-976d-cdae760ee6cc".into()),
        at_ms: ms("2026-11-16T07:31:40.000Z"),
        read: 12_781,
        context: 73_956,
        last_ms: Some(ms("2026-11-16T07:16:00.000Z")),
        one_hour: true,
        cost_usd: Some(1.02),
        chosen: None,
        cli_file: Some(fixture("turn-53146e33.jsonl")),
        ask_dir: None,
    };
    let rec = examine(&req).expect("an unexplained miss");
    assert_eq!(rec.part, "system block 2");
    assert_eq!(rec.how, "the CLI's request shapes");
    assert_eq!(rec.kind, Kind::Turn);
    assert_eq!(rec.gap, "15 min");
    assert!(!rec.was.is_empty() && !rec.now.is_empty());
    // The same turn an hour and a half later is an expired cache, not a bug.
    let late = Request {
        last_ms: Some(req.at_ms - 90 * 60_000),
        ..req.clone()
    };
    assert!(examine(&late).is_none());
    // And a hit is nothing to log.
    let hit = Request {
        read: 73_000,
        ..req
    };
    assert!(examine(&hit).is_none());
}

/// The 1063 vet's miss (2026-12-02, 4:00:06 AM): the first turn after an
/// Undo read 0 and wrote 14,917, 111 s after the session's last request.
/// The two request shapes (redacted: system blocks hashed, tools by name)
/// differ only in the tools — `openalex`'s five came, because the Undo
/// turn took a process started ahead while the turn before started cold
/// and went out before the server connected. The previous turn's shape was
/// written 3.6 s after its own send, which left the old window with no
/// base and the miss logged as an estimate.
#[test]
fn the_undo_turns_miss_is_an_mcp_server_that_connected_late() {
    let req = Request {
        kind: Kind::Turn,
        chat: "f3e9b72a-1e0f-474c-8570-10ee6b51f72c".into(),
        project: None,
        at_ms: 1_796_212_806_531,
        read: 0,
        context: 12_402,
        last_ms: Some(1_796_212_806_531 - 111_051),
        one_hour: true,
        cost_usd: Some(0.06),
        chosen: None,
        cli_file: Some(fixture("undo-turn-32ff255a.jsonl")),
        ask_dir: None,
    };
    let rec = examine(&req).expect("an unexplained miss");
    assert_eq!(rec.part, "tools");
    assert_eq!(rec.changed, vec!["tools".to_string()]);
    assert!(rec.was.is_empty(), "{rec:?}");
    assert_eq!(rec.now.len(), 5);
    assert!(
        rec.how.starts_with("the CLI's request shapes; MCP server openalex connected for this request, not the one before"),
        "{}",
        rec.how
    );
    assert!(rec.how.ends_with("(the CLI's side)"), "{}", rec.how);
    // The other way round (a server there before, gone now) is named too.
    let shapes = read_shapes(&fixture("undo-turn-32ff255a.jsonl"));
    let mut d = diff_shapes(&shapes[1].shape, &shapes[0].shape).unwrap();
    d.how = String::new();
    assert_eq!(d.was.len(), 5);
    assert!(d.now.is_empty());
}

/// A system block that changed is never put down to an MCP server.
#[test]
fn a_system_change_names_no_mcp_server() {
    let shapes = read_shapes(&fixture("turn-53146e33.jsonl"));
    let d = diff_shapes(&shapes[1].shape, &shapes[2].shape).unwrap();
    assert_eq!(d.part, "system block 2");
    assert_eq!(super::mcp_words(&d), "");
    // Built-in tools that changed are not one either.
    let tools = Diff {
        part: "tools".into(),
        changed: vec!["tools".into()],
        how: String::new(),
        was: vec!["Read".into()],
        now: vec!["mcp__openalex__get_work".into()],
    };
    assert_eq!(super::mcp_words(&tools), "");
    let gone = Diff {
        was: vec!["mcp__a__x".into(), "mcp__a__y".into()],
        now: Vec::new(),
        ..tools
    };
    assert!(
        super::mcp_words(&gone)
            .starts_with("; MCP server a connected for the request before, not this one")
    );
}

/// Tonight's ping miss: chat e1f2156b, its keep-warm ping at 11:54:43 PM
/// read 12,779 of 316,953, 55 min after its last request (inside the
/// hour). A ping keeps no session file, so the shape is its parent's
/// (0cc14df3) and the part is located from where the read stopped.
#[test]
fn tonights_ping_miss_is_unexplained_in_system_block_2() {
    let req = Request {
        kind: Kind::Ping,
        chat: "e1f2156b-66d1-4890-89be-35d613b29812".into(),
        project: Some("513c3418-df79-48f9-976d-cdae760ee6cc".into()),
        at_ms: 1_794_815_683_267,
        read: 12_779,
        context: 316_953,
        last_ms: Some(ms("2026-11-16T06:59:40.000Z")),
        one_hour: true,
        cost_usd: Some(4.8407318),
        chosen: None,
        cli_file: Some(fixture("ping-parent-0cc14df3.jsonl")),
        ask_dir: None,
    };
    let rec = examine(&req).expect("an unexplained miss");
    assert_eq!(rec.part, "system block 2", "{rec:?}");
    assert!(rec.how.starts_with("where the read stopped"), "{}", rec.how);
    assert_eq!(rec.gap, "55 min");
    assert_eq!(rec.cli_session.as_deref(), Some("ping-parent-0cc14df3"));
}

/// Item 1319 (chat c50e2ccb, 10:45 AM 2026-12-16): a ping after the CLI
/// went 2.1.348 → 2.1.349 read 13,639 of 93,338 and was filed "tools". A
/// ping writes no shape, so the parent shape's version is compared with the
/// one its own print recorded.
#[test]
fn a_ping_after_a_cli_version_change_is_filed_as_cli_update() {
    let (ws, notes) = project("ping-cli-update");
    let dir = scratch("ping-cli-update-ask");
    let s = spec_for(&ws, &notes, Some("poc"));
    // The parent session's shapes carry the CLI version 2.1.325.
    let file = fixture("ping-parent-0cc14df3.jsonl");
    let at = 1_794_815_683_267;
    let ping = parts_of(&s.keep_warm_ping().unwrap());
    let req = |ask: PathBuf| Request {
        kind: Kind::Ping,
        chat: "c".into(),
        project: None,
        at_ms: at,
        read: 12_779,
        context: 316_953,
        last_ms: Some(ms("2026-11-16T06:59:40.000Z")),
        one_hour: true,
        cost_usd: None,
        chosen: None,
        cli_file: Some(file.clone()),
        ask_dir: Some(ask),
    };
    record_print_versioned(&dir, Kind::Turn, at - 3_300_000, &parts_of(&s), "2.1.325").unwrap();
    record_print_versioned(&dir, Kind::Ping, at, &ping, "2.1.349").unwrap();
    let rec = examine(&req(dir)).expect("a miss");
    assert_eq!(rec.part, CLI_UPDATE, "{rec:?}");
    assert!(rec.how.contains("2.1.325 → 2.1.349"), "{}", rec.how);
    // Same version on both: the estimate stands, not a CLI update.
    let same = scratch("ping-cli-same-ask");
    record_print_versioned(&same, Kind::Turn, at - 3_300_000, &parts_of(&s), "2.1.325").unwrap();
    record_print_versioned(&same, Kind::Ping, at, &ping, "2.1.325").unwrap();
    let rec = examine(&req(same)).expect("a miss");
    assert_ne!(rec.part, CLI_UPDATE, "{rec:?}");
}

#[test]
fn a_ping_names_nightlooms_own_part_when_its_print_changed() {
    let (ws, notes) = project("ping-print");
    let dir = scratch("ping-print-ask");
    let s = spec_for(&ws, &notes, Some("poc"));
    record_print(&dir, Kind::Turn, 1_000_000, &parts_of(&s)).unwrap();
    // The spec was rebuilt with a different prompt before the ping.
    let mut rebuilt = s.clone();
    rebuilt.append_system_prompt = Some(format!(
        "{}\nextra line",
        s.append_system_prompt.clone().unwrap()
    ));
    record_print(
        &dir,
        Kind::Ping,
        1_000_000 + 55 * 60_000,
        &parts_of(&rebuilt.keep_warm_ping().unwrap()),
    )
    .unwrap();
    let req = Request {
        kind: Kind::Ping,
        chat: "c".into(),
        project: None,
        at_ms: 1_000_000 + 55 * 60_000,
        read: 100,
        context: 10_000,
        last_ms: Some(1_000_000),
        one_hour: true,
        cost_usd: None,
        chosen: None,
        cli_file: None,
        ask_dir: Some(dir.clone()),
    };
    let rec = examine(&req).unwrap();
    assert_eq!(rec.part, "appended system prompt");
    assert_eq!(rec.how, "Nightloom's prefix print");
    assert_eq!(rec.now, vec!["extra line".to_string()]);
    // Unchanged prints and no shape: unknown, said so.
    let same = scratch("ping-same-ask");
    record_print(&same, Kind::Turn, 1_000_000, &parts_of(&s)).unwrap();
    record_print(
        &same,
        Kind::Ping,
        req.at_ms,
        &parts_of(&s.keep_warm_ping().unwrap()),
    )
    .unwrap();
    let rec = examine(&Request {
        ask_dir: Some(same),
        ..req
    })
    .unwrap();
    assert_eq!(rec.part, "unknown");
    assert!(rec.how.contains("unchanged"), "{}", rec.how);
}

#[test]
fn records_append_as_one_line_each() {
    let dir = scratch("log");
    let log = dir.join("logs").join(LOG_FILE);
    let req = Request {
        kind: Kind::Turn,
        chat: "8e2f20a1".into(),
        project: None,
        at_ms: ms("2026-11-16T07:31:40.000Z"),
        read: 12_781,
        context: 73_956,
        last_ms: Some(ms("2026-11-16T07:16:00.000Z")),
        one_hour: true,
        cost_usd: None,
        chosen: None,
        cli_file: Some(fixture("turn-53146e33.jsonl")),
        ask_dir: None,
    };
    let rec = examine(&req).unwrap();
    append(&log, &rec).unwrap();
    append(&log, &rec).unwrap();
    let text = std::fs::read_to_string(&log).unwrap();
    assert_eq!(text.lines().count(), 2);
    let back: Record = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(back, rec);
    assert!(text.lines().all(|l| l.len() < 4096));
}

#[test]
fn a_reordered_listing_shows_the_positions_that_moved() {
    let (w, n) = line_diff("a\nb\nc", "b\na\nc");
    assert_eq!(
        (w, n),
        (
            vec!["a".to_string(), "b".into()],
            vec!["b".to_string(), "a".into()]
        )
    );
    assert_eq!(
        line_diff("a\nb", "a\nb"),
        (Vec::<String>::new(), Vec::<String>::new())
    );
}

#[test]
fn the_project_is_read_off_the_chats_folder() {
    let p = Path::new("/h/.nightloom/projects/513c/sessions/ask/8e2f");
    assert_eq!(project_of(p).as_deref(), Some("513c"));
    assert_eq!(project_of(Path::new("/a/b")), None);
}

/// Item 750: a turn the CLI repaired is found in its file — the repair in
/// a blob after his newest prompt — and ends at his next prompt; the
/// CLI's own queued "Continue" (`isMeta`) and the tool results are not
/// prompts, and a user's text quoting the marker is not a repair.
#[test]
fn a_turn_the_cli_repaired_is_found_until_his_next_prompt() {
    let dir = scratch("750-repair");
    let file = dir.join("091d32b2.jsonl");
    repaired_session_fixture(&file);
    assert!(last_turn_repaired(&file));
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&file)
        .unwrap();
    writeln!(
        f,
        r#"{{"type":"user","uuid":"u4","message":{{"role":"user","content":"why did it say [Tool result missing due to internal error]?"}}}}"#
    )
    .unwrap();
    assert!(
        !last_turn_repaired(&file),
        "his next prompt starts a clean turn"
    );
    writeln!(
        f,
        r#"{{"type":"api-request-blob","hash":"h9","message":{{"role":"user","content":"why did it say [Tool result missing due to internal error]?"}}}}"#
    )
    .unwrap();
    assert!(
        !last_turn_repaired(&file),
        "quoting the marker is no repair"
    );
    assert!(!last_turn_repaired(&dir.join("missing.jsonl")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Item 750: the 2:10 PM miss of 2026-11-27 replayed — a ping 55 min after
/// the reply reading 26,919 of 119,118 — is put on the repaired message,
/// not on an estimate.
#[test]
fn a_fork_of_a_repaired_turn_is_logged_as_the_cli_rebuilding_it() {
    let dir = scratch("750-examine");
    let file = dir.join("091d32b2.jsonl");
    repaired_session_fixture(&file);
    let req = |kind, cli_file: Option<PathBuf>| Request {
        kind,
        chat: "8aa62fa4".into(),
        project: None,
        at_ms: 1_795_817_446_822,
        read: 26_919,
        context: 119_118,
        last_ms: Some(1_795_817_446_822 - 3_307_368),
        one_hour: true,
        cost_usd: Some(0.36),
        chosen: None,
        cli_file,
        ask_dir: None,
    };
    let rec = examine(&req(Kind::Ping, Some(file.clone()))).expect("an unexplained miss");
    assert_eq!(rec.part, "messages");
    assert!(rec.how.contains("item 750"), "{}", rec.how);
    let aside = examine(&req(Kind::Aside, Some(file.clone()))).unwrap();
    assert!(aside.how.contains("item 750"));
    // Without the repair the record is what it was: no shape, no print.
    let plain = dir.join("plain.jsonl");
    std::fs::write(&plain, "").unwrap();
    let rec = examine(&req(Kind::Ping, Some(plain))).unwrap();
    assert!(!rec.how.contains("item 750"), "{}", rec.how);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Item 1093: a ping goes out only on the chat's own prefix. The chat's
/// turn ran on its thread; after a relaunch the rail's spec was New chat's
/// (no thread) — its ping's `append` hash is not the turn's, and the gate
/// holds it. The chat's own spec's ping has the turn's `append` hash
/// exactly, and goes.
#[test]
fn a_ping_sends_the_append_its_chats_last_turn_sent_or_waits() {
    let (ws, notes) = project("1093");
    let dir = scratch("1093-ask");
    assert_eq!(
        gate_fork(
            &dir,
            &spec_for(&ws, &notes, Some("poc")).keep_warm_ping().unwrap()
        ),
        ForkGate::NoBaseline
    );
    let own = spec_for(&ws, &notes, Some("poc"));
    record_print(&dir, Kind::Turn, 1_000_000, &parts_of(&own)).unwrap();
    let turn_append = read_prints(&dir).last().unwrap().print["append"].clone();

    // The chat's own spec, as its agent holds it after the turn.
    let ping = own.keep_warm_ping().unwrap();
    assert_eq!(print_of(&parts_of(&ping))["append"], turn_append);
    assert_eq!(gate_fork(&dir, &ping), ForkGate::Same);

    // A relaunch: the rail connected New chat first; its spec, pointed at
    // this chat's session and model, lacks the thread block.
    let mut rail = spec_for(&ws, &notes, None);
    rail.resume = own.resume.clone();
    let rail_ping = rail.keep_warm_ping().unwrap();
    assert!(
        !rail
            .append_system_prompt
            .as_deref()
            .unwrap()
            .contains("<thread")
    );
    assert!(
        own.append_system_prompt
            .as_deref()
            .unwrap()
            .contains("<thread")
    );
    assert_ne!(print_of(&parts_of(&rail_ping))["append"], turn_append);
    assert_eq!(
        gate_fork(&dir, &rail_ping),
        ForkGate::Differs(vec!["append".into()])
    );

    // A ping's own print is never the baseline; an aside's is.
    record_print(&dir, Kind::Ping, 2_000_000, &parts_of(&rail_ping)).unwrap();
    assert_eq!(gate_fork(&dir, &ping), ForkGate::Same);
    record_print(
        &dir,
        Kind::Aside,
        3_000_000,
        &parts_of(&own.aside().unwrap()),
    )
    .unwrap();
    assert_eq!(gate_fork(&dir, &ping), ForkGate::Same);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&ws);
}

/// Item 1107: PoC 7 (2026-12-02) replied at 8:32 AM, the app relaunched at
/// 8:40 and 9:00 for installs, and its tab was not the shown one: the
/// launch's offer had only the rail's spec (another chat's prompt), 1093's
/// gate held it, and the chat was never pinged — cold at 9:32. Now the
/// reply leaves the chat's own prompt on disk, and a fresh registry (the
/// relaunch) re-arms the chat from the rail's spec with that prompt: its
/// ping sends the turn's prefix and is due 55 minutes after the reply.
#[test]
fn a_relaunch_keeps_a_background_chat_warm_on_its_own_prompt() {
    use crate::keep_warm::{self, Policy, Registry, Reply};
    let (ws, notes) = project("1107");
    let dir = scratch("1107-ask");
    let mut own = spec_for(&ws, &notes, Some("poc"));
    own.resume = Some("cli-1107".into());
    own.model = Some("claude-opus-5-5".into());
    record_print(&dir, Kind::Turn, 1_000_000, &parts_of(&own)).unwrap();
    let reply = Reply {
        sent_ms: 1_000_000,
        context: 60_000,
        one_hour: true,
    };
    // The turn ends: the run is armed and the prompt kept.
    Registry::default().replied("poc7", &dir, &own, Some(reply));
    assert!(dir.join(keep_warm::OWN_PROMPT_FILE).exists());

    // The relaunch: nothing held; the rail is New chat's.
    let mut rail = spec_for(&ws, &notes, None);
    rail.resume = own.resume.clone();
    rail.model = own.model.clone();
    assert!(matches!(
        gate_fork(&dir, &rail.keep_warm_ping().unwrap()),
        ForkGate::Differs(_)
    ));
    let spec = keep_warm::restored_ping_spec(rail.clone(), &dir).expect("re-armed");
    assert_eq!(
        gate_fork(&dir, &spec.keep_warm_ping().unwrap()),
        ForkGate::Same
    );
    assert_eq!(spec.append_system_prompt, own.append_system_prompt);
    let reg = Registry::default();
    assert!(reg.offer("poc7", &dir, &spec, reply));
    let p = Policy::default();
    let due = reply.sent_ms + p.every_ms;
    assert!(reg.due(&p, due - 1, |_| false).is_empty());
    let jobs = reg.due(&p, due, |_| false);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].chat, "poc7");

    // A chat that replied before the file existed: its fork-spec.json's
    // command line is its own prompt too.
    std::fs::remove_file(dir.join(keep_warm::OWN_PROMPT_FILE)).unwrap();
    let mut forked = own.clone();
    forked.fork_mode = true;
    crate::agent::fork::write_fork_spec(&dir, &forked.fork_spec().unwrap()).unwrap();
    let spec = keep_warm::restored_ping_spec(rail.clone(), &dir).expect("from fork-spec");
    assert_eq!(spec.append_system_prompt, own.append_system_prompt);

    // Neither on disk: held, with the reason.
    std::fs::remove_file(dir.join(crate::agent::fork::FORK_SPEC_FILE)).unwrap();
    let why = keep_warm::restored_ping_spec(rail, &dir).unwrap_err();
    assert!(why.contains("append"), "{why}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&ws);
}

/// Writes `api-request-shape` lines (`(ms, version, bash description,
/// system block 2)`) to a scratch CLI session file.
fn shape_file(tag: &str, lines: &[(i64, &str, &str, &str)]) -> PathBuf {
    let f = scratch(tag).join("cli.jsonl");
    let body: Vec<String> = lines
        .iter()
        .map(|(at, version, bash, block)| {
            serde_json::json!({
                "type": "api-request-shape",
                "timestamp": Utc.timestamp_millis_opt(*at).unwrap().to_rfc3339(),
                "shapeHash": format!("{at}"),
                "version": version,
                "shape": {
                    "system": [{"text": "a"}, {"text": "b"}, {"text": block}],
                    "tools": [{"name": "Bash", "description": bash}],
                },
            })
            .to_string()
        })
        .collect();
    std::fs::write(&f, body.join("\n")).unwrap();
    f
}

/// Items 1088/1089 (2026-12-02): the Dec 1 4:07 PM turn on chat 2d3881f4
/// went out on CLI 2.1.334, its turn before on 2.1.332 — Bash's description
/// changed with the update (and his folder grant added `<extra-folders>`).
/// Tools lead the prefix, so the read was 0 whatever the grant did; the
/// record files it as a CLI update, not as a Nightloom part.
#[test]
fn a_cli_update_between_turns_is_named() {
    let at = ms("2026-12-02T00:07:24.244Z");
    let file = shape_file(
        "cli-update",
        &[
            (at - 600_000, "2.1.332", "Run a command.", "prompt"),
            (
                at + 2_000,
                "2.1.334",
                "Run a command. find skips Containers.",
                "prompt\n<extra-folders>\n/x\n</extra-folders>",
            ),
        ],
    );
    let req = Request {
        kind: Kind::Turn,
        chat: "2d3881f4-6197-4e63-8982-23ab6f85c0ca".into(),
        project: None,
        at_ms: at,
        read: 0,
        context: 159_966,
        last_ms: Some(at - 600_000),
        one_hour: true,
        cost_usd: Some(2.21),
        chosen: None,
        cli_file: Some(file.clone()),
        ask_dir: None,
    };
    let rec = examine(&req).expect("an unexplained miss");
    assert_eq!(rec.part, CLI_UPDATE);
    assert!(
        rec.how
            .starts_with("the CLI updated 2.1.332 → 2.1.334 between these requests"),
        "{}",
        rec.how
    );
    assert!(rec.changed.contains(&"tools".to_string()), "{rec:?}");
    // The same two shapes on one version keep the part that changed.
    let same = shape_file(
        "cli-same",
        &[
            (at - 600_000, "2.1.334", "Run a command.", "prompt"),
            (at + 2_000, "2.1.334", "Run a command.", "prompt\nmore"),
        ],
    );
    let rec = examine(&Request {
        cli_file: Some(same),
        ..req.clone()
    })
    .expect("an unexplained miss");
    assert_eq!(rec.part, "system block 2");
    assert_eq!(cli_update_words("", "2.1.334"), None);
}

/// Item 1090 (2026-12-02): a ping whose read stopped right after the system
/// blocks is put down to the first message, which lists the CLI's deferred
/// tools — in all three logged cases a user MCP server (`openalex`) had
/// not connected when the request went out.
#[test]
fn a_read_that_stops_at_the_first_message_names_the_deferred_tool_list() {
    let at = ms("2026-11-27T22:10:46.822Z");
    let block = "p".repeat(40_000);
    let file = shape_file(
        "first-message",
        &[(at - 3_300_000, "2.1.332", "Run.", &block)],
    );
    // The whole prefix is ~40 KB: a read of ~12k tokens ends at its end.
    let req = Request {
        kind: Kind::Ping,
        chat: "8aa62fa4".into(),
        project: None,
        at_ms: at,
        read: 12_000,
        context: 119_118,
        last_ms: Some(at - 3_300_000),
        one_hour: true,
        cost_usd: Some(0.36),
        chosen: None,
        cli_file: Some(file),
        ask_dir: None,
    };
    let rec = examine(&req).expect("an unexplained miss");
    assert_eq!(rec.part, "messages");
    assert!(rec.how.ends_with("(item 1090)"), "{}", rec.how);
    assert!(rec.how.contains("deferred tools"), "{}", rec.how);
}

/// Item 1215: the 6:24 PM aside of 2026-12-06 — 29 h after the chat's reply
/// (expired) and sent with a changed tools part. The expiry alone logs
/// nothing; the tools change is a line. ~~The change was `--chrome` against
/// the turn's `--no-chrome`~~ 2026-12-08 (item 1226): a Browser flip is his
/// setting and stays quiet (next test), so the tools change here is an
/// allowed-tools rule.
#[test]
fn an_expired_aside_with_a_changed_tools_part_is_logged() {
    let (ws, notes) = project("1215");
    let dir = scratch("1215-ask");
    let turn = spec_for(&ws, &notes, None);
    let mut chrome = turn.aside().unwrap();
    chrome.allowed_tools.push("Bash(git:*)".into());
    let t0 = 1_796_505_580_625_i64;
    record_print(&dir, Kind::Turn, t0, &parts_of(&turn)).unwrap();
    let at = t0 + 29 * 3_600_000;
    let req = |print_spec: &AgentSpec| {
        record_print(&dir, Kind::Aside, at, &parts_of(print_spec)).unwrap();
        Request {
            kind: Kind::Aside,
            chat: "d2b1b57f".into(),
            project: None,
            at_ms: at,
            read: 14_651,
            context: 116_556,
            last_ms: Some(t0),
            one_hour: true,
            cost_usd: Some(1.4),
            chosen: None,
            cli_file: None,
            ask_dir: Some(dir.clone()),
        }
    };
    let rec = examine(&req(&chrome)).expect("an expired miss with a changed tools part");
    assert!(rec.expired);
    assert_eq!(rec.part, "tools");
    assert_eq!(rec.gap, "1740 min");
    assert!(rec.now.iter().any(|l| l.contains("Bash(git:*)")), "{rec:?}");
    // The same 29 h gap with the turn's own prefix: only an expiry, no line.
    std::fs::remove_file(dir.join(PRINTS_FILE)).unwrap();
    record_print(&dir, Kind::Turn, t0, &parts_of(&turn)).unwrap();
    assert!(examine(&req(&turn.aside().unwrap())).is_none());
    // And a changed notes list (`append`) after an expiry stays quiet.
    let mut notes_moved = turn.aside().unwrap();
    notes_moved.append_system_prompt = Some("another notes list".into());
    std::fs::remove_file(dir.join(PRINTS_FILE)).unwrap();
    record_print(&dir, Kind::Turn, t0, &parts_of(&turn)).unwrap();
    assert!(examine(&req(&notes_moved)).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Item 1226: the Browser switch belongs to the rail, so turning it on in
/// one chat sends every other chat's next request with `--chrome` — and
/// the CLI then re-writes system block 1. Chat d2b1b57f's turn of 11:00 PM
/// 2026-12-07 (57 h after its reply) was logged as "tools changed"
/// `--no-chrome` → `--chrome`, and the digest filed it as an unexplained
/// tools miss. His setting: quiet expired or warm, with the reason named;
/// any other tools change in the same spot is still a line.
#[test]
fn a_flipped_browser_switch_is_his_choice_not_an_unexplained_miss() {
    let (ws, notes) = project("1226");
    let dir = scratch("1226-ask");
    let turn = spec_for(&ws, &notes, None);
    let mut chrome = turn.aside().unwrap();
    chrome.browser = true;
    let t0 = 1_796_505_580_625_i64;
    let req = |print_spec: &AgentSpec, at: i64| {
        std::fs::remove_file(dir.join(PRINTS_FILE)).ok();
        record_print(&dir, Kind::Turn, t0, &parts_of(&turn)).unwrap();
        record_print(&dir, Kind::Aside, at, &parts_of(print_spec)).unwrap();
        Request {
            kind: Kind::Aside,
            chat: "d2b1b57f".into(),
            project: None,
            at_ms: at,
            read: 14_651,
            context: 91_253,
            last_ms: Some(t0),
            one_hour: true,
            cost_usd: Some(1.82),
            chosen: None,
            cli_file: None,
            ask_dir: Some(dir.clone()),
        }
    };
    let expired = t0 + 57 * 3_600_000;
    let warm = t0 + 10 * 60_000;
    // Expired: the 11:00 PM shape — no line.
    assert!(examine(&req(&chrome, expired)).is_none());
    // Warm: his choice, no line either.
    let r = req(&chrome, warm);
    assert!(browser_flipped(&dir, &r));
    assert_eq!(
        judge(
            r.read,
            r.context,
            Some(warm - t0),
            true,
            Some(BROWSER_CHOSEN)
        ),
        Verdict::Chosen(BROWSER_CHOSEN.into())
    );
    assert!(examine(&r).is_none());
    // The same flag as the turn is no flip.
    assert!(!browser_flipped(&dir, &req(&turn.aside().unwrap(), warm)));
    // Another tools change, warm, is still an unexplained line.
    let mut rule = turn.aside().unwrap();
    rule.allowed_tools.push("Bash(git:*)".into());
    let r = req(&rule, warm);
    assert!(!browser_flipped(&dir, &r));
    let rec = examine(&r).expect("an unexplained tools change");
    assert_eq!(rec.part, "tools");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&ws);
}

/// Item 1257: chat d2b1b57f's aside of 2:25 PM 2026-12-14 — 9,395 min after
/// its last request, sent with the roster a build had changed since
/// (`checkpoint` alone → the cross-engine helpers too). The roster is held
/// while warm (`fork::held_agents`) and taken at the cold moment by design,
/// so an expired roster change is quiet; on a warm chat it is still a line.
#[test]
fn an_expired_roster_change_is_the_cold_moment_not_a_miss() {
    let (ws, notes) = project("1257");
    let dir = scratch("1257-ask");
    let mut turn = spec_for(&ws, &notes, None);
    turn.fork_mode = true;
    turn.agents_held = Some(r#"{"checkpoint":{"description":"old","prompt":"old"}}"#.into());
    let new_build = {
        let mut s = turn.aside().unwrap();
        s.agents_held = None;
        s
    };
    let t0 = 1_796_729_000_000_i64;
    let req = |at: i64| {
        std::fs::remove_file(dir.join(PRINTS_FILE)).ok();
        record_print(&dir, Kind::Turn, t0, &parts_of(&turn)).unwrap();
        record_print(&dir, Kind::Aside, at, &parts_of(&new_build)).unwrap();
        Request {
            kind: Kind::Aside,
            chat: "d2b1b57f".into(),
            project: None,
            at_ms: at,
            read: 14_747,
            context: 132_936,
            last_ms: Some(t0),
            one_hour: true,
            cost_usd: Some(1.49),
            chosen: None,
            cli_file: None,
            ask_dir: Some(dir.clone()),
        }
    };
    let r = req(t0 + 9_395 * 60_000);
    assert_eq!(
        changed(
            &read_prints(&dir)[0].print,
            &read_prints(&dir)[1].print,
            Some(&CACHE_PARTS)
        ),
        vec!["agents".to_string()]
    );
    assert!(
        examine(&r).is_none(),
        "an expiry with a new roster is quiet"
    );
    // Warm (10 min), the same change is an unexplained miss, named.
    let rec = examine(&req(t0 + 10 * 60_000)).expect("a warm roster change is a line");
    assert_eq!(rec.part, "agents");
    assert!(!rec.expired);
    let _ = std::fs::remove_dir_all(&dir);
}
