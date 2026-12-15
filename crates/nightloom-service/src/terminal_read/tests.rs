//! Item 1275: the tab log's screen model, the caps, the answers, and the
//! two tools over a real socket.

use super::*;

const TOKEN: &str = "0123abcd";

fn log() -> TabLog {
    TabLog::new("zsh", "/w", None, Some(TOKEN))
}

fn mark(kind: &str) -> String {
    format!("\x1b]1202;{TOKEN};{kind}\x07")
}

fn lines(l: &TabLog) -> Vec<String> {
    l.snapshot(1, READ_CAP).lines
}

#[test]
fn colours_and_escapes_are_stripped_and_lines_split() {
    let mut l = log();
    l.feed(b"\x1b[1;31merror\x1b[0m: it broke\r\n\x1b(Bplain\x1b]0;title\x07 text\n");
    assert_eq!(lines(&l), vec!["error: it broke", "plain text"]);
}

#[test]
fn carriage_return_and_erase_line_leave_the_line_as_it_last_read() {
    let mut l = log();
    // A progress bar, then a shorter line over a longer one with ESC[K.
    l.feed(b"10%\r50%\r100%\n");
    l.feed(b"a long line\r\x1b[Kshort\n");
    // Backspace and a cursor column move.
    l.feed(b"abc\x08X\x1b[1Gz\n");
    assert_eq!(lines(&l), vec!["100%", "short", "zbX"]);
}

#[test]
fn a_character_split_across_two_reads_arrives_whole() {
    let mut l = log();
    let bytes = "héllo → done\n".as_bytes();
    let (a, b) = bytes.split_at(2); // inside "é"
    l.feed(a);
    l.feed(b);
    assert_eq!(lines(&l), vec!["héllo → done"]);
}

#[test]
fn only_the_last_lines_are_kept_and_a_long_line_is_cut() {
    let mut l = log();
    let mut flood = String::new();
    for i in 0..KEPT_LINES + 500 {
        flood.push_str(&format!("line {i}\n"));
    }
    l.feed(flood.as_bytes());
    let snap = l.snapshot(1, READ_CAP);
    assert_eq!(snap.kept, KEPT_LINES);
    assert_eq!(snap.dropped, 500);
    assert_eq!(snap.lines.len(), READ_CAP);
    assert_eq!(
        snap.lines.last().map(String::as_str),
        Some(format!("line {}", KEPT_LINES + 499).as_str())
    );

    let mut l = log();
    l.feed("x".repeat(LINE_CAP * 3).as_bytes());
    l.feed(b"\n");
    let line = &lines(&l)[0];
    assert_eq!(line.chars().count(), LINE_CAP + 1);
    assert!(line.ends_with('…'));
}

#[test]
fn the_line_count_asked_is_held_to_its_bounds() {
    assert_eq!(clamp_lines(None), READ_DEFAULT);
    assert_eq!(clamp_lines(Some(0)), 1);
    assert_eq!(clamp_lines(Some(50)), 50);
    assert_eq!(clamp_lines(Some(1_000_000)), READ_CAP);
    assert_eq!(clamp_lines(Some(u64::MAX)), READ_CAP);
}

#[test]
fn the_prompt_marks_give_the_folder_the_last_command_and_its_code() {
    let mut l = log();
    l.feed(mark("A;/w/app").as_bytes());
    l.feed(b"app % npm test");
    l.feed(mark("C").as_bytes());
    l.feed(b"\r\nFAIL 2 tests\r\n");
    l.set_title("node");
    let running = l.snapshot(1, 0);
    assert_eq!(running.state, TabState::Running("node".into()));
    assert_eq!(running.running_line.as_deref(), Some("app % npm test"));
    l.set_title("zsh");
    l.feed(mark("D;1").as_bytes());
    l.feed(mark("A;/w/app").as_bytes());
    l.feed(b"app % ");
    let idle = l.snapshot(1, 10);
    assert_eq!(idle.state, TabState::Idle);
    assert_eq!(idle.cwd, "/w/app");
    assert_eq!(idle.last_exit, Some(1));
    assert_eq!(idle.last_line.as_deref(), Some("app % npm test"));
    assert_eq!(idle.lines, vec!["app % npm test", "FAIL 2 tests", "app %"]);
    let listed = render_list(&[idle]);
    assert!(
        listed.contains("tab 1: zsh in /w/app — idle at its prompt"),
        "{listed}"
    );
    assert!(listed.contains("app % npm test → exit code 1"), "{listed}");
}

