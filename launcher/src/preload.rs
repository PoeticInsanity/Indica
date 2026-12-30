// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
#[path = "portable.rs"]
pub(crate) mod portable;
#[path = "launcher/visual.rs"]
pub(crate) mod visual;

#[path = "preload_art.rs"]
mod lockup_art;

use anyhow::{Context, Result};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute},
            Imaging::*,
        },
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::WindowsAndMessaging::*,
    },
    core::{Error, HSTRING, Interface, PCWSTR, w},
};

const WIDTH: i32 = 960;
const HEIGHT: i32 = 540;
const SKIP: u32 = WM_APP + 12;
const INK: u32 = 0xf4ecff;
const HEADING_RECT: [f32; 4] = [45.0, 132.0, 870.0, 72.0];
const HINT_RECT: [f32; 4] = [60.0, 216.0, 840.0, 58.0];
const CARD_RECT: [f32; 4] = [32.0, 294.0, 896.0, 216.0];
const SKIP_RECT: [f32; 4] = [790.0, 448.0, 116.0, 48.0];
const LOCKUP_LEFT: f32 = 368.0;
const LOCKUP_TOP: f32 = 12.0;
const LOCKUP_SCALE: f32 = 0.35;
const AURA_CENTER: [f32; 2] = [480.0, 72.0];
const AURA_RADII: [f32; 2] = [220.0, 105.0];
const AURA_STOPS: [f32; 3] = [0.0, 0.45, 1.0];
const AURA_DARK: [f32; 3] = [0.16, 0.05, 0.0];
const AURA_LIGHT: [f32; 3] = [0.08, 0.025, 0.0];

