//! The languages and regions that generators can produce data for.
//!
//! These are the locales the `fake` crate ships. A locale that has no data
//! for some generator (for example lorem text in most locales) falls back
//! to English for that generator.

use serde::{Deserialize, Serialize};

/// A locale for generated data. Serialised as its [`code`](Locale::code),
/// which is also what the database stores. Codes must never change, because
/// saved endpoints refer to them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Locale {
    #[default]
    #[serde(rename = "en")]
    En,
    #[serde(rename = "ar_SA")]
    ArSa,
    #[serde(rename = "cy_GB")]
    CyGb,
    #[serde(rename = "de_DE")]
    DeDe,
    #[serde(rename = "fa_IR")]
    FaIr,
    #[serde(rename = "fr_FR")]
    FrFr,
    #[serde(rename = "it_IT")]
    ItIt,
    #[serde(rename = "ja_JP")]
    JaJp,
    #[serde(rename = "nl_NL")]
    NlNl,
    #[serde(rename = "pt_BR")]
    PtBr,
    #[serde(rename = "pt_PT")]
    PtPt,
    #[serde(rename = "tr_TR")]
    TrTr,
    #[serde(rename = "zh_CN")]
    ZhCn,
    #[serde(rename = "zh_TW")]
    ZhTw,
}

impl Locale {
    /// Every locale, English first and the rest in order of their English name.
    pub const ALL: [Locale; 14] = [
        Locale::En,
        Locale::ArSa,
        Locale::ZhCn,
        Locale::ZhTw,
        Locale::NlNl,
        Locale::FrFr,
        Locale::DeDe,
        Locale::ItIt,
        Locale::JaJp,
        Locale::FaIr,
        Locale::PtBr,
        Locale::PtPt,
        Locale::TrTr,
        Locale::CyGb,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::ArSa => "ar_SA",
            Locale::CyGb => "cy_GB",
            Locale::DeDe => "de_DE",
            Locale::FaIr => "fa_IR",
            Locale::FrFr => "fr_FR",
            Locale::ItIt => "it_IT",
            Locale::JaJp => "ja_JP",
            Locale::NlNl => "nl_NL",
            Locale::PtBr => "pt_BR",
            Locale::PtPt => "pt_PT",
            Locale::TrTr => "tr_TR",
            Locale::ZhCn => "zh_CN",
            Locale::ZhTw => "zh_TW",
        }
    }

    /// The English name shown in the UI.
    pub fn label(self) -> &'static str {
        match self {
            Locale::En => "English (US)",
            Locale::ArSa => "Arabic (Saudi Arabia)",
            Locale::CyGb => "Welsh",
            Locale::DeDe => "German",
            Locale::FaIr => "Persian",
            Locale::FrFr => "French",
            Locale::ItIt => "Italian",
            Locale::JaJp => "Japanese",
            Locale::NlNl => "Dutch",
            Locale::PtBr => "Portuguese (Brazil)",
            Locale::PtPt => "Portuguese (Portugal)",
            Locale::TrTr => "Turkish",
            Locale::ZhCn => "Chinese (Simplified)",
            Locale::ZhTw => "Chinese (Traditional)",
        }
    }

    /// The locale with this code, or `None` for an unknown one, such as a
    /// code saved by a newer version of fakeman.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|locale| locale.code() == code)
    }
}

#[cfg(test)]
mod tests {
    use super::Locale;

    #[test]
    fn codes_round_trip_and_match_serde() {
        for locale in Locale::ALL {
            assert_eq!(Locale::from_code(locale.code()), Some(locale));
            assert_eq!(
                serde_json::to_value(locale).unwrap(),
                serde_json::Value::from(locale.code())
            );
        }
        assert_eq!(Locale::from_code("xx_XX"), None);
    }

    #[test]
    fn all_lists_every_locale_once() {
        let mut codes: Vec<_> = Locale::ALL.iter().map(|l| l.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), Locale::ALL.len());
    }
}
