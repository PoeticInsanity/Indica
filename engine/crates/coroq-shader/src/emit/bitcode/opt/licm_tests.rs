use super::licm::{TEST_LICM_CBUF, licm_cbuf};
use super::{DEAD, LICM, LOADS, Op, REUSE, TEST_DERIVATIVES_PER_LANE};
use crate::emit::bitcode::{Attr, Bin, Cast, Module, Term, V, pred};
use crate::emit::shader::Shader;

struct Kit {
    m: Module,
    b: usize,
    reads: V,
    writes: V,
}

fn kit() -> Kit {
    let mut m = Module::default();
    let i32t = m.int(32);
    let void = m.void();
    let fty = m.func_ty(i32t, vec![i32t, i32t]);
    m.ptr(fty);
    let reads = m.function("dx.op.bufferLoad.i32", fty, Some(Attr::ReadOnly), false);
    let writes = m.function("dx.op.bufferStore.i32", fty, Some(Attr::NoUnwind), false);
    let main_ty = m.func_ty(void, vec![]);
    m.ptr(main_ty);
    m.function("main", main_ty, None, true);
    let b = m.new_block();
    Kit { m, b, reads, writes }
}

fn id(v: V) -> u32 {
    match v {
        V::Inst(i) => i,
        _ => panic!("expected an instruction, got {v:?}"),
    }
}

fn at_level<T>(level: u32, f: impl FnOnce() -> T) -> T {
    let was = TEST_LICM_CBUF.replace(Some(level));
    let r = f();
    TEST_LICM_CBUF.set(was);
    r
}

#[test]
fn pure_invariants_leave_through_a_split_entry_and_traps_stay() {
    let mut k = kit();
    let i32t = k.m.int(32);
    let fty = k.m.func_ty(i32t, vec![i32t, i32t]);
    let inp = k.m.function("dx.op.loadInput.i32", fty, Some(Attr::ReadNone), false);
    let cb = k.m.function("dx.op.cbufferLoadLegacy.i32", fty, Some(Attr::ReadOnly), false);
    let wave = k.m.function("dx.op.waveReadLaneFirst.i32", fty, Some(Attr::NoUnwind), false);
    let (k0, k1, k3, k7, km1) = (k.m.i32(0), k.m.i32(1), k.m.i32(3), k.m.i32(7), k.m.i32(u32::MAX));
    let n = k.m.call(k.b, inp, vec![k0, k0]);
    let a = k.m.call(k.b, inp, vec![k1, k0]);
    let d = k.m.call(k.b, inp, vec![k1, k1]);
    let enter = k.m.cmp(k.b, pred::IUGT, n, k0);
    let (head, exit) = (k.m.new_block(), k.m.new_block());
    k.m.terminate(k.b, Term::CondBr(enter, head, exit));
    let idx = k.m.phi(head, i32t);
    let acc = k.m.phi(head, i32t);
    let inv1 = k.m.bin(head, Bin::Mul, a, k3);
    let inv2 = k.m.bin(head, Bin::Add, inv1, k7);
    let inv_div = k.m.bin(head, Bin::UDiv, inv2, k3);
    let inv_cb = k.m.call(head, cb, vec![k0, k1]);
    let any_udiv = k.m.bin(head, Bin::UDiv, a, d);
    let sdiv_m1 = k.m.bin(head, Bin::SDiv, a, km1);
    let read = k.m.call(head, k.reads, vec![k0, k1]);
    let lane = k.m.call(head, wave, vec![a, k1]);
    let t0 = k.m.bin(head, Bin::Add, acc, inv_div);
    let t1 = k.m.bin(head, Bin::Add, t0, inv_cb);
    let t2 = k.m.bin(head, Bin::Add, t1, read);
    let t3 = k.m.bin(head, Bin::Add, t2, lane);
    let t4 = k.m.bin(head, Bin::Xor, t3, any_udiv);
    let next_acc = k.m.bin(head, Bin::Xor, t4, sdiv_m1);
    let next_idx = k.m.bin(head, Bin::Add, idx, k1);
    let more = k.m.cmp(head, pred::IULT, next_idx, n);
    k.m.terminate(head, Term::CondBr(more, head, exit));
    k.m.set_phi(idx, vec![(k0, k.b), (next_idx, head)]);
    k.m.set_phi(acc, vec![(k0, k.b), (next_acc, head)]);
    let last = k.m.phi(exit, i32t);
    k.m.set_phi(last, vec![(k0, k.b), (next_acc, head)]);
    k.m.call(exit, k.writes, vec![k0, last]);
    k.m.terminate(exit, Term::Ret);
    let (mut m, entry) = (k.m, k.b);
    m.optimise(LICM);
    let Some(Term::CondBr(_, pre, _)) = m.blocks[entry].term else {
        panic!("the entry keeps its branch");
    };
    assert_ne!(pre, head, "a conditional entry gets a block of its own");
    assert!(matches!(m.blocks[pre].term, Some(Term::Br(h)) if h == head));
    for v in [inv1, inv2, inv_div, inv_cb] {
        assert!(m.blocks[pre].body.contains(&id(v)), "{v:?} leaves the loop");
        assert!(!m.blocks[head].body.contains(&id(v)));
    }
    for v in [any_udiv, sdiv_m1, read, lane] {
        assert!(m.blocks[head].body.contains(&id(v)), "{v:?} stays");
        assert!(!m.blocks[pre].body.contains(&id(v)));
    }
    for &p in &m.blocks[head].phis {
        let Op::Phi(incoming) = &m.insts[p as usize].op else { panic!("a join") };
        assert!(incoming.iter().any(|&(_, from)| from == pre));
        assert!(!incoming.iter().any(|&(_, from)| from == entry));
    }
    m.write();
}

