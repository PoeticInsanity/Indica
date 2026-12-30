// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port for IndicaFX guide inputs, frame-generation
// detail and picture flow (source stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive
// SHA-256 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Indica changes
// and tests are retained.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{Acquire, AcqRel, Relaxed}};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_FENCE_FLAG_NONE, D3D12_HEAP_FLAG_NONE, D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_DESC, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
    D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET,
    D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATES, ID3D12CommandAllocator, ID3D12Fence,
    ID3D12GraphicsCommandList, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R16G16B16A16_FLOAT};
use windows::core::Interface;

use crate::diag::long_present::{self, Part};
use crate::diag::long_send;
use crate::diag::present_times::Picture as Kind;
use crate::presentation::asked_again::{self, Rest};
use crate::presentation::display::Layout;
use crate::overlay::bench::drain::{self, Work};
use crate::overlay::latency;
use crate::presentation::keep_alive::By;
use crate::presentation::middle_image;
use crate::presentation::reflex::apart;
use crate::presentation::upscale::dlss::{Map, Params, succeeded};
use crate::host::{Host, HostList, SwapChain, one_at_a_time, transition};
use crate::host::frame_time::Origin;
use crate::host::own_queue::{Lane, Mark};
use crate::host::queue_lock::graphics::Turn;
use crate::device::object::This;
use crate::presentation::framegen::absence::{self, GiveUp, Refused, Why, refused};
use crate::presentation::framegen::losses;

mod by_the_mouse;
pub(super) mod cadence;
mod camera;
pub(super) mod card_pace;
pub(crate) mod detail;
pub(super) mod depth_before;
pub(super) mod edge_light;
mod every_mode;
mod fill;
mod first_call;
mod frame_hold;
mod fsr_compute;
mod kept;
mod late;
mod middle;
mod middle_lens;
mod motion_repair;
pub(super) mod pacer_timer;
mod pairs;
mod planes;
mod replacement;
#[cfg(test)]
pub(crate) mod replayed;
pub(super) mod still_light;
mod tries;
pub(super) mod uncovered;
mod under_menu;

pub(crate) use camera::Reset;
use camera::{Motion, Sample};
pub(crate) use camera::{M4, View, perspective, single};

pub(crate) use by_the_mouse::{WithTheMouse, follows_the_mouse};
pub(crate) use every_mode::stays as stays_at_a_change;
pub(crate) use frame_hold::append_present_history;
pub(crate) use fsr_compute::held_longer;
pub(super) use kept::{kept_mb, second as kept_second};
pub(crate) use middle::{
    fewest_with_the_middle, follows_the_middle, generated_once_held, generated_with_the_middle, lacks_room_for_the_middle, present_middle,
    scaled as scaled_to_the_middle, serves_the_middle,
};
pub(crate) use pairs::about_to_submit;
pub(crate) use replacement::{make_for, make_for_apart};

const NGX_FEATURE_FRAME_GENERATION: i32 = 11;

const MOST_GENERATED: u32 = 7;

pub const DYNAMIC: u32 = 255;

const DEFAULT_REFRESH: u32 = 120;

const INPUT_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;

const PICTURE_REST: D3D12_RESOURCE_STATES =
    D3D12_RESOURCE_STATES(D3D12_RESOURCE_STATE_COPY_SOURCE.0 | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0);

const OVER_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;

const FAILURES_TO_GIVE_UP: u32 = 8;

const FSR_MOST: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generator {
    Dlss,
    Fsr,
    Xess,
}

impl Generator {
    pub const BOTH: [Generator; 2] = [Generator::Dlss, Generator::Fsr];

    fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Generator::Dlss => "DLSS",
            Generator::Fsr => "FSR",
            Generator::Xess => "XeSS",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Generator::Dlss => "dlss",
            Generator::Fsr => "fsr",
            Generator::Xess => "xess",
        }
    }
}

static ASKED: AtomicU32 = AtomicU32::new(0);

static NGX_MOST: AtomicU32 = AtomicU32::new(0);

static ASKED_GENERATOR: AtomicU32 = AtomicU32::new(0);

static OFFERED: [OnceLock<Result<u32, Refused>>; 2] = [OnceLock::new(), OnceLock::new()];

static FSR_VERSIONS: OnceLock<Vec<crate::presentation::upscale::ffx::Offered>> = OnceLock::new();
static FSR_RUNS: Mutex<Option<crate::presentation::upscale::ffx::Offered>> = Mutex::new(None);

static GAVE_UP: [OnceLock<Refused>; 2] = [OnceLock::new(), OnceLock::new()];

const STALL_MS: u64 = 4_000;
const STALLS_TO_STOP: usize = 2;
const STALL_WINDOW: Duration = Duration::from_secs(60);

fn hang_fallback_of(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn hang_fallback_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = hang_fallback_of(std::env::var("COROQ_FG_HANG_FALLBACK").ok().as_deref());
        tracing::info!(
            on,
            "DLSS frame generation: off for the run after two card waits of {} s or more within {} s while it generates \
             (COROQ_FG_HANG_FALLBACK=0 keeps it on)",
            STALL_MS / 1000,
            STALL_WINDOW.as_secs()
        );
        on
    })
}

fn stall_stops(stalls: &mut VecDeque<Instant>, now: Instant) -> bool {
    while stalls.front().is_some_and(|&t| now.saturating_duration_since(t) > STALL_WINDOW) {
        stalls.pop_front();
    }
    stalls.push_back(now);
    stalls.len() >= STALLS_TO_STOP
}

pub(crate) fn card_waited(waited: Duration) {
    let ms = waited.as_millis() as u64;
    if ms < STALL_MS || running() != Some(Generator::Dlss) || GAVE_UP[Generator::Dlss.index()].get().is_some() || !hang_fallback_on() {
        return;
    }
    static STALLS: Mutex<VecDeque<Instant>> = Mutex::new(VecDeque::new());
    let stop = stall_stops(&mut held(&STALLS), Instant::now());
    tracing::warn!(ms, stop, "DLSS frame generation: the card did not answer for {ms} ms while it generated");
    if stop {
        give_up(
            Generator::Dlss,
            GiveUp::Failures,
            format_args!(
                "the card stopped answering while it generated ({ms} ms, twice within {} s); COROQ_FG_HANG_FALLBACK=0 keeps it on",
                STALL_WINDOW.as_secs()
            ),
        );
    }
}

const NO_UPSCALER: &str =
    "the layer does not answer the title's upscaler, and the frame's depth and motion vectors come from its dispatch";

const NO_CAMERA_HOOK: &str = "no hook for this build (the title's viewport records): no camera";

const HAGS_OFF_TEXT: &str = "hardware-accelerated GPU scheduling (HAGS) is off, and DLSS frame generation needs it: turn \
                             it on in Windows' settings (System, Display, Graphics, default graphics settings) and \
                             restart the PC; FSR frame generation does without it";
const HAGS_UNSUPPORTED_TEXT: &str = "this Windows or graphics driver has no hardware-accelerated GPU scheduling (HAGS), \
                                     which DLSS frame generation needs (Windows 10 2004 or newer and a WDDM 2.7 \
                                     driver); FSR frame generation does without it";

static HAGS_OFF: AtomicBool = AtomicBool::new(false);

pub fn why_not(generator: Generator) -> Option<Why> {
    if generator == Generator::Xess {
        return None;
    }
    let route = route_refusal(generator).map(|_| match generator {
        Generator::Dlss => Why {
            sl_result: crate::presentation::framegen::unlocker::route()
                .and_then(|r| r.streamline_code()),
            ..Why::of("route_failed")
        },
        Generator::Fsr | Generator::Xess => Why::of("route_blocks_fsr"),
    });
    absence::reason_of(
        generator == Generator::Dlss && HAGS_OFF.load(Relaxed),
        GAVE_UP[generator.index()].get().map(|r| r.why),
        route,
        OFFERED[generator.index()]
            .get()
            .map(|found| found.as_ref().map(|_| ()).map_err(|r| r.why)),
    )
}

fn can(generator: Generator) -> bool {
    generator != Generator::Xess
        && GAVE_UP[generator.index()].get().is_none()
        && route_refusal(generator).is_none()
        && matches!(OFFERED[generator.index()].get(), Some(Ok(_)))
}

fn route_refusal(generator: Generator) -> Option<String> {
    use crate::presentation::framegen::unlocker::{self, RouteState};
    match (generator, unlocker::route_state()) {
        (Generator::Dlss, RouteState::Failed) => Some(format!(
            "DLSS frame generation through Streamline was let go for this run: {}",
            unlocker::route().map_or_else(String::new, |r| r.reason)
        )),
        (Generator::Fsr, RouteState::Taken)
            if crate::presentation::framegen::streamline::handed() || crate::presentation::framegen::streamline::live() =>
        {
            Some(
                "FSR frame generation does not run in this start: DLSS frame generation through Streamline was asked \
                 for at the start and Streamline presents the pictures; choose FSR (or turn frame generation off) and \
                 restart"
                    .to_owned(),
            )
        }
        _ => None,
    }
}

pub fn offered_by(generator: Generator) -> Result<u32, String> {
    if generator == Generator::Xess {
        return Err(XESS_NOT_HERE.to_owned());
    }
    if let Some(gave_up) = GAVE_UP[generator.index()].get() {
        return Err(format!(
            "given up for the rest of the run: {}",
            gave_up.text
        ));
    }
    if let Some(why) = route_refusal(generator) {
        return Err(why);
    }
    match OFFERED[generator.index()].get() {
        Some(Ok(found)) => Ok(offer_now(generator, *found)),
        Some(Err(refused)) => Err(refused.text.clone()),
        None => Err(if crate::presentation::upscale::dlss::native_at_start() {
            NATIVE_AT_START
        } else {
            NO_UPSCALER
        }
        .to_owned()),
    }
}

fn offer_now(generator: Generator, found: u32) -> u32 {
    match generator {
        Generator::Dlss if crate::presentation::framegen::streamline::handed() => {
            crate::presentation::framegen::unlocker::route_most()
        }
        Generator::Dlss if NOT_LIFTED.load(Relaxed) => found.min(own_count()),
        _ => found,
    }
}

static NOT_LIFTED: AtomicBool = AtomicBool::new(false);

fn own_count() -> u32 {
    NGX_MOST.load(Relaxed).max(1)
}

fn back_to_its_own_count(generator: Generator, each: u32, why: &str) -> bool {
    static ON: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var("COROQ_MFG_UNLOCKER_BACK_TO_2X").map_or(true, |v| v.trim() != "0"));
    let own = own_count();
    let lifted = generator == Generator::Dlss && !crate::presentation::framegen::streamline::handed() && each > own;
    if !lifted || !*ON || NOT_LIFTED.swap(true, Relaxed) {
        return false;
    }
    tracing::error!(
        "DLSS frame generation: {FAILURES_TO_GIVE_UP} generations of {each} pictures failed in a row, the last: {why}; \
         {}x for the rest of the run, as if {} had not lifted the limit of the library in use \
         (COROQ_MFG_UNLOCKER_BACK_TO_2X=0 turns DLSS frame generation off instead)",
        own + 1,
        crate::presentation::framegen::unlocker::name()
    );
    true
}

const NATIVE_AT_START: &str = "the upscaler was off at the start and frame generation was not asked for: frame \
                               generation asked for now is taken at the next start, where DLSS Quality (the title's \
                               own render size) answers the title's upscaler for its depth and motion vectors";

const XESS_NOT_HERE: &str = "XeSS frame generation runs behind its own swap chain, not the layer's";

pub fn prepared() -> bool {
    OFFERED.iter().all(|found| found.get().is_some())
}

pub fn engine_choice() -> Option<Generator> {
    Generator::BOTH.into_iter().find(|&g| can(g))
}

fn chosen() -> Generator {
    let asked = ASKED_GENERATOR.load(Relaxed);
    let without = asked == 1
        && crate::host::host().is_some()
        && matches!(super::offer::tier().word(), "rtx20" | "rtx30" | "nvidia");
    let chosen = chosen_of(asked, can(Generator::Dlss), can(Generator::Fsr), without && fsr_in_place());
    if asked == 1 && chosen == Generator::Fsr {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::info!(
                "frame generation: DLSS asked, which NVIDIA offers on RTX 40 and 50 only and the unofficial route \
                 does not give in this run: FSR generates in its place (COROQ_FG_RTX2030_FSR=0 keeps DLSS's choice)"
            )
        });
    }
    chosen
}

pub fn by_itself() -> Generator {
    chosen_of(0, can(Generator::Dlss), can(Generator::Fsr), false)
}

fn chosen_of(asked: u32, dlss: bool, fsr: bool, in_place: bool) -> Generator {
    match asked {
        1 if in_place && !dlss && fsr => Generator::Fsr,
        1 => Generator::Dlss,
        2 => Generator::Fsr,
        _ if !dlss && fsr => Generator::Fsr,
        _ => Generator::Dlss,
    }
}

fn fsr_in_place() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| fsr_in_place_by(std::env::var("COROQ_FG_RTX2030_FSR").ok().as_deref()))
}

fn fsr_in_place_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub fn offered() -> Result<(Generator, u32), String> {
    let generator = chosen();
    offered_by(generator).map(|most| (generator, most)).map_err(|why| {
        if ASKED_GENERATOR.load(Relaxed) == 0 {
            let fsr = offered_by(Generator::Fsr).err().unwrap_or_default();
            format!("DLSS: {why}; FSR: {fsr}")
        } else {
            format!("{}: {why}", generator.name())
        }
    })
}

pub fn ask(count: u32) -> u32 {
    let before = ASKED.swap(if count == DYNAMIC { DYNAMIC } else { count.min(MOST_GENERATED) }, Relaxed);
    if count == 0 {
        crate::presentation::framegen::automatic::let_go();
    } else if before == 0 {
        losses::turned_on();
    }
    wanted_of(asked()).1
}

pub fn requested() -> bool {
    asked() != 0
}

pub fn requested_now() -> bool {
    requested() && !crate::presentation::framegen::world_first::holding()
}

pub(crate) fn may_generate() -> bool {
    requested() || !crate::presentation::upscale::dlss::native_at_start()
}

pub fn will_generate() -> bool {
    wanted_of(asked()).1 > 0 || awaited_of(asked(), prepared(), crate::presentation::upscale::dlss::start::expected())
}

pub(crate) fn will_generate_now() -> bool {
    will_generate() && !crate::presentation::framegen::world_first::holding()
}

pub(crate) fn paused_by_the_settings() -> bool {
    requested() && chosen() == Generator::Dlss && crate::presentation::framegen::streamline::settings_paused()
}

pub(crate) fn rests_under_the_settings() -> bool {
    PASSED_THROUGH.load(Relaxed) && paused_by_the_settings()
}

pub(crate) fn held_off() -> bool {
    requested() && crate::presentation::framegen::automatic::holding()
}

#[cfg(test)]
pub(crate) fn presented_for_test() -> u64 {
    PRESENTED.load(Relaxed)
}

#[cfg(test)]
pub(crate) fn given_a_picture_for_test(size: [u32; 2], guides: impl FnOnce(D3D12_RESOURCE_STATES) -> [ID3D12Resource; 2]) {
    static COPIES: OnceLock<Arc<InputCopies>> = OnceLock::new();
    let copies = COPIES.get_or_init(|| copies_for_test(1, guides(INPUT_REST)));
    let aspect = size[0] as f32 / size[1] as f32;
    let camera = Camera { matrix: camera::IDENTITY, near: 0.1, far: 1000.0, fov_degrees: 1f32.to_degrees(), aspect };
    *held(&SUBMITTED) = Some(Some(Inputs { camera: Some(camera), ..inputs_for_test(copies.clone(), size, 0) }));
}

#[cfg(test)]
pub(crate) fn asked_for_test(generator: Generator, each: u32) {
    let _ = OFFERED[generator.index()].set(Ok(each));
    ask_generator(Some(generator.index() as u32 + 1));
    ask(each);
}

fn awaited_of(asked: u32, prepared: bool, dlss_starts: bool) -> bool {
    asked != 0 && !prepared && dlss_starts
}

pub fn dynamic() -> bool {
    asked() == DYNAMIC
}

pub fn ngx_most() -> u32 {
    NGX_MOST.load(Relaxed)
}

pub(super) fn picked() -> super::swap_maker::Picked {
    use super::swap_maker::Picked;
    match ASKED_GENERATOR.load(Relaxed) {
        1 => Picked::Dlss,
        2 => Picked::Fsr,
        _ => Picked::Auto,
    }
}

pub fn ask_generator(which: Option<u32>) {
    ASKED_GENERATOR.store(
        match which {
            Some(n @ (1 | 2)) => n,
            _ => 0,
        },
        Relaxed,
    );
    losses::picked(super::swap_maker::picked_now());
}

pub fn status() -> String {
    let asked = asked();
    if asked == 0 {
        return String::new();
    }
    if crate::presentation::framegen::automatic::holding() {
        return format!(
            "Suspended by the automatic mode: the title's own rate stays under {:.0} fps; asked again at {:.0} fps or \
             more with room on the card.",
            crate::presentation::framegen::automatic::SUSPEND_UNDER_FPS,
            crate::presentation::framegen::automatic::REARM_FROM_FPS
        );
    }
    if crate::presentation::framegen::world_first::holding() {
        return "Held until the world has been drawn for as long as COROQ_GENERATOR_WORLD_S says.".to_owned();
    }
    if crate::presentation::framegen::world_first::after_loading() {
        return "Held after a loading screen, for as long as COROQ_GENERATOR_WORLD_S says.".to_owned();
    }
    use crate::presentation::upscale::dlss;
    if !prepared() && dlss::native_at_start() {
        return "Taken at the next start: with the upscaler off, DLSS Quality (the title's own render size, two thirds) \
                then answers the title's upscaler, whose pass gives frame generation the frame's depth and motion vectors."
            .to_owned();
    }
    if crate::presentation::framegen::xefg::asked() && dlss::on() {
        return crate::presentation::framegen::xefg::status();
    }
    let (generator, most) = match offered() {
        Ok(found) => found,
        Err(why) => return format!("Not there: {why}."),
    };
    if !dlss::on() {
        return if dlss::asks_for_frame_generation() {
            "Upscaler off: DLSS Quality (the title's own render size, else FSR) answers the title's upscaler for frame \
             generation's depth and motion vectors, from the title's frame reset."
                .to_owned()
        } else {
            "Needs the layer's upscaler (DLSS or FSR) on.".to_owned()
        };
    }
    if generator == Generator::Fsr && crate::presentation::framegen::fsrswap::taken() {
        return crate::presentation::framegen::fsrswap::status(&fsr_version());
    }
    let dynamic = asked == DYNAMIC;
    let ceiling = if dynamic { most } else { asked.min(most) };
    let count = generated_each();
    let by = match generator {
        Generator::Dlss | Generator::Xess => String::new(),
        Generator::Fsr => format!(", by {}", fsr_version()),
    };
    let mut said = if (running(), CEILING.load(Relaxed), DYNAMIC_RUNNING.load(Relaxed)) != (Some(generator), ceiling, dynamic) {
        format!("{}: taken at the title's next present.", generator.name())
    } else if dynamic {
        format!("{} generates {count} to each frame ({}x; dynamic, up to {}x){by}.", generator.name(), count + 1, ceiling + 1)
    } else {
        format!("{} generates {count} to each frame ({}x){by}.", generator.name(), count + 1)
    };
    if !dynamic && asked > most {
        said.push_str(&format!(" Its most is {}x.", most + 1));
    }
    if dlss::for_frame_generation() {
        said.push_str(if dlss::upscaler() == dlss::FSR {
            " Upscaler off: FSR Quality, at the title's own render size, for its inputs."
        } else {
            " Upscaler off: DLSS Quality, at the title's own render size, for its inputs."
        });
    }
    said
}

