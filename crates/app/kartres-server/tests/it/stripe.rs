/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.529291
+ Revised: 	2026/12/23 15:49:21.156707
*/

//! A stand-in for Stripe: an HTTP server on this computer with the few routes the service calls. It
//! refuses what the real one would refuse (a wrong key, no version, a body that isn't form-encoded),
//! answers in the shapes of Stripe's reference, and keeps every request for the tests to look at.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::Router;
use axum::extract::{Query, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use hmac::{Hmac, KeyInit, Mac};
use kartres_server::config::BillingConfig;
use kartres_server_stripe::{SecretKey, StripeSettings, VERSION};
use kartres_server_subscriptions::WebhookSecret;
use serde_json::{Value, json};
use sha2::Sha256;

pub const KEY: &str = "a-key-for-tests";
pub const WEBHOOK_SECRET: &str = "a-webhook-secret-for-tests";
pub const PRICE: &str = "price_monthly";
pub const PUBLIC_URL: &str = "https://api.example.org";
/// How long the service waits for the stand-in.
const TIMEOUT: Duration = Duration::from_secs(2);

type Parameters = BTreeMap<String, String>;

/// How the stand-in behaves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mood {
    #[default]
    Up,
    /// Answers 500 to everything.
    Failing,
    /// Never answers.
    Hanging,
}

/// A request that came in.
#[derive(Clone, Debug)]
pub struct Seen {
    pub call: String,
    pub parameters: Parameters,
}

#[derive(Default)]
pub struct Inside {
    made: u32,
    pub mood: Mood,
    pub customers: Vec<String>,
    pub subscriptions: Vec<Value>,
    pub checkouts: Vec<Value>,
    pub price: Value,
    pub seen: Vec<Seen>,
}

pub struct FakeStripe {
    url: String,
    inside: Arc<Mutex<Inside>>,
    serving: tokio::task::JoinHandle<()>,
}

