//! Chats in a research thread are named as a series (nightshift item 1037,
//! blocker 2374's N2): `<Keyword> <N> (<what it did>)`, e.g.
//! "Stuart POC 4 (Hertz demo check)" — the form he already types by hand.
//!
//! - **A series** is every chat in one thread whose title reads as
//!   `<Keyword> <N>`, the keyword compared without case, whoever wrote the
//!   title. Its next number is its highest + 1; a gap is never filled.
//! - **A hand-off** of a chat with a series title takes the keyword and the
//!   next number at once ([`handoff_title`], called by
//!   `chat_ops::continue_from`); its first naming writes only the
//!   description.
//! - **A new chat in a thread** is named after its first reply by the same
//!   Haiku turn as any chat (`chat_name`'s timing and guards), shown the
//!   thread's series: it answers `<series> | <description>`, an existing
//!   series' name joining it and anything else starting a new one at 1
//!   ([`thread_message`], [`thread_result`]). The refinement after reply 4
//!   rewrites only the description.
//! - **His name is never touched** (`chat_name::title_state`): the namer and
//!   the rename offer skip every title he typed; a typed `<K> <N>` still
//!   counts for numbering.
//! - **Existing threads** get a one-time offer ([`rename_offer`]): each
//!   model-named chat not yet in series form, oldest first, numbered after
//!   the series' highest, its old title as the description.
//!
//! A chat in no thread is named exactly as before (`chat_name::compose`).

use crate::chat_name::{self, Exchange, NamingPass, TitleState};
use chrono::{DateTime, Utc};
use nightloom_core::Session;
use serde::{Deserialize, Serialize};

/// The longest number read as a place in a series; "Q3 2026" is a year, not
/// the 2026th chat.
const MAX_NUMBER: u32 = 999;

/// A keyword is a few words — "Stuart POC", "Hertz Demo".
const KEYWORD_WORDS: usize = 4;
const KEYWORD_CHARS: usize = 28;

/// The parentheses: "what it did" in a handful of words.
const DESC_WORDS: usize = 6;
const DESC_CHARS: usize = 40;

/// A title read as a place in a series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesName {
    pub keyword: String,
    pub number: u32,
    pub desc: Option<String>,
}

/// Read `title` as `<Keyword> <N>` or `<Keyword> <N> (<desc>)`. The keyword
/// has a letter and ends in a letter or digit ("Lecture 4 & 5" is not a
/// series); the number is 1..=999.
pub fn parse(title: &str) -> Option<SeriesName> {
    let t = title.trim();
    let (head, desc) = match t.find(" (") {
        Some(at) if t.ends_with(')') => {
            let inner = t[at + 2..t.len() - 1].trim();
            (&t[..at], (!inner.is_empty()).then(|| inner.to_string()))
        }
        _ => (t, None),
    };
    let (keyword, number) = head.trim().rsplit_once(' ')?;
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) || number.len() > 3 {
        return None;
    }
    let number: u32 = number.parse().ok()?;
    let keyword = keyword.trim();
    let ends_well = keyword.chars().last().is_some_and(|c| c.is_alphanumeric());
    if !(1..=MAX_NUMBER).contains(&number)
        || !ends_well
        || !keyword.chars().any(char::is_alphabetic)
    {
        return None;
    }
    Some(SeriesName {
        keyword: keyword.to_string(),
        number,
        desc,
    })
}

/// `<Keyword> <N>`, with ` (<desc>)` when there is one.
pub fn format(keyword: &str, number: u32, desc: Option<&str>) -> String {
    match desc.map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => format!("{keyword} {number} ({d})"),
        None => format!("{keyword} {number}"),
    }
}

fn norm(keyword: &str) -> String {
    keyword
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Whether two keywords name one series: case and spacing aside.
pub fn same_keyword(a: &str, b: &str) -> bool {
    norm(a) == norm(b)
}

/// One series in a thread, as the namer is shown it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Series {
    /// The spelling of its highest-numbered chat.
    pub keyword: String,
    /// Its highest number.
    pub last: u32,
    /// That chat's title.
    pub last_title: String,
    /// How many chats it has.
    pub count: usize,
}

