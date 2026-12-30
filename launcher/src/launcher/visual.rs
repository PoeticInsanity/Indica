// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use std::{collections::HashMap, ffi::OsString, path::{Path, PathBuf}, sync::LazyLock};
use windows::{
    Win32::{Globalization::GetUserDefaultUILanguage, System::Registry::*},
    core::w,
};

pub(crate) static MODERN: LazyLock<bool> = LazyLock::new(|| {
    std::env::var_os("COROQ_LAUNCHER_UI")
        .or_else(|| std::env::var_os("COROQ_LAUNCHER_V2"))
        .is_some_and(|v| v != "0")
});
pub(crate) static DARK: LazyLock<bool> = LazyLock::new(|| {
    if let Ok(s) = std::env::var("COROQ_LAUNCHER_DARK") {
        return s == "1";
    }
    let mut light = 1u32;
    let mut size = 4;
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        );
    }
    light == 0
});
const CODES: [&str; 9] = ["en", "fr", "es", "de", "it", "pt-BR", "ru", "pl", "zh-CN"];

fn codes() -> &'static [&'static str] {
    if std::env::var_os("COROQ_LANGS_39").is_some_and(|v| v == "0") {
        &CODES[..7]
    } else {
        &CODES
    }
}

fn code_of(tag: &str) -> Option<&'static str> {
    let tag = tag.trim();
    codes()
        .iter()
        .find(|c| c.eq_ignore_ascii_case(tag))
        .or_else(|| {
            let lower = tag.to_ascii_lowercase();
            let mut parts = lower.split(['-', '_']);
            let primary = parts.next()?;
            if primary == "zh" && !matches!(parts.next(), None | Some("cn" | "sg" | "hans")) {
                return None;
            }
            codes().iter().find(|c| {
                c.split('-')
                    .next()
                    .is_some_and(|p| p.eq_ignore_ascii_case(primary))
            })
        })
        .copied()
}
type Variables<'a> = &'a dyn Fn(&str) -> Option<OsString>;
fn shared_language(variable: Variables) -> Option<&'static str> {
    let path = variable("COROQ_GRAPHICS_FILE")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(variable("APPDATA")?).join("Indica").join("graphics.json")))?;
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    if value.get("format")?.as_str()? != "coroq-graphics" {
        return None;
    }
    let code = value.get("language")?.as_str().unwrap_or("system");
    Some(
        codes()
            .iter()
            .find(|c| c.eq_ignore_ascii_case(code))
            .copied()
            .unwrap_or_else(windows_language),
    )
}
fn windows_language() -> &'static str {
    let id = unsafe { GetUserDefaultUILanguage() };
    match id & 0x3ff {
        4 if matches!(id, 0x0004 | 0x0804 | 0x1004) && codes().contains(&"zh-CN") => "zh-CN",
        12 => "fr",
        10 => "es",
        7 => "de",
        16 => "it",
        22 => "pt-BR",
        25 => "ru",
        21 if codes().contains(&"pl") => "pl",
        _ => "en",
    }
}
fn resolve(variable: Variables) -> &'static str {
    if variable("COROQ_LAUNCHER_I18N").is_some_and(|v| v == "0") {
        return "fr";
    }
    if let Some(code) = variable("COROQ_LANGUAGE").and_then(|code| code_of(code.to_str()?)) {
        return code;
    }
    let stored = || -> Option<&'static str> {
        let path = PathBuf::from(variable("APPDATA")?).join("Indica").join("settings");
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let code = value.get("language")?.as_str()?;
        codes().iter().find(|c| **c == code).copied()
    };
    shared_language(variable).or_else(stored).unwrap_or_else(windows_language)
}
fn language() -> &'static str {
    use std::time::{Duration, Instant};
    static CURRENT: std::sync::Mutex<Option<(Instant, &'static str)>> = std::sync::Mutex::new(None);
    let mut current = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, code)) = *current
        && at.elapsed() < Duration::from_secs(1)
    {
        return code;
    }
    let code = resolve(&|name| if name == "APPDATA" { super::portable::appdata() } else { std::env::var_os(name) });
    *current = Some((Instant::now(), code));
    code
}
static TABLES: LazyLock<HashMap<&'static str, HashMap<&'static str, &'static str>>> =
    LazyLock::new(|| {
        [
            ("en", include_str!("locales/en.json")),
            ("fr", include_str!("locales/fr.json")),
            ("es", include_str!("locales/es.json")),
            ("de", include_str!("locales/de.json")),
            ("it", include_str!("locales/it.json")),
            ("pt-BR", include_str!("locales/pt-BR.json")),
            ("ru", include_str!("locales/ru.json")),
            ("pl", include_str!("locales/pl.json")),
            ("zh-CN", include_str!("locales/zh-CN.json")),
        ]
        .into_iter()
        .map(|(code, json)| {
            (
                code,
                serde_json::from_str::<HashMap<String, String>>(json)
                    .expect("tested desktop resources")
                    .into_iter()
                    .map(|(k, v)| (&*Box::leak(k.into_boxed_str()), &*Box::leak(v.into_boxed_str())))
                    .collect::<HashMap<&'static str, &'static str>>(),
            )
        })
        .collect()
    });
