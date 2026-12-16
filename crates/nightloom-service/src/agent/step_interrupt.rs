//! Send now ends the running shell command itself (item 1322).
//!
//! Measured on CLI 2.1.349 (nightshift `notes/runner-design/2725-report-2026-12-16.md`):
//! a Send now pressed a few seconds into a Bash step does not cut it — the
//! CLI waits for the command to run to its end (15.4 s in run B, up to the
//! command's whole length). A SIGINT to the command at the cancel ended the
//! step at once ("Exit code 130", run C) and the new message was answered
//! normally, no hang.
//!
//! So when a Send now is promoted while a main-thread foreground Bash call
//! is open, Nightloom finds that call's shell among the chat's `claude`
//! process's descendants and interrupts its process group; one still alive
//! after [`TERM_AFTER`] gets SIGTERM. What it may signal, and nothing else:
//! a shell Claude Code started for a Bash tool call — `zsh -c`/`bash -c`
//! that sources its `shell-snapshots/snapshot-…` file and `eval`s the call's
//! own command text — and that shell's group. Never the `claude` process,
//! its MCP servers or the browser helper (none source a shell snapshot),
//! a background (`run_in_background`) shell or a subagent's call (their
//! command text is excluded; a text both foreground and excluded is left
//! alone), or anything outside the chat's tree.

use std::time::Duration;

/// How long a command has to end on SIGINT before it gets SIGTERM.
pub const TERM_AFTER: Duration = Duration::from_secs(1);

/// One row of the process table.
#[derive(Debug, Clone, PartialEq)]
pub struct Proc {
    pub pid: i32,
    pub ppid: i32,
    pub pgid: i32,
    pub args: String,
}

/// A shell to interrupt: its pid, and its own group when it leads one.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub pid: i32,
    pub pgid: i32,
    /// The shell leads its own group (Claude Code spawns each Bash call
    /// detached — measured: pgid == pid): signal the whole group, so the
    /// command it runs gets it too.
    pub group: bool,
    pub args: String,
}

/// What an interrupt did, for the log and the tests.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub interrupted: Vec<i32>,
    pub terminated: Vec<i32>,
}

/// `ps -axww -o pid=,ppid=,pgid=,args=` parsed.
pub fn parse_ps(out: &str) -> Vec<Proc> {
    out.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let pid = it.next()?.parse().ok()?;
            let ppid = it.next()?.parse().ok()?;
            let pgid = it.next()?.parse().ok()?;
            let args = it.collect::<Vec<_>>().join(" ");
            Some(Proc {
                pid,
                ppid,
                pgid,
                args,
            })
        })
        .collect()
}