fn fsr_version() -> String {
    fsr_served().map_or_else(
        || "?".to_owned(),
        |s| format!("{}{}", s.version, if s.running { "" } else { " (offered)" }),
    )
}

pub fn fsr_served() -> Option<crate::presentation::upscale::ffx::Served> {
    if let Some(running) = held(&FSR_RUNS).as_ref() {
        return Some(running.served(true));
    }
    FSR_VERSIONS.get().and_then(|v| crate::presentation::upscale::ffx::selected(v)).map(|o| o.served(false))
}

pub fn fsr_versions() -> Vec<String> {
    FSR_VERSIONS.get().map(|v| v.iter().map(|o| o.name.clone()).collect()).unwrap_or_default()
}

fn asked() -> u32 {
    if losses::paused() { 0 } else { ASKED.load(Relaxed) }
}

pub fn paused_after_losses() -> bool {
    losses::paused() && ASKED.load(Relaxed) != 0
}

pub fn asked_each() -> u32 {
    asked_each_of(asked())
}

fn asked_each_of(asked: u32) -> u32 {
    match asked {
        DYNAMIC => 1,
        n => n.min(MOST_GENERATED),
    }
}

pub(crate) fn each_once_asked() -> u32 {
    let each = asked_each();
    offered().map_or(each, |(_, most)| each.min(most.max(1)))
}

pub fn given_each() -> u32 {
    given_each_of(asked_now(), most_there())
}

fn given_each_of(asked: u32, most: Option<u32>) -> u32 {
    asked_each_of(asked).min(most.unwrap_or(MOST_GENERATED))
}

fn most_there() -> Option<u32> {
    use crate::presentation::{framegen::xefg, upscale::dlss};
    if xefg::first().is_some() {
        return xefg::offered();
    }
    let generator = chosen();
    match OFFERED[generator.index()].get() {
        Some(Ok(found)) if can(generator) => Some(offer_now(generator, *found)),
        None if !dlss::native_at_start() => None,
        _ => Some(0),
    }
}

pub fn request() -> (&'static str, u32) {
    let provider = if super::xefg::asked() {
        "xess"
    } else {
        match ASKED_GENERATOR.load(Relaxed) {
            1 => "dlss",
            2 => "fsr",
            _ => "auto",
        }
    };
    (provider, asked())
}

fn asked_now() -> u32 {
    use crate::presentation::framegen::{automatic, world_first};
    if automatic::holding() || world_first::holding() { 0 } else { asked() }
}

pub(crate) fn asked_for_streamline() -> (Generator, u32) {
    let count = match asked_now() {
        DYNAMIC => match wanted() {
            (_, most, true) if most > 0 => most,
            _ => MOST_GENERATED,
        },
        count => count,
    };
    (chosen(), count)
}

pub(crate) fn fsr_asked() -> bool {
    chosen() == Generator::Fsr && can(Generator::Fsr) && asked_now() > 0
}

pub(crate) fn generated_by_swap_chain(each: u32) {
    publish_generated(Generator::Fsr, each);
    RUNNING.store(if each > 0 { Generator::Fsr.index() as u32 + 1 } else { 0 }, Relaxed);
}

pub(crate) fn report_start(upscaling: bool) {
    let count = asked();
    if count == 0 {
        return;
    }
    match offered() {
        Err(why) => tracing::warn!("graphics: frame_generation not applied: {why}"),
        Ok(_) if !upscaling => {
            tracing::warn!("graphics: frame_generation not applied: needs DLSS or FSR to answer the title's upscaler")
        }
        Ok((generator, most)) if count != DYNAMIC && count > most => {
            tracing::warn!("graphics: frame_generation={}x not applied: {} supports up to {}x",
                count + 1, generator.name(), most + 1);
        }
        _ => {}
    }
}

fn wanted() -> (Generator, u32, bool) {
    wanted_of(asked_now())
}

pub(crate) fn waits_for_the_settings_menu() -> bool {
    waits_of(crate::presentation::framegen::streamline::settings_paused(), running(), wanted())
}

fn waits_of(paused: bool, running: Option<Generator>, (generator, each, _): (Generator, u32, bool)) -> bool {
    paused && matches!(running, None | Some(Generator::Dlss)) && generator == Generator::Dlss && each > 0
}

fn wanted_of(asked: u32) -> (Generator, u32, bool) {
    let generator = chosen();
    let asked = if generator == Generator::Fsr && crate::presentation::framegen::fsrswap::taken() { 0 } else { asked };
    match OFFERED[generator.index()].get() {
        Some(Ok(found)) if can(generator) && asked == DYNAMIC => {
            let most = offer_now(generator, *found);
            let route = crate::presentation::framegen::streamline::handed();
            let own = if route { 1 } else { own_count() };
            let unlocked = generator == Generator::Dlss && (route || crate::presentation::framegen::unlocker::lifts(own));
            (generator, if unlocked { own.min(most) } else { most }, true)
        }
        Some(Ok(found)) if can(generator) => (generator, asked.min(offer_now(generator, *found)), false),
        _ => (generator, 0, false),
    }
}

static GENERATED_EACH: AtomicU32 = AtomicU32::new(0);
static RESERVED_EACH: AtomicU32 = AtomicU32::new(0);
static CEILING: AtomicU32 = AtomicU32::new(0);
static DYNAMIC_RUNNING: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicU32 = AtomicU32::new(0);

pub fn generated_each() -> u32 {
    GENERATED_EACH.load(Relaxed)
}

pub(crate) fn fewer_than_chosen() -> Option<[u32; 2]> {
    let (chosen, each) = (CEILING.load(Relaxed), generated_each());
    let fewer = middle::follows_the_middle() && !DYNAMIC_RUNNING.load(Relaxed) && 0 < each && each < chosen;
    fewer.then_some([each, chosen])
}

fn publish_generated(by: Generator, each: u32) {
    GENERATED_EACH.store(each, Relaxed);
    losses::generates((each != 0).then_some(by));
    if each != 0 {
        RESERVED_EACH.store(each, Relaxed);
    }
}

pub(crate) fn reserved_each() -> u32 {
    if requested() && crate::presentation::upscale::dlss::on() { RESERVED_EACH.load(Relaxed) } else { 0 }
}

pub(crate) fn reserve_nothing() {
    RESERVED_EACH.store(0, Relaxed);
}

static PASSED_THROUGH: AtomicBool = AtomicBool::new(false);

pub(crate) fn pacing_extras() -> u32 {
    let own = CEILING.load(Relaxed) != 0;
    if !requested() || (own && PASSED_THROUGH.load(Relaxed)) {
        return 0;
    }
    let set = generated_each();
    if own || !confirmed_pacing() {
        return set;
    }
    shown_extras(set, crate::presentation::framegen::confirmed::generated_per_frame())
}

pub(crate) fn set_to_generate() -> bool {
    set_to_generate_with(requested(), CEILING.load(Relaxed) != 0, PASSED_THROUGH.load(Relaxed), generated_each())
}

fn set_to_generate_with(requested: bool, own: bool, passed_through: bool, set: u32) -> bool {
    requested && set > 0 && !(own && passed_through)
}

pub(super) fn left_the_last_alone() -> Option<bool> {
    (CEILING.load(Relaxed) != 0).then(|| PASSED_THROUGH.load(Relaxed))
}

fn confirmed_pacing() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::var("COROQ_FPS_CAP_CONFIRMED")
            .ok()
            .is_none_or(|v| v.trim() != "0")
    });
    *ON
}

fn shown_extras(set: u32, confirmed: Option<f32>) -> u32 {
    confirmed.map_or(set, |mean| (mean.max(0.0).round() as u32).min(set))
}

pub fn running() -> Option<Generator> {
    running_of(RUNNING.load(Relaxed))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Applied {
    pub generator: Generator,
    pub asked: u32,
    pub most: u32,
    pub set: u32,
    pub fewer: bool,
    pub confirmed: Option<f32>,
}

pub fn applied() -> Option<Applied> {
    let generator = running()?;
    let asked = asked_now();
    if asked == 0 || asked == DYNAMIC || DYNAMIC_RUNNING.load(Relaxed) {
        return None;
    }
    let most = match generator {
        Generator::Xess => crate::presentation::framegen::xefg::offered().unwrap_or(0),
        g => offered_by(g).unwrap_or(0),
    };
    let behind = generator == Generator::Xess || crate::presentation::framegen::streamline::live();
    Some(Applied {
        generator,
        asked,
        most,
        set: generated_each(),
        fewer: fewer_than_chosen().is_some(),
        confirmed: if behind { crate::presentation::framegen::confirmed::generated_per_frame() } else { None },
    })
}

fn running_of(value: u32) -> Option<Generator> {
    [Generator::Dlss, Generator::Fsr, Generator::Xess].into_iter().find(|g| g.index() as u32 + 1 == value)
}

pub(crate) fn through_xess(each: u32) {
    publish_generated(Generator::Xess, each);
    RUNNING.store(if each > 0 { Generator::Xess.index() as u32 + 1 } else { 0 }, Relaxed);
}

pub(crate) fn through_route(each: u32) {
    publish_generated(Generator::Dlss, each);
    RUNNING.store(if each > 0 { Generator::Dlss.index() as u32 + 1 } else { 0 }, Relaxed);
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub matrix: [[f32; 4]; 4],
    pub near: f32,
    pub far: f32,
    pub fov_degrees: f32,
    pub aspect: f32,
}

static CAMERA_SOURCE: OnceLock<fn() -> Option<Camera>> = OnceLock::new();

pub fn set_camera_source(source: fn() -> Option<Camera>) {
    let _ = CAMERA_SOURCE.set(source);
}

pub(crate) fn camera_known() -> bool {
    CAMERA_SOURCE.get().is_some()
}

pub(crate) fn camera_now() -> Option<Camera> {
    CAMERA_SOURCE.get().and_then(|read| read())
}

pub fn prepare() -> Vec<String> {
    let mut lines = Vec::new();
    for generator in Generator::BOTH {
        let found = OFFERED[generator.index()]
            .get_or_init(|| match generator {
                Generator::Dlss => available_dlss(),
                Generator::Fsr => available_fsr(),
                Generator::Xess => Err(refused(Why::of("not_asked"), XESS_NOT_HERE)),
            })
            .clone();
        let name = generator.name();
        lines.push(match found {
            Ok(most) => format!(
                "frame generation by {name} available: at most {most} generated to each frame of the title ({}x){}; \
                 the menu's multipliers it takes: {}",
                most + 1,
                match generator {
                    Generator::Dlss if through_streamline_natively() => format!(
                        "; through Streamline, up to {}x as it says of the card (it said {})",
                        crate::presentation::framegen::unlocker::route_ceiling() + 1,
                        crate::presentation::framegen::unlocker::route_said()
                            .map_or_else(|| "nothing yet".to_owned(), |n| n.to_string())
                    ),
                    Generator::Dlss if crate::presentation::framegen::streamline::handed() => format!(
                        "; through Streamline on an RTX 20 or 30 with {} (unofficial, experimental), up \
                         to {}x as Streamline says of the card (it said {}; COROQ_DLSS_ROUTE_MFG)",
                        crate::presentation::framegen::unlocker::name(),
                        crate::presentation::framegen::unlocker::route_ceiling() + 1,
                        crate::presentation::framegen::unlocker::route_said()
                            .map_or_else(|| "nothing yet".to_owned(), |n| n.to_string())
                    ),
                    Generator::Dlss if crate::presentation::framegen::unlocker::lifts(own_count()) => format!(
                        "; NGX's DLSSG.MultiFrameCountMax {}, lifted to {} by {} (unofficial)",
                        NGX_MOST.load(Relaxed),
                        crate::presentation::framegen::unlocker::ceiling(),
                        crate::presentation::framegen::unlocker::name()
                    ),
                    Generator::Dlss => format!("; NGX's DLSSG.MultiFrameCountMax {}", NGX_MOST.load(Relaxed)),
                    Generator::Fsr => format!("; versions {}", fsr_versions().join(", ")),
                    Generator::Xess => String::new(),
                },
                crate::presentation::framegen::offer::Multiplier::ALL
                    .into_iter()
                    .filter(|m| crate::presentation::framegen::offer::accepts(generator, *m).is_ok())
                    .map(|m| m.word())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Err(refused) => format!("frame generation by {name} not there: {}", refused.text),
        });
    }
    let ((generator, start, dynamic), asked) = (wanted(), asked());
    let name = generator.name();
    lines.push(format!(
        "frame generation {}; changed in the layer's menu, made at the first present it is on for",
        match start {
            0 => "off at the start".to_owned(),
            n if dynamic => format!("by {name} at the start, dynamic: 1 to {n} generated to each frame (2x to {}x)", n + 1),
            n if n < asked => format!("by {name} at the start, {n} generated to each frame ({}x; asked {}x)", n + 1, asked + 1),
            n => format!("by {name} at the start, {n} generated to each frame ({}x)", n + 1),
        },
    ));
    lines
}

fn through_streamline_natively() -> bool {
    crate::presentation::framegen::streamline::handed() && crate::presentation::framegen::unlocker::route_native()
}

fn available_dlss() -> Result<u32, Refused> {
    let ngx = crate::presentation::upscale::dlss::ngx().ok_or_else(ngx_not_ready)?;
    if CAMERA_SOURCE.get().is_none() {
        return Err(no_camera_hook());
    }
    if let Some(refused) = hags_refusal(crate::platform::hags()) {
        HAGS_OFF.store(true, Relaxed);
        return Err(refused);
    }
    if !crate::presentation::framegen::streamline::handed() {
        return offered_by_ngx(ngx);
    }
    let through = crate::presentation::framegen::streamline::route_offer();
    if through_streamline_natively() { offered_by_ngx(ngx).or(Ok(through)) } else { Ok(through) }
}

fn offered_by_ngx(ngx: &crate::presentation::upscale::dlss::Ngx) -> Result<u32, Refused> {
    let _held = crate::presentation::upscale::dlss::lock();
    let mut caps = std::ptr::null_mut();
    let result = unsafe { (ngx.capability)(&mut caps) };
    if !succeeded(result) || caps.is_null() {
        return Err(ngx_no_capabilities(result));
    }
    let map = Map { params: caps, layout: ngx.layout };
    let available = map.get_i32(c"FrameGeneration.Available");
    let old_driver = map.get_i32(c"FrameGeneration.NeedsUpdatedDriver");
    let init_result = map.get_i32(c"FrameGeneration.FeatureInitResult");
    let driver = (map.get_u32(c"FrameGeneration.MinDriverVersionMajor"), map.get_u32(c"FrameGeneration.MinDriverVersionMinor"));
    let most = map.get_u32(c"DLSSG.MultiFrameCountMax");
    NGX_MOST.store(most.unwrap_or(0), Relaxed);
    unsafe { (ngx.destroy)(caps) };
    if let Some(refused) = capability_refusal(old_driver, available, init_result, driver) {
        return Err(refused);
    }
    Ok(crate::presentation::framegen::unlocker::lifted(most.unwrap_or(1)).clamp(1, MOST_GENERATED))
}

fn available_fsr() -> Result<u32, Refused> {
    crate::presentation::upscale::ffx::prepare().map_err(|why| ffx_missing(&why))?;
    if CAMERA_SOURCE.get().is_none() {
        return Err(no_camera_hook());
    }
    let versions = crate::presentation::upscale::ffx::versions(crate::presentation::upscale::ffx::CREATE_FRAMEGENERATION);
    if versions.is_empty() {
        return Err(ffx_no_framegen());
    }
    let _ = FSR_VERSIONS.set(versions);
    Ok(FSR_MOST)
}

fn ngx_not_ready() -> Refused {
    refused(
        Why::of("ngx_not_ready"),
        "NGX is not ready (DLSS's line says why)",
    )
}

fn no_camera_hook() -> Refused {
    refused(Why::of("no_camera_hook"), NO_CAMERA_HOOK)
}

fn hags_refusal(hags: Option<crate::platform::Hags>) -> Option<Refused> {
    let hags = hags.filter(|h| !h.enabled)?;
    Some(refused(
        Why::of("hags_off"),
        if hags.supported {
            HAGS_OFF_TEXT
        } else {
            HAGS_UNSUPPORTED_TEXT
        },
    ))
}

fn ngx_no_capabilities(result: u32) -> Refused {
    refused(
        Why {
            ngx_result: Some(result),
            ..Why::of("ngx_no_capabilities")
        },
        format!("NGX gave no capability parameters ({result:#x})"),
    )
}

fn capability_refusal(
    old_driver: Option<i32>,
    available: Option<i32>,
    init_result: Option<i32>,
    driver: (Option<u32>, Option<u32>),
) -> Option<Refused> {
    if old_driver.is_some_and(|v| v != 0) {
        return Some(refused(
            Why::of("driver_too_old"),
            format!(
                "frame generation needs a newer driver (at least {:?}.{:?})",
                driver.0, driver.1
            ),
        ));
    }
    if available != Some(1) {
        return Some(refused(
            Why {
                init_result,
                ..Why::of("ngx_unavailable")
            },
            format!(
                "frame generation is not available (FrameGeneration.Available {available:?}, \
                 FeatureInitResult {init_result:?}; the model nvngx_dlssg.dll is looked for in \
                 the model folder COROQ_DLSS_PATH)"
            ),
        ));
    }
    None
}

fn ffx_missing(why: &str) -> Refused {
    refused(
        Why::of("ffx_missing"),
        format!("AMD's FidelityFX runtime is not there: {why}"),
    )
}

fn ffx_no_framegen() -> Refused {
    refused(
        Why::of("ffx_no_framegen"),
        "AMD's FidelityFX runtime offers no frame generation on this card",
    )
}

pub(crate) struct Dispatched {
    pub depth: This,
    pub vectors: This,
    pub render: [u32; 2],
    pub upscale: [u32; 2],
    pub vectors_scale: [f32; 2],
    pub jitter: [f32; 2],
    pub reset: bool,
    pub planes: [f32; 2],
    pub fov: f32,
    pub depth_inverted: bool,
    pub vectors_jittered: bool,
    pub vectors_at_output: bool,
}

pub(crate) struct InputCopies {
    id: u64,
    depth: ID3D12Resource,
    vectors: ID3D12Resource,
    made_for: [(u64, u32, i32); 2],
    repair: OnceLock<Option<motion_repair::Scratch>>,
    before: OnceLock<Option<depth_before::Scratch>>,
    read_by: Mutex<Option<(ID3D12Fence, u64)>>,
}

#[derive(Clone)]
struct Inputs {
    copies: Arc<InputCopies>,
    render: [u32; 2],
    vectors_size: [u32; 2],
    vectors_scale: [f32; 2],
    jitter: [f32; 2],
    reset: bool,
    planes: [f32; 2],
    fov: f32,
    depth_inverted: bool,
    vectors_jittered: bool,
    vectors_at_output: bool,
    camera: Option<Camera>,
    warp_input: Option<crate::presentation::framewarp::Read>,
    serial: u64,
    nr_epoch: u64,
}

static COPIES: Mutex<pairs::Pairs> = Mutex::new(pairs::Pairs::NONE);

type PendingInputs = Vec<(usize, Option<Inputs>)>;
static PENDING: Mutex<PendingInputs> = Mutex::new(Vec::new());
static PENDING_ANY: AtomicBool = AtomicBool::new(false);

static INPUT_EPOCH: AtomicU64 = AtomicU64::new(0);

static SUBMITTED: Mutex<Option<Option<Inputs>>> = Mutex::new(None);
static SUBMITTED_FOR_NR: Mutex<Option<Option<Inputs>>> = Mutex::new(None);

fn take_submitted() -> Option<Inputs> {
    held(&SUBMITTED).take().flatten()
}

fn epoch_inputs_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FG_STALE_INPUTS").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation: inputs recorded before frame generation went off or the window changed size are {} \
             (COROQ_FG_STALE_INPUTS)",
            if on { "dropped, and a missed upscale starts the next frame's history anew" } else { "kept" }
        );
        on
    })
}

