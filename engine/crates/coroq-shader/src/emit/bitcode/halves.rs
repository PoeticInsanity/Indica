// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap, HashSet};

use super::interp;
use super::pairs::{BARRIER, GROUP_SPACE};
use super::{Bin, Cast, Module, Op, Rmw, Term, Ty, TypeDef, V, for_each_operand, pred, successors};
use cells::{Cells, Group, Lanes, Meeting, Sure};

mod cells;
#[cfg(test)]
#[path = "halves_tests.rs"]
mod tests;

const LANE: u8 = 1;
const GROUP: u8 = 2;
const MEMORY: u8 = 4;
const HANDED: u8 = 8;
const SHARED: u8 = 16;
const TURNS: u8 = 32;
const WAVE: u8 = 64;
const UAV_FENCES: i64 = 2 | 4;
const GROUP_FENCE: i64 = 8;
const ANY_WAIT: i64 = i64::MAX;
const EXCHANGE: i64 = 8;
const GROUP_ATOMICS: i64 = 100;
const COUNTERS: i64 = 200;
const RAW_BUFFER: i64 = 11;
const STRUCTURED_BUFFER: i64 = 12;
const SUM_DEPTH: usize = 6;
const CONSOLE_WAVE: usize = 64;
const HALF: usize = 32;
const PAIRS_COUNTER: &str = "lane_pairs";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    Read,
    Write,
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Unit {
    Cells,
    Bytes(u32),
}

impl Unit {
    fn spans(self) -> bool {
        matches!(self, Unit::Bytes(_))
    }
}

struct Access {
    block: usize,
    at: usize,
    name: &'static str,
    what: Use,
    joins: Option<i64>,
    fence: i64,
    view: u32,
    place: Vec<V>,
    chosen: Vec<u32>,
    unit: Unit,
    values: Vec<V>,
    when: Vec<(V, bool)>,
    from: u8,
}

impl Access {
    fn fence_index(&self) -> usize {
        usize::from(self.fence == GROUP_FENCE)
    }
}

struct Numbers<'m> {
    m: &'m Module,
    turning: HashSet<u32>,
    of: HashMap<u32, u32>,
    known: HashMap<Vec<u64>, u32>,
    from: Vec<u8>,
}

impl<'m> Numbers<'m> {
    fn new(m: &'m Module, rpo: &[usize]) -> Self {
        let turns = |&&b: &&usize| m.comes_back_to(b, &[]);
        let turning = rpo.iter().filter(turns).flat_map(|&b| m.blocks[b].phis.iter().copied()).collect();
        let mut all = Self { m, turning, of: HashMap::new(), known: HashMap::new(), from: Vec::new() };
        let mut steps: Vec<(u32, u32)> = Vec::new();
        for &i in rpo.iter().flat_map(|&b| m.blocks[b].phis.iter().chain(&m.blocks[b].body)) {
            let n = all.number(V::Inst(i));
            for_each_operand(&m.insts[i as usize].op, |v| steps.extend(matches!(v, V::Inst(_)).then(|| (n, inst_of(v)))));
        }
        let steps: Vec<(usize, usize)> =
            steps.into_iter().filter_map(|(n, i)| all.of.get(&i).map(|&k| (n as usize, k as usize))).collect();
        let mut grows = true;
        while grows {
            grows = false;
            for &(n, k) in &steps {
                let more = all.from[n] | all.from[k];
                grows |= more != all.from[n];
                all.from[n] = more;
            }
        }
        all
    }

    fn fresh(&mut self, key: Vec<u64>, from: u8) -> u32 {
        let next = self.from.len() as u32;
        match self.known.entry(key) {
            std::collections::hash_map::Entry::Occupied(n) => *n.get(),
            std::collections::hash_map::Entry::Vacant(n) => {
                n.insert(next);
                self.from.push(from);
                next
            }
        }
    }

