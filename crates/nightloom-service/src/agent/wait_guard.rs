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

/// Item 1362: the Claude Code timer tools that live only inside the CLI's
/// process. Measured on CLI 2.1.353 (nightshift `1362-report-2026-12-19.md`,
/// Haiku): a `ScheduleWakeup` of 60 s fired at 121 s while the stdin stayed
/// open, but Nightloom closes the stdin at a reply's `result` when nothing
/// it tracks runs (a wakeup is no background task: the CLI lists none), and
/// the process exited 0.75 s later — the wakeup was gone, compaction or
/// not. `CronCreate`'s session jobs live in the same process. A background
/// command, a `Monitor` (a `local_bash` task) and a background subagent do
/// keep the process — and the turn — open, so they are not refused.
pub const TIMER_TOOLS: [&str; 2] = ["ScheduleWakeup", "CronCreate"];

/// What the model reads instead of a timer tool's result (item 1362).
pub const TIMER_REFUSED: &str = "Not run: ScheduleWakeup and CronCreate end with the turn here — \
     Nightloom closes this session when your reply ends, so the timer would never fire. To be woken \
     later, end your reply with a line of its own: <continue-later at=\"+30m\">what to do next, in a \
     sentence</continue-later> (`at`: a delay such as +45m or +2h, a clock time HH:MM, `reset` or \
     `weekly`); Nightloom then sends this chat a message at that time, and it survives a compaction \
     and a relaunch. To wait on a command instead, run it with run_in_background: true (or a Monitor) \
     and you are woken when it ends. A subagent: say in your report what should happen later and \
     when, for the main agent to schedule.";

/// Whether a call to `tool_name` is a timer tool that dies with the turn.
pub fn dies_with_turn(tool_name: &str) -> bool {
    TIMER_TOOLS.contains(&tool_name)
}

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
    /// Any foreground wait or poll: a sleep, a loop that polls, `wait`,
    /// `tail -f`, `watch`.
    polls: bool,
}

/// A heredoc's delimiter after `<<` / `<<-` at `i` (the index just past
/// the operator), and the index past it. Quoted (`'EOF'`, `"EOF"`) or bare.
fn heredoc_delimiter(chars: &[char], mut i: usize) -> Option<(String, usize)> {
    if chars.get(i) == Some(&'-') {
        i += 1;
    }
    while chars.get(i).is_some_and(|c| *c == ' ' || *c == '\t') {
        i += 1;
    }
    let mut word = String::new();
    while let Some(&c) = chars.get(i) {
        match c {
            '\'' | '"' => {
                i += 1;
                while let Some(&q) = chars.get(i) {
                    i += 1;
                    if q == c {
                        break;
                    }
                    word.push(q);
                }
            }
            '\\' => {
                i += 1;
            }
            c if c.is_whitespace() || ";&|()<>".contains(c) => break,
            c => {
                word.push(c);
                i += 1;
            }
        }
    }
    (!word.is_empty()).then_some((word, i))
}

/// The command with quoted text and heredoc bodies taken out (neither is
/// this shell's words; review of 1333: `cat > poll.sh <<'EOF'` with a
/// `sleep 300` body runs no sleep).
fn unquoted(command: &str) -> String {
    let chars: Vec<char> = command.chars().collect();
    let mut out = String::with_capacity(command.len());
    let mut quote: Option<char> = None;
    let mut pending: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some(q) => {
                if c == '\\' && q == '"' {
                    i += 1;
                } else if c == q {
                    quote = None;
                    out.push(' ');
                }
            }
            None => match c {
                '\\' => {
                    if let Some(&n) = chars.get(i + 1) {
                        out.push(n);
                    }
                    i += 1;
                }
                '\'' | '"' => quote = Some(c),
                '<' if chars.get(i + 1) == Some(&'<')
                    && chars.get(i + 2) != Some(&'<')
                    && (i == 0 || chars[i - 1] != '<') =>
                {
                    if let Some((word, next)) = heredoc_delimiter(&chars, i + 2) {
                        pending.push(word);
                        out.push(' ');
                        i = next;
                        continue;
                    }
                    out.push(c);
                }
                '\n' if !pending.is_empty() => {
                    out.push('\n');
                    // Skip each body, in order, through its delimiter line.
                    let mut j = i + 1;
                    for word in std::mem::take(&mut pending) {
                        loop {
                            if j >= chars.len() {
                                break;
                            }
                            let end = chars[j..]
                                .iter()
                                .position(|c| *c == '\n')
                                .map_or(chars.len(), |p| j + p);
                            let line: String = chars[j..end].iter().collect();
                            j = end + 1;
                            if line.trim() == word {
                                break;
                            }
                        }
                    }
                    i = j;
                    continue;
                }
                _ => out.push(c),
            },
        }
        i += 1;
    }
    out
}

