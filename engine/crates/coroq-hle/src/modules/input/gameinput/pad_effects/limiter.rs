// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex, Once, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use coroq_game::hooks::RoadSpeed;

use super::super::{hook_stop, pins};
use crate::settings::profile_text::PadEffectSettings;

pub(crate) const SWITCH: &str = "COROQ_DS_SPEED_LIMITER";

const NOTCH: f32 = 0.88;
const BACK_AFTER: Duration = Duration::from_millis(1750);

const DRIVING: usize = 0x08;
const OTHER_PEDAL: usize = 0x28;
const VEHICLE: usize = 0x08;
const VEHICLE_TAG: usize = 0xF;
const ALLOWED: usize = 0x14D;
const ID: usize = 0x9C;
const STATE: usize = 0x12;
const STATE_WITHOUT: u8 = 0x10;
const BRAKE: usize = 0x3C;
const SPEED: usize = 0xAC;
const FLAGS: usize = 0x204;

const WHOLE: u32 = 1;
const TITLE_DRIVES: [u32; 6] = [0x50, 0x51, 0x52, 0x53, 0x54, 0x5E];

type Drive = unsafe extern "system" fn(usize, usize, f32, f32, *mut f32, *mut f32, *mut f32) -> usize;
type Update = unsafe extern "system" fn(usize) -> usize;
type SetFlag = unsafe extern "system" fn(usize, u32, u8) -> usize;
type States = unsafe extern "system" fn(u32) -> usize;
type Attribute = unsafe extern "system" fn(usize, *mut [u32; 2], u64) -> usize;

struct Placed {
    base: usize,
    sites: RoadSpeed,
}

static PLACED: OnceLock<Placed> = OnceLock::new();
static HOOKED: AtomicBool = AtomicBool::new(false);
static REFUSED: AtomicBool = AtomicBool::new(false);
static CHOSEN: AtomicBool = AtomicBool::new(false);
static LIMITER: Mutex<Limiter> = Mutex::new(Limiter { refused: None, held: Vec::new() });
static FRAMES: AtomicU32 = AtomicU32::new(0);
static KNOWN: AtomicU32 = AtomicU32::new(0);
static LAST_SPEED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static KEEPS: Cell<Option<(usize, f32)>> = const { Cell::new(None) };
}

struct Limiter {
    refused: Option<Instant>,
    held: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Out,
    Keep,
    Leave,
}

impl Limiter {
    fn frame(&mut self, controls: usize, may: bool, now: Instant) -> Step {
        if !may {
            self.refused = Some(now);
        }
        let ready = self.refused.is_none_or(|at| now.saturating_duration_since(at) >= BACK_AFTER);
        let held = self.held.iter().position(|&held| held == controls);
        match (may && ready, held) {
            (true, None) => {
                self.held.push(controls);
                Step::Keep
            }
            (true, Some(_)) => Step::Keep,
            (false, Some(at)) => {
                self.held.swap_remove(at);
                Step::Leave
            }
            (false, None) => Step::Out,
        }
    }

    fn undone(&mut self, controls: usize, now: Instant) {
        self.refused = Some(now);
        self.held.retain(|&held| held != controls);
    }
}

fn limiter() -> std::sync::MutexGuard<'static, Limiter> {
    LIMITER.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Given {
    Off,
    DualSense,
    AnyPad,
}

fn given(word: &str) -> Option<Given> {
    match word.trim().to_ascii_lowercase().as_str() {
        "0" | "off" => Some(Given::Off),
        "1" | "on" => Some(Given::DualSense),
        "any" => Some(Given::AnyPad),
        _ => None,
    }
}

fn switch() -> Option<Given> {
    static SWITCHED: LazyLock<Option<Given>> = LazyLock::new(|| {
        let with = given(&std::env::var(SWITCH).ok()?)?;
        tracing::info!(?with, "the road's speed with R2 up to its notch ({SWITCH})");
        Some(with)
    });
    *SWITCHED
}