    fn number(&mut self, v: V) -> u32 {
        let i = match v {
            V::Const(c) => return self.fresh(vec![0, u64::from(c)], 0),
            V::Global(g) => return self.fresh(vec![1, u64::from(g)], 0),
            V::Func(f) => return self.fresh(vec![2, u64::from(f)], 0),
            V::Inst(i) => i,
        };
        if let Some(&n) = self.of.get(&i) {
            return n;
        }
        let op = &self.m.insts[i as usize].op;
        let code = self.m.dx_code(i);
        let own = match code {
            Some(93 | 95 | 96) => LANE,
            Some(94) => GROUP,
            Some(110 | 111 | 121 | 136) => LANE,
            Some(113..=120 | 122 | 123 | 135) => WAVE,
            Some(66 | 68 | 139) => MEMORY,
            Some(70 | 78 | 79) => MEMORY | HANDED,
            _ => 0,
        };
        let alone = match op {
            Op::Phi(_) | Op::Load(_) | Op::AtomicRmw(..) | Op::CmpXchg(..) | Op::Store(..) => true,
            Op::Call(_, args) => match code {
                Some(66 | 68 | 139) => !self.m.read_only(args[1]),
                Some(70 | 78 | 79) => true,
                None => true,
                _ => false,
            },
            _ => false,
        };
        if matches!(op, Op::Phi(_)) {
            let turns = if self.turning.contains(&i) { TURNS } else { 0 };
            let n = self.fresh(vec![3, u64::from(i)], turns);
            self.of.insert(i, n);
            return n;
        }
        let mut key = vec![4, std::mem::discriminant(op).hash_of(), code.unwrap_or(-1) as u64];
        match op {
            Op::Bin(b, ..) => key.push(*b as u64),
            Op::Cast(c, _) => key.push(*c as u64),
            Op::Cmp(p, ..) => key.push(u64::from(*p)),
            Op::Extract(_, k) => key.push(u64::from(*k)),
            Op::Call(f, _) => key.push(u64::from(*f)),
            _ => {}
        }
        if alone {
            key.push(u64::from(i) | 1 << 40);
        }
        let mut values = Vec::new();
        for_each_operand(op, |v| values.push(v));
        let mut from = own | if alone { SHARED } else { 0 };
        for v in values {
            let k = self.number(v);
            from |= self.from[k as usize];
            key.push(u64::from(k));
        }
        from |= match op {
            Op::Load(_) => MEMORY,
            Op::AtomicRmw(..) | Op::CmpXchg(..) => MEMORY | HANDED,
            _ => 0,
        };
        let n = self.fresh(key, from);
        self.of.insert(i, n);
        n
    }
}

fn inst_of(v: V) -> u32 {
    if let V::Inst(i) = v { i } else { u32::MAX }
}

trait HashOf {
    fn hash_of(&self) -> u64;
}

impl<T: std::hash::Hash> HashOf for T {
    fn hash_of(&self) -> u64 {
        use std::hash::Hasher;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut h);
        h.finish()
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Halves {
    pub told: Vec<String>,
    pub shown: Vec<String>,
    pub listed: usize,
    pub two_lists: usize,
    pub two_views: usize,
    pub read_first: usize,
    pub between_waves: usize,
    pub read_again: usize,
    pub unwaited: usize,
}

#[derive(Clone, Copy)]
struct Two {
    r: usize,
    w: usize,
    after: bool,
    before: bool,
}

struct Met {
    two: Two,
    shared: bool,
    meeting: Meeting,
}

type Tests = Vec<(V, bool)>;

struct Flow<'a> {
    preds: &'a [Vec<usize>],
    idom: &'a [usize],
    joins: HashMap<u32, usize>,
}

struct Reach {
    from: (usize, usize),
    until: usize,
    heads: Vec<bool>,
}

impl Reach {
    fn has(&self, to: &Access, first: &[usize]) -> bool {
        let later = to.block == self.from.0 && to.at > self.from.1 && to.at < self.until;
        later || self.heads[to.block] && to.at < first[to.block]
    }
}

impl Module {
    #[cfg(test)]
    fn halves(&self, one_wave: bool, lds: u32) -> Halves {
        self.shared_cells(one_wave, lds, 0)
    }

