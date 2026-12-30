// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// Classic branding is intentional: keep the Classic icon lockup (lockup.rs, lockup_art.rs, mask.rs)
// instead of adopting upstream Coroq's splash logotype.rs and mark.rs artwork.

mod gpu;
mod hold;
pub(crate) mod lockup;
pub(crate) mod lockup_art;
pub(crate) mod look;
pub(crate) mod mask;
mod text;

pub use hold::{end_hold, is_holding};
pub(crate) use hold::{adopt, destroyed, is_own_window};
pub(crate) use hold::cloak_for_good as cloak;

use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_TIMING_INFO, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DwmGetCompositionTimingInfo, DwmSetWindowAttribute,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

use std::sync::atomic::AtomicBool;

use crate::pipeline::driver_cache::WarmStep;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage { Starting, Shaders, Loading, DriverCache }

static GUEST_PRESENTED: AtomicBool = AtomicBool::new(false);
static WINDOW_UP: AtomicBool = AtomicBool::new(false);
static RENDER_FAILED: AtomicBool = AtomicBool::new(false);
static GUEST_LOADING: AtomicBool = AtomicBool::new(false);
static MOVIE_WAITS: AtomicBool = AtomicBool::new(false);

pub(crate) fn first_present() {
    if !GUEST_PRESENTED.load(Ordering::Relaxed) { GUEST_PRESENTED.store(true, Ordering::Release); }
}
pub(crate) fn loading() { GUEST_LOADING.store(true, Ordering::Release); }

pub(crate) fn opening_movie_waits() -> bool {
    let covered = showing();
    if covered { MOVIE_WAITS.store(true, Ordering::Release); }
    covered
}

pub(crate) fn tell_launcher(words: &str) {
    launcher_state("startup", words);
}

pub(crate) fn launcher_state(topic: &str, words: &str) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = *ON.get_or_init(|| {
        std::env::var_os("COROQ_LAUNCHER_JOURNAL").is_some_and(|v| v == "1") || std::env::var_os("COROQ_DESKTOP_LOG").is_some()
    });
    if on {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "coroq-state {topic} {words}");
        let _ = out.flush();
    }
}
pub(crate) fn showing() -> bool { WINDOW_UP.load(Ordering::Acquire) }

#[cfg(feature = "overlay-shot")]
static CLOCK: Mutex<Option<f32>> = Mutex::new(None);

#[cfg(feature = "overlay-shot")]
pub(crate) fn set_clock(at: Option<f32>) {
    *CLOCK.lock().unwrap_or_else(|e| e.into_inner()) = at;
}

pub(crate) fn clock() -> f32 {
    #[cfg(feature = "overlay-shot")]
    if let Some(at) = *CLOCK.lock().unwrap_or_else(|e| e.into_inner()) {
        return at;
    }
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    BEGAN.get_or_init(Instant::now).elapsed().as_secs_f32()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stand {
    pub at: [i32; 2],
    pub scale: f32,
}

static STAND: Mutex<Option<Stand>> = Mutex::new(None);

pub(crate) fn stand() -> Option<Stand> {
    *STAND.lock().unwrap_or_else(|e| e.into_inner())
}

const FADE_IN: f32 = 0.25;
const FADE_OUT: f32 = 0.3;
const MENU_GRACE: Duration = Duration::from_secs(3);
const LOADING_GRACE: Duration = Duration::from_secs(25);
const MAX_FREE_WAIT: Duration = Duration::from_secs(90);
const MIN_FRAME: Duration = Duration::from_millis(12);
const SLOW_DRIVER_CACHE: Duration = Duration::from_secs(2);

pub fn is_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_SPLASH").is_none_or(|v| v != "0"))
}

