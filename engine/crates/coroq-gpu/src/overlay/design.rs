// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tone {
    pub rgb: u32,
    pub alpha: f32,
}

#[allow(dead_code, clippy::all, clippy::pedantic, clippy::nursery)]
#[rustfmt::skip]
pub(crate) mod tokens {
    include!(concat!(env!("OUT_DIR"), "/design_tokens.rs"));
}

macro_rules! palette {
    ($($field:ident = $key:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug)]
        #[allow(dead_code)]
        pub(crate) struct Pal {
            $(pub $field: Tone,)*
        }

        const DARK: Pal = Pal { $($field: tokens::color::dark::$key,)* };
        const LIGHT: Pal = Pal { $($field: tokens::color::light::$key,)* };
    };
}

palette! {
    base = BASE, rail = RAIL, surface = SURFACE, glass = GLASS, raised = RAISED, deep = DEEP, field = FIELD,
    edge = EDGE, edge_strong = EDGE_STRONG, edge_hover = EDGE_HOVER, ink = INK, muted = MUTED, faint = FAINT,
    accent = ACCENT, accent_hover = ACCENT_HOVER, accent_ink = ACCENT_INK, accent_line = ACCENT_LINE,
    accent_soft = ACCENT_SOFT, accent_edge = ACCENT_EDGE, copper = COPPER, brass = BRASS, teal = TEAL,
    teal_soft = TEAL_SOFT, violet = VIOLET, amber = AMBER, amber_soft = AMBER_SOFT, danger = DANGER,
    danger_soft = DANGER_SOFT, danger_edge = DANGER_EDGE, ok = OK, ok_soft = OK_SOFT, info = INFO,
    info_soft = INFO_SOFT, never = NEVER, hover = HOVER, selection = SELECTION, focus = FOCUS, shade = SHADE,
    shadow = SHADOW, scrim = SCRIM, hollow = HOLLOW, nav_on = NAV_ON, nav_edge = NAV_EDGE, thumb = THUMB,
    thumb_edge = THUMB_EDGE, knob = KNOB,
}

const FOLLOW: u8 = 0;
const DARK_THEME: u8 = 1;
const LIGHT_THEME: u8 = 2;

static THEME: AtomicU8 = AtomicU8::new(FOLLOW);
static REDUCED: AtomicU8 = AtomicU8::new(FOLLOW);

thread_local! {
    static NIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn launcher_light() -> bool {
    static LIGHT_LAUNCHER: OnceLock<bool> = OnceLock::new();
    *LIGHT_LAUNCHER.get_or_init(|| {
        let light = std::env::var("COROQ_LAUNCHER_DARK").is_ok_and(|v| v.trim() == "0");
        tracing::info!(theme = if light { "light" } else { "dark" }, "overlay: the theme follows the launcher's");
        light
    })
}

fn system_reduced() -> bool {
    static SYSTEM: OnceLock<bool> = OnceLock::new();
    *SYSTEM.get_or_init(|| {
        let reduced = match std::env::var("COROQ_REDUCE_TRANSPARENCY").ok().as_deref().map(str::trim) {
            Some("1") => true,
            Some("0") => false,
            _ => transparency_off(),
        };
        tracing::info!(reduced, "overlay: reduced transparency (Windows' transparency effects, COROQ_REDUCE_TRANSPARENCY)");
        reduced
    })
}

fn transparency_off() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0".encode_utf16().collect();
    let name: Vec<u16> = "EnableTransparency\0".encode_utf16().collect();
    let mut value = 1u32;
    let mut bytes = size_of::<u32>() as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut bytes,
        )
    };
    read == 0 && value == 0
}

pub(crate) fn light() -> bool {
    if NIGHT.with(std::cell::Cell::get) {
        return false;
    }
    match THEME.load(Ordering::Relaxed) {
        DARK_THEME => false,
        LIGHT_THEME => true,
        _ => launcher_light(),
    }
}

pub(crate) fn reduced() -> bool {
    match REDUCED.load(Ordering::Relaxed) {
        DARK_THEME => false,
        LIGHT_THEME => true,
        _ => system_reduced(),
    }
}

#[cfg_attr(not(feature = "overlay-shot"), allow(dead_code))]
pub(crate) fn set_theme(light: Option<bool>) {
    THEME.store(light.map_or(FOLLOW, |l| if l { LIGHT_THEME } else { DARK_THEME }), Ordering::Relaxed);
}

#[cfg_attr(not(feature = "overlay-shot"), allow(dead_code))]
pub(crate) fn set_reduced(reduced: Option<bool>) {
    REDUCED.store(reduced.map_or(FOLLOW, |r| if r { LIGHT_THEME } else { DARK_THEME }), Ordering::Relaxed);
}

