//! `batch_llm`: one prompt template over every row of a file, on a chosen
//! model, in parallel (nightshift item 1278, 2026-12-15).
//!
//! His words (item 1278): any chat can run this "without having to like
//! write its own llm.py". So a chat (the `batch_llm` tool, [`tool`]) or a
//! terminal (`nightloom-desktop --batch …`, [`cli`]) names:
//!
//! - an **input file**: JSON lines (one object per line) or CSV (a header
//!   row, then one row per record);
//! - a **prompt template** with `{field}` slots filled from each row
//!   ([`fill`]; `{a.b}` reads a nested field, `{{`/`}}` are literal braces,
//!   and a brace that does not name a field — `{"k": 1}` — stays as it is);
//! - a **model**: an OpenRouter id (`google/gemini-3.5-flash-lite`), or
//!   `plan:<model>` for his Claude Max plan through `claude -p`
//!   ([`engine`]);
//! - **concurrency** (default 4), an optional **JSON schema** for the
//!   answer, an optional pinned **provider** and reasoning **effort**, a
//!   per-row **max tokens**, and a **spend ceiling** (`max_usd`, default
//!   $1).
//!
//! It writes **`<input stem>.<model>.jsonl` beside the input** (or `out`):
//! one record per asked row — the input row, the answer, the error, the
//! cost, the finish reason, the provider that served it, and the token
//! counts, reasoning tokens included ([`Record`]). The file is append-only:
//! a re-run **skips rows already answered**; with `retry` it re-asks rows
//! whose newest record is an error or an empty answer, with the same
//! settings (a run with different settings on the same output is refused,
//! [`Meta`]). The newest record of a row is its answer.
//!
//! **Cost, before and during.** Before anything is asked, [`plan`] prints
//! the estimate: rows × (prompt tokens, counted from the filled prompts, at
//! ~4 characters a token) × the model's price, with the answer's length
//! taken from earlier answers in the same file when there are any, else
//! [`GUESS_OUTPUT_TOKENS`]. A run whose estimate, plus what the file has
//! already spent, is past the ceiling is refused. During the run every row
//! reserves its **worst case** (its prompt plus `max_tokens` of output at
//! the model's price) before it is sent, and no row is sent whose reserve
//! would take spent + reserved past the ceiling — so the ceiling holds even
//! if every answer runs to `max_tokens`. After each answer the measured
//! mean cost per row projects the rest; a projection past the ceiling stops
//! the run there rather than half-spending it. The ceiling counts the whole
//! output file, earlier runs included, so resuming cannot spend it twice.
//!
//! **Detached.** A chat's turn must be able to end while a long batch runs,
//! so `start` (tool) and `--detach` (terminal) check everything first —
//! the file, the template's fields, the key, the price, the estimate
//! against the ceiling, the settings against an existing output — and only
//! then start this same binary again in its own session, writing to
//! `<out>.log`. The run keeps `<out>.progress.json` current ([`Progress`]);
//! the tool's `status` reads it, and its `stop` (or a `<out>.stop` file)
//! stops new rows from being sent. From a terminal or a chat's background
//! shell, the foreground command prints progress and a summary and exits
//! when done — Claude Code's background-task notice is the "it finished"
//! signal there.

pub mod cli;
pub mod engine;
pub mod runs;
pub mod tool;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::StreamExt;
use futures::stream::FuturesUnordered;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub use engine::{Engine, Question, Reply};

/// Rows asked at once when the caller names no number.
pub const DEFAULT_CONCURRENCY: usize = 4;
/// The most rows asked at once (OpenRouter's per-key rate is the real limit).
pub const MAX_CONCURRENCY: usize = 32;
/// The spend ceiling when the caller names none, USD.
pub const DEFAULT_MAX_USD: f64 = 1.0;
/// An answer's token limit when the caller names none.
pub const DEFAULT_MAX_TOKENS: u32 = 2048;
/// The answer length the first estimate assumes, before any is measured.
pub const GUESS_OUTPUT_TOKENS: u64 = 300;
/// How long a run waits for the output's lock (its starter's hand-over).
const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(3);
/// Characters per token in the prompt estimate (a rough, slightly high count).
const CHARS_PER_TOKEN: usize = 4;
/// Tokens a chat-completions request adds around the prompt.
const OVERHEAD_TOKENS: u64 = 10;

/// What a run asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub input: PathBuf,
    pub out: PathBuf,
    pub template: String,
    /// The model as given: an OpenRouter id, or `plan:<model>`.
    pub model: String,
    pub system: Option<String>,
    pub concurrency: usize,
    pub schema: Option<Value>,
    pub provider: Option<String>,
    pub effort: Option<String>,
    pub max_tokens: u32,
    pub max_usd: f64,
    pub retry: bool,
}

