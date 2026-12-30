// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(feature = "overlay-shot")]
pub(super) mod capture;
pub(super) mod motion;
pub(super) mod places;
mod shape;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use super::kit;
use super::menu::font::Font;
use super::panel::draw::{DrawList, Rect};
use super::panel::gpu::Buffer;
use super::panel::{Fonts, Glyphs, PAINTER, painter, scale};
use super::{Place, advisor, badge, curtain, gauge, notice};
use motion::Fade;
use places::Spot;
use shape::{After, Body, Mood};

const OPACITY: f32 = 0.88;
const STALL_AFTER: Duration = Duration::from_secs(1);
const STALL_STAYS: Duration = Duration::from_millis(1500);
const TALL: f32 = 1080.0;
const LEAST_OF_HEIGHT: f32 = 0.75;

#[derive(Clone, Debug, PartialEq)]
enum Sign {
    Gauge(f32),
    Notice { id: String, text: String },
    World(u8),
    Shaders(u64),
    Stall,
    Limit(String),
}

impl Sign {
    fn same(&self, other: &Sign) -> bool {
        match (self, other) {
            (Sign::Notice { id, .. }, Sign::Notice { id: other, .. }) => id == other,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }

    fn body(&self, digits: usize) -> Body {
        let state = |mood, key, after| Body::State { mood, text: super::perf::translated(key), after };
        match self {
            Sign::Gauge(level) => Body::Gauge { level: *level, unit: percent_unit() },
            Sign::Notice { id, text } => {
                let mood = if advisor::warns(id) { Mood::Care } else { Mood::Work };
                Body::Notice { mood, text: text.clone() }
            }
            Sign::World(percent) => state(Mood::Work, "sign.world", After::Percent { number: *percent, unit: percent_unit() }),
            Sign::Shaders(0) => state(Mood::Done, "sign.shaders_ready", After::Nothing),
            Sign::Shaders(number) => state(Mood::Work, "sign.shaders", After::Count { number: *number, digits }),
            Sign::Stall => state(Mood::Work, "sign.loading", After::Glide(crate::presentation::splash::clock())),
            Sign::Limit(text) => Body::State { mood: Mood::Work, text: text.clone(), after: After::Nothing },
        }
    }
}

fn percent_unit() -> String {
    super::perf::translated("panel.percent").replace("{0}", "")
}

#[derive(Clone, Debug, Default)]
struct Asked {
    gauge: Option<f32>,
    notice: Option<(String, String)>,
    world: Option<u8>,
    shaders: Option<u64>,
    stall: bool,
    limit: Option<String>,
}

impl Asked {
    fn now() -> Asked {
        #[cfg(feature = "overlay-shot")]
        if let Some(given) = capture::given() {
            return given;
        }
        Asked {
            gauge: gauge::level(),
            notice: notice::current(),
            world: curtain::percent(),
            shaders: badge::count(),
            stall: stalled(Instant::now()),
            limit: limit_line(),
        }
    }

    fn first(self, panel: bool) -> Option<Sign> {
        let beside_panel = !panel;
        self.gauge
            .map(Sign::Gauge)
            .or_else(|| self.notice.map(|(id, text)| Sign::Notice { id, text }))
            .or_else(|| self.world.map(Sign::World))
            .or_else(|| self.shaders.filter(|_| beside_panel).map(Sign::Shaders))
            .or_else(|| self.stall.then_some(Sign::Stall))
            .or_else(|| self.limit.filter(|_| beside_panel).map(Sign::Limit))
    }
}

pub(super) fn in_benchmark() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| super::bench::run_dir().is_some())
}

fn covered() -> bool {
    super::screen_up() || in_benchmark()
}

fn wanted() -> Option<Sign> {
    if covered() { None } else { Asked::now().first(super::panel_tells()) }
}

static LIMIT_ON: AtomicBool = AtomicBool::new(false);
static LIMIT: Mutex<String> = Mutex::new(String::new());

