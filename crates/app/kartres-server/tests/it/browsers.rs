/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:53.378352
+ Revised: 	2026/12/24 12:40:14.713671
*/

//! What browsers need: cross-origin answers for the app, and the pages Stripe sends people back to.

use axum::http::{HeaderMap, Method, StatusCode, header};
use serde_json::json;

use crate::contract::documented_routes;
use crate::support::{Answer, Service};

const ORIGIN: &str = "https://app.example.org";

fn allowed(headers: &HeaderMap, name: header::HeaderName) -> String {
    let value = headers.get(name).map(|value| value.to_str().unwrap());
    value.unwrap_or_default().to_lowercase()
}

#[tokio::test]
async fn integration_a_preflight_is_answered_on_every_route() {
    let service = Service::start().await;
    let routes = documented_routes();
    assert!(routes.len() >= 20, "{routes:?}");
    for (method, path) in routes {
        let answer = service
            .call(Method::OPTIONS, &path)
            .header("origin", ORIGIN)
            .header("access-control-request-method", &method)
            .header(
                "access-control-request-headers",
                "authorization,content-type,if-match",
            )
            .send()
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{path}");
        let headers = &answer.headers;
        assert_eq!(allowed(headers, header::ACCESS_CONTROL_ALLOW_ORIGIN), "*");
        let methods = allowed(headers, header::ACCESS_CONTROL_ALLOW_METHODS);
        assert!(
            methods.contains(&method.to_lowercase()),
            "{path}: {methods}"
        );
        let names = allowed(headers, header::ACCESS_CONTROL_ALLOW_HEADERS);
        for name in ["authorization", "content-type", "if-match"] {
            assert!(names.contains(name), "{path}: {names}");
        }
    }
}

#[tokio::test]
async fn integration_errors_can_be_read_across_origins_too() {
    let service = Service::start().await;
    let get = |path| {
        service
            .call(Method::GET, path)
            .header("origin", ORIGIN)
            .send()
    };
    let mut answers = vec![
        get("/v1/account").await,
        get("/v1/nothing").await,
        get("/v1/accounts").await,
        get("/healthz").await,
    ];
    for _ in 0..6 {
        let call = service
            .call(Method::POST, "/v1/sessions")
            .header("origin", ORIGIN);
        let body = json!({"username": "someone", "password": "wrong", "device_name": "d"});
        answers.push(call.json(body).send().await);
    }
    let last = answers.last().unwrap();
    assert_eq!(last.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(last.headers.contains_key(header::RETRY_AFTER));
    for answer in &answers {
        let origin = allowed(&answer.headers, header::ACCESS_CONTROL_ALLOW_ORIGIN);
        assert_eq!(origin, "*", "{}", answer.status);
        let exposed = allowed(&answer.headers, header::ACCESS_CONTROL_EXPOSE_HEADERS);
        assert_eq!(exposed, "retry-after");
    }
}

async fn page(service: &Service, path: &str) -> (Answer, String) {
    let answer = service.call(Method::GET, path).send().await;
    let text = String::from_utf8(answer.bytes.clone()).unwrap();
    (answer, text)
}

#[tokio::test]
async fn integration_the_return_pages_speak_every_language_and_load_nothing() {
    let service = Service::start().await;
    let mut seen = std::collections::HashSet::new();
    for name in ["done", "cancelled"] {
        for lang in ["gl", "en", "es", "pt", "fr", "de", "eo"] {
            let (answer, text) = page(&service, &format!("/subscription/{name}?lang={lang}")).await;
            assert_eq!(answer.status, StatusCode::OK);
            assert_eq!(
                answer.headers[header::CONTENT_TYPE],
                "text/html; charset=utf-8"
            );
            assert!(text.contains(&format!("<html lang=\"{lang}\">")));
            assert!(text.contains("prefers-color-scheme: dark"));
            for unwanted in ["{title}", "{body}", "{back}", "{lang}", "http", "<script"] {
                assert!(!text.contains(unwanted), "{lang}: {unwanted}");
            }
            assert!(seen.insert(text), "{name} in {lang} repeats another page");
        }
    }
}

#[tokio::test]
async fn integration_a_return_page_never_repeats_the_address() {
    let service = Service::start().await;
    let (_, english) = page(&service, "/subscription/done?lang=en").await;
    for odd in ["", "?lang=%3Cscript%3E", "?lang=xx", "?other=1"] {
        let (answer, text) = page(&service, &format!("/subscription/done{odd}")).await;
        assert_eq!((answer.status, &text), (StatusCode::OK, &english), "{odd}");
    }
}