pub(crate) fn forced() -> Option<bool> {
    switch().map(|with| with != Given::Off)
}

pub(crate) fn asked(settings: &PadEffectSettings) -> bool {
    forced().unwrap_or(settings.speed_limiter)
}

pub(crate) fn placed() -> bool {
    HOOKED.load(Ordering::Acquire)
}

pub(crate) fn refused() -> bool {
    REFUSED.load(Ordering::Acquire)
}

pub(crate) fn waits(settings: &PadEffectSettings) -> bool {
    asked(settings) && !placed() && !refused() && !super::off()
}

pub(in super::super) fn choose(settings: &PadEffectSettings, dualsense_in_use: bool) {
    let pad = dualsense_in_use || switch() == Some(Given::AnyPad);
    CHOSEN.store(pad && settings.adaptive_triggers && asked(settings), Ordering::Relaxed);
}

fn wanted() -> bool {
    placed() && CHOSEN.load(Ordering::Relaxed)
}

pub(super) fn install(base: usize, sites: Option<&RoadSpeed>) {
    const WITHOUT: &str = "R2 never keeps the car to the road's speed";
    let settings = crate::settings::profile::current().dualsense;
    if !asked(&settings) {
        tracing::info!("pad effects: speed limiter: no hook in the title (off at the start): {WITHOUT}");
        return;
    }
    let Some(sites) = sites else {
        REFUSED.store(true, Ordering::Release);
        tracing::info!("pad effects: speed limiter: none for this build: {WITHOUT}");
        return;
    };
    match unsafe { place(base, sites) } {
        Ok(()) => {
            HOOKED.store(true, Ordering::Release);
            tracing::info!(
                call = format_args!("title+{:#x}", sites.drive_call.rva),
                "pad effects: speed limiter: while a DualSense's R2 stays before its notch, the title keeps the car to the \
                 road's speed ({SWITCH})"
            );
        }
        Err(why) => {
            REFUSED.store(true, Ordering::Release);
            tracing::warn!("pad effects: speed limiter: not placed ({why}): {WITHOUT}");
        }
    }
}

unsafe fn place(base: usize, sites: &RoadSpeed) -> Result<(), String> {
    let functions = [&sites.drive, &sites.update, &sites.set_flag, &sites.states, &sites.attribute];
    unsafe {
        pins::there(base, sites.code.iter().copied())?;
        pins::there(base, functions.map(|function| (function.rva, function.entry)))?;
    }
    let calls = [
        (&sites.drive_call, &sites.drive, drive as *const () as usize),
        (&sites.update_call, &sites.update, update as *const () as usize),
    ];
    for (call, function, _) in calls {
        let there = unsafe { pins::code_at(base + call.rva, &call.bytes) };
        if !there || !coroq_loader::callhook::is_call_to(&call.bytes, call.rva, function.rva) {
            return Err(format!("the call at title+{:#x} is not the one expected", call.rva));
        }
    }
    if PLACED.set(Placed { base, sites: *sites }).is_err() {
        return Err("placed twice".into());
    }
    for (call, _, hook) in calls {
        unsafe { coroq_loader::call_site(base + call.rva, &call.bytes, hook) }.map_err(|e| format!("title+{:#x}: {e}", call.rva))?;
    }
    Ok(())
}

unsafe fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

unsafe fn may(placed: &Placed, state: usize, controls: usize, [accelerate, braking]: [f32; 2]) -> bool {
    let before_the_notch = accelerate < NOTCH && braking <= 0.0;
    if !before_the_notch {
        return false;
    }
    let sites = &placed.sites;
    unsafe {
        let driving: usize = read(state + DRIVING);
        if driving == 0
            || read::<u8>(driving + ALLOWED) != 1
            || read::<u8>(state + OTHER_PEDAL) != 0
            || read::<u32>(controls + FLAGS) & sites.others != 0
        {
            return false;
        }
        let vehicle = read::<usize>(driving + VEHICLE) & !VEHICLE_TAG;
        if vehicle == 0 {
            return false;
        }
        let mut mode = [0; 2];
        std::mem::transmute::<usize, Attribute>(placed.base + sites.attribute.rva)(driving, &mut mode, sites.mode);
        if mode[1] == WHOLE && TITLE_DRIVES.contains(&mode[0]) {
            return false;
        }
        let states = std::mem::transmute::<usize, States>(placed.base + sites.states.rva)(read(vehicle + ID));
        states == 0 || read::<u8>(states + STATE) & STATE_WITHOUT == 0
    }
}

