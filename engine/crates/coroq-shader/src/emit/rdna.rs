// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::bitcode::{Bin, V, pred};
use super::Lower;

pub(super) const MAX_MIN: u32 = 1;
pub(super) const LEGACY: u32 = 2;
pub(super) const MED3: u32 = 4;
pub(super) const FRACT: u32 = 8;
const ALL: u32 = MAX_MIN | LEGACY | MED3 | FRACT;

const DEPTH: u32 = 12;

pub(super) fn parse(value: Option<&str>) -> u32 {
    let Some(value) = value.map(str::trim) else {
        return ALL;
    };
    if value.eq_ignore_ascii_case("off") {
        return 0;
    }
    let parsed = match value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => value.parse().ok(),
    };
    parsed.map_or(ALL, |bits| bits & ALL)
}

#[cfg(test)]
thread_local! {
    pub(super) static TEST_FORMS: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

fn forms() -> u32 {
    #[cfg(test)]
    if let Some(forms) = TEST_FORMS.get() {
        return forms;
    }
    static FORMS: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *FORMS.get_or_init(|| parse(std::env::var("COROQ_RDNA_FLOAT").ok().as_deref()))
}

pub(super) fn takes(form: u32) -> bool {
    super::super::amd_profile().rdna() && forms() & form != 0
}

impl Lower<'_> {
    pub(super) fn rdna_med3(&mut self, a: V, b: V, c: V) -> Option<V> {
        if !takes(MED3) {
            return None;
        }
        let k = [a, b, c].map(|v| self.s.m.float_bits(v).map(f32::from_bits));
        let (v, p, q, x, y) = match k {
            [None, Some(x), Some(y)] => (a, b, c, x, y),
            [Some(x), None, Some(y)] => (b, a, c, x, y),
            [Some(x), Some(y), None] => (c, a, b, x, y),
            _ => return None,
        };
        if x.is_nan() || y.is_nan() || x == y {
            return None;
        }
        let (low, high) = if x < y { (p, q) } else { (q, p) };
        let t = self.binary(35, v, low);
        Some(self.binary(36, t, high))
    }

    pub(super) fn rdna_legacy(&mut self, a: V, b: V) -> Option<V> {
        if !takes(LEGACY) {
            return None;
        }
        let c = self.cur;
        let m = self.s.m.bin(c, Bin::Mul, a, b);
        let finite = |l: &Self, v: V| l.s.m.finite_below(v, DEPTH).is_some();
        let nonzero = |l: &Self, v: V| {
            l.s.m
                .float_bits(v)
                .map(f32::from_bits)
                .is_some_and(|k| k != 0.0 && k.is_finite())
        };
        let (fa, fb) = (finite(self, a), finite(self, b));
        if a == b || (fa && fb) || nonzero(self, a) || nonzero(self, b) {
            return Some(m);
        }
        let zero = self.s.m.f32(0);
        let tested = match (fa, fb) {
            (true, _) => a,
            (_, true) => b,
            _ => {
                let (x, y) = (self.unary(6, a), self.unary(6, b));
                self.binary(36, x, y)
            }
        };
        let z = self.s.m.cmp(c, pred::OEQ, tested, zero);
        Some(self.s.m.select(c, z, zero, m))
    }
}

#[test]
fn the_switch_reads_a_set_of_forms() {
    assert_eq!(parse(None), ALL);
    assert_eq!(parse(Some("0")), 0);
    assert_eq!(parse(Some(" off ")), 0);
    assert_eq!(parse(Some("5")), MAX_MIN | MED3);
    assert_eq!(parse(Some("0x2")), LEGACY);
    assert_eq!(parse(Some("0xff")), ALL);
    assert_eq!(parse(Some("x")), ALL);
}
