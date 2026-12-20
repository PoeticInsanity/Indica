// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::mem::ManuallyDrop;

use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_DESTINATION_OUT, D2D1_COMPOSITE_MODE_SOURCE_ATOP,
    D2D1_COMPOSITE_MODE_SOURCE_COPY,
    D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, IWICPalette, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::core::{BOOL, Interface, PCWSTR, Result, w};

use super::Stage;
use super::text::Language;
use crate::overlay::design::fonts::{self as design_fonts, Embedded, File};
use crate::overlay::design::{self, Tone, tokens};

pub const WIDTH_DIP: f32 = 720.0;
pub const HEIGHT_DIP: f32 = 440.0;
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
const RADIUS: f32 = tokens::shape::scale::R4;
const EDGE: f32 = tokens::shape::EDGE_WIDTH;
const DOT: f32 = tokens::shape::dot::SIZE;
const MARGIN: f32 = 36.0;
const MARK: f32 = 146.0;
const MARK_Y: f32 = 158.0;
const GLOW: (f32, f32) = (176.0, 150.0);
const PARALLAX: f32 = 3.0;
const LOGO: f32 = 30.0;
const LOGO_Y: f32 = 290.0;
const LOGO_BOX: f32 = 48.0;
const LINE: f32 = 84.0;
const BAR: f32 = 4.0;
const BAR_Y: f32 = 54.0;
const FOOT: f32 = 36.0;
const SHEEN: f32 = 44.0;
const RIM_AT: [f32; 5] = [0.0, 0.24, 0.5, 0.8, 1.0];
const RIM: f32 = 0.55;
const BODY: u8 = 200;
const FADE: f32 = 0.06;
const COPPER: &[u8] = include_bytes!("../../../../../assets/brand/coroq-3d-512.png");

pub struct What<'a> {
    pub t: f32,
    pub pointer: (f32, f32),
    pub stage: Stage,
    pub done: u64,
    pub total: u64,
    pub detail: &'a str,
    pub language: Language,
}

struct Theme {
    sky: [(Tone, f32, [f32; 2], [f32; 2]); 3],
    sheen: Tone,
    top: Tone,
    glow: Tone,
    dense: Tone,
    rim: [Tone; 5],
    light: Tone,
}

macro_rules! theme {
    ($sky:ident, $glass:ident) => {{
        use tokens::glass::$glass as g;
        use tokens::gradient::$sky::{glows_0 as a, glows_1 as b, glows_2 as c};
        Theme {
            sky: [(a::COLOR, a::ALPHA, a::CENTER, a::RADIUS), (b::COLOR, b::ALPHA, b::CENTER, b::RADIUS), (c::COLOR, c::ALPHA, c::CENTER, c::RADIUS)],
            sheen: g::SHEEN,
            top: g::TOP,
            glow: g::GLOW,
            dense: g::DENSE,
            rim: g::RIM,
            light: g::lights::COPPER,
        }
    }};
}

fn theme() -> Theme {
    if design::light() { theme!(sky_light, light) } else { theme!(sky, dark) }
}

struct Inset {
    dx: f32,
    dy: f32,
    blur: f32,
    spread: f32,
    tone: Tone,
}

struct Fonts {
    stage: IDWriteTextFormat,
    detail: IDWriteTextFormat,
    logotype: IDWriteTextLayout,
    footer: IDWriteTextLayout,
    _embedded: Option<Embedded>,
}

struct Look {
    key: (u32, u32, u32, u8),
    layer: ID2D1Bitmap1,
    mark: Option<(ID2D1Bitmap1, (f32, f32))>,
    glow: ID2D1RadialGradientBrush,
    fill: ID2D1LinearGradientBrush,
}

struct Painter {
    d2d: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    copper: Option<(ID2D1Bitmap1, D2D_RECT_F)>,
    fonts: Fonts,
    look: Option<Look>,
}

struct Targets {
    width: u32,
    height: u32,
    bitmap: ID2D1Bitmap1,
}

