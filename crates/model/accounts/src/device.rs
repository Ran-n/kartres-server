/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.880693
+ Revised: 	2026/12/23 15:19:54.880693
*/

//! The name a device signs in under, shown in the list of sessions.

use crate::RuleError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceName(String);

const LONGEST: usize = 64;

impl DeviceName {
    /// Trims `raw` and checks it: 1 to 64 characters, no control characters.
    pub fn parse(raw: &str) -> Result<Self, RuleError> {
        let name = raw.trim();
        let length = name.chars().count();
        if (1..=LONGEST).contains(&length) && !name.chars().any(char::is_control) {
            Ok(Self(name.to_owned()))
        } else {
            Err(RuleError::BadDeviceName)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_device_names_are_trimmed_and_limited() {
        assert_eq!(DeviceName::parse("  Laptop ").unwrap().as_str(), "Laptop");
        assert!(DeviceName::parse("   ").is_err());
        assert!(DeviceName::parse(&"d".repeat(64)).is_ok());
        assert!(DeviceName::parse(&"d".repeat(65)).is_err());
        assert!(DeviceName::parse("a\u{7}b").is_err());
    }
}
