// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
#[path = "launcher/visual.rs"]
pub(crate) mod visual;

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
const INK: u32 = 0xf1e9df;
const BRAND: f32 = 21.;
const BRAND_X: f32 = 52.;
const BRAND_Y: f32 = 64.;
const MARK_EM: f32 = 1.67;
const GAP_EM: f32 = 0.763;
const LOWER_EM: f32 = 0.015;
const REACH: f32 = 45.93;
const TIP: (f32, f32) = (39.93, 12.53);
const TRACKING: f32 = 0.02;

pub(crate) fn needed_only() -> bool {
    std::env::var("COROQ_PRECOMPILE_SCOPE").is_ok_and(|scope| scope.trim() == "needed")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Progress {
    pub done: u32,
    pub total: u32,
    pub failed: u32,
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
        };
        (parts.next().is_none() && value.done <= value.total && value.failed <= value.done)
            .then_some(value)
    }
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
            let class = w!("CoroqShaderPreload");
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
                w!("Coroq"),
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

    pub fn run(&mut self, mut update: impl FnMut(bool) -> Result<(Progress, bool)>) -> Result<()> {
        let start = Instant::now();
        let mut frame = start;
        let mut fraction = 0.;
        let mut skip = false;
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
                    let on_button = (790..=906).contains(&x) && (448..=496).contains(&y);
                    match msg.message {
                        WM_MOUSEMOVE => hover = on_button,
                        WM_KEYDOWN if *visual::RESTYLE && msg.wParam.0 == 9 => focused = true,
                        WM_LBUTTONUP if on_button => skip = true,
                        WM_KEYDOWN if matches!(msg.wParam.0, 13 | 27 | 32) => skip = true,
                        SKIP => skip = true,
                        WM_TIMER => {
                            let (value, close) = update(skip)?;
                            let now = Instant::now();
                            let target = f64::from(value.done) / f64::from(value.total.max(1));
                            fraction += (target - fraction)
                                * (1. - (-14. * (now - frame).as_secs_f64()).exp());
                            if (fraction - target).abs() < 0.001 || value.done == value.total {
                                fraction = target;
                            }
                            frame = now;
                            self.canvas.draw(
                                value,
                                fraction as f32,
                                now - start,
                                hover || focused,
                                skip,
                            )?;
                            if close {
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    sx: f32,
    sy: f32,
    top: f32,
    neck: f32,
    bottom: f32,
    bead: f32,
    opacity: f32,
}

const REST: Pose = Pose { sx: 1., sy: 1., top: 34., neck: 1., bottom: 34.5, bead: 1., opacity: 0. };

struct Drip {
    period: f32,
    fps: f32,
    tables: [Vec<f32>; 7],
}

fn drip() -> Option<&'static Drip> {
    static DRIP: std::sync::OnceLock<Option<Drip>> = std::sync::OnceLock::new();
    DRIP.get_or_init(|| {
        let tokens: serde_json::Value = serde_json::from_str(include_str!("../design/tokens.json")).ok()?;
        let drip = tokens.get("motion")?.get("drip")?;
        let number = |key: &str| drip.get(key)?.as_f64().map(|v| v as f32);
        let table = |key: &str| -> Option<Vec<f32>> {
            let values: Vec<f32> = drip.get(key)?.as_array()?.iter().filter_map(|v| v.as_f64().map(|v| v as f32)).collect();
            (!values.is_empty()).then_some(values)
        };
        Some(Drip {
            period: number("loop")? / 1000.,
            fps: number("fps")?,
            tables: [table("scaleX")?, table("scaleY")?, table("top")?, table("neck")?, table("bottom")?, table("bead")?, table("opacity")?],
        })
    })
    .as_ref()
}

fn sample(table: &[f32], at: f32) -> f32 {
    let last = table.len().saturating_sub(1);
    let i = at.floor();
    let f = at - i;
    let get = |k: f32| table[(k.max(0.) as usize).min(last)];
    let (p0, p1, p2, p3) = (get(i - 1.), get(i), get(i + 1.), get(i + 2.));
    0.5 * (2. * p1 + (p2 - p0) * f + (2. * p0 - 5. * p1 + 4. * p2 - p3) * f * f + (3. * p1 - p0 - 3. * p2 + p3) * f * f * f)
}

fn still() -> bool {
    let mut animate = windows::core::BOOL(1);
    let read = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut animate).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    read.is_ok() && !animate.as_bool()
}

fn pose(seconds: f32) -> Pose {
    let Some(d) = drip() else { return REST };
    let at = seconds.rem_euclid(d.period) * d.fps;
    let [sx, sy, top, neck, bottom, bead, opacity] = &d.tables;
    Pose {
        sx: sample(sx, at),
        sy: sample(sy, at),
        top: sample(top, at),
        neck: sample(neck, at),
        bottom: sample(bottom, at),
        bead: sample(bead, at),
        opacity: sample(opacity, at).clamp(0., 1.),
    }
}

enum Step {
    Line(f32, f32),
    Arc(f32, f32, f32, f32, bool, bool),
}

fn outline(factory: &ID2D1Factory, start: (f32, f32), steps: &[Step]) -> Result<ID2D1PathGeometry> {
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        sink.BeginFigure(windows_numerics::Vector2 { X: start.0, Y: start.1 }, D2D1_FIGURE_BEGIN_FILLED);
        for step in steps {
            match *step {
                Step::Line(x, y) => sink.AddLine(windows_numerics::Vector2 { X: x, Y: y }),
                Step::Arc(x, y, rx, ry, large, clockwise) => sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: windows_numerics::Vector2 { X: x, Y: y },
                    size: D2D_SIZE_F { width: rx, height: ry },
                    rotationAngle: 0.,
                    sweepDirection: if clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                    arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                }),
            }
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(path)
    }
}