fn text(language: &str, key: &str) -> Option<&'static str> {
    [language, "en"].iter().find_map(|code| TABLES.get(*code)?.get(key).copied())
}
pub(crate) fn t(key: &str) -> &'static str {
    text(language(), key).unwrap_or_default()
}
#[allow(dead_code)]
pub(crate) fn tf(key: &str, args: &[&dyn std::fmt::Display]) -> String {
    fill(t(key), args)
}
#[allow(dead_code)]
fn fill(text: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut text = text.to_owned();
    for (i, arg) in args.iter().enumerate() {
        text = text.replace(&format!("{{{i}}}"), &arg.to_string());
    }
    text
}
const APP_CONTROL: [i32; 5] = [4551, 4556, 4557, 4558, 4559];
const VIRUS: [i32; 2] = [225, 226];
const ELEVATION: i32 = 740;

fn refusal(code: Option<i32>) -> &'static str {
    match code {
        Some(code) if APP_CONTROL.contains(&code) => "startUnsigned",
        Some(code) if VIRUS.contains(&code) => "startThreat",
        Some(ELEVATION) => "startElevated",
        _ => "engineStartFailed",
    }
}
#[allow(dead_code)]
pub(crate) fn start_refused(program: &Path, error: &std::io::Error) -> String {
    let said = error.to_string();
    let reason = said.split(" (os error ").next().unwrap_or_default().trim_end_matches('.');
    tf(refusal(error.raw_os_error()), &[&program.display(), &reason])
}
pub(crate) fn english() -> bool {
    language() == "en"
}
pub(crate) fn tone(light: u32, dark: u32) -> u32 {
    if *DARK { dark } else { light }
}

pub(crate) static RESTYLE: LazyLock<bool> = LazyLock::new(|| {
    *MODERN && std::env::var_os("COROQ_LAUNCHER_NATIVE_STYLE").is_none_or(|v| v != "0")
});

