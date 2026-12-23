use std::collections::HashMap;

use super::guard_joins::TEST_LOOP_GUARD_JOIN;
use super::{DEAD, FOLD, Op};
use crate::emit::bitcode::{Attr, Bin, Module, Term, V, for_each_operand, pred};
use crate::emit::shader::Shader;

fn base() -> (Module, usize) {
    let mut m = Module::default();
    let void = m.void();
    let main_ty = m.func_ty(void, vec![]);
    m.ptr(main_ty);
    m.function("main", main_ty, None, true);
    let b = m.new_block();
    (m, b)
}

fn guard(m: &mut Module, block: usize, count: V, limit: u32) -> (V, V) {
    let one = m.i32(1);
    let next = m.bin(block, Bin::Add, count, one);
    let cap = m.i32(limit);
    let ok = m.cmp(block, pred::IULT, next, cap);
    m.mark_loop_guard(ok);
    (next, ok)
}

fn other_arm(m: &Module, block: usize, stay: usize) -> usize {
    let Some(Term::CondBr(_, t, f)) = m.blocks[block].term else {
        panic!("block {block} ends in a branch");
    };
    assert!(t == stay || f == stay);
    if t == stay { f } else { t }
}

fn discard_abort(s: &mut Shader) -> usize {
    let abort = s.m.new_block();
    let kill = s.m.bool(true);
    let void = s.t.void;
    s.op(abort, "discard", Attr::NoUnwind, void, 82, &[kill]);
    s.m.terminate(abort, Term::Ret);
    abort
}

fn reached(m: &Module, b: usize) -> bool {
    m.reached()[b]
}

fn well_formed(m: &Module) {
    let tree = m.dominator_tree();
    let mut def = HashMap::new();
    for &b in &tree.order {
        for &i in m.blocks[b].phis.iter().chain(&m.blocks[b].body) {
            def.insert(i, b);
        }
    }
    let dom = |a: usize, b: usize| Module::dominates(&tree.idom, a, b);
    let seen = |d: u32, at: usize| def.get(&d).is_some_and(|&db| dom(db, at));
    for &b in &tree.order {
        let blk = &m.blocks[b];
        assert!(blk.term.is_some(), "block {b} ends");
        for &p in &blk.phis {
            let Op::Phi(incoming) = &m.insts[p as usize].op else {
                panic!("join {p} in block {b}");
            };
            let mut from: Vec<usize> = incoming.iter().map(|&(_, q)| q).collect();
            let mut preds = tree.preds[b].clone();
            from.sort_unstable();
            preds.sort_unstable();
            assert_eq!(from, preds, "join {p} in block {b}");
            for &(v, q) in incoming {
                if let V::Inst(d) = v {
                    assert!(seen(d, q), "join {p} reads {d} over {q}");
                }
            }
        }
        for &i in &blk.body {
            for_each_operand(&m.insts[i as usize].op, |v| {
                if let V::Inst(d) = v {
                    assert!(seen(d, b), "{i} in block {b} reads {d}");
                }
            });
        }
        if let Some(Term::CondBr(V::Inst(d), ..)) = blk.term {
            assert!(seen(d, b), "block {b} branches on {d}");
        }
    }
}