pub fn open() {
    if !crate::presentation::window::has_started() || !is_enabled() || RENDER_FAILED.load(Ordering::Acquire) || WINDOW_UP.swap(true, Ordering::AcqRel) {
        return;
    }
    hold::begin_hold();
    if let Some(game) = crate::presentation::window::game() { adopt(game, false); }
    let spawned = std::thread::Builder::new().name("coroq-splash".into()).spawn(|| {
        let result = std::panic::catch_unwind(run);
        if !matches!(result, Ok(Ok(()))) {
            tracing::warn!(?result, "launch card closed after a rendering error");
            RENDER_FAILED.store(true, Ordering::Release);
        }
        end_hold();
        look::let_go();
        WINDOW_UP.store(false, Ordering::Release);
        if crate::pipeline::holding_input() { open(); }
    });
    if spawned.is_err() {
        RENDER_FAILED.store(true, Ordering::Release);
        WINDOW_UP.store(false, Ordering::Release);
        end_hold();
    }
}

#[cfg(feature = "overlay-shot")]
pub(crate) fn shot(stage: &str, language: &str, scale: f32, at: f32) -> std::result::Result<(String, u32, u32, Vec<u8>), String> {
    let stage = match stage {
        "starting" => Stage::Starting,
        "shaders" => Stage::Shaders,
        "loading" => Stage::Loading,
        "driver-cache" => Stage::DriverCache,
        other => return Err(format!("unknown stage `{other}`; the stages are starting, shaders, loading, driver-cache")),
    };
    let language = text::Language::from_tag(language);
    let chinese = matches!(language, text::Language::ZhCn);
    let [width, height] = lockup::CARD.map(|side| (side * scale).round() as u32);
    let preparing = stage == Stage::Shaders;
    let left = if preparing { language.left(Duration::from_secs(48)) } else { String::new() };
    let what = gpu::What { t: at, still: false, stage, counts: preparing.then_some((58_565, 60_620)), pressure: None, left: &left, language };
    let (adapter, pixels) = gpu::shot(width, height, 96.0 * scale, chinese, &what).map_err(|e| e.to_string())?;
    Ok((adapter, width, height, pixels))
}

thread_local! {
    static RESCALED: Cell<Option<(u32, i32, i32)>> = const { Cell::new(None) };
    static DIP_SCALE: Cell<f32> = const { Cell::new(1.0) };
}

extern "system" fn handle_launch_message(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTCAPTION as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_DPICHANGED => {
            let r = unsafe { *(lparam.0 as *const RECT) };
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            unsafe {
                let _ = SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            let dpi = (wparam.0 & 0xffff) as u32;
            DIP_SCALE.set(dpi as f32 / 96.0);
            RESCALED.set(Some((dpi, w, h)));
            LRESULT(0)
        }
        WM_CLOSE => {
            crate::presentation::window::close();
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

static LAUNCH_HWND: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn window() -> Option<usize> {
    Some(LAUNCH_HWND.load(Ordering::Acquire)).filter(|&w| w != 0)
}

pub(crate) fn is_window(hwnd: HWND) -> bool {
    window() == Some(hwnd.0 as usize)
}

pub(crate) fn hide() {
    hold::engine_ends();
    let w = LAUNCH_HWND.load(Ordering::Acquire);
    if w != 0 {
        unsafe {
            let _ = ShowWindowAsync(HWND(w as *mut _), SW_HIDE);
        }
    }
}

struct Window(HWND);

impl Window {
    fn new(hwnd: HWND) -> Self {
        LAUNCH_HWND.store(hwnd.0 as usize, Ordering::Release);
        Window(hwnd)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
        LAUNCH_HWND.store(0, Ordering::Release);
    }
}

fn create_launch_window(x: i32, y: i32, width: i32, height: i32) -> Result<Window> {
    const CLASS_NAME: PCWSTR = w!("CoroqLaunch");
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let icon = |metric_x, metric_y| {
            LoadImageW(
                Some(instance.into()),
                PCWSTR(1 as _),
                IMAGE_ICON,
                GetSystemMetrics(metric_x),
                GetSystemMetrics(metric_y),
                LR_DEFAULTCOLOR,
            )
            .map(|h| HICON(h.0))
            .unwrap_or_default()
        };
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(handle_launch_message),
            hInstance: instance.into(),
            lpszClassName: CLASS_NAME,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: icon(SM_CXICON, SM_CYICON),
            hIconSm: icon(SM_CXSMICON, SM_CYSMICON),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW,
            CLASS_NAME,
            w!("Indica"),
            WS_POPUP,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let window = Window::new(hwnd);
        let round = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), size_of_val(&round) as u32);
        let none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const none).cast(), size_of_val(&none) as u32);
        Ok(window)
    }
}

