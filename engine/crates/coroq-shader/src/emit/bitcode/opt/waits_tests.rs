// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::waits::{Fewer, Trade, Waits, fewer_waits_on, with_needed_waits};
use crate::emit::bitcode::interp::groups;
use crate::emit::bitcode::{Attr, Bin, Module, Rmw, Term, V, pred};
use crate::emit::by_hash::enter_hash;
use crate::emit::tried::{FEWER_WAITS, trying};

const HALF: u32 = 32;

struct Sketch {
    m: Module,
    lds: V,
    flat: V,
    lane: V,
    own: V,
    pair: V,
    dwords: u32,
    waits: Waits,
}

impl Sketch {
    fn blank(title: u32, dwords: u32) -> Sketch {
        let mut m = Module::default();
        let (void, i32t) = (m.void(), m.int(32));
        let main = m.func_ty(void, vec![]);
        m.ptr(main);
        m.function("main", main, None, true);
        m.new_block();
        let arr = m.array(dwords, i32t);
        let lds = m.global("lds", arr, 3);
        let none = V::Const(0);
        let waits = Waits { threads: [64, 1, 1], lanes: HALF, title, most: 8192, ..Default::default() };
        let mut s = Sketch { m, lds, flat: none, lane: none, own: none, pair: none, dwords, waits };
        s.flat = s.op(0, "flattenedThreadIdInGroup.i32", Attr::ReadNone, 96, &[]);
        s
    }

    fn new(title: u32) -> Sketch {
        Sketch::wide(title, [64, 1, 1])
    }

    fn wide(title: u32, threads: [u32; 3]) -> Sketch {
        let mut s = Sketch::blank(title, title + 2 * console_waves(threads));
        s.waits.threads = threads;
        let first = s.first(0, s.flat);
        let not31 = s.m.i32(!31);
        let base = s.m.bin(0, Bin::And, first, not31);
        s.with_base(base)
    }

    fn counted(title: u32) -> Sketch {
        let mut s = Sketch::blank(title, title + 3);
        s.waits.ticket = Some(title + 2);
        let (zero, k32, slot) = (s.m.i32(0), s.m.i32(32), s.m.i32(title + 2));
        s.store(0, slot, zero);
        s.wait(0, true);
        let lane = s.op(0, "waveGetLaneIndex", Attr::ReadOnly, 111, &[]);
        let first = s.m.cmp(0, pred::EQ, lane, zero);
        let add = s.m.select(0, first, k32, zero);
        let p = s.m.element(0, s.lds, slot);
        let old = s.m.atomic(0, Rmw::Add, p, add);
        let base = s.first(0, old);
        s.with_base(base)
    }

    fn with_base(mut self, base: V) -> Sketch {
        let lane = self.op(0, "waveGetLaneIndex", Attr::ReadOnly, 111, &[]);
        self.lane = self.m.bin(0, Bin::Add, base, lane);
        let [one, five, six, k63] = [1, 5, 6, 63].map(|k| self.m.i32(k));
        self.pair = self.m.i32(self.waits.title);
        if console_waves(self.waits.threads) > 1 {
            let wave = self.m.bin(0, Bin::LShr, self.lane, six);
            let twice = self.m.bin(0, Bin::Shl, wave, one);
            self.pair = self.m.bin(0, Bin::Add, self.pair, twice);
        }
        let within = self.m.bin(0, Bin::And, self.lane, k63);
        let half = self.m.bin(0, Bin::LShr, within, five);
        self.own = self.m.bin(0, Bin::Add, self.pair, half);
        self
    }

    fn first(&mut self, block: usize, x: V) -> V {
        self.op(block, "waveReadLaneFirst.i32", Attr::NoUnwind, 118, &[x])
    }

    fn outside(&mut self, block: usize) -> V {
        self.op(block, "sampleIndex.i32", Attr::ReadNone, 90, &[])
    }