#[test]
fn both_latches_of_a_pixel_loop_join_its_merge_instead_of_discarding() {
    let mut s = Shader::new(true);
    let entry = s.entry;
    let abort = discard_abort(&mut s);
    let m = &mut s.m;
    let [head, split, l1, l2, merge] = std::array::from_fn(|_| m.new_block());
    let ty = m.int(32);
    let (z, seven, three) = (m.i32(0), m.i32(7), m.i32(3));
    m.terminate(entry, Term::Br(head));
    let w = m.phi(head, ty);
    let done = m.cmp(head, pred::IUGE, w, seven);
    m.terminate(head, Term::CondBr(done, merge, split));
    let pick = m.cmp(split, pred::EQ, w, three);
    m.terminate(split, Term::CondBr(pick, l1, l2));
    let (t1, ok1) = guard(m, l1, w, 128);
    m.terminate(l1, Term::CondBr(ok1, head, abort));
    let (t2, ok2) = guard(m, l2, w, 128);
    m.terminate(l2, Term::CondBr(ok2, head, abort));
    m.set_phi(w, vec![(z, entry), (t1, l1), (t2, l2)]);
    m.terminate(merge, Term::Ret);
    well_formed(m);

    assert!(m.join_loop_guards());
    well_formed(m);
    let join = other_arm(m, l1, head);
    assert_eq!(other_arm(m, l2, head), join);
    assert!(matches!(m.blocks[join].term, Some(Term::Br(to)) if to == merge));
    assert!(!reached(m, abort));
    assert_eq!(m.loop_guards.len(), 2);
    assert!(!m.join_loop_guards());
    m.write();
}

#[test]
fn a_loop_with_two_exits_joins_their_common_merge_and_feeds_its_join() {
    let (mut m, entry) = base();
    let [head, body, latch, x1, x2, merge, abort] = std::array::from_fn(|_| m.new_block());
    let ty = m.int(32);
    let z = m.i32(0);
    let [four, five, seven, nine] = [4, 5, 7, 9].map(|k| m.i32(k));
    m.terminate(entry, Term::Br(head));
    let w = m.phi(head, ty);
    let hv = m.bin(head, Bin::Add, w, five);
    let c1 = m.cmp(head, pred::IUGE, w, nine);
    m.terminate(head, Term::CondBr(c1, x1, body));
    let c2 = m.cmp(body, pred::EQ, w, four);
    m.terminate(body, Term::CondBr(c2, x2, latch));
    let (t, ok) = guard(&mut m, latch, w, 4096);
    m.terminate(latch, Term::CondBr(ok, head, abort));
    m.set_phi(w, vec![(z, entry), (t, latch)]);
    m.terminate(x1, Term::Br(merge));
    let v2 = m.bin(x2, Bin::Add, w, seven);
    m.terminate(x2, Term::Br(merge));
    let p = m.phi(merge, ty);
    m.set_phi(p, vec![(v2, x2), (hv, x1)]);
    m.terminate(merge, Term::Ret);
    m.terminate(abort, Term::Ret);
    well_formed(&m);

    assert!(m.join_loop_guards());
    well_formed(&m);
    let join = other_arm(&m, latch, head);
    assert!(matches!(m.blocks[join].term, Some(Term::Br(to)) if to == merge));
    let V::Inst(pid) = p else { unreachable!() };
    let Op::Phi(incoming) = &m.insts[pid as usize].op else {
        panic!("a join");
    };
    assert!(incoming.contains(&(hv, join)), "{incoming:?}");
    assert!(!reached(&m, abort));
    m.write();
}

#[test]
fn a_value_the_merge_reads_from_one_exit_path_gets_a_zero_join() {
    let (mut m, entry) = base();
    let [head, test, l1, l2, out, abort] = std::array::from_fn(|_| m.new_block());
    let ty = m.int(32);
    let z = m.i32(0);
    let [two, eleven, twenty] = [2, 11, 20].map(|k| m.i32(k));
    m.terminate(entry, Term::Br(head));
    let w = m.phi(head, ty);
    let side = m.cmp(head, pred::EQ, w, two);
    m.terminate(head, Term::CondBr(side, l2, test));
    let e = m.bin(test, Bin::Add, w, eleven);
    let c = m.cmp(test, pred::IUGE, e, twenty);
    m.terminate(test, Term::CondBr(c, out, l1));
    let (t1, ok1) = guard(&mut m, l1, w, 4096);
    m.terminate(l1, Term::CondBr(ok1, head, abort));
    let (t2, ok2) = guard(&mut m, l2, w, 4096);
    m.terminate(l2, Term::CondBr(ok2, head, abort));
    m.set_phi(w, vec![(z, entry), (t1, l1), (t2, l2)]);
    let r = m.bin(out, Bin::Mul, e, e);
    m.terminate(out, Term::Ret);
    m.terminate(abort, Term::Ret);
    well_formed(&m);

    assert!(m.join_loop_guards());
    well_formed(&m);
    let join = other_arm(&m, l2, head);
    assert_eq!(other_arm(&m, l1, head), join);
    assert_eq!(m.blocks[out].phis.len(), 1);
    let repair = V::Inst(m.blocks[out].phis[0]);
    let Op::Phi(incoming) = &m.insts[m.blocks[out].phis[0] as usize].op else {
        panic!("a join");
    };
    assert!(incoming.contains(&(e, test)) && incoming.contains(&(z, join)), "{incoming:?}");
    let V::Inst(rid) = r else { unreachable!() };
    assert!(matches!(m.insts[rid as usize].op, Op::Bin(Bin::Mul, a, b) if a == repair && b == repair));
    m.write();
}

