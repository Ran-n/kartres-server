/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:01.175525
+ Revised: 	2026/12/23 15:20:01.175525
*/

//! One request to Stripe and what its answer means. The key is only ever in the `Authorization`
//! header, and an error keeps Stripe's codes, never its sentence, which can repeat part of the key.

use std::time::Duration;

use kartres_server_subscriptions::PaymentError;
pub use reqwest::Method;
use reqwest::redirect::Policy;
use serde_json::Value;

/// Stripe's address.
pub const API: &str = "https://api.stripe.com";
/// The API version these requests and answers were written for (`Stripe-Version`).
pub const VERSION: &str = "2026-12-16.endive";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// The secret API key. `Debug` prints `[redacted]`.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretKey(String);

impl SecretKey {
    pub fn new(key: String) -> Self {
        Self(key)
    }
}

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

/// A request being built.
pub struct Call {
    method: Method,
    path: String,
    /// What it does, for the log: a path can hold a customer's id.
    what: &'static str,
    parameters: Vec<(&'static str, String)>,
}

impl Call {
    pub fn new(method: Method, path: impl Into<String>, what: &'static str) -> Self {
        Self {
            method,
            path: path.into(),
            what,
            parameters: Vec::new(),
        }
    }

    pub fn with(mut self, name: &'static str, value: impl ToString) -> Self {
        self.parameters.push((name, value.to_string()));
        self
    }
}

pub struct Http {
    client: reqwest::Client,
    key: SecretKey,
    api: String,
}

impl Http {
    pub fn new(key: SecretKey, api: String, timeout: Duration) -> Result<Self, String> {
        let failed = |error: &dyn std::fmt::Display| format!("HTTPS didn't start: {error}");
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls().map_err(|error| failed(&error))?)
            .redirect(Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(timeout)
            .build()
            .map_err(|error| failed(&error))?;
        Ok(Self { client, key, api })
    }

    pub async fn send(&self, call: Call) -> Result<Value, PaymentError> {
        let what = call.what;
        let failed = |error: reqwest::Error| {
            PaymentError::Unavailable(format!("{what}: {}", causes(&error.without_url())))
        };
        let request = self
            .client
            .request(call.method.clone(), format!("{}{}", self.api, call.path))
            .bearer_auth(&self.key.0)
            .header("Stripe-Version", VERSION);
        let request = if call.method == Method::GET {
            request.query(&call.parameters)
        } else {
            request.form(&call.parameters)
        };
        let answer = request.send().await.map_err(failed)?;
        let status = answer.status();
        let bytes = answer.bytes().await.map_err(failed)?;
        let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        if status.is_success() {
            return Ok(body);
        }
        Err(refusal(what, status.as_u16(), &body["error"]))
    }
}

/// Stripe's refusal: a customer it doesn't know is its own case.
fn refusal(what: &str, status: u16, error: &Value) -> PaymentError {
    let part = |name: &str| error[name].as_str().unwrap_or("-");
    let (code, parameter) = (part("code"), part("param"));
    if code == "resource_missing" && matches!(parameter, "customer" | "id") {
        return PaymentError::UnknownCustomer;
    }
    let kind = part("type");
    PaymentError::Unavailable(format!(
        "{what}: Stripe answered {status} {kind} {code} (parameter {parameter})"
    ))
}

/// An error and what caused it, since reqwest's own sentence leaves the cause out.
fn causes(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        text = format!("{text}: {next}");
        cause = next.source();
    }
    text
}

/// TLS with aws-lc and Mozilla's roots built in, so the static binary needs nothing from the server.
fn tls() -> Result<rustls::ClientConfig, rustls::Error> {
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unit_the_key_never_shows_in_debug() {
        assert_eq!(
            format!("{:?}", SecretKey::new("a key".into())),
            "[redacted]"
        );
    }

    #[test]
    fn unit_a_refusal_keeps_the_codes_and_not_the_sentence() {
        let error = json!({"type": "invalid_request_error", "code": "parameter_invalid", "param": "mode", "message": "Key a-key is bad"});
        let said = refusal("create a checkout", 400, &error).to_string();
        assert!(said.contains("400") && said.contains("parameter_invalid"));
        assert!(!said.contains("a-key"));
    }

    #[test]
    fn unit_only_a_missing_customer_is_unknown() {
        let missing = |param: &str| json!({"code": "resource_missing", "param": param});
        let of = |param: &str| refusal("x", 404, &missing(param));
        assert_eq!(of("customer"), PaymentError::UnknownCustomer);
        assert_eq!(of("id"), PaymentError::UnknownCustomer);
        assert_ne!(of("line_items[0][price]"), PaymentError::UnknownCustomer);
    }
}
