// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};

use super::{FINITE, Known, Product, ROUNDING, SIGN, SMALLEST, Span, TABLED};
use crate::emit::bitcode::opt::{Effect, Module, Op, V, effect, for_each_operand};
use crate::emit::bitcode::{Attr, Bin, Cast, Inst, pred};

const LARGEST_HALF: f64 = 65_519.0;
const HALF_ENDS: i64 = 0x7C00;
const LARGEST_ROOT: u32 = 0x5F00_0000;
const LARGEST_NUMBER: u32 = 0x7F7F_FFFF;
const MOST_PARTS: usize = 8;
const DEEP: u32 = 8;
const TARGETS_OF_A_SURFACE: usize = 5;
const UNIT: Span = Span { low: -1.001, high: 1.001, nan: false };
const SHARE: Span = Span { low: 0.0, high: 1.0, nan: false };

const READS_OF_IMAGES: [&str; 8] = [
    "dx.op.sample.f32",
    "dx.op.sampleBias.f32",
    "dx.op.sampleGrad.f32",
    "dx.op.sampleLevel.f32",
    "dx.op.textureGather.f32",
    "dx.op.textureGather.i32",
    "dx.op.textureLoad.f32",
    "dx.op.textureLoad.i32",
];

const READS_OF_LANES: [&str; 3] = ["dx.op.waveReadLane", "dx.op.quadReadLane", "dx.op.quadOp"];

impl Span {
    pub(super) fn of_a_count(self) -> Self {
        let most = |x: f64| if x.abs() > LARGEST_HALF { FINITE.copysign(x) } else { x };
        Self { low: most(self.low), high: most(self.high), nan: self.nan }
    }

    pub(super) fn over_an_ordinary(self, under: Self, never_minus: bool) -> Self {
        if !under.zero() && !under.nan {
            let ends = [1.0 / under.low, 1.0 / under.high];
            let inverse = Self::about(ends[0].min(ends[1]), ends[0].max(ends[1]), false, ROUNDING);
            return self.times(inverse, [false; 2]);
        }
        let low = if never_minus && under.low >= 0.0 { 0.0 } else { f64::NEG_INFINITY };
        self.times(Self { low, high: f64::INFINITY, nan: under.nan }, [false; 2])
    }

    pub(super) fn of_an_ordinary(self, code: i64, never_minus: bool) -> Self {
        let Self { low, high, nan } = self;
        let nan = nan || low < 0.0;
        let power = |x: f64| if x == FINITE { x } else { x.clamp(-300.0, 300.0).exp2() };
        let root = |x: f64| if x == FINITE { x } else { x.max(0.0).sqrt() };
        match code {
            21 => Self::about(power(low), power(high), self.nan, TABLED),
            23 => {
                let least = if low < SMALLEST { f64::NEG_INFINITY } else { low.log2() - TABLED };
                let most = if high == FINITE { 128.0 } else { high.max(SMALLEST).log2() + TABLED };
                Self::about(least, most, nan, TABLED)
            }
            24 => Self::about(root(low), root(high), nan, TABLED),
            25 if low < SMALLEST && !never_minus => Self { nan, ..Self::ANY },
            25 => {
                let most = if low < SMALLEST { f64::INFINITY } else { 1.0 / low.sqrt() };
                Self::about(1.0 / high.max(SMALLEST).sqrt(), most, nan, TABLED)
            }
            83..=86 => self.plus(self.negated()),
            _ => self.of_one(code),
        }
    }

    fn too_large_for_a_half(self) -> bool {
        self.wild() || [self.low, self.high].iter().any(|x| x.abs() > LARGEST_HALF && x.abs() != FINITE)
    }
}

struct Root {
    of: V,
    parts: Vec<V>,
}

pub(super) struct Own {
    pub(super) span: Span,
    pub(super) root: usize,
}

pub(super) struct Ordinary {
    drawn: Vec<bool>,
    kept: Vec<(Option<u32>, V)>,
    torn: Vec<bool>,
    users: Vec<u32>,
    roots: HashMap<u32, Root>,
}

