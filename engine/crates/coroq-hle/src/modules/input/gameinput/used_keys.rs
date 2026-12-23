// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const SETTLED_MS: i32 = 50;
const LOOKS_SKIPPED: u32 = 2;
const USED_HALF: u64 = 0xFFFF_FFFF;

pub(super) struct UsedKeys([AtomicU64; 8]);

pub(super) static USED: UsedKeys = UsedKeys::new();

pub(super) struct Reading([u64; 8]);

fn readable() -> impl Iterator<Item = u8> {
    (0x08..=0xFE_u8).filter(|vk| !(0x10..=0x12).contains(vk))
}

fn place(vk: u8) -> (usize, u64, u64) {
    let used = 1 << (vk & 31);
    (usize::from(vk >> 5), used, used << 32)
}

impl Reading {
    pub(super) fn held(&self, down: impl Fn(u8) -> bool) -> Vec<u8> {
        let holds = |&vk: &u8| {
            let (at, used, found) = place(vk);
            self.0[at] & found != 0 || (self.0[at] & used != 0 && down(vk))
        };
        readable().filter(holds).collect()
    }
}

impl UsedKeys {
    const fn new() -> UsedKeys {
        UsedKeys([const { AtomicU64::new(0) }; 8])
    }

    fn all(&self) {
        self.0.iter().for_each(|keys| keys.store(USED_HALF, Relaxed));
    }

    pub(super) fn read(&self) -> Reading {
        Reading(std::array::from_fn(|at| self.0[at].fetch_and(USED_HALF, Relaxed)))
    }

    pub(super) fn find_new(&self, down: impl Fn(u8) -> bool) -> bool {
        let mut any = false;
        for vk in readable() {
            let (at, used, found) = place(vk);
            if self.0[at].load(Relaxed) & used == 0 && down(vk) {
                self.0[at].fetch_or(used | found, Relaxed);
                any = true;
            }
        }
        any
    }
}

#[derive(Default)]
pub(super) struct Quiet {
    input_ms: Option<u32>,
    skipped: u32,
    settled: bool,
}

impl Quiet {
    pub(super) fn nothing_since(&mut self, input_ms: Option<u32>, now_ms: u32) -> bool {
        let same = input_ms.is_some() && input_ms == self.input_ms;
        if same && self.settled && self.skipped < LOOKS_SKIPPED {
            self.skipped += 1;
            return true;
        }
        self.settled = input_ms.is_some_and(|at| now_ms.wrapping_sub(at) as i32 > SETTLED_MS);
        self.input_ms = input_ms;
        self.skipped = 0;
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
        assert!(used.read().held(|_| true).is_empty());
        assert!(!used.find_new(|_| false));
        assert!(used.find_new(|vk| vk == b'W' || vk == 0xA0));
        assert_eq!(used.read().held(|_| true), [b'W', 0xA0]);
        assert_eq!(used.read().held(|vk| vk == b'W' || vk == b'E'), [b'W']);
        assert!(!used.find_new(|vk| vk == b'W'));
        assert!(used.find_new(|vk| vk == b'E'));
        assert_eq!(used.read().held(|_| true), [b'E', b'W', 0xA0]);
    }

    #[test]
    fn a_first_press_is_held_at_the_next_reading_even_when_the_key_is_up_again() {
        let up = |_: u8| false;
        for vk in readable() {
            let used = UsedKeys::new();
            assert!(used.find_new(|k| k == vk));
            assert_eq!(used.read().held(up), [vk]);
            assert!(used.read().held(up).is_empty());
            assert_eq!(used.read().held(|k| k == vk), [vk]);
        }
        let used = UsedKeys::new();
        assert!(used.find_new(|vk| vk == b'W'));
        used.read();
        assert!(used.read().held(up).is_empty());
    }

    #[test]
    fn with_every_key_used_a_reading_asks_for_them_all_as_before() {
        let before: Vec<u8> = (0x08..=0xFE_u8).filter(|vk| !(0x10..=0x12).contains(vk)).collect();
        let (asked, found) = (UsedKeys::new(), UsedKeys::new());
        asked.all();
        assert!(asked.read().held(|_| false).is_empty());
        assert!(found.find_new(|_| true));
        for used in [asked, found] {
            assert_eq!(used.read().held(|_| true), before);
            assert!(!used.find_new(|_| true));
            assert!(used.read().held(|_| false).is_empty());
        }
    }

    #[test]
    fn two_looks_in_three_are_skipped_while_nothing_is_pressed() {
        for start in [1_000, u32::MAX - 100] {
            let at = |ms: u32| start.wrapping_add(ms);
            let mut quiet = Quiet::default();
            let mut rests = |input: u32, now: u32| quiet.nothing_since(Some(at(input)), at(now));
            assert!([0, 8, 40, 60].iter().all(|&now| !rests(0, now)));
            for look in (0..5).map(|n| 68 + 24 * n) {
                assert!(rests(0, look) && rests(0, look + 8) && !rests(0, look + 16));
            }
            assert!(rests(0, 188));
            assert!(!rests(190, 196));
            assert!(!rests(190, 204));
        }
    }

    #[test]
    fn without_the_time_of_the_last_input_every_look_is_made() {
        let mut quiet = Quiet::default();
        assert!((0..40).all(|n| !quiet.nothing_since(None, n * 8)));
    }
}
