/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:49.351564
+ Revised: 	2026/12/24 12:40:12.245348
*/

//! `POST /v1/sessions` and `POST /v1/accounts/recover`: getting in with a password or a recovery code.

use axum::extract::State;
use axum::http::StatusCode;
use kartres_server_accounts::{
    Credentials, DeviceName, NewSession, Password, Recovery, RecoveryCode, Username,
};
use kartres_server_api_shared::{AccountBody, ApiError, AppState, ClientAddress, Json, LOG};

use crate::bodies::{self, RecoverBody, Signed};
use crate::failures;

/// A wrong password and an unknown username both answer `wrong_credentials` after the same work.
pub async fn sign_in(
    State(state): State<AppState>,
    address: ClientAddress,
    Json(body): Json<bodies::Credentials>,
) -> Result<(StatusCode, axum::Json<Signed>), ApiError> {
    tracing::debug!(target: LOG, "sign-in attempt");
    let username = Username::parse(&body.username).ok();
    failures::check(&state, username.as_ref(), address)?;
    let device = DeviceName::parse(&body.device_name)?;
    let found = match &username {
        Some(username) => state.accounts.credentials(username).await?,
        None => None,
    };
    let hash = found.as_ref().map(|found| found.password_hash.clone());
    let matches = state.crypto.verify_password(body.password, hash).await?;
    let refuse = || failures::record(&state, username.as_ref(), address, "sign-in");
    let Some(found) = found.filter(|_| matches) else {
        return Err(refuse());
    };
    let token = state.crypto.new_token()?;
    let session = NewSession {
        token: token.hash(),
        device: &device,
        now: state.clock.now(),
    };
    // The password may have been changed while it was being checked.
    let started = state
        .accounts
        .create_session(found.account, &found.password_hash, session)
        .await?;
    if started.is_none() {
        return Err(refuse());
    }
    failures::clear(&state, username.as_ref());
    let account = AccountBody::read(&state, found.account).await?;
    tracing::info!(target: LOG, account = found.account.0, "signed in");
    let signed = Signed {
        token: token.encode(),
        recovery_code: None,
        account,
    };
    Ok((StatusCode::CREATED, axum::Json(signed)))
}

/// A new password and a new code; every other session ends.
pub async fn recover(
    State(state): State<AppState>,
    address: ClientAddress,
    Json(body): Json<RecoverBody>,
) -> Result<axum::Json<Signed>, ApiError> {
    tracing::debug!(target: LOG, "recovery attempt");
    let username = Username::parse(&body.username).ok();
    failures::check(&state, username.as_ref(), address)?;
    let device = DeviceName::parse(&body.device_name)?;
    let refuse = || failures::record(&state, username.as_ref(), address, "recovery");
    let Some((found, password)) = checked_code(&state, username.as_ref(), &body).await? else {
        return Err(refuse());
    };
    // Read before the change: once the code is replaced, nothing may keep the new one from the answer.
    let account = AccountBody::read(&state, found.account).await?;
    let (token, new_code) = (state.crypto.new_token()?, state.crypto.new_recovery_code()?);
    let recovery = Recovery {
        account: found.account,
        old_recovery: found.recovery,
        password_hash: state.crypto.hash_password(password).await?,
        new_recovery: new_code.hash(),
        session: NewSession {
            token: token.hash(),
            device: &device,
            now: state.clock.now(),
        },
    };
    if state.accounts.recover(recovery).await?.is_none() {
        return Err(refuse());
    }
    failures::clear(&state, username.as_ref());
    tracing::info!(target: LOG, account = found.account.0, "account recovered");
    let signed = Signed {
        token: token.encode(),
        recovery_code: Some(new_code.display()),
        account,
    };
    Ok(axum::Json(signed))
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
