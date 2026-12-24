/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.748691
+ Revised: 	2026/12/24 14:00:50.483307
*/

//! Stripe's webhook: forged and repeated calls, events out of order, and Stripe not answering.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::body::Body;
use axum::http::{Method, StatusCode};
use futures_util::future::join_all;
use http_body_util::{BodyExt, Full};
use kartres_server_accounts::Clock;
use kartres_server_api_shared::LARGE_EVENTS;
use serde_json::{Value, json};
use time::Duration;

use crate::stripe::{Mood, WEBHOOK_SECRET, event, signature};
use crate::subscriptions::checkout;
use crate::support::{Service, code, stalled};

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
    let (token, _) = service.register("someone").await;
    checkout(&service, &token, "en").await;
    service.stripe().subscribe("cus_1", service.in_days(30));
    let completed = event(
        "checkout.session.completed",
        &json!({"id": "cs_1", "customer": "cus_1"}),
    );
    assert_eq!(service.webhook(&completed).await.status, StatusCode::OK);
    let expected = json!({"active": true, "until": "2027-02-14T08:00:00Z", "renews": true, "source": "stripe"});
    assert_eq!(shown(&service, &token).await, expected);
    let signed_in = service.sign_in("someone", crate::support::PASSWORD).await;
    assert_eq!(signed_in.body["account"]["subscription"], expected);
}

#[tokio::test]
async fn integration_a_forged_old_or_changed_call_changes_nothing() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("someone").await;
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
    let (token, _) = service.register("someone").await;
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
    let token = service.subscriber("someone").await;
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
    let token = service.subscriber("someone").await;
    for (status, active) in [("past_due", true), ("unpaid", false), ("active", true)] {
        service.stripe().change("sub_3", "status", json!(status));
        service.webhook(&event(UPDATED, &about("cus_1"))).await;
        assert_eq!(shown(&service, &token).await["active"], active, "{status}");
    }
}

#[tokio::test]
async fn integration_events_about_nothing_here_are_taken_and_dropped() {
    let service = Service::with_stripe().await;
    service.register("someone").await;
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
    let huge = service.webhook(&"x".repeat(256 * 1024 + 1)).await;
    assert_eq!(
        (huge.status, code(&huge)),
        (StatusCode::PAYLOAD_TOO_LARGE, "too_large")
    );
    assert_eq!(service.stripe().calls().len(), 0);
}

#[tokio::test]
async fn integration_an_event_is_wanted_again_when_stripe_does_not_answer() {
    let service = Service::with_stripe().await;
    let token = service.subscriber("someone").await;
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

/// Calls the webhook with `signature`; answers the error code and whether the body was read.
async fn refused(service: &Service, signature: Option<&str>) -> (StatusCode, String, bool) {
    let read = Arc::new(AtomicBool::new(false));
    let seen = read.clone();
    let body = Full::from("{}").map_frame(move |frame| {
        seen.store(true, Ordering::SeqCst);
        frame
    });
    let mut call = service.call(Method::POST, "/v1/stripe/webhook");
    if let Some(signature) = signature {
        call = call.header("stripe-signature", signature);
    }
    let answer = call.raw(Body::new(body)).send().await;
    let said = code(&answer).to_owned();
    (answer.status, said, read.load(Ordering::SeqCst))
}

#[tokio::test]
async fn integration_what_needs_no_body_is_refused_before_reading_it() {
    let mut service = Service::with_stripe().await;
    let bad = |read| (StatusCode::BAD_REQUEST, "bad_signature".to_owned(), read);
    assert_eq!(refused(&service, None).await, bad(false));
    assert_eq!(refused(&service, Some("t=1,v1=00")).await, bad(true));
    service.without_stripe();
    let closed = (
        StatusCode::SERVICE_UNAVAILABLE,
        "subscriptions_closed".to_owned(),
        false,
    );
    assert_eq!(refused(&service, Some("t=1,v1=00")).await, closed);
}

#[tokio::test]
async fn integration_only_a_few_large_events_are_held_at_once() {
    let mut service = Service::with_stripe().await;
    let mut billing = None;
    service.restart(|state| billing = state.billing.clone());
    let billing = billing.unwrap();
    let small = event("invoice.paid", &about("cus_1"));
    let large = event("invoice.paid", &json!({"filler": "x".repeat(100 * 1024)}));
    assert_eq!(service.webhook(&large).await.status, StatusCode::OK);
    let rooms: Vec<_> = (0..LARGE_EVENTS)
        .map(|_| billing.room_for_large_event().unwrap())
        .collect();
    let answer = service.webhook(&large).await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::SERVICE_UNAVAILABLE, "busy")
    );
    assert_eq!(service.webhook(&small).await.status, StatusCode::OK);
    drop(rooms);
    assert_eq!(service.webhook(&large).await.status, StatusCode::OK);
}

#[tokio::test]
async fn integration_slow_callers_lose_their_places_for_large_events() {
    let mut service = Service::with_stripe().await;
    let mut billing = None;
    service.restart(|state| billing = state.billing.clone());
    let billing = billing.unwrap();
    let slow = |_| {
        let call = service.call(Method::POST, "/v1/stripe/webhook");
        let call = call.header("stripe-signature", "t=1,v1=00");
        call.raw(stalled()).send()
    };
    let calls = join_all((0..LARGE_EVENTS).map(slow));
    let full = async {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        assert!(billing.room_for_large_event().is_err());
    };
    let (answers, ()) = tokio::join!(calls, full);
    for answer in answers {
        assert_eq!(
            (answer.status, code(&answer)),
            (StatusCode::SERVICE_UNAVAILABLE, "busy")
        );
    }
    assert!(billing.room_for_large_event().is_ok());
}