impl Settings {
    /// Settings with the defaults, for `input` and `template` on `model`.
    pub fn new(input: PathBuf, template: String, model: String) -> Self {
        let out = default_out(&input, &model);
        Self {
            input,
            out,
            template,
            model,
            system: None,
            concurrency: DEFAULT_CONCURRENCY,
            schema: None,
            provider: None,
            effort: None,
            max_tokens: DEFAULT_MAX_TOKENS,
            max_usd: DEFAULT_MAX_USD,
            retry: false,
        }
    }

    /// The engine the model names.
    pub fn engine_kind(&self) -> EngineKind {
        EngineKind::of(&self.model)
    }

    /// The model id the engine is sent.
    pub fn model_id(&self) -> &str {
        self.model
            .strip_prefix(engine::PLAN_PREFIX)
            .unwrap_or(&self.model)
    }

    /// The settings that shape an answer: a re-run with other values would
    /// mix two experiments in one file.
    pub fn meta(&self) -> Meta {
        Meta {
            template: self.template.clone(),
            model: self.model.clone(),
            system: self.system.clone(),
            schema: self.schema.clone(),
            provider: self.provider.clone(),
            effort: self.effort.clone(),
            max_tokens: self.max_tokens,
        }
    }

    pub fn progress_path(&self) -> PathBuf {
        side_file(&self.out, "progress.json")
    }
    pub fn meta_path(&self) -> PathBuf {
        side_file(&self.out, "batch.json")
    }
    pub fn stop_path(&self) -> PathBuf {
        side_file(&self.out, "stop")
    }
    pub fn log_path(&self) -> PathBuf {
        side_file(&self.out, "log")
    }

    /// The checks no row needs: numbers in range.
    pub fn validate(&self) -> Result<(), String> {
        if self.template.trim().is_empty() {
            return Err("the prompt template is empty".into());
        }
        if self.model.trim().is_empty() {
            return Err("no model named".into());
        }
        if self.concurrency == 0 || self.concurrency > MAX_CONCURRENCY {
            return Err(format!(
                "concurrency must be 1 to {MAX_CONCURRENCY} (got {})",
                self.concurrency
            ));
        }
        if !(self.max_usd.is_finite() && self.max_usd > 0.0) {
            return Err(format!(
                "the spend ceiling must be above $0 (got {})",
                self.max_usd
            ));
        }
        if self.max_tokens == 0 {
            return Err("max tokens must be at least 1".into());
        }
        if let Some(e) = &self.effort
            && !["minimal", "low", "medium", "high"].contains(&e.as_str())
        {
            return Err(format!(
                "effort must be minimal, low, medium or high (got {e:?})"
            ));
        }
        if let Some(s) = &self.schema
            && !s.is_object()
        {
            return Err("the schema must be a JSON object".into());
        }
        if self.out == self.input {
            return Err("the output file cannot be the input file".into());
        }
        Ok(())
    }
}

/// Which engine answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineKind {
    /// OpenRouter's chat completions: real money, per token.
    OpenRouter,
    /// `claude -p` on his Max plan: no money, his plan quota.
    ClaudePlan,
}

impl EngineKind {
    pub fn of(model: &str) -> Self {
        if model.starts_with(engine::PLAN_PREFIX) {
            Self::ClaudePlan
        } else {
            Self::OpenRouter
        }
    }
}

/// `<dir>/<stem>.<model slug>.jsonl` beside `input`.
pub fn default_out(input: &Path, model: &str) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "batch".into());
    let slug: String = model
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    input.with_file_name(format!("{stem}.{slug}.jsonl"))
}

/// `<out>.<ext>`: `answers.jsonl` → `answers.jsonl.progress.json`.
pub fn side_file(out: &Path, ext: &str) -> PathBuf {
    let mut name = out.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(ext);
    out.with_file_name(name)
}

/// The settings an output file was made with (`<out>.batch.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub template: String,
    pub model: String,
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default)]
    pub schema: Option<Value>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    pub max_tokens: u32,
}

impl Meta {
    /// The fields that differ, by name.
    pub fn differences(&self, other: &Meta) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.template != other.template {
            out.push("prompt");
        }
        if self.model != other.model {
            out.push("model");
        }
        if self.system != other.system {
            out.push("system");
        }
        if self.schema != other.schema {
            out.push("schema");
        }
        if self.provider != other.provider {
            out.push("provider");
        }
        if self.effort != other.effort {
            out.push("effort");
        }
        if self.max_tokens != other.max_tokens {
            out.push("max_tokens");
        }
        out
    }
}

// ---- input ------------------------------------------------------------------

/// The rows of `path`: CSV when its extension says so, else JSON lines.
pub fn read_rows(path: &Path) -> Result<Vec<Map<String, Value>>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    let csv = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    if csv {
        parse_csv(&text)
    } else {
        parse_jsonl(&text)
    }
}