pub(crate) fn night<T>(on: bool, f: impl FnOnce() -> T) -> T {
    let before = NIGHT.with(|n| n.replace(on));
    let out = f();
    NIGHT.with(|n| n.set(before));
    out
}

pub(crate) fn pal() -> &'static Pal {
    if light() { &LIGHT } else { &DARK }
}

pub(crate) fn theme_key() -> u8 {
    u8::from(light()) | (u8::from(reduced()) << 1)
}

pub(crate) mod fonts {
    use windows::Win32::Graphics::DirectWrite::*;
    use windows::core::{IUnknown, Interface};

    const FILES: [&[u8]; 8] = [
        include_bytes!("../../../../assets/fonts/IBMPlexSans-Regular.ttf"),
        include_bytes!("../../../../assets/fonts/IBMPlexSans-Medium.ttf"),
        include_bytes!("../../../../assets/fonts/IBMPlexSans-SemiBold.ttf"),
        include_bytes!("../../../../assets/fonts/IBMPlexMono-Medium.ttf"),
        include_bytes!("../../../../assets/fonts/IBMPlexMono-SemiBold.ttf"),
        include_bytes!("../../../../assets/fonts/ArchivoSemiExpanded-Bold.ttf"),
        include_bytes!("../../../../assets/fonts/ArchivoExpanded-ExtraBold.ttf"),
        include_bytes!("../../../../assets/fonts/IndicaWordmark.ttf"),
    ];

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum File {
        Regular = 0,
        Medium = 1,
        SemiBold = 2,
        Mono = 3,
        MonoStrong = 4,
        Title = 5,
        Logo = 6,
        Wordmark = 7,
    }

    impl File {
        pub fn text(weight: i32) -> File {
            match weight {
                ..=449 => File::Regular,
                450..=549 => File::Medium,
                _ => File::SemiBold,
            }
        }

        pub fn mono(weight: i32) -> File {
            if weight >= 550 { File::MonoStrong } else { File::Mono }
        }
    }

    pub(crate) const TEXT: &str = super::tokens::font::text::FAMILY;

    pub(crate) struct Embedded {
        factory: IDWriteFactory,
        loader: IDWriteInMemoryFontFileLoader,
        files: Vec<IDWriteFontFile>,
    }

    impl Embedded {
        pub fn new(factory: &IDWriteFactory) -> windows::core::Result<Embedded> {
            let f5: IDWriteFactory5 = factory.cast()?;
            unsafe {
                let loader = f5.CreateInMemoryFontFileLoader()?;
                factory.RegisterFontFileLoader(&loader)?;
                let mut files = Vec::with_capacity(FILES.len());
                for bytes in FILES {
                    match loader.CreateInMemoryFontFileReference(factory, bytes.as_ptr().cast(), bytes.len() as u32, None::<&IUnknown>) {
                        Ok(file) => files.push(file),
                        Err(e) => {
                            let _ = factory.UnregisterFontFileLoader(&loader);
                            return Err(e);
                        }
                    }
                }
                Ok(Embedded { factory: factory.clone(), loader, files })
            }
        }

        pub fn face(&self, file: File) -> windows::core::Result<IDWriteFontFace> {
            let font = &self.files[file as usize];
            unsafe {
                let (mut supported, mut file_type, mut face_type, mut faces) =
                    (windows::core::BOOL(0), DWRITE_FONT_FILE_TYPE_UNKNOWN, DWRITE_FONT_FACE_TYPE_TRUETYPE, 0u32);
                font.Analyze(&mut supported, &mut file_type, Some(&mut face_type), &mut faces)?;
                if !supported.as_bool() {
                    return Err(windows::core::Error::empty());
                }
                self.factory.CreateFontFace(face_type, &[Some(font.clone())], 0, DWRITE_FONT_SIMULATIONS_NONE)
            }
        }

        pub fn collection(&self) -> windows::core::Result<IDWriteFontCollection1> {
            let f5: IDWriteFactory5 = self.factory.cast()?;
            unsafe {
                let builder = f5.CreateFontSetBuilder()?;
                for file in &self.files {
                    builder.AddFontFile(file)?;
                }
                let set = builder.CreateFontSet()?;
                f5.CreateFontCollectionFromFontSet(&set)
            }
        }
    }

    impl Drop for Embedded {
        fn drop(&mut self) {
            unsafe {
                let _ = self.factory.UnregisterFontFileLoader(&self.loader);
            }
        }
    }
}
