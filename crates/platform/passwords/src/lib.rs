/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:00.686498
+ Revised: 	2026/12/24 12:40:19.288137
*/

//! Argon2id with OWASP's minimum (19 MiB, 2 iterations, parallelism 1), run on the blocking pool
//! one hash at a time, so hashing never holds more than 19 MiB. At most 8 more wait; past that
//! the caller is told the server is busy. Tokens and recovery codes come from the OS's randomness.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use argon2::{Algorithm, Argon2, Params, PasswordHasher, PasswordVerifier, Version};
use kartres_server_accounts::{Crypto, CryptoError, CryptoFuture, Password, RecoveryCode, Token};
use tokio::sync::Semaphore;

/// OWASP's minimum for Argon2id: 19 MiB of memory, 2 iterations, 1 lane.
const MEMORY_KIB: u32 = 19 * 1024;
const ITERATIONS: u32 = 2;
const LANES: u32 = 1;
/// One hash runs; this many more may wait.
pub const MAX_WAITING: usize = 8;

/// The service's [`Crypto`]: hashes one password at a time.
pub struct Argon2Crypto {
    running: Arc<Semaphore>,
    queued: Arc<AtomicUsize>,
    dummy: Arc<str>,
}

impl Argon2Crypto {
    /// Builds the hasher and the dummy hash that unknown usernames are checked against.
    pub fn new() -> Result<Self, CryptoError> {
        let salt = salt()?;
        let dummy = hash_now("kartres-server dummy password", &salt)?;
        Ok(Self {
            running: Arc::new(Semaphore::new(1)),
            queued: Arc::new(AtomicUsize::new(0)),
            dummy: dummy.into(),
        })
    }

    /// Runs `work` on the blocking pool once it's this caller's turn. The place and the turn go with
    /// the work: a caller that goes away leaves its hash running, and the next must still wait for it.
    async fn one_at_a_time<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T, CryptoError> + Send + 'static,
    ) -> Result<T, CryptoError> {
        let place = Place::take(&self.queued)?;
        let turn = self.running.clone().acquire_owned().await.map_err(failed)?;
        let held = move || {
            let _held = (place, turn);
            work()
        };
        tokio::task::spawn_blocking(held).await.map_err(failed)?
    }
}

impl Crypto for Argon2Crypto {
    fn hash_password(&self, password: Password) -> CryptoFuture<'_, String> {
        Box::pin(async move {
            let salt = salt()?;
            self.one_at_a_time(move || hash_now(password.expose(), &salt))
                .await
        })
    }

    fn verify_password(&self, candidate: String, hash: Option<String>) -> CryptoFuture<'_, bool> {
        let hash = hash.unwrap_or_else(|| self.dummy.to_string());
        Box::pin(self.one_at_a_time(move || verify_now(&candidate, &hash)))
    }

    fn new_token(&self) -> Result<Token, CryptoError> {
        random().map(Token::from_bytes)
    }

    fn new_recovery_code(&self) -> Result<RecoveryCode, CryptoError> {
        random().map(RecoveryCode::from_bytes)
    }
}

/// A place in the queue, given back when dropped.
struct Place(Arc<AtomicUsize>);

impl Place {
    fn take(queued: &Arc<AtomicUsize>) -> Result<Self, CryptoError> {
        let before = queued.fetch_add(1, Ordering::SeqCst);
        let place = Self(queued.clone());
        if before > MAX_WAITING {
            tracing::warn!(target: "kartres_server::passwords", "password queue full");
            return Err(CryptoError::Busy);
        }
        Ok(place)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn argon2() -> Result<Argon2<'static>, CryptoError> {
    let params = Params::new(MEMORY_KIB, ITERATIONS, LANES, None).map_err(failed)?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

fn hash_now(password: &str, salt: &Salt) -> Result<String, CryptoError> {
    let hash = argon2()?
        .hash_password_with_salt(password.as_bytes(), salt)
        .map_err(failed)?;
    Ok(hash.to_string())
}

/// A wrong password and a hash that can't be read both say no; the second is logged.
fn verify_now(candidate: &str, hash: &str) -> Result<bool, CryptoError> {
    match argon2()?.verify_password(candidate.as_bytes(), hash) {
        Ok(()) => Ok(true),
        Err(argon2::password_hash::Error::PasswordInvalid) => Ok(false),
        Err(error) => Err(failed(error)),
    }
}

/// A fresh 16-byte salt.
type Salt = [u8; 16];

fn salt() -> Result<Salt, CryptoError> {
    random()
}

fn random<const N: usize>() -> Result<[u8; N], CryptoError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(failed)?;
    Ok(bytes)
}

fn failed(error: impl std::fmt::Display) -> CryptoError {
    CryptoError::Failed(error.to_string())
}

#[cfg(test)]
mod tests;