fn stands(hwnd: HWND) {
    let mut r = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut r) }.is_ok() {
        *STAND.lock().unwrap_or_else(|e| e.into_inner()) = Some(Stand { at: [r.left, r.top], scale: DIP_SCALE.get() });
    }
}

fn sync_interval() -> u32 {
    let mut info = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let hz = unsafe {
        DwmGetCompositionTimingInfo(HWND::default(), &mut info).ok().and_then(|()| {
            let rate = info.rateRefresh;
            (rate.uiDenominator != 0).then(|| rate.uiNumerator as f64 / rate.uiDenominator as f64)
        })
    };
    hz.map_or(1, |hz| ((hz / 60.0).round() as u32).clamp(1, 4))
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub(crate) fn still() -> bool {
    let mut animate = windows::core::BOOL(1);
    let read = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut animate).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    read.is_ok() && !animate.as_bool()
}

fn stays_for_driver_cache(step: WarmStep, free_for: Duration) -> bool {
    match step {
        WarmStep::Due => free_for < MAX_FREE_WAIT,
        WarmStep::Running => true,
        WarmStep::Over => false,
    }
}

struct Moment {
    free_for: Option<Duration>,
    prepared_for: Option<Duration>,
    menu_was_held: bool,
    picture: look::Picture,
    scene: bool,
    movie: bool,
    cache: WarmStep,
}

impl Moment {
    fn leaves(&self) -> Option<&'static str> {
        let free_for = self.free_for?;
        let menu_may_show = self.menu_was_held && self.picture != look::Picture::Black;
        if self.picture == look::Picture::Lit {
            Some("the title's picture is not black")
        } else if self.scene {
            Some("the title shows a scene")
        } else if self.movie && self.cache != WarmStep::Running {
            Some("the title's opening movies wait for it")
        } else if stays_for_driver_cache(self.cache, free_for) {
            None
        } else if let Some(why) = self.prepared_for.and_then(|since| pipelines_made(menu_may_show, since)) {
            Some(why)
        } else if free_for >= MAX_FREE_WAIT {
            Some("the longest wait")
        } else {
            None
        }
    }
}

