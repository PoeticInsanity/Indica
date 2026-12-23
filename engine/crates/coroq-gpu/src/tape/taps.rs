// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::event::WORDS;
use super::methods::{self, CLEAR_DEPTH, DEPTH_BOUNDS, METHODS, Method};
use crate::device::object::{DEVICE, FENCE, LIST, QUEUE, RESOURCE};

type Call = extern "system" fn(u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) -> u64;
type ClearDepth = extern "system" fn(u64, u64, u64, f32, u64, u64, u64) -> u64;
type DepthBounds = extern "system" fn(u64, f32, f32) -> u64;

const TABLES: usize = 16;
const SLOTS: usize = 160;

static ORIGINALS: [[AtomicUsize; SLOTS]; TABLES] = [const { [const { AtomicUsize::new(0) }; SLOTS] }; TABLES];

pub(super) unsafe fn call(function: *const (), method: &Method, w: &[u64; WORDS]) -> u64 {
    unsafe {
        match (method.table, method.slot) {
            (LIST, CLEAR_DEPTH) => {
                let depth = f32::from_bits(w[3] as u32);
                std::mem::transmute::<*const (), ClearDepth>(function)(w[0], w[1], w[2], depth, w[4], w[5], w[6])
            }
            (LIST, DEPTH_BOUNDS) => {
                let [low, high] = [w[1], w[2]].map(|bits| f32::from_bits(bits as u32));
                std::mem::transmute::<*const (), DepthBounds>(function)(w[0], low, high)
            }
            _ => std::mem::transmute::<*const (), Call>(function)(
                w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7], w[8], w[9], w[10], w[11],
            ),
        }
    }
}

pub(super) fn original(method: &Method) -> *const () {
    ORIGINALS[method.table][method.slot].load(Ordering::Acquire) as *const ()
}

#[allow(clippy::too_many_arguments)]
extern "system" fn tap<const TABLE: usize, const SLOT: usize>(
    a: u64,
    b: u64,
    c: u64,
    d: u64,
    e: u64,
    f: u64,
    g: u64,
    h: u64,
    i: u64,
    j: u64,
    k: u64,
    l: u64,
) -> u64 {
    super::record::tapped((TABLE << 8 | SLOT) as u16, [a, b, c, d, e, f, g, h, i, j, k, l])
}

extern "system" fn tap_clear_depth(this: u64, handle: u64, flags: u64, depth: f32, stencil: u64, count: u64, rects: u64) -> u64 {
    let words = [this, handle, flags, u64::from(depth.to_bits()), stencil, count, rects, 0, 0, 0, 0, 0];
    super::record::tapped((LIST << 8 | CLEAR_DEPTH) as u16, words)
}

extern "system" fn tap_depth_bounds(this: u64, low: f32, high: f32) -> u64 {
    let words = [this, u64::from(low.to_bits()), u64::from(high.to_bits()), 0, 0, 0, 0, 0, 0, 0, 0, 0];
    super::record::tapped((LIST << 8 | DEPTH_BOUNDS) as u16, words)
}

macro_rules! taps {
    ($($table:ident: $($slot:literal)*;)*) => { [$($(($table, $slot, tap::<$table, $slot> as *const ())),*),*] };
}

struct Taps([(usize, usize, *const ()); 96]);
unsafe impl Sync for Taps {}

static TAPS: Taps = Taps(taps! {
    DEVICE: 8 9 10 11 12 14 16 17 18 19 20 21 22 23 24 27 28 29 36 39 41 48 61 62 70 71 73 76 80 86 127 133;
    RESOURCE: 8 9;
    FENCE: 9 10;
    QUEUE: 10 14 15 30 32 33;
    LIST: 9 10 12 13 14 15 16 17 19 20 21 22 23 24 25 26 28 29 30 32 35 36 37 38 39 40 41 42 43 44 45 46 47 48 50 52
        59 60 69 70 71 72 78 83 84 98 124 127 129 130 137 142 146 148;
});

fn tap_of(method: &Method) -> Option<*const ()> {
    match (method.table, method.slot) {
        (LIST, CLEAR_DEPTH) => Some(tap_clear_depth as *const ()),
        (LIST, DEPTH_BOUNDS) => Some(tap_depth_bounds as *const ()),
        (table, slot) => TAPS.0.iter().find(|tap| (tap.0, tap.1) == (table, slot)).map(|tap| tap.2),
    }
}

