/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:51.189989
+ Revised: 	2026/12/24 14:00:49.637098
*/

//! What every route reads: the stores, the services and the rate limits.

use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};

use kartres_server_accounts::{AccountId, AccountStore, Clock, Crypto, Limiter, Username, Window};
use kartres_server_preferences::PreferenceStore;
use kartres_server_records::RecordStore;
use kartres_server_subscriptions::SubscriptionStore;
use time::Duration;

use crate::{Billing, Rooms};

/// The limiter maps hold at most this many keys each.
const CAPACITY: usize = 10_000;

#[derive(Clone)]
pub struct AppState {
    pub accounts: Arc<dyn AccountStore>,
    pub preferences: Arc<dyn PreferenceStore>,
    pub records: Arc<dyn RecordStore>,
    pub subscriptions: Arc<dyn SubscriptionStore>,
    /// Payments; `None` when this server has no Stripe settings.
    pub billing: Option<Arc<Billing>>,
    pub crypto: Arc<dyn Crypto>,
    pub clock: Arc<dyn Clock>,
    pub limits: Arc<Limits>,
    pub rooms: Arc<Rooms>,
    /// Past this many accounts, registration is closed.
    pub max_accounts: i64,
}

/// The rate limits, kept in memory.
pub struct Limits {
    /// Failed sign-ins and recoveries per username: 5 in 15 minutes. In every one of these an attempt
    /// counts from its start, before its outcome is known.
    pub failures_by_name: Mutex<Limiter<Username>>,
    /// The same per client address: 20 in 15 minutes.
    pub failures_by_address: Mutex<Limiter<IpAddr>>,
    /// New accounts per address: 5 a day.
    pub signups_by_address: Mutex<Limiter<IpAddr>>,
    /// Refused registrations per address: 20 in 15 minutes.
    pub refused_signups_by_address: Mutex<Limiter<IpAddr>>,
    /// Checkout and portal pages opened per account: 20 an hour.
    pub payment_pages_by_account: Mutex<Limiter<AccountId>>,
}

impl Default for Limits {
    fn default() -> Self {
        let fifteen_minutes = Duration::minutes(15);
        Self {
            failures_by_name: limiter(5, fifteen_minutes),
            failures_by_address: limiter(20, fifteen_minutes),
            signups_by_address: limiter(5, Duration::days(1)),
            refused_signups_by_address: limiter(20, fifteen_minutes),
            payment_pages_by_account: limiter(20, Duration::hours(1)),
        }
    }
}

fn limiter<K: Clone + Eq + std::hash::Hash>(limit: usize, span: Duration) -> Mutex<Limiter<K>> {
    Mutex::new(Limiter::new(Window { limit, span }, CAPACITY))
}

/// Locks a limiter. A panic while one was held leaves counts that are still counts, so a poisoned
/// lock is taken over rather than failing every later request.
pub fn lock<K>(limiter: &Mutex<Limiter<K>>) -> MutexGuard<'_, Limiter<K>> {
    limiter
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