impl Module {
    fn describes_a_surface(&self) -> bool {
        let target = |i: u32| match self.call_of(V::Inst(i)) {
            Some((name, args)) if name.starts_with("dx.op.storeOutput.") => self.int_value(args[1]),
            _ => None,
        };
        let written = self.blocks.iter().flat_map(|blk| &blk.body).filter_map(|&i| target(i));
        let colours = written.filter(|&id| self.targets.contains(&(id as u32)));
        colours.collect::<HashSet<_>>().len() >= TARGETS_OF_A_SURFACE
    }

    fn image_of(&self, mut handle: V) -> (V, V) {
        while let Some(("dx.op.annotateHandle", args)) = self.call_of(handle) {
            handle = args[1];
        }
        match self.call_of(handle) {
            Some((name, args)) if name.starts_with("dx.op.createHandleFrom") => (args[1], args[2]),
            _ => (handle, handle),
        }
    }

    fn f32_of(&self, v: V) -> Option<f32> {
        self.float_bits(v).map(f32::from_bits)
    }

    fn nothing(&self, v: V) -> bool {
        self.f32_of(v) == Some(0.0)
    }

    fn product_in(&self, v: V) -> Option<([V; 2], Option<V>)> {
        let V::Inst(i) = v else { return None };
        match self.insts[i as usize].op {
            Op::Bin(Bin::Mul, x, y) if self.float_type(v) => Some(([x, y], None)),
            Op::Select(..) => self.product_under_tests(i).map(|p| (p.factors, None)),
            Op::Call(..) => match self.call_of(v)? {
                ("dx.op.tertiary.f32", &[code, x, y, more]) if self.int_value(code) == Some(46) => Some(([x, y], Some(more))),
                _ => None,
            },
            _ => None,
        }
    }

