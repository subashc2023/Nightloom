//! Item 1207 (blocker 2536): a scheduled run that fails because the network
//! is down waits for the network and runs again, instead of failing once.
//!
//! Why: on 2026-12-06 the Wi-Fi dropped at 1:33 AM and the 4 AM dream and
//! capture each failed once with "Can't reach the API server (ENOTFOUND)" and
//! gave up. Here an error that reads as a dead network (see
//! [`is_network_error`]) is not final: the run polls every [`POLL`] and goes
//! again once the network answers, for at most [`GIVE_UP`] from the first
//! failure. Every step is a line in `<config>/logs/schedule.log`.

use std::future::Future;
use std::path::Path;
use std::time::Duration;

/// How often the network is looked at while a run waits.
pub const POLL: Duration = Duration::from_secs(2 * 60);
/// How long after the first failure a run keeps waiting.
pub const GIVE_UP: Duration = Duration::from_secs(6 * 60 * 60);

/// Whether an error's words say the network was unreachable (DNS lookup
/// failed, connection refused, timed out, the API server could not be
/// reached) rather than anything the run did itself. Pure.
pub fn is_network_error(why: &str) -> bool {
    let w = why.to_ascii_lowercase();
    [
        "enotfound",
        "econnrefused",
        "econnreset",
        "etimedout",
        "ehostunreach",
        "enetunreach",
        "eai_again",
        "can't reach the api server",
        "cannot reach the api server",
        "connection refused",
        "connection error",
        "timed out",
        "network is unreachable",
        "dns error",
    ]
    .iter()
    .any(|k| w.contains(k))
}

/// Whether the network answers now: the API host resolves. (A lookup is the
/// step that failed on 2026-12-06; no request is sent.)
pub async fn network_up() -> bool {
    match tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::lookup_host("api.anthropic.com:443"),
    )
    .await
    {
        Ok(Ok(mut addrs)) => addrs.next().is_some(),
        _ => false,
    }
}

/// One line in the schedule log (`<config>/logs/schedule.log`), stamped like
/// the desktop's own lines. A log that cannot be written is not an error.
pub fn log(config: &Path, line: &str) {
    use std::io::Write;
    let dir = config.join("logs");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("schedule.log"))
    {
        let at = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ");
        let _ = writeln!(f, "{at} {line}");
    }
}

/// Run `attempt`; when it fails with a network error, wait until `up` says
/// the network is back (looking every `poll`; stopping at `give_up` after
/// the first failure, or at once when `cancelled`) and run it again. Any
/// result that is not a network error ends it, and so does the deadline.
/// `label` names the run in the log ("dream", "capture").
#[allow(clippy::too_many_arguments)]
pub async fn retry<T, A, AF, U, UF>(
    config: &Path,
    label: &str,
    mut attempt: A,
    mut up: U,
    cancelled: impl Fn() -> bool,
    poll: Duration,
    give_up: Duration,
) -> Result<T, String>
where
    A: FnMut() -> AF,
    AF: Future<Output = Result<T, String>>,
    U: FnMut() -> UF,
    UF: Future<Output = bool>,
{
    let first = std::time::Instant::now();
    loop {
        let err = match attempt().await {
            Err(e) if is_network_error(&e) => e,
            other => return other,
        };
        if cancelled() || first.elapsed() >= give_up {
            log(
                config,
                &format!("{label}: network error, not retrying: {err}"),
            );
            return Err(err);
        }
        log(
            config,
            &format!(
                "{label}: failed on the network ({err}) — waiting for it, looking every {} min, up to {} h",
                poll.as_secs() / 60,
                give_up.as_secs() / 3600
            ),
        );
        loop {
            tokio::time::sleep(poll).await;
            if cancelled() {
                log(
                    config,
                    &format!("{label}: stopped while waiting for the network"),
                );
                return Err(err);
            }
            if first.elapsed() >= give_up {
                log(
                    config,
                    &format!(
                        "{label}: gave up waiting for the network after {} h",
                        give_up.as_secs() / 3600
                    ),
                );
                return Err(err);
            }
            if up().await {
                break;
            }
        }
        log(
            config,
            &format!(
                "{label}: the network is back after {} min — running it again",
                first.elapsed().as_secs() / 60
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("nightloom-netretry-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn network_words_are_told_from_other_failures() {
        assert!(is_network_error(
            "Can't reach the API server (Connection error (code: ENOTFOUND))"
        ));
        assert!(is_network_error("connect ECONNREFUSED 1.2.3.4:443"));
        assert!(is_network_error("request timed out"));
        assert!(!is_network_error("a dream is already running"));
        assert!(!is_network_error(
            "the dream's Claude Code turn failed: bad key"
        ));
    }

    #[tokio::test]
    async fn a_first_enotfound_waits_for_the_network_and_the_run_happens_once() {
        let d = dir();
        let tries = AtomicU32::new(0);
        let looks = AtomicU32::new(0);
        let r: Result<&str, String> = retry(
            &d,
            "dream",
            || async {
                if tries.fetch_add(1, Ordering::SeqCst) == 0 {
                    Err("Can't reach the API server (ENOTFOUND)".to_string())
                } else {
                    Ok("done")
                }
            },
            // Down for the first two looks, then back.
            || async { looks.fetch_add(1, Ordering::SeqCst) >= 2 },
            || false,
            Duration::from_millis(1),
            Duration::from_secs(60),
        )
        .await;
        assert_eq!(r.unwrap(), "done");
        assert_eq!(tries.load(Ordering::SeqCst), 2, "one failure, one run");
        assert_eq!(looks.load(Ordering::SeqCst), 3);
        let log = std::fs::read_to_string(d.join("logs/schedule.log")).unwrap();
        assert!(log.contains("dream: failed on the network"));
        assert!(log.contains("dream: the network is back"));
    }

    #[tokio::test]
    async fn another_error_is_final_at_once() {
        let d = dir();
        let tries = AtomicU32::new(0);
        let r: Result<(), String> = retry(
            &d,
            "capture",
            || async {
                tries.fetch_add(1, Ordering::SeqCst);
                Err("nothing left to capture".to_string())
            },
            || async { true },
            || false,
            Duration::from_millis(1),
            Duration::from_secs(60),
        )
        .await;
        assert!(r.is_err());
        assert_eq!(tries.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn it_gives_up_after_its_deadline_and_on_stop() {
        let d = dir();
        let r: Result<(), String> = retry(
            &d,
            "dream",
            || async { Err("ENOTFOUND".to_string()) },
            || async { false },
            || false,
            Duration::from_millis(1),
            Duration::from_millis(20),
        )
        .await;
        assert_eq!(r.unwrap_err(), "ENOTFOUND");
        let log = std::fs::read_to_string(d.join("logs/schedule.log")).unwrap();
        assert!(log.contains("gave up waiting"));

        let tries = AtomicU32::new(0);
        let stopped = std::sync::atomic::AtomicBool::new(false);
        let r: Result<(), String> = retry(
            &d,
            "dream",
            || async {
                tries.fetch_add(1, Ordering::SeqCst);
                stopped.store(true, Ordering::SeqCst);
                Err("ENOTFOUND".to_string())
            },
            || async { true },
            || stopped.load(Ordering::SeqCst),
            Duration::from_millis(1),
            Duration::from_secs(60),
        )
        .await;
        assert!(r.is_err());
        assert_eq!(tries.load(Ordering::SeqCst), 1);
    }
}
