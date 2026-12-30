// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ops::Deref;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use crate::modules::system::xasync::{E_INVALIDARG, E_NOTIMPL};
use crate::modules::system::xgameruntime::{HRESULT, S_OK};
use crate::settings::bindings::Bindings;
use crate::{HleExport, HleModule};

mod dualsense;
mod focus;
mod haptics;
mod lighting;
pub mod fresh;
mod gesture;
mod harness;
mod hook_stop;
mod hotplug;
pub(crate) mod kbm_ignore;
mod late;
pub mod leave_menu;
pub mod pad_effects;
pub mod pad_feel;
mod pins;
mod script;

pub use harness::{is_key_line, keys_file_followed};
pub(crate) use haptics::named_dualsense;
mod playstation;
pub(crate) mod remap;
mod route;
mod rumble;
mod side_by_side;
#[cfg(windows)]
mod sdl;
mod sdlmap;
mod stats;
pub mod speaker;
mod sprint;
pub mod stars;
mod steering;
mod sticks;
mod taps;
mod title_mix;
mod touchpad;
mod transition;
mod used_keys;
pub mod driving;
mod key_context;
pub mod native;
pub mod vehicle_camera;
pub mod mouse;
pub mod prompts;
pub mod truekeys;

pub(crate) use sdlmap::Family;

use hotplug::{Arrival, Change, Fallback, Feeds, Owner, Seats};

static TITLE_PAD_DEVICE: AtomicUsize = AtomicUsize::new(usize::MAX);
static ADOPTED: AtomicUsize = AtomicUsize::new(usize::MAX);
static TRIGGER_LEVELS: [AtomicU32; PADS] = [const { AtomicU32::new(0) }; PADS];

pub const DEVICE_DISCONNECTED: HRESULT = 0x838A_0001_u32 as i32;
pub const DEVICE_NOT_FOUND: HRESULT = 0x838A_0002_u32 as i32;
pub const READING_NOT_FOUND: HRESULT = 0x838A_0003_u32 as i32;
pub const REFERENCE_TOO_OLD: HRESULT = 0x838A_0004_u32 as i32;
const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;

const KEYBOARD_KIND: u32 = 0x10;
const GAMEPAD_KIND: u32 = 0x4_0000;
const STATUS_CONNECTED: u32 = 0x3;
const ASYNC_ENUMERATION: u32 = 1;

const MENU: u32 = 0x1;
const VIEW: u32 = 0x2;
const A: u32 = 0x4;
const B: u32 = 0x8;
const X: u32 = 0x10;
const Y: u32 = 0x20;
const UP: u32 = 0x40;
const DOWN: u32 = 0x80;
const LEFT: u32 = 0x100;
const RIGHT: u32 = 0x200;
const LEFT_SHOULDER: u32 = 0x400;
const RIGHT_SHOULDER: u32 = 0x800;
const LEFT_STICK: u32 = 0x1000;
const RIGHT_STICK: u32 = 0x2000;
const GUIDE: u32 = 0x4000;
const YAW_LEFT: u32 = 0x1_0000;
const YAW_RIGHT: u32 = 0x2_0000;
const _: () = assert!(gesture::MENU == MENU && gesture::VIEW == VIEW && gesture::GUIDE == GUIDE);

static GUIDE_SURE: AtomicU32 = AtomicU32::new(0);

static XINPUT_GUIDE: AtomicBool = AtomicBool::new(false);

static GUIDE_UNREAD: AtomicU32 = AtomicU32::new(0);

const XINPUT_GAMEPAD_GUIDE: u16 = 0x0400;

fn xinput_guide(w_buttons: u16, read_with_guide: bool) -> u32 {
    if read_with_guide && w_buttons & XINPUT_GAMEPAD_GUIDE != 0 { GUIDE } else { 0 }
}

fn slot_ways(
    way: crate::settings::profile_text::MenuOpen,
    guide_sure: bool,
    guide_unread: bool,
) -> gesture::Ways {
    use crate::settings::profile_text::MenuOpen;
    let (guide, pair) = way.ways(guide_sure);
    let pair = pair || (guide_unread && way == MenuOpen::Guide);
    gesture::Ways { guide, pair }
}

static GESTURES: Mutex<[gesture::Gesture; PADS]> = Mutex::new([const { gesture::Gesture::new() }; PADS]);

const PADS: usize = 4;
const FALLBACK: usize = PADS;
const KEYBOARD: usize = PADS + 1;
const DEVICES: usize = PADS + 2;

const HISTORY: usize = 32;
const POLL: Duration = Duration::from_millis(8);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PadState {
    buttons: u32,
    left_trigger: f32,
    right_trigger: f32,
    left_x: f32,
    left_y: f32,
    right_x: f32,
    right_y: f32,
}

impl PadState {
    fn pressed(&self) -> bool {
        self.buttons != 0
            || [self.left_trigger, self.right_trigger, self.left_x, self.left_y, self.right_x, self.right_y]
                .iter()
                .any(|v| v.abs() > 0.25)
    }
}

static HOST_PAD_USED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static HOST_PACKETS: [AtomicU64; PADS] = [const { AtomicU64::new(0) }; PADS];
static HOST_PACKET_STEPS: [AtomicU64; PADS] = [const { AtomicU64::new(0) }; PADS];

#[derive(Default)]
struct Packets {
    packet: [Option<u32>; PADS],
    down: [u32; PADS],
}

impl Packets {
    fn read(&mut self, slot: usize, packet: u32, down: u32, pad: &PadState) {
        let steps = self.packet[slot].map_or(0, |before| packet.wrapping_sub(before));
        if self.packet[slot] != Some(packet) {
            self.packet[slot] = Some(packet);
            HOST_PACKETS[slot].fetch_add(1, Ordering::Relaxed);
            HOST_PACKET_STEPS[slot].fetch_add(u64::from(steps), Ordering::Relaxed);
        }
        if down != self.down[slot] {
            tracing::debug!(
                "input edge: host slot {slot} buttons {:#06x} -> {:#06x}, triggers down (left, right) {:?} -> {:?}, \
                 packet number up {steps}",
                self.down[slot] & 0xffff,
                down & 0xffff,
                (self.down[slot] >> 16 & 1, self.down[slot] >> 17 & 1),
                (down >> 16 & 1, down >> 17 & 1),
            );
            self.down[slot] = down;
        }
        if !HOST_PAD_USED.load(Ordering::Relaxed) && pad.pressed() {
            HOST_PAD_USED.store(true, Ordering::Relaxed);
            tracing::debug!(slot, "input: a host pad is in use");
        }
    }