struct Composition {
    device: IDCompositionDesktopDevice,
    _target: IDCompositionTarget,
    visual: IDCompositionVisual3,
    opacity: f32,
}

pub struct Renderer {
    _device: ID3D11Device,
    context: ID3D11DeviceContext,
    painter: Painter,
    swap: IDXGISwapChain1,
    composition: Composition,
    targets: Option<Targets>,
    dpi: f32,
    pub adapter: String,
}

fn color(tone: Tone, a: f32) -> D2D1_COLOR_F {
    let rgb = tone.rgb;
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 255) as f32 / 255.0,
        g: ((rgb >> 8) & 255) as f32 / 255.0,
        b: (rgb & 255) as f32 / 255.0,
        a: tone.alpha * a,
    }
}

const CLEAR: D2D1_COLOR_F = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

fn rounded(r: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }
}

fn ellipse(x: f32, y: f32, rx: f32, ry: f32) -> D2D1_ELLIPSE {
    D2D1_ELLIPSE { point: point(x, y), radiusX: rx, radiusY: ry }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn point<T: Copy>(x: f32, y: f32) -> T {
    assert_eq!(size_of::<T>(), size_of::<[f32; 2]>());
    unsafe { std::mem::transmute_copy(&[x, y]) }
}

fn properties(dpi: f32, options: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: FORMAT, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: dpi,
        dpiY: dpi,
        bitmapOptions: options,
        colorContext: ManuallyDrop::new(None),
    }
}

fn device(warp: bool) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
    let make = |kind: D3D_DRIVER_TYPE| -> Result<(ID3D11Device, ID3D11DeviceContext)> {
        let (mut d, mut c) = (None, None);
        unsafe {
            crate::diag::start_memory::watch(
                crate::diag::start_memory::Made::Own,
                || "the launch window's Direct3D 11 device".to_owned(),
                || {
                    D3D11CreateDevice(
                        None,
                        kind,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        Some(&levels),
                        D3D11_SDK_VERSION,
                        Some(&mut d),
                        None,
                        Some(&mut c),
                    )
                },
            )?;
        }
        Ok((d.ok_or_else(windows::core::Error::empty)?, c.ok_or_else(windows::core::Error::empty)?))
    };
    if !warp && let Ok(made) = make(D3D_DRIVER_TYPE_HARDWARE) {
        return Ok(made);
    }
    make(D3D_DRIVER_TYPE_WARP)
}

fn adapter_name(dxgi: &IDXGIDevice) -> Result<String> {
    let desc = unsafe { dxgi.GetAdapter()?.GetDesc()? };
    Ok(String::from_utf16_lossy(&desc.Description).trim_end_matches('\0').to_owned())
}

fn font_family(dwrite: &IDWriteFactory, names: &[PCWSTR]) -> PCWSTR {
    let mut collection = None;
    unsafe {
        if dwrite.GetSystemFontCollection(&mut collection, false).is_ok()
            && let Some(collection) = collection
        {
            for name in names {
                let (mut index, mut exists) = (0, BOOL(0));
                if collection.FindFamilyName(*name, &mut index, &mut exists).is_ok() && exists.as_bool() {
                    return *name;
                }
            }
        }
    }
    w!("Segoe UI")
}

fn face_family(collection: &IDWriteFontCollection, face: &IDWriteFontFace) -> Option<(Vec<u16>, DWRITE_FONT_WEIGHT, DWRITE_FONT_STRETCH)> {
    unsafe {
        let font = collection.GetFontFromFontFace(face).ok()?;
        let names = font.GetFontFamily().ok()?.GetFamilyNames().ok()?;
        let (mut index, mut exists) = (0, BOOL(0));
        if names.FindLocaleName(w!("en-us"), &mut index, &mut exists).is_err() || !exists.as_bool() {
            index = 0;
        }
        let mut name = vec![0u16; names.GetStringLength(index).ok()? as usize + 1];
        names.GetString(index, &mut name).ok()?;
        Some((name, font.GetWeight(), font.GetStretch()))
    }
}

