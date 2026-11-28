//! The rename offer for an existing thread's chats (item 1037,
//! `nightloom_service::chat_series`): old → new names for the chats the
//! namer named, and the guarded write that applies them or undoes them.
//! The window's `ThreadRenameOffer.svelte` shows it once per thread.

#[allow(unused_imports)]
use crate::*;
use nightloom_service::chat_series::{self, OfferChat, Rename};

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
        let chats: Vec<OfferChat> = store::list(&dir)
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|s| s.thread.as_deref() == Some(slug.as_str()))
            .filter_map(|s| Session::load(&s.path).ok())
            .map(|s| OfferChat::of(&s))
            .collect();
        Ok::<_, String>(chat_series::rename_offer(&chats, &name, keyword.as_deref()))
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
