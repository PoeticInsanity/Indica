// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::TEST_OWN_LIGHTS;
use crate::emit::HostShader;
use crate::emit::bitcode::interp;
use crate::emit::bitcode::opt::{DEAD, FOLD, REUSE};
use crate::emit::bitcode::{Attr, Bin, Cast, Module, Op, Term, V, pred};
use crate::emit::exact_check::{Verdict, keep, since};
use crate::emit::shader::Shader;
use crate::emit::tests::bare;
use crate::native::{ComputeIo, HwStage, StageIo};

const BASE: u32 = FOLD | REUSE | DEAD;
const TAKEN: &str = "OWN-LIGHTS";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lamps {
    Own,
    EqualTest,
    SplitEdges,
    LanesPicture,
    AllLanes,
    TestOfAnother,
    Written,
    CountedTurns,
    StartedOver,
    UnionStored,
    LeftInTheMiddle,
    LastLightKept,
    LastLightTold,
    LeavesWithoutLight,
    LeavesAtALight,
    PictureBefore,
}

struct Kit {
    s: Shader,
    at: V,
    grid: V,
}

impl Kit {
    fn load(&mut self, b: usize, view: V, at: V) -> V {
        let (res, i32t) = (self.s.t.res_ret, self.s.t.i32);
        let (none, one, four) = (self.s.m.undef(i32t), self.s.m.i8(1), self.s.m.i32(4));
        let read = self.s.op(b, "rawBufferLoad.f32", Attr::ReadOnly, res, 139, &[view, at, none, one, four]);
        let word = self.s.m.extract(b, read, 0);
        self.s.m.cast(b, Cast::Bitcast, word, i32t)
    }

    fn store(&mut self, b: usize, at: V, v: V) {
        let (void, i32t) = (self.s.t.void, self.s.t.i32);
        let (slot, none, one, four) = (self.s.m.i32(9), self.s.m.undef(i32t), self.s.m.i8(1), self.s.m.i32(4));
        let out = self.s.heap_handle(b, slot, false, false, (11 | 0x1000, 0));
        self.s.op(b, "rawBufferStore.i32", Attr::NoUnwind, void, 140, &[out, at, none, v, none, none, none, one, four]);
    }

    fn moved(&mut self, b: usize, op: Bin, v: V, k: u32) -> V {
        let k = self.s.m.i32(k);
        self.s.m.bin(b, op, v, k)
    }

    fn picture(&mut self, b: usize, at: V) -> V {
        let (res, i32t, f32t) = (self.s.t.res_ret, self.s.t.i32, self.s.t.f32);
        let (slot, one, none, no) = (self.s.m.i32(5), self.s.m.i32(1), self.s.m.undef(i32t), self.s.m.undef(f32t));
        let picture = self.s.heap_handle(b, slot, false, false, (2, 0));
        let sampler = self.s.heap_handle(b, one, true, false, (14, 0));
        let x = self.s.m.cast(b, Cast::Bitcast, at, f32t);
        let args = [picture, sampler, x, x, no, no, none, none, none, no];
        let read = self.s.op(b, "sample.f32", Attr::ReadOnly, res, 60, &args);
        let red = self.s.m.extract(b, read, 0);
        self.s.m.cast(b, Cast::Bitcast, red, i32t)
    }

    fn first_lane(&mut self, b: usize, v: V) -> V {
        let i32t = self.s.t.i32;
        self.s.op(b, "waveReadLaneFirst.i32", Attr::NoUnwind, i32t, 118, &[v])
    }
}

