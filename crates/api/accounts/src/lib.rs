/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:49.096652
+ Revised: 	2026/12/24 14:00:49.127403
*/

//! The account routes under `/v1`, and `/healthz`.

mod account;
mod attempts;
mod bodies;
mod register;
mod sessions;
mod sign_in;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use kartres_server_api_shared::{ApiError, AppState};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/healthz", get(health))
        .route("/v1/accounts", post(register::register))
        .route("/v1/accounts/recover", post(sign_in::recover))
        .route(
            "/v1/sessions",
            post(sign_in::sign_in)
                .get(sessions::list)
                .delete(sessions::sign_out_others),
        )
        .route("/v1/sessions/current", delete(sessions::sign_out))
        .route("/v1/account", get(account::show).delete(account::delete))
        .route("/v1/account/password", put(account::change_password))
}

/// 200 only while the database answers.
async fn health(State(state): State<AppState>) -> Result<StatusCode, ApiError> {
    state.accounts.ping().await?;
    Ok(StatusCode::OK)
}
