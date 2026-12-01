//! Tests for the thread lift (items 1038, 1047).

use super::*;
use crate::tools::test_dir;
use crate::turn::tests::{all_text, chat_recording, chat_scripted, says};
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

/// A subject the rule accepts for row `id`: its digits spelled as letters.
fn words_for(id: &str) -> String {
    let id: String = id
        .chars()
        .map(|c| match c.to_digit(10) {
            Some(d) => char::from(b'a' + d as u8),
            None if c == '-' || c == '#' => ' ',
            None => c,
        })
        .collect();
    format!("the matter of {id}")
}

/// A ledger with every live row of `rows` settled under a subject accepted
/// on `day`.
fn settle_all(l: &mut ThreadLedger, rows: &[Row], day: &str) {
    for r in rows.iter().filter(|r| r.needs_subject()) {
        l.subjects.insert(
            r.id.clone(),
            Subject {
                text: words_for(&r.id),
                changed: day.into(),
            },
        );
    }
    mark_sent(l, rows);
}

fn index_of(ws: &Path) -> String {
    fs::read_to_string(ws.join(".agents/memory").join(THREADS_NOTE)).unwrap_or_default()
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
    // Status and tag are the row's own cells, verbatim.
    let c73 = rows.iter().find(|r| r.id == "C-73").unwrap();
    assert_eq!(c73.tag, "external (verified by agent)");
    assert_eq!(c73.status, "live");
    assert_eq!(tried[0].tag, "");
    assert_eq!(tried[0].status, "tried, rejected");
}