static WATCHED: Mutex<Vec<usize>> = Mutex::new(Vec::new());

pub(super) fn watch(table: usize, functions: *const *const ()) {
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
    let mut watched = WATCHED.lock().unwrap_or_else(|e| e.into_inner());
    if watched.contains(&(functions as usize)) {
        return;
    }
    watched.push(functions as usize);
    let newer = crate::device::title_device::newer();
    let taps: Vec<_> = METHODS
        .iter()
        .filter(|method| method.table == table)
        .filter_map(|method| Some((method, methods::slot_of(method, newer)?, tap_of(method)?)))
        .collect();
    let Some(last) = taps.iter().map(|tap| tap.1).max() else { return };
    let len = (last + 1) * size_of::<*const ()>();
    let mut before = 0;
    if unsafe { VirtualProtect(functions.cast(), len, PAGE_READWRITE, &mut before) } == 0 {
        tracing::error!(table, "frame recording: a table of functions cannot be changed, its calls are not recorded");
        return;
    }
    for (method, slot, tap) in taps {
        let at = unsafe { functions.add(slot) }.cast_mut();
        let known = ORIGINALS[table][method.slot].swap(unsafe { at.read() } as usize, Ordering::AcqRel);
        if known != 0 && known != unsafe { at.read() } as usize {
            tracing::error!(table, slot, "frame recording: two tables give one method two functions");
        }
        unsafe { at.write(tap) };
    }
    unsafe { VirtualProtect(functions.cast(), len, before, &mut before) };
}

#[cfg(test)]
mod tests {
    use super::*;

    static CLEARED: Mutex<Option<([u64; 6], f32)>> = Mutex::new(None);
    static BOUNDS: Mutex<Option<(u64, [f32; 2])>> = Mutex::new(None);

    extern "system" fn cleared(this: u64, handle: u64, flags: u64, depth: f32, stencil: u64, count: u64, rects: u64) -> u64 {
        *CLEARED.lock().unwrap() = Some(([this, handle, flags, stencil, count, rects], depth));
        5
    }

    extern "system" fn bounded(this: u64, low: f32, high: f32) -> u64 {
        *BOUNDS.lock().unwrap() = Some((this, [low, high]));
        6
    }

    #[test]
    fn a_depth_goes_through_a_tap_as_it_came() {
        let method = |slot| METHODS.iter().find(|m| (m.table, m.slot) == (LIST, slot)).expect("a method of a list");
        let through = |slot: usize, to: *const ()| {
            ORIGINALS[LIST][slot].store(to as usize, Ordering::Release);
            tap_of(method(slot)).expect("a tap")
        };
        let clear = through(CLEAR_DEPTH, cleared as *const ());
        let clear = unsafe { std::mem::transmute::<*const (), ClearDepth>(clear) };
        assert_eq!(clear(1, 2, 3, 0.375, 4, 5, 6), 5);
        assert_eq!(*CLEARED.lock().unwrap(), Some(([1, 2, 3, 4, 5, 6], 0.375)));
        let bounds = through(DEPTH_BOUNDS, bounded as *const ());
        let bounds = unsafe { std::mem::transmute::<*const (), DepthBounds>(bounds) };
        assert_eq!(bounds(7, 0.125, 0.75), 6);
        assert_eq!(*BOUNDS.lock().unwrap(), Some((7, [0.125, 0.75])));
        for slot in [CLEAR_DEPTH, DEPTH_BOUNDS] {
            ORIGINALS[LIST][slot].store(0, Ordering::Release);
        }
    }

    #[test]
    fn every_recorded_method_has_its_tap() {
        let without: Vec<&str> = METHODS.iter().filter(|m| tap_of(m).is_none()).map(|m| m.name).collect();
        assert!(without.is_empty(), "{without:?}");
        for (table, slot, _) in TAPS.0 {
            assert!(METHODS.iter().any(|m| (m.table, m.slot) == (table, slot)), "no method for {table} {slot}");
        }
        for method in METHODS {
            assert!(method.args.len() < WORDS, "{}", method.name);
            assert_eq!(methods::of(method.id()).map(|m| m.name), Some(method.name));
        }
    }
}
