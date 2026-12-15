//! Item 1278's checks, on a fake engine: no call leaves the machine.

use super::engine::{self, Engine, Question, Reply};
use super::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

type Answerer = dyn Fn(&Question) -> Reply + Send + Sync;

struct Fake {
    answer: Box<Answerer>,
    delay: Duration,
    now: AtomicUsize,
    most: AtomicUsize,
    asked: Mutex<Vec<String>>,
}

impl Fake {
    fn new(answer: impl Fn(&Question) -> Reply + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            answer: Box::new(answer),
            delay: Duration::from_millis(5),
            now: AtomicUsize::new(0),
            most: AtomicUsize::new(0),
            asked: Mutex::new(Vec::new()),
        })
    }
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl Engine for Fake {
    async fn ask(&self, q: &Question) -> Reply {
        let n = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(n, Ordering::SeqCst);
        self.asked.lock().unwrap().push(q.prompt.clone());
        tokio::time::sleep(self.delay).await;
        self.now.fetch_sub(1, Ordering::SeqCst);
        (self.answer)(q)
    }
}

fn ok(text: &str, cost: f64) -> Reply {
    Reply {
        answer: Some(text.into()),
        finish_reason: Some("stop".into()),
        provider: Some("FakeCo".into()),
        input_tokens: 10,
        output_tokens: 5,
        cost_usd: cost,
        ..Reply::default()
    }
}

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("nl-batch-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn rows_file(d: &Path, n: usize) -> PathBuf {
    let p = d.join("rows.jsonl");
    let text: String = (0..n)
        .map(|i| format!("{{\"id\": {i}, \"text\": \"item {i}\"}}\n"))
        .collect();
    std::fs::write(&p, text).unwrap();
    p
}

fn settings(input: PathBuf, model: &str) -> Settings {
    Settings::new(input, "Label: {text}".into(), model.into())
}

fn runner(e: Arc<Fake>, rate: Option<Rate>) -> Runner {
    Runner {
        engine: e,
        rate,
        print_every: 0,
        registry: None,
        place: super::runs::Place::default(),
    }
}