pub fn parse_jsonl(text: &str) -> Result<Vec<Map<String, Value>>, String> {
    let mut rows = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(Value::Object(m)) => rows.push(m),
            Ok(_) => return Err(format!("line {} is not a JSON object", n + 1)),
            Err(e) => return Err(format!("line {} is not JSON: {e}", n + 1)),
        }
    }
    Ok(rows)
}

/// RFC 4180 CSV: a header row, quoted fields (`""` inside is a quote, and a
/// quoted field may span lines). Every value is a string.
pub fn parse_csv(text: &str) -> Result<Vec<Map<String, Value>>, String> {
    let records = csv_records(text.strip_prefix('\u{feff}').unwrap_or(text))?;
    let mut it = records.into_iter();
    let Some(header) = it.next() else {
        return Ok(Vec::new());
    };
    let mut rows = Vec::new();
    for (n, rec) in it.enumerate() {
        if rec.len() == 1 && rec[0].is_empty() {
            continue;
        }
        if rec.len() != header.len() {
            return Err(format!(
                "CSV record {} has {} fields; the header has {}",
                n + 1,
                rec.len(),
                header.len()
            ));
        }
        rows.push(
            header
                .iter()
                .cloned()
                .zip(rec.into_iter().map(Value::String))
                .collect(),
        );
    }
    Ok(rows)
}

fn csv_records(text: &str) -> Result<Vec<Vec<String>>, String> {
    let mut records = Vec::new();
    let mut rec = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            ',' => rec.push(std::mem::take(&mut field)),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => {
                rec.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut rec));
                any = false;
            }
            _ => field.push(c),
        }
    }
    if quoted {
        return Err("the CSV ends inside a quoted field".into());
    }
    if any {
        rec.push(field);
        records.push(rec);
    }
    Ok(records)
}

// ---- the template -----------------------------------------------------------

fn slot_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
        && !s.starts_with(' ')
        && !s.ends_with(' ')
}

/// The pieces of a template: literal text and slot names.
enum Piece<'a> {
    Text(&'a str),
    Slot(&'a str),
}

fn pieces(template: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = template;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("{{") {
            out.push(Piece::Text("{"));
            rest = r;
            continue;
        }
        if let Some(r) = rest.strip_prefix("}}") {
            out.push(Piece::Text("}"));
            rest = r;
            continue;
        }
        if rest.starts_with('{')
            && let Some(end) = rest.find('}')
            && slot_name(&rest[1..end])
        {
            out.push(Piece::Slot(&rest[1..end]));
            rest = &rest[end + 1..];
            continue;
        }
        // Up to the next brace (a lone one is literal text).
        let next = rest[1..].find(['{', '}']).map_or(rest.len(), |i| i + 1);
        out.push(Piece::Text(&rest[..next]));
        rest = &rest[next..];
    }
    out
}

/// The slot names a template uses, in order of first use.
pub fn slots(template: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    pieces(template)
        .into_iter()
        .filter_map(|p| match p {
            Piece::Slot(s) if seen.insert(s) => Some(s.to_string()),
            _ => None,
        })
        .collect()
}