impl Drop for FakeStripe {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

impl FakeStripe {
    pub async fn start() -> Self {
        let inside = Arc::new(Mutex::new(Inside {
            price: json!({"id": PRICE, "object": "price", "active": true, "currency": "eur", "unit_amount": 299,
                "recurring": {"interval": "month", "interval_count": 1}, "type": "recurring"}),
            ..Inside::default()
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().fallback(answer).with_state(inside.clone());
        let serving = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            url,
            inside,
            serving,
        }
    }

    pub fn settings(&self) -> BillingConfig {
        BillingConfig {
            stripe: StripeSettings {
                key: SecretKey::new(KEY.into()),
                price: PRICE.into(),
                public_url: PUBLIC_URL.into(),
                api: self.url.clone(),
                timeout: TIMEOUT,
            },
            webhook: WebhookSecret::new(WEBHOOK_SECRET.into()),
        }
    }

    pub fn inside(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap()
    }

    /// Stops the server, so connections are refused.
    pub async fn stop(&mut self) {
        self.serving.abort();
        let _ = (&mut self.serving).await;
    }

    pub fn mood(&self, mood: Mood) {
        self.inside().mood = mood;
    }

    /// The customer pays: a subscription whose period ends at `ends`. Returns its id.
    pub fn subscribe(&self, customer: &str, ends: i64) -> String {
        let mut inside = self.inside();
        let id = inside.name("sub");
        inside.subscriptions.push(json!({
            "id": id, "object": "subscription", "status": "active", "customer": customer,
            "cancel_at": null, "cancel_at_period_end": false, "canceled_at": null,
            "items": {"object": "list", "data": [{"id": "si_1", "current_period_end": ends}]},
        }));
        id
    }

    /// Changes one field of a subscription.
    pub fn change(&self, subscription: &str, field: &str, value: Value) {
        let mut inside = self.inside();
        let found = inside.subscriptions.iter_mut();
        let found = found.into_iter().find(|each| each["id"] == subscription);
        found.expect("the subscription")[field] = value;
    }

    /// The requests that came in, as `METHOD /path`.
    pub fn calls(&self) -> Vec<String> {
        let inside = self.inside();
        inside.seen.iter().map(|seen| seen.call.clone()).collect()
    }

    /// The parameters of the last request to `call`.
    pub fn last(&self, call: &str) -> Parameters {
        let inside = self.inside();
        let seen = inside.seen.iter().rev().find(|seen| seen.call == call);
        seen.expect("the call").parameters.clone()
    }
}

impl Inside {
    fn name(&mut self, kind: &str) -> String {
        self.made += 1;
        format!("{kind}_{}", self.made)
    }
}

/// The header Stripe signs a call with, at `now`.
pub fn signature(secret: &str, body: &str, now: i64) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(format!("{now}.{body}").as_bytes());
    let hex = data_encoding::HEXLOWER.encode(&mac.finalize().into_bytes());
    format!("t={now},v1={hex},v0=00,destination=we_1")
}

pub fn event(kind: &str, object: &Value) -> String {
    json!({"id": "evt_1", "object": "event", "type": kind, "data": {"object": object}}).to_string()
}

async fn answer(State(inside): State<Arc<Mutex<Inside>>>, request: Request) -> Response {
    let (
        Parts {
            method,
            uri,
            headers,
            ..
        },
        body,
    ) = request.into_parts();
    let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
    let form = String::from_utf8(body.to_vec()).unwrap();
    let sent = if method == Method::GET {
        uri.query().unwrap_or_default().to_owned()
    } else {
        form
    };
    let parameters = parameters(&sent);
    let call = format!("{method} {}", uri.path());
    let mood = {
        let mut inside = inside.lock().unwrap();
        inside.seen.push(Seen {
            call: call.clone(),
            parameters: parameters.clone(),
        });
        inside.mood
    };
    match mood {
        Mood::Hanging => std::future::pending().await,
        Mood::Failing => refuse(500, "api_error", None),
        Mood::Up => match misuse(&method, &headers, &sent) {
            Some(what) => refuse(400, what, None),
            None => route(&mut inside.lock().unwrap(), &call, &parameters),
        },
    }
}

fn parameters(sent: &str) -> Parameters {
    let uri: Uri = format!("/?{sent}").parse().unwrap();
    Query::<Parameters>::try_from_uri(&uri).unwrap().0
}

fn misuse(method: &Method, headers: &HeaderMap, sent: &str) -> Option<&'static str> {
    let is = |name: &str, value: &str| headers.get(name).is_some_and(|found| found == value);
    if !is("authorization", &format!("Bearer {KEY}")) {
        return Some("api_key_invalid");
    }
    if !is("stripe-version", VERSION) {
        return Some("no_version");
    }
    let form = is("content-type", "application/x-www-form-urlencoded");
    (method == Method::POST && !sent.is_empty() && !form).then_some("not_form_encoded")
}

fn refuse(status: u16, code: &str, parameter: Option<&str>) -> Response {
    let body = json!({"error": {"type": "invalid_request_error", "code": code, "param": parameter, "message": "No."}});
    (StatusCode::from_u16(status).unwrap(), axum::Json(body)).into_response()
}

fn ok(body: Value) -> Response {
    axum::Json(body).into_response()
}

fn route(inside: &mut Inside, call: &str, sent: &Parameters) -> Response {
    if let Some(customer) = sent.get("customer")
        && !inside.customers.contains(customer)
    {
        return refuse(400, "resource_missing", Some("customer"));
    }
    let (kind, id) = call.rsplit_once('/').unwrap();
    match (call, kind) {
        ("POST /v1/customers", _) => {
            let id = inside.name("cus");
            inside.customers.push(id.clone());
            ok(json!({"id": id, "object": "customer"}))
        }
        ("GET /v1/subscriptions", _) => list(&inside.subscriptions, sent),
        ("GET /v1/checkout/sessions", _) => list(&inside.checkouts, sent),
        ("POST /v1/checkout/sessions", _) => open_checkout(inside, sent),
        ("POST /v1/billing_portal/sessions", _) => {
            ok(json!({"url": "https://billing.stripe.example/p/1"}))
        }
        (_, "GET /v1/prices") if id == PRICE => ok(inside.price.clone()),
        (_, "DELETE /v1/customers") => delete_customer(inside, id),
        (_, "DELETE /v1/subscriptions") => cancel(inside, id),
        _ if id == "expire" => expire(inside, kind),
        _ => refuse(404, "resource_missing", Some("id")),
    }
}

/// The customer's objects, by status unless all are asked for.
fn list(objects: &[Value], sent: &Parameters) -> Response {
    let status = sent.get("status").map_or("all", String::as_str);
    let data: Vec<&Value> = objects
        .iter()
        .filter(|each| each["customer"] == sent["customer"].as_str())
        .filter(|each| status == "all" || each["status"] == status)
        .collect();
    ok(json!({"object": "list", "data": data, "has_more": false}))
}

fn open_checkout(inside: &mut Inside, sent: &Parameters) -> Response {
    if sent.get("line_items[0][price]").map(String::as_str) != Some(PRICE) {
        return refuse(400, "resource_missing", Some("line_items[0][price]"));
    }
    let id = inside.name("cs");
    let checkout = json!({"id": id, "status": "open", "customer": sent["customer"],
        "url": format!("https://checkout.stripe.example/c/{id}")});
    inside.checkouts.push(checkout.clone());
    ok(checkout)
}

fn expire(inside: &mut Inside, kind: &str) -> Response {
    let id = kind.rsplit('/').next().unwrap();
    let mut open = inside.checkouts.iter_mut();
    match open.find(|each| each["id"] == id && each["status"] == "open") {
        Some(checkout) => {
            checkout["status"] = json!("expired");
            ok(checkout.clone())
        }
        None => refuse(400, "checkout_not_open", None),
    }
}

fn delete_customer(inside: &mut Inside, id: &str) -> Response {
    let before = inside.customers.len();
    inside.customers.retain(|customer| customer != id);
    if inside.customers.len() == before {
        return refuse(404, "resource_missing", Some("id"));
    }
    for each in &mut inside.subscriptions {
        if each["customer"] == id {
            each["status"] = json!("canceled");
        }
    }
    ok(json!({"id": id, "deleted": true}))
}

fn cancel(inside: &mut Inside, id: &str) -> Response {
    let mut live = inside.subscriptions.iter_mut();
    match live.find(|each| each["id"] == id && each["status"] != "canceled") {
        Some(subscription) => {
            subscription["status"] = json!("canceled");
            ok(subscription.clone())
        }
        None => refuse(404, "resource_missing", Some("id")),
    }
}