    pub(crate) fn shared_cells(&self, one_wave: bool, lds: u32, show: usize) -> Halves {
        let size = interp::group(self).unwrap_or([64, 1, 1]);
        let wave = interp::lanes_of(self).map_or(CONSOLE_WAVE, |(_, wave)| wave.unwrap_or(HALF as u32) as usize);
        let wave = if one_wave { wave } else { CONSOLE_WAVE };
        let (rpo, preds, idom) = self.analyze();
        let mut numbers = Numbers::new(self, &rpo);
        let ways = self.ways(&rpo, &preds, &idom);
        let mut found: Vec<Access> = Vec::new();
        for &b in &rpo {
            for (at, &i) in self.blocks[b].body.iter().enumerate() {
                let own = match self.insts[i as usize].op {
                    Op::Load(p) | Op::Store(p, _) | Op::AtomicRmw(_, p, _) | Op::CmpXchg(p, ..) => self.own_word(p, i64::from(lds)),
                    _ => false,
                };
                let Some(mut a) = (if own { None } else { self.access(i, &mut numbers) }) else { continue };
                a.chosen = a.place.iter().map(|&p| numbers.number(p)).collect();
                a.from = a.chosen.iter().fold(0, |f, &n| f | numbers.from[n as usize]);
                (a.block, a.at) = (b, at);
                a.when.clone_from(&ways[b]);
                found.push(a);
            }
        }
        let first = [UAV_FENCES, GROUP_FENCE].map(|fence| {
            let first = |b| self.sync_after(b, 0, one_wave, fence);
            (0..self.blocks.len()).map(first).collect::<Vec<usize>>()
        });
        let heads: Vec<usize> = rpo.iter().copied().filter(|&b| self.comes_back_to(b, &[])).collect();
        let apart = first.each_ref().map(|first| heads.iter().copied().filter(|&b| self.comes_back_to(b, first)).collect());
        let first = |a: &Access| &first[a.fence_index()][..];
        let reach: Vec<Reach> = found.iter().map(|a| self.unsynced(a, first(a), one_wave, a.fence)).collect();
        let waits: Vec<usize> = (0..self.blocks.len()).map(|b| self.sync_after(b, 0, false, ANY_WAIT)).collect();
        let in_step: Vec<Reach> = found.iter().map(|a| self.unsynced(a, &waits, false, ANY_WAIT)).collect();
        let nowhere = vec![usize::MAX; self.blocks.len()];
        let ever: Vec<Reach> = found.iter().map(|a| self.unsynced(a, &nowhere, false, 0)).collect();
        let (mut two_views, mut listed, mut two_lists, mut read_first, mut read_again, mut unwaited) = (0, 0, 0, 0, 0, 0);
        let mut pairs: Vec<Two> = Vec::new();
        for i in 0..found.len() {
            for j in i..found.len() {
                let (r, w) = if found[j].what == Use::Read { (j, i) } else { (i, j) };
                let (a, b) = (&found[r], &found[w]);
                if b.what == Use::Read || a.fence != b.fence || a.joins.is_some() && a.joins == b.joins {
                    continue;
                }
                let (after, mut before) = (reach[w].has(a, first(a)), reach[r].has(b, first(b)));
                let again = i != j && a.what != Use::Write && a.view == b.view;
                read_again += usize::from(again);
                unwaited += usize::from(again && (after || before));
                let parted = !ever[w].has(a, &nowhere) && !ever[r].has(b, &nowhere);
                if !after && !before && i != j && !(parted && a.view == b.view) {
                    continue;
                }
                if a.view != b.view {
                    two_views += 1;
                    continue;
                }
                if a.what == Use::Read && before && !in_step[r].has(b, &waits) {
                    read_first += 1;
                    before = false;
                    if !after {
                        continue;
                    }
                }
                pairs.push(Two { r, w, after, before });
            }
        }
        let group = Group { size, one_wave, wave, next: false };
        let mut lanes = Lanes::new(self, group, [&apart[0], &apart[1]], &ways, i64::from(lds), &mut numbers);
        pairs.retain(|p| !lanes.one_or_the_other(&found[p.r], &found[p.w]));
        let mut used: Vec<usize> = pairs.iter().flat_map(|p| [p.r, p.w]).collect();
        used.sort_unstable();
        used.dedup();
        let asked: Vec<&Access> = used.iter().map(|&k| &found[k]).collect();
        let (cells, names) = (lanes.cells(&asked), lanes.names());
        let at = |k: usize| used.binary_search(&k).expect("a cell of each");
        let mut met: Vec<Met> = Vec::new();
        for two in pairs {
            let [x, y] = [two.r, two.w].map(|k| (&found[k], &cells[at(k)]));
            let Some(meeting) = group.meet(x, y, two.after && x.0.what == Use::Read) else { continue };
            if meeting.sure == Sure::ListedTwice {
                listed += usize::from(two.r != two.w);
                continue;
            }
            if meeting.sure <= Sure::Perhaps && x.1.counted_apart(y.1) {
                two_lists += 1;
                continue;
            }
            met.push(Met { two, shared: false, meeting });
        }
        let across = |m: &Met, group: &Group, cells: &[Cells]| {
            let [x, y] = [m.two.r, m.two.w].map(|k| (&found[k], &cells[at(k)]));
            m.meeting.sure >= Sure::AtTimes && group.meet_across(x, y)
        };
        for m in &mut met {
            m.shared = across(m, &group, &cells);
        }
        let view = |m: &Met| found[m.two.r].fence == UAV_FENCES;
        if met.iter().any(|m| view(m) && !m.shared && m.meeting.sure >= Sure::AtTimes) {
            let group = Group { next: true, ..group };
            let cells = Lanes::new(self, group, [&apart[0], &apart[1]], &ways, i64::from(lds), &mut numbers).cells(&asked);
            for m in met.iter_mut().filter(|m| view(m)) {
                m.shared |= across(m, &group, &cells);
            }
        }
        let all = met.len();
        met.retain(|m| !(view(m) && m.shared));
        let between_waves = all - met.len();
        let mut shown = Vec::new();
        if show != 0 {
            let mut lanes = Lanes::new(self, group, [&apart[0], &apart[1]], &ways, i64::from(lds), &mut numbers);
            for m in met.iter().filter(|m| m.meeting.sure >= Sure::Perhaps).take(show) {
                shown.extend([m.two.r, m.two.w].iter().flat_map(|&k| lanes.shown(&found[k], &m.meeting)));
            }
        }
        let mut lines: BTreeMap<String, (usize, String)> = BTreeMap::new();
        for Met { two: Two { r: i, w: j, after, before }, shared, meeting } in met {
            let [x, y] = [i, j].map(|k| &cells[at(k)]);
            let (r, w) = (&found[i], &found[j]);
            let lost = x.lost().or(y.lost()).and_then(|n| names.get(&n));
            let known = x.known() && y.known();
            let order = match (r.what, after, before) {
                _ if i == j => "several lanes at once",
                (Use::Read, false, false) => "read on one side of a test and written on the other",
                (_, false, false) => "written on both sides of a test",
                (Use::Read, true, true) => "read after write and before",
                (Use::Read, true, _) => "read after write",
                (Use::Read, ..) => "write after read",
                _ => "write after write",
            };
            let line = format!(
                "{order}, {} {}, {}{}{} ({} / {}",
                r.name,
                w.name,
                if meeting.halves { "two waves" } else { "one wave" },
                if shared { " as two of the title's" } else { "" },
                match (meeting.sure, lost) {
                    (Sure::Always, _) => String::new(),
                    (Sure::AtTimes, _) => " at times".to_owned(),
                    (Sure::Oddly, _) => " with odd constants".to_owned(),
                    (_, _) if !known => " perhaps, not worked out".to_owned(),
                    (_, None) => " perhaps".to_owned(),
                    (_, Some(by)) => format!(" perhaps by {by}"),
                },
                origin(r.from),
                origin(w.from),
            );
            lines.entry(line).or_insert_with(|| (0, meeting.to_string())).0 += 1;
        }
        let told = lines.into_iter().map(|(l, (n, eg))| format!("{n} x {l}; {eg})")).collect();
        Halves { told, shown, listed, two_lists, two_views, read_first, between_waves, read_again, unwaited }
    }