    fn opened_from_a_share(&self, i: u32) -> Option<V> {
        let twice = |v: V| match self.op_of(v) {
            Some(&Op::Bin(Bin::Add, x, y)) if x == y => Some(x),
            _ => match self.product_in(v)? {
                ([x, y], None) if self.f32_of(y) == Some(2.0) => Some(x),
                ([x, y], None) if self.f32_of(x) == Some(2.0) => Some(y),
                _ => None,
            },
        };
        let less = |v: V, by: f32| if by == 1.0 { twice(v) } else { None };
        match self.insts[i as usize].op {
            Op::Bin(Bin::Add, x, y) => match (self.f32_of(x), self.f32_of(y)) {
                (_, Some(by)) => less(x, -by),
                (Some(by), _) => less(y, -by),
                _ => None,
            },
            Op::Bin(Bin::Sub, x, y) => less(x, self.f32_of(y)?),
            Op::Call(..) => match self.product_in(V::Inst(i))? {
                ([x, y], Some(more)) if self.f32_of(more) == Some(-1.0) => match (self.f32_of(x), self.f32_of(y)) {
                    (_, Some(2.0)) => Some(x),
                    (Some(2.0), _) => Some(y),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    }

    fn read_behind(&self, v: V) -> Option<u32> {
        match self.op_of(self.bare(v)) {
            Some(&Op::Extract(V::Inst(from), _)) if self.call_of(V::Inst(from)).is_some() => Some(from),
            _ => None,
        }
    }

    fn reads_behind(&self, v: V, depth: u32, found: &mut HashSet<u32>) {
        let v = self.bare(v);
        if let Some(from) = self.read_behind(v) {
            found.insert(from);
            return;
        }
        let Some(depth) = depth.checked_sub(1) else { return };
        let mut behind = |x: V| self.reads_behind(x, depth, found);
        match self.op_of(v) {
            Some(&Op::Bin(_, x, y) | &Op::Select(_, x, y)) => [x, y].into_iter().for_each(behind),
            Some(op @ Op::Call(..)) => self.made_from(op).into_iter().for_each(&mut behind),
            _ => {}
        }
    }

    fn asked_whether_ordinary(&self, i: u32) -> [Option<V>; 2] {
        let bits = |v: V| self.int_value(v).map(|k| k as u32).or_else(|| self.float_bits(v));
        let special = |v: V| bits(v).is_some_and(|k| k & !SIGN >= LARGEST_NUMBER && k != u32::MAX);
        let held = |v: V, by: V| match self.op_of(v) {
            Some(&Op::Bin(Bin::Sub, x, k)) if bits(k).is_some() => Some(x).filter(|_| special(k) || special(by)),
            _ => Some(v).filter(|_| special(by)),
        };
        match self.insts[i as usize].op {
            Op::Cmp(pred::ORD | pred::UNO, x, y) => [Some(x), Some(y)],
            Op::Cmp(_, x, y) if x == y => [Some(x), None],
            Op::Cmp(_, x, y) => [held(x, y), held(y, x)],
            Op::Call(..) => match self.call_of(V::Inst(i)) {
                Some(("dx.op.isSpecialFloat.f32", args)) => [args.get(1).copied(), None],
                _ => [None; 2],
            },
            _ => [None; 2],
        }
    }

    pub(crate) fn reads_that_may_be_wild(&self) -> Vec<bool> {
        let body = || self.blocks.iter().flat_map(|blk| &blk.body).copied();
        let image = |i: u32| match self.call_of(V::Inst(i)) {
            Some((name, args)) if READS_OF_IMAGES.contains(&name) => Some(self.image_of(args[1])),
            _ => None,
        };
        let shares = body().filter_map(|i| self.opened_from_a_share(i)).filter_map(|v| image(self.read_behind(v)?));
        let shares: HashSet<(V, V)> = shares.collect();
        let painted = self.describes_a_surface();
        let mut wild = vec![false; self.insts.len()];
        for i in body() {
            wild[i as usize] |= !painted && image(i).is_some_and(|image| !shares.contains(&image));
            let mut found = HashSet::new();
            self.asked_whether_ordinary(i).into_iter().flatten().for_each(|v| self.reads_behind(v, DEEP, &mut found));
            found.into_iter().for_each(|from| wild[from as usize] = true);
        }
        wild
    }

    fn bare(&self, v: V) -> V {
        self.bare_and_sign(v).0
    }

    fn bare_and_sign(&self, mut v: V) -> (V, [bool; 2]) {
        let whole = |v: V| self.int_value(v).map(|k| k as u32);
        let [mut size, mut turned] = [false; 2];
        loop {
            let (inner, sized, turns) = match self.op_of(v) {
                Some(&Op::Cast(Cast::Bitcast, x)) => (x, false, false),
                Some(&Op::Bin(Bin::Sub, zero, x)) if self.nothing(zero) => (x, false, true),
                Some(&Op::Bin(Bin::And, x, k)) if whole(k) == Some(!SIGN) => (x, true, false),
                Some(&Op::Bin(Bin::Xor, x, k)) if whole(k) == Some(SIGN) => (x, false, true),
                Some(Op::Call(..)) => match self.call_of(v) {
                    Some(("dx.op.unary.f32", &[code, x])) if self.int_value(code) == Some(6) => (x, true, false),
                    _ => return (v, [size, turned]),
                },
                _ => return (v, [size, turned]),
            };
            turned ^= turns && !size;
            size |= sized;
            v = inner;
        }
    }

    fn squares_in(&self, sum: V) -> Option<Vec<V>> {
        let (mut parts, mut work) = (Vec::new(), vec![sum]);
        while let Some(v) = work.pop() {
            if parts.len() + work.len() > MOST_PARTS {
                return None;
            }
            if self.nothing(v) {
                continue;
            }
            if let Some(&Op::Bin(Bin::Add, x, y)) = self.op_of(v) {
                work.extend([x, y]);
                continue;
            }
            let ([x, y], more) = self.product_in(v)?;
            if self.bare_and_sign(x) != self.bare_and_sign(y) {
                return None;
            }
            parts.push(self.bare(x));
            work.extend(more);
        }
        Some(parts).filter(|parts| !parts.is_empty())
    }

    pub(super) fn ordinary_in(&self, order: &[usize]) -> Option<Ordinary> {
        if !crate::emit::by_hash::plain_products() {
            return None;
        }
        let (mut kept, mut roots) = (Vec::new(), HashMap::new());
        let mut users = vec![0; self.insts.len()];
        for &i in order.iter().flat_map(|&b| self.blocks[b].phis.iter().chain(&self.blocks[b].body)) {
            for_each_operand(&self.insts[i as usize].op, |v| {
                if let V::Inst(j) = v {
                    users[j as usize] += 1;
                }
            });
            match self.insts[i as usize].op {
                Op::Store(p, v) | Op::AtomicRmw(_, p, v) | Op::CmpXchg(p, _, v) => kept.push((self.held_in(p), v)),
                Op::Call(..) => {
                    if let Some(("dx.op.unary.f32", &[code, sum])) = self.call_of(V::Inst(i))
                        && self.int_value(code) == Some(25)
                        && let Some(parts) = self.squares_in(sum)
                    {
                        roots.insert(i, Root { of: self.bare(sum), parts });
                    }
                }
                _ => {}
            }
        }
        Some(Ordinary { drawn: self.reads_that_may_be_wild(), kept, torn: vec![false; self.insts.len()], users, roots })
    }

    fn kept_at<'a>(&self, place: V, ordinary: &'a Ordinary) -> impl Iterator<Item = V> + use<'a> {
        let from = self.held_in(place);
        let same = move |to: Option<u32>| from.is_none() || to.is_none() || to == from;
        ordinary.kept.iter().filter(move |x| same(x.0)).map(|x| x.1)
    }

    fn made_from(&self, op: &Op) -> Vec<V> {
        let args = |op: &Op| match op {
            Op::Call(f, args) => {
                let func = &self.funcs[*f as usize];
                let reads = ["dx.op.cbufferLoad", "dx.op.getDimensions", "dx.op.loadInput"];
                let made = matches!(effect(func), Effect::Pure | Effect::Lanes) && !reads.iter().any(|x| func.name.starts_with(x));
                if made { args[1..].to_vec() } else { Vec::new() }
            }
            _ => Vec::new(),
        };
        match op {
            Op::Extract(from, _) => self.op_of(*from).map(args).unwrap_or_default(),
            op => args(op),
        }
    }

    pub(super) fn words_read_as_numbers(&self, order: &[usize], ordinary: &Ordinary) -> Vec<V> {
        let mut words = Vec::new();
        for &i in order.iter().flat_map(|&b| &self.blocks[b].body) {
            match self.insts[i as usize].op {
                Op::Load(place) if self.float_type(V::Inst(i)) => words.extend(self.kept_at(place, ordinary)),
                Op::Call(..) => {
                    if let Some(("dx.op.legacyF16ToF32", &[_, half])) = self.call_of(V::Inst(i)) {
                        words.push(half);
                    }
                }
                _ => {}
            }
        }
        words.retain(|&v| !self.float_type(v));
        words
    }

    pub(super) fn words_behind(&self, op: &Op, ordinary: &Ordinary) -> Vec<V> {
        let mut words = match op {
            Op::Bin(_, x, y) => vec![*x, *y],
            Op::Cast(_, x) => vec![*x],
            Op::Load(place) => self.kept_at(*place, ordinary).collect(),
            op => self.made_from(op),
        };
        words.retain(|&v| !self.float_type(v));
        words
    }

    pub(super) fn tear(&self, i: u32, known: &mut Known) -> bool {
        let new = known.ordinary.as_ref().is_some_and(|o| !o.torn[i as usize] && self.tears(i, known, o));
        if let Some(ordinary) = known.ordinary.as_mut().filter(|_| new) {
            ordinary.torn[i as usize] = true;
        }
        new
    }

    fn tears(&self, i: u32, known: &Known, ordinary: &Ordinary) -> bool {
        let torn = |v: V| matches!(v, V::Inst(j) if ordinary.torn[j as usize]);
        if self.float_type(V::Inst(i)) {
            return false;
        }
        match &self.insts[i as usize].op {
            Op::Phi(arms) => arms.iter().any(|x| torn(x.0)),
            Op::Select(_, x, y) | Op::Bin(_, x, y) => torn(*x) || torn(*y),
            Op::Cast(Cast::Bitcast, x) if self.float_type(*x) => self.span_of(*x, known).is_some_and(Span::wild),
            Op::Cast(_, x) => torn(*x),
            Op::Load(place) => self.kept_at(*place, ordinary).any(torn),
            Op::Extract(V::Inst(from), _) if ordinary.drawn[*from as usize] => true,
            op => match self.call_of(V::Inst(i)) {
                Some(("dx.op.legacyF32ToF16", args)) => self.span_of(args[1], known).is_some_and(Span::too_large_for_a_half),
                _ => self.made_from(op).into_iter().any(torn),
            },
        }
    }

    pub(super) fn span_of_given(&self, i: u32, known: &Known) -> Option<Span> {
        let Some(ordinary) = &known.ordinary else { return Some(Span::ANY) };
        let of = |v: V| self.span_of(v, known);
        let wild = |v: V| of(v).is_some_and(Span::wild);
        let made = |v: V| matches!(v, V::Inst(_)) && wild(v);
        let unless = |wild: bool| if wild { Span::ANY } else { Span::ORDINARY };
        let float = self.float_type(V::Inst(i));
        let op = &self.insts[i as usize].op;
        Some(match op {
            &Op::Extract(V::Inst(from), _) => match self.call_of(V::Inst(from)) {
                Some(_) if ordinary.drawn[from as usize] => Span::ANY,
                Some((name, _)) if name.starts_with("dx.op.sampleCmp") || name.starts_with("dx.op.textureGatherCmp") => SHARE,
                Some(_) => unless(self.made_from(op).into_iter().any(made)),
                None => Span::ANY,
            },
            Op::Load(place) => match self.kept_at(*place, ordinary).next() {
                Some(_) => self.kept_at(*place, ordinary).filter_map(of).reduce(Span::joined)?,
                None => unless(self.held_in(*place).is_none_or(|g| self.globals[g as usize].init.is_none())),
            },
            Op::Bin(..) if float => Span::ANY,
            Op::Bin(Bin::And, x, y) => unless(of(*x)?.wild() && of(*y)?.wild()),
            Op::Bin(_, x, y) => unless(wild(*x) || wild(*y)),
            Op::Cast(Cast::Trunc | Cast::ZExt | Cast::Bitcast | Cast::FpToUi | Cast::FpToSi, x) => unless(made(*x)),
            Op::Call(f, args) => match self.funcs[*f as usize].name.as_str() {
                "dx.op.legacyF16ToF32" => unless(match args[1] {
                    V::Inst(half) => ordinary.torn[half as usize],
                    half => self.int_value(half).is_none_or(|bits| bits & HALF_ENDS == HALF_ENDS),
                }),
                name if READS_OF_LANES.iter().any(|x| name.starts_with(x)) => of(args[1])?,
                _ => unless(self.made_from(op).into_iter().any(made)),
            },
            _ => Span::ANY,
        })
    }

    pub(super) fn never_minus_nothing(&self, v: V, known: &Known) -> Option<Option<u32>> {
        known.ordinary.as_ref().and_then(|_| self.never_minus(v, known, DEEP))
    }

    fn never_minus(&self, v: V, known: &Known, depth: u32) -> Option<Option<u32>> {
        let nothing = |v: V| self.span_of(v, known).unwrap_or(Span::ANY).zero();
        if let Some(bits) = self.float_bits(v) {
            return (bits != SIGN).then_some(None);
        }
        if !nothing(v) {
            return Some(None);
        }
        let V::Inst(i) = v else { return None };
        if let Some(p) = known.products.get(&i) {
            let square = p.factors[0] == p.factors[1];
            let whole = [0, 1].iter().all(|&k| p.tests.iter().any(|t| t.1 == k) || !nothing(p.factors[k]));
            return if square { Some(None) } else { whole.then_some(Some(i)) };
        }
        let depth = depth.checked_sub(1)?;
        let of = |v: V| self.never_minus(v, known, depth);
        match self.insts[i as usize].op {
            Op::Bin(Bin::Add, x, y) => match (of(y), of(x)) {
                (Some(None), _) | (_, Some(None)) => Some(None),
                (last, first) => last.or(first),
            },
            Op::Bin(Bin::Mul, x, y) if x == y => Some(None),
            Op::Cast(Cast::UiToFp, _) => Some(None),
            Op::Call(..) => match self.call_of(v)? {
                ("dx.op.unary.f32", &[code, _]) if matches!(self.int_value(code), Some(6 | 21)) => Some(None),
                ("dx.op.tertiary.f32", &[code, x, y, more]) if self.int_value(code) == Some(46) => {
                    if x == y { Some(None) } else { of(more) }
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn root_in<'a>(&self, v: V, ordinary: &'a Ordinary) -> Option<&'a Root> {
        let v = match self.op_of(v) {
            Some(&Op::Bin(Bin::Sub, zero, x)) if self.nothing(zero) => x,
            _ => v,
        };
        if let V::Inst(i) = v { ordinary.roots.get(&i) } else { None }
    }

    fn goes_with(&self, v: V, root: &Root, known: &Known, depth: u32) -> bool {
        let v = self.bare(v);
        if v == root.of || root.parts.contains(&v) || self.nothing(v) {
            return true;
        }
        let Some(depth) = depth.checked_sub(1) else { return false };
        let goes = |x: V| self.goes_with(x, root, known, depth);
        let calm = |x: V| !self.span_of(x, known).is_some_and(Span::wild);
        if let Some(([x, y], more)) = self.product_in(v) {
            return more.is_none_or(goes) && (goes(x) && calm(y) || goes(y) && calm(x));
        }
        match self.op_of(v) {
            Some(&Op::Bin(Bin::Add | Bin::Sub, x, y) | &Op::Select(_, x, y)) if self.float_type(v) => goes(x) && goes(y),
            Some(Op::Call(..)) => match self.call_of(v) {
                Some(("dx.op.unary.f32", &[code, x])) => matches!(self.int_value(code), Some(7 | 24)) && goes(x),
                _ => false,
            },
            _ => false,
        }
    }

    pub(super) fn own_product(&self, p: &Product, known: &Known) -> Option<Own> {
        let ordinary = known.ordinary.as_ref()?;
        let wild = |v: V| self.span_of(v, known).is_some_and(Span::wild);
        let ruled_alone = matches!(p.plain, V::Inst(i) if ordinary.users[i as usize] == 1);
        [0, 1].into_iter().filter(|_| ruled_alone).find_map(|k| {
            let (x, root) = (p.factors[1 - k], self.root_in(p.factors[k], ordinary)?);
            if wild(x) || root.parts.iter().any(|&v| wild(v)) || !self.goes_with(x, root, known, DEEP) {
                return None;
            }
            let span = if root.parts.contains(&self.bare(x)) { UNIT } else { Span::ORDINARY };
            Some(Own { span, root: k })
        })
    }

    pub(super) fn hold_roots(&mut self, products: Vec<(V, usize)>) {
        let mut held: HashMap<u32, u32> = HashMap::new();
        for (plain, k) in products {
            let V::Inst(plain) = plain else { continue };
            let Op::Bin(_, x, y) = self.insts[plain as usize].op else { continue };
            let V::Inst(root) = [x, y][k] else { continue };
            let new = V::Inst(self.held_root(root, &mut held));
            if let Op::Bin(_, x, y) = &mut self.insts[plain as usize].op {
                *(if k == 0 { x } else { y }) = new;
            }
        }
        for blk in &mut self.blocks {
            if blk.body.iter().any(|i| held.contains_key(i)) {
                let body = std::mem::take(&mut blk.body);
                blk.body = body.into_iter().flat_map(|i| [Some(i), held.get(&i).copied()].into_iter().flatten()).collect();
            }
        }
    }

    fn held_root(&mut self, root: u32, held: &mut HashMap<u32, u32>) -> u32 {
        if let Some(&made) = held.get(&root) {
            return made;
        }
        let float = self.float();
        let made = if let Op::Bin(op, zero, V::Inst(turned)) = self.insts[root as usize].op {
            let turned = V::Inst(self.held_root(turned, held));
            self.insts.push(Inst { ty: float, op: Op::Bin(op, zero, turned) });
            self.insts.len() as u32 - 1
        } else {
            let most = self.f32(LARGEST_ROOT);
            self.emit_dx_op(0, "binary.f32", Attr::ReadNone, float, 36, &[V::Inst(root), most]);
            self.blocks[0].body.pop().expect("the call just made")
        };
        held.insert(root, made);
        made
    }
}
