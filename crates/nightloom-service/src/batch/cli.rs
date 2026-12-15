//! `nightloom-desktop --batch …` (and `nightloom batch …`): the batch from
//! a terminal or a chat's shell. Parsed by hand, as the door's CLI is,
//! because the desktop binary has no clap.
//!
//! Exit codes: 0 done (every row asked), 1 refused or failed, 2 stopped
//! with rows left (the ceiling, or a stop).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use super::engine::{ClaudePlan, Engine, OpenRouter};
use super::{EngineKind, Plan, Rate, Runner, Settings};

/// The flag the desktop binary takes this under.
pub const DESKTOP_FLAG: &str = "--batch";

pub const USAGE: &str = "\
Run one prompt template over every row of a JSONL or CSV file, on one model, in parallel.

  batch run <input> --prompt <text|@file> --model <id> [flags]   ask the rows
  batch estimate <input> --prompt … --model … [flags]            the cost, asking nothing
  batch status <output.jsonl>                                    a run's progress
  batch stop <output.jsonl>                                      send no more rows

  The prompt's {field} slots are filled from each row ({a.b} reads a nested field;
  {{ and }} are literal braces). --model is an OpenRouter id (google/gemini-3.5-flash-lite)
  or plan:<model> for the Claude plan (plan:haiku).

Flags:
  --out <path>        the output (default <input stem>.<model>.jsonl beside the input)
  --concurrency <n>   rows asked at once (default 4, at most 32)
  --schema <json|@f>  a JSON Schema the answer must match (sent strict to OpenRouter)
  --system <text|@f>  a system prompt
  --provider <name>   pin OpenRouter's provider (no fallbacks)
  --effort <e>        reasoning effort: minimal, low, medium, high
  --max-tokens <n>    an answer's token limit (default 2048)
  --max-usd <x>       the spend ceiling for the output file, earlier runs included (default 1)
  --retry             re-ask rows whose newest answer is an error or empty
  --detach            check, then run in the background; prints where progress is
  --json              machine-readable output

The output is append-only and resumable: a re-run skips answered rows. The OpenRouter key
is read from ~/.config/openrouter/key.
Exit: 0 done · 1 refused or failed · 2 stopped with rows left.";

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Help,
    Run { settings: Settings, detach: bool },
    Estimate(Settings),
    Status(PathBuf),
    Stop(PathBuf),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub what: What,
    pub json: bool,
}

/// `@path` reads the file; anything else is the text itself.
fn text_or_file(v: &str) -> Result<String, String> {
    match v.strip_prefix('@') {
        Some(p) => std::fs::read_to_string(p).map_err(|e| format!("could not read {p}: {e}")),
        None => Ok(v.to_string()),
    }
}