/// A row's field: the key itself, else a dotted path into nested objects.
pub fn field<'a>(row: &'a Map<String, Value>, name: &str) -> Option<&'a Value> {
    if let Some(v) = row.get(name) {
        return Some(v);
    }
    let mut parts = name.split('.');
    let mut v = row.get(parts.next()?)?;
    for p in parts {
        v = match v {
            Value::Object(m) => m.get(p)?,
            Value::Array(a) => a.get(p.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(v)
}

fn render(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// The template filled from `row`, or the first field it lacks.
pub fn fill(template: &str, row: &Map<String, Value>) -> Result<String, String> {
    let mut out = String::with_capacity(template.len());
    for p in pieces(template) {
        match p {
            Piece::Text(t) => out.push_str(t),
            Piece::Slot(s) => match field(row, s) {
                Some(v) => out.push_str(&render(v)),
                None => return Err(format!("the row has no field {s:?}")),
            },
        }
    }
    Ok(out)
}

// ---- the output file --------------------------------------------------------

/// One asked row, as a line of the output file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// The row's place in the input, from 0 (blank lines not counted).
    pub row: usize,
    pub input: Map<String, Value>,
    pub answer: Option<String>,
    /// The answer read as JSON, when a schema was given and it parsed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parsed: Option<Value>,
    pub error: Option<String>,
    /// USD this row cost (0 on his plan).
    pub cost_usd: f64,
    /// What the API would have charged, on his plan (`claude -p`'s figure).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_equiv_usd: Option<f64>,
    /// `cost_usd` holds a reserve for calls that may have been billed but
    /// whose cost never came back (a timeout, a cut connection, an
    /// unreadable reply): counted high, so a resume cannot pass the ceiling.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cost_estimated: bool,
    pub model: String,
    pub provider: Option<String>,
    pub finish_reason: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    /// 1 for the first ask of a row, 2 for its first retry, …
    pub attempt: u32,
    pub at: String,
}

impl Record {
    /// Answered: an answer with text in it and no error.
    pub fn ok(&self) -> bool {
        self.error.is_none() && self.answer.as_deref().is_some_and(|a| !a.trim().is_empty())
    }
}

/// The newest record of each row in `out`, and the file's total spend. A
/// line that does not read (a run killed mid-write) is skipped.
pub fn read_records(out: &Path) -> (BTreeMap<usize, Record>, f64) {
    let mut by_row = BTreeMap::new();
    let mut spent = 0.0;
    let Ok(text) = std::fs::read_to_string(out) else {
        return (by_row, spent);
    };
    for line in text.lines() {
        if let Ok(r) = serde_json::from_str::<Record>(line) {
            spent += r.cost_usd;
            by_row.insert(r.row, r);
        }
    }
    (by_row, spent)
}

/// Rows to ask: never asked, and (with `retry`) those whose newest record
/// failed or came back empty.
pub fn todo(rows: usize, done: &BTreeMap<usize, Record>, retry: bool) -> Vec<usize> {
    (0..rows)
        .filter(|i| match done.get(i) {
            None => true,
            Some(r) => retry && !r.ok(),
        })
        .collect()
}

// ---- estimate and ceiling ---------------------------------------------------

/// Tokens a prompt is estimated at (rough: ~4 characters a token).
pub fn estimate_tokens(text: &str) -> u64 {
    text.chars().count().div_ceil(CHARS_PER_TOKEN) as u64 + OVERHEAD_TOKENS
}

/// USD per million tokens, in and out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rate {
    pub input: f64,
    pub output: f64,
}

impl Rate {
    pub fn cost(&self, input_tokens: u64, output_tokens: u64) -> f64 {
        (input_tokens as f64 * self.input + output_tokens as f64 * self.output) / 1_000_000.0
    }
}

/// The OpenRouter price of `model`: the fetched list (`openrouter-prices.json`
/// in the config dir) over the built-in rows. `None`: no row for it.
pub fn openrouter_rate(config: Option<&Path>, model: &str) -> Option<Rate> {
    use nightloom_providers::ProviderKind;
    use nightloom_providers::pricing;
    if pricing::openrouter_live_rows() == 0
        && let Some(c) = config.and_then(crate::openrouter_prices::load)
    {
        pricing::set_openrouter_live(c.rows);
    }
    let l = pricing::lookup(ProviderKind::Openrouter, model)?;
    // A sibling row (another model's price, borrowed by prefix) is a
    // guess, and a ceiling built on a guess is not a ceiling.
    if l.estimated() {
        return None;
    }
    // The worst of the two rate cards (a long prompt's is dearer): the
    // reserve and `provider.max_price` are built on it.
    let long = l.price.long_prompt;
    Some(Rate {
        input: long.map_or(l.price.input, |lp| lp.input.max(l.price.input)),
        output: long.map_or(l.price.output, |lp| lp.output.max(l.price.output)),
    })
}

/// A prompt's tokens at most: its UTF-8 bytes (a byte-level tokenizer
/// never makes more tokens than bytes), plus the request's overhead.
pub fn worst_tokens(text: &str) -> u64 {
    text.len() as u64 + OVERHEAD_TOKENS
}

/// A row's worst-case cost: every prompt byte a token, and `max_tokens`
/// of output (reasoning included: billed as output), at `rate` — which is
/// also sent as `provider.max_price`, so no provider charges more.
pub fn worst_cost(rate: Rate, prompt: &str, system: Option<&str>, max_tokens: u32) -> f64 {
    rate.cost(
        worst_tokens(prompt) + system.map_or(0, worst_tokens),
        max_tokens as u64,
    )
}

// ---- the output lock ----------------------------------------------------------

/// `<out>.lock`, held (flock, exclusive) for a whole run: a second run on
/// the same output is refused before it writes or removes anything.
pub struct OutLock(#[allow(dead_code)] std::fs::File);

pub fn lock_output(s: &Settings) -> Result<OutLock, String> {
    if let Some(dir) = s.out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let path = side_file(&s.out, "lock");
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| format!("could not open {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        // SAFETY: a plain flock on a descriptor this function owns.
        let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if r != 0 {
            let pid = read_progress(&s.progress_path())
                .map(|p| format!(" (pid {})", p.pid))
                .unwrap_or_default();
            return Err(format!(
                "another batch is running on {}{pid}; wait for it, or stop it with batch stop",
                s.out.display()
            ));
        }
    }
    Ok(OutLock(f))
}

/// What a run will ask and what it should cost, before anything is sent.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plan {
    pub rows: usize,
    pub already_answered: usize,
    pub to_ask: usize,
    /// Rows to ask whose prompt could not be filled (they become error
    /// records without a call).
    pub unfillable: usize,
    pub prompt_tokens: u64,
    /// The answer length assumed per row, and whether it was measured.
    pub output_tokens_per_row: u64,
    pub output_measured: bool,
    pub estimate_usd: Option<f64>,
    /// Every row at `max_tokens`.
    pub worst_usd: Option<f64>,
    /// What the output file has already spent.
    pub spent_usd: f64,
    pub max_usd: f64,
    pub rate: Option<(f64, f64)>,
}

impl Plan {
    /// Whether the ceiling allows the run to start.
    pub fn refusal(&self, kind: EngineKind) -> Option<String> {
        if kind == EngineKind::ClaudePlan {
            return None;
        }
        let Some(est) = self.estimate_usd else {
            return Some(
                "no price is known for this model, so its cost cannot be estimated; \
                 use an OpenRouter id from openrouter.ai/models"
                    .into(),
            );
        };
        (self.spent_usd + est > self.max_usd).then(|| {
            format!(
                "the estimate is {} (plus {} already spent on this file), past the {} ceiling; \
                 raise max_usd or ask fewer rows",
                usd(est),
                usd(self.spent_usd),
                usd(self.max_usd)
            )
        })
    }

    pub fn line(&self, kind: EngineKind) -> String {
        let rows = format!(
            "{} rows: {} to ask, {} already answered",
            self.rows, self.to_ask, self.already_answered
        );
        let unf = if self.unfillable > 0 {
            format!(
                " ({} lack a field the prompt names and will be recorded as errors)",
                self.unfillable
            )
        } else {
            String::new()
        };
        let out = format!(
            "~{} prompt tokens, ~{} answer tokens a row ({})",
            self.prompt_tokens,
            self.output_tokens_per_row,
            if self.output_measured {
                "measured from earlier answers"
            } else {
                "a guess until the first answers"
            }
        );
        let cost = match (kind, self.estimate_usd, self.worst_usd) {
            (EngineKind::ClaudePlan, _, _) => "on his Claude plan: no money, plan quota".into(),
            (_, Some(e), Some(w)) => format!(
                "estimate {} (worst case {}), ceiling {}{}",
                usd(e),
                usd(w),
                usd(self.max_usd),
                if self.spent_usd > 0.0 {
                    format!(", {} already spent on this file", usd(self.spent_usd))
                } else {
                    String::new()
                }
            ),
            _ => "no price known for this model".into(),
        };
        format!("{rows}{unf}; {out}; {cost}.")
    }
}

pub fn usd(x: f64) -> String {
    if x < 0.01 && x > 0.0 {
        format!("${x:.6}").trim_end_matches('0').to_string()
    } else {
        format!("${x:.2}")
    }
}

/// The run's plan: rows, fills, the estimate. Reads the input and the output.
pub fn plan(
    s: &Settings,
    rows: &[Map<String, Value>],
    done: &BTreeMap<usize, Record>,
    spent: f64,
    rate: Option<Rate>,
) -> Plan {
    let ask = todo(rows.len(), done, s.retry);
    let mut prompt_tokens = 0;
    let mut worst_prompt = 0;
    let mut unfillable = 0;
    let system_tokens = s.system.as_deref().map_or(0, estimate_tokens);
    let system_worst = s.system.as_deref().map_or(0, worst_tokens);
    for &i in &ask {
        match fill(&s.template, &rows[i]) {
            Ok(p) => {
                prompt_tokens += estimate_tokens(&p) + system_tokens;
                worst_prompt += worst_tokens(&p) + system_worst;
            }
            Err(_) => unfillable += 1,
        }
    }
    let answered: Vec<&Record> = done.values().filter(|r| r.ok()).collect();
    let (per_row, measured) = if answered.is_empty() {
        (GUESS_OUTPUT_TOKENS.min(s.max_tokens as u64), false)
    } else {
        (
            answered.iter().map(|r| r.output_tokens).sum::<u64>() / answered.len() as u64,
            true,
        )
    };
    let asked = (ask.len() - unfillable) as u64;
    Plan {
        rows: rows.len(),
        already_answered: done
            .iter()
            .filter(|(i, r)| **i < rows.len() && r.ok())
            .count(),
        to_ask: ask.len(),
        unfillable,
        prompt_tokens,
        output_tokens_per_row: per_row,
        output_measured: measured,
        estimate_usd: rate.map(|r| r.cost(prompt_tokens, per_row * asked)),
        worst_usd: rate.map(|r| r.cost(worst_prompt, s.max_tokens as u64 * asked)),
        spent_usd: spent,
        max_usd: s.max_usd,
        rate: rate.map(|r| (r.input, r.output)),
    }
}

// ---- progress ---------------------------------------------------------------

/// `<out>.progress.json`: what the run is doing, rewritten after every row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// `running`, `done`, `stopped` (ceiling or stop file) or `failed`.
    pub state: String,
    pub pid: u32,
    pub out: PathBuf,
    pub model: String,
    pub rows: usize,
    pub to_ask: usize,
    pub asked: usize,
    pub answered: usize,
    pub errors: usize,
    pub not_asked: usize,
    pub spent_usd: f64,
    /// The whole file's spend, earlier runs included.
    pub file_spent_usd: f64,
    pub estimate_usd: Option<f64>,
    pub max_usd: f64,
    pub started: String,
    pub updated: String,
    #[serde(default)]
    pub stop_reason: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
}

