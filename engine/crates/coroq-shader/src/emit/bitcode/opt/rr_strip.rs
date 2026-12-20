// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};

use super::super::{Bin, Cast, Const, Inst, Module, Op, Term, Ty, TypeDef, V, pred};
use super::{map_operands, resolve};

const FMAX: i64 = 35;
const FMIN: u32 = 36;
const FMAD: i64 = 46;
const QUARTER: u32 = 0x3E80_0000;
const PCG_MUL: u64 = 0x915F_77F5;

impl Module {
    fn placed(&self) -> Vec<bool> {
        let mut placed = vec![false; self.insts.len()];
        for blk in &self.blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                placed[i as usize] = true;
            }
        }
        placed
    }

    pub(crate) fn cap_rt_temporal_resolve(&mut self, cap: f32) -> usize {
        let (Some(&bin_f32), Some(&ter_f32)) = (self.func_ids.get("dx.op.binary.f32"), self.func_ids.get("dx.op.tertiary.f32"))
        else {
            return 0;
        };
        let is_i32 = |consts: &[(Ty, Const)], v: V, want: i64| {
            matches!(v, V::Const(c) if matches!(consts.get(c as usize), Some((_, Const::Int(k))) if *k == want))
        };
        let strip_bitcast = |insts: &[Inst], mut v: V| -> V {
            for _ in 0..4 {
                if let V::Inst(id) = v
                    && let Some(Inst { op: Op::Cast(Cast::Bitcast, inner), .. }) = insts.get(id as usize)
                {
                    v = *inner;
                } else {
                    break;
                }
            }
            v
        };
        let is_f32_bits = |insts: &[Inst], types: &[TypeDef], consts: &[(Ty, Const)], v: V, want: u32| {
            let V::Const(c) = strip_bitcast(insts, v) else { return false };
            match consts.get(c as usize) {
                Some((_, Const::Float(b))) => *b == want,
                Some((ty, Const::Int(k))) => types.get(ty.0 as usize) == Some(&TypeDef::Int(32)) && (*k as u32) == want,
                _ => false,
            }
        };
        let is_f32_ty = |types: &[TypeDef], ty: Ty| matches!(types.get(ty.0 as usize), Some(TypeDef::Float));
        let is_lerp_diff = |insts: &[Inst], types: &[TypeDef], diff: V, current: V| -> bool {
            let V::Inst(did) = strip_bitcast(insts, diff) else {
                return false;
            };
            let Some(inst) = insts.get(did as usize) else {
                return false;
            };
            is_f32_ty(types, inst.ty)
                && matches!(
                    &inst.op,
                    Op::Bin(Bin::Sub, _, rhs) if strip_bitcast(insts, *rhs) == strip_bitcast(insts, current)
                )
        };
        let placed = self.placed();
        let mut weights = HashSet::new();
        let mut fmax_pairs: Vec<(V, V, V)> = Vec::new();
        for (i, inst) in self.insts.iter().enumerate() {
            if placed[i]
                && let Op::Call(f, args) = &inst.op
                && *f == bin_f32
                && args.len() == 3
                && is_i32(&self.consts, args[0], FMAX)
                && (is_f32_bits(&self.insts, &self.types, &self.consts, args[1], QUARTER)
                    || is_f32_bits(&self.insts, &self.types, &self.consts, args[2], QUARTER))
            {
                let v = V::Inst(i as u32);
                weights.insert(v);
                fmax_pairs.push((v, args[1], args[2]));
            }
        }
        if weights.is_empty() {
            return 0;
        }
        let is_signed_zero_fixup = |insts: &[Inst], cond: V, t: V, f: V| -> bool {
            let V::Inst(cid) = cond else { return false };
            let Some(Inst { op: Op::Cmp(pred::OEQ, ca, cb), .. }) = insts.get(cid as usize) else {
                return false;
            };
            let matches_fmax =
                fmax_pairs.iter().any(|&(fv, a, b)| f == fv && ((*ca == a && *cb == b) || (*ca == b && *cb == a)));
            if !matches_fmax {
                return false;
            }
            let V::Inst(tid) = strip_bitcast(insts, t) else {
                return false;
            };
            matches!(
                insts.get(tid as usize).map(|inst| &inst.op),
                Some(Op::Bin(Bin::And, ba, bb))
                    if (strip_bitcast(insts, *ba) == strip_bitcast(insts, *ca)
                        && strip_bitcast(insts, *bb) == strip_bitcast(insts, *cb))
                        || (strip_bitcast(insts, *ba) == strip_bitcast(insts, *cb)
                            && strip_bitcast(insts, *bb) == strip_bitcast(insts, *ca))
            )
        };
        loop {
            let before = weights.len();
            for (i, inst) in self.insts.iter().enumerate() {
                let propagate = placed[i]
                    && match &inst.op {
                        Op::Cast(Cast::Bitcast, x) => weights.contains(x),
                        Op::Select(cond, a, b) => {
                            (weights.contains(a) && weights.contains(b))
                                || is_signed_zero_fixup(&self.insts, *cond, *a, *b)
                                || (weights.contains(a) && is_f32_bits(&self.insts, &self.types, &self.consts, *b, 0))
                                || (weights.contains(b) && is_f32_bits(&self.insts, &self.types, &self.consts, *a, 0))
                        }
                        Op::Phi(arms) => {
                            !arms.is_empty()
                                && arms.iter().any(|(v, _)| weights.contains(v))
                                && arms.iter().all(|(v, _)| {
                                    weights.contains(v) || is_f32_bits(&self.insts, &self.types, &self.consts, *v, 0)
                                })
                        }
                        _ => false,
                    };
                if propagate {
                    weights.insert(V::Inst(i as u32));
                }
            }
            if weights.len() == before {
                break;
            }
        }
        let match_lerp_fmad = |insts: &[Inst], types: &[TypeDef], consts: &[(Ty, Const)], op: &Op| -> Option<(usize, V, V)> {
            let Op::Call(f, args) = op else { return None };
            if *f != ter_f32 || args.len() != 4 || !is_i32(consts, args[0], FMAD) {
                return None;
            }
            if weights.contains(&args[1]) && is_lerp_diff(insts, types, args[2], args[3]) {
                Some((1, args[1], args[3]))
            } else if weights.contains(&args[2]) && is_lerp_diff(insts, types, args[1], args[3]) {
                Some((2, args[2], args[3]))
            } else {
                None
            }
        };
        if cap <= 0.0 {
            let mut repl: Vec<Option<V>> = vec![None; self.insts.len()];
            let mut replaced = 0usize;
            for (i, inst) in self.insts.iter().enumerate() {
                if placed[i]
                    && let Some((_, _, current)) = match_lerp_fmad(&self.insts, &self.types, &self.consts, &inst.op)
                {
                    repl[i] = Some(current);
                    replaced += 1;
                }
            }
            if replaced == 0 {
                return 0;
            }
            for blk in &mut self.blocks {
                if let Some(Term::CondBr(c, t, f)) = blk.term {
                    blk.term = Some(Term::CondBr(resolve(&repl, c), t, f));
                }
            }
            let (blocks, insts) = (&self.blocks, &mut self.insts);
            for blk in blocks {
                for &i in blk.phis.iter().chain(&blk.body) {
                    map_operands(&mut insts[i as usize].op, |v| resolve(&repl, v));
                }
            }
            return replaced;
        }
        let op_fmin = self.i32(FMIN);
        let c_cap = self.f32(cap.to_bits());
        let f32t = self.float();
        let mut clamped = 0usize;
        for b in 0..self.blocks.len() {
            let old_body = std::mem::take(&mut self.blocks[b].body);
            let mut new_body = Vec::with_capacity(old_body.len() + 2);
            let mut clamped_in_block: HashMap<V, V> = HashMap::new();
            for inst_id in old_body {
                let matched = match_lerp_fmad(&self.insts, &self.types, &self.consts, &self.insts[inst_id as usize].op)
                    .map(|(slot, w, _)| (slot, w));
                if let Some((slot, w)) = matched {
                    let capped = *clamped_in_block.entry(w).or_insert_with(|| {
                        let new_id = self.insts.len() as u32;
                        self.insts.push(Inst { ty: f32t, op: Op::Call(bin_f32, vec![op_fmin, w, c_cap]) });
                        new_body.push(new_id);
                        V::Inst(new_id)
                    });
                    if let Op::Call(_, args) = &mut self.insts[inst_id as usize].op {
                        args[slot] = capped;
                    }
                    clamped += 1;
                }
                new_body.push(inst_id);
            }
            self.blocks[b].body = new_body;
        }
        clamped
    }

    pub(crate) fn bypass_rt_spatial_filter(&mut self) -> usize {
        let has_pcg_mul = |m: &Self, mut blk: usize| -> bool {
            if m.blocks[blk].body.is_empty()
                && let Some(Term::Br(next)) = m.blocks[blk].term
            {
                blk = next;
            }
            m.blocks[blk].body.iter().any(|&id| {
                matches!(
                    m.insts[id as usize].op,
                    Op::Bin(Bin::Mul, a, b) if m.int_k(a) == Some((32, PCG_MUL)) || m.int_k(b) == Some((32, PCG_MUL))
                )
            })
        };
        let mut targets = Vec::new();
        for b in 0..self.blocks.len() {
            let Some(Term::CondBr(V::Inst(cmp_id), t_blk, f_blk)) = self.blocks[b].term else {
                continue;
            };
            if t_blk == f_blk {
                continue;
            }
            let Op::Cmp(p, a, b_op) = self.insts[cmp_id as usize].op else {
                continue;
            };
            let pcg_blk = match p {
                pred::NE => t_blk,
                pred::EQ => f_blk,
                _ => continue,
            };
            let sample = if self.int_k(a) == Some((32, 0)) {
                b_op
            } else if self.int_k(b_op) == Some((32, 0)) {
                a
            } else {
                continue;
            };
            let V::Inst(sample_id) = sample else {
                continue;
            };
            if self.int_bits(self.insts[sample_id as usize].ty) == Some(32)
                && has_pcg_mul(self, pcg_blk)
                && !targets.contains(&sample_id)
            {
                targets.push(sample_id);
            }
        }
        if targets.is_empty() {
            return 0;
        }
        let zero = self.i32(0);
        let mut repl: Vec<Option<V>> = vec![None; self.insts.len()];
        for &id in &targets {
            repl[id as usize] = Some(zero);
        }
        for blk in &mut self.blocks {
            if let Some(Term::CondBr(c, t, f)) = blk.term {
                blk.term = Some(Term::CondBr(resolve(&repl, c), t, f));
            }
        }
        let (blocks, insts) = (&self.blocks, &mut self.insts);
        for blk in blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                map_operands(&mut insts[i as usize].op, |v| resolve(&repl, v));
            }
        }
        targets.len()
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{Attr, Bin, Cast, Op, Term, V, pred};
    use super::super::{DEAD, FOLD};
    use crate::emit::shader::Shader;

    #[test]
    fn the_resolve_cap_counts_only_blends_still_in_a_block() {
        let build = || {
            let mut s = Shader::new(false);
            let b0 = s.entry;
            let x = s.m.f32(1.5f32.to_bits());
            let quarter = s.m.f32(0.25f32.to_bits());
            let hist = s.m.f32(3.0f32.to_bits());
            let curr = s.m.f32(2.0f32.to_bits());
            let weight = s.op(b0, "binary.f32", Attr::ReadNone, s.t.f32, 35, &[x, quarter]);
            let diff = s.m.bin(b0, Bin::Sub, hist, curr);
            let lerp = s.op(b0, "tertiary.f32", Attr::ReadNone, s.t.f32, 46, &[diff, weight, curr]);
            let V::Inst(user) = s.m.bin(b0, Bin::Add, lerp, x) else { unreachable!() };
            s.m.terminate(b0, Term::Ret);
            let V::Inst(lerp) = lerp else { unreachable!() };
            (s, lerp, user, curr, x)
        };
        let reads_current =
            |s: &Shader, user: u32, curr: V, x: V| matches!(s.m.insts[user as usize].op, Op::Bin(Bin::Add, a, b) if a == curr && b == x);
        let (mut placed_only, _, user, curr, x) = build();
        assert_eq!(placed_only.m.cap_rt_temporal_resolve(0.0), 1);
        assert!(reads_current(&placed_only, user, curr, x));
        let (mut with_unplaced, lerp, user, curr, x) = build();
        let copy = with_unplaced.m.insts[lerp as usize].clone();
        with_unplaced.m.insts.push(copy);
        assert_eq!(with_unplaced.m.cap_rt_temporal_resolve(0.0), 1);
        assert!(reads_current(&with_unplaced, user, curr, x));
    }

    #[test]
    fn the_resolve_cap_takes_the_blend_through_bitcasts_and_leaves_other_mads() {
        let build = || {
            let mut s = Shader::new(false);
            let b0 = s.entry;
            let h = s.root_srv_handle(crate::emit::shader::SLOT_TABLES);
            let z = s.m.i32(0);
            let k4 = s.m.i32(4);
            let k8 = s.m.i32(8);
            let k12 = s.m.i32(12);
            let ui = s.m.undef(s.t.i32);
            let uf = s.m.undef(s.t.f32);
            let m1 = s.m.i8(1);
            let align = s.m.i32(4);
            let load = |s: &mut Shader, at| {
                let r = s.op(b0, "rawBufferLoad.f32", Attr::ReadOnly, s.t.res_ret, 139, &[h, at, ui, m1, align]);
                s.m.extract(b0, r, 0)
            };
            let x = load(&mut s, z);
            let hist = load(&mut s, k4);
            let curr = load(&mut s, k8);
            let other = load(&mut s, k12);

            let k025_i = s.m.i32(0x3E80_0000);
            let k025 = s.m.cast(b0, Cast::Bitcast, k025_i, s.t.f32);
            let fmax = s.op(b0, "binary.f32", Attr::ReadNone, s.t.f32, 35, &[k025, x]);
            let eq = s.m.cmp(b0, pred::OEQ, k025, x);
            let bc_a = s.m.cast(b0, Cast::Bitcast, k025, s.t.i32);
            let bc_b = s.m.cast(b0, Cast::Bitcast, x, s.t.i32);
            let and_ab = s.m.bin(b0, Bin::And, bc_a, bc_b);
            let joined = s.m.cast(b0, Cast::Bitcast, and_ab, s.t.f32);
            let weight = s.m.select(b0, eq, joined, fmax);

            let curr_i = s.m.cast(b0, Cast::Bitcast, curr, s.t.i32);
            let curr_sub = s.m.cast(b0, Cast::Bitcast, curr_i, s.t.f32);
            let curr_acc = s.m.cast(b0, Cast::Bitcast, curr_i, s.t.f32);
            let diff = s.m.bin(b0, Bin::Sub, hist, curr_sub);
            let diff_i = s.m.cast(b0, Cast::Bitcast, diff, s.t.i32);
            let diff_f = s.m.cast(b0, Cast::Bitcast, diff_i, s.t.f32);
            let lerp_fmad = s.op(b0, "tertiary.f32", Attr::ReadNone, s.t.f32, 46, &[diff_f, weight, curr_acc]);

            let cond = s.m.cmp(b0, pred::ONE, x, curr);
            let reused = s.m.select(b0, cond, other, weight);
            let k_luma = s.m.f32(0.0722f32.to_bits());
            let non_lerp_fmad = s.op(b0, "tertiary.f32", Attr::ReadNone, s.t.f32, 46, &[k_luma, reused, other]);

            let k_int = s.m.i32(0x7F00_0000);
            let int_sub = s.m.bin(b0, Bin::Sub, k_int, curr_i);
            let int_sub_f = s.m.cast(b0, Cast::Bitcast, int_sub, s.t.f32);
            let int_sub_fmad = s.op(b0, "tertiary.f32", Attr::ReadNone, s.t.f32, 46, &[int_sub_f, weight, curr_acc]);

            let b1 = s.m.new_block();
            let b2 = s.m.new_block();
            let b3 = s.m.new_block();
            s.m.terminate(b0, Term::CondBr(cond, b1, b2));
            s.m.terminate(b1, Term::Br(b3));
            s.m.terminate(b2, Term::Br(b3));
            let zero_f = s.m.f32(0);
            let zero_phi = s.m.phi(b3, s.t.f32);
            s.m.set_phi(zero_phi, vec![(zero_f, b1), (zero_f, b2)]);
            let zero_phi_fmad = s.op(b3, "tertiary.f32", Attr::ReadNone, s.t.f32, 46, &[diff, zero_phi, curr_acc]);

            let uh = s.root_uav_handle(0);
            let s1 = s.m.bin(b3, Bin::Add, lerp_fmad, non_lerp_fmad);
            let s2 = s.m.bin(b3, Bin::Add, int_sub_fmad, zero_phi_fmad);
            let sum = s.m.bin(b3, Bin::Add, s1, s2);
            s.op(b3, "rawBufferStore.f32", Attr::NoUnwind, s.t.void, 140, &[uh, z, ui, sum, uf, uf, uf, m1, align]);
            s.m.terminate(b3, Term::Ret);
            (s, lerp_fmad, non_lerp_fmad, int_sub_fmad, zero_phi_fmad)
        };
        let inst = |v| match v {
            V::Inst(id) => id,
            _ => panic!("an instruction"),
        };

        let (mut s, lerp, non_lerp, int_sub, zero_phi) = build();
        assert_eq!(s.m.cap_rt_temporal_resolve(0.5), 1);
        let Op::Call(_, ref lerp_args) = s.m.insts[inst(lerp) as usize].op else { unreachable!() };
        let clamp = inst(lerp_args[2]);
        assert!(matches!(
            &s.m.insts[clamp as usize].op,
            Op::Call(f, args) if s.m.funcs[*f as usize].name == "dx.op.binary.f32"
                && s.m.int_k(args[0]) == Some((32, 36))
                && s.m.float_bits(args[2]) == Some(0.5f32.to_bits())
        ));
        for untouched in [non_lerp, int_sub, zero_phi] {
            let Op::Call(_, ref args) = s.m.insts[inst(untouched) as usize].op else { unreachable!() };
            assert_ne!(args[2], lerp_args[2], "a mad that is not the blend keeps its weight");
        }

        let (mut s, lerp, non_lerp, int_sub, zero_phi) = build();
        assert_eq!(s.m.cap_rt_temporal_resolve(0.0), 1);
        s.m.optimise(FOLD | DEAD);
        let mads: Vec<u32> = s
            .m
            .blocks
            .iter()
            .flat_map(|b| &b.body)
            .copied()
            .filter(|&id| {
                matches!(&s.m.insts[id as usize].op, Op::Call(f, args)
                    if s.m.funcs[*f as usize].name == "dx.op.tertiary.f32" && s.m.int_k(args[0]) == Some((32, 46)))
            })
            .collect();
        assert!(!mads.contains(&inst(lerp)), "the blend goes at a cap of 0");
        for kept in [non_lerp, int_sub, zero_phi] {
            assert!(mads.contains(&inst(kept)), "a mad that is not the blend stays");
        }
        assert_eq!(mads.len(), 3);
    }

    #[test]
    fn the_spatial_filter_takes_its_no_samples_path() {
        let mut s = Shader::new(false);
        let b0 = s.entry;
        let h = s.root_srv_handle(crate::emit::shader::SLOT_TABLES);
        let (z, ui, m1, align) = (s.m.i32(0), s.m.undef(s.t.i32), s.m.i8(1), s.m.i32(4));
        let r = s.op(b0, "rawBufferLoad.f32", Attr::ReadOnly, s.t.res_ret, 139, &[h, z, ui, m1, align]);
        let words = [0, 1].map(|n| s.m.extract(b0, r, n));
        let [samples, other] = words.map(|w| s.m.cast(b0, Cast::Bitcast, w, s.t.i32));
        let blur = s.m.new_block();
        let plain = s.m.new_block();
        let elsewhere = s.m.new_block();
        let end = s.m.new_block();
        let some = s.m.cmp(b0, pred::NE, samples, z);
        s.m.terminate(b0, Term::CondBr(some, blur, plain));
        let pcg = s.m.i32(0x915F_77F5);
        let mixed = s.m.bin(blur, Bin::Mul, samples, pcg);
        s.m.terminate(blur, Term::Br(end));
        s.m.terminate(plain, Term::Br(end));
        let picked = s.m.phi(end, s.t.i32);
        s.m.set_phi(picked, vec![(mixed, blur), (z, plain)]);
        let none = s.m.cmp(end, pred::EQ, other, z);
        s.m.terminate(end, Term::CondBr(none, elsewhere, elsewhere));
        let uh = s.root_uav_handle(0);
        let out = s.m.bin(elsewhere, Bin::Add, picked, other);
        let (out_f, uf) = (s.m.cast(elsewhere, Cast::Bitcast, out, s.t.f32), s.m.undef(s.t.f32));
        s.op(elsewhere, "rawBufferStore.f32", Attr::NoUnwind, s.t.void, 140, &[uh, z, ui, out_f, uf, uf, uf, m1, align]);
        s.m.terminate(elsewhere, Term::Ret);

        assert_eq!(s.m.cap_rt_temporal_resolve(0.0), 0, "no blend in a spatial filter");
        assert_eq!(s.m.bypass_rt_spatial_filter(), 1);
        let V::Inst(test) = some else { unreachable!() };
        assert!(matches!(s.m.insts[test as usize].op, Op::Cmp(pred::NE, a, b) if a == z && b == z), "the count is 0");
        let V::Inst(mixed) = mixed else { unreachable!() };
        assert!(matches!(s.m.insts[mixed as usize].op, Op::Bin(Bin::Mul, a, _) if a == z));
        let V::Inst(out) = out else { unreachable!() };
        assert!(
            matches!(s.m.insts[out as usize].op, Op::Bin(Bin::Add, _, b) if b == other),
            "a value that decides no blur loop stays"
        );
        assert_eq!(s.m.bypass_rt_spatial_filter(), 0, "nothing left to replace");
    }
}
