// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::input::Input;
use super::pose::{Motion, Prediction, Stamp};
use super::round::{Eye, leaves_the_body, leaves_whatever_is_drawn};
use super::warp::{Context, Outcome, Prepare, Record, WAITING, WAITING_WITH_THE_MIDDLE};
use super::{Held, Read, Standing, Unavailable};
use crate::host::middle::{self, Guides, Hand};
use crate::host::{Host, HostList};
use crate::presentation::asked_again::{self, Rest};
use crate::presentation::framegen::dlssfg::{ForWarp, View};
use crate::presentation::framegen::hudless::Picture;
use crate::presentation::middle_image::{self, Generated};
use crate::submission::barriers::{ACCESS_COPY_SOURCE, ACCESS_SHADER_RESOURCE, bracket, record_textures};
use crate::textures::resource::HostTexture;

const REPORT_EVERY: Duration = Duration::from_secs(5);

pub(super) const RETIRE_AFTER: Duration = Duration::from_secs(3);

pub(crate) struct Shown<'a> {
    pub(crate) texture: &'a Arc<HostTexture>,
    pub(crate) size: [u32; 2],
    pub(crate) format: DXGI_FORMAT,
    pub(crate) one_plane: bool,
    pub(crate) generating: bool,
}

pub(crate) struct Warped {
    pub(crate) texture: ID3D12Resource,
    pub(crate) format: DXGI_FORMAT,
}

#[derive(Clone)]
pub(crate) struct Batch {
    pub(crate) frame: u64,
    pub(crate) motion: Motion,
    pub(crate) depth: ID3D12Resource,
    pub(crate) render: [u32; 2],
    pub(crate) inverted: bool,
    pub(crate) generated: u32,
}

unsafe impl Send for Batch {}
unsafe impl Sync for Batch {}

struct OfTheTitle {
    size: [u32; 2],
    format: DXGI_FORMAT,
    frame: ForWarp,
    bare: Option<Arc<Picture>>,
}

#[derive(Default)]
struct Counts {
    warped: u64,
    generated: u64,
    in_the_middle: u64,
    round: u64,
    held: [u64; 5],
    still: u64,
    cuts: u64,
    no_frame: u64,
    missed: u64,
    mouse: u64,
    stick: u64,
    ngx: u64,
    turned_deg: f64,
    most_deg: f64,
    age_ms: f64,
}

#[derive(Default)]
struct State {
    context: Option<Context>,
    retired: Vec<(Instant, Context)>,
    refused: Option<(String, Rest)>,
    steps: Option<Motion>,
    followed: Option<OfTheTitle>,
    middle: Option<Stamp>,
    omega: [f64; 2],
    eye: Eye,
    counts: Counts,
    since: Option<Instant>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn availability() -> Result<(), (Unavailable, String)> {
    if !crate::presentation::framegen::dlssfg::camera_known() {
        return Err((Unavailable::NoCamera, "no hook for this build's camera records".to_owned()));
    }
    if let Some(why) = state().as_ref().and_then(State::refusal) {
        return Err((Unavailable::Refused, why));
    }
    Ok(())
}

static FED: AtomicBool = AtomicBool::new(false);
static RESTS: AtomicBool = AtomicBool::new(false);

pub(crate) fn rests_in_third_person() -> bool {
    super::setting() && RESTS.load(Ordering::Relaxed)
}

pub(crate) fn moves_images() -> bool {
    super::setting() && FED.load(Ordering::Relaxed)
}

#[cfg(test)]
pub(crate) fn moves_them_for_test() {
    FED.store(true, Ordering::Relaxed);
}

static TRIM: AtomicBool = AtomicBool::new(false);

static RETIRING: AtomicBool = AtomicBool::new(false);

fn trim_idle() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FRAME_WARP_TRIM").map_or(true, |v| v.trim() != "0");
        tracing::info!(on, "frame warp: its pictures let go once it is turned off (COROQ_FRAME_WARP_TRIM)");
        on
    })
}

pub(super) fn trim_later() {
    if trim_idle() {
        TRIM.store(true, Ordering::Release);
    }
}

pub(crate) fn trim_disabled() {
    if RETIRING.load(Ordering::Relaxed)
        && let Some(s) = state().as_mut()
    {
        s.purge();
    }
    if !TRIM.load(Ordering::Relaxed) || super::setting() || !TRIM.swap(false, Ordering::AcqRel) {
        return;
    }
    if let Some(s) = state().as_mut() {
        s.starts_anew();
        s.retire();
        if asked_again::on() {
            s.refused = None;
        }
    }
}

