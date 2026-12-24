/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.598530
+ Revised: 	2026/12/24 12:40:17.455590
*/

//! Subscribing through a stand-in Stripe: the offer, checkout and the portal.

use axum::http::{Method, StatusCode};
use serde_json::json;
use time::Duration;

use crate::stripe::{Mood, PRICE};
use crate::support::{Answer, Service, code};

const CHECKOUT: &str = "POST /v1/checkout/sessions";

pub async fn checkout(service: &Service, token: &str, lang: &str) -> Answer {
    let call = service.call(Method::POST, "/v1/subscription/checkout");
    call.token(token).json(json!({"lang": lang})).send().await
}

async fn portal(service: &Service, token: &str) -> Answer {
    let call = service.call(Method::POST, "/v1/subscription/portal");
    call.token(token).send().await
}

#[tokio::test]
async fn integration_without_the_stripe_settings_subscribing_is_closed() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let offer = service
        .call(Method::GET, "/v1/subscription/offer")
        .send()
        .await;
    assert_eq!(
        (offer.status, offer.body),
        (StatusCode::OK, json!({"available": false}))
    );
    let webhook = service
        .call(Method::POST, "/v1/stripe/webhook")
        .send()
        .await;
    for answer in [
        checkout(&service, &token, "gl").await,
        portal(&service, &token).await,
        webhook,
    ] {
        assert_eq!(
            (answer.status, code(&answer)),
            (StatusCode::SERVICE_UNAVAILABLE, "subscriptions_closed")
        );
    }
}

#[tokio::test]
async fn integration_the_offer_is_stripes_price_asked_once_an_hour() {
    let service = Service::with_stripe().await;
    let offer = || service.call(Method::GET, "/v1/subscription/offer").send();
    let monthly = json!({"available": true, "amount": 299, "currency": "eur", "interval": "month"});
    assert_eq!(offer().await.body, monthly);
    service.stripe().inside().price["unit_amount"] = json!(399);
    assert_eq!(offer().await.body, monthly);
    assert_eq!(service.stripe().calls().len(), 1);
    service.clock.advance(Duration::hours(1));
    assert_eq!(offer().await.body["amount"], 399);
    service.stripe().mood(Mood::Failing);
    service.clock.advance(Duration::hours(1));
    assert_eq!(
        offer().await.body["amount"],
        399,
        "the last known price stays"
    );
    service.stripe().mood(Mood::Up);
    service.stripe().inside().price["active"] = json!(false);
    service.clock.advance(Duration::minutes(1));
    assert_eq!(offer().await.body, json!({"available": false}));
}

#[tokio::test]
async fn integration_an_offer_stripe_never_answered_is_not_asked_by_every_visitor() {
    let service = Service::with_stripe().await;
    service.stripe().mood(Mood::Failing);
    for _ in 0..3 {
        let answer = service
            .call(Method::GET, "/v1/subscription/offer")
            .send()
            .await;
        assert_eq!(
            (answer.status, code(&answer)),
            (StatusCode::SERVICE_UNAVAILABLE, "payments_unavailable")
        );
    }
    assert_eq!(service.stripe().calls().len(), 1);
}

#[tokio::test]
async fn integration_a_checkout_names_the_account_and_nothing_personal() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("secretive").await;
    let account = service.account_id().await.0.to_string();
    let answer = checkout(&service, &token, "gl").await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert!(
        answer.body["url"]
            .as_str()
            .unwrap()
            .starts_with("https://checkout.")
    );
    let sent = service.stripe().last(CHECKOUT);
    let expected = [
        ("mode", "subscription"),
        ("customer", "cus_1"),
        ("client_reference_id", account.as_str()),
        ("metadata[account]", &account),
        ("subscription_data[metadata][account]", &account),
        ("line_items[0][price]", PRICE),
        ("line_items[0][quantity]", "1"),
        ("locale", "auto"),
        (
            "success_url",
            "https://api.example.org/subscription/done?lang=gl",
        ),
        (
            "cancel_url",
            "https://api.example.org/subscription/cancelled?lang=gl",
        ),
    ];
    assert_eq!(sent.len(), expected.len());
    for (name, value) in expected {
        assert_eq!(sent.get(name).map(String::as_str), Some(value), "{name}");
    }
    let customer = service.stripe().last("POST /v1/customers");
    assert_eq!(
        customer.into_iter().collect::<Vec<_>>(),
        [("metadata[account]".into(), account)]
    );
}