    fn op(&mut self, block: usize, name: &str, attr: Attr, code: u32, args: &[V]) -> V {
        let i32t = self.m.int(32);
        let mut params = vec![i32t];
        params.extend(args.iter().map(|&a| self.m.type_of(a)));
        let ty = self.m.func_ty(i32t, params);
        self.m.ptr(ty);
        let f = self.m.function(&format!("dx.op.{name}"), ty, Some(attr), false);
        let mut all = vec![self.m.i32(code)];
        all.extend(args);
        self.m.call(block, f, all)
    }

    fn wait(&mut self, block: usize, ours: bool) {
        let (void, i32t) = (self.m.void(), self.m.int(32));
        let ty = self.m.func_ty(void, vec![i32t, i32t]);
        self.m.ptr(ty);
        let f = self.m.function("dx.op.barrier", ty, Some(Attr::NoDuplicate), false);
        let args = vec![self.m.i32(80), self.m.i32(9)];
        self.m.call(block, f, args);
        if ours {
            self.waits.ours.push(self.m.newest());
        }
    }

    fn store(&mut self, block: usize, index: V, x: V) -> u32 {
        let p = self.m.element(block, self.lds, index);
        self.m.store(block, p, x);
        self.m.newest()
    }

    fn load(&mut self, block: usize, index: V) -> V {
        let p = self.m.element(block, self.lds, index);
        self.m.load(block, p)
    }

    fn title_place(&mut self, block: usize, index: V) -> V {
        let place = self.m.element(block, self.lds, index);
        self.waits.title_places.push(number(place));
        place
    }

    fn trade(&mut self, block: usize, mine: V) -> V {
        let mine = self.first(block, mine);
        let stored = self.store(block, self.own, mine);
        self.wait(block, true);
        let one = self.m.i32(1);
        let next = self.m.bin(block, Bin::Add, self.pair, one);
        let (lo, hi) = (self.load(block, self.pair), self.load(block, next));
        self.wait(block, true);
        let (first, cells) = (self.waits.title, 2 * console_waves(self.waits.threads));
        self.waits.trades.push(Trade { stores: vec![stored], loads: vec![number(lo), number(hi)], first, cells });
        self.m.bin(block, Bin::Or, lo, hi)
    }

    fn write(&mut self, block: usize, x: V) {
        let (void, i32t) = (self.m.void(), self.m.int(32));
        let ty = self.m.func_ty(void, vec![i32t, i32t]);
        self.m.ptr(ty);
        let f = self.m.function("dx.op.rawBufferStore.i32", ty, Some(Attr::NoUnwind), false);
        let args = vec![self.m.i32(140), x];
        self.m.call(block, f, args);
    }

    fn picture(&mut self, word: u32) -> V {
        let i32t = self.m.int(32);
        let props = self.m.named_struct("dx.types.ResourceProperties", vec![i32t, i32t]);
        let [word, most, written, floats] = [word, 606_782, 0x1002, 0x409].map(|k| self.m.i32(k));
        let props = self.m.aggregate(props, &[written, floats]);
        let slot = self.op(0, "binary.i32", Attr::ReadNone, 40, &[word, most]);
        let no = self.m.bool(false);
        let view = self.op(0, "createHandleFromHeap", Attr::ReadNone, 218, &[slot, no, no]);
        self.op(0, "annotateHandle", Attr::ReadNone, 216, &[view, props])
    }

    fn texel(&mut self, view: V, x: V) -> V {
        let i32t = self.m.int(32);
        let (zero, none) = (self.m.i32(0), self.m.undef(i32t));
        self.op(0, "textureLoad.i32", Attr::ReadOnly, 66, &[view, none, x, zero, none, none, none, none])
    }

    fn paint(&mut self, view: V, x: V, value: V) {
        let (void, i32t) = (self.m.void(), self.m.int(32));
        let (code, zero, none) = (self.m.i32(67), self.m.i32(0), self.m.undef(i32t));
        let args = vec![code, view, x, zero, none, value, value, value, value, code];
        let ty = self.m.func_ty(void, vec![i32t; args.len()]);
        self.m.ptr(ty);
        let f = self.m.function("dx.op.textureStore.i32", ty, Some(Attr::NoUnwind), false);
        self.m.call(0, f, args);
    }

