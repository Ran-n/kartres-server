/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:59.625450
+ Revised: 	2026/12/24 14:00:50.747250
*/

//! [`AccountStore`] on PostgreSQL.

use kartres_server_accounts::{
    Account, AccountId, AccountStore, Credentials, NewAccount, NewSession, Recovery, SecretHash,
    SessionId, SessionInfo, SessionRow, StoreFuture, Username,
};
use sqlx::Row;
use time::OffsetDateTime;

use crate::{Database, execute, store_error};

mod rows;

pub(crate) use rows::select_account;
use rows::{credentials, insert_session, session_info, session_row};

/// `FOR SHARE` waits for a password change or recovery in flight and then reads the hash it left.
/// Without it this would see the old hash, and the session would miss the deletion of the others.
const INSERT_VERIFIED_SESSION: &str = "INSERT INTO sessions (account_id, token_hash, device_name, created_at, last_used_at) \
     SELECT id, $3, $4, $5, $5 FROM accounts WHERE id = $1 AND password_hash = $2 FOR SHARE \
     RETURNING id";

const CHANGE_PASSWORD: &str = "UPDATE accounts SET password_hash = $3 \
     WHERE id = $1 AND password_hash = $2 \
     AND EXISTS (SELECT 1 FROM sessions WHERE id = $4 AND account_id = $1)";

