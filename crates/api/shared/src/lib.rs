/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:50.939481
+ Revised: 	2026/12/24 03:25:05.753497
*/

//! What every route shares: the application state, the one error answer, JSON bodies, the bearer
//! token, the client's address and payments.

mod auth;
mod billing;
mod bodies;
mod client;
mod error;
mod json;
mod query;
mod state;

pub use auth::Authenticated;
pub use billing::{Billing, delete_account, refresh};
pub use bodies::{AccountBody, RecordBody, SessionBody, SubscriptionBody, Timestamp};
pub use client::ClientAddress;
pub use error::ApiError;
pub use json::Json;
pub use query::{Query, RawBody};
pub use state::{AppState, Limits, lock};

/// The log target every route writes to.
pub const LOG: &str = "kartres_server::api";