struct Nest {
    m: Module,
    headers: [usize; 2],
    latches: [usize; 2],
    after_inner: usize,
    post: usize,
    abort: usize,
}

fn nest(outer_ends: bool) -> Nest {
    let (mut m, entry) = base();
    let [oh, ih, il, after_inner, ol, post, abort] = std::array::from_fn(|_| m.new_block());
    let ty = m.int(32);
    let z = m.i32(0);
    let [five, six] = [5, 6].map(|k| m.i32(k));
    m.terminate(entry, Term::Br(oh));
    let ow = m.phi(oh, ty);
    let oc = m.cmp(oh, pred::IUGE, ow, five);
    m.terminate(oh, if outer_ends { Term::CondBr(oc, post, ih) } else { Term::Br(ih) });
    let iw = m.phi(ih, ty);
    let ic = m.cmp(ih, pred::IUGE, iw, six);
    m.terminate(ih, Term::CondBr(ic, after_inner, il));
    let (it, iok) = guard(&mut m, il, iw, 4096);
    m.terminate(il, Term::CondBr(iok, ih, abort));
    m.set_phi(iw, vec![(z, oh), (it, il)]);
    m.terminate(after_inner, Term::Br(ol));
    let (ot, ook) = guard(&mut m, ol, ow, 4096);
    m.terminate(ol, Term::CondBr(ook, oh, abort));
    m.set_phi(ow, vec![(z, entry), (ot, ol)]);
    m.terminate(post, Term::Ret);
    m.terminate(abort, Term::Ret);
    well_formed(&m);
    Nest { m, headers: [oh, ih], latches: [ol, il], after_inner, post, abort }
}

fn leads_to(m: &Module, latch: usize, header: usize) -> Option<usize> {
    match m.blocks[other_arm(m, latch, header)].term {
        Some(Term::Br(to)) => Some(to),
        _ => None,
    }
}

#[test]
fn nested_loops_join_inner_to_the_outer_body_and_outer_to_the_end() {
    let Nest { mut m, headers: [oh, ih], latches: [ol, il], after_inner, post, abort } = nest(true);
    assert!(m.join_loop_guards());
    well_formed(&m);
    assert_eq!(leads_to(&m, il, ih), Some(after_inner));
    assert_eq!(leads_to(&m, ol, oh), Some(post));
    assert!(!reached(&m, abort));
    m.write();
}

#[test]
fn the_guard_of_a_limited_loop_leaves_the_limited_loops_around_it_too() {
    let Nest { mut m, headers: [oh, ih], latches: [ol, il], post, abort, .. } = nest(true);
    m.mark_limited_loop(oh);
    m.mark_limited_loop(ih);
    assert!(m.join_loop_guards());
    well_formed(&m);
    assert_eq!(leads_to(&m, il, ih), Some(post));
    assert_eq!(leads_to(&m, ol, oh), Some(post));
    assert!(!reached(&m, abort));
    m.write();
}