pub(crate) fn needed_only() -> bool {
    std::env::var("COROQ_PRECOMPILE_SCOPE").is_ok_and(|scope| scope.trim() == "needed")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Progress {
    pub done: u32,
    pub total: u32,
    pub failed: u32,
    pub held: bool,
}

impl Progress {
    #[allow(dead_code)]
    pub fn parse(line: &str) -> Option<Self> {
        let mut parts = line.split_ascii_whitespace();
        if parts.next()? != "precompile" {
            return None;
        }
        let value = Self {
            done: parts.next()?.parse().ok()?,
            total: parts.next()?.parse().ok()?,
            failed: parts.next()?.parse().ok()?,
            held: false,
        };
        (parts.next().is_none() && value.done <= value.total && value.failed <= value.done)
            .then_some(value)
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Preparing,
    Skipping,
    Finalizing,
    Failed,
}

impl Stage {
    pub(crate) fn button(self) -> Option<&'static str> {
        match self {
            Stage::Preparing => Some("skip"),
            Stage::Failed => Some("continueStep"),
            Stage::Skipping | Stage::Finalizing => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub progress: Progress,
    pub stage: Stage,
    pub close: bool,
}

fn grouped(n: u32) -> String {
    let mut s = String::new();
    for (i, c) in n.to_string().chars().rev().enumerate() {
        if i != 0 && i % 3 == 0 {
            s.push(' ');
        }
        s.push(c);
    }
    s.chars().rev().collect()
}

pub(crate) fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

pub(crate) fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 255) as f32 / 255.,
        g: ((rgb >> 8) & 255) as f32 / 255.,
        b: (rgb & 255) as f32 / 255.,
        a,
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

struct Form(HWND);
impl Drop for Form {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

pub(crate) struct Window {
    form: Form,
    canvas: Canvas,
    _apartment: Apartment,
}

fn extent(dpi: i32, zoom: f64, screen: (i32, i32)) -> (i32, i32) {
    let plain = (WIDTH * dpi / 96, HEIGHT * dpi / 96);
    let room = |screen: i32, plain: i32| 0.9 * f64::from(screen) / f64::from(plain);
    let zoom = zoom.min(room(screen.0, plain.0)).min(room(screen.1, plain.1)).clamp(1., 1.3);
    let side = |plain: i32, screen: i32| ((f64::from(plain) * zoom).round() as i32).min(screen);
    (side(plain.0, screen.0), side(plain.1, screen.1))
}

unsafe extern "system" fn events(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE => {
                let _ = PostMessageW(Some(hwnd), SKIP, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

impl Window {
    pub fn open() -> Result<Self> {
        visual::enable_dpi();
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let apartment = Apartment;
            let instance = GetModuleHandleW(None)?.into();
            let class = w!("IndicaShaderPreload");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(events),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&wc);
            let dpi = if *visual::RESTYLE {
                windows::Win32::UI::HiDpi::GetDpiForSystem() as i32
            } else {
                96
            };
            let screen = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let zoom = std::env::var("COROQ_LAUNCHER_ZOOM").ok().and_then(|v| v.parse().ok());
            let (w, h) = extent(dpi, zoom.unwrap_or(1.), screen);
            let form = Form(CreateWindowExW(
                WS_EX_APPWINDOW,
                class,
                w!("Indica"),
                WS_POPUP,
                (screen.0 - w) / 2,
                (screen.1 - h) / 2,
                w,
                h,
                None,
                None,
                Some(instance),
                None,
            )?);
            let corners = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                form.0,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corners).cast(),
                size_of_val(&DWMWCP_ROUND) as u32,
            );
            let canvas = Canvas::new(form.0)?;
            Ok(Self {
                form,
                canvas,
                _apartment: apartment,
            })
        }
    }

    pub fn run(&mut self, mut update: impl FnMut(bool) -> Result<Frame>) -> Result<()> {
        let start = Instant::now();
        let mut frame = start;
        let mut fraction = 0.;
        let mut pressed = false;
        let mut hover = false;
        let mut focused = false;
        let hwnd = self.form.0;
        unsafe {
            if SetTimer(Some(hwnd), 1, 16, None) == 0 {
                return Err(Error::from_thread().into());
            }
            let _ = ShowWindow(hwnd, SW_SHOW);
            loop {
                let mut msg = MSG::default();
                let status = GetMessageW(&mut msg, None, 0, 0).0;
                if status == -1 {
                    return Err(Error::from_thread().into());
                }
                if status == 0 {
                    return Ok(());
                }
                if msg.hwnd == hwnd {
                    let x = (msg.lParam.0 as i16) as i32;
                    let y = ((msg.lParam.0 >> 16) as i16) as i32;
                    let mut area = windows::Win32::Foundation::RECT::default();
                    GetClientRect(hwnd, &mut area)?;
                    let x = x * WIDTH / area.right.max(1);
                    let y = y * HEIGHT / area.bottom.max(1);
                    let on_button = (SKIP_RECT[0] as i32..=SKIP_RECT[0] as i32 + SKIP_RECT[2] as i32).contains(&x)
                        && (SKIP_RECT[1] as i32..=SKIP_RECT[1] as i32 + SKIP_RECT[3] as i32).contains(&y);
                    match msg.message {
                        WM_MOUSEMOVE => hover = on_button,
                        WM_KEYDOWN if *visual::RESTYLE && msg.wParam.0 == 9 => focused = true,
                        WM_LBUTTONUP if on_button => pressed = true,
                        WM_KEYDOWN if matches!(msg.wParam.0, 13 | 27 | 32) => pressed = true,
                        SKIP => pressed = true,
                        WM_TIMER => {
                            let hit = pressed;
                            pressed = false;
                            let view = update(hit)?;
                            let value = view.progress;
                            let now = Instant::now();
                            let target = f64::from(value.done) / f64::from(value.total.max(1));
                            fraction += (target - fraction)
                                * (1. - (-14. * (now - frame).as_secs_f64()).exp());
                            if (fraction - target).abs() < 0.001 || value.done == value.total {
                                fraction = target;
                            }
                            frame = now;
                            self.canvas.draw(
                                view,
                                fraction as f32,
                                now - start,
                                hover || focused,
                            )?;
                            if view.close {
                                return Ok(());
                            }
                        }
                        _ => {}
                    }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

const FONTS: [&[u8]; 4] = [
    include_bytes!("../assets/launcher/fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/launcher/fonts/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../assets/launcher/fonts/IBMPlexMono-Medium.ttf"),
    include_bytes!("../assets/launcher/fonts/ArchivoExpanded-ExtraBold.ttf"),
];

#[derive(Clone, Copy)]
pub(crate) enum Face {
    Text,
    TextStrong,
    Mono,
    Logo,
}

impl Face {
    fn wanted(self) -> (&'static str, DWRITE_FONT_WEIGHT, DWRITE_FONT_STRETCH) {
        match self {
            Face::Text => ("Plex Sans", DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL),
            Face::TextStrong => ("Plex Sans", DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STRETCH_NORMAL),
            Face::Mono => ("Plex Mono", DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_STRETCH_NORMAL),
            Face::Logo => ("Archivo", DWRITE_FONT_WEIGHT_EXTRA_BOLD, DWRITE_FONT_STRETCH_EXPANDED),
        }
    }

    fn fallback(self) -> PCWSTR {
        match self {
            Face::Mono => w!("Cascadia Mono"),
            Face::Logo => w!("Segoe UI Variable Display"),
            Face::Text | Face::TextStrong => w!("Segoe UI Variable Text"),
        }
    }
}

pub(crate) struct Faces {
    write: IDWriteFactory,
    collection: Option<IDWriteFontCollection>,
    loader: Option<IDWriteInMemoryFontFileLoader>,
}

impl Faces {
    pub fn new() -> Result<Self> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let (collection, loader) = match Self::embedded(&write) {
                Ok((collection, loader)) => (Some(collection), Some(loader)),
                Err(_) => (None, None),
            };
            Ok(Self { write, collection, loader })
        }
    }

    unsafe fn embedded(write: &IDWriteFactory) -> Result<(IDWriteFontCollection, IDWriteInMemoryFontFileLoader)> {
        unsafe {
            let f5: IDWriteFactory5 = write.cast()?;
            let loader = f5.CreateInMemoryFontFileLoader()?;
            write.RegisterFontFileLoader(&loader)?;
            let made = (|| -> Result<IDWriteFontCollection> {
                let builder = f5.CreateFontSetBuilder()?;
                for bytes in FONTS {
                    let file = loader.CreateInMemoryFontFileReference(write, bytes.as_ptr().cast(), bytes.len() as u32, None)?;
                    builder.AddFontFile(&file)?;
                }
                Ok(f5.CreateFontCollectionFromFontSet(&builder.CreateFontSet()?)?.cast()?)
            })();
            match made {
                Ok(collection) => Ok((collection, loader)),
                Err(e) => {
                    let _ = write.UnregisterFontFileLoader(&loader);
                    Err(e)
                }
            }
        }
    }

    fn family(&self, face: Face) -> Option<Vec<u16>> {
        let (part, weight, stretch) = face.wanted();
        let collection = self.collection.as_ref()?;
        unsafe {
            for i in 0..collection.GetFontFamilyCount() {
                let Ok(family) = collection.GetFontFamily(i) else { continue };
                let Ok(font) = family.GetFirstMatchingFont(weight, stretch, DWRITE_FONT_STYLE_NORMAL) else { continue };
                if font.GetWeight() != weight || font.GetStretch() != stretch {
                    continue;
                }
                let Ok(names) = family.GetFamilyNames() else { continue };
                let Ok(length) = names.GetStringLength(0) else { continue };
                let mut name = vec![0u16; length as usize + 1];
                if names.GetString(0, &mut name).is_err() {
                    continue;
                }
                if String::from_utf16_lossy(&name[..length as usize]).contains(part) {
                    return Some(name);
                }
            }
        }
        None
    }

    pub fn format(&self, face: Face, size: f32) -> Result<IDWriteTextFormat> {
        let (_, weight, stretch) = face.wanted();
        unsafe {
            Ok(match self.family(face) {
                Some(name) => self.write.CreateTextFormat(
                    PCWSTR(name.as_ptr()),
                    self.collection.as_ref(),
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    stretch,
                    size,
                    w!(""),
                )?,
                None => self.write.CreateTextFormat(
                    face.fallback(),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!(""),
                )?,
            })
        }
    }
}

impl Drop for Faces {
    fn drop(&mut self) {
        if let Some(loader) = &self.loader {
            unsafe {
                let _ = self.write.UnregisterFontFileLoader(loader);
            }
        }
    }
}

#[derive(Clone)]
enum ArtItem {
    Fill(ID2D1PathGeometry, ID2D1LinearGradientBrush),
    Stroke(ID2D1PathGeometry, ID2D1LinearGradientBrush, f32),
}

fn vector(at: [f32; 2]) -> windows_numerics::Vector2 {
    windows_numerics::Vector2 { X: at[0], Y: at[1] }
}

fn lockup_geometry(factory: &ID2D1Factory, shape: &lockup_art::Shape) -> Result<ID2D1PathGeometry> {
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        for figure in &shape.figures {
            sink.BeginFigure(vector(figure.start), D2D1_FIGURE_BEGIN_FILLED);
            for op in &figure.ops {
                match *op {
                    lockup_art::Op::Line(to) => sink.AddLine(vector(to)),
                    lockup_art::Op::Cubic(c1, c2, to) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: vector(c1),
                        point2: vector(c2),
                        point3: vector(to),
                    }),
                }
            }
            sink.EndFigure(if figure.closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        }
        sink.Close()?;
        Ok(path)
    }
}

fn linear_gradient(
    target: &ID2D1RenderTarget,
    start: [f32; 2],
    end: [f32; 2],
    stops: &[(f32, u32)],
    opacity: f32,
) -> Result<ID2D1LinearGradientBrush> {
    unsafe {
        let stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|&(position, rgb)| D2D1_GRADIENT_STOP { position, color: color(rgb, 1.0) })
            .collect();
        let collection = target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let brush = target.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: vector(start), endPoint: vector(end) },
            None,
            &collection,
        )?;
        if opacity < 1.0 {
            brush.SetOpacity(opacity);
        }
        Ok(brush)
    }
}