fn current_epoch(captured: u64) -> bool {
    !epoch_inputs_on() || INPUT_EPOCH.load(Acquire) == captured
}

static GENERATED: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static PRESENTED: AtomicU64 = AtomicU64::new(0);
static TITLE_FRAMES: AtomicU64 = AtomicU64::new(0);
static FAILED: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static NO_INPUTS: AtomicU64 = AtomicU64::new(0);
static NO_CAMERA: AtomicU64 = AtomicU64::new(0);
static STEPPED_ASIDE: AtomicU64 = AtomicU64::new(0);
static MAKING_AHEAD: AtomicU64 = AtomicU64::new(0);
static RESETS: AtomicU64 = AtomicU64::new(0);
static LATE: AtomicU64 = AtomicU64::new(0);
static MADE_WAIT_US: AtomicU64 = AtomicU64::new(0);
static MADE_WAITS: AtomicU64 = AtomicU64::new(0);
static OVERDUE: AtomicU64 = AtomicU64::new(0);

fn resize_reset_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FG_RESIZE_RESET").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation: a frame whose render, motion vector or output size differs from the last one given {} \
             (COROQ_FG_RESIZE_RESET)",
            if on { "starts the generation's history anew" } else { "keeps the history" }
        );
        on
    })
}

pub(crate) fn sizes_changed(last: &mut Option<[[u32; 2]; 3]>, now: [[u32; 2]; 3]) -> bool {
    let before = last.replace(now);
    resize_reset_on() && before.is_some_and(|b| b != now)
}

fn steady_interval_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FG_STEADY_INTERVAL").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation: the title's frame interval paced by is {} (COROQ_FG_STEADY_INTERVAL)",
            if on { "three quarters the running one and a quarter the last step" } else { "half the running one and half the last step" }
        );
        on
    })
}

pub(super) fn steadied(running: Duration, step: Duration) -> Duration {
    if steady_interval_on() { (running * 3 + step) / 4 } else { (running + step) / 2 }
}

fn over_picture_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FG_OVER_PICTURE").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation: the list that reads the title's picture is sent {} (COROQ_FG_OVER_PICTURE)",
            if on { "behind the card's work still in flight on the other queues" } else { "as the other lists of ours" }
        );
        on
    })
}

fn reset_shows_kept() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FG_RESET_KEPT").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation: a reset frame shows {} (COROQ_FG_RESET_KEPT)",
            if on { "the title's own picture" } else { "the generated pictures" }
        );
        on
    })
}

fn made_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var("COROQ_FG_PACE_MADE").is_ok_and(|v| v.trim() == "0");
        tracing::info!(
            on,
            "frame generation pace: each series from when the card has made its first picture (waited 3/4 of a step \
             at most), a generated picture woken past its time by half a step let go (COROQ_FG_PACE_MADE=0: from \
             the title's present, as before)"
        );
        on
    })
}

fn made_start(fence: &ID3D12Fence, value: u64, now: Instant, step: Duration) -> Instant {
    let most = step * 3 / 4;
    loop {
        if unsafe { fence.GetCompletedValue() } >= value || now.elapsed() >= most {
            break;
        }
        std::thread::sleep(Duration::from_micros(500));
    }
    let waited = now.elapsed().min(most);
    MADE_WAIT_US.fetch_add(waited.as_micros() as u64, Relaxed);
    let n = MADE_WAITS.fetch_add(1, Relaxed) + 1;
    if n.is_multiple_of(600) {
        tracing::info!(
            mean_wait_ms = format_args!("{:.2}", MADE_WAIT_US.swap(0, Relaxed) as f64 / 600_000.0),
            overdue = OVERDUE.load(Relaxed),
            "frame generation pace: the mean wait for a series' first picture over the last 600, the generated pictures \
             let go overdue (since the start)"
        );
    }
    now + waited
}

fn normalized_mv_scale(pixels: [f32; 2], extent: [u32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| {
        let scale = pixels[i];
        (if scale == 0.0 { 1.0 } else { scale }) / extent[i].max(1) as f32
    })
}

fn former_unit_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn mvec_normalized() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = former_unit_by(std::env::var("COROQ_FG_MVEC_NORMALIZE").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "DLSS frame generation (NGX): motion vectors {} (COROQ_FG_MVEC_NORMALIZE: in pixels unless 1)",
            if on { "scaled by their active sub-rect, as Streamline is told them" } else { "in pixels, as DLSS itself reads them" }
        );
        on
    })
}

fn jitter_in_clip_space() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = former_unit_by(std::env::var("COROQ_FG_JITTER_CLIP").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "DLSS frame generation (NGX): the jitter {} (COROQ_FG_JITTER_CLIP: in pixels unless 1)",
            if on { "in clip space" } else { "in pixels, as NVIDIA's public code gives it" }
        );
        on
    })
}

fn series_from(start: Instant, step: Duration, each: u32) -> Vec<Instant> {
    (0..=each).map(|k| start + step * k).collect()
}

static DROPPED: AtomicU64 = AtomicU64::new(0);
static COPIED: AtomicU64 = AtomicU64::new(0);
static UNSUBMITTED: AtomicU64 = AtomicU64::new(0);
static FEATURES: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static COPIES_MADE: AtomicU64 = AtomicU64::new(0);

fn describe(texture: &ID3D12Resource) -> (D3D12_RESOURCE_DESC, (u64, u32, i32)) {
    let desc = crate::host::desc_of(texture);
    (desc, (desc.Width, desc.Height, desc.Format.0))
}

pub(crate) fn texture(desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> Option<ID3D12Resource> {
    let host = crate::host::host()?;
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    match unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) } {
        Ok(()) => made.inspect(|t| crate::memory::host_pools::committed(crate::memory::host_pools::Pool::FrameGen, &heap, t)),
        Err(e) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(
                    error = %e,
                    width = desc.Width,
                    height = desc.Height,
                    format = desc.Format.0,
                    "frame generation: a texture of ours could not be made (said once)"
                );
            }
            None
        }
    }
}

fn input_copies(epoch: u64, depth: &ID3D12Resource, vectors: &ID3D12Resource) -> Option<Arc<InputCopies>> {
    let (depth_desc, depth_key) = describe(depth);
    let (vectors_desc, vectors_key) = describe(vectors);
    let repair = motion_repair::wanted();
    if repair {
        motion_repair::warm();
    }
    let mut slot = held(&COPIES);
    if !current_epoch(epoch) {
        return None;
    }
    slot.turn();
    if let Some(copies) = slot.last.as_ref().filter(|c| c.made_for == [depth_key, vectors_key]) {
        return Some(copies.clone());
    }
    let like = |mut desc: D3D12_RESOURCE_DESC| {
        desc.Alignment = 0;
        desc.Flags &= D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        desc
    };
    let depth = texture(&like(depth_desc), INPUT_REST)?;
    let vectors = texture(&like(vectors_desc), INPUT_REST)?;
    let made = Arc::new(InputCopies {
        id: COPIES_MADE.fetch_add(1, Relaxed) + 1,
        repair: motion_repair::scratch_for(repair, &depth, &vectors),
        before: OnceLock::new(),
        depth,
        vectors,
        made_for: [depth_key, vectors_key],
        read_by: Mutex::new(None),
    });
    tracing::debug!(
        depth = format_args!("{}x{} format {}", depth_key.0, depth_key.1, depth_key.2),
        motion_vectors = format_args!("{}x{} format {}", vectors_key.0, vectors_key.1, vectors_key.2),
        "frame generation: copies of the frame's depth and motion vectors made"
    );
    let before = slot.last.replace(made.clone());
    drop(slot);
    if let Some(before) = before {
        crate::host::retire(before);
    }
    Some(made)
}

fn takes_inputs() -> bool {
    generated_each() != 0
        || crate::presentation::framegen::streamline::generates()
        || crate::presentation::framegen::xefg::generates()
        || crate::presentation::framegen::fsrswap::generates()
        || crate::presentation::upscale::nr::candy::guide_epoch() != 0
}

pub(crate) fn without_reconstruction(title_list: This) {
    missed_upscale(title_list);
}

pub(crate) fn missed_upscale(title_list: This) {
    if takes_inputs() || crate::presentation::framewarp::input::wanted() {
        pending_inputs(title_list, None, INPUT_EPOCH.load(Acquire));
    }
}

pub(crate) fn discard_recording(title_list: This) {
    if !PENDING_ANY.load(Relaxed) || !epoch_inputs_on() {
        return;
    }
    let mut pending = held(&PENDING);
    pending.retain(|(k, _)| *k != title_list as usize);
    PENDING_ANY.store(!pending.is_empty(), Relaxed);
}

pub(crate) fn dispatched(list: &HostList, title_list: This, d: &Dispatched) {
    let warp = crate::presentation::framewarp::input::wanted();
    if !takes_inputs() && !warp {
        return;
    }
    let epoch = INPUT_EPOCH.load(Acquire);
    let _zone = coroq_telemetry::zone!("frame generation: copy the frame's inputs");
    let (Some(depth), Some(vectors)) = (crate::textures::resource::host_resource(d.depth), crate::textures::resource::host_resource(d.vectors)) else {
        pending_inputs(title_list, None, epoch);
        return;
    };
    let Some(copies) = input_copies(epoch, depth, vectors) else {
        pending_inputs(title_list, None, epoch);
        return;
    };
    let _native = list.list.native_section();
    const COPY_SOURCE: u32 = 0x800;
    crate::submission::list::uses(list, d.depth, COPY_SOURCE);
    crate::submission::list::uses(list, d.vectors, COPY_SOURCE);
    unsafe {
        list.list.ResourceBarrier(&[
            transition(&copies.depth, INPUT_REST, D3D12_RESOURCE_STATE_COPY_DEST),
            transition(&copies.vectors, INPUT_REST, D3D12_RESOURCE_STATE_COPY_DEST),
        ]);
        list.list.CopyResource(&copies.depth, depth);
        list.list.CopyResource(&copies.vectors, vectors);
        list.list.ResourceBarrier(&[
            transition(&copies.depth, D3D12_RESOURCE_STATE_COPY_DEST, INPUT_REST),
            transition(&copies.vectors, D3D12_RESOURCE_STATE_COPY_DEST, INPUT_REST),
        ]);
    }
    list.hold(Box::new(copies.clone()));
    COPIED.fetch_add(1, Relaxed);
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let nr_epoch = crate::presentation::upscale::nr::candy::guide_epoch();
    let serial = if nr_epoch == 0 { 0 } else { SERIAL.fetch_add(1, Relaxed) + 1 };
    let inputs = Inputs {
        copies,
        render: d.render,
        vectors_size: if d.vectors_at_output { d.upscale } else { d.render },
        vectors_scale: d.vectors_scale,
        jitter: d.jitter,
        reset: d.reset,
        planes: d.planes,
        fov: d.fov,
        depth_inverted: d.depth_inverted,
        vectors_jittered: d.vectors_jittered,
        vectors_at_output: d.vectors_at_output,
        camera: CAMERA_SOURCE.get().and_then(|read| read()),
        warp_input: warp.then(|| crate::presentation::framewarp::Read::ByTheTitle(crate::presentation::framewarp::input::sample())),
        serial,
        nr_epoch,
    };
    pending_inputs(title_list, Some(inputs), epoch);
}

fn pending_inputs(title_list: This, inputs: Option<Inputs>, epoch: u64) {
    let key = title_list as usize;
    let mut pending = held(&PENDING);
    if !current_epoch(epoch) {
        return;
    }
    pending.retain(|(k, _)| *k != key);
    if pending.len() >= 8 {
        pending.remove(0);
        UNSUBMITTED.fetch_add(1, Relaxed);
    }
    pending.push((key, inputs));
    PENDING_ANY.store(true, Relaxed);
}

fn submit_inputs(submitted: &mut Option<Option<Inputs>>, mut next: Option<Inputs>) {
    let misses = epoch_inputs_on();
    if let Some(input) = next.as_mut() {
        input.reset |= carried(submitted.as_ref().map(|prior| prior.as_ref().map(|earlier| earlier.reset)), misses);
    }
    *submitted = if next.is_some() || misses { Some(next) } else { None };
}

fn carried(previous: Option<Option<bool>>, misses: bool) -> bool {
    match previous {
        Some(Some(reset)) => reset,
        Some(None) => misses,
        None => false,
    }
}

pub(crate) fn submitted(lists: &[This]) {
    if !PENDING_ANY.load(Relaxed) {
        return;
    }
    let mut pending = held(&PENDING);
    for &list in lists {
        if let Some(i) = pending.iter().position(|(k, _)| *k == list as usize) {
            let (_, inputs) = pending.remove(i);
            if crate::presentation::upscale::nr::candy::guide_epoch() != 0 {
                submit_inputs(&mut held(&SUBMITTED_FOR_NR), inputs.clone().filter(|i| i.nr_epoch != 0));
            }
            submit_inputs(&mut held(&SUBMITTED), inputs);
        }
    }
    PENDING_ANY.store(!pending.is_empty(), Relaxed);
}

#[derive(Clone)]
pub(crate) struct Handed {
    pub depth: ID3D12Resource,
    pub vectors: ID3D12Resource,
    pub state: u32,
    pub keep: Arc<dyn std::any::Any + Send + Sync>,
    pub depth_size: [u32; 2],
    pub vectors_size: [u32; 2],
    pub view_to_clip: [[f32; 4]; 4],
    pub clip_to_view: [[f32; 4]; 4],
    pub world_to_view: [[f32; 4]; 4],
    pub clip_to_earlier: [[f32; 4]; 4],
    pub earlier_to_clip: [[f32; 4]; 4],
    pub jitter: [f32; 2],
    pub vectors_scale: [f32; 2],
    pub axes: [[f32; 3]; 4],
    pub near: f32,
    pub far: f32,
    pub fov: f32,
    pub aspect: f32,
    pub reset: bool,
    pub depth_inverted: bool,
    pub vectors_jittered: bool,
    pub vectors_at_output: bool,
    pub given_vectors_scale: [f32; 2],
    pub given_planes: [f32; 2],
    pub given_fov: f32,
    pub repaired: bool,
    pub history_reset: Option<Reset>,
    copies: Arc<InputCopies>,
    of: Option<depth_before::Of>,
}

impl Handed {
    pub(crate) fn depth_before(&self, list: &ID3D12GraphicsCommandList) -> Option<&ID3D12Resource> {
        depth_before::record(list, &self.copies, self.of)
    }
}