impl Progress {
    pub fn summary(&self) -> String {
        let head = match self.state.as_str() {
            "running" => "Running".to_string(),
            "done" => "Done".to_string(),
            "stopped" => "Stopped".to_string(),
            other => format!("Ended ({other})"),
        };
        let mut s = format!(
            "{head}: {} of {} rows asked on {} — {} answered, {} errors{}; spent {} \
             (file total {}, ceiling {}). Output: {}",
            self.asked,
            self.to_ask,
            self.model,
            self.answered,
            self.errors,
            if self.not_asked > 0 {
                format!(", {} not asked", self.not_asked)
            } else {
                String::new()
            },
            usd(self.spent_usd),
            usd(self.file_spent_usd),
            usd(self.max_usd),
            self.out.display()
        );
        if let Some(r) = &self.stop_reason {
            s.push_str(&format!(". Why it stopped: {r}"));
        }
        if let Some(e) = &self.last_error {
            s.push_str(&format!(". Last error: {e}"));
        }
        s
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = side_file(path, &format!("{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

pub fn read_progress(path: &Path) -> Option<Progress> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn now() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// Check `out` against its meta (refuse other settings), or write the meta.
pub fn claim_output(s: &Settings) -> Result<(), String> {
    check_output(s, true)
}

/// [`claim_output`]; with `write` false, only the check (nothing written).
pub fn check_output(s: &Settings, write: bool) -> Result<(), String> {
    let mine = s.meta();
    if let Ok(bytes) = std::fs::read(s.meta_path()) {
        let theirs: Meta = serde_json::from_slice(&bytes)
            .map_err(|e| format!("{} does not read: {e}", s.meta_path().display()))?;
        let diff = theirs.differences(&mine);
        if !diff.is_empty() {
            return Err(format!(
                "{} was made with a different {}; name another output file (out) \
                 so two settings never mix in one file",
                s.out.display(),
                diff.join(", ")
            ));
        }
        return Ok(());
    }
    if s.out.exists() {
        return Err(format!(
            "{} exists and was not made by batch_llm; name another output file",
            s.out.display()
        ));
    }
    if !write {
        return Ok(());
    }
    if let Some(dir) = s.out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    write_atomic(
        &s.meta_path(),
        &serde_json::to_vec_pretty(&mine).map_err(|e| e.to_string())?,
    )
}

/// Whether a running batch's pid is alive.
pub fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: signal 0 sends nothing; it only asks whether the pid exists.
        unsafe { libc::kill(pid as i32, 0) == 0 }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

// ---- the answer against the schema -----------------------------------------

/// The answer read as JSON (a ```json fence stripped), checked against the
/// schema's top level: its `type` and its `required` keys. Not a whole
/// JSON Schema validator; OpenRouter's strict `json_schema` mode holds the
/// rest where the provider supports it.
pub fn check_answer(answer: &str, schema: &Value) -> Result<Value, String> {
    let t = answer.trim();
    let t = t
        .strip_prefix("```json")
        .or_else(|| t.strip_prefix("```"))
        .and_then(|r| r.strip_suffix("```"))
        .map_or(t, str::trim);
    let v: Value = serde_json::from_str(t).map_err(|e| format!("the answer is not JSON ({e})"))?;
    let ty = schema.get("type").and_then(Value::as_str);
    let ok_type = match ty {
        Some("object") => v.is_object(),
        Some("array") => v.is_array(),
        Some("string") => v.is_string(),
        Some("number") => v.is_number(),
        Some("integer") => v.is_i64() || v.is_u64(),
        Some("boolean") => v.is_boolean(),
        _ => true,
    };
    if !ok_type {
        return Err(format!(
            "the answer is not a JSON {}",
            ty.unwrap_or("value")
        ));
    }
    if let (Some(req), Some(obj)) = (
        schema.get("required").and_then(Value::as_array),
        v.as_object(),
    ) {
        let missing: Vec<&str> = req
            .iter()
            .filter_map(Value::as_str)
            .filter(|k| !obj.contains_key(*k))
            .collect();
        if !missing.is_empty() {
            return Err(format!("the answer lacks {}", missing.join(", ")));
        }
    }
    Ok(v)
}

// ---- the run ----------------------------------------------------------------

/// How a run ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub progress: Progress,
}

/// What [`run`] needs besides the settings.
pub struct Runner {
    pub engine: Arc<dyn Engine>,
    /// The price, for the reserve and the projection (`None` on his plan).
    pub rate: Option<Rate>,
    /// Rows per progress line on stderr (0: none).
    pub print_every: usize,
    /// The app's registry folder (`<config>/batches`, item 1278b), where a
    /// run started from a chat says so; `None` registers nothing.
    pub registry: Option<PathBuf>,
    /// The chat (and aside) it was started from.
    pub place: runs::Place,
}

/// Ask every row to ask; append each record to `out`; keep the progress
/// file current. The ceiling holds as the module doc says.
pub async fn run(s: &Settings, r: &Runner) -> Result<Outcome, String> {
    s.validate()?;
    let rows = read_rows(&s.input)?;
    // Held to the end of the run; nothing is written or removed before it.
    // A detached child waits briefly for its starter to let go of it.
    let waited = std::time::Instant::now();
    let _lock = loop {
        match lock_output(s) {
            Ok(l) => break l,
            Err(_) if waited.elapsed() < LOCK_WAIT => {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await
            }
            Err(e) => return Err(e),
        }
    };
    claim_output(s)?;
    let (done, file_spent_before) = read_records(&s.out);
    let p = plan(s, &rows, &done, file_spent_before, r.rate);
    let ask = todo(rows.len(), &done, s.retry);
    let kind = s.engine_kind();
    let _ = std::fs::remove_file(s.stop_path());

    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&s.out)
        .map_err(|e| format!("could not open {}: {e}", s.out.display()))?;
    let mut prog = Progress {
        state: "running".into(),
        pid: std::process::id(),
        out: s.out.clone(),
        model: s.model.clone(),
        rows: rows.len(),
        to_ask: ask.len(),
        asked: 0,
        answered: 0,
        errors: 0,
        not_asked: 0,
        spent_usd: 0.0,
        file_spent_usd: file_spent_before,
        estimate_usd: p.estimate_usd,
        max_usd: s.max_usd,
        started: now(),
        updated: now(),
        stop_reason: None,
        last_error: None,
    };
    if let Some(why) = p.refusal(kind) {
        prog.state = "stopped".into();
        prog.not_asked = ask.len();
        prog.stop_reason = Some(why.clone());
        save_progress(s, &mut prog);
        return Err(why);
    }
    save_progress(s, &mut prog);
    // Item 1278b: the chat that started it shows it, and hears its end.
    if let Some(dir) = &r.registry {
        let _ = runs::register(dir, &s.out, &r.place);
    }

    // Each row's question, its worst-case cost, and its attempt number.
    let money = kind == EngineKind::OpenRouter;
    let mut queue = ask.iter().copied().peekable();
    let mut inflight = FuturesUnordered::new();
    let mut reserved = 0.0_f64;
    let mut stop: Option<String> = None;
    let mut ok_costs: Vec<f64> = Vec::new();
    let mut remaining = ask.len();

    loop {
        while stop.is_none() && inflight.len() < s.concurrency {
            let Some(&i) = queue.peek() else { break };
            if s.stop_path().exists() {
                stop = Some("asked to stop (the stop file)".into());
                break;
            }
            let attempt = done.get(&i).map_or(1, |d| d.attempt + 1);
            let row = rows[i].clone();
            let prompt = match fill(&s.template, &row) {
                Ok(p) => p,
                Err(e) => {
                    queue.next();
                    remaining -= 1;
                    let rec = error_record(s, i, row, e, attempt);
                    append(&mut out, &rec)?;
                    prog.asked += 1;
                    prog.errors += 1;
                    prog.last_error = rec.error.clone();
                    save_progress(s, &mut prog);
                    continue;
                }
            };
            let worst = r.rate.filter(|_| money).map_or(0.0, |rate| {
                worst_cost(rate, &prompt, s.system.as_deref(), s.max_tokens)
            });
            let total_spent = file_spent_before + prog.spent_usd;
            if money && total_spent + reserved + worst > s.max_usd {
                // Rows in flight may come back under their reserve: wait
                // for them before deciding the ceiling is reached.
                if !inflight.is_empty() {
                    break;
                }
                stop = Some(format!(
                    "the next row could cost up to {} and {} is spent or held against the {} ceiling",
                    usd(worst),
                    usd(total_spent + reserved),
                    usd(s.max_usd)
                ));
                break;
            }
            queue.next();
            reserved += worst;
            let q = Question {
                model: s.model_id().to_string(),
                prompt,
                system: s.system.clone(),
                schema: s.schema.clone(),
                provider: s.provider.clone(),
                effort: s.effort.clone(),
                max_tokens: s.max_tokens,
                max_price: r.rate.filter(|_| money),
            };
            let engine = Arc::clone(&r.engine);
            inflight.push(async move {
                let reply = engine.ask(&q).await;
                (i, row, worst, attempt, reply)
            });
        }
        let Some((i, row, worst, attempt, reply)) = inflight.next().await else {
            break;
        };
        reserved -= worst;
        remaining -= 1;
        let rec = record(s, i, row, attempt, reply, worst);
        if money && worst > 0.0 && rec.cost_usd > worst + 1e-12 && stop.is_none() {
            stop = Some(format!(
                "row {i} cost {}, over its {} reserve; stopped so the ceiling holds",
                usd(rec.cost_usd),
                usd(worst)
            ));
        }
        append(&mut out, &rec)?;
        prog.asked += 1;
        prog.spent_usd += rec.cost_usd;
        prog.file_spent_usd = file_spent_before + prog.spent_usd;
        if rec.ok() {
            prog.answered += 1;
            ok_costs.push(rec.cost_usd);
        } else {
            prog.errors += 1;
            prog.last_error = rec.error.clone();
        }
        // The measured projection: the rest at the mean cost so far.
        if money && stop.is_none() && !ok_costs.is_empty() {
            let mean = ok_costs.iter().sum::<f64>() / ok_costs.len() as f64;
            let left = remaining as f64;
            let projected = prog.file_spent_usd + reserved + mean * left;
            if projected > s.max_usd && left > 0.0 {
                stop = Some(format!(
                    "measured {} a row; the {} rows left would take the file to ~{}, \
                     past the {} ceiling",
                    usd(mean),
                    remaining,
                    usd(projected),
                    usd(s.max_usd)
                ));
            }
        }
        if r.print_every > 0 && prog.asked.is_multiple_of(r.print_every) {
            eprintln!("{}", prog.summary());
        }
        save_progress(s, &mut prog);
    }
    prog.not_asked = prog.to_ask - prog.asked;
    prog.state = if stop.is_some() && prog.not_asked > 0 {
        "stopped".into()
    } else {
        "done".into()
    };
    prog.stop_reason = stop.filter(|_| prog.not_asked > 0);
    save_progress(s, &mut prog);
    Ok(Outcome { progress: prog })
}

fn save_progress(s: &Settings, p: &mut Progress) {
    p.updated = now();
    if let Ok(bytes) = serde_json::to_vec_pretty(p) {
        let _ = write_atomic(&s.progress_path(), &bytes);
    }
}

fn append(out: &mut std::fs::File, rec: &Record) -> Result<(), String> {
    let mut line = serde_json::to_vec(rec).map_err(|e| e.to_string())?;
    line.push(b'\n');
    out.write_all(&line)
        .and_then(|_| out.flush())
        .map_err(|e| format!("could not write the output: {e}"))
}

fn error_record(
    s: &Settings,
    row: usize,
    input: Map<String, Value>,
    error: String,
    attempt: u32,
) -> Record {
    Record {
        row,
        input,
        answer: None,
        parsed: None,
        error: Some(error),
        cost_usd: 0.0,
        plan_equiv_usd: None,
        cost_estimated: false,
        model: s.model.clone(),
        provider: None,
        finish_reason: None,
        input_tokens: 0,
        output_tokens: 0,
        reasoning_tokens: 0,
        attempt,
        at: now(),
    }
}

fn record(
    s: &Settings,
    row: usize,
    input: Map<String, Value>,
    attempt: u32,
    reply: Reply,
    reserve: f64,
) -> Record {
    let mut error = reply.error;
    let answer = reply.answer;
    let mut parsed = None;
    if error.is_none() {
        match answer.as_deref().map(str::trim) {
            None | Some("") => {
                error = Some(format!(
                    "empty answer (finish reason {})",
                    reply.finish_reason.as_deref().unwrap_or("unknown")
                ))
            }
            Some(a) => {
                if let Some(schema) = &s.schema {
                    match check_answer(a, schema) {
                        Ok(v) => parsed = Some(v),
                        Err(e) => error = Some(e),
                    }
                }
            }
        }
    }
    Record {
        row,
        input,
        answer,
        parsed,
        error,
        cost_usd: reply.cost_usd + reply.possibly_billed as f64 * reserve,
        cost_estimated: reply.possibly_billed > 0 && reserve > 0.0,
        plan_equiv_usd: reply.plan_equiv_usd,
        model: reply.model.unwrap_or_else(|| s.model.clone()),
        provider: reply.provider,
        finish_reason: reply.finish_reason,
        input_tokens: reply.input_tokens,
        output_tokens: reply.output_tokens,
        reasoning_tokens: reply.reasoning_tokens,
        attempt,
        at: now(),
    }
}

/// The JSON a tool or `--json` prints for a plan.
pub fn plan_json(p: &Plan, s: &Settings) -> Value {
    json!({
        "plan": p,
        "out": s.out,
        "progress": s.progress_path(),
        "model": s.model,
    })
}
