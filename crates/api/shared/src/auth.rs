/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:50.190796
+ Revised: 	2026/12/23 15:19:50.190796
*/

//! The bearer token: `Authorization: Bearer <token>` names the session a request belongs to.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use kartres_server_accounts::{SessionRow, Token, is_expired, needs_touch};

use crate::{ApiError, AppState, LOG};

/// A request from a signed-in device.
#[derive(Clone, Copy, Debug)]
pub struct Authenticated(pub SessionRow);

impl FromRequestParts<AppState> for Authenticated {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = bearer(parts)?;
        let now = state.clock.now();
        let Some(session) = state.accounts.session(token.hash()).await? else {
            return Err(invalid());
        };
        if is_expired(session.last_used_at, now) {
            state.accounts.delete_session(session.id).await?;
            tracing::info!(target: LOG, account = session.account.0, "expired session refused");
            return Err(invalid());
        }
        if needs_touch(session.last_used_at, now) {
            state.accounts.touch_session(session.id, now).await?;
        }
        Ok(Self(session))
    }
}

fn bearer(parts: &Parts) -> Result<Token, ApiError> {
    let value = parts
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| {
            ApiError::new(StatusCode::UNAUTHORIZED, "missing_token", "Sign in first.")
        })?;
    let token = value.strip_prefix("Bearer ").ok_or_else(invalid)?;
    Token::parse(token.trim()).map_err(|_| invalid())
}

fn invalid() -> ApiError {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "invalid_token",
        "This sign-in has ended; sign in again.",
    )
}
