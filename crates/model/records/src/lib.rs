/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:56.564529
+ Revised: 	2026/12/23 15:19:56.564529
*/

//! The training log: records made on the devices, kept in the order the server received them. The
//! server never interprets an event: it checks that it is a JSON object of at most 64 KiB and gives
//! back the text it got, so a new kind of event needs no server release.

use kartres_server_accounts::{AccountId, StoreFuture};
use serde_json::Value;
pub use uuid::Uuid;

/// The most records one request sends or gets.
pub const MOST_RECORDS: usize = 500;
/// The largest event, as JSON text.
pub const EVENT_LIMIT: usize = 64 * 1024;
/// The most records an account holds: many years of training.
pub const ACCOUNT_LIMIT: i64 = 200_000;

/// How much of a refused id an error repeats.
const SHOWN_ID: usize = 64;
/// `8-4-4-4-12` hex digits: the only way of writing an id that is taken.
const ID_LENGTH: usize = 36;

/// One record of the log; only [`Record::parse`] builds one from a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Made on the device; sending it again changes nothing.
    pub id: Uuid,
    /// Unix seconds, by the device's clock.
    pub at: i64,
    /// A JSON object, as the text that was sent.
    pub event: String,
}

/// Why a record was refused, naming it by its id.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Record {id:?} was refused: {reason}.")]
pub struct BadRecord {
    pub id: String,
    pub reason: &'static str,
}

impl Record {
    /// Checks a record as it was sent; `at` is `None` when it wasn't a whole number.
    pub fn parse(id: &str, at: Option<i64>, event: &str) -> Result<Self, BadRecord> {
        let refuse = |reason| BadRecord {
            id: id.chars().take(SHOWN_ID).collect(),
            reason,
        };
        let parsed = Some(id)
            .filter(|id| id.len() == ID_LENGTH)
            .and_then(|id| Uuid::try_parse(id).ok())
            .ok_or_else(|| refuse("its id must be a UUID"))?;
        let at = at.ok_or_else(|| refuse("its at must be whole Unix seconds"))?;
        if event.len() > EVENT_LIMIT {
            return Err(refuse("its event is over 64 KiB"));
        }
        // Read in full, not only for its first character: an event no JSON reader takes back (a lone
        // surrogate, a number out of range, very deep nesting) would block the account's devices.
        match serde_json::from_str::<Value>(event) {
            Ok(Value::Object(_)) => Ok(Self {
                id: parsed,
                at,
                event: event.to_owned(),
            }),
            Ok(_) => Err(refuse("its event must be a JSON object")),
            Err(_) => Err(refuse("its event can't be read")),
        }
    }
}

/// What sending records did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appended {
    /// This many were new.
    Kept(u64),
    /// The new ones would take the account past [`ACCOUNT_LIMIT`]; none was kept.
    Full,
}

/// A stretch of the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub records: Vec<Record>,
    /// Ask after this number for what follows.
    pub next: i64,
    /// Whether more records are waiting after `next`.
    pub more: bool,
}

pub trait RecordStore: Send + Sync {
    /// Adds the records the account doesn't hold yet, numbered on from its last one, all or none.
    /// Two calls for one account take turns, so a number is never seen before a lower one.
    fn append(&self, account: AccountId, records: Vec<Record>) -> StoreFuture<'_, Appended>;
    /// Up to `limit` records after number `after`; fewer when they are large.
    fn records(&self, account: AccountId, after: i64, limit: i64) -> StoreFuture<'_, Page>;
}

#[cfg(test)]
mod tests;