#[test]
fn a_value_invariant_in_both_loops_leaves_both() {
    let mut k = kit();
    let i32t = k.m.int(32);
    let (k0, k1, k4) = (k.m.i32(0), k.m.i32(1), k.m.i32(4));
    let x = k.m.call(k.b, k.reads, vec![k0, k1]);
    let (outer, inner, latch, exit) = (k.m.new_block(), k.m.new_block(), k.m.new_block(), k.m.new_block());
    k.m.terminate(k.b, Term::Br(outer));
    let oi = k.m.phi(outer, i32t);
    k.m.terminate(outer, Term::Br(inner));
    let ii = k.m.phi(inner, i32t);
    let both = k.m.bin(inner, Bin::Add, x, k4);
    let used = k.m.bin(inner, Bin::Add, both, ii);
    k.m.call(inner, k.writes, vec![ii, used]);
    let next_ii = k.m.bin(inner, Bin::Add, ii, k1);
    let inner_more = k.m.cmp(inner, pred::IULT, next_ii, k4);
    k.m.terminate(inner, Term::CondBr(inner_more, inner, latch));
    k.m.set_phi(ii, vec![(k0, outer), (next_ii, inner)]);
    let next_oi = k.m.bin(latch, Bin::Add, oi, k1);
    let outer_more = k.m.cmp(latch, pred::IULT, next_oi, k4);
    k.m.terminate(latch, Term::CondBr(outer_more, outer, exit));
    k.m.set_phi(oi, vec![(k0, k.b), (next_oi, latch)]);
    k.m.terminate(exit, Term::Ret);
    k.m.optimise(LICM);
    assert!(k.m.blocks[k.b].body.contains(&id(both)), "out of both loops");
    assert!(!k.m.blocks[outer].body.contains(&id(both)));
    assert!(!k.m.blocks[inner].body.contains(&id(both)));
    k.m.write();
}

