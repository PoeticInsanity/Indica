use std::collections::HashMap;

use super::{Tree, mask, resolve};
use crate::emit::bitcode::{Bin, Cast, Module, Op, Term, V, pred};

const FLATTENED_THREAD_ID: u64 = 96;
const THREAD_ID_IN_GROUP: u64 = 95;
const WAVE_LANE_INDEX: u64 = 111;
const READ_FIRST_LANE: u64 = 118;
const COUNT_BITS: u64 = 31;
const UMAX: u64 = 39;
const UMIN: u64 = 40;

const MOST_LANES: u32 = 128;

const ROUNDS: usize = 8;
const GROWING_ROUNDS: usize = 3;
const FACT_DEPTH: u32 = 4;
const GROUP_MEMORY: u32 = 3;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Group {
    threads: Option<[u32; 3]>,
    lanes: Option<u32>,
}

pub(crate) fn ranges_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var_os("COROQ_SHADER_D2")
            .is_none_or(|v| v.to_str().map(str::trim) != Some("0"))
    })
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_BY_BITS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    static HELD_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn without_ranges_by_bits<T>(f: impl FnOnce() -> T) -> T {
    crate::emit::held_while(&HELD_OFF, f)
}

pub(crate) fn by_bits() -> bool {
    if HELD_OFF.get() {
        return false;
    }
    #[cfg(test)]
    if let Some(on) = TEST_BY_BITS.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var_os("COROQ_RANGES_BY_BITS").is_none_or(|v| v.to_str().map(str::trim) != Some("0"))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct URange {
    bits: u32,
    lo: u64,
    hi: u64,
    known_zeros: u64,
    known_ones: u64,
}

impl URange {
    pub(super) fn full(bits: u32) -> Self {
        let m = mask(bits);
        Self {
            bits,
            lo: 0,
            hi: m,
            known_zeros: 0,
            known_ones: 0,
        }
    }

    pub(super) fn constant(bits: u32, k: u64) -> Self {
        let m = mask(bits);
        let k = k & m;
        Self {
            bits,
            lo: k,
            hi: k,
            known_zeros: m & !k,
            known_ones: k,
        }
    }

    pub(super) fn interval(bits: u32, lo: u64, hi: u64) -> Self {
        let m = mask(bits);
        let lo = lo.min(m);
        let hi = hi.min(m).max(lo);
        Self {
            bits,
            lo,
            hi,
            known_zeros: known_zeros_from_hi(bits, hi),
            known_ones: if lo == hi { lo } else { 0 },
        }
    }

    pub(super) fn union(self, other: Self) -> Self {
        let lo = self.lo.min(other.lo);
        let hi = self.hi.max(other.hi);
        Self {
            bits: self.bits,
            lo,
            hi,
            known_zeros: (self.known_zeros & other.known_zeros)
                | known_zeros_from_hi(self.bits, hi),
            known_ones: self.known_ones & other.known_ones,
        }
    }

    pub(super) fn with_bits(self, zeros: u64, ones: u64) -> Self {
        let known_zeros = (self.known_zeros | zeros) & mask(self.bits);
        let known_ones = self.known_ones | ones;
        let lo = self.lo.max(known_ones);
        let hi = self.hi.min(mask(self.bits) & !known_zeros);
        if lo > hi {
            return self;
        }
        Self { bits: self.bits, lo, hi, known_zeros: known_zeros | known_zeros_from_hi(self.bits, hi), known_ones }
    }

    fn low_bits(self, kept: u64) -> Self {
        if self.hi <= kept {
            return self;
        }
        Self::interval(self.bits, 0, kept).with_bits(self.known_zeros & kept, self.known_ones & kept)
    }

    pub(super) fn plus(self, other: Self) -> Self {
        let m = mask(self.bits);
        let size = if u128::from(self.hi) + u128::from(other.hi) <= u128::from(m) {
            Self::interval(self.bits, self.lo + other.lo, self.hi + other.hi)
        } else {
            Self::full(self.bits)
        };
        if !by_bits() {
            return size;
        }
        let most = [m & !self.known_zeros, m & !other.known_zeros];
        let least = [self.known_ones, other.known_ones];
        let [greatest, smallest] = [most, least].map(|[a, b]| a.wrapping_add(b));
        let carry = !(greatest ^ most[0] ^ most[1]) | (smallest ^ least[0] ^ least[1]);
        let sure = (self.known_zeros | self.known_ones) & (other.known_zeros | other.known_ones) & carry & m;
        size.with_bits(!smallest & sure, smallest & sure)
    }

    fn differs(self, other: Self) -> bool {
        by_bits() && (self.known_ones & other.known_zeros | self.known_zeros & other.known_ones) != 0
    }

    #[cfg(test)]
    pub(super) fn holds(self, x: u64) -> bool {
        self.lo <= x && x <= self.hi && x & self.known_zeros == 0 && !x & self.known_ones == 0
    }

    fn positive(self) -> bool {
        self.hi <= mask(self.bits) >> 1
    }

    pub(super) fn intersect(self, other: Self) -> Option<Self> {
        let lo = self.lo.max(other.lo);
        let hi = self.hi.min(other.hi);
        if lo > hi {
            return None;
        }
        Some(Self {
            bits: self.bits,
            lo,
            hi,
            known_zeros: (self.known_zeros
                | other.known_zeros
                | known_zeros_from_hi(self.bits, hi))
                & mask(self.bits),
            known_ones: (self.known_ones | other.known_ones) & mask(self.bits),
        })
    }
}

pub(super) fn known_zeros_from_hi(bits: u32, hi: u64) -> u64 {
    let m = mask(bits);
    if hi == 0 {
        return m;
    }
    let lead = hi.leading_zeros();
    let keep = if lead == 0 {
        u64::MAX
    } else {
        u64::MAX >> lead
    };
    m & !keep
}

fn invert_ucmp(p: u8) -> u8 {
    match p {
        pred::EQ => pred::NE,
        pred::NE => pred::EQ,
        pred::IUGT => pred::IULE,
        pred::IULE => pred::IUGT,
        pred::IUGE => pred::IULT,
        pred::IULT => pred::IUGE,
        _ => p,
    }
}

fn unsigned_form(p: u8) -> Option<u8> {
    match p {
        pred::SGT => Some(pred::IUGT),
        pred::SGE => Some(pred::IUGE),
        pred::SLT => Some(pred::IULT),
        pred::SLE => Some(pred::IULE),
        _ => None,
    }
}

fn swap_ucmp(p: u8) -> u8 {
    match p {
        pred::IUGT => pred::IULT,
        pred::IULT => pred::IUGT,
        pred::IUGE => pred::IULE,
        pred::IULE => pred::IUGE,
        _ => p,
    }
}

pub(super) fn eval_ucmp_range(p: u8, a: URange, b: URange) -> Option<bool> {
    match p {
        pred::IULT => {
            if a.hi < b.lo {
                Some(true)
            } else if a.lo >= b.hi {
                Some(false)
            } else {
                None
            }
        }
        pred::IULE => {
            if a.hi <= b.lo {
                Some(true)
            } else if a.lo > b.hi {
                Some(false)
            } else {
                None
            }
        }
        pred::IUGT => {
            if a.lo > b.hi {
                Some(true)
            } else if a.hi <= b.lo {
                Some(false)
            } else {
                None
            }
        }
        pred::IUGE => {
            if a.lo >= b.hi {
                Some(true)
            } else if a.hi < b.lo {
                Some(false)
            } else {
                None
            }
        }
        pred::EQ => {
            if a.hi < b.lo || b.hi < a.lo || a.differs(b) {
                Some(false)
            } else if a.lo == a.hi && b.lo == b.hi && a.lo == b.lo {
                Some(true)
            } else {
                None
            }
        }
        pred::NE => eval_ucmp_range(pred::EQ, a, b).map(|e| !e),
        _ => None,
    }
}

struct Walk {
    repl: Vec<Option<V>>,
    made: Vec<Option<URange>>,
    open: Vec<(u32, Option<URange>)>,
}

impl Walk {
    fn made_of(&self, v: V) -> Option<URange> {
        let V::Inst(i) = v else { return None };
        self.made[i as usize]
    }
}

impl Module {
    pub(crate) fn set_group(&mut self, threads: Option<[u32; 3]>, lanes: Option<u32>) {
        self.group = Group { threads, lanes };
    }

    fn dx_name(&self, f: u32) -> &str {
        let name = self
            .funcs
            .get(f as usize)
            .map_or("", |func| func.name.as_str());
        name.strip_prefix("dx.op.").unwrap_or(name)
    }

    fn call_opcode(&self, args: &[V]) -> Option<u64> {
        self.int_k(*args.first()?).map(|(_, k)| k)
    }

    pub(super) fn pass_ldsrange(&mut self) -> bool {
        if self.blocks.is_empty() {
            return false;
        }
        let tree = self.dominator_tree();
        let answers = (self.bool(true), self.bool(false));
        let held = if by_bits() && self.places_group_memory() { self.held_phis(&tree) } else { HashMap::new() };
        let walk = self.walk_ranges(&tree, &held, Some(answers));
        let changed = walk.repl.iter().any(Option::is_some);
        if changed {
            crate::emit::fired("LDS-RANGE");
            self.apply_rewrites(&walk.repl);
        }
        changed
    }

    fn places_group_memory(&self) -> bool {
        self.insts.iter().any(|inst| match &inst.op {
            Op::Gep(_, V::Global(g), at) => {
                let shared = self.globals.get(*g as usize).is_some_and(|held| held.space == GROUP_MEMORY);
                shared && at.iter().any(|v| matches!(v, V::Inst(_)))
            }
            _ => false,
        })
    }

    fn held_phis(&self, tree: &Tree) -> HashMap<u32, URange> {
        let mut held: HashMap<u32, URange> = HashMap::new();
        for round in 0..ROUNDS {
            let walk = self.walk_ranges(tree, &held, None);
            let mut settled = walk.open.is_empty();
            let taken: Vec<_> = held.iter().map(|(&p, &r)| (p, Some(r))).chain(walk.open.iter().copied()).collect();
            for (p, before) in taken {
                let arms = self.arms(p, |v| self.known_range(v).or_else(|| walk.made_of(v)));
                let now = arms.map(|r| before.map_or(r, |b| b.union(r)));
                if now.is_some() && now == before {
                    continue;
                }
                settled = false;
                let full = || URange::full(self.int_bits(self.insts[p as usize].ty).unwrap_or(64));
                held.insert(p, now.filter(|_| round < GROWING_ROUNDS).unwrap_or_else(full));
            }
            if settled {
                return held;
            }
        }
        HashMap::new()
    }

    fn known_range(&self, v: V) -> Option<URange> {
        self.int_k(v).map(|(bits, k)| URange::constant(bits, k))
    }

    fn arms(&self, p: u32, range: impl Fn(V) -> Option<URange>) -> Option<URange> {
        let Op::Phi(arms) = &self.insts[p as usize].op else {
            return None;
        };
        let mut all: Option<URange> = None;
        for &(v, _) in arms {
            let r = range(v)?;
            all = Some(all.map_or(r, |a| a.union(r)));
        }
        all
    }

    fn walk_ranges(&self, tree: &Tree, held: &HashMap<u32, URange>, answers: Option<(V, V)>) -> Walk {
        let n_insts = self.insts.len();
        let mut walk = Walk { repl: vec![None; n_insts], made: vec![None; n_insts], open: Vec::new() };
        let threads = self.group.threads;
        let max_wave = u64::from(self.group.lanes.unwrap_or(MOST_LANES).max(1));

        let mut ranges: HashMap<V, URange> = HashMap::new();

        enum Step {
            Enter(usize),
            Leave(Vec<(V, Option<URange>)>),
        }
        let mut steps = vec![Step::Enter(0)];

        while let Some(step) = steps.pop() {
            let b = match step {
                Step::Enter(b) => b,
                Step::Leave(undo) => {
                    for (v, old) in undo.into_iter().rev() {
                        match old {
                            Some(r) => {
                                ranges.insert(v, r);
                            }
                            None => {
                                ranges.remove(&v);
                            }
                        }
                    }
                    continue;
                }
            };

            let mut undo: Vec<(V, Option<URange>)> = Vec::new();

            if b != 0
                && let [p] = tree.preds[b][..]
                && let Some(Term::CondBr(c, t, f)) = self.blocks[p].term
                && t != f
            {
                self.refine_from_cond(c, b == t, &mut ranges, &mut undo, FACT_DEPTH);
            }

            for &p in &self.blocks[b].phis {
                let Some(bits) = self.int_bits(self.insts[p as usize].ty) else {
                    continue;
                };
                let arm = |v: V| {
                    let v = resolve(&walk.repl, v);
                    self.range_of(v, &ranges).or_else(|| walk.made_of(v).filter(|_| by_bits()))
                };
                let counted = || {
                    let stepped = || if by_bits() { self.stepped_range(tree, p, b, bits) } else { None };
                    self.counted_range(p, b, bits).or_else(stepped)
                };
                let r = match held.get(&p) {
                    Some(&r) => r,
                    None => match self.arms(p, arm).or_else(counted) {
                        Some(r) => r,
                        None if answers.is_some() => URange::full(bits),
                        None => {
                            let sofar = self.arms_so_far(p, arm);
                            walk.open.push((p, sofar));
                            sofar.unwrap_or_else(|| URange::full(bits))
                        }
                    },
                };
                walk.made[p as usize] = Some(r);
                undo.push((V::Inst(p), ranges.insert(V::Inst(p), r)));
            }

            for &i in &self.blocks[b].body {
                if let Some(answers) = answers
                    && let Some(same) = self.answered(i, &walk.repl, &ranges, answers)
                {
                    walk.repl[i as usize] = Some(same);
                    continue;
                }
                if let Some(bits) = self.int_bits(self.insts[i as usize].ty) {
                    let r = self.compute_inst_range(i, bits, &walk.repl, &ranges, threads, max_wave);
                    walk.made[i as usize] = Some(r);
                    undo.push((V::Inst(i), ranges.insert(V::Inst(i), r)));
                }
            }

            steps.push(Step::Leave(undo));
            for &c in tree.children[b].iter().rev() {
                steps.push(Step::Enter(c));
            }
        }
        walk
    }

    fn arms_so_far(&self, p: u32, range: impl Fn(V) -> Option<URange>) -> Option<URange> {
        let Op::Phi(arms) = &self.insts[p as usize].op else {
            return None;
        };
        arms.iter().filter_map(|&(v, _)| range(v)).reduce(URange::union)
    }

    fn answered(
        &self,
        i: u32,
        repl: &[Option<V>],
        ranges: &HashMap<V, URange>,
        (yes, no): (V, V),
    ) -> Option<V> {
        let both = |a: V, b: V| {
            let (a, b) = (resolve(repl, a), resolve(repl, b));
            Some(((a, self.range_of(a, ranges)?), (b, self.range_of(b, ranges)?)))
        };
        match &self.insts[i as usize].op {
            Op::Cmp(p, a, b) if (pred::EQ..=pred::SLE).contains(p) => {
                let ((_, ra), (_, rb)) = both(*a, *b)?;
                let p = match unsigned_form(*p) {
                    Some(p) => Some(p).filter(|_| by_bits() && ra.positive() && rb.positive())?,
                    None => *p,
                };
                eval_ucmp_range(p, ra, rb).map(|holds| if holds { yes } else { no })
            }
            Op::Call(f, args) if self.dx_name(*f) == "binary.i32" && args.len() == 3 => {
                let ((a, ra), (b, rb)) = both(args[1], args[2])?;
                match self.call_opcode(args) {
                    Some(UMIN) if ra.hi <= rb.lo => Some(a),
                    Some(UMIN) if rb.hi <= ra.lo => Some(b),
                    Some(UMAX) if ra.lo >= rb.hi => Some(a),
                    Some(UMAX) if rb.lo >= ra.hi => Some(b),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn step_of(&self, next: V, p: u32) -> Option<u64> {
        let V::Inst(n) = next else {
            return None;
        };
        match self.insts[n as usize].op {
            Op::Bin(Bin::Add, a, k) if a == V::Inst(p) => self.int_k(k).map(|k| k.1),
            Op::Bin(Bin::Add, k, a) if a == V::Inst(p) => self.int_k(k).map(|k| k.1),
            _ => None,
        }
    }

    fn holds_on_the_way(&self, tree: &Tree, header: usize, latch: usize) -> Vec<(u8, V, V)> {
        let mut found = Vec::new();
        let mut take = |from: usize, to: usize| {
            if let Some(Term::CondBr(c, t, f)) = self.blocks[from].term
                && t != f
            {
                self.compares_in(c, t == to, &mut found, FACT_DEPTH);
            }
        };
        take(latch, header);
        let mut at = latch;
        while at != header {
            if let [from] = tree.preds[at][..] {
                take(from, at);
            }
            at = tree.idom[at];
        }
        found
    }

    fn compares_in(&self, cond: V, holds: bool, found: &mut Vec<(u8, V, V)>, depth: u32) {
        let (V::Inst(i), Some(depth)) = (cond, depth.checked_sub(1)) else {
            return;
        };
        match self.insts[i as usize].op {
            Op::Bin(Bin::And, a, b) if holds => {
                self.compares_in(a, true, found, depth);
                self.compares_in(b, true, found, depth);
            }
            Op::Bin(Bin::Or, a, b) if !holds => {
                self.compares_in(a, false, found, depth);
                self.compares_in(b, false, found, depth);
            }
            Op::Cmp(p, a, b) if (pred::EQ..=pred::SLE).contains(&p) => {
                found.push((if holds { p } else { super::opposite(p) }, a, b));
            }
            _ => {}
        }
    }

    fn stepped_range(&self, tree: &Tree, p: u32, header: usize, bits: u32) -> Option<URange> {
        let Op::Phi(arms) = &self.insts[p as usize].op else {
            return None;
        };
        let &[x, y] = &arms[..] else {
            return None;
        };
        let inside = |b: usize| tree.idom[b] != usize::MAX && Self::dominates(&tree.idom, header, b);
        let ((start, _), (next, latch)) = match (inside(x.1), inside(y.1)) {
            (false, true) => (x, y),
            (true, false) => (y, x),
            _ => return None,
        };
        let (_, first) = self.int_k(start)?;
        let step = self.step_of(next, p).filter(|&s| s != 0)?;
        let m = mask(bits);
        self.holds_on_the_way(tree, header, latch)
            .into_iter()
            .filter_map(|(holds, l, r)| {
                let (_, end) = self.int_k(r)?;
                let after = if l == next {
                    true
                } else if l == V::Inst(p) {
                    false
                } else {
                    return None;
                };
                if holds == pred::NE {
                    let exact = end > first && (end - first).is_multiple_of(step);
                    return exact.then(|| URange::interval(bits, first, if after { end - step } else { end }));
                }
                let (holds, top) = match unsigned_form(holds) {
                    Some(p) => (p, m >> 1),
                    None => (holds, m),
                };
                let most = match holds {
                    pred::IULT => end.checked_sub(1)?,
                    pred::IULE => end,
                    _ => return None,
                };
                let turns = if first > most { 0 } else { (most - first) / step + u64::from(!after) };
                let last = u128::from(first) + u128::from(turns) * u128::from(step);
                let room = last.max(u128::from(most)) + u128::from(step) <= u128::from(top);
                (room && first <= top).then(|| URange::interval(bits, first, last as u64))
            })
            .min_by_key(|r| r.hi)
    }

    pub(super) fn counted_range(&self, p: u32, header: usize, bits: u32) -> Option<URange> {
        let Op::Phi(inc) = &self.insts[p as usize].op else {
            return None;
        };
        let &[x, y] = &inc[..] else {
            return None;
        };
        [(x, y), (y, x)]
            .into_iter()
            .find_map(|((start, _), (next, latch))| {
                let (_, first) = self.int_k(start)?;
                let V::Inst(n) = next else {
                    return None;
                };
                let Op::Bin(Bin::Add, a, k) = self.insts[n as usize].op else {
                    return None;
                };
                let step = if a == V::Inst(p) {
                    self.int_k(k)?.1
                } else if k == V::Inst(p) {
                    self.int_k(a)?.1
                } else {
                    return None;
                };
                let Some(Term::CondBr(V::Inst(c), taken, not_taken)) = self.blocks[latch].term
                else {
                    return None;
                };
                let Op::Cmp(pr, l, r) = self.insts[c as usize].op else {
                    return None;
                };
                let (_, end) = self.int_k(r)?;
                let leaves_when = match pr {
                    pred::EQ => true,
                    pred::NE => false,
                    _ => return None,
                };
                let (leaves, stays) = if leaves_when {
                    (taken, not_taken)
                } else {
                    (not_taken, taken)
                };
                let counts = l == next
                    && stays == header
                    && leaves != header
                    && step > 0
                    && end > first
                    && (end - first).is_multiple_of(step);
                counts.then(|| URange::interval(bits, first, end - step))
            })
    }

    fn range_of(&self, v: V, ranges: &HashMap<V, URange>) -> Option<URange> {
        if let Some((bits, k)) = self.int_k(v) {
            return Some(URange::constant(bits, k));
        }
        ranges.get(&v).copied()
    }

    fn refine_from_cond(
        &self,
        cond: V,
        holds: bool,
        ranges: &mut HashMap<V, URange>,
        undo: &mut Vec<(V, Option<URange>)>,
        depth: u32,
    ) {
        if depth == 0 {
            return;
        }
        let V::Inst(i) = cond else { return };
        match self.insts[i as usize].op {
            Op::Bin(Bin::And, a, b) if holds => {
                self.refine_from_cond(a, true, ranges, undo, depth - 1);
                self.refine_from_cond(b, true, ranges, undo, depth - 1);
            }
            Op::Bin(Bin::Or, a, b) if !holds => {
                self.refine_from_cond(a, false, ranges, undo, depth - 1);
                self.refine_from_cond(b, false, ranges, undo, depth - 1);
            }
            Op::Cmp(p, a, b) if (pred::EQ..=pred::SLE).contains(&p) => {
                let (asked, signed) = match unsigned_form(p) {
                    Some(p) if by_bits() => (p, true),
                    Some(_) => return,
                    None => (p, false),
                };
                let eff_p = if holds { asked } else { invert_ucmp(asked) };
                let (var, k_bits, k, pred_eff) = match (self.int_k(a), self.int_k(b)) {
                    (None, Some((bits, k))) => (a, bits, k, eff_p),
                    (Some((bits, k)), None) => (b, bits, k, swap_ucmp(eff_p)),
                    _ => return,
                };
                let cur = self
                    .range_of(var, ranges)
                    .unwrap_or_else(|| URange::full(k_bits));
                if signed && !(cur.positive() && URange::constant(k_bits, k).positive()) {
                    return;
                }
                let refined = match pred_eff {
                    pred::IULT if k > 0 => cur.intersect(URange::interval(k_bits, 0, k - 1)),
                    pred::IULE => cur.intersect(URange::interval(k_bits, 0, k)),
                    pred::IUGE => cur.intersect(URange::interval(k_bits, k, mask(k_bits))),
                    pred::IUGT if k < mask(k_bits) => {
                        cur.intersect(URange::interval(k_bits, k + 1, mask(k_bits)))
                    }
                    pred::EQ => cur.intersect(URange::constant(k_bits, k)),
                    pred::NE if by_bits() && cur.lo < cur.hi && k == cur.hi => {
                        cur.intersect(URange::interval(k_bits, cur.lo, k - 1))
                    }
                    pred::NE if by_bits() && cur.lo < cur.hi && k == cur.lo => {
                        cur.intersect(URange::interval(k_bits, k + 1, cur.hi))
                    }
                    _ => None,
                };
                if let Some(nr) = refined
                    && nr != cur
                {
                    let prev = ranges.insert(var, nr);
                    undo.push((var, prev));
                }
            }
            _ => {}
        }
    }

    pub(super) fn compute_inst_range(
        &self,
        i: u32,
        bits: u32,
        repl: &[Option<V>],
        ranges: &HashMap<V, URange>,
        threads: Option<[u32; 3]>,
        max_wave: u64,
    ) -> URange {
        let full = URange::full(bits);
        let get = |v: V| -> URange {
            let v = resolve(repl, v);
            self.range_of(v, ranges)
                .unwrap_or_else(|| URange::full(self.int_bits(self.type_of(v)).unwrap_or(bits)))
        };
        let m = mask(bits);
        match &self.insts[i as usize].op {
            Op::Bin(op, a, b) => {
                let (ra, rb) = (get(*a), get(*b));
                match op {
                    Bin::Add => ra.plus(rb),
                    Bin::Sub => {
                        if ra.lo >= rb.hi {
                            URange::interval(bits, ra.lo - rb.hi, ra.hi - rb.lo)
                        } else {
                            full
                        }
                    }
                    Bin::Mul => {
                        if u128::from(ra.hi) * u128::from(rb.hi) <= u128::from(m) {
                            URange::interval(bits, ra.lo * rb.lo, ra.hi * rb.hi)
                        } else {
                            full
                        }
                    }
                    Bin::And if by_bits() && rb.lo == rb.hi && rb.lo.wrapping_add(1).is_power_of_two() => {
                        ra.low_bits(rb.lo)
                    }
                    Bin::And => {
                        let kz = (ra.known_zeros | rb.known_zeros) & m;
                        let ko = ra.known_ones & rb.known_ones & m;
                        let max_by_bits = m & !kz;
                        let hi = ra.hi.min(rb.hi).min(max_by_bits);
                        let lo = ko.min(hi);
                        URange {
                            bits,
                            lo,
                            hi,
                            known_zeros: kz | known_zeros_from_hi(bits, hi),
                            known_ones: ko,
                        }
                    }
                    Bin::Or => {
                        let pos_a = m & !ra.known_zeros;
                        let pos_b = m & !rb.known_zeros;
                        if (pos_a & pos_b) == 0 {
                            URange {
                                bits,
                                lo: ra.lo.saturating_add(rb.lo).min(m),
                                hi: ra.hi.saturating_add(rb.hi).min(m),
                                known_zeros: (ra.known_zeros & rb.known_zeros) & m,
                                known_ones: (ra.known_ones | rb.known_ones) & m,
                            }
                        } else {
                            let kz = (ra.known_zeros & rb.known_zeros) & m;
                            let ko = (ra.known_ones | rb.known_ones) & m;
                            let hi = (m & !kz).min(m);
                            let lo = ra.lo.max(rb.lo).max(ko).min(hi);
                            URange {
                                bits,
                                lo,
                                hi,
                                known_zeros: kz,
                                known_ones: ko,
                            }
                        }
                    }
                    Bin::Shl => {
                        if rb.lo == rb.hi && rb.lo < u64::from(bits) {
                            let s = rb.lo as u32;
                            let low_zeros = if s == 0 { 0 } else { (1u64 << s) - 1 };
                            if (u128::from(ra.hi) << s) <= u128::from(m) {
                                let lo = ra.lo << s;
                                let hi = ra.hi << s;
                                URange {
                                    bits,
                                    lo,
                                    hi,
                                    known_zeros: ((ra.known_zeros << s)
                                        | low_zeros
                                        | known_zeros_from_hi(bits, hi))
                                        & m,
                                    known_ones: (ra.known_ones << s) & m,
                                }
                            } else {
                                URange {
                                    bits,
                                    lo: 0,
                                    hi: m & !low_zeros,
                                    known_zeros: ((ra.known_zeros << s) | low_zeros) & m,
                                    known_ones: (ra.known_ones << s) & m,
                                }
                            }
                        } else {
                            full
                        }
                    }
                    Bin::LShr => {
                        if rb.lo == rb.hi && rb.lo < u64::from(bits) {
                            let s = rb.lo as u32;
                            let lo = ra.lo >> s;
                            let hi = ra.hi >> s;
                            let high_zeros = m & !(m >> s);
                            URange {
                                bits,
                                lo,
                                hi,
                                known_zeros: ((ra.known_zeros >> s)
                                    | high_zeros
                                    | known_zeros_from_hi(bits, hi))
                                    & m,
                                known_ones: (ra.known_ones >> s) & m,
                            }
                        } else {
                            URange::interval(bits, 0, ra.hi)
                        }
                    }
                    Bin::UDiv if rb.lo >= 1 => URange::interval(bits, ra.lo / rb.hi, ra.hi / rb.lo),
                    Bin::URem if by_bits() && rb.lo == rb.hi && rb.lo.is_power_of_two() => ra.low_bits(rb.lo - 1),
                    Bin::AShr if by_bits() && ra.positive() && rb.lo == rb.hi && rb.lo < u64::from(bits) => {
                        URange::interval(bits, ra.lo >> rb.lo, ra.hi >> rb.lo)
                            .with_bits(ra.known_zeros >> rb.lo, ra.known_ones >> rb.lo)
                    }
                    Bin::Xor if by_bits() => full.with_bits(
                        ra.known_zeros & rb.known_zeros | ra.known_ones & rb.known_ones,
                        ra.known_zeros & rb.known_ones | ra.known_ones & rb.known_zeros,
                    ),
                    Bin::URem if rb.lo >= 1 => {
                        URange::interval(bits, 0, ra.hi.min(rb.hi.saturating_sub(1)))
                    }
                    _ => full,
                }
            }
            Op::Cast(Cast::ZExt, x) => {
                let rx = get(*x);
                URange::interval(bits, rx.lo, rx.hi)
            }
            Op::Cast(Cast::Trunc, x) => {
                let rx = get(*x);
                if rx.hi <= m {
                    URange::interval(bits, rx.lo, rx.hi)
                } else {
                    full
                }
            }
            Op::Select(c, t, f) => {
                let mut rt = get(*t);
                let mut rf = get(*f);
                let c = resolve(repl, *c);
                let (t_r, f_r) = (resolve(repl, *t), resolve(repl, *f));
                if let V::Inst(ci) = c
                    && let Op::Cmp(p, ca, cb) = self.insts[ci as usize].op
                    && (pred::IUGT..=pred::IULE).contains(&p)
                    && let Some((_, k)) = self.int_k(cb)
                {
                    if ca == t_r {
                        if p == pred::IULT && k > 0 {
                            rt.hi = rt.hi.min(k - 1);
                            rt.lo = rt.lo.min(rt.hi);
                        } else if p == pred::IULE {
                            rt.hi = rt.hi.min(k);
                            rt.lo = rt.lo.min(rt.hi);
                        }
                    }
                    if ca == f_r {
                        if p == pred::IUGE && k > 0 {
                            rf.hi = rf.hi.min(k - 1);
                            rf.lo = rf.lo.min(rf.hi);
                        } else if p == pred::IUGT {
                            rf.hi = rf.hi.min(k);
                            rf.lo = rf.lo.min(rf.hi);
                        }
                    }
                }
                rt.union(rf)
            }
            Op::Call(f, args) => {
                let name = self.dx_name(*f);
                let opcode = self.call_opcode(args);
                if name == "flattenedThreadIdInGroup.i32" && opcode == Some(FLATTENED_THREAD_ID) {
                    if let Some(t) = threads {
                        let total = u64::from(t[0]) * u64::from(t[1]) * u64::from(t[2]);
                        if total >= 1 {
                            return URange::interval(bits, 0, (total - 1).min(m));
                        }
                    }
                } else if name == "threadIdInGroup.i32"
                    && opcode == Some(THREAD_ID_IN_GROUP)
                    && let Some(t) = threads
                    && let Some((_, comp)) = args.get(1).and_then(|&v| self.int_k(v))
                    && (comp as usize) < 3
                {
                    let dim = u64::from(t[comp as usize]);
                    if dim >= 1 {
                        return URange::interval(bits, 0, (dim - 1).min(m));
                    }
                } else if name == "waveGetLaneIndex" && opcode == Some(WAVE_LANE_INDEX) {
                    return URange::interval(bits, 0, max_wave.saturating_sub(1).min(m));
                } else if name == "waveReadLaneFirst.i32" && opcode == Some(READ_FIRST_LANE) && by_bits() {
                    return args.get(1).map_or(full, |&v| get(v));
                } else if name == "binary.i32" && args.len() == 3 {
                    let ra = get(args[1]);
                    let rb = get(args[2]);
                    if opcode == Some(UMIN) {
                        return URange::interval(bits, ra.lo.min(rb.lo), ra.hi.min(rb.hi));
                    }
                    if opcode == Some(UMAX) {
                        return URange::interval(bits, ra.lo.max(rb.lo), ra.hi.max(rb.hi));
                    }
                } else if name == "unaryBits.i32" && args.len() == 2 && opcode == Some(COUNT_BITS) {
                    return URange::interval(bits, 0, 32);
                }
                full
            }
            _ => full,
        }
    }

    fn apply_rewrites(&mut self, repl: &[Option<V>]) {
        for blk in &mut self.blocks {
            blk.phis.retain(|&p| repl[p as usize].is_none());
            blk.body.retain(|&i| repl[i as usize].is_none());
            if let Some(Term::CondBr(c, t, f)) = blk.term {
                blk.term = Some(Term::CondBr(resolve(repl, c), t, f));
            }
        }
        let (blocks, insts) = (&self.blocks, &mut self.insts);
        for blk in blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                super::map_operands(&mut insts[i as usize].op, |v| resolve(repl, v));
            }
        }
    }
}
