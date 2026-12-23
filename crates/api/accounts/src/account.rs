/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:48.882090
+ Revised: 	2026/12/23 15:19:48.882090
*/

//! `/v1/account`: show it, change its password, delete it.

use axum::extract::State;
use axum::http::StatusCode;
use kartres_server_accounts::{Password, SessionRow, Username};
use kartres_server_api_shared::{
    AccountBody, ApiError, AppState, Authenticated, ClientAddress, Json, LOG, delete_account,
};

use crate::bodies::{PasswordChange, PasswordOnly};
use crate::failures;

pub async fn show(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
) -> Result<axum::Json<AccountBody>, ApiError> {
    Ok(axum::Json(
        AccountBody::read(&state, session.account).await?,
    ))
}

/// `PUT /v1/account/password`: every other session ends.
pub async fn change_password(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
    address: ClientAddress,
    Json(body): Json<PasswordChange>,
) -> Result<StatusCode, ApiError> {
    let username = confirm(&state, session, address, body.current_password).await?;
    let password = Password::new(&body.new_password, &username)?;
    let hash = state.crypto.hash_password(password).await?;
    state.accounts.change_password(session, hash).await?;
    tracing::info!(target: LOG, account = session.account.0, "password changed");
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /v1/account`: the account and every row of it, once its paid subscription is cancelled.
pub async fn delete(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
    address: ClientAddress,
    Json(body): Json<PasswordOnly>,
) -> Result<StatusCode, ApiError> {
    confirm(&state, session, address, body.password).await?;
    delete_account(&state, session.account).await?;
    tracing::info!(target: LOG, account = session.account.0, "account deleted");
    Ok(StatusCode::NO_CONTENT)
}

/// Checks the account's password again, counting a wrong one as a failed sign-in.
async fn confirm(
    state: &AppState,
    session: SessionRow,
    address: ClientAddress,
    password: String,
) -> Result<Username, ApiError> {
    let account = state.accounts.account(session.account).await?;
    failures::check(state, &account.username, address)?;
    let hash = state.accounts.password_hash(session.account).await?;
    if !state.crypto.verify_password(password, Some(hash)).await? {
        return Err(failures::record(
            state,
            &account.username,
            address,
            "password check",
        ));
    }
    Username::parse(&account.username).map_err(ApiError::from)
}
