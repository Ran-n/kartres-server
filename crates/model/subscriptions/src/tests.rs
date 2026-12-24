/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:57.862555
+ Revised: 	2026/12/24 03:25:06.778698
*/

use super::*;

fn at(day: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap() + Duration::days(day)
}

fn state(id: &str, status: &str, ends: i64) -> StripeState {
    StripeState {
        id: id.into(),
        status: status.into(),
        period_end: at(ends),
        cancel_at: None,
        cancel_at_period_end: false,
    }
}

/// Paid until a day, and renewing then.
fn paid(until: i64) -> Held {
    Held {
        stripe: Some(StripeSubscription {
            id: "sub_1".into(),
            until: at(until),
            renews: true,
        }),
        ..Held::default()
    }
}

/// Paid until a day, and cancelled.
fn ending(until: i64) -> Held {
    let mut held = paid(until);
    if let Some(paid) = &mut held.stripe {
        paid.renews = false;
    }
    held
}

#[test]
fn unit_without_anything_every_part_is_empty() {
    let none = Held::default().subscription(at(0));
    assert_eq!(none, Subscription::default());
    assert!(!none.active && none.until.is_none() && none.source.is_none());
}

#[test]
fn unit_a_renewing_subscription_outlives_its_period_by_the_grace() {
    let held = paid(30);
    let now = held.subscription(at(1));
    assert_eq!(
        (now.active, now.until, now.renews),
        (true, Some(at(30)), true)
    );
    assert_eq!(now.source, Some(Source::Stripe));
    assert!(held.subscription(at(32)).active);
    assert_eq!(held.subscription(at(33)), Subscription::default());
}

#[test]
fn unit_a_cancelled_subscription_ends_with_its_period() {
    let held = ending(30);
    assert!(held.subscription(at(29)).active);
    assert!(!held.subscription(at(30)).active);
}

#[test]
fn unit_a_grant_counts_until_it_ends_and_after_a_paid_one() {
    let mut held = ending(5);
    held.granted_until = Some(at(10));
    assert_eq!(held.subscription(at(1)).source, Some(Source::Stripe));
    let then = held.subscription(at(6));
    assert_eq!(
        (then.source, then.until),
        (Some(Source::Granted), Some(at(10)))
    );
    assert_eq!(held.subscription(at(10)), Subscription::default());
}

#[test]
fn unit_only_live_statuses_count() {
    for status in ["active", "trialing", "past_due"] {
        assert!(
            current(vec![state("sub_1", status, 30)]).is_some(),
            "{status}"
        );
    }
    for status in [
        "canceled",
        "unpaid",
        "incomplete",
        "incomplete_expired",
        "paused",
        "new",
    ] {
        assert!(
            current(vec![state("sub_1", status, 30)]).is_none(),
            "{status}"
        );
    }
}

#[test]
fn unit_an_ended_subscription_never_hides_a_live_one() {
    let states = vec![
        state("sub_new", "active", 30),
        state("sub_old", "canceled", 60),
    ];
    assert_eq!(current(states).unwrap().id, "sub_new");
}

#[test]
fn unit_either_way_of_cancelling_stops_the_renewal() {
    let mut at_period_end = state("sub_1", "active", 30);
    at_period_end.cancel_at_period_end = true;
    let live = current(vec![at_period_end]).unwrap();
    assert_eq!((live.renews, live.until), (false, at(30)));
    let mut dated = state("sub_1", "active", 30);
    dated.cancel_at = Some(at(12));
    let live = current(vec![dated]).unwrap();
    assert_eq!((live.renews, live.until), (false, at(12)));
}

#[test]
fn unit_an_unknown_language_is_english() {
    for language in Language::ALL {
        assert_eq!(Language::of(language.code()), language);
    }
    assert_eq!(Language::of("xx"), Language::English);
    assert_eq!(Language::of(""), Language::English);
}
