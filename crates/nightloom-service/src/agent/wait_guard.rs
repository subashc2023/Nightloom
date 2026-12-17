//! A long wait never holds his messages (nightshift item 1333, 2026-12-16).
//!
//! His words: a model that waits nine minutes in a foreground Bash call
//! holds every message he sends for those nine minutes — the CLI takes a
//! queued message only at the turn's next step, after the tool returns.
//! Measured on CLI 2.1.351 (nightshift `1333-report-2026-12-16.md`, Haiku):
//! a message sent 3 s into a foreground `sleep 30` was taken 28.7 s later;
//! the same message sent while a `run_in_background` sleep ran was taken in
//! 0.04 s, and the CLI woke the model on its own when the sleep ended.
//!
//! So the brief's hook — the one entry that sees every call in every
//! position ([`super::brief::BRIEF_MATCHER`]) — refuses a main thread's
//! foreground Bash call that is plainly a long wait, in words that tell the
//! model to run it again in the background: a `sleep` of a minute or more,
//! or a wait or poll shape (a `sleep` of any length, an `until`/`while`
//! loop, `wait`, `tail -f`, `watch`) under a timeout of two minutes or
//! more. A long build or test is not caught: nothing in its text says how
//! long it runs, and the engine note's rule ([`crate::prompt::BACKGROUND_WAIT_NOTE`])
//! covers it. A subagent's call is never refused: no message of his waits
//! on a subagent's step, and a subagent that ended its turn on a background
//! task would return before the result.
//!
//! A string match, not a shell parser: text inside quotes is skipped (an
//! `sh -c '…' &` or a commit message naming `sleep 600` is no wait here),
//! and a segment sent to the background with `&` does not count.

use serde_json::Value;

/// A foreground `sleep` this long or longer is refused, whatever the timeout.
pub const LONG_SLEEP_SECS: f64 = 60.0;

/// A wait or poll shape under a timeout this long or longer is refused.
pub const LONG_TIMEOUT_MS: u64 = 120_000;

/// What the model reads instead of the call's output.
pub const REFUSED: &str = "Not run: a foreground wait this long holds the user's messages until it \
     returns — a message they send now could not reach you for minutes. Run the same command again \
     with run_in_background: true (you are told when it ends), then end your turn or go on with \
     other work, and act on the result when the notification comes. Waits under a minute may stay \
     in the foreground; do not shorten this one only to get past this check.";

/// Whether a Bash call's input is a long wait in the foreground.
pub fn holds_messages(tool_input: &Value) -> bool {
    if tool_input
        .get("run_in_background")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return false;
    }
    let Some(command) = tool_input.get("command").and_then(Value::as_str) else {
        return false;
    };
    let timeout = tool_input
        .get("timeout")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let shape = shape_of(command);
    shape.longest_sleep >= LONG_SLEEP_SECS || (timeout >= LONG_TIMEOUT_MS && shape.polls)
}

#[derive(Debug, Default, PartialEq)]
struct Shape {
    /// The longest foreground `sleep`, in seconds.
    longest_sleep: f64,
    /// Any foreground wait or poll: a sleep, a loop, `wait`, `tail -f`, `watch`.
    polls: bool,
}

/// The command with quoted text taken out (a quote's contents are not this
/// shell's words).
fn unquoted(command: &str) -> String {
    let mut out = String::with_capacity(command.len());
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in command.chars() {
        if escaped {
            escaped = false;
            if quote.is_none() {
                out.push(c);
            }
            continue;
        }
        match quote {
            Some(q) => {
                if c == '\\' && q == '"' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                    out.push(' ');
                }
            }
            None => match c {
                '\\' => escaped = true,
                '\'' | '"' => quote = Some(c),
                _ => out.push(c),
            },
        }
    }
    out
}

/// The command's segments, each with whether a lone `&` sent it to the
/// background.
fn segments(command: &str) -> Vec<(String, bool)> {
    let chars: Vec<char> = command.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            '&' if next == Some('&') => {
                out.push((std::mem::take(&mut cur), false));
                i += 2;
                continue;
            }
            '&' if next == Some('>') || (i > 0 && chars[i - 1] == '>') => cur.push(c),
            '&' => out.push((std::mem::take(&mut cur), true)),
            '|' if next == Some('|') => {
                out.push((std::mem::take(&mut cur), false));
                i += 2;
                continue;
            }
            ';' | '|' | '\n' => out.push((std::mem::take(&mut cur), false)),
            _ => cur.push(c),
        }
        i += 1;
    }
    out.push((cur, false));
    out
}

/// Seconds in a `sleep` argument (`30`, `1.5`, `5m`, `2h`, `1d`); `None`
/// for a word that is not one.
fn seconds(word: &str) -> Option<f64> {
    let (num, mult) = match word.chars().last()? {
        's' => (&word[..word.len() - 1], 1.0),
        'm' => (&word[..word.len() - 1], 60.0),
        'h' => (&word[..word.len() - 1], 3600.0),
        'd' => (&word[..word.len() - 1], 86_400.0),
        _ => (word, 1.0),
    };
    num.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(|n| n * mult)
}