pub(crate) fn before_resize() {
    if let Some(s) = state().as_mut() {
        s.starts_anew();
        s.retire();
    }
}

fn unavailable_once(why: Unavailable, words: &str) {
    static SAID: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let bit = 1u8 << (why as u8);
    if SAID.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        tracing::warn!(reason = why.word(), "frame warp: not available, frames are shown as drawn: {words}");
    }
}

fn admitted() -> bool {
    if !super::setting() {
        super::input::want(false);
        super::stand(Standing::Off);
        return false;
    }
    if let Err((why, words)) = availability() {
        FED.store(false, Ordering::Relaxed);
        RESTS.store(false, Ordering::Relaxed);
        super::input::want(false);
        unavailable_once(why, &words);
        super::stand(Standing::Unavailable(why));
        return false;
    }
    let rests = leaves_whatever_is_drawn(super::input::sample().first_person);
    RESTS.store(rests, Ordering::Relaxed);
    if rests {
        FED.store(false, Ordering::Relaxed);
        super::input::want(false);
        let mut guard = state();
        let s = guard.get_or_insert_with(State::default);
        s.report();
        s.forget();
        s.held(Held::ThirdPerson);
        return false;
    }
    super::input::want(true);
    true
}

fn readable(format: DXGI_FORMAT) -> bool {
    crate::host::display_format(format) == Some(format)
}

impl State {
    fn retire(&mut self) {
        if let Some(old) = self.context.take() {
            self.retired.push((Instant::now(), old));
            RETIRING.store(true, Ordering::Relaxed);
        }
    }

    fn purge(&mut self) {
        let now = Instant::now();
        self.retired.retain(|(at, _)| now.saturating_duration_since(*at) < RETIRE_AFTER);
        RETIRING.store(!self.retired.is_empty(), Ordering::Relaxed);
    }

    fn held(&mut self, why: Held) {
        self.counts.held[why as usize] += 1;
        super::stand(Standing::Held(why));
    }

    fn refusal(&self) -> Option<String> {
        self.refused.as_ref().filter(|(_, rest)| !rest.over(Instant::now())).map(|(why, _)| why.clone())
    }

    fn refuse(&mut self, why: String) {
        let rest = Rest::after(self.refused.take().map(|(_, rest)| rest), Instant::now());
        tracing::warn!(
            refusals = rest.times(),
            "frame warp: refused, frames are shown as drawn {}: {why}",
            if asked_again::on() { "until it is asked for again" } else { "from now on" }
        );
        self.refused = Some((why, rest));
        self.context = None;
        super::stand(Standing::Unavailable(Unavailable::Refused));
    }

    fn title_s(&mut self, view: View, input: Input, reset: bool) -> Motion {
        let by_the_camera = if with_the_middle() { middle::hand_presented() } else { None };
        let current = Stamp { view, input: by_the_camera.unwrap_or(input) };
        let prior = self.steps.map(|steps| steps.current);
        let mut steps = Motion::new(prior.unwrap_or(current), current, &mut self.omega, reset || prior.is_none());
        if steps.cut && prior.is_some() {
            self.counts.cuts += 1;
        }
        steps.round = self.eye.goes_round(&steps);
        self.steps = Some(steps);
        steps.from_the_middle(self.middle.take())
    }

    fn leaves(&mut self, motion: &Motion) -> bool {
        let leaves = leaves_the_body(motion);
        if leaves {
            (self.followed, self.middle) = (None, None);
            if let Some(context) = self.context.as_mut() {
                context.invalidate();
            }
            self.held(Held::ThirdPerson);
        }
        leaves
    }

    fn in_the_middle(&mut self, view: View, hand: &Hand) -> Option<Motion> {
        let steps = self.steps?;
        let of_the_title = || (!steps.cut).then_some([steps.earlier.input, steps.current.input]);
        let [from, to] = hand.between.or_else(of_the_title)?;
        let middle = Stamp { view, input: from.on_the_way(to, hand.part) };
        self.middle = Some(middle);
        self.counts.in_the_middle += 1;
        Some(steps.to_the_middle(middle))
    }

    fn starts_anew(&mut self) {
        (self.steps, self.followed, self.middle) = (None, None, None);
    }

