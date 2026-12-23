/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:57.622908
+ Revised: 	2026/12/23 15:19:57.622908
*/

//! Where the accounts' subscriptions are kept. The database crate implements [`SubscriptionStore`].

use chrono::{DateTime, Utc};
use kartres_server_accounts::{AccountId, StoreFuture};

use crate::{CustomerId, StripeSubscription};

/// All that is kept about an account's subscription.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// Its customer at Stripe, from the first checkout on.
    pub customer: Option<CustomerId>,
    /// The subscription that was live when Stripe was last asked.
    pub stripe: Option<StripeSubscription>,
    /// The end of the owner's grant, past ones included.
    pub granted_until: Option<DateTime<Utc>>,
}

pub trait SubscriptionStore: Send + Sync {
    /// `NotFound` when there is no such account.
    fn held(&self, account: AccountId) -> StoreFuture<'_, Held>;
    fn account_of<'a>(&'a self, customer: &'a CustomerId) -> StoreFuture<'a, Option<AccountId>>;
    /// Remembers the account's customer in place of an earlier one, whose subscription is forgotten.
    fn set_customer<'a>(
        &'a self,
        account: AccountId,
        customer: &'a CustomerId,
    ) -> StoreFuture<'a, ()>;
    fn forget_customer(&self, account: AccountId) -> StoreFuture<'_, ()>;
    /// Keeps what Stripe said; `None` when nothing is live. Does nothing for an account without a
    /// customer, such as one deleted meanwhile.
    fn set_stripe(
        &self,
        account: AccountId,
        subscription: Option<StripeSubscription>,
    ) -> StoreFuture<'_, ()>;
    /// Grants a subscription until `until`, in place of an earlier grant.
    fn grant(&self, account: AccountId, until: DateTime<Utc>) -> StoreFuture<'_, ()>;
    /// Ends a grant; `false` when there was none.
    fn revoke(&self, account: AccountId) -> StoreFuture<'_, bool>;
}