pub fn parse(args: &[String]) -> Result<Parsed, String> {
    let mut json = false;
    let mut detach = false;
    let mut retry = false;
    let mut pos: Vec<String> = Vec::new();
    let mut flags: Vec<(String, String)> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            "--detach" => detach = true,
            "--retry" => retry = true,
            "-h" | "--help" | "help" if pos.is_empty() => {
                return Ok(Parsed {
                    what: What::Help,
                    json,
                });
            }
            f if f.starts_with("--") => {
                let v = it.next().ok_or_else(|| format!("{f} needs a value"))?;
                flags.push((f.to_string(), v.clone()));
            }
            _ => pos.push(a.clone()),
        }
    }
    let Some(cmd) = pos.first().cloned() else {
        return Ok(Parsed {
            what: What::Help,
            json,
        });
    };
    let one = |what: &str| -> Result<PathBuf, String> {
        match pos.get(1) {
            Some(p) if pos.len() == 2 => Ok(PathBuf::from(p)),
            _ => Err(format!("batch {what} takes one output file")),
        }
    };
    let what = match cmd.as_str() {
        "status" => What::Status(one("status")?),
        "stop" => What::Stop(one("stop")?),
        "run" | "estimate" => {
            let input = match pos.get(1) {
                Some(p) if pos.len() == 2 => PathBuf::from(p),
                _ => return Err(format!("batch {cmd} takes one input file")),
            };
            let get = |name: &str| flags.iter().rev().find(|(f, _)| f == name).map(|(_, v)| v);
            let template = text_or_file(get("--prompt").ok_or("--prompt is required")?)?;
            let model = get("--model").ok_or("--model is required")?.clone();
            let mut s = Settings::new(input, template, model);
            for (f, v) in &flags {
                match f.as_str() {
                    "--prompt" | "--model" => {}
                    "--out" => s.out = PathBuf::from(v),
                    "--concurrency" => {
                        s.concurrency = v
                            .parse()
                            .map_err(|_| format!("--concurrency is a number (got {v})"))?
                    }
                    "--schema" => {
                        let t = text_or_file(v)?;
                        s.schema = Some(
                            serde_json::from_str::<Value>(&t)
                                .map_err(|e| format!("--schema is not JSON: {e}"))?,
                        );
                    }
                    "--system" => s.system = Some(text_or_file(v)?),
                    "--provider" => s.provider = Some(v.clone()),
                    "--effort" => s.effort = Some(v.to_ascii_lowercase()),
                    "--max-tokens" => {
                        s.max_tokens = v
                            .parse()
                            .map_err(|_| format!("--max-tokens is a number (got {v})"))?
                    }
                    "--max-usd" => {
                        s.max_usd = v
                            .trim_start_matches('$')
                            .parse()
                            .map_err(|_| format!("--max-usd is a number (got {v})"))?
                    }
                    other => return Err(format!("unknown flag {other}")),
                }
            }
            s.retry = retry;
            s.validate()?;
            if cmd == "run" {
                What::Run {
                    settings: s,
                    detach,
                }
            } else {
                What::Estimate(s)
            }
        }
        other => return Err(format!("unknown batch command {other:?}; see batch help")),
    };
    Ok(Parsed { what, json })
}

/// The arguments that ask for `s` again (the detached child's command line).
pub fn to_args(s: &Settings) -> Vec<String> {
    let mut a = vec![
        "run".to_string(),
        s.input.to_string_lossy().into_owned(),
        "--prompt".into(),
        s.template.clone(),
        "--model".into(),
        s.model.clone(),
        "--out".into(),
        s.out.to_string_lossy().into_owned(),
        "--concurrency".into(),
        s.concurrency.to_string(),
        "--max-tokens".into(),
        s.max_tokens.to_string(),
        "--max-usd".into(),
        s.max_usd.to_string(),
    ];
    // A prompt that starts with `@` would read as a file: send it from one.
    if s.template.starts_with('@') {
        a[3] = format!("@{}", super::side_file(&s.out, "prompt.txt").display());
    }
    if let Some(x) = &s.schema {
        a.extend(["--schema".into(), x.to_string()]);
    }
    if let Some(x) = &s.system {
        if x.starts_with('@') {
            a.extend([
                "--system".into(),
                format!("@{}", super::side_file(&s.out, "system.txt").display()),
            ]);
        } else {
            a.extend(["--system".into(), x.clone()]);
        }
    }
    if let Some(x) = &s.provider {
        a.extend(["--provider".into(), x.clone()]);
    }
    if let Some(x) = &s.effort {
        a.extend(["--effort".into(), x.clone()]);
    }
    if s.retry {
        a.push("--retry".into());
    }
    a
}

/// Everything checked before a row is asked.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub settings: Settings,
    pub plan: Plan,
    pub rate: Option<Rate>,
    pub key: Option<String>,
}

