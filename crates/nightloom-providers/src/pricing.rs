//! Per-(provider, model) token prices, in USD per million tokens.
//!
//! The sibling of [`crate::limits`], and static for the same reasons: no
//! network, no cost, works offline. Where that module answers "how much room
//! is left", this one answers "what did that cost" — the question a
//! model-agnostic harness has to be able to answer, since switching provider
//! mid-session is a supported move here and a 15x price difference between
//! two models that both work is the interesting part of the comparison.
//!
//! # Refreshing these numbers
//!
//! Checked 2026-08-18, from two independent sources that agreed on every
//! first-party model:
//!
//! - **OpenRouter** `GET /api/v1/models` publishes `pricing.prompt` /
//!   `.completion` / `.input_cache_read` / `.input_cache_write` per token, for
//!   every model it proxies, and needs no API key.
//! - **models.dev** `api.json` publishes `cost.input` / `.output` /
//!   `.cache_read` / `.cache_write` per million tokens, for 191 providers.
//!
//! No vendor's own management endpoint carries prices — not Anthropic's
//! `/v1/models`, not Gemini's, not Groq's — which is why this table cannot be
//! refreshed the way `limits.rs` can.
//!
//! A model with no verified price is **absent**, and absent means `None` all
//! the way to the UI, which then shows tokens without a dollar figure. The
//! failure modes are not symmetric: no number reads as "we don't know", and a
//! guessed number reads as a bill.

use crate::registry::ProviderKind;
use nightloom_core::Usage;
use serde::{Deserialize, Serialize};

/// What a model charges, in USD per million tokens.
///
/// Cache rates are `Option` because "this vendor does not bill cache reads
/// separately" and "cache reads are free" are different claims, and only the
/// second is safe to compute with. A `None` read rate falls back to the full
/// input rate in [`Price::cost`], which overstates rather than understates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    /// Discounted rate for prompt tokens served from cache.
    pub cache_read: Option<f64>,
    /// Premium rate for prompt tokens written into the cache. Only Anthropic
    /// bills this; elsewhere a cache write is priced as ordinary input.
    pub cache_write: Option<f64>,
    /// A second rate card for long prompts (blocker 2451: Haiku 5.5 bills a
    /// request whose prompt is over 100K tokens at 5x, every token of it).
    /// Absent in prices recorded before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_prompt: Option<LongPrompt>,
}

/// The rates a request pays when its whole prompt — fresh input, cache reads
/// and cache writes together, `Usage::input_tokens` — is over
/// `above_tokens`. They replace all four rates for that request, output
/// included (the claude-api skill: "two rate cards, chosen by prompt length").
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LongPrompt {
    pub above_tokens: u64,
    pub input: f64,
    pub output: f64,
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
}

const fn p(input: f64, output: f64) -> Price {
    Price {
        input,
        output,
        cache_read: None,
        cache_write: None,
        long_prompt: None,
    }
}

const fn pc(input: f64, output: f64, cache_read: f64) -> Price {
    Price {
        input,
        output,
        cache_read: Some(cache_read),
        cache_write: None,
        long_prompt: None,
    }
}

const fn pcw(input: f64, output: f64, cache_read: f64, cache_write: f64) -> Price {
    Price {
        input,
        output,
        cache_read: Some(cache_read),
        cache_write: Some(cache_write),
        long_prompt: None,
    }
}

const PER_MTOK: f64 = 1_000_000.0;

/// Haiku 5.5's long-prompt threshold, in prompt tokens (blocker 2451).
const HAIKU_5_5_LONG_ABOVE: u64 = 100_000;

impl Price {
    /// What one request's [`Usage`] costs, in USD.
    ///
    /// Relies on the normalization `Usage` documents — `input_tokens` is the
    /// whole prompt and the cache counters are subsets of it — so the three
    /// input rates apply to three disjoint slices and cannot double-bill. An
    /// adapter that reported cache tokens *outside* `input_tokens` would show
    /// up here as an undercount, which is why the normalization is enforced at
    /// the adapter boundary rather than assumed here.
    pub fn cost(&self, usage: &Usage) -> f64 {
        let read = usage.cache_read_tokens.unwrap_or(0);
        let write = usage.cache_write_tokens.unwrap_or(0);
        let full = usage.uncached_input_tokens();
        let rate = |tokens: u64, rate: f64| tokens as f64 * rate / PER_MTOK;
        let (input, output, cache_read, cache_write) = match self.long_prompt {
            Some(l) if usage.input_tokens > l.above_tokens => {
                (l.input, l.output, l.cache_read, l.cache_write)
            }
            _ => (self.input, self.output, self.cache_read, self.cache_write),
        };
        rate(full, input)
            + rate(read, cache_read.unwrap_or(input))
            + rate(write, cache_write.unwrap_or(input))
            + rate(usage.output_tokens, output)
    }
}

/// `base` with `long`'s rates for a prompt over `above` tokens.
const fn tiered(base: Price, above: u64, long: Price) -> Price {
    Price {
        long_prompt: Some(LongPrompt {
            above_tokens: above,
            input: long.input,
            output: long.output,
            cache_read: long.cache_read,
            cache_write: long.cache_write,
        }),
        ..base
    }
}

/// The price of `model` on `kind`, or `None` when we have no verified figure.
///
/// Matching is by **longest matching prefix**, exactly as in
/// [`crate::limits::context_limit`], so dated snapshots (`claude-opus-5-2026…`)
/// and OpenRouter suffixes (`openai/gpt-5:batch`) resolve to their family and a
/// more specific row always beats a shorter one that prefixes it.
///
/// One caveat the prefix rule cannot see: an OpenRouter `:batch` suffix is
/// billed at half, and matching it to the base row overstates by 2x. That is
/// the safe direction, and the harness never sends batch requests.
pub fn price(kind: ProviderKind, model: &str) -> Option<Price> {
    best(kind, &model.to_ascii_lowercase()).map(|(_, price)| price)
}

fn table(kind: ProviderKind) -> &'static [(&'static str, Price)] {
    match kind {
        ProviderKind::Anthropic => ANTHROPIC,
        // As in `limits`: the generic chat/completions kind covers
        // api.openai.com's legacy endpoint and local servers alike. A local
        // model id matches nothing and stays `None`, which is the honest
        // answer — a self-hosted model has no per-token price.
        ProviderKind::Openai | ProviderKind::OpenaiChat => OPENAI,
        ProviderKind::Gemini => GEMINI,
        ProviderKind::Groq => GROQ,
        ProviderKind::Openrouter => OPENROUTER,
    }
}

/// The row [`price`] reads for `model` (lower-cased) and its price. For
/// OpenRouter the fetched rows ([`set_openrouter_live`]) join the built-in
/// ones: the longest matching id of either wins, and a fetched row's price
/// beats the built-in one for the same id (item 1246).
fn best(kind: ProviderKind, model: &str) -> Option<(&'static str, Price)> {
    let live = (kind == ProviderKind::Openrouter)
        .then(openrouter_live)
        .flatten();
    best_in(kind, model, live.as_deref())
}

/// [`best`] over the fetched rows `live` (pure, for the tests).
fn best_in(
    kind: ProviderKind,
    model: &str,
    live: Option<&LiveRows>,
) -> Option<(&'static str, Price)> {
    let built = table(kind)
        .iter()
        .filter(|(id, _)| model.starts_with(id))
        .max_by_key(|(id, _)| id.len())
        .map(|(id, p)| (*id, *p));
    let Some(live) = live.filter(|_| kind == ProviderKind::Openrouter) else {
        return built;
    };
    let fetched = live
        .iter()
        .filter(|(id, _)| model.starts_with(**id))
        .max_by_key(|(id, _)| id.len())
        .map(|(id, p)| (*id, *p));
    match (built, fetched) {
        (Some((bid, bp)), Some((fid, fp))) => Some(if fid.len() >= bid.len() {
            if fetched_price_sane(fid, &fp, &bp) {
                (fid, fp)
            } else {
                (bid, bp)
            }
        } else {
            let fb = live.get(bid).copied().unwrap_or(bp);
            (
                bid,
                if fetched_price_sane(bid, &fb, &bp) {
                    fb
                } else {
                    bp
                },
            )
        }),
        (b, f) => f.or(b),
    }
}

