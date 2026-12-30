// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use super::licm::handle_maker;
use super::{Effect, Module, Op, SLOT_TABLES, Tree, V, map_operands, successors};
use crate::emit::bitcode::{Bin, for_each_operand};
use crate::emit::shader::SLOT_STRIDES_COUNT;

const ROOM: u32 = 56;
const SPARE: u32 = 8;
const FEEDS: usize = 32;
const DEPTH: u32 = 16;

thread_local! {
    static HELD_OFF: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn without_early_asks<T>(f: impl FnOnce() -> T) -> T {
    crate::emit::held_while(&HELD_OFF, f)
}

fn switched_on(name: &str) -> bool {
    std::env::var_os(name).is_none_or(|v| v.to_str().map(str::trim) != Some("0"))
}

pub(crate) fn tables_early() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    !HELD_OFF.get() && *ON.get_or_init(|| switched_on("COROQ_TABLES_EARLY"))
}

pub(crate) fn sizes_once() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    !HELD_OFF.get()
        && *ON.get_or_init(|| switched_on("COROQ_SIZES_ONCE"))
        && !crate::emit::amd_profile().dimensions()
}

struct Shape {
    tree: Tree,
    loops: Vec<u64>,
    made: Vec<usize>,
    effects: Vec<Effect>,
}

struct Picture {
    made: Vec<V>,
    bound: bool,
    asks: Vec<u32>,
}

impl Module {
    pub(super) fn ask_tables_early(&mut self) -> bool {
        self.within_room(Self::raise_tables)
    }

    pub(super) fn ask_sizes_once(&mut self) -> bool {
        self.within_room(Self::raise_sizes)
    }

    fn within_room(&mut self, change: impl Fn(&mut Self, usize) -> usize) -> bool {
        if self.blocks.is_empty() {
            return false;
        }
        let mut whole = self.clone();
        let changes = change(&mut whole, usize::MAX);
        if changes == 0 {
            return false;
        }
        let room = (self.peak_live() + SPARE).max(ROOM);
        if whole.peak_live() <= room {
            *self = whole;
            return true;
        }
        let (mut fits, mut over) = (0, changes);
        let mut kept = None;
        while over - fits > 1 {
            let middle = fits + (over - fits) / 2;
            let mut part = self.clone();
            change(&mut part, middle);
            if part.peak_live() <= room {
                fits = middle;
                kept = Some(part);
            } else {
                over = middle;
            }
        }
        let Some(part) = kept else {
            return false;
        };
        *self = part;
        true
    }

    fn shape_of(&self) -> Option<Shape> {
        let tree = self.dominator_tree();
        let mut loops = vec![0u64; self.blocks.len()];
        for (k, lp) in self.natural_loops(&tree).iter().enumerate() {
            if k as u32 == u64::BITS {
                return None;
            }
            for (held, _) in loops.iter_mut().zip(&lp.inside).filter(|(_, inside)| **inside) {
                *held |= 1 << k;
            }
        }
        Some(Shape { loops, made: self.made_in(&tree), effects: self.effects(), tree })
    }

    fn asks(&self, s: &Shape, wanted: impl Fn(&Self, u32) -> bool) -> Vec<u32> {
        s.tree.order.iter().flat_map(|&b| &self.blocks[b].body).copied().filter(|&i| wanted(self, i)).collect()
    }

    fn raise_tables(&mut self, most: usize) -> usize {
        let Some(mut s) = self.shape_of() else {
            return 0;
        };
        let mut known = HashMap::new();
        let mut raised = HashSet::new();
        for i in self.asks(&s, Self::held_in_table) {
            if raised.len() == most {
                break;
            }
            let to = self.highest(&s, &mut known, i, DEPTH);
            if self.ask_at(&mut s, i, to) {
                raised.insert(i);
            }
        }
        self.keep_parts_only(&s, &raised);
        raised.len()
    }

