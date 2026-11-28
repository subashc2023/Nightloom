//! `nightloom lift` — the thread lift (nightshift item 1038): each research
//! thread's settled conclusions into its project's memory. The desktop's
//! daily pass runs the same `nightloom_service::lift`; this shell exists
//! for the dry run and for a measured run against a scratch
//! `NIGHTLOOM_HOME`.

use crate::chat;
use anyhow::{Context, Result, bail};
use nightloom_service::{lift, project};
use std::io;
use tokio_util::sync::CancellationToken;

#[derive(clap::Args)]
pub struct LiftArgs {
    /// Print the rows each thread would send and exit; write nothing
    #[arg(long)]
    dry_run: bool,

    /// The Claude Code binary to run the lift on (e.g. `claude`); billed to
    /// the subscription. Required unless `--dry-run`.
    #[arg(long)]
    agent: Option<String>,

    /// CLI model alias (`sonnet`, `opus`, `haiku`)
    #[arg(long)]
    model: Option<String>,
}

pub async fn run(args: LiftArgs) -> Result<()> {
    let Some(config) = project::config_dir() else {
        bail!("no user config directory");
    };
    if args.dry_run {
        for p in lift::plan(&config) {
            println!("{}:", p.project);
            for t in &p.threads {
                println!(
                    "  {} — {} row{} due, {} waiting, {} memory line{} cite it",
                    t.slug,
                    t.rows.len(),
                    if t.rows.len() == 1 { "" } else { "s" },
                    t.waiting,
                    t.cited,
                    if t.cited == 1 { "" } else { "s" }
                );
                for r in &t.rows {
                    let mark = if r.struck { " (struck)" } else { "" };
                    println!("    {}{mark}", r.id);
                }
            }
            for g in &p.gone {
                println!("  {g} — gone from threads/");
            }
            for s in &p.skipped {
                println!("  skipped {s}");
            }
        }
        return Ok(());
    }
    let Some(binary) = args.agent.as_deref() else {
        bail!("say which Claude Code binary runs the lift (--agent claude), or use --dry-run");
    };
    let exe = std::env::current_exe().context("cannot find this binary")?;
    let mut pass = nightloom_service::agent::PassSpec::new(
        binary,
        vec![exe.to_string_lossy().into_owned(), "mcp-serve".into()],
    );
    pass.model = args.model.clone();
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let ctrl_c = tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            trigger.cancel();
        }
    });
    let mut stdout = io::stdout();
    let mut in_thinking = false;
    let out = lift::run_on_agent(&pass, &config, None, &cancel, &mut |event| {
        let _ = chat::render(&mut stdout, &mut in_thinking, event);
    })
    .await;
    ctrl_c.abort();
    println!();
    let out = out.map_err(anyhow::Error::msg)?;
    println!("{}", out.line().unwrap_or_else(|| "nothing was due".into()));
    for p in &out.projects {
        for t in &p.threads {
            println!(
                "  {} · {}: sent {}, waiting {}, {} memory lines cite it{}",
                p.project,
                t.slug,
                t.sent,
                t.waiting,
                t.cited,
                if t.over_cap { " (over the cap)" } else { "" }
            );
        }
        if p.refused > 0 {
            println!(
                "  {}: {} line(s) taken back out by the pointer check",
                p.project, p.refused
            );
        }
        if !p.git.is_empty() {
            println!("  {}: {}", p.project, p.git);
        }
    }
    let u = out.usage;
    println!(
        "tokens: input {} (cache read {}, cache write {}), output {}",
        u.input_tokens,
        u.cache_read_tokens.unwrap_or(0),
        u.cache_write_tokens.unwrap_or(0),
        u.output_tokens
    );
    Ok(())
}
