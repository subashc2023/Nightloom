use super::*;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nl-1063-env-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A made-up `~/.claude.json`: servers with env, headers and a URL; a
/// key-named credential at the top, deep in a project, and shaped like a
/// key under a flag cache; projects above and beside the chat's folder.
const CLAUDE_JSON: &str = r#"{
  "numStartups": 3,
  "primaryApiKey": "sk-ant-api03-MADEUP",
  "customApiKeyResponses": {"approved": ["MADEUPTAIL"], "rejected": []},
  "oauthAccount": {"accountUuid": "acct-1", "emailAddress": "someone@example.com"},
  "lastTotalInputTokens": 42,
  "cachedGrowthBookFeatures": {"flag_b": {"impressionKey": "keep-me"}, "flag_a": true, "leak": "sk-ant-oat01-MADEUP"},
  "mcpServers": {
    "zeta": {"type": "stdio", "command": "zeta-server", "args": ["--x"], "env": {"ZETA_TOKEN": "MADEUP-ENV-VALUE"}},
    "alpha": {"type": "http", "url": "https://mcp.example.com/MADEUP-URL", "headers": {"Authorization": "Bearer MADEUP-HEADER"}}
  },
  "projects": {
    "/Users/someone": {"allowedTools": [], "lastCost": 1.5},
    "/Users/someone/work": {"hasTrustDialogAccepted": true, "lastSessionId": "s", "apiKeyHelper": "MADEUP-HELPER",
      "mcpServers": {"proj": {"command": "proj-server", "env": {"PASSWORD": "MADEUP-PROJECT"}}}},
    "/Users/someone/other": {"hasTrustDialogAccepted": true}
  }
}"#;

#[test]
fn the_sanitised_claude_json_keeps_names_and_flags_and_loses_every_secret() {
    let mut seen = Vec::new();
    let out = sanitize_claude_json(
        CLAUDE_JSON.as_bytes(),
        &|p| p == "/Users/someone" || p == "/Users/someone/work",
        &mut |scope, name, entry| {
            seen.push(format!("{scope}/{name}"));
            Some(stub_entry(entry, &format!("{name}.jsonl")))
        },
    )
    .unwrap();
    let text = String::from_utf8(out.clone()).unwrap();
    for secret in [
        "MADEUP-ENV-VALUE",
        "MADEUP-URL",
        "MADEUP-HEADER",
        "MADEUP-PROJECT",
        "MADEUP-HELPER",
        "MADEUPTAIL",
        "sk-ant-",
        "Bearer",
        "\"env\"",
        "\"headers\"",
        "\"url\"",
    ] {
        assert!(!text.contains(secret), "{secret} survived");
    }
    assert_eq!(
        seen,
        [
            "user/zeta",
            "user/alpha",
            "project:/Users/someone/work/proj"
        ]
    );
    let v = OJson::parse(&out).unwrap();
    let names: Vec<&str> = v
        .get("mcpServers")
        .unwrap()
        .entries()
        .iter()
        .map(|(k, _)| k.as_str())
        .collect();
    assert_eq!(names, ["zeta", "alpha"], "server names and order survive");
    assert_eq!(
        v.get("mcpServers").unwrap().get("zeta").unwrap().to_value(),
        serde_json::json!({"type": "stdio", "command": "nightloom", "args": ["mcp-stub", "zeta.jsonl"]})
    );
    let plain = v.to_value();
    assert_eq!(
        plain["oauthAccount"]["accountUuid"], "acct-1",
        "the account's shape stays"
    );
    assert_eq!(
        plain["cachedGrowthBookFeatures"]["flag_b"]["impressionKey"],
        "keep-me"
    );
    assert_eq!(plain["cachedGrowthBookFeatures"]["flag_a"], true);
    assert_eq!(
        plain["lastTotalInputTokens"], 42,
        "a counter is not a credential"
    );
    let projects = plain["projects"].as_object().unwrap();
    assert!(projects.contains_key("/Users/someone/work"));
    assert!(
        !projects.contains_key("/Users/someone/other"),
        "another folder's entry stays home"
    );
    assert!(
        projects["/Users/someone/work"]
            .get("lastSessionId")
            .is_none()
    );
    assert_eq!(
        projects["/Users/someone/work"]["hasTrustDialogAccepted"],
        true
    );
}