fn guarded_row_loop() -> (Module, usize, V, V) {
    let mut k = kit();
    let (i32t, i1t) = (k.m.int(32), k.m.int(1));
    let hty = k.m.func_ty(i32t, vec![i32t, i32t, i1t, i1t]);
    k.m.ptr(hty);
    let fty = k.m.func_ty(i32t, vec![i32t, i32t, i32t]);
    k.m.ptr(fty);
    let heap = k.m.function("dx.op.createHandleFromHeap", hty, Some(Attr::ReadNone), false);
    let cb = k.m.function("dx.op.cbufferLoadLegacy.i32", fty, Some(Attr::ReadOnly), false);
    let (k0, k1, k3, k4, k59, k218) = (k.m.i32(0), k.m.i32(1), k.m.i32(3), k.m.i32(4), k.m.i32(59), k.m.i32(218));
    let no = k.m.bool(false);
    let cond_val = k.m.call(k.b, k.reads, vec![k1, k0]);
    let handle = k.m.call(k.b, heap, vec![k218, k0, no, no]);
    let (head, guarded, latch, exit) = (k.m.new_block(), k.m.new_block(), k.m.new_block(), k.m.new_block());
    k.m.terminate(k.b, Term::Br(head));
    let idx = k.m.phi(head, i32t);
    let has = k.m.cmp(head, pred::NE, cond_val, k0);
    k.m.terminate(head, Term::CondBr(has, guarded, latch));
    let row = k.m.call(guarded, cb, vec![k59, handle, k3]);
    let moving = k.m.call(guarded, cb, vec![k59, handle, idx]);
    let sum = k.m.bin(guarded, Bin::Add, row, moving);
    k.m.call(guarded, k.writes, vec![idx, sum]);
    k.m.terminate(guarded, Term::Br(latch));
    let next = k.m.bin(latch, Bin::Add, idx, k1);
    let more = k.m.cmp(latch, pred::IULT, next, k4);
    k.m.terminate(latch, Term::CondBr(more, head, exit));
    k.m.set_phi(idx, vec![(k0, k.b), (next, latch)]);
    k.m.terminate(exit, Term::Ret);
    (k.m, guarded, row, moving)
}

#[test]
fn a_constant_row_leaves_a_loop_from_a_conditional_block() {
    let (mut m, guarded, row, moving) = guarded_row_loop();
    m.optimise(LICM);
    assert!(licm_cbuf() >= 1, "the default moves constant rows");
    assert!(!m.blocks[guarded].body.contains(&id(row)), "the constant row leaves the loop");
    assert!(m.blocks[guarded].body.contains(&id(moving)), "a row at the loop's index stays");
}

#[test]
fn level_0_keeps_rows_in_their_conditional_block() {
    let (mut m, guarded, row, _) = guarded_row_loop();
    at_level(0, || m.optimise(LICM));
    assert!(m.blocks[guarded].body.contains(&id(row)));
}

#[test]
fn a_row_under_a_test_of_the_slot_tables_stays() {
    let mut s = crate::emit::shader::Shader::new(false);
    let i32t = s.t.i32;
    let entry = s.entry;
    let (k0, k1, k3, k4) = (s.m.i32(0), s.m.i32(1), s.m.i32(3), s.m.i32(4));
    let strides = s.root_srv_handle(crate::emit::shader::SLOT_STRIDES);
    let (iu, mask, align) = (s.m.undef(i32t), s.m.i8(1), s.m.i32(4));
    let res = s.t.res_ret;
    let word = s.op(entry, "rawBufferLoad.f32", Attr::ReadOnly, res, 139, &[strides, k0, iu, mask, align]);
    let word = s.m.extract(entry, word, 0);
    let stride = s.m.cast(entry, Cast::Bitcast, word, i32t);
    let view = s.heap_handle(entry, k0, false, false, (13, 0x1_0000));
    let (head, guarded, latch, exit) = [(); 4].map(|_| s.m.new_block());
    s.m.terminate(entry, Term::Br(head));
    let idx = s.m.phi(head, i32t);
    let constant = s.m.cmp(head, pred::EQ, stride, k0);
    s.m.terminate(head, Term::CondBr(constant, guarded, latch));
    let cbuf = s.t.cbuf_ret;
    let row = s.op(guarded, "cbufferLoadLegacy.i32", Attr::ReadOnly, cbuf, 59, &[view, k3]);
    let x = s.m.extract(guarded, row, 0);
    let out = s.heap_handle(guarded, k1, false, false, (11 | 0x1000, 0));
    let void = s.t.void;
    s.op(guarded, "rawBufferStore.i32", Attr::NoUnwind, void, 140, &[out, idx, iu, x, iu, iu, iu, mask, align]);
    s.m.terminate(guarded, Term::Br(latch));
    let next = s.m.bin(latch, Bin::Add, idx, k1);
    let more = s.m.cmp(latch, pred::IULT, next, k4);
    s.m.terminate(latch, Term::CondBr(more, head, exit));
    s.m.set_phi(idx, vec![(k0, entry), (next, latch)]);
    s.m.terminate(exit, Term::Ret);
    s.m.optimise(LICM);
    assert!(s.m.blocks[guarded].body.contains(&id(row)), "the row the slot's kind guards stays");
}

