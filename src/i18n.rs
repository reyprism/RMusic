//! Windows display language, shared by the tray, mini window and WebView.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

static ENGLISH: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "zh-CN")]
    Chinese,
    #[serde(rename = "en")]
    English,
    #[default]
    #[serde(rename = "system", other)]
    System,
}

impl Language {
    fn resolve(self, windows_lang: u16) -> Self {
        match self {
            Self::System if windows_lang & 0x3ff == 4 => Self::Chinese,
            Self::System => Self::English,
            other => other,
        }
    }

    pub fn apply(self) -> bool {
        let english = self.resolve(unsafe { GetUserDefaultUILanguage() }) == Self::English;
        ENGLISH.swap(english, Ordering::Relaxed) != english
    }
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}
pub fn tr(zh: &'static str, en: &'static str) -> &'static str {
    if english() {
        en
    } else {
        zh
    }
}

#[macro_export]
macro_rules! tr_format {
    ($zh:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::english() {
            format!($en $(, $arg)*)
        } else {
            format!($zh $(, $arg)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::Language::*;
    #[test]
    fn windows_display_language_and_overrides() {
        for id in [0x0804, 0x0404, 0x0c04, 0x1004] {
            assert_eq!(System.resolve(id), Chinese);
            assert_eq!(English.resolve(id), English);
        }
        for id in [0x0409, 0x0809, 0x0411, 0] {
            assert_eq!(System.resolve(id), English);
            assert_eq!(Chinese.resolve(id), Chinese);
        }
        assert_eq!(
            serde_json::from_str::<super::Language>(r#""fr""#).unwrap(),
            System
        );
    }
}