    fn held_in_table(&self, i: u32) -> bool {
        let Op::Call(_, args) = &self.insts[i as usize].op else {
            return false;
        };
        let bytes = 4 * u64::from(SLOT_STRIDES_COUNT);
        self.fixed_table(i).is_some_and(|table| {
            table == SLOT_TABLES || args.get(2).is_some_and(|&at| self.upper_bound(at, 8) < bytes)
        })
    }

    fn goes_up(&self, s: &Shape, i: u32) -> bool {
        match &self.insts[i as usize].op {
            Op::Bin(Bin::Shl | Bin::LShr | Bin::AShr, ..) => true,
            Op::Call(f, _) if self.funcs[*f as usize].name.strip_prefix("dx.op.").is_some_and(handle_maker) => true,
            _ => self.speculable(&s.effects, i),
        }
    }

    fn highest(&self, s: &Shape, known: &mut HashMap<u32, usize>, i: u32, depth: u32) -> usize {
        let mut from = Vec::new();
        for_each_operand(&self.insts[i as usize].op, |v| {
            if let V::Inst(j) = v {
                from.push(j);
            }
        });
        from.into_iter().map(|j| self.known_at(s, known, j, depth)).fold(0, |to, at| {
            if s.tree.depth[at] > s.tree.depth[to] { at } else { to }
        })
    }

    fn known_at(&self, s: &Shape, known: &mut HashMap<u32, usize>, i: u32, depth: u32) -> usize {
        if let Some(&at) = known.get(&i) {
            return at;
        }
        let at = match depth.checked_sub(1) {
            Some(depth) if self.goes_up(s, i) => self.highest(s, known, i, depth),
            _ => s.made[i as usize],
        };
        known.insert(i, at);
        at
    }

    fn feeds(&self, s: &Shape, v: V, to: usize, found: &mut Vec<u32>, depth: u32) -> bool {
        let V::Inst(i) = v else { return true };
        let at = s.made[i as usize];
        if found.contains(&i) || at != usize::MAX && Self::dominates(&s.tree.idom, at, to) {
            return true;
        }
        if at == usize::MAX || depth == 0 || !self.goes_up(s, i) {
            return false;
        }
        let mut from = Vec::new();
        for_each_operand(&self.insts[i as usize].op, |x| from.push(x));
        if !from.into_iter().all(|x| self.feeds(s, x, to, found, depth - 1)) || found.len() == FEEDS {
            return false;
        }
        found.push(i);
        true
    }

    fn ask_at(&mut self, s: &mut Shape, i: u32, to: usize) -> bool {
        let from = s.made[i as usize];
        if to == from || s.loops[to] & !s.loops[from] != 0 {
            return false;
        }
        let mut needs = Vec::new();
        for_each_operand(&self.insts[i as usize].op, |v| needs.push(v));
        let mut feeds = Vec::new();
        if !needs.into_iter().all(|v| self.feeds(s, v, to, &mut feeds, DEPTH)) {
            return false;
        }
        for j in feeds.into_iter().chain([i]) {
            let from = std::mem::replace(&mut s.made[j as usize], to);
            self.blocks[from].body.retain(|&x| x != j);
            self.blocks[to].body.push(j);
        }
        true
    }

    fn keep_parts_only(&mut self, s: &Shape, asks: &HashSet<u32>) {
        let mut parts: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        let mut with = HashMap::new();
        for &b in &s.tree.order {
            for &i in &self.blocks[b].body {
                let Op::Extract(V::Inst(ask), part) = self.insts[i as usize].op else {
                    continue;
                };
                if !asks.contains(&ask) {
                    continue;
                }
                let held = parts.entry(ask).or_default();
                match held.iter().find(|p| p.0 == part) {
                    Some(&(_, same)) => {
                        with.insert(i, V::Inst(same));
                    }
                    None => held.push((part, i)),
                }
            }
        }
        self.answer_with(&with);
        let moved: HashSet<u32> = parts.values().flatten().map(|p| p.1).collect();
        for &b in &s.tree.order {
            let body = std::mem::take(&mut self.blocks[b].body);
            for i in body.into_iter().filter(|i| !moved.contains(i)) {
                self.blocks[b].body.push(i);
                self.blocks[b].body.extend(parts.get(&i).into_iter().flatten().map(|p| p.1));
            }
        }
    }