fn run() -> Result<()> {
    let opened = Instant::now();
    let (work, dpi) = crate::presentation::window::home().unwrap_or((RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, 96));
    let scale = dpi as f32 / 96.0;
    DIP_SCALE.set(scale);
    let [width, height] = lockup::CARD.map(|side| (side * scale).round() as i32);
    let x = work.left + (work.right - work.left - width) / 2;
    let y = work.top + (work.bottom - work.top - height) / 2;
    let window = create_launch_window(x, y, width, height)?;
    let hwnd = window.0;
    let warp = std::env::var_os("COROQ_SPLASH_WARP").is_some_and(|v| v == "1");
    let language = text::Language::user();
    let chinese = matches!(language, text::Language::ZhCn);
    let mut renderer = gpu::Renderer::new(hwnd, width as u32, height as u32, dpi as f32, warp, chinese)?;
    let interval = sync_interval();
    let still = still();
    tracing::info!(
        drawn_by = %gpu::describe(&renderer),
        width,
        height,
        dpi,
        interval,
        still,
        language = ?language,
        "launch window: open"
    );
    let mut closing: Option<Instant> = None;
    let mut free_since: Option<Instant> = None;
    let mut prepared_since: Option<Instant> = None;
    let mut frames = 0u64;
    let mut told: Option<(u64, u64, Instant)> = None;
    let mut told_loading = false;
    let mut cache_since: Option<Instant> = None;
    let mut told_cache = false;
    let mut began: Option<Instant> = None;
    loop {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    return Ok(());
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let held = crate::pipeline::holding_input();
        let (done, total) = crate::pipeline::splash_counts();
        let cache = crate::pipeline::driver_cache_step();
        let slow_cache = cache == WarmStep::Running
            && cache_since.get_or_insert_with(Instant::now).elapsed() >= SLOW_DRIVER_CACHE;
        if slow_cache && !told_cache {
            told_cache = true;
            tracing::info!(
                "launch window: the driver has been opening its shader cache for {} s, the window says so until it is done",
                SLOW_DRIVER_CACHE.as_secs()
            );
        }
        let stage = if slow_cache {
            Stage::DriverCache
        } else if held || done < total {
            Stage::Shaders
        } else if GUEST_LOADING.load(Ordering::Acquire) {
            Stage::Loading
        } else {
            Stage::Starting
        };
        let free = GUEST_PRESENTED.load(Ordering::Acquire) && !held;
        let prepared = free && crate::pipeline::launch_prepared();
        let moment = Moment {
            free_for: free.then(|| free_since.get_or_insert_with(Instant::now).elapsed()),
            prepared_for: prepared.then(|| prepared_since.get_or_insert_with(Instant::now).elapsed()),
            menu_was_held: crate::pipeline::held_once(),
            picture: look::picture(),
            scene: crate::diag::capture::scene_shown(),
            movie: MOVIE_WAITS.load(Ordering::Acquire),
            cache,
        };
        if closing.is_none() && !hold::is_ending() && let Some(why) = moment.leaves() {
            if hold::is_in_front() {
                unsafe {
                    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
            end_hold();
            tracing::info!(
                seconds = opened.elapsed().as_secs_f32(),
                frames,
                why,
                done,
                total,
                picture = ?moment.picture,
                "launch window: fading out"
            );
            closing = Some(Instant::now());
        }
        if let Some((dpi, w, h)) = RESCALED.take() {
            renderer.resize(w.max(1) as u32, h.max(1) as u32, dpi as f32)?;
        }
        stands(hwnd);
        let now = Instant::now();
        let t = began.get_or_insert(now).elapsed().as_secs_f32();
        let preparing = stage == Stage::Shaders && done < total;
        let left = preparing.then(crate::pipeline::start_time_left).flatten();
        match stage {
            Stage::Shaders if told.is_none_or(|(d, s, at)| (d, s) != (done, total) && at.elapsed() >= Duration::from_secs(1)) => {
                tell_launcher(&format!("shaders {done} {total}"));
                told = Some((done, total, Instant::now()));
            }
            Stage::Loading if !told_loading => {
                tell_launcher("loading");
                told_loading = true;
            }
            _ => {}
        }
        let left = left.map(|left| language.left(left)).unwrap_or_default();
        let counts = (stage == Stage::Shaders && total > 0).then_some((done, total));
        // The 1.5.0 pipeline does not expose a splash pressure reading yet, so the warning line stays empty.
        let pressure: Option<(usize, usize)> = None;
        renderer.draw(&gpu::What { t: clock(), still, stage, counts, pressure, left: &left, language })?;
        renderer.present(interval)?;
        if frames == 0 && !hold::is_ending() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
        }
        frames += 1;
        let opacity = match closing {
            Some(at) => 1.0 - at.elapsed().as_secs_f32() / FADE_OUT,
            None => t / FADE_IN,
        };
        renderer.set_opacity(smooth(opacity))?;
        if closing.is_some_and(|at| at.elapsed().as_secs_f32() >= FADE_OUT) {
            break;
        }
        let spent = now.elapsed();
        if spent < MIN_FRAME {
            std::thread::sleep(MIN_FRAME - spent);
        }
    }
    renderer.set_opacity(0.0)?;
    drop(renderer);
    drop(window);
    tracing::info!(seconds = opened.elapsed().as_secs_f32(), frames, "launch window: closed");
    Ok(())
}

fn pipelines_made(menu_may_show: bool, since: Duration) -> Option<&'static str> {
    if menu_may_show && since >= MENU_GRACE {
        Some("the pipelines are made, the menu shows")
    } else if since >= LOADING_GRACE {
        Some("the pipelines are made, the title loads")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::look::Picture;
    use super::*;

    const START: Moment = Moment {
        free_for: Some(Duration::ZERO),
        prepared_for: None,
        menu_was_held: true,
        picture: Picture::Unknown,
        scene: false,
        movie: false,
        cache: WarmStep::Over,
    };

    const LIT: Option<&str> = Some("the title's picture is not black");
    const MENU: Option<&str> = Some("the pipelines are made, the menu shows");
    const LOADS: Option<&str> = Some("the pipelines are made, the title loads");
    const MOVIES: Option<&str> = Some("the title's opening movies wait for it");

    #[test]
    fn the_window_stays_while_the_title_s_picture_is_black() {
        let made_for = |seconds| Some(Duration::from_secs(seconds));
        for (picture, prepared_for, why) in [
            (Picture::Black, None, None),
            (Picture::Black, made_for(3), None),
            (Picture::Black, made_for(24), None),
            (Picture::Black, Some(LOADING_GRACE), LOADS),
            (Picture::Unknown, made_for(2), None),
            (Picture::Unknown, Some(MENU_GRACE), MENU),
            (Picture::Shows, None, None),
            (Picture::Shows, made_for(2), None),
            (Picture::Shows, Some(MENU_GRACE), MENU),
            (Picture::Lit, None, LIT),
            (Picture::Lit, made_for(0), LIT),
        ] {
            let moment = Moment { picture, prepared_for, ..START };
            assert_eq!(moment.leaves(), why, "{picture:?} {prepared_for:?}");
        }
    }

    #[test]
    fn the_window_waits_for_the_title_and_never_past_its_limits() {
        let nothing_presented = Moment { free_for: None, picture: Picture::Lit, scene: true, ..START };
        assert_eq!(nothing_presented.leaves(), None);
        let world = Moment { picture: Picture::Black, scene: true, ..START };
        assert_eq!(world.leaves(), Some("the title shows a scene"));
        let driver = Moment { cache: WarmStep::Running, prepared_for: Some(LOADING_GRACE), free_for: Some(MAX_FREE_WAIT), ..START };
        assert_eq!(driver.leaves(), None);
        assert_eq!(Moment { picture: Picture::Lit, ..driver }.leaves(), LIT);
        for menu_was_held in [false, true] {
            let loads = |seconds| Moment { menu_was_held, picture: Picture::Black, prepared_for: Some(Duration::from_secs(seconds)), ..START };
            assert_eq!(loads(24).leaves(), None, "{menu_was_held}");
            assert_eq!(loads(25).leaves(), LOADS, "{menu_was_held}");
        }
        let never_made = Moment { picture: Picture::Black, free_for: Some(MAX_FREE_WAIT), ..START };
        assert_eq!(never_made.leaves(), Some("the longest wait"));
    }

    #[test]
    fn the_window_leaves_at_once_for_an_opening_movie() {
        let waits = Moment { movie: true, picture: Picture::Black, ..START };
        for (cache, why) in [(WarmStep::Over, MOVIES), (WarmStep::Due, MOVIES), (WarmStep::Running, None)] {
            assert_eq!(Moment { cache, ..waits }.leaves(), why, "{cache:?}");
        }
        assert_eq!(Moment { free_for: None, ..waits }.leaves(), None, "not while the title is held");
    }

    #[test]
    fn the_window_stays_until_the_driver_has_opened_its_cache() {
        let after = Duration::from_secs;
        for (step, free_for, stays) in [
            (WarmStep::Over, after(0), false),
            (WarmStep::Due, after(0), true),
            (WarmStep::Due, after(40), true),
            (WarmStep::Due, MAX_FREE_WAIT, false),
            (WarmStep::Running, after(1), true),
            (WarmStep::Running, after(200), true),
        ] {
            assert_eq!(stays_for_driver_cache(step, free_for), stays, "{step:?} {free_for:?}");
        }
    }
}
