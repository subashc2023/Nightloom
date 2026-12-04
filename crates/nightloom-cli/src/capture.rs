//! `nightloom capture` — read the session logs since their watermarks and
//! extract observations into the memory inbox.
//!
//! The dream's sibling and shaped like it: connect a provider, wire Ctrl-C,
//! render the stream, and report. Everything that decides what the pass
//! reads (conversation text only, never tool results), how it asks, what it
//! appends and when a log's watermark moves lives in
//! `nightloom_service::capture`; the pass prepares the chat itself, once
//! per source.

use crate::{DIM, RESET, chat};
use anyhow::{Context, Result, bail};
use nightloom_core::Thinking;
use nightloom_service::capture;
use nightloom_service::{Chat, ProviderKind, credentials, project};
use std::io;
use tokio_util::sync::CancellationToken;

#[derive(clap::Args)]
pub struct CaptureArgs {
    /// anthropic | openai | openai-chat | gemini | groq | openrouter
    #[arg(long, default_value = "anthropic")]
    provider: ProviderKind,

    /// Model ID (each provider has a default; openai-chat requires one)
    #[arg(long)]
    model: Option<String>,

    /// Override the provider's API base URL
    #[arg(long)]
    base_url: Option<String>,

    /// Reasoning control: default | budget=N | effort=LEVEL
    #[arg(long)]
    thinking: Option<Thinking>,

    #[arg(long, default_value_t = 8192)]
    max_tokens: u32,

    /// Read the logs and print the would-be observations; append nothing
    /// and move no watermark. The provider is still called.
    #[arg(long)]
    dry_run: bool,

    /// Run on the Claude Code engine with this binary (e.g. `claude`)
    /// instead of a provider: one no-tool `claude -p` per batch, billed to
    /// the subscription — `ANTHROPIC_API_KEY` is kept out of its
    /// environment. `--model` is then a CLI alias (`opus`, `sonnet`).
    #[arg(long)]
    agent: Option<String>,

    /// Read only chats last written on or after this day (YYYY-MM-DD,
    /// UTC), and keep it as the standing cutoff in `capture.json`, so the
    /// app's passes skip the older chats too; `--since none` clears it.
    #[arg(long)]
    since: Option<String>,

    /// Read the older Claude Code sessions outside Nightloom instead — the
    /// ones last written before the mirror's first sync, which the live
    /// pass leaves alone (item 779) — at most `--cap` model calls today
    /// (counted with the app's own backfill) and `--chunk` this run.
    #[arg(long)]
    backfill: bool,

    /// The backfill's model calls a day.
    #[arg(long, default_value_t = capture::BACKFILL_DAILY_CAP)]
    cap: usize,

    /// The backfill's model calls this run (default: the whole day's).
    #[arg(long, default_value_t = capture::BACKFILL_DAILY_CAP)]
    chunk: usize,
}