fn lamps(how: Lamps) -> Module {
    let mut s = Shader::new(false);
    let (i32t, f32t) = (s.t.i32, s.t.f32);
    let entry = s.entry;
    let [pre, head, body, latch, exit] = [(); 5].map(|_| s.m.new_block());
    let thread = s.op(entry, "flattenedThreadIdInGroup.i32", Attr::ReadNone, i32t, 96, &[]);
    let [k0, k1, k2, k7, k8] = [0, 1, 2, 7, 8].map(|k| s.m.i32(k));
    let at = s.m.bin(entry, Bin::Shl, thread, k2);
    let grid = s.heap_handle(entry, k8, false, false, (11, 0));
    let records = s.heap_handle(entry, k7, false, false, (11, 0));
    let mut k = Kit { s, at, grid };
    let own = k.load(entry, grid, at);
    let elsewhere = k.moved(entry, Bin::Add, at, 4096);
    let start = k.load(entry, grid, elsewhere);
    let or = k.s.m.i8(1);
    let united = k.s.op(entry, "waveActiveBit.i32", Attr::NoUnwind, i32t, 120, &[own, or]);
    if how == Lamps::UnionStored {
        k.store(entry, elsewhere, united);
    }
    let none = k.s.m.cmp(entry, pred::EQ, united, k0);
    k.s.m.terminate(entry, Term::CondBr(none, exit, pre));
    let hue = (how == Lamps::PictureBefore).then(|| k.picture(pre, own));
    k.s.m.terminate(pre, Term::Br(head));

    let [count, sum, left] = [(); 3].map(|_| k.s.m.phi(head, i32t));
    let light = k.first_lane(head, left);
    let code = k.s.m.i32(32);
    let ty = k.s.m.func_ty(i32t, vec![i32t, i32t]);
    k.s.m.ptr(ty);
    let bits = k.s.m.function("dx.op.unaryBits.i32", ty, Some(Attr::ReadNone), false);
    let n = k.s.m.call(head, bits, vec![code, light]);
    let by = k.moved(head, Bin::And, n, 31);
    let bit = k.s.m.bin(head, Bin::Shl, k1, by);
    let last = k.s.m.cmp(if how == Lamps::LastLightTold { head } else { latch }, pred::EQ, light, bit);
    let tested = match how {
        Lamps::AllLanes => united,
        Lamps::TestOfAnother => start,
        _ => own,
    };
    let mine = k.s.m.bin(head, Bin::And, bit, tested);
    if how == Lamps::EqualTest {
        let lacks = k.s.m.cmp(head, pred::EQ, mine, k0);
        k.s.m.terminate(head, Term::CondBr(lacks, latch, body));
    } else {
        let has = k.s.m.cmp(head, pred::NE, k0, mine);
        k.s.m.terminate(head, Term::CondBr(has, body, latch));
    }

    let place = k.moved(body, Bin::Shl, n, 4);
    let record = k.load(body, records, place);
    let low = k.moved(body, Bin::And, record, 0xFFFF);
    let far = k.s.op(body, "legacyF16ToF32", Attr::ReadNone, f32t, 131, &[low]);
    let far = k.s.m.cast(body, Cast::Bitcast, far, i32t);
    let far = k.first_lane(body, far);
    let slot = k.moved(body, Bin::LShr, record, 16);
    let slot = if how == Lamps::LanesPicture { k.s.m.bin(body, Bin::Add, slot, thread) } else { slot };
    let slot = if how == Lamps::LanesPicture { k.first_lane(body, slot) } else { slot };
    let picture = k.s.heap_handle(body, slot, false, false, (11, 0));
    let seen = k.load(body, picture, at);
    let three = k.moved(body, Bin::Mul, sum, 3);
    let lit = k.s.m.bin(body, Bin::Add, three, seen);
    let lit = k.s.m.bin(body, Bin::Xor, lit, far);
    let lit = if how == Lamps::CountedTurns { k.s.m.bin(body, Bin::Add, lit, count) } else { lit };
    let lit = hue.map_or(lit, |hue| k.s.m.bin(body, Bin::Xor, lit, hue));
    let lit = if how == Lamps::LastLightTold {
        let other = k.moved(body, Bin::Xor, lit, 1);
        k.s.m.select(body, last, other, lit)
    } else {
        lit
    };
    let dark = k.s.m.cmp(body, pred::EQ, seen, k0);
    let full = k.s.m.i32(4095);
    let counted = match how {
        Lamps::LeavesWithoutLight => Some([full, count]),
        Lamps::LeavesAtALight => Some([count, k.s.m.select(body, dark, full, count)]),
        _ => None,
    };
    if how == Lamps::Written {
        k.store(body, place, lit);
    }
    if how == Lamps::LeftInTheMiddle {
        k.s.m.terminate(body, Term::CondBr(dark, exit, latch));
    } else {
        k.s.m.terminate(body, Term::Br(latch));
    }

    let after = k.s.m.phi(latch, i32t);
    k.s.m.set_phi(after, vec![(sum, head), (lit, body)]);
    let counted = counted.map_or(count, |[without, with]| {
        let counted = k.s.m.phi(latch, i32t);
        k.s.m.set_phi(counted, vec![(without, head), (with, body)]);
        counted
    });
    let next = k.s.m.bin(latch, Bin::Xor, bit, light);
    let turns = k.s.m.bin(latch, Bin::Add, counted, k1);
    let most = k.s.m.i32(4096);
    let stuck = k.s.m.cmp(latch, pred::IUGE, turns, most);
    let over = k.s.m.bin(latch, Bin::Or, last, stuck);
    k.s.m.terminate(latch, Term::CondBr(over, exit, head));
    let first = if how == Lamps::StartedOver { k0 } else { start };
    k.s.m.set_phi(count, vec![(k0, pre), (turns, latch)]);
    k.s.m.set_phi(sum, vec![(first, pre), (after, latch)]);
    k.s.m.set_phi(left, vec![(united, pre), (next, latch)]);

    let out = k.s.m.phi(exit, i32t);
    let said = if how == Lamps::LastLightKept { n } else { after };
    let mut arms = vec![(start, entry), (said, latch)];
    if how == Lamps::LeftInTheMiddle {
        arms.push((sum, body));
    }
    k.s.m.set_phi(out, arms);
    let (at, grid) = (k.at, k.grid);
    let rest = k.load(exit, grid, out);
    k.store(exit, at, out);
    k.store(exit, elsewhere, rest);
    k.s.m.terminate(exit, Term::Ret);
    if how == Lamps::SplitEdges {
        for (from, to) in [(entry, exit), (pre, head), (head, latch), (latch, exit), (latch, head)] {
            split(&mut k.s.m, from, to);
        }
    }
    k.s.m
}

