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
    if let Err(e) = nightloom_service::mcp_server::run_blocking(&args) {
        eprintln!("ask_engine_serve: {e}");
        std::process::exit(1);
    }
}
