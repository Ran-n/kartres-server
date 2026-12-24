/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:49.169882
+ Revised: 	2026/12/24 14:00:49.167840
*/

//! `POST /v1/accounts`: a new account and its first session.

use axum::extract::State;
use axum::http::StatusCode;
use kartres_server_accounts::{DeviceName, NewAccount, NewSession, Password, StoreError, Username};
use kartres_server_api_shared::{AccountBody, ApiError, AppState, ClientAddress, Json, LOG};
use kartres_server_subscriptions::Subscription;

use crate::attempts::Registration;
use crate::bodies::{Credentials, Signed};

pub async fn register(
    State(state): State<AppState>,
    address: ClientAddress,
    Json(body): Json<Credentials>,
) -> Result<(StatusCode, axum::Json<Signed>), ApiError> {
    tracing::debug!(target: LOG, "registration attempt");
    let registration = Registration::start(&state, address)?;
    let answer = create(&state, body).await;
    let signed = registration.end(answer)?;
    Ok((StatusCode::CREATED, axum::Json(signed)))
}

async fn create(state: &AppState, body: Credentials) -> Result<Signed, ApiError> {
    let username = Username::parse(&body.username)?;
    let password = Password::new(&body.password, &username)?;
    let device = DeviceName::parse(&body.device_name)?;
    if state.accounts.count_accounts().await? >= state.max_accounts {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "registration_closed",
            "This server takes no new accounts.",
        ));
    }
    // Asked before the slow hash, so a taken name costs little; the unique key has the last word.
    if state.accounts.credentials(&username).await?.is_some() {
        return Err(StoreError::UsernameTaken.into());
    }
    let (token, code) = (state.crypto.new_token()?, state.crypto.new_recovery_code()?);
    let new = NewAccount {
        username: &username,
        password_hash: state.crypto.hash_password(password).await?,
        recovery: code.hash(),
        session: NewSession {
            token: token.hash(),
            device: &device,
            now: state.clock.now(),
        },
    };
    let (account, _) = state.accounts.create_account(new).await?;
    tracing::info!(target: LOG, account = account.id.0, "account created");
    Ok(Signed {
        token: token.encode(),
        recovery_code: Some(code.display()),
        // Nothing may fail once the account exists: this answer holds its only recovery code.
        account: AccountBody::new(account, Subscription::default()),
    })
}
