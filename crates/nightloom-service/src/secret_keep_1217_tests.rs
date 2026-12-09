//! Item 1217: a kept copy under ~/.config/ and an aside's secret card.

use super::*;
use crate::secret::{DECLINED, RequestSecret, stored_path};
use nightloom_core::tool::Tool as _;
use serde_json::json;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "nl-1217-{name}-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_kept_copy_goes_only_under_dot_config() {
    // An absolute path of this platform (`/Users/...` is not absolute on
    // Windows, which has no drive letter in it).
    let base = std::env::temp_dir();
    let home = base.join("someone");
    let home = home.as_path();
    let abs_x = format!("{}/.config/x", home.display());
    let other_x = format!("{}/.config/x", base.join("other").display());
    let ok = |raw: &str| requested_keep(&json!({ "keep_at": raw }), home);
    assert_eq!(
        ok("~/.config/openrouter/key").unwrap().unwrap(),
        home.join(".config/openrouter/key")
    );
    assert_eq!(ok(&abs_x).unwrap().unwrap(), home.join(".config/x"));
    for bad in [
        "~/.zshrc",
        "~/.config",
        "~/.config/",
        "~/.config/../.zshrc",
        "~/.config/a/../../x",
        ".config/x",
        "/etc/x",
        other_x.as_str(),
    ] {
        assert!(ok(bad).unwrap().is_err(), "{bad}");
    }
    assert!(requested_keep(&json!({}), home).is_none());
    assert!(requested_keep(&json!({ "keep_at": " " }), home).is_none());
}

#[test]
fn a_kept_copy_is_private_replaces_the_file_and_never_follows_a_link() {
    let home = temp("home");
    let store = Store::at(home.join("store"));
    store
        .put("c1", "OPENROUTER_KEY", "sk-or-fake-1217")
        .unwrap();
    let keep = home.join(".config/openrouter/key");
    // A file already there is replaced.
    std::fs::create_dir_all(keep.parent().unwrap()).unwrap();
    std::fs::write(&keep, "old").unwrap();
    let got = keep_copy(&store, "c1", "OPENROUTER_KEY", &keep, &home).unwrap();
    assert_eq!(got, keep);
    assert_eq!(std::fs::read_to_string(&keep).unwrap(), "sk-or-fake-1217");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&keep).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    assert!(kept_matches(&store.path("c1", "OPENROUTER_KEY"), &keep));
    // No temp file left beside it.
    let left: Vec<_> = std::fs::read_dir(keep.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left.len(), 1, "{left:?}");
    // Nothing stored: refused, nothing written.
    let other = home.join(".config/other/key");
    assert!(keep_copy(&store, "c1", "NOPE", &other, &home).is_err());
    assert!(!other.exists());
    // Outside ~/.config: refused.
    assert!(keep_copy(&store, "c1", "OPENROUTER_KEY", &home.join(".zshrc"), &home).is_err());
    assert!(!home.join(".zshrc").exists());
    #[cfg(unix)]
    {
        // A link at the file, or on the way, is never followed.
        let target = home.join("elsewhere");
        std::fs::write(&target, "mine").unwrap();
        let link = home.join(".config/linked");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(keep_copy(&store, "c1", "OPENROUTER_KEY", &link, &home).is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "mine");
        let dir = home.join("outdir");
        std::fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(&dir, home.join(".config/via")).unwrap();
        let through = home.join(".config/via/key");
        assert!(keep_copy(&store, "c1", "OPENROUTER_KEY", &through, &home).is_err());
        assert!(!dir.join("key").exists());
    }
}

#[test]
fn the_tool_says_whether_the_copy_was_kept_never_the_value() {
    let home = temp("lines");
    let keep = home.join(".config/openrouter/key");
    let kept = kept_line("OPENROUTER_KEY", &keep);
    let not = not_kept_line(&keep);
    for l in [&kept, &not] {
        assert!(l.contains(&keep.display().to_string()), "{l}");
        assert!(!l.contains("sk-or"), "{l}");
    }
    assert!(kept.contains("for good"));
    assert!(not.contains("not kept"));
    // kept_matches: different or missing files do not match.
    let a = home.join("a");
    std::fs::write(&a, "x1").unwrap();
    assert!(!kept_matches(&a, &keep));
    std::fs::create_dir_all(keep.parent().unwrap()).unwrap();
    std::fs::write(&keep, "x2").unwrap();
    assert!(!kept_matches(&a, &keep));
}

#[test]
fn an_aside_allow_notes_the_stored_path_where_the_chats_tool_reads_it() {
    let base = temp("aside");
    let store = Store::at(base.join("store"));
    let chat_dir = base.join("ask/chat1");
    let seat = crate::agent::AsideSeat::dir_for(&chat_dir, "u1");
    assert_eq!(chat_dir_of_seat(&seat).unwrap(), chat_dir);
    assert!(chat_dir_of_seat(&chat_dir).is_none());
    // Nothing stored (he declined, or the store failed): the refusal.
    let scrub = Scrub::default();
    assert_eq!(
        answer_aside(&store, "chat1", &chat_dir, "OPENROUTER_KEY", Some(&scrub)),
        Err(DECLINED.to_string())
    );
    assert!(scrub.is_empty());
    store
        .put("chat1", "OPENROUTER_KEY", "sk-or-fake-aside")
        .unwrap();
    answer_aside(&store, "chat1", &chat_dir, "OPENROUTER_KEY", Some(&scrub)).unwrap();
    assert_eq!(
        stored_path(&chat_dir, "OPENROUTER_KEY").unwrap(),
        store.path("chat1", "OPENROUTER_KEY")
    );
    assert_eq!(
        scrub.text("key is sk-or-fake-aside"),
        "key is [secret OPENROUTER_KEY]"
    );
}

/// The tool, after an aside's Allow and a kept copy: the stored reply with
/// the kept line, and no value anywhere in it.
#[tokio::test]
async fn the_tool_reply_after_a_kept_copy_names_both_files() {
    let home = temp("tool");
    let store = Store::at(home.join("store"));
    let chat_dir = home.join("ask/c9");
    store
        .put("c9", "OPENROUTER_KEY", "sk-or-fake-tool")
        .unwrap();
    answer_aside(&store, "c9", &chat_dir, "OPENROUTER_KEY", None).unwrap();
    let tool = RequestSecret::new(&chat_dir);
    let input =
        json!({ "name": "OPENROUTER_KEY", "keep_at": "~/.config/nl-1217-test-never-written/key" });
    let cancel = nightloom_core::tool::CancellationToken::new();
    let reply = tool.call(input, &cancel).await.unwrap();
    assert!(reply.starts_with("Stored:"), "{reply}");
    assert!(!reply.contains("sk-or"), "{reply}");
    // Real HOME: the file is not there, so the reply says it was not kept.
    assert!(reply.contains("It was not kept at"), "{reply}");
}
