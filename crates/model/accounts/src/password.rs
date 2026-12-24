/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:55.163388
+ Revised: 	2026/12/24 12:40:18.124473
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

    fn someone() -> Username {
        Username::parse("someone_else").unwrap()
    }

    #[test]
    fn unit_length_is_counted_in_characters_at_each_edge() {
        assert!(Password::new("123456789", &someone()).is_err());
        assert!(Password::new("1234567890", &someone()).is_ok());
        assert!(Password::new(&"é".repeat(128), &someone()).is_ok());
        assert!(Password::new(&"é".repeat(129), &someone()).is_err());
    }

    #[test]
    fn unit_the_username_is_not_a_password() {
        assert!(Password::new("SOMEONE_ELSE", &someone()).is_err());
    }

    #[test]
    fn unit_debug_never_shows_the_password() {
        let password = Password::new("correct horse", &someone()).unwrap();
        assert_eq!(format!("{password:?}"), "[redacted]");
    }
}
