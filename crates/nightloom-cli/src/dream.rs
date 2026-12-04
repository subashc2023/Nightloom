//! `nightloom dream` — consolidate the observation log into the vault and
//! the projects' memory folders.
//!
//! The shell's half is thin on purpose: connect a provider, wire Ctrl-C,
//! render the stream, and report. Everything that decides what a dream may
//! touch — the per-target tool set and system prompt, the ground rules, the
//! split of the batch by project, the git snapshots, the watermark — lives
//! in `nightloom_service::dream`, where the enforcement sits next to the
//! decisions; the pass prepares the chat itself, once per target.

use crate::{DIM, RESET, chat};
use anyhow::{Context, Result, bail};
use nightloom_core::Thinking;
use nightloom_service::dream::{self, GitNote};
use nightloom_service::{Chat, ProviderKind, credentials, knowledge, observe, project};
use std::io;
use tokio_util::sync::CancellationToken;

#[derive(clap::Args)]
pub struct DreamArgs {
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

    /// Print the pending observations and exit; consolidate nothing
    #[arg(long)]
    dry_run: bool,

    /// Run on the Claude Code engine with this binary (e.g. `claude`)
    /// instead of a provider: one `claude -p` per target, billed to the
    /// subscription — `ANTHROPIC_API_KEY` is kept out of its environment.
    /// `--model` is then a CLI alias (`opus`, `sonnet`).
    #[arg(long)]
    agent: Option<String>,
}

/// Everything a dream pass needs to know about which model runs it.
///
/// The `dream` subcommand and the REPL's `--auto-dream` both build one of
/// these and hand it to [`consolidate`], so the two paths cannot drift into
/// preparing the pass differently.
#[derive(Clone)]
pub struct DreamSpec {
    pub provider: ProviderKind,
    pub model: Option<String>,
    pub base_url: Option<String>,
    pub thinking: Option<Thinking>,
    pub max_tokens: u32,
    /// The Claude Code binary, when the pass runs on that engine (item 278).
    pub agent: Option<String>,
}

pub async fn run(args: DreamArgs) -> Result<()> {
    let Some(config) = project::config_dir() else {
        bail!("no user config directory — there is nowhere for an observation log to live");
    };
    if args.dry_run {
        let backlog = observe::backlog_in(&config);
        if backlog.pending.is_empty() {
            println!("nothing to dream about — no unconsolidated observations.");
        } else {
            println!(
                "{} observation{} awaiting consolidation:",
                backlog.pending.len(),
                if backlog.pending.len() == 1 { "" } else { "s" }
            );
            for p in &backlog.pending {
                let source = p.obs.source.as_deref().unwrap_or("—");
                let chat: String = p
                    .obs
                    .chat
                    .as_deref()
                    .unwrap_or("—")
                    .chars()
                    .take(8)
                    .collect();
                println!(
                    "{DIM}  {} · {source} · chat {chat} · {}:{RESET} {}",
                    crate::stamp12(&p.obs.at),
                    p.obs.kind.as_str(),
                    p.obs.text
                );
            }
        }
        if backlog.unreadable > 0 {
            println!(
                "{DIM}({} line{} this build could not read were skipped){RESET}",
                backlog.unreadable,
                if backlog.unreadable == 1 { "" } else { "s" }
            );
        }
        return Ok(());
    }
    consolidate(DreamSpec {
        provider: args.provider,
        model: args.model,
        base_url: args.base_url,
        thinking: args.thinking,
        max_tokens: args.max_tokens,
        agent: args.agent,
    })
    .await
}

