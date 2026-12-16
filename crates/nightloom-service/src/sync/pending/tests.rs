use super::*;

const PARITY: &str = include_str!("../../../../../apps/desktop/src/lib/pendingParity.json");

fn no_parent(_: &str) -> Option<String> {
    None
}

fn change(path: &str) -> Change {
    Change {
        path: path.into(),
        added: Some(1),
        removed: Some(0),
        how: "edited".into(),
        global: None,
        memory: None,
    }
}

fn note(id: &str, project: &str, source: &str, at: i64) -> SharedNote {
    SharedNote {
        id: id.into(),
        project: project.into(),
        source: source.into(),
        source_name: format!("name of {source}"),
        aside: false,
        changes: vec![change(&format!("{id}.md"))],
        at,
        told: Vec::new(),
        dropped: BTreeMap::new(),
    }
}

/// The TypeScript's `pendingFor` + `noteText` and this port give the same
/// rows and the same note, byte for byte (`pendingParity.json`'s
/// `expected`, written by the TS; `pendingAway1315.test.ts` checks the TS
/// against it too).
#[test]
fn the_port_matches_the_window_s_rows_and_note() {
    let fx: serde_json::Value = serde_json::from_str(PARITY).unwrap();
    let store: Store = serde_json::from_value(fx["store"].clone()).unwrap();
    let now = fx["now"].as_i64().unwrap();
    let expected = fx["expected"].as_array().expect("the TS wrote `expected`");
    assert_eq!(expected.len(), fx["cases"].as_array().unwrap().len());
    let view = View {
        store: &store,
        events: &[],
    };
    for want in expected {
        let chat = want["chat"].as_str().unwrap();
        let project = want["project"].as_str();
        let heard = view.heard(chat, &no_parent);
        let got = view.pending(&heard, project, now);
        assert_eq!(
            got.text(),
            want["text"].as_str().unwrap(),
            "the note for chat {chat}"
        );
        let rows: Vec<Row> = serde_json::from_value(want["rows"].clone()).unwrap();
        assert_eq!(got.rows(chat), rows, "the rows for chat {chat}");
    }
}

#[test]
fn the_mirror_gets_only_marked_projects_and_mirrored_chats() {
    let mut a = note("a", "p1", "c1", 10);
    a.told = vec!["c1x".into(), "c2".into()];
    a.dropped.insert("c2".into(), vec!["a.md".into()]);
    a.dropped.insert("hidden".into(), vec!["a.md".into()]);
    let b = note("b", "unmarked", "u1", 10);
    let mut g = note("g:global", GLOBAL_PROJECT, "u1", 10);
    g.changes[0].global = Some(true);
    let store = Store {
        shared: vec![a, b, g],
        prefs: Prefs {
            off: vec!["c2".into(), "u1".into()],
            since: [("c2".to_string(), 5), ("u1".to_string(), 5)].into(),
        },
        own: [("c2".to_string(), vec![]), ("u1".to_string(), vec![])].into(),
    };
    let marked: BTreeSet<String> = ["p1".to_string()].into();
    let chats: BTreeSet<String> = ["c1".to_string(), "c2".to_string()].into();
    let cut = for_mirror(&store, &marked, &chats);
    let ids: Vec<&str> = cut.shared.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(
        ids,
        ["a", "g:global"],
        "an unmarked project's note stays on the Mac"
    );
    assert_eq!(cut.shared[0].told, ["c2"]);
    assert_eq!(cut.shared[0].dropped.keys().collect::<Vec<_>>(), ["c2"]);
    assert_eq!(cut.shared[0].source_name, "name of c1");
    assert_eq!(
        cut.shared[1].source_name, "",
        "a global note from an unmirrored chat does not name it"
    );
    assert_eq!(cut.prefs.off, ["c2"]);
    assert_eq!(cut.prefs.since.keys().collect::<Vec<_>>(), ["c2"]);
    assert_eq!(cut.own.keys().collect::<Vec<_>>(), ["c2"]);
    let raw = serde_json::to_string(&cut).unwrap();
    assert!(!raw.contains("unmarked") && !raw.contains("u1\""), "{raw}");
}

#[test]
fn mirrored_chats_reads_the_manifest_s_log_paths() {
    let got = mirrored_chats(
        [
            "projects/p1/sessions/aaa.jsonl",
            "unfiled/sessions/bbb.jsonl",
            "projects/p1/sessions/ask/aaa/asides.json",
            "claude/x/ccc.jsonl",
            "AGENTS.md",
        ]
        .into_iter(),
    );
    assert_eq!(got.into_iter().collect::<Vec<_>>(), ["aaa", "bbb"]);
}

fn store_for_events() -> Store {
    let mut n1 = note("n1", "p", "other", 100);
    n1.changes.push(change("second.md"));
    let n2 = note("n2", "p", "other", 200);
    let mut heard_before = note("n0", "p", "other", 50);
    heard_before.told = vec!["mac".into()];
    let own = OwnNote {
        id: "t:0".into(),
        question: "why".into(),
        changes: vec![change("own.md")],
        at: 150,
    };
    Store {
        shared: vec![heard_before, n1, n2, note("mine", "p", "mac", 120)],
        prefs: Prefs::default(),
        own: [("mac".to_string(), vec![own])].into(),
    }
}

fn paths(p: &Pending) -> Vec<String> {
    p.rows("x").into_iter().map(|r| r.path).collect()
}

