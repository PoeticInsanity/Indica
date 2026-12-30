// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use super::{FALLBACK, LEFT_STICK, PadState, RIGHT_STICK, prompts};
use crate::settings::bindings::{Action, Bindings};
use crate::settings::padmap::PULL;
use crate::settings::profile_text::action_held;

const CLICKS: u32 = LEFT_STICK | RIGHT_STICK;
const WINDOW_US: u64 = 32_000;
const KEY_LIFT: Duration = Duration::from_millis(50);
const KEY_PRESS: Duration = Duration::from_millis(50);

fn requested(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) static ENABLED: LazyLock<bool> = LazyLock::new(|| {
    let enabled = requested(std::env::var("COROQ_INPUT_FOCUS_FIX").ok().as_deref());
    tracing::info!(enabled, "input: COROQ_INPUT_FOCUS_FIX");
    enabled
});

#[derive(Default)]
pub(super) struct Pads {
    pub(super) chords: [Chord; FALLBACK + 1],
    mouse_stick: [f32; 2],
    motion_at: Option<u64>,
}

impl Pads {
    pub(super) fn mouse(&mut self, mouse: &PadState, now: u64) {
        let stick = [mouse.right_x, mouse.right_y];
        if self.mouse_stick != stick {
            self.mouse_stick = stick;
            self.motion_at = (!prompts::button_or_trigger(mouse)).then_some(now);
        }
    }

    pub(super) fn breaks_tie(&self, pad: &PadState, timestamp: u64) -> bool {
        self.motion_at == Some(timestamp) && prompts::button_or_trigger(pad)
    }
}

struct Press {
    sequence: u64,
    since: u64,
}

#[derive(Default)]
pub(super) struct Chord {
    down: bool,
    aimed: bool,
    unread: Option<Press>,
}

impl Chord {
    pub(super) fn poll(&mut self, pad: &mut PadState, sequence: u64, now: u64) {
        let down = pad.buttons & CLICKS == CLICKS;
        let aiming = pad.left_trigger >= PULL;
        if down && !self.down {
            self.unread = Some(Press {
                sequence: sequence + 1,
                since: now,
            });
        }
        let keep = down || (self.aimed && aiming);
        if !keep || pad.buttons & !CLICKS != 0 || pad.right_trigger >= PULL {
            self.unread = None;
        }
        self.aimed = aiming;
        if let Some(press) = &self.unread {
            if now.saturating_sub(press.since) >= WINDOW_US {
                self.unread = None;
            } else if !down {
                pad.buttons |= CLICKS;
            }
        }
        self.down = pad.buttons & CLICKS == CLICKS;
    }

    pub(super) fn delivered(&mut self, sequence: u64) {
        if self.unread.as_ref().is_some_and(|p| sequence >= p.sequence) {
            self.unread = None;
        }
    }

    pub(super) fn change_source(&mut self) {
        self.unread = None;
    }
}

#[derive(Default)]
struct Key {
    clicked: bool,
    press: Option<Instant>,
}

impl Key {
    fn step(&mut self, buttons: u32, held: bool, now: Instant) -> u32 {
        if self.press.is_none() && held {
            self.press = Some(if self.clicked { now + KEY_LIFT } else { now });
        }
        match self.press {
            Some(press) if now < press => buttons & !CLICKS,
            Some(press) if held || now < press + KEY_PRESS => buttons | CLICKS,
            _ => {
                *self = Key { clicked: buttons & CLICKS != 0, press: None };
                buttons
            }
        }
    }
}

pub(super) fn key_held(on_foot: &Bindings, here: Option<&Bindings>, held: impl Fn(u8) -> bool) -> bool {
    action_held(on_foot, Action::Focus, |vk| held(vk) && here.is_none_or(|keys| keys.holder(vk, None).is_none()))
}

pub(super) fn clicks(buttons: u32, held: bool) -> u32 {
    static KEY: Mutex<Key> = Mutex::new(Key { clicked: false, press: None });
    KEY.lock().unwrap_or_else(|e| e.into_inner()).step(buttons, held, Instant::now())
}

#[cfg(test)]
mod tests {
    use super::super::A;
    use super::*;
    use crate::settings::bindings::Context;

    const CAPS_LOCK: u8 = 0x14;

    #[test]
    fn the_key_clicks_both_sticks_and_lifts_the_one_already_down_first() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut key = Key::default();
        assert_eq!(key.step(A, false, at(0)), A);
        assert_eq!(key.step(A, true, at(10)), A | CLICKS);
        assert_eq!(key.step(0, true, at(500)), CLICKS);
        assert_eq!(key.step(0, false, at(501)), 0);

        assert_eq!(key.step(LEFT_STICK, false, at(600)), LEFT_STICK);
        assert_eq!(key.step(LEFT_STICK | A, true, at(610)), A);
        assert_eq!(key.step(LEFT_STICK, true, at(659)), 0);
        assert_eq!(key.step(LEFT_STICK, true, at(660)), CLICKS);
        assert_eq!(key.step(LEFT_STICK, false, at(720)), LEFT_STICK);
    }

    #[test]
    fn a_short_press_is_long_enough_to_be_read() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut key = Key::default();
        assert_eq!(key.step(0, true, at(0)), CLICKS);
        assert_eq!(key.step(0, false, at(5)), CLICKS);
        assert_eq!(key.step(0, false, at(50)), 0);

        assert_eq!(key.step(RIGHT_STICK, false, at(60)), RIGHT_STICK);
        assert_eq!(key.step(RIGHT_STICK, true, at(70)), 0);
        assert_eq!(key.step(RIGHT_STICK, false, at(80)), 0);
        assert_eq!(key.step(RIGHT_STICK, false, at(120)), CLICKS);
        assert_eq!(key.step(RIGHT_STICK, false, at(170)), RIGHT_STICK);
    }

    #[test]
    fn a_key_with_a_use_of_its_own_in_a_vehicle_keeps_it_there() {
        let on_foot = Bindings::of_context(Context::OnFoot);
        let mut driving = Bindings::of_context(Context::Vehicle);
        let down = |vk| vk == CAPS_LOCK;
        assert!(key_held(&on_foot, None, down) && key_held(&on_foot, Some(&driving), down));
        assert!(!key_held(&on_foot, None, |vk| vk == b'E'));
        assert!(driving.read_line("MouseSteer", "CapsLock"));
        assert!(key_held(&on_foot, None, down) && !key_held(&on_foot, Some(&driving), down));
    }
}
