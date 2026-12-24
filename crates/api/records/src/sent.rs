/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/24 12:58:07.726122
+ Revised: 	2026/12/24 13:29:42.529362
*/

//! Reading a sent batch without letting its text grow in memory: records past the most a request may
//! hold, and lists or objects where a time belongs, are read over and never built.

use std::fmt;

use kartres_server_records::MOST_RECORDS;
use serde::Deserializer;
use serde::de::{Error, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::Sent;

/// The records sent; of too many only one more than allowed, enough to refuse them.
pub fn records<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Sent>, D::Error> {
    deserializer.deserialize_seq(Records)
}

/// A whole number, or `None` for any other JSON value.
pub fn whole_number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
    deserializer.deserialize_any(WholeNumber)
}

struct Records;

impl<'de> Visitor<'de> for Records {
    type Value = Vec<Sent>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list of records")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Self::Value, A::Error> {
        let mut records = Vec::new();
        while records.len() <= MOST_RECORDS {
            match list.next_element()? {
                Some(record) => records.push(record),
                None => return Ok(records),
            }
        }
        while list.next_element::<IgnoredAny>()?.is_some() {}
        Ok(records)
    }
}

struct WholeNumber;

impl<'de> Visitor<'de> for WholeNumber {
    type Value = Option<i64>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_i64<E: Error>(self, number: i64) -> Result<Self::Value, E> {
        Ok(Some(number))
    }

    fn visit_u64<E: Error>(self, number: u64) -> Result<Self::Value, E> {
        Ok(i64::try_from(number).ok())
    }

    fn visit_f64<E: Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_bool<E: Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_str<E: Error>(self, _: &str) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_unit<E: Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Self::Value, A::Error> {
        while list.next_element::<IgnoredAny>()?.is_some() {}
        Ok(None)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<Self::Value, A::Error> {
        while object.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use crate::Batch;

    fn read(text: &str) -> Batch {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn unit_a_time_is_a_whole_number_or_nothing() {
        let cases = [
            ("7", Some(7)),
            ("-7", Some(-7)),
            ("9223372036854775808", None),
            ("1.5", None),
            ("\"7\"", None),
            ("null", None),
            ("true", None),
            ("[0,[0],0]", None),
            ("{\"a\":{\"b\":[1]}}", None),
        ];
        for (at, expected) in cases {
            let batch = read(&format!(
                r#"{{"records":[{{"id":"a","at":{at},"event":{{}}}}]}}"#
            ));
            assert_eq!(batch.records[0].at, expected, "{at}");
            assert!(batch.records[0].event.is_some());
        }
        assert_eq!(read(r#"{"records":[{"id":"a"}]}"#).records[0].at, None);
    }

    #[test]
    fn unit_of_too_many_records_one_more_than_allowed_is_kept() {
        let many = vec![r#"{"id":"a"}"#; 5_000].join(",");
        assert_eq!(
            read(&format!(r#"{{"records":[{many}]}}"#)).records.len(),
            501
        );
    }
}
