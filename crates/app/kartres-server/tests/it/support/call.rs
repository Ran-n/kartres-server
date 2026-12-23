/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:49:21.547940
+ Revised: 	2026/12/23 15:49:21.547940
*/

//! A request to the router without a socket, and its answer.

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, StatusCode};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

/// An answer: status, headers, and the body as JSON (`null` when empty).
pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
    /// The body as sent, for answers that aren't JSON.
    pub bytes: Vec<u8>,
}

/// A request being built.
pub struct Call<'a> {
    pub router: &'a Router,
    pub request: axum::http::request::Builder,
    pub body: Body,
    pub address: String,
}

impl Call<'_> {
    pub fn token(mut self, token: &str) -> Self {
        self.request = self
            .request
            .header("authorization", format!("Bearer {token}"));
        self
    }

    pub fn json(self, body: Value) -> Self {
        self.text("application/json", body.to_string())
    }

    /// A body sent exactly as written.
    pub fn text(mut self, content_type: &str, body: String) -> Self {
        self.request = self.request.header("content-type", content_type);
        self.body = Body::from(body);
        self
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.request = self.request.header(name, value);
        self
    }

    /// From `address`, as the tunnel's `CF-Connecting-IP` names it.
    pub fn from(mut self, address: &str) -> Self {
        address.clone_into(&mut self.address);
        self
    }

    pub async fn send(self) -> Answer {
        answer(self.response().await).await
    }

    /// Whether the answer's body breaks off before its end.
    pub async fn breaks_off(self) -> bool {
        self.response().await.into_body().collect().await.is_err()
    }

    async fn response(self) -> axum::response::Response {
        let request = self
            .request
            .header("cf-connecting-ip", self.address)
            .body(self.body)
            .unwrap();
        self.router.clone().oneshot(request).await.unwrap()
    }
}

pub async fn answer(response: axum::response::Response) -> Answer {
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    let json = headers
        .get("content-type")
        .is_some_and(|kind| kind.as_bytes().starts_with(b"application/json"));
    let body = if json {
        serde_json::from_slice(&bytes).unwrap()
    } else {
        Value::Null
    };
    Answer {
        status,
        headers,
        body,
        bytes,
    }
}

/// The error code of an error answer.
pub fn code(answer: &Answer) -> &str {
    answer.body["error"]["code"].as_str().unwrap_or("")
}