    fn fewer(&mut self) -> Option<Fewer> {
        self.m.terminate(self.m.blocks.len() - 1, Term::Ret);
        let waits = self.waits.clone();
        let every = self.m.clone();
        let found = self.m.fewer_waits(&waits, self.dwords);
        assert_eq!(parted(&every, &self.m, waits.threads), None);
        found
    }

    fn left(&mut self) -> usize {
        let all = self.waits.ours.len();
        self.fewer().map_or(all, |f| f.after)
    }
}

fn console_waves(threads: [u32; 3]) -> u32 {
    threads.iter().product::<u32>().div_ceil(64)
}

fn parted(every: &Module, fewer: &Module, threads: [u32; 3]) -> Option<(u64, String)> {
    groups::compared_as(every, fewer, threads, Some(HALF), 8, 8).differs
}

fn number(v: V) -> u32 {
    if let V::Inst(i) = v { i } else { u32::MAX }
}

fn counts(f: Option<Fewer>) -> Option<(usize, usize, usize)> {
    f.map(|f| (f.before, f.after, f.joined))
}

#[test]
fn two_words_that_do_not_wait_for_each_other_share_one_wait() {
    let mut s = Sketch::new(0);
    let (a, b) = (s.lane, s.m.bin(0, Bin::Xor, s.lane, s.flat));
    let x = s.trade(0, a);
    let y = s.trade(0, b);
    let both = s.m.bin(0, Bin::Add, x, y);
    s.write(0, both);
    let found = s.fewer();
    assert_eq!(counts(found), Some((4, 1, 1)));
    assert_eq!(found.map(|f| f.dwords), Some(4));
}

#[test]
fn a_word_made_from_the_first_answer_keeps_its_own_wait() {
    let mut s = Sketch::new(0);
    let x = s.trade(0, s.lane);
    let y = s.trade(0, x);
    s.write(0, y);
    assert_eq!(counts(s.fewer()), Some((4, 2, 0)));
}

#[test]
fn a_word_nobody_reads_asks_for_no_wait() {
    let mut s = Sketch::new(0);
    let x = s.trade(0, s.lane);
    s.write(0, x);
    let unread = s.store(0, s.own, x);
    s.wait(0, true);
    s.waits.trades.push(Trade { stores: vec![unread], loads: vec![], first: 0, cells: 2 });
    assert_eq!(counts(s.fewer()), Some((3, 1, 0)));
}

fn turning(words: usize) -> Option<(usize, usize, usize)> {
    let mut s = Sketch::new(0);
    let (head, body, out) = (s.m.new_block(), s.m.new_block(), s.m.new_block());
    let i32t = s.m.int(32);
    let zero = s.m.i32(0);
    s.m.terminate(0, Term::Br(head));
    let n = s.m.phi(head, i32t);
    s.m.terminate(head, Term::Br(body));
    let mut x = s.m.bin(body, Bin::Add, n, s.lane);
    for _ in 0..words {
        x = s.trade(body, x);
    }
    let last = s.m.cmp(body, pred::NE, x, zero);
    s.m.terminate(body, Term::CondBr(last, head, out));
    s.m.set_phi(n, vec![(zero, 0), (x, body)]);
    s.write(out, x);
    counts(s.fewer())
}

#[test]
fn a_loop_with_one_word_a_turn_keeps_both_waits() {
    assert_eq!(turning(1), None);
}

#[test]
fn a_loop_with_two_words_a_turn_waits_once_for_each() {
    assert_eq!(turning(2), Some((4, 2, 0)));
    assert_eq!(turning(3), Some((6, 3, 0)));
}

