/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:49.919850
+ Revised: 	2026/12/24 14:00:49.366022
*/

//! `/v1/records`: the app's append-only training log, sent in batches and read back by cursor.

use axum::Router;
use axum::extract::{DefaultBodyLimit, FromRequest, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use kartres_server_api_shared::{
    ApiError, AppState, Authenticated, BRIEFLY, Json, LOG, Query, RecordBody, SMALL, download,
};
use kartres_server_records::{Appended, BadRecord, MOST_RECORDS, Record};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Value, json};

mod sent;

/// The largest body of records.
pub const BODY_LIMIT: usize = 2 * 1024 * 1024;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/v1/records",
        get(list)
            .post(append)
            .layer(DefaultBodyLimit::max(BODY_LIMIT)),
    )
}

#[derive(Deserialize)]
struct Batch {
    #[serde(deserialize_with = "sent::records")]
    records: Vec<Sent>,
}

/// A record as sent. A missing or wrong `at` or `event` still reads, so the refusal can name the id.
#[derive(Deserialize)]
struct Sent {
    id: String,
    #[serde(default, deserialize_with = "sent::whole_number")]
    at: Option<i64>,
    event: Option<Box<RawValue>>,
}

impl Sent {
    fn check(self) -> Result<Record, BadRecord> {
        let event = self.event.as_ref().map_or("null", |event| event.get());
        Record::parse(&self.id, self.at, event)
    }
}

/// `POST /v1/records`: 1 to 500 records, all kept or none. One the account already holds is left as
/// it is.
async fn append(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
    request: Request,
) -> Result<axum::Json<Value>, ApiError> {
    let _room = state.rooms.upload(&request).await?;
    let Json(batch) = Json::<Batch>::from_request(request, &state).await?;
    let sent = batch.records.len();
    if sent > MOST_RECORDS {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_many_records",
            "Send at most 500 records at a time.",
        ));
    }
    if sent == 0 {
        return Err(ApiError::bad_request("Send at least one record."));
    }
    let records: Result<Vec<Record>, BadRecord> =
        batch.records.into_iter().map(Sent::check).collect();
    match state.records.append(session.account, records?).await? {
        Appended::Kept(kept) => {
            tracing::info!(target: LOG, account = session.account.0, sent, kept, "records kept");
            Ok(axum::Json(json!({"kept": kept})))
        }
        Appended::Full => {
            tracing::warn!(target: LOG, account = session.account.0, "the account's log is full");
            Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "account_full",
                "This account holds as many records as it can.",
            ))
        }
    }
}

#[derive(Deserialize)]
struct Asked {
    #[serde(default)]
    after: i64,
    limit: Option<i64>,
}

#[derive(Serialize)]
struct PageBody {
    records: Vec<RecordBody>,
    next: i64,
    more: bool,
}

/// `GET /v1/records?after=&limit=`: the log in the order the server received it.
async fn list(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
    Query(asked): Query<Asked>,
) -> Result<Response, ApiError> {
    let most = MOST_RECORDS as i64;
    let limit = asked.limit.unwrap_or(most);
    if asked.after < 0 || !(1..=most).contains(&limit) {
        return Err(ApiError::bad_request(
            "after is a cursor from an earlier answer, or 0, and limit is 1 to 500.",
        ));
    }
    let read = || async {
        let page = state
            .records
            .records(session.account, asked.after, limit)
            .await?;
        let body = PageBody {
            records: RecordBody::all(page.records)?,
            next: page.next,
            more: page.more,
        };
        let text = serde_json::to_string(&body).map_err(ApiError::internal)?;
        Ok((text, ()))
    };
    let (page, ()) = state.rooms.page(BRIEFLY, read).await?;
    let json = (header::CONTENT_TYPE, "application/json");
    if page.text.len() <= SMALL {
        return Ok(([json], page.text).into_response());
    }
    let length = page.text.len();
    let body = download(move |reader| async move { reader.send(page).await });
    let headers = [(header::CONTENT_LENGTH, length.to_string())];
    Ok(([json], headers, body).into_response())
}
