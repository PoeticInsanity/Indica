// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{BOOL, Interface, PCWSTR, Result, w};

use super::lockup::LOGO;
use crate::overlay::design::fonts::{Embedded, File};
use crate::overlay::design::tokens::r#type::logotype::TRACKING;

const WORD: &str = "COROQ";
const WIDE: f32 = 2880.0;
const TALL: f32 = 120.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Metrics {
    pub left: f32,
    pub width: f32,
    pub top: f32,
    pub baseline: f32,
}

pub(super) struct Logotype {
    pub layout: IDWriteTextLayout,
    pub metrics: Metrics,
}

fn embedded_family(face: &IDWriteFontFace, collection: &IDWriteFontCollection) -> Result<(Vec<u16>, DWRITE_FONT_WEIGHT, DWRITE_FONT_STRETCH)> {
    unsafe {
        let font = collection.GetFontFromFontFace(face)?;
        let names = font.GetFontFamily()?.GetFamilyNames()?;
        let (mut index, mut exists) = (0, BOOL(0));
        if names.FindLocaleName(w!("en-us"), &mut index, &mut exists).is_err() || !exists.as_bool() {
            index = 0;
        }
        let mut name = vec![0u16; names.GetStringLength(index)? as usize + 1];
        names.GetString(index, &mut name)?;
        Ok((name, font.GetWeight(), font.GetStretch()))
    }
}

impl Logotype {
    pub(super) fn embedded(dwrite: &IDWriteFactory, embedded: &Embedded, collection: &IDWriteFontCollection) -> Result<Logotype> {
        let (name, weight, stretch) = embedded_family(&embedded.face(File::Logo)?, collection)?;
        Self::new(dwrite, PCWSTR(name.as_ptr()), Some(collection), weight, stretch)
    }

    pub(super) fn new(
        dwrite: &IDWriteFactory,
        family: PCWSTR,
        collection: Option<&IDWriteFontCollection>,
        weight: DWRITE_FONT_WEIGHT,
        stretch: DWRITE_FONT_STRETCH,
    ) -> Result<Logotype> {
        let text: Vec<u16> = WORD.encode_utf16().collect();
        unsafe {
            let format = dwrite.CreateTextFormat(family, collection, weight, DWRITE_FONT_STYLE_NORMAL, stretch, LOGO, w!(""))?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let layout = dwrite.CreateTextLayout(&text, &format, WIDE, TALL)?;
            if let Ok(spaced) = layout.cast::<IDWriteTextLayout1>() {
                let half = LOGO * TRACKING / 2.0;
                spaced.SetCharacterSpacing(half, half, 0.0, DWRITE_TEXT_RANGE { startPosition: 0, length: text.len() as u32 })?;
            }
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            let ink = layout.GetOverhangMetrics()?;
            let mut lines = [DWRITE_LINE_METRICS::default()];
            let mut count = 0;
            layout.GetLineMetrics(Some(&mut lines), &mut count)?;
            let left = -ink.left;
            let metrics = Metrics { left, width: WIDE + ink.right - left, top: -ink.top, baseline: metrics.top + lines[0].baseline };
            Ok(Logotype { layout, metrics })
        }
    }
}
