/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.668385
+ Revised: 	2026/12/24 14:00:50.293501
*/

//! The service as the tests run it, on a scratch database and a clock that stands still.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use kartres_server::{Setup, server};
use kartres_server_accounts::{AccountId, Clock};
use kartres_server_api_shared::AppState;
use kartres_server_database::Database;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use time::{Duration, OffsetDateTime};

use crate::stripe::{FakeStripe, WEBHOOK_SECRET, event, signature};
use crate::subscriptions::checkout;

mod call;
mod scratch;

pub use call::{Answer, Call, answer, code, stalled};
pub use scratch::{FakeClock, ScratchDb};

/// The service on a scratch database.
pub struct Service {
    pub db: ScratchDb,
    pub database: Database,
    pub clock: Arc<FakeClock>,
    pub stripe: Option<FakeStripe>,
    router: Router,
}

impl Service {
    pub async fn start() -> Self {
        Self::build(1_000, None).await
    }

    pub async fn with_max_accounts(max_accounts: i64) -> Self {
        Self::build(max_accounts, None).await
    }

    /// The service with Stripe's settings, on a stand-in for Stripe.
    pub async fn with_stripe() -> Self {
        Self::build(1_000, Some(FakeStripe::start().await)).await
    }

    async fn build(max_accounts: i64, stripe: Option<FakeStripe>) -> Self {
        let db = ScratchDb::new().await;
        let database = Database::connect(&db.url).unwrap();
        database.migrate().await.unwrap();
        let start = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let clock = Arc::new(FakeClock(Mutex::new(start)));
        let setup = Setup {
            max_accounts,
            clock: clock.clone(),
            billing: stripe.as_ref().map(FakeStripe::settings),
        };
        let state = kartres_server::state(database.clone(), setup).unwrap();
        Self {
            db,
            database,
            clock,
            stripe,
            router: server::router(state),
        }
    }

    /// The same service as if it had been started again with another part in place.
    pub fn restart(&mut self, change: impl FnOnce(&mut AppState)) {
        let setup = Setup {
            max_accounts: 1_000,
            clock: self.clock.clone(),
            billing: self.stripe.as_ref().map(FakeStripe::settings),
        };
        let mut state = kartres_server::state(self.database.clone(), setup).unwrap();
        change(&mut state);
        self.router = server::router(state);
    }

    /// Restarts the service without Stripe's settings.
    pub fn without_stripe(&mut self) {
        self.restart(|state| state.billing = None);
    }

    pub fn stripe(&self) -> &FakeStripe {
        self.stripe.as_ref().expect("a service with Stripe")
    }

    /// The Unix time `days` from now on the service's clock.
    pub fn in_days(&self, days: i64) -> i64 {
        (self.clock.now() + Duration::days(days)).unix_timestamp()
    }

    /// Registers the first account and pays: customer `cus_1`, subscription `sub_3`, for 30 days.
    pub async fn subscriber(&self, username: &str) -> String {
        let (token, _) = self.register(username).await;
        let answer = checkout(self, &token, "en").await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        self.stripe().subscribe("cus_1", self.in_days(30));
        let created = event(
            "customer.subscription.created",
            &json!({"customer": "cus_1"}),
        );
        assert_eq!(self.webhook(&created).await.status, StatusCode::OK);
        token
    }

    /// A webhook call signed as Stripe signs it.
    pub async fn webhook(&self, body: &str) -> Answer {
        let now = self.clock.now().unix_timestamp();
        self.signed(body, &signature(WEBHOOK_SECRET, body, now))
            .await
    }

    /// A webhook call with `header` as its signature.
    pub async fn signed(&self, body: &str, header: &str) -> Answer {
        let call = self.call(Method::POST, "/v1/stripe/webhook");
        let call = call.header("stripe-signature", header);
        call.text("application/json", body.to_owned()).send().await
    }

    /// The only account's id.
    pub async fn account_id(&self) -> AccountId {
        let mut connection = PgConnection::connect(&self.db.url).await.unwrap();
        let id = sqlx::query_scalar("SELECT id FROM accounts")
            .fetch_one(&mut connection)
            .await
            .unwrap();
        connection.close().await.unwrap();
        AccountId(id)
    }

    /// A request to `path`, from the address `203.0.113.1` unless [`Call::from`] says otherwise.
    pub fn call(&self, method: Method, path: &str) -> Call<'_> {
        let request = Request::builder().method(method).uri(path);
        Call {
            router: &self.router,
            request,
            body: Body::empty(),
            address: "203.0.113.1".into(),
        }
    }

    /// `GET path` as the session `token`.
    pub async fn get(&self, path: &str, token: &str) -> Answer {
        self.call(Method::GET, path).token(token).send().await
    }

    /// Changes the password of the session `token`'s account.
    pub async fn change_password(&self, token: &str, current: &str) -> Answer {
        let body = json!({"current_password": current, "new_password": NEW_PASSWORD});
        let call = self.call(Method::PUT, "/v1/account/password");
        call.token(token).json(body).send().await
    }

    /// Registers `username` with a good password; returns the token and the recovery code.
    pub async fn register(&self, username: &str) -> (String, String) {
        let answer = self
            .call(Method::POST, "/v1/accounts")
            .json(credentials(username))
            .send()
            .await;
        assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.body);
        let text = |key: &str| answer.body[key].as_str().unwrap().to_owned();
        (text("token"), text("recovery_code"))
    }

    pub async fn sign_in(&self, username: &str, password: &str) -> Answer {
        let body = json!({"username": username, "password": password, "device_name": "Laptop"});
        self.call(Method::POST, "/v1/sessions")
            .json(body)
            .send()
            .await
    }

    /// How many rows `table` holds.
    pub async fn rows(&self, table: &str) -> i64 {
        let mut connection = PgConnection::connect(&self.db.url).await.unwrap();
        let sql = format!("SELECT count(*) FROM {table}");
        let count = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_one(&mut connection)
            .await
            .unwrap();
        connection.close().await.unwrap();
        count
    }
}

pub const PASSWORD: &str = "correct horse battery";
pub const NEW_PASSWORD: &str = "a brand new password";

/// The token a sign-in answered with.
pub fn token_of(answer: &Answer) -> String {
    answer.body["token"].as_str().unwrap().to_owned()
}

pub fn credentials(username: &str) -> Value {
    json!({"username": username, "password": PASSWORD, "device_name": "Laptop"})
}