#[derive(Debug)]
pub(crate) enum NoFrame {
    Inputs,
    Camera,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotAgain {
    Camera,
    Motion,
}

static HANDED_EARLIER: Mutex<Option<(Sample, by_the_mouse::Eyes)>> = Mutex::new(None);

pub(crate) fn handed(anew: bool) -> Result<Handed, NoFrame> {
    let inputs = take_submitted();
    hand_over(inputs, &mut held(&HANDED_EARLIER), anew, None)
}

pub(crate) fn motion_repair_on() -> bool {
    motion_repair::on()
}

pub(crate) fn warm_motion_repair() {
    motion_repair::warm();
}

pub(crate) fn handed_repaired(anew: bool, list: &HostList) -> Result<Handed, NoFrame> {
    let inputs = take_submitted();
    hand_over(inputs, &mut held(&HANDED_EARLIER), anew, Some(list))
}

fn hand_over(
    inputs: Option<Inputs>,
    earlier: &mut Option<(Sample, by_the_mouse::Eyes)>,
    anew: bool,
    repair: Option<&HostList>,
) -> Result<Handed, NoFrame> {
    let Some(inputs) = inputs else {
        *earlier = None;
        return Err(NoFrame::Inputs);
    };
    let Some(view) = inputs.camera.as_ref().and_then(|camera| View::of(camera, &inputs)) else {
        *earlier = None;
        return Err(NoFrame::Camera);
    };
    let eyes = by_the_mouse::Eyes::of_the_title(view);
    let view = eyes.known().unwrap_or(view);
    let previous = (*earlier).filter(|(_, eyes)| !anew && eyes.known().is_some()).map(|(sample, _)| sample);
    let sample = Sample::new(&inputs, view, Instant::now()).timed(previous);
    let before = previous.map(|p| p.view);
    let title_reset = inputs.reset || eyes.known().is_none();
    let (reset, repaired, history_reset) = match repair {
        None => (title_reset, None, None),
        Some(list) => {
            let mut why = sample.reset(previous, title_reset, true);
            let repaired = match (why, before) {
                (None | Some(Reset::FastTurn), Some(before)) => motion_repair::record(list, &inputs, view, before),
                _ => None,
            };
            if repaired.is_some() && why == Some(Reset::FastTurn) {
                why = None;
            }
            (why.is_some(), repaired, why)
        }
    };
    let Some(motion) = view.motion(before, reset) else {
        *earlier = None;
        return Err(NoFrame::Camera);
    };
    *earlier = Some((sample, eyes));
    let scale = |v: f32| if v == 0.0 { 1.0 } else { v };
    let fraction = |i: usize| scale(inputs.vectors_scale[i]) / inputs.vectors_size[i].max(1) as f32;
    Ok(Handed {
        depth: inputs.copies.depth.clone(),
        repaired: repaired.is_some(),
        history_reset,
        vectors: repaired.unwrap_or_else(|| inputs.copies.vectors.clone()),
        state: INPUT_REST.0 as u32,
        keep: inputs.copies.clone(),
        copies: inputs.copies.clone(),
        of: depth_before::Of::new(&inputs, view, before.filter(|_| !motion.reset)),
        depth_size: inputs.render,
        vectors_size: inputs.vectors_size,
        view_to_clip: single(&view.to_clip),
        clip_to_view: single(&view.from_clip),
        world_to_view: single(&view.from_world),
        clip_to_earlier: motion.to_previous,
        earlier_to_clip: motion.to_current,
        jitter: inputs.jitter,
        vectors_scale: [fraction(0), fraction(1)],
        axes: view.axes(),
        near: view.near,
        far: view.far,
        fov: view.fov,
        aspect: view.aspect,
        reset: motion.reset,
        depth_inverted: inputs.depth_inverted,
        vectors_jittered: inputs.vectors_jittered,
        vectors_at_output: inputs.vectors_at_output,
        given_vectors_scale: inputs.vectors_scale,
        given_planes: inputs.planes,
        given_fov: inputs.fov,
    })
}

pub(crate) fn handed_again(title: Handed, guides: &crate::host::middle::Guides) -> Result<Handed, NotAgain> {
    let mut earlier = held(&HANDED_EARLIER);
    let (before, eyes) = (*earlier).ok_or(NotAgain::Camera)?;
    let (here, motion) = eyes.half_way(&guides.camera).ok_or(NotAgain::Camera)?;
    if eyes.turned() && !guides.leads_to_the_title {
        return Err(NotAgain::Motion);
    }
    *earlier = Some((before.seen_from(here), by_the_mouse::Eyes::of(here, &crate::host::middle::TurnedByHand::Not)));
    let given = middle::scaled(title.given_vectors_scale, guides);
    let title = if middle_lens::is_another(&eyes.of_its_own(), &here) {
        Handed {
            view_to_clip: single(&here.to_clip),
            clip_to_view: single(&here.from_clip),
            fov: here.fov,
            aspect: here.aspect,
            given_fov: here.fov,
            ..title
        }
    } else {
        title
    };
    Ok(Handed {
        depth: guides.depth.clone().unwrap_or(title.depth),
        vectors: guides.vectors.clone().unwrap_or(title.vectors),
        keep: Arc::new((title.keep, guides.vectors.clone(), guides.depth.clone())),
        world_to_view: single(&here.from_world),
        clip_to_earlier: motion.to_previous,
        earlier_to_clip: motion.to_current,
        vectors_scale: std::array::from_fn(|i| given[i] / title.vectors_size[i].max(1) as f32),
        given_vectors_scale: given,
        axes: here.axes(),
        reset: false,
        repaired: false,
        history_reset: None,
        of: None,
        ..title
    })
}

pub(crate) struct ForWarp {
    pub(crate) depth: ID3D12Resource,
    pub(crate) keep: Arc<dyn std::any::Any + Send + Sync>,
    pub(crate) depth_size: [u32; 2],
    pub(crate) depth_inverted: bool,
    pub(crate) reset: bool,
    pub(crate) view: View,
    pub(crate) input: crate::presentation::framewarp::input::Input,
}

#[derive(Clone)]
pub(crate) struct NrInputs {
    pub(crate) depth: ID3D12Resource,
    pub(crate) vectors: ID3D12Resource,
    pub(crate) render: [u32; 2],
    pub(crate) vectors_size: [u32; 2],
    pub(crate) vectors_scale: [f32; 2],
    pub(crate) vectors_jittered: bool,
    pub(crate) reset: bool,
    pub(crate) depth_inverted: bool,
    pub(crate) serial: u64,
    pub(crate) hold: Option<Arc<InputCopies>>,
}

pub(crate) fn take_for_nr(epoch: u64) -> Option<NrInputs> {
    let inputs = held(&SUBMITTED_FOR_NR).take().flatten().filter(|i| i.nr_epoch == epoch)?;
    Some(NrInputs {
        depth: inputs.copies.depth.clone(),
        vectors: inputs.copies.vectors.clone(),
        render: inputs.render,
        vectors_size: inputs.vectors_size,
        vectors_scale: inputs.vectors_scale,
        vectors_jittered: inputs.vectors_jittered,
        reset: inputs.reset,
        depth_inverted: inputs.depth_inverted,
        serial: inputs.serial,
        hold: Some(inputs.copies),
    })
}

#[cfg(test)]
fn copies_for_test(id: u64, [depth, vectors]: [ID3D12Resource; 2]) -> Arc<InputCopies> {
    let made_for = [&depth, &vectors].map(|texture| describe(texture).1);
    Arc::new(InputCopies { id, depth, vectors, made_for, repair: OnceLock::new(), before: OnceLock::new(), read_by: Mutex::new(None) })
}

#[cfg(test)]
fn inputs_for_test(copies: Arc<InputCopies>, size: [u32; 2], serial: u64) -> Inputs {
    Inputs {
        copies,
        render: size,
        vectors_size: size,
        vectors_scale: [1.0; 2],
        jitter: [0.0; 2],
        reset: false,
        planes: [0.1, 1000.0],
        fov: 1.0,
        depth_inverted: true,
        vectors_jittered: false,
        vectors_at_output: false,
        camera: None,
        warp_input: None,
        serial,
        nr_epoch: crate::presentation::upscale::nr::candy::guide_epoch(),
    }
}

#[cfg(test)]
pub(crate) fn submit_for_warp(depth: ID3D12Resource, size: [u32; 2], camera: Camera, input: crate::presentation::framewarp::input::Input) {
    let (planes, fov) = ([camera.near, camera.far], camera.fov_degrees.to_radians());
    let of = inputs_for_test(copies_for_test(0, [depth.clone(), depth]), size, 0);
    let warp_input = Some(crate::presentation::framewarp::Read::ByTheTitle(input));
    *held(&SUBMITTED) = Some(Some(Inputs { planes, fov, camera: Some(camera), warp_input, ..of }));
}

#[cfg(test)]
pub(crate) fn submit_for_nr(guides: [ID3D12Resource; 2], size: [u32; 2], serial: u64) {
    *held(&SUBMITTED_FOR_NR) = Some(Some(inputs_for_test(copies_for_test(0, guides), size, serial)));
}

pub(crate) fn release_nr_inputs() {
    *held(&SUBMITTED_FOR_NR) = None;
    if !takes_inputs() && !crate::presentation::framewarp::input::wanted() && wanted().1 == 0 {
        {
            let mut pending = held(&PENDING);
            pending.clear();
            PENDING_ANY.store(false, Relaxed);
        }
        *held(&SUBMITTED) = None;
        held(&COPIES).forget();
    }
}

pub(crate) fn take_for_warp() -> Result<ForWarp, NoFrame> {
    let inputs = take_submitted().ok_or(NoFrame::Inputs)?;
    let view = inputs.camera.as_ref().and_then(|camera| View::of(camera, &inputs)).ok_or(NoFrame::Camera)?;
    let Some(crate::presentation::framewarp::Read::ByTheTitle(input)) = inputs.warp_input else { return Err(NoFrame::Camera) };
    Ok(ForWarp {
        depth: inputs.copies.depth.clone(),
        keep: inputs.copies.clone(),
        depth_size: inputs.render,
        depth_inverted: inputs.depth_inverted,
        reset: inputs.reset,
        view,
        input,
    })
}

pub(crate) fn presenter_idle() -> bool {
    CEILING.load(Relaxed) == 0 && !STOPPED.load(Relaxed)
}

struct OwnList {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    sent: u64,
}

#[derive(Default)]
struct Uses {
    on_compute: AtomicBool,
    read_at: AtomicU64,
    began: Mutex<Option<Instant>>,
    middle: AtomicBool,
    counted: AtomicBool,
}

struct Pictures {
    kept: ID3D12Resource,
    small: OnceLock<Option<detail::Small>>,
    generated: Vec<ID3D12Resource>,
    uses: Arc<Uses>,
    over: Vec<(ID3D12Resource, DXGI_FORMAT)>,
    made_for: (u32, u32, i32),
    over_for: Vec<(u64, u32, i32)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Made {
    generator: Generator,
    picture: (u32, u32, i32),
    render: [u32; 2],
    flags: u32,
}

struct Feature {
    of: Of,
    made_for: Made,
}

enum Ahead {
    Making(Made),
    Cancelled,
    Made(Arc<Feature>),
    Refused(Made, Rest),
}

static AHEAD: Mutex<Option<Ahead>> = Mutex::new(None);

fn take_ahead(wanted: Made) -> Result<Arc<Feature>, bool> {
    let mut ahead = held(&AHEAD);
    take_ready(&mut ahead, wanted, replacement::enabled())
}

fn take_ready(ahead: &mut Option<Ahead>, wanted: Made, guarded: bool) -> Result<Arc<Feature>, bool> {
    match ahead.take() {
        Some(Ahead::Made(feature)) if feature.made_for == wanted => Ok(feature),
        Some(Ahead::Cancelled) => {
            *ahead = Some(Ahead::Cancelled);
            Err(true)
        }
        Some(Ahead::Making(made)) if guarded || made == wanted => {
            *ahead = Some(Ahead::Making(made));
            Err(true)
        }
        Some(Ahead::Refused(made, rest)) if made == wanted => {
            *ahead = Some(Ahead::Refused(made, rest));
            Err(!rest.over(Instant::now()))
        }
        _ => Err(false),
    }
}

fn refused_ahead(wanted: Made, now: Instant) -> Option<Rest> {
    match &*held(&AHEAD) {
        Some(Ahead::Refused(made, rest)) if *made == wanted && !rest.over(now) => Some(*rest),
        _ => None,
    }
}

fn ask_anew(presenting: &mut Option<Presenting>) {
    if !asked_again::on() {
        return;
    }
    held(&AHEAD).take_if(|ahead| matches!(ahead, Ahead::Refused(..)));
    if let Some(p) = presenting {
        p.refused = None;
        p.resting = None;
    }
}

const AHEAD_WAIT: Duration = Duration::from_secs(20);

fn make_ahead(made: Made) {
    let mut before = None;
    {
        let mut ahead = held(&AHEAD);
        match &*ahead {
            Some(Ahead::Making(m)) if *m == made => return,
            Some(Ahead::Refused(m, rest)) if *m == made => {
                if !rest.over(Instant::now()) {
                    return;
                }
                before = Some(*rest);
            }
            Some(Ahead::Made(f)) if f.made_for == made => return,
            Some(Ahead::Making(_) | Ahead::Cancelled) => return,
            _ => {}
        }
        if replacement::enabled() && made.generator == Generator::Dlss {
            drop(ahead.take());
            if !replacement::room(features_alive()) {
                crate::presentation::upscale::ngx_lock::former_ones_go();
            }
            if !replacement::room(features_alive()) {
                return;
            }
        }
        *ahead = Some(Ahead::Making(made));
    }
    let spawned = std::thread::Builder::new().name("coroq-fg-make".into()).spawn(move || {
        let began = Instant::now();
        let feature = made_on_own_list(made);
        let ms = began.elapsed().as_secs_f64() * 1e3;
        let feature = feature.and_then(first_call::called);
        let mut ahead = held(&AHEAD);
        if matches!(&*ahead, Some(Ahead::Cancelled)) {
            *ahead = None;
            return;
        }
        match feature {
            Some(feature) => {
                tracing::info!(
                    generator = made.generator.name(),
                    made_ms = format_args!("{ms:.0}"),
                    refused_before = before.map_or(0, |rest| rest.times()),
                    "frame generation: feature made ahead, off the presenting thread"
                );
                *ahead = Some(Ahead::Made(Arc::new(feature)));
            }
            None => *ahead = Some(Ahead::Refused(made, Rest::after(before, Instant::now()))),
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "frame generation: no thread to make the feature ahead");
        *held(&AHEAD) = Some(Ahead::Refused(made, Rest::after(before, Instant::now())));
    }
}

fn made_on_own_list(made: Made) -> Option<Feature> {
    let host = crate::host::host()?;
    unsafe {
        let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).ok()?;
        let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).ok()?;
        let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).ok()?;
        let feature = crate::memory::heaps::later::parts(|| make_feature(&list, made));
        if list.Close().is_err() || host.run_own(&list, &fence, 1).is_err() {
            tracing::warn!("frame generation: the list that makes the feature ahead did not run");
            return None;
        }
        let began = Instant::now();
        while fence.GetCompletedValue() < 1 {
            if began.elapsed() > AHEAD_WAIT {
                tracing::warn!("frame generation: the feature's making did not finish on the card in {AHEAD_WAIT:?}");
                std::mem::forget((allocator, list, fence, feature));
                return None;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        feature
    }
}

enum Of {
    Ngx(NgxFeature),
    Fsr(crate::presentation::framegen::fsrfg::Context),
}

struct NgxFeature {
    handle: usize,
    params: usize,
}

static NGX_FEATURES_ALIVE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn features_alive() -> u64 {
    NGX_FEATURES_ALIVE.load(Relaxed)
}

pub(crate) fn lists_in_flight() -> Option<(u64, usize)> {
    let presenting = PRESENTING.try_lock().ok()?;
    let p = presenting.as_ref()?;
    let finished = unsafe { p.fence.GetCompletedValue() };
    Some((p.sent.saturating_sub(finished), p.retiring.len()))
}

impl Drop for NgxFeature {
    fn drop(&mut self) {
        let Some(ngx) = crate::presentation::upscale::dlss::ngx() else { return };
        let (handle, params) = (self.handle, self.params);
        crate::presentation::upscale::ngx_lock::release(move || unsafe {
            let result = (ngx.release)(handle as *mut c_void);
            if succeeded(result) || !replacement::enabled() {
                NGX_FEATURES_ALIVE.fetch_sub(1, Relaxed);
            }
            if !succeeded(result) {
                tracing::warn!(result = format_args!("{result:#x}"), "DLSS frame generation: the feature could not be released");
            }
            (ngx.destroy)(params as *mut Params);
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Generated(usize),
    Kept,
}

#[derive(Clone, Copy)]
enum Marks {
    None,
    Frame,
    Apart(u64),
}

struct Beside {
    ran: bool,
    panel: Option<crate::overlay::Kept>,
    shot: Option<crate::overlay::bench::shots::Shot>,
    screenshot: Option<crate::presentation::screenshot::Shot>,
    snapped: Option<crate::diag::shown_snaps::Snap>,
}

struct Waiting {
    at: Instant,
    shown: Shown,
    pictures: Arc<Pictures>,
    written: u64,
    frame: u64,
    nth: u32,
    last: u32,
    step: Duration,
    by: Instant,
}

enum Plan {
    At(Instant),
    Written(ID3D12Fence, u64),
}

#[derive(Default)]
struct Retiring(Vec<(u64, Box<dyn std::any::Any + Send>)>);

impl Retiring {
    fn keep(&mut self, value: u64, thing: Box<dyn std::any::Any + Send>) {
        self.0.push((value, thing));
    }

    fn passed(&mut self, finished: u64) {
        self.0.retain(|(value, _)| *value > finished);
    }

    fn len(&self) -> usize {
        self.0.len()
    }
}

type OursNamed = (
    Arc<Pictures>,
    Arc<InputCopies>,
    Option<Arc<Feature>>,
    Option<Arc<crate::presentation::framegen::hudless::Picture>>,
);

struct GenerationNames {
    _ours: OursNamed,
    _title: Vec<Arc<crate::textures::resource::HostTexture>>,
    _guides: [Option<ID3D12Resource>; 2],
}

impl GenerationNames {
    fn new(
        ours: OursNamed,
        shown: &Arc<crate::textures::resource::HostTexture>,
        over: &[Over],
    ) -> GenerationNames {
        GenerationNames {
            _ours: ours,
            _title: std::iter::once(shown)
                .chain(over.iter().map(|plane| plane.0))
                .cloned()
                .collect(),
            _guides: [None, None],
        }
    }

    fn with(self, guides: [Option<ID3D12Resource>; 2]) -> GenerationNames {
        GenerationNames { _guides: guides, ..self }
    }
}

struct Presenting {
    swap_chain: SwapChain,
    window: (Layout, DXGI_FORMAT),
    fence: ID3D12Fence,
    sent: u64,
    lists: Vec<OwnList>,
    pictures: Option<Arc<Pictures>>,
    feature: Option<Arc<Feature>>,
    sizes: replacement::Sizes,
    refused: Option<(Made, Rest)>,
    resting: Option<Rest>,
    under_menu: Option<(u32, u32, i32)>,
    retiring: Retiring,
    waiting: VecDeque<Waiting>,
    cadence: cadence::Cadence,
    made: Option<(u64, Instant)>,
    spare: Option<Arc<Pictures>>,
    frame: u64,
    last: Option<Instant>,
    interval: Duration,
    earlier: Option<View>,
    anew: bool,
    input_sizes: Option<[[u32; 2]; 3]>,
    history: camera::History,
    step: Duration,
    failures: u32,
    again: bool,
    refresh: Option<u32>,
    fill: fill::Fill,
    card: Option<card_pace::Card<'static>>,
    side: fsr_compute::Side,
    late: Lane,
    warps: Vec<(usize, Arc<crate::presentation::framewarp::Batch>)>,
    was_bare: bool,
    middle: middle::Middle,
}

unsafe impl Send for Presenting {}
unsafe impl Send for NgxFeature {}
unsafe impl Sync for NgxFeature {}

static PRESENTING: Mutex<Option<Presenting>> = Mutex::new(None);

static WAITING: Condvar = Condvar::new();

impl Presenting {
    fn new(
        host: &Host,
        swap_chain: &SwapChain,
        window: (Layout, DXGI_FORMAT),
    ) -> Option<Presenting> {
        let fence = unsafe { host.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE) }.ok()?;
        Some(Presenting {
            swap_chain: swap_chain.clone(),
            window,
            fence,
            sent: 0,
            lists: Vec::new(),
            pictures: None,
            feature: None,
            sizes: replacement::Sizes::default(),
            refused: None,
            resting: None,
            under_menu: None,
            retiring: Retiring::default(),
            waiting: VecDeque::new(),
            cadence: cadence::Cadence::default(),
            made: None,
            spare: None,
            frame: 0,
            last: None,
            interval: Duration::from_micros(33_333),
            earlier: None,
            anew: true,
            input_sizes: None,
            history: camera::History::default(),
            step: Duration::from_micros(33_333),
            failures: 0,
            again: false,
            refresh: refresh_of(swap_chain),
            fill: fill::Fill::default(),
            card: crate::host::swap_chain_queue().map(card_pace::Card::new),
            side: fsr_compute::Side::default(),
            late: Lane::new("DLSS frame generation", Origin::Generation),
            warps: Vec::new(),
            was_bare: false,
            middle: middle::Middle::default(),
        })
    }

    fn dynamic(&mut self, ceiling: u32, between: Duration, after_one: bool) -> u32 {
        use crate::submission::frame::{cap_beside_the_middle, displayed_cap};
        if let Some(kept) = self.kept_without_the_middle(ceiling, after_one) {
            return kept;
        }
        let hz = self.refresh.unwrap_or(DEFAULT_REFRESH);
        let cap = if after_one { cap_beside_the_middle() } else { displayed_cap() };
        let most = cap.filter(|_| after_one).map_or(ceiling, |cap| cap.most_generated(ceiling));
        let fills = f64::from(cap.map_or(hz, |cap| cap.refresh(hz)));
        self.fill.dynamic(between, most, fill::Shown { fills, holds: cap.map(|cap| cap.a_second()) })
    }

    fn as_chosen_or_fewer(&mut self, chosen: u32, between: Duration, after_one: bool) -> u32 {
        let cap = crate::submission::frame::cap_beside_the_middle().filter(|_| chosen > 1 && fill::fewer_beside_the_middle());
        if let Some(kept) = cap.and_then(|cap| self.kept_without_the_middle(cap.most_generated(chosen), after_one)) {
            return kept;
        }
        let Some(cap) = cap.filter(|_| after_one) else {
            self.fill = fill::Fill::default();
            return chosen;
        };
        self.fill.beside_the_middle(between, chosen, cap.most_generated(chosen), cap.a_second())
    }

    fn kept_without_the_middle(&self, most: u32, after_one: bool) -> Option<u32> {
        let missed = !after_one && middle_image::shown();
        missed.then(|| self.fill.without_the_middle_once(most)).flatten()
    }

    fn run(&mut self, host: &Host, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> Option<Turn> {
        self.run_as(host, false, record)
    }

    fn run_over_picture(&mut self, host: &Host, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> Option<Turn> {
        self.run_as(host, over_picture_on(), record)
    }

    fn run_as(&mut self, host: &Host, over_picture: bool, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> Option<Turn> {
        let finished = self.let_go_run();
        let recorded = long_present::inside(Part::OwnList);
        let index = match self.lists.iter().position(|l| l.sent <= finished) {
            Some(i) => i,
            None => {
                let made = unsafe {
                    (|| -> windows::core::Result<OwnList> {
                        let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
                        let list: ID3D12GraphicsCommandList =
                            host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
                        list.Close()?;
                        Ok(OwnList { allocator, list, sent: 0 })
                    })()
                };
                match made {
                    Ok(list) => {
                        self.lists.push(list);
                        self.lists.len() - 1
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "frame generation: no host list");
                        return None;
                    }
                }
            }
        };
        let own = &mut self.lists[index];
        let ran = unsafe {
            (|| -> windows::core::Result<Turn> {
                own.allocator.Reset()?;
                own.list.Reset(&own.allocator, None)?;
                let list2 = own.list.cast::<windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList2>().ok();
                let marker = list2.as_ref().map_or(0, |l| crate::diag::gpu_markers::enter(l, "frame generation's list", 0));
                record(&own.list);
                if let Some(l) = &list2 {
                    crate::diag::gpu_markers::exit(l, marker);
                }
                own.list.Close()?;
                drop(recorded);
                if over_picture {
                    host.run_for_present_over_picture(&own.list, &self.fence, self.sent + 1)
                } else {
                    host.run_for_present(&own.list, &self.fence, self.sent + 1)
                }
            })()
        };
        match ran {
            Ok(turn) => {
                self.sent += 1;
                own.sent = self.sent;
                Some(turn)
            }
            Err(e) => {
                tracing::warn!(error = %e, "frame generation: a list of ours did not run");
                None
            }
        }
    }

    fn retire(&mut self, thing: Box<dyn std::any::Any + Send>) {
        match self.card.as_mut() {
            Some(card) => card.retire(self.sent, thing),
            None => self.retiring.keep(self.sent, thing),
        }
    }

    fn let_go_run(&mut self) -> u64 {
        let finished = unsafe { self.fence.GetCompletedValue() };
        self.retiring.passed(finished);
        if let Some(card) = self.card.as_mut() {
            card.passed(finished);
        }
        finished
    }

    fn warp_for(&self, pictures: &Arc<Pictures>) -> Option<Arc<crate::presentation::framewarp::Batch>> {
        let key = Arc::as_ptr(pictures) as usize;
        self.warps.iter().find(|(k, _)| *k == key).map(|(_, batch)| batch.clone())
    }

    fn set_warp(&mut self, pictures: &Arc<Pictures>, batch: Option<crate::presentation::framewarp::Batch>) {
        let key = Arc::as_ptr(pictures) as usize;
        self.leave_warps(|of| of == key);
        if let Some(batch) = batch {
            self.warps.push((key, Arc::new(batch)));
        }
        if self.warps.len() > self.sets_there().max(3) {
            let oldest = self.warps[0].0;
            self.leave_warps(|of| of == oldest);
        }
    }

    fn leave_warps(&mut self, left: impl Fn(usize) -> bool) {
        let left: Vec<_> = self.warps.extract_if(.., |(of, _)| left(*of)).collect();
        for (_, batch) in left {
            self.retire(drain::boxed(Work::Generation, batch));
        }
    }

    fn show_title(&mut self, host: &Host, shown: Shown) {
        let Some(pictures) = self.pictures.clone() else { return };
        self.show_from(host, &pictures, self.sent, shown, false, None, Marks::Frame);
    }

    fn show_as(&mut self, host: &Host, shown: Shown, again: bool) -> bool {
        let Some(pictures) = self.pictures.clone() else { return false };
        self.show_from(host, &pictures, self.sent, shown, again, None, Marks::None)
    }

    #[allow(clippy::too_many_arguments)]
    fn show_from(
        &mut self,
        host: &Host,
        pictures: &Arc<Pictures>,
        written: u64,
        shown: Shown,
        again: bool,
        probe: Option<frame_hold::Probe<'_>>,
        marks: Marks,
    ) -> bool {
        let Some((turn, beside)) = self.write_back(host, pictures, written, shown, again) else { return false };
        if let Some(card) = self.card.as_mut().filter(|_| turn.is_some()) {
            card.shown_at = card.sent;
        }
        let kind = pictures.kind(shown);
        let presented = if let Some(turn) = turn.filter(Turn::held) {
            let presented = self.present(kind, again, probe, Some(turn), marks);
            self.sent_beside(host, beside, shown, again);
            presented
        } else {
            let ran = beside.ran;
            self.sent_beside(host, beside, shown, again);
            ran && self.present(kind, again, probe, None, marks)
        };
        if again { presented } else { Self::seen(pictures, shown, presented) }
    }

    fn seen(pictures: &Pictures, shown: Shown, presented: bool) -> bool {
        if pictures.kind(shown) == Kind::Middle {
            middle_image::answered(presented.then_some(()).ok_or(middle_image::Stopped::NotTakenByWindows));
        }
        if presented && matches!(shown, Shown::Kept) {
            let began = *held(&pictures.uses.began);
            latency::shown(began);
            crate::diag::present_times::began(began);
            if pictures.uses.counted.load(Relaxed) {
                crate::overlay::perf::shown(Instant::now(), pictures.kind(shown) == Kind::Middle);
            }
        }
        presented
    }

    fn write_back(
        &mut self,
        host: &Host,
        pictures: &Arc<Pictures>,
        written: u64,
        shown: Shown,
        again: bool,
    ) -> Option<(Option<Turn>, Beside)> {
        let source = match shown {
            Shown::Kept => &pictures.kept,
            Shown::Generated(i) => &pictures.generated[i],
        };
        let back = unsafe {
            let index = self.swap_chain.raw.GetCurrentBackBufferIndex();
            self.swap_chain.raw.GetBuffer::<ID3D12Resource>(index)
        };
        let back = back.ok()?;
        let (layout, format) = self.window;
        let size = layout.buffers;
        let (scene_space, interface_space) = crate::presentation::hdr::frame();
        let picture_format = DXGI_FORMAT(pictures.made_for.2);
        let hdr = crate::presentation::hdr::on() && format == crate::presentation::hdr::FORMAT;
        let crate::presentation::planes::Laying { lit, copied: whole, filter } = crate::presentation::planes::laying(
            hdr,
            format,
            (scene_space, picture_format),
            pictures.over.is_empty(),
            layout.copies([pictures.made_for.0, pictures.made_for.1]),
        );
        let mut panel = None;
        let mut snapped = None;
        let mut shot = None;
        let mut screenshot = None;
        let [title, middle, generated] = [Kind::Title, Kind::Middle, Kind::Generated].map(|kind| !again && pictures.kind(shown) == kind);
        let warp = self.warp_for(pictures);
        let mut skipped = false;
        let own_queue = self.card.is_some();
        let record = |list: &ID3D12GraphicsCommandList| {
            pictures.bring_to_rest(list);
            let warped = warp.as_ref().and_then(|batch| {
                let generated = match shown {
                    Shown::Kept => None,
                    Shown::Generated(i) => Some((i, &pictures.generated[i])),
                };
                crate::presentation::framewarp::presenter_record(host, list, batch, &pictures.kept, PICTURE_REST, generated)
            });
            if warp.is_some() && warped.is_none() && matches!(shown, Shown::Generated(_)) {
                skipped = true;
                return;
            }
            let (source, picture_format) = warped.as_ref().map_or((source, picture_format), |w| (&w.texture, w.format));
            let whole = whole && picture_format == DXGI_FORMAT(pictures.made_for.2);
            let mut state = D3D12_RESOURCE_STATE_PRESENT;
            let to = |state: &mut D3D12_RESOURCE_STATES, next: D3D12_RESOURCE_STATES| {
                if *state != next {
                    unsafe { list.ResourceBarrier(&[transition(&back, *state, next)]) };
                    *state = next;
                }
            };
            unsafe {
                if whole {
                    to(&mut state, D3D12_RESOURCE_STATE_COPY_DEST);
                    list.CopyResource(&back, source);
                }
                if !whole || !pictures.over.is_empty() {
                    to(&mut state, D3D12_RESOURCE_STATE_RENDER_TARGET);
                    if lit {
                        use crate::presentation::planes::Lit;
                        crate::presentation::planes::bars(host, list, &back, &layout);
                        let scene = Lit { texture: source, viewed: picture_format, space: scene_space };
                        let interface = pictures.over.first().map(|(plane, viewed)| Lit {
                            texture: plane,
                            viewed: *viewed,
                            space: interface_space.unwrap_or(crate::presentation::hdr::space::G22_P709),
                        });
                        crate::presentation::planes::record_hdr(host, list, &back, (&layout, format), &scene, interface.as_ref(), filter);
                    } else {
                        if !whole {
                            crate::presentation::planes::bars(host, list, &back, &layout);
                            crate::presentation::planes::record_scene(host, list, &back, (&layout, format), (source, picture_format), filter);
                        }
                        for (plane, viewed) in &pictures.over {
                            crate::presentation::planes::record(host, list, &back, &layout, format, plane, *viewed, true);
                        }
                    }
                }
                if title && crate::overlay::bench::shots::due(size, format) || middle && crate::overlay::bench::shots::in_a_row(size, format) {
                    to(&mut state, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    shot = crate::overlay::bench::shots::record(&host.device, list, &back, layout.picture);
                } else if generated && crate::overlay::bench::shots::generated_in_a_row(size, format) {
                    to(&mut state, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    shot = crate::overlay::bench::shots::record_generated(&host.device, list, &back, layout.picture);
                }
                if title && crate::presentation::screenshot::asked() {
                    to(&mut state, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    screenshot = crate::presentation::screenshot::record(&host.device, list, &back, layout.picture);
                }
                if crate::overlay::shown() {
                    to(&mut state, D3D12_RESOURCE_STATE_COPY_DEST);
                    panel = crate::overlay::record(host, list, &back, format, size[0], size[1], own_queue);
                }
                let snaps = match (middle, generated) {
                    (true, _) => crate::diag::shown_snaps::due_in_the_middle(),
                    (_, true) => crate::diag::shown_snaps::due_when_generated(),
                    _ => crate::diag::shown_snaps::due(title),
                };
                if snaps {
                    to(&mut state, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    let snap = crate::diag::shown_snaps::record(&host.device, list, &back);
                    snapped = if middle { snap.map(crate::diag::shown_snaps::Snap::of_the_middle) } else { snap };
                }
                to(&mut state, D3D12_RESOURCE_STATE_PRESENT);
            }
        };
        let turn = if own_queue {
            self.run_on_own_queue(host, written, record)
        } else {
            self.run(host, record)
        };
        let ran = turn.is_some();
        if ran {
            pictures.left(false);
        }
        if ran && let Some(card) = &self.card {
            pictures.uses.read_at.store(card.sent, Relaxed);
        }
        if skipped {
            DROPPED.fetch_add(1, Relaxed);
            if let Some(card) = self.card.as_mut().filter(|_| ran) {
                card.shown_at = card.sent;
            }
            return None;
        }
        if ran {
            crate::host::wrote_buffer(self.card.is_some());
        }
        Some((turn, Beside { ran, panel, shot, screenshot, snapped }))
    }

    fn sent_beside(&mut self, host: &Host, beside: Beside, shown: Shown, again: bool) {
        let Beside { ran, panel, shot, screenshot, snapped } = beside;
        if let Some(panel) = panel {
            self.retire(drain::boxed(Work::Panel, panel));
        }
        if let Some(shot) = shot {
            if ran {
                crate::overlay::bench::shots::sent(host, shot);
            } else {
                crate::overlay::bench::shots::not_sent(shot);
            }
        }
        if let Some(screenshot) = screenshot.filter(|_| ran) {
            crate::presentation::screenshot::sent(host, screenshot);
        }
        if let Some(snap) = snapped {
            if ran {
                let by = match shown {
                    _ if again => crate::presentation::keep_alive::By::KeepAlive,
                    Shown::Generated(_) => crate::presentation::keep_alive::By::Generated,
                    Shown::Kept => crate::presentation::keep_alive::By::Title,
                };
                crate::diag::shown_snaps::sent(host, snap, by);
            } else {
                crate::diag::shown_snaps::not_sent(snap);
            }
        }
    }

    fn present(&self, kind: Kind, again: bool, probe: Option<frame_hold::Probe<'_>>, turn: Option<Turn>, marks: Marks) -> bool {
        if again {
            crate::presentation::framewarp::trace::shown("again");
            let one = one_at_a_time::before(false, Some((&self.fence, self.sent)));
            self.swap_chain.makes_room();
            let result = crate::host::queue_lock::serial_apart(self.card.is_some(), || unsafe {
                crate::presentation::antilag::frame_type(false);
                self.swap_chain.present()
            });
            drop(one);
            drop(turn);
            crate::diag::dark_entry::presented(By::KeepAlive, result.0 == 0);
            return result.is_ok();
        }
        let one = {
            let _part = long_present::inside(Part::OneAtATime);
            one_at_a_time::before(true, Some((&self.fence, self.sent)))
        };
        let _zone = coroq_telemetry::zone!("frame generation: swap chain Present");
        let chain = self.swap_chain.raw.as_raw() as usize;
        match kind {
            Kind::Middle => crate::diag::frame_file::presenting_the_middle(chain),
            _ => crate::diag::frame_file::presenting(chain, kind == Kind::Generated),
        }
        crate::presentation::framewarp::trace::shown(match kind {
            Kind::Generated => "generated",
            Kind::Middle => "middle",
            Kind::Title => "title",
        });
        if kind == Kind::Title {
            crate::diag::teleport::observe_camera();
        }
        let called = crate::diag::present_times::stamp();
        let present_start = crate::diag::load_stall::stamp();
        let reflex_frame = if let Marks::Frame = marks { crate::presentation::reflex::presenting() } else { 0 };
        let told = match (marks, &self.card) {
            (Marks::Apart(frame), Some(card)) if frame != 0 => Some((&card.queue.queue, frame)),
            _ => None,
        };
        crate::presentation::reflex::present_call_begin(reflex_frame);
        apart::present(told, apart::Edge::Start);
        self.swap_chain.makes_room();
        let result = crate::host::queue_lock::serial_apart(self.card.is_some(), || {
            let present = || {
                let _part = long_present::inside(Part::Present);
                crate::presentation::antilag::frame_type(kind != Kind::Title);
                unsafe { self.swap_chain.present() }
            };
            match (probe, &self.card) {
                (Some(probe), Some(card)) => probe.present(&self.fence, card, present),
                _ => present(),
            }
        });
        apart::present(told, apart::Edge::End);
        crate::presentation::reflex::present_call_end(reflex_frame);
        drop(one);
        drop(turn);
        if let Some(card) = &self.card {
            card.queue.goes_first();
        }
        let shown = crate::host::presented(result);
        crate::diag::load_stall::presented(present_start, kind != Kind::Title);
        crate::diag::present_times::presented(&self.swap_chain.raw, kind, called);
        crate::host::shown_how(&self.swap_chain.raw);
        let by = if kind == Kind::Generated { By::Generated } else { By::Title };
        crate::diag::dark_entry::presented(by, shown);
        crate::presentation::keep_alive::shown(by);
        PRESENTED.fetch_add(1, Relaxed);
        true
    }

    fn catch_up(&mut self, host: &Host) {
        if self.card.is_some() {
            self.catch_up_card(host, u64::MAX);
            return;
        }
        self.catch_up_before(host, u64::MAX);
    }

    fn catch_up_before(&mut self, host: &Host, frame: u64) {
        while self.waiting.front().is_some_and(|w| w.frame < frame) {
            let Some(w) = self.waiting.pop_front() else { break };
            match w.shown {
                Shown::Generated(_) => {
                    DROPPED.fetch_add(1, Relaxed);
                }
                Shown::Kept => {
                    LATE.fetch_add(1, Relaxed);
                    if cadence::on() {
                        cadence::hold_until(cadence::forced_at(self.cadence, Instant::now()));
                    }
                    self.show_from(host, &w.pictures, w.written, Shown::Kept, false, None, Marks::None);
                    if cadence::on() {
                        self.cadence = cadence::Cadence::now();
                    }
                }
            }
        }
    }

    fn title_shown(&mut self) {
        if cadence::on() {
            self.cadence = cadence::Cadence::now();
        }
    }

    fn flushes_waiting(&self) -> bool {
        self.card.is_some() || cadence::on()
    }

    fn plan(&mut self, now: Instant) -> Option<Plan> {
        let front = self.waiting.front()?;
        if !cadence::on() {
            return Some(Plan::At(front.at));
        }
        let (written, nth, last, step, by) = (front.written, front.nth, front.last, front.step, front.by);
        let made = match self.made {
            Some((value, at)) if value == written => at,
            _ => {
                if unsafe { self.fence.GetCompletedValue() } < written {
                    return Some(Plan::Written(self.fence.clone(), written));
                }
                self.made = Some((written, now));
                now
            }
        };
        Some(Plan::At(cadence::due(self.cadence, made, nth, last, step, by)))
    }

    fn wait(&self) {
        let until = Instant::now() + Duration::from_secs(2);
        while unsafe { self.fence.GetCompletedValue() } < self.sent && Instant::now() < until {
            std::thread::sleep(Duration::from_micros(200));
        }
        if let Some(card) = &self.card {
            while card.queue.completed() < card.sent && Instant::now() < until {
                std::thread::sleep(Duration::from_micros(200));
            }
        }
    }

    fn rests(&mut self, why: &str, now: Instant) {
        let rest = Rest::after(self.resting, now);
        tracing::warn!(refusals = rest.times(), "frame generation: {why}, asked for again later");
        self.resting = Some(rest);
    }

    fn refuses(&self, made: Made, now: Instant) -> bool {
        self.refused.is_some_and(|(refused, rest)| refused == made && !rest.over(now))
    }

    fn pictures_for(
        &mut self,
        size: [u32; 2],
        format: DXGI_FORMAT,
        count: usize,
        over: &[Over],
        trace: &mut super::trace::Frame,
    ) -> Option<Arc<Pictures>> {
        let made = planes::prepare(
            self.pictures.as_ref(),
            (size[0], size[1], format.0),
            count,
            over,
            planes::reuse(),
            |desc, state| {
                trace.note(|d| {
                    if state == PICTURE_REST {
                        d.scene_allocations += 1;
                    } else {
                        d.overlay_allocations += 1;
                    }
                });
                texture(desc, state)
            },
        )?;
        if self.pictures.as_ref().is_some_and(|p| Arc::ptr_eq(p, &made)) {
            return Some(made);
        }
        if let Some(old) = self.pictures.replace(made.clone()) {
            self.retire(drain::boxed(Work::Replacement, old));
        }
        Some(made)
    }
}

fn refresh_of(swap_chain: &SwapChain) -> Option<u32> {
    use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW, MONITORINFO, MONITORINFOEXW};
    let desc = unsafe {
        swap_chain
            .raw
            .GetContainingOutput()
            .and_then(|output| output.GetDesc())
    }
    .ok()?;
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(desc.Monitor, (&raw mut info).cast::<MONITORINFO>()) }.as_bool() {
        return None;
    }
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let got = unsafe { EnumDisplaySettingsW(windows::core::PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode) };
    (got.as_bool() && mode.dmDisplayFrequency > 1).then_some(mode.dmDisplayFrequency)
}

fn make_feature(list: &ID3D12GraphicsCommandList, made: Made) -> Option<Feature> {
    let _zone = coroq_telemetry::zone!("frame generation: make the feature");
    let (picture, render) = (made.picture, made.render);
    let memory = |when| {
        if let Some(host) = crate::host::host() {
            host.log_video_memory(when);
        }
    };
    memory("right before the frame generation feature is made");
    let of = match made.generator {
        Generator::Xess => None,
        Generator::Dlss => make_ngx(list, made).map(Of::Ngx),
        Generator::Fsr => match crate::presentation::framegen::fsrfg::Context::make([picture.0, picture.1], DXGI_FORMAT(picture.2), render, made.flags, None) {
            Ok(context) => Some(Of::Fsr(context)),
            Err(why) => {
                tracing::error!(
                    picture = format_args!("{}x{} format {}", picture.0, picture.1, picture.2),
                    render = format_args!("{}x{}", render[0], render[1]),
                    flags = format_args!("{:#x}", made.flags),
                    "FSR frame generation: {why}; the title's frames are presented as they are"
                );
                None
            }
        },
    };
    memory("right after the frame generation feature is made");
    let of = of?;
    FEATURES[made.generator.index()].fetch_add(1, Relaxed);
    crate::diag::hitch::once(crate::diag::hitch::Activity::FrameGenerationFeatures);
    match &of {
        Of::Ngx(_) => tracing::info!(
            picture = format_args!("{}x{} format {}", picture.0, picture.1, picture.2),
            render = format_args!("{}x{}", render[0], render[1]),
            generated_each = generated_each(),
            "DLSS frame generation: feature made"
        ),
        Of::Fsr(context) => {
            *held(&FSR_RUNS) = Some(context.provider.clone());
            tracing::info!(
                picture = format_args!("{}x{} format {}", picture.0, picture.1, picture.2),
                render = format_args!("{}x{}", render[0], render[1]),
                flags = format_args!("{:#x}", made.flags),
                version = %context.provider.label(),
                from_driver = context.provider.from_driver(),
                card_memory_mb = context.memory / (1 << 20),
                "FSR frame generation: context made"
            );
        }
    }
    Some(Feature { of, made_for: made })
}

fn make_ngx(list: &ID3D12GraphicsCommandList, made: Made) -> Option<NgxFeature> {
    use crate::presentation::upscale::{dlss, ngx_lock};
    let ngx = dlss::ngx()?;
    let _inside = ngx_lock::enter()?;
    let told = dlss::makes_ahead().then(ngx_lock::announce);
    let _held = told.as_ref().map_or_else(dlss::lock, |told| told.lock());
    let mut params = std::ptr::null_mut();
    let result = unsafe { (ngx.allocate)(&mut params) };
    if !succeeded(result) || params.is_null() {
        tracing::error!(result = format_args!("{result:#x}"), "DLSS frame generation: no parameter map");
        return None;
    }
    let map = Map { params, layout: ngx.layout };
    let (picture, render) = (made.picture, made.render);
    map.set_u32(c"CreationNodeMask", 1);
    map.set_u32(c"VisibilityNodeMask", 1);
    map.set_u32(c"Width", picture.0);
    map.set_u32(c"Height", picture.1);
    map.set_u32(c"DLSSG.BackbufferFormat", picture.2 as u32);
    map.set_u32(c"DLSSG.InternalWidth", render[0]);
    map.set_u32(c"DLSSG.InternalHeight", render[1]);
    map.set_u32(c"DLSSG.DynamicResolution", u32::from(made.serves_every_mode()));
    crate::presentation::upscale::ngx_memory::give(&map, crate::memory::card_budget::features::Feature::FrameGeneration);
    let mut handle = std::ptr::null_mut();
    let result = {
        let _long = long_send::inside(long_send::Call::Making, "", "", 0);
        unsafe { (ngx.create)(list.as_raw(), NGX_FEATURE_FRAME_GENERATION, params, &mut handle) }
    };
    if !succeeded(result) || handle.is_null() {
        unsafe { (ngx.destroy)(params) };
        if made.one_a_mode_instead(&format_args!("NGX did not make it, {result:#x}")) {
            return None;
        }
        tracing::error!(
            result = format_args!("{result:#x}"),
            picture = format_args!("{}x{} format {}", picture.0, picture.1, picture.2),
            render = format_args!("{}x{}", render[0], render[1]),
            "DLSS frame generation: the feature could not be made; the title's frames are presented as they are"
        );
        if let Some(why) = given_up_after(result) {
            give_up(
                Generator::Dlss,
                GiveUp::NgxRefused(result),
                format_args!("{why}"),
            );
        }
        return None;
    }
    NGX_FEATURES_ALIVE.fetch_add(1, Relaxed);
    Some(NgxFeature { handle: handle as usize, params: params as usize })
}

pub(crate) fn colour_buffers_hdr(format: DXGI_FORMAT, transfer: crate::presentation::hdr::Transfer) -> bool {
    format == DXGI_FORMAT_R16G16B16A16_FLOAT
        || (format == crate::presentation::hdr::FORMAT && matches!(transfer, crate::presentation::hdr::Transfer::Pq { .. }))
}

struct Evaluation<'a> {
    feature: &'a NgxFeature,
    pictures: &'a Pictures,
    inputs: &'a Inputs,
    depth: &'a ID3D12Resource,
    vectors: &'a ID3D12Resource,
    view: &'a View,
    clip_to_earlier: [[f32; 4]; 4],
    earlier_to_clip: [[f32; 4]; 4],
    reset: bool,
    count: u32,
    hudless: Option<&'a ID3D12Resource>,
    input: &'a ID3D12Resource,
    tried: Option<tries::Try>,
}

fn evaluate(list: &ID3D12GraphicsCommandList, e: &Evaluation, index: u32) -> u32 {
    let _held = crate::presentation::upscale::dlss::lock();
    evaluate_in_turn(list, e, index)
}

fn evaluate_in_turn(list: &ID3D12GraphicsCommandList, e: &Evaluation, index: u32) -> u32 {
    let Some(ngx) = crate::presentation::upscale::dlss::ngx() else { return 0xBAD0_0000 };
    let map = Map { params: e.feature.params as *mut Params, layout: ngx.layout };
    let (inputs, view) = (e.inputs, e.view);
    let to_clip = single(&view.to_clip);
    let from_clip = single(&view.from_clip);
    let identity = camera::IDENTITY;
    let [right, up, forward, at] = view.axes();
    let (width, height) = (inputs.render[0].max(1) as f32, inputs.render[1].max(1) as f32);
    let scale = |v: f32| if v == 0.0 { 1.0 } else { v };
    map.set_resource(c"DLSSG.Backbuffer", e.input.as_raw());
    map.set_resource(c"DLSSG.MVecs", e.vectors.as_raw());
    map.set_resource(c"DLSSG.Depth", e.depth.as_raw());
    map.set_resource(c"DLSSG.HUDLess", e.hudless.map_or(std::ptr::null_mut(), |t| t.as_raw()));
    map.set_resource(c"DLSSG.UI", std::ptr::null_mut());
    map.set_resource(c"DLSSG.UIAlpha", std::ptr::null_mut());
    map.set_resource(c"DLSSG.BidirectionalDistortionField", std::ptr::null_mut());
    map.set_resource(c"DLSSG.OutputInterpolated", e.pictures.generated[index as usize - 1].as_raw());
    map.set_resource(c"DLSSG.OutputReal", std::ptr::null_mut());
    map.set_resource(c"DLSSG.OutputDisableInterpolation", std::ptr::null_mut());
    map.set_u32(c"DLSSG.MultiFrameCount", e.count);
    map.set_u32(c"DLSSG.MultiFrameIndex", index);
    map.set_pointer(c"DLSSG.CameraViewToClip", to_clip.as_ptr().cast());
    map.set_pointer(c"DLSSG.ClipToCameraView", from_clip.as_ptr().cast());
    map.set_pointer(c"DLSSG.ClipToLensClip", identity.as_ptr().cast());
    map.set_pointer(c"DLSSG.ClipToPrevClip", e.clip_to_earlier.as_ptr().cast());
    map.set_pointer(c"DLSSG.PrevClipToClip", e.earlier_to_clip.as_ptr().cast());
    let in_clip_space = [2.0 * inputs.jitter[0] / width, -2.0 * inputs.jitter[1] / height];
    let mut jitter = if jitter_in_clip_space() { in_clip_space } else { inputs.jitter };
    let pixels = inputs.vectors_scale.map(scale);
    let normal = normalized_mv_scale(inputs.vectors_scale, inputs.vectors_size);
    let mut mvec_scale = if mvec_normalized() { normal } else { pixels };
    if let Some(tried) = e.tried {
        jitter = tried.jitter(jitter, inputs.jitter, in_clip_space);
        mvec_scale = tried.vectors(mvec_scale, pixels, normal);
    }
    map.set_f32(c"DLSSG.JitterOffsetX", jitter[0]);
    map.set_f32(c"DLSSG.JitterOffsetY", jitter[1]);
    map.set_f32(c"DLSSG.MvecScaleX", mvec_scale[0]);
    map.set_f32(c"DLSSG.MvecScaleY", mvec_scale[1]);
    map.set_f32(c"DLSSG.CameraPinholeOffsetX", 0.0);
    map.set_f32(c"DLSSG.CameraPinholeOffsetY", 0.0);
    for (names, v) in [
        ([c"DLSSG.CameraPosX", c"DLSSG.CameraPosY", c"DLSSG.CameraPosZ"], at),
        ([c"DLSSG.CameraUpX", c"DLSSG.CameraUpY", c"DLSSG.CameraUpZ"], up),
        ([c"DLSSG.CameraRightX", c"DLSSG.CameraRightY", c"DLSSG.CameraRightZ"], right),
        ([c"DLSSG.CameraFwdX", c"DLSSG.CameraFwdY", c"DLSSG.CameraFwdZ"], forward),
    ] {
        for (name, value) in names.into_iter().zip(v) {
            map.set_f32(name, value);
        }
    }
    map.set_f32(c"DLSSG.CameraNear", view.near);
    map.set_f32(c"DLSSG.CameraFar", view.far);
    map.set_f32(c"DLSSG.CameraFOV", view.fov);
    map.set_f32(c"DLSSG.CameraAspectRatio", view.aspect);
    let format = DXGI_FORMAT(e.pictures.made_for.2);
    map.set_u32(c"DLSSG.ColorBuffersHDR", u32::from(colour_buffers_hdr(format, crate::presentation::hdr::transfer(format))));
    map.set_u32(c"DLSSG.DepthInverted", u32::from(inputs.depth_inverted));
    map.set_u32(c"DLSSG.CameraMotionIncluded", u32::from(e.tried != Some(tries::Try::WithoutCamera)));
    map.set_u32(c"DLSSG.Reset", u32::from(e.reset && index == 1));
    map.set_u32(c"DLSSG.NotRenderingGameFrames", 0);
    map.set_u32(c"DLSSG.OrthoProjection", 0);
    map.set_u32(c"DLSSG.MvecDilated", u32::from(e.tried == Some(tries::Try::Dilated)));
    map.set_u32(c"DLSSG.MvecJittered", u32::from(inputs.vectors_jittered));
    map.set_u32(c"DLSSG.MenuDetectionEnabled", 0);
    for (base, size, used) in [
        ([c"DLSSG.MVecsSubrectBaseX", c"DLSSG.MVecsSubrectBaseY"], [c"DLSSG.MVecsSubrectWidth", c"DLSSG.MVecsSubrectHeight"], inputs.vectors_size),
        ([c"DLSSG.DepthSubrectBaseX", c"DLSSG.DepthSubrectBaseY"], [c"DLSSG.DepthSubrectWidth", c"DLSSG.DepthSubrectHeight"], inputs.render),
    ] {
        map.set_u32(base[0], 0);
        map.set_u32(base[1], 0);
        map.set_u32(size[0], used[0]);
        map.set_u32(size[1], used[1]);
    }
    let _part = long_present::inside(Part::ItsOwnCall);
    let _long = long_send::inside(long_send::Call::Generator, "", "", 0);
    unsafe { (ngx.evaluate)(list.as_raw(), e.feature.handle as *const c_void, map.params, std::ptr::null()) }
}

pub(crate) type Over<'a> = (&'a Arc<crate::textures::resource::HostTexture>, DXGI_FORMAT);

fn given_up_after(result: u32) -> Option<String> {
    let name = match result {
        0xBAD0_0001 => "FeatureNotSupported",
        0xBAD0_0004 => "FeatureNotFound",
        _ => return None,
    };
    Some(format!("NGX refuses to make its feature ({name}, {result:#x}) whatever the picture's size"))
}

fn give_up(generator: Generator, cause: GiveUp, why: std::fmt::Arguments) {
    let at_s = crate::diag::start_memory::since_start_s() as u64;
    if keep_first(
        &GAVE_UP[generator.index()],
        refused(cause.why(at_s), why.to_string()),
    ) {
        let after = if ASKED_GENERATOR.load(Relaxed) == 0 {
            "the other generator takes over where it can"
        } else {
            "the title's frames are presented as they are"
        };
        reserve_nothing();
        tracing::error!("{} frame generation is off for the rest of the run: {why}; {after}", generator.name());
    }
}

fn keep_first(slot: &OnceLock<Refused>, cause: Refused) -> bool {
    slot.set(cause).is_ok()
}

fn forget_inputs() {
    INPUT_EPOCH.fetch_add(1, AcqRel);
    held(&PENDING).clear();
    PENDING_ANY.store(false, Relaxed);
    *held(&SUBMITTED) = None;
    *held(&SUBMITTED_FOR_NR) = None;
    held(&COPIES).forget();
    crate::presentation::framegen::hudless::forget();
}

fn none_is_generated() {
    if replacement::enabled() {
        replacement::cancel(&mut held(&AHEAD));
    }
    forget_inputs();
    GENERATED_EACH.store(0, Relaxed);
    losses::generates(None);
    CEILING.store(0, Relaxed);
    DYNAMIC_RUNNING.store(false, Relaxed);
    RUNNING.store(0, Relaxed);
}

fn switch(
    presenting: &mut Option<Presenting>,
    host: &Host,
    swap_chain: &SwapChain,
    window: (Layout, DXGI_FORMAT),
    (generator, wanted, dynamic): (Generator, u32, bool),
) -> u32 {
    let current = CEILING.load(Relaxed);
    if wanted == current && (wanted == 0 || (running() == Some(generator) && DYNAMIC_RUNNING.load(Relaxed) == dynamic)) {
        return current;
    }
    if wanted == 0 {
        if deferred_retire() {
            if let Some(p) = presenting.as_mut() {
                p.catch_up(host);
                if let Some(card) = p.card.as_mut() {
                    card.forget();
                }
                p.again = false;
                p.anew = true;
                p.earlier = None;
                p.middle.lost();
                STOPPED.store(true, Relaxed);
            }
            retire_stopped(presenting);
        } else if let Some(mut p) = presenting.take() {
            p.catch_up(host);
            p.wait();
            frame_hold::drained(&p, frame_hold::Drain::GenerationOff);
        }
        none_is_generated();
        tracing::info!("frame generation: off; the title's frames are presented as they are");
        return 0;
    }
    STOPPED.store(false, Relaxed);
    ask_anew(presenting);
    match presenting {
        Some(p) => {
            p.anew = true;
            p.earlier = None;
            p.middle.lost();
            p.failures = 0;
            p.fill = fill::Fill::default();
            p.refresh = refresh_of(swap_chain);
        }
        None => {
            forget_inputs();
            let Some(mut made) = Presenting::new(host, swap_chain, window) else {
                give_up(generator, GiveUp::NoFence, format_args!("no fence"));
                return 0;
            };
            made.feature = kept::take_back(generator);
            *presenting = Some(made);
            static PACER: Once = Once::new();
            PACER.call_once(|| {
                let _ = std::thread::Builder::new().name("coroq-frame-pacer".into()).spawn(pacer);
            });
        }
    }
    publish_generated(generator, wanted);
    CEILING.store(wanted, Relaxed);
    DYNAMIC_RUNNING.store(dynamic, Relaxed);
    RUNNING.store(generator.index() as u32 + 1, Relaxed);
    if dynamic {
        let refresh = presenting.as_ref().and_then(|p| p.refresh);
        tracing::info!(
            most = wanted,
            refresh = ?refresh,
            "{} frame generation: on, dynamic: 1 to {wanted} generated to each frame of the title (2x to {}x), as \
             many as the display's refresh rate takes ({} Hz{})",
            generator.name(),
            wanted + 1,
            refresh.unwrap_or(DEFAULT_REFRESH),
            if refresh.is_none() { ", taken: the system did not say" } else { "" }
        );
    } else {
        tracing::info!(
            generated_each = wanted,
            "{} frame generation: on, {wanted} generated to each frame of the title ({}x)",
            generator.name(),
            wanted + 1
        );
    }
    wanted
}

fn left_as_it_is(generator: Generator, read_now: bool, title_menu: bool, settings: bool) -> Option<&'static str> {
    if read_now {
        Some("readback")
    } else if title_menu {
        Some(super::pause_of_the_title().0)
    } else if settings && generator == Generator::Dlss {
        Some("paused_settings")
    } else {
        None
    }
}

fn copy_in(list: &ID3D12GraphicsCommandList, shown: Option<&crate::textures::resource::HostTexture>, pictures: &Pictures, over: &[Over]) {
    use crate::submission::barriers::{ACCESS_COPY_SOURCE, bracket_into, record_textures};
    let (mut read, mut unread) = (Vec::new(), Vec::new());
    for picture in shown.into_iter().chain(over.iter().map(|plane| &**plane.0)) {
        bracket_into(picture, ACCESS_COPY_SOURCE, &mut read, &mut unread);
    }
    record_textures(list, &read);
    unsafe {
        if let Some(shown) = shown {
            list.ResourceBarrier(&[transition(&pictures.kept, PICTURE_REST, D3D12_RESOURCE_STATE_COPY_DEST)]);
            list.CopyResource(&pictures.kept, &shown.texture);
        }
        for ((ours, _), plane) in pictures.over.iter().zip(over) {
            list.ResourceBarrier(&[transition(ours, OVER_REST, D3D12_RESOURCE_STATE_COPY_DEST)]);
            list.CopyResource(ours, &plane.0.texture);
            list.ResourceBarrier(&[transition(ours, D3D12_RESOURCE_STATE_COPY_DEST, OVER_REST)]);
        }
        record_textures(list, &unread);
        if shown.is_some() {
            list.ResourceBarrier(&[transition(
                &pictures.kept,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
            )]);
        }
    }
}

pub(crate) fn present(
    host: &Host,
    swap_chain: &SwapChain,
    (shown, answer): (&Arc<crate::textures::resource::HostTexture>, Option<&Mark>),
    over: &[Over],
    size: [u32; 2],
    window: Layout,
    (scene_format, format): (DXGI_FORMAT, DXGI_FORMAT),
    trace: &mut super::trace::Frame,
) -> bool {
    let target = wanted();
    trace.note(|d| d.route = target.0.name());
    if target.1 == 0 && CEILING.load(Relaxed) == 0 {
        if STOPPED.load(Relaxed) {
            retire_stopped(&mut held(&PRESENTING));
        }
        kept::shown_at((size[0], size[1], format.0));
        return false;
    }
    crate::presentation::reflex::flip_config::follow(host);
    let mut presenting = long_present::locked(Part::Generator, &PRESENTING);
    let _zone = coroq_telemetry::zone!("frame generation: present");
    let ceiling = switch(&mut presenting, host, swap_chain, (window, format), target);
    if ceiling == 0 {
        return false;
    }
    crate::presentation::framegen::fsrswap::present_plain();
    let generator = target.0;
    let Some(p) = presenting.as_mut() else { return false };
    if p.swap_chain != *swap_chain {
        p.swap_chain = swap_chain.clone();
    }
    let after_one = p.middle.title_comes(trace.around);
    let sets = p.sets();
    match p.card.as_ref().map(|card| card.frame) {
        Some(frame) => p.catch_up_card(host, middle::first_kept(frame, sets)),
        None if cadence::on() => {
            let frame = p.frame;
            p.catch_up_before(host, frame);
        }
        None => p.catch_up(host),
    }
    p.let_go_run();
    p.window = (window, format);
    TITLE_FRAMES.fetch_add(1, Relaxed);
    let now = Instant::now();
    if let Some(last) = p.last.replace(now) {
        p.step = now.duration_since(last);
        let step = if cadence::on() { cadence::clamp_step(p.step) } else { p.step.clamp(Duration::from_millis(4), Duration::from_millis(100)) };
        p.interval = steadied(p.interval, step);
    }
    let between = middle::between(p.interval, after_one);
    let inputs = take_submitted();
    let hudless = crate::presentation::framegen::hudless::take(&shown.texture, over.is_empty(), size, format, generator.name());
    trace.note(|d| d.hudless = hudless.is_some());
    trace.note(|d| d.render = inputs.as_ref().map(|i| i.render));
    let aside = |p: &mut Presenting, counter: &AtomicU64| {
        PASSED_THROUGH.store(true, Relaxed);
        counter.fetch_add(1, Relaxed);
        p.anew = true;
        p.earlier = None;
        p.again = false;
        if p.flushes_waiting() {
            p.catch_up(host);
        }
        p.leave_warps(|_| true);
        crate::presentation::framewarp::presenter_aside();
        false
    };
    let settings = crate::presentation::framegen::streamline::settings_paused();
    if let Some(why) = left_as_it_is(generator, trace.read_now, super::title_menu_paused(), settings) {
        trace.note(|d| d.decision = why);
        if settings {
            p.make_under_the_menu(generator, (size[0], size[1], format.0), inputs.as_ref().map(|i| i.render), now);
        }
        return aside(p, &STEPPED_ASIDE);
    }
    let recover = crate::presentation::upscale::recovery::enabled();
    if !planes::can_copy(scene_format, format, recover) {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                scene = scene_format.0,
                output = format.0,
                "frame generation: using native composition for a different scene format"
            );
        }
        trace.note(|d| d.decision = "scene_format");
        return aside(p, &STEPPED_ASIDE);
    }
    let Some(inputs) = inputs else {
        if generator == Generator::Dlss
            && p.feature.is_none()
            && let Some(render) = crate::presentation::upscale::dlss::context_render()
        {
            let made = Made::by_dlss((size[0], size[1], format.0), render);
            if !p.refuses(made, now) && p.ready_for(made, now) {
                make_ahead(made);
            }
        }
        trace.note(|d| d.decision = "no_dispatch");
        return aside(p, &NO_INPUTS);
    };
    let Some(view) = inputs.camera.as_ref().and_then(|camera| View::of(camera, &inputs)) else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                camera = ?inputs.camera,
                planes = ?inputs.planes,
                fov = inputs.fov,
                "frame generation: the title's viewport record is not the camera of its upscaler dispatch (no \
                 record, axes not of length one and at right angles, or other planes or field of view); such frames \
                 are presented as they are (said once; counted)"
            );
        }
        trace.note(|d| d.decision = "camera");
        return aside(p, &NO_CAMERA);
    };
    {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::debug!(
                camera = ?inputs.camera,
                render = format_args!("{}x{}", inputs.render[0], inputs.render[1]),
                motion_vectors = format_args!("{}x{} scale {} {}", inputs.vectors_size[0], inputs.vectors_size[1], inputs.vectors_scale[0], inputs.vectors_scale[1]),
                jitter = format_args!("{} {}", inputs.jitter[0], inputs.jitter[1]),
                depth_inverted = inputs.depth_inverted,
                picture = format_args!("{}x{} format {}", size[0], size[1], format.0),
                window = format_args!("{}x{}", window.buffers[0], window.buffers[1]),
                placed = ?window.picture,
                planes_over = over.len(),
                "frame generation: the first frame with inputs"
            );
        }
    }
    let failed = &FAILED[generator.index()];
    let picture = (size[0], size[1], format.0);
    let wanted = match generator {
        Generator::Dlss => Made::by_dlss(picture, inputs.render),
        Generator::Xess => Made { generator, picture, render: inputs.render, flags: 0 },
        Generator::Fsr => Made {
            generator,
            picture,
            render: inputs.render,
            flags: crate::presentation::framegen::fsrfg::flags(inputs.depth_inverted, inputs.vectors_jittered, inputs.vectors_at_output, format),
        },
    };
    if !p.ready_for(wanted, now) {
        trace.note(|d| d.decision = "changing_size");
        return aside(p, &MAKING_AHEAD);
    }
    if p.refuses(wanted, now) {
        trace.note(|d| d.decision = "feature_refused");
        return aside(p, failed);
    }
    if p.feature.as_ref().is_none_or(|f| f.made_for != wanted) {
        match take_ahead(wanted) {
            Ok(new) => {
                if let Some(old) = p.feature.replace(new) {
                    p.retire(drain::boxed(Work::Replacement, old));
                }
                p.earlier = None;
                crate::presentation::framegen::world_first::made(generator.name());
            }
            Err(under_way) => {
                if let Some(rest) = refused_ahead(wanted, now) {
                    p.refused = Some((wanted, rest));
                    trace.note(|d| d.decision = "feature_refused");
                    return aside(p, failed);
                }
                if !under_way {
                    make_ahead(wanted);
                }
                trace.note(|d| d.decision = "making_feature");
                return aside(p, &MAKING_AHEAD);
            }
        }
    }
    let mut through = (generator == Generator::Dlss).then(crate::presentation::upscale::dlss::passes);
    if matches!(through, Some(None)) {
        trace.note(|d| d.decision = "making_feature");
        return aside(p, &MAKING_AHEAD);
    }
    if p.resting.is_some_and(|rest| !rest.over(now)) {
        trace.note(|d| d.decision = "resting");
        return aside(p, failed);
    }
    if p.card.is_some() {
        p.takes_turns(sets);
    } else if cadence::on() {
        std::mem::swap(&mut p.pictures, &mut p.spare);
        p.frame += 1;
    }
    let each = if target.2 { p.dynamic(ceiling, between, after_one) } else { p.as_chosen_or_fewer(ceiling, between, after_one) };
    let began = crate::presentation::framegen::world_first::begins();
    let made = {
        let _part = long_present::inside(Part::Pictures);
        p.pictures_for(size, format, ceiling as usize, over, trace)
    };
    let Some(pictures) = made else {
        trace.note(|d| d.decision = "no_textures");
        if asked_again::on() {
            p.rests("no textures for the generated frames", now);
        } else {
            give_up(
                generator,
                GiveUp::NoTextures,
                format_args!("no textures for the generated frames"),
            );
        }
        return aside(p, failed);
    };
    pictures.uses.of_the_title(trace.around.one_after);
    let resized = sizes_changed(&mut p.input_sizes, [inputs.render, inputs.vectors_size, size]);
    let eyes = by_the_mouse::Eyes::of_the_title(view);
    let view = eyes.known().unwrap_or(view);
    let anew = middle::begins_anew(trace.around, after_one) || p.anew || inputs.reset || resized || eyes.known().is_none();
    let anew = p.history.breaks(Sample::new(&inputs, view, now), anew) || anew;
    let Some(motion) = view.motion(p.earlier, anew) else {
        trace.note(|d| d.decision = "camera");
        return aside(p, &NO_CAMERA);
    };
    let warp_uses_kept = hudless.is_none() && !over.is_empty();
    let warp_ready = crate::presentation::framewarp::presenter_begin(view, inputs.warp_input, anew)
        .filter(|_| {
            let fits = hudless.is_some() || warp_uses_kept;
            if !fits {
                crate::presentation::framewarp::presenter_held(crate::presentation::framewarp::Held::Interface);
            }
            fits && crate::presentation::framewarp::presenter_fits(host, size, format, &inputs.copies.depth)
        });
    if warp_ready.is_some() && !crate::presentation::framewarp::keeps_the_series() {
        if p.flushes_waiting() {
            p.catch_up(host);
        }
        p.leave_warps(|_| true);
    }
    let was_bare = p.was_bare;
    let reset = motion.reset || warp_ready.is_some() != was_bare;
    trace.note(|d| d.reset = Some(reset));
    let feature = p.feature.clone().filter(|f| f.made_for == wanted);
    let mut warp_batch = None;
    let mut failure: Option<String> = None;
    let swap_chain = p.swap_chain.raw.as_raw();
    let frame_ms = middle::between(p.step, after_one).as_secs_f32() * 1000.0;
    let mut pair = None;
    let of = feature.as_ref().map(|feature| &feature.of);
    let told = of.is_some() && crate::diag::generation_snaps::due();
    let mut given_and_made = None;
    let plain = warp_ready.is_none() && !told && !(hudless.is_some() && crate::diag::hudless_snaps::due());
    let earlier = p.earlier;
    let tried = tries::now().filter(|_| matches!(of, Some(Of::Ngx(_))));
    let repairs = || tried.map_or_else(motion_repair::direct, |tried| tried == tries::Try::Repair);
    let before = earlier.filter(|_| !reset && matches!(of, Some(Of::Ngx(_))) && repairs());
    let late = answer.and_then(|answer| p.late_queue(host, answer, plain && matches!(of, Some(Of::Ngx(_)))));
    if (late.is_none() || !over.is_empty())
        && let Err(e) = p.graphics_waits(&pictures, warp_ready.is_some())
    {
        trace.note(|d| d.decision = "queue_wait_failed");
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(error = %e, "frame generation: the generation could not wait for the swap chain's own queue; such frames are presented as they are (said once; counted)");
        }
        return aside(p, failed);
    }
    let compute = p.compute_queue(host, plain && matches!(of, Some(Of::Fsr(_))));
    let mut for_compute = None;
    let record = |list: &ID3D12GraphicsCommandList| {
        pictures.bring_to_rest(list);
        copy_in(list, Some(shown), &pictures, if late.is_some() { &[] } else { over });
        unsafe {
            if let Some(ready) = &warp_ready {
                let (captured, captured_rest) = match &hudless {
                    Some(h) => (&h.texture, crate::presentation::framegen::hudless::REST),
                    None => (&pictures.kept, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
                };
                warp_batch = crate::presentation::framewarp::presenter_prepare(
                    host,
                    list,
                    ready,
                    &crate::presentation::framewarp::Prepared {
                        captured,
                        captured_rest,
                        shown: &pictures.kept,
                        depth: &inputs.copies.depth,
                        render: inputs.render,
                        inverted: inputs.depth_inverted,
                        generated: each,
                    },
                );
            }
            let bare_used = warp_batch.is_some();
            let reset = reset || bare_used != was_bare;
            let given = if bare_used { hudless.as_ref().map_or(&pictures.kept, |h| &h.texture) } else { &pictures.kept };
            let hudless_given = if bare_used { None } else { hudless.as_ref().map(|h| &h.texture) };
            if let Some(feature) = &feature {
                let to_write: Vec<_> = pictures
                    .generated
                    .iter()
                    .map(|g| transition(g, PICTURE_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS))
                    .collect();
                list.ResourceBarrier(&to_write);
                match &feature.of {
                    Of::Ngx(ngx) => {
                        let corrected =
                            before.and_then(|before| motion_repair::record_direct(list, &inputs, view, before));
                        let evaluation = Evaluation {
                            feature: ngx,
                            pictures: &pictures,
                            inputs: &inputs,
                            depth: &inputs.copies.depth,
                            vectors: corrected.as_ref().unwrap_or(&inputs.copies.vectors),
                            view: &view,
                            clip_to_earlier: motion.to_previous,
                            earlier_to_clip: motion.to_current,
                            reset,
                            count: each,
                            hudless: hudless_given,
                            input: given,
                            tried,
                        };
                        for index in 1..=each {
                            let result = evaluate(list, &evaluation, index);
                            if !succeeded(result) {
                                failure = Some(format!("an evaluation returned {result:#x}"));
                                break;
                            }
                        }
                        drop(through.take());
                        // Not where the interface may be drawn into the picture: it would go along with the road.
                        if failure.is_none() && !reset && hudless.is_none() && over.is_empty() {
                            detail::record(list, &pictures, &inputs, evaluation.vectors, each);
                        }
                    }
                    Of::Fsr(context) => {
                        let [right, up, forward, position] = view.axes();
                        let seen_from = |before| depth_before::Of::new(&inputs, view, before).filter(|_| context.is_fsr3());
                        let of = seen_from(earlier.filter(|_| !reset));
                        let frame = crate::presentation::framegen::fsrfg::Frame {
                            swap_chain,
                            depth: depth_before::record(list, &inputs.copies, of).unwrap_or(&inputs.copies.depth),
                            vectors: &inputs.copies.vectors,
                            picture: given,
                            output: &pictures.generated[0],
                            size,
                            format,
                            render: inputs.render,
                            jitter: inputs.jitter,
                            vectors_scale: inputs.vectors_scale,
                            planes: inputs.planes,
                            fov: inputs.fov,
                            frame_ms,
                            reset,
                            position,
                            up,
                            right,
                            forward,
                            hudless: hudless_given,
                            interface_apart: !over.is_empty(),
                            still: seen_from(Some(earlier.unwrap_or(view))).map(|of| (&inputs.copies.depth, of)),
                        };
                        if let Some(queue) = compute {
                            match context.prepare(list, &frame) {
                                Ok(prepared) => for_compute = Some((queue, context, frame, prepared)),
                                Err(why) => failure = Some(why),
                            }
                        } else {
                            failure = context.generate(list, &frame).err();
                        }
                    }
                }
            }
            if for_compute.is_some() {
                return;
            }
            if feature.is_some() {
                let to_show: Vec<_> = pictures
                    .generated
                    .iter()
                    .map(|g| transition(g, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, PICTURE_REST))
                    .collect();
                list.ResourceBarrier(&to_show);
            }
            list.ResourceBarrier(&[transition(
                &pictures.kept,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                PICTURE_REST,
            )]);
            if told && failure.is_none() {
                let camera = |v: View| format!("{:?};{:?}", v.to_clip, v.to_world).replace(' ', "");
                let facts = format!(
                    "each={each} tried={} reset={} corrected={} render={}x{} scale={},{} jitter={},{} now={} before={}",
                    tried.map_or("none", tries::Try::name),
                    u32::from(reset),
                    u32::from(before.is_some()),
                    inputs.render[0],
                    inputs.render[1],
                    inputs.vectors_scale[0],
                    inputs.vectors_scale[1],
                    inputs.jitter[0],
                    inputs.jitter[1],
                    camera(view),
                    earlier.map_or_else(|| "none".to_owned(), camera),
                );
                given_and_made = crate::diag::generation_snaps::record(
                    &host.device,
                    list,
                    &[
                        ("picture", &pictures.kept, PICTURE_REST),
                        ("generated", &pictures.generated[0], PICTURE_REST),
                        ("vectors", &inputs.copies.vectors, INPUT_REST),
                        ("depth", &inputs.copies.depth, INPUT_REST),
                    ],
                    facts,
                );
            }
            if let Some(h) = &hudless
                && crate::diag::hudless_snaps::due()
            {
                pair = crate::diag::hudless_snaps::record(
                    &host.device,
                    list,
                    &pictures.kept,
                    &h.texture,
                );
            }
        }
    };
    let ran = match late {
        Some(late) => p.run_late(host, late, (&pictures, over, &inputs.copies), record),
        None => p.run_over_picture(host, record).is_some(),
    };
    if late.is_some() && (!ran || failure.is_some()) {
        late::refused(failure.as_deref().unwrap_or("a list did not run"));
    }
    if ran {
        pictures.left(for_compute.is_some());
        if let Some((queue, context, frame, prepared)) = for_compute {
            failure = p.run_on_compute(host, queue, |list| context.generate_from(list, &frame, prepared)).err();
        }
    }
    if let Some(taken) = given_and_made {
        if ran {
            crate::diag::generation_snaps::sent(host, taken);
        } else {
            crate::diag::generation_snaps::not_sent(taken);
        }
    }
    if let Some(pair) = pair {
        if ran {
            crate::diag::hudless_snaps::sent(host, pair, generator.name());
        } else {
            crate::diag::hudless_snaps::not_sent(pair);
        }
    }
    let names = GenerationNames::new(
        (
            pictures.clone(),
            inputs.copies.clone(),
            feature.clone(),
            hudless.clone(),
        ),
        shown,
        over,
    );
    let hold = frame_hold::retire(
        names,
        ran && feature.is_some()
            && failure.is_none()
            && frame_hold::wanted(generator, each, p.card.is_some()),
        |objects| p.retire(objects),
    );
    p.was_bare = ran && warp_batch.is_some();
    p.set_warp(&pictures, warp_batch.filter(|_| ran));
    if !ran && late.is_some() {
        trace.note(|d| d.decision = "list_failed");
        return aside(p, failed);
    }
    if !ran {
        trace.note(|d| d.decision = "list_failed");
        if asked_again::on() {
            p.rests("a list of ours did not run", now);
        } else {
            give_up(
                generator,
                GiveUp::ListNotRun,
                format_args!("a list of ours did not run"),
            );
        }
        return aside(p, failed);
    }
    let route = planes::after_evaluation(feature.is_some(), failure.is_none(), recover);
    if route != planes::Route::Generated {
        PASSED_THROUGH.store(true, Relaxed);
        trace.note(|d| d.decision = "evaluation_failed");
        if let Some(why) = failure {
            static SAID: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
            if !SAID[generator.index()].swap(true, Relaxed) {
                tracing::error!(
                    "{} frame generation: {why}; the frame is presented as it is (said once; counted)",
                    generator.name()
                );
            }
            p.failures += 1;
            if p.failures >= FAILURES_TO_GIVE_UP
                && (back_to_its_own_count(generator, each, &why)
                    || feature.as_ref().is_some_and(|f| f.made_for.one_a_mode_instead(&why)))
            {
                p.failures = 0;
            } else if p.failures >= FAILURES_TO_GIVE_UP {
                give_up(
                    generator,
                    GiveUp::Failures,
                    format_args!(
                        "{FAILURES_TO_GIVE_UP} generations failed in a row, the last: {why}"
                    ),
                );
            }
        }
        if route == planes::Route::Native {
            if feature.is_none() {
                static SAID: AtomicBool = AtomicBool::new(false);
                if !SAID.swap(true, Relaxed) {
                    tracing::warn!("frame generation: no matching feature, using native composition");
                }
            }
            return aside(p, failed);
        }
        failed.fetch_add(1, Relaxed);
        p.anew = true;
        p.earlier = None;
        if p.flushes_waiting() {
            p.catch_up(host);
        }
        p.show_title(host, Shown::Kept);
        p.title_shown();
        p.again = true;
        return true;
    }
    trace.note(|d| d.decision = "generated");
    crate::presentation::framegen::world_first::given_since(began, generator.name(), each, reset);
    p.failures = 0;
    p.resting = None;
    p.anew = eyes.known().is_none();
    p.earlier = eyes.known();
    RESETS.fetch_add(u64::from(reset), Relaxed);
    if trace.around.one_after {
        p.middle.goes_on_from(middle::GoesOn { inputs, hudless, eyes, made: wanted, each, most: ceiling as usize });
    }
    if reset && reset_shows_kept() {
        trace.note(|d| d.decision = "reset_kept");
        if p.flushes_waiting() {
            p.catch_up(host);
        }
        p.show_title(host, Shown::Kept);
        p.title_shown();
        p.again = true;
        return true;
    }
    GENERATED[generator.index()].fetch_add(u64::from(each), Relaxed);
    GENERATED_EACH.store(each, Relaxed);
    PASSED_THROUGH.store(false, Relaxed);
    let step = middle::step_of(between, each);
    crate::presentation::antilag::frame_rendered();
    if let Some(card) = p.card.as_mut() {
        card.reflex_frame = crate::presentation::reflex::present_handed_on(Some(&card.queue.queue));
        card.queue_frame(&pictures, p.sent, each, step, p.interval, now, hold);
        p.again = true;
        drop(presenting);
        pacer_timer::wake();
        crate::host::middle::given_to_the_generator();
        return true;
    }
    let written = p.sent;
    let frame = p.frame;
    let queued = |at: Instant, nth: u32, by: Instant| Waiting {
        at,
        shown: if nth < each { Shown::Generated(nth as usize) } else { Shown::Kept },
        pictures: pictures.clone(),
        written,
        frame,
        nth,
        last: each,
        step,
        by,
    };
    if cadence::on() {
        let by = cadence::reuse_by(now, p.interval, step);
        for nth in 0..=each {
            p.waiting.push_back(queued(now, nth, by));
        }
        crate::presentation::reflex::present_handed_on(None);
    } else {
        let start = if made_on() { made_start(&p.fence, p.sent, now, step) } else { now };
        p.show_title(host, Shown::Generated(0));
        for (k, at) in series_from(start, step, each).into_iter().enumerate().skip(1) {
            p.waiting.push_back(queued(at, k as u32, at));
        }
    }
    p.again = true;
    drop(presenting);
    pacer_timer::wake();
    crate::host::middle::given_to_the_generator();
    true
}

