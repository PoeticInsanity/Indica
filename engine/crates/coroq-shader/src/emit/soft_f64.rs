// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::bitcode::{Attr, Bin, V, pred};
use super::super::shader::flags;
use super::Lower;

pub(super) fn sum(l: &mut Lower, lo: V, hi: V) -> (V, V) {
    l.s.flags |= flags::WAVE_OPS;
    wave_sum(&mut Ir(l), lo, hi)
}

pub(super) fn add(l: &mut Lower, lo0: V, hi0: V, lo1: V, hi1: V) -> (V, V) {
    pair_sum(&mut Ir(l), lo0, hi0, lo1, hi1)
}

pub(super) fn exchange(l: &mut Lower, lo: V, hi: V) -> ((V, V), (V, V)) {
    let at = l.cur;
    let lo = l.exchange_halves(at, lo);
    let at = l.cur;
    let hi = l.exchange_halves(at, hi);
    (lo, hi)
}

trait Soft {
    type V: Copy;
    fn k(&mut self, x: u32) -> Self::V;
    fn yes(&mut self) -> Self::V;
    fn int(&mut self, op: Bin, a: Self::V, b: Self::V) -> Self::V;
    fn cmp(&mut self, p: u8, a: Self::V, b: Self::V) -> Self::V;
    fn select(&mut self, c: Self::V, a: Self::V, b: Self::V) -> Self::V;
    fn leading_zeros(&mut self, x: Self::V) -> Self::V;
    fn wave_or(&mut self, x: Self::V) -> Self::V;
    fn wave_umax(&mut self, x: Self::V) -> Self::V;
    fn wave_add(&mut self, x: Self::V) -> Self::V;
}

struct Ir<'l, 'a>(&'l mut Lower<'a>);

impl Soft for Ir<'_, '_> {
    type V = V;

    fn k(&mut self, x: u32) -> V {
        self.0.s.m.i32(x)
    }

    fn yes(&mut self) -> V {
        self.0.s.m.bool(true)
    }

    fn int(&mut self, op: Bin, a: V, b: V) -> V {
        let c = self.0.cur;
        self.0.s.m.bin(c, op, a, b)
    }

    fn cmp(&mut self, p: u8, a: V, b: V) -> V {
        let c = self.0.cur;
        self.0.s.m.cmp(c, p, a, b)
    }

    fn select(&mut self, cond: V, a: V, b: V) -> V {
        let c = self.0.cur;
        self.0.s.m.select(c, cond, a, b)
    }

    fn leading_zeros(&mut self, x: V) -> V {
        let (c, i32t) = (self.0.cur, self.0.s.t.i32);
        self.0
            .s
            .op(c, "unaryBits.i32", Attr::ReadNone, i32t, 33, &[x])
    }

    fn wave_or(&mut self, x: V) -> V {
        let (c, i32t) = (self.0.cur, self.0.s.t.i32);
        let or = self.0.s.m.i8(1);
        self.0
            .s
            .op(c, "waveActiveBit.i32", Attr::NoUnwind, i32t, 120, &[x, or])
    }

    fn wave_umax(&mut self, x: V) -> V {
        let (c, i32t) = (self.0.cur, self.0.s.t.i32);
        let (max, unsigned) = (self.0.s.m.i8(3), self.0.s.m.i8(1));
        self.0.s.op(
            c,
            "waveActiveOp.i32",
            Attr::NoUnwind,
            i32t,
            119,
            &[x, max, unsigned],
        )
    }

    fn wave_add(&mut self, x: V) -> V {
        let (c, i32t) = (self.0.cur, self.0.s.t.i32);
        let (add, signed) = (self.0.s.m.i8(0), self.0.s.m.i8(0));
        self.0.s.op(
            c,
            "waveActiveOp.i32",
            Attr::NoUnwind,
            i32t,
            119,
            &[x, add, signed],
        )
    }
}

#[derive(Clone, Copy)]
struct Parts<T> {
    sign: T,
    exp: T,
    m_hi: T,
    m_lo: T,
    nan: T,
    pos_inf: T,
    neg_inf: T,
    finite_nz: T,
    pos_zero: T,
}

#[derive(Clone, Copy)]
struct Specials<T> {
    nan: T,
    pos_inf: T,
    neg_inf: T,
    neg_zero: T,
}