/// How far a fetched OpenRouter price may sit from the built-in row's before
/// it is refused as a bad fetch (a typo, a promo reading 0).
const FETCHED_MAX_RATIO: f64 = 10.0;

/// Whether a fetched price `fp` for `id` may replace the built-in `bp`: not
/// $0 (unless the id is a `:free` one), and not more than 10x off either
/// way. A refusal keeps the built-in row and is logged once per id.
fn fetched_price_sane(id: &str, fp: &Price, bp: &Price) -> bool {
    let zero = fp.input == 0.0 && fp.output == 0.0 && !id.ends_with(":free");
    let off = |f: f64, b: f64| b > 0.0 && (f > b * FETCHED_MAX_RATIO || f * FETCHED_MAX_RATIO < b);
    let ok = !zero && !off(fp.input, bp.input) && !off(fp.output, bp.output);
    if !ok {
        use std::collections::HashSet;
        use std::sync::{Mutex, OnceLock};
        static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
        let first = SEEN
            .get_or_init(|| Mutex::new(HashSet::new()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string());
        if first {
            eprintln!(
                "pricing: refused fetched OpenRouter price for {id} (in {:.4}, out {:.4} per Mtok; built-in in {:.4}, out {:.4}); keeping the built-in row",
                fp.input, fp.output, bp.input, bp.output
            );
        }
    }
    ok
}

// ---------------------------------------------------------------------------
// OpenRouter's prices fetched at runtime (nightshift item 1246).
//
// OpenRouter's rows drifted four times in six days (the 2026-12-10 item 1242
// report), each drift a build. The service fetches `/api/v1/models` at most
// daily, keeps it on disk, and hands the rows here; the OPENROUTER table
// below is the offline fallback.
// ---------------------------------------------------------------------------

type LiveRows = std::collections::HashMap<&'static str, Price>;

static OPENROUTER_LIVE: std::sync::RwLock<Option<std::sync::Arc<LiveRows>>> =
    std::sync::RwLock::new(None);

fn openrouter_live() -> Option<std::sync::Arc<LiveRows>> {
    OPENROUTER_LIVE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// One id kept for the process's life, once however often it is fetched:
/// [`Lookup::row`] is `&'static str`, and the set of ids is bounded by what
/// OpenRouter lists.
fn intern(id: String) -> &'static str {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static IDS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut ids = IDS
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(have) = ids.get(id.as_str()) {
        return have;
    }
    let leaked: &'static str = Box::leak(id.into_boxed_str());
    ids.insert(leaked);
    leaked
}

/// Use `rows` (lower-cased OpenRouter ids) for OpenRouter prices from now
/// on; an empty list goes back to the built-in table alone.
pub fn set_openrouter_live(rows: Vec<(String, Price)>) {
    let live = (!rows.is_empty()).then(|| {
        std::sync::Arc::new(
            rows.into_iter()
                .map(|(id, p)| (intern(id.to_ascii_lowercase()), p))
                .collect::<LiveRows>(),
        )
    });
    *OPENROUTER_LIVE.write().unwrap_or_else(|e| e.into_inner()) = live;
}

/// How many fetched OpenRouter rows are in use (0: the built-in table alone).
pub fn openrouter_live_rows() -> usize {
    openrouter_live().map_or(0, |l| l.len())
}

/// The rows of an OpenRouter `GET /api/v1/models` reply: `pricing.prompt`,
/// `.completion`, `.input_cache_read`, `.input_cache_write` are USD per
/// token (strings), and `pricing.overrides[]` with `min_prompt_tokens` is a
/// long-prompt rate card (Haiku 5.5's, read 2026-12-10). A model with no
/// prompt or completion price, or a negative one (`-1`: a router's variable
/// price), is left out.
pub fn parse_openrouter_models(reply: &serde_json::Value) -> Vec<(String, Price)> {
    let per = |v: Option<&serde_json::Value>| -> Option<f64> {
        let v = v?;
        let x = match v {
            serde_json::Value::String(s) => s.trim().parse::<f64>().ok()?,
            serde_json::Value::Number(n) => n.as_f64()?,
            _ => return None,
        };
        (x.is_finite() && x >= 0.0).then_some(x * PER_MTOK)
    };
    let card = |p: &serde_json::Value| -> Option<Price> {
        Some(Price {
            input: per(p.get("prompt"))?,
            output: per(p.get("completion"))?,
            cache_read: per(p.get("input_cache_read")),
            cache_write: per(p.get("input_cache_write")),
            long_prompt: None,
        })
    };
    let Some(data) = reply.get("data").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    data.iter()
        .filter_map(|m| {
            let id = m.get("id")?.as_str()?.trim().to_ascii_lowercase();
            if id.is_empty() {
                return None;
            }
            let pricing = m.get("pricing")?;
            let mut price = card(pricing)?;
            if price.input == 0.0 && price.output == 0.0 && !id.ends_with(":free") {
                return None;
            }
            if let Some(o) = pricing
                .get("overrides")
                .and_then(serde_json::Value::as_array)
                .and_then(|o| o.first())
                && let Some(above) = o
                    .get("min_prompt_tokens")
                    .and_then(serde_json::Value::as_u64)
                && let Some(long) = card(o)
            {
                price = tiered(price, above, long);
            }
            Some((id, price))
        })
        .collect()
}

/// The id of the row [`price`] reads for `model`, or `None` (nightshift
/// backlog 182). The prefix rule hides a new model inside its family —
/// `claude-opus-5-6` reads Opus 5's row — so a caller that must say
/// "Nightloom has no price for this yet" compares the row with the id.
pub fn matched_row(kind: ProviderKind, model: &str) -> Option<&'static str> {
    best(kind, &model.to_ascii_lowercase()).map(|(id, _)| id)
}

/// How a model id met the row [`price`] read for it (nightshift item 1129).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    /// The id is the row.
    Exact,
    /// The id is the row plus a release date (`-20260101`, `-2026-01-01`), a
    /// three-digit version (`-001`), or a routing variant (`:batch`, `@…`,
    /// `[1m]`): the same model, the row's price is its own. Not `#fast`: fast
    /// mode bills at a premium, so it has rows of its own.
    Snapshot,
    /// The id is the row plus anything else — a newer point release
    /// (`claude-fable-5-2` read as `claude-fable-5`), a sibling (`gpt-4o-mini`
    /// as `gpt-4o`). The row's price is a borrowed estimate.
    Sibling,
}

/// What [`lookup`] found: the price, the row it came from, and how.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lookup {
    pub price: Price,
    pub row: &'static str,
    pub matched: Match,
}

impl Lookup {
    /// The price is another model's, borrowed by prefix.
    pub fn estimated(&self) -> bool {
        self.matched == Match::Sibling
    }
}

/// Whether `rest` (what follows a row's id inside a model id) names the same
/// model: a date, a three-digit version, or a routing variant (not `#fast`).
pub fn same_model_suffix(rest: &str) -> bool {
    const VARIANT: [char; 3] = [':', '@', '['];
    if rest.is_empty() || rest.starts_with(VARIANT) {
        return true;
    }
    let Some(tail) = rest.strip_prefix('-') else {
        return false;
    };
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    // `-20260101`, `-001`, and either with a variant after it.
    let head = tail.split(VARIANT).next().unwrap_or(tail);
    if digits(head, 8) || digits(head, 3) {
        return true;
    }
    // OpenAI's `-2026-01-01`.
    let parts: Vec<&str> = head.split('-').collect();
    parts.len() == 3 && digits(parts[0], 4) && digits(parts[1], 2) && digits(parts[2], 2)
}

/// [`price`] with the row it read and whether that row is the model's own
/// (nightshift item 1129: `claude-fable-5-2` was priced as `claude-fable-5`
/// for weeks, unnoticed). `None` exactly when [`price`] is `None`.
pub fn lookup(kind: ProviderKind, model: &str) -> Option<Lookup> {
    let lower = model.to_ascii_lowercase();
    let (row, price) = best(kind, &lower)?;
    let matched = if lower == row {
        Match::Exact
    } else if same_model_suffix(&lower[row.len()..]) {
        Match::Snapshot
    } else {
        Match::Sibling
    };
    Some(Lookup {
        price,
        row,
        matched,
    })
}

