//! Item 1118: one test per case of the usage pass
//! (`notes/runner-design/1118-report-2026-12-03.md`).
use super::*;

struct Fx {
    root: PathBuf,
    places: Places,
    record: PathBuf,
}

impl Fx {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("nightloom-1118-{}", uuid::Uuid::new_v4()));
        let workspace = root.join("ws");
        let config = root.join("config");
        let vault = root.join("vault");
        for d in [
            workspace.join(".agents/memory"),
            config.join("models"),
            vault.clone(),
        ] {
            fs::create_dir_all(d).unwrap();
        }
        let places = Places {
            workspace,
            config: Some(config.clone()),
            vault: Some(vault),
            blobs: Some(config.join(BLOBS_DIR)),
        };
        let record = root.join("ask/chat-1").join(MANIFEST_FILE);
        Self {
            root,
            places,
            record,
        }
    }
    fn note(&self, rel: &str, text: &str) {
        let p = self.places.workspace.join(".agents").join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
        bump(&p);
    }
    fn seen(&self) {
        mark_seen(&self.record, &self.places);
    }
    fn note_now(&self) -> Option<String> {
        note_for(&self.record, &self.places, &BTreeSet::new())
    }
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A write in the same millisecond as the last one still reads as new.
fn bump(p: &Path) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(1);
    let later = SystemTime::now() + Duration::from_secs(N.fetch_add(1, Ordering::Relaxed));
    let f = fs::File::options().append(true).open(p).unwrap();
    f.set_modified(later).unwrap();
}

#[test]
fn a_new_chat_with_no_record_is_told_nothing() {
    let fx = Fx::new();
    fx.note("plan.md", "a\n");
    assert_eq!(fx.note_now(), None);
}

#[test]
fn nothing_changed_adds_nothing_and_the_chats_own_writes_are_not_told_back() {
    let fx = Fx::new();
    fx.note("plan.md", "a\n");
    fx.seen();
    assert_eq!(fx.note_now(), None);
    // The model's own write during its turn: the turn's end records it.
    fx.note("plan.md", "a\nwritten by the model\n");
    fx.seen();
    assert_eq!(fx.note_now(), None);
}

#[test]
fn his_edit_is_told_with_its_lines() {
    let fx = Fx::new();
    fx.note("plan.md", "# Plan\nship friday\nkeep\n");
    fx.seen();
    fx.note("plan.md", "# Plan\nship monday\nkeep\n");
    let n = fx.note_now().unwrap();
    assert!(n.starts_with(OPEN) && n.ends_with(CLOSE), "{n}");
    assert!(n.contains("`.agents/plan.md` (+1 −1)"), "{n}");
    assert!(
        n.contains("  - ship friday") && n.contains("  + ship monday"),
        "{n}"
    );
    assert!(!n.contains("keep"), "unchanged lines are not shown: {n}");
    // Told once: his next message after the turn's end is clean.
    fx.seen();
    assert_eq!(fx.note_now(), None);
}

#[test]
fn a_save_with_the_same_text_is_not_a_change() {
    let fx = Fx::new();
    fx.note("plan.md", "same\n");
    fx.seen();
    fx.note("plan.md", "");
    fs::write(fx.places.workspace.join(".agents/plan.md"), "same\n").unwrap();
    bump(&fx.places.workspace.join(".agents/plan.md"));
    assert_eq!(fx.note_now(), None);
}

#[test]
fn deletes_and_renames_are_named() {
    let fx = Fx::new();
    fx.note("old.md", "text of old\n");
    fx.note("gone.md", "bye\n");
    fx.seen();
    let ws = &fx.places.workspace;
    fs::rename(ws.join(".agents/old.md"), ws.join(".agents/memory/new.md")).unwrap();
    fs::remove_file(ws.join(".agents/gone.md")).unwrap();
    let n = fx.note_now().unwrap();
    assert!(n.contains("`.agents/gone.md` (deleted)"), "{n}");
    assert!(
        n.contains("`.agents/memory/new.md` (renamed from `.agents/old.md`, text unchanged)"),
        "{n}"
    );
    assert!(n.contains("2 files"), "{n}");
}

#[test]
fn a_big_paste_is_summarized() {
    let fx = Fx::new();
    fx.note("notes.md", "top\n");
    fx.seen();
    let pasted: String = (0..200).map(|i| format!("pasted line {i}\n")).collect();
    fx.note("notes.md", &format!("top\n{pasted}"));
    fx.note("fresh.md", &pasted);
    let n = fx.note_now().unwrap();
    assert!(n.contains("`.agents/notes.md` (+200 −0)"), "{n}");
    assert!(n.contains("`.agents/fresh.md` (new, 200 lines)"), "{n}");
    assert!(n.contains("… 194 more changed lines"), "{n}");
    let shown = n.lines().filter(|l| l.starts_with("  + ")).count();
    assert_eq!(shown, 2 * BIG_HEAD, "{n}");
    assert!(n.len() < 4_000, "short: {} chars", n.len());
}

