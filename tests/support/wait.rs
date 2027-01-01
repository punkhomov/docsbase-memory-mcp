//! Bounds for functional test hangs. Keep product timeouts and performance gates separate.

use std::time::{Duration, Instant};

pub fn watchdog(local: Duration) -> Duration {
    let ci = ["CI", "GITHUB_ACTIONS"].iter().any(|key| {
        std::env::var(key).is_ok_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
    });
    if ci {
        local.max(Duration::from_mins(5))
    } else {
        local
    }
}

#[allow(dead_code)] // Integration binaries compile this module independently.
pub fn watchdog_secs(local: u64) -> Duration {
    watchdog(Duration::from_secs(local))
}

#[allow(dead_code)] // Some integration binaries only need the watchdog.
#[track_caller]
pub fn until(local: Duration, ready: impl FnMut() -> bool) -> bool {
    poll_until(watchdog(local), ready)
}

/// Use a specific bound only when testing timeout behavior itself.
#[track_caller]
pub fn poll_until(limit: Duration, mut ready: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if ready() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    eprintln!(
        "Still waiting after {:?} at {}",
        start.elapsed(),
        std::panic::Location::caller()
    );
    false
}