    fn forget(&mut self) {
        self.starts_anew();
        if let Some(context) = self.context.as_mut() {
            context.invalidate();
        }
    }

    fn context_for(
        &mut self,
        host: &Host,
        size: [u32; 2],
        format: DXGI_FORMAT,
        depth_format: DXGI_FORMAT,
        waiting: usize,
    ) -> Option<&mut Context> {
        self.purge();
        if self.context.as_ref().is_some_and(|c| !c.matches(size, format, depth_format, waiting)) {
            self.retire();
        }
        if self.context.is_none() {
            if !super::ahead::ready() {
                self.starts_anew();
                super::stand(Standing::Ready);
                return None;
            }
            match Context::new(host, size, format, depth_format, super::backend() == super::Backend::Ngx, waiting) {
                Ok(made) => {
                    tracing::info!(
                        width = size[0],
                        height = size[1],
                        format = format.0,
                        backend = if made.ngx_in_use() { "ngx" } else { "native" },
                        edges = super::edges().word(),
                        reach_deg = f64::from(super::reach()) / 10.0,
                        with_frame_generation = super::with_fg(),
                        parallax = super::parallax_enabled(),
                        "frame warp: ready"
                    );
                    self.context = Some(made);
                    self.refused = None;
                }
                Err(why) => {
                    self.refuse(why);
                    return None;
                }
            }
        }
        self.context.as_mut()
    }

    fn count(&mut self, prediction: &Prediction, generated: bool, ngx: bool) {
        let c = &mut self.counts;
        c.warped += 1;
        c.generated += u64::from(generated);
        c.ngx += u64::from(ngx);
        c.round += u64::from(prediction.around.is_some());
        if prediction.active {
            if prediction.used_mouse {
                c.mouse += 1;
            } else {
                c.stick += 1;
            }
        }
        c.turned_deg += prediction.degrees;
        c.most_deg = c.most_deg.max(prediction.degrees);
        c.age_ms += prediction.aim_us as f64 / 1000.0;
    }

    fn outcome(&mut self, outcome: Outcome, generated: bool) -> Option<Warped> {
        match outcome {
            Outcome::Warped(done) => {
                self.count(&done.prediction, generated, done.ngx);
                super::stand(if done.prediction.active { Standing::Warping } else { Standing::Ready });
                Some(Warped { texture: done.output, format: done.format })
            }
            Outcome::Still => {
                self.counts.still += 1;
                super::stand(Standing::Ready);
                None
            }
            Outcome::Missed => {
                self.counts.missed += 1;
                None
            }
        }
    }

    fn report(&mut self) {
        let now = Instant::now();
        let since = *self.since.get_or_insert(now);
        if now.duration_since(since) < REPORT_EVERY {
            return;
        }
        self.since = Some(now);
        let c = std::mem::take(&mut self.counts);
        let mean = |sum: f64| if c.warped == 0 { 0.0 } else { sum / c.warped as f64 };
        tracing::info!(
            warped = c.warped,
            generated = c.generated,
            in_the_middle = c.in_the_middle,
            by_ngx = c.ngx,
            round_the_body = c.round,
            by_mouse = c.mouse,
            by_stick = c.stick,
            still = c.still,
            cuts = c.cuts,
            without_inputs = c.no_frame,
            missed = c.missed,
            held_generation = c.held[Held::FrameGeneration as usize],
            held_menu = c.held[Held::Menu as usize],
            held_interface = c.held[Held::Interface as usize],
            held_format = c.held[Held::Format as usize],
            held_third_person = c.held[Held::ThirdPerson as usize],
            turn_mean_deg = format_args!("{:.3}", mean(c.turned_deg)),
            turn_most_deg = format_args!("{:.3}", c.most_deg),
            input_age_mean_ms = format_args!("{:.1}", mean(c.age_ms)),
            "frame warp: telemetry, the last {} s",
            REPORT_EVERY.as_secs()
        );
    }
}