unsafe fn follow(placed: &Placed, controls: usize, on: bool) {
    let set: SetFlag = unsafe { std::mem::transmute(placed.base + placed.sites.set_flag.rva) };
    unsafe { set(controls, placed.sites.follow, u8::from(on)) };
}

unsafe fn before(placed: &Placed, state: usize, controls: usize, pedals: [f32; 2], brake: *const f32) -> bool {
    let may = wanted() && unsafe { may(placed, state, controls, pedals) };
    let step = limiter().frame(controls, may, Instant::now());
    if step != Step::Out {
        unsafe { follow(placed, controls, step == Step::Keep) };
    }
    if step != Step::Keep {
        return false;
    }
    KEEPS.set(Some((controls, unsafe { brake.read_unaligned() })));
    true
}

unsafe fn after(placed: &Placed, controls: usize) {
    if unsafe { read::<u32>(controls + FLAGS) } & placed.sites.follow == 0 {
        limiter().undone(controls, Instant::now());
        return;
    }
    let speed: f32 = unsafe { read(controls + SPEED) };
    FRAMES.fetch_add(1, Ordering::Relaxed);
    if (0.0..100.0).contains(&speed) {
        static FIRST: Once = Once::new();
        FIRST.call_once(|| {
            tracing::info!(
                "pad effects: speed limiter: it holds for the first time, the road's speed is {:.0} km/h",
                speed * 3.6
            );
        });
        KNOWN.fetch_add(1, Ordering::Relaxed);
        LAST_SPEED.store(speed.to_bits(), Ordering::Relaxed);
    }
}

unsafe extern "system" fn drive(
    state: usize,
    controls: usize,
    accelerate: f32,
    braking: f32,
    gas: *mut f32,
    brake: *mut f32,
    out: *mut f32,
) -> usize {
    let Some(placed) = PLACED.get() else {
        hook_stop::unplaced("limiter::drive");
    };
    let pedals = [accelerate, braking];
    let keeps = catch_unwind(AssertUnwindSafe(|| unsafe { before(placed, state, controls, pedals, brake) })).unwrap_or(false);
    let own: Drive = unsafe { std::mem::transmute(placed.base + placed.sites.drive.rva) };
    let result = unsafe { own(state, controls, accelerate, braking, gas, brake, out) };
    if keeps {
        KEEPS.set(None);
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { after(placed, controls) }));
    }
    result
}

unsafe extern "system" fn update(controls: usize) -> usize {
    let Some(placed) = PLACED.get() else {
        hook_stop::unplaced("limiter::update");
    };
    let own: Update = unsafe { std::mem::transmute(placed.base + placed.sites.update.rva) };
    let result = unsafe { own(controls) };
    if let Some((kept, own_brake)) = KEEPS.get()
        && kept == controls
        && unsafe { read::<u32>(controls + FLAGS) } & placed.sites.others == 0
    {
        unsafe { ((controls + BRAKE) as *mut f32).write_unaligned(own_brake) };
    }
    result
}