fn split(m: &mut Module, from: usize, to: usize) {
    let mut last = from;
    for _ in 0..2 {
        let empty = m.new_block();
        m.terminate(empty, Term::Br(to));
        let named = |b: usize| if b == to { empty } else { b };
        m.blocks[last].term = match m.blocks[last].term {
            Some(Term::CondBr(c, t, f)) => Some(Term::CondBr(c, named(t), named(f))),
            Some(Term::Br(b)) => Some(Term::Br(named(b))),
            other => other,
        };
        for q in m.blocks[to].phis.clone() {
            if let Op::Phi(arms) = &mut m.insts[q as usize].op {
                arms.iter_mut().filter(|a| a.1 == last).for_each(|a| a.1 = empty);
            }
        }
        last = empty;
    }
}

fn made(how: Lamps, on: bool) -> (Module, Vec<&'static str>) {
    let mut m = lamps(how);
    TEST_OWN_LIGHTS.set(Some(on));
    crate::emit::take_fired();
    m.optimise_in(BASE, true);
    let fired = crate::emit::take_fired().into_iter().filter(|t| t.starts_with(TAKEN)).collect();
    TEST_OWN_LIGHTS.set(None);
    (m, fired)
}

fn calls(m: &Module, name: &str) -> usize {
    (m.blocks.iter().flat_map(|b| &b.body))
        .filter(|&&i| matches!(&m.insts[i as usize].op, Op::Call(f, _) if m.funcs[*f as usize].name == name))
        .count()
}

fn apart(m: &Module) -> usize {
    (m.blocks.iter().flat_map(|b| &b.body))
        .filter(|&&i| match &m.insts[i as usize].op {
            Op::Call(f, args) => m.funcs[*f as usize].name == "dx.op.createHandleFromHeap" && m.int_k(args[3]) == Some((1, 1)),
            _ => false,
        })
        .count()
}

