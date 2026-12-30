// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod worth;

use std::sync::Arc;
use std::time::Instant;

use super::super::present_queue::{self, PresentQueue, halfway};
use super::*;
use crate::diag::{frame_file, load_stall, present_times, shown_snaps};
use crate::host::middle::Guides;
use crate::memory::card_budget::pool_sharing;
use crate::overlay::bench::shots;
use crate::presentation::between;
use crate::presentation::framegen::dlssfg::{self, Over};
use crate::presentation::framegen::{automatic, fsrswap, streamline, title_menu_paused, trace, waits_after_loading, xefg};
use crate::presentation::middle_image::{self, Generated, Stopped};
use crate::presentation::{antilag, framewarp, keep_alive, planes, upscale::nr};
use crate::raytracing::structures::rays_off;
use crate::submission::barriers::{ACCESS_COPY_SOURCE, ACCESS_SHADER_RESOURCE, bracket, bracket_into, record_textures};
use crate::textures::resource::HostTexture;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE";
const RAYS_SWITCH: &str = "COROQ_MIDDLE_IMAGE_RAYS";
const UNDER_THE_SETTINGS: &str = "COROQ_MIDDLE_IMAGE_UNDER_THE_SETTINGS";

#[cfg(test)]
pub(crate) use worth::chosen_for_test;
pub(in crate::host) use worth::{shown_after, shows_no_world, timed};
pub(crate) use worth::{costs_steps, title_presents, turn_waited, update_waited};

#[derive(Clone, Copy)]
pub(super) struct Whole {
    pub(super) frame: u64,
    pub(super) lit: Option<(u32, Option<u32>)>,
    pub(super) copied: bool,
    pub(super) filter: Option<crate::presentation::planes::Filter>,
}

fn asked_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim(), "1" | "on" | "true" | "auto"))
}

fn by_itself_for(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "auto")
}

fn wanted() -> (bool, bool) {
    static WANTED: std::sync::OnceLock<(bool, bool)> = std::sync::OnceLock::new();
    *WANTED.get_or_init(|| {
        let word = Some(middle_image::word());
        (asked_by(word), by_itself_for(word))
    })
}

fn asked() -> bool {
    wanted().0
}

pub(in crate::host) fn chosen() -> bool {
    asked() && !middle_image::turned_off()
}

pub(in crate::host) fn by_itself() -> bool {
    middle_image::weighed(wanted().1)
}

fn with_rays_by(value: Option<&str>, their_lamps_go_on: bool) -> bool {
    if value.is_none_or(|v| v.trim().is_empty()) { their_lamps_go_on } else { asked_by(value) }
}

fn with_rays() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| with_rays_by(std::env::var(RAYS_SWITCH).ok().as_deref(), between::traced_lights_asked()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    TurnedOff,
    BesideXess,
    Queue,
    Timing,
    Generated,
    FrameWarp,
    Neural,
    Upscaled,
    VSync,
    Unseen,
    Latency,
    Rays,
    SharedPages,
    SmallCard,
    NotKnown,
    CardShort,
    TooFewSteps,
    ScreenFed,
    LimitFed,
    LimitTooLow,
    LimitTooLowAlone,
    NoneDrawn,
    Later,
    Announced,
}

impl Refused {
    const BY_ANOTHER: [Refused; 14] = [
        Refused::TurnedOff,
        Refused::BesideXess,
        Refused::Queue,
        Refused::Timing,
        Refused::Generated,
        Refused::FrameWarp,
        Refused::Neural,
        Refused::Upscaled,
        Refused::VSync,
        Refused::Unseen,
        Refused::Latency,
        Refused::Rays,
        Refused::SharedPages,
        Refused::SmallCard,
    ];