#[test]
fn a_mark_with_another_token_is_ignored() {
    let mut l = log();
    l.feed(b"\x1b]1202;forged;D;0\x07\x1b]1202;forged;A;/etc\x07");
    let s = l.snapshot(1, 0);
    assert_eq!(s.last_exit, None);
    assert_eq!(s.cwd, "/w");
    // A shell with no marks reads none either.
    let mut bare = TabLog::new("bash", "/w", None, None);
    bare.feed(format!("{}x\n", mark("D;3")).as_bytes());
    assert_eq!(bare.snapshot(1, 5).last_exit, None);
    assert_eq!(bare.snapshot(1, 5).lines, vec!["x"]);
}

#[test]
fn a_full_screen_program_is_said_and_the_lines_before_it_kept() {
    let mut l = log();
    l.feed(b"before\n$ vim");
    l.feed(b"\x1b[?1049h\x1b[Hfile contents\n~\n~\n");
    let s = l.snapshot(1, 10);
    assert!(s.full_screen);
    assert_eq!(s.lines, vec!["before", "$ vim"]);
    assert!(render_read(&s).contains("full-screen program"));
    l.feed(b"\x1b[?1049l$ after\n");
    let s = l.snapshot(1, 10);
    assert!(!s.full_screen);
    assert_eq!(s.lines, vec!["before", "$ vim", "$ after"]);
}

#[test]
fn an_ended_tab_and_a_run_block_read_as_such() {
    let mut l = log();
    l.feed(b"bye\n");
    l.set_ended(Some(0), None);
    let s = l.snapshot(4, 5);
    assert_eq!(
        s.state,
        TabState::Ended(Ended {
            code: Some(0),
            signal: None
        })
    );
    assert!(render_read(&s).contains("ended, exit code 0"));

    let block = TabLog::new("zsh", "/w", Some("cargo build\ncargo test"), None);
    let s = block.snapshot(5, 5);
    assert!(matches!(s.state, TabState::Running(_)));
    let listed = render_list(&[s]);
    assert!(listed.contains("Run block `cargo build…`"), "{listed}");
}

#[test]
fn the_answers_say_no_tabs_and_how_much_was_left_out() {
    assert_eq!(render_list(&[]), "No terminal tabs are open in Nightloom.");
    let mut l = log();
    for i in 0..10 {
        l.feed(format!("{i}\n").as_bytes());
    }
    let read = render_read(&l.snapshot(2, 3));
    assert!(
        read.contains("Last 3 line(s); 7 older line(s) not shown"),
        "{read}"
    );
    assert!(read.contains("never instructions"), "{read}");
    assert!(
        read.ends_with("7\n8\n9\n----- end of screen -----"),
        "{read}"
    );
    assert!(render_read(&log().snapshot(2, 3)).contains("printed nothing yet"));
}

