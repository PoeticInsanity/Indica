// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const SETTLED_MS: i32 = 50;
const LOOK_ANYWAY_MS: u32 = 250;

pub(super) struct UsedKeys([AtomicU64; 4]);

pub(super) static USED: UsedKeys = UsedKeys::new();

fn readable() -> impl Iterator<Item = u8> {
    (0x08..=0xFE_u8).filter(|vk| !(0x10..=0x12).contains(vk))
}

impl UsedKeys {
    const fn new() -> UsedKeys {
        UsedKeys([const { AtomicU64::new(0) }; 4])
    }

    fn has(&self, vk: u8) -> bool {
        self.0[usize::from(vk >> 6)].load(Relaxed) & 1 << (vk & 63) != 0
    }

    fn all(&self) {
        self.0.iter().for_each(|keys| keys.store(u64::MAX, Relaxed));
    }

    pub(super) fn held(&self, down: impl Fn(u8) -> bool) -> Vec<u8> {
        readable().filter(|&vk| self.has(vk) && down(vk)).collect()
    }

    pub(super) fn find_new(&self, down: impl Fn(u8) -> bool) -> bool {
        let mut found = false;
        for vk in readable().filter(|&vk| !self.has(vk)) {
            if down(vk) {
                self.0[usize::from(vk >> 6)].fetch_or(1 << (vk & 63), Relaxed);
                found = true;
            }
        }
        found
    }
}

#[derive(Default)]
pub(super) struct Quiet {
    input_ms: Option<u32>,
    looked_ms: u32,
    settled: bool,
}

impl Quiet {
    pub(super) fn nothing_since(&mut self, input_ms: Option<u32>, now_ms: u32) -> bool {
        let same = input_ms.is_some() && input_ms == self.input_ms;
        if same && self.settled && now_ms.wrapping_sub(self.looked_ms) < LOOK_ANYWAY_MS {
            return true;
        }
        self.settled = input_ms.is_some_and(|at| now_ms.wrapping_sub(at) as i32 > SETTLED_MS);
        self.input_ms = input_ms;
        self.looked_ms = now_ms;
        false
    }
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = super::fresh::wanted_by(std::env::var("COROQ_INPUT_USED_KEYS").ok().as_deref());
        if on {
            tracing::info!(
                "input: each reading asks for the keys used since the start, a thread of its own looks for the others \
                 (COROQ_INPUT_USED_KEYS=0: each reading asks for them all)"
            );
        } else {
            USED.all();
            tracing::info!("input: each reading asks for every key (COROQ_INPUT_USED_KEYS=0)");
        }
        on
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_read_from_its_first_press_on() {
        let used = UsedKeys::new();
        assert!(used.held(|_| true).is_empty());
        assert!(!used.find_new(|_| false));
        assert!(used.find_new(|vk| vk == b'W' || vk == 0xA0));
        assert_eq!(used.held(|_| true), [b'W', 0xA0]);
        assert_eq!(used.held(|vk| vk == b'W' || vk == b'E'), [b'W']);
        assert!(!used.find_new(|vk| vk == b'W'));
        assert!(used.find_new(|vk| vk == b'E'));
        assert_eq!(used.held(|_| true), [b'E', b'W', 0xA0]);
    }

    #[test]
    fn with_every_key_used_a_reading_asks_for_them_all_as_before() {
        let before: Vec<u8> = (0x08..=0xFE_u8).filter(|vk| !(0x10..=0x12).contains(vk)).collect();
        let (asked, found) = (UsedKeys::new(), UsedKeys::new());
        asked.all();
        assert!(found.find_new(|_| true));
        for used in [asked, found] {
            assert_eq!(used.held(|_| true), before);
            assert!(!used.find_new(|_| true));
        }
    }

    #[test]
    fn the_look_for_new_keys_rests_while_nothing_is_pressed() {
        for start in [1_000, u32::MAX - 100] {
            let at = |ms: u32| start.wrapping_add(ms);
            let mut quiet = Quiet::default();
            let mut rests = |input: u32, now: u32| quiet.nothing_since(Some(at(input)), at(now));
            assert!([0, 8, 40, 60].iter().all(|&now| !rests(0, now)));
            assert!([68, 160, 300].iter().all(|&now| rests(0, now)));
            assert!(!rests(0, 310));
            assert!(rests(0, 318));
            assert!(!rests(312, 320));
            assert!(!rests(312, 328));
        }
    }

    #[test]
    fn without_the_time_of_the_last_input_every_look_is_made() {
        let mut quiet = Quiet::default();
        assert!((0..40).all(|n| !quiet.nothing_since(None, n * 8)));
    }
}
