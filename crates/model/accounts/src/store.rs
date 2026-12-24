/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:55.487441
+ Revised: 	2026/12/24 14:00:50.682995
*/

//! Where accounts and sessions are kept. The database crate implements [`AccountStore`]; the rules
//! never see SQL.

use std::future::Future;
use std::pin::Pin;

use time::OffsetDateTime;

use crate::{DeviceName, SecretHash, Username};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AccountId(pub i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(pub i64);

/// An account as the API shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: AccountId,
    pub username: String,
    pub created_at: OffsetDateTime,
}

/// What signing in or recovering checks against.
#[derive(Clone, Debug)]
pub struct Credentials {
    pub account: AccountId,
    pub password_hash: String,
    pub recovery: SecretHash,
}

/// A session about to start.
#[derive(Clone, Copy, Debug)]
pub struct NewSession<'a> {
    pub token: SecretHash,
    pub device: &'a DeviceName,
    pub now: OffsetDateTime,
}

/// A new account and its first session.
#[derive(Clone, Debug)]
pub struct NewAccount<'a> {
    pub username: &'a Username,
    pub password_hash: String,
    pub recovery: SecretHash,
    pub session: NewSession<'a>,
}

/// The session a token belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionRow {
    pub id: SessionId,
    pub account: AccountId,
    pub last_used_at: OffsetDateTime,
}

/// A session as the list of devices shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: SessionId,
    pub device_name: String,
    pub created_at: OffsetDateTime,
    pub last_used_at: OffsetDateTime,
}

/// A recovery: new password and code, every session ended, one new session.
#[derive(Clone, Debug)]
pub struct Recovery<'a> {
    pub account: AccountId,
    /// The code that was checked: the change only happens while it is still the account's.
    pub old_recovery: SecretHash,
    pub password_hash: String,
    pub new_recovery: SecretHash,
    pub session: NewSession<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    #[error("That username is taken.")]
    UsernameTaken,
    #[error("Not found.")]
    NotFound,
    /// The database didn't answer or refused; the text is for the log only.
    #[error("{0}")]
    Unavailable(String),
}

pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, StoreError>> + Send + 'a>>;

pub trait AccountStore: Send + Sync {
    fn ping(&self) -> StoreFuture<'_, ()>;
    fn count_accounts(&self) -> StoreFuture<'_, i64>;
    /// Adds the account and its first session in one transaction.
    fn create_account<'a>(&'a self, new: NewAccount<'a>) -> StoreFuture<'a, (Account, SessionId)>;
    fn account(&self, account: AccountId) -> StoreFuture<'_, Account>;
    fn credentials<'a>(&'a self, username: &'a Username) -> StoreFuture<'a, Option<Credentials>>;
    fn password_hash(&self, account: AccountId) -> StoreFuture<'_, String>;
    /// Starts a session while `verified`, the hash the password was checked against, is still the
    /// account's; `None` when it changed since, so an old password never outlives its change.
    fn create_session<'a>(
        &'a self,
        account: AccountId,
        verified: &'a str,
        session: NewSession<'a>,
    ) -> StoreFuture<'a, Option<SessionId>>;
    fn session(&self, token: SecretHash) -> StoreFuture<'_, Option<SessionRow>>;
    fn touch_session(&self, session: SessionId, now: OffsetDateTime) -> StoreFuture<'_, ()>;
    fn delete_session(&self, session: SessionId) -> StoreFuture<'_, ()>;
    fn sessions(&self, account: AccountId) -> StoreFuture<'_, Vec<SessionInfo>>;
    fn delete_other_sessions(&self, account: AccountId, keep: SessionId) -> StoreFuture<'_, ()>;
    /// Applies the recovery; `None` when the code changed since it was checked.
    fn recover<'a>(&'a self, recovery: Recovery<'a>) -> StoreFuture<'a, Option<SessionId>>;
    /// Sets the password and ends every session but `keep`; `false`, and nothing is changed, when
    /// `verified` is no longer the account's hash or `keep` has ended.
    fn change_password<'a>(
        &'a self,
        keep: SessionRow,
        verified: &'a str,
        password_hash: String,
    ) -> StoreFuture<'a, bool>;
    /// Deletes the account and every row of it; `false` when `verified` is no longer its hash.
    fn delete_account<'a>(&'a self, account: AccountId, verified: &'a str)
    -> StoreFuture<'a, bool>;
    /// Deletes the sessions last used before `before`; returns how many.
    fn purge_sessions(&self, before: OffsetDateTime) -> StoreFuture<'_, u64>;
}
