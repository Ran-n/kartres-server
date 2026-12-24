/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.355253
+ Revised: 	2026/12/24 12:40:16.990338
*/

//! Getting back in with the recovery code.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::support::{PASSWORD, Service, code};

fn recover(username: &str, code: &str) -> Value {
    json!({"username": username, "recovery_code": code, "new_password": "the new password", "device_name": "Laptop"})
}

#[tokio::test]
async fn integration_recovery_gives_a_new_code_and_ends_every_other_session() {
    let service = Service::start().await;
    let (token, recovery) = service.register("someone").await;
    let typed = recovery.to_lowercase().replace('-', "");
    let answer = service
        .call(Method::POST, "/v1/accounts/recover")
        .json(recover("someone", &typed))
        .send()
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    let new_code = answer.body["recovery_code"].as_str().unwrap();
    assert_ne!(new_code, recovery);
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
    assert_eq!(service.rows("sessions").await, 1);
    assert_eq!(
        service.sign_in("someone", PASSWORD).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        service.sign_in("someone", "the new password").await.status,
        StatusCode::CREATED
    );
    let again = service
        .call(Method::POST, "/v1/accounts/recover")
        .json(recover("someone", &recovery))
        .send()
        .await;
    assert_eq!(
        (again.status, code(&again)),
        (StatusCode::UNAUTHORIZED, "wrong_credentials")
    );
}

#[tokio::test]
async fn integration_a_wrong_code_or_an_unknown_name_is_refused_alike() {
    let service = Service::start().await;
    let (_, recovery) = service.register("someone").await;
    let wrong = recover("someone", "AAAA-AAAA-AAAA-AAAA-AAAA-AAAA-AAAA-AAAA");
    let unknown = recover("nobody", &recovery);
    let garbled = recover("someone", "not a code");
    for body in [wrong, unknown, garbled] {
        let answer = service
            .call(Method::POST, "/v1/accounts/recover")
            .json(body)
            .send()
            .await;
        assert_eq!(
            (answer.status, code(&answer)),
            (StatusCode::UNAUTHORIZED, "wrong_credentials")
        );
    }
}