fn swollen(factory: &ID2D1Factory, pose: &Pose) -> Result<ID2D1PathGeometry> {
    let swell = |u: f32, v: f32| (TIP.0 + (u - TIP.0) * pose.sx, TIP.1 + (v - TIP.1) * pose.sy);
    let (rx, ry) = swell(45.65, 30.56);
    let (lx, ly) = swell(34.21, 30.56);
    outline(factory, TIP, &[Step::Line(rx, ry), Step::Arc(lx, ly, 6. * pose.sx, 6. * pose.sy, true, true)])
}

fn droplet(factory: &ID2D1Factory, pose: &Pose) -> Result<Option<ID2D1PathGeometry>> {
    if pose.opacity <= 0.002 {
        return Ok(None);
    }
    let x = TIP.0;
    let bead = pose.bead.max(0.05);
    let neck = pose.neck.clamp(0., bead);
    let length = (pose.bottom - pose.top).max(bead - neck + 0.001);
    let top = pose.bottom - length;
    let s = (bead - neck) / length;
    let c = (1. - s * s).max(0.).sqrt();
    let mut steps = vec![
        Step::Line(x + bead * c, pose.bottom - bead * s),
        Step::Arc(x - bead * c, pose.bottom - bead * s, bead, bead, true, true),
        Step::Line(x - neck * c, top - neck * s),
    ];
    if neck > 0.001 {
        steps.push(Step::Arc(x + neck * c, top - neck * s, neck, neck, false, true));
    }
    outline(factory, (x + neck * c, top - neck * s), &steps).map(Some)
}

struct Brand {
    layout: IDWriteTextLayout,
    left: f32,
    top: f32,
    baseline: f32,
}

fn brand(faces: &Faces) -> Result<Brand> {
    let format = faces.format(Face::Logo, BRAND)?;
    let text: Vec<u16> = "COROQ".encode_utf16().collect();
    unsafe {
        let layout = faces.write.CreateTextLayout(&text, &format, 4. * WIDTH as f32, 4. * BRAND)?;
        if let Ok(spaced) = layout.cast::<IDWriteTextLayout1>() {
            let range = DWRITE_TEXT_RANGE { startPosition: 0, length: text.len() as u32 };
            spaced.SetCharacterSpacing(BRAND * TRACKING / 2., BRAND * TRACKING / 2., 0., range)?;
        }
        let mut metrics = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut metrics)?;
        let ink = layout.GetOverhangMetrics()?;
        let mut lines = [DWRITE_LINE_METRICS::default()];
        let mut count = 0u32;
        layout.GetLineMetrics(Some(&mut lines), &mut count)?;
        Ok(Brand { layout, left: -ink.left, top: -ink.top, baseline: metrics.top + lines[0].baseline })
    }
}