pub async fn run(args: CaptureArgs) -> Result<()> {
    let Some(config) = project::config_dir() else {
        bail!("no user config directory — there are no session logs to read");
    };
    if let Some(since) = args.since.as_deref() {
        let at = if since.eq_ignore_ascii_case("none") {
            None
        } else {
            let day = chrono::NaiveDate::parse_from_str(since, "%Y-%m-%d")
                .with_context(|| format!("--since {since}: expected YYYY-MM-DD"))?;
            Some(day.and_hms_opt(0, 0, 0).expect("midnight exists").and_utc())
        };
        capture::set_since_in(&config, at).map_err(anyhow::Error::msg)?;
        match at {
            Some(t) => println!(
                "{DIM}cutoff: chats last written before {} are not read{RESET}",
                t.format("%Y-%m-%d")
            ),
            None => println!("{DIM}cutoff cleared: every chat is read{RESET}"),
        }
    }
    if args.backfill && args.dry_run {
        bail!("--backfill appends what it reads; it has no dry run");
    }
    if args.backfill {
        let today = chrono::Local::now().date_naive();
        let status = capture::backfill_status_in(&config, args.cap, today);
        println!(
            "{DIM}older outside sessions: {} of {} unread; {} of {} calls spent today; {} test session{} skipped{RESET}",
            status.pending,
            status.total,
            status.today,
            status.cap,
            status.tests,
            if status.tests == 1 { "" } else { "s" }
        );
        if status.pending == 0 {
            println!("nothing to backfill.");
            return Ok(());
        }
        if status.today >= status.cap {
            println!("today's cap is spent — the backfill resumes tomorrow.");
            return Ok(());
        }
    }
    let pending = if args.backfill {
        capture::backfill_status_in(&config, args.cap, chrono::Local::now().date_naive()).pending
    } else {
        capture::pending_count_in(&config)
    };
    if pending == 0 {
        println!("nothing to capture — every chat is read up to its last line.");
        return Ok(());
    }

    if let Some(binary) = args.agent.as_deref() {
        return run_on_agent(&args, binary, &config, pending).await;
    }

    let (provider, model) = nightloom_service::connect(
        args.provider,
        args.model.clone(),
        credentials::provider_key(args.provider),
        args.base_url.clone(),
        None,
    )
    .with_context(|| format!("cannot build provider {}", args.provider))?;
    let mut chat = Chat::new(provider, model);
    chat.thinking = args.thinking.clone().unwrap_or(Thinking::Default);
    chat.max_tokens = args.max_tokens;
    chat.context_limit = nightloom_service::context_limit(args.provider, &chat.model);
    chat.price = nightloom_service::price(args.provider, &chat.model);
    // Item 1129: a model with no price row of its own is logged and said.
    if let Some(text) = nightloom_service::price_notice::note(args.provider, &chat.model) {
        eprintln!("nightloom: {}", text.replace('\n', " "));
    }

    println!(
        "capturing from {pending} chat{} with something new — {}:{}{}",
        if pending == 1 { "" } else { "s" },
        chat.provider.name(),
        chat.model,
        if args.dry_run {
            " (dry run: nothing is appended)"
        } else {
            ""
        }
    );

    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let ctrl_c = tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            trigger.cancel();
        }
    });
    let mut stdout = io::stdout();
    let mut in_thinking = false;
    let mut render = |event| {
        let _ = chat::render(&mut stdout, &mut in_thinking, event);
    };
    let result = if args.backfill {
        capture::run_backfill(
            &mut chat,
            &config,
            backfill_limits(&args),
            &cancel,
            &mut render,
        )
        .await
    } else {
        capture::run(&mut chat, &config, args.dry_run, &cancel, &mut render).await
    };
    ctrl_c.abort();
    if in_thinking {
        print!("{RESET}");
    }
    println!();

    report(&args, result)
}

/// The Claude Code engine's run (item 278): the same pass and report as a
/// provider's, through `capture::run_on_agent`, which the desktop's
/// Capture button also calls when it is on the engine.
async fn run_on_agent(
    args: &CaptureArgs,
    binary: &str,
    config: &std::path::Path,
    pending: usize,
) -> Result<()> {
    let exe =
        std::env::current_exe().context("cannot find this binary to name as the MCP server")?;
    let mut pass = nightloom_service::agent::PassSpec::new(
        binary,
        vec![exe.to_string_lossy().into_owned(), "mcp-serve".into()],
    );
    pass.model = args.model.clone();
    println!(
        "capturing from {pending} chat{} with something new — Claude Code engine ({}{}){}",
        if pending == 1 { "" } else { "s" },
        binary,
        args.model
            .as_deref()
            .map(|m| format!(", {m}"))
            .unwrap_or_default(),
        if args.dry_run {
            " (dry run: nothing is appended)"
        } else {
            ""
        }
    );
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let ctrl_c = tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            trigger.cancel();
        }
    });
    let mut stdout = io::stdout();
    let mut in_thinking = false;
    let mut render = |event| {
        let _ = chat::render(&mut stdout, &mut in_thinking, event);
    };
    let result = if args.backfill {
        capture::run_backfill_on_agent(&pass, config, backfill_limits(args), &cancel, &mut render)
            .await
    } else {
        capture::run_on_agent(&pass, config, args.dry_run, &cancel, &mut render).await
    };
    ctrl_c.abort();
    if in_thinking {
        print!("{RESET}");
    }
    println!();
    report(args, result)
}

/// Today's backfill limits from the flags.
fn backfill_limits(args: &CaptureArgs) -> capture::Backfill {
    capture::Backfill {
        cap: args.cap,
        chunk: args.chunk,
        today: chrono::Local::now().date_naive(),
    }
}

