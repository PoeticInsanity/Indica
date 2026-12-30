// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod losses;

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::diag::capture::world_drawn_for;
use crate::diag::turns::Turns;
use crate::host::adapter;
use crate::host::frame_time::clock_us;
use crate::host::vendor_profile::{self, AMD, Chip, INTEL, Lever, NVIDIA, Setting, chip_of};
use crate::memory::card_budget;
use crate::memory::card_budget::middle_room::{self, Room};
use crate::pipeline::{AmdArch, amd_arch};
use crate::presentation::framegen::dlssfg::Generator;
use crate::presentation::framegen::offer::{self, Tier};
use crate::presentation::framegen::{self, fsrswap, streamline, swap_maker, unlocker, xefg};
use crate::presentation::upscale::regeneration;
pub(crate) use losses::{card_lost, ran_lately, sends, still_in_it, stopped_in_it, this_pc, too_many as lost_too_often};

type Drawn = Option<(Instant, f32)>;

const KNOWN_FOR: Duration = Duration::from_secs(1);
const DRAWN_WITHIN: Duration = Duration::from_secs(5);
const LEAST_BUDGET: u64 = 8 << 30;
const PART_OF_THE_NEW: f32 = 0.1;

static DRAWN: Mutex<Drawn> = Mutex::new(None);
static TAKEN_AT_US: AtomicI64 = AtomicI64::new(0);
static TAKEN: AtomicU64 = AtomicU64::new(0);
static MISSED: Mutex<Option<(Stopped, Instant)>> = Mutex::new(None);
static STOPPED: Mutex<Option<Stopped>> = Mutex::new(None);
static FOLLOWS: AtomicBool = AtomicBool::new(false);
static ALONE_SINCE_US: AtomicI64 = AtomicI64::new(0);
static FOLLOWED: AtomicBool = AtomicBool::new(false);
static START: OnceLock<Start> = OnceLock::new();
static CHOICE: OnceLock<Choice> = OnceLock::new();
static PLAYER: Mutex<Option<(Player, Instant)>> = Mutex::new(None);
#[cfg(test)]
pub(crate) static KNOWN_AT_ANY_TIME_FOR_TEST: OnceLock<()> = OnceLock::new();
static NOW: AtomicU8 = AtomicU8::new(0);
static LEAST_STEPS: AtomicU32 = AtomicU32::new(STEPS_LEFT[0]);

pub const STEPS_LEFT: [u32; 5] = [24, 20, 30, 35, 40];

const KEEPS: &str = "COROQ_MIDDLE_IMAGE_KEEPS";
pub(crate) const GENERATED: &str = "COROQ_MIDDLE_IMAGE_GENERATED";
const BY_GAIN: &str = "COROQ_MIDDLE_IMAGE_BY_GAIN";
const NEURAL: &str = "COROQ_MIDDLE_IMAGE_NEURAL";
const NEURAL_BESIDE: &str = "COROQ_NR_ASYNC";
pub const RECONSTRUCTION: &str = "dlss-rr";
pub const FSR4: &str = "fsr-4";
pub const FSR4_LIGHT: &str = "fsr-4-light";
pub const REGENERATION: &str = "COROQ_MIDDLE_IMAGE_FSR_RR";
pub const GENERATED_UNLESS_SAID: Generated = Generated::Every;

struct Upscaler {
    switch: &'static str,
    named: &'static [&'static str],
}

const UPSCALERS: [Upscaler; 4] = [
    Upscaler { switch: "COROQ_MIDDLE_IMAGE_FSR", named: &["fsr"] },
    Upscaler { switch: "COROQ_MIDDLE_IMAGE_FSR4", named: &[FSR4, FSR4_LIGHT] },
    Upscaler { switch: "COROQ_MIDDLE_IMAGE_XESS", named: &["xess"] },
    Upscaler { switch: "COROQ_MIDDLE_IMAGE_RR", named: &[RECONSTRUCTION] },
];

pub const SORTED_AHEAD: f64 = 2.0 / 3.0;
pub const SORTED_SPARE: f64 = 0.25;
pub const SORTED_MOST: f64 = 21.0;

const CLOTHES: [&str; 2] = ["COROQ_MIDDLE_IMAGE_CLOTH", "COROQ_MIDDLE_IMAGE_NEXT_CLOTH"];