#[test]
fn a_limited_loop_with_no_way_out_leaves_the_inner_guard_to_its_own_loop() {
    let Nest { mut m, headers: [oh, ih], latches: [ol, il], after_inner, abort, .. } = nest(false);
    m.mark_limited_loop(oh);
    m.mark_limited_loop(ih);
    assert!(m.join_loop_guards());
    well_formed(&m);
    assert_eq!(leads_to(&m, il, ih), Some(after_inner));
    assert_eq!(other_arm(&m, ol, oh), abort);
    m.write();
}

#[test]
fn the_count_a_limit_sets_leaves_the_loop_around_alike_in_all_lanes() {
    let (mut m, entry) = base();
    let [outer, inner, way, latch, out] = std::array::from_fn(|_| m.new_block());
    let ty = m.int(32);
    let [z, one, eight, cap] = [0, 1, 8, 4096].map(|k| m.i32(k));
    let lane = m.emit_dx_op(entry, "waveGetLaneIndex", Attr::ReadOnly, ty, 111, &[]);
    m.terminate(entry, Term::Br(outer));
    let [turn, count] = std::array::from_fn(|_| m.phi(outer, ty));
    m.terminate(outer, Term::Br(inner));
    let round = m.phi(inner, ty);
    let after = m.bin(inner, Bin::Add, round, one);
    let wanted = m.cmp(inner, pred::IUGT, after, lane);
    let stopped = m.cmp(inner, pred::IUGE, after, cap);
    let leaves = m.bin(inner, Bin::Or, wanted, stopped);
    m.terminate(inner, Term::CondBr(leaves, way, inner));
    m.set_phi(round, vec![(z, outer), (after, inner)]);
    let left = m.select(way, wanted, count, cap);
    m.terminate(way, Term::Br(latch));
    let [turned, counted] = [turn, count].map(|v| m.bin(latch, Bin::Add, v, one));
    let done = m.cmp(latch, pred::IUGE, turned, eight);
    let stopped = m.cmp(latch, pred::IUGE, counted, cap);
    let leaves = m.bin(latch, Bin::Or, done, stopped);
    m.terminate(latch, Term::CondBr(leaves, out, outer));
    m.set_phi(turn, vec![(z, entry), (turned, latch)]);
    m.set_phi(count, vec![(z, entry), (counted, latch)]);
    m.terminate(out, Term::Ret);
    m.redefine(count, outer, &[(way, left)]);
    well_formed(&m);
    let alike = m.wave_uniform_set();
    let alike = |v: V| matches!(v, V::Inst(i) if alike[i as usize]);
    assert_eq!([turn, turned, count, counted].map(alike), [true; 4]);
    assert_eq!([lane, wanted, left].map(alike), [false; 3]);
}

#[test]
fn a_real_discard_sharing_the_abort_block_stays() {
    let mut s = Shader::new(true);
    let entry = s.entry;
    let abort = discard_abort(&mut s);
    let m = &mut s.m;
    let [head, test, latch, merge] = std::array::from_fn(|_| m.new_block());
    let ty = m.int(32);
    let z = m.i32(0);
    let [three, nine] = [3, 9].map(|k| m.i32(k));
    m.terminate(entry, Term::Br(head));
    let w = m.phi(head, ty);
    let kill = m.cmp(head, pred::EQ, w, three);
    m.terminate(head, Term::CondBr(kill, abort, test));
    let c = m.cmp(test, pred::IUGE, w, nine);
    m.terminate(test, Term::CondBr(c, merge, latch));
    let (t, ok) = guard(m, latch, w, 128);
    m.terminate(latch, Term::CondBr(ok, head, abort));
    m.set_phi(w, vec![(z, entry), (t, latch)]);
    m.terminate(merge, Term::Ret);
    well_formed(m);

    assert!(m.join_loop_guards());
    well_formed(m);
    assert!(matches!(m.blocks[head].term, Some(Term::CondBr(k, a, b)) if k == kill && a == abort && b == test));
    let join = other_arm(m, latch, head);
    assert_ne!(join, abort);
    assert!(matches!(m.blocks[join].term, Some(Term::Br(to)) if to == merge));
    assert!(reached(m, abort));
    assert!(matches!(m.blocks[latch].term, Some(Term::CondBr(c, ..)) if c == ok));
    m.write();
}

