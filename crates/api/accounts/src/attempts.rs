/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/24 12:58:07.635421
+ Revised: 	2026/12/24 13:29:41.947319
*/

//! Attempts against the rate limits: sign-ins, recoveries and password checks (5 failures per username
//! and 20 per address in 15 minutes) and registrations (5 accounts a day and 20 refusals in 15
//! minutes per address). An attempt counts from its start, before any slow work, so neither a burst
//! nor a caller that hangs up gets past a limit; its outcome then takes it back or not. Only a name
//! that could be an account's (`Some`) is counted by name; anything else a caller sends as one counts
//! for its address alone, so nothing unchecked is kept in memory.

use std::hash::Hash;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use kartres_server_accounts::{Limiter, Refused, Username};
use kartres_server_api_shared::{ApiError, AppState, ClientAddress, LOG, Limits, lock};
use time::OffsetDateTime;

/// Which of the limits to use.
type Which<K> = fn(&Limits) -> &Mutex<Limiter<K>>;

/// One attempt counted in one limit. Dropped before it is taken back, as when the caller hangs up,
/// it stays counted.
struct Counted<K: Clone + Eq + Hash> {
    limits: Arc<Limits>,
    which: Which<K>,
    key: K,
    at: OffsetDateTime,
    taken_back: bool,
}

impl<K: Clone + Eq + Hash> Counted<K> {
    fn start(state: &AppState, which: Which<K>, key: K) -> Result<Self, Refused> {
        let at = state.clock.now();
        lock(which(&state.limits)).start(&key, at)?;
        Ok(Self {
            limits: state.limits.clone(),
            which,
            key,
            at,
            taken_back: false,
        })
    }

    fn take_back(mut self) {
        self.taken_back = true;
    }
}

impl<K: Clone + Eq + Hash> Drop for Counted<K> {
    fn drop(&mut self) {
        let mut limiter = lock((self.which)(&self.limits));
        if self.taken_back {
            limiter.take_back(&self.key, self.at);
        } else {
            limiter.keep(&self.key, self.at);
        }
    }
}

/// A password or a recovery code about to be checked.
pub struct Attempt {
    address: Counted<IpAddr>,
    name: Option<Counted<Username>>,
}

impl Attempt {
    /// Refuses when the name or the address has used up its failures.
    pub fn start(
        state: &AppState,
        name: Option<&Username>,
        address: ClientAddress,
    ) -> Result<Self, ApiError> {
        let address = Counted::start(state, |limits| &limits.failures_by_address, address.0)?;
        let by_name = |name| Counted::start(state, |limits| &limits.failures_by_name, name);
        match name.cloned().map(by_name).transpose() {
            Ok(name) => Ok(Self { address, name }),
            Err(refused) => {
                address.take_back();
                Err(refused.into())
            }
        }
    }

    /// Only wrong credentials stay counted, not a success, a busy server or a fault here. The log
    /// names neither the username nor the address.
    pub fn end<T>(self, answer: Result<T, ApiError>, what: &str) -> Result<T, ApiError> {
        match &answer {
            Err(error) if error.status == StatusCode::UNAUTHORIZED => {
                tracing::warn!(target: LOG, what, "credentials refused");
            }
            _ => {
                self.address.take_back();
                if let Some(name) = self.name {
                    name.take_back();
                }
            }
        }
        answer
    }
}

/// Getting in forgets the name's failures.
pub fn forget(state: &AppState, name: Option<&Username>) {
    if let Some(name) = name {
        lock(&state.limits.failures_by_name).clear(name);
    }
}

/// A registration about to be tried: until it ends it counts as a new account and as a refused one.
pub struct Registration {
    account: Counted<IpAddr>,
    refusal: Counted<IpAddr>,
}

impl Registration {
    pub fn start(state: &AppState, address: ClientAddress) -> Result<Self, ApiError> {
        let account = Counted::start(state, |limits| &limits.signups_by_address, address.0)?;
        match Counted::start(
            state,
            |limits| &limits.refused_signups_by_address,
            address.0,
        ) {
            Ok(refusal) => Ok(Self { account, refusal }),
            Err(refused) => {
                account.take_back();
                Err(refused.into())
            }
        }
    }

    /// Keeps the count that fits. A refusal counts when what was sent is why: a name or password
    /// against the rules, or a taken name. A closed registration, a busy server or a fault here
    /// counts against nobody.
    pub fn end<T>(self, answer: Result<T, ApiError>) -> Result<T, ApiError> {
        match answer.as_ref().map_err(|error| error.status) {
            Ok(_) => self.refusal.take_back(),
            Err(StatusCode::UNPROCESSABLE_ENTITY | StatusCode::CONFLICT) => {
                self.account.take_back();
            }
            Err(_) => {
                self.account.take_back();
                self.refusal.take_back();
            }
        }
        answer
    }
}