    fn now(self) -> bool {
        match self {
            Refused::TurnedOff => middle_image::turned_off(),
            Refused::BesideXess => by_itself() && xefg::auto_does_without(),
            Refused::Queue => present_queue::swap_chain_queue().is_none() && !a_runtime_serves(),
            Refused::Timing => !late(),
            Refused::Generated if xefg::live() => !xefg::follows_the_middle(),
            Refused::Generated if streamline::live() => !streamline::follows_the_middle(),
            Refused::Generated if fsrswap::taken() => !fsrswap::follows_the_middle(),
            Refused::Generated => generator_effective() && !the_generator_stands_aside() && !dlssfg::follows_the_middle(),
            Refused::FrameWarp => framewarp::moves_images() && middle_image::generated_too() != Generated::Always,
            Refused::Neural => nr::on() && !nr::follows_the_middle(),
            Refused::Upscaled => crate::host::middle::upscaled_once(),
            Refused::VSync => SYNCED_WITHOUT_ROOM.load(Ordering::Relaxed),
            Refused::Unseen => crate::submission::frame::slowed_unseen(),
            Refused::Latency => latency::active(),
            Refused::Rays => !with_rays() && !rays_off(),
            Refused::SharedPages => crate::host::middle::on_shared_pages(),
            Refused::SmallCard => pool_sharing::held_back() && !crate::host::middle::goes_with_shared_memory(),
            Refused::NotKnown | Refused::CardShort | Refused::ScreenFed | Refused::LimitFed => worth::refuses() == Some(self),
            Refused::TooFewSteps | Refused::LimitTooLow | Refused::LimitTooLowAlone => worth::refuses() == Some(self),
            Refused::NoneDrawn | Refused::Later | Refused::Announced => worth::refuses() == Some(self),
        }
    }

    fn by_the_pc(self) -> Option<Stopped> {
        match self {
            Refused::Generated if !dlssfg::requested() || its_runtime_takes_none() => Some(Stopped::NextStart),
            Refused::Generated if dlssfg::lacks_room_for_the_middle() => Some(Stopped::CardShort),
            Refused::Generated if dlssfg::held_off() => Some(Stopped::GenerationHeld),
            Refused::Generated if waits_after_loading() && crate::diag::capture::world_drawn_for().is_some() => {
                Some(Stopped::BesideGeneration)
            }
            Refused::Generated if title_menu_paused() => Some(Stopped::NoWorld),
            Refused::Generated if dlssfg::paused_by_the_settings() => Some(Stopped::WhileInTheSettings),
            Refused::Generated => Some(Stopped::BesideGeneration),
            Refused::Neural => Some(Stopped::BesideNeural),
            Refused::FrameWarp => Some(Stopped::BesideFrameWarp),
            Refused::Queue if Refused::Generated.now() => Refused::Generated.by_the_pc(),
            Refused::Queue if present_queue::had_no_room() => Some(Stopped::NoRoom),
            Refused::Queue if present_queue::screen_elsewhere() => {
                Some(no_queue_there(present_queue::kept_from_the_screen(), super::super::window_on_a_virtual_one()))
            }
            Refused::Queue | Refused::Timing | Refused::Rays => Some(Stopped::NoneDrawn),
            Refused::Unseen => Some(Stopped::Unseen),
            Refused::Latency => Some(Stopped::QueueLimited),
            Refused::SharedPages => Some(Stopped::SurfacesShared),
            Refused::SmallCard => Some(Stopped::RaysNotTried),
            Refused::VSync => Some(Stopped::ScreenTooSlow(crate::submission::frame::least_refresh(pictures_a_step()))),
            Refused::Upscaled => Some(crate::host::middle::stopped_by_the_upscaler()),
            Refused::CardShort => Some(Stopped::CardShort),
            Refused::TooFewSteps => Some(Stopped::TooFewSteps),
            Refused::ScreenFed if crate::submission::frame::on_a_slow_screen(pictures_a_step()) => Some(Stopped::Later),
            Refused::ScreenFed => Some(Stopped::ScreenFed),
            Refused::LimitFed => Some(Stopped::LimitFed),
            Refused::LimitTooLow => Some(Stopped::LimitTooLow),
            Refused::LimitTooLowAlone => Some(Stopped::LimitTooLowAlone),
            Refused::NoneDrawn => Some(middle_image::last_missed().unwrap_or(Stopped::NoneDrawn)),
            Refused::Later | Refused::BesideXess => Some(Stopped::Later),
            Refused::TurnedOff | Refused::NotKnown | Refused::Announced => None,
        }
    }