fn decompose<O: Soft>(o: &mut O, lo: O::V, hi: O::V) -> Parts<O::V> {
    let k0 = o.k(0);
    let k1 = o.k(1);
    let k20 = o.k(20);
    let k7ff = o.k(0x7FF);
    let sign_mask = o.k(0x8000_0000);
    let frac_mask = o.k(0x000F_FFFF);
    let imp_bit = o.k(0x0010_0000);
    let yes = o.yes();

    let sign_raw = o.int(Bin::And, hi, sign_mask);
    let sign = o.cmp(pred::NE, sign_raw, k0);
    let not_sign = o.int(Bin::Xor, sign, yes);

    let exp = o.int(Bin::LShr, hi, k20);
    let exp = o.int(Bin::And, exp, k7ff);
    let frac_hi = o.int(Bin::And, hi, frac_mask);
    let frac_any = o.int(Bin::Or, frac_hi, lo);
    let frac_nz = o.cmp(pred::NE, frac_any, k0);
    let frac_zero = o.int(Bin::Xor, frac_nz, yes);

    let special = o.cmp(pred::EQ, exp, k7ff);
    let not_special = o.int(Bin::Xor, special, yes);
    let nan = o.int(Bin::And, special, frac_nz);
    let inf = o.int(Bin::And, special, frac_zero);
    let pos_inf = o.int(Bin::And, inf, not_sign);
    let neg_inf = o.int(Bin::And, inf, sign);

    let exp_zero = o.cmp(pred::EQ, exp, k0);
    let zero = o.int(Bin::And, exp_zero, frac_zero);
    let not_zero = o.int(Bin::Xor, zero, yes);
    let pos_zero = o.int(Bin::And, zero, not_sign);
    let sub = o.int(Bin::And, exp_zero, frac_nz);
    let finite_nz = o.int(Bin::And, not_special, not_zero);

    let exp_nz = o.select(sub, k1, exp);
    let exp = o.select(finite_nz, exp_nz, k0);
    let with_imp = o.int(Bin::Or, frac_hi, imp_bit);
    let m_hi = o.select(sub, frac_hi, with_imp);
    let m_hi = o.select(finite_nz, m_hi, k0);
    let m_lo = o.select(finite_nz, lo, k0);
    Parts {
        sign,
        exp,
        m_hi,
        m_lo,
        nan,
        pos_inf,
        neg_inf,
        finite_nz,
        pos_zero,
    }
}

fn align<O: Soft>(o: &mut O, m_hi: O::V, m_lo: O::V, shift: O::V) -> (O::V, O::V) {
    let k0 = o.k(0);
    let k4 = o.k(4);
    let k28 = o.k(28);
    let k32 = o.k(32);
    let k64 = o.k(64);

    let hi4 = o.int(Bin::Shl, m_hi, k4);
    let lo_top = o.int(Bin::LShr, m_lo, k28);
    let raw_hi = o.int(Bin::Or, hi4, lo_top);
    let raw_lo = o.int(Bin::Shl, m_lo, k4);

    let lt32 = o.cmp(pred::IULT, shift, k32);
    let ge32 = o.cmp(pred::IUGE, shift, k32);
    let lt64 = o.cmp(pred::IULT, shift, k64);
    let mid = o.int(Bin::And, ge32, lt64);

    let sh = o.select(lt32, shift, k0);
    let sh_zero = o.cmp(pred::EQ, sh, k0);
    let inv_raw = o.int(Bin::Sub, k32, sh);
    let inv = o.select(sh_zero, k0, inv_raw);
    let hi_small = o.int(Bin::LShr, raw_hi, sh);
    let lo_sh = o.int(Bin::LShr, raw_lo, sh);
    let carry = o.int(Bin::Shl, raw_hi, inv);
    let carry = o.select(sh_zero, k0, carry);
    let lo_small = o.int(Bin::Or, lo_sh, carry);

    let mid_raw = o.int(Bin::Sub, shift, k32);
    let sh_mid = o.select(mid, mid_raw, k0);
    let lo_mid = o.int(Bin::LShr, raw_hi, sh_mid);

    let s_hi = o.select(lt32, hi_small, k0);
    let lo_big = o.select(lt64, lo_mid, k0);
    let s_lo = o.select(lt32, lo_small, lo_big);
    (s_hi, s_lo)
}