    fn gone(&mut self, slot: usize) {
        self.packet[slot] = None;
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct KeyState {
    scan_code: u32,
    code_point: u32,
    virtual_key: u8,
    dead_key: bool,
}

const _: () = assert!(size_of::<KeyState>() == 12 && size_of::<PadState>() == 28);

trait Source: Send {
    fn pad(&mut self, slot: usize) -> Option<PadState>;
    fn keys(&mut self) -> Vec<KeyState>;
    fn rumbler(&self) -> Rumbler;
}

type Rumbler = Box<dyn FnMut(usize, u16, u16) + Send>;

fn bindings() -> Bindings {
    use crate::settings::profile;
    if *profile::KEYS_FIXED {
        Bindings::default()
    } else {
        profile::current().keys
    }
}

fn fallback(keys: &[KeyState], read_bindings: impl FnOnce() -> Bindings) -> PadState {
    use crate::settings::bindings::{Action, Context};
    use crate::settings::profile_text::action_held;
    let on_foot = read_bindings();
    let held = |vk: u8| keys.iter().any(|k| k.virtual_key == vk);
    mouse::set_steady(action_held(&on_foot, Action::SteadyAim, held));
    shortcuts(&on_foot, held);
    let (pad, walking, focused) = if crate::settings::bindings::contexts_on() {
        let context = driving::context_now();
        mouse::set_in_vehicle(!matches!(context, Context::OnFoot | Context::Menu));
        let pad = key_context::pad(keys, context, on_foot);
        let pad = if matches!(context, Context::Vehicle | Context::Boat | Context::Aircraft) {
            let p = crate::settings::profile::current();
            let layout = if *crate::settings::profile::KEYS_FIXED { Bindings::of_context(context) } else { *p.layout(context) };
            let kind = driving::driven_type().map(steering::Kind::of);
            let pad = steering::ease_keys(pad, context != Context::Aircraft, &p.steering);
            steering::step(pad, kind, action_held(&layout, Action::MouseSteer, held), pad.buttons & LEFT_SHOULDER != 0, &p.steering)
        } else {
            let resting = crate::settings::profile_text::SteeringSettings::default();
            steering::step(steering::ease_keys(pad, false, &resting), None, false, false, &resting)
        };
        let here = (context != Context::OnFoot).then(|| key_context::layout_now(context));
        let focused = context != Context::Menu && focus::key_held(&on_foot, here.as_ref(), held);
        (pad, context == Context::OnFoot, focused)
    } else {
        let seat = driving::keyboard_seat();
        mouse::set_in_vehicle(seat != driving::Seat::OnFoot);
        let pad = fallback_with(keys, &on_foot, seat, crate::settings::bindings::at, driving::l3_keys_at_the_wheel());
        let pad = steering::ease_keys(pad, seat == driving::Seat::Driver, &crate::settings::profile::current().steering);
        let playing = !driving::paused_now();
        (pad, seat == driving::Seat::OnFoot && playing, playing && focus::key_held(&on_foot, None, held))
    };
    let mut pad = on_foot_keys(pad, keys, &on_foot, walking);
    pad.buttons = focus::clicks(pad.buttons, focused && !MENU_HELD.load(Ordering::Relaxed));
    pad
}

fn shortcuts(on_foot: &Bindings, held: impl Fn(u8) -> bool) {
    use crate::settings::bindings::Action;
    use crate::settings::profile_text::action_held;
    static WAS: Mutex<[bool; 5]> = Mutex::new([false; 5]);
    let now = [Action::SensitivityDown, Action::SensitivityUp, Action::FreeCursor, Action::FirstPerson, Action::Dlss5]
        .map(|a| action_held(on_foot, a, &held));
    let pressed = {
        let mut was = lock(&WAS);
        let pressed: [bool; 5] = std::array::from_fn(|i| now[i] && !was[i]);
        *was = now;
        pressed
    };
    if MENU_HELD.load(Ordering::Relaxed) {
        return;
    }
    if pressed[0] != pressed[1] {
        mouse::step_sensitivity(if pressed[1] { 1.15 } else { 1.0 / 1.15 });
    }
    if pressed[2] {
        mouse::toggle_free();
    }
    if pressed[3] {
        crate::settings::toggle_first_person();
    }
    if pressed[4] {
        crate::settings::dlss5_key();
    }
}

fn aim_toggle(held: f32, on: bool) -> f32 {
    static AIM: Mutex<(bool, bool)> = Mutex::new((false, false));
    let mut aim = lock(&AIM);
    let (was, latched) = &mut *aim;
    let down = held > 0.0;
    if !on {
        *was = down;
        *latched = false;
        return held;
    }
    if down && !*was {
        *latched = !*latched;
    }
    *was = down;
    if *latched { 1.0 } else { 0.0 }
}

fn on_foot_keys(mut pad: PadState, keys: &[KeyState], on_foot: &Bindings, walking: bool) -> PadState {
    use crate::settings::bindings::Action;
    use crate::settings::profile_text::action_held;
    let held = |vk: u8| keys.iter().any(|k| k.virtual_key == vk);
    let settings = crate::settings::profile::current().on_foot;
    pad.buttons |= sprint::buttons(on_foot, held, walking, settings.sprint);
    let free = !MENU_HELD.load(Ordering::Relaxed);
    pad.left_trigger = aim_toggle(pad.left_trigger, walking && free && settings.aim_toggle);
    if walking && action_held(on_foot, Action::Walk, held) {
        let reach = pad.left_x.hypot(pad.left_y);
        if reach > 0.001 {
            let scale = settings.walk_scale() / reach;
            pad.left_x *= scale;
            pad.left_y *= scale;
        }
    }
    pad
}

fn fallback_with(
    keys: &[KeyState],
    bindings: &crate::settings::bindings::Bindings,
    seat: driving::Seat,
    at: impl Fn(u16) -> u8,
    l3_at_the_wheel: bool,
) -> PadState {
    use crate::settings::bindings::Action::*;
    let wheel = seat == driving::Seat::Driver;
    let held = |vk: u8| keys.iter().any(|k| k.virtual_key == vk);
    let leaning = |vk: u8| {
        wheel && (driving::LEAN_FORWARD.contains(&vk) || driving::LEAN_BACK.contains(&vk))
    };
    let mouse_default = |a| {
        keys.iter().any(|k| {
            crate::settings::bindings::MOUSE_BUTTONS.contains(&k.virtual_key)
                && mouse::default_action(k.virtual_key) == Some(a)
                && bindings.holder(k.virtual_key, None).is_none()
        }) && mouse::enabled()
    };
    let passes = |a: crate::settings::bindings::Action, vk: u8| {
        !leaning(vk) || (l3_at_the_wheel && matches!(a, LeftStickClick))
    };
    let down = |a| {
        crate::settings::profile_text::action_held(bindings, a, |vk| passes(a, vk) && held(vk))
            || mouse_default(a)
    };
    let axis = |a| u8::from(down(a)) as f32;
    let buttons = [
        (A, self::A),
        (B, self::B),
        (X, self::X),
        (Y, self::Y),
        (Menu, MENU),
        (View, VIEW),
        (DpadUp, UP),
        (DpadDown, DOWN),
        (DpadLeft, LEFT),
        (DpadRight, RIGHT),
        (LeftShoulder, LEFT_SHOULDER),
        (RightShoulder, RIGHT_SHOULDER),
        (LeftStickClick, LEFT_STICK),
        (RightStickClick, RIGHT_STICK),
    ]
    .into_iter()
    .filter(|(a, _)| down(*a))
    .fold(0, |all, (_, bit)| all | bit);
    let pad = PadState {
        buttons,
        left_trigger: axis(LeftTrigger),
        right_trigger: axis(RightTrigger),
        left_x: axis(MoveRight) - axis(MoveLeft),
        left_y: axis(MoveUp) - axis(MoveDown),
        right_x: axis(LookRight) - axis(LookLeft),
        right_y: axis(LookUp) - axis(LookDown),
    };
    if wheel {
        let any = |vks: [u8; 2]| f32::from(u8::from(vks.iter().any(|&vk| held(vk))));
        let wheel_keys = Wheel {
            gas: axis(MoveUp),
            brake: axis(MoveDown),
            lean: any(driving::LEAN_FORWARD) - any(driving::LEAN_BACK),
            horn: held(at(driving::HORN_PLACE)),
            lights: held(at(driving::LIGHTS_PLACE)),
        };
        at_the_wheel(pad, wheel_keys)
    } else {
        pad
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Wheel {
    gas: f32,
    brake: f32,
    lean: f32,
    horn: bool,
    lights: bool,
}

fn at_the_wheel(mut pad: PadState, keys: Wheel) -> PadState {
    pad.right_trigger = pad.right_trigger.max(keys.gas);
    pad.left_trigger = pad.left_trigger.max(keys.brake);
    pad.left_y = keys.lean;
    if keys.horn {
        pad.buttons |= LEFT_STICK;
    }
    if keys.lights {
        pad.buttons |= B;
    }
    pad
}

fn with_keys(pad: PadState, keys: &PadState) -> PadState {
    let or = |pad: f32, key: f32| if key != 0.0 { key } else { pad };
    PadState {
        buttons: pad.buttons | keys.buttons,
        left_trigger: pad.left_trigger.max(keys.left_trigger),
        right_trigger: pad.right_trigger.max(keys.right_trigger),
        left_x: or(pad.left_x, keys.left_x),
        left_y: or(pad.left_y, keys.left_y),
        right_x: or(pad.right_x, keys.right_x),
        right_y: or(pad.right_y, keys.right_y),
    }
}

#[cfg(feature = "diagnostics")]
const RECORD_KEYS: [u8; 2] = [0x76, 0x77];

#[cfg(feature = "diagnostics")]
fn record_keys(mut keys: Vec<KeyState>) -> Vec<KeyState> {
    static HELD: [std::sync::atomic::AtomicBool; 2] = [const { std::sync::atomic::AtomicBool::new(false) }; 2];
    let taken = [true, coroq_gpu::diag::pass_recorder::on()];
    for (i, key) in RECORD_KEYS.into_iter().enumerate() {
        if !taken[i] {
            continue;
        }
        let held = keys.iter().any(|k| k.virtual_key == key);
        if HELD[i].swap(held, Ordering::Relaxed) != held && held {
            if i == 0 {
                coroq_gpu::diag::capture::key();
            } else {
                coroq_gpu::diag::pass_recorder::key();
            }
        }
    }
    keys.retain(|k| {
        !RECORD_KEYS
            .iter()
            .zip(taken)
            .any(|(&key, taken)| taken && k.virtual_key == key)
    });
    keys
}

const MENU_KEYS: &[(u8, u32)] = &[
    (0x79, crate::settings::TOGGLE),
    (0x26, crate::settings::UP),
    (0x28, crate::settings::DOWN),
    (0x25, crate::settings::LEFT),
    (0x27, crate::settings::RIGHT),
    (0x0D, crate::settings::CONFIRM),
    (0x1B, crate::settings::BACK),
    (0x09, crate::settings::NEXT_PAGE),
    (0x21, crate::settings::PREV_PAGE),
    (0x22, crate::settings::NEXT_PAGE),
    (0x24, crate::settings::FIRST),
    (0x23, crate::settings::LAST),
    (0x2e, crate::settings::CLEAR),
    (0x20, crate::settings::CONFIRM),
    (0x08, crate::settings::BACK),
    (b'Q', crate::settings::PREV_PAGE),
    (b'E', crate::settings::NEXT_PAGE),
    (b'C', crate::settings::SEE),
];
const MENU_BUTTONS: &[(u32, u32)] = &[
    (UP, crate::settings::UP),
    (DOWN, crate::settings::DOWN),
    (LEFT, crate::settings::LEFT),
    (RIGHT, crate::settings::RIGHT),
    (A, crate::settings::CONFIRM),
    (B, crate::settings::BACK),
    (LEFT_SHOULDER, crate::settings::PREV_PAGE),
    (RIGHT_SHOULDER, crate::settings::NEXT_PAGE),
    (X, crate::settings::CLEAR),
    (Y, crate::settings::DEFAULT),
    (MENU, crate::settings::CLOSE),
    (VIEW, crate::settings::FIND),
    (RIGHT_STICK, crate::settings::CHANGES),
];

fn menu_actions(
    virtual_keys: &[u8],
    typing: bool,
    profile: &crate::settings::profile::Profile,
) -> u32 {
    use crate::settings as menu;
    let mut held = MENU_KEYS
        .iter()
        .filter(|(vk, _)| !(typing && matches!(vk, b'Q' | b'E' | b'C' | 0x20 | 0x08)))
        .filter(|(vk, _)| virtual_keys.contains(vk))
        .fold(0, |all, (_, action)| all | action);
    if menu::profile_text::panel_key_held(virtual_keys, profile.cycle_key) {
        held |= menu::PANEL;
    }
    if menu::profile_text::panel_key_held(virtual_keys, profile.hotkey) {
        held |= menu::CYCLE;
    }
    if virtual_keys.contains(&0x09) && virtual_keys.iter().any(|k| matches!(k, 0xa0 | 0xa1)) {
        held = (held & !menu::NEXT_PAGE) | menu::PREV_PAGE;
    }
    if virtual_keys.contains(&0x0D) && virtual_keys.iter().any(|k| matches!(k, 0x11 | 0xa2 | 0xa3)) {
        held = (held & !menu::CONFIRM) | menu::CHANGES;
    }
    held
}

const SCREENSHOT_KEY: u8 = 0x7B;

fn screenshot_key(virtual_keys: &[u8], profile: &crate::settings::profile::Profile) -> bool {
    static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if profile.keys.holder(SCREENSHOT_KEY, None).is_some() || profile.cycle_key == SCREENSHOT_KEY || profile.hotkey == SCREENSHOT_KEY {
        return false;
    }
    let down = virtual_keys.contains(&SCREENSHOT_KEY);
    if HELD.swap(down, Ordering::Relaxed) != down && down {
        coroq_gpu::presentation::screenshot::request("F12");
    }
    true
}

fn menu_input(
    mut pads: [Option<PadState>; PADS],
    mut keys: Vec<KeyState>,
) -> ([Option<PadState>; PADS], Vec<KeyState>) {
    use crate::settings as menu;
    let profile = menu::profile::current();
    let virtual_keys: Vec<_> = keys.iter().map(|k| k.virtual_key).collect();
    if screenshot_key(&virtual_keys, &profile) {
        keys.retain(|k| k.virtual_key != SCREENSHOT_KEY);
    }
    truekeys::keep_f11(&mut keys);
    let mut held = menu_actions(&virtual_keys, menu::search_typing(), &profile);
    keys.retain(|k| {
        k.virtual_key == 0
            || (k.virtual_key != profile.cycle_key && k.virtual_key != profile.hotkey)
    });
    let anything = (!kbm_ignore::blocked() && !keys.is_empty())
        || pads.iter().flatten().any(|pad| pad.buttons != 0);
    let (fired, kept) = gestures(&mut pads, profile.menu_open, Instant::now());
    if let Some((slot, way)) = fired {
        held |= menu::TOGGLE;
        tracing::info!(slot, "settings menu: {} on the pad in slot {slot}: the menu opens or closes", way.name());
    }
    for (slot, pad) in pads.iter().enumerate() {
        let Some(pad) = pad else {
            continue;
        };
        let buttons = remap::navigation(slot, pad.buttons) & !remap::played_by(&remap::in_force(slot), kept[slot]);
        held |= MENU_BUTTONS
            .iter()
            .filter(|(bit, _)| buttons & bit != 0)
            .fold(0, |all, (_, action)| all | action);
        for (on, action) in [(pad.left_y > 0.5, menu::UP), (pad.left_y < -0.5, menu::DOWN), (pad.left_x < -0.5, menu::LEFT), (pad.left_x > 0.5, menu::RIGHT), (pad.left_trigger > 0.5, menu::SEE)] {
            if on {
                held |= action;
            }
        }
    }
    for pad in pads.iter_mut().flatten() {
        pad.buttons &= !GUIDE;
    }
    let script_only = harness::script_only();
    let pointer = if coroq_gpu::overlay::menu_visible() && !script_only {
        coroq_gpu::overlay::menu_pointer()
    } else {
        None
    };
    let wheel = coroq_gpu::overlay::menu_wheel();
    let wheel = if script_only { 0 } else { wheel };
    let took = menu::poll(held, anything, &virtual_keys, pointer, wheel, remap::down());
    MENU_HELD.store(took, Ordering::Relaxed);
    if took {
        (pads.map(|p| p.map(|_| PadState::default())), Vec::new())
    } else {
        (pads, keys)
    }
}

fn gestures(
    pads: &mut [Option<PadState>; PADS],
    way: crate::settings::profile_text::MenuOpen,
    now: Instant,
) -> (Option<(usize, gesture::Fired)>, [u32; PADS]) {
    let guide_chosen = way == crate::settings::profile_text::MenuOpen::Guide;
    XINPUT_GUIDE.store(guide_chosen, Ordering::Relaxed);
    let sure = GUIDE_SURE.load(Ordering::Relaxed);
    let unread = GUIDE_UNREAD.load(Ordering::Relaxed);
    let mut all = lock(&GESTURES);
    let mut fired = None;
    let mut kept = [0; PADS];
    for (slot, pad) in pads.iter_mut().enumerate() {
        let Some(pad) = pad else {
            all[slot] = gesture::Gesture::new();
            continue;
        };
        let ways = slot_ways(way, sure & (1 << slot) != 0, unread & (1 << slot) != 0);
        let raw = pad.buttons;
        let (buttons, now_fired) = all[slot].step(now, raw, ways);
        kept[slot] = raw & !buttons & !GUIDE;
        pad.buttons = buttons;
        if let Some(f) = now_fired {
            fired = fired.or(Some((slot, f)));
        }
    }
    (fired, kept)
}

fn passes_a_movie(pads: &[Option<PadState>; PADS], keys: &[KeyState], clicked: &PadState) -> bool {
    const KEYS: [u8; 4] = [0x01, 0x0D, 0x1B, 0x20];
    pads.iter().flatten().chain([clicked]).any(|pad| pad.buttons & (A | MENU) != 0)
        || keys.iter().any(|key| KEYS.contains(&key.virtual_key))
}

fn held_at_menu((pads, keys): ([Option<PadState>; PADS], Vec<KeyState>)) -> ([Option<PadState>; PADS], Vec<KeyState>) {
    if coroq_gpu::pipeline::hold_menu_devices() {
        MENU_HELD.store(true, Ordering::Relaxed);
        (pads.map(|p| p.map(|_| PadState::default())), Vec::new())
    } else {
        (pads, keys)
    }
}

#[repr(C)]
struct Table<const N: usize>([*const (); N]);
unsafe impl<const N: usize> Sync for Table<N> {}

#[repr(C)]
pub struct Object {
    vtable: &'static Table<22>,
    hub: *const Hub,
}

#[repr(C)]
pub struct Device {
    vtable: &'static Table<21>,
    hub: *const Hub,
    index: usize,
    info: DeviceInfo,
}

#[repr(C)]
#[derive(Default)]
#[allow(dead_code)]
struct DeviceInfo {
    size: u32,
    vendor: u16,
    product: u16,
    revision: u16,
    interface: u8,
    collection: u8,
    usage: [u16; 2],
    versions: [u16; 8],
    id: [u8; 32],
    root_id: [u8; 32],
    family: i32,
    capabilities: u32,
    supported_input: u32,
    rumble_motors: u32,
    rest: [u64; 26],
}

const _: () = assert!(std::mem::offset_of!(DeviceInfo, id) == 0x20);

fn kind(index: usize) -> u32 {
    if index == KEYBOARD {
        KEYBOARD_KIND
    } else {
        GAMEPAD_KIND
    }
}

impl Device {
    fn new(index: usize) -> Device {
        let id = device_id(index);
        let info = DeviceInfo {
            size: size_of::<DeviceInfo>() as u32,
            id,
            root_id: id,
            supported_input: kind(index),
            rumble_motors: if index <= FALLBACK { 0xF } else { 0 },
            ..Default::default()
        };
        Device {
            vtable: &DEVICE,
            hub: std::ptr::null(),
            index,
            info,
        }
    }

    fn hub(&self) -> &'static Hub {
        unsafe { &*self.hub }
    }
}

#[derive(PartialEq)]
enum Value {
    Pad(PadState),
    Keys(Vec<KeyState>),
}

#[repr(C)]
pub struct Reading {
    vtable: &'static Table<25>,
    refs: AtomicU32,
    device: *const Device,
    sequence: u64,
    timestamp: u64,
    value: Value,
}

impl Reading {
    fn index(&self) -> usize {
        unsafe { (*self.device).index }
    }

    fn kind(&self) -> u32 {
        match self.value {
            Value::Pad(_) => GAMEPAD_KIND,
            Value::Keys(_) => KEYBOARD_KIND,
        }
    }
}

struct Ref(NonNull<Reading>);

impl Ref {
    fn new(reading: Reading) -> Ref {
        Ref(NonNull::from(Box::leak(Box::new(reading))))
    }

    fn share(&self) -> *const Reading {
        reading_add_ref(self.0.as_ptr());
        self.0.as_ptr()
    }
}

impl Deref for Ref {
    type Target = Reading;
    fn deref(&self) -> &Reading {
        unsafe { self.0.as_ref() }
    }
}

impl Drop for Ref {
    fn drop(&mut self) {
        reading_release(self.0.as_ptr());
    }
}

type DeviceCallback = extern "system" fn(u64, *mut c_void, *const Device, u64, u32, u32);

#[derive(Clone, Copy)]
struct Registration {
    token: u64,
    device: usize,
    kind: u32,
    status: u32,
    context: usize,
    callback: DeviceCallback,
}

impl Registration {
    fn matches(&self, devices: &[Device; DEVICES], index: usize) -> bool {
        kind(index) & self.kind != 0
            && (self.device == 0 || self.device == &devices[index] as *const Device as usize)
    }

    fn event(&self, device: usize, timestamp: u64, current: u32, previous: u32) -> Event {
        Event {
            registration: *self,
            device,
            timestamp,
            current,
            previous,
        }
    }
}

struct Event {
    registration: Registration,
    device: usize,
    timestamp: u64,
    current: u32,
    previous: u32,
}

fn device_id(index: usize) -> [u8; 32] {
    let mut id = [0; 32];
    id[..4].copy_from_slice(b"kvrq");
    id[31] = index as u8 + 1;
    id
}

pub(crate) fn device_index(id: &[u8; 32]) -> Option<usize> {
    (0..DEVICES).find(|&index| device_id(index) == *id)
}

#[derive(Default)]
struct Slot {
    connected: bool,
    seated: bool,
    sequence: u64,
    history: VecDeque<Ref>,
}

struct State {
    slots: [Slot; DEVICES],
    focus: Option<focus::Pads>,
    transitions: Option<Box<transition::Monitor>>,
    callbacks: Vec<Registration>,
    pending: Vec<Event>,
    running: Vec<(u64, ThreadId)>,
    seated: Vec<usize>,
    feeds: Feeds,
    any_pad: bool,
    flight: native::flight::Flight,
    taps: taps::Taps,
    press: Option<u32>,
}

static MENU_HELD: AtomicBool = AtomicBool::new(false);

fn taps_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_KEEP_TAPS").ok().as_deref().map(str::trim) != Some("0");
        tracing::info!(
            on,
            "input: a short key press waits for the title's next read through a hitch (COROQ_KEEP_TAPS=0: off)"
        );
        on
    })
}

