// SPDX-License-Identifier: GPL-3.0-only

use std::env;
use std::sync::atomic::{AtomicBool, Ordering};

static IS_RU: AtomicBool = AtomicBool::new(true);

pub fn is_ru() -> bool {
    IS_RU.load(Ordering::Relaxed)
}

pub fn set_ru(v: bool) {
    IS_RU.store(v, Ordering::Relaxed);
}

pub fn tr<'a>(ru: &'a str, en: &'a str) -> &'a str {
    if is_ru() { ru } else { en }
}

#[cfg(windows)]
fn detect_system_ru() -> bool {
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    let id = unsafe { GetUserDefaultUILanguage() };
    (id & 0x03ff) == 0x19 // LANG_RUSSIAN
}

#[cfg(not(windows))]
fn detect_system_ru() -> bool {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = env::var(var) {
            let v = val.trim().to_lowercase();
            if !v.is_empty() && v != "c" && v != "posix" {
                return v.starts_with("ru");
            }
        }
    }
    false
}

pub fn init_language(args: &[String]) -> Vec<String> {
    let mut forced: Option<bool> =
        env::var("AG_UNBLOCK_LANG").ok().and_then(|v| match v.trim().to_lowercase().as_str() {
            "ru" | "ru_ru" => Some(true),
            "en" | "en_us" | "en_gb" => Some(false),
            _ => None,
        });
    let mut rest = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--lang" && i + 1 < args.len() {
            match args[i + 1].trim().to_lowercase().as_str() {
                "ru" => forced = Some(true),
                "en" => forced = Some(false),
                _ => {}
            }
            i += 2;
        } else if let Some(val) = args[i].strip_prefix("--lang=") {
            match val.trim().to_lowercase().as_str() {
                "ru" => forced = Some(true),
                "en" => forced = Some(false),
                _ => {}
            }
            i += 1;
        } else {
            rest.push(args[i].clone());
            i += 1;
        }
    }
    set_ru(forced.unwrap_or_else(detect_system_ru));
    rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tr_switches_language() {
        set_ru(true);
        assert_eq!(tr("привет", "hello"), "привет");
        set_ru(false);
        assert_eq!(tr("привет", "hello"), "hello");
    }

    #[test]
    fn init_language_strips_flag() {
        let args: Vec<String> = ["status", "--lang", "en", "--path", "/tmp/a"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let rest = init_language(&args);
        assert!(!is_ru());
        assert_eq!(rest, vec!["status", "--path", "/tmp/a"]);

        let args2: Vec<String> = ["--lang=ru", "verify"].iter().map(|s| s.to_string()).collect();
        let rest2 = init_language(&args2);
        assert!(is_ru());
        assert_eq!(rest2, vec!["verify"]);
    }
}
