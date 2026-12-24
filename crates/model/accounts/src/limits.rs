/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:55.028438
+ Revised: 	2026/12/24 14:00:50.615193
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

/// Why an attempt may not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The limit is used up.
    Wait(RetryAfter),
    /// It may be, by attempts whose outcome isn't known yet: try again in a moment.
    Undecided,
}

/// Something counted. An attempt is `open` from its start until its outcome is known.
#[derive(Clone, Copy, Debug)]
struct Event {
    at: OffsetDateTime,
    open: bool,
}

/// The events of each key inside the window. A key leaves once its last event has aged out. Holds at
/// most `capacity` keys; past that the one with the oldest last event is dropped, so a flood of
/// addresses can't grow it without end.
pub struct Limiter<K> {
    window: Window,
    capacity: usize,
    events: HashMap<K, VecDeque<Event>>,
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
        while times.front().is_some_and(|first| now - first.at >= span) {
            times.pop_front();
        }
        match times.front() {
            Some(first) if times.len() >= self.window.limit => {
                let wait = (first.at + span - now).whole_seconds().max(1);
                Err(RetryAfter(wait.unsigned_abs()))
            }
            _ => Ok(()),
        }
    }

    /// Counts one event for `key`.
    pub fn record(&mut self, key: &K, now: OffsetDateTime) {
        self.add(
            key,
            Event {
                at: now,
                open: false,
            },
        );
    }

    /// Checks and counts an attempt in one step, so that of many at once no more than the limit
    /// start. It ends in [`Limiter::keep`] or [`Limiter::take_back`], with the same `now`.
    pub fn start(&mut self, key: &K, now: OffsetDateTime) -> Result<(), Refused> {
        if let Err(retry) = self.check(key, now) {
            let undecided = self
                .events
                .get(key)
                .into_iter()
                .flatten()
                .any(|event| event.open);
            return Err(if undecided {
                Refused::Undecided
            } else {
                Refused::Wait(retry)
            });
        }
        self.add(
            key,
            Event {
                at: now,
                open: true,
            },
        );
        Ok(())
    }

    /// The attempt started at `at` counts for good.
    pub fn keep(&mut self, key: &K, at: OffsetDateTime) {
        let events = self.events.get_mut(key).into_iter().flatten();
        if let Some(event) = events
            .into_iter()
            .find(|event| event.open && event.at == at)
        {
            event.open = false;
        }
    }

    /// The attempt started at `at` never counted.
    pub fn take_back(&mut self, key: &K, at: OffsetDateTime) {
        let Some(events) = self.events.get_mut(key) else {
            return;
        };
        if let Some(place) = events.iter().position(|event| event.open && event.at == at) {
            events.remove(place);
        }
        self.forget_if_empty(key);
    }

    fn add(&mut self, key: &K, event: Event) {
        let now = event.at;
        self.drop_expired(now);
        if self.events.contains_key(key) {
            self.order.retain(|held| held != key);
        } else {
            self.make_room();
        }
        self.order.push_back(key.clone());
        let times = self.events.entry(key.clone()).or_default();
        times.push_back(event);
        if times.len() > self.window.limit {
            times.pop_front();
        }
    }

    /// Forgets what `key` did, as after a successful sign-in; attempts still open stay counted.
    pub fn clear(&mut self, key: &K) {
        if let Some(events) = self.events.get_mut(key) {
            events.retain(|event| event.open);
            self.forget_if_empty(key);
        }
    }

    fn forget_if_empty(&mut self, key: &K) {
        if self.events.get(key).is_some_and(VecDeque::is_empty) {
            self.events.remove(key);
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
            if last.is_some_and(|last| now - last.at < self.window.span) {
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
    fn unit_an_attempt_counts_from_its_start_until_it_is_taken_back() {
        let mut limiter = fifteen_minutes(2);
        assert_eq!(limiter.start(&"someone", at(0)), Ok(()));
        assert_eq!(limiter.start(&"someone", at(0)), Ok(()));
        let third = limiter.start(&"someone", at(1));
        assert_eq!(third, Err(Refused::Undecided));
        limiter.take_back(&"someone", at(0));
        limiter.keep(&"someone", at(0));
        assert_eq!(limiter.start(&"someone", at(2)), Ok(()));
        limiter.keep(&"someone", at(2));
        let used_up = limiter.start(&"someone", at(3));
        assert_eq!(used_up, Err(Refused::Wait(RetryAfter(897))));
    }

    #[test]
    fn unit_a_success_forgets_failures_but_not_attempts_still_open() {
        let mut limiter = fifteen_minutes(2);
        limiter.record(&"someone", at(0));
        limiter.start(&"someone", at(1)).unwrap();
        limiter.clear(&"someone");
        limiter.keep(&"someone", at(1));
        limiter.record(&"someone", at(2));
        assert!(limiter.check(&"someone", at(3)).is_err());
    }

    #[test]
    fn unit_an_attempt_taken_back_leaves_no_key() {
        let mut limiter = fifteen_minutes(2);
        limiter.start(&"someone", at(0)).unwrap();
        limiter.take_back(&"someone", at(0));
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
