use serde::{Deserialize, Serialize};

/// Supported languages across translation and subtitle tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[serde(rename = "zh-Hans")]
    ZhHans,
    #[serde(rename = "zh-Hant")]
    ZhHant,
    En,
    Ja,
    Ko,
    Ru,
    Fr,
    De,
    Es,
    Pt,
    It,
}

impl Language {
    pub const ALL: &'static [Self] = &[
        Self::ZhHans,
        Self::ZhHant,
        Self::En,
        Self::Ja,
        Self::Ko,
        Self::Ru,
        Self::Fr,
        Self::De,
        Self::Es,
        Self::Pt,
        Self::It,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::ZhHans => "zh-Hans",
            Self::ZhHant => "zh-Hant",
            Self::En => "en",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::Ru => "ru",
            Self::Fr => "fr",
            Self::De => "de",
            Self::Es => "es",
            Self::Pt => "pt",
            Self::It => "it",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::ZhHans => "简体中文",
            Self::ZhHant => "繁体中文",
            Self::En => "英语",
            Self::Ja => "日语",
            Self::Ko => "韩语",
            Self::Ru => "俄语",
            Self::Fr => "法语",
            Self::De => "德语",
            Self::Es => "西班牙语",
            Self::Pt => "葡萄牙语",
            Self::It => "意大利语",
        }
    }

    /// Best-effort conversion from ISO-639 / Whisper language code.
    pub fn from_asr_code(code: &str) -> Self {
        let lower = code.trim().to_ascii_lowercase();
        match lower.as_str() {
            "zh" | "zh-cn" | "zh-hans" | "chinese" => Self::ZhHans,
            "zh-tw" | "zh-hk" | "zh-hant" => Self::ZhHant,
            "ja" | "jp" | "japanese" => Self::Ja,
            "ko" | "kr" | "korean" => Self::Ko,
            "ru" | "russian" => Self::Ru,
            "fr" | "french" => Self::Fr,
            "de" | "german" => Self::De,
            "es" | "spanish" => Self::Es,
            "pt" | "portuguese" => Self::Pt,
            "it" | "italian" => Self::It,
            _ => Self::En,
        }
    }
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.display_name())
    }
}
