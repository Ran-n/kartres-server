/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:59.948652
+ Revised: 	2026/12/24 12:40:19.141213
*/

//! PostgreSQL storage. [`Database`] implements the model's stores with plain `sqlx` queries; the
//! migrations under `migrations/` are built in and run at start-up.

mod accounts;
mod preferences;
mod records;
mod subscriptions;

use std::time::Duration;

use kartres_server_accounts::{StoreError, StoreFuture};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

/// The service's memory is the limit, so it keeps at most two connections.
const MAX_CONNECTIONS: u32 = 2;
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

/// The unique key a taken username breaks; any other broken key is a fault.
const USERNAME_KEY: &str = "accounts_username_key";

/// The pool, shared by every store.
#[derive(Clone)]
pub struct Database {
    pool: PgPool,
}

impl Database {
    /// Connects lazily: the first query opens the first connection. The service's first is
    /// [`Database::migrate`], so it doesn't start while the database is down; one that goes down
    /// later is reconnected to, and `/healthz` says 503 meanwhile.
    pub fn connect(url: &str) -> Result<Self, StoreError> {
        let pool = PgPoolOptions::new()
            .max_connections(MAX_CONNECTIONS)
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .connect_lazy(url)
            .map_err(unavailable)?;
        Ok(Self { pool })
    }

    /// Brings the schema up to date; running it again changes nothing. Migrations newer than this
    /// binary are left alone, so a deploy can go back to the release before (ADR-011).
    pub async fn migrate(&self) -> Result<(), StoreError> {
        let mut migrator = sqlx::migrate!("../../../migrations");
        migrator.set_ignore_missing(true);
        migrator.run(&self.pool).await.map_err(unavailable)
    }

    /// Waits for the queries in flight and closes every connection.
    pub async fn close(&self) {
        self.pool.close().await;
    }

    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Whether the database answers.
    pub fn ping(&self) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            sqlx::query("SELECT 1")
                .execute(&self.pool)
                .await
                .map(|_| ())
                .map_err(unavailable)
        })
    }
}

type Query<'q> = sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>;

/// Runs one statement; returns how many rows it changed.
pub(crate) async fn execute(database: &Database, query: Query<'_>) -> Result<u64, StoreError> {
    let done = query.execute(database.pool()).await.map_err(store_error)?;
    Ok(done.rows_affected())
}

pub(crate) fn unavailable(error: impl std::fmt::Display) -> StoreError {
    StoreError::Unavailable(error.to_string())
}

/// A database error, as the stores report it; a taken username is its own case.
pub(crate) fn store_error(error: sqlx::Error) -> StoreError {
    match &error {
        sqlx::Error::RowNotFound => StoreError::NotFound,
        sqlx::Error::Database(database) if database.constraint() == Some(USERNAME_KEY) => {
            StoreError::UsernameTaken
        }
        _ => unavailable(error),
    }
}
