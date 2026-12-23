/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.463889
+ Revised: 	2026/12/23 15:49:20.943579
*/

//! Signing in and out, the list of devices, and when a session ends.

use axum::http::{Method, StatusCode};
use chrono::TimeDelta;
use serde_json::json;
use sqlx::{Connection, PgConnection};

use crate::support::{PASSWORD, Service, code, token_of};

#[tokio::test]
async fn integration_a_wrong_password_and_an_unknown_name_answer_the_same() {
    let service = Service::start().await;
    service.register("ran").await;
    let wrong = service.sign_in("ran", "not the password").await;
    let unknown = service.sign_in("nobody", PASSWORD).await;
    let invalid = service.sign_in("1nvalid name", PASSWORD).await;
    for answer in [&wrong, &unknown, &invalid] {
        assert_eq!(
            (answer.status, code(answer)),
            (StatusCode::UNAUTHORIZED, "wrong_credentials")
        );
    }
    assert_eq!(wrong.body, unknown.body);
    let right = service.sign_in("RAN", PASSWORD).await;
    assert_eq!(right.status, StatusCode::CREATED);
    assert_eq!(right.body["account"]["username"], "ran");
    assert!(right.body.get("recovery_code").is_none());
}

#[tokio::test]
async fn integration_a_missing_or_unknown_bearer_is_refused() {
    let service = Service::start().await;
    let answer = service.call(Method::GET, "/v1/account").send().await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::UNAUTHORIZED, "missing_token")
    );
    let answer = service
        .call(Method::GET, "/v1/account")
        .token("not-a-token")
        .send()
        .await;
    assert_eq!(code(&answer), "invalid_token");
    let unknown = "A".repeat(43);
    assert_eq!(
        code(
            &service
                .call(Method::GET, "/v1/account")
                .token(&unknown)
                .send()
                .await
        ),
        "invalid_token"
    );
}

#[tokio::test]
async fn integration_a_session_ends_180_days_after_its_last_use() {
    let service = Service::start().await;
    let (token, _) = service.register("ran").await;
    service.clock.advance(TimeDelta::days(179));
    assert_eq!(
        service
            .call(Method::GET, "/v1/account")
            .token(&token)
            .send()
            .await
            .status,
        StatusCode::OK
    );
    service
        .clock
        .advance(TimeDelta::days(180) + TimeDelta::seconds(1));
    let answer = service
        .call(Method::GET, "/v1/account")
        .token(&token)
        .send()
        .await;
    assert_eq!(code(&answer), "invalid_token");
    assert_eq!(service.rows("sessions").await, 0);
}

#[tokio::test]
async fn integration_a_session_used_twice_in_a_day_is_written_once() {
    let service = Service::start().await;
    let (token, _) = service.register("ran").await;
    let last_used = || async {
        let mut connection = PgConnection::connect(&service.db.url).await.unwrap();
        let at: chrono::DateTime<chrono::Utc> =
            sqlx::query_scalar("SELECT last_used_at FROM sessions")
                .fetch_one(&mut connection)
                .await
                .unwrap();
        connection.close().await.unwrap();
        at
    };
    let created = last_used().await;
    service.clock.advance(TimeDelta::hours(2));
    service
        .call(Method::GET, "/v1/account")
        .token(&token)
        .send()
        .await;
    service.clock.advance(TimeDelta::hours(2));
    service
        .call(Method::GET, "/v1/account")
        .token(&token)
        .send()
        .await;
    assert_eq!(last_used().await, created);
    service.clock.advance(TimeDelta::days(1));
    service
        .call(Method::GET, "/v1/account")
        .token(&token)
        .send()
        .await;
    assert_eq!(
        last_used().await,
        created + TimeDelta::hours(4) + TimeDelta::days(1)
    );
}

#[tokio::test]
async fn integration_the_devices_are_listed_and_the_others_signed_out() {
    let service = Service::start().await;
    let (token, _) = service.register("ran").await;
    let body = json!({"username": "ran", "password": PASSWORD, "device_name": "Phone"});
    let phone = token_of(
        &service
            .call(Method::POST, "/v1/sessions")
            .json(body)
            .send()
            .await,
    );
    let list = service.get("/v1/sessions", &token).await;
    let seen: Vec<_> = list.body["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|each| (each["device_name"].clone(), each["current"].clone()))
        .collect();
    assert_eq!(
        seen,
        [
            (json!("Laptop"), json!(true)),
            (json!("Phone"), json!(false))
        ]
    );
    let answer = service
        .call(Method::DELETE, "/v1/sessions")
        .token(&token)
        .send()
        .await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert_eq!(
        code(&service.get("/v1/account", &phone).await),
        "invalid_token"
    );
    assert_eq!(service.rows("sessions").await, 1);
}

#[tokio::test]
async fn integration_signing_out_ends_only_this_session() {
    let service = Service::start().await;
    let (token, _) = service.register("ran").await;
    let other = service.sign_in("ran", PASSWORD).await.body["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let answer = service
        .call(Method::DELETE, "/v1/sessions/current")
        .token(&token)
        .send()
        .await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert_eq!(
        code(
            &service
                .call(Method::GET, "/v1/account")
                .token(&token)
                .send()
                .await
        ),
        "invalid_token"
    );
    assert_eq!(
        service
            .call(Method::GET, "/v1/account")
            .token(&other)
            .send()
            .await
            .status,
        StatusCode::OK
    );
}