fn records(out: &Path) -> Vec<Record> {
    std::fs::read_to_string(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

// ---- template ---------------------------------------------------------------

#[test]
fn the_template_fills_slots_nested_fields_and_keeps_literal_braces() {
    let row: Map<String, Value> = serde_json::from_str(
        r#"{"q": "Why?", "n": 3, "meta": {"lang": "en", "tags": ["a", "b"]}, "none": null}"#,
    )
    .unwrap();
    let t = "Q: {q} ({n}, {meta.lang}, {meta.tags.1}) [{none}] {{literal}} {\"k\": 1} {meta}";
    assert_eq!(
        fill(t, &row).unwrap(),
        "Q: Why? (3, en, b) [] {literal} {\"k\": 1} {\"lang\":\"en\",\"tags\":[\"a\",\"b\"]}"
    );
    assert_eq!(
        slots(t),
        vec!["q", "n", "meta.lang", "meta.tags.1", "none", "meta"]
    );
    let e = fill("Hi {missing}", &row).unwrap_err();
    assert!(e.contains("missing"), "{e}");
    // A lone brace is text.
    assert_eq!(fill("a { b } c", &row).unwrap(), "a { b } c");
}

#[test]
fn csv_reads_quotes_commas_and_newlines_inside_fields() {
    let rows = parse_csv("id,text\r\n1,\"a, \"\"b\"\"\nc\"\n2,plain\n").unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["text"], "a, \"b\"\nc");
    assert_eq!(rows[1]["id"], "2");
    assert!(parse_csv("a,b\n1\n").unwrap_err().contains("1 fields"));
    assert!(
        parse_jsonl("{\"a\":1}\n\n[1]\n")
            .unwrap_err()
            .contains("line 3")
    );
}

// ---- resume and retry ---------------------------------------------------------

#[tokio::test]
async fn a_rerun_skips_answered_rows_and_retry_reasks_errors_and_empties() {
    let d = dir();
    let s = settings(rows_file(&d, 5), "plan:fake");
    let fake = Fake::new(|q| {
        if q.prompt.ends_with("item 2") {
            Reply::failed("HTTP 500: boom")
        } else if q.prompt.ends_with("item 3") {
            ok("  ", 0.0)
        } else {
            ok("yes", 0.0)
        }
    });
    let o = run(&s, &runner(fake.clone(), None)).await.unwrap();
    assert_eq!(o.progress.state, "done");
    assert_eq!((o.progress.answered, o.progress.errors), (3, 2));
    let recs = records(&s.out);
    assert_eq!(recs.len(), 5);
    let r3 = recs.iter().find(|r| r.row == 3).unwrap();
    assert!(r3.error.as_deref().unwrap().starts_with("empty answer"));
    assert_eq!(r3.input["text"], "item 3");
    assert_eq!(r3.provider.as_deref(), Some("FakeCo"));

    // Again, no retry: nothing is asked.
    let again = Fake::new(|_| ok("yes", 0.0));
    let o = run(&s, &runner(again.clone(), None)).await.unwrap();
    assert!(again.asked().is_empty());
    assert_eq!(o.progress.to_ask, 0);

    // With retry: only the error and the empty, as attempt 2.
    let mut sr = s.clone();
    sr.retry = true;
    let retry = Fake::new(|_| ok("fixed", 0.0));
    run(&sr, &runner(retry.clone(), None)).await.unwrap();
    let mut asked = retry.asked();
    asked.sort();
    assert_eq!(asked, vec!["Label: item 2", "Label: item 3"]);
    let (by_row, _) = read_records(&s.out);
    assert!(by_row.values().all(Record::ok));
    assert_eq!(by_row[&2].attempt, 2);
    assert_eq!(records(&s.out).len(), 7, "append-only: old records stay");
}

#[tokio::test]
async fn other_settings_on_the_same_output_are_refused() {
    let d = dir();
    let s = settings(rows_file(&d, 2), "plan:fake");
    run(&s, &runner(Fake::new(|_| ok("a", 0.0)), None))
        .await
        .unwrap();
    let mut other = s.clone();
    other.template = "Different: {text}".into();
    let e = run(&other, &runner(Fake::new(|_| ok("a", 0.0)), None))
        .await
        .unwrap_err();
    assert!(e.contains("different prompt"), "{e}");
    // A file batch_llm did not make is never appended to.
    let mut foreign = s.clone();
    foreign.out = d.join("mine.jsonl");
    std::fs::write(&foreign.out, "his own file\n").unwrap();
    let e = check_output(&foreign, false).unwrap_err();
    assert!(e.contains("not made by batch_llm"), "{e}");
}

// ---- the ceiling --------------------------------------------------------------

/// $1000 per million output tokens: a token is a tenth of a cent.
const DEAR: Rate = Rate {
    input: 0.0,
    output: 1000.0,
};

#[tokio::test]
async fn an_estimate_past_the_ceiling_is_refused_before_any_row_is_asked() {
    let d = dir();
    let mut s = settings(rows_file(&d, 5), "x/fake");
    s.max_tokens = 100; // the guess is min(300, 100): $0.10 a row, $0.50 in all
    s.max_usd = 0.35;
    let fake = Fake::new(|_| ok("a", 0.1));
    let e = run(&s, &runner(fake.clone(), Some(DEAR)))
        .await
        .unwrap_err();
    assert!(e.contains("past the $0.35 ceiling"), "{e}");
    assert!(fake.asked().is_empty());
    let p = read_progress(&s.progress_path()).unwrap();
    assert_eq!((p.state.as_str(), p.not_asked), ("stopped", 5));
    // And no price at all is refused too.
    let e = run(&s, &runner(fake.clone(), None)).await.unwrap_err();
    assert!(e.contains("no price"), "{e}");
}

#[tokio::test]
async fn each_row_reserves_its_worst_case_so_the_ceiling_holds() {
    let d = dir();
    let mut s = settings(rows_file(&d, 3), "x/fake");
    s.max_tokens = 1000; // worst $1.00 a row; the estimate ($0.30 a row) fits
    s.max_usd = 1.5;
    let fake = Fake::new(|_| ok("a", 0.3));
    let o = run(&s, &runner(fake.clone(), Some(DEAR))).await.unwrap();
    // Row 1 holds $1; row 2 waits for it ($0.30 + $1 ≤ $1.50); row 3
    // would make $0.60 + $1 > $1.50.
    assert_eq!(fake.most.load(Ordering::SeqCst), 1);
    assert_eq!(o.progress.asked, 2);
    assert_eq!(o.progress.not_asked, 1);
    assert_eq!(o.progress.state, "stopped");
    assert!(
        o.progress
            .stop_reason
            .as_deref()
            .unwrap()
            .contains("ceiling")
    );
    assert!(o.progress.file_spent_usd <= s.max_usd);
}

#[tokio::test]
async fn a_measured_cost_that_projects_past_the_ceiling_stops_the_run() {
    let d = dir();
    let mut s = settings(rows_file(&d, 10), "x/fake");
    s.concurrency = 1;
    s.max_usd = 1.0;
    // $100/M out: the guess is $0.03 a row, worst $0.20; measured $0.15.
    let rate = Rate {
        input: 0.0,
        output: 100.0,
    };
    let fake = Fake::new(|_| ok("a", 0.15));
    let o = run(&s, &runner(fake.clone(), Some(rate))).await.unwrap();
    assert_eq!(o.progress.asked, 1);
    assert_eq!(o.progress.not_asked, 9);
    let why = o.progress.stop_reason.unwrap();
    assert!(why.contains("measured $0.15 a row"), "{why}");
}

#[tokio::test]
async fn the_ceiling_counts_what_the_file_already_spent() {
    let d = dir();
    let mut s = settings(rows_file(&d, 4), "x/fake");
    s.max_tokens = 100;
    s.max_usd = 0.45;
    s.concurrency = 1;
    // Two rows at $0.10 (estimate $0.40 fits), then the file is at $0.20.
    let first = Fake::new(|q| {
        if q.prompt.ends_with("item 2") || q.prompt.ends_with("item 3") {
            Reply::failed("HTTP 429")
        } else {
            ok("a", 0.1)
        }
    });
    run(&s, &runner(first, Some(DEAR))).await.unwrap();
    let (_, spent) = read_records(&s.out);
    assert!((spent - 0.2).abs() < 1e-9);
    // Retrying two rows fits $0.45...
    s.retry = true;
    let p = plan(
        &s,
        &read_rows(&s.input).unwrap(),
        &read_records(&s.out).0,
        spent,
        Some(DEAR),
    );
    assert_eq!(p.to_ask, 2);
    assert!(p.refusal(EngineKind::OpenRouter).is_none());
    // ...and the estimate now uses the measured answers (5 tokens, half a
    // cent a row): $0.20 + $0.01 is past a $0.205 ceiling.
    s.max_usd = 0.205;
    let p = plan(
        &s,
        &read_rows(&s.input).unwrap(),
        &read_records(&s.out).0,
        spent,
        Some(DEAR),
    );
    assert!(
        p.refusal(EngineKind::OpenRouter)
            .unwrap()
            .contains("already spent")
    );
}

// ---- concurrency and stop -----------------------------------------------------

#[tokio::test]
async fn no_more_rows_are_in_flight_than_the_concurrency() {
    let d = dir();
    let mut s = settings(rows_file(&d, 20), "plan:fake");
    s.concurrency = 3;
    let fake = Arc::new(Fake {
        delay: Duration::from_millis(20),
        ..Arc::try_unwrap(Fake::new(|_| ok("a", 0.0))).ok().unwrap()
    });
    let o = run(&s, &runner(fake.clone(), None)).await.unwrap();
    assert_eq!(o.progress.answered, 20);
    assert_eq!(fake.most.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn a_stop_file_sends_no_more_rows() {
    let d = dir();
    let mut s = settings(rows_file(&d, 10), "plan:fake");
    s.concurrency = 1;
    let stop = s.stop_path();
    let fake = Fake::new(move |_| {
        let _ = std::fs::write(&stop, "stop");
        ok("a", 0.0)
    });
    let o = run(&s, &runner(fake, None)).await.unwrap();
    assert_eq!(o.progress.asked, 1);
    assert_eq!(o.progress.state, "stopped");
}

// ---- schema -------------------------------------------------------------------

#[tokio::test]
async fn a_schema_answer_is_parsed_and_a_wrong_one_is_an_error() {
    let d = dir();
    let mut s = settings(rows_file(&d, 3), "plan:fake");
    s.schema = Some(json!({"type": "object", "required": ["label"]}));
    let fake = Fake::new(|q| {
        if q.prompt.ends_with("item 0") {
            ok("```json\n{\"label\": \"cat\"}\n```", 0.0)
        } else if q.prompt.ends_with("item 1") {
            ok("{\"other\": 1}", 0.0)
        } else {
            ok("cat", 0.0)
        }
    });
    run(&s, &runner(fake, None)).await.unwrap();
    let (by_row, _) = read_records(&s.out);
    assert_eq!(by_row[&0].parsed, Some(json!({"label": "cat"})));
    assert!(by_row[&1].error.as_deref().unwrap().contains("lacks label"));
    assert!(by_row[&2].error.as_deref().unwrap().contains("not JSON"));
    // The answer is kept beside the error, for reading.
    assert_eq!(by_row[&2].answer.as_deref(), Some("cat"));
}

// ---- the engines' wire shapes ---------------------------------------------------

#[test]
fn the_openrouter_body_pins_the_provider_and_sends_the_schema_strict() {
    let q = Question {
        model: "google/gemini-3.5-flash-lite".into(),
        prompt: "Hi".into(),
        system: Some("Be brief.".into()),
        schema: Some(json!({"type": "object"})),
        provider: Some("Google".into()),
        effort: Some("low".into()),
        max_tokens: 64,
        max_price: Some(Rate {
            input: 0.1,
            output: 0.4,
        }),
    };
    let b = engine::openrouter_body(&q);
    assert_eq!(b["messages"][0]["role"], "system");
    assert_eq!(b["messages"][1]["content"], "Hi");
    assert_eq!(
        b["provider"],
        json!({"order": ["Google"], "allow_fallbacks": false,
               "max_price": {"prompt": 0.1, "completion": 0.4}})
    );
    assert_eq!(b["reasoning"]["effort"], "low");
    assert_eq!(b["response_format"]["json_schema"]["strict"], true);
    assert_eq!(b["usage"]["include"], true);
    assert_eq!(b["max_tokens"], 64);
}

#[test]
fn an_openrouter_reply_gives_answer_finish_provider_reasoning_and_cost() {
    let v = json!({
        "model": "google/gemini-3.5-flash-lite",
        "provider": "Google AI Studio",
        "choices": [{"message": {"content": "positive"}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 40, "completion_tokens": 12,
                  "completion_tokens_details": {"reasoning_tokens": 7}, "cost": 0.000042}
    });
    let r = engine::parse_openrouter(&v, None);
    assert_eq!(r.answer.as_deref(), Some("positive"));
    assert_eq!(r.finish_reason.as_deref(), Some("stop"));
    assert_eq!(r.provider.as_deref(), Some("Google AI Studio"));
    assert_eq!(
        (r.input_tokens, r.output_tokens, r.reasoning_tokens),
        (40, 12, 7)
    );
    assert!((r.cost_usd - 0.000042).abs() < 1e-12);
    // No `usage.cost`: priced from the rate.
    let mut v2 = v.clone();
    v2["usage"]["cost"] = Value::Null;
    let r = engine::parse_openrouter(
        &v2,
        Some(Rate {
            input: 1.0,
            output: 2.0,
        }),
    );
    assert!((r.cost_usd - (40.0 + 24.0) / 1e6).abs() < 1e-12);
    // An error inside a 200.
    let r = engine::parse_openrouter(&json!({"error": {"message": "no provider"}}), None);
    assert_eq!(r.error.as_deref(), Some("no provider"));
}

#[test]
fn a_plan_reply_costs_nothing_and_keeps_the_api_figure() {
    let v = json!({"type": "result", "subtype": "success", "is_error": false,
        "result": "ok", "total_cost_usd": 0.0123, "stop_reason": "end_turn",
        "usage": {"input_tokens": 3, "cache_read_input_tokens": 1000,
                  "cache_creation_input_tokens": 0, "output_tokens": 4},
        "modelUsage": {"claude-haiku-5-5": {}}});
    let r = engine::parse_plan(&v);
    assert_eq!(r.answer.as_deref(), Some("ok"));
    assert_eq!(r.cost_usd, 0.0);
    assert_eq!(r.plan_equiv_usd, Some(0.0123));
    assert_eq!(r.input_tokens, 1003);
    assert_eq!(r.model.as_deref(), Some("claude-haiku-5-5"));
    let argv = engine::plan_argv(&Question {
        model: "haiku".into(),
        prompt: "x".into(),
        system: None,
        schema: None,
        provider: None,
        effort: None,
        max_tokens: 10,
        max_price: None,
    });
    assert!(argv.windows(2).any(|w| w == ["--tools", ""]));
    assert!(argv.windows(2).any(|w| w == ["--model", "haiku"]));
}

// ---- the command line -----------------------------------------------------------

#[test]
fn the_detached_childs_arguments_ask_for_the_same_run() {
    let d = dir();
    let mut s = settings(d.join("rows.csv"), "openai/gpt-5-nano");
    s.schema = Some(json!({"type": "object", "required": ["a"]}));
    s.provider = Some("OpenAI".into());
    s.effort = Some("low".into());
    s.system = Some("Be brief.".into());
    s.concurrency = 7;
    s.max_usd = 0.25;
    s.retry = true;
    let back = cli::parse(&cli::to_args(&s)).unwrap();
    assert_eq!(
        back.what,
        cli::What::Run {
            settings: s.clone(),
            detach: false
        }
    );
    assert_eq!(
        s.out,
        d.join("rows.openai_gpt-5-nano.jsonl"),
        "the default output sits beside the input"
    );
    assert!(cli::parse(&["run".into(), "x.jsonl".into()]).is_err());
    assert!(matches!(cli::parse(&[]).unwrap().what, cli::What::Help));
}

#[test]
fn prepare_refuses_a_field_no_row_has_and_a_missing_key() {
    let d = dir();
    let input = rows_file(&d, 2);
    let mut s = settings(input.clone(), "plan:fake");
    s.template = "Say {nope}".into();
    let e = cli::prepare(s, None, None).unwrap_err();
    assert!(e.contains("\"nope\"") && e.contains("id, text"), "{e}");
    let s = settings(input, "openai/gpt-5-nano");
    let e = cli::prepare(s, None, Some(&d)).unwrap_err();
    assert!(e.contains("no OpenRouter key"), "{e}");
}

#[test]
fn the_tool_is_mutating_and_in_the_servers_effect_table() {
    use nightloom_core::tool::{Effect, Tool};
    let t = tool::BatchLlm::new(None);
    assert_eq!(t.effect(), Effect::Mutating);
    assert_eq!(
        crate::mcp_server::effect_of(&crate::mcp_server::mcp_name(tool::TOOL_NAME)),
        Effect::Mutating
    );
    let root = dir();
    let st = tool::settings_of(
        &json!({"action": "estimate", "input": "rows.jsonl", "prompt": "{text}",
                "model": "openai/gpt-5-nano", "schema": "{\"type\":\"object\"}",
                "max_usd": 0.02, "concurrency": 2}),
        &root,
    )
    .unwrap();
    assert_eq!(st.input, root.join("rows.jsonl"));
    assert_eq!(st.schema, Some(json!({"type": "object"})));
    assert_eq!((st.concurrency, st.max_usd), (2, 0.02));
}

// ---- review fixes (night-review-report ## 1278) ---------------------------------

#[tokio::test]
async fn a_second_run_on_a_held_output_is_refused_and_leaves_the_stop_file() {
    let d = dir();
    let s = settings(rows_file(&d, 2), "plan:fake");
    let held = lock_output(&s).unwrap();
    std::fs::write(s.stop_path(), "stop").unwrap();
    let fake = Fake::new(|_| ok("a", 0.0));
    let e = run(&s, &runner(fake.clone(), None)).await.unwrap_err();
    assert!(e.contains("another batch is running"), "{e}");
    assert!(fake.asked().is_empty());
    assert!(
        s.stop_path().exists(),
        "the first run's stop file is untouched"
    );
    assert!(!s.out.exists() && !s.meta_path().exists() && !s.progress_path().exists());
    // A detached start is refused the same way, before it spawns.
    let p = cli::prepare(s.clone(), None, None).unwrap();
    let e = cli::spawn_detached(&p).unwrap_err();
    assert!(e.contains("another batch is running"), "{e}");
    assert!(!s.log_path().exists());
    drop(held);
    // Let go: the next run takes it.
    std::fs::remove_file(s.stop_path()).unwrap();
    let o = run(&s, &runner(fake, None)).await.unwrap();
    assert_eq!(o.progress.answered, 2);
}

#[tokio::test]
async fn a_failed_call_that_may_have_been_billed_counts_its_reserve() {
    let d = dir();
    let mut s = settings(rows_file(&d, 2), "x/fake");
    s.max_tokens = 100; // reserve: 100 × $1000/M = $0.10 (input is free)
    s.max_usd = 0.5;
    s.concurrency = 1;
    let fake = Fake::new(|q| {
        if q.prompt.ends_with("item 0") {
            Reply {
                possibly_billed: 1,
                ..Reply::failed("request failed: operation timed out")
            }
        } else {
            ok("a", 0.01)
        }
    });
    run(&s, &runner(fake, Some(DEAR))).await.unwrap();
    let (by_row, spent) = read_records(&s.out);
    assert!(by_row[&0].cost_estimated);
    assert!(
        (by_row[&0].cost_usd - 0.1).abs() < 1e-9,
        "{}",
        by_row[&0].cost_usd
    );
    assert!(!by_row[&1].cost_estimated);
    // A resume's ceiling counts it: $0.11 spent.
    assert!((spent - 0.11).abs() < 1e-9, "{spent}");
}

#[test]
fn the_worst_case_counts_every_prompt_byte() {
    // Six bytes of Japanese: six tokens at most, never 6/4.
    assert_eq!(worst_tokens("日本"), 6 + 10);
    let r = Rate {
        input: 1_000_000.0,
        output: 0.0,
    };
    assert!((worst_cost(r, "日本", Some("ab"), 50) - 28.0).abs() < 1e-9);
}

#[tokio::test]
async fn a_row_dearer_than_its_reserve_stops_the_run() {
    let d = dir();
    let mut s = settings(rows_file(&d, 5), "x/fake");
    s.max_tokens = 100; // reserve $0.10
    s.max_usd = 1.0;
    s.concurrency = 1;
    let fake = Fake::new(|_| ok("a", 0.2));
    let o = run(&s, &runner(fake, Some(DEAR))).await.unwrap();
    assert_eq!(o.progress.asked, 1);
    let why = o.progress.stop_reason.unwrap();
    assert!(why.contains("over its"), "{why}");
}

#[test]
fn a_ceiling_over_his_cap_is_refused_naming_it_and_his_setting_raises_it() {
    let d = dir();
    let config = d.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let mut s = settings(rows_file(&d, 2), "plan:fake");
    s.max_usd = 6.0;
    let e = cli::prepare(s.clone(), Some(&config), None).unwrap_err();
    assert!(e.contains("over the $5.00 cap"), "{e}");
    assert!(e.contains("only Swaraag can raise it"), "{e}");
    crate::tuning::save(
        &config,
        &crate::tuning::Tuning {
            batch_cap_usd: 10.0,
            ..crate::tuning::Tuning::default()
        },
    )
    .unwrap();
    assert!(cli::prepare(s.clone(), Some(&config), None).is_ok());
    s.max_usd = 10.5;
    assert!(cli::prepare(s, Some(&config), None).is_err());
}

// ---- item 1278b: the runs the app shows -------------------------------------

#[test]
fn a_chat_folder_and_an_aside_folder_name_their_place() {
    use super::runs::Place;
    let chat = Path::new("/c/ask/5eb30ca1-0d5f-4c1e-9c7a-0a1b2c3d4e5f");
    assert_eq!(
        Place::of_dir(chat),
        Place {
            chat: Some("5eb30ca1-0d5f-4c1e-9c7a-0a1b2c3d4e5f".into()),
            aside: None
        }
    );
    assert_eq!(
        Place::of_dir(&chat.join("asides").join("u1")),
        Place {
            chat: Some("5eb30ca1-0d5f-4c1e-9c7a-0a1b2c3d4e5f".into()),
            aside: Some("u1".into())
        }
    );
    // No chat, no aside: an aside is only ever an aside of a chat.
    assert_eq!(Place::of(None, Some("u1")), Place::default());
    assert_eq!(Place::of(Some("../x"), None), Place::default());
}

#[tokio::test]
async fn a_run_from_a_chat_is_listed_for_it_and_its_end_is_told_once() {
    use super::runs;
    let d = dir();
    let reg = d.join("batches");
    let s = settings(rows_file(&d, 3), "plan:fake");
    let mut r = runner(Fake::new(|_| ok("yes", 0.0)), None);
    r.registry = Some(reg.clone());
    r.place = runs::Place::of(Some("chat-1"), Some("u1"));
    run(&s, &r).await.unwrap();
    let rows = runs::list(&reg);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.id, runs::id_of(&s.out));
    assert_eq!(
        (row.chat.as_str(), row.aside.as_deref()),
        ("chat-1", Some("u1"))
    );
    assert_eq!((row.state.as_str(), row.asked, row.to_ask), ("done", 3, 3));
    assert!(row.ended() && !row.failed() && !row.notified && !row.paid);
    runs::mark_notified(&reg, &row.id).unwrap();
    assert!(runs::list(&reg)[0].notified);
    // A re-run on the same output is the same row, its end owed again.
    let s2 = Settings {
        retry: true,
        ..s.clone()
    };
    let _ = run(&s2, &r).await;
    let rows = runs::list(&reg);
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].notified);
}

#[tokio::test]
async fn a_run_with_no_chat_is_not_registered() {
    let d = dir();
    let reg = d.join("batches");
    let s = settings(rows_file(&d, 2), "plan:fake");
    let mut r = runner(Fake::new(|_| ok("yes", 0.0)), None);
    r.registry = Some(reg.clone());
    run(&s, &r).await.unwrap();
    assert!(super::runs::list(&reg).is_empty());
}

#[test]
fn a_running_run_whose_process_is_gone_reads_as_died_and_an_old_end_is_dropped() {
    use super::runs;
    let d = dir();
    let reg = d.join("batches");
    let out = d.join("rows.fake.jsonl");
    runs::register(&reg, &out, &runs::Place::of(Some("chat-1"), None)).unwrap();
    let prog = |state: &str, updated: &str| Progress {
        state: state.into(),
        pid: 999_999,
        out: out.clone(),
        model: "google/x".into(),
        rows: 4,
        to_ask: 4,
        asked: 2,
        answered: 2,
        errors: 0,
        not_asked: 0,
        spent_usd: 0.01,
        file_spent_usd: 0.01,
        estimate_usd: Some(0.02),
        max_usd: 1.0,
        started: "2026-12-15T03:00:00-08:00".into(),
        updated: updated.into(),
        stop_reason: None,
        last_error: None,
    };
    let write = |p: &Progress| {
        std::fs::write(
            side_file(&out, "progress.json"),
            serde_json::to_vec(p).unwrap(),
        )
        .unwrap()
    };
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-15T04:00:00-08:00").unwrap();
    write(&prog("running", "2026-12-15T03:59:00-08:00"));
    let rows = runs::list_with(&reg, now, |_| false);
    assert_eq!(rows[0].state, "died");
    assert!(rows[0].failed() && rows[0].paid);
    let rows = runs::list_with(&reg, now, |_| true);
    assert_eq!(rows[0].state, "running");
    // Ended eight days ago: gone from the registry, its files kept.
    write(&prog("done", "2026-12-07T03:59:00-08:00"));
    assert!(runs::list_with(&reg, now, |_| true).is_empty());
    assert!(side_file(&out, "progress.json").exists());
    assert!(runs::stop(&reg, &runs::id_of(&out)).is_err());
}