pub struct Hub {
    object: Object,
    devices: [Device; DEVICES],
    source: Mutex<Box<dyn Source>>,
    rumbler: Mutex<Rumbler>,
    rumble: [AtomicU64; PADS],
    state: Mutex<State>,
    returned: Condvar,
}

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

unsafe impl Send for Hub {}
unsafe impl Sync for Hub {}

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn now() -> u64 {
    START.elapsed().as_micros() as u64
}

impl Hub {
    fn new(source: Box<dyn Source>) -> &'static Hub {
        let hub = Box::into_raw(Box::new(Hub {
            object: Object {
                vtable: &INPUT,
                hub: std::ptr::null(),
            },
            devices: std::array::from_fn(Device::new),
            rumbler: Mutex::new(source.rumbler()),
            rumble: [const { AtomicU64::new(0) }; PADS],
            source: Mutex::new(source),
            state: Mutex::new(State {
                slots: Default::default(),
                focus: (*focus::ENABLED).then(Default::default),
                transitions: None,
                callbacks: Vec::new(),
                pending: Vec::new(),
                running: Vec::new(),
                seated: Vec::new(),
                feeds: Feeds::default(),
                any_pad: false,
                flight: native::flight::Flight::default(),
                taps: taps::Taps::default(),
                press: None,
            }),
            returned: Condvar::new(),
        }));
        unsafe {
            (*hub).object.hub = hub;
            for device in &mut (*hub).devices {
                device.hub = hub;
            }
            &*hub
        }
    }

    fn start(source: Box<dyn Source>) -> &'static Hub {
        let hub = Hub::new(source);
        transition::start(hub);
        coroq_gpu::on_every_report(stats::report);
        coroq_gpu::submission::queue::on_present(stats::presented);
        let mut filter = kbm_ignore::Filter::default();
        let new_keys_apart = used_keys::on();
        hub.poll(&mut filter);
        std::thread::spawn(move || {
            coroq_telemetry::thread_name("gameinput: poll");
            crate::modules::system::placement::title_thread();
            fresh::go_first();
            fresh::POLLING.store(true, Ordering::Relaxed);
            loop {
                let turn = fresh::FRESH.next_turn(POLL);
                hub.poll(&mut filter);
                fresh::FRESH.served(turn);
            }
        });
        if new_keys_apart {
            std::thread::spawn(|| {
                coroq_telemetry::thread_name("gameinput: new keys");
                let mut quiet = used_keys::Quiet::default();
                loop {
                    std::thread::sleep(POLL);
                    if host::new_key(&mut quiet) {
                        fresh::FRESH.wake();
                    }
                }
            });
        }
        std::thread::spawn(move || {
            coroq_telemetry::thread_name("gameinput: rumble");
            let mut accent = lighting::Accent::default();
            let mut motors = rumble::Motors::default();
            loop {
                std::thread::sleep(POLL);
                hub.rumble(&mut motors, &mut accent);
            }
        });
        hub
    }

    fn rumble(&self, motors: &mut rumble::Motors, accent: &mut lighting::Accent) {
        rumble::look();
        let mut strongest: Option<(u16, u16)> = None;
        for (slot, wanted) in self.rumble.iter().enumerate() {
            let wanted = wanted.swap(0, Ordering::Relaxed);
            let call = (wanted & RUMBLE_SET != 0).then(|| {
                let speeds = ((wanted >> 16) as u16, wanted as u16);
                if strongest.is_none_or(|(low, high)| low.max(high) < speeds.0.max(speeds.1)) {
                    strongest = Some(speeds);
                }
                (speeds.0, speeds.1, TRIGGER_LEVELS[slot].load(Ordering::Relaxed))
            });
            let another_pad = rumble::TRADED.take(slot);
            if let Some((low, high, _)) = motors.step(slot, call, rumble::laid_down(slot), another_pad) {
                (lock(&self.rumbler))(slot, low, high);
            }
            if !remap::here(slot) {
                motors.gone(slot);
            }
        }
        accent.tick(strongest);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn poll(&self, filter: &mut kbm_ignore::Filter) {
        stats::poll_begins();
        truekeys::poll();
        let (pads, keys) = {
            let asked = Instant::now();
            let mut source = lock(&self.source);
            let wait = asked.elapsed();
            let pads: [_; PADS] = std::array::from_fn(|slot| source.pad(slot));
            filter.begin_poll(remap::any_pad());
            let typed = Instant::now();
            let keys = source.keys();
            stats::poll_host(wait, typed.elapsed());
            (pads, keys)
        };
        let (pads, keys, clicked) = filter.route(keys, mouse::pad_now(), |keys| {
            #[cfg(feature = "diagnostics")]
            let keys = record_keys(keys);
            held_at_menu(menu_input(pads, keys))
        });
        if crate::opening_movies::shown() {
            crate::opening_movies::note(passes_a_movie(&pads, &keys, &clicked));
        }
        let (events, seated) = {
            let mut state = self.state();
            let events = state.poll(&self.devices, pads, keys, bindings, || clicked, now());
            (events, std::mem::take(&mut state.seated))
        };
        stats::polled();
        self.deliver(events);
        for index in seated {
            crate::modules::online::xuser::device_seated(device_id(index));
        }
    }

    fn deliver(&self, events: Vec<Event>) {
        let me = std::thread::current().id();
        for e in events {
            let r = e.registration;
            {
                let mut state = self.state();
                if !state.callbacks.iter().any(|c| c.token == r.token) {
                    continue;
                }
                state.running.push((r.token, me));
            }
            (r.callback)(
                r.token,
                r.context as *mut c_void,
                &self.devices[e.device],
                e.timestamp,
                e.current,
                e.previous,
            );
            let mut state = self.state();
            if let Some(i) = state.running.iter().position(|&x| x == (r.token, me)) {
                state.running.swap_remove(i);
            }
            self.returned.notify_all();
        }
    }

    fn index(&self, device: *const Device) -> Option<usize> {
        self.devices.iter().position(|d| std::ptr::eq(d, device))
    }
}