const WITH_IT: [(&str, &str); 32] = [
    ("COROQ_FRAME_PAGES", "1"),
    ("COROQ_FRESH_CAMERA", "1"),
    ("COROQ_FRESH_CAMERA_EYE", "1"),
    ("COROQ_FRESH_CAMERA_LAST_LOOK", "1"),
    ("COROQ_FRESH_CAMERA_LATER", "1"),
    ("COROQ_FRESH_CAMERA_ONWARD", "1"),
    ("COROQ_FRESH_CAMERA_SHARE", "1"),
    ("COROQ_MIDDLE_IMAGE_BLUR", "1"),
    ("COROQ_MIDDLE_IMAGE_BONES", "1"),
    ("COROQ_MIDDLE_IMAGE_CALL_SOONER", "1"),
    (CLOTHES[0], "1"),
    ("COROQ_MIDDLE_IMAGE_COMPILED", "1"),
    ("COROQ_MIDDLE_IMAGE_DIRECTIONS", "1"),
    ("COROQ_MIDDLE_IMAGE_EMPTY_SHUT", "1"),
    ("COROQ_MIDDLE_IMAGE_FORESEEN", "late"),
    ("COROQ_MIDDLE_IMAGE_HISTORIES", "1"),
    (KEEPS, "light,rays,fog"),
    ("COROQ_MIDDLE_IMAGE_LAMPS", "1"),
    ("COROQ_MIDDLE_IMAGE_LEAD", "1"),
    ("COROQ_MIDDLE_IMAGE_NEXT_BODY", "1"),
    ("COROQ_MIDDLE_IMAGE_NEXT_CAMERA", "1"),
    (CLOTHES[1], "1"),
    ("COROQ_MIDDLE_IMAGE_NOTHING_TWICE", "1"),
    ("COROQ_MIDDLE_IMAGE_PLACES_TOGETHER", "1"),
    ("COROQ_MIDDLE_IMAGE_QUEUED", "1"),
    ("COROQ_MIDDLE_IMAGE_REACH_ONLY_READ", "1"),
    ("COROQ_MIDDLE_IMAGE_READ_ONCE", "1"),
    ("COROQ_MIDDLE_IMAGE_READS_SPREAD", "1"),
    ("COROQ_MIDDLE_IMAGE_STAYS", "1"),
    ("COROQ_MIDDLE_IMAGE_TABLES_ASIDE", "1"),
    ("COROQ_MIDDLE_IMAGE_TRACED_LIGHTS", "1"),
    ("COROQ_MIDDLE_IMAGE_WRITES_AT_ONCE", "1"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    NextStart,
    HeldAtStart(GivesWay),
    CardLost,
    OtherCardsScreen,
    QueueLimited,
    RaysNotTried,
    RaysNeedMemory,
    SurfacesShared,
    SettingsFillTheCard,
    CardShort,
    TooFewSteps,
    ScreenFed,
    NoneDrawn,
    NotTakenByWindows,
    NotTakenByTheCard,
    CardLate,
    NoRoom,
    GenerationHeld,
    BesideGeneration,
    WhileInTheSettings,
    BesideNeural,
    BesideFrameWarp,
    Later,
    LimitFed,
    LimitTooLow,
    LimitTooLowAlone,
    ScreenTooSlow(u32),
    Unseen,
    VirtualScreen,
    NoWorld,
    Upscaled,
    UpscaledOnce,
    Fsr4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GivesWay {
    Upscaler,
    Neural,
    Reconstruction,
    Regeneration,
    FrameWarp,
    Generation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Player {
    Auto = 1,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generated {
    Never,
    DlssTwice,
    Dlss,
    Every,
    Always,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Takes {
    pub dlss: bool,
    pub fsr: bool,
    pub xess: bool,
}

impl Generated {
    pub fn goes_with(self, by: Generator, twice: bool, takes: Takes) -> bool {
        match (self, by) {
            (Generated::Never, _) => false,
            (Generated::Always, _) => true,
            (Generated::DlssTwice, Generator::Dlss) => twice && takes.dlss,
            (Generated::Dlss | Generated::Every, Generator::Dlss) => takes.dlss,
            (Generated::Every, Generator::Fsr) => takes.fsr,
            (Generated::Every, Generator::Xess) => takes.xess,
            (Generated::DlssTwice | Generated::Dlss, Generator::Fsr | Generator::Xess) => false,
        }
    }

    pub(crate) fn takes_every_maker(self) -> bool {
        matches!(self, Generated::Every | Generated::Always)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Generates {
    pub by: Option<Generator>,
    pub twice: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Start {
    pub always: bool,
    pub gives_way: Option<GivesWay>,
    pub generates: Option<Generates>,
    pub upscaler_by_card: bool,
    pub by_fsr: bool,
    pub fsr: Option<&'static str>,
    pub regenerates: bool,
    pub rays_off: bool,
    pub sends_early: bool,
}

pub fn starts_with(start: Start) {
    let _ = START.set(start);
}

pub fn with_it(start: Start) -> impl Iterator<Item = (&'static str, &'static str)> {
    let left_out = move |switch: &str| start.rays_off && switch == KEEPS || start.sends_early && CLOTHES.contains(&switch);
    WITH_IT.into_iter().filter(move |&(switch, _)| !left_out(switch))
}

fn lock<T>(what: &'static Mutex<T>) -> MutexGuard<'static, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

struct Choice {
    word: String,
    makers: Option<Setting>,
    kept_out: Option<Stopped>,
    start: Start,
}

fn choice() -> &'static Choice {
    CHOICE.get_or_init(|| {
        let lever = Lever::MiddleImage;
        let value = std::env::var(lever.switch()).ok();
        let makers = || lever.everywhere().unwrap_or_else(|| vendor_profile::default_on(lever, vendor_profile::card()));
        let start = START.get().copied().unwrap_or_default();
        let generates = start.generates.filter(|Generates { by, .. }| !framegen::losses::holds_at_start((*by).into()));
        let start = Start { generates, ..start };
        let gives_way = start
            .gives_way
            .or_else(|| upscales_apart(start).then_some(GivesWay::Upscaler))
            .or_else(|| regenerates(start).then_some(GivesWay::Regeneration))
            .or_else(|| generates_apart(start, generated_asked()).then_some(GivesWay::Generation));
        let start = Start { gives_way, sends_early: crate::host::sends_early(vendor_profile::card().0), ..start };
        let lost = || lost_too_often().is_some() || !start.always && crate::host::flow_rests();
        let choice = choice_by(value.as_deref(), start, makers, short_of_memory, lost);
        if choice.kept_out == Some(Stopped::CardLost) && lost_too_often().is_none() {
            crate::host::flow_gave_way();
        }
        choice
    })
}

pub(crate) fn upscales_apart(start: Start) -> bool {
    upscaler_at(start, vendor_profile::card(), upscaler_of_the_card).is_some_and(unsupported)
}

fn upscaler_at(start: Start, card: (u32, u32), of_the_card: impl FnOnce() -> &'static str) -> Option<&'static str> {
    let upscaler = match start {
        Start { by_fsr: true, .. } => "fsr",
        Start { upscaler_by_card: true, .. } => of_the_card(),
        _ => return None,
    };
    Some(if matches!(upscaler, "fsr" | FSR4) { fsr_drawn(start.fsr, card) } else { upscaler })
}

fn fsr_drawn(asked: Option<&'static str>, (vendor, device): (u32, u32)) -> &'static str {
    let arch = (vendor == AMD).then(|| amd_arch(device));
    match (asked, arch) {
        (Some("fsr"), _) => "fsr",
        (_, Some(AmdArch::Rdna4)) => FSR4,
        (None, _) | (Some(FSR4), None) | (_, Some(AmdArch::Gcn | AmdArch::Rdna1 | AmdArch::Unknown)) => "fsr",
        (Some(asked), _) => asked,
    }
}

fn generates_apart(start: Start, with: Generated) -> bool {
    start.generates.is_some_and(|Generates { by, twice }| {
        let tier = offer::tier_before_device();
        !with.goes_with(generator_at_the_start(by, tier), twice, takes(tier))
    })
}

fn generator_at_the_start(asked: Option<Generator>, tier: Tier) -> Generator {
    match asked {
        None | Some(Generator::Dlss) if goes_with_dlss(tier) || unlocker::route_taken() => Generator::Dlss,
        None if swap_maker::auto_takes_xess(adapter::device_is_arc()) => Generator::Xess,
        Some(Generator::Xess) => Generator::Xess,
        _ => Generator::Fsr,
    }
}

pub fn takes(card: Tier) -> Takes {
    let (vendor, device) = vendor_profile::card();
    Takes {
        dlss: if shown_by_streamline(card) { streamline::may_take_the_middle() } else { goes_with_dlss(card) },
        fsr: fsrswap::may_take_the_middle() || !swap_maker::gives_fsr_to_amd(chip_of(vendor, device) == Some(Chip::Rdna4)),
        xess: xefg::may_take_the_middle(),
    }
}

fn shown_by_streamline(card: Tier) -> bool {
    unlocker::route_taken() || matches!(card, Tier::Rtx30 | Tier::Rtx20)
}

pub(crate) fn goes_with_dlss(card: Tier) -> bool {
    matches!(card, Tier::Rtx50 | Tier::Rtx40)
}

pub(crate) fn regenerates(start: Start) -> bool {
    start.regenerates && fsr4_by_itself() && regeneration::windows_runs_it() && !takes_regeneration()
}

pub fn takes_regeneration() -> bool {
    static TAKES: OnceLock<bool> = OnceLock::new();
    *TAKES.get_or_init(|| {
        let takes = takes_regeneration_by(std::env::var(REGENERATION).ok().as_deref());
        if takes {
            tracing::info!(
                "the image in the middle: FSR Ray Regeneration cleans it too, which no card has played yet \
                 ({REGENERATION}: off unless 1)"
            );
        }
        takes
    })
}

fn takes_regeneration_by(told: Option<&str>) -> bool {
    said(told).is_some_and(|word| means_on(&word.to_ascii_lowercase()))
}

pub fn fsr4_by_itself() -> bool {
    upscaler_of_the_card() == FSR4
}

pub(crate) fn upscaler_of_the_card() -> &'static str {
    upscaler_of(vendor_profile::card(), offer::tier_before_device, adapter::device_is_arc)
}

fn upscaler_of(card: (u32, u32), tier: impl FnOnce() -> Tier, arc: impl FnOnce() -> bool) -> &'static str {
    match card {
        (NVIDIA, _) if tier() != Tier::OtherNvidia => "dlss",
        (INTEL, _) if arc() => "xess",
        (AMD, device) if chip_of(AMD, device) == Some(Chip::Rdna4) => FSR4,
        (NVIDIA | INTEL | AMD, _) => "fsr",
        _ => "off",
    }
}

fn room_at_the_start() -> Option<Room> {
    static ROOM: OnceLock<Option<Room>> = OnceLock::new();
    *ROOM.get_or_init(|| middle_room::at_the_start(starts_without_rays()))
}

fn starts_without_rays() -> bool {
    START.get().is_some_and(|start| start.rays_off)
}

pub(crate) fn goes_by_room_alone() -> bool {
    middle_room::alone() && crate::host::middle::asked() && room_at_the_start().is_some()
}

fn short_of_memory(start: Start) -> Option<Stopped> {
    let small = || small(card_budget::pool_sharing::budget_at_the_start());
    let full = || card_budget::pool_sharing::full_with_rays(start.rays_off).then_some(Stopped::RaysNeedMemory);
    by_size_then_by_room(|| shared_or_held_back(start).or_else(full).or_else(small), room_at_the_start(), middle_room::alone())
}

fn by_size_then_by_room(by_size: impl FnOnce() -> Option<Stopped>, room: Option<Room>, alone: bool) -> Option<Stopped> {
    let short = || (room == Some(Room::Short)).then_some(Stopped::SettingsFillTheCard);
    if alone && room.is_some() { short() } else { by_size().or_else(short) }
}

fn small(budget: u64) -> Option<Stopped> {
    (1..LEAST_BUDGET).contains(&budget).then_some(Stopped::CardShort)
}

fn shared_or_held_back(start: Start) -> Option<Stopped> {
    if crate::host::middle::goes_with_shared_memory() {
        return None;
    }
    let shared = card_budget::pool_sharing::will_share(start.rays_off).then_some(Stopped::SurfacesShared);
    shared.or_else(|| card_budget::pool_sharing::will_hold_back(start.rays_off).then_some(Stopped::RaysNotTried))
}

fn choice_by(
    value: Option<&str>,
    start: Start,
    makers: impl FnOnce() -> Setting,
    shares: impl FnOnce(Start) -> Option<Stopped>,
    lost: impl FnOnce() -> bool,
) -> Choice {
    if let Some(said) = said(value) {
        return Choice { word: said.to_owned(), makers: None, kept_out: None, start };
    }
    let makers = if start.always { Setting::On } else { makers() };
    let gives_way = || shares(start).or(start.gives_way.map(Stopped::HeldAtStart));
    let at_this_start = || if start.always { None } else { gives_way() };
    let after_a_loss = || lost().then_some(Stopped::CardLost);
    let kept_out = (makers != Setting::Off).then(|| at_this_start().or_else(after_a_loss)).flatten();
    let word = match makers {
        Setting::Auto if kept_out.is_none() => "auto",
        Setting::On if kept_out.is_none() => "1",
        _ => "0",
    };
    Choice { word: word.to_owned(), makers: Some(makers), kept_out, start }
}

fn said(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|said| !said.is_empty())
}

impl Choice {
    fn by_itself(&self) -> bool {
        self.makers.is_some() && self.word != "0"
    }

    fn shows(&self) -> bool {
        self.word == "auto" || means_on(&self.word)
    }

    fn given<'a>(&self, switch: &str, value: Option<&'a str>) -> Option<&'a str> {
        let comes = || with_it(self.start).find_map(|(name, value)| (name == switch).then_some(value));
        said(value).or_else(|| comes().filter(|_| self.by_itself()))
    }
}

fn means_on(said: &str) -> bool {
    matches!(said, "1" | "on" | "true")
}

pub fn word() -> &'static str {
    &choice().word
}

pub(crate) fn turned_off_at_the_start() -> bool {
    let value = std::env::var(Lever::MiddleImage.switch()).ok();
    said(value.as_deref()).is_some_and(|word| word != "auto" && !means_on(word))
}

pub fn comes_by_itself() -> bool {
    choice().by_itself()
}

pub fn kept_out() -> Option<Stopped> {
    choice().kept_out
}

pub fn started() -> Option<bool> {
    CHOICE.get().map(Choice::shows)
}

pub fn ready() -> bool {
    started() == Some(true)
}

pub fn turn(to: Player) {
    if NOW.swap(to as u8, Ordering::Relaxed) == to as u8 {
        return;
    }
    let before = lock(&PLAYER).replace((to, Instant::now()));
    if before.is_some() || to != Player::Auto {
        tracing::info!(
            target: "coroq_gpu::host",
            ?to,
            ready = ready(),
            "the image in the middle: the player's choice (graphics.json middle_image)"
        );
    }
}

pub fn leaves_at_least(steps: u32) {
    let before = LEAST_STEPS.swap(steps, Ordering::Relaxed);
    if before != steps {
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: on Auto, it pauses where the title is left fewer than {steps} steps a second ({before} before)"
        );
    }
}

pub fn least_steps() -> u32 {
    LEAST_STEPS.load(Ordering::Relaxed)
}

pub fn by_gain() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = by_gain_if(std::env::var(BY_GAIN).ok().as_deref());
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: on Auto it goes by the rule on trial, which weighs the images it adds ({BY_GAIN}=1; off \
                 unless asked)"
            );
        }
        asked
    })
}

