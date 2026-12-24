/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:53.485533
+ Revised: 	2026/12/24 03:25:06.000778
*/

//! Every route's and every error's answer matches its golden file in `contract/`. The app copies
//! these files, so the service and the app can't drift apart without a failing test.
//!
//! Each file runs on a fresh service where `ran` is registered with the test password, after what its
//! `given` names (`given.rs`). In a request, `<token>` and `<recovery_code>` become that account's, and
//! `if_match` is the `If-Match` header. In an answer, `<token>`, `<recovery_code>`, `<timestamp>`,
//! `<url>` and `<integer>` match any value of their shape. The request's `send` makes a body too long
//! to write down, or signs it as Stripe does.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use axum::http::{Method, header};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::stripe::{WEBHOOK_SECRET, signature};
use crate::support::{Answer, Service};
use kartres_server_accounts::Clock;

mod given;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Every golden file, by name.
fn goldens() -> Vec<(String, Value)> {
    let folder = std::fs::read_dir(root().join("contract")).expect("the contract folder");
    let mut files: Vec<PathBuf> = folder.map(|entry| entry.unwrap().path()).collect();
    files.sort();
    let read = |path: PathBuf| {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        let golden = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{name}: {error}"));
        (name, golden)
    };
    files.into_iter().map(read).collect()
}

fn api_reference() -> String {
    std::fs::read_to_string(root().join("docs/api.md")).unwrap()
}

/// Every route of `docs/api.md`, from its headings: "### `GET /v1/account`".
pub fn documented_routes() -> Vec<(String, String)> {
    let text = api_reference();
    let headings = text.lines().filter_map(|line| line.strip_prefix("### `"));
    headings
        .map(|rest| rest.split('`').next().unwrap())
        .map(|route| route.split_once(' ').expect("a method and a path"))
        .map(|(method, path)| (method.to_owned(), path.to_owned()))
        .collect()
}

/// Every error code of `docs/api.md`, from its table: "| 400 | `bad_request` | …".
fn documented_errors() -> BTreeSet<(u64, String)> {
    let text = api_reference();
    let rows = text.lines().filter(|line| line.starts_with("| "));
    let cells = rows.map(|line| line.split('|').map(str::trim).collect::<Vec<_>>());
    cells
        .filter_map(|cells| {
            Some((
                cells[1].parse().ok()?,
                cells[2].trim_matches('`').to_owned(),
            ))
        })
        .collect()
}

#[test]
fn contract_every_documented_route_and_error_has_a_golden_file() {
    let goldens = goldens();
    let mut routes = BTreeSet::new();
    let mut errors = BTreeSet::new();
    for (_, golden) in &goldens {
        let request = &golden["request"];
        let path = request["path"].as_str().unwrap().split('?').next().unwrap();
        routes.insert((
            request["method"].as_str().unwrap().to_owned(),
            path.to_owned(),
        ));
        if let Some(code) = golden["response"]["body"]["error"]["code"].as_str() {
            let status = golden["response"]["status"].as_u64().unwrap();
            errors.insert((status, code.to_owned()));
        }
    }
    let documented: BTreeSet<_> = documented_routes().into_iter().collect();
    let missing: Vec<_> = documented.difference(&routes).collect();
    assert!(
        missing.is_empty(),
        "routes without a golden file: {missing:?}"
    );
    assert_eq!(
        errors,
        documented_errors(),
        "golden files, then docs/api.md"
    );
}

#[tokio::test]
async fn contract_every_answer_is_as_its_golden_file_says() {
    for (name, golden) in goldens() {
        let (service, token, recovery) = given::service(&golden["given"]).await;
        let fill = |text: &str| {
            text.replace("<token>", &token)
                .replace("<recovery_code>", &recovery)
        };
        let answer = send(&service, &golden["request"], fill).await;
        let expected = &golden["response"];
        assert_eq!(
            answer.status.as_u16(),
            expected["status"],
            "{name}: {}",
            answer.body
        );
        assert_headers(&expected["headers"], &answer, &name);
        assert_matches(&expected["body"], &answer.body, &name);
    }
}

