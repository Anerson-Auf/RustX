use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    System,
    English,
    Russian,
}
static RUSSIAN: AtomicBool = AtomicBool::new(false);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}
impl Language {
    fn resolve(self, lang_id: u16) -> Self {
        // A Windows LANGID stores the primary language in its lowest ten bits.
        const RUSSIAN_ID: u16 = 0x19;
        match self {
            Self::System if lang_id & 0x03ff == RUSSIAN_ID => Self::Russian,
            Self::System => Self::English,
            other => other,
        }
    }
    pub fn apply(self) {
        let selected = self.resolve(unsafe { GetUserDefaultUILanguage() });
        RUSSIAN.store(selected == Self::Russian, Ordering::Relaxed);
    }
}
pub fn russian() -> bool {
    RUSSIAN.load(Ordering::Relaxed)
}

// Literals stay static for GPUI. Both versions of each format string are type-checked.
macro_rules! tr {
    ($en:literal,$ru:literal $(,)?) => {
        if $crate::i18n::russian() { $ru } else { $en }
    };
}
macro_rules! tr_format {
    ($en:literal,$ru:literal $(,$arg:expr)* $(,)?)=>{
        if $crate::i18n::russian(){format!($ru $(,$arg)*)}else{format!($en $(,$arg)*)}
    };
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regional_variants_and_user_override() {
        use Language::*;
        for tag in [0x0019, 0x0419, 0x0819] {
            assert_eq!(System.resolve(tag), Russian)
        }
        for tag in [0, 0x0809, 0x0409, 0x040c, 0x0c0a] {
            assert_eq!(System.resolve(tag), English)
        }
        assert_eq!(English.resolve(0x0419), English);
        assert_eq!(Russian.resolve(0x0409), Russian);
    }
    #[test]
    fn existing_settings_follow_windows_and_manual_choice_persists() {
        let mut cfg: crate::config::Config = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.language, Language::System);
        cfg.language = Language::Russian;
        let json = serde_json::to_string(&cfg).unwrap();
        assert_eq!(
            serde_json::from_str::<crate::config::Config>(&json)
                .unwrap()
                .language,
            Language::Russian
        );
    }
}