fn radial_aura(target: &ID2D1RenderTarget, dark: bool) -> Result<ID2D1RadialGradientBrush> {
    let accent = if dark { 0xb45cff } else { 0x6d28d9 };
    let alphas = if dark { AURA_DARK } else { AURA_LIGHT };
    unsafe {
        let stops: Vec<D2D1_GRADIENT_STOP> = AURA_STOPS
            .iter()
            .zip(alphas)
            .map(|(&position, alpha)| D2D1_GRADIENT_STOP { position, color: color(accent, alpha) })
            .collect();
        let collection = target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        Ok(target.CreateRadialGradientBrush(
            &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: vector(AURA_CENTER),
                gradientOriginOffset: vector([0.0, 0.0]),
                radiusX: AURA_RADII[0],
                radiusY: AURA_RADII[1],
            },
            None,
            &collection,
        )?)
    }
}

struct Canvas {
    target: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    aura: ID2D1RadialGradientBrush,
    items: Vec<ArtItem>,
    stroke_style: ID2D1StrokeStyle,
    _faces: Faces,
    heading: IDWriteTextFormat,
    number: IDWriteTextFormat,
    body: IDWriteTextFormat,
    right: IDWriteTextFormat,
    button: IDWriteTextFormat,
}

impl Canvas {
    fn new(hwnd: HWND) -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let mut size = windows::Win32::Foundation::RECT::default();
            GetClientRect(hwnd, &mut size)?;
            let target = factory.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES {
                    dpiX: 96. * size.right as f32 / WIDTH as f32,
                    dpiY: 96. * size.bottom as f32 / HEIGHT as f32,
                    ..Default::default()
                },
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U {
                        width: size.right as u32,
                        height: size.bottom as u32,
                    },
                    ..Default::default()
                },
            )?;
            Self::on(target.cast()?)
        }
    }

    fn on(target: ID2D1RenderTarget) -> Result<Self> {
        unsafe {
            let brush = target.CreateSolidColorBrush(&color(INK, 1.), None)?;
            let factory = target.GetFactory()?;
            let stroke_style = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            let dark = *visual::DARK;
            let aura = radial_aura(&target, dark)?;
            let overall = lockup_art::Affine::mul(
                lockup_art::Affine::translate(LOCKUP_LEFT, LOCKUP_TOP),
                lockup_art::Affine::scale(LOCKUP_SCALE),
            );
            let mut items = Vec::new();
            for path in lockup_art::art() {
                let geometry = lockup_geometry(&factory, &lockup_art::transform(&path.shape, overall))?;
                let stops = match path.paint {
                    lockup_art::Paint::Leaf => &lockup_art::LEAF_STOPS[..],
                    lockup_art::Paint::Vein => &lockup_art::VEIN_STOPS[..],
                    lockup_art::Paint::Ink if dark => &lockup_art::INK_DARK_STOPS[..],
                    lockup_art::Paint::Ink => &lockup_art::INK_LIGHT_STOPS[..],
                };
                let start = overall.point(path.gradient.0);
                let end = overall.point(path.gradient.1);
                let fill = linear_gradient(&target, start, end, stops, path.opacity)?;
                if path.width <= 0.0 {
                    items.push(ArtItem::Fill(geometry, fill));
                } else {
                    items.push(ArtItem::Stroke(geometry, fill, path.width * overall.scale_factor()));
                }
            }
            let faces = Faces::new()?;
            let right = faces.format(Face::Text, 16.)?;
            right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            let button = faces.format(Face::TextStrong, 15.)?;
            button.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            button.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            Ok(Self {
                target,
                brush,
                aura,
                items,
                stroke_style,
                heading: faces.format(Face::Logo, 40.)?,
                number: faces.format(Face::Mono, 30.)?,
                body: faces.format(Face::Text, 16.)?,
                right,
                button,
                _faces: faces,
            })
        }
    }

    fn draw_brand(&self) {
        unsafe {
            self.target.FillEllipse(
                &D2D1_ELLIPSE { point: vector(AURA_CENTER), radiusX: AURA_RADII[0], radiusY: AURA_RADII[1] },
                &self.aura,
            );
            for item in &self.items {
                match item {
                    ArtItem::Fill(geometry, fill) => {
                        self.target.FillGeometry(geometry, fill, None);
                    }
                    ArtItem::Stroke(geometry, fill, width) => {
                        self.target.DrawGeometry(geometry, fill, *width, Some(&self.stroke_style));
                    }
                }
            }
        }
    }

    fn block(&self, r: D2D_RECT_F, radius: f32, rgb: u32, alpha: f32) {
        unsafe {
            self.brush.SetColor(&color(rgb, alpha));
            self.target.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: radius,
                    radiusY: radius,
                },
                &self.brush,
            );
        }
    }

    fn bar(&self, r: D2D_RECT_F, from: u32, to: u32) {
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0., color: color(from, 1.) },
                D2D1_GRADIENT_STOP { position: 1., color: color(to, 1.) },
            ];
            let Ok(collection) = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else {
                return self.block(r, (r.bottom - r.top) / 2., to, 1.);
            };
            let points = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: windows_numerics::Vector2 { X: r.left, Y: r.top },
                endPoint: windows_numerics::Vector2 { X: r.left + 850., Y: r.top },
            };
            let Ok(fill) = self.target.CreateLinearGradientBrush(&points, None, &collection) else {
                return self.block(r, (r.bottom - r.top) / 2., to, 1.);
            };
            let radius = (r.bottom - r.top) / 2.;
            self.target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, &fill);
        }
    }

    fn text(&self, text: &str, font: &IDWriteTextFormat, r: D2D_RECT_F, rgb: u32) {
        unsafe {
            self.brush.SetColor(&color(rgb, 1.));
            self.target.DrawText(
                &text.encode_utf16().collect::<Vec<_>>(),
                font,
                &r,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn draw_desktop(
        &self,
        view: Frame,
        fraction: f32,
        elapsed: Duration,
        hover: bool,
    ) -> Result<()> {
        use visual::{t, tone};
        let value = view.progress;
        let ink = tone(0x120b1d, 0xf4ecff);
        let muted = tone(0x55466e, 0xb9a8d6);
        let accent = tone(0x6d28d9, 0xb45cff);
        unsafe {
            self.target.BeginDraw();
            self.target
                .Clear(Some(&color(tone(0xf4f0fa, 0x07040d), 1.)));
        }
        let _ = elapsed;
        self.draw_brand();
        let title = t("warmTitle");
        let title = if title.split_whitespace().count() <= 4 { title.to_uppercase() } else { title.to_owned() };
        self.text(&title, &self.heading, rect(HEADING_RECT[0], HEADING_RECT[1], HEADING_RECT[2], HEADING_RECT[3]), ink);
        let hint = match view.stage {
            Stage::Preparing => if needed_only() { t("warmHintNeeded") } else { t("warmHint") },
            Stage::Skipping | Stage::Finalizing => t("warmHintFinalizing"),
            Stage::Failed => t("warmHintFailed"),
        };
        self.text(hint, &self.body, rect(HINT_RECT[0], HINT_RECT[1], HINT_RECT[2], HINT_RECT[3]), muted);
        self.block(
            rect(CARD_RECT[0], CARD_RECT[1], CARD_RECT[2], CARD_RECT[3]),
            28.,
            tone(0xfbf9ff, 0x1a0e26),
            1.,
        );
        self.text(
            &format!("{:.0} %", fraction * 100.),
            &self.number,
            rect(55., 312., 132., 54.),
            accent,
        );
        let count = |n: u32| {
            if visual::english() {
                grouped(n).replace('\u{202f}', ",")
            } else {
                grouped(n)
            }
        };
        self.text(
            &t("pipelines")
                .replace("{0}", &count(value.done))
                .replace("{1}", &count(value.total)),
            &self.body,
            rect(185., 329., 395., 32.),
            ink,
        );
        let eta: String = match view.stage {
            Stage::Finalizing => t("warmFinalizing").into(),
            Stage::Skipping => String::new(),
            Stage::Failed => {
                if value.failed > 0 {
                    t("warmFailed").replace("{0}", &count(value.failed))
                } else {
                    t("warmupFailed").into()
                }
            }
            Stage::Preparing => {
                if value.done == 0 {
                    t("estimating").into()
                } else if value.total == value.done {
                    if value.failed == 0 {
                        t("done").into()
                    } else {
                        t("warmFailed").replace("{0}", &count(value.failed))
                    }
                } else {
                    let seconds = (elapsed.as_secs_f64() * f64::from(value.total - value.done)
                        / f64::from(value.done))
                    .ceil()
                    .max(1.) as u64;
                    if seconds < 60 {
                        t("seconds").replace("{0}", &seconds.to_string())
                    } else {
                        t("minutes").replace("{0}", &seconds.div_ceil(60).to_string())
                    }
                }
            }
        };
        self.text(&eta, &self.right, rect(580., 329., 324., 32.), muted);
        self.block(rect(55., 378., 850., 5.), 2.5, tone(0xede4f8, 0x241434), 1.);
        if fraction > 0. {
            self.bar(rect(55., 378., 850. * fraction, 5.), tone(0x6d28d9, 0x9d6bff), accent);
        }
        if view.stage == Stage::Skipping {
            self.text(t("skipping"), &self.body, rect(55., 454., 680., 44.), muted);
        } else if value.held && value.done < value.total {
            self.text(t("warmHeld"), &self.body, rect(55., 394., 850., 46.), muted);
        }
        if let Some(label) = view.stage.button() {
            self.block(
                rect(SKIP_RECT[0], SKIP_RECT[1], SKIP_RECT[2], SKIP_RECT[3]),
                24.,
                if hover { accent } else { muted },
                1.,
            );
            self.block(
                rect(SKIP_RECT[0] + 1., SKIP_RECT[1] + 1., SKIP_RECT[2] - 2., SKIP_RECT[3] - 2.),
                23.,
                tone(0xfbf9ff, 0x1a0e26),
                1.,
            );
            self.text(t(label), &self.button, rect(SKIP_RECT[0], SKIP_RECT[1], SKIP_RECT[2], SKIP_RECT[3]), ink);
        }
        unsafe {
            self.target.EndDraw(None, None)?;
        }
        Ok(())
    }
    fn draw(
        &self,
        view: Frame,
        fraction: f32,
        elapsed: Duration,
        hover: bool,
    ) -> Result<()> {
        self.draw_desktop(view, fraction, elapsed, hover)
    }
}

#[allow(dead_code)]
pub(crate) fn demo(fixed: Option<u32>) -> Result<()> {
    let mut window = Window::open()?;
    let start = Instant::now();
    window.run(|skip| {
        let seconds = start.elapsed().as_secs_f64();
        let fraction = fixed.map_or_else(
            || ((seconds - 1.5) / 14.).clamp(0., 1.),
            |p| f64::from(p) / 100.,
        );
        Ok(Frame {
            progress: Progress {
                done: (fraction * 2752.).round() as u32,
                total: 2752,
                failed: 0,
                held: false,
            },
            stage: Stage::Preparing,
            close: skip || (fixed.is_none() && seconds >= 17.),
        })
    })
}

#[allow(dead_code)]
fn headless() -> bool {
    std::env::var_os("COROQ_TEST_HEADLESS").is_some_and(|v| v == "1")
        && std::env::var_os("COROQ_PROFILE_DIR")
            .is_some_and(|v| std::path::Path::new(&v).is_absolute())
}

#[allow(dead_code)]
pub(crate) fn capture_demo(folder: &std::path::Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let window = if headless() { None } else { Some(Window::open()?) };
    let _com = if window.is_none() {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Some(Apartment)
    } else {
        None
    };
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = wic.CreateBitmap(
            960,
            540,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapCacheOnLoad,
        )?;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let scene = Canvas::on(factory.CreateWicBitmapRenderTarget(
            &bitmap,
            &D2D1_RENDER_TARGET_PROPERTIES {
                dpiX: 96.,
                dpiY: 96.,
                ..Default::default()
            },
        )?)?;
        if let Some(window) = &window {
            let _ = ShowWindow(window.form.0, SW_SHOW);
        }
        let mut shots: Vec<(String, u32, u32, Duration)> = [(0, 0, 0), (40, 1101, 32), (100, 2752, 80)]
            .into_iter()
            .map(|(pct, done, seconds)| (format!("preload-{pct:03}.png"), pct, done, Duration::from_secs(seconds)))
            .collect();
        if let Ok(times) = std::env::var("COROQ_CAPTURE_MARK") {
            for at in times.split(',').filter_map(|v| v.trim().parse::<f32>().ok()).filter(|v| (0.0..60.0).contains(v)) {
                shots.push((format!("preload-mark-{:04}.png", (at * 1000.).round() as u32), 40, 1101, Duration::from_secs_f32(32. + at)));
            }
        }
        shots.push(("preload-held.png".to_owned(), 40, 1101, Duration::from_secs(33)));
        for (name, pct, done, elapsed) in shots {
            scene.draw(
                Frame {
                    progress: Progress {
                        done,
                        total: 2752,
                        failed: 0,
                        held: name == "preload-held.png",
                    },
                    stage: Stage::Preparing,
                    close: false,
                },
                pct as f32 / 100.,
                elapsed,
                false,
            )?;
            if let Some(window) = &window {
                let display = &window.canvas.target;
                let frame = display.CreateBitmapFromWicBitmap(&bitmap, None)?;
                display.BeginDraw();
                display.DrawBitmap(
                    &frame,
                    None,
                    1.,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
                display.EndDraw(None, None)?;
            }
            save_png(
                &wic,
                &bitmap,
                &folder.join(name),
                960,
                540,
            )?;
        }
    }
    Ok(())
}

pub(crate) fn save_png(
    wic: &IWICImagingFactory,
    bitmap: &IWICBitmap,
    file: &std::path::Path,
    width: u32,
    height: u32,
) -> Result<()> {
    unsafe {
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(
            &HSTRING::from(file.as_os_str()),
            windows::Win32::Foundation::GENERIC_WRITE.0,
        )?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut encoded = None;
        encoder.CreateNewFrame(&mut encoded, std::ptr::null_mut())?;
        let encoded = encoded.context("Creating the capture")?;
        encoded.Initialize(None)?;
        encoded.SetSize(width, height)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        encoded.SetPixelFormat(&mut format)?;
        encoded.WriteSource(bitmap, std::ptr::null())?;
        encoded.Commit()?;
        encoder.Commit()?;
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn near(a: f32, b: f32) -> bool { (a - b).abs() < 2e-3 }

    fn hex_sha256(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn the_preload_brand_uses_four_fonts_and_keeps_the_progress_layout() {
        assert_eq!(FONTS.len(), 4);
        assert_eq!((WIDTH, HEIGHT), (960, 540));
        assert_eq!(CARD_RECT, [32.0, 294.0, 896.0, 216.0]);
        assert_eq!(SKIP_RECT, [790.0, 448.0, 116.0, 48.0]);
        assert_eq!(HEADING_RECT, [45.0, 132.0, 870.0, 72.0]);
        assert_eq!(HINT_RECT, [60.0, 216.0, 840.0, 58.0]);
        assert_eq!(HEADING_RECT[0], 45.0);
        assert!((HEADING_RECT[0] + HEADING_RECT[2] / 2.0 - WIDTH as f32 / 2.0).abs() < 1e-6);
        assert!((HINT_RECT[0] + HINT_RECT[2] / 2.0 - WIDTH as f32 / 2.0).abs() < 1e-6);
        assert_eq!(Face::Text.wanted(), ("Plex Sans", DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL));
        assert_eq!(Face::Logo.wanted(), ("Archivo", DWRITE_FONT_WEIGHT_EXTRA_BOLD, DWRITE_FONT_STRETCH_EXPANDED));
    }

    #[test]
    fn the_preload_lockup_sits_centred_on_its_aura_with_the_approved_ink_bounds() {
        assert_eq!((LOCKUP_LEFT, LOCKUP_TOP, LOCKUP_SCALE), (368.0, 12.0, 0.35));
        let overall = lockup_art::Affine::mul(
            lockup_art::Affine::translate(LOCKUP_LEFT, LOCKUP_TOP),
            lockup_art::Affine::scale(LOCKUP_SCALE),
        );
        let art = lockup_art::art();
        assert_eq!(art.len(), 21);
        let ink = lockup_art::placed_ink_bounds(&art, overall);
        for (got, want) in ink.iter().zip([391.625, 18.748, 568.375, 121.025]) {
            assert!(near(*got, want), "{got} != {want} in {ink:?}");
        }
        assert!(near((ink[0] + ink[2]) / 2.0, WIDTH as f32 / 2.0));
        assert!(ink[3] < HEADING_RECT[1]);
        assert_eq!(AURA_CENTER, [480.0, 72.0]);
        assert_eq!(AURA_RADII, [220.0, 105.0]);
        assert_eq!(AURA_STOPS, [0.0, 0.45, 1.0]);
        assert_eq!(AURA_DARK, [0.16, 0.05, 0.0]);
        assert_eq!(AURA_LIGHT, [0.08, 0.025, 0.0]);
    }

    #[test]
    fn the_preload_lockup_constants_match_the_approved_lucid_svg() {
        use lockup_art::*;
        assert_eq!(VIEWBOX, [640.0, 340.0]);
        assert_eq!(LEAF_ANGLES, [-64.0, -43.0, -22.0, 0.0, 22.0, 43.0, 64.0]);
        assert_eq!(LEAF_PATHS.len(), 7);
        assert_eq!(VEIN_PATHS.len(), 7);
        assert_eq!(WORD_PATHS.len(), 6);
        assert_eq!(VEIN_WIDTHS, [1.10, 1.10, 1.33, 1.55, 1.33, 1.10, 1.10]);
        assert_eq!(LEAF_SCALE, 1.16);
        assert_eq!(VEIN_OPACITY, 0.92);
        assert_eq!(STEM_WIDTH, 3.2);
        assert_eq!(WORD_WIDTH, 15.0);
        assert_eq!(LEAF_STOPS, [(0.0, 0xe2b8ff), (0.45, 0xb45cff), (1.0, 0x6d28d9)]);
        assert_eq!(VEIN_STOPS, [(0.0, 0xc6ffb0), (1.0, 0x4ade80)]);
        assert_eq!(INK_DARK_STOPS, [(0.0, 0xf5f3ff), (0.4, 0xddd6fe), (0.75, 0xc4b5fd), (1.0, 0xa78bfa)]);
        assert_eq!(INK_LIGHT_STOPS, [(0.0, 0x3b0f7a), (0.45, 0x5b21b6), (0.78, 0x7c3aed), (1.0, 0x9333ea)]);
        let art = art();
        let ink = viewbox_ink_bounds(&art);
        for (got, want) in ink.iter().zip([67.5, 19.28, 572.5, 311.5]) {
            assert!(near(*got, want), "{got} != {want} in {ink:?}");
        }
        assert!(art.iter().filter(|p| p.paint == Paint::Leaf).all(|p| p.width == 0.0 && p.opacity == 1.0));
        assert!(art.iter().filter(|p| p.paint == Paint::Vein).all(|p| near(p.opacity, 0.92) || p.width > 3.0));
        assert!(art.iter().filter(|p| p.paint == Paint::Ink).all(|p| p.width == 15.0 && p.opacity == 1.0));
    }

    #[test]
    fn the_embedded_lockup_svgs_are_the_approved_assets() {
        let dark = include_bytes!("../assets/brand/indica-lockup-dark.svg");
        let light = include_bytes!("../assets/brand/indica-lockup-light.svg");
        assert_eq!(dark.len(), 6647);
        assert_eq!(light.len(), 6649);
        assert_eq!(hex_sha256(dark), "926f5a1bc048e847468a99c8abec1497da86b2a70942191c18ef4fa85dedca07");
        assert_eq!(hex_sha256(light), "95ff9348a431d3c7653b47e5877a6110a7200482344319065faaad51cddcd56d");
    }

    #[test]
    fn the_preload_window_grows_with_the_text_and_stays_on_the_screen() {
        for (dpi, zoom, screen, window) in [
            (96, 1., (1920, 1080), (960, 540)),
            (96, 1.15, (1920, 1080), (1104, 621)),
            (144, 1.3, (3840, 2160), (1872, 1053)),
            (96, 1.3, (1280, 720), (1152, 648)),
            (96, 1.3, (1024, 600), (960, 540)),
            (144, 1.3, (1280, 720), (1280, 720)),
        ] {
            assert_eq!(extent(dpi, zoom, screen), window, "{dpi} {zoom} {screen:?}");
        }
    }
}
