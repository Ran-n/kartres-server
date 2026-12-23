/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:52.735278
+ Revised: 	2026/12/23 15:19:52.735278
*/

//! JSON log lines on standard error, filtered by `KARTRES_SERVER_LOG`. Lines name account ids, never
//! usernames, secrets or addresses.

use tracing_subscriber::EnvFilter;

/// Starts logging at `filter` (such as `info` or `kartres_server=debug`).
pub fn start(filter: &str) -> Result<(), String> {
    let filter = EnvFilter::try_new(filter)
        .map_err(|error| format!("KARTRES_SERVER_LOG is not a filter: {error}"))?;
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init()
        .map_err(|error| format!("Logging didn't start: {error}"))
}
