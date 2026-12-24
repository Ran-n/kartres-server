/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:53.776181
+ Revised: 	2026/12/24 14:00:49.957343
*/

//! The download of everything held about an account.

use std::sync::Arc;

use axum::http::{Method, StatusCode, header};
use kartres_server_accounts::{AccountId, AccountStore, StoreError, StoreFuture};
use kartres_server_database::Database;
use kartres_server_records::{Appended, Page, Record, RecordStore};
use serde_json::{Value, json};

use crate::records::fill;
use crate::support::{PASSWORD, Service, code};

#[tokio::test]
async fn integration_an_export_holds_everything_but_secrets() {
    let service = Service::with_stripe().await;
    let token = service.subscriber("someone").await;
    service.sign_in("someone", PASSWORD).await;
    let save = service.call(Method::PUT, "/v1/preferences").token(&token);
    save.header("if-match", "0")
        .json(json!({"theme": "dark"}))
        .send()
        .await;
    let record =
        json!({"id": "0193f0a0-7c4e-7000-8000-000000000001", "at": 7, "event": {"kind": "set"}});
    let send = service.call(Method::POST, "/v1/records").token(&token);
    send.json(json!({"records": [record]})).send().await;
    let answer = service.get("/v1/account/export", &token).await;
    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(
        answer.headers[header::CONTENT_DISPOSITION],
        "attachment; filename=\"kartres-export.json\""
    );
    let body = &answer.body;
    assert_eq!(
        body["account"],
        service.get("/v1/account", &token).await.body
    );
    assert_eq!(
        body["sessions"],
        service.get("/v1/sessions", &token).await.body["sessions"]
    );
    assert_eq!(
        body["preferences"],
        json!({"revision": 1, "document": {"theme": "dark"}})
    );
    assert_eq!(body["subscription"]["stripe_customer"], "cus_1");
    assert_eq!(body["subscription"]["stripe_subscription"]["id"], "sub_3");
    assert_eq!(body["subscription"]["granted_until"], Value::Null);
    assert_eq!(body["records"], json!([record]));
    let text = String::from_utf8(answer.bytes).unwrap();
    for secret in [token.as_str(), "hash", "argon2"] {
        assert!(!text.contains(secret), "{secret}");
    }
}

#[tokio::test]
async fn integration_a_long_log_is_exported_whole() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let empty = service.get("/v1/account/export", &token).await;
    assert_eq!(empty.body["records"], json!([]));
    fill(&service, 1_203).await;
    let answer = service.get("/v1/account/export", &token).await;
    let times: Vec<i64> = answer.body["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|each| each["at"].as_i64().unwrap())
        .collect();
    assert_eq!(times, (1..=1_203).collect::<Vec<_>>());
}

#[tokio::test]
async fn integration_an_export_needs_a_session() {
    let service = Service::start().await;
    let answer = service.call(Method::GET, "/v1/account/export").send().await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::UNAUTHORIZED, "missing_token")
    );
}

/// A log that can't be read.
struct Unreadable;

impl RecordStore for Unreadable {
    fn append(&self, _: AccountId, _: Vec<Record>) -> StoreFuture<'_, Appended> {
        Box::pin(async { Err(StoreError::NotFound) })
    }

    fn records(&self, _: AccountId, _: i64, _: i64) -> StoreFuture<'_, Page> {
        Box::pin(async { Err(StoreError::Unavailable("made to fail".into())) })
    }
}

#[tokio::test]
async fn integration_an_export_that_fails_halfway_is_cut_not_closed() {
    let mut service = Service::start().await;
    let (token, _) = service.register("someone").await;
    service.restart(|state| state.records = Arc::new(Unreadable));
    let call = service.call(Method::GET, "/v1/account/export");
    assert!(call.token(&token).breaks_off().await);
}

/// A log whose account is deleted once its first page was read.
struct Vanishing(Database);

impl RecordStore for Vanishing {
    fn append(&self, account: AccountId, records: Vec<Record>) -> StoreFuture<'_, Appended> {
        self.0.append(account, records)
    }

    fn records(&self, account: AccountId, after: i64, limit: i64) -> StoreFuture<'_, Page> {
        Box::pin(async move {
            if after > 0 {
                let hash = self.0.password_hash(account).await?;
                self.0.delete_account(account, &hash).await?;
            }
            self.0.records(account, after, limit).await
        })
    }
}

#[tokio::test]
async fn integration_an_export_of_an_account_deleted_meanwhile_is_cut_not_closed() {
    let mut service = Service::start().await;
    let (token, _) = service.register("someone").await;
    fill(&service, 1_203).await;
    let log = Arc::new(Vanishing(service.database.clone()));
    service.restart(|state| state.records = log);
    let call = service.call(Method::GET, "/v1/account/export");
    assert!(call.token(&token).breaks_off().await);
}
