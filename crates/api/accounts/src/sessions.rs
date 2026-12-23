/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:49.254931
+ Revised: 	2026/12/23 15:19:49.254931
*/

//! The signed-in devices: sign out this one, list them, sign out the others.

use axum::extract::State;
use axum::http::StatusCode;
use kartres_server_api_shared::{ApiError, AppState, Authenticated, LOG, SessionBody};

use crate::bodies::SessionList;

/// `DELETE /v1/sessions/current`.
pub async fn sign_out(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
) -> Result<StatusCode, ApiError> {
    state.accounts.delete_session(session.id).await?;
    tracing::info!(target: LOG, account = session.account.0, "signed out");
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /v1/sessions`: device name, created, last used, and which one is asking.
pub async fn list(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
) -> Result<axum::Json<SessionList>, ApiError> {
    let sessions = state.accounts.sessions(session.account).await?;
    let sessions = sessions
        .into_iter()
        .map(|each| SessionBody::new(each, session.id))
        .collect();
    Ok(axum::Json(SessionList { sessions }))
}

/// `DELETE /v1/sessions`: every device but this one is signed out.
pub async fn sign_out_others(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
) -> Result<StatusCode, ApiError> {
    state
        .accounts
        .delete_other_sessions(session.account, session.id)
        .await?;
    tracing::info!(target: LOG, account = session.account.0, "other devices signed out");
    Ok(StatusCode::NO_CONTENT)
}