#[test]
fn group_memory_of_the_title_waits_only_where_two_threads_may_meet() {
    for (by_lane, apart, left) in [(true, 0, 0), (true, 1, 1), (false, 0, 1)] {
        let mut s = Sketch::new(128);
        let x = s.lane;
        let mine = s.title_place(0, x);
        s.m.store(0, mine, x);
        s.wait(0, true);
        let k = s.m.i32(apart);
        let from = if by_lane { s.lane } else { s.flat };
        let next = s.m.bin(0, Bin::Add, from, k);
        let p = s.title_place(0, next);
        let y = s.m.load(0, p);
        s.write(0, y);
        assert_eq!(s.left(), left, "apart by {apart}, {by_lane}");
    }
}

#[test]
fn a_place_nobody_knows_waits_for_the_title_and_not_for_an_exchange() {
    for (noted, written, left) in [(true, false, 1), (true, true, 2), (false, false, 2)] {
        let mut s = Sketch::new(128);
        let x = s.trade(0, s.lane);
        let k = s.m.i32(127);
        let index = s.m.bin(0, Bin::And, x, k);
        let place = if noted { s.title_place(0, index) } else { s.m.element(0, s.lds, index) };
        if written {
            s.m.store(0, place, x);
            s.wait(0, true);
        }
        let y = s.m.load(0, place);
        let again = s.trade(0, y);
        s.write(0, again);
        let trades = if noted { 1 } else { 2 };
        assert_eq!(s.left(), left + trades, "{noted} {written}");
    }
}

#[test]
fn a_wait_of_the_title_stays_and_serves_the_exchanges() {
    let mut s = Sketch::new(128);
    let x = s.lane;
    let k = s.m.i32(3);
    s.store(0, k, x);
    s.wait(0, false);
    s.wait(0, true);
    let y = s.load(0, k);
    s.write(0, y);
    assert_eq!(counts(s.fewer()), Some((1, 0, 0)));
}

#[test]
fn memory_the_threads_share_outside_the_group_keeps_its_wait() {
    let mut s = Sketch::new(0);
    let x = s.trade(0, s.lane);
    s.write(0, x);
    s.wait(0, true);
    s.write(0, x);
    assert_eq!(s.left(), 2);
}

#[test]
fn only_a_group_of_several_waves_changes() {
    for (threads, lanes, changes) in [([64, 1, 1], 32, true), ([8, 8, 1], 32, true), ([128, 1, 1], 32, true), ([32, 1, 1], 32, false)] {
        let mut s = Sketch::wide(0, threads);
        s.waits.lanes = lanes;
        let x = s.trade(0, s.lane);
        s.write(0, x);
        assert_eq!(s.fewer().is_some(), changes, "{threads:?}");
    }
}

#[test]
fn the_number_of_the_waves_waits_for_its_zero() {
    let mut s = Sketch::counted(1);
    let x = s.trade(0, s.lane);
    s.write(0, x);
    assert_eq!(counts(s.fewer()), Some((3, 2, 0)));
}

#[test]
fn a_lane_read_that_differs_between_the_lanes_is_not_a_known_place() {
    for (mask, left) in [(!31, 0), (u32::MAX, 1)] {
        let mut s = Sketch::new(128);
        let next = s.m.new_block();
        s.m.terminate(0, Term::Br(next));
        let (first, mask, lane) = (s.first(next, s.flat), s.m.i32(mask), s.op(next, "waveGetLaneIndex", Attr::ReadOnly, 111, &[]));
        let base = s.m.bin(next, Bin::And, first, mask);
        let mine = s.m.bin(next, Bin::Add, base, lane);
        let p = s.title_place(next, mine);
        s.m.store(next, p, mine);
        s.wait(next, true);
        let y = s.m.load(next, p);
        s.write(next, y);
        assert_eq!(s.left(), left);
    }
}

#[test]
fn a_run_of_the_whole_group_sees_a_wait_that_is_missing() {
    for (gone, seen) in [(0, true), (1, true), (2, true), (3, false)] {
        let mut s = Sketch::new(0);
        let x = s.trade(0, s.lane);
        let y = s.trade(0, x);
        s.write(0, y);
        s.m.terminate(0, Term::Ret);
        let every = s.m.clone();
        let wait = s.waits.ours[gone];
        s.m.blocks[0].body.retain(|&i| i != wait);
        assert_eq!(parted(&every, &s.m, [64, 1, 1]).is_some(), seen, "wait {gone}");
    }
}

