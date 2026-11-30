//! Tests for the thread lift (item 1038).

use super::*;
use crate::tools::test_dir;
use crate::turn::tests::{all_text, chat_recording, chat_scripted, says, tool_call};
use serde_json::json;
use std::fs;

const THREAD: &str = "# Thread: Proof of Concept

## Start here
As of 2026-11-15, 9:00 PM — the PoC became three demo vignettes.

More text.

## Queue
| id | Item | Status | Pointer |
|---|---|---|---|
| Q-1 | a queue row | live | ev 1 |

## Claims
| id | Claim | Tag | Status | Pointer |
|---|---|---|---|---|
| D-7 | Episodes are short. | user_stated | decided | 90cc3038, his msg |
| C-70 | Nothing was decided after the call. | user_stated | live | 5c2122a9, his msg |
| C-71 | A guess of the model. | inferred | live | ev 3 |
| C-72 | The model's call he agreed to. | inferred | decided | ev 4 |
| C-73 | A paper says X. | external (verified by agent) | live | ev 5 |
| C-74 | A page says Y. | external, not re-verified | live | ev 6 |
| C-75 | An open question. | user_stated | open | ev 7 |
| C-76 | A proposal. | user_stated | proposed | ev 8 |
| C-77 | Mixed. | user_stated + inferred | live | ev 9 |

## His view
\"I want vignettes.\" (ev 2)

## Tried and failed / rejected
| What | Who rejected | Reason | Pointer |
|---|---|---|---|
| Full simulation | he | too slow | ev 10 |
";

/// A config dir with one registered project holding thread `slug`.
fn fixture(label: &str, slug: &str, thread: &str) -> (PathBuf, PathBuf) {
    let base = test_dir(&format!("lift-{label}"));
    let config = base.join("config");
    let workspace = base.join("vg");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&workspace).unwrap();
    let mut registry = Registry::load_in(&config);
    registry.add(&workspace, Some("VG".into())).unwrap();
    let workspace = registry.find_by_name("VG").unwrap().workspace_dir();
    let dir = workspace.join(".agents/threads").join(slug);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(THREAD_FILE), thread).unwrap();
    (config, workspace)
}

fn ids(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|r| r.id.as_str()).collect()
}

fn write_note(name: &str, content: &str) -> Vec<nightloom_core::StreamEvent> {
    tool_call("write_file", json!({ "path": name, "content": content }))
}

#[test]
fn selection_takes_settled_rows_by_status_and_tag_and_never_the_queue_or_his_view() {
    let rows = rows_of(THREAD);
    let got = ids(&rows);
    assert_eq!(got[0], "status");
    assert_eq!(
        rows[0].text,
        "As of 2026-11-15, 9:00 PM — the PoC became three demo vignettes."
    );
    // His words decided and live, a decided inference, a verified source.
    for id in ["D-7", "C-70", "C-72", "C-73"] {
        assert!(got.contains(&id), "{id} missing from {got:?}");
    }
    // A live guess, an unverified page, open and proposed rows, a mixed tag.
    for id in ["C-71", "C-74", "C-75", "C-76", "C-77", "Q-1"] {
        assert!(!got.contains(&id), "{id} should not be lifted: {got:?}");
    }
    let tried: Vec<&Row> = rows.iter().filter(|r| r.kind == RowKind::Tried).collect();
    assert_eq!(tried.len(), 1);
    assert!(tried[0].id.starts_with("tried-") && tried[0].id.len() == 14);
    assert!(!rows.iter().any(|r| r.text.contains("I want vignettes")));
}