    fn size_asked(&self, i: u32) -> Option<(Vec<V>, bool)> {
        let Op::Call(f, args) = &self.insts[i as usize].op else {
            return None;
        };
        if !self.funcs[*f as usize].name.starts_with("dx.op.getDimensions") {
            return None;
        }
        let &[_, handle, level] = &args[..] else {
            return None;
        };
        let (name, held) = self.call_of(handle)?;
        let (from, made) = self.call_of(*held.get(1)?)?;
        let makers = [name, from].map(|n| n.strip_prefix("dx.op.").is_some_and(handle_maker));
        let bound = from == "dx.op.createHandleFromBinding" && matches!(made.get(2), Some(V::Const(_)));
        (makers == [true; 2]).then(|| (made.iter().chain(&held[2..]).copied().chain([level]).collect(), bound))
    }

    fn pictures(&self, s: &Shape) -> Vec<Picture> {
        let mut pictures: Vec<Picture> = Vec::new();
        for i in self.asks(s, |m, i| m.size_asked(i).is_some()) {
            let Some((made, bound)) = self.size_asked(i) else {
                continue;
            };
            match pictures.iter_mut().find(|p| p.made == made) {
                Some(p) => p.asks.push(i),
                None => pictures.push(Picture { made, bound, asks: vec![i] }),
            }
        }
        pictures
    }

    fn raise_sizes(&mut self, most: usize) -> usize {
        let Some(mut s) = self.shape_of() else {
            return 0;
        };
        let mut known = HashMap::new();
        let mut with: HashMap<u32, V> = HashMap::new();
        let mut asked = HashSet::new();
        let mut changed = 0;
        for p in self.pictures(&s) {
            if changed == most {
                break;
            }
            let before = with.len();
            let top = self.highest(&s, &mut known, p.asks[0], DEPTH);
            let every_way = (!p.bound || p.asks.len() == 1).then(|| self.asked_on_every_way(&s, &p.asks));
            let mut left = p.asks;
            let mut raised = false;
            while let Some(&one) = left.first() {
                let (mut to, mut up) = (s.made[one as usize], s.made[one as usize]);
                while up != top && up != 0 {
                    up = s.tree.idom[up];
                    if every_way.as_ref().is_none_or(|e| e[up]) {
                        to = up;
                    }
                }
                raised |= self.ask_at(&mut s, one, to);
                asked.insert(one);
                let at = s.made[one as usize];
                left.retain(|&i| {
                    let below = Self::dominates(&s.tree.idom, at, s.made[i as usize]);
                    if below && i != one {
                        with.insert(i, V::Inst(one));
                    }
                    !below
                });
            }
            changed += usize::from(raised || with.len() > before);
        }
        if changed > 0 {
            self.answer_with(&with);
            self.keep_parts_only(&s, &asked);
        }
        changed
    }

    fn asked_on_every_way(&self, s: &Shape, asks: &[u32]) -> Vec<bool> {
        let mut sure = vec![true; self.blocks.len()];
        let mut again = true;
        while again {
            again = false;
            for &b in s.tree.order.iter().rev() {
                let next = successors(self.blocks[b].term);
                let now = asks.iter().any(|&i| s.made[i as usize] == b)
                    || !next.is_empty() && next.iter().all(|&x| sure[x]);
                again |= now != sure[b];
                sure[b] = now;
            }
        }
        sure
    }

    fn answer_with(&mut self, with: &HashMap<u32, V>) {
        if with.is_empty() {
            return;
        }
        for blk in &mut self.blocks {
            blk.body.retain(|i| !with.contains_key(i));
            for &i in blk.phis.iter().chain(&blk.body) {
                map_operands(&mut self.insts[i as usize].op, |v| match v {
                    V::Inst(j) => with.get(&j).copied().unwrap_or(v),
                    _ => v,
                });
            }
        }
    }
}
