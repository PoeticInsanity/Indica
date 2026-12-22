// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU8, Ordering};

use super::super::SLOT_STRIDES_COUNT;
use super::super::bitcode::{Attr, Bin, Term, V, pred};
use super::{Lower, Why};
use crate::resource::{Site, Source};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntelProfile(u8);

impl IntelProfile {
    const TABLE_ATOMICS: u8 = 1;
    const PERM_BYTES: u8 = 2;
    const MEDIAN_BITS: u8 = 4;

    pub fn select(table_atomics: bool, perm_bytes: bool, median_bits: bool) -> Self {
        let mut bits = 0;
        if table_atomics {
            bits |= Self::TABLE_ATOMICS;
        }
        if perm_bytes {
            bits |= Self::PERM_BYTES;
        }
        if median_bits {
            bits |= Self::MEDIAN_BITS;
        }
        Self(bits)
    }

    pub fn key(self) -> u8 {
        self.0
    }

    pub fn table_atomics(self) -> bool {
        self.0 & Self::TABLE_ATOMICS != 0
    }

    pub fn perm_bytes(self) -> bool {
        self.0 & Self::PERM_BYTES != 0
    }

    pub fn median_bits(self) -> bool {
        self.0 & Self::MEDIAN_BITS != 0
    }
}

pub const VIEW_INT32: u32 = 1;

pub const VIEW_SIGNED: u32 = 2;

pub const VIEW_INTEGER: u32 = 4;

static PROFILE: AtomicU8 = AtomicU8::new(0);

thread_local! {
    static POSED: std::cell::Cell<Option<IntelProfile>> = const { std::cell::Cell::new(None) };
}

pub fn set_intel_profile(profile: IntelProfile) {
    PROFILE.store(profile.0, Ordering::Relaxed);
}

pub fn with_intel_profile<R>(profile: IntelProfile, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<IntelProfile>);
    impl Drop for Restore {
        fn drop(&mut self) {
            POSED.set(self.0);
        }
    }
    let _restore = Restore(POSED.replace(Some(profile)));
    f()
}

pub fn intel_profile() -> IntelProfile {
    POSED.get().unwrap_or_else(|| IntelProfile(PROFILE.load(Ordering::Relaxed)))
}

pub fn intel_sources() -> &'static [u8; 32] {
    const WITH_INTEL: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/intel_sources.rs"));
    &WITH_INTEL
}

pub(super) fn atomic(
    l: &mut Lower,
    (site, src): (Site, &Source),
    guard: Option<V>,
    op: u32,
    (raw, off): (V, V),
    (vals, old): (&[V], V),
) -> Result<Option<V>, Why> {
    if !intel_profile().table_atomics() {
        return Ok(None);
    }
    let Some((int, signed)) = marks(l, src)? else {
        return Ok(None);
    };
    super::super::fired("ARC-TABLE-ATOMIC");
    let c = l.cur;
    let two = l.s.m.i32(2);
    let element = l.s.m.bin(c, Bin::LShr, off, two);
    let iu = l.s.m.undef(l.s.t.i32);
    let at = l.begin_guarded(guard);
    let [typed, on_uint, on_sint, on_raw, join] = [(); 5].map(|()| l.s.m.new_block());
    l.s.m.terminate(l.cur, Term::CondBr(int, typed, on_raw));
    l.s.m
        .terminate(typed, Term::CondBr(signed, on_sint, on_uint));
    let mut ends = Vec::new();
    for (block, component) in [(on_uint, 0x105), (on_sint, 0x104)] {
        l.cur = block;
        let h = l.handle(site, src, false, (10 | 0x1000, component))?;
        let r = emit(l, op, h, [element, iu, iu], vals);
        ends.push((r, l.cur));
        l.s.m.terminate(l.cur, Term::Br(join));
    }
    l.cur = on_raw;
    let r = emit(l, op, raw, [off, iu, iu], vals);
    ends.push((r, l.cur));
    l.s.m.terminate(l.cur, Term::Br(join));
    l.cur = join;
    let i32t = l.s.t.i32;
    let phi = l.s.m.phi(join, i32t);
    l.s.m.set_phi(phi, ends);
    Ok(Some(l.end_guarded(at, &[(phi, old)])[0]))
}

pub(super) fn median(l: &mut Lower, a: V, b: V, third: V) -> Option<V> {
    if !intel_profile().median_bits() {
        return None;
    }
    super::super::fired("ARC-MEDIAN-BITS");
    let c = l.cur;
    let low = l.binary(36, a, b);
    let high = l.binary(35, a, b);
    let top = l.binary(36, high, third);
    let median = l.binary(35, low, top);
    let least = l.binary(36, low, third);
    let [first, second, last] = [a, b, third].map(|v| l.is_nan_f32(v));
    let nan = l.s.m.bin(c, Bin::Or, first, second);
    let nan = l.s.m.bin(c, Bin::Or, nan, last);
    let (least, median) = (l.as_int(least), l.as_int(median));
    let bits = l.s.m.select(c, nan, least, median);
    Some(l.as_float(bits))
}

