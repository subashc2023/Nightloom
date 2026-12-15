//! Transcript-edit commands: rewind, edit, remove and restore messages and blocks, fork and continue (moved from main.rs, item 642).

#[allow(unused_imports)]
use crate::*;

/// Rewind the active session to the turn at log index `to`, returning the
/// transcript that results.
///
/// Returns the events rather than an acknowledgement so the UI re-syncs from
/// the log in the same call: a rewind changes what every projection reads,
/// and a UI that updated its own copy optimistically would be describing a
/// conversation the model is no longer having.
///
/// Safe against a turn in flight without a check of its own: `send` holds the
/// session lock for the whole turn, so this waits rather than cutting the log
/// out from under a reply being recorded. It would still be a surprising
/// thing to have queued, which is why the UI hides the control while busy.
///
/// On the Claude Code engine (since 2026-09-15) the CLI's session file is
/// copied truncated before the turn and the copy resumed — see
/// [`edit_on_cli`]; the log gets its `Rewind` marker either way.
///
/// `at`, when the window sends it, is when the message at `to` was sent: a
/// rewind is aimed at that message as a fork is (backlog 361's
/// `aim_user_message`; wave 8b review, 2026-10-13) — from a window whose
/// list was out of step with the log, the bare index named a message
/// exchanges earlier and would have hidden everything after it.
#[tauri::command]
pub(crate) async fn rewind(
    app: AppHandle,
    state: State<'_, AppState>,
    to: usize,
    at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Vec<SessionEvent>, String> {
    let (mut agent_guard, mut session_guard) = lock_agent_and_chat(&state).await;
    let session = session_guard
        .as_mut()
        .ok_or_else(|| "no active session".to_string())?;
    let to = match at {
        Some(at) => session.aim_user_message(to, at)?,
        None => to,
    };
    // A ChatGPT chat (item 1121): the log only. Its next turn forks the
    // Codex thread where the log then stands (`codex::thread_sync`).
    let codex = commands::codex::in_codex_chat(session);
    // Refused where Codex's history cannot be cut (1121 review, findings
    // 1-2): a message sent into a running reply, or a mark with no turn.
    if codex {
        nightloom_service::codex::thread_sync::refuse_cut(session, to)?;
    }
    // A Gemini chat (item 1125 wave 2): the log only too; its next turn
    // re-seeds a new Antigravity session where the log then stands.
    let gemini = commands::gemini::on_gemini(&state, session);
    let cli = match codex || gemini {
        true => None,
        false => agent_guard.as_mut().map(OnCli::of),
    };
    // Item 1264: a copy of Claude Code's history kept whole is said, never
    // silent — the model may still read the rewound reply.
    if let Some(notice) = chat_ops::rewind(session, cli, to)? {
        let _ = app.emit("turn-notice", notice);
    }
    Ok(session.events().to_vec())
}

/// Move the files a rewound turn wrote aside (nightshift item 259): into
/// `<config dir>/rewound/<local date-time>-<chat>/`, outside the project so
/// the next run cannot read them, never deleted. `workspace` is the folder
/// the chat's tools ran in, which relative paths are read against. The
/// disk work runs on a blocking thread.
#[tauri::command]
pub(crate) async fn set_aside_files(
    chat: Option<String>,
    workspace: Option<String>,
    paths: Vec<String>,
) -> Result<set_aside::SetAside, String> {
    let root = project::config_dir()
        .ok_or("no config folder to set the files aside in")?
        .join("rewound");
    let short: String = chat.unwrap_or_default().chars().take(8).collect();
    let mut stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
    if !short.is_empty() {
        stamp = format!("{stamp}-{short}");
    }
    let workspace = workspace
        .map(|w| PathBuf::from(w.trim()))
        .filter(|w| !w.as_os_str().is_empty());
    blocking(move || -> Result<_, String> {
        // Item 1153: the rewound folder is a trash that forgets after 30 days.
        set_aside::purge_old(
            &root,
            chrono::Local::now().date_naive(),
            set_aside::KEEP_DAYS,
        );
        Ok(set_aside::set_aside(
            &root,
            &stamp,
            workspace.as_deref(),
            &paths,
        ))
    })
    .await
}

/// Item 1153: put back the files a rewound turn edited when no snapshot
/// holds them, from the turn's own Edit calls (`set_aside::undo_edits`);
/// each file's text before the undo is kept in the rewound folder.
#[tauri::command]
pub(crate) async fn undo_tool_edits(
    chat: Option<String>,
    workspace: Option<String>,
    edits: Vec<set_aside::ToolEdit>,
) -> Result<set_aside::Undone, String> {
    let root = project::config_dir()
        .ok_or("no config folder to keep the files' text in")?
        .join("rewound");
    let short: String = chat.unwrap_or_default().chars().take(8).collect();
    let mut stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
    if !short.is_empty() {
        stamp = format!("{stamp}-{short}");
    }
    let stamp = fresh_stamp(&root, &stamp);
    let workspace = workspace
        .map(|w| PathBuf::from(w.trim()))
        .filter(|w| !w.as_os_str().is_empty());
    blocking(move || -> Result<_, String> {
        Ok(set_aside::undo_edits(
            &root,
            &stamp,
            workspace.as_deref(),
            &edits,
        ))
    })
    .await
}

/// Item 1153: the Undo of a rewind's files that no snapshot held
/// (`set_aside::put_back`).
#[tauri::command]
pub(crate) async fn put_back_files(
    items: Vec<set_aside::PutBack>,
) -> Result<set_aside::Undone, String> {
    blocking(move || -> Result<_, String> { Ok(set_aside::put_back(&items)) }).await
}

/// What Rewind's "restore files too" would put back (item 765): the files
/// the rewound turns changed, read off the chat's hidden snapshots
/// (`nightloom_service::turn_snapshot`), each marked when it changed again since. `to` is
/// the rewound message's log index; `workspace` the chat's folder.
#[tauri::command]
pub(crate) async fn rewind_files(
    workspace: String,
    chat: String,
    to: usize,
) -> Result<nightloom_service::turn_snapshot::Plan, String> {
    blocking(move || -> Result<_, String> {
        Ok(nightloom_service::turn_snapshot::plan(
            Path::new(workspace.trim()),
            &chat,
            to,
        ))
    })
    .await
}

/// Item 1102: each path with its symlinks resolved, so the rewind card can
/// tell that `/tmp/x/a.txt` and `/private/tmp/x/a.txt` (or a folder reached
/// through a symlinked project folder) are one file. A path that no longer
/// exists is resolved through its nearest existing parent, the rest
/// appended as written; a path nothing resolves is returned unchanged. The
/// answer is in the order asked.
#[tauri::command]
pub(crate) async fn canonical_paths(paths: Vec<String>) -> Result<Vec<String>, String> {
    blocking(move || -> Result<_, String> { Ok(paths.iter().map(|p| canonical_path(p)).collect()) })
        .await
}

/// [`canonical_paths`] for one path.
pub(crate) fn canonical_path(p: &str) -> String {
    let path = Path::new(p);
    let mut rest: Vec<&std::ffi::OsStr> = Vec::new();
    let mut at = Some(path);
    while let Some(cur) = at {
        if let Ok(real) = std::fs::canonicalize(cur) {
            let mut out = real;
            for part in rest.iter().rev() {
                out.push(part);
            }
            return out.to_string_lossy().into_owned();
        }
        match (cur.file_name(), cur.parent()) {
            (Some(name), parent) => {
                rest.push(name);
                at = parent;
            }
            _ => break,
        }
    }
    p.to_string()
}

// Unix symlinks only, so the whole module is Unix (item 1157: on Windows
// the `use` alone was an unused import under clippy -D warnings).
#[cfg(all(test, unix))]
mod canonical_tests {
    use super::canonical_path;

    #[test]
    fn a_symlinked_folder_resolves_to_its_target_even_for_a_file_that_is_gone() {
        let dir = std::env::temp_dir().join(format!("nl-1102-{}", std::process::id()));
        let real = dir.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let want = std::fs::canonicalize(&real).unwrap();
        let got = canonical_path(link.join("a.txt").to_str().unwrap());
        assert_eq!(got, want.join("a.txt").to_string_lossy());
        std::fs::write(real.join("b.txt"), "x").unwrap();
        assert_eq!(
            canonical_path(link.join("b.txt").to_str().unwrap()),
            want.join("b.txt").to_string_lossy()
        );
        assert_eq!(canonical_path("relative-nothing"), "relative-nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// What a restore did (item 765).
#[derive(Serialize)]
pub(crate) struct Restored {
    /// Written back as they were (relative to the repository's top).
    restored: Vec<String>,
    /// Files the turns made, moved aside rather than deleted (item 259's
    /// folder), and the files that could not be touched, with why.
    aside: set_aside::SetAside,
    skipped: Vec<set_aside::Skipped>,
    /// The folder after the restore, for its undo's guard.
    after: Option<String>,
    /// The folder just before the restore (item 1087): what its undo
    /// writes back, so nothing typed between the plan and the restore is
    /// lost to an undo.
    before: Option<String>,
    /// Copies kept of files changed since the turn that he chose to
    /// overwrite (item 1087), under the rewound folder's `overwritten/`.
    kept: Vec<set_aside::Moved>,
}

/// Put the rewound turns' files back (item 765): each of `paths` as it is
/// in commit `from`; each of `added` (made by the turns, absent in `from`)
/// moved aside, never deleted. A path that changed since commit `guard`
/// — by him, or another chat — is left alone, unless it is in `overwrite`
/// (item 1087: he ticked it in the rewind's confirm), and then its current
/// text is copied aside first; no copy, no overwrite. The undo of a
/// restore is the same call with the restore's `before` as `from` and its
/// `after` as `guard`. Nothing touches his index, HEAD or branches.
#[tauri::command]
pub(crate) async fn restore_rewound_files(
    chat: Option<String>,
    root: String,
    from: String,
    guard: String,
    paths: Vec<String>,
    added: Vec<String>,
    overwrite: Option<Vec<String>>,
) -> Result<Restored, String> {
    let aside_root = project::config_dir()
        .ok_or("no config folder to set the files aside in")?
        .join("rewound");
    let short: String = chat.unwrap_or_default().chars().take(8).collect();
    let mut stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
    if !short.is_empty() {
        stamp = format!("{stamp}-{short}");
    }
    let stamp = fresh_stamp(&aside_root, &stamp);
    blocking(move || {
        // Item 1153: the rewound folder is a trash that forgets after 30 days.
        set_aside::purge_old(
            &aside_root,
            chrono::Local::now().date_naive(),
            set_aside::KEEP_DAYS,
        );
        restore_files(
            &aside_root,
            &stamp,
            PathBuf::from(root),
            &from,
            &guard,
            paths,
            added,
            overwrite,
        )
    })
    .await
}

/// A stamp no earlier restore used (review of item 1087): a rewind
/// restores each repository in its own call, often within one second, and
/// two of them sharing a folder would have kept one copy over another.
fn fresh_stamp(aside_root: &Path, stamp: &str) -> String {
    let mut out = stamp.to_string();
    let mut n = 2;
    while aside_root.join(&out).exists() {
        out = format!("{stamp}-{n}");
        n += 1;
    }
    out
}

/// What a file is on disk, to tell whether it changed between two looks
/// (review of item 1087): its kind, size, modified time and inode.
fn look(p: &Path) -> Option<(bool, u64, Option<std::time::SystemTime>, u64)> {
    let m = std::fs::symlink_metadata(p).ok()?;
    #[cfg(unix)]
    let ino = std::os::unix::fs::MetadataExt::ino(&m);
    #[cfg(not(unix))]
    let ino = 0;
    Some((m.is_file(), m.len(), m.modified().ok(), ino))
}

/// [`restore_rewound_files`]'s work, off the async runtime.
#[allow(clippy::too_many_arguments)]
fn restore_files(
    aside_root: &Path,
    stamp: &str,
    root: PathBuf,
    from: &str,
    guard: &str,
    paths: Vec<String>,
    added: Vec<String>,
    overwrite: Option<Vec<String>>,
) -> Result<Restored, String> {
    {
        use nightloom_service::turn_snapshot::unread_in;
        // Each file as it is before the folder is read: one that changes
        // while the restore runs is left alone (review of item 1087).
        let looked: Vec<_> = paths.iter().map(|p| look(&root.join(p))).collect();
        let before = nightloom_service::turn_snapshot::now(&root)
            .ok_or("could not read the folder as it is now; nothing was changed")?;
        // A file the snapshot of now could not read (over 50 MB, or in
        // iCloud and not downloaded) may have changed: it counts as
        // changed since (review of item 1087).
        let mut since = nightloom_service::turn_snapshot::changed_between(&root, guard, &before)
            .ok_or("could not read the folder as it is now; nothing was changed")?;
        since.extend(unread_in(&root, &before));
        // And a file `from` did not read holds only an old version there:
        // it is never written from it.
        let unread_from = unread_in(&root, from);
        let mut skipped = Vec::new();
        // Changed since, and he said to overwrite: its text now is kept
        // first; a file that cannot be copied is left alone.
        // (A file the turn made is moved aside, not written over: the
        // move is its copy.)
        let overwrite = overwrite.unwrap_or_default();
        let wanted: Vec<String> = overwrite
            .iter()
            .filter(|p| since.contains(*p) && paths.contains(p))
            .cloned()
            .collect();
        let (kept, uncopied) = set_aside::copy_aside(aside_root, stamp, Some(&root), &wanted);
        let allowed: std::collections::BTreeSet<String> = wanted
            .into_iter()
            .filter(|p| !uncopied.iter().any(|u| &u.path == p))
            .chain(overwrite.into_iter().filter(|p| added.contains(p)))
            .collect();
        skipped.extend(uncopied);
        let mut keep = |p: &String| {
            if since.contains(p) && !allowed.contains(p) {
                if !skipped.iter().any(|s| &s.path == p) {
                    skipped.push(set_aside::Skipped {
                        path: p.clone(),
                        why: "changed since the turn ended — left alone".into(),
                    });
                }
                false
            } else {
                true
            }
        };
        let firsts: std::collections::BTreeMap<String, _> =
            paths.iter().cloned().zip(looked).collect();
        let write: Vec<String> = paths.into_iter().filter(|p| keep(p)).collect();
        let mut added: Vec<String> = added.into_iter().filter(|p| keep(p)).collect();
        let (unread, write): (Vec<String>, Vec<String>) =
            write.into_iter().partition(|p| unread_from.contains(p));
        skipped.extend(unread.into_iter().map(|path| {
            set_aside::Skipped {
                path,
                why:
                    "not in the snapshot (over 50 MB, or in iCloud and not downloaded) — left alone"
                        .into(),
            }
        }));
        // What `from` does not hold is moved aside, not written (an undo
        // of a restore that brought a deleted file back).
        let held = nightloom_service::turn_snapshot::present_in(&root, from, &write);
        let (write, gone): (Vec<String>, Vec<String>) =
            write.into_iter().partition(|p| held.contains(p));
        added.extend(gone);
        // Last look before the write: changed while the folder was read.
        let (write, moving): (Vec<String>, Vec<String>) = write
            .into_iter()
            .partition(|p| firsts.get(p).is_some_and(|was| *was == look(&root.join(p))));
        skipped.extend(moving.into_iter().map(|path| set_aside::Skipped {
            path,
            why: "changed while the restore ran — left alone".into(),
        }));
        let failed = nightloom_service::turn_snapshot::checkout(&root, from, &write);
        let restored = write
            .into_iter()
            .filter(|p| !failed.iter().any(|(f, _)| f == p))
            .collect();
        skipped.extend(
            failed
                .into_iter()
                .map(|(path, why)| set_aside::Skipped { path, why }),
        );
        let aside = set_aside::set_aside(aside_root, stamp, Some(&root), &added);
        Ok(Restored {
            restored,
            aside,
            skipped,
            after: nightloom_service::turn_snapshot::now(&root),
            before: Some(before),
            kept,
        })
    }
}

#[cfg(test)]
mod restore_1087_tests {
    use super::*;
    use nightloom_service::turn_snapshot::{Edge, plan, snapshot_turn};

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .unwrap();
        assert!(ok.status.success(), "{args:?}");
    }

    /// Item 1087, "never overwrite a file he changed after the turn
    /// without asking": unasked it is left alone; ticked, it goes back
    /// with its later text kept aside; the undo brings that text back.
    #[test]
    fn a_file_changed_after_the_turn_is_left_alone_unless_ticked_and_then_copied_first() {
        let base = std::env::temp_dir().join(format!("nightloom-1087-cmd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let d = base.join("repo");
        std::fs::create_dir_all(&d).unwrap();
        git(&d, &["init", "-q"]);
        git(&d, &["config", "core.autocrlf", "false"]);
        std::fs::write(d.join("a.txt"), "a1\n").unwrap();
        std::fs::write(d.join("his.txt"), "h1\n").unwrap();
        git(&d, &["add", "."]);
        git(&d, &["commit", "-q", "-m", "base"]);
        snapshot_turn(&d, "c", 3, Edge::Start).unwrap();
        std::fs::write(d.join("a.txt"), "a2 by the turn\n").unwrap();
        std::fs::write(d.join("his.txt"), "h2 by the turn\n").unwrap();
        std::fs::write(d.join("made.txt"), "made\n").unwrap();
        snapshot_turn(&d, "c", 3, Edge::End).unwrap();
        // After the turn he edits his.txt himself.
        std::fs::write(d.join("his.txt"), "h3 his later edit\n").unwrap();
        let p = plan(&d, "c", 3);
        let root = PathBuf::from(p.root.clone().unwrap());
        let (start, end) = (p.start.clone().unwrap(), p.end.clone().unwrap());
        let aside = base.join("rewound");
        let all = || vec!["a.txt".to_string(), "his.txt".to_string()];

        // Not ticked: left alone, byte for byte.
        let out = restore_files(
            &aside,
            "s1",
            root.clone(),
            &start,
            &end,
            all(),
            vec!["made.txt".into()],
            None,
        )
        .unwrap();
        assert_eq!(out.restored, ["a.txt"]);
        assert!(out.kept.is_empty());
        assert!(out.skipped.iter().any(|s| s.path == "his.txt"));
        assert_eq!(std::fs::read(d.join("a.txt")).unwrap(), b"a1\n");
        assert_eq!(
            std::fs::read(d.join("his.txt")).unwrap(),
            b"h3 his later edit\n"
        );
        // The file the turn made is moved aside, never deleted.
        assert!(!d.join("made.txt").exists());
        assert_eq!(std::fs::read(aside.join("s1/made.txt")).unwrap(), b"made\n");

        // Ticked: it goes back to before the turn, its later text kept.
        let out = restore_files(
            &aside,
            "s2",
            root.clone(),
            &start,
            &end,
            vec!["his.txt".into()],
            vec![],
            Some(vec!["his.txt".into()]),
        )
        .unwrap();
        assert_eq!(out.restored, ["his.txt"]);
        assert_eq!(out.kept.len(), 1);
        assert_eq!(std::fs::read(d.join("his.txt")).unwrap(), b"h1\n");
        assert_eq!(
            std::fs::read(aside.join("s2/overwritten/his.txt")).unwrap(),
            b"h3 his later edit\n"
        );

        // The undo: the folder as that restore found it.
        let undo = restore_files(
            &aside,
            "s3",
            root,
            out.before.as_deref().unwrap(),
            out.after.as_deref().unwrap(),
            vec!["his.txt".into()],
            vec![],
            None,
        )
        .unwrap();
        assert_eq!(undo.restored, ["his.txt"]);
        assert_eq!(
            std::fs::read(d.join("his.txt")).unwrap(),
            b"h3 his later edit\n"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Review of item 1087, blocker 1: each repository's restore gets a
    /// folder of its own, even within one second.
    #[test]
    fn a_second_restore_in_the_same_second_gets_its_own_folder() {
        let base =
            std::env::temp_dir().join(format!("nightloom-1087-stamp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(fresh_stamp(&base, "s"), "s");
        std::fs::create_dir_all(base.join("s")).unwrap();
        assert_eq!(fresh_stamp(&base, "s"), "s-2");
        std::fs::create_dir_all(base.join("s-2")).unwrap();
        assert_eq!(fresh_stamp(&base, "s"), "s-3");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Review of item 1087, blocker 2: the turn changed a file and staged
    /// it (his index holds its version); he then grew it past 50 MB. The
    /// snapshot cannot read it, so a restore must leave it alone, not
    /// write the old text over his with no copy.
    #[test]
    fn a_file_too_big_to_snapshot_is_never_written_over_unasked() {
        let base = std::env::temp_dir().join(format!("nightloom-1087-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let d = base.join("repo");
        std::fs::create_dir_all(&d).unwrap();
        git(&d, &["init", "-q"]);
        git(&d, &["config", "core.autocrlf", "false"]);
        std::fs::write(d.join("data.csv"), "v1\n").unwrap();
        git(&d, &["add", "."]);
        git(&d, &["commit", "-q", "-m", "base"]);
        snapshot_turn(&d, "c", 3, Edge::Start).unwrap();
        std::fs::write(d.join("data.csv"), "v2 by the turn\n").unwrap();
        git(&d, &["add", "data.csv"]);
        snapshot_turn(&d, "c", 3, Edge::End).unwrap();
        let f = std::fs::File::create(d.join("data.csv")).unwrap();
        f.set_len(nightloom_service::turn_snapshot::BIG + 1)
            .unwrap();
        drop(f);
        let p = plan(&d, "c", 3);
        let root = PathBuf::from(p.root.clone().unwrap());
        let out = restore_files(
            &base.join("rewound"),
            "s",
            root,
            p.start.as_deref().unwrap(),
            p.end.as_deref().unwrap(),
            vec!["data.csv".into()],
            vec![],
            None,
        )
        .unwrap();
        assert!(out.restored.is_empty(), "{:?}", out.restored);
        assert!(out.skipped.iter().any(|s| s.path == "data.csv"));
        assert_eq!(
            std::fs::metadata(d.join("data.csv")).unwrap().len(),
            nightloom_service::turn_snapshot::BIG + 1
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// Lift the rewind recorded at log index `of` — the undo of a rewind
/// (nightshift backlog 064, 2026-09-15) — returning the transcript the way
/// [`rewind`] does and for the same reason.
///
/// The log gets its `Unrewind` marker ([`Session::unrewind`]); nothing is
/// struck out. On the Claude Code engine the rewind resumed a truncated
/// copy of the CLI's file and recorded that copy's id; the file it was
/// cut from is still on disk, untouched, so no rewrite is needed here —
/// the chat goes back to resuming *that* id, which is the latest one
/// recorded before the rewind's marker, live again now that the rewind
/// is lifted. It is recorded as a fresh `AgentSession` line rather than
/// found by projection because the copy's own line is still live and
/// later. A rewind that left the CLI nothing to resume (`CliChange::Fresh`)
/// recorded no id; lifting it points the agent back at whichever id
/// stood before, or at nothing if there was none.
#[tauri::command]
pub(crate) async fn unrewind(
    state: State<'_, AppState>,
    of: usize,
) -> Result<Vec<SessionEvent>, String> {
    let (mut agent_guard, mut session_guard) = lock_agent_and_chat(&state).await;
    let session = session_guard
        .as_mut()
        .ok_or_else(|| "no active session".to_string())?;
    // A ChatGPT chat (item 1121): the log only, and the chat goes back to
    // the Codex thread and turn it stood on before that rewind. Asked
    // before and after: a rewind to the first message leaves no mark live.
    let codex = commands::codex::in_codex_chat(session);
    // A Gemini chat (item 1125 wave 2): the log only; the later mark is
    // live again and the session simply continues (`gemini::seed`).
    let gemini = commands::gemini::on_gemini(&state, session);
    let cli = match codex || gemini {
        true => None,
        false => agent_guard.as_mut().map(OnCli::of),
    };
    chat_ops::unrewind(session, cli, of)?;
    if codex || commands::codex::in_codex_chat(session) {
        nightloom_service::codex::thread_sync::after_unrewind(session, of);
    }
    Ok(session.events().to_vec())
}

/// Reword the turn at `index` (nightshift backlog 062, 2026-09-15).
///
/// `mode: "save"` is his "edit and save": an `Edit` marker on this log,
/// so the next turn goes out with the new text and everything else in
/// place — the original stays in the log, greyed, for the transcript to
/// unfold. `mode: "send"` is "edit and send": a fork of this chat cut
/// before the turn ([`Session::fork_from`]), which becomes the open chat;
/// the UI then sends the new text as its first turn, so this command
/// records nothing of the text itself. A fork cuts at a user message, so
/// `send` on an assistant reply is refused; `save` takes either.
///
/// On the Claude Code engine both also rewrite the CLI's history by copy
/// ([`edit_on_cli`]) — the target's text replaced for `save`, the file
/// cut before the turn for `send` — and the copy's id is recorded on
/// whichever log the next turn resumes from. The CLI copy is made
/// *before* the marker: a refusal there leaves the log as it was, rather
/// than a log that says one thing and a history that says another.
///
/// `block` (nightshift backlog 066) names one text block of a reply, as
/// an index into its `blocks`: that block says `text` and the rest of
/// the reply — its calls included — stays where it was
/// (`Session::edit_block`; on Claude Code `CliSession::rewrite_block`, the
/// block found by its count among the reply's text nodes). Absent, a
/// reply's first text block, as before; meaningless on a user message.
///
/// `attachments` (2026-10-11, nightshift item 336): on a `save` of a user
/// message, its whole set of images and documents from here on — the edit
/// box's chips, sent only when they changed. On Claude Code the turn's
/// node is rebuilt with them (`CliSession::rewrite_user`). `send` ignores
/// it: the fork's first message carries the chips itself.
///
/// `at` and `nth` (nightshift backlog 364, 2026-10-13), when the window
/// sends them: on a `save`, the turn is aimed by the send time of the
/// message that opened its exchange and, for a reply, its place among that
/// exchange's replies (`chat_ops::aimed`) — or refused; on a `send`, `at`
/// aims the fork as backlog 361 made it.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn edit_message(
    app: AppHandle,
    state: State<'_, AppState>,
    index: usize,
    text: String,
    mode: String,
    block: Option<usize>,
    attachments: Option<nightloom_core::EditedAttachments>,
    at: Option<chrono::DateTime<chrono::Utc>>,
    nth: Option<usize>,
) -> Result<MessageEdit, String> {
    // A ChatGPT chat (item 1121): `send` forks, as anywhere; `save` would
    // reword a message in the middle of Codex's history, which it cannot.
    if mode == "save"
        && let Some(session) = state.chats.lock_focused().await.as_ref()
        && commands::codex::in_codex_chat(session)
    {
        return Err(
            "Codex's history can only be cut from its end, so a message in the middle cannot be reworded. Edit and send it again instead."
                .into(),
        );
    }
    match mode.as_str() {
        "save" => {
            let (mut agent_guard, mut session_guard) = lock_agent_and_chat(&state).await;
            let session = session_guard
                .as_mut()
                .ok_or_else(|| "no active session".to_string())?;
            let index = chat_ops::aimed(session, index, at, nth)?;
            // A Gemini chat (item 1125 wave 2): the log only, and the next
            // turn re-seeds from it.
            let gemini = commands::gemini::on_gemini(&state, session);
            let cli = match gemini {
                true => None,
                false => agent_guard.as_mut().map(OnCli::of),
            };
            chat_ops::edit_saved(session, cli, index, text, block, attachments)?;
            if gemini {
                nightloom_service::gemini::seed::must_reseed(session);
            }
            Ok(MessageEdit {
                events: session.events().to_vec(),
                session: session.id.clone(),
                forked: false,
            })
        }
        "send" => fork_session(app, state, index, at).await,
        other => Err(format!(
            "unknown edit mode {other:?}; use \"save\" or \"send\""
        )),
    }
}

/// Remove the turn at `index` from the context — the `Elide` marker the
/// context panel records, offered on the transcript (nightshift backlog
/// 062). Asks nothing: it is a marker, the transcript shows the
/// placeholder greyed with the original a click away, and backlog 064
/// will undo it. On the Claude Code engine the CLI's copy drops a text
/// turn outright and marks a turn with tool calls ([`CliSession::remove`]).
#[tauri::command]
pub(crate) async fn remove_message(
    state: State<'_, AppState>,
    index: usize,
    at: Option<chrono::DateTime<chrono::Utc>>,
    nth: Option<usize>,
) -> Result<MessageEdit, String> {
    let (mut agent_guard, mut session_guard) = lock_agent_and_chat(&state).await;
    let session = session_guard
        .as_mut()
        .ok_or_else(|| "no active session".to_string())?;
    commands::codex::refuse_middle(session)?;
    // Backlog 364: aimed as `edit_message`'s save is.
    let index = chat_ops::aimed(session, index, at, nth)?;
    // A Gemini chat (item 1125 wave 2): allowed — the log only, and the
    // next turn re-seeds from it.
    let gemini = commands::gemini::on_gemini(&state, session);
    let cli = match gemini {
        true => None,
        false => agent_guard.as_mut().map(OnCli::of),
    };
    chat_ops::remove_message(session, cli, index)?;
    if gemini {
        nightloom_service::gemini::seed::must_reseed(session);
    }
    Ok(MessageEdit {
        events: session.events().to_vec(),
        session: session.id.clone(),
        forked: false,
    })
}

/// Put back the turn at `index` that [`remove_message`] took out — the
/// `Unelide` marker, on both engines (nightshift backlog 064, 2026-09-15;
/// the Restore that nightshift blocker 067 said had to wait for the undo).
///
/// On the Claude Code engine the removal wrote a copy of the CLI's file
/// without the turn and recorded that copy's id. The file it was copied
/// from is still on disk — nothing here deletes — so the restore is a
/// rewrite of the *current* file with the turn's nodes put back from that
/// original ([`CliSession::restore`]), written as a third copy under a new
/// id, which is recorded and resumed. Not a plain return to the original
/// id, which the undo of a rewind can afford: anything done to the copy
/// since would be lost with it, and the rewrite keeps it. Which file is
/// the original: the latest `AgentSession` live before the `Elide` marker
/// that hid this turn. A turn removed while the chat had no CLI session
/// behind it needs no file work. The copy is made *before* the marker, as
/// every edit here is, so a refusal records nothing.
#[tauri::command]
pub(crate) async fn restore_message(
    state: State<'_, AppState>,
    index: usize,
    at: Option<chrono::DateTime<chrono::Utc>>,
    nth: Option<usize>,
) -> Result<MessageEdit, String> {
    let (mut agent_guard, mut session_guard) = lock_agent_and_chat(&state).await;
    let session = session_guard
        .as_mut()
        .ok_or_else(|| "no active session".to_string())?;
    commands::codex::refuse_middle(session)?;
    // Backlog 364: aimed as `edit_message`'s save is.
    let index = chat_ops::aimed(session, index, at, nth)?;
    // A Gemini chat (item 1125 wave 2): allowed — the log only, and the
    // next turn re-seeds from it.
    let gemini = commands::gemini::on_gemini(&state, session);
    let cli = match gemini {
        true => None,
        false => agent_guard.as_mut().map(OnCli::of),
    };
    chat_ops::restore_message(session, cli, index)?;
    if gemini {
        nightloom_service::gemini::seed::must_reseed(session);
    }
    Ok(MessageEdit {
        events: session.events().to_vec(),
        session: session.id.clone(),
        forked: false,
    })
}

/// Remove one block of the reply at `index` from the context (nightshift
/// backlog 066): a text block, or a tool call **with its result** — the
/// pair the core's `Session::elide_block` removes together and refuses to
/// split. On the Claude Code engine the CLI's copy drops the text node,
/// or the call's node and its result's node (`CliSession::remove_block`);
/// the copy is made before the marker, as every edit here is. A marker,
/// asked about nothing: the transcript draws the placeholder with the
/// original a click away, Restore beside it.
#[tauri::command]
pub(crate) async fn remove_block(
    state: State<'_, AppState>,
    index: usize,
    block: usize,
    at: Option<chrono::DateTime<chrono::Utc>>,
    nth: Option<usize>,
) -> Result<MessageEdit, String> {
    let (mut agent_guard, mut session_guard) = lock_agent_and_chat(&state).await;
    let session = session_guard
        .as_mut()
        .ok_or_else(|| "no active session".to_string())?;
    commands::codex::refuse_middle(session)?;
    // Backlog 364: the reply aimed as `edit_message`'s save is.
    let index = chat_ops::aimed(session, index, at, nth)?;
    // A Gemini chat (item 1125 wave 2): as `remove_message`.
    let gemini = commands::gemini::on_gemini(&state, session);
    let cli = match gemini {
        true => None,
        false => agent_guard.as_mut().map(OnCli::of),
    };
    chat_ops::remove_block(session, cli, index, block)?;
    if gemini {
        nightloom_service::gemini::seed::must_reseed(session);
    }
    Ok(MessageEdit {
        events: session.events().to_vec(),
        session: session.id.clone(),
        forked: false,
    })
}

/// Put back a block [`remove_block`] took out — the `Unelide` marker with
/// the block; on Claude Code the nodes back from the original the removal
/// copied from (`CliSession::restore_block`), on [`restore_message`]'s
/// terms.
#[tauri::command]
pub(crate) async fn restore_block(
    state: State<'_, AppState>,
    index: usize,
    block: usize,
    at: Option<chrono::DateTime<chrono::Utc>>,
    nth: Option<usize>,
) -> Result<MessageEdit, String> {
    let (mut agent_guard, mut session_guard) = lock_agent_and_chat(&state).await;
    let session = session_guard
        .as_mut()
        .ok_or_else(|| "no active session".to_string())?;
    commands::codex::refuse_middle(session)?;
    // Backlog 364: the reply aimed as `edit_message`'s save is.
    let index = chat_ops::aimed(session, index, at, nth)?;
    // A Gemini chat (item 1125 wave 2): as `remove_message`.
    let gemini = commands::gemini::on_gemini(&state, session);
    let cli = match gemini {
        true => None,
        false => agent_guard.as_mut().map(OnCli::of),
    };
    chat_ops::restore_block(session, cli, index, block)?;
    if gemini {
        nightloom_service::gemini::seed::must_reseed(session);
    }
    Ok(MessageEdit {
        events: session.events().to_vec(),
        session: session.id.clone(),
        forked: false,
    })
}

/// Fork the open chat before the user turn at `upto` and make the fork
/// the open chat (nightshift backlog 062). The parent stays in the list,
/// untouched; the fork's creation line names it (`forked_from`), and the
/// sidebar shows the lineage. On the Claude Code engine the CLI's file is
/// copied cut before that turn and the copy's id recorded on the fork,
/// so its next turn resumes a history that ends where the fork does.
///
/// The fork's own log is written in the same directory as the parent's;
/// an ephemeral parent forks to another chat with no log.
#[tauri::command]
pub(crate) async fn fork_session(
    app: AppHandle,
    state: State<'_, AppState>,
    upto: usize,
    at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<MessageEdit, String> {
    let target = state.chats.target();
    let mut agent_guard = lock_agent_at(&state, &target).await;
    let log_dir = state.log_dir().await;
    let session_guard = target.lock().await;
    let parent = session_guard
        .as_ref()
        .ok_or_else(|| "no active session".to_string())?;
    // The message the window meant, by when it was sent (backlog 361): its
    // place in the window's list may not be its place in the log.
    let upto = match at {
        Some(at) => parent.aim_user_message(upto, at)?,
        None => upto,
    };
    // A ChatGPT chat (item 1121): the log is forked, and the fork carries
    // the mark that makes its first turn fork the Codex thread there, so
    // the two chats never write to one thread.
    let codex = commands::codex::in_codex_chat(parent);
    // Edit-and-send and Retry come here too (1121 review, findings 1-2).
    if codex {
        nightloom_service::codex::thread_sync::refuse_cut(parent, upto)?;
    }
    // A Gemini chat (item 1125 wave 2): the log is forked and the fork
    // carries the must-re-seed mark, so two chats never write one session.
    let gemini = commands::gemini::on_gemini(&state, parent);
    let cli = match codex || gemini {
        true => None,
        false => agent_guard.as_mut().map(OnCli::of),
    };
    // Edit-and-send and Retry come here too, so the notice names both.
    let (mut fork, uncut) =
        chat_ops::fork_noting(parent, &log_dir, cli, upto, "This edit or fork")?;
    // Item 1264: a copy kept whole is said, never silent.
    if let Some(notice) = uncut {
        let _ = app.emit("turn-notice", notice);
    }
    if codex {
        nightloom_service::codex::thread_sync::carry_to_fork(parent, upto, &mut fork);
    }
    if gemini {
        nightloom_service::gemini::seed::carry_to_fork(parent, upto, &mut fork);
    }
    let events = fork.events().to_vec();
    let id = fork.id.clone();
    // The new chat is held and focused; the parent's lock goes with the
    // guard and it is dropped from the held set (backlog 159, A1).
    drop(session_guard);
    state.chats.open(fork);
    Ok(MessageEdit {
        events,
        session: id,
        forked: true,
    })
}

/// Continue the open chat in a fresh one after a hand-off (nightshift
/// backlog 086, 2026-09-16): the window has filled, the model has written
/// `HANDOFF.md` in the project, and the next chat starts empty in the same
/// folder, linked to this one (`forked_from` with `reason: "handoff"`),
/// with no CLI conversation to resume — its first turn opens a new one.
/// The parent stays in the list, untouched and readable. Asked, never
/// automatic (nightshift blocker 092, default taken): the caller is the
/// *Continue in a new chat* card. Nothing is summarised here in
/// Nightloom's words; the hand-off is the model's file.
#[tauri::command]
pub(crate) async fn continue_session(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<MessageEdit, String> {
    let target = state.chats.target();
    // Item 857 (his report, 2026-11-18): an aside on this chat — the card's
    // *Review this chat* — holds its agent for its whole run (34 s, his),
    // and *Continue* sat behind it with both buttons greyed. The agent is
    // wanted here only to drop the parent's resume, which the aside does
    // not touch; so while an aside is registered and the agent is not free
    // within a beat, the chat continues now and the drop waits its turn on
    // the agent in the background, queued where this call stood. The review
    // runs on and its page still saves. The window refuses *Continue* while
    // a turn runs, so the holder is the aside.
    let mut agent_guard = match state.agents.slot(target.id()) {
        agents::Found::Ready(slot) if !state.aside_cancel.is_empty() => {
            let mut lock = Box::pin(slot.lock_owned());
            tokio::select! {
                biased;
                held = &mut lock => agents::Guard::new(held),
                _ = tokio::time::sleep(super::aside::ASIDE_QUEUED_AFTER) => {
                    tauri::async_runtime::spawn(async move {
                        lock.await.set_resume(None);
                    });
                    agents::Guard::none()
                }
            }
        }
        _ => lock_agent_at(&state, &target).await,
    };
    let log_dir = state.log_dir().await;
    let session_guard = target.lock().await;
    let parent = session_guard
        .as_ref()
        .ok_or_else(|| "no active session".to_string())?;
    // A ChatGPT chat (item 1121) continues as a Claude Code chat does: the
    // next chat starts a new Codex thread, with the hand-off to read.
    let next = chat_ops::continue_from(parent, &log_dir, agent_guard.as_mut())?;
    // Item 728: the chat just handed off stops keeping its cache warm, once.
    crate::keep_warm::handed_off(
        &app,
        &parent.id,
        &crate::keep_warm::ask_dir(parent, &log_dir),
    );
    let events = next.events().to_vec();
    let id = next.id.clone();
    // The new chat is held and focused; the parent's lock goes with the
    // guard and it is dropped from the held set (backlog 159, A1).
    drop(session_guard);
    state.chats.open(next);
    Ok(MessageEdit {
        events,
        session: id,
        forked: true,
    })
}

/// Continue chat `chat` of `project` in a fresh linked chat **without
/// opening either** (nightshift backlog 544): an unattended chat that
/// wrote its hand-off off screen — he is away, another chat or project is
/// on screen — is continued where it lives, and the window then sends the
/// next chat's prompt into it by id ([`send_agent`]'s `chat`). The new
/// chat is held, not focused; its log is beside its parent's; it runs on
/// its parent's agent spec (same project, same thread). Returns its id.
/// Refused while the parent's turn runs, or when it has no spec to pass on
/// and its project is not the open one.
#[tauri::command]
pub(crate) async fn continue_chat(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    chat: String,
    project: Option<String>,
) -> Result<String, String> {
    let target = chat_target(&state, &chat, project.as_deref())
        .await
        .map_err(|_| "its chat's log could not be read".to_string())?;
    let active = state.active().await.map(|p| p.id);
    let guard = target
        .try_lock()
        .map_err(|_| "that chat is running a turn".to_string())?;
    let parent = guard
        .as_ref()
        .ok_or_else(|| "its chat's log could not be read".to_string())?;
    let dir = match parent.log_path().and_then(|p| p.parent()) {
        Some(dir) => dir.to_path_buf(),
        None => state.log_dir().await,
    };
    let next = chat_ops::continue_from(parent, &dir, None)?;
    let id = next.id.clone();
    let parent_id = parent.id.clone();
    let parent_ask = crate::keep_warm::ask_dir(parent, &dir);
    drop(guard);
    if !state.agents.reserve_like(&chat, &id) && project != active {
        // Nothing to run it on off screen; the log just made is empty and
        // goes to the trash, so no orphan chat is left in the list.
        if let Some(path) = next.log_path() {
            let _ = chat_ops::move_to_trash(&dir, path, &id);
        }
        return Err("its project is not open".to_string());
    }
    state.chats.hold(next);
    // Item 728: the chat just handed off stops keeping its cache warm, once.
    crate::keep_warm::handed_off(&app, &parent_id, &parent_ask);
    Ok(id)
}

/// Seconds since the last input on this Mac (backlog 544, `wake.rs`).
#[tauri::command]
pub(crate) fn idle_seconds() -> Option<f64> {
    wake::idle_seconds()
}

/// Blocker 1757's one-time switch (his answer, 2026-11-10: "Yes, switch
/// them"): every chat's `subagent-limits.json` on Same, in the unfiled
/// chats and in every project, made Choose — no other field touched
/// (`brief::switch_same_to_choose`). The window calls it once, behind its
/// own marker, so it never overrides a chat he sets back to Same. Returns
/// how many chats were switched.
#[tauri::command]
pub(crate) async fn switch_subagents_same_to_choose(
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let mut dirs = vec![state.default_log_dir.clone()];
    dirs.extend(
        state
            .workspaces
            .lock()
            .await
            .registry
            .projects()
            .iter()
            .map(|p| p.session_dir()),
    );
    tokio::task::spawn_blocking(move || {
        dirs.iter()
            .map(|d| nightloom_service::agent::brief::switch_same_to_choose(d))
            .sum()
    })
    .await
    .map_err(|e| format!("switching the subagent model: {e}"))
}
