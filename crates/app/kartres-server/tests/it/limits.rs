/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.000214
+ Revised: 	2026/12/23 15:49:20.186379
*/

//! The rate limits, through the routes.

use axum::http::{Method, StatusCode, header};
use chrono::TimeDelta;

use crate::support::{PASSWORD, Service, code, credentials};

#[tokio::test]
async fn integration_the_sixth_failed_sign_in_for_a_name_waits() {
    let service = Service::start().await;
    service.register("ran").await;
    for _ in 0..5 {
        assert_eq!(
            service.sign_in("ran", "not the password").await.status,
            StatusCode::UNAUTHORIZED
        );
    }
    let answer = service.sign_in("ran", PASSWORD).await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::TOO_MANY_REQUESTS, "too_many_attempts")
    );
    assert!(
        answer.headers[header::RETRY_AFTER]
            .to_str()
            .unwrap()
            .parse::<u64>()
            .unwrap()
            > 0
    );
    service.clock.advance(TimeDelta::minutes(15));
    assert_eq!(
        service.sign_in("ran", PASSWORD).await.status,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn integration_an_address_has_twenty_failures() {
    let service = Service::start().await;
    for attempt in 0..20 {
        let body = serde_json::json!({"username": format!("name{attempt}"), "password": "x", "device_name": "d"});
        let answer = service
            .call(Method::POST, "/v1/sessions")
            .json(body)
            .send()
            .await;
        assert_eq!(
            answer.status,
            StatusCode::UNAUTHORIZED,
            "attempt {attempt}: {}",
            answer.body
        );
    }
    let answer = service.sign_in("someone", PASSWORD).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    let elsewhere = service
        .call(Method::POST, "/v1/sessions")
        .json(credentials("someone"))
        .from("198.51.100.2");
    assert_eq!(elsewhere.send().await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn integration_an_address_makes_five_accounts_a_day() {
    let service = Service::start().await;
    for index in 0..5 {
        service.register(&format!("user{index}")).await;
    }
    let answer = service
        .call(Method::POST, "/v1/accounts")
        .json(credentials("user5"))
        .send()
        .await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    service.clock.advance(TimeDelta::days(1));
    service.register("user5").await;
}
