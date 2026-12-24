/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:55.028438
+ Revised: 	2026/12/24 12:40:17.907351
*/

//! Rate limits: at most `limit` events per key inside a sliding window, in a map of bounded size.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

use time::{Duration, OffsetDateTime};

/// How many events a key may have inside how long.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub limit: usize,
    pub span: Duration,
}

/// Refused: try again after this many seconds (the `Retry-After` header).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryAfter(pub u64);

/// The events of each key inside the window. A key leaves once its last event has aged out. Holds at
/// most `capacity` keys; past that the one with the oldest last event is dropped, so a flood of
/// addresses can't grow it without end.
pub struct Limiter<K> {
    window: Window,
    capacity: usize,
    events: HashMap<K, VecDeque<OffsetDateTime>>,
    /// The keys by their last event, oldest first.
    order: VecDeque<K>,
}

impl<K: Clone + Eq + Hash> Limiter<K> {
    pub fn new(window: Window, capacity: usize) -> Self {
        Self {
            window,
            capacity,
            events: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// Whether `key` may have another event now.
    pub fn check(&mut self, key: &K, now: OffsetDateTime) -> Result<(), RetryAfter> {
        self.drop_expired(now);
        let span = self.window.span;
        let Some(times) = self.events.get_mut(key) else {
            return Ok(());
        };
        while times.front().is_some_and(|first| now - *first >= span) {
            times.pop_front();
        }
        match times.front() {
            Some(first) if times.len() >= self.window.limit => {
                let wait = (*first + span - now).whole_seconds().max(1);
                Err(RetryAfter(wait.unsigned_abs()))
            }
            _ => Ok(()),
        }
    }

    /// Counts one event for `key`.
    pub fn record(&mut self, key: &K, now: OffsetDateTime) {
        self.drop_expired(now);
        if self.events.contains_key(key) {
            self.order.retain(|held| held != key);
        } else {
            self.make_room();
        }
        self.order.push_back(key.clone());
        let times = self.events.entry(key.clone()).or_default();
        times.push_back(now);
        if times.len() > self.window.limit {
            times.pop_front();
        }
    }

    /// Forgets `key`, as after a successful sign-in.
    pub fn clear(&mut self, key: &K) {
        if self.events.remove(key).is_some() {
            self.order.retain(|held| held != key);
        }
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    fn drop_expired(&mut self, now: OffsetDateTime) {
        while let Some(key) = self.order.front() {
            let last = self.events.get(key).and_then(VecDeque::back);
            if last.is_some_and(|last| now - *last < self.window.span) {
                return;
            }
            self.events.remove(key);
            self.order.pop_front();
        }
    }

    fn make_room(&mut self) {
        while self.events.len() >= self.capacity {
            let Some(oldest) = self.order.pop_front() else {
                return;
            };
            self.events.remove(&oldest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000 + seconds).unwrap()
    }

    fn fifteen_minutes(limit: usize) -> Limiter<&'static str> {
        let span = Duration::minutes(15);
        Limiter::new(Window { limit, span }, 10_000)
    }

    #[test]
    fn unit_the_sixth_failure_in_fifteen_minutes_waits_for_the_first_to_age_out() {
        let mut limiter = fifteen_minutes(5);
        for second in 0..5 {
            assert!(limiter.check(&"someone", at(second)).is_ok());
            limiter.record(&"someone", at(second));
        }
        assert_eq!(limiter.check(&"someone", at(60)), Err(RetryAfter(840)));
        assert!(limiter.check(&"someone", at(900)).is_ok());
        assert!(limiter.check(&"other", at(60)).is_ok());
    }

    #[test]
    fn unit_twenty_per_address_is_the_edge() {
        let mut limiter = fifteen_minutes(20);
        for second in 0..19 {
            limiter.record(&"10.0.0.1", at(second));
        }
        assert!(limiter.check(&"10.0.0.1", at(30)).is_ok());
        limiter.record(&"10.0.0.1", at(30));
        assert!(limiter.check(&"10.0.0.1", at(31)).is_err());
    }

    #[test]
    fn unit_a_day_window_counts_new_accounts() {
        let span = Duration::days(1);
        let mut limiter = Limiter::new(Window { limit: 5, span }, 10_000);
        for hour in 0..5 {
            limiter.record(&"10.0.0.1", at(hour * 3600));
        }
        assert!(limiter.check(&"10.0.0.1", at(23 * 3600)).is_err());
        assert!(limiter.check(&"10.0.0.1", at(24 * 3600 + 1)).is_ok());
    }

    #[test]
    fn unit_the_map_drops_its_oldest_key_when_full() {
        let span = Duration::minutes(15);
        let mut limiter = Limiter::new(Window { limit: 1, span }, 2);
        limiter.record(&"a", at(0));
        limiter.record(&"b", at(1));
        limiter.record(&"c", at(2));
        assert_eq!(limiter.len(), 2);
        assert!(limiter.check(&"a", at(3)).is_ok());
        assert!(limiter.check(&"c", at(3)).is_err());
    }

    #[test]
    fn unit_a_key_leaves_once_its_last_event_ages_out() {
        let mut limiter = fifteen_minutes(5);
        limiter.record(&"a", at(0));
        limiter.record(&"b", at(1));
        limiter.record(&"a", at(600));
        assert!(limiter.check(&"other", at(901)).is_ok());
        assert_eq!(limiter.len(), 1, "b's only event has aged out");
        limiter.record(&"c", at(1500));
        assert_eq!(limiter.len(), 1, "a's last event has aged out too");
        assert!(limiter.check(&"c", at(2400)).is_ok());
        assert!(limiter.is_empty());
    }

    #[test]
    fn unit_clear_forgets_a_key() {
        let mut limiter = fifteen_minutes(1);
        limiter.record(&"someone", at(0));
        limiter.clear(&"someone");
        assert!(limiter.is_empty());
        assert!(limiter.check(&"someone", at(1)).is_ok());
    }
}
