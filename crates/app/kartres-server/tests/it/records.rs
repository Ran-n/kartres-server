/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.283279
+ Revised: 	2026/12/24 14:00:50.169967
*/

//! The training log: sending again, what is refused, and reading by cursor. Writers at once are in
//! `writers.rs`.

use axum::http::{Method, StatusCode};
use futures_util::future::join_all;
use kartres_server_api_shared::{SENDING, UPLOADS};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use crate::support::{Answer, Service, answer, code, stalled};

pub fn id(number: u32) -> String {
    format!("0193f0a0-7c4e-7000-8000-{number:012x}")
}

fn record(number: u32) -> Value {
    json!({"id": id(number), "at": 1_800_000_000_i64 + i64::from(number), "event": {"kind": "set", "n": number}})
}

pub fn records(numbers: std::ops::Range<u32>) -> Vec<Value> {
    numbers.map(record).collect()
}

pub async fn send(service: &Service, token: &str, records: Vec<Value>) -> Answer {
    let call = service.call(Method::POST, "/v1/records").token(token);
    call.json(json!({"records": records})).send().await
}

#[tokio::test]
async fn integration_records_come_back_in_the_order_received() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let first = send(&service, &token, vec![record(5), record(2)]).await;
    assert_eq!(
        (first.status, &first.body),
        (StatusCode::OK, &json!({"kept": 2}))
    );
    send(&service, &token, vec![record(1)]).await;
    let all = service.get("/v1/records", &token).await;
    assert_eq!(
        all.body["records"],
        json!([record(5), record(2), record(1)])
    );
    assert_eq!(
        (&all.body["next"], &all.body["more"]),
        (&json!(3), &json!(false))
    );
}

#[tokio::test]
async fn integration_sending_again_changes_nothing_and_the_first_version_stays() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    send(&service, &token, records(0..3)).await;
    let changed = json!({"id": id(1), "at": 1, "event": {"kind": "other"}});
    let twice = json!({"id": id(9).to_uppercase(), "at": 2, "event": {}});
    let again = send(&service, &token, vec![changed, record(9), twice]).await;
    assert_eq!(again.body, json!({"kept": 1}));
    let all = service.get("/v1/records", &token).await;
    let mut expected = records(0..3);
    expected.push(record(9));
    assert_eq!(all.body["records"], json!(expected));
    assert_eq!(all.body["next"], 4);
}

#[tokio::test]
async fn integration_an_event_comes_back_as_the_text_sent() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let event = r#"{ "z":1.0, "a":"\u0000", "z":[1e2 , 18446744073709551616] }"#;
    let body = format!(
        r#"{{"records":[{{"id":"{}","at":-1,"event":{event}}}]}}"#,
        id(1)
    );
    let call = service.call(Method::POST, "/v1/records").token(&token);
    let kept = call.text("application/json", body).send().await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    let all = service.get("/v1/records", &token).await;
    let text = String::from_utf8(all.bytes).unwrap();
    assert!(text.contains(event), "{text}");
}

#[tokio::test]
async fn integration_an_account_sees_only_its_own_records() {
    let service = Service::start().await;
    let (someone, _) = service.register("someone").await;
    let (other, _) = service.register("other").await;
    send(&service, &someone, records(0..2)).await;
    assert_eq!(send(&service, &other, records(0..1)).await.body["kept"], 1);
    let seen = service.get("/v1/records", &other).await;
    assert_eq!(seen.body["records"], json!(records(0..1)));
}