#[test]
fn the_ledger_sends_new_edited_unsubjected_and_newly_struck_rows_only() {
    let rows = rows_of(THREAD);
    // Nothing sent yet: every row is due.
    assert_eq!(due(&rows, None).len(), rows.len());
    // A hash alone is not enough: a live row with no subject stays due.
    let mut bare = ThreadLedger::default();
    mark_sent(&mut bare, &rows);
    let d = due(&rows, Some(&bare));
    assert!(
        !d.is_empty() && d.iter().all(|r| r.needs_subject()),
        "{:?}",
        ids(&d)
    );
    let mut l = ThreadLedger::default();
    settle_all(&mut l, &rows, "2026-11-30");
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
    assert!(d[0].struck && !d[0].needs_subject());
    mark_sent(&mut l, &d);
    assert!(
        due(&rows_of(&struck), Some(&l)).is_empty(),
        "a strike is recorded once"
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
    assert_eq!(th.all.len(), 26);
}

#[test]
fn the_headline_rule_takes_topics_and_refuses_findings_figures_quotes_and_hedges() {
    for ok in [
        "what the incident figures are",
        "whether the first vignette holds up",
        "the choice of episode length",
        "Stuart's reaction to the timeline",
        "the Opus incident and the wallet case",
    ] {
        assert_eq!(subject_problem(ok), None, "{ok}");
    }
    let refused = [
        ("", "empty"),
        (
            "one two three four five six seven eight nine ten eleven twelve thirteen",
            "13 words",
        ),
        ("the Opus 4.7 incident", "'4'"),
        ("how often it flagged, in %", "'%'"),
        ("the $1.2M settlement", "'$'"),
        ("the \"framing layers\" quote", "'\"'"),
        ("the “framing” quote", "'“'"),
        ("whether the statute was verified", "\"verified\""),
        ("the settlement amount, unverified", "\"unverified\""),
        ("all cases except the rental one", "\"except\""),
        ("what the PoC is about", "\"about\""),
        ("roughly how often models de-escalate", "\"roughly\""),
        ("only the single-turn result", "\"only\""),
        ("why the demo is not built", "\"not\""),
        ("a | pipe", "'|'"),
    ];
    for (s, why) in refused {
        let got = subject_problem(s).unwrap_or_else(|| panic!("{s:?} passed"));
        assert!(got.contains(why), "{s:?}: {got}");
    }
    // Twelve words is the limit, not past it.
    assert_eq!(
        subject_problem("one two three four five six seven eight nine ten eleven twelve"),
        None
    );
}

#[test]
fn subjects_are_read_one_line_per_asked_thread_and_id() {
    let reply = "Here they are:\np | C-70 | whether anything was decided after the call\n- p | D-7 | the choice of episode length.\n`p | C-73 | what the paper says`\np | C-999 | not asked\nq | C-70 | not due in q\nnot a subject line\nC-70 | no slug\n";
    let got = parse_subjects(reply, &[("p", "C-70"), ("p", "D-7"), ("p", "C-73")]);
    assert_eq!(got.len(), 3, "{got:?}");
    assert_eq!(
        got[&("p".into(), "C-70".into())],
        "whether anything was decided after the call"
    );
    assert_eq!(
        got[&("p".into(), "D-7".into())],
        "the choice of episode length"
    );
    assert_eq!(got[&("p".into(), "C-73".into())], "what the paper says");
}

#[test]
fn the_same_id_in_two_threads_keeps_two_subjects() {
    let reply = "a | C-78 | his proposal to show the technology by animation\nb | C-78 | design lessons from neuroscience\n";
    let got = parse_subjects(reply, &[("a", "C-78"), ("b", "C-78")]);
    assert_eq!(got.len(), 2);
    assert_eq!(
        got[&("a".into(), "C-78".into())],
        "his proposal to show the technology by animation"
    );
    assert_eq!(
        got[&("b".into(), "C-78".into())],
        "design lessons from neuroscience"
    );
}

#[test]
fn every_grep_hint_finds_its_row_in_the_thread_file() {
    let t = "# Thread: G\n\n## Start here\nAs of 2026-11-30 — g.\n\n## Claims\n| id | Claim | Tag | Status | Pointer |\n|---|---|---|---|---|\n| C-1 | First one. | user_stated | decided | ev 1 |\n| C-1 | A repeat of the id. | user_stated | decided | ev 2 |\n\n## Tried and failed / rejected\n| What | Who rejected | Reason | Pointer |\n|---|---|---|---|\n| Deferral to a human as \"the answer\" for steps 2-3 (it's too late) | he | no | ev 3 |\n| Hand-picked library | he | leaks | ev 4 |\n";
    let rows = rows_of(t);
    let mut checked = 0;
    for r in &rows {
        let Some(g) = row_grep("g", r) else { continue };
        // `grep -n 'a.*b' <file>` between the first pair of quotes.
        let pat = g.split('\'').nth(1).unwrap();
        assert!(!pat.contains('"') && !pat.contains('`'), "{pat}");
        let re = regex::Regex::new(pat).unwrap();
        let hits: Vec<&str> = t.lines().filter(|l| re.is_match(l)).collect();
        assert!(
            hits.iter().any(|l| *l == r.text),
            "{g} misses {}: {hits:?}",
            r.id
        );
        checked += 1;
    }
    assert_eq!(checked, 3, "two tried rows and the repeated id");
    let dup = rows.iter().find(|r| r.id == "C-1#2").unwrap();
    assert!(row_grep("g", dup).unwrap().contains("grep -n 'C-1' "));
    assert!(row_grep("g", rows.iter().find(|r| r.id == "C-1").unwrap()).is_none());
}

/// A thread of `n` claims C-1..C-n (C-2 rejected) and two tried rows.
fn many(n: usize) -> String {
    let mut t = String::from(
        "# Thread: Many\n\n## Start here\nAs of 2026-11-30 — many claims.\n\n## Claims\n| id | Claim | Tag | Status | Pointer |\n|---|---|---|---|---|\n",
    );
    for i in 1..=n {
        let status = if i == 2 { "rejected" } else { "live" };
        t.push_str(&format!(
            "| C-{i} | Claim {i}. | user_stated | {status} | ev {i} |\n"
        ));
    }
    t.push_str("\n## Tried and failed / rejected\n| What | Who rejected | Reason | Pointer |\n|---|---|---|---|\n| Simulation | he | slow | ev |\n| Harness | he | costly | ev |\n");
    t
}

#[test]
fn the_index_copies_status_and_tag_verbatim_and_names_the_grep() {
    let rows = rows_of(THREAD);
    let mut l = ThreadLedger::default();
    settle_all(&mut l, &rows, "2026-11-30");
    let ledger: BTreeMap<String, ThreadLedger> = [("proof-of-concept".into(), l)].into();
    let text = render_threads(
        &[Section {
            slug: "proof-of-concept",
            title: "Proof of Concept",
            rows: &rows,
        }],
        Some(&ledger),
    );
    assert!(
        text.contains("\n## proof-of-concept — Proof of Concept\n"),
        "{text}"
    );
    assert!(text.contains(
        "As of 2026-11-15, 9:00 PM — the PoC became three demo vignettes. (thread proof-of-concept status)"
    ));
    assert!(text.contains(&grep_line("proof-of-concept")));
    assert!(text.contains(
        "`grep -n '<id>' .agents/threads/proof-of-concept/thread.md .agents/threads/proof-of-concept/archive.md`"
    ));
    assert!(
        text.contains(
            "- the matter of C hd — live [external (verified by agent)] (thread proof-of-concept C-73)"
        ),
        "{text}"
    );
    assert!(
        text.contains("- the matter of D h — decided [user_stated] (thread proof-of-concept D-7)")
    );
    // An untagged tried row carries no brackets.
    let tried = rows.iter().find(|r| r.kind == RowKind::Tried).unwrap();
    assert!(text.contains(&format!(
        " — tried, rejected — find it: `grep -n 'Full.*simulation' .agents/threads/proof-of-concept/thread.md` (thread proof-of-concept {})",
        tried.id
    )));
    // Every headline is a subject the rule accepts.
    for l in text.lines().filter(|l| l.starts_with("- ")) {
        let subject = l[2..].split(" — ").next().unwrap();
        assert_eq!(subject_problem(subject), None, "{l}");
    }
    assert!(!text.contains("older row"), "under the cap: {text}");
}

#[test]
fn past_fifteen_tried_and_rejected_roll_off_first_then_the_oldest_and_struck_rows_never_show() {
    let t = many(20);
    let rows = rows_of(&t);
    let mut l = ThreadLedger::default();
    settle_all(&mut l, &rows, "2026-11-20");
    // C-1..C-5 newest, C-6..C-10 a day older, the rest oldest; tried rows newest of all.
    for i in 1..=10 {
        let day = if i <= 5 { "2026-11-29" } else { "2026-11-25" };
        l.subjects.get_mut(&format!("C-{i}")).unwrap().changed = day.into();
    }
    for r in rows.iter().filter(|r| r.kind == RowKind::Tried) {
        l.subjects.get_mut(&r.id).unwrap().changed = "2026-11-30".into();
    }
    let ledger: BTreeMap<String, ThreadLedger> = [("many".into(), l)].into();
    let text = render_threads(
        &[Section {
            slug: "many",
            title: "Many",
            rows: &rows,
        }],
        Some(&ledger),
    );
    let listed: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("- "))
        .map(|l| l.rsplit(' ').next().unwrap().trim_end_matches(')'))
        .collect();
    assert_eq!(listed.len(), HEADLINES_PER_THREAD, "{text}");
    // 22 candidates: the two tried rows and rejected C-2 go first, then
    // the four oldest of C-11..C-20 (all equal: the later rows in thread
    // order go), so C-1, C-3..C-15 and one more stay.
    for gone in ["C-2", "C-17", "C-18", "C-19", "C-20"] {
        assert!(
            !listed.contains(&gone),
            "{gone} should roll off: {listed:?}"
        );
    }
    assert!(
        !listed.iter().any(|i| i.starts_with("tried-")),
        "{listed:?}"
    );
    for kept in ["C-1", "C-5", "C-10", "C-11", "C-16"] {
        assert!(listed.contains(&kept), "{kept} should stay: {listed:?}");
    }
    // Listed in the thread's own order.
    let pos = |id: &str| listed.iter().position(|x| *x == id).unwrap();
    assert!(pos("C-1") < pos("C-3") && pos("C-3") < pos("C-16"));
    assert!(
        text.contains("(7 older rows not listed; the grep above finds them.)"),
        "{text}"
    );
    assert_eq!(counts(&text, "many"), (15, 7));

    // A struck row leaves at once, even with a subject still in the ledger.
    let struck = t.replace(
        "| C-1 | Claim 1. | user_stated | live |",
        "| ~~C-1~~ | ~~Claim 1.~~ | user_stated | struck |",
    );
    let rows = rows_of(&struck);
    let text = render_threads(
        &[Section {
            slug: "many",
            title: "Many",
            rows: &rows,
        }],
        Some(&ledger),
    );
    assert!(!text.contains("(thread many C-1)"), "{text}");
    assert!(
        text.contains("(thread many C-17)"),
        "the next one moves up: {text}"
    );
}

