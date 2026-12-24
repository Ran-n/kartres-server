/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.000214
+ Revised: 	2026/12/24 14:00:50.057198
*/

//! The rate limits, through the routes.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::http::{Method, StatusCode, header};
use futures_util::future::join_all;
use kartres_server_accounts::{Crypto, CryptoError, CryptoFuture, Password, RecoveryCode, Token};
use time::Duration;

use crate::contract::given::Stuck;
use crate::support::{Answer, PASSWORD, Service, code, credentials};

#[tokio::test]
async fn integration_the_sixth_failed_sign_in_for_a_name_waits() {
    let service = Service::start().await;
    service.register("someone").await;
    for _ in 0..5 {
        assert_eq!(
            service.sign_in("someone", "not the password").await.status,
            StatusCode::UNAUTHORIZED
        );
    }
    let answer = service.sign_in("someone", PASSWORD).await;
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
    service.clock.advance(Duration::minutes(15));
    assert_eq!(
        service.sign_in("someone", PASSWORD).await.status,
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
    service.clock.advance(Duration::days(1));
    service.register("user5").await;
}

/// `POST path` with `username`'s credentials from `address`.
async fn post(service: &Service, path: &str, username: &str, address: &str) -> Answer {
    let call = service.call(Method::POST, path).from(address);
    call.json(credentials(username)).send().await
}

#[tokio::test]
async fn integration_the_addresses_of_one_ipv6_network_share_their_failures() {
    let service = Service::start().await;
    for host in 1..=20 {
        let address = format!("2001:db8:1:2::{host}");
        let answer = post(&service, "/v1/sessions", &format!("name{host}"), &address).await;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{address}");
    }
    let same = post(&service, "/v1/sessions", "someone", "2001:db8:1:2:9::1").await;
    assert_eq!(same.status, StatusCode::TOO_MANY_REQUESTS);
    let other = post(&service, "/v1/sessions", "someone", "2001:db8:1:3::1").await;
    assert_eq!(other.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn integration_what_is_not_a_name_counts_for_its_address_only() {
    let mut service = Service::start().await;
    let mut limits = None;
    service.restart(|state| limits = Some(state.limits.clone()));
    let nonsense = "x".repeat(10_000);
    for host in 1..=6 {
        let address = format!("203.0.113.{host}");
        let answer = post(&service, "/v1/sessions", &nonsense, &address).await;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{address}");
    }
    let limits = limits.unwrap();
    assert!(limits.failures_by_name.lock().unwrap().is_empty());
    assert_eq!(limits.failures_by_address.lock().unwrap().len(), 6);
}

#[tokio::test]
async fn integration_an_address_has_twenty_refused_registrations() {
    let service = Service::start().await;
    service.register("someone").await;
    for attempt in 0..20 {
        let (name, refusal) = if attempt % 2 == 0 {
            ("someone", "username_taken")
        } else {
            ("1x", "bad_username")
        };
        let answer = post(&service, "/v1/accounts", name, "203.0.113.1").await;
        assert_eq!(code(&answer), refusal, "attempt {attempt}");
    }
    let over = post(&service, "/v1/accounts", "another", "203.0.113.1").await;
    assert_eq!(
        (over.status, code(&over)),
        (StatusCode::TOO_MANY_REQUESTS, "too_many_attempts")
    );
    assert!(over.headers.contains_key(header::RETRY_AFTER));
    let elsewhere = post(&service, "/v1/accounts", "another", "198.51.100.2").await;
    assert_eq!(elsewhere.status, StatusCode::CREATED);
    service.clock.advance(Duration::minutes(15));
    service.register("one-more").await;
}

#[tokio::test]
async fn integration_a_taken_name_is_refused_before_the_password_is_hashed() {
    let mut service = Service::start().await;
    service.register("someone").await;
    service.restart(|state| state.crypto = Arc::new(Stuck(CryptoError::Busy)));
    let taken = post(&service, "/v1/accounts", "someone", "203.0.113.1").await;
    assert_eq!(code(&taken), "username_taken");
    let free = post(&service, "/v1/accounts", "another", "203.0.113.1").await;
    assert_eq!(code(&free), "busy");
}

/// Hashing that never ends, and counts how often it was asked for.
#[derive(Default)]
struct Endless(AtomicUsize);

impl Endless {
    fn never<'a, T: Send + 'a>(&'a self) -> CryptoFuture<'a, T> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(std::future::pending())
    }
}

impl Crypto for Endless {
    fn hash_password(&self, _: Password) -> CryptoFuture<'_, String> {
        self.never()
    }

    fn verify_password(&self, _: String, _: Option<String>) -> CryptoFuture<'_, bool> {
        self.never()
    }

    fn new_token(&self) -> Result<Token, CryptoError> {
        Ok(Token::from_bytes([9; 32]))
    }

    fn new_recovery_code(&self) -> Result<RecoveryCode, CryptoError> {
        Ok(RecoveryCode::from_bytes([9; 20]))
    }
}

/// `count` calls of `path` for `username` at once, all given up after a moment. Returns how many
/// answered before that, and with what.
async fn abandoned(service: &Service, path: &str, count: usize) -> Vec<StatusCode> {
    let each = |_| async {
        let call = post(service, path, "newcomer", "203.0.113.1");
        let given_up = std::time::Duration::from_secs(2);
        let answer = tokio::time::timeout(given_up, call).await;
        answer.ok().map(|answer| answer.status)
    };
    let answers = join_all((0..count).map(each)).await;
    answers.into_iter().flatten().collect()
}

#[tokio::test]
async fn integration_attempts_given_up_are_counted_and_a_burst_starts_no_more_than_the_limit() {
    let mut service = Service::start().await;
    for path in ["/v1/sessions", "/v1/accounts"] {
        let crypto = Arc::new(Endless::default());
        service.restart(|state| state.crypto = crypto.clone());
        let answers = abandoned(&service, path, 9).await;
        assert_eq!(crypto.0.load(Ordering::SeqCst), 5, "{path}");
        assert_eq!(answers, [StatusCode::SERVICE_UNAVAILABLE; 4], "{path}");
        let after = abandoned(&service, path, 1).await;
        assert_eq!(after, [StatusCode::TOO_MANY_REQUESTS], "{path}");
    }
}

#[tokio::test]
async fn integration_five_right_sign_ins_at_once_all_work_and_leave_nothing_counted() {
    let mut service = Service::start().await;
    service.register("someone").await;
    let mut limits = None;
    service.restart(|state| limits = Some(state.limits.clone()));
    for _ in 0..2 {
        let calls = (0..5).map(|_| service.sign_in("someone", PASSWORD));
        for answer in join_all(calls).await {
            assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.body);
        }
    }
    let limits = limits.unwrap();
    assert!(limits.failures_by_name.lock().unwrap().is_empty());
    assert!(limits.failures_by_address.lock().unwrap().is_empty());
}

#[tokio::test]
async fn integration_a_busy_server_counts_against_nobody() {
    let mut service = Service::start().await;
    service.restart(|state| state.crypto = Arc::new(Stuck(CryptoError::Busy)));
    for path in ["/v1/sessions", "/v1/accounts"] {
        for _ in 0..7 {
            let answer = post(&service, path, "newcomer", "203.0.113.1").await;
            assert_eq!(code(&answer), "busy", "{path}");
        }
    }
}