#[tokio::test]
async fn integration_a_batch_with_a_bad_record_keeps_none_and_names_it() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let large = json!({"k": "x".repeat(64 * 1024)});
    let bad = [
        json!({"id": id(2), "at": 1, "event": [1]}),
        json!({"id": id(2), "at": 1}),
        json!({"id": id(2), "at": 1.5, "event": {}}),
        json!({"id": id(2), "event": {}}),
        json!({"id": id(2), "at": 1, "event": large}),
    ];
    for each in bad {
        let answer = send(&service, &token, vec![record(1), each]).await;
        assert_eq!(
            (answer.status, code(&answer)),
            (StatusCode::UNPROCESSABLE_ENTITY, "bad_record")
        );
        let message = answer.body["error"]["message"].as_str().unwrap();
        assert!(message.contains(&id(2)), "{message}");
    }
    let unnamed = send(
        &service,
        &token,
        vec![json!({"id": "7", "at": 1, "event": {}})],
    )
    .await;
    assert_eq!(code(&unnamed), "bad_record");
    assert_eq!(service.rows("records").await, 0);
}

#[tokio::test]
async fn integration_a_request_holds_1_to_500_records_and_2_mib() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let over = send(&service, &token, records(0..501)).await;
    assert_eq!(
        (over.status, code(&over)),
        (StatusCode::UNPROCESSABLE_ENTITY, "too_many_records")
    );
    assert_eq!(
        send(&service, &token, records(0..500)).await.body["kept"],
        500
    );
    let none = send(&service, &token, vec![]).await;
    assert_eq!(
        (none.status, code(&none)),
        (StatusCode::BAD_REQUEST, "bad_request")
    );
    let large = |numbers: std::ops::Range<u32>| -> Vec<Value> {
        let event = json!({"k": "x".repeat(60_000)});
        numbers
            .map(|n| json!({"id": id(n), "at": 1, "event": event}))
            .collect()
    };
    assert_eq!(
        send(&service, &token, large(1_000..1_034)).await.body["kept"],
        34
    );
    let big = send(&service, &token, large(2_000..2_036)).await;
    assert_eq!(
        (big.status, code(&big)),
        (StatusCode::PAYLOAD_TOO_LARGE, "too_large")
    );
}

#[tokio::test]
async fn integration_large_records_come_in_smaller_pages_and_none_is_skipped() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let event = json!({"k": "x".repeat(60_000)});
    for batch in 0..3 {
        let batch = (0..30).map(|n| json!({"id": id(batch * 30 + n), "at": 1, "event": event}));
        send(&service, &token, batch.collect()).await;
    }
    let first = service.get("/v1/records", &token).await;
    assert!(first.bytes.len() < 3 * 1024 * 1024 && first.body["more"] == true);
    let ids = read_all(&service, &token, 500).await;
    assert_eq!(ids, (0..90).map(id).collect::<Vec<_>>());
}

#[tokio::test]
async fn integration_pages_follow_the_cursor_and_bad_ones_are_refused() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let empty = service.get("/v1/records", &token).await;
    assert_eq!(empty.body, json!({"records": [], "next": 0, "more": false}));
    send(&service, &token, records(0..5)).await;
    let page = service.get("/v1/records?after=1&limit=2", &token).await;
    let expected = json!({"records": records(1..3), "next": 3, "more": true});
    assert_eq!(page.body, expected);
    let last = service.get("/v1/records?after=5", &token).await;
    assert_eq!(last.body, json!({"records": [], "next": 5, "more": false}));
    for query in ["after=-1", "limit=0", "limit=501", "after=x", "limit="] {
        let answer = service.get(&format!("/v1/records?{query}"), &token).await;
        assert_eq!(
            (answer.status, code(&answer)),
            (StatusCode::BAD_REQUEST, "bad_request"),
            "{query}"
        );
    }
}

#[tokio::test]
async fn integration_a_full_account_takes_no_new_record_but_knows_its_own() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    fill(&service, 199_999).await;
    let over = send(&service, &token, records(0..2)).await;
    assert_eq!(
        (over.status, code(&over)),
        (StatusCode::FORBIDDEN, "account_full")
    );
    assert_eq!(service.rows("records").await, 199_999);
    assert_eq!(send(&service, &token, records(0..1)).await.body["kept"], 1);
    let again = send(&service, &token, records(0..1)).await;
    assert_eq!(
        (again.status, &again.body),
        (StatusCode::OK, &json!({"kept": 0}))
    );
    let full = send(&service, &token, records(0..2)).await;
    assert_eq!(code(&full), "account_full");
}