/// One consolidation pass: connect the spec's provider, run the dream, and
/// report on stdout. Quietly says so and spends nothing when the inbox is
/// empty.
pub async fn consolidate(spec: DreamSpec) -> Result<()> {
    let Some(config) = project::config_dir() else {
        bail!("no user config directory — there is nowhere for an observation log to live");
    };
    let backlog = observe::backlog_in(&config);
    if backlog.pending.is_empty() {
        println!("nothing to dream about — no unconsolidated observations.");
        if backlog.unreadable > 0 {
            println!(
                "{DIM}({} line{} this build could not read were skipped){RESET}",
                backlog.unreadable,
                if backlog.unreadable == 1 { "" } else { "s" }
            );
        }
        return Ok(());
    }

    let Some(vault) = knowledge::vault_dir() else {
        bail!("no user config directory — there is no vault to consolidate into");
    };
    // A first dream on a fresh install: the vault may not exist yet, and a
    // pass that starts by erroring on list_dir is a worse introduction than
    // an empty folder.
    std::fs::create_dir_all(&vault)
        .with_context(|| format!("cannot create the vault at {}", vault.display()))?;

    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let ctrl_c = tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            trigger.cancel();
        }
    });
    let mut stdout = io::stdout();
    let mut in_thinking = false;
    let result = if let Some(binary) = spec.agent.as_deref() {
        // The Claude Code engine (item 278): the same pass the desktop's
        // Dream button runs on that engine, this binary as the MCP server.
        let exe =
            std::env::current_exe().context("cannot find this binary to name as the MCP server")?;
        let mut pass = nightloom_service::agent::PassSpec::new(
            binary,
            vec![exe.to_string_lossy().into_owned(), "mcp-serve".into()],
        );
        pass.model = spec.model.clone();
        println!(
            "dreaming over {} observation{} — Claude Code engine ({binary}{}) into {} and the projects' memory folders",
            backlog.pending.len(),
            if backlog.pending.len() == 1 { "" } else { "s" },
            spec.model
                .as_deref()
                .map(|m| format!(", {m}"))
                .unwrap_or_default(),
            vault.display()
        );
        dream::run_on_agent(&pass, &vault, &config, &cancel, &mut |event| {
            let _ = chat::render(&mut stdout, &mut in_thinking, event);
        })
        .await
    } else {
        let (provider, model) = nightloom_service::connect(
            spec.provider,
            spec.model.clone(),
            credentials::provider_key(spec.provider),
            spec.base_url.clone(),
            None,
        )
        .with_context(|| format!("cannot build provider {}", spec.provider))?;
        let mut chat = Chat::new(provider, model);
        chat.thinking = spec.thinking.clone().unwrap_or(Thinking::Default);
        chat.max_tokens = spec.max_tokens;
        chat.context_limit = nightloom_service::context_limit(spec.provider, &chat.model);
        chat.price = nightloom_service::price(spec.provider, &chat.model);
        // Item 1129: a model with no price row of its own is logged and said.
        if let Some(text) = nightloom_service::price_notice::note(spec.provider, &chat.model) {
            eprintln!("nightloom: {}", text.replace('\n', " "));
        }

        println!(
            "dreaming over {} observation{} — {}:{} into {} and the projects' memory folders",
            backlog.pending.len(),
            if backlog.pending.len() == 1 { "" } else { "s" },
            chat.provider.name(),
            chat.model,
            vault.display()
        );

        dream::run(&mut chat, &vault, &config, &cancel, &mut |event| {
            let _ = chat::render(&mut stdout, &mut in_thinking, event);
        })
        .await
    };
    ctrl_c.abort();
    if in_thinking {
        print!("{RESET}");
    }
    println!();

    let outcome = match result {
        Ok(Some(outcome)) => outcome,
        // Checked non-empty above; a concurrent consumer is the only way here.
        Ok(None) => {
            println!("nothing left to consolidate.");
            return Ok(());
        }
        Err(e) => bail!(e),
    };

    if outcome.interrupted {
        println!("{DIM}interrupted — nothing consumed; the same batch is offered next run{RESET}");
    } else {
        println!(
            "{DIM}consolidated {} observation{} — {}{}{RESET}",
            outcome.consolidated,
            if outcome.consolidated == 1 { "" } else { "s" },
            split_line(&outcome.filed),
            match outcome.remaining {
                0 => String::new(),
                n => format!("; {n} left for the next run — run `nightloom dream` again"),
            }
        );
    }
    // ~~A proposed change to an always-loaded file is never applied here:
    // the app shows it as a diff, and the user decides.~~ (struck
    // 2026-10-12, backlog 344: the pass applies it and the app's bell shows
    // the diff with Revert.) The line says what changed, or what stayed
    // pending, rather than leaving it to be found in `proposals/`.
    if let Some(line) = dream::proposed_line(&outcome.filed) {
        println!("{DIM}{line} in the app{RESET}");
    }
    // The no-invention check (item 280).
    if let Some(line) =
        nightloom_service::grounding::refused_line(outcome.refused, outcome.retried, &config)
    {
        println!("{DIM}{line}{RESET}");
    }
    if outcome.unreadable > 0 {
        println!(
            "{DIM}{} log line{} this build could not read were skipped{RESET}",
            outcome.unreadable,
            if outcome.unreadable == 1 { "" } else { "s" }
        );
    }
    // One rollback line per folder the pass touched: each project's
    // workspace, then the vault, in the order the turns ran.
    for filed in &outcome.filed {
        let what = match &filed.project {
            Some(name) => format!("{name}'s .agents"),
            None => "vault".to_string(),
        };
        print_git(&what, &filed.git_before, &filed.git_after);
    }
    // Size caps flag, never trim (item 278): a note past the cap is named
    // here and left whole for a deliberate split.
    let mut dirs = vec![vault.clone()];
    dirs.extend(
        outcome
            .filed
            .iter()
            .filter(|f| f.project.is_some())
            .filter_map(|f| {
                let name = f.project.as_deref()?;
                project::Registry::load_in(&config)
                    .find_by_name(name)
                    .map(|p| dream::Target::project(p).dir())
            }),
    );
    for dir in dirs {
        for (path, lines, chars) in dream::oversize_notes(&dir) {
            println!(
                "{DIM}over size (flagged, not trimmed): {} — {lines} lines, {chars} characters{RESET}",
                path.display()
            );
        }
    }
    let mut spend = format!(
        "{} in, {} out",
        outcome.usage.input_tokens, outcome.usage.output_tokens
    );
    if let Some(usd) = outcome.cost_usd {
        spend.push_str(&format!(" — ${usd:.4}"));
    }
    println!("{DIM}{spend}{RESET}");
    Ok(())
}

