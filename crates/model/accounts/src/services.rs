/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:55.312873
+ Revised: 	2026/12/23 15:19:55.312873
*/

//! What the rules need from outside: the time, randomness, and the slow password hash.

use std::future::Future;
use std::pin::Pin;

use chrono::{DateTime, Utc};

use crate::{Password, RecoveryCode, Token};

/// The current time; tests pass a fake one.
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CryptoError {
    /// More password checks are waiting than the server takes on.
    #[error("The server is busy; try again in a moment.")]
    Busy,
    #[error("{0}")]
    Failed(String),
}

pub type CryptoFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, CryptoError>> + Send + 'a>>;

/// Password hashing and the random secrets.
pub trait Crypto: Send + Sync {
    fn hash_password(&self, password: Password) -> CryptoFuture<'_, String>;

    /// Checks `candidate` against `hash`, or against a fixed dummy hash when there is none, so an
    /// unknown username costs the same work as a wrong password.
    fn verify_password(&self, candidate: String, hash: Option<String>) -> CryptoFuture<'_, bool>;

    fn new_token(&self) -> Result<Token, CryptoError>;

    fn new_recovery_code(&self) -> Result<RecoveryCode, CryptoError>;
}
