/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:52.298824
+ Revised: 	2026/12/23 15:19:52.298824
*/

//! The service's settings, from `KARTRES_SERVER_*` environment variables. A bad value stops the start
//! with a sentence naming the variable. An empty variable counts as not set.

use std::net::SocketAddr;
use std::time::Duration;

use kartres_server_stripe::{API, SecretKey, StripeSettings};
use kartres_server_subscriptions::WebhookSecret;

pub const DATABASE_URL: &str = "KARTRES_SERVER_DATABASE_URL";
pub const LISTEN: &str = "KARTRES_SERVER_LISTEN";
pub const MAX_ACCOUNTS: &str = "KARTRES_SERVER_MAX_ACCOUNTS";
pub const LOG: &str = "KARTRES_SERVER_LOG";
pub const STRIPE_KEY: &str = "KARTRES_SERVER_STRIPE_KEY";
pub const STRIPE_WEBHOOK_SECRET: &str = "KARTRES_SERVER_STRIPE_WEBHOOK_SECRET";
pub const STRIPE_PRICE: &str = "KARTRES_SERVER_STRIPE_PRICE";
pub const PUBLIC_URL: &str = "KARTRES_SERVER_PUBLIC_URL";
/// Another address for Stripe's API: only for tests.
pub const STRIPE_API: &str = "KARTRES_SERVER_STRIPE_API";

const DEFAULT_LISTEN: &str = "127.0.0.1:8092";
const DEFAULT_MAX_ACCOUNTS: i64 = 1_000;
const DEFAULT_LOG: &str = "info";
/// How long one request to Stripe may take; it answers in well under a second.
const STRIPE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: DatabaseUrl,
    pub listen: SocketAddr,
    pub max_accounts: i64,
    pub log: String,
    /// `None`: subscribing isn't open.
    pub billing: Option<BillingConfig>,
}

/// The database's address, which can hold a password. `Debug` prints `[redacted]`.
#[derive(Clone)]
pub struct DatabaseUrl(pub String);

impl std::fmt::Debug for DatabaseUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

/// Stripe's settings, all of them.
#[derive(Clone, Debug)]
pub struct BillingConfig {
    pub stripe: StripeSettings,
    pub webhook: WebhookSecret,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("{DATABASE_URL} is not set; set it to the PostgreSQL URL, as in .env.example.")]
    MissingDatabase,
    #[error("{LISTEN} must be an address and port such as {DEFAULT_LISTEN}, not {0:?}.")]
    BadListen(String),
    #[error("{MAX_ACCOUNTS} must be a whole number of at least 0, not {0:?}.")]
    BadMaxAccounts(String),
    #[error(
        "{0} is not set. The Stripe settings go together: set {STRIPE_KEY}, {STRIPE_WEBHOOK_SECRET}, {STRIPE_PRICE} and {PUBLIC_URL}, or none of them."
    )]
    MissingStripe(&'static str),
    #[error("{0} must be an https:// address without a path or a query, not {1:?}.")]
    BadAddress(&'static str, String),
}

impl Config {
    /// Reads the settings through `variable`, which returns a variable's value if it is set.
    pub fn read(variable: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let variable = |name: &str| variable(name).filter(|value| !value.trim().is_empty());
        let database_url = variable(DATABASE_URL).ok_or(ConfigError::MissingDatabase)?;
        let listen = variable(LISTEN).unwrap_or_else(|| DEFAULT_LISTEN.into());
        let listen = listen.parse().map_err(|_| ConfigError::BadListen(listen))?;
        let max_accounts = match variable(MAX_ACCOUNTS) {
            None => DEFAULT_MAX_ACCOUNTS,
            Some(text) => text
                .parse()
                .ok()
                .filter(|count| *count >= 0)
                .ok_or(ConfigError::BadMaxAccounts(text))?,
        };
        Ok(Self {
            database_url: DatabaseUrl(database_url),
            listen,
            max_accounts,
            log: variable(LOG).unwrap_or_else(|| DEFAULT_LOG.into()),
            billing: billing(variable)?,
        })
    }
}

/// All of Stripe's settings, or `None` when none is set.
fn billing(
    variable: impl Fn(&str) -> Option<String>,
) -> Result<Option<BillingConfig>, ConfigError> {
    let names = [STRIPE_KEY, STRIPE_WEBHOOK_SECRET, STRIPE_PRICE, PUBLIC_URL];
    if names.iter().all(|name| variable(name).is_none()) {
        return Ok(None);
    }
    let needed = |name| variable(name).ok_or(ConfigError::MissingStripe(name));
    let [key, webhook, price, public_url] = names.map(needed);
    let stripe = StripeSettings {
        key: SecretKey::new(key?),
        price: price?,
        public_url: address(PUBLIC_URL, public_url?)?,
        api: address(
            STRIPE_API,
            variable(STRIPE_API).unwrap_or_else(|| API.into()),
        )?,
        timeout: STRIPE_TIMEOUT,
    };
    Ok(Some(BillingConfig {
        stripe,
        webhook: WebhookSecret::new(webhook?),
    }))
}

/// `https://<host>`, or plain `http://` on this computer only: the key and the return pages never
/// cross a network in the clear.
fn address(name: &'static str, text: String) -> Result<String, ConfigError> {
    let plain = text.trim_end_matches('/');
    let bare = |rest: &str| !rest.is_empty() && !rest.contains(['/', '?', '#', '@', ' ']);
    let local = |rest: &str| matches!(rest.split(':').next(), Some("127.0.0.1" | "localhost"));
    let good = match (
        plain.strip_prefix("https://"),
        plain.strip_prefix("http://"),
    ) {
        (Some(rest), _) => bare(rest),
        (_, Some(rest)) => bare(rest) && local(rest),
        _ => false,
    };
    if good {
        Ok(plain.to_owned())
    } else {
        Err(ConfigError::BadAddress(name, text))
    }
}

#[cfg(test)]
mod tests;
