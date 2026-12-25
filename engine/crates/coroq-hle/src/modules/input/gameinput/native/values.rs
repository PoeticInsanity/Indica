// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{
    AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};

use super::super::late;
use super::table::MOST;

pub(crate) const STALL: u64 = 100_000;

const ROW: u64 = 48;
const ROW_NOW: u64 = 4;
const ROW_BEFORE: u64 = 0xC;

const MOST_UNSEEN: u8 = 8;

pub(crate) struct Bank {
    axis: [AtomicBool; MOST],
    live: [AtomicU32; MOST],
    latched: [AtomicU32; MOST],
    unseen: [AtomicU8; MOST],
    now: [AtomicU32; MOST],
    before: [AtomicU32; MOST],
    asked: [AtomicBool; MOST],
    reach: AtomicUsize,
    set: Mutex<Vec<u16>>,
}

pub(crate) fn further(a: f32, b: f32) -> f32 {
    if b.abs() > a.abs() { b } else { a }
}

fn get(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Acquire))
}

fn put(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Release);
}

impl Bank {
    pub(crate) const fn new() -> Bank {
        Bank {
            axis: [const { AtomicBool::new(false) }; MOST],
            live: [const { AtomicU32::new(0) }; MOST],
            latched: [const { AtomicU32::new(0) }; MOST],
            unseen: [const { AtomicU8::new(0) }; MOST],
            now: [const { AtomicU32::new(0) }; MOST],
            before: [const { AtomicU32::new(0) }; MOST],
            asked: [const { AtomicBool::new(false) }; MOST],
            reach: AtomicUsize::new(0),
            set: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn set_axes(&self, axes: &[u16]) {
        for (i, axis) in self.axis.iter().enumerate() {
            let moves = axes.iter().any(|&a| usize::from(a) == i);
            if axis.swap(moves, Relaxed) != moves {
                self.unseen[i].store(0, Release);
            }
        }
    }

    pub(crate) fn publish(&self, values: &[(u16, f32)]) {
        let mut set = self.set.lock().unwrap_or_else(|e| e.into_inner());
        let mut merged: Vec<(u16, f32)> = Vec::with_capacity(values.len());
        for &(i, v) in values {
            if usize::from(i) >= MOST || !v.is_finite() {
                continue;
            }
            match merged.iter_mut().find(|(j, _)| *j == i) {
                Some((_, w)) => *w = further(*w, v),
                None => merged.push((i, v)),
            }
        }
        for &i in set.iter() {
            if !merged.iter().any(|(j, _)| *j == i) {
                put(&self.live[usize::from(i)], 0.0);
            }
        }
        for &(i, v) in &merged {
            let i = usize::from(i);
            self.reach.fetch_max(i + 1, Relaxed);
            if self.axis[i].load(Relaxed) {
                put(&self.live[i], v);
                put(&self.latched[i], further(get(&self.latched[i]), v));
                continue;
            }
            let unseen = self.unseen[i].load(Acquire);
            let latched = if unseen != 0 { further(get(&self.latched[i]), v) } else { v };
            put(&self.latched[i], latched);
            if v != 0.0 && get(&self.live[i]) == 0.0 && unseen < MOST_UNSEEN {
                self.unseen[i].fetch_add(1, AcqRel);
            }
            put(&self.live[i], v);
        }
        *set = merged
            .into_iter()
            .filter(|(_, v)| *v != 0.0)
            .map(|(i, _)| i)
            .collect();
    }

    pub(crate) fn clear(&self) {
        self.set.lock().unwrap_or_else(|e| e.into_inner()).clear();
        for i in 0..self.reach.load(Relaxed) {
            self.unseen[i].store(0, Release);
            for a in [
                &self.live[i],
                &self.latched[i],
                &self.now[i],
                &self.before[i],
            ] {
                put(a, 0.0);
            }
        }
    }

    pub(crate) fn tick(&self) {
        for i in 0..self.reach.load(Relaxed) {
            let (shown, unseen) = (get(&self.now[i]), &self.unseen[i]);
            let next = if self.axis[i].load(Relaxed) {
                let (live, latched) = (get(&self.live[i]), get(&self.latched[i]));
                put(&self.latched[i], live);
                further(live, latched)
            } else if shown != 0.0 && unseen.load(Acquire) != 0 {
                0.0
            } else if unseen.fetch_update(AcqRel, Acquire, |n| n.checked_sub(1)).is_ok() {
                further(get(&self.live[i]), get(&self.latched[i]))
            } else {
                get(&self.live[i])
            };
            put(&self.before[i], shown);
            put(&self.now[i], next);
        }
    }

    pub(crate) fn now(&self, index: usize) -> f32 {
        self.now.get(index).map_or(0.0, get)
    }

    pub(crate) fn before(&self, index: usize) -> f32 {
        self.before.get(index).map_or(0.0, get)
    }

    fn ask(&self, index: usize) {
        if let Some(asked) = self.asked.get(index).filter(|asked| !asked.load(Relaxed)) {
            asked.store(true, Relaxed);
        }
    }

    pub(crate) fn asked(&self, index: u16) -> bool {
        self.asked.get(usize::from(index)).is_some_and(|asked| asked.load(Relaxed))
    }

    pub(crate) fn forget_asked(&self) {
        for asked in &self.asked {
            asked.store(false, Relaxed);
        }
    }
}

pub(crate) struct View {
    base: AtomicU64,
    len: AtomicUsize,
    size: AtomicU64,
    state_at: AtomicU64,
}

impl View {
    pub(crate) const fn new() -> View {
        View {
            base: AtomicU64::new(0),
            len: AtomicUsize::new(0),
            size: AtomicU64::new(1),
            state_at: AtomicU64::new(0),
        }
    }

    pub(crate) fn set(&self, base: u64, len: usize, size: u64, state_at: u64) {
        self.len.store(0, Relaxed);
        self.base.store(base, Relaxed);
        self.size.store(size.max(1), Relaxed);
        self.state_at.store(state_at, Relaxed);
        self.len.store(len.min(MOST), Relaxed);
    }

    pub(crate) fn index_of_state(&self, state: u64) -> Option<usize> {
        let len = self.len.load(Relaxed);
        let base = self.base.load(Relaxed);
        if len == 0 || base == 0 {
            return None;
        }
        let offset = state
            .checked_sub(self.state_at.load(Relaxed))?
            .checked_sub(base)?;
        let size = self.size.load(Relaxed);
        (offset % size == 0)
            .then_some(offset / size)
            .map(|i| i as usize)
            .filter(|&i| i < len)
    }
}

pub(crate) static BANK: Bank = Bank::new();
pub(crate) static VIEW: View = View::new();
pub(crate) static SERVING: AtomicBool = AtomicBool::new(false);
pub(crate) static OPEN: AtomicBool =
    AtomicBool::new(crate::settings::profile_text::NATIVE_KBM_DEFAULT);

static FLIGHT: AtomicBool = AtomicBool::new(false);

pub(crate) fn active() -> bool {
    OPEN.load(Relaxed) && SERVING.load(Relaxed)
}

pub(crate) fn given() -> bool {
    (OPEN.load(Relaxed) || FLIGHT.load(Relaxed)) && SERVING.load(Relaxed)
}

pub(crate) fn follow_flight(flies: bool) {
    if flies {
        BANK.forget_asked();
    }
    FLIGHT.store(flies, Relaxed);
    if !given() {
        BANK.clear();
    }
}

pub(crate) static LAST_TICK_US: AtomicU64 = AtomicU64::new(0);

pub(crate) fn ours_now(state: u64) -> Option<f32> {
    if !given() {
        return None;
    }
    let index = VIEW.index_of_state(state)?;
    BANK.ask(index);
    let v = BANK.now(index);
    (v != 0.0).then_some(v)
}

pub(crate) fn ours_before(state: u64) -> Option<f32> {
    if !given() {
        return None;
    }
    let v = BANK.before(VIEW.index_of_state(state)?);
    (v != 0.0).then_some(v)
}

pub(crate) struct Readers {
    pub filter: unsafe extern "win64" fn(*const u8, f32, u32) -> f32,
    pub no_row: u64,
}

pub(crate) static READERS: std::sync::OnceLock<Readers> = std::sync::OnceLock::new();

unsafe fn row_value(state: *const u8, row: u32, field: u64, no_row: u64) -> f32 {
    unsafe {
        let count = state.add(4).cast::<u32>().read_unaligned();
        let rows = state.add(8).cast::<u64>().read_unaligned();
        let at = if row < count {
            rows + u64::from(row) * ROW + field
        } else {
            no_row + field
        };
        (at as *const f32).read_unaligned()
    }
}

pub(crate) unsafe extern "win64" fn value_now(state: *const u8, row: u32, flags: u32) -> f32 {
    let r = READERS
        .get()
        .expect("the readers are replaced only once known");
    let own = unsafe { row_value(state, row, ROW_NOW, r.no_row) };
    let own = if row == 0 { late::instead(state as u64, own) } else { own };
    let value = ours_now(state as u64).map_or(own, |v| further(own, v));
    unsafe { (r.filter)(state, value, flags) }
}

pub(crate) unsafe extern "win64" fn value_before(state: *const u8, row: u32, flags: u32) -> f32 {
    let r = READERS
        .get()
        .expect("the readers are replaced only once known");
    let own = unsafe { row_value(state, row, ROW_BEFORE, r.no_row) };
    let value = ours_before(state as u64).map_or(own, |v| further(own, v));
    unsafe { (r.filter)(state, value, flags) }
}

pub(crate) unsafe fn pressed_at(action: *const u8, state_at: usize, flags_at: usize) -> bool {
    if action.is_null() {
        return false;
    }
    let (bits, enabled) = unsafe {
        let state = action.add(state_at);
        (
            action.add(flags_at).read(),
            state.add(0x45).read() == 1 && state.add(0x46).read() & 1 == 0,
        )
    };
    if !enabled {
        return false;
    }
    if bits & 2 != 0 && bits & 1 != 0 {
        return true;
    }
    ours_now(action as u64 + state_at as u64).is_some_and(|v| v.abs() > 0.5)
}

pub(crate) unsafe extern "win64" fn pressed(action: *const u8) -> bool {
    unsafe { pressed_at(action, STATE_AT.load(Relaxed), PRESSED_FLAGS_AT) }
}

pub(crate) const PRESSED_FLAGS_AT: usize = 0x158;
pub(crate) static STATE_AT: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
mod tests {
    use super::super::super::mouse::Wheel;
    use super::*;

    const KEY: u16 = 7;

    fn shown(bank: &Bank) -> (f32, f32) {
        bank.tick();
        (bank.before(usize::from(KEY)), bank.now(usize::from(KEY)))
    }

    fn press(bank: &Bank, value: f32) {
        bank.publish(&[(KEY, value)]);
    }

    #[test]
    fn a_press_between_two_ticks_is_shown_once() {
        let bank = Bank::new();
        press(&bank, 0.4);
        press(&bank, 1.0);
        bank.publish(&[]);
        assert_eq!(shown(&bank), (0.0, 1.0));
        assert_eq!(shown(&bank), (1.0, 0.0));
        assert_eq!(shown(&bank), (0.0, 0.0));
    }

    #[test]
    fn a_held_key_follows_its_value_and_leaves_at_the_next_tick() {
        let bank = Bank::new();
        for value in [0.4, 0.9, 0.2] {
            press(&bank, value);
            assert_eq!(shown(&bank).1, value);
        }
        assert_eq!(shown(&bank).1, 0.2);
        bank.publish(&[]);
        assert_eq!(shown(&bank), (0.2, 0.0));
    }

    #[test]
    fn a_release_between_two_ticks_is_shown_before_the_next_press() {
        let bank = Bank::new();
        press(&bank, 1.0);
        assert_eq!(shown(&bank), (0.0, 1.0));
        bank.publish(&[]);
        press(&bank, 1.0);
        assert_eq!(shown(&bank), (1.0, 0.0));
        assert_eq!(shown(&bank), (0.0, 1.0));
        assert_eq!(shown(&bank), (1.0, 1.0));
        bank.publish(&[]);
        press(&bank, 1.0);
        bank.publish(&[]);
        assert_eq!(shown(&bank), (1.0, 0.0));
        assert_eq!(shown(&bank), (0.0, 1.0));
        assert_eq!(shown(&bank), (1.0, 0.0));
    }

    #[test]
    fn every_notch_of_the_wheel_is_one_press_for_the_title() {
        for tick in [16, 33, 50, 66] {
            for stall in [None, Some(40..160), Some(72..90)] {
                let bank = Bank::new();
                let mut wheel = Wheel::default();
                wheel.scroll(4 * 120);
                let mut presses = 0;
                for ms in 0..1_500 {
                    if ms % 8 == 0 && stall.as_ref().is_none_or(|s| !s.contains(&ms)) {
                        match wheel.poll(ms) {
                            Some(_) => press(&bank, 1.0),
                            None => bank.publish(&[]),
                        }
                    }
                    if ms % tick == 0 {
                        presses += usize::from(matches!(shown(&bank), (0.0, now) if now != 0.0));
                    }
                }
                assert_eq!(presses, 4, "a tick every {tick} ms, the polls stopped {stall:?}");
            }
        }
    }

    #[test]
    fn a_moving_axis_never_shows_a_rest_and_stops_with_its_stick() {
        for moves in [&[0.0, 0.3][..], &[0.3, 0.0], &[0.0, 0.3, 0.0, 0.3], &[0.3, 0.0, 0.3, 0.0]] {
            let bank = Bank::new();
            bank.set_axes(&[KEY]);
            for update in 0..20 {
                for &value in moves {
                    press(&bank, value);
                }
                let before = if update == 0 { 0.0 } else { 0.3 };
                assert_eq!(shown(&bank), (before, 0.3), "{moves:?}, update {update}");
            }
            bank.publish(&[]);
            bank.tick();
            for _ in 0..10 {
                assert_eq!(shown(&bank).1, 0.0, "{moves:?}");
            }
        }
    }

    #[test]
    fn an_axis_shows_its_furthest_value_since_the_last_update_then_the_live_one() {
        let bank = Bank::new();
        bank.set_axes(&[KEY]);
        for value in [0.2, -0.9, 0.4] {
            press(&bank, value);
        }
        assert_eq!(shown(&bank), (0.0, -0.9));
        assert_eq!(shown(&bank), (-0.9, 0.4));
        assert_eq!(shown(&bank), (0.4, 0.4));
    }

    #[test]
    fn an_action_is_asked_for_once_the_title_reads_it() {
        let bank = Bank::new();
        bank.ask(usize::from(KEY));
        bank.ask(MOST);
        assert!(bank.asked(KEY) && !bank.asked(KEY + 1) && !bank.asked(u16::MAX));
        bank.forget_asked();
        assert!(!bank.asked(KEY));
    }

    #[test]
    fn in_flight_the_title_reads_the_yaw_with_the_native_keyboard_off() {
        const FLAGS: usize = 0x158;
        let mut action = vec![0u8; 0x160];
        action[0xD0 + 0x45] = 1;
        action[FLAGS] = 2;
        let at = action.as_ptr();
        let read = || unsafe { pressed_at(at, 0xD0, FLAGS) };
        VIEW.set(at as u64 - u64::from(KEY) * 0x160, usize::from(KEY) + 1, 0x160, 0xD0);
        SERVING.store(true, Relaxed);
        assert!(!OPEN.load(Relaxed) && !given() && !read() && !BANK.asked(KEY));
        follow_flight(true);
        assert!(given() && !active() && !read() && BANK.asked(KEY));
        press(&BANK, 1.0);
        BANK.tick();
        assert!(read());
        follow_flight(false);
        assert!(!read() && BANK.now(usize::from(KEY)) == 0.0);
        SERVING.store(false, Relaxed);
        VIEW.set(0, 0, 1, 0);
    }

    #[test]
    fn a_cleared_bank_forgets_the_press_it_was_holding_back() {
        let bank = Bank::new();
        press(&bank, 1.0);
        bank.tick();
        bank.publish(&[]);
        press(&bank, 1.0);
        bank.clear();
        assert_eq!(shown(&bank), (0.0, 0.0));
        press(&bank, 1.0);
        assert_eq!(shown(&bank), (0.0, 1.0));
    }
}
