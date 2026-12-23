/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:56.212787
+ Revised: 	2026/12/23 15:19:56.212787
*/

//! One preferences document per account. The server checks only that it is a JSON object of at
//! most 32 KiB, so a new preference in Kartres needs no server release. Every save names the
//! revision it replaces, and only one of two saves of the same revision wins: the store does it in
//! one `UPDATE … WHERE revision = $n`, with no read first.

use kartres_server_accounts::{AccountId, StoreFuture};
use serde_json::{Map, Value};

/// The largest document, as JSON text.
pub const DOCUMENT_LIMIT: usize = 32 * 1024;

/// A JSON object of at most [`DOCUMENT_LIMIT`] bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document(Map<String, Value>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DocumentError {
    #[error("Preferences are a JSON object.")]
    NotAnObject,
    #[error("Preferences are at most 32 KiB.")]
    TooLarge,
}

impl Document {
    pub fn parse(value: Value) -> Result<Self, DocumentError> {
        let Value::Object(object) = value else {
            return Err(DocumentError::NotAnObject);
        };
        if Value::Object(object.clone()).to_string().len() > DOCUMENT_LIMIT {
            return Err(DocumentError::TooLarge);
        }
        Ok(Self(object))
    }

    pub fn into_value(self) -> Value {
        Value::Object(self.0)
    }
}

/// The saved document and its revision; `{0, None}` before anything was saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub revision: i64,
    pub document: Option<Document>,
}

/// What a save did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saved {
    /// Saved under this new revision.
    Revision(i64),
    /// Another device saved first; this is what it saved.
    Changed(Preferences),
}

pub trait PreferenceStore: Send + Sync {
    fn preferences(&self, account: AccountId) -> StoreFuture<'_, Preferences>;
    /// Saves `document` if the stored revision is still `expected`.
    fn save(&self, account: AccountId, expected: i64, document: Document)
    -> StoreFuture<'_, Saved>;
    /// Empties the document and raises the revision, so a cached copy is never taken as current.
    fn clear(&self, account: AccountId) -> StoreFuture<'_, ()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    #[test]
    fn unit_only_an_object_of_at_most_32_kib_is_a_document() {
        assert_eq!(Document::parse(json!([1])), Err(DocumentError::NotAnObject));
        assert_eq!(
            Document::parse(json!("text")),
            Err(DocumentError::NotAnObject)
        );
        assert!(Document::parse(json!({"theme": "gruvbox_dark"})).is_ok());
        let fits = json!({"k": "x".repeat(DOCUMENT_LIMIT - 8)});
        assert_eq!(fits.to_string().len(), DOCUMENT_LIMIT);
        assert!(Document::parse(fits).is_ok());
        let over = json!({"k": "x".repeat(DOCUMENT_LIMIT - 7)});
        assert_eq!(Document::parse(over), Err(DocumentError::TooLarge));
    }

    proptest! {
        #[test]
        fn property_a_document_round_trips_unchanged(keys in proptest::collection::btree_map("[a-z]{1,8}", any::<i64>(), 0..20)) {
            let value = Value::Object(keys.into_iter().map(|(key, number)| (key, json!(number))).collect());
            prop_assert_eq!(Document::parse(value.clone()).unwrap().into_value(), value);
        }
    }
}
