// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::settings::bindings::Context;
use crate::settings::padmap::{self, Button, PadMap, Pulled};
use crate::settings::profile::{self, Profile};
use crate::settings::profile_text::StickSettings;

use super::{KeyState, PADS, PadState, Rumbler, Source};

const _: () = {
    let ours = [
        (Button::A, super::A),
        (Button::B, super::B),
        (Button::X, super::X),
        (Button::Y, super::Y),
        (Button::LB, super::LEFT_SHOULDER),
        (Button::RB, super::RIGHT_SHOULDER),
        (Button::LS, super::LEFT_STICK),
        (Button::RS, super::RIGHT_STICK),
        (Button::View, super::VIEW),
        (Button::Menu, super::MENU),
        (Button::DPadUp, super::UP),
        (Button::DPadDown, super::DOWN),
        (Button::DPadLeft, super::LEFT),
        (Button::DPadRight, super::RIGHT),
    ];
    let mut i = 0;
    while i < ours.len() {
        assert!(ours[i].0.bit() == ours[i].1);
        i += 1;
    }
    assert!(padmap::GUIDE_BIT == super::GUIDE);
};

static BUTTONS: [AtomicU64; PADS] = [const { AtomicU64::new(0) }; PADS];
static DOWN: [AtomicU32; PADS] = [const { AtomicU32::new(0) }; PADS];
static PRESENT: AtomicU32 = AtomicU32::new(0);
static EASED: AtomicU32 = AtomicU32::new(0);
static HELD: AtomicU32 = AtomicU32::new(0);
static IN_FORCE: Mutex<[PadMap; PADS]> = Mutex::new([PadMap::OWN; PADS]);

const TOUCHED: f32 = 0.1;

struct Remapped {
    inner: Box<dyn Source>,
    context: Context,
    map: PadMap,
    sticks: StickSettings,
    pulled: [Pulled; PADS],
    carried: [Carried; PADS],
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Carried {
    context: Context,
    down: u32,
    given: PadMap,
    kept: [Option<Button>; Button::COUNT],
}

impl Carried {
    pub(super) const NONE: Carried =
        Carried { context: Context::OnFoot, down: 0, given: PadMap::OWN, kept: [None; Button::COUNT] };

    pub(super) fn map(&mut self, context: Context, layout: &PadMap, down: u32) -> PadMap {
        let held = |button: Button, all: u32| all & (1 << button.index()) != 0;
        let changed = std::mem::replace(&mut self.context, context) != context;
        let mut map = *layout;
        for button in Button::ALL {
            let kept = &mut self.kept[button.index()];
            if !held(button, down) {
                *kept = None;
            } else if changed && held(button, self.down) {
                *kept = Some(self.given.target(button));
            }
            if let Some(console) = *kept {
                map.play(button, console);
            }
        }
        self.down = down;
        self.given = map;
        map
    }
}

fn layout(profile: &Profile, contexts: bool, now: impl FnOnce() -> Context) -> (Context, PadMap) {
    if !contexts || !profile.pads.any() {
        return (Context::OnFoot, profile.pad);
    }
    let context = match now() {
        context if padmap::PadLayouts::CONTEXTS.contains(&context) => context,
        _ => Context::OnFoot,
    };
    (context, *profile.pad_layout(context))
}

pub(super) fn mapped(map: &PadMap, raw: PadState, pulls: &mut Pulled) -> (PadState, [bool; 2]) {
    let triggers = [raw.left_trigger, raw.right_trigger];
    let pulled = pulls.update(triggers);
    let (buttons, [left_trigger, right_trigger]) = padmap::apply(map, raw.buttons, triggers, pulled);
    let pad = PadState {
        buttons,
        left_trigger,
        right_trigger,
        ..raw
    };
    (pad, pulled)
}

impl Source for Remapped {
    fn pad(&mut self, slot: usize) -> Option<PadState> {
        if slot == 0 {
            let current = profile::current();
            (self.context, self.map) = if *profile::PAD_FIXED {
                (Context::OnFoot, PadMap::OWN)
            } else {
                layout(&current, padmap::contexts_on(), super::driving::context_now)
            };
            self.sticks = current.sticks;
        }
        let Some(raw) = self.inner.pad(slot) else {
            self.pulled[slot] = Pulled::default();
            self.carried[slot] = Carried::NONE;
            BUTTONS[slot].store(0, Ordering::Relaxed);
            DOWN[slot].store(0, Ordering::Relaxed);
            PRESENT.fetch_and(!(1 << slot), Ordering::Relaxed);
            EASED.fetch_and(!(1 << slot), Ordering::Relaxed);
            HELD.fetch_and(!(1 << slot), Ordering::Relaxed);
            return None;
        };
        let down = padmap::down(raw.buttons, [raw.left_trigger, raw.right_trigger].map(|v| v > TOUCHED));
        let map = self.carried[slot].map(self.context, &self.map, down);
        IN_FORCE.lock().unwrap_or_else(|e| e.into_inner())[slot] = map;
        let (pad, pulled) = mapped(&map, raw, &mut self.pulled[slot]);
        BUTTONS[slot].store((u64::from(raw.buttons) << 32) | u64::from(pad.buttons), Ordering::Relaxed);
        DOWN[slot].store(padmap::down(raw.buttons, pulled), Ordering::Relaxed);
        PRESENT.fetch_or(1 << slot, Ordering::Relaxed);
        let shaped = super::sticks::shaped(pad, self.sticks, super::sticks::gameplay);
        if pad.pressed() && !shaped.pressed() {
            EASED.fetch_or(1 << slot, Ordering::Relaxed);
        } else {
            EASED.fetch_and(!(1 << slot), Ordering::Relaxed);
        }
        if pad.pressed() {
            HELD.fetch_or(1 << slot, Ordering::Relaxed);
        } else {
            HELD.fetch_and(!(1 << slot), Ordering::Relaxed);
        }
        Some(shaped)
    }