#[test]
fn a_dot_mcp_json_drops_what_the_callback_drops_and_scrubs_env() {
    let src = br#"{"mcpServers":{"b":{"command":"b","env":{"K":"MADEUP"}},"a":{"command":"a"}}}"#;
    let out = sanitize_mcp_json(src, &mut |name, e| {
        (name == "b").then(|| stub_entry(e, "x.jsonl"))
    })
    .unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(!text.contains("MADEUP"));
    assert!(text.contains("\"b\"") && !text.contains("\"a\""));
}

fn recording() -> Vec<u8> {
    recording_bytes(&[
        RecLine {
            method: "initialize".into(),
            cursor: None,
            answer: (
                "result".into(),
                OJson::parse(br#"{"protocolVersion":"2025-06-18","serverInfo":{"name":"s"},"capabilities":{"tools":{}},"instructions":"use me"}"#).unwrap(),
            ),
        },
        RecLine {
            method: "tools/list".into(),
            cursor: None,
            answer: (
                "result".into(),
                OJson::parse(br#"{"tools":[{"name":"t","inputSchema":{"zeta":1,"alpha":{"b":2,"a":1}}}],"nextCursor":"p2"}"#).unwrap(),
            ),
        },
        RecLine {
            method: "tools/list".into(),
            cursor: Some("p2".into()),
            answer: ("result".into(), OJson::parse(br#"{"tools":[{"name":"u"}]}"#).unwrap()),
        },
        RecLine {
            method: "prompts/list".into(),
            cursor: None,
            answer: ("error".into(), OJson::parse(br#"{"code":-32601,"message":"Method not found"}"#).unwrap()),
        },
    ])
}

#[test]
fn the_replay_answers_by_method_under_the_request_id_in_the_recorded_order() {
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":7,"method":"initialize","params":{}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        "not json\n",
        r#"{"jsonrpc":"2.0","id":"a","method":"tools/list","params":{}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":9,"method":"tools/list","params":{"cursor":"p2"}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":10,"method":"prompts/list"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"t"}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":12,"method":"ping"}"#,
        "\n",
    );
    let mut out = Vec::new();
    replay(&recording(), input.as_bytes(), &mut out).unwrap();
    let lines: Vec<&str> = std::str::from_utf8(&out).unwrap().lines().collect();
    assert_eq!(
        lines.len(),
        6,
        "one answer per request; the notification and junk get none"
    );
    assert_eq!(
        lines[0],
        r#"{"jsonrpc":"2.0","id":7,"result":{"protocolVersion":"2025-06-18","serverInfo":{"name":"s"},"capabilities":{"tools":{}},"instructions":"use me"}}"#
    );
    assert_eq!(
        lines[1],
        r#"{"jsonrpc":"2.0","id":"a","result":{"tools":[{"name":"t","inputSchema":{"zeta":1,"alpha":{"b":2,"a":1}}}],"nextCursor":"p2"}}"#,
        "key order is the server's"
    );
    assert!(lines[2].contains(r#""id":9"#) && lines[2].contains(r#""name":"u""#));
    assert!(lines[3].contains(r#""id":10,"error""#) && lines[3].contains("Method not found"));
    assert!(lines[4].contains(r#""id":11,"error":{"code":-32601"#));
    assert_eq!(lines[5], r#"{"jsonrpc":"2.0","id":12,"result":{}}"#);
}

#[test]
fn a_bare_stub_name_is_found_among_the_servers_blobs() {
    let d = tmp("source");
    let bytes = recording();
    let sha = sha256_hex(&bytes);
    let blob = d.join("warm").join("blobs").join(&sha);
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, &bytes).unwrap();
    assert_eq!(
        stub_source(&format!("{sha}.jsonl"), Some(&d)),
        Some(blob.clone())
    );
    assert_eq!(stub_source("../../etc/passwd.jsonl", Some(&d)), None);
    assert_eq!(stub_source(&format!("{sha}.jsonl"), None), None);
    let direct = d.join("direct.jsonl");
    std::fs::write(&direct, b"").unwrap();
    assert_eq!(stub_source(direct.to_str().unwrap(), None), Some(direct));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn imports_skip_code_and_resolve_home_and_relative_paths() {
    let home = Path::new("/Users/someone");
    let text = "See @~/.claude/p.md and @notes/a.md.\n`@not/this` x @/abs/b.md\n```\n@fenced\n```\nmail me@example.com\n";
    let got = imports(text, Path::new("/Users/someone/work"), home);
    assert_eq!(
        got,
        [
            PathBuf::from("/Users/someone/.claude/p.md"),
            PathBuf::from("/Users/someone/work/notes/a.md"),
            PathBuf::from("/abs/b.md"),
        ]
    );
}

#[test]
fn expand_fills_variables_and_defaults_and_leaves_unknowns() {
    let env = |k: &str| (k == "A").then(|| "1".to_string());
    assert_eq!(expand("${A}/x/${B:-d}/${C}", &env), "1/x/d/${C}");
    assert_eq!(project_slug(Path::new("/Users/a.b/c d")), "-Users-a-b-c-d");
}

fn python() -> Option<&'static str> {
    [
        "/usr/bin/python3",
        "/usr/local/bin/python3",
        "/opt/homebrew/bin/python3",
    ]
    .into_iter()
    .find(|p| Path::new(p).is_file())
}

/// A fake stdio MCP server: answers initialize and tools/list, refuses
/// the rest, asks the client for roots once.
const FAKE_SERVER: &str = r#"
import sys, json
asked = False
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m or "method" not in m:
        continue
    if not asked:
        asked = True
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": "srv-1", "method": "roots/list"}) + "\n")
        sys.stdout.flush()
        json.loads(sys.stdin.readline())
    meth = m["method"]
    if meth == "initialize":
        r = {"result": {"protocolVersion": m["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "fake"}}}
    elif meth == "tools/list":
        r = {"result": {"tools": [{"name": "t", "inputSchema": {"type": "object", "zeta": 1, "alpha": 2}}]}}
    else:
        r = {"error": {"code": -32601, "message": "no"}}
    r.update({"jsonrpc": "2.0", "id": m["id"]})
    sys.stdout.write(json.dumps(r) + "\n")
    sys.stdout.flush()
"#;

#[test]
fn a_recording_keeps_each_answer_and_the_servers_key_order() {
    let Some(py) = python() else {
        eprintln!("no python3: skipped");
        return;
    };
    let d = tmp("record");
    write(&d.join("fake.py"), FAKE_SERVER);
    let launch = Launch {
        command: py.into(),
        args: vec![d.join("fake.py").to_string_lossy().into_owned()],
        env: vec![],
        cwd: d.clone(),
    };
    let lines = record(&launch, "2.1.334", &[]).unwrap();
    let methods: Vec<&str> = lines.iter().map(|l| l.method.as_str()).collect();
    assert_eq!(
        methods,
        [
            "initialize",
            "tools/list",
            "prompts/list",
            "resources/list",
            "resources/templates/list"
        ]
    );
    assert_eq!(
        lines[0].answer.1.get("protocolVersion").unwrap().as_str(),
        Some(PROTOCOL_VERSION)
    );
    let text = String::from_utf8(recording_bytes(&lines)).unwrap();
    assert!(
        text.contains(r#"{"type":"object","zeta":1,"alpha":2}"#),
        "{text}"
    );
    assert_eq!(lines[2].answer.0, "error");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_server_that_cannot_start_is_an_error_naming_nothing_of_its_config() {
    let d = tmp("nostart");
    let launch = Launch {
        command: "/nonexistent/MADEUP-PATH".into(),
        args: vec![],
        env: vec![("SECRET".into(), "MADEUP-VALUE".into())],
        cwd: d.clone(),
    };
    let e = record(&launch, "x", &[]).unwrap_err();
    assert!(!e.contains("MADEUP"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

/// A made-up home and chat, and the files `prepare` sends.
#[test]
fn prepare_sends_config_and_stubs_never_a_secret_and_records_once_a_day() {
    let d = tmp("prepare");
    let home = d.join("Users").join("someone");
    let work = home.join("proj").join("work");
    let c = home.join(".claude");
    write(&c.join("CLAUDE.md"), "Rules.\n@~/.claude/practices/p.md\n");
    write(&c.join("practices/p.md"), "Practice.\n");
    write(&c.join("practices/unrelated.md"), "Not imported.\n");
    write(
        &c.join("settings.json"),
        &format!(
            r#"{{"hooks":{{"Stop":[{{"hooks":[{{"type":"command","command":"python3 {}/.claude/practices/hook.py"}}]}}]}}}}"#,
            home.display()
        ),
    );
    write(&c.join("practices/hook.py"), "print()\n");
    write(&c.join("skills/s/SKILL.md"), "---\nname: s\n---\n");
    write(&c.join("skills/s/node_modules/x.js"), "x\n");
    write(&c.join("agents/a.md"), "agent\n");
    write(&c.join("oauth-token"), "MADEUP-TOKEN\n");
    write(&c.join(".credentials.json"), "{}\n");
    write(&c.join("history.jsonl"), "{}\n");
    write(&c.join("hooks/notify.log"), "log\n");
    write(&c.join("hooks/api-token.txt"), "MADEUP\n");
    let slug = project_slug(&work);
    write(
        &c.join("projects").join(&slug).join("memory/MEMORY.md"),
        "- memory\n",
    );
    write(
        &c.join("projects").join(&slug).join("other-session.jsonl"),
        "{}\n",
    );
    write(&home.join("CLAUDE.md"), "home rules\n");
    write(&home.join("proj/CLAUDE.md"), "parent rules\n");
    write(&work.join("CLAUDE.md"), "Folder rules.\n@CONTRACT.md\n");
    write(&work.join("CONTRACT.md"), "contract\n");
    write(&work.join("README.md"), "not config\n");
    write(&work.join(".claude/settings.local.json"), "{}\n");
    write(&work.join(".claude/worktrees/w/CLAUDE.md"), "a worktree\n");
    write(&work.join(".env"), "MADEUP=1\n");
    let mut servers = String::from("{}");
    if let Some(py) = python() {
        write(&d.join("fake.py"), FAKE_SERVER);
        servers = serde_json::json!({
            "fake": {"command": py, "args": [d.join("fake.py")], "env": {"FAKE_TOKEN": "MADEUP-ENV"}}
        })
        .to_string();
    }
    write(
        &home.join(".claude.json"),
        &format!(
            r#"{{"primaryApiKey":"sk-ant-MADEUP","mcpServers":{servers},"projects":{{"{}":{{"hasTrustDialogAccepted":true}}}}}}"#,
            work.display()
        ),
    );
    let mcp_config = serde_json::json!({"mcpServers": serde_json::from_str::<serde_json::Value>(&servers).unwrap()}).to_string();
    let spec = ForkSpec {
        binary: "claude".into(),
        workspace: work.clone(),
        argv: vec![
            "-p".into(),
            "ping".into(),
            "--mcp-config".into(),
            mcp_config,
            "--resume".into(),
            "s1".into(),
        ],
        env: vec![],
        env_remove: vec![],
    };
    let scratch = d.join("scratch");
    let (env, spawned) = prepare_at(&home, &spec, &scratch, 1_000_000).unwrap();
    let rels: Vec<(FileKind, &str)> = env
        .files
        .iter()
        .map(|(f, _)| (f.kind, f.rel.as_str()))
        .collect();
    for (f, src) in &env.files {
        match f.kind {
            FileKind::Home => assert!(home_allowed(&f.rel) && kit_rel(&f.rel), "{}", f.rel),
            FileKind::Work => assert!(kit_rel(&f.rel), "{}", f.rel),
            FileKind::Stub => assert!(f.rel.len() == 70 && f.rel.ends_with(".jsonl")),
            FileKind::Session => panic!("prepare never sends the session"),
        }
        let bytes = std::fs::read(src).unwrap();
        assert_eq!(
            (bytes.len() as u64, sha256_hex(&bytes)),
            (f.len, f.sha256.clone()),
            "{}",
            f.rel
        );
        assert!(
            !String::from_utf8_lossy(&bytes).contains("MADEUP"),
            "{} carries a secret",
            f.rel
        );
    }
    for want in [
        (FileKind::Home, ".claude/CLAUDE.md"),
        (FileKind::Home, ".claude/practices/p.md"),
        (FileKind::Home, ".claude/practices/hook.py"),
        (FileKind::Home, ".claude/settings.json"),
        (FileKind::Home, ".claude/skills/s/SKILL.md"),
        (FileKind::Home, ".claude/agents/a.md"),
        (FileKind::Home, ".claude.json"),
        (FileKind::Home, "CLAUDE.md"),
        (FileKind::Home, "proj/CLAUDE.md"),
        (FileKind::Work, "CLAUDE.md"),
        (FileKind::Work, "CONTRACT.md"),
        (FileKind::Work, ".claude/settings.local.json"),
    ] {
        assert!(rels.contains(&want), "{want:?} missing from {rels:?}");
    }
    let memory = format!(".claude/projects/{slug}/memory/MEMORY.md");
    assert!(rels.contains(&(FileKind::Home, memory.as_str())));
    for never in [
        ".claude/oauth-token",
        ".claude/.credentials.json",
        ".claude/history.jsonl",
        ".claude/practices/unrelated.md",
        ".claude/hooks/notify.log",
        ".claude/hooks/api-token.txt",
        ".claude/skills/s/node_modules/x.js",
        "README.md",
        ".env",
        ".claude/worktrees/w/CLAUDE.md",
    ] {
        assert!(!rels.iter().any(|(_, r)| *r == never), "{never} was sent");
    }
    assert!(!rels.iter().any(|(_, r)| r.ends_with("other-session.jsonl")));
    let cfg = &env.fly_argv[3];
    assert!(!cfg.contains("MADEUP"));
    if python().is_some() {
        assert_eq!(
            spawned,
            ["fake: python3"],
            "one server, spawned once though it is in two configs"
        );
        let stubs: Vec<&KitFile> = env
            .files
            .iter()
            .map(|(f, _)| f)
            .filter(|f| f.kind == FileKind::Stub)
            .collect();
        assert_eq!(stubs.len(), 1);
        assert!(
            cfg.contains(&format!("{STUBS_SLOT}/{}", stubs[0].rel)),
            "{cfg}"
        );
        assert!(cfg.contains(r#""command":"nightloom""#));
        let sanitized = &env
            .files
            .iter()
            .find(|(f, _)| f.rel == ".claude.json")
            .unwrap()
            .1;
        let text = std::fs::read_to_string(sanitized).unwrap();
        assert!(
            text.contains(&format!(r#""args":["mcp-stub","{}"]"#, stubs[0].rel)),
            "{text}"
        );
        // The next reply, an hour on: nothing spawned, same files.
        let (again, spawned) = prepare_at(&home, &spec, &scratch, 1_000_000 + 3_600_000).unwrap();
        assert!(spawned.is_empty(), "recorded at most once a day");
        assert_eq!(
            again.files.iter().map(|(f, _)| f).collect::<Vec<_>>(),
            env.files.iter().map(|(f, _)| f).collect::<Vec<_>>()
        );
        // A day on: recorded again.
        let (_, spawned) =
            prepare_at(&home, &spec, &scratch, 1_000_000 + RECORD_EVERY_MS + 1).unwrap();
        assert_eq!(spawned.len(), 1);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_remote_server_keeps_the_chat_on_the_mac() {
    let d = tmp("remote");
    let home = d.join("h");
    let work = home.join("w");
    std::fs::create_dir_all(&work).unwrap();
    let spec = ForkSpec {
        binary: "claude".into(),
        workspace: work,
        argv: vec![
            "--mcp-config".into(),
            r#"{"mcpServers":{"web":{"type":"http","url":"https://example.com/MADEUP"}}}"#.into(),
        ],
        env: vec![],
        env_remove: vec![],
    };
    let e = prepare_at(&home, &spec, &d.join("scratch"), 0).unwrap_err();
    assert!(e.contains("web") && !e.contains("MADEUP"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn over_the_cap_is_a_sentence() {
    let d = tmp("cap");
    let home = d.join("h");
    let work = home.join("w");
    std::fs::create_dir_all(&work).unwrap();
    // 31 files of 1 MB of text.
    let mb = "x".repeat(1024 * 1024 - 1);
    for i in 0..31 {
        write(&home.join(format!(".claude/skills/big/{i}.md")), &mb);
    }
    let spec = ForkSpec {
        binary: "claude".into(),
        workspace: work,
        argv: vec![],
        env: vec![],
        env_remove: vec![],
    };
    let e = prepare_at(&home, &spec, &d.join("scratch"), 0).unwrap_err();
    assert!(e.contains("30 MB"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

/// By hand only (it spawns his real MCP servers): `NL_1063_DRY=<fork-spec.json>
/// cargo test -p nightloom-service dry_run_on_a_real_chat -- --ignored --nocapture`.
/// Prints each file's kind, path and size, nothing else; sends nothing.
#[test]
#[ignore]
fn dry_run_on_a_real_chat() {
    let Some(spec_path) = std::env::var_os("NL_1063_DRY") else {
        return;
    };
    let spec: ForkSpec = serde_json::from_slice(&std::fs::read(spec_path).unwrap()).unwrap();
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let scratch = PathBuf::from("/private/tmp/1063-dry");
    let t = Instant::now();
    match prepare_at(
        &home,
        &spec,
        &scratch,
        chrono::Utc::now().timestamp_millis(),
    ) {
        Ok((env, spawned)) => {
            let mut total = 0;
            for (f, _) in &env.files {
                println!("{:5} {:>9}  {}", f.kind.as_str(), f.len, f.rel);
                total += f.len;
            }
            println!(
                "files {} total {} bytes in {:?}",
                env.files.len(),
                total,
                t.elapsed()
            );
            println!("spawned {spawned:?}");
        }
        Err(e) => println!("Err: {e} (after {:?})", t.elapsed()),
    }
}

/// Review fix 2: a settings file loses every credential and keeps the
/// rest (a number under a token's name is a limit, not a secret).
#[test]
fn settings_lose_env_secrets_key_helpers_and_rules_holding_a_token() {
    let raw = r#"{
  "model": "opus",
  "apiKeyHelper": "/bin/MADEUP-HELPER",
  "env": {"GITHUB_TOKEN": "MADEUP-GH", "CLAUDE_CODE_MAX_OUTPUT_TOKENS": "32000", "FOO": "bar", "X": "sk-ant-MADEUP"},
  "permissions": {"allow": ["Bash(ls)", "Bash(curl -H \"Authorization: Bearer MADEUP-RULE\" x)"]}
}"#;
    let out = String::from_utf8(sanitize_settings(raw.as_bytes()).unwrap()).unwrap();
    assert!(!out.contains("MADEUP"), "{out}");
    for kept in [
        "\"model\"",
        "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
        "\"FOO\"",
        "Bash(ls)",
    ] {
        assert!(out.contains(kept), "{kept} in {out}");
    }
    assert!(sanitize_settings(b"not json").is_err());
    let hooked = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"notify"}]}]},"disableAllHooks":false}"#;
    let out = String::from_utf8(sanitize_settings(hooked.as_bytes()).unwrap()).unwrap();
    assert_eq!(
        out, "{\"disableAllHooks\":true}\n",
        "no hook runs on the server"
    );
}

/// Review fix 2: the CLI's own state and key files are never config; a
/// folder's own `projects/` is not his CLI's.
#[test]
fn cli_state_and_key_files_are_never_sent() {
    use crate::fly_warm_server::{home_allowed, work_allowed};
    for no in [
        ".claude/backups/.claude.json.backup.1",
        ".claude/shell-snapshots/snapshot-zsh-1.sh",
        ".claude/session-env/x",
        ".claude/history.jsonl",
        ".claude/projects/-Users-x-p/abc.jsonl",
        ".claude/skills/s/.npmrc",
        ".claude/skills/s/id_ed25519",
    ] {
        assert!(!home_allowed(no), "{no}");
    }
    assert!(home_allowed(".claude/projects/-Users-x-p/memory/MEMORY.md"));
    assert!(home_allowed(".claude/skills/s/SKILL.md"));
    assert!(work_allowed("projects/a/notes.md", false));
    assert!(!work_allowed("deploy/.netrc", false));
    assert!(!work_allowed(".claude/backups/x", true));
}

/// Review fix 2: a chat whose folder is his home sends no `~/.claude`
/// state; its settings go up scrubbed; a link out of a config tree fails
/// `prepare` rather than carrying what it points at.
#[test]
fn a_home_folder_chat_sends_no_cli_state_and_a_link_out_fails() {
    let d = tmp("homechat");
    let home = d.join("h");
    write(
        &home.join(".claude/backups/.claude.json.backup.1"),
        "{\"primaryApiKey\":\"MADEUP\"}",
    );
    write(
        &home.join(".claude/shell-snapshots/s.sh"),
        "export T=MADEUP",
    );
    write(
        &home.join(".claude/settings.json"),
        r#"{"env":{"GITHUB_TOKEN":"MADEUP"}}"#,
    );
    write(&home.join(".claude/agents/a.md"), "# agent");
    let spec = ForkSpec {
        binary: "claude".into(),
        workspace: home.clone(),
        argv: vec![],
        env: vec![],
        env_remove: vec![],
    };
    let (env, _) = prepare_at(&home, &spec, &d.join("scratch"), 0).unwrap();
    let rels: Vec<&str> = env.files.iter().map(|(f, _)| f.rel.as_str()).collect();
    assert!(rels.contains(&".claude/agents/a.md"), "{rels:?}");
    assert!(
        !rels
            .iter()
            .any(|r| r.contains("backups") || r.contains("shell-snapshots")),
        "{rels:?}"
    );
    for (f, src) in &env.files {
        let text = std::fs::read_to_string(src).unwrap();
        assert!(!text.contains("MADEUP"), "{} carries a secret", f.rel);
    }
    // A skill linked to a folder outside the config tree (a Unix symlink;
    // item 1157: Windows CI has no `std::os::unix`, the rest runs there).
    #[cfg(unix)]
    {
        write(&d.join("repo/.npmrc"), "//registry/:_authToken=MADEUP");
        std::os::unix::fs::symlink(d.join("repo"), home.join(".claude/skills")).unwrap();
        let e = prepare_at(&home, &spec, &d.join("scratch"), 0).unwrap_err();
        assert!(e.contains("link"), "{e}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// Blocker 2437: his agents are links into `~/.claude/practices/agents/`.
/// A link whose target stays inside `~/.claude` is followed and its
/// target's content goes up at the link's path; a link that leaves
/// `~/.claude` still fails `prepare`.
#[cfg(unix)] // Unix symlinks throughout (item 1157: Windows CI)
#[test]
fn a_link_inside_dot_claude_is_sent_and_one_leaving_it_still_fails() {
    let d = tmp("linkin");
    let home = d.join("h");
    write(&home.join(".claude/settings.json"), "{}");
    write(
        &home.join(".claude/practices/agents/Explore.md"),
        "# explore agent",
    );
    std::fs::create_dir_all(home.join(".claude/agents")).unwrap();
    std::os::unix::fs::symlink(
        home.join(".claude/practices/agents/Explore.md"),
        home.join(".claude/agents/Explore.md"),
    )
    .unwrap();
    // A whole skills folder linked inside `~/.claude` too.
    write(&home.join(".claude/practices/skills/s/SKILL.md"), "# skill");
    std::os::unix::fs::symlink(
        home.join(".claude/practices/skills"),
        home.join(".claude/skills"),
    )
    .unwrap();
    let spec = ForkSpec {
        binary: "claude".into(),
        workspace: home.clone(),
        argv: vec![],
        env: vec![],
        env_remove: vec![],
    };
    let (env, _) = prepare_at(&home, &spec, &d.join("scratch"), 0).unwrap();
    let agent = env
        .files
        .iter()
        .find(|(f, _)| f.rel == ".claude/agents/Explore.md")
        .unwrap_or_else(|| {
            panic!(
                "{:?}",
                env.files.iter().map(|(f, _)| &f.rel).collect::<Vec<_>>()
            )
        });
    assert_eq!(
        std::fs::read_to_string(&agent.1).unwrap(),
        "# explore agent"
    );
    assert_eq!(agent.0.len, "# explore agent".len() as u64);
    assert!(
        env.files
            .iter()
            .any(|(f, _)| f.rel == ".claude/skills/s/SKILL.md"),
        "a linked skills folder inside ~/.claude is walked"
    );
    // An agent linked out of `~/.claude` (still inside his home).
    write(&home.join("elsewhere/out.md"), "# out");
    std::os::unix::fs::symlink(
        home.join("elsewhere/out.md"),
        home.join(".claude/agents/out.md"),
    )
    .unwrap();
    let e = prepare_at(&home, &spec, &d.join("scratch"), 0).unwrap_err();
    assert!(e.contains("leads outside"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}