fn text_format(
    dwrite: &IDWriteFactory,
    family: PCWSTR,
    collection: Option<&IDWriteFontCollection>,
    weight: DWRITE_FONT_WEIGHT,
    stretch: DWRITE_FONT_STRETCH,
    size: f32,
    align: DWRITE_TEXT_ALIGNMENT,
) -> Result<IDWriteTextFormat> {
    unsafe {
        let f = dwrite.CreateTextFormat(family, collection, weight, DWRITE_FONT_STYLE_NORMAL, stretch, size, w!(""))?;
        f.SetTextAlignment(align)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(f)
    }
}

fn spaced(dwrite: &IDWriteFactory, words: &str, format: &IDWriteTextFormat, tracking: f32, width: f32, height: f32) -> Result<IDWriteTextLayout> {
    let text = wide(words);
    unsafe {
        let layout = dwrite.CreateTextLayout(&text, format, width, height)?;
        if let Ok(spaced) = layout.cast::<IDWriteTextLayout1>() {
            let range = DWRITE_TEXT_RANGE { startPosition: 0, length: text.len() as u32 };
            spaced.SetCharacterSpacing(tracking / 2.0, tracking / 2.0, 0.0, range)?;
        }
        Ok(layout)
    }
}

fn fonts(plain: bool) -> Result<Fonts> {
    unsafe {
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let embedded = Embedded::new(&dwrite)
            .map_err(|e| tracing::warn!(error = %e, "launch window: the embedded typefaces could not be loaded, the system's are used"))
            .ok();
        let ours = embedded.as_ref().and_then(|e| e.collection().ok()).filter(|c| {
            let (mut index, mut exists) = (0, BOOL(0));
            let name = wide_z(design_fonts::TEXT);
            c.FindFamilyName(PCWSTR(name.as_ptr()), &mut index, &mut exists).is_ok() && exists.as_bool()
        });
        let ours_ref = ours.as_deref();
        let logo = ours_ref.zip(embedded.as_ref()).and_then(|(c, e)| face_family(c, &e.face(File::Logo).ok()?));
        let (text_name, mono_name) = (wide_z(design_fonts::TEXT), wide_z(design_fonts::MONO));
        let display = font_family(&dwrite, &[w!("Segoe UI Variable Display"), w!("Segoe UI")]);
        let body = font_family(&dwrite, &[w!("Segoe UI Variable Text"), w!("Segoe UI")]);
        let mono = font_family(&dwrite, &[w!("Cascadia Mono"), w!("Consolas"), w!("Segoe UI")]);
        let (text, figures) = match ours_ref {
            Some(_) => (PCWSTR(text_name.as_ptr()), PCWSTR(mono_name.as_ptr())),
            None => (body, mono),
        };
        let (words, words_figures, words_ref) = if plain { (body, mono, None) } else { (text, figures, ours_ref) };
        let normal = DWRITE_FONT_STRETCH_NORMAL;
        let logo_format = match &logo {
            Some((name, weight, stretch)) => {
                text_format(&dwrite, PCWSTR(name.as_ptr()), ours_ref, *weight, *stretch, LOGO, DWRITE_TEXT_ALIGNMENT_CENTER)?
            }
            None => text_format(&dwrite, display, None, DWRITE_FONT_WEIGHT_BOLD, normal, LOGO, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        };
        let tag = tokens::r#type::tag::SIZE;
        let footer_format = text_format(&dwrite, figures, ours_ref, DWRITE_FONT_WEIGHT_MEDIUM, normal, tag, DWRITE_TEXT_ALIGNMENT_TRAILING)?;
        Ok(Fonts {
            stage: text_format(&dwrite, words, words_ref, DWRITE_FONT_WEIGHT_SEMI_BOLD, normal, 13.5, DWRITE_TEXT_ALIGNMENT_LEADING)?,
            detail: text_format(&dwrite, words_figures, words_ref, DWRITE_FONT_WEIGHT_MEDIUM, normal, 12.0, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
            logotype: spaced(&dwrite, "COROQ", &logo_format, LOGO * tokens::r#type::logotype::TRACKING, WIDTH_DIP, LOGO_BOX)?,
            footer: spaced(
                &dwrite,
                "THE COROQ CONTRIBUTORS",
                &footer_format,
                tag * tokens::r#type::tag::TRACKING,
                WIDTH_DIP - 2.0 * MARGIN,
                22.0,
            )?,
            _embedded: embedded,
        })
    }
}

fn copper(dc: &ID2D1DeviceContext) -> Result<(ID2D1Bitmap1, D2D_RECT_F)> {
    let started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let made = decode(dc);
    if started {
        unsafe { CoUninitialize() };
    }
    made
}

fn decode(dc: &ID2D1DeviceContext) -> Result<(ID2D1Bitmap1, D2D_RECT_F)> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(COPPER)?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None::<&IWICPalette>, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut sw, mut sh) = (0u32, 0u32);
        converter.GetSize(&mut sw, &mut sh)?;
        let mut whole = vec![0u8; (sw * sh * 4) as usize];
        converter.CopyPixels(std::ptr::null(), sw * 4, &mut whole)?;
        let (mut x0, mut y0, mut x1, mut y1) = (sw, sh, 0u32, 0u32);
        for y in 0..sh {
            for x in 0..sw {
                if whole[((y * sw + x) * 4 + 3) as usize] > BODY {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        if x1 < x0 || y1 < y0 {
            return Err(windows::core::Error::empty());
        }
        let body = D2D_RECT_F { left: x0 as f32, top: y0 as f32, right: (x1 + 1) as f32, bottom: (y1 + 1) as f32 };
        Ok((dc.CreateBitmapFromWicBitmap(&converter, Some(&properties(96.0, D2D1_BITMAP_OPTIONS_NONE)))?, body))
    }
}

fn gradient(dc: &ID2D1DeviceContext, stops: &[(D2D1_COLOR_F, f32)]) -> Result<ID2D1GradientStopCollection> {
    let stops: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|&(color, position)| D2D1_GRADIENT_STOP { position, color }).collect();
    let target: &ID2D1RenderTarget = dc;
    unsafe { target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
}

fn linear(dc: &ID2D1DeviceContext, from: (f32, f32), to: (f32, f32), stops: &[(D2D1_COLOR_F, f32)]) -> Result<ID2D1LinearGradientBrush> {
    let collection = gradient(dc, stops)?;
    let target: &ID2D1RenderTarget = dc;
    unsafe {
        target.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: point(from.0, from.1), endPoint: point(to.0, to.1) },
            None,
            &collection,
        )
    }
}

fn radial(dc: &ID2D1DeviceContext, at: (f32, f32), radius: (f32, f32), stops: &[(D2D1_COLOR_F, f32)]) -> Result<ID2D1RadialGradientBrush> {
    let collection = gradient(dc, stops)?;
    let target: &ID2D1RenderTarget = dc;
    unsafe {
        target.CreateRadialGradientBrush(
            &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: point(at.0, at.1),
                gradientOriginOffset: point(0.0, 0.0),
                radiusX: radius.0,
                radiusY: radius.1,
            },
            None,
            &collection,
        )
    }
}

