mod agent;
mod capture;
mod chat;
mod council_trial;
mod dream;
mod eval;
mod import;
mod keys;
mod knowledge;
mod lift;
mod mcp_serve;
mod mcp_stub;
mod probe;
mod serve;
mod sessions;

use anyhow::Result;
use clap::{Parser, Subcommand};

pub(crate) const DIM: &str = "\x1b[2m";
pub(crate) const RESET: &str = "\x1b[0m";

/// A listing's stamp, `2026-11-11 2:05 PM`: the local zone, his 12-hour
/// clock (item 611b; was `%Y-%m-%d %H:%M`, and in UTC for observations).
pub(crate) fn stamp12<Tz: chrono::TimeZone>(at: &chrono::DateTime<Tz>) -> String {
    at.with_timezone(&chrono::Local)
        .format("%Y-%m-%d %-I:%M %p")
        .to_string()
}

#[derive(Parser)]
#[command(
    name = "nightloom",
    version,
    about = "Nightloom — model-agnostic LLM harness",
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(flatten)]
    chat: chat::ChatArgs,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Streaming health probe: TTFT + reasoning/usage diagnostics per model
    Probe(probe::ProbeArgs),
    /// Agentic task suite: can a model finish a job with these tools?
    Eval(eval::EvalArgs),
    /// List session logs, most recent first
    Sessions(sessions::SessionsArgs),
    /// Import a claude.ai account export: projects, knowledge and chats
    Import(import::ImportArgs),
    /// API keys in the OS credential store, shared with the desktop app
    Keys(keys::KeysArgs),
    /// Where your knowledge base is, and where it should be
    Knowledge(knowledge::KnowledgeArgs),
    /// Consolidate remembered observations into the knowledge vault
    Dream(dream::DreamArgs),
    /// Lift research threads' settled conclusions into project memory
    Lift(lift::LiftArgs),
    /// Read the session logs since their watermarks into the memory inbox
    Capture(capture::CaptureArgs),
    /// The council experiment (nightshift backlog 149): one dump answered
    /// three ways — one turn, the council, one turn playing a council —
    /// filed blind for you to judge; `--tally <dir>` sums the judged runs
    CouncilTrial(council_trial::CouncilTrialArgs),
    /// The phone page and Claude Code turns with the desktop app closed:
    /// the listener on this Mac's tailnet address (nightshift item 268)
    Serve(serve::ServeArgs),
    /// The compact telemetry readout (nightshift item 1062): per chat and
    /// overall — compactions, undos, tokens saved, cache hit after, record
    /// searches per turn, dissatisfaction flags, failures, archive folders
    CompactReport {
        /// Only lines since: `3d`, `24h`, `90m` or a date `2026-12-01`
        #[arg(long)]
        since: Option<String>,
    },
    /// Real-use compaction outcomes (nightshift item 1298): scans every
    /// chat log on this Mac, records content-free counts per window of his
    /// sends after a compaction and in matched baselines, and prints the
    /// table (rates, bootstrap 95% intervals, sample size)
    CompactOutcomes {
        /// Print only: record nothing, write no weekly line
        #[arg(long)]
        dry_run: bool,
    },
    /// Write the GitHub workflow that wakes the away server before each
    /// job it keeps a copy of (item 781), from the Mac's job list.
    JobsKnock(serve::KnockArgs),
    /// Serve search_chats, read_chat, remember and fetch_page over MCP on
    /// stdio, for `claude -p --mcp-config`. Hidden: nothing to see if run
    /// by hand (see `mcp_serve.rs`).
    #[command(hide = true)]
    McpServe(mcp_serve::McpServeArgs),
    /// Replay a recorded MCP server on stdio, for the away server's
    /// keep-warm ping (nightshift item 1063). Hidden: see `mcp_stub.rs`.
    #[command(hide = true)]
    McpStub(mcp_stub::McpStubArgs),
    /// Start, message and read Nightloom chats from outside the app
    /// (nightshift item 767): `chat list | show | start | send`; `chat
    /// help` says the rest. Parsed by `nightloom_service::door::cli`.
    #[command(disable_help_flag = true)]
    Chat {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// One prompt template over every row of a JSONL or CSV file, on one
    /// model, in parallel (nightshift item 1278). `nightloom batch help`
    /// says the rest. Parsed by `nightloom_service::batch::cli`.
    #[command(disable_help_flag = true)]
    Batch {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// The Claude Code `PreToolUse` hook behind the desktop's Ask position
    /// (nightshift backlog 084): reads the CLI's JSON on stdin, answers
    /// from the ask directory, prints one line. Hidden, and here for the
    /// same reason `mcp-serve` is — a binary the CLI can spawn without the
    /// desktop app built — see `nightloom_service::agent::ask`.
    #[command(hide = true)]
    PermissionHook {
        /// The chat's ask directory (`rules.json`, `decision.json`).
        dir: String,
        /// An aside's or a fork's Playwright gate: never defer (backlog 367).
        #[arg(long)]
        side: bool,
        /// An incognito chat's hook (item 1059): each read runs only on its
        /// own card's answer. Without it here the CLI refused the flag and
        /// every call of an incognito chat on a non-Mac runner failed.
        #[arg(long)]
        every_call: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Probe(args)) => probe::run(args).await,
        Some(Command::Eval(args)) => eval::run(args).await,
        Some(Command::Sessions(args)) => sessions::run(args),
        Some(Command::Import(args)) => import::run(args),
        Some(Command::Keys(args)) => keys::run(args),
        Some(Command::Knowledge(args)) => knowledge::run(args),
        Some(Command::Dream(args)) => dream::run(args).await,
        Some(Command::Lift(args)) => lift::run(args).await,
        Some(Command::Capture(args)) => capture::run(args).await,
        Some(Command::CouncilTrial(args)) => council_trial::run(args).await,
        Some(Command::McpServe(args)) => mcp_serve::run(args).await,
        Some(Command::McpStub(args)) => mcp_stub::run(args),
        Some(Command::Chat { args }) => {
            let config = nightloom_service::project::config_dir()
                .ok_or_else(|| anyhow::anyhow!("no Nightloom home — set HOME or NIGHTLOOM_HOME"))?;
            let out = nightloom_service::door::cli::run(&config, &args).await;
            std::process::exit(nightloom_service::door::cli::finish(out));
        }
        Some(Command::Batch { args }) => {
            let config = nightloom_service::project::config_dir();
            let (code, text) = nightloom_service::batch::cli::run(config.as_deref(), &args).await;
            if code == 1 {
                eprintln!("{text}");
            } else {
                println!("{text}");
            }
            std::process::exit(code);
        }
        Some(Command::Serve(args)) => serve::run(args).await,
        Some(Command::JobsKnock(args)) => serve::knock(args),
        Some(Command::CompactReport { since }) => {
            use nightloom_service::compact_telemetry as t;
            let dir = t::default_dir()
                .ok_or_else(|| anyhow::anyhow!("no Nightloom home — set HOME or NIGHTLOOM_HOME"))?;
            let since = since
                .map(|s| t::parse_since(&s, chrono::Utc::now(), &chrono::Local))
                .transpose()
                .map_err(|e| anyhow::anyhow!(e))?;
            print!("{}", t::report(&dir, since));
            Ok(())
        }
        Some(Command::CompactOutcomes { dry_run }) => {
            use nightloom_service::compact_outcomes as o;
            let config = nightloom_service::project::config_dir()
                .ok_or_else(|| anyhow::anyhow!("no Nightloom home — set HOME or NIGHTLOOM_HOME"))?;
            let dir = nightloom_service::compact_telemetry::default_dir()
                .ok_or_else(|| anyhow::anyhow!("no Nightloom home — set HOME or NIGHTLOOM_HOME"))?;
            print!("{}", o::report(&config, &dir, !dry_run, chrono::Utc::now()));
            Ok(())
        }
        Some(Command::PermissionHook {
            dir,
            side,
            every_call,
        }) => {
            let mut args = vec![dir];
            if side {
                args.push(nightloom_service::agent::own_browser::SIDE_ARG.into());
            }
            if every_call {
                args.push(nightloom_service::agent::ask::EVERY_CALL_ARG.into());
            }
            nightloom_service::agent::ask::run_hook(&args).map_err(Into::into)
        }
        // `--agent` swaps the engine, not the provider: Claude Code owns
        // the loop and the tools, and Nightloom renders what it streams.
        None if cli.chat.agent.is_some() => agent::run(cli.chat).await,
        None => chat::run(cli.chat).await,
    }
}

#[cfg(test)]
mod tests {
    use super::stamp12;
    use chrono::TimeZone;

    #[test]
    fn stamp12_reads_12_hour_am_pm_item_611b() {
        let pm = chrono::Local
            .with_ymd_and_hms(2026, 11, 11, 14, 5, 0)
            .unwrap();
        assert_eq!(stamp12(&pm), "2026-11-11 2:05 PM");
        let am = chrono::Local
            .with_ymd_and_hms(2026, 11, 11, 0, 5, 0)
            .unwrap();
        assert_eq!(stamp12(&am), "2026-11-11 12:05 AM");
        // A UTC time is shown in the local zone.
        assert_eq!(
            stamp12(&pm.with_timezone(&chrono::Utc)),
            "2026-11-11 2:05 PM"
        );
    }
}