#[tokio::test]
async fn a_lift_lists_accepted_subjects_and_a_refused_subject_stays_due() {
    let (config, ws) = fixture("run", "proof-of-concept", THREAD);
    let rows = rows_of(THREAD);
    let tried = rows
        .iter()
        .find(|r| r.kind == RowKind::Tried)
        .unwrap()
        .id
        .clone();
    let reply = format!(
        "proof-of-concept | D-7 | the choice of episode length\nproof-of-concept | C-70 | whether anything was decided after the call\nproof-of-concept | C-72 | the Opus 4.7 call he agreed to\nproof-of-concept | C-73 | what the paper says\nproof-of-concept | {tried} | why a full simulation was dropped\n"
    );
    let (mut chat, seen) = chat_recording(vec![says(&reply)]);
    let cancel = CancellationToken::new();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
    let out = run(&mut chat, &config, Some(day), &cancel, &mut |_| {})
        .await
        .unwrap();
    assert!(!out.interrupted);
    let r = &out.projects[0];
    assert_eq!(r.refused, 1, "C-72's subject has a digit: {r:?}");
    // Status, four accepted subjects.
    assert_eq!(out.lifted, 5, "{r:?}");
    assert_eq!(r.threads[0].listed, 4);
    assert_eq!(r.threads[0].waiting, 1, "C-72 waits");
    assert!(
        out.line()
            .unwrap()
            .starts_with("listed 5 thread conclusions")
    );
    let note = index_of(&ws);
    assert!(note.contains(
        "- whether anything was decided after the call — live [user_stated] (thread proof-of-concept C-70)"
    ));
    assert!(note.contains("(thread proof-of-concept status)"));
    assert!(!note.contains("C-72"), "{note}");
    // Code listed the note in the index.
    let idx = fs::read_to_string(ws.join(".agents/memory/index.md")).unwrap();
    assert!(idx.contains("[[threads]]"));
    // The model saw the rows and the rules, and never the Queue or His view.
    let shown = all_text(&seen);
    assert!(shown.contains("id C-70: | C-70 |"));
    assert!(shown.contains("<id> | <subject>"));
    assert!(!shown.contains("a queue row"));
    assert!(!shown.contains("I want vignettes"));
    assert!(!shown.contains("id status:"), "the status line is code's");
    // No tools at all: nothing to write with, no proposal tool (blocker 2382).
    assert!(chat.tools.is_empty());
    // The ledger: C-72 has no subject and stays due; the rest are settled.
    let ledger = load_ledger(&config);
    let tl = &ledger.projects["VG"]["proof-of-concept"];
    assert_eq!(tl.subjects["C-70"].changed, "2026-11-30");
    assert!(!tl.subjects.contains_key("C-72"));
    assert!(!tl.rows.contains_key("C-72"));
    let again = plan(&config);
    assert_eq!(ids(&again[0].threads[0].rows), ["C-72"]);
    // Next run asks only C-72; an accepted answer settles it.
    let (mut chat, seen) = chat_recording(vec![says(
        "proof-of-concept | C-72 | the model's call he agreed to",
    )]);
    let next = run(&mut chat, &config, Some(day), &cancel, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(next.lifted, 1);
    let shown = all_text(&seen);
    assert!(shown.contains("id C-72:") && !shown.contains("id C-70:"));
    assert!(index_of(&ws).contains(
        "- the model's call he agreed to — decided [inferred] (thread proof-of-concept C-72)"
    ));
    // Nothing due: no turn (the scripted provider would panic on a call).
    let mut idle = chat_scripted(vec![]);
    let quiet = run(&mut idle, &config, Some(day), &cancel, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(quiet.lifted, 0);
    assert!(quiet.line().is_none());
    // Thread files were never written.
    let thread = fs::read_to_string(
        ws.join(".agents/threads/proof-of-concept")
            .join(THREAD_FILE),
    )
    .unwrap();
    assert_eq!(thread, THREAD);
}

#[tokio::test]
async fn a_struck_row_leaves_the_index_on_the_next_run_without_a_turn() {
    let (config, ws) = fixture("struck", "proof-of-concept", THREAD);
    let rows = rows_of(THREAD);
    let reply: String = rows
        .iter()
        .filter(|r| r.needs_subject())
        .map(|r| format!("proof-of-concept | {} | {}\n", r.id, words_for(&r.id)))
        .collect();
    let mut chat = chat_scripted(vec![says(&reply)]);
    let cancel = CancellationToken::new();
    run(&mut chat, &config, None, &cancel, &mut |_| {})
        .await
        .unwrap();
    assert!(index_of(&ws).contains("(thread proof-of-concept C-70)"));
    let file = ws
        .join(".agents/threads/proof-of-concept")
        .join(THREAD_FILE);
    let struck = THREAD.replace(
        "| C-70 | Nothing was decided after the call. | user_stated | live |",
        "| ~~C-70~~ | ~~Nothing was decided.~~ (struck 2026-11-20: changed) → C-78 | user_stated | struck |",
    );
    fs::write(&file, struck).unwrap();
    let mut idle = chat_scripted(vec![]);
    let out = run(&mut idle, &config, None, &cancel, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(out.usage, Usage::default(), "no turn for a strike");
    assert!(!index_of(&ws).contains("C-70"), "{}", index_of(&ws));
    let tl = &load_ledger(&config).projects["VG"]["proof-of-concept"];
    assert!(tl.rows["C-70"].starts_with("struck:"));
    assert!(!tl.subjects.contains_key("C-70"));
}

#[tokio::test]
async fn an_interrupted_lift_leaves_the_ledger_where_it_was() {
    let (config, ws) = fixture("interrupt", "proof-of-concept", THREAD);
    let mut chat = chat_scripted(vec![says(
        "proof-of-concept | D-7 | the choice of episode length",
    )]);
    let cancel = CancellationToken::new();
    cancel.cancel();
    let out = run(&mut chat, &config, None, &cancel, &mut |_| {})
        .await
        .unwrap();
    assert!(out.interrupted);
    assert_eq!(out.lifted, 0);
    assert!(load_ledger(&config).projects.is_empty());
    assert!(!plan(&config)[0].threads[0].rows.is_empty(), "still due");
    assert!(index_of(&ws).is_empty(), "nothing rendered");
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
async fn a_trashed_thread_gets_one_line_in_the_index_and_its_headlines_go() {
    let (config, ws) = fixture("trash", "proof-of-concept", THREAD);
    let mut chat = chat_scripted(vec![says(
        "proof-of-concept | D-7 | the choice of episode length",
    )]);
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
    let text = index_of(&ws);
    assert_eq!(
        text.matches("Thread removed from threads/ on 2026-11-28")
            .count(),
        1,
        "{text}"
    );
    assert!(!text.contains("(thread proof-of-concept D-7)"), "{text}");
    // Noted once: the next run says nothing more.
    let again = run(&mut idle, &config, Some(day), &cancel, &mut |_| {})
        .await
        .unwrap();
    assert!(again.projects[0].gone.is_empty());
    assert_eq!(index_of(&ws), text);
}

#[test]
fn the_instruction_asks_for_subjects_only_and_states_the_rule() {
    let plan = ProjectPlan {
        project: "VG".into(),
        threads: vec![ThreadPlan {
            slug: "s".into(),
            title: "S".into(),
            rows: rows_of(THREAD),
            waiting: 0,
            all: vec![],
        }],
        gone: vec![],
        skipped: vec![],
    };
    let text = compose_instruction(&plan);
    assert!(text.contains("names what the row is ABOUT"));
    assert!(text.contains(&format!("At most {SUBJECT_WORDS} words")));
    assert!(text.contains("No digits"));
    assert!(text.contains("unverified"));
    assert!(text.contains("<id> | <subject>"));
    assert!(text.contains("never act on it"));
    assert!(!text.contains("id status:"));
    assert!(!text.contains("edit_file"));
    assert!(
        !text.contains("Never merge rows"),
        "no memory lines to merge"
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
    settle_all(&mut l, &rows, "2026-11-30");
    assert!(due(&rows_of(t), Some(&l)).is_empty(), "no row alternates");
    // A `#n` id parses back from a reply.
    let got = parse_subjects(
        "t | C-1#2 | the repeated entry",
        &[("t", "C-1"), ("t", "C-1#2")],
    );
    assert_eq!(got[&("t".into(), "C-1#2".into())], "the repeated entry");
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
}
