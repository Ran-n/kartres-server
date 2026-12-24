/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:50.826150
+ Revised: 	2026/12/24 14:00:49.535952
*/

//! JSON request bodies whose refusals answer in the API's error shape.

use axum::body::HttpBody;
use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, Request};
use axum::http::StatusCode;
use serde::de::DeserializeOwned;

use crate::{ApiError, patience, within};

/// A JSON body of `T`. Too big → 413 `too_large`; not JSON → 415 `not_json`; any other mismatch →
/// 400 `bad_request`, with axum's sentence saying what was wrong; too slow to come → 503 `busy`.
pub struct Json<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for Json<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        let limit = patience(request.body().size_hint().upper());
        let reading = async {
            let read = axum::Json::<T>::from_request(request, state).await;
            read.map(|axum::Json(value)| Self(value)).map_err(refusal)
        };
        within(limit, reading).await
    }
}

fn refusal(rejection: JsonRejection) -> ApiError {
    match rejection.status() {
        StatusCode::PAYLOAD_TOO_LARGE => ApiError::too_large(),
        StatusCode::UNSUPPORTED_MEDIA_TYPE => ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "not_json",
            "Send the body as application/json.",
        ),
        _ => ApiError::bad_request(rejection.body_text()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, Bytes};
    use futures_util::stream;

    #[tokio::test(start_paused = true)]
    async fn unit_a_body_that_never_ends_is_given_up() {
        let body = Body::from_stream(stream::pending::<Result<Bytes, std::io::Error>>());
        let request = Request::builder().header("content-type", "application/json");
        let read = Json::<serde_json::Value>::from_request(request.body(body).unwrap(), &());
        assert_eq!(read.await.err(), Some(ApiError::busy()));
    }
}