impl State {
    fn poll(
        &mut self,
        devices: &[Device; DEVICES],
        mut pads: [Option<PadState>; PADS],
        keys: Vec<KeyState>,
        read_bindings: impl FnOnce() -> Bindings,
        read_mouse: impl FnOnce() -> PadState,
        now: u64,
    ) -> Vec<Event> {
        let mut events = std::mem::take(&mut self.pending);
        let any_pad = pads.iter().any(Option::is_some);
        let aside = truekeys::running();
        let (typed, clicked) = if aside {
            (truekeys::any_key(&keys), PadState::default())
        } else {
            mouse::wheel::settle(fallback(&native::layout_keys(&keys), read_bindings), read_mouse())
        };
        if let Some(focus) = &mut self.focus {
            focus.mouse(&clicked, now);
        }
        prompts::typed(&typed, &clicked);
        let mut typed = mouse::merge(typed, &clicked);
        let keys_press = typed.pressed();
        if aside {
            typed = PadState::default();
        }
        let pad_pressed = pads
            .iter()
            .enumerate()
            .any(|(slot, pad)| pad.as_ref().is_some_and(|pad| pad.pressed() || remap::eased(slot)));
        let flown = self.flight.step(&mut pads, &mut typed);
        let typed = native::take(&typed, &clicked, &keys, keys_press, pad_pressed, flown).unwrap_or(typed);
        let (typed, keys_press) = match self.press {
            Some(buttons) => {
                pads = pads.map(|pad| pad.map(|_| PadState::default()));
                (PadState { buttons, ..PadState::default() }, true)
            }
            None => (typed, keys_press),
        };
        let typed = self.taps.poll(typed, taps_on() && !MENU_HELD.load(Ordering::Relaxed), now);
        let had_pad = std::mem::replace(&mut self.any_pad, any_pad);
        let was_there = self.slots[FALLBACK].connected;
        let adopted = self.feeds.adopted();
        let present = pads.map(|p| p.is_some());
        let title_on_stand_in = TITLE_PAD_DEVICE.load(Ordering::Relaxed) == FALLBACK;
        let (own, fed) = self.feeds.poll(present, !any_pad && keys_press, title_on_stand_in, was_there);
        if had_pad != any_pad
            && let Some(focus) = &mut self.focus
        {
            focus.chords[FALLBACK].change_source();
        }
        if let Some(slot) = self.feeds.adopted()
            && adopted.is_none()
        {
            ADOPTED.store(slot, Ordering::Relaxed);
            tracing::info!(
                slot,
                "input: the pad in slot {slot} feeds device {FALLBACK}, the keyboard's stand-in device the title \
                 reads, from now on (its own device {slot} stays disconnected): the title keeps its device"
            );
        }
        let with_typed = |pad: Option<PadState>| pad.map(|p| Value::Pad(with_keys(p, &typed)));
        for (slot, pad) in pads.into_iter().enumerate() {
            self.update(devices, slot, with_typed(pad.filter(|_| own[slot])), now, &mut events);
        }
        if had_pad && !any_pad && fed == Fallback::Off {
            tracing::info!(
                "input: no pad left: the title sees none until one comes back; the keyboard's stand-in pad \
                 (device {FALLBACK}) comes at the first key pressed for it"
            );
        }
        if fed == Fallback::Keys && !was_there {
            tracing::info!("input: the keyboard's stand-in pad (device {FALLBACK}) is connected: no pad");
        }
        let fallback = match fed {
            Fallback::Off => None,
            Fallback::Keys => Some(Value::Pad(typed)),
            Fallback::Pad(slot) => with_typed(pads[slot]),
        };
        self.update(devices, FALLBACK, fallback, now, &mut events);
        let mut keys = keys;
        keys.retain(|k| k.virtual_key >= 0x08 && !crate::settings::bindings::is_mouse(k.virtual_key));
        let previous = match self.slots[KEYBOARD].history.back().map(|r| &r.value) {
            Some(Value::Keys(keys)) => keys.as_slice(),
            _ => &[],
        };
        mouse::menus::on_keys(&keys, previous, mouse::mode_now);
        let deflected = pads
            .iter()
            .flatten()
            .any(|p| mouse::menus::stick_takes_map([p.left_x, p.left_y, p.right_x, p.right_y]));
        mouse::menus::on_sticks(deflected, mouse::mode_now);
        self.update(devices, KEYBOARD, Some(Value::Keys(keys)), now, &mut events);
        events
    }

    fn update(
        &mut self,
        devices: &[Device; DEVICES],
        index: usize,
        mut value: Option<Value>,
        now: u64,
        events: &mut Vec<Event>,
    ) {
        if let Some(Value::Pad(pad)) = &mut value {
            *pad = native::cue::straight(*pad, native::cue::in_hand);
        }
        let slot = &mut self.slots[index];
        if let Some(focus) = &mut self.focus {
            match &mut value {
                Some(Value::Pad(pad)) => focus.chords[index].poll(pad, slot.sequence, now),
                None if slot.connected && index <= FALLBACK => {
                    focus.chords[index] = Default::default();
                }
                _ => {}
            }
        }
        let was = slot.connected;
        slot.connected = value.is_some();
        if slot.connected && index <= FALLBACK && !std::mem::replace(&mut slot.seated, true) {
            self.seated.push(index);
        }
        if index == TITLE_PAD_DEVICE.load(Ordering::Relaxed) {
            let pad = match &value {
                Some(Value::Pad(pad)) => Some(pad),
                _ => None,
            };
            if let Some(pad) = pad {
                coroq_gpu::presentation::framewarp::input::stick(pad.right_x, pad.right_y);
                coroq_gpu::title_stick_leans([pad.right_x, pad.right_y]);
            }
            late::polled(pad, now);
        }
        let changed = value
            .as_ref()
            .is_some_and(|v| !was || slot.history.back().is_none_or(|r| &r.value != v));
        if let Some(monitor) = &mut self.transitions {
            match &value {
                Some(Value::Pad(pad)) => {
                    monitor.routed(index, slot.sequence + u64::from(changed), pad)
                }
                None if was && index <= FALLBACK => monitor.disconnected(index, slot.sequence),
                _ => {}
            }
        }
        if changed && let Some(value) = value {
            slot.sequence += 1;
            if let Value::Pad(pad) = &value {
                stats::changed(index, slot.sequence, now, pad);
            }
            if slot.history.len() == HISTORY {
                slot.history.pop_front();
            }
            slot.history.push_back(Ref::new(Reading {
                vtable: &READING,
                refs: AtomicU32::new(1),
                device: &devices[index],
                sequence: slot.sequence,
                timestamp: now,
                value,
            }));
        }
        if was != slot.connected {
            tracing::debug!(device = index, connected = !was, "input device: connection changed");
            let (current, previous) = if was {
                (0, STATUS_CONNECTED)
            } else {
                (STATUS_CONNECTED, 0)
            };
            events.extend(
                self.callbacks
                    .iter()
                    .filter(|r| r.matches(devices, index) && r.status & STATUS_CONNECTED != 0)
                    .map(|r| r.event(index, now, current, previous)),
            );
        }
    }
}

fn host() -> Box<dyn Source> {
    let sdl = match sdl::started() {
        Ok(sdl) => {
            tracing::info!(
                "host pads: XInput reads the Xbox pads and Steam Input's virtual pads, our HID reader the \
                 DualShock 4 and DualSense, SDL the rest"
            );
            Some(sdl)
        }
        Err(why) => {
            tracing::info!("host pads: using XInput and native PlayStation HID: {why}");
            None
        }
    };
    lighting::start();
    Box::new(HostPads::new(sdl))
}

fn path_of(owner: Owner) -> route::Path {
    match owner {
        Owner::XInput(_) => route::Path::XInput,
        Owner::Hid(_) => route::Path::PlayStation,
        Owner::Sdl(_) => route::Path::Sdl,
    }
}