#[test]
fn his_drop_on_away_leaves_that_file_out_and_no_other() {
    let store = store_for_events();
    let events = vec![
        Event::new(
            Kind::Drop {
                recipient: "mac".into(),
                change: "shared".into(),
                note: "n1".into(),
                path: "n1.md".into(),
            },
            300,
        ),
        Event::new(
            Kind::Drop {
                recipient: "mac".into(),
                change: "own".into(),
                note: "t:0".into(),
                path: "own.md".into(),
            },
            300,
        ),
    ];
    let view = View {
        store: &store,
        events: &events,
    };
    let p = view.pending(&view.heard("mac", &no_parent), Some("p"), 400);
    assert_eq!(paths(&p), ["second.md", "n2.md"]);
}

/// The copy a phone send makes hears exactly what its parent had not:
/// not n0 (the parent heard it on the Mac), not `mine` (the parent's own
/// change), not what the parent's × dropped; and once its message carried
/// the note, nothing again.
#[test]
fn a_copy_hears_what_its_parent_had_not_and_a_tell_ends_it() {
    let store = store_for_events();
    let mut events = vec![Event::new(
        Kind::Drop {
            recipient: "mac".into(),
            change: "shared".into(),
            note: "n2".into(),
            path: "n2.md".into(),
        },
        300,
    )];
    let copy = View {
        store: &store,
        events: &events,
    }
    .copy_event("mac", "away1", &no_parent, 310);
    events.push(copy);
    let view = View {
        store: &store,
        events: &events,
    };
    let heard = view.heard("away1", &no_parent);
    assert_eq!(heard.chain, ["away1", "mac"]);
    let p = view.pending(&heard, Some("p"), 400);
    assert_eq!(paths(&p), ["own.md", "n1.md", "second.md"]);
    let text = p.text();
    assert!(text.starts_with(NOTE_OPEN) && text.contains("`n1.md`") && !text.contains("n0.md"));
    events.push(p.told("away1", 320));
    let view = View {
        store: &store,
        events: &events,
    };
    let after = view.pending(&view.heard("away1", &no_parent), Some("p"), 400);
    assert!(after.is_empty(), "{after:?}");
    // The parent itself still has them: it never heard them.
    let parent = view.pending(&view.heard("mac", &no_parent), Some("p"), 400);
    assert_eq!(paths(&parent), ["own.md", "n1.md", "second.md"]);
}

#[test]
fn a_copy_from_before_the_events_falls_back_to_its_log_s_parent() {
    let store = store_for_events();
    let view = View {
        store: &store,
        events: &[],
    };
    let parent = |c: &str| (c == "old-copy").then(|| "mac".to_string());
    let p = view.pending(&view.heard("old-copy", &parent), Some("p"), 400);
    assert_eq!(paths(&p), ["own.md", "n1.md", "second.md", "n2.md"]);
}

#[test]
fn a_switched_off_parent_s_copy_hears_only_its_own_asides() {
    let mut store = store_for_events();
    store.prefs.off = vec!["mac".into()];
    let events = vec![
        View {
            store: &store,
            events: &[],
        }
        .copy_event("mac", "away1", &no_parent, 300),
    ];
    let view = View {
        store: &store,
        events: &events,
    };
    let p = view.pending(&view.heard("away1", &no_parent), Some("p"), 400);
    assert!(!p.sharing);
    assert_eq!(paths(&p), ["own.md"]);
}

#[test]
fn the_inbox_takes_each_event_once_and_lets_old_ones_go() {
    let dir = std::env::temp_dir().join(format!("pending-inbox-{}", uuid::Uuid::new_v4()));
    let now = 10 * KEEP_MS;
    let old = Event::new(
        Kind::Told {
            chat: "c".into(),
            shared: vec!["n".into()],
            own: vec![],
        },
        now - KEEP_MS - 1,
    );
    let fresh = Event::new(
        Kind::Told {
            chat: "c".into(),
            shared: vec!["m".into()],
            own: vec![],
        },
        now - 5,
    );
    let got = merge_inbox(&dir, &[old.clone(), fresh.clone()], now).unwrap();
    assert_eq!(got.new, 1);
    let again = merge_inbox(&dir, std::slice::from_ref(&fresh), now).unwrap();
    assert_eq!(again.new, 0);
    assert_eq!(read_inbox(&dir), [fresh]);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_server_log_appends_and_reads_back_the_week() {
    let dir = std::env::temp_dir().join(format!("pending-events-{}", uuid::Uuid::new_v4()));
    let e = Event::new(
        Kind::Copy {
            from: "a".into(),
            to: "b".into(),
            heard: vec!["n".into()],
            heard_own: vec![],
            dropped: BTreeMap::new(),
            off: false,
            since: None,
        },
        1_000,
    );
    append_event(&dir, &e).unwrap();
    append_event(&dir, &e).unwrap();
    assert_eq!(server_events(&dir, 2_000).len(), 2);
    assert!(server_events(&dir, 1_000 + KEEP_MS + 1).is_empty());
    let raw = fs::read_to_string(dir.join(EVENTS_FILE)).unwrap();
    assert!(raw.contains("\"kind\":\"copy\""), "{raw}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_note_goes_at_the_end_of_his_words() {
    assert_eq!(with_note("hi", ""), "hi");
    assert_eq!(with_note("  ", "N"), "N");
    assert_eq!(with_note("hi", "N"), "hi\n\nN");
}

#[test]
fn the_mirror_path_is_one_the_server_keeps() {
    assert!(super::super::Layout::allowed(MIRROR_FILE));
}