async fn send(service: &Service, request: &Value, fill: impl Fn(&str) -> String) -> Answer {
    let method = Method::from_bytes(request["method"].as_str().unwrap().as_bytes()).unwrap();
    let mut call = service.call(method, request["path"].as_str().unwrap());
    if let Some(bearer) = request["token"].as_str() {
        call = call.token(&fill(bearer));
    }
    if let Some(revision) = request["if_match"].as_str() {
        call = call.header("if-match", revision);
    }
    let body = made(&request["send"]).unwrap_or_else(|| request["body"].clone());
    if body.is_null() {
        return call.send().await;
    }
    let text = fill(&body.to_string());
    if request["send"] == "signed" {
        let now = service.clock.now().unix_timestamp();
        call = call.header("stripe-signature", &signature(WEBHOOK_SECRET, &text, now));
    }
    call.text("application/json", text).send().await
}

/// A body described by `send`: `{"records": 501}` or `{"bytes": 3000000}`.
fn made(send: &Value) -> Option<Value> {
    if let Some(count) = send["records"].as_u64() {
        let record =
            |n| json!({"id": format!("0193f0a0-7c4e-7000-8000-{n:012x}"), "at": 1, "event": {}});
        return Some(json!({"records": (0..count).map(record).collect::<Vec<_>>()}));
    }
    let bytes = usize::try_from(send["bytes"].as_u64()?).unwrap();
    Some(json!({"filler": "x".repeat(bytes)}))
}

/// The headers the golden file names; `<integer>` is any number.
fn assert_headers(expected: &Value, answer: &Answer, at: &str) {
    for (name, value) in expected.as_object().into_iter().flatten() {
        let found = answer
            .headers
            .get(name)
            .unwrap_or_else(|| panic!("{at}: no {name}"));
        let found = found.to_str().unwrap();
        let same = value == found || (value == "<integer>" && found.parse::<u64>().is_ok());
        assert!(same, "{at}: {name} is {found:?}");
    }
    if answer.body.is_null() && !answer.bytes.is_empty() {
        assert_eq!(
            answer.headers[header::CONTENT_TYPE],
            "text/html; charset=utf-8",
            "{at}"
        );
    }
}

fn assert_matches(expected: &Value, actual: &Value, at: &str) {
    match (expected, actual) {
        (Value::String(pattern), Value::String(text)) if pattern.starts_with('<') => {
            assert!(
                shape_matches(pattern, text),
                "{at}: {text:?} is not a {pattern}"
            );
        }
        (Value::String(pattern), Value::Number(_)) if pattern == "<integer>" => {}
        (Value::Object(expected), Value::Object(actual)) => {
            let mut keys: Vec<_> = expected.keys().collect();
            let mut actual_keys: Vec<_> = actual.keys().collect();
            keys.sort();
            actual_keys.sort();
            assert_eq!(keys, actual_keys, "{at}: the keys differ");
            for (key, value) in expected {
                assert_matches(value, &actual[key], &format!("{at}.{key}"));
            }
        }
        (Value::Array(expected), Value::Array(actual)) => {
            assert_eq!(expected.len(), actual.len(), "{at}: the lengths differ");
            for (index, (left, right)) in expected.iter().zip(actual).enumerate() {
                assert_matches(left, right, &format!("{at}[{index}]"));
            }
        }
        _ => assert_eq!(expected, actual, "{at}"),
    }
}

fn shape_matches(pattern: &str, text: &str) -> bool {
    match pattern {
        "<token>" => text.len() == 43,
        "<recovery_code>" => text.len() == 39 && text.split('-').count() == 8,
        "<timestamp>" => OffsetDateTime::parse(text, &Rfc3339).is_ok(),
        "<url>" => text.starts_with("https://"),
        _ => panic!("unknown placeholder {pattern}"),
    }
}