/// A token of the unquoted command.
#[derive(Debug, PartialEq)]
enum Tok {
    Word(String),
    /// `&&`, `||` or `|`: the and-or list goes on.
    Join,
    /// `;` or a newline: the list ends in the foreground.
    End,
    /// A lone `&`: the list ends in the background.
    Bg,
    Open,
    Close,
}

fn tokens(command: &str) -> Vec<Tok> {
    let chars: Vec<char> = command.chars().collect();
    let mut out = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut Vec<Tok>| {
        if !word.is_empty() {
            out.push(Tok::Word(std::mem::take(word)));
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            '&' if next == Some('&') => {
                flush(&mut word, &mut out);
                out.push(Tok::Join);
                i += 1;
            }
            // `&>`, `>&2`, `2>&1`: a redirect, not a background.
            '&' if next == Some('>') || (i > 0 && chars[i - 1] == '>') => word.push(c),
            '&' => {
                flush(&mut word, &mut out);
                out.push(Tok::Bg);
            }
            '|' => {
                flush(&mut word, &mut out);
                out.push(Tok::Join);
                if next == Some('|') {
                    i += 1;
                }
            }
            ';' | '\n' => {
                flush(&mut word, &mut out);
                out.push(Tok::End);
            }
            '(' => {
                flush(&mut word, &mut out);
                out.push(Tok::Open);
            }
            ')' => {
                flush(&mut word, &mut out);
                out.push(Tok::Close);
            }
            c if c.is_whitespace() => flush(&mut word, &mut out),
            _ => word.push(c),
        }
        i += 1;
    }
    flush(&mut word, &mut out);
    out
}

/// One simple command: its words, the top-level list it belongs to, and
/// whether it runs inside a `while`/`until` loop.
struct Cmd {
    words: Vec<String>,
    list: usize,
    in_loop: bool,
}