fn report(
    args: &CaptureArgs,
    result: std::result::Result<Option<capture::CaptureOutcome>, String>,
) -> Result<()> {
    let outcome = match result {
        Ok(Some(outcome)) => outcome,
        // Checked non-empty above; a concurrent capture is the only way here.
        Ok(None) => {
            println!("nothing left to capture.");
            return Ok(());
        }
        Err(e) => bail!(e),
    };

    if args.dry_run {
        if outcome.drafted.is_empty() {
            println!("{DIM}nothing worth keeping in what was read{RESET}");
        }
        for obs in &outcome.drafted {
            let source = obs.source.as_deref().unwrap_or("—");
            let chat: String = obs.chat.as_deref().unwrap_or("—").chars().take(8).collect();
            println!(
                "{DIM}  {} · {source} · chat {chat} · {}:{RESET} {}",
                crate::stamp12(&obs.at),
                obs.kind.as_str(),
                obs.text
            );
        }
    }
    let verb = if args.dry_run {
        "would capture"
    } else {
        "captured"
    };
    println!(
        "{DIM}{}{verb} {} observation{} from {} chat{}{}{}{RESET}",
        if outcome.interrupted {
            "interrupted — "
        } else {
            ""
        },
        outcome.observations,
        if outcome.observations == 1 { "" } else { "s" },
        outcome.logs_read,
        if outcome.logs_read == 1 { "" } else { "s" },
        match outcome.skipped {
            0 => String::new(),
            n => format!(" ({n} line{} skipped)", if n == 1 { "" } else { "s" }),
        },
        match split_line(&outcome.per_project) {
            s if s.is_empty() => String::new(),
            s => format!(" — {s}"),
        }
    );
    if outcome.interrupted {
        println!(
            "{DIM}the chat it stopped in appended nothing; the ones before it are kept{RESET}"
        );
    }
    // The no-invention check (item 280): what it refused, and on a dry run
    // the lines themselves, since nothing was logged.
    if let Some(line) = nightloom_service::grounding::refused_line(
        outcome.refused,
        outcome.retried,
        &project::config_dir().unwrap_or_default(),
    ) {
        println!("{DIM}{line}{RESET}");
    }
    if args.dry_run {
        for r in &outcome.refusals {
            println!(
                "{DIM}  refused: {} — not in his messages: {}{RESET}",
                r.line,
                r.missing.join(", ")
            );
        }
    }
    if outcome.deferred > 0 {
        println!(
            "{DIM}{} chat{} waiting for more turns before being read{RESET}",
            outcome.deferred,
            if outcome.deferred == 1 {
                " is"
            } else {
                "s are"
            }
        );
    }
    if outcome.incognito > 0 {
        println!(
            "{DIM}{} incognito chat{} seen and not read{RESET}",
            outcome.incognito,
            if outcome.incognito == 1 { "" } else { "s" }
        );
    }
    if outcome.tests > 0 {
        println!(
            "{DIM}{} test or scratch session{} skipped (item 900){RESET}",
            outcome.tests,
            if outcome.tests == 1 { "" } else { "s" }
        );
    }
    if outcome.remaining > 0 {
        println!(
            "{DIM}{} chat{} left for the next run — run `nightloom capture` again{RESET}",
            outcome.remaining,
            if outcome.remaining == 1 { "" } else { "s" }
        );
    }
    let mut spend = format!(
        "{} model call{}, {} in, {} out",
        outcome.calls,
        if outcome.calls == 1 { "" } else { "s" },
        outcome.usage.input_tokens,
        outcome.usage.output_tokens
    );
    if let Some(usd) = outcome.cost_usd {
        spend.push_str(&format!(" — ${usd:.4}"));
    }
    println!("{DIM}{spend}{RESET}");
    Ok(())
}

/// "3 from Lanternfish, 1 unfiled" — the split by source, in the order
/// the dirs were walked.
fn split_line(per_project: &[(String, usize)]) -> String {
    per_project
        .iter()
        .map(|(name, n)| {
            if name == capture::UNFILED {
                format!("{n} unfiled")
            } else {
                format!("{n} from {name}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}
