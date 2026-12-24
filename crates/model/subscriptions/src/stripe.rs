/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:57.763641
+ Revised: 	2026/12/24 03:25:06.738583
*/

//! What Stripe says about a customer's subscriptions, and which of them counts.

use time::OffsetDateTime;

/// A customer at Stripe (`cus_…`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerId(pub String);

/// A subscription as Stripe describes it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StripeState {
    pub id: String,
    pub status: String,
    pub period_end: OffsetDateTime,
    pub cancel_at: Option<OffsetDateTime>,
    pub cancel_at_period_end: bool,
}

/// A live subscription, as it is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StripeSubscription {
    pub id: String,
    /// The end of the paid period, or an earlier end already set.
    pub until: OffsetDateTime,
    pub renews: bool,
}

/// The statuses that count. `past_due` does: Stripe is trying the card again, and ends the
/// subscription itself (`canceled` or `unpaid`) when it gives up.
const LIVE: [&str; 3] = ["active", "trialing", "past_due"];

/// The statuses a subscription never leaves again.
const ENDED: [&str; 2] = ["canceled", "incomplete_expired"];

impl StripeState {
    /// Whether nothing is left to cancel.
    pub fn has_ended(&self) -> bool {
        ENDED.contains(&self.status.as_str())
    }
}

/// The subscription that counts: the live one that lasts longest. An ended one never hides a live
/// one, whichever Stripe wrote about last.
pub fn current(states: Vec<StripeState>) -> Option<StripeSubscription> {
    states
        .into_iter()
        .filter(|state| LIVE.contains(&state.status.as_str()))
        .map(StripeSubscription::from)
        .max_by_key(|live| (live.until, live.renews))
}

impl From<StripeState> for StripeSubscription {
    fn from(state: StripeState) -> Self {
        let end = state.cancel_at.map(|at| at.min(state.period_end));
        Self {
            id: state.id,
            until: end.unwrap_or(state.period_end),
            renews: !state.cancel_at_period_end && state.cancel_at.is_none(),
        }
    }
}