pub(super) fn perm_bytes(l: &mut Lower, a: V, b: V, sel: u32) -> Option<V> {
    if !intel_profile().perm_bytes() {
        return None;
    }
    let picks = [0, 1, 2, 3].map(|i| sel >> (8 * i) & 0xFF);
    if picks.iter().any(|p| (8..=11).contains(p)) {
        return None;
    }
    let mut shifts: Vec<(bool, i32)> = Vec::new();
    for (i, &pick) in picks.iter().enumerate() {
        if pick < 8 {
            let shift = (pick >= 4, 8 * (i as i32 - (pick & 3) as i32));
            if !shifts.contains(&shift) {
                shifts.push(shift);
            }
        }
    }
    if shifts.len() < 2 {
        return None;
    }
    super::super::fired("ARC-PERM-BYTES");
    let c = l.cur;
    let i32t = l.s.t.i32;
    let eight = l.s.m.i32(8);
    let mut ones = 0u32;
    let mut parts = Vec::new();
    for (i, &pick) in picks.iter().enumerate() {
        match pick {
            0..=7 => {
                let src = if pick >= 4 { a } else { b };
                let at = l.s.m.i32(8 * (pick & 3));
                let mut byte = l.s.op(c, "tertiary.i32", Attr::ReadNone, i32t, 52, &[eight, at, src]);
                if i > 0 {
                    let up = l.s.m.i32(8 * i as u32);
                    byte = l.s.m.bin(c, Bin::Shl, byte, up);
                }
                parts.push(byte);
            }
            12 => {}
            _ => ones |= 0xFF << (8 * i),
        }
    }
    if ones != 0 {
        parts.push(l.s.m.i32(ones));
    }
    let mut r = parts[0];
    for &p in &parts[1..] {
        r = l.s.m.bin(c, Bin::Or, r, p);
    }
    Some(r)
}

fn emit(l: &mut Lower, op: u32, h: V, coords: [V; 3], vals: &[V]) -> V {
    let i32t = l.s.t.i32;
    let mut args = vec![h];
    if op == u32::MAX {
        args.extend(coords);
        args.extend([vals[1], vals[0]]);
        l.s.op(
            l.cur,
            "atomicCompareExchange.i32",
            Attr::NoUnwind,
            i32t,
            79,
            &args,
        )
    } else {
        args.push(l.s.m.i32(op));
        args.extend(coords);
        args.push(vals[0]);
        l.s.op(l.cur, "atomicBinOp.i32", Attr::NoUnwind, i32t, 78, &args)
    }
}

fn marks(l: &mut Lower, src: &Source) -> Result<Option<(V, V)>, Why> {
    let index = match src {
        Source::Built { .. } | Source::Constant(_) => return Ok(None),
        Source::Loaded { load, first } => l.heap_index(*load, *first, false)?,
        Source::Phi { block, args } => l.descriptor_phi(*block, args, false, 8)?,
        Source::Select { scc, args } => l.select_index(*scc, args, false)?,
        Source::Fetched { .. } | Source::Lanes { .. } | Source::LanePhi { .. } => {
            l.lane_heap_index(src, false)?
        }
    };
    let c = l.cur;
    let i32t = l.s.t.i32;
    let clean = if l.packed_shifts && l.through_tables(src, false) {
        let mask = l.s.m.i32(super::super::shader::TABLE_SLOT_MASK);
        l.s.m.bin(c, Bin::And, index, mask)
    } else {
        index
    };
    let last = l.s.m.i32(SLOT_STRIDES_COUNT - 1);
    let slot =
        l.s.op(c, "binary.i32", Attr::ReadNone, i32t, 40, &[clean, last]);
    let half = l.s.m.i32(SLOT_STRIDES_COUNT);
    let word = l.s.m.bin(c, Bin::Add, slot, half);
    let two = l.s.m.i32(2);
    let byte = l.s.m.bin(c, Bin::Shl, word, two);
    let h = l.s.root_srv_handle(super::super::SLOT_SHIFTS);
    let iu = l.s.m.undef(i32t);
    let mask = l.s.m.i8(1);
    let align = l.s.m.i32(4);
    let r = l.s.op(
        c,
        "rawBufferLoad.f32",
        Attr::ReadOnly,
        l.s.t.res_ret,
        139,
        &[h, byte, iu, mask, align],
    );
    let f = l.s.m.extract(c, r, 0);
    let marks = l.as_int(f);
    let zero = l.s.m.i32(0);
    let int_bit = l.s.m.i32(VIEW_INT32);
    let int = l.s.m.bin(c, Bin::And, marks, int_bit);
    let mut int = l.s.m.cmp(c, pred::NE, int, zero);
    let signed_bit = l.s.m.i32(VIEW_SIGNED);
    let signed = l.s.m.bin(c, Bin::And, marks, signed_bit);
    let signed = l.s.m.cmp(c, pred::NE, signed, zero);
    if l.through_tables(src, false) {
        let (in_heap, _, _) = l.in_heap(index);
        let no = l.s.m.bool(false);
        int = l.s.m.select(c, in_heap, no, int);
    }
    Ok(Some((int, signed)))
}

#[cfg(test)]
#[path = "intel_tests.rs"]
mod tests;