/// How Claude Code's Bash tool puts a command on its shell's argv
/// (measured on 2.1.349): `… && eval '<command>' < /dev/null && pwd -P …`,
/// with each `'` in it written `'"'"'`.
pub fn eval_form(command: &str) -> String {
    format!("eval '{}'", command.replace('\'', r#"'"'"'"#))
}

/// A shell Claude Code started for a Bash call: it sources its shell
/// snapshot.
fn is_tool_shell(args: &str) -> bool {
    args.contains("/shell-snapshots/snapshot-")
}

/// Whether `args` runs `command` (whitespace-normalised, as `ps` joins
/// argv with spaces and [`parse_ps`] re-joins it).
fn runs(args: &str, command: &str) -> bool {
    let want = eval_form(command)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    !want.is_empty() && args.contains(&want)
}

/// The shells to interrupt under `root` (the chat's `claude` pid): tool
/// shells that run one of `foreground` and none of `excluded`. Never
/// `root`, never a process in `root`'s group or `own_pgid` (Nightloom's).
/// A tool shell's own descendants are not searched — a command that runs
/// another `claude` keeps that one's shells to itself.
pub fn pick(
    rows: &[Proc],
    root: i32,
    own_pgid: i32,
    foreground: &[String],
    excluded: &[String],
) -> Vec<Target> {
    let Some(root_pgid) = rows.iter().find(|r| r.pid == root).map(|r| r.pgid) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut stack = vec![root];
    let mut seen = std::collections::HashSet::new();
    while let Some(p) = stack.pop() {
        if !seen.insert(p) {
            continue;
        }
        for r in rows.iter().filter(|r| r.ppid == p && r.pid != root) {
            if !is_tool_shell(&r.args) {
                stack.push(r.pid);
                continue;
            }
            let fg = foreground.iter().any(|c| runs(&r.args, c));
            let ex = excluded.iter().any(|c| runs(&r.args, c));
            if !fg || ex {
                continue;
            }
            // A shell that does not lead its own group (or shares claude's
            // or Nightloom's) gets the signal alone, never its group.
            let group = r.pgid == r.pid && r.pgid != root_pgid && r.pgid != own_pgid;
            out.push(Target {
                pid: r.pid,
                pgid: r.pgid,
                group,
                args: r.args.clone(),
            });
        }
    }
    out
}

/// The process table now.
fn table() -> Vec<Proc> {
    std::process::Command::new("ps")
        .args(["-axww", "-o", "pid=,ppid=,pgid=,args="])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .map(|o| parse_ps(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

#[cfg(unix)]
fn signal(t: &Target, sig: i32) {
    // SAFETY: plain syscalls on ids just read from the process table.
    unsafe {
        if t.group {
            libc::killpg(t.pgid, sig);
        } else {
            libc::kill(t.pid, sig);
        }
    }
}

#[cfg(not(unix))]
fn signal(_: &Target, _: i32) {}

#[cfg(unix)]
fn own_pgid() -> i32 {
    // SAFETY: no arguments, cannot fail.
    unsafe { libc::getpgrp() }
}

#[cfg(not(unix))]
fn own_pgid() -> i32 {
    -1
}

#[cfg(unix)]
const SIGINT: i32 = libc::SIGINT;
#[cfg(unix)]
const SIGTERM: i32 = libc::SIGTERM;
#[cfg(not(unix))]
const SIGINT: i32 = 2;
#[cfg(not(unix))]
const SIGTERM: i32 = 15;

/// SIGINT the foreground call's shell(s) under `root`; SIGTERM any still
/// alive after `term_after`. Blocking; nothing found is a no-op.
pub fn interrupt_blocking(
    root: i32,
    foreground: &[String],
    excluded: &[String],
    term_after: Duration,
) -> Report {
    let mut report = Report::default();
    if foreground.is_empty() || root <= 1 {
        return report;
    }
    let own = own_pgid();
    let targets = pick(&table(), root, own, foreground, excluded);
    if targets.is_empty() {
        return report;
    }
    for t in &targets {
        signal(t, SIGINT);
        report.interrupted.push(t.pid);
    }
    std::thread::sleep(term_after);
    let rows = table();
    for t in &targets {
        // Still there: the same shell (same pid and argv — never a reused
        // pid), or a process left in its group under the chat's tree.
        let same = rows.iter().any(|r| r.pid == t.pid && r.args == t.args);
        let left = t.group && pick_group_alive(&rows, root, t.pgid);
        if same || left {
            signal(t, SIGTERM);
            report.terminated.push(t.pid);
        }
    }
    report
}

/// A process in group `pgid` that is still a descendant of `root`.
fn pick_group_alive(rows: &[Proc], root: i32, pgid: i32) -> bool {
    rows.iter().filter(|r| r.pgid == pgid).any(|r| {
        let mut p = r.ppid;
        for _ in 0..64 {
            if p == root {
                return true;
            }
            match rows.iter().find(|x| x.pid == p) {
                Some(x) => p = x.ppid,
                None => return false,
            }
        }
        false
    })
}

/// [`interrupt_blocking`] on its own thread (it runs `ps` and waits
/// [`TERM_AFTER`]); called where the Send now's re-send is written.
pub fn interrupt(root: u32, foreground: Vec<String>, excluded: Vec<String>) {
    let Ok(root) = i32::try_from(root) else {
        return;
    };
    std::thread::spawn(move || {
        let _ = interrupt_blocking(root, &foreground, &excluded, TERM_AFTER);
    });
}

#[cfg(test)]
#[path = "step_interrupt_tests.rs"]
mod tests;
