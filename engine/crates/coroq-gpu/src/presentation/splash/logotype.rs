// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::mem::ManuallyDrop;

use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{BOOL, Interface, PCWSTR, Result, w};

use super::lockup::{LOGO, Lockup};
use super::mask::Mask;
use crate::overlay::design::fonts::{Embedded, File};
use crate::overlay::design::tokens::r#type::logotype::TRACKING;

const WORD: &str = "INDICA";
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
        let (name, weight, stretch) = embedded_family(&embedded.face(File::Wordmark)?, collection)?;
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
            let format = dwrite.CreateTextFormat(family, collection, weight, DWRITE_FONT_STYLE_ITALIC, stretch, LOGO, w!(""))?;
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

    fn letters(&self) -> Result<Vec<f32>> {
        (0..WORD.len() as u32)
            .map(|at| {
                let (mut x, mut y, mut hit) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
                unsafe { self.layout.HitTestTextPosition(at, false, &mut x, &mut y, &mut hit)? };
                Ok(x + LOGO * TRACKING / 2.0)
            })
            .collect()
    }
}

fn rendering(face: &IDWriteFontFace, size: f32) -> Result<(DWRITE_RENDERING_MODE, DWRITE_GRID_FIT_MODE)> {
    let (mut mode, mut fit) = (DWRITE_RENDERING_MODE_DEFAULT, DWRITE_GRID_FIT_MODE_DEFAULT);
    let (threshold, measuring) = (DWRITE_OUTLINE_THRESHOLD_ANTIALIASED, DWRITE_MEASURING_MODE_NATURAL);
    unsafe {
        face.cast::<IDWriteFontFace2>()?
            .GetRecommendedRenderingMode(size, 96.0, 96.0, None, false, threshold, measuring, None, &mut mode, &mut fit)?;
    }
    let outline = mode == DWRITE_RENDERING_MODE_OUTLINE;
    Ok(if outline { (DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_GRID_FIT_MODE_DISABLED) } else { (mode, fit) })
}

pub(crate) fn draw(at: [f32; 2], scale: f32) -> Result<(Lockup, Mask)> {
    unsafe {
        let dwrite: IDWriteFactory2 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let embedded = Embedded::new(&dwrite)?;
        let collection: IDWriteFontCollection = embedded.collection()?.cast()?;
        let logotype = Logotype::embedded(&dwrite, &embedded, &collection)?;
        let lockup = Lockup::new(&logotype.metrics);
        let letters = logotype.letters()?;
        let left = at[0] + (lockup.word[0] + letters[0]) * scale;
        let baseline = (at[1] + lockup.baseline(&logotype.metrics, scale)).round();
        let face = embedded.face(File::Wordmark)?;
        let size = LOGO * scale;
        let (mode, fit) = rendering(&face, size)?;
        let codes: Vec<u32> = WORD.chars().map(u32::from).collect();
        let mut indices = vec![0u16; codes.len()];
        face.GetGlyphIndices(codes.as_ptr(), codes.len() as u32, indices.as_mut_ptr())?;
        let advances: Vec<f32> = letters.windows(2).map(|pair| (pair[1] - pair[0]) * scale).chain([0.0]).collect();
        let run = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(Some(face)),
            fontEmSize: size,
            glyphCount: indices.len() as u32,
            glyphIndices: indices.as_ptr(),
            glyphAdvances: advances.as_ptr(),
            glyphOffsets: std::ptr::null(),
            isSideways: false.into(),
            bidiLevel: 0,
        };
        let analysis = dwrite.CreateGlyphRunAnalysis(
            &run,
            None,
            mode,
            DWRITE_MEASURING_MODE_NATURAL,
            fit,
            DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
            left,
            baseline,
        );
        drop(ManuallyDrop::into_inner(run.fontFace));
        let analysis = analysis?;
        let bounds = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1)?;
        let (width, height) = ((bounds.right - bounds.left).max(0) as u32, (bounds.bottom - bounds.top).max(0) as u32);
        let mut pixels = vec![0u8; (width * height) as usize];
        if !pixels.is_empty() {
            analysis.CreateAlphaTexture(DWRITE_TEXTURE_ALIASED_1x1, &bounds, &mut pixels)?;
        }
        Ok((lockup, Mask { left: bounds.left, top: bounds.top, width, height, pixels }))
    }
}