fn negate_if<O: Soft>(o: &mut O, neg: O::V, hi: O::V, lo: O::V) -> (O::V, O::V) {
    let k0 = o.k(0);
    let k1 = o.k(1);
    let n_lo = o.int(Bin::Sub, k0, lo);
    let lo_nz = o.cmp(pred::NE, lo, k0);
    let borrow = o.select(lo_nz, k1, k0);
    let n_hi = o.int(Bin::Sub, k0, hi);
    let n_hi = o.int(Bin::Sub, n_hi, borrow);
    let r_hi = o.select(neg, n_hi, hi);
    let r_lo = o.select(neg, n_lo, lo);
    (r_hi, r_lo)
}

fn round_pack<O: Soft>(
    o: &mut O,
    tot_hi: O::V,
    tot_lo: O::V,
    base_exp: O::V,
    sp: Specials<O::V>,
) -> (O::V, O::V) {
    let k0 = o.k(0);
    let k1 = o.k(1);
    let k20 = o.k(20);
    let k31 = o.k(31);
    let k32 = o.k(32);
    let k52 = o.k(52);
    let k63 = o.k(63);
    let k64 = o.k(64);
    let k2047 = o.k(2047);
    let sign_mask = o.k(0x8000_0000);
    let frac_mask = o.k(0x000F_FFFF);
    let imp_bit = o.k(0x0010_0000);
    let ovf_bit = o.k(0x0020_0000);
    let inf_exp = o.k(0x7FF0_0000);
    let qnan_hi = o.k(0x7FF8_0000);
    let neg_inf_hi = o.k(0xFFF0_0000);

    let res_neg = o.cmp(pred::SLT, tot_hi, k0);
    let (abs_hi, abs_lo) = negate_if(o, res_neg, tot_hi, tot_lo);
    let any_mag = o.int(Bin::Or, abs_hi, abs_lo);
    let zero_mag = o.cmp(pred::EQ, any_mag, k0);

    let hi_nz = o.cmp(pred::NE, abs_hi, k0);
    let lz_hi = o.leading_zeros(abs_hi);
    let lz_lo = o.leading_zeros(abs_lo);
    let msb_hi = o.int(Bin::Sub, k63, lz_hi);
    let msb_lo = o.int(Bin::Sub, k31, lz_lo);
    let msb_nz = o.select(hi_nz, msb_hi, msb_lo);
    let msb = o.select(zero_mag, k0, msb_nz);

    let exp_out = o.int(Bin::Add, base_exp, msb);
    let exp_out = o.int(Bin::Sub, exp_out, k52);
    let norm = o.cmp(pred::SGE, exp_out, k1);

    let rsh_norm = o.int(Bin::Sub, msb, k52);
    let rsh_sub = o.int(Bin::Sub, k1, base_exp);
    let rsh = o.select(norm, rsh_norm, rsh_sub);
    let do_rsh = o.cmp(pred::SGT, rsh, k0);

    let rsh_lt32 = o.cmp(pred::IULT, rsh, k32);
    let rsh_ok = o.int(Bin::And, do_rsh, rsh_lt32);
    let r = o.select(rsh_ok, rsh, k1);
    let inv_r = o.int(Bin::Sub, k32, r);
    let q_hi = o.int(Bin::LShr, abs_hi, r);
    let q_lo_a = o.int(Bin::LShr, abs_lo, r);
    let q_lo_b = o.int(Bin::Shl, abs_hi, inv_r);
    let q_lo = o.int(Bin::Or, q_lo_a, q_lo_b);
    let rem = o.int(Bin::Shl, abs_lo, inv_r);
    let gt_half = o.cmp(pred::IUGT, rem, sign_mask);
    let eq_half = o.cmp(pred::EQ, rem, sign_mask);
    let q_bit0 = o.int(Bin::And, q_lo, k1);
    let q_odd = o.cmp(pred::NE, q_bit0, k0);
    let tie_up = o.int(Bin::And, eq_half, q_odd);
    let round_up = o.int(Bin::Or, gt_half, tie_up);
    let inc = o.select(round_up, k1, k0);
    let r_m_lo = o.int(Bin::Add, q_lo, inc);
    let r_lo_zero = o.cmp(pred::EQ, r_m_lo, k0);
    let carry_lo = o.int(Bin::And, round_up, r_lo_zero);
    let carry_inc = o.select(carry_lo, k1, k0);
    let r_m_hi = o.int(Bin::Add, q_hi, carry_inc);

    let lsh_raw = o.int(Bin::Sub, k0, rsh);
    let lsh = o.select(do_rsh, k0, lsh_raw);
    let lsh_lt32 = o.cmp(pred::IULT, lsh, k32);
    let lsh_ge32 = o.cmp(pred::IUGE, lsh, k32);
    let lsh_lt64 = o.cmp(pred::IULT, lsh, k64);
    let lsh_mid = o.int(Bin::And, lsh_ge32, lsh_lt64);
    let lsh_s = o.select(lsh_lt32, lsh, k0);
    let lsh_zero = o.cmp(pred::EQ, lsh_s, k0);
    let inv_l_raw = o.int(Bin::Sub, k32, lsh_s);
    let inv_l = o.select(lsh_zero, k0, inv_l_raw);
    let l_hi_a = o.int(Bin::Shl, abs_hi, lsh_s);
    let l_hi_b = o.int(Bin::LShr, abs_lo, inv_l);
    let l_hi_b = o.select(lsh_zero, k0, l_hi_b);
    let l_hi_small = o.int(Bin::Or, l_hi_a, l_hi_b);
    let l_lo_small = o.int(Bin::Shl, abs_lo, lsh_s);
    let lsh_big_raw = o.int(Bin::Sub, lsh, k32);
    let lsh_big = o.select(lsh_mid, lsh_big_raw, k0);
    let l_hi_big = o.int(Bin::Shl, abs_lo, lsh_big);
    let l_hi_big = o.select(lsh_lt64, l_hi_big, k0);
    let l_m_hi = o.select(lsh_lt32, l_hi_small, l_hi_big);
    let l_m_lo = o.select(lsh_lt32, l_lo_small, k0);

    let m_hi = o.select(do_rsh, r_m_hi, l_m_hi);
    let m_lo = o.select(do_rsh, r_m_lo, l_m_lo);

    let m_ovf = o.int(Bin::And, m_hi, ovf_bit);
    let carry_norm = o.cmp(pred::NE, m_ovf, k0);
    let exp_inc = o.select(carry_norm, k1, k0);
    let exp_norm = o.int(Bin::Add, exp_out, exp_inc);
    let m_imp = o.int(Bin::And, m_hi, imp_bit);
    let promoted = o.cmp(pred::NE, m_imp, k0);
    let exp_sub = o.select(promoted, k1, k0);
    let exp = o.select(norm, exp_norm, exp_sub);

    let frac_raw = o.int(Bin::And, m_hi, frac_mask);
    let carried = o.int(Bin::And, norm, carry_norm);
    let frac_hi = o.select(carried, k0, frac_raw);
    let pack_lo = o.select(carried, k0, m_lo);
    let sign_word = o.select(res_neg, sign_mask, k0);
    let exp_sh = o.int(Bin::Shl, exp, k20);
    let exp_frac = o.int(Bin::Or, exp_sh, frac_hi);
    let pack_hi = o.int(Bin::Or, sign_word, exp_frac);

    let over = o.cmp(pred::SGE, exp, k2047);
    let over_hi = o.int(Bin::Or, sign_word, inf_exp);
    let fin_hi = o.select(over, over_hi, pack_hi);
    let fin_lo = o.select(over, k0, pack_lo);

    let zero_hi = o.select(sp.neg_zero, sign_mask, k0);
    let fin_hi = o.select(zero_mag, zero_hi, fin_hi);
    let fin_lo = o.select(zero_mag, k0, fin_lo);

    let both_inf = o.int(Bin::And, sp.pos_inf, sp.neg_inf);
    let out_nan = o.int(Bin::Or, sp.nan, both_inf);
    let r_hi = o.select(sp.neg_inf, neg_inf_hi, fin_hi);
    let r_lo = o.select(sp.neg_inf, k0, fin_lo);
    let r_hi = o.select(sp.pos_inf, inf_exp, r_hi);
    let r_lo = o.select(sp.pos_inf, k0, r_lo);
    let r_hi = o.select(out_nan, qnan_hi, r_hi);
    let r_lo = o.select(out_nan, k0, r_lo);
    (r_lo, r_hi)
}