    fn access(&self, i: u32, numbers: &mut Numbers<'_>) -> Option<Access> {
        let group = |p: V| match p {
            V::Inst(g) if self.space_of(p) == Some(GROUP_SPACE) => match &self.insts[g as usize].op {
                Op::Gep(_, base, to) => match &to[..] {
                    [first, rest @ ..] if !rest.is_empty() && self.int_value(*first) == Some(0) => Some((*base, rest.to_vec())),
                    _ => Some((*base, to.clone())),
                },
                _ => None,
            },
            _ => None,
        };
        let code = self.dx_code(i);
        let (name, what, view, place, values) = match (code, &self.insts[i as usize].op) {
            (Some(66), Op::Call(_, a)) => ("texture read", Use::Read, a[1], a[3..6].to_vec(), vec![]),
            (Some(68), Op::Call(_, a)) => ("buffer read", Use::Read, a[1], a[2..4].to_vec(), vec![]),
            (Some(139), Op::Call(_, a)) => ("raw read", Use::Read, a[1], a[2..4].to_vec(), vec![]),
            (Some(67), Op::Call(_, a)) => ("texture write", Use::Write, a[1], a[2..5].to_vec(), self.kept(&a[5..10])),
            (Some(69), Op::Call(_, a)) => ("buffer write", Use::Write, a[1], a[2..4].to_vec(), self.kept(&a[4..9])),
            (Some(140), Op::Call(_, a)) => ("raw write", Use::Write, a[1], a[2..4].to_vec(), self.kept(&a[4..9])),
            (Some(78), Op::Call(_, a)) => ("atomic", Use::Both, a[1], a[3..6].to_vec(), vec![a[6]]),
            (Some(79), Op::Call(_, a)) => ("exchange", Use::Both, a[1], a[2..5].to_vec(), vec![a[5], a[6]]),
            (Some(70), Op::Call(_, a)) => ("counter", Use::Both, a[1], vec![], vec![]),
            (None, op) => {
                let (name, what, p, values) = match *op {
                    Op::Load(p) => ("group read", Use::Read, p, vec![]),
                    Op::Store(p, v) => ("group write", Use::Write, p, vec![v]),
                    Op::AtomicRmw(_, p, v) => ("group atomic", Use::Both, p, vec![v]),
                    Op::CmpXchg(p, c, v) => ("group atomic", Use::Both, p, vec![c, v]),
                    _ => return None,
                };
                let (base, to) = group(p)?;
                (name, what, base, to, values)
            }
            _ => return None,
        };
        let joins = match (code, &self.insts[i as usize].op) {
            (Some(78), Op::Call(_, args)) => self.int_value(args[2]).filter(|&k| k != EXCHANGE),
            (Some(70), _) => Some(COUNTERS),
            (None, Op::AtomicRmw(op, ..)) if *op != Rmw::Xchg => Some(GROUP_ATOMICS + *op as i64),
            _ => None,
        };
        let mut a = Access {
            block: 0,
            at: 0,
            name,
            what,
            joins,
            fence: if code.is_none() { GROUP_FENCE } else { UAV_FENCES },
            view: 0,
            place,
            chosen: Vec::new(),
            unit: Unit::Cells,
            values,
            when: Vec::new(),
            from: 0,
        };
        if code.is_none() {
            a.view = numbers.number(view);
            return Some(a);
        }
        let kind = self.properties(view).map(|p| p.0);
        if what == Use::Read && self.read_only(view) {
            return None;
        }
        if name.starts_with("texture") {
            a.view = self.number_of_view(view, numbers);
            return Some(a);
        }
        match kind.map(|k| k & 0xff) {
            Some(RAW_BUFFER) => a.place.truncate(1),
            Some(STRUCTURED_BUFFER) => a.place.truncate(2),
            _ if name == "buffer read" || name == "buffer write" => a.place.truncate(1),
            _ => {}
        }
        if matches!(kind.map(|k| k & 0xff), Some(RAW_BUFFER | STRUCTURED_BUFFER)) {
            a.unit = Unit::Bytes(self.bytes_of(i, &a));
        } else if kind.is_some_and(|k| k & 0xff == 10) {
            a.place.truncate(1);
        }
        a.view = self.number_of_view(view, numbers);
        Some(a)
    }

