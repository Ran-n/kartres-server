/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:00.121638
+ Revised: 	2026/12/23 15:20:00.121638
*/

//! [`RecordStore`] on PostgreSQL. Records are numbered under a lock on their account's row, so a
//! reader that saw number n has every lower one: with a plain sequence, a slower transaction could
//! commit a lower number after n was read.

use kartres_server_accounts::{AccountId, StoreError, StoreFuture};
use kartres_server_records::{ACCOUNT_LIMIT, Appended, Page, Record, RecordStore};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row};

use crate::{Database, store_error};

/// A page stops growing past this much event text, so 500 large events never sit in memory at once.
const PAGE_BYTES: i64 = 2 * 1024 * 1024;

/// Nothing is ever deleted from a log and its numbers have no gaps, so the last one is also the count.
const LAST: &str = "SELECT coalesce(max(seq), 0) FROM records WHERE account_id = $1";

const INSERT: &str = "INSERT INTO records (account_id, seq, id, at, event) \
    SELECT $1, $2 + row_number() OVER (ORDER BY place), id, at, event::json \
    FROM (SELECT DISTINCT ON (id) id, at, event, place \
          FROM unnest($3::uuid[], $4::bigint[], $5::text[]) WITH ORDINALITY AS sent (id, at, event, place) \
          ORDER BY id, place) AS fresh \
    WHERE NOT EXISTS (SELECT 1 FROM records AS held WHERE held.account_id = $1 AND held.id = fresh.id)";

const PAGE: &str = "SELECT seq, id, at, event FROM \
    (SELECT seq, id, at, event, sum(octet_length(event)) OVER (ORDER BY seq) - octet_length(event) AS before \
     FROM (SELECT seq, id, at, event::text AS event FROM records \
           WHERE account_id = $1 AND seq > $2 ORDER BY seq LIMIT $3) AS asked) AS sized \
    WHERE before < $4 ORDER BY seq";

impl RecordStore for Database {
    fn append(&self, account: AccountId, records: Vec<Record>) -> StoreFuture<'_, Appended> {
        Box::pin(async move {
            let mut transaction = self.pool().begin().await.map_err(store_error)?;
            // A statement of its own: the next ones must see what the last holder of the lock wrote.
            sqlx::query("SELECT id FROM accounts WHERE id = $1 FOR NO KEY UPDATE")
                .bind(account.0)
                .fetch_one(&mut *transaction)
                .await
                .map_err(store_error)?;
            let last: i64 = sqlx::query_scalar(LAST)
                .bind(account.0)
                .fetch_one(&mut *transaction)
                .await
                .map_err(store_error)?;
            let kept = insert(&mut transaction, account, last, records).await?;
            if last.saturating_add_unsigned(kept) > ACCOUNT_LIMIT {
                transaction.rollback().await.map_err(store_error)?;
                return Ok(Appended::Full);
            }
            transaction.commit().await.map_err(store_error)?;
            Ok(Appended::Kept(kept))
        })
    }

    fn records(&self, account: AccountId, after: i64, limit: i64) -> StoreFuture<'_, Page> {
        Box::pin(async move {
            let mut connection = self.pool().acquire().await.map_err(store_error)?;
            let rows = sqlx::query(PAGE)
                .bind(account.0)
                .bind(after)
                .bind(limit)
                .bind(PAGE_BYTES)
                .fetch_all(&mut *connection)
                .await
                .map_err(store_error)?;
            let next = match rows.last() {
                Some(row) => row.try_get("seq").map_err(store_error)?,
                None => after,
            };
            let last: i64 = sqlx::query_scalar(LAST)
                .bind(account.0)
                .fetch_one(&mut *connection)
                .await
                .map_err(store_error)?;
            Ok(Page {
                records: rows.iter().map(record).collect::<Result<_, _>>()?,
                next,
                more: last > next,
            })
        })
    }
}

/// Numbers and adds the records the account doesn't hold; returns how many. Of two with one id, the
/// first stays.
async fn insert(
    connection: &mut PgConnection,
    account: AccountId,
    last: i64,
    records: Vec<Record>,
) -> Result<u64, StoreError> {
    let mut ids = Vec::with_capacity(records.len());
    let mut times = Vec::with_capacity(records.len());
    let mut events = Vec::with_capacity(records.len());
    for record in records {
        ids.push(record.id);
        times.push(record.at);
        events.push(record.event);
    }
    sqlx::query(INSERT)
        .bind(account.0)
        .bind(last)
        .bind(ids)
        .bind(times)
        .bind(events)
        .execute(connection)
        .await
        .map(|done| done.rows_affected())
        .map_err(store_error)
}

fn record(row: &PgRow) -> Result<Record, StoreError> {
    Ok(Record {
        id: row.try_get("id").map_err(store_error)?,
        at: row.try_get("at").map_err(store_error)?,
        event: row.try_get("event").map_err(store_error)?,
    })
}
