/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:52.007960
+ Revised: 	2026/12/23 15:49:18.432518
*/

//! `POST /v1/stripe/webhook`: Stripe says something changed, and the server asks Stripe what is true
//! now. So events that come twice, late or out of order all end in the same state.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use kartres_server_api_shared::{ApiError, AppState, LOG, RawBody, refresh};
use kartres_server_subscriptions::customer_of;

use crate::billing;

const SIGNATURE: &str = "stripe-signature";

/// 200 once the state is stored, and for anything that isn't about an account here. A failure answers
/// 503, and Stripe sends the event again.
pub async fn webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawBody(body): RawBody,
) -> Result<StatusCode, ApiError> {
    let billing = billing(&state)?;
    let signature = headers.get(SIGNATURE).and_then(|value| value.to_str().ok());
    billing
        .webhook
        .check(signature.unwrap_or_default(), &body, state.clock.now())
        .map_err(|error| {
            tracing::warn!(target: LOG, "a webhook call without Stripe's signature");
            ApiError::new(StatusCode::BAD_REQUEST, "bad_signature", error.to_string())
        })?;
    let customer = customer_of(&body).map_err(|error| ApiError::bad_request(error.to_string()))?;
    let Some(customer) = customer else {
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