    fn number_of_view(&self, view: V, numbers: &mut Numbers<'_>) -> u32 {
        match view {
            V::Inst(h) => match &self.insts[h as usize].op {
                Op::Call(_, a) if self.dx_code(h) == Some(216) => numbers.number(a[1]),
                _ => numbers.number(view),
            },
            v => numbers.number(v),
        }
    }

    fn kept(&self, values_and_mask: &[V]) -> Vec<V> {
        let (mask, values) = values_and_mask.split_last().expect("a mask after the values");
        let mask = self.int_value(*mask).unwrap_or(15);
        values.iter().enumerate().filter(|(k, _)| mask >> k & 1 != 0).map(|(_, &v)| v).collect()
    }

    fn bytes_of(&self, i: u32, a: &Access) -> u32 {
        let wide = |t: Ty| matches!(self.types[t.0 as usize], TypeDef::Int(64) | TypeDef::Double);
        let one = |t: Ty| if wide(t) { 8 } else { 4 };
        let Op::Call(_, args) = &self.insts[i as usize].op else { return 4 };
        let mask = match self.dx_code(i) {
            Some(139) => args.get(4),
            Some(140) => args.get(8),
            _ => None,
        };
        let count = mask.and_then(|&m| self.int_value(m)).map_or(1, |m| 32 - (m as u32 & 15).leading_zeros());
        let field = match &self.types[self.insts[i as usize].ty.0 as usize] {
            TypeDef::Struct(_, fields) => fields.first().copied(),
            _ => a.values.first().map(|&v| self.type_of(v)),
        };
        count.max(1) * field.map_or(4, one)
    }

