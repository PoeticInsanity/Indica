// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::ShaderError;
use crate::gfx10::{self, Fields, Flow, Instruction, Operand};

mod effects;
mod graph;
mod kept_branches;
mod register_set;
mod rename;

pub(crate) use effects::operand_reads;
pub(crate) use graph::{idoms, irreducible_edge, reverse_postorder};

use effects::effects;
use graph::{link, split_irreducible};
use kept_branches::{reads_lanes_in_a_cycle, spare_branches_before_endless_regions};
use register_set::{RegisterSet, slot};
use rename::rename;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reg {
    S(u8),
    Scc,
    V(u8),
}

pub const VCC: u8 = 106;
pub const M0: u8 = 124;
pub const EXEC: u8 = 126;
pub const PARKED: u8 = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Value(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub wave64: bool,
    pub vgprs: u16,
    pub blocks: Vec<Block>,
    pub inputs: Vec<(Reg, Value)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub offset: usize,
    pub preds: Vec<usize>,
    pub phis: Vec<Phi>,
    pub insts: Vec<Inst>,
    pub exit: Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Jump(usize),
    Branch {
        taken: usize,
        not_taken: usize,
    },
    End,
    Indirect,
}

impl Exit {
    pub fn successors(&self) -> Vec<usize> {
        self.targets().collect()
    }

    fn targets(self) -> impl Iterator<Item = usize> {
        let (both, count) = match self {
            Exit::Jump(to) => ([to, to], 1),
            Exit::Branch { taken, not_taken } => ([taken, not_taken], 2),
            Exit::End | Exit::Indirect => ([0, 0], 0),
        };
        both.into_iter().take(count)
    }