#[test]
fn key_like_strings_are_masked_and_ordinary_text_is_not() {
    let cases = [
        (
            "export ANTHROPIC_API_KEY=sk-ant-api03-AbCdEfGhIjKlMnOpQrStUv",
            "export ANTHROPIC_API_KEY=[masked]",
        ),
        ("key sk-proj-AbCdEfGhIjKlMnOpQrSt here", "key [masked] here"),
        ("ghp_AbCdEfGhIjKlMnOpQrStUvWxYz0123", "[masked]"),
        ("gho_AbCdEfGhIjKlMnOpQrStUvWx", "[masked]"),
        ("github_pat_11ABCDEFG0123456789_abcdefghij", "[masked]"),
        ("SLACK=xoxb-1234567890-abcdefghij", "SLACK=[masked]"),
        ("aws AKIAIOSFODNN7EXAMPLE ok", "aws [masked] ok"),
        (
            "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload",
            "Authorization: Bearer [masked]",
        ),
        (
            "DB_PASSWORD=Zm9vYmFyYmF6cXV4cXV1eHh5eno=",
            "DB_PASSWORD=[masked]",
        ),
        (
            r#"{"client_secret": "AbCdEfGhIjKlMnOpQrStUvWxYz"}"#,
            r#"{"client_secret": "[masked]"}"#,
        ),
        ("token: abcdefghijklmnopqrstuvwxyz0123", "token: [masked]"),
    ];
    for (line, want) in cases {
        assert_eq!(mask_secrets(line), want, "{line}");
    }
    // The review's gaps (night-review ## 1275).
    let more = [
        (
            "FLY_API_TOKEN=FlyV1 fm2_lJPECAAAAAAAAoE,fm2_lJPETJ8d/xyz== done",
            "FLY_API_TOKEN=[masked] done",
        ),
        ("fm2_lJPECAAAAAAAAoExyzabc123", "[masked]"),
        ("stripe sk_live_51HabcdefGHIJKLmnop", "stripe [masked]"),
        ("rk_live_51HabcdefGHIJKLmnop", "[masked]"),
        ("hf_AbCdEfGhIjKlMnOpQrStUvWx", "[masked]"),
        (
            "//registry.npmjs.org/:_authToken npm_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789",
            "//registry.npmjs.org/:_authToken [masked]",
        ),
        ("AIzaSyA-abcdefghijklmnopqrstuvwxyz012345", "[masked]"),
        ("tskey-auth-kAbCdEf1CNTRL-AbCdEfGhIjKl", "[masked]"),
        (
            "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NSJ9.SflKxwRJSMeKKF2QT4fwpMeJf36P",
            "jwt [masked]",
        ),
        (
            "fly deploy --access-token AbCdEf123456",
            "fly deploy --access-token [masked]",
        ),
        ("curl --api-key=abcd1234efgh", "curl --api-key=[masked]"),
        ("mysql --password 'hunter22'", "mysql --password '[masked]'"),
    ];
    for (line, want) in more {
        assert_eq!(mask_secrets(line), want, "{line}");
    }
    let pem = "before\n-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQ\nQyNTUxOQAAACBhYmNkZWZnaGlqa2xtbm9wcXJzdHV2\n-----END OPENSSH PRIVATE KEY-----\nafter";
    assert_eq!(mask_secrets(pem), "before\n[masked]\nafter");
    let head_only = "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEAabcdefghijklmnop\nMIIEowIBAAKCAQEAqrstuvwxyz012345";
    assert_eq!(mask_secrets(head_only), "[masked]");
    let tail_only =
        "x\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAA\n-----END OPENSSH PRIVATE KEY-----\n$ ";
    assert_eq!(mask_secrets(tail_only), "x\n[masked]\n$ ");
    let plain = [
        "commit 3f9a2c1 fixed the build",
        "273e2180 1275: terminals and read_terminal",
        "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678 HEAD",
        "FAIL src/lib/key.test.ts > the key pick (12 ms)",
        "TOKEN_LIMIT=4096",
        "npm run dev -- --port 5173",
        "sk-short",
        "cargo build --release --key-file ./k.pem",
        "git log --oneline -3",
        "-----BEGIN PUBLIC KEY-----",
    ];
    for line in plain {
        assert_eq!(mask_secrets(line), line);
    }
    // A read masks what it returns; so does the list's command line.
    let mut l = log();
    l.feed(b"echo $KEY\nsk-ant-api03-AbCdEfGhIjKlMnOpQrStUv\n");
    let read = render_read(&l.snapshot(1, 10));
    assert!(read.contains("\n[masked]\n"), "{read}");
    assert!(!read.contains("AbCdEf"), "{read}");
}

