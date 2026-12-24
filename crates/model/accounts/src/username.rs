/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:56.003740
+ Revised: 	2026/12/24 12:40:18.764166
*/

//! A username: lower-cased, 3 to 32 of `a-z 0-9 _ -`, starting with a letter.

use crate::RuleError;

/// A username that passed the rules; only [`Username::parse`] builds one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Username(String);

const SHORTEST: usize = 3;
const LONGEST: usize = 32;

impl Username {
    /// Lower-cases `raw` and checks it against the rules.
    pub fn parse(raw: &str) -> Result<Self, RuleError> {
        let name = raw.to_lowercase();
        let allowed =
            |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-';
        let starts_with_letter = name.chars().next().is_some_and(|c| c.is_ascii_lowercase());
        let fits = (SHORTEST..=LONGEST).contains(&name.len());
        if fits && starts_with_letter && name.chars().all(allowed) {
            Ok(Self(name))
        } else {
            Err(RuleError::BadUsername)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn unit_length_is_checked_at_each_edge() {
        assert!(Username::parse("ab").is_err());
        assert!(Username::parse("abc").is_ok());
        assert!(Username::parse(&"a".repeat(32)).is_ok());
        assert!(Username::parse(&"a".repeat(33)).is_err());
    }

    #[test]
    fn unit_names_are_lower_cased_and_must_start_with_a_letter() {
        assert_eq!(
            Username::parse("Some_One-1").unwrap().as_str(),
            "some_one-1"
        );
        assert!(Username::parse("1abc").is_err());
        assert!(Username::parse("_abc").is_err());
        assert!(Username::parse("ab c").is_err());
        assert!(Username::parse("abç").is_err());
    }

    proptest! {
        #[test]
        fn property_an_accepted_name_is_unchanged_when_normalised_again(raw in "[A-Za-z][A-Za-z0-9_-]{2,31}") {
            let once = Username::parse(&raw).unwrap();
            prop_assert_eq!(Username::parse(once.as_str()).unwrap(), once);
        }
    }
}
