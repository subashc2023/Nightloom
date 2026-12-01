//! Whether the Mac is in a dark wake (nightshift item 1050): macOS's
//! background wake-ups — every ~15 minutes through the night, for mail,
//! backups and network upkeep — in which the screen stays off and the
//! system goes back to sleep after a few seconds unless something holds it.
//!
//! Measured on his Mac (1050 test plan, rows 2 and 21): the morning scan
//! started inside dark wakes on Nov 27 (8:36 AM), Nov 29 (8:58 AM) and
//! Nov 30 (8:15 AM), froze when the Mac slept again, and ended only after
//! the next full wake — with no reply (Nov 27), with "Can't reach the API
//! server" (Nov 29), or 67 minutes late (Nov 30). So a Mac host starts no
//! run in a dark wake: its claim waits ([`crate::sync::lease::Claim::Wait`])
//! until a full wake, and a job of a project the away server keeps runs
//! there instead once the Mac has been quiet long enough.
//!
//! **How it is read:** `pmset -g systemstate` prints the system's current
//! capabilities (IOKit's `IOPMSystemPowerStateCapabilities`). A full wake
//! lists `CPU Graphics Audio Network`; a dark wake lists no `Graphics`
//! (`external`: Apple's IOPMLib.h names DarkWake as CPU without Graphics).
//! Anything unreadable counts as awake, so this can only delay a run,
//! never lose one. One process start (~10 ms, item 1050) per due run per
//! tick; nothing when no run is due.

/// The `pmset` line that names the capabilities.
const CAPS: &str = "Current System Capabilities are:";

/// Whether `pmset -g systemstate`'s output says dark wake: the
/// capabilities line is there and does not name `Graphics`. Pure.
pub fn is_dark(systemstate: &str) -> bool {
    systemstate
        .lines()
        .find_map(|l| l.trim().strip_prefix(CAPS))
        .is_some_and(|caps| {
            caps.contains("CPU") && !caps.split_whitespace().any(|c| c == "Graphics")
        })
}

/// Whether this Mac is in a dark wake now. Always `false` off macOS, and
/// when `pmset` cannot be read.
pub fn mac_in_dark_wake() -> bool {
    #[cfg(target_os = "macos")]
    {
        match std::process::Command::new("/usr/bin/pmset")
            .args(["-g", "systemstate"])
            .output()
        {
            Ok(out) if out.status.success() => is_dark(&String::from_utf8_lossy(&out.stdout)),
            _ => false,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_wake_is_not_dark_and_a_wake_without_graphics_is() {
        // His Mac at 11:22 PM on 2026-11-30, awake with the lid open.
        let full = "Current System Capabilities are: CPU Graphics Audio Network \nCurrent Power State: 4\n";
        assert!(!is_dark(full));
        assert!(is_dark(
            "Current System Capabilities are: CPU Network \nCurrent Power State: 4\n"
        ));
        assert!(is_dark(
            "Current System Capabilities are: CPU Audio Network\n"
        ));
    }

    #[test]
    fn anything_unreadable_counts_as_awake() {
        assert!(!is_dark(""));
        assert!(!is_dark("pmset: unknown option\n"));
        assert!(!is_dark("Current System Capabilities are: \n"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reading_it_is_quick() {
        let t = std::time::Instant::now();
        let _ = mac_in_dark_wake();
        assert!(
            t.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            t.elapsed()
        );
    }
}
