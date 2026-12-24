/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:52.645526
+ Revised: 	2026/12/24 14:00:49.785546
*/

//! The account service's composition root: settings, logging, wiring the stores and services into
//! the routes, and running until stopped.

pub mod command;
pub mod config;
pub mod logging;
pub mod owner;
pub mod server;

use std::sync::Arc;
use std::time::Duration;

use kartres_server_accounts::{AccountStore, Clock, SESSION_LIFETIME};
use kartres_server_api_shared::{AppState, Billing, Limits, Rooms};
use kartres_server_database::Database;
use kartres_server_passwords::Argon2Crypto;
use kartres_server_stripe::Stripe;
use time::OffsetDateTime;
use tokio::net::TcpListener;

use crate::config::{BillingConfig, Config};

/// Expired sessions are deleted this often.
const PURGE_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// The real clock.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// What the routes need besides the database.
pub struct Setup {
    pub max_accounts: i64,
    pub clock: Arc<dyn Clock>,
    pub billing: Option<BillingConfig>,
}

/// The state every route reads, on `database`.
pub fn state(database: Database, setup: Setup) -> Result<AppState, String> {
    let crypto = Argon2Crypto::new().map_err(|error| error.to_string())?;
    Ok(AppState {
        accounts: Arc::new(database.clone()),
        preferences: Arc::new(database.clone()),
        records: Arc::new(database.clone()),
        subscriptions: Arc::new(database),
        billing: setup.billing.map(billing).transpose()?,
        crypto: Arc::new(crypto),
        clock: setup.clock,
        limits: Arc::new(Limits::default()),
        rooms: Arc::new(Rooms::default()),
        max_accounts: setup.max_accounts,
    })
}

fn billing(config: BillingConfig) -> Result<Arc<Billing>, String> {
    let stripe = Stripe::new(config.stripe)?;
    Ok(Arc::new(Billing::new(Arc::new(stripe), config.webhook)))
}

/// Migrates, serves until a stop signal, then closes the pool.
pub async fn run(config: Config) -> Result<(), String> {
    let database = Database::connect(&config.database_url.0).map_err(|error| error.to_string())?;
    database
        .migrate()
        .await
        .map_err(|error| format!("The migrations failed: {error}"))?;
    // Before the port answers, so a stop sent at once is heard.
    let stop = server::stop_signal();
    let listener = TcpListener::bind(config.listen)
        .await
        .map_err(|error| format!("Can't listen on {}: {error}", config.listen))?;
    let setup = Setup {
        max_accounts: config.max_accounts,
        clock: Arc::new(SystemClock),
        billing: config.billing,
    };
    let subscribing = setup.billing.is_some();
    let state = state(database.clone(), setup)?;
    let purge = tokio::spawn(purge_sessions(database.clone()));
    tracing::info!(target: "kartres_server", listen = %config.listen, version = env!("CARGO_PKG_VERSION"), subscribing, "listening");
    let served = server::serve(listener, server::router(state), stop).await;
    purge.abort();
    database.close().await;
    tracing::info!(target: "kartres_server", "stopped");
    served.map_err(|error| format!("The server failed: {error}"))
}

/// Deletes sessions past their lifetime once a day, so tokens never used again don't stay forever.
async fn purge_sessions(database: Database) {
    let mut every = tokio::time::interval(PURGE_EVERY);
    loop {
        every.tick().await;
        match database
            .purge_sessions(OffsetDateTime::now_utc() - SESSION_LIFETIME)
            .await
        {
            Ok(count) => {
                tracing::info!(target: "kartres_server", count, "expired sessions deleted")
            }
            Err(error) => {
                tracing::error!(target: "kartres_server", %error, "expired sessions not deleted")
            }
        }
    }
}