    fn retarget(self, f: impl Fn(usize) -> usize) -> Exit {
        match self {
            Exit::Jump(to) => Exit::Jump(f(to)),
            Exit::Branch { taken, not_taken } => {
                Exit::Branch { taken: f(taken), not_taken: f(not_taken) }
            }
            Exit::End | Exit::Indirect => self,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phi {
    pub reg: Reg,
    pub value: Value,
    pub args: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inst {
    pub reads: Vec<(Reg, Value)>,
    pub writes: Vec<(Reg, Value)>,
    pub machine: Instruction,
    pub fields: Fields,
}

impl Inst {
    pub fn read(&self, reg: Reg) -> Option<Value> {
        value_of(&self.reads, reg)
    }

    pub fn write(&self, reg: Reg) -> Option<Value> {
        value_of(&self.writes, reg)
    }

    pub fn name(&self) -> &'static str {
        self.machine.name().unwrap_or_default()
    }
}

fn value_of(list: &[(Reg, Value)], reg: Reg) -> Option<Value> {
    list.iter().find(|entry| entry.0 == reg).map(|entry| entry.1)
}

pub fn build(code: &[u8], wave64: bool, vgprs: u16) -> Result<Program, ShaderError> {
    let lanes = 1 + u8::from(wave64);
    let mut list = gfx10::decode(code)?;
    let flows = flows_of(&list, code.len())?;
    let leaders = leaders_of(&list, &flows);
    let parked = unspill(&mut list, &leaders, &flows, wave64, lanes, vgprs);
    let mut blocks: Vec<Block> = leaders
        .iter()
        .map(|&offset| Block {
            offset,
            preds: Vec::new(),
            phis: Vec::new(),
            insts: Vec::new(),
            exit: Exit::End,
        })
        .collect();
    let block_at = |offset: usize| {
        leaders
            .binary_search(&offset)
            .map_err(|_| ShaderError::Isa { offset, reason: "jump into a block" })
    };
    let mut parked = parked.into_iter().peekable();
    let mut steps = list.into_iter().zip(flows).enumerate().peekable();
    let mut block = 0;
    while let Some((n, (machine, flow))) = steps.next() {
        let at = machine.offset;
        let next = steps.peek().map(|(_, (following, _))| following.offset);
        while leaders.get(block + 1).is_some_and(|&leader| leader <= at) {
            block += 1;
        }
        let name = machine
            .name()
            .ok_or(ShaderError::Unsupported { offset: at, what: "unknown opcode" })?;
        let mut fields = machine.fields(wave64);
        while parked.next_if(|copy| copy.0 < n).is_some() {}
        if let Some((_, to, from)) = parked.next_if(|copy| copy.0 == n) {
            set_parked_codes(&mut fields, to, from);
        }
        if flow != Flow::Next || next.is_none_or(|x| leaders.binary_search(&x).is_ok()) {
            let fall = || {
                next.ok_or(ShaderError::Isa { offset: at, reason: "falls off the code" })
            };
            blocks[block].exit = match flow {
                Flow::Next => Exit::Jump(block_at(fall()?)?),
                Flow::Jump(to) => Exit::Jump(block_at(to)?),
                Flow::Branch(to) => {
                    let (taken, not_taken) = (block_at(to)?, block_at(fall()?)?);
                    if taken == not_taken { Exit::Jump(taken) } else { Exit::Branch { taken, not_taken } }
                }
                Flow::Stop if name == "s_setpc_b64" => Exit::Indirect,
                Flow::Stop => Exit::End,
            };
        }
        let Some((reads, writes)) = effects(&machine, &fields, name, lanes, vgprs)? else {
            continue;
        };
        blocks[block].insts.push(unnumbered(machine, fields, reads, writes));
    }
    link(&mut blocks);
    if !blocks[0].preds.is_empty() {
        return Err(ShaderError::Unsupported { offset: 0, what: "a branch to the program entry" });
    }
    split_irreducible(&mut blocks)?;
    Ok(rename(blocks, wave64, vgprs))
}

fn flows_of(list: &[Instruction], len: usize) -> Result<Vec<Flow>, ShaderError> {
    let before = |at: usize| list[..list.partition_point(|inst| inst.offset < at)].last();
    list.iter().map(|inst| gfx10::control(inst, len, before)).collect()
}

fn leaders_of(list: &[Instruction], flows: &[Flow]) -> Vec<usize> {
    let mut leaders = vec![0];
    for (k, &flow) in flows.iter().enumerate() {
        if let Flow::Jump(to) | Flow::Branch(to) = flow {
            leaders.push(to);
        }
        if flow != Flow::Next
            && let Some(following) = list.get(k + 1)
        {
            leaders.push(following.offset);
        }
    }
    leaders.sort_unstable();
    leaders.dedup();
    leaders
}

fn set_parked_codes(fields: &mut Fields, to: u8, from: u8) {
    if let Fields::Sop { dst: Some(Operand::Scalar { code: dst, .. }), src: sources, .. } = fields
        && let Some(Operand::Scalar { code: source, .. }) = sources.first_mut()
    {
        *dst = to;
        *source = from;
    }
}

fn unnumbered(
    machine: Instruction,
    fields: Fields,
    mut reads: Vec<Reg>,
    writes: Vec<Reg>,
) -> Inst {
    let mut listed = RegisterSet::default();
    for &reg in &reads {
        listed.insert(slot(reg));
    }
    for &reg in &writes {
        if matches!(reg, Reg::V(_)) && listed.insert(slot(reg)) {
            reads.push(reg);
        }
    }
    let unset = |regs: Vec<Reg>| regs.into_iter().map(|reg| (reg, NONE)).collect();
    Inst { machine, fields, reads: unset(reads), writes: unset(writes) }
}

fn unspill(
    list: &mut [gfx10::Instruction],
    leaders: &[usize],
    flows: &[Flow],
    wave64: bool,
    lanes: u8,
    vgprs: u16,
) -> Vec<(usize, u8, u8)> {
    fn parked(inst: &gfx10::Instruction, fields: &Fields) -> Option<(bool, u8, u8, u32)> {
        let Fields::Valu(v) = fields else { return None };
        if v.abs != 0 || v.neg != 0 || v.opsel != 0 || v.clamp || v.omod != 0 || v.sdwa.is_some() || v.dpp.is_some() {
            return None;
        }
        let lane = |op: &Operand| match *op {
            Operand::Const(c @ 128..=191) => Some(u32::from(c) - 128),
            _ => None,
        };
        match (inst.name()?, v.dst?, v.src.as_slice()) {
            ("v_writelane_b32", Operand::Vector { reg, .. }, [Operand::Scalar { code, .. }, k]) if *code < 105 => {
                Some((true, reg, *code, lane(k)?))
            }
            ("v_readlane_b32", Operand::Scalar { code, .. }, [Operand::Vector { reg, .. }, k]) if code < 105 => {
                Some((false, *reg, code, lane(k)?))
            }
            _ => None,
        }
    }
    let mut stores = [false; 256];
    let mut other = [false; 256];
    let mut used = [false; 128];
    let mut parks: Vec<Option<Park>> = Vec::with_capacity(list.len());
    let mut written: Vec<Vec<u8>> = Vec::with_capacity(list.len());
    let mut read: Vec<Vec<u8>> = Vec::with_capacity(list.len());
    for inst in list.iter() {
        let Some(name) = inst.name() else { return Vec::new() };
        let fields = inst.fields(wave64);
        let park = parked(inst, &fields).map(|(save, r, s, lane)| (save, r, s, lane & if wave64 { 63 } else { 31 }));
        let Ok(effects) = effects(inst, &fields, name, lanes, vgprs) else {
            return Vec::new();
        };
        let mut codes = Vec::new();
        let mut from = Vec::new();
        if let Some((reads, writes)) = effects {
            for &reg in &writes {
                if let Reg::S(c) = reg {
                    codes.push(c);
                }
            }
            for &reg in &reads {
                if let Reg::S(c) = reg {
                    from.push(c);
                }
            }
            let relative = name == "v_movrels_b32";
            let n_reads = reads.len();
            for (k, reg) in reads.into_iter().chain(writes).enumerate() {
                if relative && k < n_reads && matches!(reg, Reg::V(_)) {
                    continue;
                }
                match reg {
                    Reg::S(c) => used[usize::from(c)] = true,
                    Reg::V(r) if park.is_some_and(|p| p.1 == r) => stores[usize::from(r)] = true,
                    Reg::V(r) => other[usize::from(r)] = true,
                    Reg::Scc => {}
                }
            }
        }
        parks.push(park);
        written.push(codes);
        read.push(from);
    }
    for (i, park) in parks.iter_mut().enumerate() {
        if park.is_some_and(|p| other[usize::from(p.1)]) {
            *park = None;
        }
        let _ = i;
    }
    if parks.iter().all(Option::is_none) {
        return Vec::new();
    }
    let leader = |i: usize| leaders.binary_search(&list[i].offset).is_ok();
    let mut slots: Vec<(u8, u32)> = parks.iter().flatten().map(|p| (p.1, p.3)).collect();
    slots.sort_unstable();
    slots.dedup();
    let partner = |i: usize| -> Option<usize> {
        let (save, reg, code, lane) = parks[i]?;
        if save {
            let mut j = i + 1;
            while j < list.len() && !leader(j) {
                if parks[j] == Some((true, reg, code + 1, lane + 1)) {
                    return Some(j);
                }
                if parks[j].is_some_and(|p| p.1 == reg && (p.3 == lane || p.3 == lane + 1))
                    || written[j].contains(&code)
                    || written[j].contains(&(code + 1))
                {
                    return None;
                }
                j += 1;
            }
            None
        } else {
            let mut j = i + 1;
            while j < list.len() && !leader(j) {
                if parks[j] == Some((false, reg, code + 1, lane + 1)) {
                    return Some(j);
                }
                if parks[j].is_some_and(|p| p.0 && p.1 == reg && (p.3 == lane || p.3 == lane + 1))
                    || written[j].contains(&code)
                    || written[j].contains(&(code + 1))
                    || read[j].contains(&(code + 1))
                {
                    return None;
                }
                j += 1;
            }
            None
        }
    };
    let mut pairs: Vec<(u8, u32)> = Vec::new();
    for &(reg, lane) in &slots {
        if !wave64 || pairs.iter().any(|&(r, l)| r == reg && l + 1 == lane) || !slots.contains(&(reg, lane + 1)) {
            continue;
        }
        let lower: Vec<usize> = (0..list.len()).filter(|&i| parks[i].is_some_and(|p| (p.1, p.3) == (reg, lane))).collect();
        let upper = parks.iter().flatten().filter(|p| (p.1, p.3) == (reg, lane + 1)).count();
        let partners: Vec<Option<usize>> = lower.iter().map(|&i| partner(i)).collect();
        let mut distinct: Vec<usize> = partners.iter().flatten().copied().collect();
        distinct.sort_unstable();
        distinct.dedup();
        if partners.iter().all(Option::is_some) && distinct.len() == lower.len() && upper == lower.len() {
            pairs.push((reg, lane));
        }
    }
    let past = usize::from(PARKED);
    let mut free = [false; 256];
    for c in (0..105).chain(108..=123) {
        free[c] = !used[c];
    }
    free[past..255].fill(true);
    let take_pair = |free: &mut [bool; 256]| {
        let c = (108..123).chain((0..104).rev()).chain(past..254).find(|&c| free[c] && free[c + 1])?;
        (free[c], free[c + 1]) = (false, false);
        Some(c as u8)
    };
    let mut codes: Vec<((u8, u32), u8)> = Vec::new();
    for &(reg, lane) in &pairs {
        let Some(c) = take_pair(&mut free) else { return Vec::new() };
        codes.push(((reg, lane), c));
        codes.push(((reg, lane + 1), c + 1));
    }
    let graph = BlockGraph::new(list, leaders, flows);
    let candidates: Vec<(u8, u32)> = slots
        .iter()
        .copied()
        .filter(|&(reg, lane)| {
            let near = [lane.wrapping_sub(1), lane, lane + 1].map(|l| pairs.contains(&(reg, l)));
            wave64 && !near.contains(&true) && slots.contains(&(reg, lane + 1))
        })
        .collect();
    let mut webs = site_webs(&candidates, &parks, &partner, &graph);
    let single_codes = |mut left: [bool; 256]| -> Option<Vec<((u8, u32), u8)>> {
        let mut out = Vec::new();
        for &slot in slots.iter().filter(|&&s| !codes.iter().any(|c| c.0 == s)) {
            let c = (108..=123).chain((0..105).rev()).chain(past..255).find(|&c| left[c])?;
            left[c] = false;
            out.push((slot, c as u8));
        }
        Some(out)
    };
    let mut after_webs = free;
    let web_codes: Option<Vec<u8>> = webs.iter().map(|_| take_pair(&mut after_webs)).collect();
    let fitted = web_codes.and_then(|c| Some((c, single_codes(after_webs)?)));
    let singles = match fitted {
        Some((web_codes, singles)) => {
            for (web, c) in webs.iter_mut().zip(web_codes) {
                web.code = c;
            }
            singles
        }
        None => {
            webs.clear();
            let Some(singles) = single_codes(free) else {
                return Vec::new();
            };
            singles
        }
    };
    codes.extend(singles);
    let in_web: Vec<usize> = webs.iter().flat_map(WebPair::sites).collect();
    let code_of = |reg: u8, lane: u32| codes.iter().find(|c| c.0 == (reg, lane)).map(|c| c.1);
    let put = |list: &mut [gfx10::Instruction], i: usize, encoding, opcode: u16, word: u32| {
        list[i] = gfx10::Instruction {
            offset: list[i].offset,
            encoding,
            opcode,
            words: vec![word],
        };
    };
    let field = |code: u8| if code < PARKED { u32::from(code) } else { 0 };
    let mov = |wide: bool, dst: u8, src: u8| 0xBE80_0000 | field(dst) << 16 | (3 + u32::from(wide)) << 8 | field(src);
    const NOP: u32 = 0xBF80_0000;
    let mut edits: Vec<(usize, Option<(bool, u8, u8)>)> = webs.iter().flat_map(|w| w.edits(&parks)).collect();
    for i in 0..list.len() {
        let Some((save, reg, code, lane)) = parks[i] else {
            continue;
        };
        if in_web.contains(&i) {
            continue;
        }
        let Some(slot) = code_of(reg, lane) else { return Vec::new() };
        if pairs.contains(&(reg, lane)) {
            let Some(j) = partner(i) else { return Vec::new() };
            let (at, gone) = if save { (j, i) } else { (i, j) };
            let (dst, src) = if save { (slot, code) } else { (code, slot) };
            edits.push((at, Some((true, dst, src))));
            edits.push((gone, None));
        } else if lane > 0 && pairs.contains(&(reg, lane - 1)) {
        } else {
            let (dst, src) = if save { (slot, code) } else { (code, slot) };
            edits.push((i, Some((false, dst, src))));
        }
    }
    let mut moves = Vec::new();
    for (i, edit) in edits {
        match edit {
            Some((wide, dst, src)) => {
                put(list, i, gfx10::Encoding::Sop1, 3 + u16::from(wide), mov(wide, dst, src));
                moves.push((i, dst, src));
            }
            None => put(list, i, gfx10::Encoding::Sopp, 0, NOP),
        }
    }
    moves.sort_unstable();
    moves
}

type Park = (bool, u8, u8, u32);

#[derive(Debug)]
struct WebPair {
    saves: Vec<(usize, usize)>,
    restores: Vec<(usize, usize)>,
    code: u8,
}

impl WebPair {
    fn sites(&self) -> impl Iterator<Item = usize> + '_ {
        self.saves.iter().chain(&self.restores).flat_map(|&(a, b)| [a, b])
    }

    fn edits(&self, parks: &[Option<Park>]) -> Vec<(usize, Option<(bool, u8, u8)>)> {
        let code_of = |i: usize| parks[i].map_or(0, |p| p.2);
        let mut edits = Vec::new();
        for &(first, second) in &self.saves {
            edits.push((second, Some((true, self.code, code_of(first)))));
            edits.push((first, None));
        }
        for &(first, second) in &self.restores {
            edits.push((first, Some((true, code_of(first), self.code))));
            edits.push((second, None));
        }
        edits
    }
}

struct BlockGraph {
    block_of: Vec<usize>,
    succ: Vec<Vec<usize>>,
}

impl BlockGraph {
    fn new(list: &[gfx10::Instruction], leaders: &[usize], flows: &[Flow]) -> Self {
        let block_of: Vec<usize> = list.iter().map(|i| leaders.partition_point(|&l| l <= i.offset) - 1).collect();
        let mut succ = vec![Vec::new(); leaders.len()];
        let block_at = |offset: usize| leaders.binary_search(&offset).ok();
        for (i, flow) in flows.iter().enumerate() {
            let b = block_of[i];
            let fall = block_of.get(i + 1).copied();
            if fall == Some(b) {
                continue;
            }
            match *flow {
                Flow::Next => succ[b].extend(fall),
                Flow::Jump(t) => succ[b].extend(block_at(t)),
                Flow::Branch(t) => {
                    succ[b].extend(block_at(t));
                    succ[b].extend(fall);
                }
                Flow::Stop => {}
            }
        }
        Self { block_of, succ }
    }
}

fn reach_blocks(graph: &BlockGraph, last_save: &[Option<u64>], entry: u64) -> Vec<u64> {
    let mut reach = vec![0u64; graph.succ.len()];
    reach[0] = entry;
    let mut changed = true;
    while changed {
        changed = false;
        for (b, succ) in graph.succ.iter().enumerate() {
            let out = last_save[b].unwrap_or(reach[b]);
            for &s in succ {
                let seen = reach[s];
                reach[s] |= out;
                changed |= reach[s] != seen;
            }
        }
    }
    reach
}

fn reaching_saves(parks: &[Option<Park>], graph: &BlockGraph, slot: (u8, u32)) -> Option<Vec<(usize, Vec<Option<usize>>)>> {
    let here = |i: usize| parks[i].filter(|p| (p.1, p.3) == slot);
    let saves: Vec<usize> = (0..parks.len()).filter(|&i| here(i).is_some_and(|p| p.0)).collect();
    if saves.len() >= 63 {
        return None;
    }
    let mut last_save: Vec<Option<u64>> = vec![None; graph.succ.len()];
    for (k, &i) in saves.iter().enumerate() {
        last_save[graph.block_of[i]] = Some(1 << k);
    }
    let reach = reach_blocks(graph, &last_save, 1 << saves.len());
    let restores = (0..parks.len()).filter(|&i| here(i).is_some_and(|p| !p.0));
    Some(
        restores
            .map(|r| {
                let b = graph.block_of[r];
                let mut before = saves.iter().enumerate().filter(|&(_, &i)| graph.block_of[i] == b && i < r);
                let bits = before.next_back().map_or(reach[b], |(k, _)| 1 << k);
                let defs = (0..=saves.len()).filter(|k| bits >> k & 1 != 0);
                (r, defs.map(|k| saves.get(k).copied()).collect())
            })
            .collect(),
    )
}

fn root_of(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn site_webs(
    candidates: &[(u8, u32)],
    parks: &[Option<Park>],
    partner: &dyn Fn(usize) -> Option<usize>,
    graph: &BlockGraph,
) -> Vec<WebPair> {
    let mut webs: Vec<WebPair> = Vec::new();
    for &candidate in candidates {
        let claimed: Vec<usize> = webs.iter().flat_map(WebPair::sites).collect();
        let fresh = site_pairs(parks, partner, graph, candidate).into_iter().filter(|web| !web.sites().any(|i| claimed.contains(&i)));
        webs.extend(fresh);
    }
    webs
}

fn restores_read_their_pair(
    restores: &[(usize, usize)],
    reaching: &[(usize, Vec<Option<usize>>)],
    partner: &dyn Fn(usize) -> Option<usize>,
) -> bool {
    let reads = |i: usize| -> Vec<Option<usize>> {
        let mut saves = reaching.iter().find(|r| r.0 == i).map_or_else(Vec::new, |r| r.1.clone());
        saves.sort_unstable();
        saves
    };
    restores.iter().all(|&(first, second)| {
        let mut want: Vec<Option<usize>> = reads(first).iter().map(|d| d.and_then(partner)).collect();
        want.sort_unstable();
        want == reads(second)
    })
}

fn site_pairs(parks: &[Option<Park>], partner: &dyn Fn(usize) -> Option<usize>, graph: &BlockGraph, (reg, lane): (u8, u32)) -> Vec<WebPair> {
    let in_lane = |i: usize, l: u32| parks[i].is_some_and(|p| p.1 == reg && p.3 == l);
    let sites: Vec<usize> = (0..parks.len()).filter(|&i| in_lane(i, lane) || in_lane(i, lane + 1)).collect();
    let at = |i: usize| sites.binary_search(&i).expect("a site of the lanes");
    let is_save = |i: usize| parks[i].is_some_and(|p| p.0);
    let mut parent: Vec<usize> = (0..sites.len()).collect();
    let mut broken = vec![false; sites.len()];
    let join = |parent: &mut [usize], a: usize, b: usize| {
        let (a, b) = (root_of(parent, at(a)), root_of(parent, at(b)));
        parent[a] = b;
    };
    let mut partners = Vec::new();
    for &i in sites.iter().filter(|&&i| in_lane(i, lane)) {
        match partner(i) {
            Some(j) => {
                join(&mut parent, i, j);
                partners.push(j);
            }
            None => broken[at(i)] = true,
        }
    }
    for &j in sites.iter().filter(|&&j| in_lane(j, lane + 1) && !partners.contains(&j)) {
        broken[at(j)] = true;
    }
    let mut reaching: Vec<(usize, Vec<Option<usize>>)> = Vec::new();
    for l in [lane, lane + 1] {
        let Some(found) = reaching_saves(parks, graph, (reg, l)) else {
            return Vec::new();
        };
        reaching.extend(found);
    }
    for (r, defs) in &reaching {
        for def in defs {
            match def {
                Some(d) => join(&mut parent, *r, *d),
                None => broken[at(*r)] = true,
            }
        }
    }
    let mut components: Vec<usize> = (0..sites.len()).map(|k| root_of(&mut parent, k)).collect();
    components.sort_unstable();
    components.dedup();
    let mut webs = Vec::new();
    for component in components {
        let members: Vec<usize> = sites.iter().copied().filter(|&i| root_of(&mut parent, at(i)) == component).collect();
        if members.iter().any(|&i| broken[at(i)]) {
            continue;
        }
        let (saves, restores): (Vec<usize>, Vec<usize>) = members.iter().copied().filter(|&i| in_lane(i, lane)).partition(|&i| is_save(i));
        let (upper_saves, upper_restores): (Vec<usize>, Vec<usize>) =
            members.iter().copied().filter(|&i| in_lane(i, lane + 1)).partition(|&i| is_save(i));
        if saves.is_empty() || restores.is_empty() || saves.len() != upper_saves.len() || restores.len() != upper_restores.len() {
            continue;
        }
        let pairs = |sites: &[usize]| -> Vec<(usize, usize)> { sites.iter().filter_map(|&i| Some((i, partner(i)?))).collect() };
        let restores = pairs(&restores);
        if restores_read_their_pair(&restores, &reaching, partner) {
            webs.push(WebPair { saves: pairs(&saves), restores, code: 0 });
        }
    }
    webs
}

pub(crate) fn rebuilt(
    p: &Program,
    edit: impl FnOnce(&mut Vec<Block>) -> Result<(), &'static str>,
) -> Result<Program, ShaderError> {
    let mut blocks = p.blocks.clone();
    blocks.iter_mut().for_each(|block| block.phis.clear());
    edit(&mut blocks).map_err(|what| ShaderError::Unsupported { offset: 0, what })?;
    renamed(blocks, p.wave64, p.vgprs)
}

fn renamed(mut blocks: Vec<Block>, wave64: bool, vgprs: u16) -> Result<Program, ShaderError> {
    link(&mut blocks);
    split_irreducible(&mut blocks)?;
    Ok(rename(blocks, wave64, vgprs))
}

pub(crate) fn inst_of(machine: Instruction, wave64: bool, vgprs: u16) -> Result<Option<Inst>, ShaderError> {
    let lanes = 1 + u8::from(wave64);
    let name = machine.name().ok_or(ShaderError::Unsupported {
        offset: machine.offset,
        what: "unknown opcode",
    })?;
    let fields = machine.fields(wave64);
    let Some((mut reads, writes)) = effects(&machine, &fields, name, lanes, vgprs)? else {
        return Ok(None);
    };
    for w in writes.iter().filter(|w| matches!(w, Reg::V(_))) {
        if !reads.contains(w) {
            reads.push(*w);
        }
    }
    let unset = |regs: Vec<Reg>| regs.into_iter().map(|r| (r, NONE)).collect();
    Ok(Some(Inst {
        machine,
        fields,
        reads: unset(reads),
        writes: unset(writes),
    }))
}

pub(crate) fn thread_edges(
    p: &Program,
    edges: &[(usize, usize, usize)],
) -> Result<Program, ShaderError> {
    let mut blocks = p.blocks.clone();
    for block in &mut blocks {
        block.phis.clear();
    }
    for &(pred, join, dest) in edges {
        let mut copy = blocks[join].clone();
        copy.exit = Exit::Jump(dest);
        let target = blocks.len();
        match &mut blocks[pred].exit {
            Exit::Jump(t) => *t = target,
            Exit::Branch { taken, not_taken } => {
                if *taken == join {
                    *taken = target;
                }
                if *not_taken == join {
                    *not_taken = target;
                }
            }
            _ => unreachable!("threading an incoming edge"),
        }
        blocks.push(copy);
    }
    link(&mut blocks);
    split_irreducible(&mut blocks)?;
    Ok(rename(blocks, p.wave64, p.vgprs))
}

pub(crate) fn without_early_outs(p: &Program) -> Option<Program> {
    let which = (0..p.blocks.len()).filter_map(|b| Some((b, early_out_continuation(p, b)?))).collect();
    strip(p, which)
}

fn strip(p: &Program, mut which: Vec<(usize, usize)>) -> Option<Program> {
    spare_branches_before_endless_regions(p, &mut which);
    loop {
        if which.is_empty() {
            return None;
        }
        let mut blocks = p.blocks.clone();
        for &(b, next) in &which {
            leave_out(p, &mut blocks, b, next);
        }
        for block in &mut blocks {
            block.phis.clear();
        }
        link(&mut blocks);
        split_irreducible(&mut blocks).ok()?;
        let stripped = rename(blocks, p.wave64, p.vgprs);
        if !gone_on() {
            return Some(stripped);
        }
        let bad = unfit(&stripped);
        if bad.is_empty() {
            return Some(stripped);
        }
        let mark = |b: usize| p.blocks[b].insts.last().map(|i| i.machine.offset);
        let before = which.len();
        which.retain(|&(b, _)| mark(b).is_none_or(|m| !bad.contains(&m)));
        if which.len() == before {
            return None;
        }
    }
}

fn leave_out(p: &Program, blocks: &mut [Block], b: usize, next: usize) {
    blocks[b].exit = Exit::Jump(next);
    if !gone_on() || !is_mark(p, b) {
        blocks[b].insts.pop();
    }
    if let Exit::Branch { taken, not_taken } = p.blocks[b].exit
        && next == taken
        && p.blocks[not_taken].preds == [b]
    {
        blocks[not_taken].insts.clear();
        blocks[not_taken].exit = Exit::End;
    }
}

fn is_mark(p: &Program, b: usize) -> bool {
    p.blocks[b].insts.last().is_some_and(|i| i.name() == "s_cbranch_execz")
}

fn ends_program(p: &Program, b: usize) -> bool {
    p.blocks[b].exit == Exit::End && p.blocks[b].insts.iter().all(|i| matches!(i.fields, crate::gfx10::Fields::Sopp { .. }))
}

fn far_jump_to_end(p: &Program, b: usize) -> bool {
    let block = &p.blocks[b];
    matches!(block.exit, Exit::Jump(target) if ends_program(p, target))
        && block.insts.iter().all(|i| matches!(i.name(), "s_getpc_b64" | "s_add_u32" | "s_addc_u32" | "s_setpc_b64"))
}

fn early_out_continuation(p: &Program, b: usize) -> Option<usize> {
    let Exit::Branch { taken, not_taken } = p.blocks[b].exit else {
        return None;
    };
    match p.blocks[b].insts.last()?.name() {
        "s_cbranch_execz" if ends_program(p, taken) => Some(not_taken),
        "s_cbranch_execnz" if far_jump_to_end(p, not_taken) => Some(taken),
        _ => None,
    }
}

fn follow(copy: &std::collections::HashMap<Value, Value>, mut v: Value) -> Value {
    while let Some(&c) = copy.get(&v) {
        v = c;
    }
    v
}

fn single_source(copy: &std::collections::HashMap<Value, Value>, phi: &Phi) -> Option<Value> {
    let mut one = None;
    for x in phi.args.iter().map(|&a| follow(copy, a)).filter(|&x| x != phi.value) {
        if *one.get_or_insert(x) != x {
            return None;
        }
    }
    one
}

fn copy_through_phis(p: &Program, copy: &mut std::collections::HashMap<Value, Value>) {
    let mut added = true;
    while added {
        added = false;
        for phi in p.blocks.iter().flat_map(|b| &b.phis) {
            if copy.contains_key(&phi.value) || !matches!(phi.reg, Reg::S(_) | Reg::Scc) {
                continue;
            }
            if let Some(one) = single_source(copy, phi) {
                copy.insert(phi.value, one);
                added = true;
            }
        }
    }
}

pub(crate) fn gone_on() -> bool {
    GONE.get()
}

thread_local! {
    static GONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn with_gone<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let before = GONE.replace(on);
    let r = f();
    GONE.set(before);
    r
}

pub(crate) fn with_lane_loop_skips<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let before = LANE_LOOP_SKIPS.replace(on);
    let r = f();
    LANE_LOOP_SKIPS.set(before);
    r
}

thread_local! {
    static LANE_LOOP_SKIPS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn lane_loop_skips() -> bool {
    LANE_LOOP_SKIPS.get()
}

pub(crate) fn stall_guard_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_STALL_GUARD").is_none_or(|v| v.to_str().map(str::trim) != Some("0")))
}

thread_local! {
    static STALL_GUARD_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static STILL_WIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn stall_guard_off() -> bool {
    STALL_GUARD_OFF.get()
}

pub(crate) fn without_stall_guard<R>(f: impl FnOnce() -> R) -> (R, bool) {
    let before = STALL_GUARD_OFF.replace(true);
    let wide = STILL_WIDE.replace(false);
    let r = f();
    STALL_GUARD_OFF.set(before);
    (r, STILL_WIDE.replace(wide))
}

pub(crate) fn note_still_wide() {
    STILL_WIDE.set(true);
}

fn empty_wave_stalls(p: &Program, b: usize, target: usize, first: usize, inside: &[bool]) -> bool {
    use std::collections::{BTreeMap, BTreeSet, HashSet};
    type Facts = (BTreeSet<Value>, BTreeMap<Value, bool>);
    type State = (usize, usize, Facts);
    let n = p.blocks.len();
    let exec = |r: &(Reg, Value)| matches!(r.0, Reg::S(c) if c == EXEC || c == EXEC + 1);
    let empty_mask = |inst: &Inst, facts: &Facts, low: u8| {
        let mut dwords = inst.reads.iter().filter(|r| matches!(r.0, Reg::S(c) if c == low || c == low + 1)).peekable();
        dwords.peek().is_some() && dwords.all(|r| facts.0.contains(&r.1))
    };
    let Some(branch) = p.blocks[b].insts.last() else {
        return false;
    };
    let mut facts: Facts = Default::default();
    facts.0.extend(branch.reads.iter().filter(|r| exec(r)).map(|r| r.1));
    if facts.0.is_empty() {
        return false;
    }
    let step = |(x, from, mut facts): State| -> (bool, Vec<State>) {
        let block = &p.blocks[x];
        let at = block.preds.iter().position(|&q| q == from);
        let merged: Vec<(Value, bool, Option<bool>)> = block
            .phis
            .iter()
            .map(|phi| match at.and_then(|at| phi.args.get(at)) {
                Some(a) => (phi.value, facts.0.contains(a), facts.1.get(a).copied()),
                None => (phi.value, false, None),
            })
            .collect();
        let set = |facts: &mut Facts, v: Value, empty: bool, scc: Option<bool>| {
            if empty {
                facts.0.insert(v);
            } else {
                facts.0.remove(&v);
            }
            match scc {
                Some(s) => {
                    facts.1.insert(v, s);
                }
                None => {
                    facts.1.remove(&v);
                }
            }
        };
        for (v, empty, scc) in merged {
            set(&mut facts, v, empty, scc);
        }
        for inst in &block.insts {
            let name = inst.name();
            let none = empty_mask(inst, &facts, EXEC);
            let mut empty = vec![false; inst.writes.len()];
            let mut scc = None;
            if matches!(name, "s_mov_b32" | "s_mov_b64")
                && inst.reads.len() == inst.writes.len()
                && inst.reads.iter().chain(&inst.writes).all(|r| matches!(r.0, Reg::S(_)))
            {
                for (e, r) in empty.iter_mut().zip(&inst.reads) {
                    *e = facts.0.contains(&r.1);
                }
            } else if none && name.contains("saveexec") {
                let narrows = name.starts_with("s_and_saveexec") || name.starts_with("s_andn1_saveexec");
                for (e, w) in empty.iter_mut().zip(&inst.writes) {
                    *e = match w.0 {
                        Reg::S(_) if exec(w) => narrows,
                        Reg::S(_) => true,
                        _ => false,
                    };
                }
                scc = narrows.then_some(false);
            } else if none && name.starts_with("v_cmp") {
                empty.fill(true);
            }
            for (e, w) in empty.into_iter().zip(&inst.writes) {
                set(&mut facts, w.1, e, if w.0 == Reg::Scc { scc } else { None });
            }
        }
        let on = |t: usize, facts: Facts| (t != target && inside[t]).then_some((t, x, facts));
        match block.exit {
            Exit::Jump(t) => (true, on(t, facts).into_iter().collect()),
            Exit::Branch { taken, not_taken } => {
                let decided = block.insts.last().and_then(|last| match last.name() {
                    "s_cbranch_execz" => empty_mask(last, &facts, EXEC).then_some(taken),
                    "s_cbranch_execnz" => empty_mask(last, &facts, EXEC).then_some(not_taken),
                    "s_cbranch_vccz" => empty_mask(last, &facts, VCC).then_some(taken),
                    "s_cbranch_vccnz" => empty_mask(last, &facts, VCC).then_some(not_taken),
                    name @ ("s_cbranch_scc0" | "s_cbranch_scc1") => last
                        .read(Reg::Scc)
                        .and_then(|v| facts.1.get(&v))
                        .map(|&s| if s == (name == "s_cbranch_scc1") { taken } else { not_taken }),
                    _ => None,
                });
                match decided {
                    Some(t) => (true, on(t, facts).into_iter().collect()),
                    None => (false, on(taken, facts.clone()).into_iter().chain(on(not_taken, facts)).collect()),
                }
            }
            _ => (false, Vec::new()),
        }
    };
    let decided_cycle = |start: State| -> bool {
        let mut seen: HashSet<State> = HashSet::new();
        let mut work = vec![start];
        let mut budget = 20_000u32;
        while let Some(start) = work.pop() {
            if !seen.insert(start.clone()) {
                continue;
            }
            let mut chain = vec![start.clone()];
            let mut at = start;
            loop {
                budget -= 1;
                if budget == 0 {
                    return false;
                }
                let (decided, next) = step(at);
                if !decided {
                    work.extend(next);
                    break;
                }
                let Some(next) = next.into_iter().next() else {
                    break;
                };
                if chain.contains(&next) {
                    return true;
                }
                if !seen.insert(next.clone()) {
                    break;
                }
                chain.push(next.clone());
                at = next;
            }
        }
        false
    };
    let any_cycle = |start: State| -> bool {
        let mut visiting = HashSet::new();
        let mut finished = HashSet::new();
        let mut work = vec![(false, start)];
        let mut budget = 20_000u32;
        while let Some((leaving, state)) = work.pop() {
            if leaving {
                visiting.remove(&state);
                finished.insert(state);
                continue;
            }
            if finished.contains(&state) {
                continue;
            }
            if budget == 0 || !visiting.insert(state.clone()) {
                return true;
            }
            budget -= 1;
            let (_, next) = step(state.clone());
            work.push((true, state));
            work.extend(next.into_iter().map(|s| (false, s)));
        }
        false
    };
    let reads_lanes = (0..n)
        .filter(|&x| inside[x])
        .any(|x| p.blocks[x].insts.iter().any(|i| i.name().starts_with("v_readfirstlane") || i.name().starts_with("v_readlane")));
    let start: State = (first, b, facts);
    decided_cycle(start.clone()) || !stall_guard_off() && reads_lanes && any_cycle(start)
}

fn loops(blocks: &[Block]) -> Vec<(usize, Vec<bool>)> {
    let n = blocks.len();
    let order = reverse_postorder(blocks);
    let mut index = vec![usize::MAX; n];
    for (i, &b) in order.iter().enumerate() {
        index[b] = i;
    }
    let mut out: Vec<(usize, Vec<bool>)> = Vec::new();
    for &q in &order {
        for h in blocks[q].exit.successors() {
            if index[h] > index[q] {
                continue;
            }
            let k = match out.iter().position(|l| l.0 == h) {
                Some(k) => k,
                None => {
                    let mut body = vec![false; n];
                    body[h] = true;
                    out.push((h, body));
                    out.len() - 1
                }
            };
            let body = &mut out[k].1;
            let mut stack = vec![q];
            while let Some(x) = stack.pop() {
                if body[x] || index[x] == usize::MAX {
                    continue;
                }
                body[x] = true;
                stack.extend(blocks[x].preds.iter().copied());
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Way {
    pub to: usize,
    pub header: usize,
    pub against: bool,
}

pub(crate) fn ways(p: &Program) -> Vec<Option<Way>> {
    let n = p.blocks.len();
    let all = loops(&p.blocks);
    let order = reverse_postorder(&p.blocks);
    let mut index = vec![usize::MAX; n];
    for (i, &b) in order.iter().enumerate() {
        index[b] = i;
    }
    let size = |l: &(usize, Vec<bool>)| l.1.iter().filter(|&&x| x).count();
    let inner: Vec<Option<usize>> =
        (0..n).map(|b| (0..all.len()).filter(|&l| all[l].1[b]).min_by_key(|&l| size(&all[l]))).collect();
    const NEVER: usize = usize::MAX;
    let mut out = vec![None; n];
    for (l, (header, body)) in all.iter().enumerate() {
        let mut far = vec![NEVER; n];
        let step = |far: &[usize], from: usize, to: usize| {
            if !body[to] {
                0
            } else if index[to] <= index[from] {
                NEVER
            } else {
                far[to]
            }
        };
        for &b in order.iter().rev().filter(|&&b| body[b]) {
            let nearest = p.blocks[b].exit.successors().into_iter().map(|t| step(&far, b, t)).min();
            far[b] = nearest.map_or(NEVER, |d| d.saturating_add(1));
        }
        for b in (0..n).filter(|&b| inner[b] == Some(l)) {
            let Exit::Branch { taken, not_taken } = p.blocks[b].exit else {
                continue;
            };
            let (t, f) = (step(&far, b, taken), step(&far, b, not_taken));
            let way = |to: usize, against: bool| Some(Way { to, header: *header, against });
            let masked = match p.blocks[b].insts.last().map(Inst::name) {
                Some("s_cbranch_execz" | "s_cbranch_vccz") => Some((taken, t, not_taken, f)),
                Some("s_cbranch_execnz" | "s_cbranch_vccnz") => Some((not_taken, f, taken, t)),
                _ => None,
            };
            out[b] = match masked {
                Some((own, d, _, _)) if d != NEVER => way(own, false),
                Some((_, _, other, d)) if d != NEVER => way(other, true),
                Some(_) => None,
                None => match t.cmp(&f) {
                    std::cmp::Ordering::Less => way(taken, false),
                    std::cmp::Ordering::Greater => way(not_taken, false),
                    std::cmp::Ordering::Equal => None,
                },
            };
        }
    }
    out
}

fn unfit(p: &Program) -> Vec<usize> {
    let n = p.blocks.len();
    let sites = left(p);
    if sites.is_empty() {
        return Vec::new();
    }
    let order = reverse_postorder(&p.blocks);
    let mut index = vec![usize::MAX; n];
    for (i, &b) in order.iter().enumerate() {
        index[b] = i;
    }
    let idom = idoms(&p.blocks, &order, &index);
    let ways = ways(p);
    let mut bad = Vec::new();
    for site in &sites {
        let behind = (0..n).filter(|&x| site.region[x]).all(|mut x| {
            loop {
                if x == site.block {
                    return true;
                }
                if idom[x] == x || idom[x] == usize::MAX {
                    return false;
                }
                x = idom[x];
            }
        });
        let next = |x: usize| -> Vec<usize> {
            let all = match ways[x] {
                Some(w) if site.region[w.header] => vec![w.to],
                _ => p.blocks[x].exit.successors(),
            };
            all.into_iter().filter(|&t| site.region[t]).collect()
        };
        let mut state = vec![0u8; n];
        let mut round = false;
        for start in (0..n).filter(|&x| site.region[x]) {
            if state[start] != 0 {
                continue;
            }
            let mut stack = vec![(start, 0usize)];
            state[start] = 1;
            while let Some(top) = stack.last_mut() {
                let (x, k) = *top;
                top.1 += 1;
                match next(x).get(k) {
                    Some(&t) if state[t] == 1 => round = true,
                    Some(&t) if state[t] == 0 => {
                        state[t] = 1;
                        stack.push((t, 0));
                    }
                    Some(_) => {}
                    None => {
                        state[x] = 2;
                        stack.pop();
                    }
                }
            }
        }
        if (!behind || round)
            && let Some(mark) = p.blocks[site.block].insts.last()
        {
            bad.push(mark.machine.offset);
        }
    }
    bad
}

pub(crate) fn without_skips(p: &Program, deep: bool) -> Option<Program> {
    let n = p.blocks.len();
    let mut copy: std::collections::HashMap<Value, Value> = Default::default();
    let mut live: std::collections::HashSet<Value> = Default::default();
    let idle = |inst: &Inst, live: &std::collections::HashSet<Value>| {
        let name = inst.name();
        matches!(inst.fields, crate::gfx10::Fields::Sop { .. })
            && !(name.starts_with("s_setpc")
                || name.starts_with("s_swappc")
                || name.starts_with("s_call")
                || name.starts_with("s_rfe")
                || name.starts_with("s_movrel")
                || name.starts_with("s_subvector"))
            && inst.writes.iter().all(|w| !live.contains(&w.1))
    };
    for block in &p.blocks {
        for inst in &block.insts {
            if matches!(inst.name(), "s_mov_b32" | "s_mov_b64")
                && inst.reads.len() == inst.writes.len()
                && inst.reads.iter().chain(&inst.writes).all(|r| matches!(r.0, Reg::S(_)))
            {
                copy.extend(inst.writes.iter().zip(&inst.reads).map(|(w, r)| (w.1, r.1)));
            }
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for block in &p.blocks {
            for inst in &block.insts {
                if !idle(inst, &live) {
                    for r in &inst.reads {
                        changed |= live.insert(r.1);
                    }
                }
            }
            for phi in &block.phis {
                if live.contains(&phi.value) {
                    for &a in &phi.args {
                        changed |= live.insert(a);
                    }
                }
            }
        }
    }
    if deep {
        copy_through_phis(p, &mut copy);
    }
    let root = |v: Value| if deep { follow(&copy, v) } else { v };
    let skipped = |b: usize, target: usize, first: usize| -> Option<Vec<bool>> {
        let mut inside = vec![false; n];
        let mut stack = vec![first];
        while let Some(x) = stack.pop() {
            if x == target || inside[x] {
                continue;
            }
            if x == b {
                return None;
            }
            inside[x] = true;
            match p.blocks[x].exit {
                Exit::End | Exit::Indirect => return None,
                exit => stack.extend(exit.successors()),
            }
        }
        for x in (0..n).filter(|&x| inside[x]) {
            if p.blocks[x].preds.iter().any(|&q| q != b && !inside[q]) {
                return None;
            }
        }
        let join = &p.blocks[target];
        for phi in &join.phis {
            let scalar = match phi.reg {
                Reg::S(c) => c != 126 && c != 127,
                Reg::Scc => true,
                Reg::V(_) => false,
            };
            if !scalar || deep && !live.contains(&phi.value) {
                continue;
            }
            let before: Vec<Value> =
                join.preds.iter().zip(&phi.args).filter(|(q, _)| **q == b).map(|(_, a)| root(*a)).collect();
            let within = join.preds.iter().zip(&phi.args).filter(|(q, _)| inside[**q]).map(|(_, a)| root(*a));
            if within.into_iter().any(|a| !before.contains(&a)) {
                return None;
            }
        }
        if !deep && join.preds.iter().any(|&q| q != b && !inside[q]) {
            return None;
        }
        if stall_guard_on() && empty_wave_stalls(p, b, target, first, &inside) {
            return None;
        }
        Some(inside)
    };
    let guarded = LANE_LOOP_SKIPS.get();
    let removable = |region: Vec<bool>| !(guarded && reads_lanes_in_a_cycle(p, &region));
    let which = (0..n)
        .filter_map(|b| {
            let Exit::Branch { taken, not_taken } = p.blocks[b].exit else {
                return None;
            };
            let skip = || is_mark(p, b) && skipped(b, taken, not_taken).is_some_and(removable);
            let next = early_out_continuation(p, b).or_else(|| skip().then_some(not_taken))?;
            Some((b, next))
        })
        .collect();
    strip(p, which)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Left {
    pub block: usize,
    pub region: Vec<bool>,
    pub ends: bool,
    pub to: Option<usize>,
}

pub(crate) fn left(p: &Program) -> Vec<Left> {
    let n = p.blocks.len();
    let mut out = Vec::new();
    for (b, block) in p.blocks.iter().enumerate() {
        let (Exit::Jump(first), Some(last)) = (block.exit, block.insts.last()) else {
            continue;
        };
        if last.name() != "s_cbranch_execz" {
            continue;
        }
        let next = last.machine.offset as i64 + 4 * last.machine.words.len() as i64;
        let target = next + 4 * i64::from(last.machine.words[0] as u16 as i16);
        let at_target = |x: usize| p.blocks[x].offset as i64 == target;
        let mut region = vec![false; n];
        let mut stack = vec![first];
        while let Some(x) = stack.pop() {
            if at_target(x) || region[x] {
                continue;
            }
            region[x] = true;
            stack.extend(p.blocks[x].exit.successors());
        }
        let ends = (0..n).any(|x| at_target(x) && p.blocks[x].exit == Exit::End);
        let to = (0..n).find(|&x| at_target(x));
        out.push(Left { block: b, region, ends, to });
    }
    out
}

pub(crate) const NONE: Value = Value(u32::MAX);

#[cfg(test)]
mod contract_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_to_the_next_instruction_is_a_jump() {
        let code: Vec<u8> = [0x7C2E_028Du32, 0xBF89_0000, 0x7C2E_028D, 0xBF89_FFFE, 0xBF81_0000]
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect();
        let p = build(&code, false, 256).unwrap();
        assert_eq!(p.blocks[0].exit, Exit::Jump(1));
        assert_eq!(p.blocks[1].exit, Exit::Branch { taken: 1, not_taken: 2 });
        assert_eq!(p.blocks[1].preds.iter().filter(|&&b| b == 0).count(), 1);
    }
}