struct Canvas {
    target: ID2D1RenderTarget,
    factory: ID2D1Factory,
    brush: ID2D1SolidColorBrush,
    ring: ID2D1PathGeometry,
    still: bool,
    _faces: Faces,
    brand: Brand,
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
            let ring = outline(
                &factory,
                (36.5, 3.51),
                &[Step::Arc(22.4, 47.95, 24., 24., true, false), Step::Line(26.26, 35.78), Step::Arc(32.64, 15.67, 12., 12., true, true)],
            )?;
            let faces = Faces::new()?;
            let right = faces.format(Face::Text, 16.)?;
            right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            let button = faces.format(Face::TextStrong, 15.)?;
            button.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            button.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let brand = brand(&faces)?;
            Ok(Self {
                target,
                factory,
                brush,
                ring,
                still: still(),
                right,
                button,
                brand,
                heading: faces.format(Face::Logo, 40.)?,
                number: faces.format(Face::Mono, 30.)?,
                body: faces.format(Face::Text, 16.)?,
                _faces: faces,
            })
        }
    }

    fn symbol(&self, x: f32, y: f32, size: f32, rgb: u32, pose: &Pose) -> Result<()> {
        let k = size / 48.;
        let drop = swollen(&self.factory, pose)?;
        let bead = droplet(&self.factory, pose)?;
        unsafe {
            let mut before = windows_numerics::Matrix3x2::identity();
            self.target.GetTransform(&mut before);
            let place = windows_numerics::Matrix3x2 { M11: k, M12: 0., M21: 0., M22: k, M31: x, M32: y };
            self.target.SetTransform(&place);
            self.brush.SetColor(&color(rgb, 1.));
            self.target.FillGeometry(&self.ring, &self.brush, None);
            if let Some(bead) = &bead {
                self.brush.SetColor(&color(rgb, pose.opacity));
                self.target.FillGeometry(bead, &self.brush, None);
                self.brush.SetColor(&color(rgb, 1.));
            }
            self.target.FillGeometry(&drop, &self.brush, None);
            self.target.SetTransform(&before);
        }
        Ok(())
    }

    fn lockup(&self, ink: u32, pose: &Pose) -> Result<()> {
        let size = MARK_EM * BRAND;
        let k = size / 48.;
        self.symbol(BRAND_X, BRAND_Y + LOWER_EM * BRAND - size / 2., size, visual::tone(0x9a4f1f, 0xd07a3e), pose)?;
        let x = BRAND_X + REACH * k + GAP_EM * BRAND - self.brand.left;
        let y = BRAND_Y - (self.brand.top + self.brand.baseline) / 2.;
        unsafe {
            self.brush.SetColor(&color(ink, 1.));
            self.target.DrawTextLayout(windows_numerics::Vector2 { X: x, Y: y }, &self.brand.layout, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
        Ok(())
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
        value: Progress,
        fraction: f32,
        elapsed: Duration,
        hover: bool,
        skip: bool,
    ) -> Result<()> {
        use visual::{t, tone};
        let ink = tone(0x1b1511, 0xf1e9df);
        let muted = tone(0x55473b, 0xcdbfb0);
        let accent = tone(0xb0490c, 0xff8a3d);
        unsafe {
            self.target.BeginDraw();
            self.target
                .Clear(Some(&color(tone(0xf3eee6, 0x14100d), 1.)));
        }
        let pose = if self.still { REST } else { pose(elapsed.as_secs_f32()) };
        self.lockup(ink, &pose)?;
        let title = t("warmTitle");
        let title = if title.split_whitespace().count() <= 4 { title.to_uppercase() } else { title.to_owned() };
        self.text(&title, &self.heading, rect(50., 132., 870., 72.), ink);
        let hint = if needed_only() { t("warmHintNeeded") } else { t("warmHint") };
        self.text(hint, &self.body, rect(54., 216., 840., 58.), muted);
        self.block(
            rect(32., 294., 896., 216.),
            28.,
            tone(0xfbf8f3, 0x1f1813),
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
                grouped(n).replace(' ', ",")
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
        let eta = if value.done == 0 {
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
        };
        self.text(&eta, &self.right, rect(580., 329., 324., 32.), muted);
        self.block(rect(55., 378., 850., 5.), 2.5, tone(0xeae3d8, 0x2a211a), 1.);
        if fraction > 0. {
            self.bar(rect(55., 378., 850. * fraction, 5.), tone(0x9a4f1f, 0xd07a3e), accent);
        }
        if skip {
            self.text(t("skipping"), &self.body, rect(55., 454., 680., 44.), muted);
        }
        self.block(
            rect(790., 448., 116., 48.),
            24.,
            if hover { accent } else { muted },
            1.,
        );
        self.block(
            rect(791., 449., 114., 46.),
            23.,
            tone(0xfbf8f3, 0x1f1813),
            1.,
        );
        self.text(t("skip"), &self.button, rect(790., 448., 116., 48.), ink);
        unsafe {
            self.target.EndDraw(None, None)?;
        }
        Ok(())
    }
    fn draw(
        &self,
        value: Progress,
        fraction: f32,
        elapsed: Duration,
        hover: bool,
        skip: bool,
    ) -> Result<()> {
        self.draw_desktop(value, fraction, elapsed, hover, skip)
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
        Ok((
            Progress {
                done: (fraction * 2752.).round() as u32,
                total: 2752,
                failed: 0,
            },
            skip || (fixed.is_none() && seconds >= 17.),
        ))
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
        let mut scene = Canvas::on(factory.CreateWicBitmapRenderTarget(
            &bitmap,
            &D2D1_RENDER_TARGET_PROPERTIES {
                dpiX: 96.,
                dpiY: 96.,
                ..Default::default()
            },
        )?)?;
        scene.still = false;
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
        for (name, pct, done, elapsed) in shots {
            scene.draw(
                Progress {
                    done,
                    total: 2752,
                    failed: 0,
                },
                pct as f32 / 100.,
                elapsed,
                false,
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
    use super::extent;

    #[test]
    fn the_window_grows_with_the_text_and_stays_on_the_screen() {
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