    fn keys(&mut self) -> Vec<KeyState> {
        self.inner.keys()
    }

    fn rumbler(&self) -> Rumbler {
        self.inner.rumbler()
    }
}

pub(super) fn eased(slot: usize) -> bool {
    EASED.load(Ordering::Relaxed) & (1 << slot) != 0
}

pub(super) fn wrap(inner: Box<dyn Source>) -> Box<dyn Source> {
    Box::new(Remapped {
        inner,
        context: Context::OnFoot,
        map: PadMap::OWN,
        sticks: StickSettings::default(),
        pulled: [Pulled::default(); PADS],
        carried: [Carried::NONE; PADS],
    })
}

pub(super) fn navigation(slot: usize, buttons: u32) -> u32 {
    let both = BUTTONS[slot].load(Ordering::Relaxed);
    let (pressed, rearranged) = ((both >> 32) as u32, both as u32);
    pressed | (buttons & !rearranged)
}

pub(super) fn in_force(slot: usize) -> PadMap {
    IN_FORCE.lock().unwrap_or_else(|e| e.into_inner())[slot]
}

pub(super) fn played_by(map: &PadMap, console: u32) -> u32 {
    if console == 0 {
        return 0;
    }
    Button::ALL
        .into_iter()
        .filter(|&p| map.target(p).bit() & console != 0)
        .fold(console, |all, p| all | p.bit())
}

pub(crate) fn down() -> u32 {
    DOWN.iter().fold(0, |all, d| all | d.load(Ordering::Relaxed))
}

pub(crate) fn any_pad() -> bool {
    PRESENT.load(Ordering::Relaxed) != 0
}

pub(super) fn here(slot: usize) -> bool {
    PRESENT.load(Ordering::Relaxed) & (1 << slot) != 0
}

pub(super) fn held() -> u32 {
    HELD.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::Button::{A, B, X, Y};
    use super::*;

    fn swapped(one: Button, other: Button) -> PadMap {
        let mut map = PadMap::OWN;
        map.assign(one, other);
        map
    }

    #[test]
    fn a_button_held_into_a_vehicle_keeps_its_role_until_it_is_let_go() {
        let mut carried = Carried::NONE;
        let mut plays = |context, held: &[Button]| {
            let layout = if context == Context::Vehicle { swapped(A, X) } else { PadMap::OWN };
            let down = held.iter().fold(0, |all, button| all | 1 << button.index());
            let map = carried.map(context, &layout, down);
            [A, X].map(|button| map.target(button))
        };
        assert_eq!(plays(Context::OnFoot, &[X]), [A, X]);
        assert_eq!(plays(Context::Vehicle, &[X]), [X, X], "still held, A already plays the vehicle's");
        assert_eq!(plays(Context::Vehicle, &[X, A]), [X, X]);
        assert_eq!(plays(Context::Vehicle, &[A]), [X, A], "let go");
        assert_eq!(plays(Context::Vehicle, &[X]), [X, A]);
        assert_eq!(plays(Context::OnFoot, &[X]), [A, A], "out of the vehicle, still held");
        assert_eq!(plays(Context::Vehicle, &[X]), [X, A], "back in it");
        assert_eq!(plays(Context::OnFoot, &[]), [A, X]);
    }

    #[test]
    fn a_trigger_held_into_a_vehicle_goes_on_as_it_was() {
        let vehicle = swapped(Button::RT, Button::RB);
        let mut carried = Carried::NONE;
        let mut pulls = Pulled::default();
        let mut poll = |context, layout: &PadMap, right_trigger: f32| {
            let raw = PadState { right_trigger, ..PadState::default() };
            let down = padmap::down(raw.buttons, [false, right_trigger > TOUCHED]);
            let (pad, _) = mapped(&carried.map(context, layout, down), raw, &mut pulls);
            (pad.right_trigger, pad.buttons)
        };
        assert_eq!(poll(Context::OnFoot, &PadMap::OWN, 0.3), (0.3, 0));
        assert_eq!(poll(Context::Vehicle, &vehicle, 0.8), (0.8, 0));
        assert_eq!(poll(Context::Vehicle, &vehicle, 0.0), (0.0, 0));
        assert_eq!(poll(Context::Vehicle, &vehicle, 0.8), (0.0, super::super::RIGHT_SHOULDER));
    }

    #[test]
    fn each_vehicle_has_its_buttons_and_the_rest_those_used_on_foot() {
        let mut profile = Profile { pad: swapped(A, B), ..Profile::default() };
        let never = || -> Context { panic!("the title was asked for nothing") };
        assert_eq!(layout(&profile, true, never), (Context::OnFoot, profile.pad), "no vehicle has buttons of its own");
        profile.set_pad_layout(Context::Boat, swapped(X, Y));
        assert_eq!(layout(&profile, false, never), (Context::OnFoot, profile.pad), "COROQ_PAD_CONTEXTS=0");
        for context in Context::ALL {
            let (used, map) = layout(&profile, true, || context);
            let vehicle = padmap::PadLayouts::CONTEXTS.contains(&context);
            assert_eq!(used, if vehicle { context } else { Context::OnFoot }, "{context:?}");
            assert_eq!(map, if context == Context::Boat { swapped(X, Y) } else { swapped(A, B) }, "{context:?}");
        }
    }
}