#[test]
fn a_group_played_with_narrower_waves_tells_who_reads_the_width() {
    for (by_lane, same) in [(false, true), (true, false)] {
        let mut s = Sketch::blank(0, 1);
        let (seven, lane) = (s.m.i32(7), s.op(0, "waveGetLaneIndex", Attr::ReadOnly, 111, &[]));
        let shared = s.first(0, seven);
        let x = s.m.bin(0, Bin::Mul, if by_lane { lane } else { s.flat }, shared);
        s.write(0, x);
        s.m.terminate(0, Term::Ret);
        assert_eq!(groups::widths_as(&s.m, &s.m, [[64, 1, 1]; 2], HALF, 4).differs.is_none(), same, "{by_lane}");
        assert_eq!(s.m.names_a_lane(), by_lane);
    }
}

#[test]
fn a_picture_read_where_the_thread_itself_writes_leaves_the_width_free() {
    for (reads, writes, beside, met) in [(0, 0, false, false), (4, 0, true, true), (4, 4, false, true)] {
        let mut s = Sketch::blank(0, 1);
        let four = s.m.i32(4);
        let quarter = s.m.bin(0, Bin::LShr, s.flat, four);
        let at = [reads, writes].map(|k| if k == 0 { s.flat } else { quarter });
        let (view, one) = (s.picture(9), s.m.i32(1));
        let old = s.texel(view, at[0]);
        let new = s.m.bin(0, Bin::Add, old, s.flat);
        let more = s.m.bin(0, Bin::Or, new, one);
        s.paint(view, at[1], more);
        s.m.terminate(0, Term::Ret);
        assert_eq!(s.m.reads_what_others_write(), beside, "reads {reads}, writes {writes}");
        let found = groups::widths_as(&s.m, &s.m, [[64, 1, 1]; 2], HALF, 4).differs;
        assert_eq!(found.is_some(), met, "reads {reads}, writes {writes}: {found:?}");
    }
}

#[test]
fn views_past_the_end_of_the_lists_are_told_apart_by_their_words() {
    for (read, met) in [(0x0700_0000, true), (0x0700_0001, false)] {
        let mut s = Sketch::blank(0, 1);
        let [four, one] = [4, 1].map(|k| s.m.i32(k));
        let quarter = s.m.bin(0, Bin::LShr, s.flat, four);
        let [from, to] = [read, 0x0700_0000].map(|word| s.picture(word));
        let old = s.texel(from, quarter);
        let new = s.m.bin(0, Bin::Add, old, s.flat);
        let more = s.m.bin(0, Bin::Or, new, one);
        s.paint(to, s.flat, more);
        s.m.terminate(0, Term::Ret);
        let found = groups::widths_as(&s.m, &s.m, [[64, 1, 1]; 2], HALF, 4).differs;
        assert_eq!(found.is_some(), met, "{read:#x}: {found:?}");
    }
}

#[test]
fn a_group_of_several_console_waves_waits_no_more_than_one() {
    for threads in [[96, 1, 1], [128, 1, 1], [16, 16, 1], [32, 32, 1]] {
        let mut s = Sketch::wide(0, threads);
        let (a, b) = (s.lane, s.m.bin(0, Bin::Xor, s.lane, s.flat));
        let x = s.trade(0, a);
        let y = s.trade(0, b);
        let both = s.m.bin(0, Bin::Add, x, y);
        let z = s.trade(0, both);
        s.write(0, z);
        let found = s.fewer();
        assert_eq!(counts(found), Some((6, 2, 1)), "{threads:?}");
        assert_eq!(found.map(|f| f.dwords), Some(6 * console_waves(threads)), "{threads:?}");
    }
}

