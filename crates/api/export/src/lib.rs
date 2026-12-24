/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:49.500707
+ Revised: 	2026/12/24 14:00:49.326779
*/

//! `GET /v1/account/export`: everything held about the account, as one JSON download. The log is
//! read a page at a time as the download goes, so the whole of it is never in memory, and no database
//! connection waits for a slow reader.

use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use kartres_server_accounts::{AccountId, SessionRow};
use kartres_server_api_shared::{
    AccountBody, ApiError, AppState, Authenticated, LOG, Reader, RecordBody, SessionBody,
    Timestamp, download,
};
use kartres_server_preferences::Document;
use kartres_server_records::MOST_RECORDS;
use serde::Serialize;
use serde_json::{Value, json};

/// How long a download under way waits for room for its next page, where a new request would be told
/// to come back.
const PATIENCE: Duration = Duration::from_secs(3 * 60);

pub fn routes() -> Router<AppState> {
    Router::new().route("/v1/account/export", get(export))
}

/// Everything but the log.
#[derive(Serialize)]
struct Head {
    account: AccountBody,
    sessions: Vec<SessionBody>,
    preferences: Value,
    subscription: Value,
}

async fn export(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
) -> Result<Response, ApiError> {
    let head = serde_json::to_string(&head(&state, session).await?).map_err(ApiError::internal)?;
    let account = session.account;
    let body = download(move |reader| async move { write(&state, account, head, reader).await });
    tracing::info!(target: LOG, account = account.0, "account exported");
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"kartres-export.json\"",
        ),
        (header::CACHE_CONTROL, "no-store"),
    ];
    Ok((headers, body).into_response())
}

async fn head(state: &AppState, session: SessionRow) -> Result<Head, ApiError> {
    let account = session.account;
    let sessions = state.accounts.sessions(account).await?;
    let preferences = state.preferences.preferences(account).await?;
    let held = state.subscriptions.held(account).await?;
    Ok(Head {
        account: AccountBody::read(state, account).await?,
        sessions: sessions
            .into_iter()
            .map(|each| SessionBody::new(each, session.id))
            .collect(),
        preferences: json!({
            "revision": preferences.revision,
            "document": preferences.document.map(Document::into_value),
        }),
        subscription: json!({
            "stripe_customer": held.customer.map(|customer| customer.0),
            "stripe_subscription": held.stripe.map(|paid| json!({
                "id": paid.id, "until": Timestamp::from(paid.until), "renews": paid.renews,
            })),
            "granted_until": held.granted_until.map(Timestamp::from),
        }),
    })
}

/// Sends the file: the head, then the log a page at a time.
async fn write(
    state: &AppState,
    account: AccountId,
    head: String,
    reader: Reader,
) -> Result<(), ApiError> {
    let open = head.strip_suffix('}').unwrap_or(&head);
    reader.send_small(format!("{open},\"records\":[")).await?;
    let mut after = Some(0);
    while let Some(from) = after {
        let read = || records(state, account, from);
        let (page, next) = state.rooms.page(PATIENCE, read).await?;
        reader.send(page).await?;
        after = next;
    }
    Ok(())
}

/// The records after number `after` as the file holds them, closing it after the last, and the
/// number to go on from.
async fn records(
    state: &AppState,
    account: AccountId,
    after: i64,
) -> Result<(String, Option<i64>), ApiError> {
    let page = state
        .records
        .records(account, after, MOST_RECORDS as i64)
        .await?;
    let list =
        serde_json::to_string(&RecordBody::all(page.records)?).map_err(ApiError::internal)?;
    let list = list.trim_start_matches('[').strip_suffix(']');
    let list = list.unwrap_or_default();
    let comma = if after > 0 && !list.is_empty() {
        ","
    } else {
        ""
    };
    if page.more {
        return Ok((format!("{comma}{list}"), Some(page.next)));
    }
    // A deleted account's log reads as an empty last page; its absence tells the two apart.
    state.accounts.account(account).await?;
    Ok((format!("{comma}{list}]}}"), None))
}