fn wave_sum<O: Soft>(o: &mut O, lo: O::V, hi: O::V) -> (O::V, O::V) {
    let k0 = o.k(0);
    let k1 = o.k(1);
    let k2 = o.k(2);
    let k4 = o.k(4);
    let k8 = o.k(8);
    let k12 = o.k(12);
    let k16 = o.k(16);
    let k20 = o.k(20);
    let k24 = o.k(24);
    let mask20 = o.k(0x000F_FFFF);
    let mask12 = o.k(0x0000_0FFF);
    let mask8 = o.k(0x0000_00FF);
    let yes = o.yes();

    let p = decompose(o, lo, hi);

    let b0 = o.select(p.nan, k1, k0);
    let b1 = o.select(p.pos_inf, k2, k0);
    let b2 = o.select(p.neg_inf, k4, k0);
    let b3 = o.select(p.finite_nz, k8, k0);
    let b4 = o.select(p.pos_zero, k16, k0);
    let kinds = o.int(Bin::Or, b0, b1);
    let kinds = o.int(Bin::Or, kinds, b2);
    let kinds = o.int(Bin::Or, kinds, b3);
    let kinds = o.int(Bin::Or, kinds, b4);
    let kinds = o.wave_or(kinds);
    let max_exp = o.wave_umax(p.exp);

    let shift = o.int(Bin::Sub, max_exp, p.exp);
    let (s_hi, s_lo) = align(o, p.m_hi, p.m_lo, shift);

    let l0 = o.int(Bin::And, s_lo, mask20);
    let s_lo_20 = o.int(Bin::LShr, s_lo, k20);
    let l1_lo = o.int(Bin::And, s_lo_20, mask12);
    let s_hi_8 = o.int(Bin::And, s_hi, mask8);
    let l1_hi = o.int(Bin::Shl, s_hi_8, k12);
    let l1 = o.int(Bin::Or, l1_lo, l1_hi);
    let s_hi_shr8 = o.int(Bin::LShr, s_hi, k8);
    let l2 = o.int(Bin::And, s_hi_shr8, mask20);

    let neg_l0 = o.int(Bin::Sub, k0, l0);
    let neg_l1 = o.int(Bin::Sub, k0, l1);
    let neg_l2 = o.int(Bin::Sub, k0, l2);
    let a0 = o.select(p.sign, neg_l0, l0);
    let a1 = o.select(p.sign, neg_l1, l1);
    let a2 = o.select(p.sign, neg_l2, l2);

    let sum0 = o.wave_add(a0);
    let sum1 = o.wave_add(a1);
    let sum2 = o.wave_add(a2);

    let r0 = o.int(Bin::And, sum0, mask20);
    let c0 = o.int(Bin::AShr, sum0, k20);
    let t1 = o.int(Bin::Add, sum1, c0);
    let r1 = o.int(Bin::And, t1, mask20);
    let c1 = o.int(Bin::AShr, t1, k20);
    let t2 = o.int(Bin::Add, sum2, c1);

    let r1_shl20 = o.int(Bin::Shl, r1, k20);
    let tot_lo = o.int(Bin::Or, r0, r1_shl20);
    let r1_shr12 = o.int(Bin::LShr, r1, k12);
    let t2_shl8 = o.int(Bin::Shl, t2, k8);
    let tot_hi = o.int(Bin::Or, r1_shr12, t2_shl8);

    let kind_nan = o.int(Bin::And, kinds, k1);
    let nan = o.cmp(pred::NE, kind_nan, k0);
    let kind_pinf = o.int(Bin::And, kinds, k2);
    let pos_inf = o.cmp(pred::NE, kind_pinf, k0);
    let kind_ninf = o.int(Bin::And, kinds, k4);
    let neg_inf = o.cmp(pred::NE, kind_ninf, k0);
    let kind_pos = o.int(Bin::And, kinds, k24);
    let any_pos = o.cmp(pred::NE, kind_pos, k0);
    let neg_zero = o.int(Bin::Xor, any_pos, yes);
    let base_exp = o.int(Bin::Sub, max_exp, k4);
    let sp = Specials {
        nan,
        pos_inf,
        neg_inf,
        neg_zero,
    };
    round_pack(o, tot_hi, tot_lo, base_exp, sp)
}