impl State {
    fn turned(&mut self, host: &Host, list: &HostList, shown: &HostTexture, of: &OfTheTitle, motion: &Motion) -> Option<Outcome> {
        let depth_format = unsafe { of.frame.depth.GetDesc().Format };
        let raw: &ID3D12GraphicsCommandList = &list.list;
        let texture = &shown.texture;
        let stretch = super::edges() == super::Edges::Stretch;
        let context = self.context_for(host, of.size, of.format, depth_format, WAITING)?;
        crate::diag::card_time::own(list, "layer: Frame Warp");
        let number = context.begin(motion);
        match &of.bare {
            Some(bare) => context.capture(raw, number, &bare.texture, Some(crate::presentation::framegen::hudless::REST)),
            None => {
                let (there, back) = bracket(shown, ACCESS_COPY_SOURCE);
                record_textures(raw, &there);
                context.capture(raw, number, texture, None);
                record_textures(raw, &back);
            }
        }
        let (there, back) = bracket(shown, ACCESS_SHADER_RESOURCE);
        record_textures(raw, &there);
        let prepare = Prepare {
            captured: texture,
            captured_rest: None,
            shown: texture,
            depth: &of.frame.depth,
            render: of.frame.depth_size,
            motion,
            inverted: of.frame.depth_inverted,
        };
        context.extract(host, raw, number, &prepare);
        let outcome = context.record(
            host,
            raw,
            &Record {
                frame: number,
                shown: texture,
                rest: None,
                generated: None,
                depth: &of.frame.depth,
                render: of.frame.depth_size,
                motion,
                fraction: 1.0,
                inverted: of.frame.depth_inverted,
                stretch,
            },
        );
        record_textures(raw, &back);
        crate::diag::card_time::own(list, "layer: the present's copy");
        list.hold(Box::new(of.frame.keep.clone()));
        if let Some(bare) = &of.bare {
            list.hold(Box::new(bare.clone()));
        }
        Some(outcome)
    }
}

fn with_the_middle() -> bool {
    middle_image::generated_too() == Generated::Always && middle::shown()
}

pub(crate) fn held_longer() -> usize {
    if super::setting() && with_the_middle() { 2 } else { 0 }
}

pub(crate) fn record(host: &Host, list: &HostList, shown: &Shown<'_>) -> Option<Warped> {
    if !admitted() {
        return None;
    }
    let mut guard = state();
    let s = guard.get_or_insert_with(State::default);
    s.report();
    s.followed = None;
    if shown.generating {
        s.forget();
        s.held(Held::FrameGeneration);
        return None;
    }
    if !crate::presentation::framegen::dlssfg::presenter_idle() {
        return None;
    }
    let frame = crate::presentation::framegen::dlssfg::take_for_warp();
    FED.store(frame.is_ok(), Ordering::Relaxed);
    let bare = crate::presentation::framegen::hudless::take(&shown.texture.texture, shown.one_plane, shown.size, shown.format, "Frame Warp");
    if crate::overlay::menu_visible() {
        s.forget();
        s.held(Held::Menu);
        return None;
    }
    let Ok(frame) = frame else {
        s.counts.no_frame += 1;
        s.forget();
        super::stand(Standing::Ready);
        return None;
    };
    if shown.one_plane && bare.is_none() {
        s.forget();
        s.held(Held::Interface);
        return None;
    }
    if !readable(shown.format) {
        s.forget();
        s.held(Held::Format);
        return None;
    }
    let one_follows = with_the_middle();
    let motion = s.title_s(frame.view, frame.input, frame.reset).alike(one_follows);
    if s.leaves(&motion) {
        return None;
    }
    let of = OfTheTitle { size: shown.size, format: shown.format, frame, bare };
    let outcome = s.turned(host, list, shown.texture, &of, &motion)?;
    s.followed = one_follows.then_some(of);
    s.outcome(outcome, false)
}

pub(crate) fn record_middle(host: &Host, list: &HostList, shown: &HostTexture, guides: &Guides) -> Option<Warped> {
    if !with_the_middle() || !super::input::wanted() || !admitted() {
        return None;
    }
    let mut guard = state();
    let s = guard.as_mut()?;
    let mut of = s.followed.take()?;
    if crate::overlay::menu_visible() {
        s.forget();
        s.held(Held::Menu);
        return None;
    }
    let motion = s.in_the_middle(of.frame.view.after(&guides.camera), &guides.hand)?.of_its_own_depth(guides.depth.is_some());
    if let Some(own) = &guides.depth {
        of.frame.depth = own.clone();
    }
    let outcome = s.turned(host, list, shown, &of, &motion);
    if outcome.is_none() {
        s.middle = None;
    }
    s.outcome(outcome?, false)
}

pub(crate) struct Ready {
    pub(crate) motion: Motion,
}

