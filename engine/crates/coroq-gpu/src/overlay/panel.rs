// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod beside;
pub(super) mod draw;
pub(crate) mod extra;
pub(crate) mod facts;
#[cfg(any(test, feature = "menu-captures", feature = "overlay-shot"))]
pub(super) mod given;
pub(crate) mod gpu;
pub(crate) mod pacing;
pub(super) mod rates;
pub(super) mod scale;
pub(crate) mod system;
pub(super) mod ui;
pub(super) mod warning;
pub(super) mod words;

use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use super::menu::Stand;
use super::menu::font::{self, Font};
use super::{figures, perf};
use crate::presentation::window::Script;
use beside::Standing;
use draw::DrawList;
use gpu::{Buffer, Painter};
use system::Sample;
use ui::{Place, View};

const FADE: Duration = Duration::from_millis(160);
const KEY_FOR: Duration = Duration::from_secs(6);
const FAST_FROM: f32 = 90.0;
const FAST_UNTIL: f32 = 80.0;
const FADE_FROM_HIDDEN: f32 = 0.0;
const FADE_FROM_OTHER_VIEW: f32 = 0.55;
const KEPT: usize = 3;

pub(super) enum Making {
    Not,
    Under(Receiver<Option<Painter>>),
    Made(Painter),
    Failed,
}

pub(super) static PAINTER: Mutex<Making> = Mutex::new(Making::Not);

pub(super) fn painter(making: &mut Making, format: DXGI_FORMAT) -> Option<&mut Painter> {
    if let Making::Under(receive) = making {
        match receive.try_recv() {
            Ok(Some(p)) => *making = Making::Made(p),
            Ok(None) | Err(TryRecvError::Disconnected) => *making = Making::Failed,
            Err(TryRecvError::Empty) => {}
        }
    }
    if let Making::Not = making {
        let (send, receive) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new().name("coroq-painter".into()).spawn(move || {
            let made = crate::host::host().and_then(|host| {
                let mut p = Painter::new(host)
                    .map_err(|e| tracing::warn!(error = %e, "overlay: no shaders, neither the panel nor the menu is drawn"))
                    .ok()?;
                p.pipeline(host, format);
                super::glass::warm(host);
                Some(p)
            });
            let _ = send.send(made);
        });
        *making = if started.is_ok() { Making::Under(receive) } else { Making::Failed };
    }
    match making {
        Making::Made(p) => Some(p),
        _ => None,
    }
}

pub(super) type Glyphs = (Arc<Font>, Arc<Buffer>);

#[derive(Default)]
pub(super) struct Fonts {
    set: font::Set,
    have: Vec<Glyphs>,
    building: Option<(Wanted, Receiver<Result<Glyphs, String>>)>,
    refused: Option<Wanted>,
}

type Wanted = (f32, Script, usize);

fn glyphs(scale: f32, script: Script, set: font::Set) -> Result<Glyphs, String> {
    let font = font::build(scale, script, set).map_err(|e| e.to_string())?;
    tracing::info!(
        scale,
        ?script,
        height = font.pixels.len() / font.width.max(1) as usize,
        "overlay: the glyphs drawn"
    );
    let host = crate::host::host().ok_or("no host device")?;
    let atlas = gpu::atlas(host, &font).ok_or("no upload buffer for the atlas")?;
    Ok((Arc::new(font), Arc::new(atlas)))
}

impl Fonts {
    pub(super) fn of(set: font::Set) -> Fonts {
        Fonts { set, ..Fonts::default() }
    }

    #[cfg(feature = "overlay-shot")]
    pub(super) fn idle(&self) -> bool {
        self.building.is_none() && self.have.last().is_some_and(|(f, _)| f.asked == font::asked())
    }

