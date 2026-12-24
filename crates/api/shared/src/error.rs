/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:50.742861
+ Revised: 	2026/12/24 14:00:49.496936
*/

//! The one error answer: `{"error": {"code": "<snake_case>", "message": "<sentence>"}}`.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use kartres_server_accounts::{CryptoError, Refused, RetryAfter, RuleError, StoreError};
use kartres_server_preferences::DocumentError;
use kartres_server_records::BadRecord;
use kartres_server_subscriptions::PaymentError;
use serde_json::json;

use crate::LOG;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub retry_after: Option<u64>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            retry_after: None,
        }
    }

    pub fn wrong_credentials() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "wrong_credentials",
            "The username or password is wrong.",
        )
    }

    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "There is nothing here.")
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "bad_request", message)
    }

    pub fn too_large() -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "The request body is too large.",
        )
    }

    /// A fault here; `reason` is for the log only.
    pub fn internal(reason: impl std::fmt::Display) -> Self {
        tracing::error!(target: LOG, %reason, "something failed that shouldn't");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Something went wrong on the server.",
        )
    }

    /// Stripe didn't answer, or can't be asked.
    pub fn no_payments() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "payments_unavailable",
            "The service can't reach Stripe; nothing was changed. Try again later.",
        )
    }

    /// No room for the request now, or it took too long to come.
    pub fn busy() -> Self {
        CryptoError::Busy.into()
    }

    pub fn unavailable() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "The service can't reach its database; try again later.",
        )
    }

    pub fn too_many(retry: RetryAfter) -> Self {
        let mut error = Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_attempts",
            "Too many attempts; wait and try again.",
        );
        error.retry_after = Some(retry.0);
        error
    }
}

impl From<RuleError> for ApiError {
    fn from(error: RuleError) -> Self {
        let status = match error {
            RuleError::BadToken | RuleError::BadRecoveryCode => StatusCode::UNAUTHORIZED,
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        };
        Self::new(status, error.code(), error.to_string())
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::UsernameTaken => Self::new(
                StatusCode::CONFLICT,
                "username_taken",
                "That username is taken.",
            ),
            StoreError::NotFound => Self::not_found(),
            StoreError::Unavailable(reason) => {
                tracing::error!(target: LOG, %reason, "database failed");
                Self::unavailable()
            }
        }
    }
}

impl From<CryptoError> for ApiError {
    fn from(error: CryptoError) -> Self {
        match error {
            CryptoError::Busy => {
                Self::new(StatusCode::SERVICE_UNAVAILABLE, "busy", error.to_string())
            }
            CryptoError::Failed(reason) => {
                Self::internal(format!("password hashing failed: {reason}"))
            }
        }
    }
}

impl From<Refused> for ApiError {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::Wait(retry) => Self::too_many(retry),
            Refused::Undecided => Self::busy(),
        }
    }
}

impl From<DocumentError> for ApiError {
    fn from(error: DocumentError) -> Self {
        let (status, code) = match error {
            DocumentError::NotAnObject => (StatusCode::UNPROCESSABLE_ENTITY, "not_an_object"),
            DocumentError::TooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "too_large"),
        };
        Self::new(status, code, error.to_string())
    }
}

impl From<BadRecord> for ApiError {
    fn from(error: BadRecord) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad_record",
            error.to_string(),
        )
    }
}

impl From<PaymentError> for ApiError {
    fn from(error: PaymentError) -> Self {
        tracing::error!(target: LOG, %error, "Stripe failed");
        Self::no_payments()
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = json!({"error": {"code": self.code, "message": self.message}});
        let mut response = (self.status, axum::Json(body)).into_response();
        if let Some(seconds) = self.retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[tokio::test]
    async fn unit_an_error_answers_with_its_code_and_message() {
        let response = ApiError::too_many(RetryAfter(30)).into_response();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[header::RETRY_AFTER], "30");
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["error"]["code"], "too_many_attempts");
        assert!(value["error"]["message"].is_string());
    }

    #[test]
    fn unit_rule_errors_keep_their_code() {
        assert_eq!(ApiError::from(RuleError::BadUsername).code, "bad_username");
        assert_eq!(
            ApiError::from(RuleError::BadUsername).status,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            ApiError::from(RuleError::BadToken).status,
            StatusCode::UNAUTHORIZED
        );
    }

    #[test]
    fn unit_a_database_failure_answers_503() {
        let error = ApiError::from(StoreError::Unavailable("down".into()));
        assert_eq!(error.status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(!error.message.contains("down"));
    }
}