pub(super) fn limit(text: Option<&str>) {
    let on = text.is_some_and(|text| !text.is_empty());
    if let Some(text) = text {
        let mut line = LIMIT.lock().unwrap_or_else(|e| e.into_inner());
        if *line != text {
            text.clone_into(&mut line);
        }
    }
    LIMIT_ON.store(on, Ordering::Release);
}

fn limit_line() -> Option<String> {
    (LIMIT_ON.load(Ordering::Acquire) && notice::in_world()).then(|| LIMIT.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

pub(super) fn ms(at: Instant) -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    at.saturating_duration_since(*EPOCH.get_or_init(Instant::now)).as_millis() as u64 + 1
}

static SILENT_AT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn silent(silence: Duration) {
    if silence >= STALL_AFTER {
        SILENT_AT.store(ms(Instant::now()), Ordering::Release);
        show();
    }
}

fn stalled(now: Instant) -> bool {
    let at = SILENT_AT.load(Ordering::Acquire);
    at != 0 && ms(now).saturating_sub(at) < STALL_STAYS.as_millis() as u64 && crate::presentation::keep_alive::light()
}

static STANDS: AtomicBool = AtomicBool::new(false);

fn show() {
    let on = STANDS.load(Ordering::Acquire) || wanted().is_some();
    if super::SHOWN[Place::Sign as usize].load(Ordering::Acquire) != on {
        super::set_shown(Place::Sign, on);
    }
}

pub(crate) fn frame() {
    badge::frame();
    show();
}

static FONTS: Mutex<Option<Fonts>> = Mutex::new(None);

fn glyphs(scale: f32) -> Option<Glyphs> {
    FONTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Fonts::default).at(scale)
}

fn scale_of(height: u32, dpi: Option<(u32, u32)>) -> f32 {
    let (dpi, client) = dpi.unwrap_or((96, height));
    let stretch = if client > 0 { height as f32 / client as f32 } else { 1.0 };
    dpi as f32 / 96.0 * stretch
}

pub(super) fn system_scale(height: u32) -> f32 {
    scale_of(height, scale::shown())
}

fn scale_for(height: u32, dpi: Option<(u32, u32)>) -> f32 {
    let wanted = scale_of(height, dpi).max(LEAST_OF_HEIGHT * height as f32 / TALL);
    ((wanted * 4.0).round() / 4.0).clamp(0.5, 4.0)
}

#[derive(Default)]
struct Stage {
    shown: Option<Sign>,
    fade: Fade,
    still: bool,
    digits: usize,
    moved: Option<bool>,
}

impl Stage {
    fn step(&mut self, now: Instant, wanted: Option<Sign>, still: impl FnOnce() -> bool) -> f32 {
        let stays = match (&self.shown, &wanted) {
            (Some(shown), Some(next)) => shown.same(next),
            (Some(_), None) => false,
            (None, next) => {
                if next.is_some() {
                    self.still = still();
                }
                next.is_some()
            }
        };
        if stays {
            if let Some(Sign::Shaders(number)) = &wanted {
                self.digits = self.digits.max(number.to_string().len());
            }
            self.shown = wanted;
        }
        let there = self.fade.step(now, stays, self.still);
        if there <= 0.0 && !stays {
            self.clear();
        }
        there
    }

    fn clear(&mut self) {
        *self = Stage::default();
    }
}

#[derive(Clone, PartialEq)]
struct Key {
    size: [u32; 2],
    body: Body,
    there: u8,
    theme: u8,
    panel: Option<Rect>,
}

struct Laid {
    key: Key,
    font: Arc<Font>,
    buffer: Arc<Buffer>,
    quads: usize,
    panes: Vec<super::glass::Pane>,
    moved: bool,
}

