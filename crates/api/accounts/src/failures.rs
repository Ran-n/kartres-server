/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:49.033592
+ Revised: 	2026/12/23 15:19:49.033592
*/

//! Failed sign-ins and recoveries: 5 per username and 20 per address in 15 minutes, then 429.

use kartres_server_api_shared::{ApiError, AppState, ClientAddress, LOG, lock};

/// Refuses when the name or the address has used up its failures.
pub fn check(state: &AppState, name: &str, address: ClientAddress) -> Result<(), ApiError> {
    let now = state.clock.now();
    lock(&state.limits.failures_by_address)
        .check(&address.0, now)
        .map_err(ApiError::too_many)?;
    lock(&state.limits.failures_by_name)
        .check(&name.to_lowercase(), now)
        .map_err(ApiError::too_many)
}

/// Counts a failure and answers with `wrong_credentials`. The log names neither the username nor
/// the address.
pub fn record(state: &AppState, name: &str, address: ClientAddress, what: &str) -> ApiError {
    let now = state.clock.now();
    lock(&state.limits.failures_by_address).record(&address.0, now);
    lock(&state.limits.failures_by_name).record(&name.to_lowercase(), now);
    tracing::warn!(target: LOG, what, "credentials refused");
    ApiError::wrong_credentials()
}

/// A success forgets the name's failures.
pub fn clear(state: &AppState, name: &str) {
    lock(&state.limits.failures_by_name).clear(&name.to_lowercase());
}
