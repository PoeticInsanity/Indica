// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dxbc::{Container, FourCC};
use crate::ir::Reg;

pub(crate) struct Code {
    pub len: usize,
    pub fnv: u64,
    pub from: usize,
    pub to: usize,
    pub words: &'static [u32],
    pub every_host: bool,
}

pub(crate) const CODE: &[Code] = include!("by_hash/code.rs");

const SHADOW_ATLAS: &[Code] = include!("../../../coroq-shader/src/emit/by_hash/shadow_atlas.rs");

const GI_LOW_HISTORY: &[Code] = include!("../../../coroq-shader/src/emit/by_hash/gi_low_history.rs");

fn gi_low_history() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_GI_LOW_HISTORY").map_or(true, |v| v.trim() != "0"))
}

const DEFRAG_SCAN: &[u32] = include!("by_hash/defrag_scan.rs");

const S_NOP: u32 = 0xBF80_0000;

fn code_rules(code: &[u8]) -> impl Iterator<Item = &'static Code> {
    let (len, fnv) = (code.len(), code_key(code));
    CODE.iter()
        .filter(|r| r.every_host || super::host_uses_wave32())
        .filter(move |r| r.len == len && r.fnv == fnv)
        .chain(SHADOW_ATLAS.iter().filter(move |r| r.len == len && r.fnv == fnv && crate::shadow_atlas::enabled()))
        .chain(GI_LOW_HISTORY.iter().filter(move |r| r.len == len && r.fnv == fnv && gi_low_history()))
}