    fn own_word(&self, ptr: V, lds: i64) -> bool {
        let of_the_pairs = |base: V| matches!(base, V::Global(g) if self.globals[g as usize].name == PAIRS_COUNTER);
        let counter = matches!(ptr, V::Inst(i) if matches!(self.insts[i as usize].op, Op::Gep(_, base, _) if of_the_pairs(base)));
        counter || self.place_of(ptr).is_some_and(|at| self.lowest_of(at, SUM_DEPTH) >= lds)
    }

    fn lowest_of(&self, v: V, deep: usize) -> i64 {
        if let Some(k) = self.int_value(v) {
            return k;
        }
        let (V::Inst(i), 1..) = (v, deep) else { return 0 };
        match self.insts[i as usize].op {
            Op::Bin(Bin::Add, a, b) => self.lowest_of(a, deep - 1).wrapping_add(self.lowest_of(b, deep - 1)),
            Op::Bin(Bin::Or, a, b) if self.int_value(a).is_some() || self.int_value(b).is_some() => {
                self.lowest_of(a, deep - 1).wrapping_add(self.lowest_of(b, deep - 1))
            }
            _ => 0,
        }
    }

    fn ways(&self, rpo: &[usize], preds: &[Vec<usize>], idom: &[usize]) -> Vec<Tests> {
        let once = rpo.iter().filter(|&&b| !self.blocks[b].phis.is_empty() && !self.comes_back_to(b, &[]));
        let joins = once.flat_map(|&b| self.blocks[b].phis.iter().map(move |&i| (i, b))).collect();
        let flow = Flow { preds, idom, joins };
        let mut ways = vec![Vec::new(); self.blocks.len()];
        for &b in rpo {
            ways[b] = self.ways_to(b, &flow);
        }
        ways
    }

    fn tests_above(&self, b: usize, flow: &Flow<'_>, work: &mut Tests) {
        let mut at = b;
        while flow.idom[at] != at && flow.idom[at] != usize::MAX {
            let above = flow.idom[at];
            if let Some(Term::CondBr(c, t, f)) = self.blocks[above].term
                && t != f
                && flow.preds[at] == [above]
            {
                work.push((c, at == t));
            }
            at = above;
        }
    }

    fn told_by(&self, v: V, fits: &dyn Fn(i64) -> bool, flow: &Flow<'_>, work: &mut Tests) -> V {
        let unfit = |v: V| self.int_value(v).is_some_and(|x| !fits(x));
        let mut at = v;
        while let V::Inst(i) = at {
            at = match (&self.insts[i as usize].op, flow.joins.get(&i)) {
                (Op::Phi(ways), Some(&join)) => {
                    let mut left = ways.iter().filter(|way| !unfit(way.0));
                    let (Some(&(v, from)), None) = (left.next(), left.next()) else { return at };
                    self.tests_above(from, flow, work);
                    if let Some(Term::CondBr(c, t, f)) = self.blocks[from].term
                        && t != f
                    {
                        work.push((c, t == join));
                    }
                    v
                }
                (&Op::Select(c, x, y), _) if unfit(x) != unfit(y) => {
                    work.push((c, unfit(y)));
                    if unfit(y) { x } else { y }
                }
                (&Op::Cast(how @ (Cast::SExt | Cast::ZExt), c), _) if matches!(self.types[self.type_of(c).0 as usize], TypeDef::Int(1)) => {
                    let yes = if matches!(how, Cast::SExt) { -1 } else { 1 };
                    work.extend((fits(yes) != fits(0)).then(|| (c, fits(yes))));
                    return at;
                }
                _ => return at,
            };
        }
        at
    }

