//! Nightloom's MCP server on stdio, as the desktop's `--mcp-serve` runs it
//! (item 1216 slice 2's live checks: a real Codex thread or Antigravity
//! session is handed this binary with `--ask-engine <json>`).
//!
//! `cargo run -p nightloom-service --example ask_engine_serve -- --ask-engine '{"dir":"…","cwd":"…"}'`

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = nightloom_service::mcp_server::run_blocking(&args) {
        eprintln!("ask_engine_serve: {e}");
        std::process::exit(1);
    }
}
