// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

mod power_mode;
mod throttling;
pub use power_mode::report_power_mode;
pub use throttling::use_console_timers;

static GUEST_IMAGE_BASE: AtomicUsize = AtomicUsize::new(0);

pub fn set_main_image(base: usize) {
    GUEST_IMAGE_BASE.store(base, Ordering::Release);
}

pub fn main_image() -> Option<usize> {
    match GUEST_IMAGE_BASE.load(Ordering::Acquire) {
        0 => None,
        base => Some(base),
    }
}

static GUEST_IMAGE_FILES: Mutex<Vec<(usize, PathBuf)>> = Mutex::new(Vec::new());

pub fn set_image_path(base: usize, path: &Path) {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let mut paths = GUEST_IMAGE_FILES.lock().unwrap_or_else(|e| e.into_inner());
    paths.retain(|(b, _)| *b != base);
    paths.push((base, path));
}

pub fn forget_image(base: usize) {
    let mut paths = GUEST_IMAGE_FILES.lock().unwrap_or_else(|e| e.into_inner());
    paths.retain(|(b, _)| *b != base);
}

pub fn image_path(base: usize) -> Option<PathBuf> {
    let paths = GUEST_IMAGE_FILES.lock().unwrap_or_else(|e| e.into_inner());
    paths
        .iter()
        .find(|(b, _)| *b == base)
        .map(|(_, p)| p.clone())
}

pub fn image_named(file: &str) -> Option<usize> {
    let paths = GUEST_IMAGE_FILES.lock().unwrap_or_else(|e| e.into_inner());
    paths
        .iter()
        .find(|(_, p)| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(file)))
        .map(|(b, _)| *b)
}

pub type GuestDllLoader = Box<dyn Fn(&str) -> Result<Option<usize>, String> + Send + Sync>;

static GUEST_DLL_LOADER: std::sync::OnceLock<GuestDllLoader> = std::sync::OnceLock::new();

pub fn set_title_dll_loader(loader: GuestDllLoader) {
    let _ = GUEST_DLL_LOADER.set(loader);
}

pub fn load_title_dll(file: &str) -> Result<Option<usize>, String> {
    GUEST_DLL_LOADER.get().map_or(Ok(None), |load| load(file))
}

pub const OWN_TITLE_ID: u32 = 0x7952_987A;
pub const OWN_STORAGE_MB: u64 = 2048;

fn own_values_on(value: Option<&str>) -> bool {
    !value.map(str::trim).is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("off"))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Title {
    pub id: u32,
    pub store_id: String,
    pub storage: PathBuf,
    pub storage_bytes: u64,
}

impl Title {
    pub fn from_manifest(text: &str) -> Title {
        let elements = xml_paths(text);
        let get = |path: &str| {
            elements
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, text)| text.as_str())
        };
        let id = get("Game/TitleId").and_then(coroq_base::hex::number);
        let storage_mb = get("Game/PersistentLocalStorage/SizeMB").and_then(|v| v.parse().ok());
        Title {
            id: id.unwrap_or(0),
            store_id: get("Game/StoreId").unwrap_or_default().to_owned(),
            storage: PathBuf::new(),
            storage_bytes: storage_mb.unwrap_or(0) << 20,
        }
    }

    pub fn or_own(self, manifest: &Path, found: bool) -> Title {
        self.or_own_with(manifest, found, own_values_on(std::env::var("COROQ_TITLE_FALLBACK").ok().as_deref()))
    }

    fn or_own_with(mut self, manifest: &Path, found: bool, on: bool) -> Title {
        if self.id != 0 && self.storage_bytes != 0 {
            return self;
        }
        if !on {
            tracing::warn!(
                path = %manifest.display(),
                found,
                id = format_args!("{:08X}", self.id),
                storage_mb = self.storage_bytes >> 20,
                "MicrosoftGame.config missing or without TitleId / storage size beside the game: its values are kept \
                 (COROQ_TITLE_FALLBACK=0)"
            );
            return self;
        }
        tracing::warn!(
            path = %manifest.display(),
            found,
            "MicrosoftGame.config missing or without TitleId / storage size beside the game: the title's own values \
             stand in, {:08X} and {} MB (the file belongs in the game folder; COROQ_TITLE_FALLBACK=0 keeps the \
             file's)",
            if self.id == 0 { OWN_TITLE_ID } else { self.id },
            if self.storage_bytes == 0 { OWN_STORAGE_MB } else { self.storage_bytes >> 20 }
        );
        if self.id == 0 {
            self.id = OWN_TITLE_ID;
        }
        if self.storage_bytes == 0 {
            self.storage_bytes = OWN_STORAGE_MB << 20;
        }
        self
    }

    pub fn saves(&self) -> PathBuf {
        self.storage.with_file_name("saves")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.storage.with_file_name("settings.ini")
    }
}