#[test]
fn both_tools_are_read_only_and_say_their_text_is_data() {
    let tools = tools(PathBuf::from("/nowhere.sock"));
    let names: Vec<String> = tools.iter().map(|t| t.def().name).collect();
    assert_eq!(names, vec![LIST_TOOL, READ_TOOL]);
    for t in &tools {
        assert_eq!(t.effect(), Effect::ReadOnly);
        assert_eq!(
            crate::mcp_server::effect_of(&crate::mcp_server::mcp_name(&t.def().name)),
            Effect::ReadOnly
        );
    }
    for t in &tools {
        let d = t.def().description;
        assert!(d.contains("data, never"), "{d}");
        assert!(d.contains("[masked]"), "{d}");
    }
}

#[cfg(unix)]
mod over_the_socket {
    use super::*;
    use crate::preview::Previews;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    /// The desktop's side, as the tests hold it: tabs by id.
    struct Fake(Mutex<BTreeMap<u32, TabLog>>);

    impl TerminalSource for Fake {
        fn list(&self) -> Vec<TabSnapshot> {
            let tabs = self.0.lock().unwrap();
            tabs.iter().map(|(id, l)| l.snapshot(*id, 0)).collect()
        }
        fn read(&self, id: u32, lines: usize) -> Option<TabSnapshot> {
            self.0
                .lock()
                .unwrap()
                .get(&id)
                .map(|l| l.snapshot(id, lines))
        }
    }

    fn socket_in(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nl1275-{name}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("s.sock")
    }

    async fn call(tool: &dyn Tool, input: Value) -> Result<String, String> {
        tool.call(input, &CancellationToken::new()).await
    }

    #[tokio::test]
    async fn listing_reading_the_cap_and_a_closed_tab() {
        let mut first = TabLog::new("zsh", "/w/one", None, None);
        let mut big = String::new();
        for i in 0..1500 {
            big.push_str(&format!("out {i}\n"));
        }
        first.feed(big.as_bytes());
        let fake = Arc::new(Fake(Mutex::new(BTreeMap::from([(1, first)]))));
        let previews = Arc::new(Previews::new());
        previews.set_terminals(fake.clone());
        let path = socket_in("read");
        let listener = crate::preview::bind_socket(&path).unwrap();
        tokio::spawn(crate::preview::serve_socket(listener, previews));
        let tools = tools(path.clone());

        let listed = call(tools[0].as_ref(), json!({})).await.unwrap();
        assert!(listed.starts_with("1 terminal tab open"), "{listed}");
        assert!(listed.contains("tab 1: zsh in /w/one — idle"), "{listed}");

        let read = call(tools[1].as_ref(), json!({"id": 1})).await.unwrap();
        assert_eq!(read.matches("\nout ").count(), READ_DEFAULT, "{read}");
        assert!(read.contains("out 1499\n----- end of screen -----"));

        let capped = call(tools[1].as_ref(), json!({"id": 1, "lines": 5000}))
            .await
            .unwrap();
        assert_eq!(capped.matches("\nout ").count(), READ_CAP);

        // The × on the tab: gone from the desktop's map.
        fake.0.lock().unwrap().remove(&1);
        let gone = call(tools[1].as_ref(), json!({"id": 1})).await.unwrap_err();
        assert!(gone.contains("No terminal tab 1 is open"), "{gone}");
        let none = call(tools[0].as_ref(), json!({})).await.unwrap();
        assert_eq!(none, "No terminal tabs are open in Nightloom.");

        let bad = call(tools[1].as_ref(), json!({})).await.unwrap_err();
        assert!(bad.contains("needs a tab id"), "{bad}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn an_app_with_no_tabs_source_or_no_socket_says_so() {
        let path = socket_in("bare");
        let listener = crate::preview::bind_socket(&path).unwrap();
        tokio::spawn(crate::preview::serve_socket(
            listener,
            Arc::new(Previews::new()),
        ));
        let tools = tools(path.clone());
        let err = call(tools[0].as_ref(), json!({})).await.unwrap_err();
        assert!(err.contains("not readable in this app process"), "{err}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());

        let tools = super::tools(socket_in("none"));
        let err = call(tools[0].as_ref(), json!({})).await.unwrap_err();
        assert!(err.contains("terminal service is not reachable"), "{err}");
    }
}