fn shape_of(command: &str) -> Shape {
    let segs = segments(&unquoted(command));
    // A loop or group sent whole to the background (`done &`, `) &`).
    let whole_bg = segs.iter().any(|(s, bg)| {
        *bg && matches!(s.split_whitespace().next(), Some("done" | ")" | "}" | "fi"))
    });
    if whole_bg {
        return Shape::default();
    }
    let mut shape = Shape::default();
    for (seg, bg) in &segs {
        if *bg {
            continue;
        }
        let mut words: Vec<&str> = seg
            .split_whitespace()
            .flat_map(|w| {
                // `(sleep` and `{` lead a group: the word after counts.
                let w = w.trim_start_matches(['(', '{']);
                (!w.is_empty()).then_some(w)
            })
            .collect();
        while let Some(first) = words.first() {
            match *first {
                "until" | "while" => {
                    shape.polls = true;
                    words.remove(0);
                }
                "do" | "then" | "else" | "!" | "time" | "command" | "exec" => {
                    words.remove(0);
                }
                _ => break,
            }
        }
        match words.first().copied() {
            Some("sleep") => {
                let secs: f64 = words[1..].iter().map_while(|w| seconds(w)).sum();
                shape.polls = true;
                if secs > shape.longest_sleep {
                    shape.longest_sleep = secs;
                }
            }
            Some("wait" | "watch") => shape.polls = true,
            Some("tail")
                if words.iter().any(|w| {
                    matches!(*w, "-f" | "-F" | "--follow") || w.starts_with("--follow=")
                }) =>
            {
                shape.polls = true
            }
            _ => {}
        }
    }
    shape
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn holds(command: &str, timeout: Option<u64>) -> bool {
        let mut input = json!({ "command": command });
        if let Some(t) = timeout {
            input["timeout"] = t.into();
        }
        holds_messages(&input)
    }

    #[test]
    fn a_long_sleep_is_refused_in_any_form() {
        assert!(holds("sleep 540", None));
        assert!(holds("sleep 60", None));
        assert!(holds("sleep 9m", None));
        assert!(holds("sleep 1.5h", None));
        assert!(holds("sleep 30 30", None), "sleep sums its arguments");
        assert!(holds("cd app && sleep 300 && tail -5 build.log", None));
        assert!(holds("do_thing; (sleep 120; echo hi)", None));
    }

    #[test]
    fn a_short_sleep_stays_in_the_foreground() {
        assert!(!holds("sleep 5", None));
        assert!(!holds("sleep 59", None));
        assert!(!holds("sleep 2 && curl -s localhost:5173", None));
        assert!(
            !holds("sleep 30", Some(60_000)),
            "a wait under two minutes' timeout"
        );
    }

    #[test]
    fn a_poll_under_a_long_timeout_is_refused() {
        assert!(holds(
            "until grep -q 'built' roll.log; do sleep 15; done",
            Some(600_000)
        ));
        assert!(holds(
            "while ! test -f done.txt; do sleep 5; done",
            Some(300_000)
        ));
        assert!(holds("tail -f server.log", Some(120_000)));
        assert!(holds("./start.sh & wait", Some(600_000)));
        assert!(holds("sleep 30 && cat out", Some(180_000)));
    }

    #[test]
    fn the_same_poll_under_the_default_timeout_passes() {
        assert!(!holds(
            "until grep -q 'built' roll.log; do sleep 15; done",
            None
        ));
        assert!(!holds("tail -f server.log", Some(60_000)));
    }

    #[test]
    fn a_long_build_is_left_to_the_note() {
        assert!(!holds("cargo build --release", Some(600_000)));
        assert!(!holds("npm test -- --maxWorkers=1", Some(600_000)));
        assert!(!holds("tail -50 build.log", Some(600_000)));
    }

    #[test]
    fn a_wait_already_in_the_background_passes() {
        assert!(!holds_messages(
            &json!({ "command": "sleep 600", "run_in_background": true })
        ));
        assert!(!holds("sleep 600 &", None));
        assert!(!holds("nohup sh -c 'sleep 600; make' > log 2>&1 &", None));
        assert!(!holds(
            "until test -f x; do sleep 60; done &",
            Some(600_000)
        ));
        assert!(!holds("make > log 2>&1 & echo started", None));
    }

    #[test]
    fn quoted_text_is_not_a_command() {
        assert!(!holds("git commit -m 'wait: sleep 600 in the loop'", None));
        assert!(!holds("echo \"sleep 300\"", None));
        assert!(!holds("grep -n 'while true; do sleep 90' notes.md", None));
    }

    #[test]
    fn redirects_are_not_backgrounding() {
        assert!(holds("sleep 120 &> /dev/null", None));
        assert!(holds("sleep 120 >&2", None));
    }

    #[test]
    fn no_command_or_other_input_passes() {
        assert!(!holds_messages(&json!({})));
        assert!(!holds_messages(&json!({ "command": 5 })));
        assert!(!holds("", Some(600_000)));
    }
}