struct HostPads {
    xbox: host::Host,
    sdl: Option<sdl::Sdl>,
    seats: Seats<PADS>,
    slots: [Option<PadState>; PADS],
    owners: std::sync::Arc<Mutex<[Option<Owner>; PADS]>>,
    sdl_packets: Packets,
    families: [Family; PADS],
    xinput_left: [bool; PADS],
    left_to: Option<usize>,
    hands: side_by_side::Hands,
    trades: u32,
    presses: prompts::PadPresses,
    used: Option<Owner>,
    status_at: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Link {
    Usb,
    Bluetooth,
    Wireless,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Charge {
    Wired,
    Percent(u8, bool),
    Level(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PadStatus {
    pub name: String,
    pub link: Option<Link>,
    pub charge: Option<Charge>,
}

static PAD_STATUS: Mutex<Option<PadStatus>> = Mutex::new(None);

pub(crate) fn pad_status() -> Option<PadStatus> {
    lock(&PAD_STATUS).clone()
}

const STATUS_EVERY: Duration = Duration::from_secs(2);

impl HostPads {
    fn status(&mut self, owners: &[Option<Owner>; PADS], sdl: &[sdl::Seen]) {
        if self.status_at.is_some_and(|t| t.elapsed() < STATUS_EVERY) {
            return;
        }
        self.status_at = Some(Instant::now());
        let status = side_by_side::shown(owners, self.used).and_then(|owner| match owner {
            Owner::XInput(index) => {
                let charge = match host::battery(index) {
                    Some((1, _)) => Some(Charge::Wired),
                    Some((2 | 3, level)) => Some(Charge::Level(level.min(3))),
                    _ => None,
                };
                let link = if host::wireless(index) { Link::Wireless } else { Link::Usb };
                Some(PadStatus { name: "Xbox".into(), link: Some(link), charge })
            }
            Owner::Sdl(id) => sdl.iter().find(|pad| u64::from(pad.id) == id).map(|pad| PadStatus {
                name: pad.name.to_string(),
                link: match pad.link {
                    1 => Some(Link::Usb),
                    2 => Some(Link::Wireless),
                    _ => None,
                },
                charge: match pad.power {
                    (2, _) => Some(Charge::Wired),
                    (4, _) => Some(Charge::Percent(100, false)),
                    (1 | 3, p) if (0..=100).contains(&p) => Some(Charge::Percent(p as u8, pad.power.0 == 3)),
                    _ => None,
                },
            }),
            Owner::Hid(id) => playstation::status(id).map(|(kind, bluetooth, battery)| PadStatus {
                name: kind.name().into(),
                link: Some(if bluetooth { Link::Bluetooth } else { Link::Usb }),
                charge: battery.map(|(p, charging)| Charge::Percent(p, charging)),
            }),
        });
        let mut now = lock(&PAD_STATUS);
        if *now != status {
            tracing::debug!(?status, "host pads: the controller's state");
            *now = status;
        }
    }

    fn new(sdl: Option<sdl::Sdl>) -> HostPads {
        HostPads {
            xbox: host::Host::default(),
            sdl,
            seats: Seats::new(),
            slots: [None; PADS],
            owners: std::sync::Arc::new(Mutex::new([None; PADS])),
            sdl_packets: Packets::default(),
            families: [Family::Xbox; PADS],
            xinput_left: [false; PADS],
            left_to: None,
            hands: side_by_side::Hands::default(),
            trades: 0,
            presses: prompts::PadPresses::default(),
            used: None,
            status_at: None,
        }
    }

    fn said_left(&mut self, left_to: Option<usize>, ids: &[side_by_side::Ids; PADS]) {
        if std::mem::replace(&mut self.left_to, left_to) == left_to {
            return;
        }
        match left_to {
            Some(index) => tracing::info!(
                "host pads: a DualShock 4 or DualSense is not read beside XInput's pad {index} ({}), which may be its copy \
                 (COROQ_PS_PADS=both reads both)",
                named(ids[index])
            ),
            None => tracing::info!("host pads: a DualShock 4 or DualSense is read again"),
        }
    }

    fn traded(&mut self, [front, other]: [usize; 2]) {
        const TOLD: u32 = 20;
        self.families.swap(front, other);
        self.sdl_packets.gone(front);
        self.sdl_packets.gone(other);
        self.trades += 1;
        if self.trades <= TOLD {
            let owners = self.seats.owners();
            let path = |slot: usize| owners[slot].map_or("no pad", |owner| path_of(owner).name());
            tracing::info!(
                trades = self.trades,
                "host pads: slots {front} and {other} trade their pads: the one of slot {other} ({}) is touched, and the \
                 one of slot {front} ({}), which the title reads, is at rest (COROQ_PS_PADS=alone: never){}",
                path(front),
                path(other),
                if self.trades == TOLD { "; the next trades are not told" } else { "" }
            );
        }
    }

    fn poll(&mut self) {
        let mut xbox: [Option<PadState>; PADS] = std::array::from_fn(|i| self.xbox.pad(i));
        let sdl = self.sdl.as_ref().map(sdl::Sdl::pads).unwrap_or_default();
        let held: Vec<(u16, u16)> = sdl.iter().map(|pad| (pad.vendor, pad.product)).collect();
        let ids: [side_by_side::Ids; PADS] = std::array::from_fn(|slot| host::ids(slot).map(|(v, p, _)| (v, p)));
        for (slot, pad) in xbox.iter_mut().enumerate() {
            let out = pad.is_some() && route::xinput_left_out(ids[slot], &held);
            if out && !self.xinput_left[slot] {
                tracing::info!(slot, "host pads: XInput's pad {slot} is a pad SDL already reads: left out");
            }
            self.xinput_left[slot] = out;
            if out {
                *pad = None;
            }
        }
        let playstation_pads = || -> Vec<Arrival<PadState>> {
            playstation::pads()
                .into_iter()
                .map(|(id, key, (_, report))| {
                    let mut pad = report.pad;
                    if report.home {
                        pad.buttons |= GUIDE;
                    }
                    Arrival { id, key, pad }
                })
                .collect()
        };
        let extra: Vec<Arrival<PadState>> =
            sdl.iter().map(|pad| Arrival { id: u64::from(pad.id), key: pad.key, pad: pad.state }).collect();
        let desk = side_by_side::Desk { mode: playstation::mode(), xinput: xbox, ids, front: slot_the_title_reads() };
        let side_by_side::Arranged { slots, changes, left_to, traded } =
            side_by_side::arrange(&mut self.seats, &mut self.hands, desk, playstation_pads, &extra);
        self.said_left(left_to, &ids);
        self.slots = slots;
        prompts::pad_controls(&self.slots);
        let owners = self.seats.owners();
        self.status(&owners, &sdl);
        *lock(&self.owners) = owners;
        if let Some(places) = traded {
            self.traded(places);
            rumble::TRADED.places(places);
        }
        let hid = owners.iter().enumerate().filter(|(_, owner)| matches!(owner, Some(Owner::Hid(_))));
        GUIDE_SURE.store(hid.fold(0, |all, (slot, _)| all | 1 << slot), Ordering::Relaxed);
        let unread = if XINPUT_GUIDE.load(Ordering::Relaxed) && !host::guide_readable() {
            let xinput = owners.iter().enumerate();
            let xinput = xinput.filter(|(_, owner)| matches!(owner, Some(Owner::XInput(_))));
            xinput.fold(0, |all, (slot, _)| all | 1 << slot)
        } else {
            0
        };
        if unread != 0 {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::info!(
                    "host pads: XInput without XInputGetStateEx: an XInput pad's guide button is \
                     not read, View + Menu held together opens the menu"
                );
            });
        }
        GUIDE_UNREAD.store(unread, Ordering::Relaxed);
        let seated: Vec<u64> = owners
            .iter()
            .filter_map(|owner| match owner {
                Some(Owner::Hid(id)) => Some(*id),
                _ => None,
            })
            .collect();
        playstation::seat(&seated);
        pad_effects::dualsense_at_hand(owners.iter().zip(&self.slots).find_map(|(owner, pad)| match owner {
            Some(Owner::Hid(id)) if playstation::info(*id).is_some_and(|(kind, ..)| kind == dualsense::Sony::DualSense) => {
                Some(pad.map_or(0.0, |pad| pad.right_trigger))
            }
            _ => None,
        }));
        let dualsense = crate::settings::profile::current().dualsense;
        pad_effects::choose(dualsense);
        pad_effects::limiter::choose(&dualsense, dualsense_in_hand(&seated));
        speaker::choose(&dualsense);
        stars::choose(dualsense.wanted_stars);
        let swipes = match dualsense.touchpad {
            crate::settings::profile_text::Touchpad::Off => touchpad::TouchpadMode::Off,
            crate::settings::profile_text::Touchpad::Swipes => touchpad::TouchpadMode::Full,
            crate::settings::profile_text::Touchpad::Split => touchpad::TouchpadMode::Split,
        };
        touchpad::choose(swipes, dualsense.touch_map);
        let seen = |slot: usize| match owners[slot] {
            Some(Owner::Sdl(id)) => sdl.iter().find(|pad| u64::from(pad.id) == id),
            _ => None,
        };
        for &change in &changes {
            match change {
                Change::Gone(slot, was) => said_gone(slot, was),
                Change::Came(slot, now) => {
                    said_come(slot, now, seen(slot));
                    self.families[slot] = match now {
                        Owner::Hid(_) => Family::PlayStation,
                        _ => seen(slot).map_or(Family::Xbox, |pad| pad.family),
                    };
                    if self.families[slot] == Family::PlayStation && !HOST_PAD_USED.load(Ordering::Relaxed) {
                        used_last(Family::PlayStation, Some(now));
                        tracing::info!(slot, "host pads: a PlayStation pad came before any press: its symbols for the prompts in \"auto\"");
                    }
                    self.sdl_packets.gone(slot);
                }
            }
        }
        if !changes.is_empty() {
            prompts::pads_changed(&changes, &self.families, &self.slots);
        }
        for slot in 0..PADS {
            if let Some(pad) = seen(slot) {
                self.sdl_packets.read(slot, pad.changes, pad.down, &pad.state);
            }
        }
    }
}

fn named(ids: side_by_side::Ids) -> String {
    ids.map_or_else(|| "vendor ? product ?".to_owned(), |(v, p)| format!("vendor {v:#06x} product {p:#06x}"))
}

fn said_come(slot: usize, owner: Owner, seen: Option<&sdl::Seen>) {
    let ids = named;
    let path = path_of(owner).name();
    match owner {
        Owner::XInput(index) => {
            let found = host::ids(index);
            let pair = found.map(|(v, p, _)| (v, p));
            tracing::info!(
                slot,
                "host pads: slot {slot} connected through {path}: XInput pad ({}, {}, user index {index}): {}",
                found.map_or("kind ?", |(_, _, sub)| route::xinput_kind(sub)),
                ids(pair),
                route::xinput_why(pair)
            );
        }
        Owner::Hid(id) => {
            let (name, product, bluetooth) = playstation::info(id)
                .map_or(("PlayStation pad", 0, false), |(kind, product, bluetooth)| (kind.name(), product, bluetooth));
            tracing::info!(
                slot,
                "host pads: slot {slot} connected through {path}: {name} ({}, {}, connection {id}): {}",
                ids(Some((route::SONY, product))),
                if bluetooth { "Bluetooth" } else { "USB" },
                route::HID_WHY
            );
        }
        Owner::Sdl(id) => {
            let Some(pad) = seen else { return };
            tracing::info!(
                slot,
                "host pads: slot {slot} connected through {path}: {} ({}, {}, SDL id {id}): {}",
                pad.name,
                sdlmap::type_name(pad.kind),
                ids(Some((pad.vendor, pad.product))),
                pad.why
            );
        }
    }
}

fn said_gone(slot: usize, owner: Owner) {
    let path = path_of(owner).name();
    match owner {
        Owner::XInput(index) => tracing::info!(slot, "host pads: slot {slot} disconnected ({path}, user index {index})"),
        Owner::Hid(id) => tracing::info!(slot, "host pads: slot {slot} disconnected ({path}, connection {id})"),
        Owner::Sdl(id) => tracing::info!(slot, "host pads: slot {slot} disconnected ({path}, SDL id {id})"),
    }
}

impl Source for HostPads {
    fn pad(&mut self, slot: usize) -> Option<PadState> {
        if slot == 0 {
            self.poll();
        }
        let Some(pad) = self.slots[slot] else {
            self.presses.read(slot, None);
            return None;
        };
        if self.presses.read(slot, Some(&pad)) {
            let owner = self.seats.owners()[slot];
            used_last(self.families[slot], owner);
            self.used = owner;
        }
        if pad.pressed() {
            HOST_PAD_USED.store(true, Ordering::Relaxed);
        }
        Some(pad)
    }
    fn keys(&mut self) -> Vec<KeyState> {
        self.xbox.keys()
    }
    fn rumbler(&self) -> Rumbler {
        let owners = self.owners.clone();
        let mut xbox = self.xbox.rumbler();
        let mut sdl = self.sdl.as_ref().map(sdl::Sdl::rumbler);
        let mut routes = rumble::Routes::default();
        let mut shake = move |owner: Owner, low: u16, high: u16, triggers: u32| match (owner, sdl.as_mut()) {
            (Owner::Hid(id), _) => {
                let level = |l: u32| (l & 0xFFFF) as f32 / f32::from(u16::MAX);
                playstation::rumble(id, low, high, level(triggers >> 16), level(triggers));
            }
            (Owner::Sdl(id), Some(sdl)) => sdl(id as u32, low, high),
            (Owner::Sdl(_), None) => {}
            (Owner::XInput(index), _) => xbox(index, low, high),
        };
        Box::new(move |slot, low, high| {
            let owners = *lock(&owners);
            let [left, now] = routes.left_and_now(slot, &owners);
            if let Some(owner) = left {
                shake(owner, 0, 0, 0);
            }
            if let Some(owner) = now {
                let laid_down = rumble::laid_down(slot);
                shake(owner, low, high, if laid_down { 0 } else { TRIGGER_LEVELS[slot].load(Ordering::Relaxed) });
            }
        })
    }
}

static LAST_FAMILY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(Family::Xbox as u8);

fn used_last(family: Family, owner: Option<Owner>) {
    LAST_FAMILY.store(family.byte(), Ordering::Relaxed);
    haptics::in_use::PAD_IN_USE.used(match owner {
        Some(Owner::Hid(id)) => Some(id),
        _ => None,
    });
    prompts::pad_pressed();
    mouse::pad_played();
}

pub fn open_pads_ahead() {
    #[cfg(windows)]
    sdl::start_ahead();
}

pub fn release_pads() -> bool {
    transition::report();
    #[cfg(windows)]
    {
        let all = playstation::release_all(Duration::from_millis(250));
        tracing::info!(all, "PlayStation pads: the triggers let go and the motors stopped for the run's end");
        sdl::shutdown();
        lighting::shutdown();
        all
    }
    #[cfg(not(windows))]
    true
}

#[cfg(windows)]
fn dualsense_in_hand(seated: &[u64]) -> bool {
    let hands = prompts::hands();
    let is_one = |id: u64| playstation::info(id).is_some_and(|(kind, ..)| kind == dualsense::Sony::DualSense);
    seated.iter().any(|&id| haptics::in_use::PAD_IN_USE.in_hand(id, hands) && is_one(id))
}

pub(crate) fn touchpad_forced() -> bool {
    touchpad::forced().is_some()
}

pub(crate) fn touch_map_forced() -> Option<(bool, &'static str)> {
    touchpad::map_forced().map(|on| (on, touchpad::MAP_SWITCH))
}

pub(crate) fn touch_map_hooked() -> Option<bool> {
    mouse::title::map_drag()
}

pub(crate) fn touch_map_waits(settings: &crate::settings::profile_text::PadEffectSettings) -> bool {
    touchpad::map_waits(settings, touch_map_hooked())
}

pub fn haptics_switched_off() -> bool {
    haptics::switch() == haptics::Switch::Off
}

pub(crate) fn last_family() -> Family {
    Family::of_byte(LAST_FAMILY.load(Ordering::Relaxed))
}

#[cfg(feature = "overlay-shot")]
pub(crate) fn show_family(name: &str) -> bool {
    let family = match name {
        "xbox" => Family::Xbox,
        "playstation" => Family::PlayStation,
        "nintendo" => Family::Nintendo,
        _ => return false,
    };
    LAST_FAMILY.store(family.byte(), Ordering::Relaxed);
    true
}

static HUB: LazyLock<&'static Hub> =
    LazyLock::new(|| Hub::start(harness::wrap(script::wrap(harness::real(remap::wrap(host()))))));

type This = *const Object;
type Out = *mut *const c_void;

pub extern "system" fn GameInputCreate(out: *mut This) -> HRESULT {
    tracing::debug!("GameInputCreate: called");
    if out.is_null() {
        return E_INVALIDARG;
    }
    unsafe { out.write(&HUB.object) };
    S_OK
}

fn hub(this: This) -> &'static Hub {
    unsafe { &*(*this).hub }
}

fn fail(out: Out, hr: HRESULT) -> HRESULT {
    if !out.is_null() {
        unsafe { out.write(std::ptr::null()) };
    }
    hr
}

fn hand(
    out: Out,
    reading: Option<&Ref>,
    monitor: Option<&mut transition::Monitor>,
    focus: Option<&mut focus::Pads>,
) -> HRESULT {
    match reading {
        _ if out.is_null() => E_INVALIDARG,
        Some(reading) => {
            unsafe { out.write(reading.share().cast()) };
            if let Value::Pad(pad) = &reading.value {
                if let Some(focus) = focus {
                    focus.chords[reading.index()].delivered(reading.sequence);
                }
                if let Some(monitor) = monitor {
                    monitor.delivered(reading.index(), reading.sequence, pad);
                }
            }
            S_OK
        }
        None => fail(out, READING_NOT_FOUND),
    }
}

extern "system" fn no_interface(_: *const c_void, _iid: *const c_void, out: Out) -> HRESULT {
    tracing::warn!("input: QueryInterface not implemented");
    fail(out, E_NOINTERFACE)
}
extern "system" fn add_ref(_: *const c_void) -> u32 {
    1
}

extern "system" fn timestamp(_: This) -> u64 {
    stats::timestamp();
    now()
}

extern "system" fn current_reading(
    this: This,
    kind: u32,
    device: *const Device,
    out: Out,
) -> HRESULT {
    let hub = hub(this);
    stats::call(stats::Call::Current, hub.index(device));
    if kind & GAMEPAD_KIND != 0
        && let Some(index) = hub.index(device)
    {
        TITLE_PAD_DEVICE.store(index, Ordering::Relaxed);
    }
    let mut guard = hub.state();
    let state = &mut *guard;
    let slots = &state.slots;
    let newest = |i: usize| {
        slots[i]
            .history
            .back()
            .filter(|r| r.kind() & kind != 0)
    };
    let found = if device.is_null() {
        (0..DEVICES)
            .filter(|&i| slots[i].connected)
            .filter_map(newest)
            .max_by_key(|r| {
                let held = match (&state.focus, &r.value) {
                    (Some(focus), Value::Pad(pad)) if kind == GAMEPAD_KIND => {
                        focus.breaks_tie(pad, r.timestamp)
                    }
                    _ => false,
                };
                (r.timestamp, held)
            })
    } else {
        match hub.index(device) {
            None => return fail(out, E_INVALIDARG),
            Some(i) if !slots[i].connected => return fail(out, DEVICE_DISCONNECTED),
            Some(i) => newest(i),
        }
    };
    tracing::trace!(
        kind = format_args!("{kind:#x}"),
        device = ?hub.index(device),
        sequence = found.map(|r| r.sequence),
        "input: current reading"
    );
    counted(state, hub.index(device), found, true);
    let seen = found.and_then(|reading| match reading.value {
        Value::Pad(pad) if reading.index() <= FALLBACK => Some(pad),
        _ => None,
    });
    let result = hand(
        out,
        found,
        state.transitions.as_deref_mut(),
        state.focus.as_mut(),
    );
    if result == S_OK
        && let Some(pad) = seen
    {
        state.taps.read(pad);
    }
    result
}

fn counted(state: &State, device: Option<usize>, found: Option<&Ref>, current: bool) {
    match found {
        Some(r) if matches!(r.value, Value::Pad(_)) => {
            let index = r.index();
            let newest = state.slots[index].sequence;
            stats::pad_reading(index, r.sequence, r.timestamp, newest, current);
        }
        Some(_) => {}
        None => stats::failed(device, false),
    }
}

fn relative(
    this: This,
    reference: *const Reading,
    kind: u32,
    device: *const Device,
    out: Out,
    forward: bool,
) -> HRESULT {
    if reference.is_null() {
        return fail(out, E_INVALIDARG);
    }
    let hub = hub(this);
    let reference = unsafe { &*reference };
    let call = if forward {
        stats::Call::Next
    } else {
        stats::Call::Previous
    };
    stats::call(call, hub.index(reference.device));
    let Some(index) = hub.index(reference.device) else {
        return fail(out, E_INVALIDARG);
    };
    if !device.is_null() && !std::ptr::eq(device, reference.device) {
        return fail(out, E_INVALIDARG);
    }
    let mut guard = hub.state();
    let state = &mut *guard;
    let history = &state.slots[index].history;
    if history
        .front()
        .is_none_or(|oldest| reference.sequence < oldest.sequence)
    {
        stats::failed(Some(index), true);
        return fail(out, REFERENCE_TOO_OLD);
    }
    let wanted = |r: &&Ref| r.kind() & kind != 0;
    let found = if forward {
        history
            .iter()
            .filter(|r| r.sequence > reference.sequence)
            .find(wanted)
    } else {
        history
            .iter()
            .rev()
            .filter(|r| r.sequence < reference.sequence)
            .find(wanted)
    };
    counted(state, Some(index), found, false);
    let monitor = if forward {
        state.transitions.as_deref_mut()
    } else {
        None
    };
    let focus = if forward { state.focus.as_mut() } else { None };
    hand(out, found, monitor, focus)
}
extern "system" fn next_reading(
    this: This,
    reference: *const Reading,
    kind: u32,
    device: *const Device,
    out: Out,
) -> HRESULT {
    relative(this, reference, kind, device, out, true)
}
extern "system" fn previous_reading(
    this: This,
    reference: *const Reading,
    kind: u32,
    device: *const Device,
    out: Out,
) -> HRESULT {
    relative(this, reference, kind, device, out, false)
}
extern "system" fn temporal_reading(
    this: This,
    time: u64,
    device: *const Device,
    out: Out,
) -> HRESULT {
    let hub = hub(this);
    stats::call(stats::Call::Temporal, hub.index(device));
    let Some(index) = hub.index(device) else {
        return fail(out, E_INVALIDARG);
    };
    let state = hub.state();
    let history = &state.slots[index].history;
    let found = history.iter().rev().find(|r| r.timestamp <= time);
    counted(&state, Some(index), found, false);
    hand(out, found, None, None)
}

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

fn token(out: *mut u64) -> HRESULT {
    if !out.is_null() {
        unsafe { out.write(NEXT_TOKEN.fetch_add(1, Ordering::Relaxed)) };
    }
    S_OK
}

extern "system" fn register_reading(
    _: This,
    _device: *const c_void,
    _kind: u32,
    _threshold: f32,
    _context: *mut c_void,
    _callback: *const c_void,
    out: *mut u64,
) -> HRESULT {
    tracing::warn!("input: reading callbacks are never called");
    token(out)
}

extern "system" fn register_device(
    this: This,
    device: *const Device,
    kind: u32,
    status: u32,
    enumeration: u32,
    context: *mut c_void,
    callback: Option<DeviceCallback>,
    out: *mut u64,
) -> HRESULT {
    let Some(callback) = callback else {
        return E_INVALIDARG;
    };
    let hub = hub(this);
    let registration = Registration {
        token: NEXT_TOKEN.fetch_add(1, Ordering::Relaxed),
        device: device as usize,
        kind,
        status,
        context: context as usize,
        callback,
    };
    let mut found = Vec::new();
    {
        let mut state = hub.state();
        if enumeration != 0 && status & STATUS_CONNECTED != 0 {
            let now = now();
            found = (0..DEVICES)
                .filter(|&i| state.slots[i].connected && registration.matches(&hub.devices, i))
                .map(|i| registration.event(i, now, STATUS_CONNECTED, 0))
                .collect();
        }
        tracing::debug!(
            kind = format_args!("{kind:#x}"),
            enumeration,
            devices = found.len(),
            "input: device callback registered"
        );
        state.callbacks.push(registration);
        if enumeration == ASYNC_ENUMERATION {
            state.pending.append(&mut found);
        }
    }
    if !out.is_null() {
        unsafe { out.write(registration.token) };
    }
    hub.deliver(found);
    S_OK
}
extern "system" fn register_other(
    _: This,
    _device: *const c_void,
    _context: *mut c_void,
    _callback: *const c_void,
    out: *mut u64,
) -> HRESULT {
    token(out)
}

fn forget(this: This, token: u64) {
    let mut state = hub(this).state();
    state.callbacks.retain(|r| r.token != token);
    state.pending.retain(|e| e.registration.token != token);
}
extern "system" fn stop_callback(this: This, token: u64) {
    forget(this, token);
}
extern "system" fn unregister_callback(this: This, token: u64, timeout: u64) -> bool {
    forget(this, token);
    let hub = hub(this);
    let me = std::thread::current().id();
    let deadline = Instant::now().checked_add(Duration::from_micros(timeout));
    let mut state = hub.state();
    loop {
        let running = state.running.iter().filter(|r| r.0 == token);
        if running.clone().any(|r| r.1 == me) {
            return false;
        }
        if running.count() == 0 {
            return true;
        }
        state = match deadline {
            None => hub.returned.wait(state).unwrap_or_else(PoisonError::into_inner),
            Some(deadline) => {
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    return false;
                };
                let waited = hub.returned.wait_timeout(state, left);
                waited.unwrap_or_else(PoisonError::into_inner).0
            }
        };
    }
}

