//! Item 1315: the change strip on Away (`serve`, the Mac closed).
use super::tests::stand_in;
use super::*;
use crate::sync::pending::{self, NOTE_OPEN};
use std::time::{Duration, Instant};

/// His words in the spec (item 1315): the strip shows the Mac's pending
/// changes on Away; his × there leaves one out; a phone send carries the
/// note and the Mac never tells that chat again. Before 1315 the strip
/// answered NOT_AVAILABLE here and a phone send carried nothing.
#[tokio::test]
async fn serve_shows_drops_and_tells_the_macs_pending_changes() {
    let _one_at_a_time = super::tests::MARKED_AWAY.lock().await;
    crate::project::set_config_dir(
        std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
    );
    let home = crate::project::config_dir().unwrap();
    let root = std::env::temp_dir().join(format!("nightloom-serve-{}", uuid::Uuid::new_v4()));
    let unfiled = root.join("unfiled").join("sessions");
    let workspace = root.join("ws");
    std::fs::create_dir_all(&unfiled).unwrap();
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(root.join("mode"), "reply").unwrap();
    let pid = format!("p-{}", uuid::Uuid::new_v4().simple());
    let layout = crate::sync::Layout::new(&home);
    std::fs::create_dir_all(layout.root()).unwrap();
    // Other tests' forks share this home's event log; this one reads its own.
    let _ = std::fs::remove_file(layout.state().join(pending::EVENTS_FILE));
    std::fs::write(
        layout.root().join("projects.json"),
        serde_json::json!([{ "id": pid, "name": "Marked away" }]).to_string(),
    )
    .unwrap();
    let mut mac = Session::start(layout.sessions(&pid), ChatMode::Normal, ChatKind::Build).unwrap();
    mac.record_user("asked on the mac");
    let chat = mac.id.clone();
    drop(mac);
    let now = pending::now_ms();
    let store = serde_json::json!({
        "shared": [
            { "id": "seen", "project": pid, "source": "other", "sourceName": "Other",
              "changes": [{ "path": "seen.md", "added": 1, "removed": 0, "how": "edited" }],
              "at": now - 5000, "told": [chat], "dropped": {} },
            { "id": "n1", "project": pid, "source": "other", "sourceName": "Other",
              "changes": [
                { "path": "keep.md", "added": 2, "removed": 1, "how": "edited" },
                { "path": "drop.md", "added": 3, "removed": 0, "how": "edited" }
              ],
              "at": now - 4000, "told": [], "dropped": {} }
        ],
        "prefs": { "off": [], "since": {} },
        "own": { chat.clone(): [{ "id": "t:0", "question": "fix it", "changes":
            [{ "path": "aside.md", "added": null, "removed": null, "how": "shell" }], "at": now - 3000 }] }
    });
    std::fs::write(layout.root().join(pending::MIRROR_FILE), store.to_string()).unwrap();
    let cfg = ServeConfig {
        binary: stand_in(&root),
        model: None,
        hook_exe: None,
        assets: None,
        unfiled_dir: unfiled.clone(),
        home: home.clone(),
        unfiled_workspace: workspace.clone(),
        nightshift_root: None,
    };
    let host = ServeHost::new(cfg, Registry::load_from(root.join("projects.json")));
    let paths = |v: &serde_json::Value| -> Vec<String> {
        v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["path"].as_str().unwrap().to_string())
            .collect()
    };

    // The strip: the Mac's rows, the one it already heard left out.
    let got = host
        .pending_changes(&chat, serde_json::json!({ "project": pid }))
        .await
        .unwrap();
    assert_eq!(paths(&got), ["aside.md", "keep.md", "drop.md"]);
    assert_eq!(got["sharing"], true);
    let aside = host
        .pending_changes(
            &chat,
            serde_json::json!({ "project": pid, "aside": "next" }),
        )
        .await
        .unwrap();
    assert!(paths(&aside).is_empty(), "an aside on Away carries none");

    // His × on one row; another chat's recipient is refused.
    host.drop_change(
        &chat,
        serde_json::json!({ "recipient": chat, "kind": "shared", "note": "n1", "path": "drop.md" }),
    )
    .await
    .unwrap();
    assert!(
        host.drop_change(
            &chat,
            serde_json::json!({ "recipient": "someone-else", "kind": "shared", "note": "n1", "path": "keep.md" }),
        )
        .await
        .is_err()
    );
    let got = host
        .pending_changes(&chat, serde_json::json!({ "project": pid }))
        .await
        .unwrap();
    assert_eq!(paths(&got), ["aside.md", "keep.md"]);

    // A phone send: the message ends with the note (what was left), once.
    let send = |text: &'static str| {
        let host = &host;
        let chat = chat.clone();
        let pid = pid.clone();
        async move {
            host.send_with(
                Some(&chat),
                SendRequest {
                    text: text.into(),
                    project: Some(pid),
                    ..SendRequest::default()
                },
            )
            .await
            .unwrap();
            let start = Instant::now();
            while host.busy() {
                assert!(start.elapsed() < Duration::from_secs(10), "the turn ends");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            lock(&host.active_chat).clone().unwrap()
        }
    };
    let copy = send("first away").await;
    assert_ne!(copy, chat);
    let own = home.join("projects").join(&pid).join("sessions");
    let text = std::fs::read_to_string(store::find_by_prefix(&own, &copy).unwrap()).unwrap();
    assert_eq!(text.matches(NOTE_OPEN).count(), 1, "{text}");
    assert!(text.contains("keep.md") && text.contains("aside.md"));
    assert!(!text.contains("drop.md") && !text.contains("seen.md"));
    let got = host
        .pending_changes(&chat, serde_json::json!({ "project": pid }))
        .await
        .unwrap();
    assert!(paths(&got).is_empty(), "told: {got}");

    // The second send in the copy carries no note again.
    assert_eq!(send("second away").await, copy);
    let text = std::fs::read_to_string(store::find_by_prefix(&own, &copy).unwrap()).unwrap();
    assert_eq!(text.matches(NOTE_OPEN).count(), 1, "{text}");

    // What the Mac takes down: the drop, the copy, the tell.
    let events = pending::server_events(&layout.state(), pending::now_ms());
    let kinds: Vec<String> = events
        .iter()
        .map(|e| {
            serde_json::to_value(e).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(kinds, ["drop", "copy", "told"]);
    match &events[2].kind {
        pending::Kind::Told {
            chat: c,
            shared,
            own,
        } => {
            assert_eq!(c, &copy);
            assert_eq!(shared, &["n1".to_string()]);
            assert_eq!(own, &["t:0".to_string()]);
        }
        other => panic!("{other:?}"),
    }
    let _ = std::fs::remove_file(layout.state().join(pending::EVENTS_FILE));
    let _ = std::fs::remove_file(layout.root().join(pending::MIRROR_FILE));
    let _ = std::fs::remove_dir_all(&root);
}