fn two_ways(threads: [u32; 3], right: usize) -> (Sketch, usize) {
    let mut s = Sketch::wide(0, threads);
    let x = s.trade(0, s.lane);
    let (left, other, out) = (s.m.new_block(), s.m.new_block(), s.m.new_block());
    let (k64, zero, i32t) = (s.m.i32(64), s.m.i32(0), s.m.int(32));
    let mine = s.m.bin(0, Bin::And, x, k64);
    let c = s.m.cmp(0, pred::NE, mine, zero);
    s.m.terminate(0, Term::CondBr(c, left, other));
    let y = s.trade(left, x);
    s.m.terminate(left, Term::Br(out));
    (0..right).for_each(|_| s.wait(other, true));
    s.m.terminate(other, Term::Br(out));
    let last = s.m.phi(out, i32t);
    s.m.set_phi(last, vec![(y, left), (x, other)]);
    s.write(out, last);
    (s, other)
}

#[test]
fn console_waves_that_part_keep_waiting_as_often_on_both_ways() {
    let (mut s, _) = two_ways([128, 1, 1], 2);
    assert_eq!(counts(s.fewer()), None);
}

#[test]
fn a_run_of_the_whole_group_sees_a_wave_that_waits_alone() {
    for (left_out, seen) in [(0, false), (1, true), (2, true)] {
        let (mut s, other) = two_ways([128, 1, 1], 2);
        s.m.terminate(s.m.blocks.len() - 1, Term::Ret);
        let every = s.m.clone();
        s.m.blocks[other].body.truncate(2 - left_out);
        assert_eq!(parted(&every, &s.m, [128, 1, 1]).is_some(), seen, "{left_out} left out");
    }
}

#[test]
fn a_missing_wait_behind_a_branch_nobody_takes_is_seen_along_drawn_ways() {
    for (ways, by_thread, seen) in [(0, false, false), (8, false, true), (8, true, false)] {
        let mut s = Sketch::new(0);
        let (rare, out) = (s.m.new_block(), s.m.new_block());
        let (far, read) = (s.m.i32(12345), s.outside(0));
        let c = s.m.cmp(0, pred::EQ, if by_thread { s.flat } else { read }, far);
        s.m.terminate(0, Term::CondBr(c, rare, out));
        let x = s.trade(rare, s.lane);
        s.write(rare, x);
        s.m.terminate(rare, Term::Br(out));
        s.m.terminate(out, Term::Ret);
        let every = s.m.clone();
        let wait = s.waits.ours[0];
        s.m.blocks[rare].body.retain(|&i| i != wait);
        let found = groups::compared_as(&every, &s.m, [64, 1, 1], Some(HALF), 4, ways);
        assert_eq!((found.differs.is_some(), found.astray), (seen, 0), "{ways} ways, {by_thread}");
    }
}

#[test]
fn a_drawn_way_where_threads_met_before_the_pass_too_is_given_up() {
    let made = |word: u32| {
        let mut s = Sketch::new(8);
        let (rare, out) = (s.m.new_block(), s.m.new_block());
        let (far, word, read) = (s.m.i32(12345), s.m.i32(word), s.outside(0));
        let c = s.m.cmp(0, pred::EQ, read, far);
        s.m.terminate(0, Term::CondBr(c, rare, out));
        s.store(rare, word, s.flat);
        s.m.terminate(rare, Term::Br(out));
        s.write(out, s.flat);
        s.m.terminate(out, Term::Ret);
        s.m
    };
    let found = groups::compared_as(&made(4), &made(5), [64, 1, 1], Some(HALF), 4, 8);
    assert_eq!(found.differs, None);
    assert!(found.astray > 0 && found.ways > 0, "{found:?}");
}

#[test]
fn the_program_of_the_sky_s_light_keeps_every_wait_whoever_asks_for_less() {
    let asked = || [trying(&[FEWER_WAITS], fewer_waits_on), with_needed_waits(fewer_waits_on)];
    let _sky = enter_hash(0x070a_5e1b_3f1b_d670);
    assert_eq!((fewer_waits_on(), asked()), (false, [false; 2]));
    let _next = enter_hash(0x070a_5e1b_3f1b_d671);
    assert_eq!(asked(), [true; 2], "the other programs still wait less when they are asked to");
}
