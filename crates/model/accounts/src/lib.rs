/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.949801
+ Revised: 	2026/12/24 14:00:50.560869
*/

//! The rules of a Kartres account: what a username, password, token and recovery code may be, when a
//! session ends, how many failures an address or a name may cause, and the store and services the
//! rules need. Pure: the clock, the randomness and the password hash come in through traits.

mod device;
mod limits;
mod password;
mod secrets;
mod services;
mod session;
mod store;
mod username;

pub use device::DeviceName;
pub use limits::{Limiter, Refused, RetryAfter, Window};
pub use password::Password;
pub use secrets::{RecoveryCode, SecretHash, Token};
pub use services::{Clock, Crypto, CryptoError, CryptoFuture};
pub use session::{SESSION_LIFETIME, TOUCH_INTERVAL, is_expired, needs_touch};
pub use store::{
    Account, AccountId, AccountStore, Credentials, NewAccount, NewSession, Recovery, SessionId,
    SessionInfo, SessionRow, StoreError, StoreFuture,
};
pub use username::Username;

/// Why a value from a request was refused, with the API's error code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RuleError {
    #[error("A username is 3 to 32 of a-z, 0-9, _ and -, starting with a letter.")]
    BadUsername,
    #[error("A password is 10 to 128 characters and isn't the username.")]
    WeakPassword,
    #[error("A device name is 1 to 64 characters, with no control characters.")]
    BadDeviceName,
    #[error("That isn't a token Kartres gave out.")]
    BadToken,
    #[error("That isn't a recovery code Kartres gave out.")]
    BadRecoveryCode,
}

impl RuleError {
    /// The `snake_case` code the API answers with.
    pub fn code(self) -> &'static str {
        match self {
            Self::BadUsername => "bad_username",
            Self::WeakPassword => "weak_password",
            Self::BadDeviceName => "bad_device_name",
            Self::BadToken => "invalid_token",
            Self::BadRecoveryCode => "wrong_credentials",
        }
    }
}