#[test]
fn the_ledger_sends_new_edited_and_newly_struck_rows_only() {
    let rows = rows_of(THREAD);
    // Nothing sent yet: every row is due.
    assert_eq!(due(&rows, None).len(), rows.len());
    let mut l = ThreadLedger::default();
    mark_sent(&mut l, &rows);
    assert!(
        due(&rows, Some(&l)).is_empty(),
        "unchanged rows are not resent"
    );

    // An edited row is due again.
    let edited = THREAD.replace("Episodes are short.", "Episodes are short (8 steps).");
    let d = due(&rows_of(&edited), Some(&l));
    assert_eq!(ids(&d), ["D-7"]);

    // A lifted row struck in the thread is due once, as struck.
    let struck = THREAD.replace(
        "| C-70 | Nothing was decided after the call. | user_stated | live |",
        "| ~~C-70~~ | ~~Nothing was decided after the call.~~ (struck 2026-11-20: decided) → C-78 | user_stated | struck |",
    );
    let d = due(&rows_of(&struck), Some(&l));
    assert_eq!(ids(&d), ["C-70"]);
    assert!(d[0].struck);
    mark_sent(&mut l, &d);
    assert!(
        due(&rows_of(&struck), Some(&l)).is_empty(),
        "a strike is sent once"
    );

    // A struck row never lifted is nothing to the project.
    let never = THREAD.replace(
        "| C-71 | A guess of the model. | inferred | live |",
        "| ~~C-71~~ | ~~A guess.~~ | inferred | struck |",
    );
    let fresh = ThreadLedger::default();
    assert!(!ids(&due(&rows_of(&never), Some(&fresh))).contains(&"C-71"));
}

#[test]
fn a_run_sends_at_most_twenty_rows_a_thread_and_the_rest_wait() {
    let mut t = String::from(
        "# Thread: Big\n\n## Start here\nAs of now.\n\n## Claims\n| id | Claim | Tag | Status | Pointer |\n|---|---|---|---|---|\n",
    );
    for i in 1..=25 {
        t.push_str(&format!(
            "| C-{i} | Claim {i}. | user_stated | live | ev {i} |\n"
        ));
    }
    let (config, _ws) = fixture("cap", "big", &t);
    let plans = plan(&config);
    let th = &plans[0].threads[0];
    assert_eq!(th.rows.len(), ROWS_PER_RUN);
    assert_eq!(
        th.waiting,
        26 - ROWS_PER_RUN,
        "25 claims and the status line"
    );
}

#[test]
fn the_pointer_check_resolves_thread_and_id_and_refuses_the_rest() {
    let (_config, ws) = fixture("check", "proof-of-concept", THREAD);
    let notes = ws.join(".agents");
    assert!(
        check_line(
            &notes,
            "- [stated] Short episodes. (thread proof-of-concept D-7; chat 90cc3038)"
        )
        .is_ok()
    );
    assert!(check_line(&notes, "- Status. (thread proof-of-concept status)").is_ok());
    let (_, why) = check_line(&notes, "- Made up. (thread proof-of-concept C-999)").unwrap_err();
    assert_eq!(why, ["C-999 is not in thread proof-of-concept"]);
    let (_, why) = check_line(&notes, "- Elsewhere. (thread nowhere C-1)").unwrap_err();
    assert_eq!(why, ["thread nowhere does not exist"]);
    let (_, why) = check_line(&notes, "- No pointer at all.").unwrap_err();
    assert_eq!(why, ["no thread pointer"]);
    // An id a trim moved to archive.md still resolves.
    fs::write(
        notes.join("threads/proof-of-concept").join(ARCHIVE_FILE),
        "## trim 2026-11-17\n| C-5 | old | user_stated | live | ev |\n",
    )
    .unwrap();
    assert!(check_line(&notes, "- Old. (thread proof-of-concept C-5)").is_ok());
    // C-70 must not match C-700.
    assert!(!has_id("| C-700 |", "C-70"));
}