    pub(crate) fn why(self) -> &'static str {
        match self {
            Refused::TurnedOff => "the player turned it off",
            Refused::BesideXess => {
                "on Auto, not while XeSS generates images: Xe Low Latency does not count that image, and what the player does would \
                 show later (COROQ_MIDDLE_IMAGE_BESIDE_XESS=1: both)"
            }
            Refused::Queue => "the swap chain has no queue of its own",
            Refused::Timing => "the card's lists are waited for one by one (COROQ_GPU_TIMING)",
            Refused::Generated => "images are generated, in a way it does not go with (COROQ_MIDDLE_IMAGE_GENERATED)",
            Refused::FrameWarp => "Frame Warp moves each image itself",
            Refused::Neural => "neural rendering shows an image of its own (COROQ_MIDDLE_IMAGE_NEURAL)",
            Refused::Upscaled => "the upscaler keeps a history of its own and answers once an image",
            Refused::VSync => "each image waits for a screen too slow for two images a tick, by what Windows says or by its own clock (V-Sync)",
            Refused::Unseen => "the window is in the background, where the frame rate is limited",
            Refused::Latency => "the title waits for the swap chain before each step (COROQ_FRAME_LATENCY)",
            Refused::Rays => {
                "ray tracing is on, and the lamps the rays meet do not go on with that image (COROQ_MIDDLE_IMAGE_TRACED_LIGHTS=1: \
                 they do, and COROQ_MIDDLE_IMAGE_RAYS=1 lets it in as it is)"
            }
            Refused::SharedPages => "textures share their memory, and what is drawn once in one of them would be lost",
            Refused::SmallCard => "ray tracing is on, on a card of less than 12 GB, where it has not been played yet",
            Refused::NotKnown => "the times are not known yet",
            Refused::CardShort | Refused::ScreenFed | Refused::LimitFed => "it would not pay here",
            Refused::TooFewSteps => "it would leave the title too few steps a second for the images it adds",
            Refused::LimitTooLow => "the frame rate limit would leave the title too few steps a second beside the images generated",
            Refused::LimitTooLowAlone => {
                "the frame rate limit counts both images of a step, and would leave the title too few steps a second \
                 (COROQ_MIDDLE_IMAGE_LIMIT_ALONE=0: it goes on)"
            }
            Refused::NoneDrawn => "none could be drawn here for five seconds",
            Refused::Later => "what the player does showed later with it",
            Refused::Announced => "it comes in the next steps",
        }
    }
}

fn the_generator_stands_aside() -> bool {
    let suspended = dlssfg::held_off() && dlssfg::running().is_none() && automatic::knows_the_middle();
    suspended || dlssfg::rests_under_the_settings() && goes_on_under_the_settings()
}

fn goes_on_under_the_settings() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(UNDER_THE_SETTINGS).is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: while DLSS frame generation rests under the settings menu, it {} ({UNDER_THE_SETTINGS}: off by default, 1 on)",
            if on { "is shown on its own" } else { "waits as well" }
        );
        on
    })
}

fn no_queue_there(kept_away: bool, is_virtual: bool) -> Stopped {
    match (kept_away, is_virtual) {
        (false, _) => Stopped::NextStart,
        (true, false) => Stopped::OtherCardsScreen,
        (true, true) => Stopped::VirtualScreen,
    }
}

fn refused_by_another() -> Option<Refused> {
    Refused::BY_ANOTHER.into_iter().find(|why| why.now())
}

pub(crate) fn refused() -> Option<Refused> {
    refused_by_another().or_else(worth::refuses)
}

fn said(why: Option<Refused>) {
    static SAID: Mutex<Option<Option<&str>>> = Mutex::new(None);
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let why = why.map(Refused::why);
    if said.replace(why) == Some(why) {
        return;
    }
    match why {
        Some(why) => tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: none is shown, {why} ({SWITCH})"
        ),
        None => tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: to be shown half a step after the title's own, and counted as one the card calculated \
             ({SWITCH})"
        ),
    }
}