fn by_gain_if(told: Option<&str>) -> bool {
    said(told).is_some_and(means_on)
}

pub fn turned_off() -> bool {
    NOW.load(Ordering::Relaxed) == Player::Never as u8
}

pub(crate) fn weighed(as_it_started: bool) -> bool {
    const AUTO: u8 = Player::Auto as u8;
    const ALWAYS: u8 = Player::Always as u8;
    match NOW.load(Ordering::Relaxed) {
        AUTO => true,
        ALWAYS => false,
        _ => as_it_started,
    }
}

pub fn left_out_after_losses() -> bool {
    kept_out() == Some(Stopped::CardLost) && lost_too_often().is_some()
}

pub fn given(switch: &str) -> Option<String> {
    let value = std::env::var(switch).ok();
    choice().given(switch, value.as_deref()).map(str::to_owned)
}

pub(crate) fn asked_by_name(switch: &str) -> bool {
    said(std::env::var(switch).ok().as_deref()).is_some()
}

pub(crate) fn brings(switch: &str) -> bool {
    given(switch).is_some_and(|said| means_on(&said))
}

pub fn generated_by(told: impl Fn(&str) -> Option<String>) -> Generated {
    match said(told(GENERATED).as_deref()) {
        None | Some("auto") => GENERATED_UNLESS_SAID,
        Some(word) if word.eq_ignore_ascii_case("dlss-2x") => Generated::DlssTwice,
        Some(word) if word.eq_ignore_ascii_case("dlss") => Generated::Dlss,
        Some(word) if means_on(word) => Generated::Always,
        Some(_) => Generated::Never,
    }
}

pub fn generated_asked() -> Generated {
    static ASKED: OnceLock<Generated> = OnceLock::new();
    *ASKED.get_or_init(|| generated_by(|switch| std::env::var(switch).ok()))
}

pub fn neural_by(told: impl Fn(&str) -> Option<String>) -> bool {
    said(told(NEURAL).as_deref()).is_none_or(means_on) && !said(told(NEURAL_BESIDE).as_deref()).is_some_and(means_on)
}

pub fn neural_asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| neural_by(|switch| std::env::var(switch).ok()))
}

pub(crate) fn generated_too() -> Generated {
    static TURNS: Turns = Turns::of(GENERATED);
    if TURNS.on() { generated_asked() } else { Generated::Never }
}

pub fn room_beside_a_generator() -> bool {
    const LEAST: u32 = 2;
    static ROOMS: [OnceLock<bool>; 3] = [const { OnceLock::new() }; 3];
    let times = card_budget::config_fit::times_asked().clamp(LEAST, LEAST + ROOMS.len() as u32 - 1);
    *ROOMS[(times - LEAST) as usize].get_or_init(|| {
        let by_size = || small(card_budget::pool_sharing::budget_at_the_start());
        let room = middle_room::beside(starts_without_rays(), times);
        by_size_then_by_room(by_size, room, middle_room::alone()).is_none()
    })
}

pub fn unsupported(upscaler: &str) -> bool {
    unsupported_by(upscaler, |switch| std::env::var(switch).ok())
}

pub fn unsupported_by(upscaler: &str, told: impl Fn(&str) -> Option<String>) -> bool {
    !served(upscaler, told)
}

fn served(upscaler: &str, told: impl Fn(&str) -> Option<String>) -> bool {
    let lets_in = |word: &str| means_on(word) || word == "light" && upscaler == FSR4_LIGHT;
    let by_a_switch = |by: &Upscaler| said(told(by.switch).as_deref()).is_none_or(|word| lets_in(&word.to_ascii_lowercase()));
    matches!(upscaler, "off" | "dlss") || UPSCALERS.iter().any(|by| by.named.contains(&upscaler) && by_a_switch(by))
}

pub fn stopped_by(what: Option<Stopped>) {
    *lock(&STOPPED) = what;
}

pub fn stopped() -> Option<Stopped> {
    *lock(&STOPPED)
}

fn held_word(is_virtual: bool) -> &'static str {
    if is_virtual { "virtual_screen" } else { "screen" }
}

pub fn held() -> Option<&'static str> {
    crate::host::kept_from_the_screen().then(|| held_word(crate::host::window_on_a_virtual_one()))
}

pub fn why_none() -> Option<Stopped> {
    stopped().or_else(|| {
        let turned = lock(&PLAYER).map(|(_, at)| at.elapsed());
        let missed = *lock(&MISSED);
        let lately = |within| missed.filter(|(_, at)| at.elapsed() < within).map(|(why, _)| why);
        let tried = !weighed(word() == "auto") || follows() && lately(KNOWN_FOR).is_some();
        idle(world_drawn_for(), turned, tried, lately(DRAWN_WITHIN)).filter(|_| ready() && !turned_off() && !on_the_screen())
    })
}

fn idle(world: Option<Duration>, turned: Option<Duration>, tried: bool, missed: Option<Stopped>) -> Option<Stopped> {
    let Some(world) = world else { return Some(Stopped::NoWorld) };
    let long_enough = world.min(turned.unwrap_or(Duration::MAX)) >= DRAWN_WITHIN;
    (tried && long_enough).then(|| missed.unwrap_or(Stopped::NoneDrawn))
}

