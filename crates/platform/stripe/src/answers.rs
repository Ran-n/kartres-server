/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:01.041747
+ Revised: 	2026/12/24 03:25:07.055664
*/

//! Reading Stripe's answers. Only what is used is read; anything missing is an error for the log.

use kartres_server_subscriptions::{Offer, PaymentError, StripeState};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use time::OffsetDateTime;

#[derive(Deserialize)]
struct List<T> {
    data: Vec<T>,
}

#[derive(Deserialize)]
struct Identified {
    id: String,
}

#[derive(Deserialize)]
struct Price {
    active: bool,
    unit_amount: Option<i64>,
    currency: String,
    recurring: Option<Recurring>,
}

#[derive(Deserialize)]
struct Recurring {
    interval: String,
}

#[derive(Deserialize)]
struct Subscription {
    id: String,
    status: String,
    cancel_at: Option<i64>,
    cancel_at_period_end: bool,
    items: List<Item>,
}

/// The period's end is on the items, not on the subscription (since API version 2025-03-31).
#[derive(Deserialize)]
struct Item {
    current_period_end: i64,
}

/// The price as an offer; `None` when it is archived, not recurring or not one fixed amount.
pub fn offer(answer: Value) -> Result<Option<Offer>, PaymentError> {
    let price: Price = read(answer)?;
    let offer = match (price.active, price.unit_amount, price.recurring) {
        (true, Some(amount), Some(recurring)) => Some(Offer {
            amount,
            currency: price.currency,
            interval: recurring.interval,
        }),
        _ => None,
    };
    Ok(offer)
}

pub fn subscriptions(answer: Value) -> Result<Vec<StripeState>, PaymentError> {
    let list: List<Subscription> = read(answer)?;
    list.data.into_iter().map(state).collect()
}

fn state(subscription: Subscription) -> Result<StripeState, PaymentError> {
    let ends = subscription.items.data.iter();
    let end = ends.map(|item| item.current_period_end).max();
    let period_end = time(end.ok_or_else(|| unexpected("a subscription without items"))?)?;
    Ok(StripeState {
        id: subscription.id,
        status: subscription.status,
        period_end,
        cancel_at: subscription.cancel_at.map(time).transpose()?,
        cancel_at_period_end: subscription.cancel_at_period_end,
    })
}

/// The ids in a list answer.
pub fn ids(answer: &Value) -> Result<Vec<String>, PaymentError> {
    let list: List<Identified> = read(answer.clone())?;
    Ok(list.data.into_iter().map(|each| each.id).collect())
}

pub fn text(answer: &Value, field: &str) -> Result<String, PaymentError> {
    let text = answer[field].as_str().map(str::to_owned);
    text.ok_or_else(|| unexpected(format!("no {field}")))
}

fn time(seconds: i64) -> Result<OffsetDateTime, PaymentError> {
    OffsetDateTime::from_unix_timestamp(seconds).map_err(|_| unexpected("a time out of range"))
}

fn read<T: DeserializeOwned>(answer: Value) -> Result<T, PaymentError> {
    serde_json::from_value(answer).map_err(unexpected)
}

fn unexpected(what: impl std::fmt::Display) -> PaymentError {
    PaymentError::Unavailable(format!("Stripe's answer wasn't the expected one: {what}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn price(amount: Value, recurring: Value) -> Value {
        json!({"active": true, "unit_amount": amount, "currency": "eur", "recurring": recurring})
    }

    #[test]
    fn unit_only_an_active_recurring_fixed_price_is_an_offer() {
        let monthly = json!({"interval": "month"});
        let good = offer(price(json!(299), monthly.clone())).unwrap();
        assert_eq!(good.unwrap().amount, 299);
        let mut archived = price(json!(299), monthly.clone());
        archived["active"] = json!(false);
        let once = price(json!(299), Value::Null);
        let tiered = price(Value::Null, monthly);
        for bad in [archived, once, tiered] {
            assert_eq!(offer(bad), Ok(None));
        }
    }

    #[test]
    fn unit_the_period_ends_with_its_last_item() {
        let answer = json!({"data": [{"id": "sub_1", "status": "active", "cancel_at": 1_800_000_050,
            "cancel_at_period_end": false,
            "items": {"data": [{"current_period_end": 1_800_000_000}, {"current_period_end": 1_800_000_100}]}}]});
        let read = &subscriptions(answer).unwrap()[0];
        assert_eq!(read.period_end.unix_timestamp(), 1_800_000_100);
        assert_eq!(read.cancel_at.unwrap().unix_timestamp(), 1_800_000_050);
    }

    #[test]
    fn unit_an_answer_of_another_shape_is_an_error() {
        assert!(offer(json!({})).is_err());
        assert!(subscriptions(Value::Null).is_err());
        let empty = json!({"data": [{"id": "sub_1", "status": "active", "cancel_at": null,
            "cancel_at_period_end": false, "items": {"data": []}}]});
        assert!(subscriptions(empty).is_err());
        assert!(text(&json!({"url": 3}), "url").is_err());
        assert!(ids(&json!({"data": [{}]})).is_err());
    }
}