pub(super) fn may_follow() -> bool {
    if !asked() {
        return false;
    }
    let another = refused_by_another();
    if another.is_some() {
        worth::held_by_another();
    }
    let why = another.or_else(worth::refuses);
    let announced = why == Some(Refused::Announced);
    middle_image::stopped_by(why.and_then(Refused::by_the_pc));
    middle_image::may_follow(announced || why.is_none());
    if !announced {
        said(why);
    }
    why.is_none()
}

fn viewed(texture: &HostTexture) -> Option<DXGI_FORMAT> {
    match_display_format(super::super::desc_of(&texture.texture).Format)
}

fn laid(planes: &[Arc<HostTexture>]) -> Vec<Over<'_>> {
    planes.iter().filter_map(|plane| Some((plane, viewed(plane)?))).collect()
}

type Image<'a> = (&'a Arc<HostTexture>, &'a [Arc<HostTexture>], &'a Guides);

struct Composed {
    panel: Option<crate::overlay::Kept>,
    shot: Option<shots::Shot>,
    snap: Option<shown_snaps::Snap>,
    given: Given,
}

impl Presenter {
    fn free_list(&mut self, host: &Host) -> windows::core::Result<usize> {
        let finished = FINISHED.load(Ordering::Acquire);
        if let Some(free) = self.ahead.iter().position(|(_, batch)| *batch <= finished) {
            return Ok(free);
        }
        let list = host.new_list()?;
        list.close();
        self.ahead.push((list, 0));
        Ok(self.ahead.len() - 1)
    }
}

fn a_runtime_serves() -> bool {
    xefg::serves_the_middle() || streamline::serves_the_middle() || fsrswap::serves_the_middle()
}

