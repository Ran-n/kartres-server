/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:48.882090
+ Revised: 	2026/12/24 14:00:49.086847
*/

//! `/v1/account`: show it, change its password, delete it.

use axum::extract::State;
use axum::http::StatusCode;
use kartres_server_accounts::{Password, SessionRow, Username};
use kartres_server_api_shared::{
    AccountBody, ApiError, AppState, Authenticated, ClientAddress, Json, LOG, delete_account,
};

use crate::attempts::Attempt;
use crate::bodies::{PasswordChange, PasswordOnly};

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
    let username = username(&state, session).await?;
    let attempt = Attempt::start(&state, Some(&username), address)?;
    attempt.end(
        change(&state, session, &username, body).await,
        "password change",
    )?;
    tracing::info!(target: LOG, account = session.account.0, "password changed");
    Ok(StatusCode::NO_CONTENT)
}

async fn change(
    state: &AppState,
    session: SessionRow,
    username: &Username,
    body: PasswordChange,
) -> Result<(), ApiError> {
    let verified = confirm(state, session, body.current_password).await?;
    let password = Password::new(&body.new_password, username)?;
    let hash = state.crypto.hash_password(password).await?;
    // A recovery or another change may have come first, or this device been signed out.
    let changed = state
        .accounts
        .change_password(session, &verified, hash)
        .await?;
    if changed {
        Ok(())
    } else {
        Err(ApiError::wrong_credentials())
    }
}

/// `DELETE /v1/account`: the account and every row of it, once its paid subscription is cancelled.
pub async fn delete(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
    address: ClientAddress,
    Json(body): Json<PasswordOnly>,
) -> Result<StatusCode, ApiError> {
    let username = username(&state, session).await?;
    let attempt = Attempt::start(&state, Some(&username), address)?;
    let deleted = async {
        let verified = confirm(&state, session, body.password).await?;
        delete_account(&state, session.account, &verified).await
    };
    attempt.end(deleted.await, "account deletion")?;
    tracing::info!(target: LOG, account = session.account.0, "account deleted");
    Ok(StatusCode::NO_CONTENT)
}

async fn username(state: &AppState, session: SessionRow) -> Result<Username, ApiError> {
    let account = state.accounts.account(session.account).await?;
    Username::parse(&account.username).map_err(ApiError::internal)
}

/// Checks the account's password again. Returns the hash it fits.
async fn confirm(
    state: &AppState,
    session: SessionRow,
    password: String,
) -> Result<String, ApiError> {
    let hash = state.accounts.password_hash(session.account).await?;
    let matches = state
        .crypto
        .verify_password(password, Some(hash.clone()))
        .await?;
    if matches {
        Ok(hash)
    } else {
        Err(ApiError::wrong_credentials())
    }
}
