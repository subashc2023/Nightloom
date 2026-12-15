//! Item 1267: `search_chats` and `read_chat` over a chat's asides.
//!
//! An aside is a side thread he opens inside a chat; its questions and
//! answers never enter the chat's log (the chat gets only the files block,
//! `aside_changes`), so a main chat could not find what was said in one.
//! These are the aside stores the tools now read, per chat:
//!
//! - `<log dir>/ask/<stem>/asides.json` — the Mac window's threads, open
//!   and closed ([`aside_store::ASIDES_FILE`]).
//! - `<log dir>/ask/<stem>/away-asides.json` — the phone's exchanges as
//!   the Mac's pull brought them down ([`aside_store::AWAY_FILE`]).
//! - `<config>/sync/asides/<stem>.json` — the exchanges asked on this host
//!   when it is the away server ([`aside_store::away_path`]), for the
//!   server's own chats; one still answering is left out.
//!
//! Merged as the phone's list merges them ([`aside_store::open_view`]): an
//! away exchange the Mac's doc already tells (its `awayId`, `awaySeen`) is
//! told once, by the Mac; the two away copies are merged by exchange id
//! ([`aside_store::merge_away`]). An aside belongs to its chat: an
//! incognito chat's asides are as hidden as the chat, and one of a chat out
//! of scope is out of scope. Only questions and answers are read — not the
//! thinking or calls (`segs`), for the reason the chat tools skip tool
//! results, and not an exchange's earlier versions.
//!
//! An aside is named by its chat's id and its number: closed threads by
//! when they closed, then the open ones in the window's order.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde_json::Value;

use super::{Opts, TITLE_WIDTH, file_name, short_id};
use crate::aside_store::{self, AwayDoc};
use crate::store;
use crate::store::index::{self, Speaker};

/// Asides listed after the chats in one search result, at most.
const ASIDE_LIMIT: usize = 5;
/// An aside's label, in characters.
const LABEL_WIDTH: usize = 60;

/// One exchange of an aside: his question, the answer.
pub(super) struct Exchange {
    pub question: String,
    pub answer: String,
    pub at: Option<DateTime<Utc>>,
}

/// One aside thread of a chat.
pub(super) struct Thread {
    pub number: usize,
    pub label: String,
    pub open: bool,
    pub closed_at: Option<DateTime<Utc>>,
    pub exchanges: Vec<Exchange>,
}

/// The Nightloom config folder a sessions folder sits in:
/// `<config>/projects/<id>/sessions` or `<config>/unfiled/sessions`.
fn config_of(dir: &Path) -> Option<PathBuf> {
    if dir.file_name()?.to_str()? != crate::project::SESSIONS_DIR {
        return None;
    }
    let up = dir.parent()?;
    if up.file_name()?.to_str()? == crate::capture::UNFILED {
        return up.parent().map(Path::to_path_buf);
    }
    let projects = up.parent()?;
    if projects.file_name()?.to_str()? != crate::project::PROJECTS_DIR {
        return None;
    }
    projects.parent().map(Path::to_path_buf)
}

/// `<config>/sync`, the away server's state, for a sessions folder.
fn state_of(dir: &Path) -> Option<PathBuf> {
    config_of(dir).map(|c| c.join(crate::sync::STATE_DIR))
}

/// This host's own away exchanges for the chat, ended ones only.
fn host_doc(log: &Path, stem: &str) -> Option<AwayDoc> {
    let state = state_of(log.parent()?)?;
    let path = aside_store::away_path(&state, stem);
    if !path.is_file() {
        return None;
    }
    let mut doc = aside_store::read_away(&path, stem);
    // One answering now has not finished saying anything.
    for t in &mut doc.threads {
        t.turns.retain(|x| x.asking.is_none());
    }
    Some(doc)
}

fn str_at(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn iso(v: Option<&Value>) -> Option<DateTime<Utc>> {
    v.and_then(Value::as_str)
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
}

/// A thread's label, as the window's `asideLabel`: its name, else its first
/// question, else its passage, else "Aside"; one line.
fn label_of(name: Option<&str>, first: Option<&str>, quote: Option<&str>) -> String {
    let one = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let pick = [name, first, quote]
        .into_iter()
        .flatten()
        .map(one)
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| "Aside".to_string());
    if pick.chars().count() <= LABEL_WIDTH {
        pick
    } else {
        format!(
            "{}…",
            pick.chars()
                .take(LABEL_WIDTH - 1)
                .collect::<String>()
                .trim_end()
        )
    }
}