/// "3 into Lanternfish, 2 into the vault" — the split by target, in the
/// order the turns ran.
fn split_line(filed: &[dream::Filed]) -> String {
    filed
        .iter()
        .map(|f| match &f.project {
            Some(name) => format!("{} into {name}", f.consolidated),
            None => format!("{} into the vault", f.consolidated),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// One line about rollback, because that is what the snapshots are for.
/// Both snapshots ran on the same folder — `what` names it: the vault, or a
/// project's `.agents` — so `after` carries the story; `before` only matters
/// when it failed and `after` did not.
fn print_git(what: &str, before: &GitNote, after: &GitNote) {
    if let GitNote::Failed(e) = before
        && !matches!(after, GitNote::Failed(_))
    {
        println!("{DIM}pre-dream git snapshot of {what} failed: {e}{RESET}");
    }
    // A folder with no history got one before the pass (backlog 372).
    if let GitNote::Initialised { hash } = before {
        println!(
            "{DIM}{what} had no version history — started one ({hash}) before the pass{RESET}"
        );
    }
    // The pre-dream commit is the user's own uncommitted work, if they had
    // any: it has to be committed for the rollback to be total, since a note
    // the dream rewrites would otherwise lose the edit. Saying so is the
    // difference between a safeguard and a surprise in `git log`.
    if let GitNote::Committed { paths, .. } = before
        && *paths > 0
    {
        println!(
            "{DIM}committed {paths} uncommitted {what} file{} before the pass, so this dream \
             can be reverted on its own{RESET}",
            if *paths == 1 { "" } else { "s" }
        );
    }
    match after {
        GitNote::Untouched => println!("{DIM}{what} untouched{RESET}"),
        GitNote::NotARepo => println!(
            "{DIM}{what} is not in a git repository — no rollback for this pass; `git init` \
             to get one{RESET}"
        ),
        GitNote::Committed { hash, .. } if hash.is_empty() => {
            println!("{DIM}{what} committed{RESET}");
        }
        GitNote::Committed { hash, .. } => println!(
            "{DIM}{what} committed ({hash}) — `git log -p` there is the audit trail{RESET}"
        ),
        GitNote::Clean => println!("{DIM}{what} unchanged{RESET}"),
        GitNote::Initialised { hash } => {
            println!("{DIM}{what} version history started ({hash}){RESET}")
        }
        GitNote::Failed(e) => println!("{DIM}git snapshot of {what} failed: {e}{RESET}"),
    }
}
