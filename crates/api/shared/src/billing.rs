/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:50.361139
+ Revised: 	2026/12/24 14:00:49.457119
*/

//! Payments as the routes use them. Everything that reads an account's subscription from Stripe and
//! then writes it here takes that account's turn first: two such calls at once could otherwise store
//! an older answer over a newer one, or make a customer for an account being deleted.

use kartres_server_accounts::{AccountId, StoreError};
use kartres_server_subscriptions::{
    CustomerId, Offer, PaymentError, Payments, WebhookSecret, current,
};
use std::sync::Arc;
use time::{Duration, OffsetDateTime};
use tokio::sync::{Mutex, MutexGuard, Semaphore, SemaphorePermit};

use crate::{ApiError, AppState, LOG};

/// Accounts share this many turns; two that share one only wait for each other.
const TURNS: usize = 16;
/// The price is asked again this long after an answer…
const OFFER_LASTS: Duration = Duration::hours(1);
/// …or after a failure, so visitors don't queue behind a Stripe that is down.
const OFFER_RETRY: Duration = Duration::minutes(1);
/// This many large webhook bodies are held in memory at once.
pub const LARGE_EVENTS: usize = 4;

/// Stripe, for a server that takes subscriptions.
pub struct Billing {
    pub payments: Arc<dyn Payments>,
    pub webhook: WebhookSecret,
    turns: [Mutex<()>; TURNS],
    offer: Mutex<Option<SeenOffer>>,
    large_events: Semaphore,
}

/// The last answer about the price: `None` inside when Stripe never gave one.
struct SeenOffer {
    answer: Option<Option<Offer>>,
    ask_again: OffsetDateTime,
}

impl Billing {
    pub fn new(payments: Arc<dyn Payments>, webhook: WebhookSecret) -> Self {
        Self {
            payments,
            webhook,
            turns: std::array::from_fn(|_| Mutex::new(())),
            offer: Mutex::new(None),
            large_events: Semaphore::new(LARGE_EVENTS),
        }
    }

    /// The account's turn, held until the guard drops.
    pub async fn turn(&self, account: AccountId) -> MutexGuard<'_, ()> {
        let place = account.0.unsigned_abs() % TURNS as u64;
        self.turns[place as usize].lock().await
    }

    /// Room to read one large webhook body, until the permit drops. Refused rather than waited for:
    /// anyone can send one, and Stripe sends its event again.
    pub fn room_for_large_event(&self) -> Result<SemaphorePermit<'_>, ApiError> {
        self.large_events
            .try_acquire()
            .map_err(|_| ApiError::busy())
    }

    /// The price on sale, at most an hour old, or older while Stripe doesn't answer.
    pub async fn offer(&self, now: OffsetDateTime) -> Result<Option<Offer>, ApiError> {
        let mut seen = self.offer.lock().await;
        if let Some(seen) = seen.as_ref().filter(|seen| now < seen.ask_again) {
            return seen.answer.clone().ok_or_else(ApiError::no_payments);
        }
        let fresh = match self.payments.offer().await {
            Ok(offer) => {
                if offer.is_none() {
                    tracing::error!(target: LOG, "the Stripe price isn't one to subscribe to");
                }
                SeenOffer {
                    answer: Some(offer),
                    ask_again: now + OFFER_LASTS,
                }
            }
            Err(error) => {
                tracing::error!(target: LOG, %error, "the price wasn't read");
                SeenOffer {
                    answer: seen.take().and_then(|old| old.answer),
                    ask_again: now + OFFER_RETRY,
                }
            }
        };
        let answer = fresh.answer.clone();
        *seen = Some(fresh);
        answer.ok_or_else(ApiError::no_payments)
    }
}

/// Asks Stripe what the customer has now and keeps it. The caller holds the account's turn.
pub async fn refresh(
    state: &AppState,
    billing: &Billing,
    account: AccountId,
    customer: &CustomerId,
) -> Result<(), ApiError> {
    let live = match billing.payments.subscriptions(customer).await {
        Ok(states) => current(states),
        Err(PaymentError::UnknownCustomer) => None,
        Err(error) => return Err(error.into()),
    };
    let active = live.is_some();
    state.subscriptions.set_stripe(account, live).await?;
    tracing::info!(target: LOG, account = account.0, active, "subscription read from Stripe");
    Ok(())
}

/// Deletes an account, ending what it pays for first, while `verified` is still its password's hash:
/// one replaced since it was checked answers as a wrong one, before Stripe is told anything. When
/// Stripe can't be asked, nothing is deleted.
pub async fn delete_account(
    state: &AppState,
    account: AccountId,
    verified: &str,
) -> Result<(), ApiError> {
    let _turn = match &state.billing {
        Some(billing) => Some(billing.turn(account).await),
        None => None,
    };
    match state.accounts.password_hash(account).await {
        Ok(hash) if hash == verified => {}
        Ok(_) | Err(StoreError::NotFound) => return Err(ApiError::wrong_credentials()),
        Err(error) => return Err(error.into()),
    }
    if let Some(customer) = state.subscriptions.held(account).await?.customer {
        let Some(billing) = &state.billing else {
            tracing::error!(target: LOG, account = account.0, "a Stripe customer can't be deleted without the Stripe settings");
            return Err(ApiError::no_payments());
        };
        billing.payments.close(&customer).await?;
        tracing::info!(target: LOG, account = account.0, "Stripe customer closed");
    }
    if state.accounts.delete_account(account, verified).await? {
        Ok(())
    } else {
        Err(ApiError::wrong_credentials())
    }
}