pub(crate) fn replace_code(code: &mut [u8]) {
    let rules: Vec<&Code> = code_rules(code).collect();
    for rule in rules {
        let words = rule.words.iter().copied().chain(std::iter::repeat(S_NOP));
        for (at, word) in (rule.from..rule.to).step_by(4).zip(words) {
            code[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
    }
}

pub fn code_key(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Rules {
    pub swizzle_exec: bool,
    pub unread: &'static [Unread],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Unread {
    pub join: usize,
    pub from: usize,
    pub regs: &'static [Reg],
}

const TABLE: &[(u64, &str, Rules)] = include!("by_hash/rules.rs");

fn key(c: &Container) -> Option<u64> {
    let code = c.part(FourCC::DXIL)?.data;
    let hash = blake3::hash(code);
    let mut first = [0u8; 8];
    first.copy_from_slice(&hash.as_bytes()[..8]);
    Some(u64::from_be_bytes(first))
}

pub(super) fn rules(c: &Container) -> Rules {
    let Some(key) = key(c) else {
        return Rules::default();
    };
    let Some(row) = TABLE.iter().find(|row| row.0 == key) else {
        return Rules::default();
    };
    row.2
}

thread_local! {
    static CURRENT: std::cell::Cell<Rules> =
        const { std::cell::Cell::new(Rules { swizzle_exec: false, unread: &[] }) };
}

pub(super) struct Entered(Rules);

impl Drop for Entered {
    fn drop(&mut self) {
        CURRENT.set(self.0);
    }
}

pub(super) fn enter(rules: Rules) -> Entered {
    Entered(CURRENT.replace(rules))
}

pub(super) fn current() -> Rules {
    CURRENT.get()
}

thread_local! {
    static HASH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub(super) struct EnteredHash(u64);

impl Drop for EnteredHash {
    fn drop(&mut self) {
        HASH.set(self.0);
    }
}

pub(super) fn enter_hash(hash: u64) -> EnteredHash {
    EnteredHash(HASH.replace(hash))
}

pub(super) fn current_hash() -> u64 {
    HASH.get()
}

const FIRE_LISTS: [u64; 7] = [
    0x2e92_491c_2ae5_472b,
    0xf8b9_b39e_20d5_9780,
    0xda90_3250_b26c_2b55,
    0xe906_7a02_d77c_7de4,
    0xff8f_e948_b132_510f,
    0xe5ac_0f57_2b96_838e,
    0xe99d_19aa_c5b0_bcb4,
];

const FIRE_ROUNDS: u32 = 64;

fn fire_rounds_of(value: Option<&str>) -> Option<u32> {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off") => None,
        Some(v) => Some(v.parse::<u32>().ok().filter(|&n| n >= 2).map_or(FIRE_ROUNDS, |n| n.min(1 << 12))),
        None => Some(FIRE_ROUNDS),
    }
}

pub(super) fn fire_rounds(h: u64) -> Option<u32> {
    static ROUNDS: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    let rounds = *ROUNDS.get_or_init(|| fire_rounds_of(std::env::var("COROQ_FIRE_FIX").ok().as_deref()));
    rounds.filter(|_| FIRE_LISTS.contains(&h))
}

const EMIT_LOOPS: [u64; 6] = [
    0x18d9_57e6_2926_ed3e,
    0x407e_ca66_9212_d400,
    0x57f1_b81d_e55c_2842,
    0x5e3d_d99e_0f06_7aee,
    0x9fe7_1156_6bec_0d0a,
    0xae0d_eeaf_e219_c15c,
];

const EMIT_ROUNDS: u32 = 256;

fn emit_rounds_of(value: Option<&str>) -> Option<u32> {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off") => None,
        Some(v) => Some(v.parse::<u32>().ok().filter(|&n| n >= 2).map_or(EMIT_ROUNDS, |n| n.min(1 << 12))),
        None => Some(EMIT_ROUNDS),
    }
}

pub(super) fn emit_rounds(h: u64) -> Option<u32> {
    static ROUNDS: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    let rounds = *ROUNDS.get_or_init(|| emit_rounds_of(std::env::var("COROQ_EMIT_FIX").ok().as_deref()));
    rounds.filter(|_| EMIT_LOOPS.contains(&h))
}

pub(super) fn own_rounds(h: u64) -> Option<u32> {
    fire_rounds(h).or_else(|| emit_rounds(h))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rule {
    WaveWide,
    LanePairs,
    ConsoleBranches,
    WaveWideMade,
    LocalWaves,
}

const WHOLE: &[(u64, Rule)] = include!("by_hash/whole.rs");

const SHADOW_TILED: &[u64] = include!("by_hash/shadow_tiled.rs");

#[cfg(test)]
thread_local! {
    pub(super) static TEST_SHADOW_TILED: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

fn shadow_tiled_of(h: u64) -> bool {
    #[cfg(test)]
    if TEST_SHADOW_TILED.get() == Some(h) {
        return true;
    }
    SHADOW_TILED.contains(&h)
}

const CASCADES_ALPHA_CB: u64 = 0x922e_1d0e_e1e1_9a85;

fn shadow_tiled_paired(h: u64) -> bool {
    super::shadow_tiled_pairs()
        || h == CASCADES_ALPHA_CB && !super::shadow_tiled_general() && super::host_vendor() == super::Vendor::Nvidia
}

pub(super) fn pairs_refused(c: &Container) -> bool {
    pairs_refused_of(hash(c))
}

fn pairs_refused_of(h: u64) -> bool {
    shadow_tiled_of(h) && !shadow_tiled_paired(h)
}

pub(super) fn shadow_tiled_guarded(c: &Container) -> bool {
    shadow_tiled_guarded_of(hash(c))
}

fn shadow_tiled_guarded_of(h: u64) -> bool {
    shadow_tiled_of(h) && !super::shadow_tiled_pairs()
}

const IDLE_LDS_READS: &[u64] = include!("by_hash/idle_lds_reads.rs");

pub(super) fn idle_lds_reads(c: &Container) -> bool {
    idle_lds_reads_of(hash(c))
}

fn idle_lds_reads_of(h: u64) -> bool {
    IDLE_LDS_READS.contains(&h)
}

const EXACT_FIRST_LANE: &[u64] = include!("by_hash/exact_first_lane.rs");

const ALIKE: &[u64] = include!("by_hash/alike.rs");

const HALF_WAVE_LDS: &[u64] = include!("by_hash/half_wave_lds.rs");

const BATCHED_LANE_READS: &[u64] = include!("by_hash/batched_lane_reads.rs");

const COUNTED_VIEWS: &[u64] = include!("by_hash/counted_views.rs");

const CHOSEN_SAMPLERS: &[u64] = include!("by_hash/chosen_samplers.rs");

const OWN_BARRIERS: &[(u64, u32)] = include!("by_hash/own_barriers.rs");

const ORDERED_VIEWS: &[u64] = include!("by_hash/ordered_views.rs");

const EXCHANGED_ADDS: &[u64] = include!("by_hash/exchanged_adds.rs");

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Lowering {
    pub alike: bool,
    pub halves: bool,
    pub batch: bool,
    pub counted: bool,
    pub chosen_samplers: bool,
    pub own_barriers: Option<u32>,
    pub ordered_views: bool,
    pub exchanged_adds: bool,
    pub exact_first_lane: bool,
}

pub(super) fn lowering(c: &Container) -> Lowering {
    lowering_of(hash(c))
}

fn lowering_of(h: u64) -> Lowering {
    Lowering {
        alike: ALIKE.contains(&h),
        halves: HALF_WAVE_LDS.contains(&h),
        batch: BATCHED_LANE_READS.contains(&h),
        counted: COUNTED_VIEWS.contains(&h),
        chosen_samplers: CHOSEN_SAMPLERS.contains(&h),
        own_barriers: OWN_BARRIERS.iter().find(|e| e.0 == h).map(|e| e.1),
        ordered_views: ORDERED_VIEWS.contains(&h),
        exchanged_adds: EXCHANGED_ADDS.contains(&h),
        exact_first_lane: EXACT_FIRST_LANE.contains(&h),
    }
}

thread_local! {
    static LOWERING: std::cell::Cell<Lowering> =
        const { std::cell::Cell::new(Lowering {
            alike: false,
            halves: false,
            batch: false,
            counted: false,
            chosen_samplers: false,
            own_barriers: None,
            ordered_views: false,
            exchanged_adds: false,
            exact_first_lane: false,
        }) };
}

pub(super) struct EnteredLowering(Lowering);

impl Drop for EnteredLowering {
    fn drop(&mut self) {
        LOWERING.set(self.0);
    }
}

pub(super) fn enter_lowering(l: Lowering) -> EnteredLowering {
    EnteredLowering(LOWERING.replace(l))
}

pub(super) fn current_lowering() -> Lowering {
    LOWERING.get()
}

pub(super) const STRIPPED_GONE: &[u64] = include!("by_hash/stripped_gone.rs");

pub(super) fn stripped_gone(c: &Container) -> bool {
    stripped_gone_of(hash(c))
}

fn stripped_gone_of(h: u64) -> bool {
    STRIPPED_GONE.contains(&h) || shadow_tiled_guarded_of(h)
}

pub(super) fn hash(c: &Container) -> u64 {
    let h = blake3::hash(c.raw);
    u64::from_be_bytes(h.as_bytes()[..8].try_into().expect("8 bytes"))
}

pub(super) fn rule(c: &Container) -> Option<Rule> {
    rule_of(hash(c))
}

fn rule_of(h: u64) -> Option<Rule> {
    if shadow_tiled_of(h) {
        return shadow_tiled_paired(h).then_some(Rule::LanePairs);
    }
    WHOLE.iter().find(|e| e.0 == h).map(|e| e.1)
}

pub const NO_RULES: [u8; 32] = [0; 32];

pub fn rules_for(container: &[u8]) -> [u8; 32] {
    let Ok(c) = Container::parse(container) else {
        return NO_RULES;
    };
    let h = hash(&c);
    let mut f = Feed(blake3::Hasher::new());
    let mut any = false;
    let program = super::translated_program(&c).ok();
    for rule in program.iter().flat_map(|p| code_rules(&p.code)) {
        let Code { len, fnv, from, to, words, every_host } = rule;
        f.u64(1);
        f.usize(*len);
        f.u64(*fnv);
        f.usize(*from);
        f.usize(*to);
        f.list(words, |f, &w| f.u32(w));
        f.bool(*every_host);
        any = true;
    }
    let r = rules(&c);
    if r != Rules::default() {
        let Rules { swizzle_exec, unread } = r;
        f.u64(2);
        f.bool(swizzle_exec);
        f.list(unread, |f, u| {
            let Unread { join, from, regs } = u;
            f.usize(*join);
            f.usize(*from);
            f.list(regs, |f, &r| f.reg(r));
        });
        any = true;
    }
    if let Some(rule) = rule_of(h) {
        f.u64(3);
        f.u64(match rule {
            Rule::WaveWide => 0,
            Rule::LanePairs => 1,
            Rule::ConsoleBranches => 2,
            Rule::WaveWideMade => 3,
            Rule::LocalWaves => 4,
        });
        any = true;
    }
    let l = lowering_of(h);
    if (Lowering { exact_first_lane: false, ..l }) != Lowering::default() {
        let Lowering {
            alike,
            halves,
            batch,
            counted,
            chosen_samplers,
            own_barriers,
            ordered_views,
            exchanged_adds,
            exact_first_lane: _,
        } = l;
        f.u64(4);
        for on in [alike, halves, batch, counted, chosen_samplers] {
            f.bool(on);
        }
        match own_barriers {
            None => f.u64(0),
            Some(dwords) => {
                f.u64(1);
                f.u32(dwords);
            }
        }
        f.bool(ordered_views);
        f.bool(exchanged_adds);
        any = true;
    }
    if l.exact_first_lane {
        f.u64(9);
        any = true;
    }
    if idle_lds_reads_of(h) {
        f.u64(5);
        any = true;
    }
    if stripped_gone_of(h) {
        f.u64(6);
        any = true;
    }
    if pairs_refused_of(h) {
        f.u64(10);
        any = true;
    }
    any |= super::sites::feed(h, &mut f);
    if any { *f.0.finalize().as_bytes() } else { NO_RULES }
}

pub(super) struct Feed(blake3::Hasher);

impl Feed {
    pub(super) fn u64(&mut self, v: u64) {
        self.0.update(&v.to_le_bytes());
    }

    pub(super) fn usize(&mut self, v: usize) {
        self.u64(v as u64);
    }

    pub(super) fn u32(&mut self, v: u32) {
        self.u64(u64::from(v));
    }

    pub(super) fn u8(&mut self, v: u8) {
        self.u64(u64::from(v));
    }

    pub(super) fn bool(&mut self, v: bool) {
        self.u64(u64::from(v));
    }

    pub(super) fn reg(&mut self, r: Reg) {
        match r {
            Reg::S(n) => {
                self.u64(0);
                self.u8(n);
            }
            Reg::Scc => self.u64(1),
            Reg::V(n) => {
                self.u64(2);
                self.u8(n);
            }
        }
    }

    pub(super) fn list<T>(&mut self, items: &[T], mut each: impl FnMut(&mut Self, &T)) {
        self.usize(items.len());
        for item in items {
            each(self, item);
        }
    }
}