pub(crate) fn presenter_begin(view: View, read: Option<Read>, reset: bool) -> Option<Ready> {
    if !admitted() {
        return None;
    }
    let Some(read) = read else {
        presenter_aside();
        return None;
    };
    let mut guard = state();
    let s = guard.get_or_insert_with(State::default);
    s.report();
    if !super::with_fg() {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::info!("frame warp: left out while frame generation runs (COROQ_FRAME_WARP_WITH_FG=0)");
        }
        s.forget();
        s.held(Held::FrameGeneration);
        return None;
    }
    if crate::overlay::menu_visible() {
        s.forget();
        s.held(Held::Menu);
        return None;
    }
    let motion = match read {
        Read::ByTheTitle(input) => s.title_s(view, input, reset),
        Read::HalfWay(hand) if !reset => s.in_the_middle(view, &hand)?,
        Read::HalfWay(_) => {
            s.forget();
            return None;
        }
    };
    let motion = motion.alike(super::turns_evenly() || with_the_middle());
    if !motion.current.input.gameplay {
        s.forget();
        super::stand(Standing::Ready);
        return None;
    }
    if s.leaves(&motion) {
        return None;
    }
    Some(Ready { motion })
}

pub(crate) fn presenter_held(why: Held) {
    if let Some(s) = state().as_mut() {
        s.forget();
        s.held(why);
    }
}

pub(crate) fn presenter_aside() {
    if let Some(s) = state().as_mut() {
        s.forget();
    }
}

pub(crate) struct Prepared<'a> {
    pub(crate) captured: &'a ID3D12Resource,
    pub(crate) captured_rest: D3D12_RESOURCE_STATES,
    pub(crate) shown: &'a ID3D12Resource,
    pub(crate) depth: &'a ID3D12Resource,
    pub(crate) render: [u32; 2],
    pub(crate) inverted: bool,
    pub(crate) generated: u32,
}

pub(crate) fn presenter_fits(host: &Host, size: [u32; 2], format: DXGI_FORMAT, depth: &ID3D12Resource) -> bool {
    if !readable(format) {
        presenter_held(Held::Format);
        return false;
    }
    let depth_format = unsafe { depth.GetDesc().Format };
    let mut guard = state();
    let s = guard.get_or_insert_with(State::default);
    let waiting = if with_the_middle() { WAITING_WITH_THE_MIDDLE } else { WAITING };
    s.context_for(host, size, format, depth_format, waiting).is_some()
}

pub(crate) fn presenter_prepare(host: &Host, list: &ID3D12GraphicsCommandList, ready: &Ready, p: &Prepared<'_>) -> Option<Batch> {
    let mut guard = state();
    let s = guard.as_mut()?;
    let context = s.context.as_mut()?;
    let prepare = Prepare {
        captured: p.captured,
        captured_rest: Some(p.captured_rest),
        shown: p.shown,
        depth: p.depth,
        render: p.render,
        motion: &ready.motion,
        inverted: p.inverted,
    };
    let frame = context.prepare(host, list, &prepare);
    let round = ready.motion.round.filter(|_| context.depth_of(frame).is_some());
    let motion = Motion { round, ..ready.motion };
    if s.leaves(&motion) {
        return None;
    }
    Some(Batch {
        frame,
        motion,
        depth: p.depth.clone(),
        render: p.render,
        inverted: p.inverted,
        generated: p.generated,
    })
}