fn pair_sum<O: Soft>(o: &mut O, lo0: O::V, hi0: O::V, lo1: O::V, hi1: O::V) -> (O::V, O::V) {
    let k0 = o.k(0);
    let k1 = o.k(1);
    let k4 = o.k(4);
    let yes = o.yes();

    let p0 = decompose(o, lo0, hi0);
    let p1 = decompose(o, lo1, hi1);

    let e0_ge = o.cmp(pred::IUGE, p0.exp, p1.exp);
    let max_exp = o.select(e0_ge, p0.exp, p1.exp);
    let d0 = o.int(Bin::Sub, max_exp, p0.exp);
    let d1 = o.int(Bin::Sub, max_exp, p1.exp);
    let (sh0_hi, sh0_lo) = align(o, p0.m_hi, p0.m_lo, d0);
    let (sh1_hi, sh1_lo) = align(o, p1.m_hi, p1.m_lo, d1);

    let (a_hi, a_lo) = negate_if(o, p0.sign, sh0_hi, sh0_lo);
    let (b_hi, b_lo) = negate_if(o, p1.sign, sh1_hi, sh1_lo);

    let tot_lo = o.int(Bin::Add, a_lo, b_lo);
    let lo_wrap = o.cmp(pred::IULT, tot_lo, a_lo);
    let carry = o.select(lo_wrap, k1, k0);
    let hi_sum = o.int(Bin::Add, a_hi, b_hi);
    let tot_hi = o.int(Bin::Add, hi_sum, carry);

    let nan = o.int(Bin::Or, p0.nan, p1.nan);
    let pos_inf = o.int(Bin::Or, p0.pos_inf, p1.pos_inf);
    let neg_inf = o.int(Bin::Or, p0.neg_inf, p1.neg_inf);
    let any_fnz = o.int(Bin::Or, p0.finite_nz, p1.finite_nz);
    let any_pz = o.int(Bin::Or, p0.pos_zero, p1.pos_zero);
    let any_pos = o.int(Bin::Or, any_fnz, any_pz);
    let neg_zero = o.int(Bin::Xor, any_pos, yes);
    let base_exp = o.int(Bin::Sub, max_exp, k4);
    let sp = Specials {
        nan,
        pos_inf,
        neg_inf,
        neg_zero,
    };
    round_pack(o, tot_hi, tot_lo, base_exp, sp)
}

