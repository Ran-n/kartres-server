/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:50.939481
+ Revised: 	2026/12/24 14:00:49.596617
*/

//! What every route shares: the application state, the one error answer, JSON bodies, the bearer
//! token, the client's address, room for large bodies and payments.

mod auth;
mod billing;
mod bodies;
mod client;
mod download;
mod error;
mod json;
mod query;
mod rooms;
mod state;

pub use auth::Authenticated;
pub use billing::{Billing, LARGE_EVENTS, delete_account, refresh};
pub use bodies::{AccountBody, RecordBody, SessionBody, SubscriptionBody, Timestamp};
pub use client::ClientAddress;
pub use download::{Reader, download};
pub use error::ApiError;
pub use json::Json;
pub use query::{Query, RawBody};
pub use rooms::{BRIEFLY, Page, Rooms, SENDING, SMALL, UPLOADS, patience, within};
pub use state::{AppState, Limits, lock};

/// The log target every route writes to.
pub const LOG: &str = "kartres_server::api";
