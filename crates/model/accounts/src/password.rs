/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:55.163388
+ Revised: 	2026/12/23 15:19:55.163388
*/

//! A password: 10 to 128 characters, not equal to the username. Never printed.

use crate::{RuleError, Username};

/// A password that passed the rules. `Debug` prints `[redacted]`.
#[derive(Clone)]
pub struct Password(String);

const SHORTEST: usize = 10;
const LONGEST: usize = 128;

impl Password {
    /// Checks a new password for `username`.
    pub fn new(raw: &str, username: &Username) -> Result<Self, RuleError> {
        let length = raw.chars().count();
        if (SHORTEST..=LONGEST).contains(&length) && raw.to_lowercase() != username.as_str() {
            Ok(Self(raw.to_owned()))
        } else {
            Err(RuleError::WeakPassword)
        }
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ran() -> Username {
        Username::parse("ran_hash_long").unwrap()
    }

    #[test]
    fn unit_length_is_counted_in_characters_at_each_edge() {
        assert!(Password::new("123456789", &ran()).is_err());
        assert!(Password::new("1234567890", &ran()).is_ok());
        assert!(Password::new(&"é".repeat(128), &ran()).is_ok());
        assert!(Password::new(&"é".repeat(129), &ran()).is_err());
    }

    #[test]
    fn unit_the_username_is_not_a_password() {
        assert!(Password::new("RAN_HASH_LONG", &ran()).is_err());
    }

    #[test]
    fn unit_debug_never_shows_the_password() {
        let password = Password::new("correct horse", &ran()).unwrap();
        assert_eq!(format!("{password:?}"), "[redacted]");
    }
}
