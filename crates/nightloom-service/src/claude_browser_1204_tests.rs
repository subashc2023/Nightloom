//! Item 1204's checks against the real helper and WebKit (skipped, with a
//! line, where Playwright is not installed): a login saved by one launch
//! is there in the next launch of the same project and not in another
//! project's; and a fill from a stand-in `bw` puts its password into the
//! page's field while the string reaches no event, no file and no
//! model-bound answer.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;

const COOKIE: &str = "sid=c1204cookieQ7";
/// The stand-in vault's password: odd enough to appear nowhere by chance.
const FAKE_PW: &str = "pwFAKE1204zQ8xV3";
const ITEM: &str = "a1204a12-0000-4000-8000-120412041204";

fn scratch(tag: &str) -> PathBuf {
    let d = PathBuf::from("/tmp").join(format!("nl-1204-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Requests the page server saw: path with query, and the Cookie header.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

/// An HTTP server on 127.0.0.1: `/set` sets the cookie, `/login` is a
/// sign-in form whose password field reports its value to `/got`.
///
/// Item 1229: a thread per connection. WebKit opens a connection it sends
/// nothing on (seen 2026-12-08: accepted, no request line for seconds) and
/// sends the request on another; a server that read connections one at a
/// time waited on the silent one and never saw the page load.
fn page_server() -> (u16, Seen) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen: Seen = Arc::default();
    let s = seen.clone();
    std::thread::spawn(move || {
        for stream in l.incoming().flatten() {
            let s = s.clone();
            std::thread::spawn(move || serve(stream, &s));
        }
    });
    (port, seen)
}

/// One connection of [`page_server`].
fn serve(stream: std::net::TcpStream, s: &Seen) {
    let mut r = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    if r.read_line(&mut first).is_err() || first.is_empty() {
        return;
    }
    let path = first.split(' ').nth(1).unwrap_or("/").to_string();
    let mut cookie = String::new();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).is_err() || h.trim().is_empty() {
            break;
        }
        if let Some(v) = h
            .strip_prefix("Cookie:")
            .or_else(|| h.strip_prefix("cookie:"))
        {
            cookie = v.trim().to_string();
        }
    }
    s.lock().unwrap().push((path.clone(), cookie));
    let (extra, body) = if path.starts_with("/set") {
        (
            format!("Set-Cookie: {COOKIE}; Path=/; Max-Age=3600\r\n"),
            "<p>set</p>".to_string(),
        )
    } else if path.starts_with("/login") {
        (
            String::new(),
            r#"<form action="/done"><label>Email <input type="email" name="email"></label>
<label>Password <input type="password" name="pw" id="pw"></label><button>Sign in</button></form>
<script>const p=document.getElementById('pw');p.addEventListener('input',()=>fetch('/got?p='+encodeURIComponent(p.value)));fetch('/ready');</script>"#
                .to_string(),
        )
    } else {
        (String::new(), "<p>ok</p>".to_string())
    };
    let mut out = stream;
    let _ = write!(
        out,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

async fn until(secs: u64, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    f()
}

fn saw(seen: &Seen, prefix: &str) -> Option<String> {
    seen.lock()
        .unwrap()
        .iter()
        .find(|(p, _)| p.starts_with(prefix))
        .map(|(_, c)| c.clone())
}

/// The chat's ask directory in `project`'s store under `root`.
fn ask_dir(root: &Path, project: &str, chat: &str) -> PathBuf {
    let d = root
        .join("projects")
        .join(project)
        .join(crate::project::SESSIONS_DIR)
        .join("ask")
        .join(chat);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The chat's browser, started.
async fn started(b: &Arc<Browsers>, chat: &str, ask: &Path) {
    b.endpoint(chat, ask).unwrap();
    let e = b.get(chat).unwrap();
    b.ensure_live(&e).await.expect("the browser starts");
}

async fn goto(b: &Browsers, chat: &str, url: &str) {
    b.nav(chat, "goto", Some(url)).await.unwrap();
}

/// The real helper and Playwright, run from a scratch folder: the helper
/// is written there and the install's `node_modules` linked in, so a test
/// never writes into the live install folder (item 1229: a worktree whose
/// helper differs would have replaced the running app's copy).
fn scratch_launcher(dir: &Path) -> Option<Launcher> {
    let install = crate::agent::own_browser::locate()?;
    let live = crate::agent::own_browser::default_dir()?;
    std::os::unix::fs::symlink(live.join("node_modules"), dir.join("node_modules")).ok()?;
    let helper = crate::agent::own_browser::ensure_helper(dir).ok()?;
    Some(Launcher {
        program: install.node,
        args: vec![
            helper.to_string_lossy().into_owned(),
            dir.to_string_lossy().into_owned(),
        ],
    })
}

fn browsers(tag: &str) -> Option<(Arc<Browsers>, PathBuf)> {
    let socks = scratch(&format!("{tag}-s"));
    let Some(launcher) = scratch_launcher(&scratch(&format!("{tag}-pw"))) else {
        eprintln!("skipped: Playwright is not installed here");
        return None;
    };
    Some((
        Arc::new(Browsers::new(socks.clone()).with_launcher(launcher)),
        socks,
    ))
}

/// Item 1229: the browser these tests start runs its helper from a scratch
/// folder and hands the helper no path inside the live install folder.
#[test]
fn the_tests_browser_never_writes_into_the_live_install() {
    let Some((b, socks)) = browsers("live") else {
        return;
    };
    let live = crate::agent::own_browser::default_dir().unwrap();
    let l = b.launcher().expect("a launcher");
    for a in &l.args {
        assert!(
            !Path::new(a).starts_with(&live),
            "{a} is in the live install {}",
            live.display()
        );
    }
    let helper = std::fs::read_to_string(&l.args[0]).unwrap();
    assert_eq!(helper, crate::agent::own_browser::HELPER_JS);
    let _ = std::fs::remove_dir_all(&socks);
}

#[tokio::test]
async fn a_login_saved_by_one_launch_is_in_the_next_for_the_project_only() {
    let Some((b, socks)) = browsers("keep") else {
        return;
    };
    let root = scratch("keep");
    let (port, seen) = page_server();
    let base = format!("http://127.0.0.1:{port}");

    // Launch 1, project p1: the site sets its login cookie; the browser ends.
    let a = ask_dir(&root, "p1", "chat-a");
    started(&b, "chat-a", &a).await;
    goto(&b, "chat-a", &format!("{base}/set")).await;
    assert!(
        until(20, || saw(&seen, "/set").is_some()).await,
        "the page loaded"
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    b.close("chat-a").await;
    let file = root.join("projects/p1/browser-logins/state.json");
    assert!(until(10, || file.exists()).await, "saved at close");
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(file.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
    }
    let sites = logins::sites(&file);
    assert_eq!(sites.len(), 1, "{sites:?}");
    assert_eq!(sites[0].site, "127.0.0.1");

    // Launch 2, the same project, another chat: signed in.
    let a2 = ask_dir(&root, "p1", "chat-a2");
    started(&b, "chat-a2", &a2).await;
    goto(&b, "chat-a2", &format!("{base}/check-same")).await;
    assert!(until(20, || saw(&seen, "/check-same").is_some()).await);
    let c = saw(&seen, "/check-same").unwrap();
    assert!(
        c.contains(COOKIE),
        "the same project's next launch sent {c:?}"
    );

    // Another project: signed in to nothing.
    let other = ask_dir(&root, "p2", "chat-b");
    started(&b, "chat-b", &other).await;
    goto(&b, "chat-b", &format!("{base}/check-other")).await;
    assert!(until(20, || saw(&seen, "/check-other").is_some()).await);
    let c = saw(&seen, "/check-other").unwrap();
    assert!(!c.contains("sid="), "another project's launch sent {c:?}");

    // Forget: the file loses the site, the running browser its cookie.
    let left = b.forget_logins(&file, Some("127.0.0.1")).await.unwrap();
    assert!(left.is_empty(), "{left:?}");
    goto(&b, "chat-a2", &format!("{base}/after-forget")).await;
    assert!(until(20, || saw(&seen, "/after-forget").is_some()).await);
    let c = saw(&seen, "/after-forget").unwrap();
    assert!(!c.contains("sid="), "after Forget the browser sent {c:?}");

    b.shutdown_all();
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&socks);
}

/// A stand-in `bw` in `dir`: unlocked with any session, one login.
fn fake_bw(dir: &Path) -> crate::bitwarden::Vault {
    let item = serde_json::json!({
        "object": "item", "id": ITEM, "name": "Local site", "type": 1,
        "login": {"username": "octo@example.com", "password": FAKE_PW,
                  "uris": [{"match": null, "uri": "http://127.0.0.1/login"}]}
    })
    .to_string();
    let body = format!(
        r##"#!/bin/sh
echo "$@" >> "{d}/bw-args"
case "$1" in
status) echo '{{"status":"unlocked"}}' ;;
list) printf '%s\n' '[{item}]' ;;
get) if [ "$3" = "{id}" ]; then printf '%s\n' '{item}'; else echo "Not found." >&2; exit 1; fi ;;
esac
"##,
        d = dir.display(),
        id = ITEM,
    );
    let p = dir.join("bw");
    std::fs::write(&p, body).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    let v = crate::bitwarden::Vault::on_path(dir.display().to_string(), Vec::new());
    v.use_session("fakeSession1204==").unwrap();
    v
}

