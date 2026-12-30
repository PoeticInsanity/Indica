// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::interp::{Val, Worker};
use super::super::{Module, Op, Term, V, code, for_each_operand};

const MOST_STEPS: u32 = 1 << 16;
const MOST_ROUNDS: u32 = 8;
const CONSTANTS_LOAD: i64 = 59;
const TYPED_LOAD: i64 = 68;
const RAW_LOAD: i64 = 139;
const NOTED_HANDLE: i64 = 216;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Held {
    Bound { class: u32, space: u32, register: u32 },
    Heap(u32),
    Other(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Read {
    Constants,
    Typed(u32),
    Raw,
}

#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub(crate) thread: u32,
    pub(crate) group: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Told {
    pub(crate) counts: Option<[u32; 2]>,
    pub(crate) corners: Option<(u32, [u32; 3])>,
}

pub(crate) struct Walk<'m> {
    m: &'m Module,
    meet: Vec<usize>,
    worker: Worker<'m>,
    vals: Vec<Option<Val>>,
    held: Vec<(Held, u32)>,
}

impl Module {
    pub(crate) fn only_what_groups_ask(&self) -> Module {
        let mut m = self.clone();
        for b in m.blocks_in_order() {
            for i in m.take_body(b) {
                if !matches!(m.op_code(i), Some(code::MESH_VERTEX | code::MESH_PRIMITIVE | code::BARRIER)) {
                    m.put_back(b, i);
                }
            }
        }
        m.drop_unneeded();
        m
    }
}

impl<'m> Walk<'m> {
    pub(crate) fn new(m: &'m Module) -> Self {
        Walk {
            m,
            meet: m.graph().ipdom,
            worker: Worker::new(m),
            vals: vec![None; m.insts.len()],
            held: Vec::new(),
        }
    }

    fn value(&self, v: V) -> Option<Val> {
        match v {
            V::Inst(i) => self.vals.get(i as usize).cloned().flatten(),
            v => self.worker.constant(v),
        }
    }

    fn word(&self, v: V) -> Option<u32> {
        self.value(v)?.bits().map(|x| x as u32)
    }

    pub(crate) fn told(&mut self, place: Place, memory: &mut dyn FnMut(Held, Read, u32) -> u32) -> Option<Told> {
        let m = self.m;
        self.vals.iter_mut().for_each(|v| *v = None);
        self.held.clear();
        let (mut b, mut from, mut steps) = (0usize, Some(usize::MAX), 0u32);
        let mut rounds = vec![0u32; m.blocks.len()];
        let mut told = Told::default();
        loop {
            let block = m.blocks.get(b)?;
            if let Some(from) = from {
                let mut met = Vec::with_capacity(block.phis.len());
                for &p in &block.phis {
                    let Op::Phi(incoming) = &m.insts[p as usize].op else { return None };
                    met.push((p, incoming.iter().find(|x| x.1 == from).and_then(|x| self.value(x.0))));
                }
                for (p, v) in met {
                    self.vals[p as usize] = v;
                }
            }
            rounds[b] += 1;
            if rounds[b] > MOST_ROUNDS {
                (from, b) = (None, self.past(b, vec![b])?);
                continue;
            }
            for &i in &block.body {
                steps += 1;
                if steps > MOST_STEPS {
                    return None;
                }
                self.vals[i as usize] = self.made(i, place, memory, &mut told)?;
            }
            let next = match block.term? {
                Term::Ret => return Some(told),
                Term::Br(to) => to,
                Term::CondBr(c, yes, no) => match self.word(c) {
                    Some(c) if c & 1 != 0 => yes,
                    Some(_) => no,
                    None => {
                        (from, b) = (None, self.past(b, vec![yes, no])?);
                        continue;
                    }
                },
            };
            (from, b) = (Some(b), next);
        }
    }

    fn past(&mut self, b: usize, mut work: Vec<usize>) -> Option<usize> {
        let to = self.meet[b];
        let after = self.m.blocks.get(to)?;
        let mut between = vec![false; self.m.blocks.len()];
        while let Some(x) = work.pop() {
            if x == to || std::mem::replace(&mut between[x], true) {
                continue;
            }
            let block = &self.m.blocks[x];
            for &i in block.phis.iter().chain(&block.body) {
                if matches!(self.m.op_code(i), Some(code::MESH_COUNTS | code::MESH_INDICES)) {
                    return None;
                }
                self.vals[i as usize] = None;
            }
            match block.term? {
                Term::Ret => return None,
                Term::Br(next) => work.push(next),
                Term::CondBr(_, yes, no) => work.extend([yes, no]),
            }
        }
        between[b] = true;
        for &p in &after.phis {
            let Op::Phi(incoming) = &self.m.insts[p as usize].op else { return None };
            let mut values = incoming.iter().filter(|x| between[x.1]).map(|x| x.0);
            let first = values.next().filter(|&first| values.all(|v| v == first));
            self.vals[p as usize] = first.and_then(|v| self.value(v));
        }
        Some(to)
    }

    fn made(
        &mut self,
        i: u32,
        place: Place,
        memory: &mut dyn FnMut(Held, Read, u32) -> u32,
        told: &mut Told,
    ) -> Option<Option<Val>> {
        let args = self.m.op_args(i);
        let word = |walk: &Self, k: usize| args.get(k).and_then(|&v| walk.word(v));
        let some = |x: u32| Some(Some(Val::S(u64::from(x))));
        match self.m.op_code(i) {
            Some(code::FLAT_THREAD) => some(place.thread),
            Some(code::THREAD_IN_GROUP) => some(if word(self, 1)? == 0 { place.thread } else { 0 }),
            Some(code::GROUP_ID) => some(if word(self, 1)? == 0 { place.group } else { 0 }),
            Some(code::MESH_COUNTS) if told.counts.is_none() => {
                told.counts = Some([word(self, 1)?, word(self, 2)?]);
                Some(None)
            }
            Some(code::MESH_INDICES) if told.corners.is_none_or(|(_, corners)| corners == [0; 3]) => {
                told.corners = Some((word(self, 1)?, [word(self, 2)?, word(self, 3)?, word(self, 4)?]));
                Some(None)
            }
            Some(code::MESH_COUNTS | code::MESH_INDICES) => None,
            Some(code::HANDLE_FROM_BINDING) => {
                let Val::A(range) = self.value(args[1])? else { return None };
                let part = |k: usize| range.get(k).and_then(Val::bits).map(|x| x as u32);
                let held = Held::Bound { class: part(3)? & 0xff, space: part(2)?, register: word(self, 2)? };
                self.hold(held, 0)
            }
            Some(code::HANDLE_FROM_HEAP) => match word(self, 1) {
                Some(slot) => self.hold(Held::Heap(slot), 0),
                None => Some(None),
            },
            Some(NOTED_HANDLE) => {
                let Val::A(noted) = self.value(args[2])? else { return None };
                let kind = noted.get(1)?.bits()? as u32;
                match self.value(args[1]).and_then(|held| held.bits()) {
                    Some(held) => self.hold(self.held.get(held as usize)?.0, kind),
                    None => Some(None),
                }
            }
            Some(CONSTANTS_LOAD) => {
                let row = word(self, 2).map(|row| row.wrapping_mul(16));
                Some(self.loaded(i, &args, (Read::Constants, row, 4), memory))
            }
            Some(TYPED_LOAD) => Some(self.loaded(i, &args, (Read::Typed(0), word(self, 2), 1), memory)),
            Some(RAW_LOAD) => {
                let at = word(self, 2).zip(word(self, 3)).map(|(at, more)| at.wrapping_add(more));
                Some(self.loaded(i, &args, (Read::Raw, at, 4), memory))
            }
            _ => {
                let op = &self.m.insts[i as usize].op;
                if let Op::Select(c, yes, no) = *op {
                    return Some(self.word(c).and_then(|c| self.value(if c & 1 != 0 { yes } else { no })));
                }
                let mut operands = Vec::new();
                for_each_operand(op, |v| {
                    if let V::Inst(x) = v {
                        operands.push((x, self.vals[x as usize].clone()));
                    }
                });
                if operands.iter().any(|x| x.1.is_none()) {
                    return Some(None);
                }
                Some(self.worker.work(i, operands.into_iter()).or_else(|| self.of_a_picture(i, memory)))
            }
        }
    }

    fn of_a_picture(&self, i: u32, memory: &mut dyn FnMut(Held, Read, u32) -> u32) -> Option<Val> {
        self.m.op_code(i)?;
        Some(self.worker.filled(i, |k, _| u64::from(memory(Held::Other(i), Read::Raw, k as u32))))
    }

    fn hold(&mut self, held: Held, kind: u32) -> Option<Option<Val>> {
        let n = self.held.iter().position(|&h| h == (held, kind)).unwrap_or_else(|| {
            self.held.push((held, kind));
            self.held.len() - 1
        });
        Some(Some(Val::S(n as u64)))
    }

    fn loaded(
        &self,
        i: u32,
        args: &[V],
        (read, at, words): (Read, Option<u32>, u64),
        memory: &mut dyn FnMut(Held, Read, u32) -> u32,
    ) -> Option<Val> {
        let (at, handle) = (at?, self.value(*args.get(1)?)?.bits()?);
        let (held, kind) = *self.held.get(handle as usize)?;
        let read = if let Read::Typed(_) = read { Read::Typed(kind) } else { read };
        let mask = match read {
            Read::Raw => self.word(*args.get(4)?)?,
            _ => u32::MAX,
        };
        Some(self.worker.filled(i, |k, _| {
            if k >= words || mask >> k & 1 == 0 {
                return 0;
            }
            let at = if let Read::Typed(_) = read { at } else { at.wrapping_add(4 * k as u32) };
            u64::from(memory(held, read, at))
        }))
    }
}