#[test]
fn each_lane_walks_its_own_lights_to_the_same_answer() {
    for how in [Lamps::Own, Lamps::EqualTest, Lamps::SplitEdges, Lamps::LeavesAtALight] {
        let ((before, off), (after, on)) = (made(how, false), made(how, true));
        assert_eq!((off, on), (vec![], vec![TAKEN]), "{how:?}");
        for (m, waves) in [(&before, 1), (&after, 0)] {
            assert_eq!(calls(m, "dx.op.waveActiveBit.i32"), waves, "{how:?}");
            assert_eq!(calls(m, "dx.op.waveReadLaneFirst.i32"), 2 * waves, "{how:?}");
            assert_eq!(apart(m), 1 - waves, "the picture of a light is another in each lane, {how:?}");
        }
        let mut lit = 0;
        for seed in 0..512 {
            let (a, b) = (interp::run_by_own_lights(&before, seed), interp::run_by_own_lights(&after, seed));
            assert_eq!(interp::first_difference(&a, &b), None, "{how:?}, seed {seed}");
            assert_eq!(a.end, interp::End::Ret);
            lit += usize::from(a.events.len() == 2);
        }
        assert_eq!(lit, 512);
        after.write();
    }
}

#[test]
fn a_walk_that_is_more_than_the_lights_of_a_lane_stays() {
    for (how, why) in [
        (Lamps::LanesPicture, "OWN-LIGHTS-NOT-LANES"),
        (Lamps::AllLanes, "OWN-LIGHTS-NOT-UNION"),
        (Lamps::TestOfAnother, "OWN-LIGHTS-NOT-OWN"),
        (Lamps::Written, "OWN-LIGHTS-NOT-WRITES"),
        (Lamps::CountedTurns, "OWN-LIGHTS-NOT-COUNT"),
        (Lamps::StartedOver, "OWN-LIGHTS-NOT-STATE"),
        (Lamps::UnionStored, "OWN-LIGHTS-NOT-UNION"),
        (Lamps::LeftInTheMiddle, "OWN-LIGHTS-NOT-WAYS-OUT"),
        (Lamps::LastLightKept, "OWN-LIGHTS-NOT-STATE"),
        (Lamps::LastLightTold, "OWN-LIGHTS-NOT-LEFT"),
        (Lamps::LeavesWithoutLight, "OWN-LIGHTS-NOT-COUNT"),
        (Lamps::PictureBefore, "OWN-LIGHTS-NOT-ENTRY"),
    ] {
        let ((before, _), (after, fired)) = (made(how, false), made(how, true));
        assert_eq!(fired, [why], "{how:?}");
        assert_eq!(before.write(), after.write(), "{how:?}");
    }
}

fn hosted(m: Module) -> HostShader {
    let dxil = m.write();
    keep(&m, &dxil);
    let io = StageIo::Cs(ComputeIo { rsrc2: 0, threads: [1, 1, 1] });
    HostShader { dxil, ..bare(HwStage::Cs, io, false, &[]) }
}

#[test]
fn a_program_is_told_to_be_as_in_the_former_release_only_if_it_is() {
    const SEEDS: u32 = 64;
    let raw = |how| move || Ok(hosted(lamps(how)));
    let walk = |on| move || Ok(hosted(made(Lamps::Own, on).0));
    let told = |former, rule, on| since(&raw(former), &raw(rule), &walk(false), &walk(on), SEEDS);
    let proven = |words: &str| Verdict::Proven(format!("{words}, over {SEEDS} seeds"));
    assert_eq!(since(&walk(true), &raw(Lamps::LastLightTold), &walk(false), &walk(true), SEEDS), Verdict::Same);
    assert_eq!(told(Lamps::Own, Lamps::Own, false), Verdict::Equal { seeds: SEEDS });
    assert_eq!(told(Lamps::LastLightTold, Lamps::Own, false), proven("equal once both keep zero times anything at zero"));
    let in_two_steps = proven("equal in two steps, the second for a walk of its own lights alone");
    assert_eq!(told(Lamps::Own, Lamps::Own, true), in_two_steps);
    for on in [false, true] {
        let verdict = told(Lamps::LastLightTold, Lamps::LastLightTold, on);
        assert!(matches!(verdict, Verdict::Differs { .. }), "its own lights alone: {on}, {verdict:?}");
    }
}
