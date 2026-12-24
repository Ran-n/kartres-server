/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:49.033592
+ Revised: 	2026/12/24 12:40:11.840748
*/

//! Failed sign-ins and recoveries: 5 per username and 20 per address in 15 minutes, then 429. Only a
//! name that could be an account's (`Some`) is counted by name; anything else a caller sends as one
//! counts for its address alone, so nothing unchecked is kept in memory.

use kartres_server_accounts::Username;
use kartres_server_api_shared::{ApiError, AppState, ClientAddress, LOG, lock};

/// Refuses when the name or the address has used up its failures.
pub fn check(
    state: &AppState,
    name: Option<&Username>,
    address: ClientAddress,
) -> Result<(), ApiError> {
    let now = state.clock.now();
    lock(&state.limits.failures_by_address)
        .check(&address.0, now)
        .map_err(ApiError::too_many)?;
    let Some(name) = name else {
        return Ok(());
    };
    lock(&state.limits.failures_by_name)
        .check(name, now)
        .map_err(ApiError::too_many)
}

/// Counts a failure and answers with `wrong_credentials`. The log names neither the username nor
/// the address.
pub fn record(
    state: &AppState,
    name: Option<&Username>,
    address: ClientAddress,
    what: &str,
) -> ApiError {
    let now = state.clock.now();
    lock(&state.limits.failures_by_address).record(&address.0, now);
    if let Some(name) = name {
        lock(&state.limits.failures_by_name).record(name, now);
    }
    tracing::warn!(target: LOG, what, "credentials refused");
    ApiError::wrong_credentials()
}

/// A success forgets the name's failures.
pub fn clear(state: &AppState, name: Option<&Username>) {
    if let Some(name) = name {
        lock(&state.limits.failures_by_name).clear(name);
    }
}