/// The commands, and which top-level lists a lone `&` sent to the
/// background — the whole and-or list or group, not only its last command
/// (review of 1333: `sleep 600 && make &`, `(sleep 600; make) &`).
fn commands(command: &str) -> (Vec<Cmd>, Vec<bool>) {
    let mut cmds: Vec<Cmd> = Vec::new();
    let mut bg = vec![false];
    let mut depth = 0usize;
    // The kind of each open block: true for a `while`/`until` loop.
    let mut blocks: Vec<bool> = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let mut at_start = true;
    // The word after `while`/`until` is its condition's command: a `read`
    // there walks a list, and the loop is no poll.
    let mut condition = false;
    fn push(cmds: &mut Vec<Cmd>, cur: &mut Vec<String>, list: usize, blocks: &[bool]) {
        if !cur.is_empty() {
            cmds.push(Cmd {
                words: std::mem::take(cur),
                list,
                in_loop: blocks.iter().any(|l| *l),
            });
        }
    }
    for tok in tokens(command) {
        let list = bg.len() - 1;
        match tok {
            Tok::Word(w) => {
                if std::mem::take(&mut condition)
                    && w == "read"
                    && let Some(l) = blocks.last_mut()
                {
                    *l = false;
                }
                if at_start {
                    match w.as_str() {
                        "while" | "until" => {
                            blocks.push(true);
                            depth += 1;
                            condition = true;
                            continue;
                        }
                        "if" | "for" | "case" | "select" | "{" => {
                            blocks.push(false);
                            depth += 1;
                            continue;
                        }
                        "done" | "fi" | "esac" | "}" => {
                            blocks.pop();
                            depth = depth.saturating_sub(1);
                            at_start = false;
                            continue;
                        }
                        "do" | "then" | "else" | "elif" | "!" | "time" | "command" | "exec" => {
                            continue;
                        }
                        _ => {}
                    }
                }
                at_start = false;
                cur.push(w);
            }
            Tok::Join => {
                push(&mut cmds, &mut cur, list, &blocks);
                at_start = true;
            }
            Tok::Open => {
                push(&mut cmds, &mut cur, list, &blocks);
                blocks.push(false);
                depth += 1;
                at_start = true;
            }
            Tok::Close => {
                push(&mut cmds, &mut cur, list, &blocks);
                blocks.pop();
                depth = depth.saturating_sub(1);
                at_start = false;
            }
            Tok::End | Tok::Bg => {
                push(&mut cmds, &mut cur, list, &blocks);
                at_start = true;
                if tok == Tok::Bg {
                    // Inside a group, `&` backgrounds only its own list —
                    // counted as the whole top-level list here, which errs
                    // toward passing the call.
                    bg[list] = true;
                }
                if depth == 0 {
                    bg.push(false);
                }
            }
        }
    }
    let list = bg.len() - 1;
    push(&mut cmds, &mut cur, list, &blocks);
    (cmds, bg)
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

/// Whether a command inside a loop is a poll's check (review of 1333): a
/// file test, a grep-style search, a process check. A `while read` loop
/// over a list is no wait.
fn polls_in_a_loop(words: &[String]) -> bool {
    let first = words[0].as_str();
    let file_test = |w: &String| matches!(w.as_str(), "-e" | "-f" | "-d" | "-s");
    match first {
        "test" | "[" | "[[" => words.iter().any(file_test),
        "grep" | "egrep" | "fgrep" | "rg" | "pgrep" => true,
        "kill" => words.get(1).is_some_and(|w| w == "-0"),
        _ => false,
    }
}

fn shape_of(command: &str) -> Shape {
    let (cmds, bg) = commands(&unquoted(command));
    let mut shape = Shape::default();
    for cmd in cmds.iter().filter(|c| !bg[c.list]) {
        let words = &cmd.words;
        match words[0].as_str() {
            "sleep" => {
                let secs: f64 = words[1..].iter().map_while(|w| seconds(w)).sum();
                shape.polls = true;
                if secs > shape.longest_sleep {
                    shape.longest_sleep = secs;
                }
            }
            "wait" | "watch" => shape.polls = true,
            "tail"
                if words.iter().any(|w| {
                    matches!(w.as_str(), "-f" | "-F" | "--follow") || w.starts_with("--follow=")
                }) =>
            {
                shape.polls = true
            }
            _ if cmd.in_loop && polls_in_a_loop(words) => shape.polls = true,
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

    /// Review of 1333, fix 1: a trailing lone `&` backgrounds the whole
    /// and-or list or group.
    #[test]
    fn a_list_or_group_sent_to_the_background_passes() {
        assert!(!holds("sleep 600 && make &", None));
        assert!(!holds("(sleep 600; make) &", None));
        assert!(!holds("{ sleep 120; echo hi; } &", None));
        assert!(!holds("sleep 600 || true &", Some(600_000)));
        // The next list after the `&` is the foreground's again.
        assert!(holds("(sleep 600; make) & sleep 120", None));
        assert!(holds("(sleep 600; make)", None));
        assert!(holds("{ sleep 120; echo hi; }", None));
    }

    /// Review of 1333, fix 2: a loop is a poll only when it checks
    /// something — a sleep, a file test, a grep-style search.
    #[test]
    fn a_loop_over_a_list_is_no_poll() {
        assert!(!holds(
            "while read l; do ./process \"$l\"; done < list.txt",
            Some(600_000)
        ));
        assert!(!holds(
            "for f in *.log; do gzip \"$f\"; done",
            Some(600_000)
        ));
        assert!(!holds(
            "while read l; do grep -c x \"$l\"; done < list.txt",
            Some(600_000)
        ));
        assert!(holds("until [ -e done.txt ]; do :; done", Some(600_000)));
        assert!(holds(
            "while ! grep -q ready server.log; do :; done",
            Some(300_000)
        ));
        assert!(holds("while kill -0 4242; do true; done", Some(300_000)));
        assert!(holds("while sleep 5; do date; done", Some(300_000)));
    }

    /// Review of 1333, fix 3: a heredoc's body is text, not commands.
    #[test]
    fn a_heredoc_body_is_not_a_command() {
        assert!(!holds("cat > poll.sh <<'EOF'\nsleep 300\nEOF", None));
        assert!(!holds(
            "cat > poll.sh <<EOF\nsleep 300\nEOF\nchmod +x poll.sh",
            None
        ));
        assert!(!holds("cat <<-\"END\" > p.sh\n\tsleep 300\n\tEND", None));
        // The command after the body is still read.
        assert!(holds("cat > p.sh <<'EOF'\necho hi\nEOF\nsleep 300", None));
        // A here-string is not a heredoc.
        assert!(holds("cat <<< hi; sleep 300", None));
    }

    #[test]
    fn no_command_or_other_input_passes() {
        assert!(!holds_messages(&json!({})));
        assert!(!holds_messages(&json!({ "command": 5 })));
        assert!(!holds("", Some(600_000)));
    }
}
