//! The rename offer for an existing thread's chats (item 1037,
//! `nightloom_service::chat_series`): old → new names for the chats the
//! namer named, and the guarded write that applies them or undoes them.
//! The window's `ThreadRenameOffer.svelte` shows it once per thread.

#[allow(unused_imports)]
use crate::*;
use nightloom_service::chat_series::{self, Listed, OfferChat, Rename};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, Mutex};

/// The open project's chats grouped by thread, as the listing gives them.
fn listed_by_thread(dir: &Path) -> Result<HashMap<String, Vec<(Listed, PathBuf)>>, String> {
    let mut by: HashMap<String, Vec<(Listed, PathBuf)>> = HashMap::new();
    for s in store::list(dir).map_err(|e| e.to_string())? {
        let Some(slug) = s.thread.clone() else {
            continue;
        };
        by.entry(slug).or_default().push((
            Listed {
                id: s.id,
                title: s.title,
                modified: s.modified,
            },
            s.path,
        ));
    }
    Ok(by)
}

/// The offer's chats for one thread, reading only the logs it could rename
/// (`chat_series::offer_chats`; review 2026-11-28, finding 5).
fn offer_chats_of(rows: &[(Listed, PathBuf)]) -> Vec<OfferChat> {
    let listed: Vec<Listed> = rows.iter().map(|(l, _)| l.clone()).collect();
    chat_series::offer_chats(&listed, |i| {
        Session::load(&rows[i].1).ok().map(|s| OfferChat::of(&s))
    })
}

/// What the offer shows: the keyword and each rename.
#[tauri::command]
pub(crate) async fn thread_rename_offer(
    state: State<'_, AppState>,
    slug: String,
    keyword: Option<String>,
) -> Result<chat_series::Offer, String> {
    let dir = state.log_dir().await;
    let notes = state.active().await.map(|p| p.notes_dir());
    blocking(move || {
        let name = notes
            .and_then(|n| {
                nightloom_service::thread::list_threads(&n)
                    .into_iter()
                    .find(|t| t.slug == slug)
                    .map(|t| t.title)
            })
            .unwrap_or_else(|| slug.clone());
        let rows = listed_by_thread(&dir)?.remove(&slug).unwrap_or_default();
        let chats = offer_chats_of(&rows);
        Ok::<_, String>(chat_series::rename_offer(&chats, &name, keyword.as_deref()))
    })
    .await
}

/// Per sessions folder and thread: the listing's fingerprint of the
/// thread's chats and how many the offer would rename then.
type CountCache = HashMap<(PathBuf, String), (u64, usize)>;
static COUNTS: LazyLock<Mutex<CountCache>> = LazyLock::new(Mutex::default);

fn fingerprint(rows: &[(Listed, PathBuf)]) -> u64 {
    let mut keys: Vec<(&str, i64, Option<&str>)> = rows
        .iter()
        .map(|(l, _)| {
            (
                l.id.as_str(),
                l.modified.timestamp_millis(),
                l.title.as_deref(),
            )
        })
        .collect();
    keys.sort();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    keys.hash(&mut h);
    h.finish()
}

/// How many chats each of the open project's threads would rename — for
/// the sidebar's one-line nudge, one call per project (review 2026-11-28,
/// finding 5). One listing; a thread's logs are read only when its chats
/// changed since the last count, and then only the ones it could rename.
#[tauri::command]
pub(crate) async fn thread_rename_counts(
    state: State<'_, AppState>,
) -> Result<HashMap<String, usize>, String> {
    let dir = state.log_dir().await;
    blocking(move || {
        let mut out = HashMap::new();
        for (slug, rows) in listed_by_thread(&dir)? {
            let fp = fingerprint(&rows);
            let key = (dir.clone(), slug.clone());
            let cached = COUNTS
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&key)
                .filter(|(f, _)| *f == fp)
                .map(|(_, n)| *n);
            let n = match cached {
                Some(n) => n,
                None => {
                    let n = chat_series::rename_offer(&offer_chats_of(&rows), &slug, None)
                        .renames
                        .len();
                    COUNTS
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .insert(key, (fp, n));
                    n
                }
            };
            out.insert(slug, n);
        }
        Ok::<_, String>(out)
    })
    .await
}

/// What [`retitle_chats`] wrote, and how many it left alone.
#[derive(Serialize)]
pub(crate) struct Retitled {
    done: Vec<Rename>,
    skipped: usize,
}

/// Write each rename `by: model` where the chat's title is still its `from`
/// and still the namer's (`chat_series::may_retitle`) — so a name he typed
/// since stands. Undo is this with `from` and `to` swapped. A held chat is
/// written through its one writer and skipped while a turn holds it.
#[tauri::command]
pub(crate) async fn retitle_chats(
    state: State<'_, AppState>,
    renames: Vec<Rename>,
) -> Result<Retitled, String> {
    let dir = state.log_dir().await;
    let mut done = Vec::new();
    let mut skipped = 0;
    for r in renames {
        let wrote = if let Some((_, log)) = state.chats.find(&r.id) {
            match log.try_lock() {
                Ok(mut open) => write_one(&mut open, &r),
                Err(_) => false,
            }
        } else {
            match store::find_by_prefix(&dir, &r.id).map(|p| Session::load(&p)) {
                Ok(Ok(mut s)) => write_one(&mut s, &r),
                _ => false,
            }
        };
        if wrote {
            done.push(r);
        } else {
            skipped += 1;
        }
    }
    Ok(Retitled { done, skipped })
}

fn write_one(session: &mut Session, r: &Rename) -> bool {
    if r.to.trim().is_empty() || !chat_series::may_retitle(session, &r.from) {
        return false;
    }
    session.record_title_by(r.to.trim(), nightloom_core::TitleBy::Model);
    true
}
