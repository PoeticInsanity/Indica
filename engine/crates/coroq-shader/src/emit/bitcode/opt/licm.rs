use std::collections::{HashMap, HashSet};

use super::{Effect, Tree, signed};
use crate::emit::bitcode::{Bin, Module, Op, Term, V, for_each_operand};

const SLOT_TEST_DEPTH: u32 = 12;

pub(super) fn licm_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_LICM").is_none_or(|v| v.to_str().map(str::trim) != Some("0")))
}

pub(super) fn licm_cbuf() -> u32 {
    #[cfg(test)]
    if let Some(level) = TEST_LICM_CBUF.get() {
        return level;
    }
    static LEVEL: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *LEVEL.get_or_init(|| std::env::var("COROQ_LICM_CBUF").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(1))
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_LICM_CBUF: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

pub(super) struct Loop {
    pub(super) header: usize,
    pub(super) inside: Vec<bool>,
    size: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Motion {
    Stays,
    Goes,
    Row,
}

fn goes(yes: bool) -> Motion {
    if yes { Motion::Goes } else { Motion::Stays }
}

fn arithmetic(name: &str) -> bool {
    matches!(
        name.split('.').next().unwrap_or(name),
        "unary"
            | "unaryBits"
            | "binary"
            | "tertiary"
            | "quaternary"
            | "isSpecialFloat"
            | "legacyF16ToF32"
            | "legacyF32ToF16"
            | "makeDouble"
            | "splitDouble"
            | "dot2"
            | "dot3"
            | "dot4"
    )
}

pub(super) fn handle_maker(name: &str) -> bool {
    matches!(name, "createHandleFromHeap" | "createHandleFromBinding" | "annotateHandle")
}

fn keeps_lanes(name: &str) -> bool {
    name == "barrier"
        || matches!(name, "emitIndices" | "setMeshOutputCounts" | "emitStream" | "cutStream")
        || [
            "storeOutput",
            "storeVertexOutput",
            "storePrimitiveOutput",
            "bufferStore",
            "rawBufferStore",
            "textureStore",
            "atomicBinOp",
            "atomicCompareExchange",
        ]
        .iter()
        .any(|p| name.starts_with(p))
}

impl Module {
    pub(super) fn natural_loops(&self, tree: &Tree) -> Vec<Loop> {
        let n = self.blocks.len();
        let mut loops = Vec::new();
        for &h in &tree.order {
            if h == 0 {
                continue;
            }
            let mut stack: Vec<usize> =
                tree.preds[h].iter().copied().filter(|&p| Self::dominates(&tree.idom, h, p)).collect();
            if stack.is_empty() {
                continue;
            }
            let mut inside = vec![false; n];
            inside[h] = true;
            while let Some(x) = stack.pop() {
                if !inside[x] {
                    inside[x] = true;
                    stack.extend(tree.preds[x].iter().copied());
                }
            }
            let size = inside.iter().filter(|&&x| x).count();
            loops.push(Loop { header: h, inside, size });
        }
        loops.sort_by_key(|l| (l.size, l.header));
        loops
    }

    pub(super) fn loop_entry(&self, tree: &Tree, lp: &Loop) -> Option<(usize, bool)> {
        let mut outside = tree.preds[lp.header].iter().copied().filter(|&p| !lp.inside[p]);
        let (Some(from), None) = (outside.next(), outside.next()) else {
            return None;
        };
        match self.blocks[from].term {
            Some(Term::Br(to)) if to == lp.header => Some((from, true)),
            Some(Term::CondBr(_, t, f)) if (t == lp.header) != (f == lp.header) => Some((from, false)),
            _ => None,
        }
    }

    pub(super) fn split_entry(&mut self, from: usize, tree: &mut Tree, loops: &mut [Loop], at: usize) -> usize {
        let header = loops[at].header;
        let pre = self.new_block();
        self.blocks[pre].term = Some(Term::Br(header));
        if let Some(Term::CondBr(c, t, f)) = self.blocks[from].term {
            let to = |x: usize| if x == header { pre } else { x };
            self.blocks[from].term = Some(Term::CondBr(c, to(t), to(f)));
        }
        for k in 0..self.blocks[header].phis.len() {
            let p = self.blocks[header].phis[k];
            if let Op::Phi(incoming) = &mut self.insts[p as usize].op {
                for arm in incoming.iter_mut() {
                    if arm.1 == from {
                        arm.1 = pre;
                    }
                }
            }
        }
        tree.idom.push(from);
        tree.idom[header] = pre;
        tree.depth.push(tree.depth[from] + 1);
        let mut below = vec![header];
        while let Some(x) = below.pop() {
            tree.depth[x] += 1;
            below.extend(tree.children[x].iter().copied());
        }
        tree.preds.push(vec![from]);
        for p in tree.preds[header].iter_mut() {
            if *p == from {
                *p = pre;
            }
        }
        tree.children.push(vec![header]);
        for c in tree.children[from].iter_mut() {
            if *c == header {
                *c = pre;
            }
        }
        if let Some(k) = tree.order.iter().position(|&b| b == header) {
            tree.order.insert(k, pre);
        }
        for (k, lp) in loops.iter_mut().enumerate() {
            let held = k != at && lp.inside[from] && lp.inside[header];
            lp.inside.push(held);
            lp.size += usize::from(held);
        }
        pre
    }

    fn ends_sure(&self, effects: &[Effect], i: u32) -> bool {
        let Op::Call(f, _) = &self.insts[i as usize].op else {
            return false;
        };
        if effects[*f as usize] != Effect::Writes {
            return false;
        }
        let name = self.funcs[*f as usize].name.as_str();
        !keeps_lanes(name.strip_prefix("dx.op.").unwrap_or(name))
    }

    fn sure_blocks(&self, effects: &[Effect], tree: &Tree, lp: &Loop) -> Vec<bool> {
        let mut sure = vec![false; self.blocks.len()];
        let mut at = lp.header;
        while !sure[at] {
            sure[at] = true;
            if self.blocks[at].body.iter().any(|&i| self.ends_sure(effects, i)) {
                break;
            }
            match self.blocks[at].term {
                Some(Term::Br(next)) if lp.inside[next] && next != lp.header && tree.preds[next] == [at] => at = next,
                _ => break,
            }
        }
        sure
    }

    fn motion(&self, effects: &[Effect], i: u32, sure: bool) -> Motion {
        match &self.insts[i as usize].op {
            Op::Bin(Bin::UDiv | Bin::URem, _, by) => goes(self.int_k(*by).is_some_and(|(_, k)| k != 0)),
            Op::Bin(Bin::SDiv, _, by) => {
                goes(self.int_k(*by).is_some_and(|(bits, k)| k != 0 && signed(bits, k) != -1))
            }
            Op::Bin(..) | Op::Cast(..) | Op::Cmp(..) | Op::Select(..) | Op::Extract(..) | Op::Gep(..) => Motion::Goes,
            Op::Load(_) => goes(sure && self.class(effects, i) == Effect::Pure),
            Op::Call(f, args) => {
                if self.class(effects, i) != Effect::Pure {
                    return Motion::Stays;
                }
                if sure {
                    return Motion::Goes;
                }
                let name = self.funcs[*f as usize].name.as_str();
                let name = name.strip_prefix("dx.op.").unwrap_or(name);
                let level = licm_cbuf();
                if arithmetic(name) {
                    Motion::Goes
                } else if level >= 1
                    && name.starts_with("cbufferLoadLegacy")
                    && args.get(2).is_some_and(|&row| self.int_k(row).is_some())
                {
                    Motion::Row
                } else {
                    goes(level >= 2 && handle_maker(name))
                }
            }
            Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) | Op::Phi(_) => Motion::Stays,
        }
    }

    fn invariant(&self, i: u32, inside: &[bool], def_block: &[usize], idom: &[usize], target: usize) -> bool {
        let mut ok = true;
        for_each_operand(&self.insts[i as usize].op, |v| {
            if let V::Inst(j) = v {
                let b = def_block[j as usize];
                if b == usize::MAX || inside[b] || !Self::dominates(idom, b, target) {
                    ok = false;
                }
            }
        });
        ok
    }

    fn tests_slot_tables(&self, c: V) -> bool {
        let mut seen = HashSet::new();
        let mut work = vec![(c, 0)];
        while let Some((v, depth)) = work.pop() {
            let V::Inst(i) = v else { continue };
            if !seen.insert(i) {
                continue;
            }
            if self.fixed_read(i, false) {
                return true;
            }
            if depth < SLOT_TEST_DEPTH {
                for_each_operand(&self.insts[i as usize].op, |x| work.push((x, depth + 1)));
            }
        }
        false
    }

    fn under_slot_test(&self, b: usize, tree: &Tree, inside: &[bool], tested: &mut HashMap<usize, bool>) -> bool {
        let mut x = b;
        loop {
            let p = tree.idom[x];
            if p == x || p == usize::MAX || !inside[p] {
                return false;
            }
            if let Some(Term::CondBr(c, t, f)) = self.blocks[p].term
                && t != f
                && (x == t || x == f)
                && tree.preds[x] == [p]
                && *tested.entry(p).or_insert_with(|| self.tests_slot_tables(c))
            {
                return true;
            }
            x = p;
        }
    }

    pub(super) fn licm(&mut self) -> bool {
        if self.blocks.is_empty() {
            return false;
        }
        let effects = self.effects();
        let mut tree = self.dominator_tree();
        let mut loops = self.natural_loops(&tree);
        if loops.is_empty() {
            return false;
        }
        let mut def_block = vec![usize::MAX; self.insts.len()];
        for &b in &tree.order {
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                def_block[i as usize] = b;
            }
        }
        let mut moved = false;
        for at in 0..loops.len() {
            let Some((from, plain)) = self.loop_entry(&tree, &loops[at]) else {
                continue;
            };
            let mut pre = plain.then_some(from);
            let sure = self.sure_blocks(&effects, &tree, &loops[at]);
            let blocks: Vec<usize> = tree.order.iter().copied().filter(|&b| loops[at].inside[b]).collect();
            let mut tested = HashMap::new();
            loop {
                let mut again = false;
                for &b in &blocks {
                    let mut sure_here = sure[b];
                    let body = std::mem::take(&mut self.blocks[b].body);
                    let mut kept = Vec::with_capacity(body.len());
                    for i in body {
                        if self.ends_sure(&effects, i) {
                            sure_here = false;
                        }
                        let motion = self.motion(&effects, i, sure_here);
                        let leaves = motion != Motion::Stays
                            && self.invariant(i, &loops[at].inside, &def_block, &tree.idom, pre.unwrap_or(from))
                            && (motion == Motion::Goes || !self.under_slot_test(b, &tree, &loops[at].inside, &mut tested));
                        if !leaves {
                            kept.push(i);
                            continue;
                        }
                        let to = match pre {
                            Some(p) => p,
                            None => {
                                let p = self.split_entry(from, &mut tree, &mut loops, at);
                                pre = Some(p);
                                p
                            }
                        };
                        self.blocks[to].body.push(i);
                        def_block[i as usize] = to;
                        again = true;
                    }
                    self.blocks[b].body = kept;
                }
                if !again {
                    break;
                }
                moved = true;
            }
        }
        moved
    }
}
