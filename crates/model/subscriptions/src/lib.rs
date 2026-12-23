/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:57.239526
+ Revised: 	2026/12/23 15:19:57.239526
*/

//! Who is subscribed and until when. A subscription is paid through Stripe or granted by the server's
//! owner; whether it holds now depends on the time, so it is worked out on reading, never stored.
//! The webhook's signature check and the traits for payments and storage live here too; the HTTP
//! calls to Stripe don't (`platform/stripe`).

mod language;
mod payments;
mod store;
mod stripe;
mod webhook;

use chrono::{DateTime, TimeDelta, Utc};

pub use language::Language;
pub use payments::{Checkout, Offer, PaymentError, PaymentFuture, Payments};
pub use store::{Held, SubscriptionStore};
pub use stripe::{CustomerId, StripeState, StripeSubscription, current};
pub use webhook::{BadEvent, BadSignature, WebhookSecret, customer_of};

/// How long past its end a renewing subscription still counts. The news of a renewal arrives a little
/// after the period ends, and Stripe repeats news the server missed for up to three days.
pub const RENEWAL_GRACE: TimeDelta = TimeDelta::days(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Stripe,
    Granted,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Stripe => "stripe",
            Self::Granted => "granted",
        }
    }
}

/// A subscription as the account shows it. Without one, every part is empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Subscription {
    pub active: bool,
    pub until: Option<DateTime<Utc>>,
    /// Whether it goes on after `until` by itself.
    pub renews: bool,
    pub source: Option<Source>,
}

impl Held {
    /// What the account has at `now`. A paid subscription is named before a grant.
    pub fn subscription(&self, now: DateTime<Utc>) -> Subscription {
        if let Some(paid) = self.stripe.as_ref().filter(|paid| paid.holds(now)) {
            return Subscription {
                active: true,
                until: Some(paid.until),
                renews: paid.renews,
                source: Some(Source::Stripe),
            };
        }
        match self.granted_until.filter(|until| *until > now) {
            Some(until) => Subscription {
                active: true,
                until: Some(until),
                renews: false,
                source: Some(Source::Granted),
            },
            None => Subscription::default(),
        }
    }
}

impl StripeSubscription {
    fn holds(&self, now: DateTime<Utc>) -> bool {
        let end = if self.renews {
            self.until + RENEWAL_GRACE
        } else {
            self.until
        };
        now < end
    }
}

#[cfg(test)]
mod tests;
