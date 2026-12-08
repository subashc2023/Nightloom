//! A secret kept for good where a script reads it, and an aside's secret
//! card (nightshift item 1217, 2026-12-08; his ask: a chat "cant directly
//! access or ask fo rthe openrouter key as like another password like
//! bitwarden").
//!
//! **Kept for good.** The 766 file is removed within a day, so a script he
//! runs next week (PoC 7's `~/.config/openrouter/key`) could not use it, and
//! the chat handed him a command to put it there. Now the model names the
//! file on the call (`keep_at`); the card says so, and with his click the
//! shell copies the stored value there ([`keep_copy`], the desktop's
//! `keep_secret`) — from the stored file, so the value never comes back to
//! the window, and never to the model, which reads only that it was kept
//! ([`kept_line`]). Only under `~/.config/` (blocker 2591's default): a
//! model-chosen path anywhere in his home could replace a shell profile.
//!
//! **An aside's card.** An aside's `request_secret` waits in its hook on the
//! aside's own card (item 919's mechanism); the window stores his value as
//! the chat's card does, and the Allow notes the stored path where the
//! chat's tool reads it and adds the value to the scrub ([`answer_aside`]).

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::{Scrub, Store, note_stored, private_dir};

/// The folder under his home a kept copy may go in.
pub const KEEP_ROOT: &str = ".config";

/// The longest `keep_at` taken.
const KEEP_MAX: usize = 256;

/// The file the model asked the value be kept in for good, resolved against
/// `home`: `None` when it named none; `Err` (what the model reads) when the
/// path is not a file under `~/.config/` — relative, `..`, the folder itself.
pub fn requested_keep(input: &Value, home: &Path) -> Option<Result<PathBuf, String>> {
    let raw = input
        .get("keep_at")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    Some(resolve_keep(raw, home))
}

fn resolve_keep(raw: &str, home: &Path) -> Result<PathBuf, String> {
    let refuse = || {
        Err(format!(
            "Not asked: keep_at {raw:?} must be a file under ~/{KEEP_ROOT}/ (like ~/{KEEP_ROOT}/openrouter/key) — the only place a secret is kept for good."
        ))
    };
    if raw.len() > KEEP_MAX {
        return refuse();
    }
    let path = if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        return refuse();
    };
    let root = home.join(KEEP_ROOT);
    let Ok(rest) = path.strip_prefix(&root) else {
        return refuse();
    };
    let parts: Vec<_> = rest.components().collect();
    if parts.is_empty() || !parts.iter().all(|c| matches!(c, Component::Normal(_))) {
        return refuse();
    }
    Ok(path)
}

/// Copy the value he stored for `name` in `chat` to `keep` (a path
/// [`requested_keep`] accepted), 0600, replacing a file there; folders it
/// makes are 0700. Refused: a path that does not resolve under
/// `~/.config/`, a symlink or a folder at it or a symlink on the way, or no
/// stored value. The value never leaves this function.
pub fn keep_copy(
    store: &Store,
    chat: &str,
    name: &str,
    keep: &Path,
    home: &Path,
) -> Result<PathBuf, String> {
    let keep = resolve_keep(&keep.to_string_lossy(), home)?;
    let secret = store
        .get(chat, name)
        .ok_or_else(|| format!("Not kept: {name} is not stored for this chat."))?;
    let parent = keep
        .parent()
        .ok_or_else(|| "Not kept: that path has no folder.".to_string())?;
    // Every folder from ~/.config down must be a real folder (or not yet
    // there): a symlink on the way would carry the copy elsewhere.
    let root = home.join(KEEP_ROOT);
    let mut at = root.clone();
    let below = parent.strip_prefix(&root).unwrap_or(Path::new(""));
    for part in std::iter::once(None).chain(below.components().map(Some)) {
        if let Some(p) = part {
            at.push(p);
        }
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
                return Err(format!("Not kept: {} is not a plain folder.", at.display()));
            }
            Ok(_) => {}
            Err(_) => {
                private_dir(&at).map_err(|e| format!("Not kept: {e}"))?;
            }
        }
    }
    if let Ok(m) = std::fs::symlink_metadata(&keep)
        && (m.file_type().is_symlink() || m.is_dir())
    {
        return Err(format!(
            "Not kept: {} is a link or a folder; nothing was replaced.",
            keep.display()
        ));
    }
    let tmp = parent.join(format!(
        ".{}.nightloom-{}",
        keep.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        uuid::Uuid::new_v4()
    ));
    super::write_private(&tmp, secret.value().as_bytes()).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Not kept: {e}")
    })?;
    std::fs::rename(&tmp, &keep).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Not kept: {e}")
    })?;
    Ok(keep)
}

/// Whether `keep` holds exactly what `stored` holds (both read here, never
/// returned): how the tool tells the model the copy was made.
pub fn kept_matches(stored: &Path, keep: &Path) -> bool {
    match (std::fs::read(stored), std::fs::read(keep)) {
        (Ok(a), Ok(b)) => !a.is_empty() && a == b,
        _ => false,
    }
}

/// The line the model reads after the stored reply when the copy was made.
pub fn kept_line(name: &str, keep: &Path) -> String {
    format!(
        "\nThe user also kept {name} for good at {}: a script can read that file from now on (it stays until they delete it). Never print or cat it either.",
        keep.display()
    )
}

/// The line the model reads when it asked for a kept copy and none is there
/// (he unticked it, or the copy failed).
pub fn not_kept_line(keep: &Path) -> String {
    format!(
        "\nIt was not kept at {}: the user did not choose that on the card. Do not write it there yourself; tell them if a script needs it.",
        keep.display()
    )
}

/// His Allow on an aside's secret card (item 1217): the value the window
/// stored for `name` in `chat` is noted in `chat_dir` (the chat's own ask
/// directory, which the tool reads — the aside's server is the chat's) and
/// added to `scrub`. `Err` is the refusal the aside's model reads.
pub fn answer_aside(
    store: &Store,
    chat: &str,
    chat_dir: &Path,
    name: &str,
    scrub: Option<&Scrub>,
) -> Result<(), String> {
    let secret = store
        .get(chat, name)
        .ok_or_else(|| super::DECLINED.to_string())?;
    let path = store.path(chat, name);
    note_stored(chat_dir, name, &path)
        .map_err(|e| format!("Not stored: Nightloom could not note it ({e})."))?;
    if let Some(scrub) = scrub {
        scrub.add(secret);
    }
    Ok(())
}

/// The chat's ask directory an aside's seat sits under
/// (`<chat dir>/asides/<key>`, [`crate::agent::AsideSeat::dir_for`]).
pub fn chat_dir_of_seat(seat: &Path) -> Option<PathBuf> {
    let asides = seat.parent()?;
    (asides.file_name()? == "asides").then(|| asides.parent().map(Path::to_path_buf))?
}

#[cfg(test)]
#[path = "secret_keep_1217_tests.rs"]
mod tests;
