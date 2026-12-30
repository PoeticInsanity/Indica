// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;

use super::driving::Seat;
use super::{DOWN, KeyState, PadState, RIGHT_SHOULDER, YAW_LEFT, YAW_RIGHT, fallback_with, with_keys};
use crate::settings::bindings::{self, Action, Bindings, Context};
use crate::settings::profile_text::action_held;

#[derive(Debug, Default)]
pub(super) struct Carried {
    context: Context,
    held: Vec<u8>,
    keys: Vec<(u8, Context)>,
}

impl Carried {
    pub(super) const fn new() -> Carried {
        Carried { context: Context::OnFoot, held: Vec::new(), keys: Vec::new() }
    }

    pub(super) fn pad(&mut self, keys: &[KeyState], context: Context, layout: impl Fn(Context) -> Bindings) -> PadState {
        let down = |vk: u8| keys.iter().any(|k| k.virtual_key == vk);
        self.keys.retain(|&(vk, _)| down(vk));
        if context != self.context {
            let before = self.context;
            for &vk in &self.held {
                if down(vk) && !self.keys.iter().any(|&(k, _)| k == vk) {
                    self.keys.push((vk, before));
                }
            }
            self.context = context;
        }
        self.keys.retain(|&(_, c)| c != context);
        self.held = keys.iter().map(|k| k.virtual_key).collect();

        let carried = |vk: u8| self.keys.iter().any(|&(k, _)| k == vk);
        let fresh: Vec<KeyState> = keys.iter().filter(|k| !carried(k.virtual_key)).copied().collect();
        let mut pad = in_context(&fresh, &layout(context), context);
        let mut contexts: Vec<Context> = Vec::new();
        for &(_, c) in &self.keys {
            if !contexts.contains(&c) {
                contexts.push(c);
            }
        }
        for c in contexts {
            let held: Vec<KeyState> = keys.iter().filter(|k| self.keys.contains(&(k.virtual_key, c))).copied().collect();
            pad = with_keys(pad, &in_context(&held, &layout(c), c));
        }
        pad
    }
}

pub(super) fn in_context(keys: &[KeyState], table: &Bindings, context: Context) -> PadState {
    if context == Context::OnFoot {
        return fallback_with(keys, table, Seat::OnFoot, bindings::at, false);
    }
    let bound: Vec<KeyState> = keys
        .iter()
        .filter(|k| !bindings::MOUSE_BUTTONS.contains(&k.virtual_key) || table.holder(k.virtual_key, None).is_some())
        .copied()
        .collect();
    let pad = fallback_with(&bound, table, Seat::OnFoot, bindings::at, false);
    if context == Context::Aircraft { flown(pad, &bound, table) } else { pad }
}

fn flown(mut pad: PadState, keys: &[KeyState], table: &Bindings) -> PadState {
    let held = |action| action_held(table, action, |vk| keys.iter().any(|k| k.virtual_key == vk));
    let push = |action| f32::from(u8::from(held(action)));
    pad.left_x = (pad.left_x + push(Action::RollRight) - push(Action::RollLeft)).clamp(-1.0, 1.0);
    if held(Action::AircraftFire) && pad.buttons & DOWN == 0 {
        pad.buttons |= RIGHT_SHOULDER;
    }
    for (yaw, bit) in [(Action::YawLeft, YAW_LEFT), (Action::YawRight, YAW_RIGHT)] {
        if held(yaw) {
            pad.buttons |= bit;
        }
    }
    pad
}

static CARRIED: Mutex<Carried> = Mutex::new(Carried::new());

pub(super) fn pad(keys: &[KeyState], context: Context, on_foot: Bindings) -> PadState {
    let layout = |c: Context| if c == Context::OnFoot { on_foot } else { layout_now(c) };
    CARRIED.lock().unwrap_or_else(|e| e.into_inner()).pad(keys, context, layout)
}

pub(super) fn layout_now(context: Context) -> Bindings {
    if *crate::settings::profile::KEYS_FIXED {
        Bindings::of_context(context)
    } else {
        *crate::settings::profile::current().layout(context)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{B, X};
    use super::*;

    const Q: u8 = b'Q';
    const SPACE: u8 = 0x20;
    const DOWN_KEY: u8 = 0x28;

    fn down(keys: &[u8]) -> Vec<KeyState> {
        keys.iter().map(|&virtual_key| KeyState { virtual_key, ..KeyState::default() }).collect()
    }

    fn flying(table: &Bindings, keys: &[u8]) -> PadState {
        in_context(&down(keys), table, Context::Aircraft)
    }

    #[test]
    fn a_and_d_yaw_while_r_and_backspace_press_x_and_b() {
        let table = Bindings::of_context(Context::Aircraft);
        for (key, buttons) in [(b'A', YAW_LEFT), (b'D', YAW_RIGHT), (b'R', X), (0x08, B)] {
            assert_eq!(flying(&table, &[key]), PadState { buttons, ..PadState::default() }, "{key:#x}");
        }
        assert_eq!(flying(&table, b"AD").buttons, YAW_LEFT | YAW_RIGHT);
    }

    #[test]
    fn the_roll_and_fire_keys_do_nothing_until_they_have_a_key() {
        let mut table = Bindings::of_context(Context::Aircraft);
        assert_eq!(flying(&table, b"ZXT"), PadState::default());
        assert!(table.read_line("RollLeft", "Z") && table.read_line("RollRight", "X") && table.read_line("AircraftFire", "T"));
        assert_eq!(flying(&table, b"Z").left_x, -1.0);
        assert_eq!(flying(&table, b"X").left_x, 1.0);
        assert_eq!(flying(&table, &[b'X', b'E']).left_x, 1.0, "with the stick's own key");
        assert_eq!(flying(&table, &[b'X', Q]).left_x, 0.0);
        assert_eq!(flying(&table, b"T").buttons, RIGHT_SHOULDER);
        assert_eq!(flying(&table, &[b'T', DOWN_KEY]).buttons, DOWN, "quick navigation");
        assert_eq!(flying(&table, &[SPACE, DOWN_KEY]).buttons, DOWN | RIGHT_SHOULDER);
    }

    #[test]
    fn outside_an_aircraft_the_flight_keys_are_not_read() {
        let mut table = Bindings::of_context(Context::Aircraft);
        assert!(table.read_line("RollLeft", "Z"));
        for context in Context::ALL.into_iter().filter(|&c| c != Context::Aircraft) {
            assert_eq!(in_context(&down(b"AZ"), &table, context), PadState::default(), "{context:?}");
        }
    }

    #[test]
    fn a_key_held_into_the_aircraft_keeps_its_meaning_until_it_is_let_go() {
        let mut carried = Carried::new();
        let mut poll = |keys: &[u8], context| carried.pad(&down(keys), context, Bindings::of_context);
        assert_eq!(poll(b"A", Context::OnFoot).left_x, -1.0);
        let boarding = poll(b"A", Context::Aircraft);
        assert_eq!((boarding.left_x, boarding.buttons), (-1.0, 0));
        assert_eq!(poll(b"", Context::Aircraft), PadState::default());
        assert_eq!(poll(b"A", Context::Aircraft).buttons, YAW_LEFT);
        assert_eq!(poll(b"A", Context::Menu).buttons, YAW_LEFT);
        assert_eq!(poll(b"", Context::Menu), PadState::default());
    }
}