#[cfg(test)]
mod tests {
    use super::{Soft, pair_sum, wave_sum};
    use crate::emit::bitcode::{Bin, pred};

    struct Cpu {
        lanes: usize,
        vals: Vec<Vec<u32>>,
    }

    impl Cpu {
        fn new(lanes: usize) -> Self {
            Self {
                lanes,
                vals: Vec::new(),
            }
        }

        fn put(&mut self, v: Vec<u32>) -> usize {
            assert_eq!(v.len(), self.lanes);
            self.vals.push(v);
            self.vals.len() - 1
        }

        fn words(&mut self, xs: &[f64]) -> (usize, usize) {
            let lo = xs.iter().map(|x| x.to_bits() as u32).collect();
            let hi = xs.iter().map(|x| (x.to_bits() >> 32) as u32).collect();
            (self.put(lo), self.put(hi))
        }

        fn f64s(&self, lo: usize, hi: usize) -> Vec<u64> {
            (0..self.lanes)
                .map(|i| (u64::from(self.vals[hi][i]) << 32) | u64::from(self.vals[lo][i]))
                .collect()
        }

        fn map(&mut self, a: usize, b: usize, f: impl Fn(u32, u32) -> u32) -> usize {
            let v = (0..self.lanes)
                .map(|i| f(self.vals[a][i], self.vals[b][i]))
                .collect();
            self.put(v)
        }

        fn reduce(&mut self, x: usize, f: impl Fn(u32, u32) -> u32) -> usize {
            let r = self.vals[x].iter().copied().fold(0, f);
            self.put(vec![r; self.lanes])
        }
    }

    impl Soft for Cpu {
        type V = usize;

        fn k(&mut self, x: u32) -> usize {
            self.put(vec![x; self.lanes])
        }

        fn yes(&mut self) -> usize {
            self.k(1)
        }

        fn int(&mut self, op: Bin, a: usize, b: usize) -> usize {
            self.map(a, b, |a, b| match op {
                Bin::Add => a.wrapping_add(b),
                Bin::Sub => a.wrapping_sub(b),
                Bin::And => a & b,
                Bin::Or => a | b,
                Bin::Xor => a ^ b,
                Bin::Shl | Bin::LShr | Bin::AShr => {
                    assert!(b < 32, "shift by {b}");
                    match op {
                        Bin::Shl => a << b,
                        Bin::LShr => a >> b,
                        _ => ((a as i32) >> b) as u32,
                    }
                }
                _ => unreachable!("{op:?}"),
            })
        }