pub(crate) fn enable_dpi() {
    if *RESTYLE {
        use windows::Win32::UI::HiDpi::*;
        let _ =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS: [(&str, &str); 5] = [
        ("preload.rs", include_str!("../preload.rs")),
        ("preload_process.rs", include_str!("../preload_process.rs")),
        ("native.rs", include_str!("../native.rs")),
        ("package.rs", include_str!("../package.rs")),
        ("coroq-launcher.rs", include_str!("../bin/coroq-launcher.rs")),
    ];

    fn asked(source: &'static str) -> Vec<&'static str> {
        let mut found = Vec::new();
        for call in ["t(", "tf(", "say("] {
            for (at, _) in source.match_indices(call) {
                if source[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                if let Some(key) = source[at + call.len()..].trim_start().strip_prefix('"') {
                    found.extend(key.split_once('"').map(|(key, _)| key));
                }
            }
        }
        found
    }

    #[test]
    fn every_text_a_native_window_asks_for_is_in_the_nine_languages() {
        let mut seen = 0;
        for (file, source) in WINDOWS {
            for key in asked(source) {
                seen += 1;
                for code in CODES {
                    assert!(TABLES[code].get(key).is_some_and(|v| !v.trim().is_empty()), "{file} asks for {key}, not in {code}.json");
                }
            }
        }
        assert!(seen > 25, "{seen} texts found in the sources");
    }

    #[test]
    fn localized_precompile_texts_are_real_translations_not_placeholder_garbage() {
        // Regression for the r1fix locale corruption: 8/9 locales had ASCII '?' in place of
        // accented or native characters in warmFinalizing / warmHintFinalizing / warmHintFailed.
        let expected: [(&str, [&str; 3]); 9] = [
            ("en", ["Finalizing", "Finishing the shader work. The game starts automatically when ready.", "Some shaders could not be prepared. The game can still start and will compile them as you play."]),
            ("de", ["Wird abgeschlossen", "Die Shader-Arbeit wird abgeschlossen. Das Spiel startet automatisch, sobald alles bereit ist.", "Einige Shader konnten nicht vorbereitet werden. Das Spiel kann trotzdem starten und kompiliert sie während des Spiels."]),
            ("es", ["Finalizando", "Terminando el trabajo de shaders. El juego se inicia automáticamente cuando está listo.", "Algunos shaders no se pudieron preparar. El juego puede iniciarse igualmente y los compilará mientras juegas."]),
            ("fr", ["Finalisation", "Fin du travail sur les shaders. Le jeu démarre automatiquement dès que tout est prêt.", "Certains shaders n’ont pas pu être préparés. Le jeu peut quand même démarrer et les compilera pendant la partie."]),
            ("it", ["Finalizzazione", "Completamento del lavoro sugli shader. Il gioco si avvia automaticamente quando è pronto.", "Alcuni shader non sono stati preparati. Il gioco può comunque avviarsi e li compilerà durante la partita."]),
            ("pl", ["Finalizowanie", "Kończenie pracy nad shaderami. Gra uruchomi się automatycznie, gdy będzie gotowa.", "Nie udało się przygotować niektórych shaderów. Gra może mimo to wystartować i skompiluje je w trakcie gry."]),
            ("pt-BR", ["Finalizando", "Concluindo o trabalho nos shaders. O jogo inicia automaticamente quando estiver pronto.", "Alguns shaders não puderam ser preparados. O jogo ainda pode iniciar e os compilará durante o jogo."]),
            ("ru", ["Завершение", "Завершаем работу с шейдерами. Игра запустится автоматически, когда всё будет готово.", "Некоторые шейдеры не удалось подготовить. Игра всё равно может запуститься и скомпилирует их во время игры."]),
            ("zh-CN", ["正在收尾", "正在完成着色器工作。准备就绪后，游戏会自动开始。", "部分着色器未能准备。游戏仍可启动，并会在游玩过程中编译它们。"]),
        ];
        let keys = ["warmFinalizing", "warmHintFinalizing", "warmHintFailed"];
        for (code, texts) in expected {
            for (key, want) in keys.iter().zip(texts) {
                assert_eq!(text(code, key), Some(want), "{code}.json {key}");
                assert!(!want.contains('?') && !want.contains('\u{FFFD}'), "{code}.json {key}: {want:?}");
                if code != "en" {
                    assert_ne!(want, text("en", key).unwrap(), "{code}.json {key} is not localized");
                }
                if matches!(code, "ru" | "zh-CN") {
                    assert!(want.chars().any(|c| !c.is_ascii()), "{code}.json {key} has only ASCII: {want:?}");
                }
            }
        }
        for (file, source) in WINDOWS {
            for key in asked(source) {
                for code in CODES {
                    let value = TABLES[code].get(key).copied().unwrap_or_else(|| panic!("{file} asks for {key}, not in {code}.json"));
                    assert!(!value.contains('\u{FFFD}'), "{code}.json {key} has U+FFFD: {value:?}");
                    assert!(!value.contains("??"), "{code}.json {key} has '??': {value:?}");
                    if code != "en" {
                        let chars: Vec<char> = value.chars().collect();
                        for at in 1..chars.len().saturating_sub(1) {
                            if chars[at] == '?' {
                                assert!(
                                    !(chars[at - 1].is_alphanumeric() && chars[at + 1].is_alphanumeric()),
                                    "{code}.json {key} has '?' inside a word: {value:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_window_without_the_launcher_speaks_the_language_of_the_player() {
        let root = std::env::temp_dir().join(format!("indica-language-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Indica")).unwrap();
        let alone = |name: &str| (name == "APPDATA").then(|| root.clone().into_os_string());
        assert_eq!(resolve(&alone), windows_language());
        let decoys = [
            ("Coroq", r#"{"language":"fr"}"#, r#"{"format":"coroq-graphics","language":"fr"}"#),
            ("Kelvaroq", r#"{"language":"es"}"#, r#"{"format":"coroq-graphics","language":"es"}"#),
            ("VODKA", r#"{"language":"it"}"#, r#"{"format":"coroq-graphics","language":"it"}"#),
        ];
        for (folder, settings, graphics) in decoys {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join("settings"), settings).unwrap();
            std::fs::write(root.join(folder).join("graphics.json"), graphics).unwrap();
        }
        let snapshot = |folder: &str| -> (Vec<(String, Vec<u8>)>, std::time::SystemTime) {
            let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(root.join(folder)).unwrap()
                .map(|e| { let e = e.unwrap(); (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()) })
                .collect();
            files.sort();
            (files, std::fs::metadata(root.join(folder)).unwrap().modified().unwrap())
        };
        let before: Vec<_> = decoys.iter().map(|(folder, _, _)| (*folder, snapshot(folder))).collect();
        std::fs::write(root.join("Indica").join("settings"), r#"{"language":"de"}"#).unwrap();
        assert_eq!(resolve(&alone), "de");
        std::fs::write(root.join("Indica").join("graphics.json"), r#"{"format":"coroq-graphics","language":"pl"}"#).unwrap();
        assert_eq!(resolve(&alone), "pl");
        assert_eq!(resolve(&|name| if name == "COROQ_LANGUAGE" { Some("es".into()) } else { alone(name) }), "es");
        for (folder, expected) in before {
            assert_eq!(snapshot(folder), expected, "{folder} decoy was touched");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_program_windows_refuses_is_named_with_what_to_do() {
        let program = Path::new("coroq-engine.exe");
        for (code, key) in [(4551, "startUnsigned"), (4556, "startUnsigned"), (225, "startThreat"), (740, "startElevated"), (5, "engineStartFailed")] {
            let error = std::io::Error::from_raw_os_error(code);
            assert_eq!(refusal(error.raw_os_error()), key);
            let said = start_refused(program, &error);
            assert!(said.contains("coroq-engine.exe") && !said.contains(['{', '}']) && !said.contains("os error"), "{code}: {said}");
            for language in CODES {
                assert!(TABLES[language].get(key).is_some_and(|text| text.contains("{0}")), "{key} in {language}");
            }
        }
    }

    #[test]
    fn a_text_nobody_wrote_leaves_a_blank() {
        assert_eq!(t("noSuchText"), "");
        assert_eq!(tf("noSuchText", &[&1]), "");
        assert_eq!(text("no-such-language", "warmTitle"), text("en", "warmTitle"));
        assert!(text("en", "warmTitle").is_some());
    }
}
