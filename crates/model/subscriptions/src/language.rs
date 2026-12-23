/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:57.091064
+ Revised: 	2026/12/23 15:19:57.091064
*/

//! The languages the app speaks, for the pages people see when they pay.

/// One of the app's languages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    Galician,
    #[default]
    English,
    Spanish,
    Portuguese,
    French,
    German,
    Esperanto,
}

impl Language {
    pub const ALL: [Self; 7] = [
        Self::Galician,
        Self::English,
        Self::Spanish,
        Self::Portuguese,
        Self::French,
        Self::German,
        Self::Esperanto,
    ];

    /// The language `code` names; English for one the app doesn't speak.
    pub fn of(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|language| language.code() == code)
            .unwrap_or_default()
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Galician => "gl",
            Self::English => "en",
            Self::Spanish => "es",
            Self::Portuguese => "pt",
            Self::French => "fr",
            Self::German => "de",
            Self::Esperanto => "eo",
        }
    }
}
