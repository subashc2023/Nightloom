//! Nightloom's MCP server on stdio, as the desktop's `--mcp-serve` runs it
//! (item 1216 slice 2's live checks: a real Codex thread or Antigravity
//! session is handed this binary with `--ask-engine <json>`).
//!
//! `cargo run -p nightloom-service --example ask_engine_serve -- --ask-engine '{"dir":"…","cwd":"…"}'`
//!
//! `… -- --stop-helpers <chat dir>` does what the chat's Stop does to its
//! helpers (`cross::stop_helpers`, the review fix's live check) and prints
//! how many it killed.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--stop-helpers") {
        let dir = args
            .get(1)
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        println!("{}", nightloom_service::agent::cross::stop_helpers(&dir));
        return;
    }
    // Slice 3's live checks: `--helper <engine> <chat dir> <cwd> <task>`
    // runs one write-mode helper as `ask_engine{mode:"write"}` does, with
    // this binary as its hook or driver, and prints the report.
    if args.first().map(String::as_str) == Some("--helper") && args.len() >= 5 {
        use nightloom_service::agent::cross;
        let engine = cross::CrossEngine::from_name(&args[1]).expect("engine");
        let key = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .and_then(|h| cross::key_from_file(&h));
        let exe = std::env::current_exe().expect("exe");
        println!(
            "{}",
            cross::answer_mode(
                std::path::Path::new(&args[2]),
                engine,
                &args[4],
                std::path::Path::new(&args[3]),
                "claude",
                key.as_deref(),
                None,
                cross::CROSS_WALL_MS,
                Some(&exe),
            )
        );
        return;
    }
    // Slice 3's live checks: this binary stands in for the app as a write
    // helper's hook and driver.
    if args.first().map(String::as_str) == Some("--permission-hook") {
        if let Err(e) = nightloom_service::agent::ask::run_hook(&args[1..]) {
            eprintln!("ask_engine_serve --permission-hook: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.first().map(String::as_str) == Some(nightloom_service::agent::cross_drive::FLAG) {
        if let Err(e) = nightloom_service::agent::cross_drive::run(&args[1..]) {
            eprintln!("ask_engine_serve --cross-drive: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Err(e) = nightloom_service::mcp_server::run_blocking(&args) {
        eprintln!("ask_engine_serve: {e}");
        std::process::exit(1);
    }
}