/// The kinds whose unknown models are worth telling him about. The generic
/// chat/completions kind also covers local servers, whose models have no
/// per-token price at all; an unknown one there is expected, not a gap.
fn hosted(kind: ProviderKind) -> bool {
    !matches!(kind, ProviderKind::OpenaiChat)
}

/// The two short lines Nightloom shows him when `model` has no price row of
/// its own (item 1129), or `None` when it has one (or is a local model).
/// Pure: [`first_notice`] adds the once-per-launch rule.
pub fn notice_text(kind: ProviderKind, model: &str) -> Option<String> {
    match lookup(kind, model) {
        Some(l) if l.estimated() => Some(format!(
            "{model} has no price row yet.\nCosts use {}'s prices.",
            l.row
        )),
        Some(_) => None,
        None if hosted(kind) => Some(format!(
            "{model} has no price row yet.\nIts costs are not shown."
        )),
        None => None,
    }
}

/// [`notice_text`], the first time this process asks about `(kind, model)`
/// and never again: one toast and one log line per model id per launch.
pub fn first_notice(kind: ProviderKind, model: &str) -> Option<String> {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let text = notice_text(kind, model)?;
    let key = format!("{kind:?}/{}", model.to_ascii_lowercase());
    let mut seen = SEEN
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    seen.insert(key).then_some(text)
}

// ---------------------------------------------------------------------------
// Provenance: read 2026-08-18 from openrouter.ai/api/v1/models and
// models.dev/api.json. USD per million tokens. Models present in `limits.rs`
// but absent here had no price in either source.
// ---------------------------------------------------------------------------

/// Anthropic Messages API. The cache-write column is the 5-minute TTL rate,
/// which is what this adapter's requests actually get: it sends
/// `cache_control: {type: ephemeral}` with no `ttl`, and 5 minutes is that
/// field's default.
const ANTHROPIC: &[(&str, Price)] = &[
    // Fable 5.1 (nightshift backlog 188, 2026-09-22): $10 / $50 like Fable 5,
    // but cache reads $0.25 (0.025x), 5-minute writes $12.50 — `external`, the
    // Claude API skill bundled with Claude Code 2.1.280. Before this row the id
    // matched `claude-fable-5` by prefix and its cache reads were priced 4x.
    ("claude-fable-5-1", pcw(10.0, 50.0, 0.25, 12.5)),
    // Fable 5.2 (nightshift backlog 1128, 2026-12-03): $8 / $40, cache reads
    // $0.20, 5-minute writes $10 — `external`, the Claude API skill bundled
    // with Claude Code 2.1.335. Before this row the id matched `claude-fable-5`
    // by prefix: 1.25x on input/output/writes and 5x on cache reads.
    ("claude-fable-5-2", pcw(8.0, 40.0, 0.2, 10.0)),
    ("claude-fable-5", pcw(10.0, 50.0, 1.0, 12.5)),
    // Opus 5.5 (nightshift backlog 178, 2026-09-22): $4 / $20, cache reads
    // $0.20 (0.05x), 5-minute writes $5 — `external`, the Claude API skill
    // bundled with Claude Code 2.1.280 (its write price is derived from the
    // 1.25x multiplier, "confirm at launch"). Before this row the id matched
    // `claude-opus-5` by prefix and was priced as Opus 5.
    ("claude-opus-5-5", pcw(4.0, 20.0, 0.2, 5.0)),
    ("claude-opus-5", pcw(5.0, 25.0, 0.5, 6.25)),
    ("claude-sonnet-5", pcw(2.0, 10.0, 0.2, 2.5)),
    ("claude-opus-4-8", pcw(5.0, 25.0, 0.5, 6.25)),
    ("claude-opus-4-7", pcw(5.0, 25.0, 0.5, 6.25)),
    ("claude-opus-4-6", pcw(5.0, 25.0, 0.5, 6.25)),
    ("claude-sonnet-4-6", pcw(3.0, 15.0, 0.3, 3.75)),
    ("claude-opus-4-5", pcw(5.0, 25.0, 0.5, 6.25)),
    ("claude-sonnet-4-5", pcw(3.0, 15.0, 0.3, 3.75)),
    ("claude-haiku-4-5", pcw(1.0, 5.0, 0.1, 1.25)),
    // Nightshift item 1129, 2026-12-03 — `external`: the model catalog baked
    // into Claude Code 2.1.336 (its `pricing_tiers`), agreeing with
    // openrouter.ai/api/v1/models the same day. Found by bin/price_watch.py.
    // Sonnet 5.5 matched `claude-sonnet-5` by prefix (cache reads 2x); the
    // others had no row at all. The Mythos ids are the same models as the
    // Fable ones at the same prices.
    ("claude-sonnet-5-5", pcw(2.0, 10.0, 0.1, 2.5)),
    ("claude-mythos-5-2", pcw(8.0, 40.0, 0.2, 10.0)),
    ("claude-mythos-5-1", pcw(10.0, 50.0, 0.25, 12.5)),
    ("claude-mythos-5", pcw(10.0, 50.0, 1.0, 12.5)),
    // Haiku 5.5 bills by prompt length (blocker 2451, his answer: accurate):
    // a prompt of 100K tokens or fewer at $0.10 / $0.50, cache read $0.01,
    // write $0.125; over 100K, every token of the request at 5x. "Over" is
    // the whole prompt (input + cache reads + cache writes) strictly above
    // 100,000, as Claude Code 2.1.336's own cost code tests it.
    (
        "claude-haiku-5-5",
        tiered(
            pcw(0.1, 0.5, 0.01, 0.125),
            HAIKU_5_5_LONG_ABOVE,
            pcw(0.5, 2.5, 0.05, 0.625),
        ),
    ),
    // Fast mode (1129 review, finding 6): its own price, not the model's.
    // The claude-api skill: Opus 5.5 fast "$8 / $40 per MTok (2x the standard
    // price)". Cache read and write at 2x too: `inferred` from Claude Code
    // 2.1.336's cost table (8/40, write 10, read 0.4; 16/80, write 20, read
    // 0.4) and ~/.claude/usage-rates.json (same read multiple as standard).
    // Any other `#fast` id is a sibling of its base row and raises the notice.
    ("claude-opus-5-5#fast", pcw(8.0, 40.0, 0.4, 10.0)),
    ("claude-fable-5-2#fast", pcw(16.0, 80.0, 0.4, 20.0)),
];