/// Whether `title` is a place in a series among the thread's `others`
/// (review 2026-11-28, nit 9): it reads as `<K> <N>` and either carries a
/// ` (description)` or shares its keyword with another chat's `<K> <N>`. A
/// lone "Python 3", "iOS 18" or "Top 10" is a plain name, not chat 3 of
/// "Python".
pub fn is_series_in<'a>(title: &str, others: impl IntoIterator<Item = &'a str>) -> bool {
    let Some(p) = parse(title) else {
        return false;
    };
    p.desc.is_some()
        || others
            .into_iter()
            .filter_map(parse)
            .any(|o| same_keyword(&o.keyword, &p.keyword))
}

/// The titles among `titles` that are places in a series ([`is_series_in`]
/// against the rest), parsed, in order.
fn series_names<'a>(titles: impl IntoIterator<Item = &'a str>) -> Vec<(&'a str, SeriesName)> {
    let all: Vec<&str> = titles.into_iter().collect();
    let parsed: Vec<Option<SeriesName>> = all.iter().map(|t| parse(t)).collect();
    let mut out = Vec::new();
    for (i, p) in parsed.iter().enumerate() {
        let Some(p) = p else { continue };
        let shared = parsed.iter().enumerate().any(|(j, o)| {
            j != i
                && o.as_ref()
                    .is_some_and(|o| same_keyword(&o.keyword, &p.keyword))
        });
        if p.desc.is_some() || shared {
            out.push((all[i], p.clone()));
        }
    }
    out
}

/// The series among `titles` (the thread's chats), in order of first
/// appearance. Only titles that are places in a series count
/// ([`is_series_in`]).
pub fn series_of<'a>(titles: impl IntoIterator<Item = &'a str>) -> Vec<Series> {
    let mut out: Vec<Series> = Vec::new();
    for (t, p) in series_names(titles) {
        match out
            .iter_mut()
            .find(|s| same_keyword(&s.keyword, &p.keyword))
        {
            Some(s) => {
                s.count += 1;
                if p.number > s.last {
                    s.last = p.number;
                    s.keyword = p.keyword;
                    s.last_title = t.trim().to_string();
                }
            }
            None => out.push(Series {
                keyword: p.keyword,
                last: p.number,
                last_title: t.trim().to_string(),
                count: 1,
            }),
        }
    }
    out
}

/// The next number in series `keyword` among `titles`: its highest + 1, or
/// 1 for a series with no chat yet.
pub fn next_number<'a>(titles: impl IntoIterator<Item = &'a str>, keyword: &str) -> u32 {
    // Every `<K> <N>` with this keyword counts, a lone one too: choosing
    // the keyword makes it part of the series ("Hertz Demo 1" then "2").
    titles
        .into_iter()
        .filter_map(parse)
        .filter(|p| same_keyword(&p.keyword, keyword))
        .map(|p| p.number)
        .max()
        .unwrap_or(0)
        + 1
}

/// The name a hand-off's next chat opens with (item 1037): the parent's
/// keyword and the series' next number — N+1, or past it when a later chat
/// of the series already exists (two hand-offs from one chat). `None` when
/// the parent is in no thread or its title is not a series name; the next
/// chat then starts untitled, as before. `siblings` are the titles of the
/// thread's other chats (empty when they could not be listed).
pub fn handoff_title(parent: &Session, siblings: &[String]) -> Option<String> {
    parent.thread()?;
    let title = parent.title()?;
    if !is_series_in(title, siblings.iter().map(String::as_str)) {
        return None;
    }
    let p = parse(title)?;
    let next = next_number(
        siblings
            .iter()
            .map(String::as_str)
            .chain(std::iter::once(title)),
        &p.keyword,
    );
    Some(format(&p.keyword, next.max(p.number + 1), None))
}

/// The thread's name as a keyword when no series exists to join: its
/// `# Thread:` name, or its slug's words ("proof-of-concept" →
/// "Proof of Concept"), cut to a keyword's length.
pub fn keyword_from_thread(name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| c == '-' || c == '_' || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .enumerate()
        .map(|(i, w)| {
            let small = matches!(
                w,
                "of" | "and" | "the" | "a" | "an" | "in" | "on" | "for" | "to"
            );
            if i > 0 && small {
                w.to_string()
            } else {
                let mut c = w.chars();
                match c.next() {
                    Some(f) => f.to_uppercase().chain(c).collect(),
                    None => String::new(),
                }
            }
        })
        .collect();
    cut_words(&words.join(" "), KEYWORD_WORDS, KEYWORD_CHARS)
}