        fn cmp(&mut self, p: u8, a: usize, b: usize) -> usize {
            self.map(a, b, |a, b| {
                u32::from(match p {
                    pred::EQ => a == b,
                    pred::NE => a != b,
                    pred::IUGT => a > b,
                    pred::IUGE => a >= b,
                    pred::IULT => a < b,
                    pred::SGT => (a as i32) > (b as i32),
                    pred::SGE => (a as i32) >= (b as i32),
                    pred::SLT => (a as i32) < (b as i32),
                    _ => unreachable!("predicate {p}"),
                })
            })
        }

        fn select(&mut self, c: usize, a: usize, b: usize) -> usize {
            let v = (0..self.lanes)
                .map(|i| {
                    let c = self.vals[c][i];
                    assert!(c <= 1, "select on {c}");
                    if c != 0 {
                        self.vals[a][i]
                    } else {
                        self.vals[b][i]
                    }
                })
                .collect();
            self.put(v)
        }

        fn leading_zeros(&mut self, x: usize) -> usize {
            self.map(x, x, |x, _| if x == 0 { !0 } else { x.leading_zeros() })
        }

        fn wave_or(&mut self, x: usize) -> usize {
            self.reduce(x, |a, b| a | b)
        }

        fn wave_umax(&mut self, x: usize) -> usize {
            self.reduce(x, u32::max)
        }

        fn wave_add(&mut self, x: usize) -> usize {
            self.reduce(x, u32::wrapping_add)
        }
    }

    struct Rng(u64);

    impl Rng {
        fn bits(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn with_exp(&mut self, exp: u64) -> f64 {
            let r = self.bits();
            f64::from_bits((r & (1 << 63)) | (exp << 52) | (r & ((1 << 52) - 1)))
        }
    }

    const QNAN: u64 = 0x7FF8_0000_0000_0000;

    fn eff_exp(x: f64) -> i64 {
        (((x.to_bits() >> 52) & 0x7FF) as i64).max(1)
    }

    fn soft_add(pairs: &[(f64, f64)]) -> Vec<u64> {
        let mut cpu = Cpu::new(pairs.len());
        let a: Vec<f64> = pairs.iter().map(|p| p.0).collect();
        let b: Vec<f64> = pairs.iter().map(|p| p.1).collect();
        let (lo0, hi0) = cpu.words(&a);
        let (lo1, hi1) = cpu.words(&b);
        let (lo, hi) = pair_sum(&mut cpu, lo0, hi0, lo1, hi1);
        cpu.f64s(lo, hi)
    }

    fn soft_wave(xs: &[f64]) -> u64 {
        let mut cpu = Cpu::new(xs.len());
        let (lo, hi) = cpu.words(xs);
        let (lo, hi) = wave_sum(&mut cpu, lo, hi);
        let all = cpu.f64s(lo, hi);
        assert!(all.iter().all(|&x| x == all[0]));
        all[0]
    }

    fn exact_sum(xs: &[f64]) -> f64 {
        let base = xs.iter().map(|&x| eff_exp(x)).min().unwrap();
        let mut total: i128 = 0;
        for &x in xs {
            let bits = x.to_bits();
            let frac = bits & ((1 << 52) - 1);
            let m = if (bits >> 52) & 0x7FF == 0 {
                frac
            } else {
                frac | (1 << 52)
            };
            let m = i128::from(m) << (eff_exp(x) - base);
            total += if bits >> 63 != 0 { -m } else { m };
        }
        let scale = base - 1075;
        let pow = if scale >= -1022 {
            f64::from_bits(((scale + 1023) as u64) << 52)
        } else {
            f64::from_bits(1 << (scale + 1074))
        };
        total as f64 * pow
    }

    fn check_pair(a: f64, b: f64, got: u64) {
        let want = a + b;
        if want.is_nan() {
            assert_eq!(got, QNAN, "{a:e} + {b:e}");
            return;
        }
        let w = want.to_bits();
        let exact = !a.is_finite()
            || !b.is_finite()
            || a == 0.0
            || b == 0.0
            || (eff_exp(a) - eff_exp(b)).abs() <= 4;
        if exact {
            assert_eq!(got, w, "{a:e} + {b:e}: {:e}", f64::from_bits(got));
        } else {
            assert_eq!(got >> 63, w >> 63, "{a:e} + {b:e}");
            assert!(
                got.abs_diff(w) <= 1,
                "{a:e} + {b:e}: {:e}",
                f64::from_bits(got)
            );
        }
    }

