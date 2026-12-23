/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:56.760676
+ Revised: 	2026/12/23 15:19:56.760676
*/

use super::*;
use proptest::prelude::*;

const ID: &str = "0193f0a0-7c4e-7000-8000-000000000001";

fn reason(id: &str, at: Option<i64>, event: &str) -> &'static str {
    Record::parse(id, at, event).unwrap_err().reason
}

#[test]
fn unit_a_record_keeps_its_event_as_sent() {
    let event = r#"{ "kind":"set", "reps": 8.0, "note": "a\u0000b", "kind":"set" }"#;
    let record = Record::parse(ID, Some(-5), event).unwrap();
    assert_eq!(record.event, event);
    assert_eq!((record.id.to_string().as_str(), record.at), (ID, -5));
}

#[test]
fn unit_each_bad_part_is_named_with_the_id() {
    assert_eq!(reason("7", Some(1), "{}"), "its id must be a UUID");
    let without_dashes = ID.replace('-', "");
    assert_eq!(
        reason(&without_dashes, Some(1), "{}"),
        "its id must be a UUID"
    );
    assert_eq!(reason(ID, None, "{}"), "its at must be whole Unix seconds");
    for event in ["[]", "null", "\"text\"", "3"] {
        assert_eq!(
            reason(ID, Some(1), event),
            "its event must be a JSON object"
        );
    }
    let refused = Record::parse(ID, Some(1), "[]").unwrap_err();
    assert!(refused.to_string().contains(ID));
    let long = Record::parse(&"x".repeat(5_000), Some(1), "{}").unwrap_err();
    assert!(long.to_string().len() < 200);
}

#[test]
fn unit_an_event_is_at_most_64_kib_of_text() {
    let of = |size: usize| format!("{{\"k\":\"{}\"}}", "x".repeat(size - 8));
    assert!(Record::parse(ID, Some(1), &of(EVENT_LIMIT)).is_ok());
    assert_eq!(
        reason(ID, Some(1), &of(EVENT_LIMIT + 1)),
        "its event is over 64 KiB"
    );
}

#[test]
fn unit_an_event_other_readers_choke_on_is_refused() {
    let deep = format!("{{\"k\":{}{}}}", "[".repeat(5_000), "]".repeat(5_000));
    for event in [deep.as_str(), r#"{"k":"\ud800"}"#, r#"{"k":1e999}"#] {
        assert_eq!(reason(ID, Some(1), event), "its event can't be read");
    }
}

proptest! {
    #[test]
    fn property_any_uuid_and_time_is_taken(bytes in any::<[u8; 16]>(), at in any::<i64>()) {
        let id = Uuid::from_bytes(bytes);
        let record = Record::parse(&id.to_string().to_uppercase(), Some(at), "{}").unwrap();
        prop_assert_eq!((record.id, record.at), (id, at));
    }
}