#[test]
fn resources_made_in_a_conditional_block_stay_and_its_math_leaves() {
    let mut k = kit();
    let (i32t, i1t, f32t) = (k.m.int(32), k.m.int(1), k.m.float());
    let hty = k.m.func_ty(i32t, vec![i32t, i32t, i1t, i1t]);
    let aty = k.m.func_ty(i32t, vec![i32t, i32t, i32t]);
    let fty = k.m.func_ty(i32t, vec![i32t, i32t]);
    let uty = k.m.func_ty(f32t, vec![i32t, f32t]);
    for ty in [hty, aty, uty] {
        k.m.ptr(ty);
    }
    let heap = k.m.function("dx.op.createHandleFromHeap", hty, Some(Attr::ReadNone), false);
    let ann = k.m.function("dx.op.annotateHandle", aty, Some(Attr::ReadNone), false);
    let cb = k.m.function("dx.op.cbufferLoadLegacy.i32", fty, Some(Attr::ReadOnly), false);
    let dims = k.m.function("dx.op.getDimensions", fty, Some(Attr::ReadOnly), false);
    let unary = k.m.function("dx.op.unary.f32", uty, Some(Attr::ReadNone), false);
    let (k0, k1, k4, k13, k59, k72, k216, k218) =
        (k.m.i32(0), k.m.i32(1), k.m.i32(4), k.m.i32(13), k.m.i32(59), k.m.i32(72), k.m.i32(216), k.m.i32(218));
    let (yes, no) = (k.m.bool(true), k.m.bool(false));
    let slot = k.m.call(k.b, k.reads, vec![k0, k0]);
    let cond_val = k.m.call(k.b, k.reads, vec![k1, k0]);
    let xf = k.m.cast(k.b, Cast::Bitcast, slot, f32t);
    let (head, guarded, latch, exit) = (k.m.new_block(), k.m.new_block(), k.m.new_block(), k.m.new_block());
    k.m.terminate(k.b, Term::Br(head));
    let idx = k.m.phi(head, i32t);
    let has = k.m.cmp(head, pred::NE, cond_val, k0);
    k.m.terminate(head, Term::CondBr(has, guarded, latch));
    let h_lanes = k.m.call(guarded, heap, vec![k218, slot, no, yes]);
    let h_const = k.m.call(guarded, heap, vec![k218, k0, no, no]);
    let h_ann = k.m.call(guarded, ann, vec![k216, h_lanes, k0]);
    let cb_v = k.m.call(guarded, cb, vec![k59, h_ann]);
    let dim_v = k.m.call(guarded, dims, vec![k72, h_const]);
    let sin = k.m.call(guarded, unary, vec![k13, xf]);
    let sin_i = k.m.cast(guarded, Cast::Bitcast, sin, i32t);
    let sum = k.m.bin(guarded, Bin::Add, cb_v, dim_v);
    let sum2 = k.m.bin(guarded, Bin::Add, sum, sin_i);
    k.m.call(guarded, k.writes, vec![idx, sum2]);
    k.m.terminate(guarded, Term::Br(latch));
    let next = k.m.bin(latch, Bin::Add, idx, k1);
    let more = k.m.cmp(latch, pred::IULT, next, k4);
    k.m.terminate(latch, Term::CondBr(more, head, exit));
    k.m.set_phi(idx, vec![(k0, k.b), (next, latch)]);
    k.m.terminate(exit, Term::Ret);
    k.m.optimise(LICM);
    for v in [h_lanes, h_const, h_ann, cb_v, dim_v] {
        assert!(k.m.blocks[guarded].body.contains(&id(v)), "{v:?} stays where it is guarded");
        assert!(!k.m.blocks[k.b].body.contains(&id(v)));
    }
    assert!(k.m.blocks[k.b].body.contains(&id(sin)), "math in the guarded block leaves");
    k.m.write();
}