    fn ways_to(&self, b: usize, flow: &Flow<'_>) -> Tests {
        let mut work = Vec::new();
        self.tests_above(b, flow, &mut work);
        let mut found: Tests = Vec::new();
        while let Some((c, so)) = work.pop() {
            if found.contains(&(c, so)) {
                continue;
            }
            found.push((c, so));
            let V::Inst(i) = c else { continue };
            match self.insts[i as usize].op {
                Op::Bin(Bin::And, a, b) if so => work.extend([(a, true), (b, true)]),
                Op::Bin(Bin::Or, a, b) if !so => work.extend([(a, false), (b, false)]),
                Op::Bin(Bin::Xor, a, b) => match (self.int_value(a), self.int_value(b)) {
                    (_, Some(k)) => work.push((a, so != (k & 1 != 0))),
                    (Some(k), _) => work.push((b, so != (k & 1 != 0))),
                    _ => {}
                },
                Op::Cmp(how @ (pred::EQ | pred::NE), a, b) => {
                    let so = so == (how == pred::EQ);
                    for (v, k) in [(a, b), (b, a)] {
                        if let Some(k) = self.int_value(k) {
                            let _ = self.told_by(v, &|x| (x == k) == so, flow, &mut work);
                        }
                    }
                }
                Op::Phi(_) | Op::Select(..) => {
                    let last = self.told_by(c, &|x| (x & 1 != 0) == so, flow, &mut work);
                    work.extend(matches!(last, V::Inst(_)).then_some((last, so)));
                }
                _ => {}
            }
        }
        found
    }

    fn comes_back_to(&self, b: usize, first: &[usize]) -> bool {
        let ordered = |x: usize| first.get(x).is_some_and(|&at| at != usize::MAX);
        let mut seen = vec![false; self.blocks.len()];
        let mut work = if ordered(b) { Vec::new() } else { vec![b] };
        while let Some(x) = work.pop() {
            for &t in successors(self.blocks[x].term).iter() {
                if t == b {
                    return true;
                }
                if !std::mem::replace(&mut seen[t], true) && !ordered(t) {
                    work.push(t);
                }
            }
        }
        false
    }

    fn sync_after(&self, b: usize, start: usize, one_wave: bool, fence: i64) -> usize {
        let orders = |i: u32| match &self.insts[i as usize].op {
            Op::Call(_, args) if self.dx_code(i) == Some(BARRIER) => {
                let mode = args.get(1).and_then(|&m| self.int_value(m)).unwrap_or(0);
                mode & fence != 0 && (one_wave || self.barrier_waits(i))
            }
            _ => false,
        };
        self.blocks[b].body.iter().skip(start).position(|&i| orders(i)).map_or(usize::MAX, |k| start + k)
    }

    fn unsynced(&self, a: &Access, first: &[usize], one_wave: bool, fence: i64) -> Reach {
        let until = self.sync_after(a.block, a.at + 1, one_wave, fence);
        let mut heads = vec![false; self.blocks.len()];
        let mut work = if until == usize::MAX { vec![a.block] } else { Vec::new() };
        while let Some(b) = work.pop() {
            for &t in successors(self.blocks[b].term).iter() {
                if !std::mem::replace(&mut heads[t], true) && first[t] == usize::MAX {
                    work.push(t);
                }
            }
        }
        Reach { from: (a.block, a.at), until, heads }
    }
}

fn origin(from: u8) -> String {
    let all = [(LANE, "lane"), (GROUP, "group"), (MEMORY, "memory"), (HANDED, "atomic"), (WAVE, "wave"), (TURNS, "loop")];
    let parts: Vec<&str> = all.iter().filter(|p| from & p.0 != 0).map(|p| p.1).collect();
    if parts.is_empty() { "one place".to_owned() } else { parts.join("+") }
}