static STOPPED: AtomicBool = AtomicBool::new(false);

fn deferred_retire() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FG_DEFERRED_RETIRE").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation: switched off {} (COROQ_FG_DEFERRED_RETIRE)",
            if on { "without waiting, its pictures let go once the card is done with them" } else { "after a wait of 2 s at most" }
        );
        on
    })
}

fn finished(p: &Presenting) -> bool {
    let completed = unsafe { p.fence.GetCompletedValue() };
    completed >= p.sent && p.card.as_ref().is_none_or(|card| card.queue.completed() >= card.sent)
}

fn retire_stopped(presenting: &mut Option<Presenting>) {
    if CEILING.load(Relaxed) != 0 || !presenting.as_ref().is_some_and(finished) {
        return;
    }
    if let Some(mut p) = presenting.take() {
        kept::keep(&mut p);
        frame_hold::drained(&p, frame_hold::Drain::GenerationOff);
    }
    STOPPED.store(false, Relaxed);
}

pub(crate) fn before_resize() -> bool {
    if epoch_inputs_on() {
        INPUT_EPOCH.fetch_add(1, AcqRel);
    }
    let mut presenting = held(&PRESENTING);
    let Some(p) = presenting.as_mut() else { return true };
    DROPPED.fetch_add(p.waiting.len() as u64, Relaxed);
    p.waiting.clear();
    if let Some(card) = p.card.as_mut() {
        card.forget();
    }
    p.cadence = cadence::Cadence::default();
    p.made = None;
    p.anew = true;
    p.earlier = None;
    p.middle.lost();
    p.again = false;
    p.wait();
    let over = finished(p);
    if !over {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!("frame generation: the window changes size while the card still reads its pictures (waited 2 s; said once)");
        }
    }
    frame_hold::drained(p, frame_hold::Drain::Resize);
    if STOPPED.load(Relaxed) {
        retire_stopped(&mut presenting);
    }
    over
}