pub(crate) fn missed(why: Stopped) {
    *lock(&MISSED) = Some((why, Instant::now()));
}

pub(crate) fn last_missed() -> Option<Stopped> {
    lock(&MISSED).map(|(why, _)| why)
}

pub(crate) fn missed_since(from: Instant) -> Option<Stopped> {
    lock(&MISSED).filter(|(_, at)| *at >= from).map(|(why, _)| why)
}

pub(crate) fn answered(shown: Result<(), Stopped>) {
    match shown {
        Ok(()) => taken_by_windows(),
        Err(why) => missed(why),
    }
}

fn taken_by_windows() {
    TAKEN.fetch_add(1, Ordering::Relaxed);
    TAKEN_AT_US.store(clock_us().max(1), Ordering::Relaxed);
    *lock(&MISSED) = None;
}

pub(crate) fn taken() -> u64 {
    TAKEN.load(Ordering::Relaxed)
}

pub(crate) fn on_the_screen() -> bool {
    taken_lately(TAKEN_AT_US.load(Ordering::Relaxed), clock_us())
}

fn taken_lately(at_us: i64, now_us: i64) -> bool {
    at_us != 0 && now_us - at_us < KNOWN_FOR.as_micros() as i64
}

pub(crate) fn seen_by_the_player() -> Option<f32> {
    running().filter(|_| on_the_screen())
}

pub(crate) fn may_follow(may: bool) {
    FOLLOWS.store(may, Ordering::Relaxed);
    if may {
        losses::comes();
    }
}

pub fn follows() -> bool {
    FOLLOWS.load(Ordering::Relaxed)
}

pub(crate) fn title_image_begins(followed: bool) {
    if followed {
        FOLLOWED.store(true, Ordering::Relaxed);
        ALONE_SINCE_US.store(0, Ordering::Relaxed);
    } else if FOLLOWED.load(Ordering::Relaxed) && alone_since().is_none() {
        ALONE_SINCE_US.store(clock_us(), Ordering::Relaxed);
    }
}

pub(crate) fn alone_since() -> Option<i64> {
    Some(ALONE_SINCE_US.load(Ordering::Relaxed)).filter(|&us| us != 0)
}

pub fn drawn(card_ms: f32) {
    let mut drawn = lock(&DRAWN);
    *drawn = after(*drawn, Instant::now(), card_ms);
}

pub fn running() -> Option<f32> {
    #[cfg(test)]
    if KNOWN_AT_ANY_TIME_FOR_TEST.get().is_some() {
        return lock(&DRAWN).map(|(_, ms)| ms);
    }
    seen(*lock(&DRAWN), Instant::now())
}

pub(crate) fn shown() -> bool {
    follows() && running().is_some()
}

pub(crate) fn stood() -> String {
    let why = |why: Option<Stopped>| why.map_or_else(String::new, |why| format!(" ({why:?})"));
    let Some(choice) = CHOICE.get() else { return "not asked for yet".to_owned() };
    if !choice.shows() {
        return format!("off{}", why(choice.kept_out));
    }
    if turned_off() {
        return "off by the player".to_owned();
    }
    let ended = match DRAWN.try_lock().map(|drawn| *drawn) {
        Ok(Some((at, _))) => format!("the last one seen to end {:.1} ms before", at.elapsed().as_secs_f64() * 1e3),
        Ok(None) => "none seen to end".to_owned(),
        Err(_) => "the last one not known".to_owned(),
    };
    let sent = losses::last_sent();
    if follows() {
        return format!("on, {ended}, {sent}");
    }
    let stopped = STOPPED.try_lock().ok().and_then(|stopped| *stopped);
    format!("on, none may follow the title's image now{}, {ended}, {sent}", why(stopped))
}

pub fn update_waited(waited: Duration) {
    crate::host::update_waited(waited + super::lead::update_handed_over(waited));
}

fn seen(drawn: Drawn, now: Instant) -> Option<f32> {
    drawn.filter(|&(at, _)| now.saturating_duration_since(at) < KNOWN_FOR).map(|(_, ms)| ms)
}