#[derive(Default)]
struct State {
    stage: Stage,
    laid: Option<Laid>,
    out: DrawList,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn lay_out(out: &mut DrawList, font: &Font, key: &Key) -> Option<bool> {
    let (s, there) = (font.scale, f32::from(key.there) / 255.0);
    out.clear();
    out.fade = there;
    let size = key.body.draw(out, font);
    let spot = key.body.spot();
    let berth = places::find(spot, key.size, size, s, key.panel)?;
    let slide = ((1.0 - there) * motion::TRAVEL * s).round() * if spot == Spot::TopCentre { -1.0 } else { 1.0 };
    let rect = Rect::new(berth.rect.x, berth.rect.y + slide, berth.rect.w, berth.rect.h);
    out.shift(0, rect.x, rect.y);
    kit::pane(out, 0, rect, key.body.radius(), s, OPACITY);
    out.fade = 1.0;
    Some(berth.moved)
}

pub(super) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
) -> Option<Vec<Arc<Buffer>>> {
    let mut held = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let State { stage, laid, out } = held.get_or_insert_with(State::default);
    if size[0] == 0 || size[1] == 0 || covered() {
        stage.clear();
        STANDS.store(false, Ordering::Release);
        return None;
    }
    let mut making = PAINTER.lock().unwrap_or_else(|e| e.into_inner());
    let painter = painter(&mut making, format)?;
    let pipeline = painter.pipeline(host, format)?;
    let (font, atlas) = glyphs(scale_for(size[1], scale::shown()))?;
    let there = stage.step(Instant::now(), wanted(), crate::presentation::splash::still);
    STANDS.store(stage.shown.is_some(), Ordering::Release);
    let key = Key {
        size,
        body: stage.shown.as_ref()?.body(stage.digits),
        there: (there * 255.0).round() as u8,
        theme: super::design::theme_key(),
        panel: places::panel(),
    };
    if key.there == 0 {
        return None;
    }
    if !laid.as_ref().is_some_and(|l| l.key == key && Arc::ptr_eq(&l.font, &font)) {
        *laid = None;
        let Some(moved) = lay_out(out, &font, &key) else {
            stage.clear();
            return None;
        };
        let quads = out.quads();
        *laid = painter
            .upload(host, &out.verts)
            .map(|buffer| Laid { key, font: font.clone(), buffer, quads, panes: out.panes.clone(), moved });
    }
    let laid = laid.as_ref()?;
    if stage.moved.is_some_and(|moved| moved != laid.moved) {
        stage.clear();
        return None;
    }
    stage.moved = Some(laid.moved);
    if let Some(Sign::Notice { .. }) = &stage.shown {
        notice::drawn();
    }
    let behind = super::glass::prepare(host, list, back, format, size, &laid.panes);
    painter.draw(host, list, back, format, size, &pipeline, &atlas, &font, &[(&*laid.buffer, laid.quads)], behind.as_ref());
    let mut kept = vec![atlas, laid.buffer.clone()];
    kept.extend(behind.iter().flat_map(super::glass::Backdrop::kept));
    Some(kept)
}

