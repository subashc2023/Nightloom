//! Item 1179: Home's morning-scan pages (`home/scans/<date>.md`) flow both
//! ways on the Mac's sync pass. The scan runs on whichever machine holds
//! the lease that morning (the away server while the Mac sleeps), so each
//! machine's Home lacked the other's page — on Dec 3 the desktop Home had
//! no page for the day though the away server wrote one.
//!
//! Down: every dated page on the server the Mac lacks (or holds other bytes
//! of) is fetched and merged in. Up: every dated page on the Mac the server
//! lacks (or holds other bytes of) is sent and merged in there. The same
//! rule on both sides, [`merge_in`]:
//! - no page for that day here → the incoming one becomes `<date>.md`;
//! - the same bytes → nothing;
//! - this machine's page says "Skipped:" (the guard's facts-only page) and
//!   the incoming one is a real scan → the real one becomes `<date>.md`
//!   and this machine's is kept beside it as `<date>.<this side>.md`;
//! - otherwise both ran: this machine's page stays `<date>.md` (Home shows
//!   it) and the incoming one is kept beside it as `<date>.<other side>.md`.
//!
//! Nothing is ever deleted or written over except a side copy by a newer
//! version of the same side's page. Home reads only `<date>.md` names
//! ([`crate::remote::home_phone_routes::scan_page`] skips side copies).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Client;
use super::manifest;

/// One page as listed: `2026-12-03.md` and its hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageEntry {
    pub name: String,
    pub sha256: String,
}

/// Which machine a page came from; names the side copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Mac,
    Away,
}

impl Side {
    fn word(self) -> &'static str {
        match self {
            Side::Mac => "mac",
            Side::Away => "away",
        }
    }
    fn other(self) -> Side {
        match self {
            Side::Mac => Side::Away,
            Side::Away => Side::Mac,
        }
    }
}

/// What [`merge_in`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Merged {
    /// No page for the day here: it is the page now.
    New,
    Same,
    /// This machine's page was the skipped one: the incoming real page
    /// took its name, this one moved beside it.
    ReplacedSkipped,
    /// Both ran: the incoming page is kept beside this machine's.
    KeptBeside,
}

/// `home/scans` under a config folder.
pub fn scans_dir(config: &Path) -> PathBuf {
    crate::home::dir_in(config).join("scans")
}

/// Whether `name` is a day's page (`YYYY-MM-DD.md`), not a side copy.
pub fn is_day_page(name: &str) -> bool {
    name.strip_suffix(".md")
        .is_some_and(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok())
}

/// The guard's facts-only page (no model ran that morning).
fn is_skipped(bytes: &[u8]) -> bool {
    String::from_utf8_lossy(bytes)
        .lines()
        .take(6)
        .any(|l| l.trim_start().starts_with("Skipped:"))
}

/// The day pages in `dir`, sorted.
pub fn list(dir: &Path) -> io::Result<Vec<PageEntry>> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !is_day_page(&name) || !e.path().is_file() {
            continue;
        }
        let (_, sha256) = manifest::hash_file(&e.path())?;
        out.push(PageEntry { name, sha256 });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("no folder"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.part", uuid::Uuid::new_v4()));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Merge the page `name` that came from `from` into `dir` (module docs).
pub fn merge_in(dir: &Path, name: &str, bytes: &[u8], from: Side) -> io::Result<Merged> {
    if !is_day_page(name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name:?} is not a day's page"),
        ));
    }
    let main = dir.join(name);
    let stem = name.trim_end_matches(".md");
    let beside = |side: Side| dir.join(format!("{stem}.{}.md", side.word()));
    let Ok(mine) = fs::read(&main) else {
        write_whole(&main, bytes)?;
        return Ok(Merged::New);
    };
    if mine == bytes {
        return Ok(Merged::Same);
    }
    if is_skipped(&mine) && !is_skipped(bytes) {
        write_whole(&beside(from.other()), &mine)?;
        write_whole(&main, bytes)?;
        return Ok(Merged::ReplacedSkipped);
    }
    let side = beside(from);
    if fs::read(&side).ok().as_deref() != Some(bytes) {
        write_whole(&side, bytes)?;
    }
    Ok(Merged::KeptBeside)
}

/// What a pass did with the pages.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PagesReport {
    /// Server pages merged into the Mac's Home (`name`, what happened).
    pub down: Vec<String>,
    /// Mac pages sent up.
    pub up: Vec<String>,
}

/// The Mac's half: pull the server's pages the Mac lacks, send the Mac's
/// the server lacks. `config` is the Mac's config folder.
pub async fn exchange(client: &Client, config: &Path) -> Result<PagesReport, String> {
    let theirs: Vec<PageEntry> = client.get_json("home/pages").await?;
    let dir = scans_dir(config);
    let mine = list(&dir).map_err(|e| e.to_string())?;
    let mut report = PagesReport::default();
    for t in &theirs {
        if !is_day_page(&t.name) || mine.contains(t) {
            continue;
        }
        // A side copy that already holds this version needs nothing.
        let stem = t.name.trim_end_matches(".md");
        let side = dir.join(format!("{stem}.away.md"));
        if manifest::hash_file(&side).is_ok_and(|(_, s)| s == t.sha256) {
            continue;
        }
        let bytes = client.get_bytes(&format!("home/pages/{}", t.name)).await?;
        if manifest::sha256_hex(&bytes) != t.sha256 {
            continue;
        }
        let merged = merge_in(&dir, &t.name, &bytes, Side::Away).map_err(|e| e.to_string())?;
        if merged != Merged::Same {
            report.down.push(t.name.clone());
        }
    }
    // Up: what the Mac holds now (after the merge above), unless equal.
    for m in list(&dir).map_err(|e| e.to_string())? {
        if theirs.contains(&m) {
            continue;
        }
        let bytes = fs::read(dir.join(&m.name)).map_err(|e| e.to_string())?;
        client
            .put_bytes(&format!("home/pages/{}", m.name), &m.sha256, bytes)
            .await?;
        report.up.push(m.name);
    }
    Ok(report)
}