fn unary_loop(code: u32) -> (Shader, usize, usize, [V; 4]) {
    let mut s = Shader::new(true);
    let (i32t, f32t, cbuf) = (s.t.i32, s.t.f32, s.t.cbuf_ret);
    let pre = s.entry;
    let (head, exit) = (s.m.new_block(), s.m.new_block());
    let (k0, k1, k4) = (s.m.i32(0), s.m.i32(1), s.m.i32(4));
    let h = s.root_cbv_handle(0);
    let row = s.op(pre, "cbufferLoadLegacy.i32", Attr::ReadOnly, cbuf, 59, &[h, k0]);
    let word = s.m.extract(pre, row, 0);
    let x = s.m.cast(pre, Cast::Bitcast, word, f32t);
    s.m.terminate(pre, Term::Br(head));
    let i = s.m.phi(head, i32t);
    let ops = [code, 6, 82, 87].map(|op| s.op(head, "unary.f32", Attr::ReadNone, f32t, op, &[x]));
    let low = s.m.bin(head, Bin::Add, ops[0], ops[1]);
    let high = s.m.bin(head, Bin::Add, ops[2], ops[3]);
    let sum = s.m.bin(head, Bin::Add, low, high);
    let next = s.m.bin(head, Bin::Add, i, k1);
    s.m.set_phi(i, vec![(k0, pre), (next, head)]);
    let done = s.m.cmp(head, pred::EQ, next, k4);
    s.m.terminate(head, Term::CondBr(done, exit, head));
    let out = s.m.global("out", f32t, 3);
    s.m.store(exit, out, sum);
    s.m.terminate(exit, Term::Ret);
    (s, pre, head, ops)
}

#[test]
fn derivatives_stay_in_their_loop_and_other_unary_ops_leave() {
    for code in 83..=86 {
        let (mut s, pre, head, [deriv, abs, below, above]) = unary_loop(code);
        s.m.optimise(LICM);
        assert!(s.m.blocks[head].body.contains(&id(deriv)), "derivative {code} stays in the loop");
        assert!(!s.m.blocks[pre].body.contains(&id(deriv)));
        for v in [abs, below, above] {
            assert!(s.m.blocks[pre].body.contains(&id(v)), "{v:?} leaves the loop");
        }
    }
    let was = TEST_DERIVATIVES_PER_LANE.replace(Some(false));
    let (mut s, pre, _, [deriv, ..]) = unary_loop(83);
    s.m.optimise(LICM);
    TEST_DERIVATIVES_PER_LANE.set(was);
    assert!(s.m.blocks[pre].body.contains(&id(deriv)), "COROQ_DERIVATIVES_PER_LANE=0 moves it as before");
}

#[test]
fn derivatives_are_not_merged_across_a_discard_nor_taken_as_uniform() {
    let mut s = Shader::new(true);
    let (f32t, cbuf, void) = (s.t.f32, s.t.cbuf_ret, s.t.void);
    let b = s.entry;
    let k0 = s.m.i32(0);
    let h = s.root_cbv_handle(0);
    let row = s.op(b, "cbufferLoadLegacy.i32", Attr::ReadOnly, cbuf, 59, &[h, k0]);
    let word = s.m.extract(b, row, 0);
    let x = s.m.cast(b, Cast::Bitcast, word, f32t);
    let d1 = s.op(b, "unary.f32", Attr::ReadNone, f32t, 83, &[x]);
    let a1 = s.op(b, "unary.f32", Attr::ReadNone, f32t, 6, &[x]);
    let zero = s.m.f32(0);
    let cond = s.m.cmp(b, pred::OGT, x, zero);
    s.op(b, "discard", Attr::NoUnwind, void, 82, &[cond]);
    let d2 = s.op(b, "unary.f32", Attr::ReadNone, f32t, 83, &[x]);
    let a2 = s.op(b, "unary.f32", Attr::ReadNone, f32t, 6, &[x]);
    let ds = s.m.bin(b, Bin::Add, d1, d2);
    let abs = s.m.bin(b, Bin::Add, a1, a2);
    let total = s.m.bin(b, Bin::Add, ds, abs);
    let out = s.m.global("out", f32t, 3);
    s.m.store(b, out, total);
    s.m.terminate(b, Term::Ret);
    let uni = s.m.wave_uniform_set();
    assert!(!uni[id(d1) as usize], "a derivative is not wave-uniform");
    assert!(uni[id(a1) as usize], "the absolute value of a constant is");
    s.m.optimise(DEAD | REUSE | LOADS);
    let count = |m: &Module, code: i64| {
        m.blocks[b]
            .body
            .iter()
            .filter(|&&i| {
                matches!(&m.insts[i as usize].op, Op::Call(f, args)
                    if m.funcs[*f as usize].name == "dx.op.unary.f32"
                        && args.first().and_then(|&v| m.int_value(v)) == Some(code))
            })
            .count()
    };
    assert_eq!(count(&s.m, 83), 2, "a derivative is not merged across a discard");
    assert_eq!(count(&s.m, 6), 1, "the absolute value is");
}
