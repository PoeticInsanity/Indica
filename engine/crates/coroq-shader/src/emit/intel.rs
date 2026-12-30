// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU8, Ordering};

use super::super::SLOT_STRIDES_COUNT;
use super::super::bitcode::{Attr, Bin, Term, V, pred};
use super::super::shader::flags;
use super::{Lower, Why};
use crate::resource::{Site, Source};

pub const OWN_SWITCHES: &[&str] = &[];

const BEFORE: u8 = 0b1111;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntelProfile(u8);

impl IntelProfile {
    pub const TABLE_ATOMICS: Self = Self(1);
    pub const PERM_BYTES: Self = Self(2);
    pub const MEDIAN_BITS: Self = Self(4);
    pub const TEXEL_MAX: Self = Self(8);
    pub const WIDE_FORMS: Self = Self(16);
    pub const WIDE_LIGHT: Self = Self(32);
    pub const LAST_WAITS: Self = Self(64);
    pub const ANY_WIDTH: Self = Self(128);

    pub fn of(forms: &[(Self, bool)]) -> Self {
        Self(forms.iter().filter(|(_, on)| *on).fold(0, |bits, (form, _)| bits | form.0))
    }

    fn has(self, form: Self) -> bool {
        self.0 & form.0 != 0 && (form.0 & BEFORE != 0 || !super::super::was::held())
    }

    pub fn key(self) -> u8 {
        self.0
    }

    pub fn table_atomics(self) -> bool {
        self.has(Self::TABLE_ATOMICS)
    }

    pub fn perm_bytes(self) -> bool {
        self.has(Self::PERM_BYTES)
    }

    pub fn median_bits(self) -> bool {
        self.has(Self::MEDIAN_BITS)
    }

    pub fn texel_max(self) -> bool {
        self.has(Self::TEXEL_MAX)
    }

    pub fn wide_forms(self) -> bool {
        self.has(Self::WIDE_FORMS)
    }

    pub fn wide_light(self) -> bool {
        self.has(Self::WIDE_LIGHT)
    }

    pub fn last_waits(self) -> bool {
        self.has(Self::LAST_WAITS)
    }

    pub fn any_width(self) -> bool {
        self.has(Self::ANY_WIDTH)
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

const COHERENT: u32 = 0x4000;
const ORDERED: u32 = 0x2000;
const TEXEL_TRIES: u32 = 16;

pub(super) fn texel_max(
    l: &mut Lower,
    (site, src): (Site, &Source),
    guard: Option<V>,
    kind: u32,
    at: &[V],
    value: &[V],
    returned: bool,
) -> Result<Option<Vec<V>>, Why> {
    let pixel = l.s.pixel;
    let (&[x, y, z], &[low, high]) = (at, value) else {
        return Ok(None);
    };
    if !intel_profile().texel_max() || returned && !pixel {
        return Ok(None);
    }
    super::super::fired("ARC-TEXEL-MAX");
    l.s.flags |= flags::TYPED_UAV_LOADS | if pixel { flags::ROVS } else { 0 };
    let view = if pixel { ORDERED } else { COHERENT };
    let h = l.handle(site, src, false, (kind | 0x1000 | view, 0x205))?;
    let open = l.begin_guarded(guard);
    let (before, i32t, void) = (l.cur, l.s.t.i32, l.s.t.void);
    let iu = l.s.m.undef(i32t);
    let [look, write, done] = [(); 3].map(|()| l.s.m.new_block());
    l.s.m.terminate(before, Term::Br(look));
    let tries = (!pixel).then(|| l.s.m.phi(look, i32t));
    let ret = l.s.m.named_struct("dx.types.ResRet.i32", vec![i32t; 5]);
    let texel = l.s.op(look, "textureLoad.i32", Attr::ReadOnly, ret, 66, &[h, iu, x, y, z, iu, iu, iu]);
    let [old_low, old_high] = [0, 1].map(|k| l.s.m.extract(look, texel, k));
    let above = l.s.m.cmp(look, pred::IUGT, high, old_high);
    let level = l.s.m.cmp(look, pred::EQ, high, old_high);
    let over = l.s.m.cmp(look, pred::IUGT, low, old_low);
    let tie = l.s.m.bin(look, Bin::And, level, over);
    let mut go = l.s.m.bin(look, Bin::Or, above, tie);
    if let Some(tries) = tries {
        let most = l.s.m.i32(TEXEL_TRIES);
        let left = l.s.m.cmp(look, pred::IULT, tries, most);
        go = l.s.m.bin(look, Bin::And, go, left);
    }
    l.s.m.terminate(look, Term::CondBr(go, write, done));
    let all = l.s.m.i8(0xF);
    l.s.op(write, "textureStore.i32", Attr::NoUnwind, void, 67, &[h, x, y, z, low, high, low, low, all]);
    if let Some(tries) = tries {
        let [zero, one] = [0, 1].map(|n| l.s.m.i32(n));
        let next = l.s.m.bin(write, Bin::Add, tries, one);
        l.s.m.set_phi(tries, vec![(zero, before), (next, write)]);
    }
    l.s.m.terminate(write, Term::Br(if pixel { done } else { look }));
    l.cur = done;
    let kept = [(old_low, low), (old_high, high)];
    Ok(Some(l.end_guarded(open, if returned { &kept } else { &[] })))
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

#[test]
fn a_program_kept_sees_the_forms_the_version_before_knew_and_no_other() {
    let all = IntelProfile(u8::MAX);
    let seen = || (0..8).filter(|n| all.has(IntelProfile(1 << n))).collect::<Vec<_>>();
    assert_eq!(seen(), (0..8).collect::<Vec<_>>());
    super::super::was::before(|| assert_eq!((seen(), all.key()), (vec![0, 1, 2, 3], u8::MAX)));
}
