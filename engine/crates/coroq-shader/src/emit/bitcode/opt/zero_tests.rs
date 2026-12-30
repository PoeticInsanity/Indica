// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::OnceLock;

use self::ordinary::Ordinary;
use super::{Effect, Module, Op, V, effect, for_each_operand, map_operands, pred};
use crate::emit::bitcode::{Bin, Cast, Const, Inst, TypeDef};


mod ordinary;
#[cfg(test)]
mod ordinary_tests;

const LARGEST: f64 = 1e38;
const SMALLEST: f64 = 1.5e-38;
const FINITE: f64 = 1e300;
const TOO_FAR: f64 = 1e24;
const ROUNDING: f64 = 1.0 / 2_097_152.0;
const TABLED: f64 = 1.0 / 4096.0;
const STEADY: usize = 4;
const WORDS: u32 = 8;
const SIGN: u32 = 0x8000_0000;

thread_local! {
    static HELD_OFF: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn with_every_zero_test<T>(f: impl FnOnce() -> T) -> T {
    crate::emit::held_while(&HELD_OFF, f)
}

fn proved() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    !HELD_OFF.get() && *ON.get_or_init(|| std::env::var("COROQ_ZERO_TESTS_PROVED").map_or(true, |v| v.trim() != "0"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    low: f64,
    high: f64,
    nan: bool,
}

fn far(x: f64) -> bool {
    x.abs() > LARGEST && x.abs() != FINITE
}

fn corner(x: f64, y: f64) -> f64 {
    let (near, most) = (x.abs().min(y.abs()), x.abs().max(y.abs()));
    if near == 0.0 {
        return 0.0;
    }
    if most != FINITE {
        return x * y;
    }
    let size = if near <= TOO_FAR || near == FINITE { FINITE } else { f64::INFINITY };
    size.copysign(x) * 1f64.copysign(y)
}

impl Span {
    const ANY: Self = Self { low: f64::NEG_INFINITY, high: f64::INFINITY, nan: true };
    const ORDINARY: Self = Self { low: -FINITE, high: FINITE, nan: false };

    fn of_bits(bits: u32) -> Self {
        let x = f64::from(f32::from_bits(bits));
        if x.is_nan() { Self::ANY } else { Self { low: x, high: x, nan: false } }
    }

    fn about(low: f64, high: f64, nan: bool, error: f64) -> Self {
        let least = |x: f64| match x - x.abs() * error {
            _ if x.abs() >= FINITE && x.is_finite() => FINITE.copysign(x),
            _ if x.is_nan() || x < -LARGEST => f64::NEG_INFINITY,
            y if y.abs() >= SMALLEST => y,
            y if y < 0.0 => -SMALLEST,
            _ => 0.0,
        };
        Self { low: least(low), high: -least(-high), nan }
    }

    fn infinite(self) -> bool {
        far(self.low) || far(self.high)
    }

    fn wild(self) -> bool {
        self.nan || self.infinite()
    }

    fn zero(self) -> bool {
        self.low < SMALLEST && self.high > -SMALLEST
    }

    fn joined(self, other: Self) -> Self {
        Self { low: self.low.min(other.low), high: self.high.max(other.high), nan: self.nan || other.nan }
    }

    fn negated(self) -> Self {
        Self { low: -self.high, high: -self.low, nan: self.nan }
    }

    fn size(self) -> Self {
        let low = if self.low <= 0.0 && self.high >= 0.0 { 0.0 } else { self.low.abs().min(self.high.abs()) };
        Self { low, high: self.low.abs().max(self.high.abs()), nan: self.nan }
    }

    fn times(self, other: Self, tested: [bool; 2]) -> Self {
        let ends = [(self.low, other.low), (self.low, other.high), (self.high, other.low), (self.high, other.high)];
        let ends = ends.map(|(x, y)| corner(x, y));
        let nothing = |zero: Self, held: bool, far: Self| !held && zero.zero() && far.infinite();
        let nan = self.nan || other.nan || nothing(self, tested[0], other) || nothing(other, tested[1], self);
        let low = ends.into_iter().fold(f64::INFINITY, f64::min);
        Self::about(low, ends.into_iter().fold(f64::NEG_INFINITY, f64::max), nan, ROUNDING)
    }

    fn squared(self) -> Self {
        let size = self.size();
        Self::about(corner(size.low, size.low), corner(size.high, size.high), size.nan, ROUNDING)
    }

    fn plus(self, other: Self) -> Self {
        let against = |a: Self, b: Self| a.high > LARGEST && b.low < -LARGEST && far(a.high) && far(b.low);
        let nan = self.nan || other.nan || against(self, other) || against(other, self);
        Self::about(self.low + other.low, self.high + other.high, nan, ROUNDING)
    }

    fn over(self, other: Self) -> Self {
        if other.zero() || other.nan {
            return Self::ANY;
        }
        let ends = [1.0 / other.low, 1.0 / other.high];
        self.times(Self::about(ends[0].min(ends[1]), ends[0].max(ends[1]), false, ROUNDING), [false; 2])
    }

    fn most(self, other: Self) -> Self {
        let mut low = self.low.max(other.low);
        if self.nan {
            low = low.min(other.low);
        }
        if other.nan {
            low = low.min(self.low);
        }
        Self { low, high: self.high.max(other.high), nan: self.nan && other.nan }
    }

    fn least(self, other: Self) -> Self {
        self.negated().most(other.negated()).negated()
    }

    fn of_one(self, code: i64) -> Self {
        let Self { low, high, nan } = self;
        let wild = self.wild();
        match code {
            6 => self.size(),
            7 if nan => Self { low: 0.0, high: 1.0, nan: false },
            7 => Self { low: low.clamp(0.0, 1.0), high: high.clamp(0.0, 1.0), nan: false },
            12 | 13 => Self { low: -1.001, high: 1.001, nan: wild },
            21 => {
                let power = |x: f64| x.clamp(-300.0, 300.0).exp2();
                Self::about(power(low), power(high), nan, TABLED)
            }
            22 => Self { low: 0.0, high: 1.0, nan: wild },
            23 if low < 0.0 => Self::ANY,
            23 => {
                let least = if self.zero() { f64::NEG_INFINITY } else { low.log2() - TABLED };
                Self::about(least, high.max(SMALLEST).log2() + TABLED, nan, TABLED)
            }
            24 => Self::about(low.max(0.0).sqrt(), high.max(0.0).sqrt(), nan || low < 0.0, TABLED),
            25 if low < SMALLEST => Self::ANY,
            25 => Self::about(1.0 / high.sqrt(), 1.0 / low.sqrt(), nan, TABLED),
            26..=29 => Self { low: low.floor(), high: high.ceil(), nan },
            _ => Self::ANY,
        }
    }
}

struct Product {
    factors: [V; 2],
    plain: V,
    tests: Vec<(V, usize)>,
    in_one: bool,
}

struct Known {
    products: HashMap<u32, Product>,
    words: Vec<bool>,
    spans: Vec<Option<Span>>,
    ordinary: Option<Ordinary>,
}

impl Module {
    fn float_type(&self, v: V) -> bool {
        self.types[self.type_of(v).0 as usize] == TypeDef::Float
    }

    fn compared_to_nothing(&self, test: V) -> Option<V> {
        let nothing = |v: V| self.float_bits(v).is_some_and(|bits| bits & !SIGN == 0);
        let V::Inst(c) = test else { return None };
        let Op::Cmp(pred::OEQ, x, y) = self.insts[c as usize].op else { return None };
        if nothing(y) { Some(x) } else { Some(y).filter(|_| nothing(x)) }
    }

    fn factors_under_one_test(&self, test: V) -> Option<[V; 2]> {
        let Some(("dx.op.binary.f32", &[code, x, y])) = self.call_of(self.compared_to_nothing(test)?) else { return None };
        let size = |v: V| match self.call_of(v) {
            Some(("dx.op.unary.f32", &[code, x])) if self.int_value(code) == Some(6) => Some(x),
            _ => None,
        };
        if self.int_value(code) == Some(36) { Some([size(x)?, size(y)?]) } else { None }
    }

    fn product_under_tests(&self, i: u32) -> Option<Product> {
        let Op::Select(both, zero, plain) = self.insts[i as usize].op else { return None };
        let (V::Inst(made), V::Inst(met)) = (plain, both) else { return None };
        let Op::Bin(Bin::Mul, a, b) = self.insts[made as usize].op else { return None };
        if self.float_bits(zero) != Some(0) || !self.float_type(plain) {
            return None;
        }
        let place = |v: V| [a, b].iter().position(|&f| f == v);
        if let Some([x, y]) = self.factors_under_one_test(both) {
            let tests = vec![(both, place(x)?), (both, place(y)?)];
            return Some(Product { factors: [a, b], plain, tests, in_one: true });
        }
        let met = match self.insts[met as usize].op {
            Op::Bin(Bin::Or, x, y) => vec![x, y],
            _ => vec![both],
        };
        let mut tests = Vec::with_capacity(met.len());
        for test in met {
            tests.push((test, place(self.compared_to_nothing(test)?)?));
        }
        Some(Product { factors: [a, b], plain, tests, in_one: false })
    }

    fn known_in(&self, order: &[usize]) -> Known {
        let held = order.iter().flat_map(|&b| self.blocks[b].phis.iter().chain(&self.blocks[b].body)).copied();
        let mut words = vec![false; self.insts.len()];
        let mut work = Vec::new();
        let mut products = HashMap::new();
        for i in held {
            match self.insts[i as usize].op {
                Op::Cast(Cast::Bitcast, x) if self.float_type(V::Inst(i)) => work.push(x),
                Op::Select(..) => {
                    if let Some(p) = self.product_under_tests(i) {
                        products.insert(i, p);
                    }
                }
                _ => {}
            }
        }
        let ordinary = (!products.is_empty()).then(|| self.ordinary_in(order)).flatten();
        if let Some(ordinary) = &ordinary {
            work.extend(self.words_read_as_numbers(order, ordinary));
        }
        while let Some(v) = work.pop() {
            let V::Inst(i) = v else { continue };
            if std::mem::replace(&mut words[i as usize], true) {
                continue;
            }
            match &self.insts[i as usize].op {
                Op::Phi(arms) => work.extend(arms.iter().map(|x| x.0)),
                Op::Select(_, x, y) | Op::Bin(Bin::And | Bin::Or | Bin::Xor, x, y) => work.extend([*x, *y]),
                op => {
                    if let Some(ordinary) = &ordinary {
                        work.extend(self.words_behind(op, ordinary));
                    }
                }
            }
        }
        let mut known = Known { products, words, spans: vec![None; self.insts.len()], ordinary };
        if known.products.is_empty() {
            return known;
        }
        for turn in 0.. {
            let mut moved = false;
            for &b in order {
                for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                    if !known.words[i as usize] && !self.float_type(V::Inst(i)) {
                        continue;
                    }
                    moved |= self.tear(i, &mut known);
                    let Some(mut now) = self.span(i, &known) else { continue };
                    if let Some(was) = known.spans[i as usize] {
                        now = now.joined(was);
                        let widest = |x: f64| if known.ordinary.is_some() && !far(x) { FINITE } else { f64::INFINITY };
                        if turn > STEADY && now.low < was.low {
                            now.low = -widest(now.low);
                        }
                        if turn > STEADY && now.high > was.high {
                            now.high = widest(now.high);
                        }
                    }
                    if known.spans[i as usize] != Some(now) {
                        known.spans[i as usize] = Some(now);
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }
        known
    }

    fn span_of(&self, v: V, known: &Known) -> Option<Span> {
        match v {
            V::Const(c) => Some(match self.consts[c as usize].1 {
                Const::Float(bits) => Span::of_bits(bits),
                Const::Int(bits) => Span::of_bits(bits as u32),
                _ => Span::ANY,
            }),
            V::Inst(i) => known.spans.get(i as usize).copied().unwrap_or(Some(Span::ANY)),
            _ => Some(Span::ANY),
        }
    }

    fn span(&self, i: u32, known: &Known) -> Option<Span> {
        let of = |v: V| self.span_of(v, known);
        if let Some(p) = known.products.get(&i) {
            if let Some(own) = self.own_product(p, known) {
                return Some(own.span);
            }
            let tested = [0, 1].map(|k| p.tests.iter().any(|t| t.1 == k));
            return Some(of(p.factors[0])?.times(of(p.factors[1])?, tested));
        }
        if known.words[i as usize] {
            return self.span_of_word(i, known);
        }
        Some(match &self.insts[i as usize].op {
            Op::Bin(Bin::Mul, a, b) if a == b => of(*a)?.squared(),
            Op::Bin(Bin::Mul, a, b) => of(*a)?.times(of(*b)?, [false; 2]),
            Op::Bin(Bin::Add, a, b) => of(*a)?.plus(of(*b)?),
            Op::Bin(Bin::Sub, a, b) => of(*a)?.plus(of(*b)?.negated()),
            Op::Bin(Bin::SDiv, a, b) if known.ordinary.is_some() => {
                of(*a)?.over_an_ordinary(of(*b)?, self.never_minus_nothing(*b, known).is_some())
            }
            Op::Bin(Bin::SDiv, a, b) => of(*a)?.over(of(*b)?),
            Op::Select(_, a, b) => match (of(*a), of(*b)) {
                (Some(x), Some(y)) => x.joined(y),
                (x, y) => x.or(y)?,
            },
            Op::Phi(arms) => arms.iter().filter_map(|x| of(x.0)).reduce(Span::joined)?,
            Op::Cast(Cast::Bitcast, x) => of(*x)?,
            Op::Cast(kind @ (Cast::UiToFp | Cast::SiToFp), x) => {
                let near = self.span_of_whole(*x, *kind == Cast::SiToFp);
                if known.ordinary.is_some() { near.of_a_count() } else { near }
            }
            Op::Call(..) => self.span_of_call(i, known)?,
            _ => self.span_of_given(i, known)?,
        })
    }

    fn span_of_word(&self, i: u32, known: &Known) -> Option<Span> {
        let of = |v: V| self.span_of(v, known);
        let whole = |v: V| self.int_value(v).map(|k| k as u32);
        Some(match &self.insts[i as usize].op {
            Op::Cast(Cast::Bitcast, x) if self.float_type(*x) => of(*x)?,
            Op::Phi(arms) => arms.iter().filter_map(|x| of(x.0)).reduce(Span::joined)?,
            Op::Select(_, a, b) => match (of(*a), of(*b)) {
                (Some(x), Some(y)) => x.joined(y),
                (x, y) => x.or(y)?,
            },
            Op::Bin(Bin::And, x, k) if whole(*k) == Some(!SIGN) => of(*x)?.size(),
            Op::Bin(Bin::Xor, x, k) if whole(*k) == Some(SIGN) => of(*x)?.negated(),
            Op::Bin(Bin::Or, x, k) if whole(*k) == Some(SIGN) => of(*x)?.size().negated(),
            _ => match u32::try_from(self.upper_bound(V::Inst(i), WORDS)) {
                Ok(most) if most < f32::INFINITY.to_bits() => Span { low: 0.0, ..Span::of_bits(most) },
                _ => self.span_of_given(i, known)?,
            },
        })
    }

    fn span_of_whole(&self, x: V, signed: bool) -> Span {
        let TypeDef::Int(bits) = self.types[self.type_of(x).0 as usize] else { return Span::ANY };
        let most = if bits == 32 { self.upper_bound(x, WORDS) as f64 } else { f64::from(bits).exp2() };
        let half = f64::from(bits - 1).exp2();
        match signed {
            true if bits != 32 || most >= half => Span::about(-half, half, false, ROUNDING),
            _ => Span::about(0.0, most, false, ROUNDING),
        }
    }

    fn span_of_call(&self, i: u32, known: &Known) -> Option<Span> {
        let (name, args) = self.call_of(V::Inst(i))?;
        let of = |k: usize| args.get(k).map_or(Some(Span::ANY), |&v| self.span_of(v, known));
        let code = args.first().and_then(|&v| self.int_value(v));
        let apart = [false; 2];
        Some(match (name, code) {
            ("dx.op.unary.f32", Some(code)) if known.ordinary.is_some() => {
                of(1)?.of_an_ordinary(code, code == 25 && self.never_minus_nothing(args[1], known).is_some())
            }
            ("dx.op.unary.f32", Some(code)) => of(1)?.of_one(code),
            ("dx.op.binary.f32", Some(35)) => of(1)?.most(of(2)?),
            ("dx.op.binary.f32", Some(36)) => of(1)?.least(of(2)?),
            ("dx.op.tertiary.f32", Some(46)) => of(1)?.times(of(2)?, apart).plus(of(3)?),
            (_, Some(code @ 54..=56)) if name.starts_with("dx.op.dot") => {
                let n = code as usize - 52;
                let mut sum = Span::of_bits(0);
                for k in 1..=n {
                    sum = sum.plus(of(k)?.times(of(k + n)?, apart));
                }
                sum
            }
            ("dx.op.waveReadLaneFirst.f32", _) => of(1)?,
            _ => self.span_of_given(i, known)?,
        })
    }

    fn signs_that_matter(&self, order: &[usize], known: &Known) -> Vec<bool> {
        let kind = |v: V| &self.types[self.type_of(v).0 as usize];
        let whole = |v: V| matches!(kind(v), TypeDef::Int(bits) if *bits > 1);
        let real = |v: V| matches!(kind(v), TypeDef::Half | TypeDef::Float | TypeDef::Double);
        let may_be_nothing = |v: V| !self.float_type(v) || self.span_of(v, known).unwrap_or(Span::ANY).zero();
        let named = |f: u32, args: &[V]| (self.funcs[f as usize].name.as_str(), args.first().and_then(|&v| self.int_value(v)));
        let mut matter = vec![false; self.insts.len()];
        let mut work = Vec::new();
        let mark = |v: V, matter: &mut [bool], work: &mut Vec<u32>| {
            if let V::Inst(j) = v
                && !std::mem::replace(&mut matter[j as usize], true)
            {
                work.push(j);
            }
        };
        let mut stored = Vec::new();
        for i in order.iter().flat_map(|&b| &self.blocks[b].body).copied() {
            let op = &self.insts[i as usize].op;
            match op {
                Op::Bin(Bin::SDiv, _, under) if real(*under) => mark(*under, &mut matter, &mut work),
                Op::Store(p, v) => stored.push((self.held_in(*p), *v)),
                Op::Bin(Bin::And | Bin::Or | Bin::Xor | Bin::Shl | Bin::LShr | Bin::AShr, ..)
                | Op::Cast(Cast::Trunc | Cast::ZExt | Cast::SExt | Cast::FpTrunc | Cast::Bitcast, _)
                | Op::Phi(_)
                | Op::Select(..) => {}
                Op::Call(f, args) if effect(&self.funcs[*f as usize]) == Effect::Writes => {
                    args.iter().for_each(|&v| mark(v, &mut matter, &mut work));
                }
                Op::Call(f, args) => match named(*f, args) {
                    (name, Some(25)) if name.starts_with("dx.op.unary.") => mark(args[1], &mut matter, &mut work),
                    (name, _) if name.starts_with("dx.op.waveReadLane") || name.starts_with("dx.op.quad") => {}
                    (_, Some(51..=53 | 131)) => {}
                    _ => args.iter().filter(|&&v| whole(v)).for_each(|&v| mark(v, &mut matter, &mut work)),
                },
                _ => {
                    for_each_operand(op, |v| {
                        if whole(v) {
                            mark(v, &mut matter, &mut work);
                        }
                    });
                    if matches!(op, Op::AtomicRmw(..) | Op::CmpXchg(..)) {
                        mark(V::Inst(i), &mut matter, &mut work);
                    }
                }
            }
        }
        while let Some(i) = work.pop() {
            if let Some(p) = known.products.get(&i) {
                let square = p.factors[0] == p.factors[1];
                for (k, &factor) in p.factors.iter().enumerate() {
                    if !square && p.tests.iter().all(|t| t.1 != k) {
                        mark(factor, &mut matter, &mut work);
                    }
                }
                continue;
            }
            let next: Vec<V> = match &self.insts[i as usize].op {
                Op::Phi(arms) => arms.iter().map(|x| x.0).collect(),
                Op::Select(_, a, b) => vec![*a, *b],
                Op::Cast(Cast::Trunc | Cast::ZExt | Cast::SExt | Cast::FpTrunc | Cast::Bitcast, x) => vec![*x],
                Op::Bin(op @ (Bin::Add | Bin::Sub), a, b) if real(*a) => {
                    if !may_be_nothing(*a) || !may_be_nothing(*b) {
                        Vec::new()
                    } else if let (Bin::Add, Some(whole)) = (*op, self.never_minus_nothing(V::Inst(i), known)) {
                        whole.map(V::Inst).into_iter().collect()
                    } else {
                        vec![*a, *b]
                    }
                }
                Op::Bin(Bin::And, x, k) if self.magnitude_of(*x, *k) => Vec::new(),
                Op::Bin(_, a, b) => vec![*a, *b],
                Op::Call(f, args) => match named(*f, args) {
                    ("dx.op.unary.f32", Some(6 | 12 | 21 | 23)) => Vec::new(),
                    ("dx.op.tertiary.f32", Some(46)) if !may_be_nothing(args[3]) => Vec::new(),
                    ("dx.op.tertiary.f32", Some(46)) if known.ordinary.is_some() => {
                        match self.never_minus_nothing(V::Inst(i), known) {
                            Some(whole) => whole.map(V::Inst).into_iter().collect(),
                            None => args[1..].to_vec(),
                        }
                    }
                    _ => args.iter().copied().filter(|&v| real(v) || whole(v)).collect(),
                },
                Op::Load(p) | Op::AtomicRmw(_, p, _) | Op::CmpXchg(p, ..) => {
                    let from = self.held_in(*p);
                    let (met, rest): (Vec<_>, Vec<_>) =
                        stored.into_iter().partition(|&(to, _)| from.is_none() || to.is_none() || to == from);
                    stored = rest;
                    met.into_iter().map(|x: (Option<u32>, V)| x.1).collect()
                }
                _ => Vec::new(),
            };
            next.into_iter().for_each(|v| mark(v, &mut matter, &mut work));
        }
        matter
    }

    fn held_in(&self, mut place: V) -> Option<u32> {
        loop {
            place = match place {
                V::Global(g) => return Some(g),
                V::Inst(i) => match self.insts[i as usize].op {
                    Op::Gep(_, base, _) | Op::Cast(Cast::Bitcast, base) => base,
                    _ => return None,
                },
                _ => return None,
            };
        }
    }

    fn magnitude_of(&self, x: V, mask: V) -> bool {
        let of_a_float = |i: u32| matches!(self.insts[i as usize].op, Op::Cast(Cast::Bitcast, f) if self.float_type(f));
        matches!(x, V::Inst(i) if of_a_float(i)) && self.int_value(mask).map(|k| k as u32) == Some(!SIGN)
    }

    fn takes_nothing_for_nan(&self, user: u32, product: V, known: &Known) -> bool {
        let Some((name, args)) = self.call_of(V::Inst(user)) else { return false };
        let other = || args[1..].iter().find(|&&v| v != product).and_then(|&v| self.span_of(v, known));
        match (name, self.int_value(args[0])) {
            ("dx.op.unary.f32", Some(7)) => true,
            ("dx.op.binary.f32", Some(35)) => other().is_some_and(|x| !x.nan && x.low >= 0.0),
            ("dx.op.binary.f32", Some(36)) => other().is_some_and(|x| !x.nan && x.high <= 0.0),
            _ => false,
        }
    }

    pub(super) fn drop_proved_zero_tests(&mut self) -> bool {
        let radeon = crate::emit::host_vendor() == crate::emit::Vendor::Amd;
        if self.blocks.is_empty() || !proved() || radeon && !crate::emit::whole_zero_rule() {
            return false;
        }
        let order = self.dominator_tree().order;
        let known = self.known_in(&order);
        if known.products.is_empty() {
            return false;
        }
        let mut users: Vec<Vec<u32>> = vec![Vec::new(); self.insts.len()];
        for &b in &order {
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Inst(j) = v {
                        users[j as usize].push(i);
                    }
                });
            }
        }
        let signs = self.signs_that_matter(&order, &known);
        let mut with: HashMap<u32, V> = HashMap::new();
        let (mut single, mut roots) = (Vec::new(), Vec::new());
        let held = |b: usize| self.blocks[b].body.iter().map(move |&i| (b, i));
        for (b, i) in order.iter().flat_map(|&b| held(b)).collect::<Vec<_>>() {
            let Some(p) = known.products.get(&i) else { continue };
            let near = p.factors.map(|v| self.span_of(v, &known).unwrap_or(Span::ANY));
            let sign = signs[i as usize];
            let own = self.own_product(p, &known);
            roots.extend(own.as_ref().filter(|own| near[own.root].wild()).map(|own| (p.plain, own.root)));
            let needed = |t: &&(V, usize)| near[t.1].zero() && (sign || own.is_none() && near[1 - t.1].wild());
            let same = p.factors[0] == p.factors[1];
            let left: Vec<(V, usize)> = p.tests.iter().filter(needed).filter(|_| !same).copied().collect();
            if left.is_empty() {
                with.insert(i, p.plain);
            } else if !sign && users[i as usize].iter().all(|&u| self.takes_nothing_for_nan(u, V::Inst(i), &known)) {
                with.insert(i, p.plain);
                self.keep_exact(p.plain);
            } else if let (&[(test, k)], true) = (&left[..], p.tests.len() > 1) {
                single.push((b, i, test, p.in_one.then_some(p.factors[k])));
            }
        }
        let changed = !with.is_empty() || !single.is_empty() || !roots.is_empty();
        if known.ordinary.is_some() && changed {
            crate::emit::fired("PLAIN-PRODUCTS");
        }
        self.keep_one_test(single);
        if !with.is_empty() {
            for blk in &self.blocks {
                for &i in blk.phis.iter().chain(&blk.body) {
                    map_operands(&mut self.insts[i as usize].op, |v| match v {
                        V::Inst(j) => with.get(&j).copied().unwrap_or(v),
                        _ => v,
                    });
                }
            }
        }
        self.hold_roots(roots);
        changed
    }

    fn keep_one_test(&mut self, single: Vec<(usize, u32, V, Option<V>)>) {
        let (bit, zero) = (self.int(1), self.f32(0));
        let mut made: HashMap<(usize, V), V> = HashMap::new();
        let mut ahead: HashMap<u32, u32> = HashMap::new();
        for (b, i, test, apart) in single {
            let test = match apart {
                Some(factor) => *made.entry((b, factor)).or_insert_with(|| {
                    let new = self.insts.len() as u32;
                    self.insts.push(Inst { ty: bit, op: Op::Cmp(pred::OEQ, factor, zero) });
                    ahead.insert(i, new);
                    V::Inst(new)
                }),
                None => test,
            };
            if let Op::Select(both, ..) = &mut self.insts[i as usize].op {
                *both = test;
            }
        }
        if ahead.is_empty() {
            return;
        }
        for blk in &mut self.blocks {
            if blk.body.iter().any(|i| ahead.contains_key(i)) {
                let body = std::mem::take(&mut blk.body);
                blk.body = body.into_iter().flat_map(|i| ahead.get(&i).copied().into_iter().chain([i])).collect();
            }
        }
    }
}
