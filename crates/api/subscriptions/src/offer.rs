/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:51.629375
+ Revised: 	2026/12/23 15:19:51.629375
*/

//! `GET /v1/subscription/offer`: the price, for anyone.

use axum::extract::State;
use kartres_server_api_shared::{ApiError, AppState};
use serde_json::{Value, json};

pub async fn offer(State(state): State<AppState>) -> Result<axum::Json<Value>, ApiError> {
    let offer = match &state.billing {
        Some(billing) => billing.offer(state.clock.now()).await?,
        None => None,
    };
    Ok(axum::Json(match offer {
        Some(offer) => json!({
            "available": true,
            "amount": offer.amount,
            "currency": offer.currency,
            "interval": offer.interval,
        }),
        None => json!({"available": false}),
    }))
}
