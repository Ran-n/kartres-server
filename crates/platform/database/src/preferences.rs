/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:00.044940
+ Revised: 	2026/12/23 15:20:00.044940
*/

//! [`PreferenceStore`] on PostgreSQL. A save is one statement that checks the revision as it
//! writes, so two devices saving the same revision can't both win.

use kartres_server_accounts::{AccountId, StoreError, StoreFuture};
use kartres_server_preferences::{Document, PreferenceStore, Preferences, Saved};
use serde_json::Value;
use sqlx::Row;

use crate::{Database, store_error, unavailable};

/// A stored document, which was checked before it was saved.
fn read(text: &str) -> Result<Document, StoreError> {
    let value: Value = serde_json::from_str(text).map_err(unavailable)?;
    Document::parse(value).map_err(unavailable)
}

impl PreferenceStore for Database {
    fn preferences(&self, account: AccountId) -> StoreFuture<'_, Preferences> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT document::text, revision FROM preferences WHERE account_id = $1",
            )
            .bind(account.0)
            .fetch_optional(self.pool())
            .await
            .map_err(store_error)?;
            let Some(row) = row else {
                return Ok(Preferences {
                    revision: 0,
                    document: None,
                });
            };
            let document: Option<String> = row.try_get("document").map_err(store_error)?;
            Ok(Preferences {
                revision: row.try_get("revision").map_err(store_error)?,
                document: document.as_deref().map(read).transpose()?,
            })
        })
    }

    fn save(
        &self,
        account: AccountId,
        expected: i64,
        document: Document,
    ) -> StoreFuture<'_, Saved> {
        Box::pin(async move {
            let sql = if expected == 0 {
                "INSERT INTO preferences (account_id, document, revision) VALUES ($1, $3::text::json, 1) \
                 ON CONFLICT (account_id) DO NOTHING RETURNING revision"
            } else {
                "UPDATE preferences SET document = $3::text::json, revision = revision + 1 \
                 WHERE account_id = $1 AND revision = $2 RETURNING revision"
            };
            let saved: Option<i64> = sqlx::query_scalar(sql)
                .bind(account.0)
                .bind(expected)
                .bind(document.into_value().to_string())
                .fetch_optional(self.pool())
                .await
                .map_err(store_error)?;
            match saved {
                Some(revision) => Ok(Saved::Revision(revision)),
                None => Ok(Saved::Changed(self.preferences(account).await?)),
            }
        })
    }

    fn clear(&self, account: AccountId) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO preferences (account_id, document, revision) VALUES ($1, NULL, 1) \
                 ON CONFLICT (account_id) DO UPDATE SET document = NULL, revision = preferences.revision + 1",
            )
            .bind(account.0)
            .execute(self.pool())
            .await
            .map(|_| ())
            .map_err(store_error)
        })
    }
}