fn after(drawn: Drawn, now: Instant, card_ms: f32) -> Drawn {
    let before = seen(drawn, now).unwrap_or(card_ms);
    Some((now, before + (card_ms - before) * PART_OF_THE_NEW))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
    use crate::submission::draw::title_for_test;

    const MAKERS: [(Setting, &str); 3] = [(Setting::Off, "0"), (Setting::Auto, "auto"), (Setting::On, "1")];
    const PLAIN: Start = Start {
        always: false,
        gives_way: None,
        generates: None,
        upscaler_by_card: false,
        by_fsr: false,
        fsr: None,
        regenerates: false,
        rays_off: false,
        sends_early: false,
    };

    fn chosen(value: Option<&str>, start: Start, makers: Setting) -> Choice {
        choice_by(value, start, || makers, |_| None, || false)
    }

    #[test]
    fn the_players_word_goes_before_the_makers() {
        for (makers, word) in MAKERS {
            for unsaid in [None, Some(""), Some("  ")] {
                assert_eq!(chosen(unsaid, PLAIN, makers).word, word);
            }
            for start in [PLAIN, Start { gives_way: Some(GivesWay::FrameWarp), ..PLAIN }] {
                for said in ["0", "off", "1", "auto", "price", "moved"] {
                    let chosen = choice_by(Some(&format!(" {said} ")), start, || makers, |_| Some(Stopped::RaysNotTried), || true);
                    assert_eq!((&*chosen.word, chosen.kept_out), (said, None), "the maker's is {word}, {start:?}");
                }
            }
        }
    }

    #[test]
    fn it_does_not_come_by_itself_where_it_would_be_kept_away_all_along() {
        let gives_way = Start { gives_way: Some(GivesWay::FrameWarp), ..PLAIN };
        for (makers, word) in MAKERS {
            for (start, shares, why) in [
                (gives_way, None, Stopped::HeldAtStart(GivesWay::FrameWarp)),
                (PLAIN, Some(Stopped::RaysNotTried), Stopped::RaysNotTried),
                (gives_way, Some(Stopped::SurfacesShared), Stopped::SurfacesShared),
            ] {
                let chosen = choice_by(None, start, || makers, |_| shares, || true);
                let given = WITH_IT.map(|(switch, _)| chosen.given(switch, None));
                assert_eq!((&*chosen.word, chosen.by_itself(), given), ("0", false, [None; WITH_IT.len()]), "{word}");
                assert_eq!(chosen.kept_out, (word != "0").then_some(why), "{word}: what the menu says of it");
            }
            assert_eq!(chosen(None, PLAIN, makers).kept_out, None, "{word}");
        }
    }

    #[test]
    fn a_player_who_wants_it_always_has_it_with_all_it_needs_unless_the_card_was_lost_twice() {
        let always = Start { always: true, ..PLAIN };
        for (makers, word) in MAKERS {
            for start in [always, Start { gives_way: Some(GivesWay::FrameWarp), ..always }] {
                for (lost, shown) in [(false, "1"), (true, "0")] {
                    let chosen = choice_by(None, start, || makers, |_| Some(Stopped::CardShort), || lost);
                    let given = WITH_IT.map(|(switch, _)| chosen.given(switch, None));
                    let comes = WITH_IT.map(|(_, value)| Some(value).filter(|_| !lost));
                    assert_eq!((&*chosen.word, chosen.shows(), given), (shown, !lost, comes), "{word}, {start:?}, {lost}");
                    assert_eq!(chosen.kept_out, lost.then_some(Stopped::CardLost), "{word}, {start:?}");
                }
            }
            assert_eq!(chosen(Some("0"), always, makers).word, "0", "{word}: the variable goes first");
        }
    }

    #[test]
    fn what_shows_nothing_for_a_while_has_a_reason() {
        let seconds = |s: u64| Some(Duration::from_secs(s));
        for always in [true, false] {
            let idle = |world, turned| idle(world, turned, always, Some(Stopped::NoRoom));
            assert_eq!(idle(None, None), Some(Stopped::NoWorld), "a menu or a loading screen");
            assert_eq!([idle(seconds(1), None), idle(seconds(60), seconds(1))], [None; 2], "it is about to come");
        }
        assert_eq!(idle(seconds(60), seconds(6), true, None), Some(Stopped::NoneDrawn));
        assert_eq!(idle(seconds(60), seconds(6), true, Some(Stopped::NoRoom)), Some(Stopped::NoRoom), "the last cause is named");
        assert_eq!(idle(seconds(60), None, false, None), None, "Auto weighs it, and says itself what it found");
    }

    #[test]
    fn an_image_drawn_is_on_the_screen_once_windows_took_it() {
        assert_eq!([(0, 5), (5, 10), (5, 1_000_004), (5, 1_000_005)].map(|(at, now)| taken_lately(at, now)), [false, true, true, false]);
        if !title_for_test::is_the_child() {
            let name = "an_image_drawn_is_on_the_screen_once_windows_took_it";
            return title_for_test::in_a_process_of_its_own(module_path!(), name, true);
        }
        drawn(9.0);
        missed(Stopped::NotTakenByWindows);
        assert_eq!((running(), seen_by_the_player(), last_missed()), (Some(9.0), None, Some(Stopped::NotTakenByWindows)));
        taken_by_windows();
        assert_eq!((seen_by_the_player(), last_missed()), (Some(9.0), None));
    }

    #[test]
    fn an_upscaler_left_to_the_card_is_the_one_its_maker_has_and_goes_with_it() {
        let on = |vendor, device, tier, arc| upscaler_of((vendor, device), || tier, || arc);
        for tier in [Tier::Rtx50, Tier::Rtx40, Tier::Rtx30, Tier::Rtx20, Tier::Unknown] {
            assert_eq!(on(NVIDIA, 0x2684, tier, false), "dlss", "{tier:?}");
        }
        assert_eq!(on(NVIDIA, 0x1c03, Tier::OtherNvidia, false), "fsr", "a GTX");
        assert_eq!([0x73bf, 0x744c, 0x7550].map(|device| on(AMD, device, Tier::Amd, false)), ["fsr", "fsr", FSR4]);
        assert_eq!([true, false].map(|arc| on(INTEL, 0xe20b, Tier::Intel, arc)), ["xess", "fsr"]);
        assert_eq!(on(0, 0, Tier::Unknown, false), "off", "no card is known");
        assert!(["dlss", "off", "fsr", FSR4, FSR4_LIGHT, "xess", RECONSTRUCTION].iter().all(|served| !unsupported(served)));
        assert!(!upscales_apart(PLAIN) && !regenerates(PLAIN), "the player chose, whatever the card is");
    }

    #[test]
    fn the_fsr_of_a_start_is_the_one_that_draws_on_the_card() {
        const ASKED: [Option<&str>; 4] = [None, Some("fsr"), Some(FSR4), Some(FSR4_LIGHT)];
        let at = |card, start| upscaler_at(start, card, || upscaler_of(card, || Tier::OtherNvidia, || false));
        for (name, card, drawn) in [
            ("RX 580", (AMD, 0x67df), ["fsr"; 4]),
            ("RX 5700 XT", (AMD, 0x731f), ["fsr"; 4]),
            ("RX 6600", (AMD, 0x73ff), ["fsr", "fsr", FSR4, FSR4_LIGHT]),
            ("RX 7900 XTX", (AMD, 0x744c), ["fsr", "fsr", FSR4, FSR4_LIGHT]),
            ("RX 9070 XT", (AMD, 0x7550), [FSR4, "fsr", FSR4, FSR4]),
            ("Intel chip", (INTEL, 0x7d55), ["fsr", "fsr", "fsr", FSR4_LIGHT]),
            ("GTX 1660", (NVIDIA, 0x2184), ["fsr", "fsr", "fsr", FSR4_LIGHT]),
        ] {
            for (asked, drawn) in ASKED.into_iter().zip(drawn) {
                let start = Start { fsr: asked, ..PLAIN };
                for start in [Start { by_fsr: true, ..start }, Start { upscaler_by_card: true, ..start }] {
                    assert_eq!(at(card, start), Some(drawn), "{name}, {start:?}");
                }
                assert_eq!(at(card, start), None, "{name}: another upscaler was named");
            }
        }
        let by_card = Start { upscaler_by_card: true, fsr: Some(FSR4), ..PLAIN };
        assert_eq!(upscaler_at(by_card, (INTEL, 0xe20b), || "xess"), Some("xess"), "FSR does not draw");
    }

    #[test]
    fn the_light_rebuilt_by_a_radeon_keeps_it_out_only_where_windows_runs_that() {
        const NAME: &str = "the_light_rebuilt_by_a_radeon_keeps_it_out_only_where_windows_runs_that";
        const BUILD: &str = "COROQ_TEST_WINDOWS_BUILD";
        if is_the_child() {
            let runs = upscaler_of_the_card() == FSR4 && crate::platform::windows().windows11();
            let apart = [BUILD, REGENERATION].iter().all(|named| std::env::var_os(named).is_none());
            assert_eq!(regenerates(Start { regenerates: true, ..PLAIN }), runs && apart);
            assert!(!regenerates(PLAIN), "it was not asked for");
            return;
        }
        let cards = that_are(|card| matches!(card.word, "rx9070xt" | "rx7900xtx"));
        for told in [None, Some((BUILD, "19045")), Some((REGENERATION, "1"))] {
            assert_eq!(of_cards(&cards, module_path!(), NAME, told.as_slice()).len(), 2, "{told:?}");
        }
        assert!([None, Some(""), Some("0"), Some("light")].into_iter().all(|told| !takes_regeneration_by(told)));
        assert!([Some("1"), Some(" ON ")].into_iter().all(takes_regeneration_by));
    }

    #[test]
    fn the_rule_that_weighs_what_auto_adds_is_off_unless_asked() {
        assert!([None, Some(""), Some("0"), Some("off"), Some("2")].into_iter().all(|told| !by_gain_if(told)));
        assert!([Some("1"), Some(" on "), Some("true")].into_iter().all(by_gain_if));
    }

    #[test]
    fn every_upscaler_draws_it_unless_told_not_to() {
        let [fsr, fsr4, xess, rebuilt] = UPSCALERS.map(|by| by.switch);
        let all = ["off", "dlss", "fsr", FSR4, FSR4_LIGHT, "xess", RECONSTRUCTION];
        let with = |told: &[(&str, &str)]| {
            let of = |switch: &str| told.iter().find(|(named, _)| *named == switch).map(|(_, word)| (*word).to_owned());
            all.into_iter().filter(|upscaler| served(upscaler, of)).collect::<Vec<_>>()
        };
        let nothing_said: [&[(&str, &str)]; 3] =
            [&[], &[(fsr, ""), (fsr4, ""), (xess, "  "), (rebuilt, "")], &[(fsr4, "1"), (xess, "on")]];
        for told in nothing_said {
            assert_eq!(with(told), all, "{told:?}");
        }
        let none = [(fsr, "0"), (fsr4, " Off "), (xess, "off"), (rebuilt, "0")];
        assert_eq!(with(&none), ["off", "dlss"]);
        for by in UPSCALERS {
            let kept = all.into_iter().filter(|upscaler| !by.named.contains(upscaler)).collect::<Vec<_>>();
            assert_eq!(with(&[(by.switch, "0")]), kept, "{} is its own", by.switch);
        }
        let only_light = all.into_iter().filter(|&upscaler| upscaler != FSR4).collect::<Vec<_>>();
        assert_eq!(with(&[(fsr4, " Light ")]), only_light, "not with full FSR 4");
        assert_eq!(with(&[(fsr, "light"), (xess, "light"), (rebuilt, "light")]), ["off", "dlss", FSR4, FSR4_LIGHT]);
        for never in ["auto", "native", ""] {
            assert!(!served(never, |_| Some("1".to_owned())), "{never}");
        }
    }

    #[test]
    fn every_generator_goes_with_it_when_nothing_is_said_and_a_word_names_fewer() {
        use Generator::{Dlss, Fsr, Xess};
        let by = |word: Option<&str>| generated_by(|switch| word.filter(|_| switch == GENERATED).map(str::to_owned));
        assert_eq!([None, Some(""), Some(" auto ")].map(by), [Generated::Every; 3]);
        assert_eq!([" DLSS-2x ", "dlss", " DLSS ", "1", " on ", "0", "off"].map(Some).map(by), [
            Generated::DlssTwice,
            Generated::Dlss,
            Generated::Dlss,
            Generated::Always,
            Generated::Always,
            Generated::Never,
            Generated::Never,
        ]);
        let all = Takes { dlss: true, fsr: true, xess: true };
        let goes = |with: Generated, takes: Takes| {
            [(Dlss, true), (Dlss, false), (Fsr, true), (Xess, true), (Xess, false)].map(|(by, twice)| with.goes_with(by, twice, takes))
        };
        assert_eq!(goes(Generated::Every, all), [true; 5]);
        assert_eq!(goes(Generated::Dlss, all), [true, true, false, false, false]);
        assert_eq!(goes(Generated::DlssTwice, all), [true, false, false, false, false]);
        let none = Takes { dlss: false, fsr: false, xess: false };
        for (with, each) in [(Generated::Never, false), (Generated::Always, true)] {
            assert_eq!([all, none].map(|takes| goes(with, takes)), [[each; 5]; 2], "{with:?}");
        }
        for with in [Generated::Every, Generated::Dlss, Generated::DlssTwice] {
            assert_eq!(goes(with, none), [false; 5], "{with:?}");
        }
        assert_eq!(goes(Generated::Every, Takes { dlss: false, ..all }), [false, false, true, true, true]);
        assert_eq!(goes(Generated::Every, Takes { fsr: false, ..all }), [true, true, false, true, true]);
        assert_eq!(goes(Generated::Every, Takes { xess: false, ..all }), [true, true, true, false, false]);
    }

    #[test]
    fn a_start_that_generates_keeps_it_out_on_no_card_unless_told_so() {
        const NAME: &str = "a_start_that_generates_keeps_it_out_on_no_card_unless_told_so";
        const ASKED: [Option<Generator>; 4] = [None, Some(Generator::Dlss), Some(Generator::Fsr), Some(Generator::Xess)];
        if is_the_child() {
            crate::host::install_warp_or_say_why();
            let apart = |with: Generated| {
                let of = |by: Option<Generator>, twice: bool| {
                    generates_apart(Start { generates: Some(Generates { by, twice }), ..PLAIN }, with)
                };
                assert!(ASKED.iter().all(|&by| of(by, true) == of(by, false)) || with == Generated::DlssTwice);
                assert!(!generates_apart(PLAIN, with), "nothing is generated");
                ASKED.map(|by| u8::from(of(by, true)))
            };
            println!("apart: {:?} {:?} {:?}", apart(Generated::Every), apart(Generated::Dlss), apart(Generated::Never));
            return;
        }
        let cards = that_are(|card| matches!(card.word, "rtx5080" | "rtx4090" | "rtx3070" | "rx7900xtx" | "rx9070xt" | "b580"));
        for (amds_chain, goes) in [("0", "0"), ("1", "0"), ("1", "1")] {
            let told = of_cards(&cards, module_path!(), NAME, &[("COROQ_FSR_SWAPCHAIN", amds_chain), ("COROQ_FSR_MIDDLE", goes)]);
            assert_eq!(told.len(), 6);
            for (card, said) in told {
                let dlss = if matches!(card.word, "rtx5080" | "rtx4090") { [0, 0, 1, 1] } else { [1; 4] };
                let kept_out = amds_chain == "1" && goes == "0";
                let every = match card.word {
                    "rx9070xt" | "rx7900xtx" | "rtx3070" if kept_out => [1, 1, 1, 0],
                    "b580" if kept_out => [0, 1, 1, 0],
                    _ if kept_out => [0, 0, 1, 0],
                    _ => [0; 4],
                };
                let expected = format!("apart: {every:?} {dlss:?} {:?}", [1; 4]);
                assert!(said.contains(&expected), "{}: {expected}, {said}", card.word);
            }
        }
    }

    #[test]
    fn it_does_not_come_by_itself_on_a_small_card() {
        for (budget, small_one) in [(0, false), (5 << 30, true), (7_209 << 20, true), (8 << 30, false), (15 << 30, false)] {
            assert_eq!(small(budget), small_one.then_some(Stopped::CardShort), "{budget}");
        }
    }

    #[test]
    fn what_is_chosen_at_the_start_and_the_sharing_of_the_memory_agree_on_every_card() {
        use crate::device::console::{self, Console};
        use crate::presentation::{display, upscale::dlss};
        const NAME: &str = "what_is_chosen_at_the_start_and_the_sharing_of_the_memory_agree_on_every_card";
        const SETTINGS: &str = "COROQ_TEST_START";
        const BY_ROOM: (&str, &str) = ("COROQ_MIDDLE_IMAGE_BY_ROOM", "alone");
        const BY_SIZE: (&str, &str) = ("COROQ_MIDDLE_IMAGE_BY_ROOM", "0");
        const TEN_GB: (&str, &str) = ("COROQ_CARD_EMULATE_MB", "9283");
        const SHARED: (&str, &str) = ("COROQ_MIDDLE_IMAGE_SHARED", "1");
        const BY_HAND: (&str, &str) = ("COROQ_MIDDLE_IMAGE", "1");
        const TOGETHER: (&str, &str) = ("COROQ_ALIAS_SHARE", "1");
        const APART: (&str, &str) = ("COROQ_ALIAS_SHARE", "0");
        const FREE: &str = "false None";
        if is_the_child() {
            crate::host::install_warp_or_say_why();
            let settings = std::env::var(SETTINGS).unwrap_or_default();
            let small = settings == "small";
            card_budget::ask_texture_detail(Some(u32::from(small)));
            console::set(if small { Console::SeriesS } else { Console::SeriesX });
            display::set_title_output(if small { [1920, 1080] } else { [2560, 1440] });
            dlss::ask_upscaler(Some(dlss::DLSS));
            dlss::ask_scale(2.0 / 3.0);
            let (word, kept_out, room) = (word(), kept_out(), room_at_the_start());
            let shared = card_budget::share_pool();
            assert!(room.is_some() <= middle_room::on(), "{room:?} without being asked for");
            if room.is_some() && word == "auto" {
                assert_eq!(room, Some(Room::Enough));
            }
            assert!(!shared || word == "0" || crate::host::middle::goes_with_shared_memory(), "{word}, {room:?}: none could be drawn");
            let (out, told) = (card_budget::pool_sharing::regeneration_stays_out(), card_budget::pool_sharing::keeps_regeneration_out());
            assert_eq!(out, told.is_some(), "what the menu says of FSR Ray Regeneration is what it does: {told:?}");
            println!("\nbudget: {} MB", card_budget::pool_sharing::budget_at_the_start() >> 20);
            println!("start: {word} {kept_out:?} {room:?} {shared}");
            println!("held: {} {:?}", card_budget::pool_sharing::held_back(), card_budget::pool_sharing::keeps_regeneration_out());
            return;
        }
        let of = |word: &'static str| that_are(|card| card.word == word);
        for (word, settings, set, wanted, held) in [
            ("rtx4060", "small", &[BY_SIZE][..], "0 Some(RaysNotTried) None false", "true Some(SmallCard)"),
            ("rtx4060", "small", &[BY_SIZE, APART], "0 Some(CardShort) None false", FREE),
            ("rtx4060", "small", &[BY_SIZE, SHARED], "0 Some(CardShort) None false", "true Some(SmallCard)"),
            ("rtx4060", "small", &[TOGETHER], "0 Some(SurfacesShared) None true", "false Some(SharedMemory)"),
            ("rtx4060", "small", &[], "auto None Some(Enough) false", "false Some(SmallCard)"),
            ("rtx4060", "small", &[APART], "auto None Some(Enough) false", FREE),
            ("rtx4060", "small", &[BY_HAND], "1 None Some(Enough) false", "false Some(SmallCard)"),
            ("rtx4060", "large", &[], "0 Some(SettingsFillTheCard) Some(Short) false", "true Some(SmallCard)"),
            ("rtx4060", "large", &[BY_HAND], "1 None Some(Short) false", "false Some(SmallCard)"),
            ("rx7600", "small", &[], "auto None Some(Enough) false", "false Some(SmallCard)"),
            ("a750", "small", &[], "auto None Some(Enough) false", FREE),
            ("rtx2060", "small", &[], "0 Some(RaysNotTried) None false", "true Some(SmallCard)"),
            ("rtx2060", "small", &[BY_ROOM], "0 Some(SettingsFillTheCard) Some(Short) false", "true Some(SmallCard)"),
            ("rx6700xt", "large", &[BY_SIZE], "0 Some(RaysNotTried) None false", "true Some(UntilNextStart)"),
            ("rx6700xt", "large", &[BY_SIZE, SHARED], "auto None None false", "true Some(UntilNextStart)"),
            ("rx6700xt", "large", &[TOGETHER], "0 Some(SurfacesShared) None true", "false Some(SharedMemory)"),
            ("rx6700xt", "large", &[], "auto None Some(Enough) false", "false Some(UntilNextStart)"),
            ("rx6700xt", "large", &[BY_HAND], "1 None Some(Enough) false", "false Some(UntilNextStart)"),
            ("b580", "large", &[BY_SIZE], "0 Some(RaysNeedMemory) None false", FREE),
            ("b580", "large", &[], "auto None Some(Enough) false", FREE),
            ("rtx5080", "large", &[BY_ROOM], "auto None None false", FREE),
            ("rtx5080", "large", &[TEN_GB, BY_SIZE], "0 Some(RaysNotTried) None false", "true Some(SmallCard)"),
            ("rtx5080", "large", &[TEN_GB], "auto None Some(Enough) false", "false Some(SmallCard)"),
        ] {
            let told = of_cards(&of(word), module_path!(), NAME, &[&[(SETTINGS, settings)], set].concat());
            let [(card, said)] = &told[..] else { panic!("{word}: {}", told.len()) };
            let line = |of: &str| said.lines().find_map(|line| line.strip_prefix(of)).expect("what the card says").to_owned();
            let (budget, start) = (line("budget: "), line("start: "));
            let kept = line("held: ");
            println!("{word}, {settings}, {set:?}: {budget}: {start}; {kept}");
            if budget == format!("{} MB", card.budget_mb) {
                assert_eq!((&*start, &*kept), (wanted, held), "{word}, {settings}, {set:?}");
            }
        }
    }

    #[test]
    fn the_room_opens_nothing_that_the_size_of_the_card_keeps_closed() {
        for closed in [Stopped::RaysNotTried, Stopped::RaysNeedMemory, Stopped::CardShort] {
            for room in [None, Some(Room::Enough), Some(Room::Short)] {
                assert_eq!(by_size_then_by_room(|| Some(closed), room, false), Some(closed), "{room:?}");
            }
            assert_eq!(by_size_then_by_room(|| Some(closed), Some(Room::Enough), true), None, "a play at that size");
            assert_eq!(by_size_then_by_room(|| Some(closed), None, true), Some(closed), "a card nobody looks at");
        }
        for (room, kept_out) in [(None, None), (Some(Room::Enough), None), (Some(Room::Short), Some(Stopped::SettingsFillTheCard))] {
            assert_eq!([false, true].map(|alone| by_size_then_by_room(|| None, room, alone)), [kept_out; 2], "{room:?}");
        }
    }

    #[test]
    fn a_small_card_is_answered_as_when_its_surfaces_shared_their_memory() {
        use crate::device::console::{self, Console};
        use crate::presentation::{display, upscale::dlss};
        use crate::raytracing::structures;
        const NAME: &str = "a_small_card_is_answered_as_when_its_surfaces_shared_their_memory";
        const SETTINGS: &str = "COROQ_TEST_START";
        const HELD_TO: &str = "COROQ_CARD_EMULATE_MB";
        if is_the_child() {
            let settings = std::env::var(SETTINGS).unwrap_or_default();
            let has = |word: &str| settings.split(' ').any(|said| said == word);
            structures::configure(has("rays"));
            crate::host::install_warp_or_say_why();
            starts_with(Start { always: has("on"), rays_off: !has("rays"), ..Start::default() });
            let small = has("series-s");
            card_budget::ask_texture_detail(Some(u32::from(small)));
            console::set(if small { Console::SeriesS } else { Console::SeriesX });
            display::set_title_output(if small { [1920, 1080] } else { [2560, 1440] });
            dlss::ask_upscaler(Some(dlss::DLSS));
            dlss::ask_scale(2.0 / 3.0);
            let chosen = (word(), kept_out());
            let refused = card_budget::pool_sharing::regeneration_stays_out();
            println!("\nbudget: {}", card_budget::pool_sharing::budget_at_the_start() >> 20);
            println!("answer: {chosen:?} {refused} {:?}", card_budget::pool_sharing::keeps_regeneration_out());
            return;
        }
        let mut asked = Vec::new();
        for held_to in ["7209", "9283", "10338", "10900"] {
            for rays in ["rays", "raster"] {
                for (card, console, way, room) in [
                    ("rtx5080", "series-s", "auto", ""),
                    ("rtx5080", "series-x", "auto", ""),
                    ("rtx5080", "series-s", "auto", "1"),
                    ("rtx5080", "series-x", "auto", "1"),
                    ("rtx5080", "series-s", "on", ""),
                    ("rtx5080", "series-x", "on", "1"),
                    ("rtx5080", "series-x", "on", "alone"),
                    ("rx7900xtx", "series-x", "auto", ""),
                    ("rx7900xtx", "series-s", "on", ""),
                    ("b580", "series-x", "auto", ""),
                    ("b580", "series-s", "on", ""),
                ] {
                    asked.push((held_to, card, [console, rays, way], room));
                }
            }
        }
        let answer = |&(held_to, word, settings, room): &(&'static str, &'static str, [&'static str; 3], &'static str)| {
            let set = [(HELD_TO, held_to), (SETTINGS, &settings.join(" ")), ("COROQ_MIDDLE_IMAGE_BY_ROOM", if room.is_empty() { "0" } else { room })];
            let told = of_cards(&that_are(|card| card.word == word), module_path!(), NAME, &set);
            let [(card, said)] = &told[..] else { panic!("{word}: {}", told.len()) };
            let line = |of: &str| said.lines().find_map(|line| line.strip_prefix(of)).expect("what the card says").to_owned();
            (card.vendor, line("budget: "), line("answer: "))
        };
        let mut looked = 0;
        for some in asked.chunks(6) {
            let told: Vec<_> = std::thread::scope(|scope| {
                let running: Vec<_> = some.iter().map(|case| scope.spawn(move || answer(case))).collect();
                running.into_iter().map(|run| run.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
            });
            for (&(held_to, word, [console, rays, way], room), (vendor, budget, said)) in some.iter().zip(told) {
                println!("{held_to} {word} {console} {rays} {way} {room:?}: {budget}: {said}");
                if budget != held_to {
                    continue;
                }
                looked += 1;
                let (rays, eight) = (rays == "rays", held_to == "7209");
                let closed = match (rays, vendor) {
                    (true, INTEL) => Some(Stopped::RaysNeedMemory),
                    (true, _) => Some(Stopped::RaysNotTried),
                    (false, _) => eight.then_some(Stopped::CardShort),
                };
                let chosen = if way == "on" { ("1", None) } else { (if closed.is_some() { "0" } else { "auto" }, closed) };
                let not_played = rays && vendor != INTEL;
                let under_ten = matches!(held_to, "7209" | "9283");
                let regeneration = if under_ten { regeneration::KeptOut::SmallCard } else { regeneration::KeptOut::UntilNextStart };
                let answers = |chosen: (&str, Option<Stopped>)| format!("{chosen:?} {not_played} {:?}", not_played.then_some(regeneration));
                let no_room = !room.is_empty() && chosen == ("auto", None) && said == answers(("0", Some(Stopped::SettingsFillTheCard)));
                assert!(no_room || said == answers(chosen), "{held_to}, {word}, {console}, {way}, by room {room:?}: {said}");
            }
        }
        assert!(looked > 0, "no card was held to the size asked for");
    }

    #[test]
    fn it_does_not_come_by_itself_in_the_sessions_after_a_lost_card() {
        for (makers, word) in MAKERS {
            let chosen = choice_by(None, PLAIN, || makers, |_| None, || true);
            let given = WITH_IT.map(|(switch, _)| chosen.given(switch, None));
            assert_eq!((&*chosen.word, chosen.by_itself(), given), ("0", false, [None; WITH_IT.len()]), "{word}");
            assert_eq!(chosen.kept_out, (word != "0").then_some(Stopped::CardLost), "{word}");
        }
    }

    #[test]
    fn where_a_maker_turns_it_on_all_it_needs_comes_too() {
        for (makers, word) in MAKERS {
            let (makers, players) = (chosen(None, PLAIN, makers), chosen(Some("auto"), PLAIN, makers));
            assert_eq!((makers.by_itself(), players.by_itself()), (word != "0", false), "{word}");
            for (switch, value) in WITH_IT {
                let given = |said: Option<&'static str>| (makers.given(switch, said), players.given(switch, said));
                for unsaid in [None, Some(" ")] {
                    assert_eq!(given(unsaid), ((word != "0").then_some(value), None), "{word}, {switch}");
                }
                for said in ["0", "off", "1", " fog "] {
                    assert_eq!(given(Some(said)), (Some(said.trim()), Some(said.trim())), "{word}, {switch}={said}");
                }
            }
            assert_eq!(makers.given("COROQ_MIDDLE_IMAGE_WAIT", None), None, "{word}: it does not come with it");
        }
        assert_eq!(["1", "on", "true", "0", "off", "2", "fog"].map(means_on), [true, true, true, false, false, false, false]);
    }

    #[test]
    fn without_ray_tracing_the_second_image_draws_its_own_light_and_fog() {
        let without = chosen(None, Start { rays_off: true, ..PLAIN }, Setting::Auto);
        for (switch, value) in WITH_IT {
            assert_eq!(without.given(switch, None), (switch != KEEPS).then_some(value), "{switch}");
        }
        assert_eq!(without.given(KEEPS, Some("fog")), Some("fog"), "asked by hand");
    }

    #[test]
    fn clothes_go_on_with_it_unless_each_call_leaves_in_groups() {
        for start in [PLAIN, Start { always: true, ..PLAIN }] {
            let one_batch = chosen(None, start, Setting::Auto);
            let in_groups = chosen(None, Start { sends_early: true, ..start }, Setting::Auto);
            assert!(one_batch.by_itself() && in_groups.by_itself(), "{start:?}");
            for (switch, value) in WITH_IT {
                assert_eq!(one_batch.given(switch, None), Some(value), "{switch}, {start:?}");
                assert_eq!(in_groups.given(switch, None), (!CLOTHES.contains(&switch)).then_some(value), "{switch}, {start:?}");
            }
            for switch in CLOTHES {
                assert_eq!(one_batch.given(switch, Some("0")), Some("0"), "{switch}: by hand");
                assert_eq!(in_groups.given(switch, Some("1")), Some("1"), "{switch}: by hand");
            }
        }
        assert_eq!(CLOTHES.map(|switch| chosen(Some("0"), PLAIN, Setting::Auto).given(switch, None)), [None; 2], "without it");
    }

    #[test]
    fn the_players_own_word_on_groups_decides_whether_clothes_come() {
        const NAME: &str = "the_players_own_word_on_groups_decides_whether_clothes_come";
        const GROUPS: &str = "COROQ_SEND_EARLY";
        if is_the_child() {
            let in_groups = std::env::var(GROUPS).is_ok_and(|said| said == "1");
            starts_with(Start { always: true, ..PLAIN });
            assert!(brings("COROQ_MIDDLE_IMAGE_BONES"), "the rest comes with it");
            let by_hand = CLOTHES.map(|switch| std::env::var(switch).ok());
            let comes = by_hand.map(|said| said.map_or(!in_groups, |said| said == "1"));
            assert_eq!(CLOTHES.map(brings), comes, "in groups: {in_groups}");
            return;
        }
        let cards = that_are(|card| matches!(card.word, "rtx5080" | "rx9070xt" | "b580"));
        let told: [&[(&str, &str)]; 5] =
            [&[], &[(GROUPS, "0")], &[(GROUPS, "1")], &[(GROUPS, "1"), (CLOTHES[0], "1")], &[(CLOTHES[0], "0"), (CLOTHES[1], "0")]];
        for told in told {
            assert_eq!(of_cards(&cards, module_path!(), NAME, told).len(), 3, "{told:?}");
        }
    }

    #[test]
    fn its_second_placing_is_the_short_one_unless_told_otherwise() {
        let itself = chosen(None, PLAIN, Setting::Auto);
        for part in
            ["EMPTY_SHUT", "NOTHING_TWICE", "PLACES_TOGETHER", "READ_ONCE", "READS_SPREAD", "TABLES_ASIDE", "WRITES_AT_ONCE"]
        {
            let switch = format!("COROQ_MIDDLE_IMAGE_{part}");
            assert_eq!(itself.given(&switch, None), Some("1"), "{switch}");
            assert_eq!(itself.given(&switch, Some("0")), Some("0"), "{switch}: by hand");
            assert!(with_it(PLAIN).any(|given| given == (&*switch, "1")), "{switch}: with \"On\" too");
        }
    }

    #[test]
    fn what_lost_time_on_a_card_stays_off_until_asked_by_name() {
        const SWITCH: &str = "COROQ_MIDDLE_IMAGE_SIDE_BY_SIDE";
        for start in [PLAIN, Start { always: true, ..PLAIN }] {
            for makers in [Setting::Auto, Setting::On] {
                let itself = chosen(None, start, makers);
                assert_eq!(itself.given(SWITCH, None), None, "{start:?}");
                assert_eq!(itself.given(SWITCH, Some("1")), Some("1"), "{start:?}: by hand");
            }
            assert!(with_it(start).all(|(switch, _)| switch != SWITCH), "{start:?}");
        }
    }

    #[test]
    fn with_nothing_named_the_mouse_of_the_moment_and_the_players_true_pose_come_on_together() {
        for start in [PLAIN, Start { always: true, ..PLAIN }] {
            let itself = chosen(None, start, Setting::Auto);
            assert!(itself.by_itself(), "{start:?}");
            for (switch, value) in [
                ("COROQ_FRESH_CAMERA", "1"),
                ("COROQ_FRESH_CAMERA_EYE", "1"),
                ("COROQ_FRESH_CAMERA_LAST_LOOK", "1"),
                ("COROQ_FRESH_CAMERA_LATER", "1"),
                ("COROQ_FRESH_CAMERA_ONWARD", "1"),
                ("COROQ_FRESH_CAMERA_SHARE", "1"),
                ("COROQ_MIDDLE_IMAGE_NEXT_BODY", "1"),
                ("COROQ_MIDDLE_IMAGE_FORESEEN", "late"),
            ] {
                assert_eq!(itself.given(switch, None), Some(value), "{switch}, {start:?}");
                assert_eq!(itself.given(switch, Some("0")), Some("0"), "{switch}: by hand");
            }
        }
    }

    #[test]
    fn each_thing_that_comes_with_it_asks_who_chose_it() {
        let files = [
            include_str!("../host/middle/ahead.rs"),
            include_str!("../host/middle/ahead/closed.rs"),
            include_str!("../host/middle/ahead/kept.rs"),
            include_str!("../host/middle/ahead/spread.rs"),
            include_str!("../host/middle/ahead/together.rs"),
            include_str!("../host/middle/calls.rs"),
            include_str!("../host/middle/compiled.rs"),
            include_str!("../host/middle/cost.rs"),
            include_str!("../host/middle/departs.rs"),
            include_str!("../host/middle/fresh.rs"),
            include_str!("../host/middle/histories.rs"),
            include_str!("../host/middle/light.rs"),
            include_str!("../host/middle/next_body.rs"),
            include_str!("../host/middle/next_camera.rs"),
            include_str!("../host/middle/own_lists.rs"),
            include_str!("../host/middle/queued.rs"),
            include_str!("../host/middle/still/kept.rs"),
            include_str!("between/bones.rs"),
            include_str!("between/bytes.rs"),
            include_str!("between/camera.rs"),
            include_str!("between/camera/traced.rs"),
            include_str!("between/cloth.rs"),
            include_str!("between/cloth/next.rs"),
            include_str!("between/lamps.rs"),
            include_str!("between/room.rs"),
            include_str!("../../../../apps/coroq-engine/src/hooks/frame_pages/more.rs"),
        ];
        for (switch, _) in WITH_IT {
            let asks = |file: &&str| {
                let named = format!(": &str = \"{switch}\";");
                let name = file.lines().find_map(|line| line.strip_suffix(&named))?.rsplit(' ').next()?;
                Some(["brings", "given"].iter().any(|reads| file.contains(&format!("middle_image::{reads}({name})"))))
            };
            assert_eq!(files.iter().filter_map(asks).collect::<Vec<_>>(), [true], "{switch}");
        }
    }

    #[test]
    fn what_the_extra_pictures_take_is_told_while_they_are_drawn() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(seen(None, start), None);
        let mut drawn = after(None, start, 10.0);
        assert_eq!(seen(drawn, at(999)), Some(10.0));
        assert_eq!(seen(drawn, at(1000)), None);
        drawn = after(drawn, at(25), 20.0);
        assert_eq!(seen(drawn, at(50)), Some(11.0));
        (2..200).for_each(|k| drawn = after(drawn, at(k * 25), 20.0));
        assert!((seen(drawn, at(5000)).unwrap() - 20.0).abs() < 0.01);
        assert_eq!(seen(after(drawn, at(9000), 8.0), at(9000)), Some(8.0), "a pause: what was known before is forgotten");
    }
}
