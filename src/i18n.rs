//! Minimal two-language localization (Simplified Chinese and English).
//!
//! The active language lives in a process-wide atomic so UI helpers and scan
//! workers can format messages without threading a locale through every call.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    ZhHans,
    En,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LanguagePref {
    System,
    ZhHans,
    En,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

fn code(lang: Lang) -> u8 {
    match lang {
        Lang::ZhHans => 0,
        Lang::En => 1,
    }
}

pub fn lang() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        0 => Lang::ZhHans,
        _ => Lang::En,
    }
}

pub fn set_lang(lang: Lang) {
    CURRENT.store(code(lang), Ordering::Relaxed);
}

/// Pick the string matching the active language.
pub fn tr(zh: &'static str, en: &'static str) -> &'static str {
    match lang() {
        Lang::ZhHans => zh,
        Lang::En => en,
    }
}

/// Pick one of two already formatted strings for the active language.
pub fn tr_string(zh: String, en: String) -> String {
    match lang() {
        Lang::ZhHans => zh,
        Lang::En => en,
    }
}

/// Simplified and Traditional Chinese both map to Simplified Chinese; every
/// other system language falls back to English.
pub fn resolve_pref(pref: LanguagePref) -> Lang {
    match pref {
        LanguagePref::ZhHans => Lang::ZhHans,
        LanguagePref::En => Lang::En,
        LanguagePref::System => detect_system_lang(),
    }
}

#[cfg(windows)]
fn detect_system_lang() -> Lang {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if len <= 0 {
        return Lang::En;
    }
    let name = String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)]);
    let lower = name.to_ascii_lowercase();
    if lower == "zh" || lower.starts_with("zh-") || lower.starts_with("zh_") {
        Lang::ZhHans
    } else {
        Lang::En
    }
}

#[cfg(not(windows))]
fn detect_system_lang() -> Lang {
    let locale = std::env::var("LANG")
        .or_else(|_| std::env::var("LC_ALL"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    if locale.starts_with("zh") {
        Lang::ZhHans
    } else {
        Lang::En
    }
}

fn settings_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))?;
    Some(base.join("zdisk-analyzer").join("settings.ini"))
}

pub fn load_pref() -> LanguagePref {
    let Some(path) = settings_path() else {
        return LanguagePref::System;
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return LanguagePref::System;
    };
    for line in text.lines() {
        let Some(value) = line.trim().strip_prefix("language=") else {
            continue;
        };
        return match value.trim().to_ascii_lowercase().as_str() {
            "zh-hans" | "zh" => LanguagePref::ZhHans,
            "en" => LanguagePref::En,
            _ => LanguagePref::System,
        };
    }
    LanguagePref::System
}

pub fn save_pref(pref: LanguagePref) {
    let Some(path) = settings_path() else {
        return;
    };
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let value = match pref {
        LanguagePref::System => "system",
        LanguagePref::ZhHans => "zh-Hans",
        LanguagePref::En => "en",
    };
    let _ = std::fs::write(path, format!("language={value}\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_language_preferences_resolve_without_system_lookup() {
        assert_eq!(resolve_pref(LanguagePref::ZhHans), Lang::ZhHans);
        assert_eq!(resolve_pref(LanguagePref::En), Lang::En);
    }
}