/// The run's checks: the file, the prompt's fields, the output's settings,
/// the key, the price, and the estimate against the ceiling. Writes nothing.
pub fn prepare(
    s: Settings,
    config: Option<&Path>,
    home: Option<&Path>,
) -> Result<Prepared, String> {
    s.validate()?;
    // His cap per output file (blocker 2709): a Settings → Tuning value only
    // he changes; a ceiling above it is refused, naming it.
    let cap = crate::tuning::load(config).batch_cap_usd;
    if s.max_usd > cap + 1e-9 {
        return Err(format!(
            "max_usd {} is over the {} cap per output file; only Swaraag can raise it \
             (Settings → Tuning → Batch cap)",
            super::usd(s.max_usd),
            super::usd(cap)
        ));
    }
    let rows = super::read_rows(&s.input)?;
    if rows.is_empty() {
        return Err(format!("{} has no rows", s.input.display()));
    }
    let slots = super::slots(&s.template);
    if slots.is_empty() {
        return Err("the prompt names no {field}: every row would be asked the same thing".into());
    }
    for f in &slots {
        if !rows.iter().any(|r| super::field(r, f).is_some()) {
            let mut names: Vec<&str> = rows[0].keys().map(String::as_str).collect();
            names.truncate(20);
            return Err(format!(
                "no row has the field {f:?}; the first row's fields are {}",
                names.join(", ")
            ));
        }
    }
    super::check_output(&s, false)?;
    let (done, spent) = super::read_records(&s.out);
    let kind = s.engine_kind();
    let (rate, key) = match kind {
        EngineKind::OpenRouter => {
            let key = home.and_then(crate::agent::cross::key_from_file).ok_or(
                "no OpenRouter key at ~/.config/openrouter/key (a chat's secret card can keep a copy there)",
            )?;
            (super::openrouter_rate(config, s.model_id()), Some(key))
        }
        EngineKind::ClaudePlan => (None, None),
    };
    let plan = super::plan(&s, &rows, &done, spent, rate);
    if let Some(why) = plan.refusal(kind) {
        return Err(why);
    }
    Ok(Prepared {
        settings: s,
        plan,
        rate,
        key,
    })
}

/// The engine a prepared run asks.
pub fn engine_for(p: &Prepared) -> Arc<dyn Engine> {
    match p.settings.engine_kind() {
        EngineKind::OpenRouter => {
            Arc::new(OpenRouter::new(p.key.clone().unwrap_or_default(), p.rate))
        }
        EngineKind::ClaudePlan => Arc::new(ClaudePlan::new()),
    }
}

/// The prefix this binary takes the batch under: `nightloom batch …` for
/// the CLI, `nightloom-desktop --batch …` for the app.
pub fn self_prefix(exe: &Path) -> &'static str {
    match exe.file_stem().and_then(|s| s.to_str()) {
        Some("nightloom") => "batch",
        _ => DESKTOP_FLAG,
    }
}

/// Start the run in its own session, its output in `<out>.log`; its pid.
pub fn spawn_detached(p: &Prepared) -> Result<u32, String> {
    spawn_detached_from(p, None)
}

/// [`spawn_detached`] for a chat's tool (item 1278b): `chat` is the chat
/// the server serves, given to the child when the environment names none
/// (the place in the environment wins: it also knows an aside).
pub fn spawn_detached_from(p: &Prepared, chat: Option<&str>) -> Result<u32, String> {
    let s = &p.settings;
    // The lock first: a second start while a run holds it is refused here,
    // before it writes or removes anything (the first run's stop file
    // included). Held across the spawn; the child waits for it.
    let lock = super::lock_output(s)?;
    // Claim the output now, so a second start with other settings is
    // refused before the first child has written anything.
    super::claim_output(s)?;
    if s.template.starts_with('@') {
        std::fs::write(super::side_file(&s.out, "prompt.txt"), &s.template)
            .map_err(|e| e.to_string())?;
    }
    if let Some(x) = s.system.as_ref().filter(|x| x.starts_with('@')) {
        std::fs::write(super::side_file(&s.out, "system.txt"), x).map_err(|e| e.to_string())?;
    }
    let exe = std::env::current_exe().map_err(|e| format!("could not find this binary: {e}"))?;
    let log = std::fs::File::create(s.log_path())
        .map_err(|e| format!("could not make {}: {e}", s.log_path().display()))?;
    let err = log.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg(self_prefix(&exe))
        .args(to_args(s))
        .stdin(std::process::Stdio::null())
        .stdout(log)
        .stderr(err);
    if let Some(chat) = chat
        && super::runs::Place::from_env().chat.is_none()
    {
        cmd.env(super::runs::CHAT_ENV, chat);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is async-signal-safe; the child leaves the
        // caller's session so a chat's turn (or its shell) ending does not
        // end the run.
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("could not start the run: {e}"))?;
    drop(lock);
    Ok(child.id())
}

