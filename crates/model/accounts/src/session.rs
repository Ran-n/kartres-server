/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:55.384294
+ Revised: 	2026/12/23 15:19:55.384294
*/

//! When a session ends, and when its last-used time is written again.

use chrono::{DateTime, TimeDelta, Utc};

/// A session ends this long after its last use.
pub const SESSION_LIFETIME: TimeDelta = TimeDelta::days(180);

/// The last-used time is written at most this often: the server's disk is an SD card.
pub const TOUCH_INTERVAL: TimeDelta = TimeDelta::days(1);

pub fn is_expired(last_used: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now - last_used > SESSION_LIFETIME
}

pub fn needs_touch(last_used: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now - last_used >= TOUCH_INTERVAL
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used() -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp(1_800_000_000, 0).unwrap()
    }

    #[test]
    fn unit_a_session_ends_180_days_after_its_last_use() {
        let second = TimeDelta::seconds(1);
        assert!(!is_expired(used(), used() + SESSION_LIFETIME - second));
        assert!(!is_expired(used(), used() + SESSION_LIFETIME));
        assert!(is_expired(used(), used() + SESSION_LIFETIME + second));
    }

    #[test]
    fn unit_the_last_use_is_written_once_a_day() {
        assert!(!needs_touch(used(), used() + TimeDelta::hours(23)));
        assert!(needs_touch(used(), used() + TOUCH_INTERVAL));
    }
}
