/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:53.851464
+ Revised: 	2026/12/23 15:49:19.892318
*/

//! What reaches the log, and how a database that doesn't answer is reported.

use std::io::Write;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use kartres_server::{Setup, server};
use kartres_server_database::Database;
use tracing_subscriber::fmt::MakeWriter;

use crate::support::{PASSWORD, Service, code};

/// Log lines written to memory.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Captured {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

impl Captured {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }

    /// Logs everything this thread does until the guard drops.
    fn install(&self) -> tracing::subscriber::DefaultGuard {
        let subscriber = tracing_subscriber::fmt()
            .json()
            .with_writer(self.clone())
            .finish();
        tracing::subscriber::set_default(subscriber)
    }
}

#[tokio::test]
async fn integration_a_failed_sign_in_logs_a_warning_without_the_name_or_a_secret() {
    let log = Captured::default();
    let service = Service::start().await;
    let _guard = log.install();
    let (token, recovery) = service.register("secretive").await;
    service.sign_in("secretive", "not the password").await;
    let text = log.text();
    assert!(
        text.contains("\"level\":\"WARN\"") && text.contains("credentials refused"),
        "{text}"
    );
    for secret in [
        "secretive",
        PASSWORD,
        "not the password",
        token.as_str(),
        recovery.as_str(),
        "203.0.113.1",
    ] {
        assert!(!text.contains(secret), "{secret} reached the log: {text}");
    }
}

#[tokio::test]
async fn integration_a_database_that_does_not_answer_logs_an_error_and_answers_503() {
    let log = Captured::default();
    let database = Database::connect("postgres://nobody@127.0.0.1:1/none").unwrap();
    let setup = Setup {
        max_accounts: 10,
        clock: Arc::new(kartres_server::SystemClock),
        billing: None,
    };
    let router = server::router(kartres_server::state(database, setup).unwrap());
    let _guard = log.install();
    let request = axum::http::Request::builder()
        .uri("/healthz")
        .body(axum::body::Body::empty())
        .unwrap();
    let health = crate::support::answer(
        tower::ServiceExt::oneshot(router.clone(), request)
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        (health.status, code(&health)),
        (StatusCode::SERVICE_UNAVAILABLE, "unavailable")
    );
    assert!(log.text().contains("\"level\":\"ERROR\""), "{}", log.text());
}

#[tokio::test]
async fn integration_paying_and_deleting_log_no_name_address_or_secret() {
    let log = Captured::default();
    let service = Service::with_stripe().await;
    let _guard = log.install();
    let token = service.subscriber("secretive").await;
    service.signed("{}", "t=1,v1=00").await;
    service.stripe().mood(crate::stripe::Mood::Failing);
    let call = service.call(axum::http::Method::DELETE, "/v1/account");
    let body = serde_json::json!({"password": PASSWORD});
    let answer = call.token(&token).json(body).send().await;
    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    let text = log.text();
    for said in [
        "checkout opened",
        "without Stripe's signature",
        "Stripe answered 500",
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
    let secrets = [
        "secretive",
        PASSWORD,
        token.as_str(),
        "203.0.113.1",
        "cus_1",
        crate::stripe::KEY,
        crate::stripe::WEBHOOK_SECRET,
    ];
    for secret in secrets {
        assert!(!text.contains(secret), "{secret} reached the log: {text}");
    }
}
