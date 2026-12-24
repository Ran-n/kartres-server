/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:53.054532
+ Revised: 	2026/12/24 12:40:14.609258
*/

//! Registering, showing, changing the password of and deleting an account.

use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::support::{NEW_PASSWORD, PASSWORD, Service, code, credentials, token_of};

#[tokio::test]
async fn integration_registering_answers_a_token_a_recovery_code_and_the_account() {
    let service = Service::start().await;
    let answer = service
        .call(Method::POST, "/v1/accounts")
        .json(credentials("Some_One"))
        .send()
        .await;
    assert_eq!(answer.status, StatusCode::CREATED);
    assert_eq!(answer.body["token"].as_str().unwrap().len(), 43);
    assert_eq!(
        answer.body["recovery_code"]
            .as_str()
            .unwrap()
            .split('-')
            .count(),
        8
    );
    assert_eq!(answer.body["account"]["username"], "some_one");
}

#[tokio::test]
async fn integration_a_bad_name_a_weak_password_and_a_taken_name_are_refused() {
    let service = Service::start().await;
    let bad = json!({"username": "1x", "password": PASSWORD, "device_name": "Laptop"});
    let answer = service
        .call(Method::POST, "/v1/accounts")
        .json(bad)
        .send()
        .await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::UNPROCESSABLE_ENTITY, "bad_username")
    );
    let weak = json!({"username": "someone", "password": "short", "device_name": "Laptop"});
    let answer = service
        .call(Method::POST, "/v1/accounts")
        .json(weak)
        .send()
        .await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::UNPROCESSABLE_ENTITY, "weak_password")
    );
    service.register("someone").await;
    let answer = service
        .call(Method::POST, "/v1/accounts")
        .json(credentials("SOMEONE"))
        .send()
        .await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::CONFLICT, "username_taken")
    );
}

#[tokio::test]
async fn integration_two_registrations_of_one_name_at_once_give_one_account() {
    let service = Service::start().await;
    let first = service
        .call(Method::POST, "/v1/accounts")
        .json(credentials("someone"))
        .from("203.0.113.8")
        .send();
    let second = service
        .call(Method::POST, "/v1/accounts")
        .json(credentials("someone"))
        .from("203.0.113.9")
        .send();
    let (first, second) = tokio::join!(first, second);
    let mut statuses = [first.status, second.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::CONFLICT]);
    assert_eq!(service.rows("accounts").await, 1);
}

#[tokio::test]
async fn integration_registration_closes_at_the_account_limit() {
    let service = Service::with_max_accounts(1).await;
    service.register("someone").await;
    let answer = service
        .call(Method::POST, "/v1/accounts")
        .json(credentials("other"))
        .send()
        .await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::FORBIDDEN, "registration_closed")
    );
}

#[tokio::test]
async fn integration_the_account_is_shown_to_its_session() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let answer = service
        .call(Method::GET, "/v1/account")
        .token(&token)
        .send()
        .await;
    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.body["username"], "someone");
    assert!(answer.body["created_at"].is_string());
}

#[tokio::test]
async fn integration_changing_the_password_ends_the_other_sessions() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let other = token_of(&service.sign_in("someone", PASSWORD).await);
    let wrong = service.change_password(&token, "not the password").await;
    assert_eq!(code(&wrong), "wrong_credentials");
    let changed = service.change_password(&token, PASSWORD).await;
    assert_eq!(changed.status, StatusCode::NO_CONTENT);
    assert_eq!(
        code(&service.get("/v1/account", &other).await),
        "invalid_token"
    );
    assert_eq!(
        service.get("/v1/account", &token).await.status,
        StatusCode::OK
    );
    let old = service.sign_in("someone", PASSWORD).await;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);
    let new = service.sign_in("someone", NEW_PASSWORD).await;
    assert_eq!(new.status, StatusCode::CREATED);
}

#[tokio::test]
async fn integration_deleting_the_account_leaves_no_row() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    service.sign_in("someone", PASSWORD).await;
    let wrong = json!({"password": "not the password"});
    let answer = service
        .call(Method::DELETE, "/v1/account")
        .token(&token)
        .json(wrong)
        .send()
        .await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    let right = json!({"password": PASSWORD});
    let answer = service
        .call(Method::DELETE, "/v1/account")
        .token(&token)
        .json(right)
        .send()
        .await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert_eq!(
        (
            service.rows("accounts").await,
            service.rows("sessions").await
        ),
        (0, 0)
    );
}

#[tokio::test]
async fn integration_bodies_that_are_not_json_too_big_or_wrong_are_refused_in_the_error_shape() {
    let service = Service::start().await;
    let call = || service.call(Method::POST, "/v1/accounts");
    let answer = call().send().await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::UNSUPPORTED_MEDIA_TYPE, "not_json")
    );
    let answer = call().json(json!({"username": "someone"})).send().await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::BAD_REQUEST, "bad_request")
    );
    let big =
        json!({"username": "someone", "password": "x".repeat(17 * 1024), "device_name": "Laptop"});
    let answer = call().json(big).send().await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::PAYLOAD_TOO_LARGE, "too_large")
    );
    let answer = service.call(Method::GET, "/v1/nothing").send().await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::NOT_FOUND, "not_found")
    );
    let answer = service.call(Method::PATCH, "/v1/sessions").send().await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")
    );
}

#[tokio::test]
async fn integration_health_answers_while_the_database_does() {
    let service = Service::start().await;
    assert_eq!(
        service.call(Method::GET, "/healthz").send().await.status,
        StatusCode::OK
    );
}
