/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:49:19.997626
+ Revised: 	2026/12/24 12:40:15.554347
*/

//! Subscriptions the owner gives, beside those paid through Stripe.

use kartres_server::owner;
use kartres_server_accounts::{Clock, Username};
use serde_json::{Value, json};
use time::Duration;

use crate::subscriptions::checkout;
use crate::support::{Service, code};

fn nothing() -> Value {
    json!({"active": false, "until": null, "renews": false, "source": null})
}

#[tokio::test]
async fn integration_the_owner_grants_and_revokes() {
    let service = Service::with_stripe().await;
    let (token, _) = service.register("someone").await;
    let someone = Username::parse("someone").unwrap();
    let shown = || async { service.get("/v1/account", &token).await.body["subscription"].clone() };
    assert_eq!(shown().await, nothing());
    let said = owner::grant(&service.database, &someone, 30, service.clock.now())
        .await
        .unwrap();
    assert_eq!(said, "Granted until 2027-02-14 08:00 UTC.");
    let export = service.get("/v1/account/export", &token).await.body;
    assert_eq!(
        export["subscription"]["granted_until"],
        json!("2027-02-14T08:00:00Z")
    );
    let granted = shown().await;
    assert_eq!(
        (&granted["active"], &granted["source"]),
        (&json!(true), &json!("granted"))
    );
    assert_eq!(
        (&granted["renews"], &granted["until"]),
        (&json!(false), &json!("2027-02-14T08:00:00Z"))
    );
    let refused = checkout(&service, &token, "en").await;
    assert_eq!(code(&refused), "already_subscribed");
    service.clock.advance(Duration::days(30));
    assert_eq!(shown().await, nothing());
    owner::grant(&service.database, &someone, 1, service.clock.now())
        .await
        .unwrap();
    owner::revoke(&service.database, &someone, service.clock.now())
        .await
        .unwrap();
    assert_eq!(shown().await, nothing());
    let twice = owner::revoke(&service.database, &someone, service.clock.now()).await;
    assert!(twice.unwrap_err().contains("no granted"));
}

#[tokio::test]
async fn integration_a_paid_subscription_is_left_to_stripe() {
    let service = Service::with_stripe().await;
    let token = service.subscriber("someone").await;
    let someone = Username::parse("someone").unwrap();
    let now = service.clock.now();
    for refused in [
        owner::grant(&service.database, &someone, 30, now).await,
        owner::revoke(&service.database, &someone, now).await,
    ] {
        assert!(refused.unwrap_err().contains("Stripe"));
    }
    let nobody = Username::parse("nobody").unwrap();
    assert!(
        owner::grant(&service.database, &nobody, 30, now)
            .await
            .is_err()
    );
    let account = service.get("/v1/account", &token).await;
    assert_eq!(account.body["subscription"]["source"], "stripe");
    assert_eq!(service.rows("grants").await, 0);
}
