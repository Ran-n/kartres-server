/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:49.351564
+ Revised: 	2026/12/24 14:00:49.204171
*/

//! `POST /v1/sessions` and `POST /v1/accounts/recover`: getting in with a password or a recovery code.

use axum::extract::State;
use axum::http::StatusCode;
use kartres_server_accounts::{
    Credentials, DeviceName, NewSession, Password, Recovery, RecoveryCode, Username,
};
use kartres_server_api_shared::{AccountBody, ApiError, AppState, ClientAddress, Json, LOG};

use crate::attempts::{self, Attempt};
use crate::bodies::{self, RecoverBody, Signed};

/// A wrong password and an unknown username both answer `wrong_credentials` after the same work.
pub async fn sign_in(
    State(state): State<AppState>,
    address: ClientAddress,
    Json(body): Json<bodies::Credentials>,
) -> Result<(StatusCode, axum::Json<Signed>), ApiError> {
    tracing::debug!(target: LOG, "sign-in attempt");
    let device = DeviceName::parse(&body.device_name)?;
    let username = Username::parse(&body.username).ok();
    let attempt = Attempt::start(&state, username.as_ref(), address)?;
    let answer = enter(&state, username.as_ref(), &device, body.password).await;
    let signed = attempt.end(answer, "sign-in")?;
    attempts::forget(&state, username.as_ref());
    Ok((StatusCode::CREATED, axum::Json(signed)))
}

async fn enter(
    state: &AppState,
    username: Option<&Username>,
    device: &DeviceName,
    password: String,
) -> Result<Signed, ApiError> {
    let found = match username {
        Some(username) => state.accounts.credentials(username).await?,
        None => None,
    };
    let hash = found.as_ref().map(|found| found.password_hash.clone());
    let matches = state.crypto.verify_password(password, hash).await?;
    let found = found
        .filter(|_| matches)
        .ok_or_else(ApiError::wrong_credentials)?;
    let token = state.crypto.new_token()?;
    let session = NewSession {
        token: token.hash(),
        device,
        now: state.clock.now(),
    };
    // The password may have been changed while it was being checked.
    let started = state
        .accounts
        .create_session(found.account, &found.password_hash, session)
        .await?;
    if started.is_none() {
        return Err(ApiError::wrong_credentials());
    }
    let account = AccountBody::read(state, found.account).await?;
    tracing::info!(target: LOG, account = found.account.0, "signed in");
    Ok(Signed {
        token: token.encode(),
        recovery_code: None,
        account,
    })
}

/// A new password and a new code; every other session ends.
pub async fn recover(
    State(state): State<AppState>,
    address: ClientAddress,
    Json(body): Json<RecoverBody>,
) -> Result<axum::Json<Signed>, ApiError> {
    tracing::debug!(target: LOG, "recovery attempt");
    let device = DeviceName::parse(&body.device_name)?;
    let username = Username::parse(&body.username).ok();
    let attempt = Attempt::start(&state, username.as_ref(), address)?;
    let answer = replace(&state, username.as_ref(), &device, &body).await;
    let signed = attempt.end(answer, "recovery")?;
    attempts::forget(&state, username.as_ref());
    Ok(axum::Json(signed))
}

async fn replace(
    state: &AppState,
    username: Option<&Username>,
    device: &DeviceName,
    body: &RecoverBody,
) -> Result<Signed, ApiError> {
    let checked = checked_code(state, username, body).await?;
    let (found, password) = checked.ok_or_else(ApiError::wrong_credentials)?;
    // Read before the change: once the code is replaced, nothing may keep the new one from the answer.
    let account = AccountBody::read(state, found.account).await?;
    let (token, new_code) = (state.crypto.new_token()?, state.crypto.new_recovery_code()?);
    let recovery = Recovery {
        account: found.account,
        old_recovery: found.recovery,
        password_hash: state.crypto.hash_password(password).await?,
        new_recovery: new_code.hash(),
        session: NewSession {
            token: token.hash(),
            device,
            now: state.clock.now(),
        },
    };
    if state.accounts.recover(recovery).await?.is_none() {
        return Err(ApiError::wrong_credentials());
    }
    tracing::info!(target: LOG, account = found.account.0, "account recovered");
    Ok(Signed {
        token: token.encode(),
        recovery_code: Some(new_code.display()),
        account,
    })
}

/// The account `body`'s code belongs to, and the new password; `None` when the name or the code is
/// wrong, without saying which.
async fn checked_code(
    state: &AppState,
    username: Option<&Username>,
    body: &RecoverBody,
) -> Result<Option<(Credentials, Password)>, ApiError> {
    let (Some(username), Ok(code)) = (username, RecoveryCode::parse(&body.recovery_code)) else {
        return Ok(None);
    };
    let password = Password::new(&body.new_password, username)?;
    let found = state.accounts.credentials(username).await?;
    Ok(found
        .filter(|found| found.recovery == code.hash())
        .map(|found| (found, password)))
}