    const EDGES: [f64; 18] = [
        0.0,
        -0.0,
        1.0,
        -1.0,
        1.5,
        f64::EPSILON,
        1.0 + f64::EPSILON,
        f64::MIN_POSITIVE,
        -f64::MIN_POSITIVE,
        5e-324,
        -5e-324,
        f64::from_bits(0x000F_FFFF_FFFF_FFFF),
        f64::MAX,
        f64::MIN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        1e300,
    ];

    #[test]
    fn pairs_round_as_f64_add() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut pairs = Vec::new();
        for &a in &EDGES {
            for &b in &EDGES {
                pairs.push((a, b));
            }
        }
        for i in 0..60_000 {
            let pair = match i % 4 {
                0 => (f64::from_bits(rng.bits()), f64::from_bits(rng.bits())),
                1 => {
                    let e = rng.bits() % 2047;
                    let d = rng.bits() % 7;
                    (rng.with_exp(e), rng.with_exp((e + d).min(2046)))
                }
                2 => {
                    let (e0, e1) = (rng.bits() % 8, rng.bits() % 8);
                    (rng.with_exp(e0), rng.with_exp(e1))
                }
                _ => {
                    let (e0, e1) = (2040 + rng.bits() % 7, 2040 + rng.bits() % 7);
                    (rng.with_exp(e0), rng.with_exp(e1))
                }
            };
            pairs.push(pair);
        }
        for chunk in pairs.chunks(64) {
            let got = soft_add(chunk);
            for (&(a, b), &g) in chunk.iter().zip(&got) {
                check_pair(a, b, g);
            }
        }
    }

    #[test]
    fn waves_round_the_exact_sum() {
        let mut rng = Rng(0x2545_F491_4F6C_DD1D);
        for lanes in [32, 64] {
            for round in 0..400 {
                let base = match round % 4 {
                    0 => 0,
                    1 => 1018,
                    2 => 1,
                    _ => 2042,
                };
                let xs: Vec<f64> = (0..lanes)
                    .map(|_| {
                        let e = base + rng.bits() % 5;
                        rng.with_exp(e)
                    })
                    .collect();
                assert_eq!(soft_wave(&xs), exact_sum(&xs).to_bits(), "{xs:?}");
            }
        }
    }

    #[test]
    fn waves_keep_special_values() {
        let w = soft_wave;
        assert_eq!(w(&[1.0; 32]), 32.0f64.to_bits());
        assert_eq!(w(&[1.0, f64::NAN, 2.0, 3.0]), QNAN);
        assert_eq!(w(&[f64::INFINITY, f64::NEG_INFINITY, 0.0, 0.0]), QNAN);
        assert_eq!(w(&[f64::INFINITY, 1.0, -5.0, 0.0]), f64::INFINITY.to_bits());
        assert_eq!(
            w(&[f64::NEG_INFINITY, 1.0, f64::MAX, 0.0]),
            f64::NEG_INFINITY.to_bits()
        );
        assert_eq!(w(&[-0.0; 16]), (-0.0f64).to_bits());
        assert_eq!(w(&[-0.0, 0.0, -0.0, -0.0]), 0.0f64.to_bits());
        assert_eq!(w(&[0.0; 16]), 0.0f64.to_bits());
        assert_eq!(w(&[2.5, -2.5, -0.0, -0.0]), 0.0f64.to_bits());
        assert_eq!(w(&[f64::MAX; 64]), f64::INFINITY.to_bits());
        assert_eq!(
            w(&[f64::MIN, f64::MIN, 0.0, 0.0]),
            f64::NEG_INFINITY.to_bits()
        );
        assert_eq!(w(&[5e-324; 64]), (64.0 * 5e-324f64).to_bits());
        let below = f64::from_bits(f64::MIN_POSITIVE.to_bits() - 1);
        assert_eq!(w(&[below, 5e-324, 0.0, -0.0]), f64::MIN_POSITIVE.to_bits());
        assert_eq!(w(&[f64::MIN_POSITIVE, -5e-324, 0.0, 0.0]), below.to_bits());
    }
}