pub(crate) fn lets_go_of_the_chain() -> bool {
    if held(&PRESENTING).is_none() {
        return true;
    }
    before_resize();
    held(&PRESENTING).is_none()
}

pub(crate) fn leaves_the_chain() -> bool {
    before_resize();
    let mut presenting = held(&PRESENTING);
    if presenting.as_ref().is_some_and(|p| !finished(p)) {
        return false;
    }
    if let Some(p) = presenting.take() {
        frame_hold::drained(&p, frame_hold::Drain::Resize);
        STOPPED.store(false, Relaxed);
        none_is_generated();
        tracing::info!("frame generation: leaves the swap chain, which is made again; it starts again on the next one");
    }
    true
}

pub(crate) fn show_again(host: &Host) -> crate::presentation::keep_alive::Showing {
    use crate::presentation::keep_alive::Showing;
    let mut presenting = held(&PRESENTING);
    let Some(p) = presenting.as_mut() else { return Showing::Nothing };
    if !p.again || p.pictures.is_none() {
        return Showing::Nothing;
    }
    if !p.waiting.is_empty() || p.card.as_ref().is_some_and(|card| !card.waiting.is_empty()) {
        return Showing::Busy;
    }
    if p.show_as(host, Shown::Kept, true) { Showing::Shown } else { crate::host::why_not_shown() }
}

