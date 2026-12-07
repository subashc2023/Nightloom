//! Claude's browser keeps its logins (nightshift item 1204, 2026-12-06):
//! his words, "if i sign in why is that not geting saved somewhere?".
//!
//! **Where.** One file per project — Playwright's storage state (cookies and
//! local storage; no profile folder, no browser cache) — at
//! `<project store>/browser-logins/state.json`, the project store being
//! `~/.nightloom/projects/<id>` (or the unfiled store for chats in no
//! project). Never the repo, never iCloud: the folder is 0700 and tagged
//! `com.apple.fileprovider.ignore#P`, the file 0600. Every chat of the
//! project, and every aside's own browser, starts from it and writes back
//! to it ([`super::Browsers`] hands the path to the helper).
//!
//! **What the app reads of it.** Only the sites' names — a cookie's domain,
//! a storage origin's host — for the tab's list; never a value, and nothing
//! of it is logged. *Forget* rewrites the file without the site's entries.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

/// The folder in a project's store.
pub const LOGINS_DIR: &str = "browser-logins";
/// The storage-state file in it.
pub const LOGINS_FILE: &str = "state.json";

/// The project's saved-logins file for a chat's (or an aside's) ask
/// directory: `<store>/sessions/ask/<chat>[/…]` → `<store>/browser-logins/
/// state.json`. `None` when the directory is not under a sessions folder's
/// `ask` (a test's scratch directory, an ephemeral chat).
pub fn file_for(ask_dir: &Path) -> Option<PathBuf> {
    let mut cur = ask_dir;
    loop {
        let parent = cur.parent()?;
        if cur.file_name().is_some_and(|n| n == "ask")
            && parent
                .file_name()
                .is_some_and(|n| n == crate::project::SESSIONS_DIR)
        {
            return Some(parent.parent()?.join(LOGINS_DIR).join(LOGINS_FILE));
        }
        cur = parent;
    }
}