fn cut_words(text: &str, words: usize, chars: usize) -> String {
    let mut out = String::new();
    for w in text.split_whitespace().take(words) {
        let next = if out.is_empty() {
            w.chars().count()
        } else {
            out.chars().count() + 1 + w.chars().count()
        };
        if next > chars {
            if out.is_empty() {
                out = w.chars().take(chars).collect();
            }
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out.trim_end_matches(['.', ':', ';', ',', '-']).to_string()
}

/// A description fit for the parentheses: cleaned like a title, no
/// parentheses of its own, cut to a few words.
pub fn clean_desc(raw: &str) -> String {
    let t = chat_name::clean_title(raw).replace(['(', ')'], "");
    cut_words(&t, DESC_WORDS, DESC_CHARS)
}

/// A keyword from the namer: cleaned, a trailing number it added dropped
/// ("Stuart POC 4" → "Stuart POC"), cut to a keyword's length.
pub fn clean_keyword(raw: &str) -> String {
    let t = chat_name::clean_title(raw).replace(['(', ')', '|'], "");
    let t = match parse(&t) {
        Some(p) => p.keyword,
        None => t,
    };
    cut_words(&t, KEYWORD_WORDS, KEYWORD_CHARS)
}

/// The namer's message for a chat in a thread. `current` is the chat's
/// title when the naming was planned: a series name keeps its keyword and
/// number and the namer writes only the description; anything else is
/// shown the thread's series and picks one or starts its own.
pub fn thread_message(
    pass: NamingPass,
    exchanges: &[Exchange],
    current: Option<&str>,
    siblings: &[String],
    thread_name: &str,
) -> String {
    let body = chat_name::pass_body(pass, exchanges);
    let whole = match pass {
        NamingPass::First => "",
        NamingPass::Refine => {
            " Judge from all of it: say what it has turned out to do, not only how it started."
        }
    };
    let named = current.filter(|c| is_series_in(c, siblings.iter().map(String::as_str)));
    if let Some(p) = named.and_then(parse) {
        let name = format(&p.keyword, p.number, None);
        return format!(
            "The conversation below is \"{name}\" in a series of saved chats. Say in 2 to 5 \
             words what this chat did, for the parentheses after its name, using the user's own \
             words where they gave any.{whole} Reply with the words by themselves: no name, no \
             number, no parentheses, no quotes, no preamble.\n\n<conversation>\n{body}</conversation>\n"
        );
    }
    let series = series_of(siblings.iter().map(String::as_str));
    let listed = if series.is_empty() {
        "  (none yet)\n".to_string()
    } else {
        series
            .iter()
            .map(|s| format!("  - {} (latest: \"{}\")\n", s.keyword, s.last_title))
            .collect()
    };
    format!(
        "The conversation below is one chat in a research thread called \"{thread_name}\". Chats \
         in the thread are named \"<series> <number> (<what it did>)\", for example \"Stuart POC 4 \
         (Hertz demo check)\". A series is the run of chats serving one purpose; a chat serving a \
         different purpose starts its own series.\n\nThe thread's series so far:\n{listed}\nReply \
         with one line: the series this chat continues, or a new 1 to 3 word series name if it \
         serves a different purpose, then \" | \", then 2 to 5 words on what this chat did, using \
         the user's own words where they gave any.{whole} For example: Stuart POC | Hertz demo \
         check. No number, no quotes, no preamble.\n\n<conversation>\n{body}</conversation>\n"
    )
}

/// The title a thread naming writes, from the namer's raw answer. `current`
/// is the title it was planned from (see [`thread_message`]); `siblings`
/// the thread's other chats' titles, read again now so the number is the
/// next one when it lands. `None` when the answer is unusable.
pub fn thread_result(
    raw: &str,
    current: Option<&str>,
    siblings: &[String],
    thread_name: &str,
) -> Option<String> {
    let line = raw.lines().find(|l| !l.trim().is_empty())?;
    let (kw_part, desc_part) = match line.split_once('|') {
        Some((k, d)) => (Some(k), d),
        None => (None, line),
    };
    let desc = clean_desc(desc_part);
    let named = current.filter(|c| is_series_in(c, siblings.iter().map(String::as_str)));
    if let Some(p) = named.and_then(parse) {
        if desc.is_empty() {
            return None;
        }
        return Some(format(&p.keyword, p.number, Some(&desc)));
    }
    let series = series_of(siblings.iter().map(String::as_str));
    let asked = kw_part.map(clean_keyword).filter(|k| !k.is_empty());
    let keyword = match asked {
        Some(k) => series
            .iter()
            .find(|s| same_keyword(&s.keyword, &k))
            .map(|s| s.keyword.clone())
            .unwrap_or(k),
        None if series.len() == 1 => series[0].keyword.clone(),
        None => keyword_from_thread(thread_name),
    };
    if keyword.is_empty() {
        return None;
    }
    let n = next_number(siblings.iter().map(String::as_str), &keyword);
    Some(format(
        &keyword,
        n,
        (!desc.is_empty()).then_some(desc.as_str()),
    ))
}

/// One chat of a thread, as the rename offer reads it.
#[derive(Debug, Clone)]
pub struct OfferChat {
    pub id: String,
    pub title: Option<String>,
    pub state: TitleState,
    pub created: DateTime<Utc>,
}

impl OfferChat {
    pub fn of(session: &Session) -> Self {
        let created = session
            .events()
            .iter()
            .find_map(|e| match e {
                nightloom_core::SessionEvent::SessionCreated { at, .. } => Some(*at),
                _ => None,
            })
            .unwrap_or_else(Utc::now);
        Self {
            id: session.id.clone(),
            title: session.title().map(String::from),
            state: chat_name::title_state(session),
            created,
        }
    }
}

/// A thread chat as the sessions listing gives it — no log read (review
/// 2026-11-28, finding 5).
#[derive(Debug, Clone)]
pub struct Listed {
    pub id: String,
    pub title: Option<String>,
    pub modified: DateTime<Utc>,
}

/// The thread's chats for [`rename_offer`], reading a chat's log only when
/// its listed title could be offered (a title that is not yet a series
/// name): `read(i)` loads `listed[i]`. Every other chat — untitled, or
/// already a series name — is never offered, whoever wrote its title, so it
/// stands in from the listing alone, its title kept for the numbering. A
/// chat whose log cannot be read is left out.
pub fn offer_chats(
    listed: &[Listed],
    mut read: impl FnMut(usize) -> Option<OfferChat>,
) -> Vec<OfferChat> {
    let mut out = Vec::new();
    for (i, l) in listed.iter().enumerate() {
        let candidate = l.title.as_deref().is_some_and(|t| {
            let others = listed
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .filter_map(|(_, o)| o.title.as_deref());
            !is_series_in(t, others)
        });
        if candidate {
            if let Some(c) = read(i) {
                out.push(c);
            }
        } else {
            out.push(OfferChat {
                id: l.id.clone(),
                title: l.title.clone(),
                state: TitleState::Default,
                created: l.modified,
            });
        }
    }
    out
}

/// One rename: `from` is the title it was offered against, so a chat
/// renamed since is skipped ([`may_retitle`]); undo is the same rename with
/// the two swapped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rename {
    pub id: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    /// The keyword the new names use; he may edit it and ask again.
    pub keyword: String,
    pub renames: Vec<Rename>,
}

/// The one-time rename offer for a thread (item 1037): every chat the namer
/// named (`TitleState::Model`) whose title is not yet a series name, oldest
/// first, as `<keyword> <next> (<old title, shortened>)`. Never a title he
/// typed, never an untitled chat (nothing named to undo to). The keyword is
/// `keyword` when given, else the thread's most-used series keyword, else
/// the thread's name.
pub fn rename_offer(chats: &[OfferChat], thread_name: &str, keyword: Option<&str>) -> Offer {
    let titles: Vec<&str> = chats.iter().filter_map(|c| c.title.as_deref()).collect();
    let keyword = keyword
        .map(clean_keyword)
        .filter(|k| !k.is_empty())
        .or_else(|| {
            series_of(titles.iter().copied())
                .into_iter()
                .max_by_key(|s| (s.count, s.last))
                .map(|s| s.keyword)
        })
        .unwrap_or_else(|| keyword_from_thread(thread_name));
    let mut todo: Vec<&OfferChat> = chats
        .iter()
        .filter(|c| c.state == TitleState::Model)
        .filter(|c| {
            c.title.as_deref().is_some_and(|t| {
                let others = chats
                    .iter()
                    .filter(|o| o.id != c.id)
                    .filter_map(|o| o.title.as_deref());
                !is_series_in(t, others)
            })
        })
        .collect();
    todo.sort_by_key(|c| c.created);
    let mut n = next_number(titles.iter().copied(), &keyword);
    let renames = todo
        .into_iter()
        .map(|c| {
            let from = c.title.clone().unwrap_or_default();
            let desc = clean_desc(&from);
            let to = format(&keyword, n, (!desc.is_empty()).then_some(desc.as_str()));
            n += 1;
            Rename {
                id: c.id.clone(),
                from,
                to,
            }
        })
        .collect();
    Offer { keyword, renames }
}

/// Whether a rename (or its undo) may be written to `session`: the title is
/// still the one it was offered against and still the namer's — so a name
/// he typed since is never overwritten.
pub fn may_retitle(session: &Session, from: &str) -> bool {
    chat_name::title_state(session) == TitleState::Model && session.title() == Some(from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nightloom_core::{ContentBlock, TitleBy, Usage};

    fn reply(s: &mut Session, asked: &str, said: &str) {
        s.record_user(asked);
        s.record_assistant(
            "haiku",
            vec![ContentBlock::Text { text: said.into() }],
            Some("end_turn".into()),
            Usage::default(),
        );
    }

    fn in_thread(title: &str, by: TitleBy) -> Session {
        let mut s = Session::new();
        s.record_thread(Some("proof-of-concept".into()));
        reply(&mut s, "check the Hertz demo", "done");
        s.record_title_by(title, by);
        s
    }

    #[test]
    fn a_series_name_is_read_with_and_without_its_description() {
        let p = parse("Stuart POC 4 (Hertz demo check)").unwrap();
        assert_eq!(
            (p.keyword.as_str(), p.number, p.desc.as_deref()),
            ("Stuart POC", 4, Some("Hertz demo check"))
        );
        let q = parse("Stuart 9").unwrap();
        assert_eq!((q.keyword.as_str(), q.number, q.desc), ("Stuart", 9, None));
        assert_eq!(parse("Stuart 9 (Deep Thoughts)").unwrap().number, 9);
        for not in [
            "Sourdough starter basics",
            "Lecture 4 & 5",
            "Q3 2026",
            "42",
            "Chapter 0",
            "Top 10 tips",
        ] {
            assert_eq!(parse(not), None, "{not}");
        }
        assert_eq!(format("Stuart POC", 4, Some("x")), "Stuart POC 4 (x)");
        assert_eq!(format("Stuart POC", 4, None), "Stuart POC 4");
    }

    #[test]
    fn the_next_number_skips_a_gap_and_counts_each_series_on_its_own() {
        let t = [
            "Stuart POC 1 (a)",
            "Stuart POC 2 (b)",
            "stuart poc 5",
            "Hertz Demo 1 (c)",
            "Sourdough",
        ];
        assert_eq!(next_number(t, "Stuart POC"), 6);
        assert_eq!(next_number(t, "Hertz demo"), 2);
        assert_eq!(next_number(t, "Brand new"), 1);
        let s = series_of(t);
        assert_eq!(s.len(), 2);
        assert_eq!(
            (s[0].last, s[0].count, s[0].keyword.as_str()),
            (5, 3, "stuart poc")
        );
    }

    /// The spec's check: a hand-off of "Stuart POC 3 (x)" names the next
    /// chat "Stuart POC 4" at once.
    #[test]
    fn a_hand_off_takes_the_keyword_and_the_next_number() {
        let parent = in_thread("Stuart POC 3 (x)", TitleBy::Model);
        assert_eq!(handoff_title(&parent, &[]).as_deref(), Some("Stuart POC 4"));
        // Past a later chat of the series (a second hand-off from 3).
        let sib = vec!["Stuart POC 4 (y)".to_string(), "Hertz Demo 7".to_string()];
        assert_eq!(
            handoff_title(&parent, &sib).as_deref(),
            Some("Stuart POC 5")
        );
        // His own series name continues too.
        let his = in_thread("Stuart 9 (Deep Thoughts)", TitleBy::User);
        assert_eq!(handoff_title(&his, &[]).as_deref(), Some("Stuart 10"));
        // No series name, or no thread: nothing (today's untitled start).
        let plain = in_thread("Sourdough starter basics", TitleBy::Model);
        assert_eq!(handoff_title(&plain, &[]), None);
        let mut loose = Session::new();
        reply(&mut loose, "q", "a");
        loose.record_title_by("Stuart POC 3 (x)", TitleBy::Model);
        assert_eq!(handoff_title(&loose, &[]), None);
    }

    #[test]
    fn a_new_chat_joins_the_series_it_names_or_starts_its_own() {
        let sib = vec![
            "Stuart POC 1 (scope)".to_string(),
            "Stuart POC 3 (Hertz demo check)".to_string(),
            "Hertz Demo 1 (fleet)".to_string(),
        ];
        let r = |raw: &str| thread_result(raw, None, &sib, "proof-of-concept");
        assert_eq!(
            r("stuart poc | WPE investor scope").as_deref(),
            Some("Stuart POC 4 (WPE investor scope)")
        );
        assert_eq!(
            r("Hertz Demo 2 | fleet numbers").as_deref(),
            Some("Hertz Demo 2 (fleet numbers)")
        );
        assert_eq!(
            r("\"Pricing Model | first cut\"").as_deref(),
            Some("Pricing Model 1 (first cut)")
        );
        // No series given and two to pick from: the thread's name.
        assert_eq!(
            r("fleet numbers").as_deref(),
            Some("Proof of Concept 1 (fleet numbers)")
        );
        assert_eq!(r("  \n"), None);
        let one = vec!["Stuart POC 2 (scope)".to_string()];
        assert_eq!(
            thread_result("fleet numbers", None, &one, "x").as_deref(),
            Some("Stuart POC 3 (fleet numbers)")
        );
    }

    #[test]
    fn a_named_series_chat_gets_only_its_description_written() {
        let sib = vec!["Stuart POC 9 (wrap-up)".to_string()];
        let cur = Some("Stuart POC 4");
        assert_eq!(
            thread_result("Hertz demo check.", cur, &sib, "t").as_deref(),
            Some("Stuart POC 4 (Hertz demo check)")
        );
        assert_eq!(
            thread_result("Stuart POC | Hertz demo check", cur, &sib, "t").as_deref(),
            Some("Stuart POC 4 (Hertz demo check)")
        );
        let refined = thread_result(
            "fleet numbers",
            Some("Stuart POC 4 (Hertz demo check)"),
            &sib,
            "t",
        );
        assert_eq!(refined.as_deref(), Some("Stuart POC 4 (fleet numbers)"));
        let ex = vec![Exchange {
            asked: "q".into(),
            replied: "a".into(),
            answered: true,
        }];
        let m = thread_message(NamingPass::First, &ex, cur, &sib, "t");
        assert!(m.contains("\"Stuart POC 4\""), "{m}");
        assert!(!m.contains(" | "), "{m}");
        let n = thread_message(NamingPass::First, &ex, None, &sib, "proof-of-concept");
        assert!(
            n.contains("Stuart POC (latest: \"Stuart POC 9 (wrap-up)\")"),
            "{n}"
        );
        assert!(n.contains("User: q"), "{n}");
    }

    /// Review 2026-11-28, finding 5: only a chat whose title could be
    /// offered is read; the offer is the same as from every log.
    #[test]
    fn the_offer_reads_only_the_chats_it_could_rename() {
        let at = |d| chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 11, d, 9, 0, 0).unwrap();
        let listed = vec![
            Listed {
                id: "a".into(),
                title: Some("WPE investor scope".into()),
                modified: at(2),
            },
            Listed {
                id: "s".into(),
                title: Some("Stuart POC 1 (scope)".into()),
                modified: at(1),
            },
            Listed {
                id: "u".into(),
                title: None,
                modified: at(3),
            },
            Listed {
                id: "h".into(),
                title: Some("Typed by him".into()),
                modified: at(4),
            },
        ];
        let mut read = Vec::new();
        let chats = offer_chats(&listed, |i| {
            read.push(listed[i].id.clone());
            let state = if listed[i].id == "h" {
                TitleState::His
            } else {
                TitleState::Model
            };
            Some(chat(&listed[i].id, listed[i].title.as_deref(), state, 2))
        });
        assert_eq!(read, vec!["a", "h"]);
        let o = rename_offer(&chats, "t", None);
        let got: Vec<&str> = o.renames.iter().map(|r| r.to.as_str()).collect();
        assert_eq!(got, vec!["Stuart POC 2 (WPE investor scope)"]);
    }

    /// Review 2026-11-28, nit 9: a lone "Python 3" or "Top 10" is a plain
    /// name — not continued by a hand-off, offered for renaming, never
    /// shown as a series — until another chat shares its keyword.
    #[test]
    fn a_lone_number_title_is_a_name_not_a_series() {
        assert!(!is_series_in("Top 10", ["Sourdough"]));
        assert!(!is_series_in("Python 3", Vec::<&str>::new()));
        assert!(is_series_in("Python 3", ["Python 2"]));
        assert!(is_series_in("Stuart POC 4 (x)", Vec::<&str>::new()));
        let top = in_thread("Top 10", TitleBy::Model);
        assert_eq!(handoff_title(&top, &["Sourdough".to_string()]), None);
        assert!(series_of(["Top 10", "iOS 18", "Stuart POC 1 (a)"]).len() == 1);
        let chats = vec![
            chat("p", Some("Python 3"), TitleState::Model, 1),
            chat("s", Some("Stuart POC 1 (a)"), TitleState::Model, 2),
        ];
        let o = rename_offer(&chats, "t", None);
        assert_eq!(o.renames.len(), 1);
        assert_eq!(o.renames[0].to, "Stuart POC 2 (Python 3)");
        // A lone one is a plain name to the namer too: shown the series.
        let m = thread_message(NamingPass::First, &[], Some("Top 10"), &[], "t");
        assert!(m.contains(" | "), "{m}");
    }

    #[test]
    fn the_thread_name_reads_as_a_keyword() {
        assert_eq!(keyword_from_thread("proof-of-concept"), "Proof of Concept");
        assert_eq!(keyword_from_thread("Recruitment"), "Recruitment");
        assert_eq!(clean_keyword("Stuart POC 4"), "Stuart POC");
    }

    fn chat(id: &str, title: Option<&str>, state: TitleState, day: u32) -> OfferChat {
        OfferChat {
            id: id.into(),
            title: title.map(String::from),
            state,
            created: chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 11, day, 9, 0, 0).unwrap(),
        }
    }

    /// The spec's check: the offer lists only auto-named chats.
    #[test]
    fn the_rename_offer_lists_only_the_namers_chats_oldest_first() {
        let chats = vec![
            chat("c", Some("Hertz demo check"), TitleState::Model, 3),
            chat("his", Some("My own name"), TitleState::His, 1),
            chat("a", Some("WPE investor scope"), TitleState::Model, 2),
            chat("done", Some("Stuart POC 2 (scope)"), TitleState::Model, 1),
            chat("untitled", None, TitleState::Default, 4),
            chat("typed", Some("Stuart POC 1"), TitleState::His, 1),
        ];
        let o = rename_offer(&chats, "proof-of-concept", None);
        assert_eq!(o.keyword, "Stuart POC");
        let got: Vec<(&str, &str)> = o
            .renames
            .iter()
            .map(|r| (r.id.as_str(), r.to.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("a", "Stuart POC 3 (WPE investor scope)"),
                ("c", "Stuart POC 4 (Hertz demo check)")
            ]
        );
        assert_eq!(o.renames[0].from, "WPE investor scope");
        // An edited keyword, and a thread with no series yet.
        let k = rename_offer(&chats, "proof-of-concept", Some("Hertz"));
        assert_eq!(k.renames[0].to, "Hertz 1 (WPE investor scope)");
        let fresh = vec![chat("x", Some("Club budget"), TitleState::Model, 1)];
        assert_eq!(
            rename_offer(&fresh, "club-research", None).renames[0].to,
            "Club Research 1 (Club budget)"
        );
    }

    /// The spec's check: a hand-typed title is never renamed — not by the
    /// offer's write, not by the namer.
    #[test]
    fn a_hand_typed_title_is_never_renamed() {
        let mut his = in_thread("Sourdough", TitleBy::User);
        assert!(!may_retitle(&his, "Sourdough"));
        assert_eq!(chat_name::plan(&his), None);
        reply(&mut his, "more", "yes");
        reply(&mut his, "more", "yes");
        reply(&mut his, "more", "yes");
        assert_eq!(chat_name::plan(&his), None, "not even at the refinement");
        let model = in_thread("Sourdough", TitleBy::Model);
        assert!(may_retitle(&model, "Sourdough"));
        assert!(!may_retitle(&model, "Something else"));
    }
}
