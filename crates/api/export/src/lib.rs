/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:49.500707
+ Revised: 	2026/12/24 12:40:13.306504
*/

//! `GET /v1/account/export`: everything held about the account, as one JSON download. The log is
//! read a page at a time as the download goes, so the whole of it is never in memory, and no database
//! connection waits for a slow reader.

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::stream;
use kartres_server_accounts::{AccountId, SessionRow};
use kartres_server_api_shared::{
    AccountBody, ApiError, AppState, Authenticated, LOG, RecordBody, SessionBody, Timestamp,
};
use kartres_server_preferences::Document;
use kartres_server_records::MOST_RECORDS;
use serde::Serialize;
use serde_json::{Value, json};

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

/// Where the download is.
enum Step {
    Head(String),
    /// The records after this number come next.
    Records(i64),
    Done,
}

async fn export(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
) -> Result<Response, ApiError> {
    let head = serde_json::to_string(&head(&state, session).await?).map_err(ApiError::internal)?;
    let account = session.account;
    let parts = stream::try_unfold(Step::Head(head), move |step| {
        let state = state.clone();
        async move { next(&state, account, step).await }
    });
    tracing::info!(target: LOG, account = account.0, "account exported");
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"kartres-export.json\"",
        ),
        (header::CACHE_CONTROL, "no-store"),
    ];
    Ok((headers, Body::from_stream(parts)).into_response())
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

/// The next part of the file and where that leaves the download. An error cuts the connection, so a
/// half download is never taken for a whole one.
async fn next(
    state: &AppState,
    account: AccountId,
    step: Step,
) -> Result<Option<(String, Step)>, std::io::Error> {
    match step {
        Step::Head(head) => {
            let open = head.strip_suffix('}').unwrap_or(&head);
            Ok(Some((format!("{open},\"records\":["), Step::Records(0))))
        }
        Step::Records(after) => records(state, account, after).await.map(Some).map_err(|error| {
            tracing::error!(target: LOG, account = account.0, code = error.code, "export cut short");
            std::io::Error::other("the export was cut short")
        }),
        Step::Done => Ok(None),
    }
}

async fn records(
    state: &AppState,
    account: AccountId,
    after: i64,
) -> Result<(String, Step), ApiError> {
    let page = state
        .records
        .records(account, after, MOST_RECORDS as i64)
        .await?;
    let list =
        serde_json::to_string(&RecordBody::all(page.records)?).map_err(ApiError::internal)?;
    let mut text = list
        .trim_start_matches('[')
        .strip_suffix(']')
        .unwrap_or_default()
        .to_owned();
    if after > 0 && !text.is_empty() {
        text.insert(0, ',');
    }
    if page.more {
        return Ok((text, Step::Records(page.next)));
    }
    // A deleted account's log reads as an empty last page; its absence tells the two apart.
    state.accounts.account(account).await?;
    text.push_str("]}");
    Ok((text, Step::Done))
}
