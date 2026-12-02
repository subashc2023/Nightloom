//! Item 1096: the Mac watches Away (the Fly server his phone opens while the
//! Mac is closed). On Dec 2, 2026, 3:39–~4:10 AM, Fly dropped the machine
//! from its registry after a normal idle stop and answered every request
//! with 503 "[PR01] no known healthy instances" after ~35 s; nothing told
//! anyone (item 1092). Now the Mac asks for the phone page every
//! [`CHECK_EVERY`] while it is awake, every [`RECHECK_EVERY`] while the
//! answer is a gateway error, and says so once after [`ALERT_AFTER`] of them.
//!
//! What counts: only a gateway's answer — 502, 503 or 504 — is "down". A
//! request that gets no answer at all (the Mac offline, DNS, a timeout) is
//! [`Probe::NoAnswer`] and neither starts nor ends a run, so a Mac without
//! internet never reports Away down. A gap between checks longer than
//! [`MAX_GAP`] (the Mac slept) starts the run again: ten minutes means ten
//! minutes the Mac watched.
//!
//! The request is `GET <url>/remote.html` — the page needs no token, so no
//! secret leaves the Mac for it — and it wakes a stopped machine the way the
//! phone does (each costs at most ~10 min of run time, ~0.3¢; item 1041).
use std::time::{Duration, Instant};

/// How often Away is asked while it answers.
pub const CHECK_EVERY: Duration = Duration::from_secs(15 * 60);
/// How often while it answers with a gateway error, so a run is timed.
pub const RECHECK_EVERY: Duration = Duration::from_secs(2 * 60);
/// A run of gateway errors this long raises the notice (once per run).
pub const ALERT_AFTER: Duration = Duration::from_secs(10 * 60);
/// A gap between two checks longer than this (the Mac slept) restarts a run.
pub const MAX_GAP: Duration = Duration::from_secs(5 * 60);
/// One check's limit: Fly's 503 came after ~35 s on Dec 2.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(60);

/// What one check saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// Any answer but a gateway error.
    Answered,
    /// 502, 503 or 504: Fly's proxy found no machine to hand it to.
    Gateway(u16),
    /// No answer at all — not counted either way.
    NoAnswer,
}

/// Whether `status` is a gateway's "the server behind me did not answer".
pub fn is_gateway(status: u16) -> bool {
    matches!(status, 502..=504)
}

/// What the watch has to say after a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The run reached [`ALERT_AFTER`]: `minutes` of gateway errors, the last `status`.
    Down { minutes: u64, status: u16 },
    /// Answered again after a run that raised [`Notice::Down`]; `minutes` it lasted.
    Back { minutes: u64 },
}

/// The run's state between checks.
#[derive(Debug, Default)]
pub struct Watch {
    /// When the current run of gateway errors began.
    down_since: Option<Instant>,
    /// When the last counted check was.
    last: Option<Instant>,
    /// The current run has raised its notice.
    told: bool,
}

impl Watch {
    /// Record a check at `now`; a notice when one is due.
    pub fn observe(&mut self, now: Instant, probe: Probe) -> Option<Notice> {
        let gap = self.last.map(|l| now.saturating_duration_since(l));
        match probe {
            Probe::NoAnswer => None,
            Probe::Answered => {
                self.last = Some(now);
                let was = self.down_since.take();
                let told = std::mem::take(&mut self.told);
                match was {
                    Some(since) if told => Some(Notice::Back {
                        minutes: now.saturating_duration_since(since).as_secs() / 60,
                    }),
                    _ => None,
                }
            }
            Probe::Gateway(status) => {
                self.last = Some(now);
                let slept = gap.is_some_and(|g| g > MAX_GAP);
                let since = match self.down_since {
                    Some(s) if !slept => s,
                    _ => {
                        // A new run (or one the Mac slept through): it counts from here.
                        self.down_since = Some(now);
                        self.told = false;
                        now
                    }
                };
                let long = now.saturating_duration_since(since);
                if long >= ALERT_AFTER && !self.told {
                    self.told = true;
                    return Some(Notice::Down {
                        minutes: long.as_secs() / 60,
                        status,
                    });
                }
                None
            }
        }
    }