pub(crate) fn presenter_record(
    host: &Host,
    list: &ID3D12GraphicsCommandList,
    batch: &Batch,
    shown: &ID3D12Resource,
    rest: D3D12_RESOURCE_STATES,
    generated: Option<(usize, &ID3D12Resource)>,
) -> Option<Warped> {
    let mut guard = state();
    let s = guard.as_mut()?;
    let stretch = super::edges() == super::Edges::Stretch;
    let fraction = generated.map_or(1.0, |(i, _)| (i + 1) as f64 / (f64::from(batch.generated) + 1.0));
    let outcome = s.context.as_mut()?.record(
        host,
        list,
        &Record {
            frame: batch.frame,
            shown,
            rest: Some(rest),
            generated: generated.map(|(_, picture)| picture),
            depth: &batch.depth,
            render: batch.render,
            motion: &batch.motion,
            fraction,
            inverted: batch.inverted,
            stretch,
        },
    );
    s.outcome(outcome, generated.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_formats_the_picture_is_shown_in_are_warped() {
        assert!(readable(DXGI_FORMAT_R8G8B8A8_UNORM));
        assert!(readable(DXGI_FORMAT_R10G10B10A2_UNORM));
        assert!(readable(DXGI_FORMAT_R16G16B16A16_FLOAT));
        assert!(!readable(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB));
        assert!(!readable(DXGI_FORMAT_R8G8B8A8_TYPELESS));
    }

    fn refused_then_asked_again() {
        crate::host::install_warp();
        let host = crate::host::host().expect("the software card");
        super::super::warp::pipelines(&host.device).map(|_| ()).expect("its passes");
        let mut s = State::default();
        let asks = |s: &mut State, format| s.context_for(host, [64, 64], format, DXGI_FORMAT_R32_FLOAT, WAITING).is_some();
        assert!(!asks(&mut s, DXGI_FORMAT(9_999)), "a format Direct3D does not know");
        assert!(s.refusal().is_some(), "not asked for at each frame");
        let since = Instant::now();
        while s.refusal().is_some() && since.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(s.refusal().is_none(), asked_again::on());
        if asked_again::on() {
            assert!(since.elapsed() >= Duration::from_millis(190));
            assert!(asks(&mut s, DXGI_FORMAT_R8G8B8A8_UNORM) && s.refused.is_none(), "made at last");
        }
    }

    fn turned_on_in_play() {
        crate::host::install_warp();
        let host = crate::host::host().expect("the software card");
        let apart = std::env::var(AHEAD).as_deref() != Ok("0");
        let asks = |s: &mut State| s.context_for(host, [2560, 1440], DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R32_FLOAT, WAITING).is_some();
        let mut s = State::default();
        let since = Instant::now();
        crate::presentation::framewarp::set_setting(true);
        let (mut shown_as_drawn, mut longest) = (0, Duration::ZERO);
        loop {
            let began = Instant::now();
            let ready = asks(&mut s);
            longest = longest.max(began.elapsed());
            if ready {
                break;
            }
            shown_as_drawn += 1;
            assert!(s.refusal().is_none(), "not ready yet, not refused");
            assert!(since.elapsed() < Duration::from_secs(60), "never ready");
            std::thread::sleep(Duration::from_millis(4));
        }
        println!("ahead {apart}: ready after {:?}, {shown_as_drawn} pictures as drawn, the longest wait of one {longest:?}", since.elapsed());
        let here = crate::presentation::framewarp::warp::MADE_BY.get() == Some(&std::thread::current().id());
        assert_eq!(here, !apart, "who makes its passes");
        assert!(apart || shown_as_drawn == 0, "without the switch the first picture waits for them");
        assert!(asks(&mut s), "they stay");
    }

    const AHEAD: &str = "COROQ_FRAME_WARP_AHEAD";

    #[test]
    fn turned_on_in_play_its_passes_are_made_by_a_thread_of_their_own() {
        use crate::submission::draw::title_for_test::{a_process_for, is_the_child};
        if is_the_child() {
            return turned_on_in_play();
        }
        for ahead in ["1", "0"] {
            let name = "turned_on_in_play_its_passes_are_made_by_a_thread_of_their_own";
            let output = a_process_for(module_path!(), name, true).env(AHEAD, ahead).output().expect("a process of its own");
            let [said, failed] = [&output.stdout, &output.stderr].map(|s| String::from_utf8_lossy(s).into_owned());
            assert!(output.status.success() && said.contains("1 passed"), "{ahead}: {said}{failed}");
            said.lines().filter(|line| line.contains("ahead ")).for_each(|line| println!("{line}"));
        }
    }

    #[test]
    fn a_refusal_ends_it_only_until_it_is_asked_for_again() {
        use crate::submission::draw::title_for_test::{a_process_for, is_the_child};
        if is_the_child() {
            return refused_then_asked_again();
        }
        for first in ["200", "0"] {
            let name = "a_refusal_ends_it_only_until_it_is_asked_for_again";
            let output = a_process_for(module_path!(), name, true).env("COROQ_REFUSED_AGAIN_MS", first).output().expect("a process of its own");
            let [said, failed] = [&output.stdout, &output.stderr].map(|s| String::from_utf8_lossy(s).into_owned());
            assert!(output.status.success() && said.contains("1 passed"), "{first}: {said}{failed}");
        }
    }
}