extern "system" fn create_dispatcher(_: This, out: Out) -> HRESULT {
    tracing::warn!("input: dispatcher not implemented");
    fail(out, E_NOTIMPL)
}
extern "system" fn create_aggregate(_: This, _kind: u32, out: Out) -> HRESULT {
    tracing::warn!("input: aggregate device not implemented");
    fail(out, E_NOTIMPL)
}
extern "system" fn find_by_id(this: This, id: *const [u8; 32], out: Out) -> HRESULT {
    if id.is_null() || out.is_null() {
        return fail(out, E_INVALIDARG);
    }
    let id = unsafe { &*id };
    match hub(this).devices.iter().find(|d| d.info.id == *id) {
        Some(device) => {
            unsafe { out.write((device as *const Device).cast()) };
            S_OK
        }
        None => fail(out, DEVICE_NOT_FOUND),
    }
}
extern "system" fn find_device(_: This, _value: *const c_void, out: Out) -> HRESULT {
    fail(out, DEVICE_NOT_FOUND)
}
extern "system" fn enable_oem_device(
    _: This,
    _vendor: u16,
    _product: u16,
    _interface: u8,
    _collection: u8,
) -> HRESULT {
    S_OK
}
extern "system" fn set_focus_policy(_: This, _policy: u32) {}