#[test]
fn a_loop_with_no_other_way_out_keeps_its_abort() {
    let (mut m, entry) = base();
    let [head, abort] = std::array::from_fn(|_| m.new_block());
    let ty = m.int(32);
    let z = m.i32(0);
    m.terminate(entry, Term::Br(head));
    let w = m.phi(head, ty);
    let (t, ok) = guard(&mut m, head, w, 4096);
    m.terminate(head, Term::CondBr(ok, head, abort));
    m.set_phi(w, vec![(z, entry), (t, head)]);
    m.terminate(abort, Term::Ret);
    well_formed(&m);
    let blocks = m.blocks.len();

    assert!(!m.join_loop_guards());
    well_formed(&m);
    assert_eq!(m.blocks.len(), blocks);
    assert!(matches!(m.blocks[head].term, Some(Term::CondBr(c, s, a)) if c == ok && s == head && a == abort));
}

#[test]
fn an_unmarked_compare_keeps_its_abort() {
    let (mut m, entry) = base();
    let [head, test, latch, merge, abort] = std::array::from_fn(|_| m.new_block());
    let ty = m.int(32);
    let [z, one, nine, cap] = [0, 1, 9, 128].map(|k| m.i32(k));
    m.terminate(entry, Term::Br(head));
    let w = m.phi(head, ty);
    m.terminate(head, Term::Br(test));
    let c = m.cmp(test, pred::IUGE, w, nine);
    m.terminate(test, Term::CondBr(c, merge, latch));
    let next = m.bin(latch, Bin::Add, w, one);
    let ok = m.cmp(latch, pred::IULT, next, cap);
    m.terminate(latch, Term::CondBr(ok, head, abort));
    m.set_phi(w, vec![(z, entry), (next, latch)]);
    m.terminate(merge, Term::Ret);
    m.terminate(abort, Term::Ret);

    assert!(!m.join_loop_guards());
    assert!(matches!(m.blocks[latch].term, Some(Term::CondBr(k, s, a)) if k == ok && s == head && a == abort));
}

fn guarded_loop() -> (Module, usize, usize) {
    let (mut m, entry) = base();
    let i32t = m.int(32);
    let void = m.void();
    let fty = m.func_ty(void, vec![i32t, i32t, i32t]);
    m.ptr(fty);
    let store = m.function("dx.op.bufferStore.i32", fty, Some(Attr::NoUnwind), false);
    let [head, test, latch, merge, abort] = std::array::from_fn(|_| m.new_block());
    let [z, nine, op] = [0, 9, 69].map(|k| m.i32(k));
    m.terminate(entry, Term::Br(head));
    let w = m.phi(head, i32t);
    m.terminate(head, Term::Br(test));
    let c = m.cmp(test, pred::IUGE, w, nine);
    m.terminate(test, Term::CondBr(c, merge, latch));
    let (t, ok) = guard(&mut m, latch, w, 128);
    m.terminate(latch, Term::CondBr(ok, head, abort));
    m.set_phi(w, vec![(z, entry), (t, latch)]);
    m.call(merge, store, vec![op, w, w]);
    m.terminate(merge, Term::Ret);
    m.terminate(abort, Term::Ret);
    (m, latch, abort)
}

#[test]
fn the_switch_decides_whether_the_optimiser_joins() {
    for on in [false, true] {
        let (mut m, latch, abort) = guarded_loop();
        let was = TEST_LOOP_GUARD_JOIN.replace(Some(on));
        m.optimise(FOLD | DEAD);
        TEST_LOOP_GUARD_JOIN.set(was);
        assert_eq!(reached(&m, abort), !on, "switch {on}");
        assert!(matches!(m.blocks[latch].term, Some(Term::CondBr(..))), "switch {on}");
        well_formed(&m);
        m.write();
    }
}