/// OpenAI. Every row stops at a read discount: cache writes are neither
/// charged nor reported, and the Responses adapter leaves
/// `cache_write_tokens` `None` to match.
const OPENAI: &[(&str, Price)] = &[
    ("gpt-5", pc(1.25, 10.0, 0.125)),
    ("gpt-5-mini", pc(0.25, 2.0, 0.025)),
    ("gpt-5-nano", pc(0.05, 0.4, 0.005)),
    ("gpt-5-pro", p(15.0, 120.0)),
    ("gpt-5.1", pc(1.25, 10.0, 0.125)),
    ("gpt-5.2", pc(1.75, 14.0, 0.175)),
    ("gpt-5.2-chat-latest", pc(1.75, 14.0, 0.175)),
    ("gpt-5.3-codex", pc(1.75, 14.0, 0.175)),
    ("gpt-5.3-chat-latest", pc(1.75, 14.0, 0.175)),
    ("gpt-5.4", pc(2.5, 15.0, 0.25)),
    ("gpt-5.4-mini", pc(0.75, 4.5, 0.075)),
    ("gpt-5.4-nano", pc(0.2, 1.25, 0.02)),
    ("gpt-5.4-pro", p(30.0, 180.0)),
    ("gpt-5.5", pc(5.0, 30.0, 0.5)),
    ("gpt-5.5-pro", p(30.0, 180.0)),
    ("gpt-5.6", pcw(5.0, 30.0, 0.5, 6.25)),
    ("gpt-5.6-luna", pcw(0.2, 1.2, 0.02, 0.25)),
    ("gpt-5.6-sol", pcw(5.0, 30.0, 0.5, 6.25)),
    ("gpt-5.6-terra", pcw(2.0, 12.0, 0.2, 2.5)),
    ("gpt-4.1", pc(2.0, 8.0, 0.5)),
    ("gpt-4o", pc(2.5, 10.0, 1.25)),
    ("gpt-4-turbo", p(10.0, 30.0)),
    ("o1", pc(15.0, 60.0, 7.5)),
    ("o3", pc(2.0, 8.0, 0.5)),
    ("o4-mini", pc(1.1, 4.4, 0.275)),
    // Item 1180, 2026-12-07 (`external`, OpenRouter /api/v1/models via bin/price_watch.py --fix); native list price unchecked.
    ("gpt-5.6-cyber", pc(12.5, 75.0, 1.25)),
    ("gpt-5.6-luna-pro", pc(0.2, 1.2, 0.02)),
    ("gpt-5.6-terra-pro", pc(2.0, 12.0, 0.2)),
    ("gpt-5.6-sol-pro", pc(5.0, 30.0, 0.5)),
    ("gpt-5.4-image-2", pc(8.0, 15.0, 2.0)),
    ("gpt-5.2-codex", pc(1.75, 14.0, 0.175)),
    ("gpt-5.2-chat", pc(1.75, 14.0, 0.175)),
    ("gpt-5.2-pro", p(21.0, 168.0)),
    ("gpt-5.1-codex-max", pc(1.25, 10.0, 0.125)),
    ("gpt-5.1-codex", pc(1.25, 10.0, 0.13)),
    ("gpt-5.1-codex-mini", pc(0.25, 2.0, 0.03)),
    ("gpt-5-image", pc(10.0, 10.0, 1.25)),
    ("o3-pro", p(20.0, 80.0)),
    ("gpt-4.1-mini", pc(0.4, 1.6, 0.1)),
    ("gpt-4.1-nano", pc(0.1, 0.4, 0.03)),
    ("gpt-4o-mini", pc(0.15, 0.6, 0.075)),
    ("gpt-4o-mini-2024-07-18", pc(0.15, 0.6, 0.075)),
];

/// Gemini. No cache-write column, deliberately. Google bills *implicit*
/// caching — which is all this adapter gets, since it creates no cached
/// content — at a read discount with no write charge. The number aggregators
/// publish as a Gemini cache-write price is explicit context-cache
/// **storage**, quoted per MTok-*hour*; copying it into a per-token column
/// would be a unit error, not a rounding one.
const GEMINI: &[(&str, Price)] = &[
    ("gemini-2.5-pro", pc(1.25, 10.0, 0.125)),
    ("gemini-2.5-flash", pc(0.3, 2.5, 0.03)),
    ("gemini-2.5-flash-lite", pc(0.1, 0.4, 0.01)),
    ("gemini-3-flash-preview", pc(0.5, 3.0, 0.05)),
    ("gemini-3.1-pro-preview", pc(2.0, 12.0, 0.2)),
    ("gemini-3.1-flash-lite", pc(0.25, 1.5, 0.025)),
    ("gemini-3.5-flash", pc(1.5, 9.0, 0.15)),
    ("gemini-3.5-flash-lite", pc(0.3, 2.5, 0.03)),
    ("gemini-3.6-flash", pc(1.5, 7.5, 0.15)),
    ("gemini-3.7-flash", pc(0.75, 3.75, 0.075)),
    ("gemini-flash-latest", pc(1.5, 9.0, 0.15)),
    ("gemini-flash-lite-latest", pc(0.25, 1.5, 0.025)),
    ("gemini-2.5-flash-image", pc(0.3, 30.0, 0.075)),
    ("gemini-2.5-flash-preview-tts", p(0.5, 10.0)),
    ("gemini-2.5-pro-preview-tts", p(1.0, 20.0)),
    ("gemini-3.1-flash-image", p(0.5, 60.0)),
    ("gemini-3.1-flash-lite-image", p(0.25, 30.0)),
    ("gemini-3.1-flash-tts-preview", p(1.0, 20.0)),
    // Item 1180, 2026-12-07 (`external`, OpenRouter /api/v1/models via bin/price_watch.py --fix); native list price unchecked.
    ("gemini-3.1-flash-lite-preview", pc(0.25, 1.5, 0.025)),
    // Same model as gemini-3.1-flash-image: image output bills at 60, not OpenRouter's 3 text-token rate.
    ("gemini-3.1-flash-image-preview", p(0.5, 60.0)),
    ("gemini-3.1-pro-preview-customtools", pc(2.0, 12.0, 0.2)),
    ("gemini-2.5-pro-preview", pc(1.25, 10.0, 0.125)),
];

/// Groq. Its `/openai/v1/models` reports `context_window` but no pricing, so
/// unlike the limits table these could not come from the vendor endpoint.
const GROQ: &[(&str, Price)] = &[
    ("openai/gpt-oss-120b", pc(0.15, 0.6, 0.075)),
    ("openai/gpt-oss-20b", pc(0.075, 0.3, 0.0375)),
    ("openai/gpt-oss-safeguard-20b", p(0.075, 0.3)),
    ("qwen/qwen3.6-27b", pc(0.6, 3.0, 0.3)),
    ("llama-3.3-70b-versatile", p(0.59, 0.79)),
    ("llama-3.1-8b-instant", p(0.05, 0.08)),
    ("allam-2-7b", p(0.0, 0.0)),
];