static INPUT: Table<22> = Table([
    no_interface as *const (),
    add_ref as *const (),
    add_ref as *const (),
    timestamp as *const (),
    current_reading as *const (),
    next_reading as *const (),
    previous_reading as *const (),
    temporal_reading as *const (),
    register_reading as *const (),
    register_device as *const (),
    register_other as *const (),
    register_other as *const (),
    stop_callback as *const (),
    unregister_callback as *const (),
    create_dispatcher as *const (),
    create_aggregate as *const (),
    find_by_id as *const (),
    find_device as *const (),
    find_device as *const (),
    find_device as *const (),
    enable_oem_device as *const (),
    set_focus_policy as *const (),
]);

extern "system" fn device_info(this: *const Device) -> *const DeviceInfo {
    unsafe { &(*this).info }
}
extern "system" fn device_status(this: *const Device) -> u32 {
    let device = unsafe { &*this };
    if device.hub().state().slots[device.index].connected {
        STATUS_CONNECTED
    } else {
        0
    }
}
fn slot_of(device: usize) -> Option<usize> {
    let slot = if device == FALLBACK { ADOPTED.load(Ordering::Relaxed) } else { device };
    (slot < PADS).then_some(slot)
}

fn slot_the_title_reads() -> Option<usize> {
    slot_of(TITLE_PAD_DEVICE.load(Ordering::Relaxed))
}

extern "system" fn set_rumble(this: *const Device, params: *const [f32; 4]) {
    let device = unsafe { &*this };
    let Some(slot) = slot_of(device.index) else {
        return;
    };
    let [low, high, left, right] = if params.is_null() {
        [0.0; 4]
    } else {
        unsafe { *params }
    };
    let speed = |level: f32| (level.clamp(0.0, 1.0) * f32::from(u16::MAX)) as u16;
    TRIGGER_LEVELS[slot].store(u32::from(speed(left)) << 16 | u32::from(speed(right)), Ordering::Relaxed);
    let asked = Instant::now();
    let wanted = RUMBLE_SET | u64::from(speed(low)) << 16 | u64::from(speed(high));
    device.hub().rumble[slot].store(wanted, Ordering::Relaxed);
    stats::rumble(asked.elapsed());
}

const RUMBLE_SET: u64 = 1 << 32;
extern "system" fn unsupported<const SLOT: usize>(_: *const c_void) -> HRESULT {
    tracing::warn!(
        slot = format_args!("{SLOT:#x}"),
        "input device: method not implemented"
    );
    E_NOTIMPL
}

static DEVICE: Table<21> = Table([
    no_interface as *const (),
    add_ref as *const (),
    add_ref as *const (),
    device_info as *const (),
    device_status as *const (),
    unsupported::<0x28> as *const (),
    unsupported::<0x30> as *const (),
    unsupported::<0x38> as *const (),
    unsupported::<0x40> as *const (),
    unsupported::<0x48> as *const (),
    set_rumble as *const (),
    unsupported::<0x58> as *const (),
    unsupported::<0x60> as *const (),
    unsupported::<0x68> as *const (),
    unsupported::<0x70> as *const (),
    unsupported::<0x78> as *const (),
    unsupported::<0x80> as *const (),
    unsupported::<0x88> as *const (),
    unsupported::<0x90> as *const (),
    unsupported::<0x98> as *const (),
    unsupported::<0xa0> as *const (),
]);

fn reading<'a>(this: *const Reading) -> &'a Reading {
    unsafe { &*this }
}
extern "system" fn reading_add_ref(this: *const Reading) -> u32 {
    reading(this).refs.fetch_add(1, Ordering::Relaxed) + 1
}
extern "system" fn reading_release(this: *const Reading) -> u32 {
    let left = reading(this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        drop(unsafe { Box::from_raw(this.cast_mut()) });
    }
    left
}
extern "system" fn input_kind(this: *const Reading) -> u32 {
    reading(this).kind()
}
extern "system" fn sequence_number(this: *const Reading, kind: u32) -> u64 {
    let reading = reading(this);
    if reading.kind() & kind != 0 {
        reading.sequence
    } else {
        0
    }
}
extern "system" fn reading_timestamp(this: *const Reading) -> u64 {
    reading(this).timestamp
}
extern "system" fn reading_device(this: *const Reading, out: *mut *const Device) {
    if !out.is_null() {
        unsafe { out.write(reading(this).device) };
    }
}
extern "system" fn key_count(this: *const Reading) -> u32 {
    match &reading(this).value {
        Value::Keys(keys) => keys.len() as u32,
        Value::Pad(_) => 0,
    }
}
extern "system" fn key_state(this: *const Reading, count: u32, out: *mut KeyState) -> u32 {
    let Value::Keys(keys) = &reading(this).value else {
        return 0;
    };
    if out.is_null() {
        return 0;
    }
    let n = keys.len().min(count as usize);
    unsafe { std::ptr::copy_nonoverlapping(keys.as_ptr(), out, n) };
    n as u32
}
extern "system" fn gamepad_state(this: *const Reading, out: *mut PadState) -> bool {
    match &reading(this).value {
        Value::Pad(state) if !out.is_null() => {
            unsafe { out.write(*state) };
            true
        }
        _ => false,
    }
}
extern "system" fn nothing(_: *const c_void) -> usize {
    0
}

static READING: Table<25> = Table([
    no_interface as *const (),
    reading_add_ref as *const (),
    reading_release as *const (),
    input_kind as *const (),
    sequence_number as *const (),
    reading_timestamp as *const (),
    reading_device as *const (),
    nothing as *const (),
    nothing as *const (),
    nothing as *const (),
    nothing as *const (),
    nothing as *const (),
    nothing as *const (),
    nothing as *const (),
    key_count as *const (),
    key_state as *const (),
    nothing as *const (),
    nothing as *const (),
    nothing as *const (),
    nothing as *const (),
    nothing as *const (),
    nothing as *const (),
    gamepad_state as *const (),
    nothing as *const (),
    nothing as *const (),
]);

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "gameinput",
        dlls: &["gameinput.dll"],
        exports: vec![HleExport {
            name: "#1",
            address: GameInputCreate as *const () as usize,
        }],
    }
}