/// Every aside of the chat whose log is `log`, numbered from 1: the closed
/// threads by when they closed, then the open ones. Empty when it has none.
pub(super) fn threads_of(log: &Path) -> Vec<Thread> {
    let Some(stem) = log.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
        return Vec::new();
    };
    let Ok(ask) = crate::approval_rules::ask_dir_of_log(log) else {
        return Vec::new();
    };
    let mac = aside_store::read_asides(&ask);
    let mut away = aside_store::read_away(&ask.join(aside_store::AWAY_FILE), &stem);
    if let Some(host) = host_doc(log, &stem) {
        aside_store::merge_away(&mut away, &host);
    }

    let mut out: Vec<Thread> = Vec::new();
    let mut past: Vec<&Value> = mac
        .as_ref()
        .and_then(|d| d.get("past"))
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    past.sort_by_key(|p| p.get("closedAt").and_then(Value::as_i64).unwrap_or(0));
    for p in past {
        let Some(thread) = p.get("thread") else {
            continue;
        };
        let exchanges: Vec<Exchange> = thread
            .get("turns")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|t| Exchange {
                question: str_at(t, "question"),
                answer: str_at(t, "answer"),
                at: iso(t.get("at")),
            })
            .collect();
        let quote = thread
            .get("quote")
            .and_then(|q| q.get("text"))
            .and_then(Value::as_str);
        let label = label_of(
            thread.get("name").and_then(Value::as_str),
            exchanges.first().map(|e| e.question.as_str()),
            quote,
        );
        out.push(Thread {
            number: 0,
            label,
            open: false,
            closed_at: p
                .get("closedAt")
                .and_then(Value::as_i64)
                .and_then(DateTime::from_timestamp_millis),
            exchanges,
        });
    }
    for v in aside_store::open_view(mac.as_ref(), &away) {
        let exchanges: Vec<Exchange> = v
            .turns
            .iter()
            .filter(|t| t.listed && !t.asking)
            .map(|t| Exchange {
                question: t.question.clone(),
                answer: t.answer.clone(),
                at: t.at_ms.and_then(DateTime::from_timestamp_millis),
            })
            .collect();
        let quote = v
            .quote
            .as_ref()
            .and_then(|q| q.get("text"))
            .and_then(Value::as_str);
        let label = label_of(
            v.name.as_deref(),
            exchanges.first().map(|e| e.question.as_str()),
            quote,
        );
        out.push(Thread {
            number: 0,
            label,
            open: true,
            closed_at: None,
            exchanges,
        });
    }
    for t in &mut out {
        t.exchanges
            .retain(|e| !(e.question.trim().is_empty() && e.answer.trim().is_empty()));
    }
    out.retain(|t| !t.exchanges.is_empty());
    for (i, t) in out.iter_mut().enumerate() {
        t.number = i + 1;
    }
    out
}

/// The logs in `dir` that have an aside store: an `ask/<stem>` folder with
/// either file, or this host's own away file for the stem.
fn chats_with_asides(dir: &Path) -> Vec<PathBuf> {
    let mut stems: BTreeSet<String> = BTreeSet::new();
    if let Ok(rd) = fs::read_dir(dir.join("ask")) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let p = e.path();
            if store::is_log_id(&name)
                && (p.join(aside_store::ASIDES_FILE).is_file()
                    || p.join(aside_store::AWAY_FILE).is_file())
            {
                stems.insert(name);
            }
        }
    }
    if let Some(state) = state_of(dir)
        && let Ok(rd) = fs::read_dir(aside_store::away_dir(&state))
    {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "json")
                && p.is_file()
                && let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().into_owned())
                && store::is_log_id(&stem)
            {
                stems.insert(stem);
            }
        }
    }
    stems
        .into_iter()
        .map(|s| dir.join(format!("{s}.jsonl")))
        .filter(|p| p.is_file())
        .collect()
}

/// What a search matches: the query's words, as the index counts them, or
/// (for a query with none) its text, lowercased.
#[derive(Clone, Copy)]
pub(super) enum Match<'a> {
    Words(&'a [String]),
    Text(&'a str),
}

impl Match<'_> {
    /// Which of the query's words `text` says, and how many times in all.
    fn count(&self, text: &str) -> (BTreeSet<usize>, usize) {
        let mut which = BTreeSet::new();
        let mut n = 0;
        match self {
            Match::Words(words) => {
                for t in index::tokenize(text) {
                    if let Some(i) = words.iter().position(|w| *w == t) {
                        which.insert(i);
                        n += 1;
                    }
                }
            }
            Match::Text(needle) => {
                if !needle.is_empty() {
                    n = text.to_lowercase().matches(needle).count();
                    if n > 0 {
                        which.insert(0);
                    }
                }
            }
        }
        (which, n)
    }

    /// Where in `text` the first match is, for the excerpt.
    fn first_at(&self, text: &str) -> Option<usize> {
        match self {
            Match::Words(words) => words.iter().filter_map(|w| store::find_fold(text, w)).min(),
            Match::Text(needle) => store::find_fold(text, needle),
        }
    }

    fn of(&self) -> usize {
        match self {
            Match::Words(w) => w.len(),
            Match::Text(_) => 1,
        }
    }
}

/// One aside in a search result.
struct Hit {
    chat: String,
    title: String,
    project: Option<String>,
    place: Option<String>,
    number: usize,
    label: String,
    exchanges: usize,
    best: usize,
    which: usize,
    hits: usize,
    newest: DateTime<Utc>,
    excerpt: String,
}