pub(super) fn report() {
    let (frames, known) = (FRAMES.swap(0, Ordering::Relaxed), KNOWN.swap(0, Ordering::Relaxed));
    if frames > 0 {
        tracing::info!(
            "speed limiter since the last line: it held for {frames} frames, the road's speed was known in {known}, the \
             last one {:.0} km/h",
            f32::from_bits(LAST_SPEED.load(Ordering::Relaxed)) * 3.6
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, AtomicUsize};

    use coroq_game::hooks::{GuestCall, GuestFunction};

    use super::pins::page::Page;
    use super::*;

    fn recorded() -> RoadSpeed {
        let hooks = coroq_game::hooks::find_build_hooks(pins::file::TITLE).unwrap();
        hooks.pad_effects.unwrap().road_speed.unwrap()
    }

    fn fresh() -> Limiter {
        Limiter { refused: None, held: Vec::new() }
    }

    #[test]
    fn the_limiter_is_off_until_the_player_wants_it() {
        let own = PadEffectSettings::default();
        assert!(!own.speed_limiter && !asked(&own) && !waits(&own));
        let on = PadEffectSettings { speed_limiter: true, ..own };
        assert!(asked(&on));
        for (word, with) in [
            ("0", Some(Given::Off)),
            (" On ", Some(Given::DualSense)),
            ("1", Some(Given::DualSense)),
            ("any", Some(Given::AnyPad)),
            ("", None),
            ("2", None),
        ] {
            assert_eq!(given(word), with, "{word:?}");
        }
    }

    #[test]
    fn it_lets_go_at_once_and_comes_back_after_the_titles_wait() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut limiter = fresh();
        assert_eq!(limiter.frame(1, true, at(0)), Step::Keep, "nothing stopped it yet");
        assert_eq!(limiter.frame(1, true, at(16)), Step::Keep);
        assert_eq!(limiter.frame(1, false, at(32)), Step::Leave, "past the notch");
        assert_eq!(limiter.frame(1, false, at(48)), Step::Out, "it lets go once");
        for (ms, step) in [(64, Step::Out), (1797, Step::Out), (1798, Step::Keep)] {
            assert_eq!(limiter.frame(1, true, at(ms)), step, "{ms} ms");
        }
        assert_eq!(limiter.frame(2, true, at(1800)), Step::Keep, "another driver");
        assert_eq!(limiter.frame(2, false, at(1816)), Step::Leave);
        assert_eq!(limiter.frame(1, true, at(1832)), Step::Leave, "the first one's flag is not forgotten");
        assert_eq!(limiter.frame(1, true, at(4000)), Step::Keep);
        limiter.undone(1, at(4000));
        assert_eq!(limiter.frame(1, true, at(4016)), Step::Out, "the title took the flag back");
        assert_eq!(limiter.frame(1, true, at(5750)), Step::Keep);
    }

    const DRIVE: usize = 0x80;
    const UPDATE: usize = 0x100;
    const SET_FLAG: usize = 0x140;
    const STATES: usize = 0x180;
    const ATTRIBUTE: usize = 0x1C0;
    const DRIVE_CALL: usize = 0x200;
    const DRIVE_CODE: [u8; 17] =
        [0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xD1, 0xE8, 0x74, 0x00, 0x00, 0x00, 0x48, 0x83, 0xC4, 0x28, 0xC3];
    const UPDATE_CODE: [u8; 18] = [
        0xC7, 0x81, 0xAC, 0x00, 0x00, 0x00, 0x00, 0x00, 0xA0, 0x41, 0xC7, 0x41, 0x3C, 0x00, 0x00, 0x00, 0x3F, 0xC3,
    ];
    const TITLES_BRAKE: f32 = 0.5;

    static MODE: AtomicU64 = AtomicU64::new(0);
    static STATES_AT: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "system" fn set_flag(controls: usize, flag: u32, on: u8) -> usize {
        let flags = (controls + FLAGS) as *mut u32;
        unsafe { flags.write(if on != 0 { flags.read() | flag } else { flags.read() & !flag }) };
        0
    }

    unsafe extern "system" fn states(vehicle: u32) -> usize {
        assert_eq!(vehicle, 7);
        STATES_AT.load(Ordering::Relaxed)
    }

    unsafe extern "system" fn attribute(_driving: usize, value: *mut [u32; 2], name: u64) -> usize {
        let mode = MODE.load(Ordering::Relaxed);
        unsafe { value.write(if name == 0xDCC8_7F87_0000_0000 { [mode as u32, (mode >> 32) as u32] } else { [0x51, 1] }) };
        0
    }

    fn jump(to: usize) -> Vec<u8> {
        [&[0xFF, 0x25, 0, 0, 0, 0][..], &to.to_le_bytes()].concat()
    }

    fn call(from: usize, to: usize) -> GuestCall {
        let [a, b, c, d] = (to as i32 - from as i32 - 5).to_le_bytes();
        GuestCall { rva: from, bytes: [0xE8, a, b, c, d] }
    }

    #[repr(C, align(16))]
    struct Objects {
        state: [u8; 0x40],
        driving: [u8; 0x150],
        vehicle: [u8; 0xA0],
        controls: [u8; 0x210],
        states: [u8; 0x20],
    }

    struct Car(*mut Objects);

    impl Car {
        fn new() -> Car {
            let car = Car(Box::into_raw(Box::new(Objects {
                state: [0; 0x40],
                driving: [0; 0x150],
                vehicle: [0; 0xA0],
                controls: [0; 0x210],
                states: [0; 0x20],
            })));
            let (driving, vehicle) = (car.driving(), car.vehicle());
            car.write(car.state() + DRIVING, driving);
            car.write(driving + VEHICLE, vehicle | 5);
            car.write(driving + ALLOWED, 1u8);
            car.write(vehicle + ID, 7u32);
            car
        }

        fn state(&self) -> usize {
            unsafe { (&raw const (*self.0).state).addr() }
        }

        fn driving(&self) -> usize {
            unsafe { (&raw const (*self.0).driving).addr() }
        }

        fn vehicle(&self) -> usize {
            unsafe { (&raw const (*self.0).vehicle).addr() }
        }

        fn controls(&self) -> usize {
            unsafe { (&raw const (*self.0).controls).addr() }
        }

        fn states(&self) -> usize {
            unsafe { (&raw const (*self.0).states).addr() }
        }

        fn write<T>(&self, at: usize, value: T) {
            unsafe { (at as *mut T).write_unaligned(value) };
        }

        fn frame(&self, accelerate: f32, braking: f32) -> (bool, f32) {
            let (mut gas, mut brake, mut out) = (accelerate, 0.125, 0.0);
            unsafe { drive(self.state(), self.controls(), accelerate, braking, &mut gas, &mut brake, &mut out) };
            unsafe { (read::<u32>(self.controls() + FLAGS) & 0x20 != 0, read(self.controls() + BRAKE)) }
        }

        fn alone(&self) -> (bool, f32) {
            *limiter() = fresh();
            let told = self.frame(0.5, 0.0);
            assert_eq!(self.frame(1.0, 0.0), (false, TITLES_BRAKE), "past the notch the title drives as it did");
            told
        }
    }

    impl Drop for Car {
        fn drop(&mut self) {
            drop(unsafe { Box::from_raw(self.0) });
        }
    }

    #[test]
    fn the_title_keeps_to_the_roads_speed_only_before_the_notch() {
        const KEPT: (bool, f32) = (true, 0.125);
        const LEFT: (bool, f32) = (false, TITLES_BRAKE);
        let page = Page::new(&[
            (DRIVE, &DRIVE_CODE),
            (UPDATE, &UPDATE_CODE),
            (SET_FLAG, &jump(set_flag as *const () as usize)),
            (STATES, &jump(states as *const () as usize)),
            (ATTRIBUTE, &jump(attribute as *const () as usize)),
            (DRIVE_CALL, &call(DRIVE_CALL, DRIVE).bytes),
        ]);
        let base = page.base();
        let function = |rva: usize, entry: &'static [u8]| GuestFunction { rva, entry, rip_relative: &[] };
        let sites = RoadSpeed {
            drive_call: call(DRIVE_CALL, DRIVE),
            drive: function(DRIVE, &DRIVE_CODE),
            update_call: call(DRIVE + 7, UPDATE),
            update: function(UPDATE, &UPDATE_CODE),
            set_flag: function(SET_FLAG, &[0xFF, 0x25]),
            states: function(STATES, &[0xFF, 0x25]),
            attribute: function(ATTRIBUTE, &[0xFF, 0x25]),
            code: &[(UPDATE, &UPDATE_CODE)],
            ..recorded()
        };
        for (refused, at) in [
            (RoadSpeed { code: &[(0x300, &[0xC3])], ..sites }, "title+0x300 "),
            (RoadSpeed { update: function(UPDATE, &[0xC3]), ..sites }, "title+0x100 "),
            (RoadSpeed { drive_call: call(DRIVE_CALL, UPDATE), ..sites }, "title+0x200 "),
            (RoadSpeed { update_call: call(DRIVE + 7, DRIVE), ..sites }, "title+0x87 "),
        ] {
            let why = unsafe { place(base, &refused) }.unwrap_err();
            assert!(why.contains(at), "{why}");
        }
        unsafe { place(base, &sites) }.unwrap();
        for site in [sites.drive_call, sites.update_call] {
            assert!(!unsafe { pins::code_at(base + site.rva, &site.bytes) }, "title+{:#x}", site.rva);
        }

        let car = Car::new();
        assert_eq!(car.alone(), LEFT, "the player has not asked for it");
        HOOKED.store(true, Ordering::Release);
        CHOSEN.store(true, Ordering::Relaxed);
        assert_eq!(car.alone(), KEPT);
        assert_eq!(car.frame(0.5, 0.0), LEFT, "it waits after a pull past the notch");
        *limiter() = fresh();
        assert_eq!([0.0, 0.5, 0.87].map(|pull| car.frame(pull, 0.0)), [KEPT; 3]);
        assert_eq!(car.frame(0.88, 0.0), LEFT);
        *limiter() = fresh();
        assert_eq!(car.frame(0.5, 0.1), LEFT, "the player brakes");

        for (at, why, value, usual) in [
            (car.driving() + ALLOWED, "the scripts forbid it", 0u8, 1u8),
            (car.state() + OTHER_PEDAL, "the title presses the pedal", 1, 0),
            (car.controls() + FLAGS, "the title drives", 0x04, 0),
            (car.controls() + FLAGS + 1, "the title follows a road", 0x08, 0),
        ] {
            car.write(at, value);
            assert_eq!(car.alone(), LEFT, "{why}");
            car.write(at, usual);
        }
        assert_eq!(car.alone(), KEPT);
        for (mode, told) in [(0x51 | 1 << 32, LEFT), (0x5E | 1 << 32, LEFT), (0x51 | 2 << 32, KEPT), (0x40 | 1 << 32, KEPT)] {
            MODE.store(mode, Ordering::Relaxed);
            assert_eq!(car.alone(), told, "{mode:#x}");
        }
        MODE.store(0, Ordering::Relaxed);
        STATES_AT.store(car.states(), Ordering::Relaxed);
        for (state, told) in [(0x10, LEFT), (0xEF, KEPT)] {
            car.write(car.states() + STATE, state as u8);
            assert_eq!(car.alone(), told, "{state:#x}");
        }
        car.write(car.driving() + VEHICLE, 5usize);
        assert_eq!(car.alone(), LEFT, "no vehicle");
        CHOSEN.store(false, Ordering::Relaxed);
        HOOKED.store(false, Ordering::Release);
    }

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        let Some(file) = pins::file::here() else {
            return;
        };
        let sites = recorded();
        file.holds(sites.code.iter().copied());
        file.holds([sites.drive, sites.update, sites.set_flag, sites.states, sites.attribute].map(|site| (site.rva, site.entry)));
    }
}