impl AccountStore for Database {
    fn ping(&self) -> StoreFuture<'_, ()> {
        Database::ping(self)
    }

    fn count_accounts(&self) -> StoreFuture<'_, i64> {
        Box::pin(async move {
            let row = sqlx::query("SELECT count(*) FROM accounts")
                .fetch_one(self.pool())
                .await
                .map_err(store_error)?;
            row.try_get(0).map_err(store_error)
        })
    }

    fn create_account<'a>(&'a self, new: NewAccount<'a>) -> StoreFuture<'a, (Account, SessionId)> {
        Box::pin(async move {
            let mut transaction = self.pool().begin().await.map_err(store_error)?;
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO accounts (username, password_hash, recovery_hash, created_at) \
                 VALUES ($1, $2, $3, $4) RETURNING id",
            )
            .bind(new.username.as_str())
            .bind(&new.password_hash)
            .bind(&new.recovery.0[..])
            .bind(new.session.now)
            .fetch_one(&mut *transaction)
            .await
            .map_err(store_error)?;
            let session = insert_session(&mut transaction, AccountId(id), new.session).await?;
            let account = select_account(&mut transaction, AccountId(id)).await?;
            transaction.commit().await.map_err(store_error)?;
            Ok((account, session))
        })
    }

    fn account(&self, account: AccountId) -> StoreFuture<'_, Account> {
        Box::pin(async move {
            let mut connection = self.pool().acquire().await.map_err(store_error)?;
            select_account(&mut connection, account).await
        })
    }

    fn credentials<'a>(&'a self, username: &'a Username) -> StoreFuture<'a, Option<Credentials>> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, password_hash, recovery_hash FROM accounts WHERE username = $1",
            )
            .bind(username.as_str())
            .fetch_optional(self.pool())
            .await
            .map_err(store_error)?;
            row.map(|row| credentials(&row)).transpose()
        })
    }

    fn password_hash(&self, account: AccountId) -> StoreFuture<'_, String> {
        Box::pin(async move {
            sqlx::query_scalar("SELECT password_hash FROM accounts WHERE id = $1")
                .bind(account.0)
                .fetch_one(self.pool())
                .await
                .map_err(store_error)
        })
    }

    fn create_session<'a>(
        &'a self,
        account: AccountId,
        verified: &'a str,
        session: NewSession<'a>,
    ) -> StoreFuture<'a, Option<SessionId>> {
        Box::pin(async move {
            let id: Option<i64> = sqlx::query_scalar(INSERT_VERIFIED_SESSION)
                .bind(account.0)
                .bind(verified)
                .bind(&session.token.0[..])
                .bind(session.device.as_str())
                .bind(session.now)
                .fetch_optional(self.pool())
                .await
                .map_err(store_error)?;
            Ok(id.map(SessionId))
        })
    }

    fn session(&self, token: SecretHash) -> StoreFuture<'_, Option<SessionRow>> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, account_id, last_used_at FROM sessions WHERE token_hash = $1",
            )
            .bind(&token.0[..])
            .fetch_optional(self.pool())
            .await
            .map_err(store_error)?;
            row.map(|row| session_row(&row)).transpose()
        })
    }

    fn touch_session(&self, session: SessionId, now: OffsetDateTime) -> StoreFuture<'_, ()> {
        let query = sqlx::query("UPDATE sessions SET last_used_at = $2 WHERE id = $1")
            .bind(session.0)
            .bind(now);
        Box::pin(async move { execute(self, query).await.map(|_| ()) })
    }

    fn delete_session(&self, session: SessionId) -> StoreFuture<'_, ()> {
        let query = sqlx::query("DELETE FROM sessions WHERE id = $1").bind(session.0);
        Box::pin(async move { execute(self, query).await.map(|_| ()) })
    }

    fn sessions(&self, account: AccountId) -> StoreFuture<'_, Vec<SessionInfo>> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT id, device_name, created_at, last_used_at FROM sessions \
                 WHERE account_id = $1 ORDER BY created_at, id",
            )
            .bind(account.0)
            .fetch_all(self.pool())
            .await
            .map_err(store_error)?;
            rows.iter().map(session_info).collect()
        })
    }

    fn delete_other_sessions(&self, account: AccountId, keep: SessionId) -> StoreFuture<'_, ()> {
        let query = sqlx::query("DELETE FROM sessions WHERE account_id = $1 AND id <> $2")
            .bind(account.0)
            .bind(keep.0);
        Box::pin(async move { execute(self, query).await.map(|_| ()) })
    }

    fn recover<'a>(&'a self, recovery: Recovery<'a>) -> StoreFuture<'a, Option<SessionId>> {
        Box::pin(async move {
            let mut transaction = self.pool().begin().await.map_err(store_error)?;
            let changed = sqlx::query(
                "UPDATE accounts SET password_hash = $2, recovery_hash = $3 WHERE id = $1 AND recovery_hash = $4",
            )
            .bind(recovery.account.0)
            .bind(&recovery.password_hash)
            .bind(&recovery.new_recovery.0[..])
            .bind(&recovery.old_recovery.0[..])
            .execute(&mut *transaction)
            .await
            .map_err(store_error)?;
            if changed.rows_affected() == 0 {
                return Ok(None);
            }
            sqlx::query("DELETE FROM sessions WHERE account_id = $1")
                .bind(recovery.account.0)
                .execute(&mut *transaction)
                .await
                .map_err(store_error)?;
            let session =
                insert_session(&mut transaction, recovery.account, recovery.session).await?;
            transaction.commit().await.map_err(store_error)?;
            Ok(Some(session))
        })
    }

    fn change_password<'a>(
        &'a self,
        keep: SessionRow,
        verified: &'a str,
        password_hash: String,
    ) -> StoreFuture<'a, bool> {
        Box::pin(async move {
            let mut transaction = self.pool().begin().await.map_err(store_error)?;
            let changed = sqlx::query(CHANGE_PASSWORD)
                .bind(keep.account.0)
                .bind(verified)
                .bind(&password_hash)
                .bind(keep.id.0)
                .execute(&mut *transaction)
                .await
                .map_err(store_error)?;
            if changed.rows_affected() == 0 {
                return Ok(false);
            }
            sqlx::query("DELETE FROM sessions WHERE account_id = $1 AND id <> $2")
                .bind(keep.account.0)
                .bind(keep.id.0)
                .execute(&mut *transaction)
                .await
                .map_err(store_error)?;
            transaction.commit().await.map_err(store_error)?;
            Ok(true)
        })
    }

    fn delete_account<'a>(
        &'a self,
        account: AccountId,
        verified: &'a str,
    ) -> StoreFuture<'a, bool> {
        let query = sqlx::query("DELETE FROM accounts WHERE id = $1 AND password_hash = $2")
            .bind(account.0)
            .bind(verified);
        Box::pin(async move { execute(self, query).await.map(|deleted| deleted > 0) })
    }

    fn purge_sessions(&self, before: OffsetDateTime) -> StoreFuture<'_, u64> {
        Box::pin(async move {
            let done = sqlx::query("DELETE FROM sessions WHERE last_used_at < $1")
                .bind(before)
                .execute(self.pool())
                .await
                .map_err(store_error)?;
            Ok(done.rows_affected())
        })
    }
}
