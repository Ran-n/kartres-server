/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:57.995528
+ Revised: 	2026/12/24 03:25:06.817039
*/

//! Stripe's webhook: checking that a call is Stripe's, and reading which customer it is about. The
//! check follows <https://docs.stripe.com/webhooks#verify-manually>: HMAC-SHA256 of
//! `<timestamp>.<body>` under the endpoint's secret, compared in constant time, at most five minutes
//! old. Nothing else is taken from an event: events come twice and out of order, so the state is
//! asked from Stripe instead.

use data_encoding::HEXLOWER_PERMISSIVE;
use hmac::{Hmac, KeyInit, Mac};
use serde::Deserialize;
use serde_json::Value;
use sha2::Sha256;
use time::OffsetDateTime;

use crate::CustomerId;

/// Older or newer calls than this are refused, so a recorded one can't be sent again later.
const TOLERANCE_SECONDS: u64 = 5 * 60;

/// The events that can change a subscription.
const HANDLED: [&str; 4] = [
    "checkout.session.completed",
    "customer.subscription.created",
    "customer.subscription.updated",
    "customer.subscription.deleted",
];

/// The endpoint's signing secret (`whsec_…`). `Debug` prints `[redacted]`.
#[derive(Clone, PartialEq, Eq)]
pub struct WebhookSecret(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("This call isn't signed by Stripe.")]
pub struct BadSignature;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("That isn't a Stripe event.")]
pub struct BadEvent;

impl WebhookSecret {
    pub fn new(secret: String) -> Self {
        Self(secret)
    }

    /// Checks a call's `Stripe-Signature` against its body, byte for byte as it came.
    pub fn check(
        &self,
        header: &str,
        body: &[u8],
        now: OffsetDateTime,
    ) -> Result<(), BadSignature> {
        let entries = || header.split(',').filter_map(|entry| entry.split_once('='));
        let sent = entries()
            .find(|(name, _)| name.trim() == "t")
            .map(|(_, value)| value.trim())
            .ok_or(BadSignature)?;
        let seconds: i64 = sent.parse().map_err(|_| BadSignature)?;
        let right = self.mac(sent, body)?;
        // Several `v1` come while a secret is being replaced; one that fits is enough.
        let signed = entries()
            .filter(|(name, _)| name.trim() == "v1")
            .filter_map(|(_, value)| HEXLOWER_PERMISSIVE.decode(value.trim().as_bytes()).ok())
            .any(|signature| right.clone().verify_slice(&signature).is_ok());
        let fresh = now.unix_timestamp().abs_diff(seconds) <= TOLERANCE_SECONDS;
        if signed && fresh {
            Ok(())
        } else {
            Err(BadSignature)
        }
    }

    fn mac(&self, timestamp: &str, body: &[u8]) -> Result<Hmac<Sha256>, BadSignature> {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(self.0.as_bytes()).map_err(|_| BadSignature)?;
        mac.update(timestamp.as_bytes());
        mac.update(b".");
        mac.update(body);
        Ok(mac)
    }
}

impl std::fmt::Debug for WebhookSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    object: Value,
}

/// The customer whose subscription an event may have changed; `None` for any other event.
pub fn customer_of(body: &[u8]) -> Result<Option<CustomerId>, BadEvent> {
    let event: Event = serde_json::from_slice(body).map_err(|_| BadEvent)?;
    if !HANDLED.contains(&event.kind.as_str()) {
        return Ok(None);
    }
    let customer = event.data.object["customer"].as_str();
    Ok(customer.map(|id| CustomerId(id.to_owned())))
}

#[cfg(test)]
mod tests;
