/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:52.007960
+ Revised: 	2026/12/24 14:00:49.676329
*/

//! `POST /v1/stripe/webhook`: Stripe says something changed, and the server asks Stripe what is true
//! now. So events that come twice, late or out of order all end in the same state.

use std::time::Duration;

use axum::body::HttpBody;
use axum::extract::{FromRequest, Request, State};
use axum::http::StatusCode;
use kartres_server_api_shared::{ApiError, AppState, Billing, LOG, RawBody, refresh, within};
use kartres_server_subscriptions::{BadSignature, CustomerId, customer_of};

use crate::billing;

const SIGNATURE: &str = "stripe-signature";
/// A body over this size, or of no stated size, takes one of the few places for large ones. Stripe's
/// events are nearly always smaller.
const LARGE: u64 = 16 * 1024;
/// A body gets this long, so that nobody holds a place for ever; Stripe sends at once.
const PATIENCE: Duration = Duration::from_secs(10);

/// 200 once the state is stored, and for anything that isn't about an account here. A failure answers
/// 503, and Stripe sends the event again.
pub async fn webhook(
    State(state): State<AppState>,
    request: Request,
) -> Result<StatusCode, ApiError> {
    let billing = billing(&state)?;
    let Some(customer) = signed_customer(&state, &billing, request).await? else {
        return Ok(StatusCode::OK);
    };
    let Some(account) = state.subscriptions.account_of(&customer).await? else {
        tracing::info!(target: LOG, "an event about a customer of no account here");
        return Ok(StatusCode::OK);
    };
    let _turn = billing.turn(account).await;
    // While waiting, the account may have been deleted or given another customer.
    if state.subscriptions.account_of(&customer).await? != Some(account) {
        return Ok(StatusCode::OK);
    }
    refresh(&state, &billing, account, &customer).await?;
    Ok(StatusCode::OK)
}

/// The customer a signed event is about. What can be refused without the body is refused before
/// reading it, since anyone can call this route.
async fn signed_customer(
    state: &AppState,
    billing: &Billing,
    request: Request,
) -> Result<Option<CustomerId>, ApiError> {
    let signature = request
        .headers()
        .get(SIGNATURE)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| unsigned(BadSignature))?
        .to_owned();
    let size = request.body().size_hint().upper();
    let _room = if size.is_none_or(|size| size > LARGE) {
        Some(billing.room_for_large_event()?)
    } else {
        None
    };
    let RawBody(body) = within(PATIENCE, RawBody::from_request(request, state)).await?;
    billing
        .webhook
        .check(&signature, &body, state.clock.now())
        .map_err(unsigned)?;
    customer_of(&body).map_err(|error| ApiError::bad_request(error.to_string()))
}

fn unsigned(error: BadSignature) -> ApiError {
    tracing::warn!(target: LOG, "a webhook call without Stripe's signature");
    ApiError::new(StatusCode::BAD_REQUEST, "bad_signature", error.to_string())
}
