/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:49.637432
+ Revised: 	2026/12/23 15:19:49.637432
*/

//! `/v1/preferences`: one JSON object per account, saved under a revision named by `If-Match`.

use axum::Router;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use kartres_server_api_shared::{ApiError, AppState, Authenticated, Json, LOG};
use kartres_server_preferences::{DOCUMENT_LIMIT, Document, Preferences, Saved};
use serde_json::{Value, json};

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/v1/preferences",
        get(show)
            .put(save)
            .delete(clear)
            .layer(DefaultBodyLimit::max(DOCUMENT_LIMIT)),
    )
}

/// `{revision, document}`; `{0, null}` before anything was saved.
fn body(preferences: Preferences) -> Value {
    json!({"revision": preferences.revision, "document": preferences.document.map(Document::into_value)})
}

async fn show(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
) -> Result<axum::Json<Value>, ApiError> {
    Ok(axum::Json(body(
        state.preferences.preferences(session.account).await?,
    )))
}

/// `PUT /v1/preferences` with `If-Match: <revision>`. A stale revision answers 412 with what is
/// saved now, so the app can merge without asking again.
async fn save(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
    headers: HeaderMap,
    Json(value): Json<Value>,
) -> Result<Response, ApiError> {
    let expected = revision(&headers)?;
    let document = Document::parse(value)?;
    match state
        .preferences
        .save(session.account, expected, document)
        .await?
    {
        Saved::Revision(revision) => {
            tracing::info!(target: LOG, account = session.account.0, revision, "preferences saved");
            Ok(axum::Json(json!({"revision": revision})).into_response())
        }
        Saved::Changed(current) => {
            tracing::info!(target: LOG, account = session.account.0, "preferences changed meanwhile");
            let error = ApiError::new(
                StatusCode::PRECONDITION_FAILED,
                "preferences_changed",
                "Another device saved first; merge with what it saved and try again.",
            );
            Ok(changed(error, current))
        }
    }
}

/// The 412 answer: the error, and the current preferences beside it.
fn changed(error: ApiError, current: Preferences) -> Response {
    let answer = json!({
        "error": {"code": error.code, "message": error.message},
        "current": body(current),
    });
    (error.status, axum::Json(answer)).into_response()
}

/// The revision `If-Match` names (quoted or not); none → 428.
fn revision(headers: &HeaderMap) -> Result<i64, ApiError> {
    let missing = || {
        ApiError::new(
            StatusCode::PRECONDITION_REQUIRED,
            "revision_required",
            "Send If-Match with the revision these preferences replace.",
        )
    };
    let text = headers
        .get(header::IF_MATCH)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(missing)?;
    text.trim().trim_matches('"').parse().map_err(|_| missing())
}

async fn clear(
    State(state): State<AppState>,
    Authenticated(session): Authenticated,
) -> Result<StatusCode, ApiError> {
    state.preferences.clear(session.account).await?;
    tracing::info!(target: LOG, account = session.account.0, "preferences deleted");
    Ok(StatusCode::NO_CONTENT)
}
