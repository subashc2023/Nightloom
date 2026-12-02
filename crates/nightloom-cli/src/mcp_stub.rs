//! `nightloom mcp-stub <recording>` — stands in for one of his MCP servers
//! on the away server (nightshift item 1063): the CLI's keep-warm ping
//! there runs this instead of the real server, and gets the answers the
//! real one gave on the Mac (`initialize`, the tool and prompt lists), so
//! its request matches the Mac's byte for byte. A ping calls no tool.
//!
//! `<recording>` is a path, or a bare `<sha256>.jsonl` found among the
//! server's kit files (`fly_warm_env::stub_source`). Hidden: run by hand
//! it waits on stdin and answers nothing until spoken to.

use anyhow::{Context, Result};
use nightloom_service::fly_warm_env;
use std::path::PathBuf;

#[derive(clap::Args)]
pub struct McpStubArgs {
    /// The recording `prepare` made on the Mac.
    recording: String,
}

pub fn run(args: McpStubArgs) -> Result<()> {
    let home = std::env::var_os("NIGHTLOOM_HOME").map(PathBuf::from);
    let path = fly_warm_env::stub_source(&args.recording, home.as_deref())
        .with_context(|| format!("no recording {}", args.recording))?;
    let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let stdin = std::io::stdin().lock();
    let stdout = std::io::stdout().lock();
    fly_warm_env::replay(&bytes, stdin, stdout)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_finds_a_recording_by_path_and_replays_it() {
        let d = std::env::temp_dir().join(format!("nl-1063-stub-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let rec = br#"{"method":"tools/list","result":{"tools":[{"name":"b"},{"name":"a"}]}}
"#;
        let file = d.join("r.jsonl");
        std::fs::write(&file, rec).unwrap();
        let path = fly_warm_env::stub_source(file.to_str().unwrap(), None).unwrap();
        let mut out = Vec::new();
        let input = "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/list\"}\n";
        fly_warm_env::replay(&std::fs::read(path).unwrap(), input.as_bytes(), &mut out).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"tools\":[{\"name\":\"b\"},{\"name\":\"a\"}]}}\n"
        );
        assert!(fly_warm_env::stub_source("missing.jsonl", Some(&d)).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