mod host {
    use std::time::Instant;

    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO, MAPVK_VK_TO_VSC_EX, MapVirtualKeyW,
    };
    use windows_sys::Win32::UI::Input::XboxController::{
        XINPUT_GAMEPAD, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK,
        XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT,
        XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_LEFT_THUMB,
        XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_RIGHT_THUMB, XINPUT_GAMEPAD_START,
        XINPUT_CAPABILITIES, XINPUT_CAPS_WIRELESS, XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y, XINPUT_STATE,
        XINPUT_VIBRATION, XInputGetState, XInputSetState,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    use super::*;

    static CONNECTED: [std::sync::atomic::AtomicBool; PADS] = [const { std::sync::atomic::AtomicBool::new(false) }; PADS];
    static WIRELESS: [std::sync::atomic::AtomicBool; PADS] = [const { std::sync::atomic::AtomicBool::new(false) }; PADS];

    pub(super) fn wireless(slot: usize) -> bool {
        WIRELESS[slot].load(Ordering::Relaxed)
    }

    pub(super) fn battery(slot: usize) -> Option<(u8, u8)> {
        use windows_sys::Win32::UI::Input::XboxController::{
            BATTERY_DEVTYPE_GAMEPAD, XINPUT_BATTERY_INFORMATION, XInputGetBatteryInformation,
        };
        let mut info = XINPUT_BATTERY_INFORMATION::default();
        (unsafe { XInputGetBatteryInformation(slot as u32, BATTERY_DEVTYPE_GAMEPAD, &mut info) } == 0)
            .then_some((info.BatteryType, info.BatteryLevel))
    }
    static IDS: Mutex<[Option<(u16, u16, u8)>; PADS]> = Mutex::new([None; PADS]);

    #[repr(C)]
    #[derive(Default)]
    struct CapabilitiesEx {
        capabilities: XINPUT_CAPABILITIES,
        vendor: u16,
        product: u16,
        _version: u16,
        _unknown1: u16,
        _unknown2: u32,
    }

    type Export = unsafe extern "system" fn() -> isize;

    fn unnamed_export(ordinal: usize) -> Option<Export> {
        let name: Vec<u16> = "xinput1_4.dll".encode_utf16().chain([0]).collect();
        let module = unsafe { LoadLibraryW(name.as_ptr()) };
        if module.is_null() {
            return None;
        }
        unsafe { GetProcAddress(module, std::ptr::without_provenance(ordinal)) }
    }

    type GetCapabilitiesEx = unsafe extern "system" fn(u32, u32, u32, *mut CapabilitiesEx) -> u32;
    static GET_CAPABILITIES_EX: LazyLock<Option<GetCapabilitiesEx>> = LazyLock::new(|| {
        unnamed_export(108)
            .map(|found| unsafe { std::mem::transmute::<Export, GetCapabilitiesEx>(found) })
    });

    type GetStateEx = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;
    static GET_STATE_EX: LazyLock<Option<GetStateEx>> = LazyLock::new(|| {
        unnamed_export(100).map(|found| unsafe { std::mem::transmute::<Export, GetStateEx>(found) })
    });

    pub(super) fn guide_readable() -> bool {
        GET_STATE_EX.is_some()
    }

    fn capabilities(slot: usize) -> Option<(u16, u16, u8)> {
        let get = (*GET_CAPABILITIES_EX)?;
        let mut caps = CapabilitiesEx::default();
        if unsafe { get(1, slot as u32, 0, &mut caps) } != 0 {
            return None;
        }
        WIRELESS[slot].store(caps.capabilities.Flags & XINPUT_CAPS_WIRELESS != 0, Ordering::Relaxed);
        if caps.product == 0 && caps.capabilities.Flags & XINPUT_CAPS_WIRELESS != 0 {
            return Some((0x045E, 0x028E, caps.capabilities.SubType));
        }
        Some((caps.vendor, caps.product, caps.capabilities.SubType))
    }

    pub(super) fn ids(slot: usize) -> Option<(u16, u16, u8)> {
        lock(&IDS)[slot]
    }
    const TRIGGER_DOWN: u8 = 128;

    fn empty_slots() {
        for (slot, connected) in CONNECTED.iter().enumerate() {
            if connected.load(Ordering::Relaxed) {
                continue;
            }
            let mut state = XINPUT_STATE::default();
            let asked = Instant::now();
            let found = unsafe { XInputGetState(slot as u32, &mut state) } == 0;
            stats::get_state(asked.elapsed(), false);
            if found {
                let ids = capabilities(slot);
                lock(&IDS)[slot] = ids;
            }
            connected.store(found, Ordering::Relaxed);
        }
    }

    const BUTTONS: [(u16, u32); 14] = [
        (XINPUT_GAMEPAD_START, MENU),
        (XINPUT_GAMEPAD_BACK, VIEW),
        (XINPUT_GAMEPAD_A, A),
        (XINPUT_GAMEPAD_B, B),
        (XINPUT_GAMEPAD_X, X),
        (XINPUT_GAMEPAD_Y, Y),
        (XINPUT_GAMEPAD_DPAD_UP, UP),
        (XINPUT_GAMEPAD_DPAD_DOWN, DOWN),
        (XINPUT_GAMEPAD_DPAD_LEFT, LEFT),
        (XINPUT_GAMEPAD_DPAD_RIGHT, RIGHT),
        (XINPUT_GAMEPAD_LEFT_SHOULDER, LEFT_SHOULDER),
        (XINPUT_GAMEPAD_RIGHT_SHOULDER, RIGHT_SHOULDER),
        (XINPUT_GAMEPAD_LEFT_THUMB, LEFT_STICK),
        (XINPUT_GAMEPAD_RIGHT_THUMB, RIGHT_STICK),
    ];

    pub(super) fn convert(pad: &XINPUT_GAMEPAD) -> PadState {
        let stick = |v: i16| (f32::from(v) / 32767.0).max(-1.0);
        PadState {
            buttons: BUTTONS
                .iter()
                .filter(|(host, _)| pad.wButtons & host != 0)
                .fold(0, |all, (_, bit)| all | bit),
            left_trigger: f32::from(pad.bLeftTrigger) / 255.0,
            right_trigger: f32::from(pad.bRightTrigger) / 255.0,
            left_x: stick(pad.sThumbLX),
            left_y: stick(pad.sThumbLY),
            right_x: stick(pad.sThumbRX),
            right_y: stick(pad.sThumbRY),
        }
    }

    pub(super) fn xinput_buttons(buttons: u32) -> u16 {
        BUTTONS.iter().filter(|(_, bit)| buttons & bit != 0).fold(0, |all, (host, _)| all | host)
    }

    #[derive(Default)]
    pub(super) struct Host {
        packets: Packets,
    }

    impl Source for Host {
        fn pad(&mut self, slot: usize) -> Option<PadState> {
            static EMPTY: std::sync::Once = std::sync::Once::new();
            EMPTY.call_once(|| {
                empty_slots();
                std::thread::spawn(|| {
                    coroq_telemetry::thread_name("gameinput: empty slots");
                    let mut probed = Some(Instant::now());
                    loop {
                        std::thread::sleep(hotplug::PROBE_EVERY);
                        let now = Instant::now();
                        if hotplug::probe_due(probed, now) {
                            probed = Some(now);
                            empty_slots();
                        }
                    }
                });
            });
            if !CONNECTED[slot].load(Ordering::Relaxed) {
                return None;
            }
            let mut state = XINPUT_STATE::default();
            let with_guide =
                if XINPUT_GUIDE.load(Ordering::Relaxed) { *GET_STATE_EX } else { None };
            let asked = Instant::now();
            let failed = match with_guide {
                Some(get) => unsafe { get(slot as u32, &mut state) },
                None => unsafe { XInputGetState(slot as u32, &mut state) },
            } != 0;
            stats::get_state(asked.elapsed(), !failed);
            if failed {
                CONNECTED[slot].store(false, Ordering::Relaxed);
                lock(&IDS)[slot] = None;
                self.packets.gone(slot);
                return None;
            }
            let down = u32::from(state.Gamepad.wButtons)
                | (u32::from(state.Gamepad.bLeftTrigger >= TRIGGER_DOWN) << 16)
                | (u32::from(state.Gamepad.bRightTrigger >= TRIGGER_DOWN) << 17);
            let mut pad = convert(&state.Gamepad);
            pad.buttons |= xinput_guide(state.Gamepad.wButtons, with_guide.is_some());
            self.packets.read(slot, state.dwPacketNumber, down, &pad);
            Some(pad)
        }

        fn keys(&mut self) -> Vec<KeyState> {
            keys()
        }

        fn rumbler(&self) -> Rumbler {
            Box::new(|slot, low, high| {
                let speeds = XINPUT_VIBRATION {
                    wLeftMotorSpeed: low,
                    wRightMotorSpeed: high,
                };
                let asked = Instant::now();
                unsafe { XInputSetState(slot as u32, &speeds) };
                stats::set_state(asked.elapsed());
            })
        }
    }

    fn is_down(vk: u8) -> bool {
        unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
    }

    fn last_input_ms() -> Option<u32> {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        (unsafe { GetLastInputInfo(&mut last) } != 0).then_some(last.dwTime)
    }

    pub(super) fn new_key(quiet: &mut super::used_keys::Quiet) -> bool {
        let input = last_input_ms();
        let now = unsafe { GetTickCount() };
        focused() && !quiet.nothing_since(input, now) && super::used_keys::USED.find_new(is_down)
    }

    pub(super) fn keys() -> Vec<KeyState> {
        let mut down = Vec::new();
        let used = super::used_keys::USED.read();
        if focused() {
            down.extend(super::mouse::held_buttons());
            let held = used.held(|vk| !down.contains(&vk) && is_down(vk));
            down.extend(held);
        }
        let down = super::mouse::with_mouse(down);
        down.into_iter()
            .map(|vk| KeyState {
                scan_code: unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC_EX) },
                virtual_key: vk,
                ..Default::default()
            })
            .collect()
    }

    fn focused() -> bool {
        let mut process = 0;
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
            process == GetCurrentProcessId()
        }
    }

}

#[cfg(test)]
mod menu_keys {
    use super::*;
    use crate::settings as menu;

    fn held(keys: &[u8], typing: bool) -> u32 {
        menu_actions(keys, typing, &menu::profile::Profile::default())
    }

    #[test]
    fn the_keyboard_does_all_a_controller_does_in_the_menu() {
        let keys = MENU_KEYS.iter().fold(menu::CHANGES, |all, (_, action)| all | action);
        for (button, action) in MENU_BUTTONS {
            let by_name = matches!(*action, menu::FIND | menu::DEFAULT | menu::CLOSE);
            assert!(by_name || keys & action != 0, "{button:#x}");
        }
        for (at, (vk, _)) in MENU_KEYS.iter().enumerate() {
            assert!(MENU_KEYS[..at].iter().all(|(other, _)| other != vk), "{vk:#x}");
        }
    }

    #[test]
    fn a_movie_is_passed_by_a_button_a_key_or_a_click() {
        let (nobody, at_rest) = ([None; PADS], PadState::default());
        let pad = |buttons| PadState { buttons, ..PadState::default() };
        assert!(!passes_a_movie(&nobody, &[], &at_rest));
        for (buttons, passes) in [(A, true), (MENU, true), (B, false), (VIEW, false), (UP, false)] {
            let mut pads = nobody;
            pads[1] = Some(pad(buttons));
            assert_eq!(passes_a_movie(&pads, &[], &at_rest), passes, "{buttons:#x}");
            assert_eq!(passes_a_movie(&nobody, &[], &pad(buttons)), passes, "{buttons:#x}");
        }
        for (virtual_key, passes) in [(0x01, true), (0x0D, true), (0x1B, true), (0x20, true), (b'W', false), (0x79, false)] {
            let key = KeyState { scan_code: 0, code_point: 0, virtual_key, dead_key: false };
            assert_eq!(passes_a_movie(&nobody, &[key], &at_rest), passes, "{virtual_key:#x}");
        }
    }

    #[test]
    fn two_keys_together_say_something_else_than_each() {
        assert_eq!(held(&[0x0D], false), menu::CONFIRM);
        assert_eq!(held(&[0x0D, 0xa2], false), menu::CHANGES);
        assert_eq!(held(&[0x09], false), menu::NEXT_PAGE);
        assert_eq!(held(&[0x09, 0xa0], false), menu::PREV_PAGE);
    }

    #[test]
    fn letters_go_to_the_search_while_it_is_typed_in() {
        for (key, action) in [(b'Q', menu::PREV_PAGE), (b'E', menu::NEXT_PAGE), (b'C', menu::SEE)] {
            assert_eq!((held(&[key], false), held(&[key], true)), (action, 0));
        }
        assert_eq!(held(&[0x1B], true), menu::BACK);
    }
}