/// Gives the only account `count` records, straight in the database.
pub async fn fill(service: &Service, count: i64) {
    let mut connection = PgConnection::connect(&service.db.url).await.unwrap();
    let sql = "INSERT INTO records SELECT a.id, n, gen_random_uuid(), n, '{}' \
               FROM accounts a, generate_series(1, $1) AS n";
    let insert = sqlx::query(sql).bind(count);
    insert.execute(&mut connection).await.unwrap();
    connection.close().await.unwrap();
}

/// Every id of the log, following `next` from the start.
pub async fn read_all(service: &Service, token: &str, limit: u32) -> Vec<String> {
    let mut ids = Vec::new();
    let mut after = 0;
    loop {
        let path = format!("/v1/records?after={after}&limit={limit}");
        let page = service.get(&path, token).await;
        let found = page.body["records"].as_array().unwrap();
        ids.extend(
            found
                .iter()
                .map(|each| each["id"].as_str().unwrap().to_owned()),
        );
        after = page.body["next"].as_i64().unwrap();
        if page.body["more"] == false {
            return ids;
        }
    }
}

/// Fills the only account's log with `count` records of 60 KB.
async fn send_large(service: &Service, token: &str, count: u32) {
    let event = json!({"k": "x".repeat(60_000)});
    let batch = (0..count).map(|n| json!({"id": id(n), "at": 1, "event": event}));
    let answer = send(service, token, batch.collect()).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
}

#[tokio::test]
async fn integration_readers_that_stop_keep_no_small_sync_waiting() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    send_large(&service, &token, 30).await;
    let read = || {
        let call = service.call(Method::GET, "/v1/records").token(&token);
        call.response()
    };
    let mut stopped = Vec::new();
    for _ in 0..SENDING {
        stopped.push(read().await);
    }
    let over = answer(read().await).await;
    assert_eq!(
        (over.status, code(&over)),
        (StatusCode::SERVICE_UNAVAILABLE, "busy")
    );
    let news = service.get("/v1/records?after=30", &token).await;
    assert_eq!(news.body["more"], false);
    // One that goes on after all gets the whole page, as long as its headers said.
    let whole = answer(stopped.pop().unwrap()).await;
    assert_eq!(whole.body["next"], 30);
    let length = whole.headers["content-length"].to_str().unwrap();
    assert_eq!(length, whole.bytes.len().to_string());
    drop(stopped);
    assert_eq!(read().await.status(), StatusCode::OK);
}

#[tokio::test]
async fn integration_uploads_that_stop_keep_no_small_sync_waiting() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let upload = |body| {
        let call = service.call(Method::POST, "/v1/records").token(&token);
        call.header("content-type", "application/json")
            .raw(body)
            .send()
    };
    let stopped = join_all((0..UPLOADS).map(|_| upload(stalled())));
    let others = async {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let small = send(&service, &token, records(0..2)).await;
        assert_eq!(small.body, json!({"kept": 2}));
        let over = upload(stalled()).await;
        assert_eq!(
            (over.status, code(&over)),
            (StatusCode::SERVICE_UNAVAILABLE, "busy")
        );
    };
    tokio::select! {
        _ = stopped => panic!("a stalled upload was answered"),
        () = others => {}
    }
    send_large(&service, &token, 30).await;
}

#[tokio::test]
async fn integration_a_list_for_a_time_is_refused_by_its_id() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let zeros = vec![0; 100_000];
    let sent = json!({"id": id(7), "at": zeros, "event": {}});
    let answer = send(&service, &token, vec![sent]).await;
    assert_eq!(code(&answer), "bad_record");
    let message = answer.body["error"]["message"].as_str().unwrap();
    assert!(message.contains(&id(7)), "{message}");
}
