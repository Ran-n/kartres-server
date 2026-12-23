/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:51.447696
+ Revised: 	2026/12/23 15:19:51.447696
*/

//! `POST /v1/subscription/checkout` and `/portal`: addresses of Stripe's own pages.

use axum::extract::State;
use axum::http::StatusCode;
use kartres_server_accounts::AccountId;
use kartres_server_api_shared::{
    ApiError, AppState, Authenticated, Billing, Json, LOG, lock, refresh,
};
use kartres_server_subscriptions::{Checkout, CustomerId, Language, PaymentError};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::billing;

#[derive(Deserialize)]
pub struct CheckoutBody {
    #[serde(default)]
    lang: String,
}

/// A page to subscribe on. Stripe is asked first what the account has, so nobody pays twice because
/// news from Stripe is late.
pub async fn checkout(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
    Json(body): Json<CheckoutBody>,
) -> Result<axum::Json<Value>, ApiError> {
    let billing = billing(&state)?;
    let account = session.account;
    count_page(&state, account)?;
    let _turn = billing.turn(account).await;
    let customer = state.subscriptions.held(account).await?.customer;
    if let Some(customer) = &customer {
        close_checkouts(&billing, customer).await?;
        refresh(&state, &billing, account, customer).await?;
    }
    let held = state.subscriptions.held(account).await?;
    if held.subscription(state.clock.now()).active {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "already_subscribed",
            "This account is already subscribed.",
        ));
    }
    let buyer = Buyer {
        state: &state,
        billing: &billing,
        account,
        language: Language::of(&body.lang),
    };
    let url = buyer.page(customer).await?;
    tracing::info!(target: LOG, account = account.0, "checkout opened");
    Ok(axum::Json(json!({"url": url})))
}

/// Pages opened earlier stop working, so two can't both be paid.
async fn close_checkouts(billing: &Billing, customer: &CustomerId) -> Result<(), ApiError> {
    match billing.payments.close_checkouts(customer).await {
        Ok(()) | Err(PaymentError::UnknownCustomer) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

struct Buyer<'a> {
    state: &'a AppState,
    billing: &'a Billing,
    account: AccountId,
    language: Language,
}

impl Buyer<'_> {
    /// The page's address, for the known customer or a new one. A customer Stripe no longer has
    /// (deleted there, or from before the keys changed) is replaced.
    async fn page(&self, known: Option<CustomerId>) -> Result<String, ApiError> {
        if let Some(customer) = known {
            match self.open(&customer).await {
                Err(PaymentError::UnknownCustomer) => {
                    tracing::warn!(target: LOG, account = self.account.0, "Stripe lost the customer; making another");
                }
                answer => return Ok(answer?),
            }
        }
        let customer = self.billing.payments.create_customer(self.account).await?;
        self.state
            .subscriptions
            .set_customer(self.account, &customer)
            .await?;
        Ok(self.open(&customer).await?)
    }

    async fn open(&self, customer: &CustomerId) -> Result<String, PaymentError> {
        let checkout = Checkout {
            account: self.account,
            customer,
            language: self.language,
        };
        self.billing.payments.checkout(checkout).await
    }
}

/// A page to change the card, see the receipts or cancel.
pub async fn portal(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
) -> Result<axum::Json<Value>, ApiError> {
    let billing = billing(&state)?;
    let account = session.account;
    count_page(&state, account)?;
    let _turn = billing.turn(account).await;
    let customer = state.subscriptions.held(account).await?.customer;
    let customer = customer.ok_or_else(not_subscribed)?;
    match billing.payments.portal(&customer).await {
        Ok(url) => Ok(axum::Json(json!({"url": url}))),
        Err(PaymentError::UnknownCustomer) => {
            state.subscriptions.forget_customer(account).await?;
            Err(not_subscribed())
        }
        Err(error) => Err(error.into()),
    }
}

fn not_subscribed() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "not_subscribed",
        "This account has never subscribed.",
    )
}

/// Each page costs calls to Stripe, whose own limit all accounts share.
fn count_page(state: &AppState, account: AccountId) -> Result<(), ApiError> {
    let now = state.clock.now();
    let mut pages = lock(&state.limits.payment_pages_by_account);
    pages.check(&account, now).map_err(ApiError::too_many)?;
    pages.record(&account, now);
    Ok(())
}
