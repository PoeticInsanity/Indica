// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::mem::ManuallyDrop;

use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_ATOP,
    D2D1_COMPOSITE_MODE_SOURCE_COPY, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_FILL_MODE_WINDING,
    D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{BOOL, Interface, PCWSTR, Result, w};

use super::Stage;
use super::lockup::{self, BAR, BAR_RADIUS, BAR_W, DETAIL, GLOW, GLOW_CENTER, GLOW_STOPS, Glow, LABEL, READOUT, TRACK, WARNING};
use super::lockup_art::{self, Paint, Shape};
use super::text::Language;
use crate::overlay::design::fonts::{self as design_fonts, Embedded};
use crate::overlay::design::{self, Tone, tokens};
use crate::overlay::menu::chinese_family;

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
const RADIUS: f32 = tokens::shape::scale::R4;
const EDGE: f32 = tokens::shape::EDGE_WIDTH;
const SHEEN: f32 = 44.0;
const RIM_AT: [f32; 5] = [0.0, 0.24, 0.5, 0.8, 1.0];
const RIM: f32 = 0.55;

pub struct What<'a> {
    pub t: f32,
    pub still: bool,
    pub stage: Stage,
    pub counts: Option<(u64, u64)>,
    pub pressure: Option<(usize, usize)>,
    pub left: &'a str,
    pub language: Language,
}

struct Theme {
    sheen: Tone,
    top: Tone,
    glow: Tone,
    dense: Tone,
    rim: [Tone; 5],
}

macro_rules! theme {
    ($glass:ident) => {{
        use tokens::glass::$glass as g;
        Theme { sheen: g::SHEEN, top: g::TOP, glow: g::GLOW, dense: g::DENSE, rim: g::RIM }
    }};
}

fn theme() -> Theme {
    if design::light() { theme!(light) } else { theme!(dark) }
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
    count: IDWriteTextFormat,
    percent: IDWriteTextFormat,
    warning: IDWriteTextFormat,
    _embedded: Option<Embedded>,
}

enum ArtItem {
    Fill(ID2D1PathGeometry, ID2D1LinearGradientBrush),
    Stroke(ID2D1PathGeometry, ID2D1LinearGradientBrush, f32),
}

struct Look {
    key: (u32, u32, u32, u8),
    layer: ID2D1Bitmap1,
    items: Vec<ArtItem>,
    stroke_style: ID2D1StrokeStyle,
    glow: ID2D1RadialGradientBrush,
    fill: ID2D1LinearGradientBrush,
}