#[tokio::test]
async fn a_lift_files_with_pointers_takes_out_a_bad_line_and_advances_the_ledger() {
    let (config, ws) = fixture("run", "proof-of-concept", THREAD);
    let good = "# Thread conclusions\n\n## proof-of-concept\n- As of 2026-11-15 the PoC is three demo vignettes. (thread proof-of-concept status)\n- [stated] Nothing was decided after the call. (thread proof-of-concept C-70; chat 5c2122a9)\n- [stated] Invented. (thread proof-of-concept C-999)\n- No pointer here.\n";
    let (mut chat, seen) =
        chat_recording(vec![write_note(THREADS_NOTE, good), says("lifted 2 lines")]);
    let cancel = CancellationToken::new();
    let out = run(&mut chat, &config, None, &cancel, &mut |_| {})
        .await
        .unwrap();
    assert!(!out.interrupted);
    assert_eq!(out.projects.len(), 1);
    let r = &out.projects[0];
    assert_eq!(r.refused, 2, "{r:?}");
    let note = fs::read_to_string(ws.join(".agents/memory").join(THREADS_NOTE)).unwrap();
    assert!(note.contains("(thread proof-of-concept C-70; chat 5c2122a9)"));
    assert!(note.contains("(thread proof-of-concept status)"));
    assert!(!note.contains("Invented"), "{note}");
    assert!(!note.contains("No pointer here"), "{note}");
    assert_eq!(r.threads[0].cited, 2);
    assert!(out.line().unwrap().starts_with("lifted "));
    // The model saw the rows and the rules, and never the Queue or His view.
    let shown = all_text(&seen);
    assert!(shown.contains("id C-70: | C-70 |"));
    assert!(!shown.contains("a queue row"));
    assert!(!shown.contains("I want vignettes"));
    // No proposal tool: AGENTS.md is out of reach (blocker 2382).
    assert!(
        !chat
            .tools
            .iter()
            .any(|t| t.def().name == "propose_instructions")
    );
    // The ledger advanced: the next run has nothing due and runs no turn
    // (the scripted provider would panic on an unscripted call).
    let ledger = load_ledger(&config);
    assert!(
        ledger.projects["VG"]["proof-of-concept"]
            .rows
            .contains_key("C-70")
    );
    // Rows whose pointer did not land stay due (D-7 was never written).
    assert!(
        !ledger.projects["VG"]["proof-of-concept"]
            .rows
            .contains_key("D-7")
    );
    assert_eq!(out.lifted, 2, "only landed rows count: status and C-70");
    let mut idle = chat_scripted(vec![says("nothing new")]);
    let again = run(&mut idle, &config, None, &cancel, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(again.lifted, 0);
    // Thread files were never written.
    let thread = fs::read_to_string(
        ws.join(".agents/threads/proof-of-concept")
            .join(THREAD_FILE),
    )
    .unwrap();
    assert_eq!(thread, THREAD);
}

#[tokio::test]
async fn a_struck_row_is_sent_marked_struck_on_the_next_run() {
    let (config, ws) = fixture("struck", "proof-of-concept", THREAD);
    let all: String = rows_of(THREAD)
        .iter()
        .filter(|r| !matches!(r.id.as_str(), "C-71" | "C-77"))
        .map(|r| format!("- Line. (thread proof-of-concept {})\n", r.id))
        .collect();
    let mut chat = chat_scripted(vec![
        write_note(THREADS_NOTE, &format!("# T\n\n## p\n{all}")),
        says("done"),
    ]);
    let cancel = CancellationToken::new();
    run(&mut chat, &config, None, &cancel, &mut |_| {})
        .await
        .unwrap();
    let file = ws
        .join(".agents/threads/proof-of-concept")
        .join(THREAD_FILE);
    let struck = THREAD.replace(
        "| C-70 | Nothing was decided after the call. | user_stated | live |",
        "| ~~C-70~~ | ~~Nothing was decided.~~ (struck 2026-11-20: changed) → C-78 | user_stated | struck |",
    );
    fs::write(&file, struck).unwrap();
    let (mut chat, seen) = chat_recording(vec![says("struck one")]);
    run(&mut chat, &config, None, &cancel, &mut |_| {})
        .await
        .unwrap();
    let shown = all_text(&seen);
    assert!(shown.contains("- [struck] id C-70:"), "{shown}");
    assert!(!shown.contains("id D-7:"), "unchanged rows are not resent");
}

#[tokio::test]
async fn an_interrupted_lift_leaves_the_ledger_where_it_was() {
    let (config, _ws) = fixture("interrupt", "proof-of-concept", THREAD);
    let mut chat = chat_scripted(vec![
        write_note(THREADS_NOTE, "# Thread conclusions\n"),
        says("never said"),
    ]);
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let out = run(&mut chat, &config, None, &cancel, &mut move |e| {
        if matches!(e, TurnEvent::ToolCall { .. }) {
            trigger.cancel();
        }
    })
    .await
    .unwrap();
    assert!(out.interrupted);
    assert_eq!(out.lifted, 0);
    assert!(load_ledger(&config).projects.is_empty());
    assert!(!plan(&config)[0].threads[0].rows.is_empty(), "still due");
}

#[tokio::test]
async fn nothing_due_means_no_turn_and_no_spend() {
    let (config, _ws) = fixture("empty", "t", "# Thread: T\n\n## Start here\n(empty)\n");
    let mut chat = chat_scripted(vec![]);
    let cancel = CancellationToken::new();
    let out = run(&mut chat, &config, None, &cancel, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(out.lifted, 0);
    assert_eq!(out.usage, Usage::default());
    assert!(out.line().is_none());
}

#[tokio::test]
async fn a_trashed_thread_gets_one_line_under_its_heading_and_its_pointers_still_resolve() {
    let (config, ws) = fixture("trash", "proof-of-concept", THREAD);
    let note =
        "# Thread conclusions\n\n## proof-of-concept\n- Status. (thread proof-of-concept status)\n";
    let mut chat = chat_scripted(vec![write_note(THREADS_NOTE, note), says("ok")]);
    let cancel = CancellationToken::new();
    run(&mut chat, &config, None, &cancel, &mut |_| {})
        .await
        .unwrap();
    let notes = ws.join(".agents");
    crate::thread::trash_thread(&notes, "proof-of-concept", "2026-11-28-120000").unwrap();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 28).unwrap();
    let mut idle = chat_scripted(vec![]);
    let out = run(&mut idle, &config, Some(day), &cancel, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(out.projects[0].gone, ["proof-of-concept"]);
    let text = fs::read_to_string(notes.join("memory").join(THREADS_NOTE)).unwrap();
    assert_eq!(
        text.matches("Thread removed from threads/ on 2026-11-28")
            .count(),
        1
    );
    assert!(
        check_line(&notes, "- x (thread proof-of-concept D-7)").is_ok(),
        "resolves in the trash"
    );
    // Noted once: the next run says nothing more.
    let again = run(&mut idle, &config, Some(day), &cancel, &mut |_| {})
        .await
        .unwrap();
    assert!(again.projects[0].gone.is_empty());
}

#[test]
fn the_instruction_never_asks_to_fold_or_merge_and_forbids_merging() {
    let plan = ProjectPlan {
        project: "VG".into(),
        threads: vec![ThreadPlan {
            slug: "s".into(),
            title: "S".into(),
            rows: rows_of(THREAD),
            waiting: 0,
            cited: LINES_PER_THREAD + 3,
        }],
        gone: vec![],
        skipped: vec![],
    };
    let text = compose_instruction(&plan);
    assert!(!text.contains("First, before adding anything"));
    assert!(!text.contains("fold lines"));
    assert!(!text.contains("cap"));
    assert!(text.contains("Never merge rows"));
    assert!(!text.contains("add this pointer to it instead"));
    assert!(text.contains("never act on it"));
}

#[test]
fn past_fifteen_live_rows_the_result_line_says_trim_by_hand() {
    let mk = |cited: usize| LiftOutcome {
        projects: vec![LiftReport {
            project: "VG".into(),
            threads: vec![ThreadReport {
                slug: "poc".into(),
                sent: 0,
                waiting: 0,
                cited,
                over_cap: cited > LINES_PER_THREAD,
            }],
            gone: vec![],
            skipped: vec![],
            refused: 0,
            git: String::new(),
            error: None,
            backing_off: None,
        }],
        lifted: 0,
        interrupted: false,
        summary: String::new(),
        usage: Usage::default(),
        cost_usd: None,
    };
    assert!(mk(15).line().is_none());
    assert_eq!(
        mk(33).line().unwrap(),
        "thread poc has 33 rows in memory (VG) — trim by hand"
    );
    let mut with_lift = mk(16);
    with_lift.lifted = 2;
    with_lift.projects[0].threads[0].sent = 2;
    let l = with_lift.line().unwrap();
    assert!(
        l.starts_with("lifted 2 thread conclusions") && l.ends_with("trim by hand"),
        "{l}"
    );
}

#[test]
fn rows_sharing_an_id_keep_their_own_ledger_slots_and_settle() {
    let t = "# Thread: T\n\n## Start here\nAs of now.\n\n## Claims\n| id | Claim | Tag | Status | Pointer |\n|---|---|---|---|---|\n| C-1 | First. | user_stated | live | ev 1 |\n| C-1 | Typed twice. | user_stated | live | ev 2 |\n\n## Tried and failed / rejected\n| What | Who rejected | Reason | Pointer |\n|---|---|---|---|\n| Simulation | he | slow | ev 3 |\n| Simulation | he | costly | ev 4 |\n";
    let rows = rows_of(t);
    let got = ids(&rows);
    assert!(got.contains(&"C-1") && got.contains(&"C-1#2"), "{got:?}");
    assert_eq!(got.iter().filter(|i| i.starts_with("tried-")).count(), 2);
    let mut l = ThreadLedger::default();
    mark_sent(&mut l, &rows);
    assert!(due(&rows_of(t), Some(&l)).is_empty(), "no row alternates");
}

#[test]
fn a_struck_pointer_inside_a_live_row_does_not_strike_the_row() {
    let t = THREAD.replace("| 5c2122a9, his msg |", "| ~~ev 1~~ 5c2122a9, his msg |");
    let rows = rows_of(&t);
    let c70 = rows.iter().find(|r| r.id == "C-70").unwrap();
    assert!(!c70.struck);
}

#[tokio::test]
async fn a_failing_turn_is_logged_does_not_stop_other_projects_and_backs_off() {
    let (config, _ws) = fixture("fail", "proof-of-concept", THREAD);
    // A second project with a thread.
    let ws2 = config.parent().unwrap().join("other");
    let d2 = ws2.join(".agents/threads/t2");
    fs::create_dir_all(&d2).unwrap();
    fs::write(d2.join(THREAD_FILE), THREAD).unwrap();
    let mut registry = Registry::load_in(&config);
    registry.add(&ws2, Some("Other".into())).unwrap();
    // A binary that does not exist: every turn errors.
    let pass = PassSpec::new("/nonexistent/claude-1038", vec![]);
    let cancel = CancellationToken::new();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 28).unwrap();
    let out = run_on_agent(&pass, &config, Some(day), &cancel, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(out.projects.len(), 2, "both projects were tried");
    assert!(out.projects.iter().all(|p| p.error.is_some()), "{out:?}");
    assert!(
        out.line()
            .unwrap()
            .starts_with("the thread lift failed for ")
    );
    let ledger = load_ledger(&config);
    assert_eq!(ledger.failing["VG"].count, 1);
    assert_eq!(ledger.failing["VG"].next, "2026-11-29");
    assert!(ledger.projects.is_empty(), "nothing consumed");
    // The same day: backing off, no turn.
    let again = run_on_agent(&pass, &config, Some(day), &cancel, &mut |_| {})
        .await
        .unwrap();
    assert!(
        again
            .projects
            .iter()
            .all(|p| p.backing_off.as_deref() == Some("2026-11-29"))
    );
    // Next day it fails again and waits two days, then four.
    let d1 = chrono::NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
    run_on_agent(&pass, &config, Some(d1), &cancel, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(load_ledger(&config).failing["VG"].next, "2026-12-01");
    assert_eq!(
        backoff(day, 3),
        chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()
    );
    assert_eq!(backoff(day, 9), day + chrono::Duration::days(16));
}

#[test]
fn one_pointer_format_only_and_a_tried_row_uses_it_too() {
    let (_config, ws) = fixture("format", "proof-of-concept", THREAD);
    let notes = ws.join(".agents");
    assert!(
        check_line(
            &notes,
            "- [user_stated] X. (thread proof-of-concept C-70; chat 5c2122a9)"
        )
        .is_ok()
    );
    assert!(
        check_line(
            &notes,
            "- [user_stated] X. (thread proof-of-concept D-7) (thread proof-of-concept C-70)"
        )
        .is_ok()
    );
    for bad in [
        "- X. thread proof-of-concept C-70",
        "- X. (thread proof-of-concept C-70, thread proof-of-concept D-7)",
        "- X. (thread proof-of-concept C-70; chat 5c21)",
    ] {
        let (_, why) = check_line(&notes, bad).unwrap_err();
        assert!(why[0].contains("not in the format"), "{bad}: {why:?}");
    }
}

#[test]
fn the_instruction_forbids_dropping_detail_and_names_the_tag_and_pointer_style() {
    let plan = ProjectPlan {
        project: "VG".into(),
        threads: vec![],
        gone: vec![],
        skipped: vec![],
    };
    let text = compose_instruction(&plan);
    assert!(text.contains("keeps EVERY detail of its row"));
    assert!(text.contains("Never summarise"));
    assert!(text.contains("[user_stated], [inferred] or [external]"));
    assert!(text.contains("in this one format for every kind of row"));
    assert!(!text.contains("short sentence"));
}

#[test]
fn a_new_threads_note_is_listed_in_the_index_once() {
    let dir = test_dir("lift-index");
    assert!(!ensure_threads_indexed(&dir), "no note, nothing to list");
    fs::write(dir.join(THREADS_NOTE), "# Thread conclusions\n").unwrap();
    fs::write(dir.join("index.md"), "---\nname: x\n---\n\n- [[a]] — a.").unwrap();
    assert!(ensure_threads_indexed(&dir));
    let idx = fs::read_to_string(dir.join("index.md")).unwrap();
    assert!(idx.contains("- [[a]] — a.\n- [[threads]] — "), "{idx}");
    assert!(!ensure_threads_indexed(&dir));
    assert_eq!(fs::read_to_string(dir.join("index.md")).unwrap(), idx);
    // The index line carries no pointer, so it never counts against a cap.
    assert_eq!(lines_citing(&dir, "threads"), 0);
}

#[tokio::test]
async fn a_refused_line_in_a_hunk_keeps_its_good_neighbours_and_a_row_that_did_not_land_stays_waiting()
 {
    let (config, ws) = fixture("hunk", "proof-of-concept", THREAD);
    let mem = ws.join(".agents/memory");
    fs::create_dir_all(&mem).unwrap();
    fs::write(mem.join("a.md"), "# A\n\n- Old line.\n").unwrap();
    // One edit adds a good line, a line with a made-up id and another good one.
    let edit = write_note(
        "a.md",
        "# A\n\n- Old line.\n- Good one. (thread proof-of-concept C-70; chat 5c2122a9)\n- Bad. (thread proof-of-concept C-999)\n- Good two. (thread proof-of-concept D-7)\n",
    );
    let (mut chat, _) = chat_recording(vec![edit, says("done")]);
    let cancel = CancellationToken::new();
    let out = run(&mut chat, &config, None, &cancel, &mut |_| {})
        .await
        .unwrap();
    let note = fs::read_to_string(mem.join("a.md")).unwrap();
    assert!(
        note.contains("Good one") && note.contains("Good two"),
        "{note}"
    );
    assert!(
        note.contains("Old line.") && !note.contains("Bad."),
        "{note}"
    );
    assert_eq!(out.projects[0].refused, 1);
    let ledger = load_ledger(&config);
    let rows = &ledger.projects["VG"]["proof-of-concept"].rows;
    assert!(rows.contains_key("C-70") && rows.contains_key("D-7"));
    assert!(
        !rows.contains_key("status"),
        "status never landed, stays due"
    );
    assert_eq!(out.lifted, 2);
    assert_eq!(out.projects[0].threads[0].sent, 2);
}

#[test]
fn a_split_row_counts_once_and_the_index_line_counts_for_nothing() {
    let dir = test_dir("lift-split");
    fs::write(
        dir.join("a.md"),
        "- one. (thread t C-79)\n- two. (thread t C-79)\n- three. (thread t C-79)\n- dup. (thread t C-94#2; chat 5c2122a9)\n- [[threads]] — index.\n~~- struck. (thread t C-5)~~\n",
    )
    .unwrap();
    assert_eq!(lines_citing(&dir, "t"), 2);
    // A duplicate id lands under its own `#n` id, apart from the first row.
    assert!(pointers_in_memory(&dir, "t", false).contains("C-94#2"));
    assert!(!pointers_in_memory(&dir, "t", false).contains("C-94"));
}

#[test]
fn a_duplicate_id_pointer_is_accepted_and_resolves_on_the_plain_id() {
    let (_config, ws) = fixture("dup", "proof-of-concept", THREAD);
    let notes = ws.join(".agents");
    assert!(
        check_line(
            &notes,
            "- X. (thread proof-of-concept C-70#2; chat 5c2122a9)"
        )
        .is_ok()
    );
    assert!(check_line(&notes, "- X. (thread proof-of-concept C-999#2)").is_err());
}

#[test]
fn the_instruction_says_untagged_rows_stay_untagged_and_index_is_not_the_models() {
    let plan = ProjectPlan {
        project: "VG".into(),
        threads: vec![],
        gone: vec![],
        skipped: vec![],
    };
    let text = compose_instruction(&plan);
    assert!(text.contains("stays untagged: never invent a tag"));
    assert!(text.contains("Never write or edit index.md"));
}

#[test]
fn the_dream_screen_still_reverts_a_whole_run_and_the_lift_screen_only_the_line() {
    let check = |line: &str| -> dream::LineVerdict {
        if line.contains("BAD") {
            Err((String::new(), vec!["bad".into()]))
        } else {
            Ok(())
        }
    };
    for per_line in [false, true] {
        let dir = test_dir(if per_line { "scr-pl" } else { "scr-run" });
        fs::write(dir.join("a.md"), "# A\n\n- old claim.\n").unwrap();
        let before = dream::snapshot_notes(&dir);
        fs::write(
            dir.join("a.md"),
            "# A\n\n- old claim.\n- good new.\n- BAD new.\n",
        )
        .unwrap();
        let refused = if per_line {
            dream::screen_notes_per_line(&dir, &before, &mut |l| check(l))
        } else {
            dream::screen_notes_with(&dir, &before, &mut |l| check(l))
        };
        assert_eq!(refused.len(), 1);
        let t = fs::read_to_string(dir.join("a.md")).unwrap();
        assert!(!t.contains("BAD"), "{t}");
        assert_eq!(t.contains("good new"), per_line, "per_line={per_line}: {t}");
        assert!(t.contains("old claim"));
    }
}

#[test]
fn two_lines_joined_by_a_lost_line_break_are_refused() {
    let (_config, ws) = fixture("glue", "proof-of-concept", THREAD);
    let notes = ws.join(".agents");
    let (_, why) = check_line(
        &notes,
        "- [external] A. (thread proof-of-concept C-70)- [stated] B. (thread proof-of-concept D-7)",
    )
    .unwrap_err();
    assert!(why[0].contains("joined"), "{why:?}");
}