/// The asides section of a search result, or `None` when no aside in
/// `covered` matches. `only` limits it to these chats (by file name), with
/// each one's place in a hand-off chain.
pub(super) fn section(
    covered: &[(&Path, Option<String>)],
    m: Match<'_>,
    query: &str,
    opts: Opts,
    only: Option<(&BTreeSet<String>, &HashMap<String, String>)>,
    limit: usize,
) -> Option<String> {
    let mut hits: Vec<Hit> = Vec::new();
    for (dir, project) in covered {
        for log in chats_with_asides(dir) {
            let name = file_name(&log).unwrap_or_default();
            if only.is_some_and(|(set, _)| !set.contains(&name)) {
                continue;
            }
            // An aside is as private as its chat.
            if store::mode_of(&log).unread_by_others() {
                continue;
            }
            let threads = threads_of(&log);
            if threads.is_empty() {
                continue;
            }
            let Ok(modified) = fs::metadata(&log).and_then(|m| m.modified()) else {
                continue;
            };
            let modified: DateTime<Utc> = modified.into();
            let mut found: Vec<Hit> = Vec::new();
            for th in &threads {
                let mut which = BTreeSet::new();
                let mut total = 0;
                let mut best = (0, 0, String::new());
                let mut newest = th.closed_at.unwrap_or(modified);
                for (i, ex) in th.exchanges.iter().enumerate() {
                    let when = ex.at.or(th.closed_at).unwrap_or(modified);
                    if opts.after.is_some_and(|a| when < a)
                        || opts.before.is_some_and(|b| when >= b)
                    {
                        continue;
                    }
                    let mut here = 0;
                    let mut excerpt = None;
                    for (side, who, text) in [
                        (Speaker::User, "user", &ex.question),
                        (Speaker::Assistant, "assistant", &ex.answer),
                    ] {
                        if opts.speaker.is_some_and(|s| s != side) {
                            continue;
                        }
                        let (w, n) = m.count(text);
                        if n == 0 {
                            continue;
                        }
                        which.extend(w);
                        here += n;
                        if excerpt.is_none() {
                            let at = m.first_at(text).unwrap_or(0);
                            excerpt = Some(format!(
                                "{who}: {}",
                                store::excerpt_around(text, at, store::EXCERPT_WIDTH)
                            ));
                        }
                    }
                    if here > 0 {
                        newest = newest.max(when);
                    }
                    if here > best.0 {
                        best = (here, i, excerpt.unwrap_or_default());
                    }
                    total += here;
                }
                if total == 0 {
                    continue;
                }
                found.push(Hit {
                    chat: String::new(),
                    title: String::new(),
                    project: project.clone(),
                    place: only.and_then(|(_, places)| places.get(&name).cloned()),
                    number: th.number,
                    label: th.label.clone(),
                    exchanges: th.exchanges.len(),
                    best: best.1,
                    which: which.len(),
                    hits: total,
                    newest,
                    excerpt: best.2,
                });
            }
            if found.is_empty() {
                continue;
            }
            // The chat's id and title, read once it has a hit.
            let Ok((summary, _)) = store::scan(&log, modified) else {
                continue;
            };
            let title = match summary.label(TITLE_WIDTH) {
                t if t.is_empty() => "(untitled)".to_string(),
                t => t,
            };
            for mut h in found {
                h.chat = summary.id.clone();
                h.title = title.clone();
                hits.push(h);
            }
        }
    }
    if hits.is_empty() {
        return None;
    }
    hits.sort_by(|a, b| {
        b.which
            .cmp(&a.which)
            .then(b.hits.cmp(&a.hits))
            .then(b.newest.cmp(&a.newest))
    });
    let total = hits.len();
    let shown = total.min(limit.clamp(1, ASIDE_LIMIT));
    let mut out = format!(
        "\nAsides — side threads the user opened inside a chat, whose words are not in the \
         chat itself: {total} mention {query:?}{}. Lines are: id aside N · aside in \"chat \
         title\": the aside · last active · words matched · best turn · excerpt. Call read_chat \
         with the id, aside N and that turn to read it.\n",
        if shown < total {
            format!("; the best {shown}")
        } else {
            String::new()
        },
    );
    for h in hits.iter().take(shown) {
        out.push_str(&format!(
            "{} aside {} · {}{}aside in \"{}\": {} · {} · {} of {} words · turn {} of {} · {}\n",
            short_id(&h.chat),
            h.number,
            h.project
                .as_deref()
                .map(|p| format!("[{p}] "))
                .unwrap_or_default(),
            h.place
                .as_deref()
                .map(|p| format!("[{p}] "))
                .unwrap_or_default(),
            h.title,
            h.label,
            h.newest.format("%Y-%m-%d"),
            h.which,
            m.of(),
            h.best + 1,
            h.exchanges.max(1),
            h.excerpt,
        ));
    }
    Some(out)
}
