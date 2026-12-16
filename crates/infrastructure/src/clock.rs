//! System clock.

use std::time::{SystemTime, UNIX_EPOCH};

use rustymem_application::Clock;
use rustymem_domain::Timestamp;

/// Reads the operating system clock.
pub struct SystemClock;

impl Clock for SystemClock {
    // A clock before 1970 reads as the epoch.
    fn now(&self) -> Timestamp {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
            });
        Timestamp::from_unix_seconds(seconds)
    }
}