#[tokio::test]
async fn integration_a_second_checkout_keeps_the_customer_and_closes_the_first_page() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("someone").await;
    checkout(&service, &token, "fr").await;
    assert_eq!(service.stripe().last(CHECKOUT)["locale"], "fr");
    checkout(&service, &token, "xx").await;
    let sent = service.stripe().last(CHECKOUT);
    assert!(sent["success_url"].ends_with("lang=en"));
    let inside = service.stripe().inside();
    assert_eq!(inside.customers.len(), 1);
    let states: Vec<_> = inside
        .checkouts
        .iter()
        .map(|each| each["status"].clone())
        .collect();
    assert_eq!(states, ["expired", "open"]);
}

#[tokio::test]
async fn integration_whoever_paid_is_not_sold_another_even_before_the_news_comes() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("someone").await;
    checkout(&service, &token, "en").await;
    service.stripe().subscribe("cus_1", service.in_days(30));
    let again = checkout(&service, &token, "en").await;
    assert_eq!(
        (again.status, code(&again)),
        (StatusCode::CONFLICT, "already_subscribed")
    );
    let account = service.get("/v1/account", &token).await;
    assert_eq!(account.body["subscription"]["active"], true);
}

#[tokio::test]
async fn integration_a_customer_deleted_in_stripe_is_replaced() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("someone").await;
    checkout(&service, &token, "en").await;
    service.stripe().inside().customers.clear();
    let lost = portal(&service, &token).await;
    assert_eq!(code(&lost), "not_subscribed");
    checkout(&service, &token, "en").await;
    service.stripe().inside().customers.clear();
    let again = checkout(&service, &token, "en").await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(service.stripe().inside().customers.len(), 1);
    assert_eq!(service.rows("stripe_customers").await, 1);
}

#[tokio::test]
async fn integration_the_portal_is_for_accounts_that_have_a_customer() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("someone").await;
    let none = portal(&service, &token).await;
    assert_eq!(
        (none.status, code(&none)),
        (StatusCode::CONFLICT, "not_subscribed")
    );
    checkout(&service, &token, "en").await;
    let open = portal(&service, &token).await;
    assert_eq!(open.status, StatusCode::OK);
    assert!(
        open.body["url"]
            .as_str()
            .unwrap()
            .starts_with("https://billing.")
    );
    assert_eq!(
        service.stripe().last("POST /v1/billing_portal/sessions")["customer"],
        "cus_1"
    );
}

#[tokio::test]
async fn integration_a_stripe_that_fails_or_hangs_answers_503() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("someone").await;
    for mood in [Mood::Failing, Mood::Hanging] {
        service.stripe().mood(mood);
        let answer = checkout(&service, &token, "en").await;
        assert_eq!(
            (answer.status, code(&answer)),
            (StatusCode::SERVICE_UNAVAILABLE, "payments_unavailable"),
            "{mood:?}"
        );
    }
    assert_eq!(service.rows("stripe_customers").await, 0);
}

#[tokio::test]
async fn integration_an_account_opens_twenty_payment_pages_an_hour() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("someone").await;
    for _ in 0..20 {
        assert_eq!(portal(&service, &token).await.status, StatusCode::CONFLICT);
    }
    let over = checkout(&service, &token, "en").await;
    assert_eq!(
        (over.status, code(&over)),
        (StatusCode::TOO_MANY_REQUESTS, "too_many_attempts")
    );
    service.clock.advance(Duration::hours(1));
    assert_eq!(
        checkout(&service, &token, "en").await.status,
        StatusCode::OK
    );
}