    pub(super) fn at(&mut self, scale: f32) -> Option<Glyphs> {
        let _step = super::step("its glyphs");
        let script = crate::presentation::window::script();
        let want = (scale, script, font::asked());
        if let Some((at, receive)) = &self.building {
            match receive.try_recv() {
                Ok(Ok(glyphs)) => {
                    self.have.push(glyphs);
                    if self.have.len() > KEPT {
                        self.have.remove(0);
                    }
                    self.building = None;
                }
                Ok(Err(e)) => {
                    tracing::warn!(error = %e, scale = at.0, script = ?at.1, "overlay: the glyphs could not be drawn");
                    self.refused = Some(*at);
                    self.building = None;
                }
                Err(TryRecvError::Disconnected) => self.building = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(found) = self
            .have
            .iter()
            .rev()
            .find(|(f, _)| (f.scale, f.script, f.asked) == want)
        {
            return Some(found.clone());
        }
        if self.building.is_none() && self.refused != Some(want) {
            let (send, receive) = std::sync::mpsc::channel();
            let set = self.set;
            let started = std::thread::Builder::new()
                .name("coroq-glyphs".into())
                .spawn(move || {
                    let _ = send.send(glyphs(scale, script, set));
                });
            if started.is_ok() {
                self.building = Some((want, receive));
            }
        }
        self.have
            .iter()
            .rev()
            .find(|(f, _)| f.script == script)
            .cloned()
    }
}

#[derive(Clone, PartialEq)]
struct Key {
    size: [u32; 2],
    view: View,
    hidden: u8,
    large_rendered: bool,
    flow_shown: bool,
    fast: bool,
    key: bool,
    opacity: u8,
    place: Place,
    bench: Option<u64>,
    fading: bool,
    theme: u8,
}

struct Laid {
    key: Key,
    font: Arc<Font>,
    sample: Arc<Sample>,
    buffer: Arc<Buffer>,
    quads: usize,
    graph: Option<ui::GraphAt>,
    panes: Vec<super::glass::Pane>,
    #[cfg(feature = "overlay-shot")]
    rect: draw::Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    Away,
    Place,
    Small,
    Sample,
}

impl Stands {
    fn said(self) -> &'static str {
        match self {
            Stands::Away => "gives way to the settings menu",
            Stands::Place => "at its place",
            Stands::Small => "in its simple view beside the settings menu",
            Stands::Sample => "in small on the page that sets it",
        }
    }
}

struct State {
    fonts: Fonts,
    view: Option<View>,
    chosen: Option<View>,
    stands: Stands,
    changed: Option<Instant>,
    moved: Option<Instant>,
    waits: bool,
    fade_from: f32,
    graph_top: f32,
    fast: bool,
    units: [[f32; 2]; 4],
    sampled: [f32; 4],
    widest: ui::band::Widest,
    laid: Option<Laid>,
    layout: DrawList,
    graph: DrawList,
}

fn risen(since: Duration) -> [f32; 2] {
    let t = (since.as_secs_f32() / FADE.as_secs_f32()).min(1.0);
    [t, 1.0 - (1.0 - t).powi(3)]
}

fn view_of(advanced: bool, rate_alone: bool, band: impl FnOnce() -> bool) -> View {
    match (advanced, rate_alone) {
        (true, _) => View::Advanced,
        (false, true) => View::Rate,
        _ if band() => View::Band,
        _ => View::Simple,
    }
}

fn turns_fast(fast: bool, rate: f32) -> bool {
    rate > if fast { FAST_UNTIL } else { FAST_FROM }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(super) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
    menu: Option<&Stand>,
) -> Option<Vec<Arc<Buffer>>> {
    let bench = super::bench_runs();
    if bench && super::bench::apart() {
        return None;
    }
    let waited = super::step("the wait for its state");
    let mut held = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = held.get_or_insert_with(|| State {
        fonts: Fonts::default(),
        view: None,
        chosen: None,
        stands: Stands::Away,
        changed: None,
        moved: None,
        waits: false,
        fade_from: FADE_FROM_HIDDEN,
        graph_top: 0.0,
        fast: false,
        units: ui::FIRST_UNITS,
        sampled: ui::FIRST_UNITS.map(|[_, height]| height),
        widest: ui::band::Widest::default(),
        laid: None,
        layout: DrawList::new(),
        graph: DrawList::new(),
    });
    let now = super::now();
    let mut making = PAINTER.lock().unwrap_or_else(|e| e.into_inner());
    drop(waited);
    let Some(painter) = painter(&mut making, format) else {
        super::BLENDING.store(!matches!(*making, Making::Failed), Relaxed);
        return None;
    };
    super::BLENDING.store(true, Relaxed);
    let Some(sample) = system::latest().filter(|s| s.timing.fps > 0.0) else {
        (st.view, st.chosen, st.units) = (None, None, ui::FIRST_UNITS);
        return None;
    };
    let corner = Place::of(super::CORNER.load(Relaxed));
    let asked = match (bench, super::SIMPLE_TOP_CENTER.load(Relaxed)) {
        (true, _) => Place::of(super::BENCH_PLACE.load(Relaxed)),
        (false, true) => Place::TopCentre,
        (false, false) => corner,
    };
    let factor = super::panel_scale();
    let wanted = scale::requested(size, sample.dpi, factor).clamp(0.5, 4.0);
    let unit = |view: View| st.units[view as usize];
    let rate_alone = super::rate_alone();
    let mut view = view_of(perf::advanced(), rate_alone, || {
        asked.centred() && scale::holds(size, wanted, unit(View::Band)[0])
    });
    let chosen = view;
    let mut place = if bench || matches!(view, View::Band | View::Rate) { asked } else { corner };
    let mut scale = if view == View::Band { wanted } else { scale::scale_for(size, sample.dpi, factor, unit(view)) };
    let (mut stands, mut area, mut room, mut share) = (Stands::Place, None, None, 1.0);
    if let Some(menu) = menu {
        let whole = place.rect(unit(view).map(|side| side * scale), size, scale, 0.0);
        match beside::standing(&whole, size, scale, menu) {
            Standing::Place(free) => area = Some(free),
            Standing::Sample(within) => {
                view = if view == View::Band { View::Simple } else { view };
                let [width, _] = ui::FIRST_UNITS[view as usize];
                match beside::sample_scale(&within, width, st.sampled[view as usize], scale) {
                    Some(small) => {
                        place = Place::Foot([within.x, within.bottom()].map(|side| side as i32));
                        (stands, scale, room, share) = (Stands::Sample, small, Some(within), menu.share);
                    }
                    None => stands = Stands::Away,
                }
            }
            Standing::Away => {
                let least = view_of(false, rate_alone, || false);
                let (sides, own) = (unit(least), scale::scale_for(size, sample.dpi, factor, unit(least)));
                let at = |scale: f32| corner.rect(sides.map(|side| side * scale), size, scale, 0.0);
                match beside::smaller(at, size, own, menu).filter(|_| !bench && super::panel_small_beside_menu()) {
                    Some((small, free)) => {
                        (view, place, scale) = (least, corner, small);
                        (stands, area) = (Stands::Small, Some(free));
                    }
                    None => stands = Stands::Away,
                }
            }
        }
    }
    if stands != st.stands {
        tracing::info!("performance panel: {}", stands.said());
        (st.stands, st.moved, st.waits) = (stands, Some(now), true);
    }
    if stands == Stands::Away {
        return None;
    }
    let (font, atlas) = st.fonts.at(scale)?;
    if font.scale != scale && (st.waits || stands == Stands::Sample) {
        st.moved = Some(now);
        return None;
    }
    st.waits = false;
    let pipeline = painter.pipeline(host, format)?;
    if st.view != Some(view) {
        st.fade_from = if st.view.is_none() { FADE_FROM_HIDDEN } else { FADE_FROM_OTHER_VIEW };
        st.view = Some(view);
        st.widest = ui::band::Widest::default();
    }
    if st.chosen != Some(chosen) {
        (st.chosen, st.changed) = (Some(chosen), Some(now));
    }
    let since = st.changed.map_or(KEY_FOR, |at| now.duration_since(at));
    let [t, ease] = risen(since);
    let [came, there] = risen(st.moved.map_or(FADE, |at| now.duration_since(at)));
    let fade = (st.fade_from + (1.0 - st.fade_from) * ease).min(there) * share;
    let ease = ease.min(there);
    st.fast = turns_fast(st.fast, sample.timing.fps);
    let background = if view == View::Advanced || bench { &super::OPACITY } else { &super::SIMPLE_OPACITY };
    let percent = background.load(Relaxed);
    let opacity = f32::from(percent) / 100.0;
    let key = Key {
        size,
        view,
        hidden: perf::hidden(),
        large_rendered: super::LARGE_RENDERED.load(Relaxed),
        flow_shown: super::FLOW_SHOWN.load(Relaxed),
        fast: st.fast,
        key: since < KEY_FOR,
        opacity: percent,
        place,
        bench: bench.then(super::bench::revision),
        fading: t.min(came) < 1.0 || share < 1.0,
        theme: super::design::theme_key(),
    };
    let stale = st
        .laid
        .as_ref()
        .is_none_or(|l| l.key != key || !Arc::ptr_eq(&l.font, &font) || !Arc::ptr_eq(&l.sample, &sample));
    let night = opacity < ui::BARE_UNDER;
    if st.laid.as_ref().is_some_and(|l| l.key.flow_shown != key.flow_shown) {
        st.widest = ui::band::Widest::default();
    }
    if key.fading || stale {
        let out = &mut st.layout;
        out.clear();
        let look = bench.then(super::bench::look).flatten();
        let said = bench.then(|| look.as_ref().map_or_else(super::bench::said, |l| l.said.clone()));
        let without_flow = (!key.flow_shown).then(|| sample.without_flow());
        let (rect, graph) = super::design::night(night, || {
            let _step = super::step("its layout");
            ui::corner(
                out,
                &ui::Inputs {
                    font: &font,
                    sample: without_flow.as_ref().unwrap_or(&sample),
                    info: system::info(),
                    size,
                    view,
                    hidden: key.hidden,
                    large_rendered: key.large_rendered,
                    fast: key.fast,
                    key: key.key,
                    opacity,
                    place,
                    run: said.as_ref().map(|said| ui::benchmark::Run { look: look.as_deref(), said }),
                    widest: &st.widest,
                    ease,
                    fade,
                },
            )
        });
        if stands == Stands::Sample {
            st.sampled[view as usize] = rect.h / font.scale;
        } else {
            super::signs::places::panel_stands(rect);
            st.units[view as usize] = [rect.w / font.scale, rect.h / font.scale];
        }
        let quads = out.quads();
        st.laid = painter.upload(host, &out.verts).map(|buffer| Laid {
            key,
            font: font.clone(),
            sample: sample.clone(),
            buffer,
            quads,
            graph,
            panes: out.panes.clone(),
            #[cfg(feature = "overlay-shot")]
            rect,
        });
        let whole = place.rect([rect.w, rect.h], size, font.scale, 0.0);
        let holds = match (menu, room) {
            (_, Some(room)) => whole.h <= room.h,
            (Some(menu), None) => matches!(beside::standing(&whole, size, font.scale, menu), Standing::Place(_)),
            (None, None) => true,
        };
        if !holds {
            return None;
        }
    }
    let laid = st.laid.as_ref()?;
    let mut graph = None;
    if let Some(at) = &laid.graph {
        let out = &mut st.graph;
        out.clear();
        out.fade = fade;
        let top = &mut st.graph_top;
        super::design::night(night, || {
            let _step = super::step("its graph");
            perf::with_frames(|f| figures::graph(out, &font, &f.times, at.rect, &at.guides, top, at.bare))
        });
        if out.quads() > 0 {
            graph = painter.upload(host, &out.verts).map(|b| (b, out.quads()));
        }
    }
    let mut quads = vec![(&*laid.buffer, laid.quads)];
    if let Some((buffer, n)) = &graph {
        quads.push((&**buffer, *n));
    }
    let behind = super::design::night(night, || {
        let behind = super::glass::prepare(host, list, back, format, size, &laid.panes);
        painter.draw_within(host, list, back, format, size, area, &pipeline, &atlas, &font, &quads, behind.as_ref());
        behind
    });
    let mut kept = vec![atlas, laid.buffer.clone()];
    kept.extend(graph.map(|(b, _)| b));
    kept.extend(behind.iter().flat_map(super::glass::Backdrop::kept));
    Some(kept)
}

#[cfg(feature = "overlay-shot")]
pub(super) fn stood() -> Option<draw::Rect> {
    let held = STATE.lock().unwrap_or_else(|e| e.into_inner());
    held.as_ref().filter(|st| st.stands != Stands::Away).and_then(|st| st.laid.as_ref()).map(|laid| laid.rect)
}

#[cfg(feature = "overlay-shot")]
pub(super) fn settled() -> bool {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|st| st.stands == Stands::Away && st.moved.is_some() || st.laid.is_some() && st.fonts.idle())
}

#[cfg(feature = "overlay-shot")]
pub(super) fn set_opened(just_now: bool) {
    if let Some(st) = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        st.changed = super::now().checked_sub(if just_now { FADE } else { KEY_FOR });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guides_do_not_flicker_around_ninety() {
        let mut fast = false;
        let said: Vec<bool> = [60.0, 91.0, 88.0, 81.0, 79.0, 88.0, 90.5]
            .into_iter()
            .map(|rate| {
                fast = turns_fast(fast, rate);
                fast
            })
            .collect();
        assert_eq!(said, [false, true, true, true, false, false, true]);
    }

    #[test]
    fn the_rate_alone_takes_the_place_of_the_simple_view_only() {
        let views = [(true, true), (true, false), (false, true), (false, false)];
        assert_eq!(views.map(|(advanced, rate)| view_of(advanced, rate, || true)), [View::Advanced, View::Advanced, View::Rate, View::Band]);
        assert_eq!(view_of(false, false, || false), View::Simple);
    }
}