#[test]
fn many_files_are_capped_by_name_and_lines() {
    let fx = Fx::new();
    fx.seen();
    for i in 0..45 {
        fx.note(&format!("n{i:02}.md"), "one\ntwo\nthree\nfour\nfive\n");
    }
    let n = fx.note_now().unwrap();
    assert!(n.contains("45 files"), "{n}");
    assert!(n.contains("- and 15 more"), "{n}");
    let shown = n.lines().filter(|l| l.starts_with("  ")).count();
    assert!(shown <= TOTAL_LINES + DETAILED_FILES, "{shown} lines shown");
    assert!(n.len() < 6_000, "short: {} chars", n.len());
}

#[test]
fn memory_instructions_and_the_vault_are_watched() {
    let fx = Fx::new();
    let cfg = fx.places.config.clone().unwrap();
    let vault = fx.places.vault.clone().unwrap();
    fs::write(cfg.join("AGENTS.md"), "be brief\n").unwrap();
    fs::write(fx.places.workspace.join("AGENTS.md"), "project rule\n").unwrap();
    fs::write(vault.join("idea.md"), "v1\n").unwrap();
    fx.note("memory/facts.md", "fact one\n");
    fx.seen();
    for (p, t) in [
        (cfg.join("AGENTS.md"), "be very brief\n"),
        (cfg.join("models/opus.md"), "model note\n"),
        (fx.places.workspace.join("AGENTS.md"), "project rule two\n"),
        (vault.join("idea.md"), "v2\n"),
    ] {
        fs::write(&p, t).unwrap();
        bump(&p);
    }
    fx.note("memory/facts.md", "fact one\nfact two\n");
    let n = fx.note_now().unwrap();
    let shown = shown_dir(&cfg);
    for label in [
        format!("`{shown}/AGENTS.md` (+1 −1)"),
        format!("`{shown}/models/opus.md` (new, 1 line)"),
        "`AGENTS.md` (+1 −1)".to_string(),
        "`@kb/idea.md` (+1 −1)".to_string(),
        "`.agents/memory/facts.md` (+1 −0)".to_string(),
    ] {
        assert!(n.contains(&label), "{label} missing: {n}");
    }
}

#[test]
fn hidden_and_non_text_files_are_handled() {
    let fx = Fx::new();
    fx.seen();
    fx.note(".cache/x.md", "hidden\n");
    let bin = fx.places.workspace.join(".agents/slides.pdf");
    fs::write(&bin, [0u8, 1, 2, 3]).unwrap();
    bump(&bin);
    let n = fx.note_now().unwrap();
    assert!(!n.contains(".cache"), "{n}");
    assert!(
        n.contains("`.agents/slides.pdf` (new; not a text note)"),
        "{n}"
    );
}

#[test]
fn a_record_of_another_folder_is_ignored() {
    let fx = Fx::new();
    fx.note("plan.md", "a\n");
    fx.seen();
    let mut other = fx.places.clone();
    other.workspace = fx.root.join("elsewhere");
    fs::create_dir_all(other.workspace.join(".agents")).unwrap();
    assert_eq!(note_for(&fx.record, &other, &BTreeSet::new()), None);
}

#[test]
fn an_asides_files_are_left_to_its_own_block() {
    let fx = Fx::new();
    fx.note("plan.md", "a\n");
    fx.note("todo.md", "a\n");
    fx.seen();
    fx.note("plan.md", "b\n");
    fx.note("todo.md", "b\n");
    let text = "hi\n\n<nightloom-aside-changes>\nNightloom note: …\n- aside \"q\": `.agents/plan.md` (+1 −1)\n</nightloom-aside-changes>";
    let skip = aside_paths(text);
    assert!(skip.contains(".agents/plan.md"), "{skip:?}");
    let n = note_for(&fx.record, &fx.places, &skip).unwrap();
    assert!(!n.contains("plan.md") && n.contains("todo.md"), "{n}");
}

#[test]
fn with_no_text_store_an_edit_is_named_without_lines() {
    let mut fx = Fx::new();
    fx.places.blobs = None;
    fx.note("plan.md", "a\n");
    fx.seen();
    fx.note("plan.md", "b\nc\n");
    let n = fx.note_now().unwrap();
    assert!(
        n.contains("`.agents/plan.md` (changed, now 2 lines; its earlier text was not kept)"),
        "{n}"
    );
}

#[test]
fn long_lines_are_cut() {
    let fx = Fx::new();
    fx.note("a.md", "x\n");
    fx.seen();
    fx.note("a.md", &format!("x\n{}\n", "y".repeat(500)));
    let n = fx.note_now().unwrap();
    let line = n.lines().find(|l| l.starts_with("  + ")).unwrap();
    assert!(
        line.chars().count() <= LINE_CHARS + 4 && line.ends_with('…'),
        "{line}"
    );
}

#[test]
fn the_line_diff_is_a_multiset() {
    let (r, a) = line_diff("a\nb\nb\nc\n", "b\na\nc\nd\n");
    assert_eq!(r, vec!["b".to_string()]);
    assert_eq!(a, vec!["d".to_string()]);
}
