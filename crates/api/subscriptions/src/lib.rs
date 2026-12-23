/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:51.537639
+ Revised: 	2026/12/23 15:19:51.537639
*/

//! The subscription routes: what it costs, a page to pay on, a page to manage it, Stripe's webhook,
//! and the pages people come back to. Without the Stripe settings the offer says it isn't available
//! and the rest answer 503 `subscriptions_closed`.

mod checkout;
mod offer;
mod pages;
mod webhook;

use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::routing::{get, post};
use kartres_server_api_shared::{ApiError, AppState, Billing};

/// The largest event taken; Stripe's are a few KiB. A refused one would be sent again for days.
const EVENT_LIMIT: usize = 1024 * 1024;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/subscription/offer", get(offer::offer))
        .route("/v1/subscription/checkout", post(checkout::checkout))
        .route("/v1/subscription/portal", post(checkout::portal))
        .route(
            "/v1/stripe/webhook",
            post(webhook::webhook).layer(DefaultBodyLimit::max(EVENT_LIMIT)),
        )
        .route("/subscription/done", get(pages::done))
        .route("/subscription/cancelled", get(pages::cancelled))
}

/// Stripe, or 503 when this server has no Stripe settings.
fn billing(state: &AppState) -> Result<Arc<Billing>, ApiError> {
    state.billing.clone().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "subscriptions_closed",
            "Subscribing isn't open yet.",
        )
    })
}