fn hits_under(dir: &Path, needle: &str) -> Vec<String> {
    let mut hits = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if String::from_utf8_lossy(&std::fs::read(&p).unwrap_or_default())
                .contains(needle)
            {
                hits.push(p.display().to_string());
            }
        }
    }
    hits
}

#[tokio::test]
async fn a_fill_from_a_stand_in_bw_reaches_the_field_and_nothing_else() {
    let Some((b, socks)) = browsers("fill") else {
        return;
    };
    let root = scratch("fill");
    let bwdir = root.join("bwbin");
    std::fs::create_dir_all(&bwdir).unwrap();
    let vault = Arc::new(fake_bw(&bwdir));
    let events: Arc<Mutex<Vec<String>>> = Arc::default();
    let ev = events.clone();
    b.set_on_event(Arc::new(move |_, e| {
        ev.lock().unwrap().push(format!("{e:?}"))
    }));
    let (port, seen) = page_server();
    let a = ask_dir(&root, "p1", "chat-f");
    started(&b, "chat-f", &a).await;
    b.watch("chat-f", true).await;
    goto(&b, "chat-f", &format!("http://127.0.0.1:{port}/login")).await;
    // Item 1313: the page says when its form and listener are in place
    // (was a 500 ms sleep — under load the fill met a page not yet built).
    assert!(
        until(60, || saw(&seen, "/ready").is_some()).await,
        "page ready"
    );
    let done = crate::saved_login::fill_with(
        vault,
        &b,
        "chat-f",
        "127.0.0.1",
        &crate::saved_login::LoginPick::Account(None),
    )
    .await
    .expect("filled");
    assert_eq!(done.username, "octo@example.com");
    assert!(!done.partial);
    // The page's own script saw the password in its field.
    assert!(
        until(60, || saw(&seen, &format!("/got?p={FAKE_PW}")).is_some()).await,
        "{:?}",
        seen.lock().unwrap()
    );
    // The model's answer, through the tool, names the account only.
    crate::saved_login::note_filled(&a, "127.0.0.1", &done.username, done.partial).unwrap();
    use nightloom_core::tool::Tool as _;
    let said = crate::saved_login::UseSavedLogin::new(&a)
        .call(
            serde_json::json!({"host": "127.0.0.1"}),
            &nightloom_core::tool::CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(said.starts_with("Filled as octo@example.com"), "{said}");
    assert!(!said.contains(FAKE_PW));
    // The page is marked: scripts are refused until it changes.
    assert!(crate::agent::ask::AskDir::new(&a).secret_page().is_some());
    // No event to the window carries it (frames are pictures; statuses,
    // dialogs: none has it), no file under the store, not bw's arguments.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    b.shutdown_all();
    for e in events.lock().unwrap().iter() {
        assert!(!e.contains(FAKE_PW), "an event carried it: {e}");
    }
    let hits = hits_under(&root.join("projects"), FAKE_PW);
    assert!(hits.is_empty(), "the password is in {hits:?}");
    let args = std::fs::read_to_string(bwdir.join("bw-args")).unwrap();
    assert!(!args.contains(FAKE_PW), "{args}");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&socks);
}
