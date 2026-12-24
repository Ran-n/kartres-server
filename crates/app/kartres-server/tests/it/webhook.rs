/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.748691
+ Revised: 	2026/12/24 03:25:06.375260
*/

//! Stripe's webhook: forged and repeated calls, events out of order, and Stripe not answering.

use axum::http::StatusCode;
use kartres_server_accounts::Clock;
use serde_json::{Value, json};
use time::Duration;

use crate::stripe::{Mood, WEBHOOK_SECRET, event, signature};
use crate::subscriptions::checkout;
use crate::support::{Service, code};

const UPDATED: &str = "customer.subscription.updated";

async fn shown(service: &Service, token: &str) -> Value {
    service.get("/v1/account", token).await.body["subscription"].clone()
}

fn about(customer: &str) -> Value {
    json!({"id": "sub_any", "customer": customer})
}

#[tokio::test]
async fn integration_paying_shows_in_the_account_everywhere() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("ran").await;
    checkout(&service, &token, "en").await;
    service.stripe().subscribe("cus_1", service.in_days(30));
    let completed = event(
        "checkout.session.completed",
        &json!({"id": "cs_1", "customer": "cus_1"}),
    );
    assert_eq!(service.webhook(&completed).await.status, StatusCode::OK);
    let expected = json!({"active": true, "until": "2027-02-14T08:00:00Z", "renews": true, "source": "stripe"});
    assert_eq!(shown(&service, &token).await, expected);
    let signed_in = service.sign_in("ran", crate::support::PASSWORD).await;
    assert_eq!(signed_in.body["account"]["subscription"], expected);
}

#[tokio::test]
async fn integration_a_forged_old_or_changed_call_changes_nothing() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("ran").await;
    checkout(&service, &token, "en").await;
    service.stripe().subscribe("cus_1", service.in_days(30));
    let body = event(UPDATED, &about("cus_1"));
    let now = service.clock.now().unix_timestamp();
    let headers = [
        String::new(),
        signature("another secret", &body, now),
        signature(WEBHOOK_SECRET, &body, now - 301),
        signature(WEBHOOK_SECRET, "{}", now),
    ];
    let before = service.stripe().calls().len();
    for header in headers {
        let answer = service.signed(&body, &header).await;
        assert_eq!(
            (answer.status, code(&answer)),
            (StatusCode::BAD_REQUEST, "bad_signature")
        );
    }
    assert_eq!(service.stripe().calls().len(), before, "Stripe was asked");
    assert_eq!(shown(&service, &token).await["active"], false);
}

#[tokio::test]
async fn integration_repeated_and_late_events_end_in_stripes_present_state() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("ran").await;
    checkout(&service, &token, "en").await;
    let old = service.stripe().subscribe("cus_1", service.in_days(30));
    let created = event("customer.subscription.created", &about("cus_1"));
    service.webhook(&created).await;
    let first = shown(&service, &token).await;
    service.webhook(&created).await;
    assert_eq!(shown(&service, &token).await, first);
    // Cancelled and subscribed anew; the news of the end comes last, and the `created` once more.
    service.stripe().change(&old, "status", json!("canceled"));
    service.stripe().subscribe("cus_1", service.in_days(31));
    for kind in ["created", "deleted", "created"] {
        let late = event(
            &format!("customer.subscription.{kind}"),
            &json!({"id": old, "customer": "cus_1"}),
        );
        assert_eq!(service.webhook(&late).await.status, StatusCode::OK);
        let now = shown(&service, &token).await;
        assert_eq!(
            (&now["active"], &now["until"]),
            (&json!(true), &json!("2027-02-15T08:00:00Z"))
        );
    }
    assert_eq!(service.rows("stripe_subscriptions").await, 1);
}

#[tokio::test]
async fn integration_a_cancelled_subscription_lasts_to_the_end_of_its_period() {
    let service = Service::with_stripe().await;
    let token = service.subscriber("ran").await;
    service
        .stripe()
        .change("sub_3", "cancel_at_period_end", json!(true));
    service.webhook(&event(UPDATED, &about("cus_1"))).await;
    let ending = shown(&service, &token).await;
    assert_eq!(
        (&ending["active"], &ending["renews"]),
        (&json!(true), &json!(false))
    );
    service.clock.advance(Duration::days(30));
    assert_eq!(shown(&service, &token).await["active"], false);
    service
        .stripe()
        .change("sub_3", "status", json!("canceled"));
    let deleted = event("customer.subscription.deleted", &about("cus_1"));
    assert_eq!(service.webhook(&deleted).await.status, StatusCode::OK);
    assert_eq!(service.rows("stripe_subscriptions").await, 0);
    assert_eq!(service.rows("stripe_customers").await, 1);
}

#[tokio::test]
async fn integration_a_failed_card_keeps_the_subscription_until_stripe_gives_up() {
    let service = Service::with_stripe().await;
    let token = service.subscriber("ran").await;
    for (status, active) in [("past_due", true), ("unpaid", false), ("active", true)] {
        service.stripe().change("sub_3", "status", json!(status));
        service.webhook(&event(UPDATED, &about("cus_1"))).await;
        assert_eq!(shown(&service, &token).await["active"], active, "{status}");
    }
}

#[tokio::test]
async fn integration_events_about_nothing_here_are_taken_and_dropped() {
    let service = Service::with_stripe().await;
    service.register("ran").await;
    let bodies = [
        event("invoice.paid", &about("cus_1")),
        event(UPDATED, &about("cus_of_another_shop")),
        event("checkout.session.completed", &json!({"customer": null})),
    ];
    for body in bodies {
        assert_eq!(service.webhook(&body).await.status, StatusCode::OK);
    }
    let nonsense = service.webhook("not an event").await;
    assert_eq!(
        (nonsense.status, code(&nonsense)),
        (StatusCode::BAD_REQUEST, "bad_request")
    );
    let huge = service.webhook(&"x".repeat(1024 * 1024 + 1)).await;
    assert_eq!(
        (huge.status, code(&huge)),
        (StatusCode::PAYLOAD_TOO_LARGE, "too_large")
    );
    assert_eq!(service.stripe().calls().len(), 0);
}

#[tokio::test]
async fn integration_an_event_is_wanted_again_when_stripe_does_not_answer() {
    let service = Service::with_stripe().await;
    let token = service.subscriber("ran").await;
    service
        .stripe()
        .change("sub_3", "status", json!("canceled"));
    service.stripe().mood(Mood::Failing);
    let deleted = event("customer.subscription.deleted", &about("cus_1"));
    let answer = service.webhook(&deleted).await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::SERVICE_UNAVAILABLE, "payments_unavailable")
    );
    assert_eq!(shown(&service, &token).await["active"], true);
    service.stripe().mood(Mood::Up);
    assert_eq!(service.webhook(&deleted).await.status, StatusCode::OK);
    assert_eq!(shown(&service, &token).await["active"], false);
}
