/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/24 12:20:55.285261
+ Revised: 	2026/12/24 14:00:50.126986
*/

//! A password that is replaced while a request that used it is still running: whatever the request
//! was about to write is refused, so the old password gives nothing from then on.

use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use kartres_server_accounts::{
    AccountId, AccountStore, Clock, Credentials, Crypto, CryptoError, CryptoFuture, DeviceName,
    NewSession, Password, RecoveryCode, SessionId, SessionRow, StoreError, Token, Username,
};
use serde_json::json;
use sqlx::{Connection, PgConnection};

use crate::support::{Answer, NEW_PASSWORD, PASSWORD, Service, code};

const REPLACE: &str = "UPDATE accounts SET password_hash = 'replaced'";

async fn stored(service: &Service) -> Credentials {
    let someone = Username::parse("someone").unwrap();
    let found = service.database.credentials(&someone).await.unwrap();
    found.expect("the account")
}

async fn execute(url: &str, sql: &'static str) {
    let mut connection = PgConnection::connect(url).await.unwrap();
    sqlx::query(sql).execute(&mut connection).await.unwrap();
    connection.close().await.unwrap();
}

/// What signing in writes after checking the password against `verified`.
async fn start_session(
    service: &Service,
    account: AccountId,
    verified: &str,
) -> Result<Option<SessionId>, StoreError> {
    let device = DeviceName::parse("Phone").unwrap();
    let session = NewSession {
        token: Token::from_bytes([7; 32]).hash(),
        device: &device,
        now: service.clock.now(),
    };
    let store = &service.database;
    store.create_session(account, verified, session).await
}

/// The session `token` belongs to.
async fn session(service: &Service, token: &str) -> SessionRow {
    let hash = Token::parse(token).unwrap().hash();
    let found = service.database.session(hash).await.unwrap();
    found.expect("the session")
}

#[tokio::test]
async fn integration_a_session_starts_only_while_the_checked_hash_is_the_accounts() {
    let service = Service::start().await;
    service.register("someone").await;
    let checked = stored(&service).await;
    let started = start_session(&service, checked.account, &checked.password_hash).await;
    assert!(started.unwrap().is_some());
    execute(&service.db.url, REPLACE).await;
    execute(&service.db.url, "DELETE FROM sessions").await;
    let late = start_session(&service, checked.account, &checked.password_hash).await;
    assert_eq!(late, Ok(None));
    assert_eq!(service.rows("sessions").await, 0);
}

/// The change is made but not yet committed when the session is about to start: it has to wait, or it
/// would see the old hash and outlive the change.
#[tokio::test]
async fn integration_a_session_waits_for_a_password_change_in_flight() {
    let service = Service::start().await;
    service.register("someone").await;
    let checked = stored(&service).await;
    let mut other = PgConnection::connect(&service.db.url).await.unwrap();
    let mut change = other.begin().await.unwrap();
    for sql in [REPLACE, "DELETE FROM sessions"] {
        sqlx::query(sql).execute(&mut *change).await.unwrap();
    }
    let mut late = Box::pin(start_session(
        &service,
        checked.account,
        &checked.password_hash,
    ));
    let early = tokio::time::timeout(Duration::from_millis(300), &mut late).await;
    assert!(early.is_err(), "it didn't wait: {early:?}");
    change.commit().await.unwrap();
    assert_eq!(late.await, Ok(None));
    assert_eq!(service.rows("sessions").await, 0);
}

#[tokio::test]
async fn integration_a_password_changes_only_from_the_checked_one_and_by_a_live_session() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let keep = session(&service, &token).await;
    let checked = stored(&service).await.password_hash;
    let store = &service.database;
    let change = |verified: &'static str| store.change_password(keep, verified, "late".into());
    assert_eq!(change("an older hash").await, Ok(false));
    assert_eq!(stored(&service).await.password_hash, checked);
    let first = store.change_password(keep, &checked, "first".into()).await;
    assert_eq!(first, Ok(true));
    store.delete_session(keep.id).await.unwrap();
    assert_eq!(change("first").await, Ok(false));
    assert_eq!(stored(&service).await.password_hash, "first");
}

/// Hashing during which someone else replaces the password.
struct Overtaken(String);

impl Crypto for Overtaken {
    fn hash_password(&self, _: Password) -> CryptoFuture<'_, String> {
        Box::pin(async { Ok("late".into()) })
    }

    fn verify_password(&self, _: String, _: Option<String>) -> CryptoFuture<'_, bool> {
        Box::pin(async {
            execute(&self.0, REPLACE).await;
            Ok(true)
        })
    }

    fn new_token(&self) -> Result<Token, CryptoError> {
        Ok(Token::from_bytes([9; 32]))
    }

    fn new_recovery_code(&self) -> Result<RecoveryCode, CryptoError> {
        Ok(RecoveryCode::from_bytes([9; 20]))
    }
}

#[tokio::test]
async fn integration_an_overtaken_request_answers_as_for_a_wrong_password() {
    let mut service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let url = service.db.url.clone();
    service.restart(|state| state.crypto = Arc::new(Overtaken(url)));
    let refused = |answer: &Answer| {
        assert_eq!(
            (answer.status, code(answer)),
            (StatusCode::UNAUTHORIZED, "wrong_credentials")
        );
    };
    refused(&service.sign_in("someone", PASSWORD).await);
    assert_eq!(service.rows("sessions").await, 1);
    // The check above left `replaced`; the next one must find another hash to overtake.
    execute(
        &service.db.url,
        "UPDATE accounts SET password_hash = 'checked'",
    )
    .await;
    refused(&service.change_password(&token, NEW_PASSWORD).await);
    assert_eq!(stored(&service).await.password_hash, "replaced");
}

#[tokio::test]
async fn integration_an_account_is_deleted_only_with_the_checked_hash() {
    let service = Service::start().await;
    service.register("someone").await;
    let account = stored(&service).await;
    let store = &service.database;
    let late = store.delete_account(account.account, "an older hash").await;
    assert_eq!(late, Ok(false));
    assert_eq!(service.rows("accounts").await, 1);
    let right = store.delete_account(account.account, &account.password_hash);
    assert_eq!(right.await, Ok(true));
    assert_eq!(service.rows("accounts").await, 0);
}

#[tokio::test]
async fn integration_an_overtaken_deletion_never_reaches_stripe() {
    let mut service = Service::with_stripe().await;
    let token = service.subscriber("someone").await;
    let url = service.db.url.clone();
    service.restart(|state| state.crypto = Arc::new(Overtaken(url)));
    let before = service.stripe().calls().len();
    let call = service.call(Method::DELETE, "/v1/account").token(&token);
    let answer = call.json(json!({"password": PASSWORD})).send().await;
    assert_eq!(
        (answer.status, code(&answer)),
        (StatusCode::UNAUTHORIZED, "wrong_credentials")
    );
    assert_eq!(service.stripe().calls().len(), before);
    assert_eq!(service.rows("accounts").await, 1);
}