/// Make the file's folder: 0700, kept out of iCloud. Called before a
/// browser that will write the file starts.
pub fn prepare(file: &Path) -> std::io::Result<()> {
    let dir = file
        .parent()
        .ok_or_else(|| std::io::Error::other("no folder"))?;
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        if file.exists() {
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    tag_out_of_icloud(dir);
    Ok(())
}

/// `com.apple.fileprovider.ignore#P` on `dir` (macOS); nothing elsewhere.
/// Best effort: a folder outside iCloud's reach needs no tag.
pub fn tag_out_of_icloud(dir: &Path) {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let (Ok(path), Ok(name)) = (
            CString::new(dir.as_os_str().as_bytes()),
            CString::new("com.apple.fileprovider.ignore#P"),
        ) else {
            return;
        };
        let value = b"1";
        // SAFETY: two NUL-terminated strings and a 1-byte buffer that live
        // across the call; no other memory is touched.
        unsafe {
            libc::setxattr(
                path.as_ptr(),
                name.as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                0,
                0,
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = dir;
}

/// One site the file keeps a login for, as the tab lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedSite {
    /// The site's name: `github.com` (a leading `.` and `www.` dropped).
    pub site: String,
    /// Cookies kept for it.
    pub cookies: usize,
    /// Pages of it with local storage kept.
    pub storage: usize,
}

/// A cookie domain or a host as the list names it.
pub fn site_of(domain: &str) -> String {
    let d = domain.trim().trim_start_matches('.').to_ascii_lowercase();
    d.strip_prefix("www.").map(str::to_string).unwrap_or(d)
}

fn host_of_origin(origin: &str) -> String {
    let rest = origin.split_once("://").map(|(_, r)| r).unwrap_or(origin);
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    site_of(host)
}

/// `a` is `b`, or one is a subdomain of the other.
pub fn same_site(a: &str, b: &str) -> bool {
    a == b || a.ends_with(&format!(".{b}")) || b.ends_with(&format!(".{a}"))
}

fn read(file: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// The sites `file` keeps logins for, by name. Empty for a missing or
/// unreadable file.
pub fn sites(file: &Path) -> Vec<SavedSite> {
    let Some(v) = read(file) else {
        return Vec::new();
    };
    let mut by: BTreeMap<String, SavedSite> = BTreeMap::new();
    fn slot(by: &mut BTreeMap<String, SavedSite>, s: String) -> &mut SavedSite {
        by.entry(s.clone()).or_insert(SavedSite {
            site: s,
            cookies: 0,
            storage: 0,
        })
    }
    for c in v["cookies"].as_array().into_iter().flatten() {
        let s = site_of(c["domain"].as_str().unwrap_or_default());
        if !s.is_empty() {
            slot(&mut by, s).cookies += 1;
        }
    }
    for o in v["origins"].as_array().into_iter().flatten() {
        let s = host_of_origin(o["origin"].as_str().unwrap_or_default());
        let has = o["localStorage"].as_array().is_some_and(|a| !a.is_empty());
        if !s.is_empty() && has {
            slot(&mut by, s).storage += 1;
        }
    }
    by.into_values().collect()
}

/// Rewrite `file` without `site` (and its subdomains), or empty it when
/// `site` is `None`. Returns what is left.
pub fn forget(file: &Path, site: Option<&str>) -> std::io::Result<Vec<SavedSite>> {
    let Some(mut v) = read(file) else {
        return Ok(Vec::new());
    };
    match site.map(site_of) {
        None => v = serde_json::json!({"cookies": [], "origins": []}),
        Some(want) => {
            if let Some(a) = v["cookies"].as_array_mut() {
                a.retain(|c| !same_site(&site_of(c["domain"].as_str().unwrap_or_default()), &want));
            }
            if let Some(a) = v["origins"].as_array_mut() {
                a.retain(|o| {
                    !same_site(
                        &host_of_origin(o["origin"].as_str().unwrap_or_default()),
                        &want,
                    )
                });
            }
        }
    }
    write_private(
        file,
        &serde_json::to_vec(&v).map_err(std::io::Error::other)?,
    )?;
    Ok(sites(file))
}

/// Write `bytes` to `path` through a 0600 temporary file and a rename.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    {
        use std::io::Write as _;
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        f.write_all(bytes)?;
    }
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_the_projects_and_an_asides_is_the_same() {
        let store = Path::new("/c/projects/p1");
        let chat = store.join("sessions/ask/chat-1");
        let want = store.join("browser-logins/state.json");
        assert_eq!(file_for(&chat), Some(want.clone()));
        assert_eq!(file_for(&chat.join("asides/k")), Some(want));
        assert_eq!(file_for(Path::new("/tmp/x/ask/c")), None);
    }

    #[test]
    fn sites_are_listed_by_name_and_forget_drops_one_or_all() {
        let d = std::env::temp_dir().join(format!("nl-1204-sites-{}", uuid::Uuid::new_v4()));
        let f = d.join(LOGINS_DIR).join(LOGINS_FILE);
        prepare(&f).unwrap();
        let v = serde_json::json!({
            "cookies": [
                {"name": "s", "value": "v1", "domain": ".github.com", "path": "/"},
                {"name": "t", "value": "v2", "domain": "api.github.com", "path": "/"},
                {"name": "u", "value": "v3", "domain": "www.example.org", "path": "/"}
            ],
            "origins": [
                {"origin": "https://example.org", "localStorage": [{"name": "k", "value": "x"}]}
            ]
        });
        write_private(&f, v.to_string().as_bytes()).unwrap();
        let s = sites(&f);
        assert_eq!(
            s.iter().map(|x| x.site.as_str()).collect::<Vec<_>>(),
            ["api.github.com", "example.org", "github.com"]
        );
        let left = forget(&f, Some("github.com")).unwrap();
        assert_eq!(
            left.iter().map(|x| x.site.as_str()).collect::<Vec<_>>(),
            ["example.org"]
        );
        assert_eq!(left[0].storage, 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(
                std::fs::metadata(f.parent().unwrap())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
        }
        assert!(forget(&f, None).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