impl Painter {
    fn new(dxgi: &IDXGIDevice, plain: bool) -> Result<Painter> {
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = crate::diag::start_memory::watch(
                crate::diag::start_memory::Made::Own,
                || "the launch window's Direct2D device".to_owned(),
                || factory.CreateDevice(dxgi),
            )?
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let brush = d2d.CreateSolidColorBrush(&color(design::pal().ink, 1.0), None)?;
            let copper = copper(&d2d).map_err(|e| tracing::warn!(error = %e, "launch window: the mark could not be decoded")).ok();
            Ok(Painter { d2d, brush, copper, fonts: fonts(plain)?, look: None })
        }
    }

    fn inset(&self, w: f32, h: f32, s: &Inset) -> Result<ID2D1Image> {
        let dc = &self.d2d;
        unsafe {
            let factory = dc.GetFactory()?;
            let pad = 2.0 * s.blur + s.dx.abs() + s.dy.abs() + s.spread.abs() + 2.0;
            let outer = factory.CreateRectangleGeometry(&rect(-pad, -pad, w + 2.0 * pad, h + 2.0 * pad))?;
            let hole = factory.CreateRoundedRectangleGeometry(&rounded(
                D2D_RECT_F { left: s.spread + s.dx, top: s.spread + s.dy, right: w - s.spread + s.dx, bottom: h - s.spread + s.dy },
                (RADIUS - s.spread).max(0.0),
            ))?;
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            outer.CombineWithGeometry(&hole, D2D1_COMBINE_MODE_EXCLUDE, None, 0.05, &sink)?;
            sink.Close()?;
            let list = dc.CreateCommandList()?;
            dc.SetTarget(&list);
            dc.BeginDraw();
            self.brush.SetColor(&color(s.tone, 1.0));
            dc.FillGeometry(&path, &self.brush, None::<&ID2D1Brush>);
            dc.EndDraw(None, None)?;
            list.Close()?;
            if s.blur <= 0.0 {
                return list.cast();
            }
            let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
            blur.SetInput(0, &list, true);
            blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &(s.blur / 2.0).to_le_bytes())?;
            blur.SetValue(
                D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0 as u32,
                D2D1_PROPERTY_TYPE_ENUM,
                &(D2D1_GAUSSIANBLUR_OPTIMIZATION_QUALITY.0 as u32).to_le_bytes(),
            )?;
            blur.GetOutput()
        }
    }

    fn look(&mut self, width: u32, height: u32, dpi: f32) -> Result<()> {
        let key = (width, height, dpi.to_bits(), design::theme_key());
        if self.look.as_ref().is_some_and(|l| l.key == key) {
            return Ok(());
        }
        self.look = None;
        let (w, h) = (width as f32 * 96.0 / dpi, height as f32 * 96.0 / dpi);
        let p = design::pal();
        let theme = theme();
        let reduced = design::reduced();
        let mut insets = vec![Inset { dx: 0.0, dy: -18.0, blur: 28.0, spread: -18.0, tone: theme.dense }];
        if !reduced {
            insets.extend([
                Inset { dx: 0.0, dy: 0.0, blur: 22.0, spread: 0.0, tone: theme.glow },
                Inset { dx: 0.0, dy: 0.0, blur: 0.0, spread: 1.0, tone: theme.glow },
                Inset { dx: 1.0, dy: 0.0, blur: 0.0, spread: 0.0, tone: theme.glow },
            ]);
        }
        insets.push(Inset { dx: 0.0, dy: 1.0, blur: 0.0, spread: 0.0, tone: theme.top });
        let dc = &self.d2d;
        let b = &self.brush;
        unsafe {
            dc.SetDpi(dpi, dpi);
            let shadows = insets.iter().map(|s| self.inset(w, h, s)).collect::<Result<Vec<_>>>()?;
            let mark = match &self.copper {
                Some((source, body)) => {
                    let size = source.GetPixelSize();
                    let k = MARK * dpi / 96.0 / (body.bottom - body.top).max(1.0);
                    let (mw, mh) = (((size.width as f32 * k).round() as u32).max(1), ((size.height as f32 * k).round() as u32).max(1));
                    let scaled = dc.CreateBitmap(D2D_SIZE_U { width: mw, height: mh }, None, 0, &properties(dpi, D2D1_BITMAP_OPTIONS_TARGET))?;
                    let out = scaled.GetSize();
                    let black = Tone { rgb: 0, alpha: 1.0 };
                    let from = out.height * (1.0 - FADE);
                    let fade = linear(dc, (0.0, from), (0.0, out.height), &[(color(black, 0.0), 0.0), (color(black, 1.0), 1.0)])?;
                    let foot = dc.CreateCommandList()?;
                    dc.SetTarget(&foot);
                    dc.BeginDraw();
                    dc.FillRectangle(&rect(0.0, from, out.width, out.height - from), &fade);
                    dc.EndDraw(None, None)?;
                    foot.Close()?;
                    dc.SetTarget(&scaled);
                    dc.BeginDraw();
                    dc.Clear(Some(&CLEAR));
                    dc.DrawBitmap(source, Some(&rect(0.0, 0.0, out.width, out.height)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                    dc.DrawImage(&foot, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_DESTINATION_OUT);
                    dc.EndDraw(None, None)?;
                    let (sx, sy) = (out.width / size.width as f32, out.height / size.height as f32);
                    Some((scaled, ((body.left + body.right) / 2.0 * sx, (body.top + body.bottom) / 2.0 * sy)))
                }
                None => None,
            };
            let layer = dc.CreateBitmap(D2D_SIZE_U { width, height }, None, 0, &properties(dpi, D2D1_BITMAP_OPTIONS_TARGET))?;
            let card = rounded(rect(0.0, 0.0, w, h), RADIUS);
            let line = rounded(rect(EDGE / 2.0, EDGE / 2.0, w - EDGE, h - EDGE), RADIUS - EDGE / 2.0);
            let sky = theme
                .sky
                .iter()
                .map(|&(tone, alpha, at, radius)| {
                    radial(dc, (at[0] * w, at[1] * h), (radius[0] * w, radius[1] * h), &[(color(tone, alpha), 0.0), (color(tone, 0.0), 1.0)])
                })
                .collect::<Result<Vec<_>>>()?;
            let sheen = linear(dc, (0.0, 0.0), (0.0, h), &[(color(theme.sheen, 1.0), 0.0), (color(theme.sheen, 0.0), (SHEEN / h).min(0.48))])?;
            let diagonal = (w * w + h * h).sqrt();
            let (ux, uy) = (h / diagonal, w / diagonal);
            let reach = w * h / diagonal;
            let rim_stops: Vec<(D2D1_COLOR_F, f32)> = theme.rim.iter().zip(RIM_AT).map(|(&tone, at)| (color(tone, 1.0), at)).collect();
            let rim = linear(dc, (w / 2.0 - reach * ux, h / 2.0 - reach * uy), (w / 2.0 + reach * ux, h / 2.0 + reach * uy), &rim_stops)?;
            rim.SetOpacity(RIM);
            dc.SetTarget(&layer);
            dc.BeginDraw();
            dc.Clear(Some(&CLEAR));
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            b.SetColor(&color(p.base, 1.0));
            dc.FillRoundedRectangle(&card, b);
            for glow in &sky {
                dc.FillRoundedRectangle(&card, glow);
            }
            if !reduced {
                dc.FillRoundedRectangle(&card, &sheen);
            }
            for shadow in &shadows {
                dc.DrawImage(shadow, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_ATOP);
            }
            b.SetColor(&color(p.edge, 1.0));
            dc.DrawRoundedRectangle(&line, b, EDGE, None::<&ID2D1StrokeStyle>);
            dc.DrawRoundedRectangle(&line, &rim, EDGE, None::<&ID2D1StrokeStyle>);
            b.SetColor(&color(p.ink, 1.0));
            dc.DrawTextLayout(point((w - WIDTH_DIP) / 2.0, LOGO_Y - LOGO_BOX / 2.0), &self.fonts.logotype, b, D2D1_DRAW_TEXT_OPTIONS_NONE);
            b.SetColor(&color(p.faint, 1.0));
            dc.DrawTextLayout(point(MARGIN, h - FOOT), &self.fonts.footer, b, D2D1_DRAW_TEXT_OPTIONS_NONE);
            dc.EndDraw(None, None)?;
            dc.SetTarget(None);
            let light = theme.light;
            let glow = radial(
                dc,
                (w / 2.0, MARK_Y),
                GLOW,
                &[(color(light, 0.9), 0.0), (color(light, 0.38), 0.45), (color(light, 0.0), 1.0)],
            )?;
            let (from, to) = (tokens::gradient::progress::STOPS[0].1, tokens::gradient::progress::STOPS[1].1);
            let fill = linear(dc, (MARGIN, 0.0), (w - MARGIN, 0.0), &[(color(p.copper, 1.0), from), (color(p.accent_line, 1.0), to)])?;
            self.look = Some(Look { key, layer, mark, glow, fill });
        }
        Ok(())
    }

    fn paint(&mut self, target: &ID2D1Bitmap1, width: u32, height: u32, dpi: f32, what: &What) -> Result<()> {
        self.look(width, height, dpi)?;
        let Some(look) = &self.look else {
            return Ok(());
        };
        let (w, h) = (width as f32 * 96.0 / dpi, height as f32 * 96.0 / dpi);
        let px = dpi / 96.0;
        let p = design::pal();
        let dc = &self.d2d;
        let b = &self.brush;
        unsafe {
            dc.SetTarget(target);
            dc.SetDpi(dpi, dpi);
            dc.BeginDraw();
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.DrawImage(&look.layer, None, None, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_COMPOSITE_MODE_SOURCE_COPY);
            look.glow.SetOpacity(0.82 + 0.18 * (what.t * 1.3).sin());
            dc.FillEllipse(&ellipse(w / 2.0, MARK_Y, GLOW.0, GLOW.1), &look.glow);
            if let Some((mark, centre)) = &look.mark {
                let size = mark.GetSize();
                let snap = |v: f32| (v * px).round() / px;
                let x = snap(w / 2.0 - centre.0 + what.pointer.0 * PARALLAX);
                let y = snap(MARK_Y - centre.1 - what.pointer.1 * PARALLAX);
                dc.DrawBitmap(mark, Some(&rect(x, y, size.width, size.height)), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
            }
            let text = |words: &str, format: &IDWriteTextFormat, r: D2D_RECT_F, tone: Tone| {
                b.SetColor(&color(tone, 1.0));
                dc.DrawText(&wide(words), format, &r, b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            };
            let line = h - LINE;
            let dot = ellipse(MARGIN + DOT / 2.0, line + 11.0, DOT / 2.0, DOT / 2.0);
            b.SetColor(&color(p.accent, 1.0));
            dc.FillEllipse(&dot, b);
            b.SetColor(&color(p.accent_line, 1.0));
            dc.DrawEllipse(&ellipse(MARGIN + DOT / 2.0, line + 11.0, DOT / 2.0 - 0.5, DOT / 2.0 - 0.5), b, 1.0, None::<&ID2D1StrokeStyle>);
            let words_x = MARGIN + DOT + 10.0;
            text(what.language.stage(what.stage), &self.fonts.stage, rect(words_x, line, w - MARGIN - words_x, 22.0), p.ink);
            if !what.detail.is_empty() {
                text(what.detail, &self.fonts.detail, rect(MARGIN, line, w - 2.0 * MARGIN, 22.0), p.muted);
            }
            let (bx, by, bw) = (MARGIN, h - BAR_Y, w - 2.0 * MARGIN);
            b.SetColor(&color(p.ink, 0.10));
            dc.FillRoundedRectangle(&rounded(rect(bx, by, bw, BAR), BAR / 2.0), b);
            let (from, to) = if what.total > 0 && what.stage == Stage::Shaders {
                (0.0, (what.done as f32 / what.total as f32).clamp(0.0, 1.0))
            } else {
                let x = (what.t / 1.8).fract();
                let e = x * x * (3.0 - 2.0 * x);
                ((e * 1.3 - 0.3).max(0.0), (e * 1.3).min(1.0))
            };
            if to > from {
                let span = bw * (to - from);
                dc.FillRoundedRectangle(&rounded(rect(bx + bw * from, by, span, BAR), (BAR / 2.0).min(span / 2.0)), &look.fill);
            }
            dc.EndDraw(None, None)?;
        }
        Ok(())
    }
}

impl Renderer {
    pub fn new(hwnd: HWND, width: u32, height: u32, dpi: f32, warp: bool, plain: bool) -> Result<Self> {
        let (device, context) = device(warp)?;
        unsafe {
            let dxgi: IDXGIDevice = device.cast()?;
            let adapter = adapter_name(&dxgi)?;
            let painter = Painter::new(&dxgi, plain)?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(&device, &desc, None)?;
            let comp: IDCompositionDesktopDevice = DCompositionCreateDevice3(&dxgi)?;
            let target = comp.CreateTargetForHwnd(hwnd, true)?;
            let visual = comp.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            let visual: IDCompositionVisual3 = visual.cast()?;
            visual.SetOpacity2(0.0)?;
            comp.Commit()?;
            let composition = Composition { device: comp, _target: target, visual, opacity: 0.0 };
            let mut r = Renderer { _device: device, context, painter, swap, composition, targets: None, dpi, adapter };
            r.resize(width, height, dpi)?;
            Ok(r)
        }
    }

    pub fn resize(&mut self, width: u32, height: u32, dpi: f32) -> Result<()> {
        unsafe {
            self.painter.d2d.SetTarget(None);
            self.targets = None;
            self.context.ClearState();
            self.context.Flush();
            self.swap.ResizeBuffers(2, width, height, FORMAT, DXGI_SWAP_CHAIN_FLAG(0))?;
            let surface: IDXGISurface = self.swap.GetBuffer(0)?;
            let bitmap = self
                .painter
                .d2d
                .CreateBitmapFromDxgiSurface(&surface, Some(&properties(dpi, D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)))?;
            self.dpi = dpi;
            self.targets = Some(Targets { width, height, bitmap });
        }
        Ok(())
    }

    pub fn draw(&mut self, what: &What) -> Result<()> {
        let Some(t) = &self.targets else {
            return Ok(());
        };
        self.painter.paint(&t.bitmap, t.width, t.height, self.dpi, what)
    }

    pub fn present(&self, interval: u32) -> Result<()> {
        unsafe { self.swap.Present(interval, DXGI_PRESENT(0)).ok() }
    }

    pub fn set_opacity(&mut self, opacity: f32) -> Result<()> {
        let c = &mut self.composition;
        if (c.opacity - opacity).abs() > 1e-3 {
            c.opacity = opacity;
            unsafe {
                c.visual.SetOpacity2(opacity)?;
                c.device.Commit()?;
            }
        }
        Ok(())
    }
}

pub fn describe(r: &Renderer) -> String {
    format!("{} (Direct2D)", r.adapter)
}

#[cfg(feature = "overlay-shot")]
pub fn shot(width: u32, height: u32, dpi: f32, plain: bool, what: &What) -> Result<(String, Vec<u8>)> {
    let (device, _context) = device(true)?;
    unsafe {
        let dxgi: IDXGIDevice = device.cast()?;
        let adapter = adapter_name(&dxgi)?;
        let mut painter = Painter::new(&dxgi, plain)?;
        let size = D2D_SIZE_U { width, height };
        let target = painter.d2d.CreateBitmap(size, None, 0, &properties(dpi, D2D1_BITMAP_OPTIONS_TARGET))?;
        painter.paint(&target, width, height, dpi, what)?;
        let read = painter.d2d.CreateBitmap(size, None, 0, &properties(dpi, D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW))?;
        read.CopyFromBitmap(None, &target, None)?;
        let map = read.Map(D2D1_MAP_OPTIONS_READ)?;
        let row = width as usize * 4;
        let mut pixels = Vec::with_capacity(row * height as usize);
        for y in 0..height as usize {
            pixels.extend_from_slice(std::slice::from_raw_parts(map.bits.add(y * map.pitch as usize), row));
        }
        read.Unmap()?;
        Ok((adapter, pixels))
    }
}