/// What `status` says about `out`.
pub fn status_text(out: &Path) -> Result<String, String> {
    let path = super::side_file(out, "progress.json");
    let mut p = super::read_progress(&path)
        .ok_or_else(|| format!("no batch progress at {}", path.display()))?;
    if p.state == "running" && !super::alive(p.pid) {
        p.state = "died".into();
        p.stop_reason = Some(format!(
            "the run (pid {}) is gone; see {} — run it again to resume",
            p.pid,
            super::side_file(out, "log").display()
        ));
    }
    Ok(p.summary())
}

/// Ask a running batch to send no more rows.
pub fn stop(out: &Path) -> Result<String, String> {
    std::fs::write(super::side_file(out, "stop"), b"stop").map_err(|e| e.to_string())?;
    Ok(format!(
        "Asked to stop: no more rows will be sent; rows in flight finish. {}",
        status_text(out).unwrap_or_default()
    ))
}

/// The text a successful start prints (tool and terminal alike).
pub fn started_text(p: &Prepared, pid: u32) -> String {
    let s = &p.settings;
    format!(
        "Started (pid {pid}) on {}: {} Output {}; progress {} (batch status <output> or \
         the batch_llm tool's status); log {}.",
        s.model,
        p.plan.line(s.engine_kind()),
        s.out.display(),
        s.progress_path().display(),
        s.log_path().display()
    )
}

pub async fn run(config: Option<&Path>, args: &[String]) -> (i32, String) {
    let parsed = match parse(args) {
        Ok(p) => p,
        Err(e) => return (1, format!("{e}\n\n{USAGE}")),
    };
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match parsed.what {
        What::Help => (0, USAGE.to_string()),
        What::Status(out) => match status_text(&out) {
            Ok(t) => (0, t),
            Err(e) => (1, e),
        },
        What::Stop(out) => match stop(&out) {
            Ok(t) => (0, t),
            Err(e) => (1, e),
        },
        What::Estimate(s) => match prepare(s, config, home.as_deref()) {
            Ok(p) if parsed.json => (0, super::plan_json(&p.plan, &p.settings).to_string()),
            Ok(p) => (0, p.plan.line(p.settings.engine_kind())),
            Err(e) => (1, format!("Refused: {e}")),
        },
        What::Run { settings, detach } => {
            let p = match prepare(settings, config, home.as_deref()) {
                Ok(p) => p,
                Err(e) => return (1, format!("Refused: {e}")),
            };
            if detach {
                return match spawn_detached(&p) {
                    Ok(pid) => (0, started_text(&p, pid)),
                    Err(e) => (1, e),
                };
            }
            eprintln!("{}", p.plan.line(p.settings.engine_kind()));
            let runner = Runner {
                engine: engine_for(&p),
                rate: p.rate,
                print_every: p.settings.concurrency.max(10),
                // Item 1278b: a run from a chat (its shell, or its tool's
                // detached child, which inherits the tool's place) is shown
                // in that chat.
                registry: config.map(|c| c.join(super::runs::DIR)),
                place: super::runs::Place::from_env(),
            };
            match super::run(&p.settings, &runner).await {
                Ok(o) if parsed.json => (
                    if o.progress.state == "done" { 0 } else { 2 },
                    serde_json::to_string(&o.progress).unwrap_or_default(),
                ),
                Ok(o) => (
                    if o.progress.state == "done" { 0 } else { 2 },
                    o.progress.summary(),
                ),
                Err(e) => (1, format!("Refused: {e}")),
            }
        }
    }
}

/// For the desktop binary: a runtime of its own, print, exit code.
pub fn run_blocking(args: &[String]) -> i32 {
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("nightloom batch: {e}");
            return 1;
        }
    };
    let config = crate::project::config_dir();
    let (code, text) = rt.block_on(run(config.as_deref(), args));
    if code == 1 {
        eprintln!("{text}");
    } else {
        println!("{text}");
    }
    code
}