/// OpenRouter, from its own `/api/v1/models` — the rate it actually bills.
/// For several models that is genuinely not the upstream vendor's list price
/// (`google/gemini-3.6-flash` and `openai/gpt-5.6-sol` were both half the
/// native rate when read), so a row here disagreeing with the native table
/// above is the expected outcome and not a transcription error.
const OPENROUTER: &[(&str, Price)] = &[
    // Backlog 188 (night review, finding 5) gave 5.1 its own row here too,
    // as `anthropic/claude-fable-5-1`. Item 1129, 2026-12-03, from
    // openrouter.ai/api/v1/models: OpenRouter spells point releases with a
    // dot, so that row never matched (OpenRouter lists no such id; removed)
    // and `anthropic/claude-fable-5.1` read Fable 5's row (cache reads 4x).
    // 5.2, Opus 5.5 and Sonnet 5.5 read their 5.0 rows; Haiku 5.5 and Opus
    // 4.1 had none. Haiku 5.5 is tiered as in the native table (OpenRouter
    // publishes the same split as `overrides`, `min_prompt_tokens` 100000).
    ("anthropic/claude-fable-5.2", pcw(8.0, 40.0, 0.2, 10.0)),
    ("anthropic/claude-fable-5.1", pcw(10.0, 50.0, 0.25, 12.5)),
    ("anthropic/claude-opus-5.5", pcw(4.0, 20.0, 0.2, 5.0)),
    ("anthropic/claude-sonnet-5.5", pcw(2.0, 10.0, 0.1, 2.5)),
    (
        "anthropic/claude-haiku-5.5",
        tiered(
            pcw(0.1, 0.5, 0.01, 0.125),
            HAIKU_5_5_LONG_ABOVE,
            pcw(0.5, 2.5, 0.05, 0.625),
        ),
    ),
    ("anthropic/claude-opus-4.1", pcw(15.0, 75.0, 1.5, 18.75)),
    ("anthropic/claude-fable-5", pcw(10.0, 50.0, 1.0, 12.5)),
    ("anthropic/claude-opus-5", pcw(5.0, 25.0, 0.5, 6.25)),
    ("anthropic/claude-sonnet-5", pcw(2.0, 10.0, 0.2, 2.5)),
    ("anthropic/claude-opus-4.8", pcw(5.0, 25.0, 0.5, 6.25)),
    ("anthropic/claude-opus-4.7", pcw(5.0, 25.0, 0.5, 6.25)),
    ("anthropic/claude-opus-4.6", pcw(5.0, 25.0, 0.5, 6.25)),
    ("anthropic/claude-sonnet-4.6", pcw(3.0, 15.0, 0.3, 3.75)),
    ("anthropic/claude-sonnet-4.5", pcw(3.0, 15.0, 0.3, 3.75)),
    ("anthropic/claude-opus-4.5", pcw(5.0, 25.0, 0.5, 6.25)),
    ("anthropic/claude-haiku-4.5", pcw(1.0, 5.0, 0.1, 1.25)),
    ("openai/gpt-5", pc(1.25, 10.0, 0.125)),
    ("openai/gpt-5-mini", pc(0.25, 2.0, 0.025)),
    ("openai/gpt-5-nano", pc(0.05, 0.4, 0.005)),
    ("openai/gpt-5-pro", p(15.0, 120.0)),
    ("openai/gpt-5.1", pc(1.25, 10.0, 0.125)),
    // Item 1161, 2026-12-04, `external`: each row below read from
    // openrouter.ai/api/v1/models by bin/price_watch.py (USD per MTok).
    ("openai/gpt-5-image", pc(10.0, 10.0, 1.25)),
    ("openai/gpt-5.1-codex", pc(1.25, 10.0, 0.13)),
    ("openai/gpt-5.1-codex-max", pc(1.25, 10.0, 0.125)),
    ("openai/gpt-5.1-codex-mini", pc(0.25, 2.0, 0.03)),
    ("openai/gpt-5.2-codex", pc(1.75, 14.0, 0.175)),
    ("openai/gpt-5.2-pro", p(21.0, 168.0)),
    ("openai/gpt-5.4-image-2", pc(8.0, 15.0, 2.0)),
    ("openai/gpt-5.4-pro", p(30.0, 180.0)),
    ("openai/gpt-5.5-pro", p(30.0, 180.0)),
    ("openai/gpt-5.6-luna-pro", pcw(0.2, 1.2, 0.02, 0.25)),
    ("openai/gpt-5.6-terra-pro", pcw(2.0, 12.0, 0.2, 2.5)),
    ("openai/gpt-5.6-sol-pro", pcw(5.0, 30.0, 0.5, 6.25)),
    ("openai/gpt-5.2", pc(1.75, 14.0, 0.175)),
    ("openai/gpt-5.2-chat", pc(1.75, 14.0, 0.175)),
    ("openai/gpt-5.3-codex", pc(1.75, 14.0, 0.175)),
    ("openai/gpt-5.4", pc(2.5, 15.0, 0.25)),
    ("openai/gpt-5.4-mini", pc(0.75, 4.5, 0.075)),
    ("openai/gpt-5.4-nano", pc(0.2, 1.25, 0.02)),
    ("openai/gpt-5.5", pc(5.0, 30.0, 0.5)),
    ("openai/gpt-5.6-luna", pcw(0.2, 1.2, 0.02, 0.25)),
    // Item 1129 review finding 3: re-read from openrouter.ai/api/v1/models
    // 2026-12-03 6:58 PM (was 2.5 / 15 / 0.25 / 3.125, half today's rate).
    ("openai/gpt-5.6-sol", pcw(5.5, 33.0, 0.55, 6.875)),
    ("openai/gpt-5.6-terra", pcw(2.0, 12.0, 0.2, 2.5)),
    // Finding 3: OpenRouter no longer lists the next two ids (2026-12-03);
    // kept, flagged, for sessions that recorded them.
    ("google/gemini-2.5-pro", pc(1.25, 10.0, 0.125)),
    ("google/gemini-2.5-flash", pc(0.3, 2.5, 0.03)),
    ("google/gemini-2.5-flash-lite", pc(0.1, 0.4, 0.01)),
    ("google/gemini-2.5-flash-image", pc(0.3, 2.5, 0.03)),
    // Item 1161, 2026-12-04 (`external`, OpenRouter /api/v1/models).
    ("google/gemini-2.5-pro-preview", pc(1.25, 10.0, 0.125)),
    (
        "google/gemini-3.1-pro-preview-customtools",
        pc(2.0, 12.0, 0.2),
    ),
    ("google/gemini-3.5-flash-lite", pc(0.3, 2.5, 0.03)),
    ("google/gemini-3-flash-preview", pc(0.5, 3.0, 0.05)),
    ("google/gemini-3.1-pro-preview", pc(2.0, 12.0, 0.2)),
    ("google/gemini-3.5-flash", pc(1.5, 9.0, 0.15)),
    ("google/gemini-3.6-flash", pc(0.75, 3.75, 0.075)),
    // Finding 3, 2026-12-03 6:58 PM (was 0.375 / 1.875 / 0.0375).
    ("google/gemini-3.7-flash", pc(0.75, 3.75, 0.075)),
    // Item 1161, 2026-12-04: v4-flash was 0.0798 / 0.1596 / 0.016 and v4-pro
    // 0.89 / 1.5069 / 0.2 (OpenRouter's prices drift: v4-pro read 0.83838 / 1.5358 / 0.2 in
    // the filed list, 0.75726 / 1.5005 / 0.21 re-read 2026-12-04 AM); the four new ids are
    // each their own price.
    ("deepseek/deepseek-v4-flash", pc(0.09, 0.18, 0.018)),
    (
        "deepseek/deepseek-v4-flash-vision-exp",
        pc(0.2156, 0.6468, 0.00686),
    ),
    // Re-read from OpenRouter 2026-12-10 (item 1242; 1231 had 0.0458 / 0.27 / 0.035, which
    // is back to 0.06 / 0.18 / 0.015).
    ("deepseek/deepseek-v4-flash-0731", pc(0.06, 0.18, 0.015)),
    // Re-read 2026-12-10 (item 1242; 1231 had 0.2857 / 4.4 / 0.29 and the 2% guard slack below
    // stays, since OpenRouter has listed a read above input).
    ("deepseek/deepseek-v4-pro-0813", pc(0.55, 2.0, 0.3)),
    // Finding 3, 2026-12-03 6:58 PM (was 0.66 / 1.98 / 0.022).
    // Re-read 2026-12-10 (item 1242; was 0.89 / 1.5069 / 0.2).
    ("deepseek/deepseek-v4-pro", pc(0.39053, 1.5721, 0.23)),
    ("x-ai/grok-4.3", pc(1.25, 2.5, 0.2)),
    ("x-ai/grok-4.5", pc(2.0, 6.0, 0.3)),
    ("x-ai/grok-4.6", pc(2.0, 6.0, 0.5)),
    ("x-ai/grok-4.20", pc(1.25, 2.5, 0.2)),
    // Item 1161, 2026-12-04 (`external`, OpenRouter): grok-4.20-multi-agent is
    // new; kimi-k2.6 was 0.5605 / 2.36 / 0.0944 and kimi-k2.7-code input 0.71.
    ("x-ai/grok-4.20-multi-agent", pc(1.25, 2.5, 0.2)),
    ("moonshotai/kimi-k2.6", pc(0.95, 4.0, 0.16)),
    ("moonshotai/kimi-k2.7-code", pc(0.63, 3.5, 0.15)),
    // Finding 3, 2026-12-03 6:58 PM (was 3 / 15 / 0.3).
    ("moonshotai/kimi-k3", pc(0.192, 15.9, 0.182)),
    ("moonshotai/kimi-k3.1-pro", pc(0.253, 8.1, 0.18)),
    // Item 1161: was 0.289 / 2.4, no cache read.
    // Re-read 2026-12-10 (item 1242; was 0.25 / 2.43 / 0.025).
    ("qwen/qwen3.6-27b", pc(0.249, 2.43, 0.09462)),
    (
        "qwen/qwen3.6-plus",
        Price {
            input: 0.325,
            output: 1.95,
            cache_read: None,
            cache_write: Some(0.4062),
            long_prompt: None,
        },
    ),
    // Finding 3, 2026-12-03 6:58 PM (was 0.2 / 0.8, no cache read).
    ("meta-llama/llama-4-maverick", pc(0.35, 1.0, 0.17)),
    ("meta-llama/llama-4-scout", p(0.1, 0.3)),
    // Item 1180, 2026-12-07 (`external`, OpenRouter /api/v1/models via bin/price_watch.py --fix).
    ("anthropic/claude-mythos-5.2", pcw(8.0, 40.0, 0.2, 10.0)),
    ("openai/gpt-5.6-cyber", pcw(12.5, 75.0, 1.25, 15.625)),
    ("anthropic/claude-mythos-5", pcw(10.0, 50.0, 1.0, 12.5)),
    ("anthropic/claude-mythos-5.1", pcw(10.0, 50.0, 0.25, 12.5)),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(input: u64, output: u64, read: Option<u64>, write: Option<u64>) -> Usage {
        Usage {
            input_tokens: input,
            output_tokens: output,
            reasoning_tokens: None,
            cache_read_tokens: read,
            cache_write_tokens: write,
            cache_write_5m_tokens: None,
            cache_write_1h_tokens: None,
        }
    }

    #[test]
    fn exact_id_hits() {
        let p = price(ProviderKind::Anthropic, "claude-sonnet-5").unwrap();
        assert_eq!((p.input, p.output), (2.0, 10.0));
        assert_eq!(p.cache_read, Some(0.2));
        assert_eq!(price(ProviderKind::Openai, "gpt-5.4").unwrap().input, 2.5);
    }

    #[test]
    fn dated_snapshot_resolves_to_its_family() {
        assert_eq!(
            price(ProviderKind::Anthropic, "claude-haiku-4-5-20251001"),
            price(ProviderKind::Anthropic, "claude-haiku-4-5")
        );
        assert_eq!(
            price(ProviderKind::Openrouter, "openai/gpt-5:batch"),
            price(ProviderKind::Openrouter, "openai/gpt-5")
        );
    }

    #[test]
    fn a_longer_row_beats_a_shorter_one_that_prefixes_it() {
        // `gpt-5.4-mini` also starts with `gpt-5`, and billing it as the
        // flagship would overstate by more than 3x.
        assert_eq!(
            price(ProviderKind::Openai, "gpt-5.4-mini").unwrap().input,
            0.75
        );
        assert_eq!(
            price(ProviderKind::Openai, "gpt-5-nano").unwrap().input,
            0.05
        );
    }

    #[test]
    fn unknown_model_is_none_not_a_guess() {
        assert_eq!(price(ProviderKind::Anthropic, "claude-9"), None);
        // A local server's model has no per-token price at all.
        assert_eq!(price(ProviderKind::OpenaiChat, "llama3.1:8b"), None);
        // Present in `limits.rs`, but neither source published a price, so it
        // is absent here rather than borrowed from a sibling model.
        assert_eq!(price(ProviderKind::Groq, "groq/compound"), None);
    }

    #[test]
    fn the_three_input_rates_apply_to_disjoint_slices() {
        // 10k prompt = 1k fresh + 7k cache reads + 2k cache writes, which is
        // how Anthropic's usage arrives once the adapter has summed it.
        let p = pcw(3.0, 15.0, 0.3, 3.75);
        let cost = p.cost(&usage(10_000, 1_000, Some(7_000), Some(2_000)));
        let expected = (1_000.0 * 3.0 + 7_000.0 * 0.3 + 2_000.0 * 3.75 + 1_000.0 * 15.0) / 1e6;
        assert!((cost - expected).abs() < 1e-12, "{cost} vs {expected}");
        // Billing the whole prompt at the input rate would be this instead,
        // and the gap is the entire point of the cache.
        assert!(cost < (10_000.0 * 3.0 + 1_000.0 * 15.0) / 1e6);
    }

    #[test]
    fn an_unpriced_cache_read_bills_at_the_full_input_rate() {
        // Overstating is the safe direction: a host that reports cache reads
        // without publishing a discount should not be assumed to be generous.
        let p = p(1.0, 2.0);
        let cost = p.cost(&usage(1_000, 0, Some(900), None));
        assert!((cost - 1_000.0 / 1e6).abs() < 1e-12, "{cost}");
    }

    #[test]
    fn fable_5_1_has_its_own_price_not_fable_5s_by_prefix() {
        // Backlog 188: before its row, `claude-fable-5-1` matched
        // `claude-fable-5` by prefix and its cache reads cost $1, not $0.25.
        let p = price(ProviderKind::Anthropic, "claude-fable-5-1").unwrap();
        assert_eq!(
            (p.input, p.output, p.cache_read, p.cache_write),
            (10.0, 50.0, Some(0.25), Some(12.5))
        );
        let five = price(ProviderKind::Anthropic, "claude-fable-5").unwrap();
        assert_eq!(five.cache_read, Some(1.0));
        // Through OpenRouter too (night review, finding 5), under the id
        // OpenRouter really serves: a dot, not a hyphen (item 1129).
        let or = price(ProviderKind::Openrouter, "anthropic/claude-fable-5.1").unwrap();
        assert_eq!(or.cache_read, Some(0.25));
    }

    #[test]
    fn fable_5_2_has_its_own_price_not_fable_5s_by_prefix() {
        // Backlog 1128: before its row, `claude-fable-5-2` matched
        // `claude-fable-5` by prefix and its cache reads cost $1, not $0.20.
        let p = price(ProviderKind::Anthropic, "claude-fable-5-2").unwrap();
        assert_eq!(
            (p.input, p.output, p.cache_read, p.cache_write),
            (8.0, 40.0, Some(0.2), Some(10.0))
        );
    }

    #[test]
    fn opus_5_5_has_its_own_price_not_opus_5s_by_prefix() {
        // Backlog 178: before its row, `claude-opus-5-5` matched
        // `claude-opus-5` by prefix and was billed at $5 / $25.
        let p = price(ProviderKind::Anthropic, "claude-opus-5-5").unwrap();
        assert_eq!(
            (p.input, p.output, p.cache_read, p.cache_write),
            (4.0, 20.0, Some(0.2), Some(5.0))
        );
        let five = price(ProviderKind::Anthropic, "claude-opus-5").unwrap();
        assert_eq!(five.input, 5.0);
        // A dated Opus 5 snapshot still resolves to Opus 5, not 5.5.
        assert_eq!(
            price(ProviderKind::Anthropic, "claude-opus-5-2026-01-15")
                .unwrap()
                .input,
            5.0
        );
    }

    #[test]
    fn a_gemini_row_carries_no_cache_write_rate() {
        // The published figure is per MTok-hour of explicit cache storage,
        // and this adapter creates no explicit caches.
        let p = price(ProviderKind::Gemini, "gemini-3.1-pro-preview").unwrap();
        assert_eq!(p.cache_write, None);
        assert_eq!(p.cache_read, Some(0.2));
    }

    #[test]
    fn every_priced_model_costs_something_and_nothing_is_negative() {
        for table in [ANTHROPIC, OPENAI, GEMINI, GROQ, OPENROUTER] {
            for (id, p) in table {
                assert!(p.input >= 0.0 && p.output >= 0.0, "{id}");
                if let Some(r) = p.cache_read {
                    // A read discount above the input rate is a transcription
                    // error, not a pricing model anyone offers.
                    // (2% slack: OpenRouter lists deepseek-v4-pro-0813's read
                    // 1.5% over its input, 2026-12-09.)
                    assert!(
                        r >= 0.0 && r <= p.input * 1.02,
                        "{id}: cache_read {r} > input"
                    );
                }
                if let Some(w) = p.cache_write {
                    assert!(w >= p.input, "{id}: cache_write {w} < input");
                }
            }
        }
    }

    // ---- item 1129: own row, snapshot, borrowed sibling, unknown ----

    fn how(kind: ProviderKind, model: &str) -> Option<(Match, &'static str)> {
        lookup(kind, model).map(|l| (l.matched, l.row))
    }

    #[test]
    fn a_1129_exact_id_is_its_own_row() {
        use ProviderKind::*;
        assert_eq!(
            how(Anthropic, "claude-fable-5-2"),
            Some((Match::Exact, "claude-fable-5-2"))
        );
        assert_eq!(
            how(Anthropic, "Claude-Opus-5-5"),
            Some((Match::Exact, "claude-opus-5-5"))
        );
        assert_eq!(
            how(Openai, "gpt-5.4-mini"),
            Some((Match::Exact, "gpt-5.4-mini"))
        );
        assert_eq!(
            how(Openrouter, "anthropic/claude-opus-5"),
            Some((Match::Exact, "anthropic/claude-opus-5"))
        );
        // OpenRouter spells point releases with a dot (the `-1` row never matched).
        assert_eq!(
            how(Openrouter, "anthropic/claude-fable-5.1"),
            Some((Match::Exact, "anthropic/claude-fable-5.1"))
        );
        assert!(!lookup(Anthropic, "claude-fable-5-2").unwrap().estimated());
        assert_eq!(notice_text(Anthropic, "claude-fable-5-2"), None);
    }

    #[test]
    fn a_1129_dated_snapshot_or_variant_is_the_rows_own_price() {
        use ProviderKind::*;
        for (kind, id, row) in [
            (Anthropic, "claude-opus-5-20260101", "claude-opus-5"),
            (Anthropic, "claude-haiku-4-5-20251001", "claude-haiku-4-5"),
            (Anthropic, "claude-opus-5-5-20261201", "claude-opus-5-5"),
            (Anthropic, "claude-opus-5[1m]", "claude-opus-5"),
            (Openai, "gpt-5-2025-08-07", "gpt-5"),
            (Openai, "gpt-4.1-2025-04-14", "gpt-4.1"),
            (Gemini, "gemini-2.5-flash-001", "gemini-2.5-flash"),
            (Openrouter, "openai/gpt-5:batch", "openai/gpt-5"),
        ] {
            assert_eq!(how(kind, id), Some((Match::Snapshot, row)), "{id}");
            assert_eq!(notice_text(kind, id), None, "{id}");
        }
    }

    #[test]
    fn a_1129_newer_point_release_borrows_its_siblings_price_marked_estimated() {
        use ProviderKind::*;
        for (kind, id, row) in [
            // The 1128 miss itself, and the next one in each family.
            (Anthropic, "claude-fable-5-3", "claude-fable-5"),
            // Not `claude-opus-5-5`: that is not a prefix of 5-7.
            (Anthropic, "claude-opus-5-7", "claude-opus-5"),
            (Anthropic, "claude-opus-5-7-20270101", "claude-opus-5"),
            (Anthropic, "claude-sonnet-5-1", "claude-sonnet-5"),
            (Openai, "gpt-5.7", "gpt-5"),
            (Openai, "gpt-5-codex", "gpt-5"),
            // 1180 gave gpt-4o-mini and o3-pro their own rows; these two still borrow.
            (Openai, "gpt-4o-audio-preview", "gpt-4o"),
            (Openai, "o3-mini", "o3"),
            (
                Gemini,
                "gemini-2.5-flash-preview-09-2025",
                "gemini-2.5-flash",
            ),
            (Groq, "openai/gpt-oss-120b-v2", "openai/gpt-oss-120b"),
            (
                Openrouter,
                "anthropic/claude-opus-5.7",
                "anthropic/claude-opus-5",
            ),
        ] {
            let l = lookup(kind, id).unwrap_or_else(|| panic!("{id}"));
            assert_eq!((l.matched, l.row), (Match::Sibling, row), "{id}");
            assert!(l.estimated(), "{id}");
            // Still the fallback price, as before 1129.
            assert_eq!(Some(l.price), price(kind, row), "{id}");
            assert_eq!(
                notice_text(kind, id).as_deref(),
                Some(format!("{id} has no price row yet.\nCosts use {row}'s prices.").as_str())
            );
        }
    }

    #[test]
    fn a_1129_unknown_model_has_no_price_and_says_so_unless_local() {
        use ProviderKind::*;
        assert_eq!(lookup(Anthropic, "claude-9"), None);
        assert_eq!(
            notice_text(Anthropic, "claude-9").as_deref(),
            Some("claude-9 has no price row yet.\nIts costs are not shown.")
        );
        assert!(notice_text(Groq, "groq/compound").is_some());
        // A local server's model is unpriced by nature: no notice.
        assert_eq!(lookup(OpenaiChat, "llama3.1:8b"), None);
        assert_eq!(notice_text(OpenaiChat, "llama3.1:8b"), None);
    }

    #[test]
    fn a_1129_fast_mode_is_its_own_row_and_an_unknown_fast_is_a_sibling() {
        use ProviderKind::*;
        let f = lookup(Anthropic, "claude-opus-5-5#fast").unwrap();
        assert_eq!((f.matched, f.row), (Match::Exact, "claude-opus-5-5#fast"));
        assert_eq!((f.price.input, f.price.output), (8.0, 40.0));
        assert_eq!(
            how(Anthropic, "claude-fable-5-2#fast"),
            Some((Match::Exact, "claude-fable-5-2#fast"))
        );
        // No row of its own: priced as the standard model, and said so.
        assert_eq!(
            how(Anthropic, "claude-opus-5#fast"),
            Some((Match::Sibling, "claude-opus-5"))
        );
        assert!(notice_text(Anthropic, "claude-opus-5#fast").is_some());
    }

    #[test]
    fn a_2451_haiku_5_5_bills_a_prompt_over_100k_at_the_long_rate() {
        let h = price(ProviderKind::Anthropic, "claude-haiku-5-5").unwrap();
        // 60K fresh + 40K cache reads = exactly 100K: the short card.
        let at = usage(100_000, 1_000, Some(40_000), None);
        let short = 60_000.0 * 0.1 + 40_000.0 * 0.01 + 1_000.0 * 0.5;
        assert!((h.cost(&at) - short / 1e6).abs() < 1e-12, "{}", h.cost(&at));
        // One more prompt token, counted from cache writes: every token at 5x.
        let over = usage(100_001, 1_000, Some(40_000), Some(1));
        let long = 60_000.0 * 0.5 + 40_000.0 * 0.05 + 0.625 + 1_000.0 * 2.5;
        assert!(
            (h.cost(&over) - long / 1e6).abs() < 1e-12,
            "{}",
            h.cost(&over)
        );
        // OpenRouter's row splits the same way.
        let or = price(ProviderKind::Openrouter, "anthropic/claude-haiku-5.5").unwrap();
        assert_eq!(or.cost(&over), h.cost(&over));
        // An untiered row ignores prompt length.
        let s = price(ProviderKind::Anthropic, "claude-sonnet-5-5").unwrap();
        assert!(s.long_prompt.is_none());
        // A price recorded before the field existed still reads.
        let old: Price = serde_json::from_str(
            r#"{"input":1.0,"output":2.0,"cache_read":null,"cache_write":null}"#,
        )
        .unwrap();
        assert_eq!(old.long_prompt, None);
    }

    #[test]
    fn a_1129_the_notice_comes_once_per_model_per_process() {
        use ProviderKind::*;
        let id = "claude-fable-5-1129-test";
        assert!(first_notice(Anthropic, id).is_some());
        assert_eq!(first_notice(Anthropic, id), None);
        assert_eq!(first_notice(Anthropic, &id.to_ascii_uppercase()), None);
        // Another provider's row for the same id is its own notice.
        assert!(first_notice(Openrouter, id).is_some());
        // An own-row model never takes a slot.
        assert_eq!(first_notice(Anthropic, "claude-opus-5"), None);
    }
    #[test]
    fn a_1161_rows_price_as_openrouter_lists_them() {
        use ProviderKind::Openrouter;
        // (id, input, output, cache read, cache write), USD per MTok, read
        // from openrouter.ai/api/v1/models on 2026-12-04. One per row shape:
        // no cache price (pro), read only (codex), read + write (sol-pro), read only (Gemini),
        // a price that moved (DeepSeek, Qwen, Kimi).
        #[allow(clippy::type_complexity)]
        let rows: [(&str, f64, f64, Option<f64>, Option<f64>); 8] = [
            ("openai/gpt-5.5-pro", 30.0, 180.0, None, None),
            ("openai/gpt-5.1-codex-mini", 0.25, 2.0, Some(0.03), None),
            ("openai/gpt-5.6-sol-pro", 5.0, 30.0, Some(0.5), Some(6.25)),
            ("google/gemini-3.5-flash-lite", 0.3, 2.5, Some(0.03), None),
            ("deepseek/deepseek-v4-flash", 0.09, 0.18, Some(0.018), None),
            // Moved again by item 1180, 2026-12-07.
            ("deepseek/deepseek-v4-pro-0813", 0.55, 2.0, Some(0.3), None),
            ("qwen/qwen3.6-27b", 0.249, 2.43, Some(0.09462), None),
            ("moonshotai/kimi-k3.1-pro", 0.253, 8.1, Some(0.18), None),
        ];
        for (id, i, o, r, w) in rows {
            let pr = price(Openrouter, id).unwrap_or_else(|| panic!("{id}: no row"));
            assert_eq!(
                (pr.input, pr.output, pr.cache_read, pr.cache_write),
                (i, o, r, w),
                "{id}"
            );
            // Its own row, not a sibling's estimate.
            assert!(!lookup(Openrouter, id).unwrap().estimated(), "{id}");
        }
        // The longer id does not read its shorter sibling.
        assert_eq!(
            price(Openrouter, "openai/gpt-5.1-codex").unwrap().input,
            1.25
        );
        assert_eq!(
            price(Openrouter, "openai/gpt-5.1-codex")
                .unwrap()
                .cache_read,
            Some(0.13)
        );
    }

    #[test]
    fn a_1180_new_models_have_their_own_row_not_a_siblings() {
        use ProviderKind::{Gemini, Openai, Openrouter};
        // (kind, id, input, output), read from openrouter.ai/api/v1/models on 2026-12-07.
        let rows = [
            (Openrouter, "anthropic/claude-mythos-5.2", 8.0, 40.0),
            (Openrouter, "anthropic/claude-mythos-5.1", 10.0, 50.0),
            (Openrouter, "anthropic/claude-mythos-5", 10.0, 50.0),
            (Openrouter, "openai/gpt-5.6-cyber", 12.5, 75.0),
            (Openai, "gpt-5.6-cyber", 12.5, 75.0),
            (Openai, "gpt-4.1-mini", 0.4, 1.6),
            (Openai, "gpt-4o-mini", 0.15, 0.6),
            (Openai, "o3-pro", 20.0, 80.0),
            (Gemini, "gemini-3.1-flash-image-preview", 0.5, 60.0),
            (Openrouter, "openai/gpt-5.6-sol", 5.5, 33.0),
        ];
        for (kind, id, i, o) in rows {
            let pr = price(kind, id).unwrap_or_else(|| panic!("{id}: no row"));
            assert_eq!((pr.input, pr.output), (i, o), "{id}");
            assert!(!lookup(kind, id).unwrap().estimated(), "{id}");
        }
    }

    /// Item 1246: OpenRouter's reply, as read 2026-12-10 (trimmed).
    const MODELS: &str = r#"{"data":[
        {"id":"z-ai/glm-5.3","pricing":{"prompt":"0.0000000697","completion":"0.0000014","input_cache_read":"0.0000000689"}},
        {"id":"anthropic/claude-haiku-5.5","pricing":{"prompt":"0.0000001","completion":"0.0000005","input_cache_read":"0.00000001","input_cache_write":"0.000000125","overrides":[{"min_prompt_tokens":100000,"prompt":"0.0000005","completion":"0.0000025","input_cache_read":"0.00000005","input_cache_write":"0.000000625"}]}},
        {"id":"openrouter/auto","pricing":{"prompt":"-1","completion":"-1"}},
        {"id":"no/price","pricing":{}},
        {"id":"Vendor/New-Model","pricing":{"prompt":"0.000002","completion":"0.000008"}}
    ]}"#;

    fn live_of(rows: Vec<(String, Price)>) -> LiveRows {
        rows.into_iter().map(|(id, p)| (intern(id), p)).collect()
    }

    #[test]
    fn a_1246_the_models_reply_reads_as_rows_per_million() {
        let rows = parse_openrouter_models(&serde_json::from_str(MODELS).unwrap());
        let ids: Vec<&str> = rows.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "z-ai/glm-5.3",
                "anthropic/claude-haiku-5.5",
                "vendor/new-model"
            ]
        );
        let glm = rows[0].1;
        assert!((glm.input - 0.0697).abs() < 1e-9 && (glm.output - 1.4).abs() < 1e-9);
        assert!((glm.cache_read.unwrap() - 0.0689).abs() < 1e-9);
        assert_eq!(glm.cache_write, None);
        let haiku = rows[1].1;
        let long = haiku.long_prompt.unwrap();
        assert_eq!(long.above_tokens, 100_000);
        assert!((long.input - 0.5).abs() < 1e-9 && (long.output - 2.5).abs() < 1e-9);
        assert!(parse_openrouter_models(&serde_json::json!({"error": "x"})).is_empty());
    }

    #[test]
    fn a_1246_a_fetched_row_beats_the_built_in_one_and_adds_new_models() {
        let kind = ProviderKind::Openrouter;
        // A built-in row, fetched at three times its price.
        let (bid, bp) = OPENROUTER[0];
        let mut fetched = parse_openrouter_models(&serde_json::from_str(MODELS).unwrap());
        fetched.push((bid.to_string(), p(bp.input * 3.0, bp.output)));
        let live = live_of(fetched);
        assert_eq!(best_in(kind, bid, None), Some((bid, bp)));
        let (row, got) = best_in(kind, bid, Some(&live)).unwrap();
        assert_eq!(row, bid);
        assert!(
            (got.input - bp.input * 3.0).abs() < 1e-9,
            "the fetched price"
        );
        // A model the built-in table never had.
        assert!(best_in(kind, "vendor/new-model", None).is_none());
        assert_eq!(
            best_in(kind, "vendor/new-model", Some(&live)).unwrap().0,
            "vendor/new-model"
        );
        // A built-in row the fetch does not list keeps its built-in price.
        let other = OPENROUTER
            .iter()
            .find(|(id, _)| !live.contains_key(id))
            .unwrap();
        assert_eq!(
            best_in(kind, other.0, Some(&live)),
            Some((other.0, other.1))
        );
        // Never for another provider's table.
        assert_eq!(
            best_in(ProviderKind::Anthropic, "claude-haiku-5-5", Some(&live)),
            best_in(ProviderKind::Anthropic, "claude-haiku-5-5", None)
        );
    }

    #[test]
    fn a_1246_a_zero_or_absurd_fetched_price_keeps_the_built_in_row() {
        let kind = ProviderKind::Openrouter;
        // A paid model listed at $0 is dropped by the parser; a :free one stays.
        let rows = parse_openrouter_models(&serde_json::json!({"data": [
            {"id": "vendor/paid", "pricing": {"prompt": "0", "completion": "0"}},
            {"id": "vendor/thing:free", "pricing": {"prompt": "0", "completion": "0"}}
        ]}));
        let ids: Vec<&str> = rows.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["vendor/thing:free"]);
        // A built-in id fetched at $0, at 1000x, and at 1/1000x keeps the built-in price.
        let (bid, bp) = OPENROUTER[0];
        for bad in [
            p(0.0, 0.0),
            p(bp.input * 1000.0, bp.output),
            p(bp.input / 1000.0, bp.output),
        ] {
            let live = live_of(vec![(bid.to_string(), bad)]);
            assert_eq!(best_in(kind, bid, Some(&live)), Some((bid, bp)), "{bad:?}");
        }
        // Within 10x is believed.
        let live = live_of(vec![(bid.to_string(), p(bp.input * 5.0, bp.output))]);
        assert!((best_in(kind, bid, Some(&live)).unwrap().1.input - bp.input * 5.0).abs() < 1e-9);
    }

    #[test]
    fn a_1246_set_live_rows_are_used_by_price_and_lookup() {
        // An id no other test reads: the live set is the process's.
        set_openrouter_live(vec![("zz-1246/test-model".into(), p(1.0, 2.0))]);
        let kind = ProviderKind::Openrouter;
        assert_eq!(price(kind, "zz-1246/test-model"), Some(p(1.0, 2.0)));
        let l = lookup(kind, "ZZ-1246/test-model:free").unwrap();
        assert_eq!((l.row, l.matched), ("zz-1246/test-model", Match::Snapshot));
        assert!(openrouter_live_rows() >= 1);
    }
}