struct Painter {
    d2d: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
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

pub(super) fn point<T: Copy>(x: f32, y: f32) -> T {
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

fn text_format(
    dwrite: &IDWriteFactory,
    family: PCWSTR,
    collection: Option<&IDWriteFontCollection>,
    weight: DWRITE_FONT_WEIGHT,
    size: f32,
    align: DWRITE_TEXT_ALIGNMENT,
) -> Result<IDWriteTextFormat> {
    unsafe {
        let f = dwrite.CreateTextFormat(family, collection, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
        f.SetTextAlignment(align)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(f)
    }
}

fn fonts(chinese: bool) -> Result<Fonts> {
    unsafe {
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let embedded = Embedded::new(&dwrite)
            .map_err(|e| tracing::warn!(error = %e, "launch window: the embedded typefaces could not be loaded, the system's are used"))
            .ok();
        let text_name = wide_z(design_fonts::TEXT);
        let ours = embedded.as_ref().and_then(|e| e.collection().ok()).filter(|c| {
            let (mut index, mut exists) = (0, BOOL(0));
            c.FindFamilyName(PCWSTR(text_name.as_ptr()), &mut index, &mut exists).is_ok() && exists.as_bool()
        });
        let ours_ref = ours.as_deref();
        let (words, words_ref) = match (chinese.then(chinese_family).flatten(), ours_ref) {
            (Some(family), _) => (family, None),
            (None, Some(_)) => (PCWSTR(text_name.as_ptr()), ours_ref),
            (None, None) => (font_family(&dwrite, &[w!("Segoe UI Variable Text"), w!("Segoe UI")]), None),
        };
        Ok(Fonts {
            stage: text_format(&dwrite, words, words_ref, DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.5, DWRITE_TEXT_ALIGNMENT_CENTER)?,
            detail: text_format(&dwrite, words, words_ref, DWRITE_FONT_WEIGHT_NORMAL, 12.5, DWRITE_TEXT_ALIGNMENT_CENTER)?,
            count: text_format(&dwrite, words, words_ref, DWRITE_FONT_WEIGHT_NORMAL, 12.5, DWRITE_TEXT_ALIGNMENT_LEADING)?,
            percent: text_format(&dwrite, words, words_ref, DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.5, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
            warning: text_format(&dwrite, words, words_ref, DWRITE_FONT_WEIGHT_NORMAL, 12.0, DWRITE_TEXT_ALIGNMENT_CENTER)?,
            _embedded: embedded,
        })
    }
}

fn rgb(rgb: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 255) as f32 / 255.0,
        g: ((rgb >> 8) & 255) as f32 / 255.0,
        b: (rgb & 255) as f32 / 255.0,
        a: 1.0,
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

fn lockup_geometry(factory: &ID2D1Factory, shape: &Shape) -> Result<ID2D1PathGeometry> {
    unsafe {
        let geometry = factory.CreatePathGeometry()?;
        let sink = geometry.Open()?;
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        for figure in &shape.figures {
            sink.BeginFigure(point(figure.start[0], figure.start[1]), D2D1_FIGURE_BEGIN_FILLED);
            for op in &figure.ops {
                match *op {
                    lockup_art::Op::Line(to) => {
                        sink.AddLine(point(to[0], to[1]));
                    }
                    lockup_art::Op::Cubic(c1, c2, to) => {
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: point(c1[0], c1[1]),
                            point2: point(c2[0], c2[1]),
                            point3: point(to[0], to[1]),
                        });
                    }
                }
            }
            sink.EndFigure(if figure.closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        }
        sink.Close()?;
        Ok(geometry)
    }
}

impl Painter {
    fn new(dxgi: &IDXGIDevice, chinese: bool) -> Result<Painter> {
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = crate::diag::start_memory::watch(
                crate::diag::start_memory::Made::Own,
                || "the launch window's Direct2D device".to_owned(),
                || factory.CreateDevice(dxgi),
            )?
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let brush = d2d.CreateSolidColorBrush(&color(design::pal().ink, 1.0), None)?;
            Ok(Painter { d2d, brush, fonts: fonts(chinese)?, look: None })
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
            let layer = dc.CreateBitmap(D2D_SIZE_U { width, height }, None, 0, &properties(dpi, D2D1_BITMAP_OPTIONS_TARGET))?;
            let card = rounded(rect(0.0, 0.0, w, h), RADIUS);
            let line = rounded(rect(EDGE / 2.0, EDGE / 2.0, w - EDGE, h - EDGE), RADIUS - EDGE / 2.0);
            let sky = lockup::sky()
                .iter()
                .map(|&Glow { tone, strength, centre: [x, y], radii: [rx, ry] }| {
                    radial(dc, (x * w, y * h), (rx * w, ry * h), &[(color(tone, strength), 0.0), (color(tone, 0.0), 1.0)])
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
            dc.EndDraw(None, None)?;
            dc.SetTarget(None);
            let factory = dc.GetFactory()?;
            let stroke_style = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            let overall = lockup::card_matrix();
            let light_theme = design::light();
            let mut items = Vec::new();
            for path in lockup_art::art() {
                let geometry = lockup_geometry(&factory, &lockup_art::transform(&path.shape, overall))?;
                let base = match path.paint {
                    Paint::Leaf => &lockup_art::LEAF_STOPS[..],
                    Paint::Vein => &lockup_art::VEIN_STOPS[..],
                    Paint::Ink if light_theme => &lockup_art::INK_LIGHT_STOPS[..],
                    Paint::Ink => &lockup_art::INK_DARK_STOPS[..],
                };
                let stops: Vec<(D2D1_COLOR_F, f32)> = base.iter().map(|&(at, value)| (rgb(value), at)).collect();
                let start = overall.point(path.gradient.0);
                let end = overall.point(path.gradient.1);
                let brush = linear(dc, (start[0], start[1]), (end[0], end[1]), &stops)?;
                if path.opacity < 1.0 {
                    brush.SetOpacity(path.opacity);
                }
                if path.width <= 0.0 {
                    items.push(ArtItem::Fill(geometry, brush));
                } else {
                    items.push(ArtItem::Stroke(geometry, brush, path.width * overall.scale_factor()));
                }
            }
            let light = lockup::light();
            let stops = GLOW_STOPS.map(|(at, alpha)| (color(light, alpha), at));
            let glow = radial(dc, (GLOW_CENTER[0], GLOW_CENTER[1]), (GLOW[0], GLOW[1]), &stops)?;
            let [from, to] = lockup::fill().map(|tone| color(tone, 1.0));
            let fill = linear(dc, ((w - BAR_W) / 2.0, 0.0), (w - (w - BAR_W) / 2.0, 0.0), &[(from, 0.0), (to, 1.0)])?;
            self.look = Some(Look { key, layer, items, stroke_style, glow, fill });
        }
        Ok(())
    }

    fn paint(&mut self, target: &ID2D1Bitmap1, width: u32, height: u32, dpi: f32, what: &What) -> Result<()> {
        self.look(width, height, dpi)?;
        let Some(look) = &self.look else {
            return Ok(());
        };
        let (w, h) = (width as f32 * 96.0 / dpi, height as f32 * 96.0 / dpi);
        let p = design::pal();
        let dc = &self.d2d;
        let b = &self.brush;
        unsafe {
            dc.SetTarget(target);
            dc.SetDpi(dpi, dpi);
            dc.BeginDraw();
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.DrawImage(&look.layer, None, None, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_COMPOSITE_MODE_SOURCE_COPY);
            look.glow.SetOpacity(lockup::glow_strength(what.t, what.still));
            dc.FillEllipse(&ellipse(GLOW_CENTER[0], GLOW_CENTER[1], GLOW[0], GLOW[1]), &look.glow);
            for item in &look.items {
                match item {
                    ArtItem::Fill(geometry, brush) => {
                        dc.FillGeometry(geometry, brush, None::<&ID2D1Brush>);
                    }
                    ArtItem::Stroke(geometry, brush, width) => {
                        dc.DrawGeometry(geometry, brush, *width, Some(&look.stroke_style));
                    }
                }
            }

            let (bar_x, bar_w) = ((w - BAR_W) / 2.0, BAR_W);
            let (bar_y, bar_h) = (BAR[0], BAR[1]);
            b.SetColor(&color(p.ink, TRACK));
            dc.FillRoundedRectangle(&rounded(rect(bar_x, bar_y, bar_w, bar_h), BAR_RADIUS), b);
            let readout = what.counts.filter(|&(_, total)| total > 0).map(|(ready, total)| {
                let ready = ready.min(total);
                let fraction = (ready as f64 / total as f64).clamp(0.0, 1.0) as f32;
                let percent = format!("{}%", u128::from(ready) * 100 / u128::from(total));
                (fraction, percent, what.language.pipelines(ready, total))
            });
            match &readout {
                Some((fraction, ..)) => {
                    let span = bar_w * fraction.clamp(0.0, 1.0);
                    if span > 0.0 {
                        dc.FillRoundedRectangle(&rounded(rect(bar_x, bar_y, span, bar_h), BAR_RADIUS.min(span / 2.0)), &look.fill);
                    }
                }
                None => {
                    let span = bar_w * 0.20;
                    let quiet = Tone { rgb: 0xe2b8ff, alpha: 1.0 };
                    b.SetColor(&color(quiet, 0.55));
                    dc.FillRoundedRectangle(&rounded(rect(bar_x + (bar_w - span) / 2.0, bar_y, span, bar_h), BAR_RADIUS), b);
                }
            }
            let draw = |words: &str, format: &IDWriteTextFormat, r: D2D_RECT_F, tone: Tone| {
                b.SetColor(&color(tone, 1.0));
                dc.DrawText(&wide(words), format, &r, b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            };
            draw(what.language.stage(what.stage), &self.fonts.stage, rect(bar_x, LABEL[0], bar_w, LABEL[1]), p.ink);
            if !what.left.is_empty() {
                draw(what.left, &self.fonts.detail, rect(bar_x, DETAIL[0], bar_w, DETAIL[1]), p.muted);
            }
            if let Some((_, percent, counts)) = &readout {
                draw(percent, &self.fonts.percent, rect(bar_x + bar_w - 100.0, READOUT[0], 100.0, READOUT[1]), p.ink);
                draw(counts, &self.fonts.count, rect(bar_x, READOUT[0], bar_w - 112.0, READOUT[1]), p.muted);
            }
            if let Some((slots, ceiling)) = what.pressure {
                let line = what.language.pressure(slots, ceiling);
                draw(&line, &self.fonts.warning, rect(bar_x, WARNING[0], bar_w, WARNING[1]), p.amber);
            }
            dc.EndDraw(None, None)?;
        }
        let _ = h;
        Ok(())
    }
}

impl Renderer {
    pub fn new(hwnd: HWND, width: u32, height: u32, dpi: f32, warp: bool, chinese: bool) -> Result<Self> {
        let (device, context) = device(warp)?;
        unsafe {
            let dxgi: IDXGIDevice = device.cast()?;
            let adapter = adapter_name(&dxgi)?;
            let painter = Painter::new(&dxgi, chinese)?;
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
pub fn shot(width: u32, height: u32, dpi: f32, chinese: bool, what: &What) -> Result<(String, Vec<u8>)> {
    let (device, _context) = device(true)?;
    unsafe {
        let dxgi: IDXGIDevice = device.cast()?;
        let adapter = adapter_name(&dxgi)?;
        let mut painter = Painter::new(&dxgi, chinese)?;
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
