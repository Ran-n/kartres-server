/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:53.688768
+ Revised: 	2026/12/24 14:00:49.870965
*/

//! Deleting an account that pays: Stripe first, and nothing at all when Stripe can't be reached.

use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::stripe::{Mood, event};
use crate::subscriptions::checkout;
use crate::support::{Answer, PASSWORD, Service, code};

async fn delete(service: &Service, token: &str) -> Answer {
    let call = service.call(Method::DELETE, "/v1/account").token(token);
    call.json(json!({"password": PASSWORD})).send().await
}

/// Nothing of any account is left.
async fn assert_empty(service: &Service) {
    for table in [
        "accounts",
        "sessions",
        "preferences",
        "records",
        "stripe_customers",
        "stripe_subscriptions",
        "grants",
    ] {
        assert_eq!(service.rows(table).await, 0, "{table}");
    }
}

#[tokio::test]
async fn integration_deleting_a_subscriber_cancels_at_stripe_first() {
    let service = Service::with_stripe().await;
    let token = service.subscriber("someone").await;
    let answer = delete(&service, &token).await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    let calls = service.stripe().calls();
    assert!(
        calls.contains(&"DELETE /v1/subscriptions/sub_3".to_owned()),
        "{calls:?}"
    );
    assert_eq!(calls.last().unwrap(), "DELETE /v1/customers/cus_1");
    assert_eq!(
        service.stripe().inside().subscriptions[0]["status"],
        "canceled"
    );
    assert_empty(&service).await;
    let late = event(
        "customer.subscription.deleted",
        &json!({"customer": "cus_1"}),
    );
    assert_eq!(service.webhook(&late).await.status, StatusCode::OK);
}

#[tokio::test]
async fn integration_a_wrong_password_never_reaches_stripe() {
    let service = Service::with_stripe().await;
    let token = service.subscriber("someone").await;
    let before = service.stripe().calls().len();
    let call = service.call(Method::DELETE, "/v1/account").token(&token);
    let answer = call
        .json(json!({"password": "not the password"}))
        .send()
        .await;
    assert_eq!(code(&answer), "wrong_credentials");
    assert_eq!(service.stripe().calls().len(), before);
}

#[tokio::test]
async fn integration_with_stripe_down_nothing_is_deleted() {
    let mut service = Service::with_stripe().await;
    let token = service.subscriber("someone").await;
    for mood in [Mood::Failing, Mood::Hanging] {
        service.stripe().mood(mood);
        assert_kept(&service, &token).await;
    }
    service.stripe.as_mut().unwrap().stop().await;
    assert_kept(&service, &token).await;
}

async fn assert_kept(service: &Service, token: &str) {
    let answer = delete(service, token).await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::SERVICE_UNAVAILABLE, "payments_unavailable")
    );
    let account = service.get("/v1/account", token).await;
    assert_eq!(account.body["subscription"]["active"], true);
}

#[tokio::test]
async fn integration_a_half_done_deletion_can_be_repeated() {
    let service = Service::with_stripe().await;
    let token = service.subscriber("someone").await;
    // As if the database had failed after Stripe was done.
    service
        .stripe()
        .change("sub_3", "status", json!("canceled"));
    service.stripe().inside().customers.clear();
    assert_eq!(
        delete(&service, &token).await.status,
        StatusCode::NO_CONTENT
    );
    assert_empty(&service).await;
}

#[tokio::test]
async fn integration_an_account_without_a_customer_is_deleted_whatever_stripe_does() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("someone").await;
    service.stripe().mood(Mood::Failing);
    assert_eq!(
        delete(&service, &token).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(service.stripe().calls().is_empty());
}

#[tokio::test]
async fn integration_a_customer_who_never_paid_is_deleted_at_stripe_too() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("someone").await;
    checkout(&service, &token, "en").await;
    assert_eq!(
        delete(&service, &token).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(service.stripe().inside().customers.is_empty());
}

#[tokio::test]
async fn integration_a_server_that_lost_its_stripe_settings_keeps_who_still_pays() {
    let mut service = Service::with_stripe().await;
    let token = service.subscriber("someone").await;
    service.without_stripe();
    let answer = delete(&service, &token).await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::SERVICE_UNAVAILABLE, "payments_unavailable")
    );
    assert_eq!(service.rows("accounts").await, 1);
}

#[tokio::test]
async fn integration_a_server_that_lost_its_stripe_settings_keeps_who_has_a_customer_there() {
    let mut service = Service::with_stripe().await;
    let (token, _) = service.register("someone").await;
    checkout(&service, &token, "en").await;
    service.without_stripe();
    let answer = delete(&service, &token).await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::SERVICE_UNAVAILABLE, "payments_unavailable")
    );
    assert_eq!(service.rows("accounts").await, 1);
}