#[cfg(feature = "overlay-shot")]
pub(super) fn settled() -> bool {
    if wanted().is_none() {
        return true;
    }
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let fonts = FONTS.lock().unwrap_or_else(|e| e.into_inner());
    state.as_ref().is_some_and(|st| st.laid.as_ref().is_some_and(|l| l.key.there == 255)) && fonts.as_ref().is_some_and(Fonts::idle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Asked {
        Asked {
            gauge: Some(0.4),
            notice: Some(("advisor.vram.1".to_owned(), "a\nb".to_owned())),
            world: Some(12),
            shaders: Some(128),
            stall: true,
            limit: Some("Limited by the graphics card".to_owned()),
        }
    }

    #[test]
    fn the_most_useful_sign_comes_first_and_alone() {
        let mut asked = all();
        let mut next = |panel, drop: fn(&mut Asked)| {
            let first = asked.clone().first(panel);
            drop(&mut asked);
            first
        };
        assert_eq!(next(false, |a| a.gauge = None), Some(Sign::Gauge(0.4)));
        assert!(matches!(next(false, |a| a.notice = None), Some(Sign::Notice { .. })));
        assert_eq!(next(false, |a| a.world = None), Some(Sign::World(12)));
        assert_eq!(next(false, |a| a.shaders = None), Some(Sign::Shaders(128)));
        assert_eq!(next(false, |a| a.stall = false), Some(Sign::Stall));
        assert!(matches!(next(false, |a| a.limit = None), Some(Sign::Limit(_))));
        assert_eq!(next(false, |_| {}), None);
    }

    #[test]
    fn what_the_open_panel_says_is_not_said_again() {
        let shaders = Asked { shaders: Some(128), ..Asked::default() };
        assert_eq!(shaders.clone().first(true), None);
        assert_eq!(shaders.first(false), Some(Sign::Shaders(128)));
        let limit = Asked { limit: Some("Limited by the processor".to_owned()), ..Asked::default() };
        assert_eq!(limit.first(true), None);
        assert_eq!(Asked { world: Some(3), ..Asked::default() }.first(true), Some(Sign::World(3)));
    }

    #[test]
    fn what_the_rate_alone_leaves_out_is_said_beside_it() {
        let shaders = || Asked { shaders: Some(128), ..Asked::default() };
        let limit = || Asked { limit: Some("Limited by the processor".to_owned()), ..Asked::default() };
        for (advanced, rate_alone, said) in [(false, true, true), (true, true, false), (false, false, false), (true, false, false)] {
            let tells = super::super::tells_more_than_the_rate(advanced, rate_alone);
            assert_eq!([shaders(), limit()].map(|asked| asked.first(tells).is_some()), [said; 2], "{advanced} {rate_alone}");
        }
    }

    fn play(stage: &mut Stage, from: Instant, steps: std::ops::Range<u64>, wanted: Option<Sign>) -> Vec<(Option<Sign>, f32)> {
        steps
            .map(|n| {
                let there = stage.step(from + Duration::from_millis(16 * n), wanted.clone(), || false);
                (stage.shown.clone(), there)
            })
            .collect()
    }

    #[test]
    fn a_sign_leaves_before_the_next_one_comes() {
        let start = Instant::now();
        let mut stage = Stage::default();
        let shaders = || Some(Sign::Shaders(12));
        let notice = || Some(Sign::Notice { id: "a".to_owned(), text: "b".to_owned() });
        let came = play(&mut stage, start, 0..20, shaders());
        assert_eq!(came.last(), Some(&(shaders(), 1.0)));
        let turn = play(&mut stage, start, 20..60, notice());
        let gone = turn.iter().position(|(shown, _)| *shown != shaders()).unwrap();
        assert!((13..=15).contains(&gone), "{gone}");
        assert_eq!(turn[gone], (None, 0.0));
        assert_eq!(turn[gone + 1].0, notice());
        assert_eq!(turn.last(), Some(&(notice(), 1.0)));
        let end = play(&mut stage, start, 60..80, None);
        assert_eq!(end.last(), Some(&(None, 0.0)));
    }

    #[test]
    fn a_figure_changes_in_place_and_keeps_its_room() {
        let start = Instant::now();
        let mut stage = Stage::default();
        play(&mut stage, start, 0..20, Some(Sign::Shaders(1873)));
        let fewer = play(&mut stage, start, 20..25, Some(Sign::Shaders(9)));
        assert!(fewer.iter().all(|(shown, there)| *shown == Some(Sign::Shaders(9)) && *there == 1.0));
        assert_eq!(stage.digits, 4);
    }

    #[test]
    fn the_size_follows_the_screen_and_the_system() {
        assert_eq!(scale_for(1080, Some((96, 1080))), 1.0);
        assert_eq!(scale_for(1440, Some((96, 1440))), 1.0);
        assert_eq!(scale_for(2160, Some((96, 2160))), 1.5);
        assert_eq!(scale_for(2160, Some((144, 2160))), 1.5);
        assert_eq!(scale_for(2160, Some((192, 2160))), 2.0);
        assert_eq!(scale_for(1080, Some((192, 2160))), 1.0);
        assert_eq!(scale_for(720, None), 1.0);
        assert_eq!(scale_for(2160, Some((288, 2160))), 3.0);
    }
}
