/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:53.569337
+ Revised: 	2026/12/24 12:40:14.972876
*/

//! What a golden file's `given` means: the state the service is in before the request.

use axum::http::Method;
use kartres_server::owner;
use kartres_server_accounts::{
    Clock, Crypto, CryptoError, CryptoFuture, Password, RecoveryCode, Token, Username,
};
use kartres_server_database::Database;
use serde_json::{Value, json};
use std::sync::Arc;

use crate::records::fill;
use crate::stripe::Mood;
use crate::subscriptions::checkout;
use crate::support::Service;

const PAYING: &str = "a subscription";
const THEN_DOWN: &str = "a subscription, then stripe down";

/// The service as `given` says, with the token and the recovery code of `someone`.
pub async fn service(given: &Value) -> (Service, String, String) {
    let given = given.as_str().unwrap_or("nothing");
    let mut service = match given {
        "stripe" | "stripe down" | "a customer" | PAYING | THEN_DOWN => {
            Service::with_stripe().await
        }
        "no room for accounts" => Service::with_max_accounts(1).await,
        _ => Service::start().await,
    };
    if matches!(given, PAYING | THEN_DOWN) {
        // The recovery code isn't asked for in those files.
        let token = service.subscriber("someone").await;
        if given == THEN_DOWN {
            service.stripe().mood(Mood::Failing);
        }
        return (service, token, String::new());
    }
    let (token, recovery) = service.register("someone").await;
    prepare(&mut service, given, &token).await;
    (service, token, recovery)
}

async fn prepare(service: &mut Service, given: &str, token: &str) {
    match given {
        "nothing" | "stripe" | "no room for accounts" => {}
        "stripe down" => service.stripe().mood(Mood::Failing),
        "a customer" => {
            checkout(service, token, "en").await;
        }
        "a grant" => {
            let someone = Username::parse("someone").unwrap();
            let now = service.clock.now();
            owner::grant(&service.database, &someone, 30, now)
                .await
                .unwrap();
        }
        "two records" => send_two(service, token).await,
        "a full log" => fill(service, 200_000).await,
        "five failed sign-ins" => {
            for _ in 0..5 {
                service.sign_in("someone", "not the password").await;
            }
        }
        "a busy server" => {
            service.restart(|state| state.crypto = Arc::new(Stuck(CryptoError::Busy)))
        }
        "a fault" => {
            let fault = CryptoError::Failed("made to fail".into());
            service.restart(|state| state.crypto = Arc::new(Stuck(fault)));
        }
        "no database" => {
            let nowhere = Database::connect("postgres://nobody@127.0.0.1:1/none").unwrap();
            service.restart(|state| state.accounts = Arc::new(nowhere));
        }
        _ => panic!("unknown given {given:?}"),
    }
}

async fn send_two(service: &Service, token: &str) {
    let call = service.call(Method::POST, "/v1/records").token(token);
    let records = json!({"records": [
        {"id": "0193f0a0-7c4e-7000-8000-000000000001", "at": 1_800_000_000, "event": {"kind": "started"}},
        {"id": "0193f0a0-7c4e-7000-8000-000000000002", "at": 1_800_000_060, "event": {"kind": "set", "reps": 8}},
    ]});
    call.json(records).send().await;
}

/// Hashing that always ends in one error.
pub struct Stuck(pub CryptoError);

impl Crypto for Stuck {
    fn hash_password(&self, _: Password) -> CryptoFuture<'_, String> {
        Box::pin(async { Err(self.0.clone()) })
    }

    fn verify_password(&self, _: String, _: Option<String>) -> CryptoFuture<'_, bool> {
        Box::pin(async { Err(self.0.clone()) })
    }

    fn new_token(&self) -> Result<Token, CryptoError> {
        Err(self.0.clone())
    }

    fn new_recovery_code(&self) -> Result<RecoveryCode, CryptoError> {
        Err(self.0.clone())
    }
}