    /// The wait before the next check.
    pub fn next_wait(&self) -> Duration {
        if self.down_since.is_some() {
            RECHECK_EVERY
        } else {
            CHECK_EVERY
        }
    }

    /// A run is going on (the last counted check was a gateway error).
    pub fn down(&self) -> bool {
        self.down_since.is_some()
    }
}

/// The page every check asks for.
pub fn page_url(base: &str) -> String {
    format!("{}/remote.html", base.trim().trim_end_matches('/'))
}

/// One check: `GET <base>/remote.html`, within `timeout`.
pub async fn probe(http: &reqwest::Client, base: &str, timeout: Duration) -> Probe {
    match http.get(page_url(base)).timeout(timeout).send().await {
        Ok(r) if is_gateway(r.status().as_u16()) => Probe::Gateway(r.status().as_u16()),
        Ok(_) => Probe::Answered,
        Err(_) => Probe::NoAnswer,
    }
}

/// The notice's words: (title, body).
pub fn words(n: &Notice) -> (String, String) {
    match n {
        Notice::Down { minutes, status } => (
            "Away is not answering".into(),
            format!(
                "Away (the Fly server your phone uses when the Mac is closed) has answered {status} \
                 for {minutes} minutes. The phone cannot reach Nightloom through it until Fly \
                 recovers; it came back by itself in ~35 min last time (Dec 2)."
            ),
        ),
        Notice::Back { minutes } => (
            "Away answers again".into(),
            format!("Away answers again, after about {minutes} minutes of not answering."),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU16, Ordering};

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn ten_minutes_of_503_checked_every_two_raises_one_notice() {
        let t0 = Instant::now();
        let mut w = Watch::default();
        assert_eq!(w.observe(t0, Probe::Answered), None);
        assert_eq!(w.next_wait(), CHECK_EVERY);
        let mut notices = Vec::new();
        for i in 0..=8u32 {
            if let Some(n) = w.observe(t0 + MIN * 15 + RECHECK_EVERY * i, Probe::Gateway(503)) {
                notices.push((i, n));
            }
            assert_eq!(w.next_wait(), RECHECK_EVERY);
        }
        assert_eq!(
            notices,
            vec![(
                5,
                Notice::Down {
                    minutes: 10,
                    status: 503
                }
            )]
        );
        // Back: one more, with the run's length.
        let back = w.observe(t0 + MIN * 15 + RECHECK_EVERY * 9, Probe::Answered);
        assert_eq!(back, Some(Notice::Back { minutes: 18 }));
        assert_eq!(w.next_wait(), CHECK_EVERY);
    }

    #[test]
    fn a_short_run_says_nothing_either_way() {
        let t0 = Instant::now();
        let mut w = Watch::default();
        for i in 0..4u32 {
            assert_eq!(w.observe(t0 + RECHECK_EVERY * i, Probe::Gateway(503)), None);
        }
        assert_eq!(w.observe(t0 + RECHECK_EVERY * 4, Probe::Answered), None);
    }

    #[test]
    fn no_answer_neither_starts_nor_ends_a_run() {
        let t0 = Instant::now();
        let mut w = Watch::default();
        for i in 0..20u32 {
            assert_eq!(w.observe(t0 + RECHECK_EVERY * i, Probe::NoAnswer), None);
        }
        assert!(!w.down());
        assert_eq!(w.observe(t0, Probe::Gateway(502)), None);
        assert_eq!(w.observe(t0 + MIN * 4, Probe::NoAnswer), None);
        assert!(w.down());
    }

    #[test]
    fn a_sleep_inside_a_run_restarts_it() {
        let t0 = Instant::now();
        let mut w = Watch::default();
        assert_eq!(w.observe(t0, Probe::Gateway(503)), None);
        // The Mac slept 40 min: the run counts from here, not from t0.
        assert_eq!(w.observe(t0 + MIN * 40, Probe::Gateway(503)), None);
        assert_eq!(w.observe(t0 + MIN * 44, Probe::Gateway(503)), None);
        assert_eq!(w.observe(t0 + MIN * 48, Probe::Gateway(503)), None);
        assert!(matches!(
            w.observe(t0 + MIN * 50, Probe::Gateway(503)),
            Some(Notice::Down { minutes: 10, .. })
        ));
    }

    #[test]
    fn gateway_statuses_are_502_to_504_only() {
        assert!(is_gateway(502) && is_gateway(503) && is_gateway(504));
        assert!(!is_gateway(500) && !is_gateway(401) && !is_gateway(200) && !is_gateway(505));
    }

    /// A stand-in for Away: answers `/remote.html` with the status in `code`.
    async fn stand_in(code: Arc<AtomicU16>) -> String {
        let app = axum::Router::new().fallback(move |uri: axum::http::Uri| {
            let code = code.clone();
            async move {
                assert_eq!(uri.path(), "/remote.html");
                let s = axum::http::StatusCode::from_u16(code.load(Ordering::SeqCst)).unwrap();
                (s, "no known healthy instances")
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn the_probe_reads_a_fake_away_s_answers() {
        let code = Arc::new(AtomicU16::new(503));
        let base = stand_in(code.clone()).await;
        let http = reqwest::Client::new();
        let t = Duration::from_secs(5);
        assert_eq!(probe(&http, &base, t).await, Probe::Gateway(503));
        code.store(200, Ordering::SeqCst);
        assert_eq!(probe(&http, &format!("{base}/"), t).await, Probe::Answered);
        code.store(401, Ordering::SeqCst);
        assert_eq!(probe(&http, &base, t).await, Probe::Answered);
        // Nothing listening: no answer, not "down".
        let dead = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", l.local_addr().unwrap())
        };
        assert_eq!(probe(&http, &dead, t).await, Probe::NoAnswer);
    }

    /// The simulated 10-minute outage end to end: a fake Away answering 503,
    /// checked on the watch's own schedule (time stepped, not waited).
    #[tokio::test]
    async fn a_simulated_ten_minute_503_run_against_a_fake_away_raises_one_notice() {
        let code = Arc::new(AtomicU16::new(200));
        let base = stand_in(code.clone()).await;
        let http = reqwest::Client::new();
        let mut w = Watch::default();
        let mut now = Instant::now();
        let mut notices = Vec::new();
        for step in 0..12 {
            if step == 1 {
                code.store(503, Ordering::SeqCst);
            }
            if step == 10 {
                code.store(200, Ordering::SeqCst);
            }
            let p = probe(&http, &base, Duration::from_secs(5)).await;
            if let Some(n) = w.observe(now, p) {
                notices.push(n);
            }
            now += w.next_wait();
        }
        assert_eq!(notices.len(), 2, "{notices:?}");
        assert!(matches!(
            notices[0],
            Notice::Down {
                minutes: 10,
                status: 503
            }
        ));
        assert!(matches!(notices[1], Notice::Back { .. }));
        let (title, body) = words(&notices[0]);
        assert_eq!(title, "Away is not answering");
        assert!(body.contains("503") && body.contains("10 minutes"));
        // The desktop posts it through `notify`, which writes it as
        // `toast_log::log(body, None, "banner", Some(title))` — the same
        // call, into a scratch folder: it files under errors, readable back.
        let dir = std::env::temp_dir().join(format!("nightloom-1096-{}", uuid::Uuid::new_v4()));
        let e = crate::toast_log::entry(&body, None, "banner", Some(&title));
        crate::toast_log::append_in(&dir, &e).unwrap();
        let back = crate::toast_log::recent_in(&dir, 10);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].kind, crate::toast_log::Kind::Error);
        assert_eq!(back[0].title.as_deref(), Some("Away is not answering"));
    }
}
