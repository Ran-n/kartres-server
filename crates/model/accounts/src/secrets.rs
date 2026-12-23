/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:55.246044
+ Revised: 	2026/12/23 23:08:23.399902
*/

//! The random secrets Kartres hands out: session tokens and recovery codes. Both are stored only as
//! their BLAKE3 hash; they are random, so a slow hash would add nothing.

use data_encoding::{BASE32_NOPAD, BASE64URL_NOPAD};

use crate::RuleError;

/// The BLAKE3 hash of a secret, as stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecretHash(pub [u8; 32]);

/// A 256-bit session token, sent as `Authorization: Bearer <base64url>`. `Debug` prints `[redacted]`.
#[derive(Clone, PartialEq, Eq)]
pub struct Token([u8; 32]);

impl Token {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Reads a token as the client sends it.
    pub fn parse(text: &str) -> Result<Self, RuleError> {
        let bytes = BASE64URL_NOPAD
            .decode(text.as_bytes())
            .map_err(|_| RuleError::BadToken)?;
        bytes.try_into().map(Self).map_err(|_| RuleError::BadToken)
    }

    pub fn encode(&self) -> String {
        BASE64URL_NOPAD.encode(&self.0)
    }

    pub fn hash(&self) -> SecretHash {
        SecretHash(*blake3::hash(&self.0).as_bytes())
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

/// A 160-bit recovery code, shown once as 8 groups of 4 base32 characters. `Debug` prints `[redacted]`.
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryCode([u8; 20]);

impl RecoveryCode {
    pub fn from_bytes(bytes: [u8; 20]) -> Self {
        Self(bytes)
    }

    /// Reads a code typed by a person: any case, with or without dashes and spaces, and with a 0, 1 or 8, which no code
    /// has, read as the O, I or B it was copied from.
    pub fn parse(text: &str) -> Result<Self, RuleError> {
        let plain: String = text
            .chars()
            .filter(|c| *c != '-' && !c.is_whitespace())
            .map(|c| match c.to_ascii_uppercase() {
                '0' => 'O',
                '1' => 'I',
                '8' => 'B',
                letter => letter,
            })
            .collect();
        let bytes = BASE32_NOPAD
            .decode(plain.as_bytes())
            .map_err(|_| RuleError::BadRecoveryCode)?;
        bytes
            .try_into()
            .map(Self)
            .map_err(|_| RuleError::BadRecoveryCode)
    }

    /// `ABCD-EFGH-…`, the form shown to the person.
    pub fn display(&self) -> String {
        let plain = BASE32_NOPAD.encode(&self.0);
        let groups: Vec<&str> = (0..plain.len())
            .step_by(4)
            .map(|at| &plain[at..at + 4])
            .collect();
        groups.join("-")
    }

    pub fn hash(&self) -> SecretHash {
        SecretHash(*blake3::hash(&self.0).as_bytes())
    }
}

impl std::fmt::Debug for RecoveryCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn unit_a_recovery_code_is_eight_groups_of_four() {
        let code = RecoveryCode::from_bytes([7; 20]).display();
        assert_eq!(code.len(), 39);
        assert_eq!(code.split('-').count(), 8);
        assert!(code.split('-').all(|group| group.len() == 4));
    }

    #[test]
    fn unit_a_recovery_code_is_read_in_any_case_with_or_without_dashes() {
        let code = RecoveryCode::from_bytes([42; 20]);
        let shown = code.display();
        assert_eq!(RecoveryCode::parse(&shown.to_lowercase()).unwrap(), code);
        assert_eq!(RecoveryCode::parse(&shown.replace('-', "")).unwrap(), code);
        assert_eq!(RecoveryCode::parse(&shown.replace('-', " ")).unwrap(), code);
        assert!(RecoveryCode::parse("ABCD-EFGH").is_err());
    }

    #[test]
    fn unit_a_digit_no_code_has_is_read_as_the_letter_it_looks_like() {
        let [copied, code] = ["01B8", "OIBB"].map(|group| [group; 8].join("-"));
        assert_eq!(
            RecoveryCode::parse(&copied).unwrap(),
            RecoveryCode::parse(&code).unwrap()
        );
    }

    #[test]
    fn unit_secrets_never_show_in_debug() {
        assert_eq!(format!("{:?}", Token::from_bytes([1; 32])), "[redacted]");
        assert_eq!(
            format!("{:?}", RecoveryCode::from_bytes([1; 20])),
            "[redacted]"
        );
    }

    #[test]
    fn unit_a_token_of_the_wrong_length_is_refused() {
        assert!(Token::parse("abc").is_err());
        assert!(Token::parse("!!!").is_err());
        let token = Token::from_bytes([9; 32]);
        assert_eq!(Token::parse(&token.encode()).unwrap(), token);
    }

    proptest! {
        #[test]
        fn property_recovery_codes_round_trip(bytes in any::<[u8; 20]>()) {
            let code = RecoveryCode::from_bytes(bytes);
            prop_assert_eq!(RecoveryCode::parse(&code.display()).unwrap(), code);
        }
    }
}
