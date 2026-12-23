/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:57.364621
+ Revised: 	2026/12/23 15:19:57.364621
*/

//! What the routes need from Stripe. The Stripe crate implements [`Payments`]; tests run it against a
//! stand-in server.

use std::future::Future;
use std::pin::Pin;

use kartres_server_accounts::AccountId;

use crate::{CustomerId, Language, StripeState};

/// The price of the subscription, in the currency's smallest unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub amount: i64,
    pub currency: String,
    pub interval: String,
}

/// A checkout page about to be made.
#[derive(Clone, Debug)]
pub struct Checkout<'a> {
    pub account: AccountId,
    pub customer: &'a CustomerId,
    pub language: Language,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PaymentError {
    /// Stripe doesn't know the customer (any more).
    #[error("Stripe doesn't know that customer")]
    UnknownCustomer,
    /// Stripe didn't answer, or refused; the text is for the log only.
    #[error("{0}")]
    Unavailable(String),
}

pub type PaymentFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, PaymentError>> + Send + 'a>>;

pub trait Payments: Send + Sync {
    /// The price now on sale; `None` when Stripe says it isn't a price one can subscribe to.
    fn offer(&self) -> PaymentFuture<'_, Option<Offer>>;
    fn create_customer(&self, account: AccountId) -> PaymentFuture<'_, CustomerId>;
    /// Every subscription the customer has or had.
    fn subscriptions<'a>(&'a self, customer: &'a CustomerId)
    -> PaymentFuture<'a, Vec<StripeState>>;
    /// Closes the customer's unpaid checkout pages, so two of them can't both be paid.
    fn close_checkouts<'a>(&'a self, customer: &'a CustomerId) -> PaymentFuture<'a, ()>;
    /// A page to subscribe on; returns its address.
    fn checkout<'a>(&'a self, checkout: Checkout<'a>) -> PaymentFuture<'a, String>;
    /// A page to change the card or cancel on; returns its address.
    fn portal<'a>(&'a self, customer: &'a CustomerId) -> PaymentFuture<'a, String>;
    /// Cancels every subscription of the customer at once and deletes the customer. One that is
    /// already gone is a success, so a half-done call can be repeated.
    fn close<'a>(&'a self, customer: &'a CustomerId) -> PaymentFuture<'a, ()>;
}
