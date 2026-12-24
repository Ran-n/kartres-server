/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:50.509468
+ Revised: 	2026/12/24 03:25:05.711234
*/

//! The objects several routes show: the account, a session, the subscription and a record.

use kartres_server_accounts::{Account, AccountId, SessionId, SessionInfo};
use kartres_server_records::Record;
use kartres_server_subscriptions::{Source, Subscription};
use serde::Serialize;
use serde_json::value::RawValue;
use time::OffsetDateTime;

use crate::{ApiError, AppState};

/// A time as every answer writes it, RFC 3339 in UTC: `2027-01-15T08:00:00Z`. The bodies hold this and not the
/// time itself, whose own serialization is another format.
#[derive(Clone, Copy, Serialize)]
pub struct Timestamp(#[serde(with = "time::serde::rfc3339")] OffsetDateTime);

impl From<OffsetDateTime> for Timestamp {
    fn from(at: OffsetDateTime) -> Self {
        Self(at)
    }
}

/// An account as every route shows it.
#[derive(Serialize)]
pub struct AccountBody {
    pub username: String,
    pub created_at: Timestamp,
    pub subscription: SubscriptionBody,
}

impl AccountBody {
    pub fn new(account: Account, subscription: Subscription) -> Self {
        Self {
            username: account.username,
            created_at: account.created_at.into(),
            subscription: subscription.into(),
        }
    }

    /// The account and what it is subscribed to now.
    pub async fn read(state: &AppState, account: AccountId) -> Result<Self, ApiError> {
        let held = state.subscriptions.held(account).await?;
        let subscription = held.subscription(state.clock.now());
        Ok(Self::new(
            state.accounts.account(account).await?,
            subscription,
        ))
    }
}

#[derive(Serialize)]
pub struct SubscriptionBody {
    pub active: bool,
    pub until: Option<Timestamp>,
    pub renews: bool,
    pub source: Option<&'static str>,
}

impl From<Subscription> for SubscriptionBody {
    fn from(subscription: Subscription) -> Self {
        Self {
            active: subscription.active,
            until: subscription.until.map(Into::into),
            renews: subscription.renews,
            source: subscription.source.map(Source::name),
        }
    }
}

#[derive(Serialize)]
pub struct SessionBody {
    pub device_name: String,
    pub created_at: Timestamp,
    pub last_used_at: Timestamp,
    pub current: bool,
}

impl SessionBody {
    /// `session` as the device asking with session `asking` sees it.
    pub fn new(session: SessionInfo, asking: SessionId) -> Self {
        let current = session.id == asking;
        Self {
            device_name: session.device_name,
            created_at: session.created_at.into(),
            last_used_at: session.last_used_at.into(),
            current,
        }
    }
}

/// A record of the training log, its event as the text that was sent.
#[derive(Serialize)]
pub struct RecordBody {
    pub id: String,
    pub at: i64,
    pub event: Box<RawValue>,
}

impl RecordBody {
    pub fn all(records: Vec<Record>) -> Result<Vec<Self>, ApiError> {
        records.into_iter().map(Self::new).collect()
    }

    fn new(record: Record) -> Result<Self, ApiError> {
        Ok(Self {
            id: record.id.to_string(),
            at: record.at,
            event: RawValue::from_string(record.event).map_err(ApiError::internal)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_a_time_is_written_in_rfc_3339() {
        let whole = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let written = |at| serde_json::to_string(&Timestamp::from(at)).unwrap();
        assert_eq!(written(whole), "\"2027-01-15T08:00:00Z\"");
        let part = whole + time::Duration::microseconds(123_450);
        assert_eq!(written(part), "\"2027-01-15T08:00:00.12345Z\"");
    }
}
