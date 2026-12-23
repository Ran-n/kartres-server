/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:51.735393
+ Revised: 	2026/12/23 15:19:51.735393
*/

//! The two pages Stripe sends people back to. Each stands alone, light or dark as the browser is,
//! and loads nothing.

use axum::http::header;
use axum::response::{Html, IntoResponse, Response};
use kartres_server_api_shared::{ApiError, Query};
use kartres_server_subscriptions::Language;
use serde::Deserialize;

mod texts;

use texts::{Text, cancelled_text, done_text};

#[derive(Deserialize)]
pub struct Asked {
    #[serde(default)]
    lang: String,
}

/// After paying.
pub async fn done(Query(asked): Query<Asked>) -> Result<Response, ApiError> {
    let language = Language::of(&asked.lang);
    Ok(page(language, &done_text(language)))
}

/// After leaving the payment page.
pub async fn cancelled(Query(asked): Query<Asked>) -> Result<Response, ApiError> {
    let language = Language::of(&asked.lang);
    Ok(page(language, &cancelled_text(language)))
}

/// Only fixed texts go into the page, never what the address says.
fn page(language: Language, text: &Text) -> Response {
    let html = include_str!("pages/page.html")
        .replace("{lang}", language.code())
        .replace("{title}", text.title)
        .replace("{body}", text.body)
        .replace("{back}", text.back);
    let headers = [
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'",
        ),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    (headers, Html(html)).into_response()
}