fn its_runtime_takes_none() -> bool {
    let by_amd = || fsrswap::may_take_the_middle() && dlssfg::fsr_asked();
    streamline::live() && !streamline::may_take_the_middle() || fsrswap::taken() && !by_amd()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Runtime {
    Streamline,
    Amd,
    Xess,
}

impl Runtime {
    fn at_work() -> Runtime {
        match (streamline::live(), fsrswap::taken()) {
            (true, _) => Runtime::Streamline,
            (false, true) => Runtime::Amd,
            (false, false) => Runtime::Xess,
        }
    }

    fn takes_the_middle(self) -> bool {
        match self {
            Runtime::Streamline => streamline::takes_the_middle(),
            Runtime::Amd => fsrswap::takes_the_middle(),
            Runtime::Xess => xefg::takes_the_middle(),
        }
    }

    fn after_present(self, shown: bool) {
        let mut trace = trace::Frame::of_the_middle();
        match self {
            Runtime::Streamline => streamline::after_present(shown, &mut trace),
            Runtime::Amd => fsrswap::presented(shown),
            Runtime::Xess => xefg::after_present(shown, &mut trace),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Given {
    Nothing,
    Taken,
    Numbered(u32),
}

enum Reached {
    Windows,
    TheGenerator,
}

impl Host {
    pub(crate) fn present_middle(&self, shown: &Arc<HostTexture>, over: &[Arc<HostTexture>], frame: u64, guides: &Guides) -> bool {
        let _zone = coroq_telemetry::zone!("present: the image in the middle");
        match self.shows_middle(shown, over, frame, guides) {
            Ok(Reached::Windows) => middle_image::answered(Ok(())),
            Ok(Reached::TheGenerator) => {}
            Err(why) => {
                middle_image::answered(Err(why));
                return false;
            }
        }
        true
    }

    fn shows_middle(&self, shown: &Arc<HostTexture>, over: &[Arc<HostTexture>], frame: u64, guides: &Guides) -> Result<Reached, Stopped> {
        if present_queue::swap_chain_queue().is_none() && !a_runtime_serves() {
            return Err(Stopped::NoneDrawn);
        }
        super::super::issue::drain(super::super::issue::Why::Present);
        let mut presenter = long_present::locked(Part::SwapChain, &self.presenter);
        let p = presenter.as_mut().ok_or(Stopped::NoneDrawn)?;
        let queue = present_queue::swap_chain_queue();
        if queue.is_none() && !a_runtime_serves() || present_queue::elsewhere::gives_up() {
            return Err(Stopped::NoneDrawn);
        }
        if p.generated.take() == Some(frame) {
            let shown = Some(shown).filter(|_| refused_by_another().is_none()).and_then(|shown| nr::present_middle(self, shown, guides));
            let taken = shown.ok_or(Stopped::NoneDrawn).and_then(|shown| dlssfg::present_middle(self, &shown, &laid(over), guides));
            super::super::middle::lists_are_sent();
            return taken.map(|()| Reached::TheGenerator);
        }
        let whole = p.whole.take().filter(|whole| whole.frame == frame && refused_by_another().is_none());
        let whole = whole.ok_or(Stopped::NoneDrawn)?;
        let Some(shown) = &nr::present_middle(self, shown, guides) else {
            super::super::middle::lists_are_sent();
            return Err(Stopped::NoneDrawn);
        };
        let Some(queue) = queue else {
            let given = self.gives_the_runtime_the_middle(p, (shown, over, guides), whole);
            super::super::middle::lists_are_sent();
            return given.unwrap_or_else(|e| Err(not_composed(&e)));
        };
        let composed = unsafe { self.composes_middle(p, Some(queue), (shown, over, guides), whole) };
        super::super::middle::lists_are_sent();
        let (drawn, _) = composed.map_err(|e| not_composed(&e))?;
        self.presents_middle(p, queue, drawn)
    }

    fn gives_the_runtime_the_middle(&self, p: &mut Presenter, image: Image<'_>, whole: Whole) -> windows::core::Result<Result<Reached, Stopped>> {
        let runtime = Runtime::at_work();
        if !runtime.takes_the_middle() {
            return Ok(Err(Stopped::NoneDrawn));
        }
        let (drawn, given) = unsafe { self.composes_middle(p, None, image, whole) }?;
        let chain = &p.swap_chain;
        let taken = given != Given::Nothing || runtime == Runtime::Xess && {
            let back: ID3D12Resource = unsafe { chain.raw.GetBuffer(chain.raw.GetCurrentBackBufferIndex()) }?;
            let picture = xefg::Shown { back: back.as_raw(), buffers: p.layout.buffers, rect: p.layout.picture, hudless: None };
            xefg::before_present_middle(picture, image.2)
        };
        if !taken {
            return Ok(Err(Stopped::NoneDrawn));
        }
        let row = frame_file::shown_later(chain.raw.as_raw() as usize, true);
        let apart = {
            let _part = long_present::inside(Part::OneAtATime);
            one_at_a_time::before(true, Some((self.graphics().1, drawn)))
        };
        let (called, started, at) = (present_times::stamp(), load_stall::stamp(), Instant::now());
        let present = || {
            super::super::queue_lock::graphics::call(|| {
                let _part = long_present::inside(Part::Present);
                unsafe { chain.present() }
            })
        };
        let shown = presented(match given {
            Given::Numbered(index) => streamline::presents_the_middle(index, present),
            Given::Nothing | Given::Taken => present(),
        });
        drop(apart);
        if shown {
            row.at(at);
        }
        runtime.after_present(shown);
        load_stall::presented(started, true);
        if shown && !xefg::watched() {
            present_times::presented(&chain.raw, present_times::Picture::Middle, called);
        }
        if shown && !xefg::paces() {
            crate::overlay::perf::shown(Instant::now(), true);
        }
        dark_entry::presented(By::Title, shown);
        keep_alive::shown(By::Title);
        Ok(reached_windows(shown))
    }

    unsafe fn composes_middle(
        &self,
        p: &mut Presenter,
        queue: Option<&PresentQueue>,
        image: Image<'_>,
        whole: Whole,
    ) -> windows::core::Result<(u64, Given)> {
        let (layout, format) = (p.layout, p.format);
        let index = unsafe { p.swap_chain.raw.GetCurrentBackBufferIndex() };
        let back = unsafe { p.swap_chain.raw.GetBuffer::<ID3D12Resource>(index) }?;
        let stand_in = queue.and_then(|queue| p.stand_ins.take(&self.device, queue, layout.buffers, format));
        if present_queue::elsewhere::gives_up()
            || queue.is_some() && stand_in.is_none() && present_queue::stand_ins::nothing_to_draw_in(&self.device)
        {
            return Err(windows::core::Error::empty());
        }
        let (target, rest) = match &stand_in {
            Some((_, texture)) => (texture, D3D12_RESOURCE_STATE_COPY_SOURCE),
            None => (&back, D3D12_RESOURCE_STATE_PRESENT),
        };
        let slot = p.free_list(self)?;
        let copy = &p.ahead[slot].0;
        copy.reset();
        crate::diag::gpu_markers::name(copy.markers.list.load(Ordering::Relaxed), "the present's copy, the image in the middle");
        let kept = queue.and_then(|_| p.keep.shown(layout.buffers, format));
        let composed = unsafe { self.lays_middle(copy, (target, rest), (layout, format), image, (whole, kept)) };
        copy.close();
        if let Some((queue, (i, _))) = queue.zip(stand_in.as_ref())
            && let Err(e) = p.stand_ins.before_drawing(*i, queue)
        {
            said_once(&e, "present queue: the graphics queue could not wait for the stand-in's last copy");
        }
        if let Some((queue, fence)) = queue.zip(p.keep.fence.as_ref()).filter(|_| kept.is_some())
            && let Err(e) = queue.graphics_after(fence, p.keep.sent)
        {
            said_once(&e, "present queue: the graphics queue could not wait for the keep-alive's last list");
        }
        let (flown, behind) = self.execute_own(copy);
        p.ahead[slot].1 = flown;
        stays_until_read(std::iter::once(image.0).chain(image.1));
        if flown == 0 {
            composed.shot.into_iter().for_each(shots::not_sent);
            composed.snap.into_iter().for_each(shown_snaps::not_sent);
            return Err(windows::core::Error::empty());
        }
        p.composed = behind;
        crate::presentation::lead::presented_between(flown);
        composed.panel.into_iter().for_each(crate::overlay::sent);
        let graphics = self.graphics().1;
        let after_it = queue.map_or(Ok(()), |queue| {
            present_queue::wrote_buffer(stand_in.is_some());
            match stand_in {
                Some((i, _)) => p.stand_ins.copy_in(&self.device, queue, i, &back, (graphics, behind)).map(drop),
                None => queue.wait_for(graphics, behind),
            }
        });
        composed.shot.into_iter().for_each(|shot| shots::sent(self, shot));
        composed.snap.into_iter().for_each(|snap| shown_snaps::sent(self, snap, By::Title));
        after_it.map(|()| (behind, composed.given))
    }

    unsafe fn lays_middle(
        &self,
        copy: &HostList,
        (target, rest): (&ID3D12Resource, D3D12_RESOURCE_STATES),
        (layout, format): (crate::presentation::display::Layout, DXGI_FORMAT),
        (shown, over, guides): Image<'_>,
        (whole, kept): (Whole, Option<&KeptPicture>),
    ) -> Composed {
        let list = &copy.list;
        let over = laid(over);
        crate::diag::card_time::open_engine_list_timing(list, false, "layer: the present's copy");
        crate::diag::card_time::is_of_the_middle(list);
        let drawn = (&shown.texture, viewed(shown).unwrap_or(format));
        let warped = framewarp::record_middle(self, copy, shown, guides);
        let scene = warped.as_ref().map_or(drawn, |warped| (&warped.texture, warped.format));
        let whole = Whole { copied: whole.copied && scene.1 == drawn.1, ..whole };
        let (mut read, mut unread) = bracket(shown, if whole.copied { ACCESS_COPY_SOURCE } else { ACCESS_SHADER_RESOURCE });
        for (plane, _) in &over {
            bracket_into(plane, ACCESS_SHADER_RESOURCE, &mut read, &mut unread);
        }
        let mut state = rest;
        let mut to = |next| {
            if state != next {
                unsafe { list.ResourceBarrier(&[transition(target, state, next)]) };
                state = next;
            }
        };
        record_textures(list, &read);
        if whole.copied {
            to(D3D12_RESOURCE_STATE_COPY_DEST);
            unsafe { list.CopyResource(target, scene.0) };
        }
        if !whole.copied || !over.is_empty() {
            to(D3D12_RESOURCE_STATE_RENDER_TARGET);
            self.lay_planes(list, target, (&layout, format), scene, &over, whole);
        }
        let through_streamline = streamline::live();
        if through_streamline && whole.lit.is_none() && streamline::bare_wanted() {
            let copied = streamline::copy_for_the_middle();
            let interface = |ui: &ID3D12Resource, viewed| {
                over.iter().fold(false, |any, (plane, format)| {
                    planes::record(self, list, ui, &layout, viewed, &plane.texture, *format, true) || any
                })
            };
            let (whole, filter, panel) = (whole.copied, whole.filter, crate::overlay::shown());
            streamline::draw_bare(self, copy, &layout, format, scene.0, scene.1, filter, whole, over.is_empty(), copied, panel, interface);
        }
        if let Some(kept) = kept {
            to(D3D12_RESOURCE_STATE_COPY_SOURCE);
            unsafe { kept.takes(list, target) };
        }
        let shot = shots::in_a_row(layout.buffers, format).then(|| {
            to(D3D12_RESOURCE_STATE_COPY_SOURCE);
            shots::record(&self.device, list, target, layout.picture)
        });
        let panel = crate::overlay::shown().then(|| {
            to(D3D12_RESOURCE_STATE_COPY_DEST);
            let [width, height] = layout.buffers;
            crate::overlay::record(self, list, target, format, width, height, false)
        });
        let snap = shown_snaps::due_in_the_middle().then(|| {
            to(D3D12_RESOURCE_STATE_COPY_SOURCE);
            shown_snaps::record(&self.device, list, target).map(shown_snaps::Snap::of_the_middle)
        });
        record_textures(list, &unread);
        to(rest);
        let given = match Runtime::at_work() {
            Runtime::Streamline => {
                let numbered = streamline::hands_over_the_middle(copy, layout.buffers, layout.picture, guides);
                numbered.map_or(Given::Nothing, Given::Numbered)
            }
            Runtime::Amd if fsrswap::hands_over_the_middle(list, layout.buffers, guides) => Given::Taken,
            Runtime::Amd | Runtime::Xess => Given::Nothing,
        };
        crate::diag::card_time::close_engine_list_timing(list);
        Composed { panel: panel.flatten(), shot: shot.flatten(), snap: snap.flatten(), given }
    }

    fn presents_middle(&self, p: &Presenter, queue: &PresentQueue, drawn: u64) -> Result<Reached, Stopped> {
        let chain = &p.swap_chain;
        let row = frame_file::shown_later(chain.raw.as_raw() as usize, true);
        let apart = {
            let _part = long_present::inside(Part::OneAtATime);
            one_at_a_time::before(false, Some((self.graphics().1, drawn)))
        };
        let (called, started) = (present_times::stamp(), load_stall::stamp());
        let answer = halfway::middle(queue, (self.graphics().1, drawn), row);
        apart.waits_too();
        chain.makes_room();
        let result = super::super::queue_lock::graphics::call(|| {
            let _part = long_present::inside(Part::Present);
            antilag::frame_type(true);
            unsafe { chain.present() }
        });
        drop(apart);
        let shown = presented(result);
        halfway::middle_presented(&answer, shown);
        load_stall::presented(started, true);
        if shown {
            if framewarp::moves_images() {
                framewarp::trace::shown("middle");
            }
            present_times::presented(&chain.raw, present_times::Picture::Middle, called);
        }
        dark_entry::presented(By::Title, shown);
        keep_alive::shown(By::Title);
        reached_windows(shown)
    }
}

fn reached_windows(shown: bool) -> Result<Reached, Stopped> {
    shown.then_some(Reached::Windows).ok_or(Stopped::NotTakenByWindows)
}

fn not_composed(e: &windows::core::Error) -> Stopped {
    said_once(e, "the image in the middle: not shown, its composition did not run");
    Stopped::NotTakenByTheCard
}

#[cfg(test)]
pub(in crate::host) mod tests;
