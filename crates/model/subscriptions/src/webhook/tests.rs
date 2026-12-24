/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:58.211572
+ Revised: 	2026/12/24 03:25:06.857231
*/

use super::*;
use proptest::prelude::*;

const BODY: &[u8] =
    br#"{"type":"customer.subscription.updated","data":{"object":{"customer":"cus_1"}}}"#;

fn secret() -> WebhookSecret {
    WebhookSecret::new("a signing secret".into())
}

fn at(seconds: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(seconds).unwrap()
}

fn signature(secret: &WebhookSecret, timestamp: &str, body: &[u8]) -> String {
    let mac = secret.mac(timestamp, body).unwrap();
    HEXLOWER_PERMISSIVE.encode(&mac.finalize().into_bytes())
}

/// Worked out with Python's `hmac`, so a mistake shared by signing and checking still shows.
#[test]
fn unit_a_signature_made_elsewhere_is_taken() {
    let header = "t=1800000000,v1=ef33e4959b60ec300b83bfa41255a82b47145ff5353667184d3830b3be3455c6";
    assert_eq!(secret().check(header, BODY, at(1_800_000_000)), Ok(()));
}

#[test]
fn unit_unknown_entries_and_a_second_secret_are_no_trouble() {
    let good = signature(&secret(), "1800000000", BODY);
    let old = signature(
        &WebhookSecret::new("the old one".into()),
        "1800000000",
        BODY,
    );
    let header =
        format!("v0=ff,payload=a25aefc6, t=1800000000,v1={old},v1={good},destination=we_1");
    assert_eq!(secret().check(&header, BODY, at(1_800_000_000)), Ok(()));
}

#[test]
fn unit_a_forged_changed_or_incomplete_call_is_refused() {
    let good = signature(&secret(), "1800000000", BODY);
    let other = signature(&WebhookSecret::new("another".into()), "1800000000", BODY);
    let headers = [
        String::new(),
        "t=1800000000".into(),
        format!("v1={good}"),
        format!("t=1800000001,v1={good}"),
        format!("t=1800000000,v0={good}"),
        format!("t=1800000000,v1={other}"),
        format!("t=1800000000,v1={}", &good[..32]),
        format!("t=soon,v1={good}"),
        "t=1800000000,v1=not hex".into(),
    ];
    for header in headers {
        let checked = secret().check(&header, BODY, at(1_800_000_000));
        assert_eq!(checked, Err(BadSignature), "{header}");
    }
    let header = format!("t=1800000000,v1={good}");
    let changed = [BODY, b" "].concat();
    assert!(
        secret()
            .check(&header, &changed, at(1_800_000_000))
            .is_err()
    );
}

#[test]
fn unit_a_call_is_taken_for_five_minutes() {
    let header = format!(
        "t=1800000000,v1={}",
        signature(&secret(), "1800000000", BODY)
    );
    let check = |now| secret().check(&header, BODY, at(now)).is_ok();
    assert!(check(1_800_000_300) && check(1_799_999_700));
    assert!(!check(1_800_000_301) && !check(1_799_999_699));
}

#[test]
fn unit_the_customer_is_read_from_the_events_that_matter() {
    let customer = |body: &str| customer_of(body.as_bytes());
    let of =
        |kind: &str| format!(r#"{{"type":"{kind}","data":{{"object":{{"customer":"cus_1"}}}}}}"#);
    for kind in HANDLED {
        assert_eq!(customer(&of(kind)), Ok(Some(CustomerId("cus_1".into()))));
    }
    assert_eq!(customer(&of("invoice.paid")), Ok(None));
    let without = r#"{"type":"checkout.session.completed","data":{"object":{"customer":null}}}"#;
    assert_eq!(customer(without), Ok(None));
    assert_eq!(customer("{}"), Err(BadEvent));
    assert_eq!(customer("not json"), Err(BadEvent));
}

#[test]
fn unit_debug_never_shows_the_secret() {
    assert_eq!(format!("{:?}", secret()), "[redacted]");
}

proptest! {
    #[test]
    fn property_only_the_signed_body_passes(body in any::<Vec<u8>>(), other in any::<Vec<u8>>()) {
        let header = format!("t=1800000000,v1={}", signature(&secret(), "1800000000", &body));
        let now = at(1_800_000_000);
        prop_assert!(secret().check(&header, &body, now).is_ok());
        prop_assert_eq!(secret().check(&header, &other, now).is_ok(), other == body);
    }

    #[test]
    fn property_no_header_breaks_the_check(header in ".*") {
        prop_assert!(secret().check(&header, BODY, at(1_800_000_000)).is_err());
    }
}