pub(crate) fn line() {
    camera::breaks_line();
    motion_repair::line();
    depth_before::line();
    edge_light::line();
    uncovered::line();
    still_light::line();
    pacer_timer::line();
    card_pace::copies_ahead::line();
    middle::line();
    mouse_line();
}

pub(crate) fn mouse_line() {
    by_the_mouse::line();
    middle_lens::line();
}

pub(crate) fn idle() -> bool {
    held(&PRESENTING).as_ref().is_none_or(|p| p.waiting.is_empty() && p.card.as_ref().is_none_or(|card| card.waiting.is_empty()))
}

fn pacer() {
    crate::host::frame_thread();
    let Some(host) = crate::host::host() else { return };
    let timer = pacer_timer::PacerTimer::new();
    let event = unsafe { windows::Win32::System::Threading::CreateEventW(None, false, false, None) }.ok();
    loop {
        match crate::host::swap_chain_queue() {
            Some(queue) => card_pace::pacer(host, queue),
            None => paces_by_the_clock(host, timer.as_ref(), event),
        }
    }
}

fn paces_by_the_clock(host: &Host, timer: Option<&pacer_timer::PacerTimer>, event: Option<windows::Win32::Foundation::HANDLE>) {
    let mut presenting = held(&PRESENTING);
    while crate::host::swap_chain_queue().is_none() {
        let now = Instant::now();
        let plan = presenting.as_mut().and_then(|p| p.plan(now));
        presenting = match plan {
            None => WAITING.wait(presenting).unwrap_or_else(|e| e.into_inner()),
            Some(Plan::Written(fence, value)) => {
                drop(presenting);
                card_pace::reached(&fence, value, event);
                held(&PRESENTING)
            }
            Some(Plan::At(at)) if at > now => pacer_timer::wait_until(timer, presenting, at),
            Some(Plan::At(at)) => {
                if let Some(p) = presenting.as_mut()
                    && let Some(w) = p.waiting.pop_front()
                {
                    let half = p.interval / (GENERATED_EACH.load(Relaxed).max(1) + 1) / 2;
                    if !cadence::on()
                        && made_on()
                        && matches!(w.shown, Shown::Generated(_))
                        && now.saturating_duration_since(w.at) > half
                    {
                        OVERDUE.fetch_add(1, Relaxed);
                        DROPPED.fetch_add(1, Relaxed);
                    } else {
                        let _zone = coroq_telemetry::zone!("frame generation: show a waiting picture");
                        p.show_from(host, &w.pictures, w.written, w.shown, false, None, Marks::None);
                        if cadence::on() {
                            p.cadence = cadence::Cadence::shown_at(at, Instant::now());
                        }
                    }
                }
                presenting
            }
        };
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let seconds = held(&LAST).replace(Instant::now()).map_or(0.0, |last| last.elapsed().as_secs_f64());
    if generated_each() == 0 && TITLE_FRAMES.load(Relaxed) == 0 {
        return;
    }
    let take = |v: &AtomicU64| v.swap(0, Relaxed) as f64;
    let per_second = |v: f64| if seconds > 0.0 { v / seconds } else { 0.0 };
    let [dlss, fsr] = [Generator::Dlss, Generator::Fsr].map(|g| g.index());
    let (presented, title) = (take(&PRESENTED), take(&TITLE_FRAMES));
    tracing::debug!(
        "  frame generation {}: per second {:.1} frames generated by DLSS and {:.1} by FSR, {:.1} presented by \
         it, {:.1} of the title's frames; per frame of the title {:.2} input copies, {:.2} presented as they are \
         for no submitted dispatch, {:.2} for no camera, {:.2} read back at once, {:.2} failed with DLSS and \
         {:.2} with FSR (generation, feature or list), {:.2} resets, {:.2} of its own pictures shown late (the \
         next frame was there), {:.2} generated pictures let go; {} inputs of lists never submitted; since the \
         start {} DLSS features and {} FSR contexts made, {} input copy pairs",
        match (running(), generated_each()) {
            (Some(generator), n) if n != 0 => format!("{} {}x", generator.name(), n + 1),
            _ => "off".to_owned(),
        },
        per_second(take(&GENERATED[dlss])),
        per_second(take(&GENERATED[fsr])),
        per_second(presented),
        per_second(title),
        take(&COPIED) / frames,
        take(&NO_INPUTS) / frames,
        take(&NO_CAMERA) / frames,
        take(&STEPPED_ASIDE) / frames,
        take(&FAILED[dlss]) / frames,
        take(&FAILED[fsr]) / frames,
        take(&RESETS) / frames,
        take(&LATE) / frames,
        take(&DROPPED) / frames,
        UNSUBMITTED.swap(0, Relaxed),
        FEATURES[dlss].load(Relaxed),
        FEATURES[fsr].load(Relaxed),
        COPIES_MADE.load(Relaxed),
    );
}

#[cfg(test)]
mod motion_scale_tests {
    use super::{former_unit_by, normalized_mv_scale};

    #[test]
    fn dlss_is_told_the_motion_and_the_jitter_in_pixels_unless_1_is_written() {
        let former = [None, Some("0"), Some("1"), Some(" 1 "), Some(""), Some("on")].map(former_unit_by);
        assert_eq!(former, [false, false, true, true, false, false]);
    }

    #[test]
    fn the_default_is_pixels_and_1_restores_the_normalised_vectors() {
        let pixels = [2.0f32, -3.0];
        let size = [2560u32, 1440];
        let normal = normalized_mv_scale(pixels, size);
        let chosen = |env: Option<&str>| if former_unit_by(env) { normal } else { pixels };
        assert_eq!(chosen(None), pixels);
        assert_eq!(chosen(Some("0")), pixels);
        assert_eq!(chosen(Some("off")), pixels);
        assert_eq!(chosen(Some("on")), pixels);
        assert_eq!(chosen(Some("1")), normal);
        assert_eq!(chosen(Some(" 1 ")), normal);
        assert_ne!(pixels, normal);
    }

    #[test]
    fn signed_pixel_motion_is_normalised_in_the_vector_grid() {
        let render = [2560, 1440];
        let display = [3840, 2160];
        let scale = normalized_mv_scale([1.0, -1.0], render);
        assert_eq!([scale[0] * 640.0, scale[1] * 360.0], [0.25, -0.25]);
        assert_eq!(normalized_mv_scale([3840.0, -2160.0], display), [1.0, -1.0]);
        assert_eq!(normalized_mv_scale([0.0; 2], display), [1.0 / 3840.0, 1.0 / 2160.0]);
    }
}

#[cfg(test)]
mod aside_tests {
    use super::{Generator, left_as_it_is};

    #[test]
    fn a_menu_of_the_title_sets_every_generator_aside() {
        for generator in [Generator::Dlss, Generator::Fsr] {
            assert_eq!(left_as_it_is(generator, false, false, false), None);
            assert_eq!(left_as_it_is(generator, false, true, false), Some("paused_menu"));
            assert_eq!(left_as_it_is(generator, false, true, true), Some("paused_menu"));
            assert_eq!(left_as_it_is(generator, true, true, true), Some("readback"));
        }
        assert_eq!(left_as_it_is(Generator::Dlss, false, false, true), Some("paused_settings"));
        assert_eq!(left_as_it_is(Generator::Fsr, false, false, true), None);
    }
}

#[cfg(test)]
mod carry_tests {
    use super::carried;

    #[test]
    fn a_miss_or_a_reset_before_breaks_the_next_frames_continuity() {
        assert!(carried(Some(None), true));
        assert!(!carried(Some(None), false));
        assert!(!carried(None, true));
        assert!(carried(Some(Some(true)), true));
        assert!(!carried(Some(Some(false)), true));
    }
}

#[cfg(test)]
mod start_tests {
    use super::{DYNAMIC, Generator, awaited_of, waits_of};

    #[test]
    fn generation_asked_for_counts_from_the_start_while_dlss_starts_beside_the_title() {
        assert!(awaited_of(1, false, true) && awaited_of(DYNAMIC, false, true));
        assert!(!awaited_of(0, false, true), "nothing is asked for");
        assert!(!awaited_of(1, true, true), "the generators have answered");
        assert!(!awaited_of(1, false, false), "no start is under way");
    }

    #[test]
    fn dlss_alone_waits_for_the_settings_menu_to_close() {
        let dlss = (Generator::Dlss, 1, false);
        assert!(waits_of(true, Some(Generator::Dlss), dlss) && waits_of(true, None, dlss));
        assert!(!waits_of(false, Some(Generator::Dlss), dlss), "the menu is closed");
        assert!(!waits_of(true, None, (Generator::Dlss, 0, false)), "nothing is asked for");
        assert!(!waits_of(true, Some(Generator::Fsr), (Generator::Fsr, 1, false)), "FSR goes on");
        assert!(!waits_of(true, Some(Generator::Xess), dlss), "XeSS goes on");
    }
}

#[cfg(test)]
mod set_to_generate_tests {
    use super::{set_to_generate_with, shown_extras};

    #[test]
    fn a_route_that_shows_no_generated_picture_yet_still_counts_as_generating() {
        for confirmed in [Some(0.0), Some(0.4), Some(2.0), None] {
            assert!(set_to_generate_with(true, false, false, 2), "{confirmed:?}");
        }
        assert_eq!(shown_extras(2, Some(0.0)), 0, "the frame limit still counts the pictures shown");
        assert!(set_to_generate_with(true, false, true, 2), "only this program's own presenter passes frames through");
    }

    #[test]
    fn nothing_set_nothing_asked_or_a_frame_passed_through_is_not_generating() {
        assert!(!set_to_generate_with(true, false, false, 0));
        assert!(!set_to_generate_with(false, false, false, 2));
        assert!(!set_to_generate_with(true, true, true, 2));
        assert!(set_to_generate_with(true, true, false, 2));
    }
}

#[cfg(test)]
mod asked_each_tests {
    use super::fill::that_fit;
    use super::{DYNAMIC, asked_each_of, given_each_of};

    #[test]
    fn dynamic_generates_fewer_for_each_image_when_one_more_is_drawn_between_two() {
        assert_eq!([40.0, 80.0].map(|drawn| that_fit(240.0, drawn, 5)), [5, 2], "6x alone, 3x with the image in the middle");
    }

    #[test]
    fn the_asked_count_is_steady_and_dynamic_counts_as_one() {
        assert_eq!(asked_each_of(0), 0);
        assert_eq!(asked_each_of(1), 1);
        assert_eq!(asked_each_of(3), 3);
        assert_eq!(asked_each_of(DYNAMIC), 1);
    }

    #[test]
    fn the_count_given_is_the_one_asked_within_what_the_card_does() {
        for asked in [0, 1, 3, DYNAMIC] {
            assert_eq!(given_each_of(asked, None), asked_each_of(asked), "nothing has looked at the card yet: {asked}");
            assert_eq!(given_each_of(asked, Some(0)), 0, "no generator: {asked}");
        }
        assert_eq!([1, 2, 3].map(|most| given_each_of(3, Some(most))), [1, 2, 3], "4x asked");
        assert_eq!([1, 2, 3].map(|most| given_each_of(1, Some(most))), [1; 3], "2x asked");
        assert_eq!(given_each_of(DYNAMIC, Some(3)), 1);
    }
}