fn xml_paths(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut path: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        rest = &rest[open..];
        let end = if rest.starts_with("<!--") {
            rest.find("-->").map(|e| e + 3)
        } else if rest.starts_with("<![CDATA[") {
            rest.find("]]>").map(|e| e + 3)
        } else {
            rest.find('>').map(|e| e + 1)
        };
        let Some(end) = end else { break };
        let tag = &rest[1..end - 1];
        rest = &rest[end..];
        if tag.starts_with(['!', '?']) {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            if let Some(at) = path.iter().rposition(|n| *n == name.trim()) {
                path.truncate(at);
            }
            continue;
        }
        let closed = tag.ends_with('/');
        let name = tag
            .trim_end_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("");
        path.push(name);
        let body = rest[..rest.find('<').unwrap_or(rest.len())].trim();
        let body = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")]
            .iter()
            .fold(body.to_owned(), |b, (entity, c)| b.replace(entity, c));
        out.push((path.join("/"), body));
        if closed {
            path.pop();
        }
    }
    out
}

static GUEST_FACTS: Mutex<Option<Title>> = Mutex::new(None);

pub fn set_title(title: Title) {
    *GUEST_FACTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(title);
}

pub fn title() -> Title {
    GUEST_FACTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

#[cfg(test)]
mod own_values_tests {
    use super::*;

    #[test]
    fn a_missing_manifest_gets_the_titles_own_id_and_storage() {
        let path = Path::new(r"C:\no\such\folder\MicrosoftGame.config");
        let t = Title::from_manifest("").or_own_with(path, false, true);
        assert_eq!((t.id, t.storage_bytes), (0x7952_987A, 2048 << 20));
        let t = Title::from_manifest("").or_own_with(path, false, false);
        assert_eq!((t.id, t.storage_bytes), (0, 0));
    }

    #[test]
    fn a_manifest_keeps_what_it_gives() {
        let path = Path::new("MicrosoftGame.config");
        let text = "<Game><TitleId>12345678</TitleId><PersistentLocalStorage><SizeMB>512</SizeMB>\
                    </PersistentLocalStorage></Game>";
        let t = Title::from_manifest(text).or_own_with(path, true, true);
        assert_eq!((t.id, t.storage_bytes), (0x1234_5678, 512 << 20));
        let t = Title::from_manifest("<Game><TitleId>12345678</TitleId></Game>").or_own_with(path, true, true);
        assert_eq!((t.id, t.storage_bytes), (0x1234_5678, 2048 << 20));
    }

    #[test]
    fn a_title_id_is_its_hexadecimal_digits_alone() {
        let id = |text: &str| Title::from_manifest(&format!("<Game><TitleId>{text}</TitleId></Game>")).id;
        assert_eq!((id("7952987A"), id("7952987a"), id("1f")), (0x7952_987A, 0x7952_987A, 0x1F));
        for text in ["+1F", "+", "-1", "0x1F", "17952987A"] {
            assert_eq!(id(text), 0, "{text}");
        }
    }

    #[test]
    fn the_own_values_are_turned_off_only_by_an_off_value() {
        assert!(own_values_on(None));
        assert!(own_values_on(Some("1")));
        assert!(!own_values_on(Some(" 0 ")));
        assert!(!own_values_on(Some("OFF")));
    }
}
