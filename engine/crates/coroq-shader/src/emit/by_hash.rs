// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::lower::relief::{self, Relief};
use super::tried::{self, PLAIN_PRODUCTS};
use crate::dxbc::{Container, FourCC};
use crate::ir::Reg;
use crate::native::Decoded;

pub(crate) struct Code {
    pub len: usize,
    pub fnv: u64,
    pub from: usize,
    pub to: usize,
    pub words: &'static [u32],
    pub every_host: bool,
}

pub(crate) const CODE: &[Code] = include!("by_hash/code.rs");

const SHADOW_ATLAS: &[Code] = include!("by_hash/shadow_atlas.rs");

const GI_ULTRA_PROBES: &[Code] = include!("by_hash/gi_ultra_probes.rs");

const GI_LOW_HISTORY: &[Code] = include!("by_hash/gi_low_history.rs");

const REFLECTION_CACHE: &[Code] = include!("by_hash/reflection_cache.rs");

const REFLECTION_CACHE_LDS: [(usize, u64, u32); 2] =
    [(8512, 0x425f_4f8e_ab8c_7578, 4608), (9728, 0x4a91_3b36_d8c4_f41d, 4608)];

const REFLECTION_CACHE_SIBLINGS: &[Code] = include!("by_hash/reflection_cache_siblings.rs");

const REFLECTION_CACHE_SIBLINGS_LDS: [(usize, u64, u32); 3] = [
    (8512, 0x7e3c_ed6b_269c_dc97, 4608),
    (7168, 0x1b47_fc62_14f0_1eab, 4608),
    (6272, 0x9182_a516_b505_e2ab, 4608),
];

const REFLECTION_RECORDS: &[Code] = include!("by_hash/reflection_records.rs");

fn reflection_records() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_REFLECTION_RECORDS").ok().as_deref()))
}

fn reflection_cache_fix() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_REFLECTION_CACHE_FIX").ok().as_deref()))
}

fn reflection_cache_siblings() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_REFLECTION_CACHE_SIBLINGS").ok().as_deref()))
}

fn widened_lds(len: usize, fnv: impl FnOnce() -> u64) -> Option<u32> {
    let listed = || {
        let resolves = reflection_cache_fix().then_some(REFLECTION_CACHE_LDS.as_slice());
        let siblings = reflection_cache_siblings().then_some(REFLECTION_CACHE_SIBLINGS_LDS.as_slice());
        resolves.into_iter().chain(siblings).flatten().filter(move |e| e.0 == len)
    };
    listed().next()?;
    let fnv = fnv();
    listed().find(|e| e.1 == fnv).map(|e| e.2)
}

pub(super) fn lds_bytes(code: &[u8], cs: &crate::native::ComputeIo) -> u32 {
    widened_lds(code.len(), || code_key(code)).unwrap_or_else(|| cs.lds_bytes())
}

fn gi_ultra_probe_fix() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("COROQ_GI_ULTRA_PROBE_FIX")
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
    })
}

fn gi_low_history() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_GI_LOW_HISTORY").ok().as_deref()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileRole {
    Writer,
    Reader,
}

pub(crate) struct WideTile {
    pub role: TileRole,
    pub code: Code,
}

pub(crate) const WIDE_TILES: &[WideTile] = include!("by_hash/wide_tiles.rs");

const DEFRAG_SCAN: &[u32] = include!("by_hash/defrag_scan.rs");

const SUN_TILE_PACK: &[Code] = &[
    Code {
        len: 7424,
        fnv: 0x7c6d_ae8c_1b0c_607b,
        from: 0x1330,
        to: 0x1334,
        words: &[0x8709_8F14],
        every_host: true,
    },
    Code {
        len: 7424,
        fnv: 0x7c6d_ae8c_1b0c_607b,
        from: 0x1354,
        to: 0x1358,
        words: &[0x98AE_0809],
        every_host: true,
    },
];

fn sun_tile_pack() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_SUN_TILE_PACK").ok().as_deref()))
}

const EARLY_LEAF_KILLS: &[Code] = include!("by_hash/early_leaf_kills.rs");
const LEAVES_GO_EARLY: bool = include!("../../early_leaf_kills.rs");

thread_local! {
    static EARLY_KILLS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LATE_KILLS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn with_early_kills<T>(f: impl FnOnce() -> T) -> T {
    super::held_while(&EARLY_KILLS, f)
}

pub(super) fn with_late_kills<T>(f: impl FnOnce() -> T) -> T {
    super::held_while(&LATE_KILLS, f)
}

fn leaves_asked(value: Option<&str>) -> bool {
    value.map_or(LEAVES_GO_EARLY, |value| switch_from(Some(value)))
}

fn early_leaf_kills() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let asked = || *ON.get_or_init(|| leaves_asked(std::env::var("COROQ_EARLY_LEAF_KILLS").ok().as_deref()));
    let late = LATE_KILLS.get() || super::was::held() || super::kill_exits() || super::kills_go_on();
    !late && (EARLY_KILLS.get() || asked())
}

struct Listed {
    on: bool,
    programs: &'static [u64],
}

impl Listed {
    fn holds(&self, h: u64) -> bool {
        self.programs.binary_search(&h).is_ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Nowhere,
    Listed,
    Everywhere,
}

const PLAIN: Listed = include!("../../plain_products.rs");

thread_local! {
    static PRODUCTS_PLAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PRODUCTS_RULED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn with_plain_products<T>(f: impl FnOnce() -> T) -> T {
    super::held_while(&PRODUCTS_PLAIN, f)
}

pub(super) fn with_ruled_products<T>(f: impl FnOnce() -> T) -> T {
    super::held_while(&PRODUCTS_RULED, f)
}

fn plain_products_asked(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("0") => Asked::Nowhere,
        Some("1") => Asked::Listed,
        Some("all") => Asked::Everywhere,
        _ if PLAIN.on => Asked::Listed,
        _ => Asked::Nowhere,
    }
}

fn plain_products_of(h: u64) -> bool {
    static ASKED: std::sync::OnceLock<Asked> = std::sync::OnceLock::new();
    let asked = || *ASKED.get_or_init(|| plain_products_asked(std::env::var(PLAIN_PRODUCTS).ok().as_deref()));
    let listed = || super::host_vendor() == super::Vendor::Nvidia && PLAIN.holds(h);
    let wanted = || match asked() {
        Asked::Everywhere => true,
        Asked::Listed => listed(),
        Asked::Nowhere => tried::takes(PLAIN_PRODUCTS) && listed(),
    };
    let ruled = PRODUCTS_RULED.get() || super::was::held() || !super::fast_fp();
    !ruled && (PRODUCTS_PLAIN.get() || wanted())
}

pub(super) fn plain_products() -> bool {
    plain_products_of(current_hash())
}

pub fn products_listed(container: &[u8]) -> bool {
    Container::parse(container).is_ok_and(|c| PLAIN.holds(hash(&c)))
}

pub(super) fn kills_come_early(code: &[u8]) -> bool {
    let fnv = code_key(code);
    early_leaf_kills() && EARLY_LEAF_KILLS.iter().any(|r| r.len == code.len() && r.fnv == fnv)
}

const S_NOP: u32 = 0xBF80_0000;

fn code_rules(code: &[u8]) -> impl Iterator<Item = &'static Code> {
    code_rules_for(code.len(), code_key(code))
}

pub(super) fn code_rules_for(len: usize, fnv: u64) -> impl Iterator<Item = &'static Code> {
    let matches = move |r: &&Code| r.len == len && r.fnv == fnv;
    CODE.iter()
        .filter(matches)
        .chain(SUN_TILE_PACK.iter().filter(move |r| matches(r) && sun_tile_pack()))
        .chain(EARLY_LEAF_KILLS.iter().filter(move |r| matches(r) && early_leaf_kills()))
        .chain(GI_ULTRA_PROBES.iter().filter(move |r| matches(r) && gi_ultra_probe_fix()))
        .chain(GI_LOW_HISTORY.iter().filter(move |r| matches(r) && gi_low_history()))
        .chain(REFLECTION_CACHE.iter().filter(move |r| matches(r) && reflection_cache_fix()))
        .chain(REFLECTION_CACHE_SIBLINGS.iter().filter(move |r| matches(r) && reflection_cache_siblings()))
        .chain(REFLECTION_RECORDS.iter().filter(move |r| matches(r) && reflection_records()))
        .chain(super::whole_wires::rules().iter().filter(matches))
        .filter(|r| r.every_host || super::host_uses_wave32())
        .chain(SHADOW_ATLAS.iter().filter(move |r| r.len == len && r.fnv == fnv && crate::shadow_atlas::enabled()))
        .chain(wide_tiles_for(len, fnv))
}

pub(crate) fn wide_tiles_for(len: usize, fnv: u64) -> impl Iterator<Item = &'static Code> {
    let on = crate::wide_tiles::enabled();
    WIDE_TILES.iter().map(|t| &t.code).filter(move |r| on && r.len == len && r.fnv == fnv)
}

pub(crate) fn wide_tile_role(code: &[u8]) -> Option<TileRole> {
    let (len, fnv) = (code.len(), code_key(code));
    WIDE_TILES.iter().find(|t| t.code.len == len && t.code.fnv == fnv).map(|t| t.role)
}

pub(crate) fn replace_code(code: &mut Vec<u8>) {
    let rules: Vec<&Code> = code_rules(code).collect();
    rewrite(code, &rules);
}

fn rewrite(code: &mut Vec<u8>, rules: &[&Code]) {
    for rule in rules {
        if rule.to > code.len() {
            code.resize(rule.to, 0);
        }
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

fn shadow_tiled_of(h: u64) -> bool {
    SHADOW_TILED.contains(&h)
}

const CASCADES_ALPHA_CB: u64 = 0x922e_1d0e_e1e1_9a85;

const SHADOW_TILED_PAIRED: [u64; 2] = [CASCADES_ALPHA_CB, 0xbe6c_e5d8_49d5_1127];

fn shadow_tiled_paired(h: u64) -> bool {
    match super::shadow_tiled_form() {
        super::ShadowTiledForm::AlphaOnNvidia => {
            h == CASCADES_ALPHA_CB && super::host_vendor() == super::Vendor::Nvidia
        }
        super::ShadowTiledForm::Cascades => SHADOW_TILED_PAIRED.contains(&h) && super::paired_cascades(),
        super::ShadowTiledForm::Pairs => true,
        super::ShadowTiledForm::General => false,
    }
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
    shadow_tiled_of(h) && super::shadow_tiled_form() != super::ShadowTiledForm::Pairs
}

const IDLE_LDS_READS: &[u64] = include!("by_hash/idle_lds_reads.rs");

const SOUND_FLOATS: &[u64] = include!("by_hash/sound_floats.rs");

pub(super) fn sound_floats(c: &Container) -> bool {
    sound_floats_of(hash(c))
}

fn sound_floats_of(h: u64) -> bool {
    super::sound_floats_on() && SOUND_FLOATS.contains(&h)
}

pub(super) fn idle_lds_reads(c: &Container) -> bool {
    idle_lds_reads_of(hash(c))
}

fn idle_lds_reads_of(h: u64) -> bool {
    IDLE_LDS_READS.contains(&h) || tile_lds_of(h).is_some()
}

const TILE_LDS: &[(u64, bool)] = include!("by_hash/tile_lds.rs");

const SSR_PREPASS: &[u64] = include!("by_hash/ssr_prepass.rs");

fn tile_lds_of(h: u64) -> Option<bool> {
    if super::tile_lds_meetings() {
        return None;
    }
    TILE_LDS.iter().find(|e| e.0 == h).map(|e| e.1)
}

fn ssr_prepass_of(h: u64) -> bool {
    if super::ssr_prepass_meetings() {
        return false;
    }
    SSR_PREPASS.contains(&h)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RayIdReads {
    pub id_read: usize,
    pub miss: u32,
    pub reads: &'static [usize],
}

const RAY_ID_READS: &[(u64, RayIdReads)] = include!("by_hash/ray_id_reads.rs");

pub(super) fn ray_id_reads_of(h: u64) -> Option<RayIdReads> {
    if !super::lower::ray_id_reads::on() {
        return None;
    }
    RAY_ID_READS.iter().find(|e| e.0 == h).map(|e| e.1)
}

pub(super) fn ray_id_reads() -> Option<RayIdReads> {
    ray_id_reads_of(current_hash())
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

const BOUNDED_SCALAR_READS: &[u64] = include!("by_hash/bounded_scalar_reads.rs");

fn bounded_scalar_reads() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_BOUNDED_SCALAR_READS_ON.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_BOUNDED_SCALAR_READS").is_none_or(|v| v.to_str().map(str::trim) != Some("0")))
}

#[cfg(test)]
thread_local! {
    pub(super) static TEST_BOUNDED_SCALAR_READS_ON: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

fn bounded_scalar_reads_of(h: u64) -> bool {
    if !bounded_scalar_reads() {
        return false;
    }
    BOUNDED_SCALAR_READS.contains(&h)
}

const FMA_SPLIT: &[u64] = &[0xab54_55fc_6abb_804f];

fn fma_split_from(v: Option<&str>) -> bool {
    v.map(str::trim) != Some("0")
}

fn fma_split_of(h: u64) -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    FMA_SPLIT.contains(&h) && *ON.get_or_init(|| fma_split_from(std::env::var("COROQ_FMA_SPLIT").ok().as_deref()))
}

const CUBE_ARRAYS: &[(u64, usize)] = include!("by_hash/cube_arrays.rs");

type Ranges = &'static [(usize, usize)];

const LOCAL_WAVE_BODY: &[(u64, Ranges)] = include!("by_hash/local_wave_body.rs");

const LIGHT_WORDS: &[(u64, Ranges)] = include!("by_hash/light_words.rs");

const SUBMERGED_VOLUME_COLUMNS: u64 = 0x926c_46ba_b3b8_6bd6;

pub(super) fn switch_from(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

fn cube_arrays_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_CUBE_ARRAYS").ok().as_deref()))
}

fn local_wave_body_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_LOCAL_WAVE_BODY").ok().as_deref()))
}

fn light_words_shared() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_LIGHT_WORDS_SHARED").ok().as_deref()))
}

fn submerged_volume_columns_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_SUBMERGED_VOLUME_COLUMNS").ok().as_deref()))
}

fn cube_array_sample_of(h: u64) -> Option<usize> {
    CUBE_ARRAYS.iter().find(|e| e.0 == h && cube_arrays_on()).map(|e| e.1)
}

fn local_wave_body_of(h: u64) -> Ranges {
    LOCAL_WAVE_BODY
        .iter()
        .find(|e| e.0 == h && super::host_uses_wave32() && local_wave_body_on() && rule_of(h) == Some(Rule::WaveWide))
        .map_or(&[], |e| e.1)
}

fn light_words_of(h: u64) -> Ranges {
    if local_wave_body_of(h).is_empty() || !light_words_shared() {
        return &[];
    }
    LIGHT_WORDS.iter().find(|e| e.0 == h).map_or(&[], |e| e.1)
}

fn submerged_volume_columns_of(h: u64) -> bool {
    h == SUBMERGED_VOLUME_COLUMNS && submerged_volume_columns_on()
}

const CULL_FLOORED: [u64; 4] = [
    0x17af_15c4_015c_b4b6,
    0x5567_9a05_4764_9d0b,
    0x89d0_8e56_1897_d4e5,
    0xfdd5_6d97_a806_bcca,
];

pub(super) const CULL_VIEW_DWORD: u32 = 1480;

pub(super) const CULL_FLOOR: u32 = 16 << 20;

fn cull_floor_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_CULL_FLOOR").map_or(true, |v| v.trim() != "0"))
}

fn cull_floor_of(h: u64) -> bool {
    CULL_FLOORED.contains(&h) && cull_floor_on()
}

const ANY_WIDTH: &[u64] = include!("by_hash/any_width.rs");

const LAMP_SHADOWS: [u64; 3] = [0x5cf0_0dc3_9042_edaf, 0x208e_39fa_fbdf_639d, 0x4760_8b6c_1315_2cd1];

fn lamp_shadow_fence_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_LAMP_SHADOW_FENCE").ok().as_deref()))
}

fn lds_fence_of(h: u64) -> bool {
    LAMP_SHADOWS.contains(&h) && lamp_shadow_fence_on()
}

const SURFACE_RELIEF: &[(u64, Relief)] = include!("by_hash/surface_relief.rs");

#[cfg(any(test, feature = "test-kernels"))]
thread_local! {
    static TEST_RELIEF: std::cell::Cell<Option<Relief>> = const { std::cell::Cell::new(None) };
}

#[cfg(any(test, feature = "test-kernels"))]
pub fn with_relief<T>(search: u32, sites: [usize; relief::NUMBERS], f: impl FnOnce() -> T) -> T {
    let was = TEST_RELIEF.replace(Some(Relief { search, sites }));
    let made = f();
    TEST_RELIEF.set(was);
    made
}

fn surface_relief_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    !relief::written() && *ON.get_or_init(|| switch_from(std::env::var("COROQ_SURFACE_RELIEF").ok().as_deref()))
}

pub(super) fn takes_relief(c: &Container) -> bool {
    surface_relief_of(hash(c)).is_some()
}

fn surface_relief_of(h: u64) -> Option<Relief> {
    #[cfg(any(test, feature = "test-kernels"))]
    if let Some(relief) = TEST_RELIEF.get().filter(|_| !relief::written()) {
        return Some(relief);
    }
    SURFACE_RELIEF.iter().find(|e| e.0 == h && surface_relief_on()).map(|e| e.1)
}

type Offsets = &'static [usize];

const HALVES_MEET: [(u64, Offsets); 2] = [(0x038b_dace_6570_bb21, &[0x20d4]), (0x508b_d37c_5156_bbe2, &[0x20d4])];

fn halves_meet_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_HALVES_MEET").ok().as_deref()))
}

fn halves_meet_of(h: u64) -> Offsets {
    HALVES_MEET.iter().find(|e| e.0 == h && super::host_uses_wave32() && halves_meet_on()).map_or(&[], |e| e.1)
}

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
    pub bounded_scalar_reads: bool,
    pub uint_buffer: Option<(u8, u32)>,
    pub fma_split: bool,
    pub cube_array_sample: Option<usize>,
    pub local_wave_body: Ranges,
    pub light_words: Ranges,
    pub submerged_volume_columns: bool,
    pub cull_floor: bool,
    pub lds_fence: bool,
    pub halves_meet: Offsets,
    pub any_width: bool,
    pub relief: Option<Relief>,
}

pub(super) fn classifier_uint() -> bool {
    static ASKED: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    let asked = ASKED.get_or_init(|| {
        std::env::var("COROQ_CLASSIFIER_UINT").ok().and_then(|v| {
            match v.trim().to_ascii_lowercase().as_str() {
                "1" | "on" | "true" => Some(true),
                "0" | "off" | "false" => Some(false),
                _ => None,
            }
        })
    });
    asked.unwrap_or_else(|| super::host_vendor() == super::Vendor::Amd)
}

pub(super) fn classifier_flags(h: u64, enabled: bool) -> Option<(u8, u32)> {
    (enabled
        && matches!(
            h,
            0x9991e29feaa26e3e | 0x67353810417f6c19 | 0x4e9b58cc637d9272 | 0xeae3498e6553afa8 | 0xb8f3f7979d6bbc50
        ))
    .then_some((4, 480))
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
        bounded_scalar_reads: bounded_scalar_reads_of(h),
        uint_buffer: classifier_flags(h, classifier_uint()),
        fma_split: fma_split_of(h),
        cube_array_sample: cube_array_sample_of(h),
        local_wave_body: local_wave_body_of(h),
        light_words: light_words_of(h),
        submerged_volume_columns: submerged_volume_columns_of(h),
        cull_floor: cull_floor_of(h),
        lds_fence: lds_fence_of(h),
        halves_meet: halves_meet_of(h),
        any_width: ANY_WIDTH.contains(&h),
        relief: surface_relief_of(h),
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
            bounded_scalar_reads: false,
            uint_buffer: None,
            fma_split: false,
            cube_array_sample: None,
            local_wave_body: &[],
            light_words: &[],
            submerged_volume_columns: false,
            cull_floor: false,
            lds_fence: false,
            halves_meet: &[],
            any_width: false,
            relief: None,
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

const RT_LOCAL_SHADOW_CLASSIFIER: u64 = 0x2620_6188_6907_2a85;

const RESOLVE_VOLUMETRICS: u64 = 0x89ed_0b98_1f99_573c;

const MATERIAL_TILES_INITIAL: u64 = 0xbad0_1f53_f532_48e5;

const HAIR_SHADOWS: [u64; 2] = [0x888a_f37a_584a_cf98, 0x2889_c213_28c6_9e58];

fn resolve_volumetrics_wide() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_RESOLVE_VOLUMETRICS_WIDE").ok().as_deref()))
}

fn material_tiles_wide() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_MATERIAL_TILES_WIDE").ok().as_deref()))
}

fn hair_shadows_wide() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_HAIR_SHADOWS_WIDE").ok().as_deref()))
}

const PAIRED_FALLBACKS: [u64; 5] = [
    0x2e92_491c_2ae5_472b,
    0xda90_3250_b26c_2b55,
    0x7709_5215_a4b3_60e5,
    0xc9da_71da_40af_2e28,
    0xc06a_a621_12ff_ba4c,
];

fn paired_fallbacks() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_PAIRED_FALLBACKS").ok().as_deref()))
}

fn paired_emitters() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_PAIRED_EMITTERS").ok().as_deref()))
}

pub(super) fn pairs_first(c: &Container) -> bool {
    EMIT_LOOPS.contains(&hash(c)) && paired_emitters()
}

const TILED_SHADOW_PAIRS: [u64; 11] = [
    0x804b_342c_b4b9_d1e9,
    0x65de_113e_23fa_4fdd,
    0x466e_c41d_3f9d_24c0,
    0x56f3_bf2d_9388_e5a7,
    0x31d7_0320_7b51_549a,
    0x240c_b516_c1af_0bc3,
    0xb4b0_4272_3270_7598,
    0x1d44_a723_bdeb_bf27,
    0xabd7_a221_0689_8c66,
    0xab54_55fc_6abb_804f,
    0xd7db_5773_1ada_919b,
];

fn rule_of(h: u64) -> Option<Rule> {
    if submerged_volume_columns_of(h) && super::host_uses_wave32() {
        return Some(Rule::WaveWideMade);
    }
    if shadow_tiled_of(h) {
        return shadow_tiled_paired(h).then_some(Rule::LanePairs);
    }
    if tile_lds_of(h) == Some(true) {
        return Some(Rule::LanePairs);
    }
    if ssr_prepass_of(h) {
        return Some(if super::ssr_prepass_pairs() { Rule::LanePairs } else { Rule::WaveWide });
    }
    if h == RT_LOCAL_SHADOW_CLASSIFIER && !super::paired_shadows() {
        return Some(Rule::WaveWide);
    }
    if (h == RESOLVE_VOLUMETRICS && resolve_volumetrics_wide()) || (h == MATERIAL_TILES_INITIAL && material_tiles_wide()) {
        return Some(Rule::WaveWide);
    }
    if HAIR_SHADOWS.contains(&h) && hair_shadows_wide() && super::takes_wide_forms() {
        return Some(Rule::WaveWide);
    }
    if super::tiled_shadows_stripped() && TILED_SHADOW_PAIRS.contains(&h) {
        return None;
    }
    if PAIRED_FALLBACKS.contains(&h) && paired_fallbacks() {
        return Some(Rule::LanePairs);
    }
    WHOLE.iter().find(|e| e.0 == h).map(|e| e.1)
}

pub const NO_RULES: [u8; 32] = [0; 32];

pub fn rules_for(container: &[u8]) -> [u8; 32] {
    let Ok(c) = Container::parse(container) else {
        return NO_RULES;
    };
    let mut f = Feed(blake3::Hasher::new());
    let mut any = false;
    any |= super::emulated::feed(&mut f, &c);
    let decoded = super::translated(&c).ok();
    let code = decoded.as_ref().map(|d| (d.program.code.len(), code_key(&d.program.code)));
    ruled(f, any, hash(&c), code, rules(&c), &decoded)
}

fn ruled(mut f: Feed, mut any: bool, h: u64, code: Option<(usize, u64)>, r: Rules, decoded: &Option<Decoded>) -> [u8; 32] {
    for rule in code.into_iter().flat_map(|(len, fnv)| code_rules_for(len, fnv)) {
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
            Rule::LocalWaves if super::lane_slots() => 5,
            Rule::LocalWaves => 4,
        });
        any = true;
    }
    let l = lowering_of(h);
    if (Lowering {
        exact_first_lane: false,
        bounded_scalar_reads: false,
        uint_buffer: None,
        fma_split: false,
        cube_array_sample: None,
        local_wave_body: &[],
        light_words: &[],
        submerged_volume_columns: false,
        cull_floor: false,
        lds_fence: false,
        halves_meet: &[],
        any_width: false,
        relief: None,
        ..l
    }) != Lowering::default()
    {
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
            bounded_scalar_reads: _,
            uint_buffer: _,
            fma_split: _,
            cube_array_sample: _,
            local_wave_body: _,
            light_words: _,
            submerged_volume_columns: _,
            cull_floor: _,
            lds_fence: _,
            halves_meet: _,
            any_width: _,
            relief: _,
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
    if let Some((user_data, dword)) = l.uint_buffer {
        f.u64(8);
        f.u64(u64::from(user_data));
        f.u32(dword);
        any = true;
    }
    if l.exact_first_lane {
        f.u64(9);
        any = true;
    }
    if l.bounded_scalar_reads {
        f.u64(13);
        any = true;
    }
    if sound_floats_of(h) {
        f.u64(14);
        any = true;
    }
    if l.fma_split {
        f.u64(15);
        any = true;
    }
    if let Some(offset) = l.cube_array_sample {
        f.u64(16);
        f.usize(offset);
        any = true;
    }
    for &(from, to) in l.local_wave_body {
        f.u64(17);
        f.usize(from);
        f.usize(to);
        any = true;
    }
    if l.submerged_volume_columns {
        f.u64(18);
        any = true;
    }
    if l.cull_floor {
        f.u64(19);
        f.u32(CULL_VIEW_DWORD);
        f.u32(CULL_FLOOR);
        any = true;
    }
    for &(from, to) in l.light_words {
        f.u64(21);
        f.usize(from);
        f.usize(to);
        any = true;
    }
    if l.lds_fence {
        f.u64(20);
        any = true;
    }
    for &at in l.halves_meet {
        f.u64(22);
        f.usize(at);
        any = true;
    }
    if l.any_width {
        f.u64(25);
        any = true;
    }
    if let Some(Relief { search, sites }) = l.relief {
        f.u64(26);
        f.u32(search);
        f.list(&sites, |f, &at| f.usize(at));
        any = true;
    }
    if plain_products_of(h) {
        f.u64(27);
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
    if let Some(RayIdReads {
        id_read,
        miss,
        reads,
    }) = ray_id_reads_of(h)
    {
        f.u64(11);
        f.usize(id_read);
        f.u32(miss);
        f.list(reads, |f, &at| f.usize(at));
        any = true;
    }
    if let Some(d) = decoded
        && d.program.stage == crate::native::HwStage::Ps
        && super::color_slots::compact_exports()
        && super::color_slots::spread(d.cb_shader_mask)
    {
        f.u64(12);
        any = true;
    }
    any |= super::mesh_fold::feed(decoded.as_ref(), &mut f);
    any |= super::rr_strip::feed(h, &mut f);
    any |= super::rr_raw::feed(h, &mut f);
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

#[cfg(test)]
mod later_tests;

#[cfg(test)]
mod tests {
    use super::{
        BOUNDED_SCALAR_READS, EXACT_FIRST_LANE, FMA_SPLIT, IDLE_LDS_READS, Lowering, Rule, SHADOW_TILED, SHADOW_TILED_PAIRED, SSR_PREPASS,
        STRIPPED_GONE, TILE_LDS, WHOLE, fma_split_from, fma_split_of, idle_lds_reads_of, lowering_of, pairs_refused_of, rule_of, rules_for,
        stripped_gone_of,
    };

    #[test]
    fn the_batch_culling_programs_take_the_floor_and_no_other() {
        for h in super::CULL_FLOORED {
            assert_eq!(lowering_of(h).cull_floor, super::cull_floor_on(), "{h:016x}");
            assert!(!lowering_of(h ^ 1).cull_floor, "{:016x}", h ^ 1);
        }
        assert_eq!(super::CULL_FLOOR, 0x0100_0000);
        assert_eq!(super::CULL_VIEW_DWORD * 4, 5920);
    }

    #[test]
    fn the_lamp_shadow_programs_alone_fence_the_group_memory_on_every_card() {
        for h in super::LAMP_SHADOWS {
            assert_eq!(lowering_of(h), Lowering { lds_fence: super::lamp_shadow_fence_on(), ..Lowering::default() }, "{h:016x}");
            assert!(!lowering_of(h ^ 1).lds_fence, "{:016x}", h ^ 1);
        }
    }

    #[test]
    fn the_two_halves_of_a_group_meet_in_the_listed_programs_alone_and_only_where_there_are_two() {
        use super::super::lower::TEST_HOST_WAVE;
        let was = TEST_HOST_WAVE.get();
        for (h, at) in super::HALVES_MEET {
            TEST_HOST_WAVE.set(Some(32));
            let wanted = if super::halves_meet_on() { at } else { &[] };
            assert_eq!(lowering_of(h), Lowering { halves_meet: wanted, ..Lowering::default() }, "{h:016x}");
            assert!(lowering_of(h ^ 1).halves_meet.is_empty(), "{:016x}", h ^ 1);
            TEST_HOST_WAVE.set(Some(64));
            assert_eq!(lowering_of(h), Lowering::default(), "{h:016x}");
        }
        TEST_HOST_WAVE.set(was);
    }

    #[test]
    fn a_program_has_one_entry_in_each_table() {
        for (n, &(h, _)) in WHOLE.iter().enumerate() {
            assert!(!WHOLE[..n].iter().any(|e| e.0 == h), "{h:016x} twice in WHOLE");
        }
        for (n, &h) in IDLE_LDS_READS.iter().enumerate() {
            assert!(!IDLE_LDS_READS[..n].contains(&h), "{h:016x} twice in IDLE_LDS_READS");
        }
    }

    #[test]
    fn the_tiled_shadow_programs_are_lane_pairs() {
        for asked in [None, Some(true), Some(false)] {
            let was = super::super::TEST_SHADOW_TILED_PAIRS.replace(asked);
            the_eleven_are_lane_pairs();
            super::super::TEST_SHADOW_TILED_PAIRS.set(was);
        }
    }

    fn the_eleven_are_lane_pairs() {
        let pairs = [
            0x804b_342c_b4b9_d1e9,
            0x65de_113e_23fa_4fdd,
            0x466e_c41d_3f9d_24c0,
            0x56f3_bf2d_9388_e5a7,
            0x31d7_0320_7b51_549a,
            0x240c_b516_c1af_0bc3,
            0xb4b0_4272_3270_7598,
            0x1d44_a723_bdeb_bf27,
            0xabd7_a221_0689_8c66,
            0xab54_55fc_6abb_804f,
            0xd7db_5773_1ada_919b,
        ];
        for h in pairs {
            assert_eq!(rule_of(h), Some(Rule::LanePairs), "{h:016x}");
        }
        assert_eq!(rule_of(0x191e_caed_66ee_a3b1), None, "the replaced CS_ShadowRenderTiledCascades");
    }

    #[test]
    fn the_tiled_shadow_programs_follow_their_form() {
        let six = [
            0xf133_e35e_fed2_a48a,
            0x20b7_8ee1_2ecd_b57d,
            0xce79_e9eb_a7ae_0348,
            0xfa0b_d10a_35bf_ef3c,
            0x922e_1d0e_e1e1_9a85,
            0xbe6c_e5d8_49d5_1127,
        ];
        assert_eq!(SHADOW_TILED, six);
        let mode = |pairs: Option<bool>, h: u64| {
            let was_vendor = super::super::profile::TEST_VENDOR.replace(Some(super::super::Vendor::Nvidia));
            let was = super::super::TEST_SHADOW_TILED_PAIRS.replace(pairs);
            let r = (rule_of(h), pairs_refused_of(h), stripped_gone_of(h));
            super::super::TEST_SHADOW_TILED_PAIRS.set(was);
            super::super::profile::TEST_VENDOR.set(was_vendor);
            r
        };
        for h in six {
            assert!(!WHOLE.iter().any(|e| e.0 == h) && !STRIPPED_GONE.contains(&h), "{h:016x} in another table");
            assert_eq!(mode(Some(false), h), (None, true, true), "{h:016x}: the general form");
            assert_eq!(mode(Some(true), h), (Some(Rule::LanePairs), false, false), "{h:016x}: every one as lane pairs");
            assert_eq!(mode(None, h), (None, true, true), "{h:016x}: the default on NVIDIA");
        }
        assert_eq!(SHADOW_TILED_PAIRED, [0x922e_1d0e_e1e1_9a85, 0xbe6c_e5d8_49d5_1127]);
        assert_eq!(super::super::shadow_tiled_form_of(None), super::super::ShadowTiledForm::General);
        assert_eq!(super::super::shadow_tiled_form_of(Some(" Alpha ")), super::super::ShadowTiledForm::AlphaOnNvidia);
        assert_eq!(super::super::shadow_tiled_form_of(Some(" Pairs ")), super::super::ShadowTiledForm::Pairs);
        assert_eq!(super::super::shadow_tiled_form_of(Some("Cascades")), super::super::ShadowTiledForm::Cascades);
        for off in ["general", "0", "off"] {
            assert_eq!(super::super::shadow_tiled_form_of(Some(off)), super::super::ShadowTiledForm::General);
        }
        for other in [0x804b_342c_b4b9_d1e9, 0x191e_caed_66ee_a3b1, 0x0a5e_cfee_6b79_e13b] {
            assert_eq!(mode(Some(false), other), mode(Some(true), other), "{other:016x}");
            assert!(!mode(Some(false), other).1, "{other:016x}");
        }
    }

    #[test]
    fn cascades_alpha_cb_runs_in_its_general_form_by_default() {
        use super::super::Vendor;
        let with = |vendor: Vendor, form: Option<bool>, h: u64| {
            let was_vendor = super::super::profile::TEST_VENDOR.replace(Some(vendor));
            let was_form = super::super::TEST_SHADOW_TILED_PAIRS.replace(form);
            let r = (rule_of(h), pairs_refused_of(h), stripped_gone_of(h));
            super::super::TEST_SHADOW_TILED_PAIRS.set(was_form);
            super::super::profile::TEST_VENDOR.set(was_vendor);
            r
        };
        let alpha = super::CASCADES_ALPHA_CB;
        assert_eq!(with(Vendor::Nvidia, None, alpha), (None, true, true), "general on NVIDIA too");
        assert_eq!(with(Vendor::Nvidia, Some(false), alpha), (None, true, true), "general");
        assert_eq!(with(Vendor::Nvidia, Some(true), alpha), (Some(Rule::LanePairs), false, false), "pairs, as before");
        for vendor in [Vendor::Amd, Vendor::Intel, Vendor::Other] {
            assert_eq!(with(vendor, None, alpha), (None, true, true), "{vendor:?}");
        }
        for &h in SHADOW_TILED.iter().filter(|&&h| h != alpha) {
            assert_eq!(with(Vendor::Nvidia, None, h), (None, true, true), "{h:016x}");
        }
    }

    #[test]
    fn the_sound_float_programs_are_named_once() {
        for (n, &h) in super::SOUND_FLOATS.iter().enumerate() {
            assert!(!super::SOUND_FLOATS[..n].contains(&h), "{h:016x} twice in SOUND_FLOATS");
        }
        assert_eq!(super::SOUND_FLOATS.len(), 57);
        for h in [0x7188_3e40_620a_567a, 0x6338_1c32_50b2_87fa, 0xff6f_df23_ce0b_9048, 0x34fb_51b8_a031_2e82] {
            assert!(super::SOUND_FLOATS.contains(&h), "{h:016x}");
        }
        assert!(crate::SWITCHES.contains(&"COROQ_SOUND_FLOATS"), "out of the cache key");
    }

    #[test]
    fn the_exact_first_lane_list_names_its_programs_once() {
        for (n, &h) in EXACT_FIRST_LANE.iter().enumerate() {
            assert!(!EXACT_FIRST_LANE[..n].contains(&h), "{h:016x} twice in EXACT_FIRST_LANE");
            assert!(lowering_of(h).exact_first_lane, "{h:016x}");
            assert!(rule_of(h) != Some(Rule::LanePairs), "{h:016x}: a tiled shadow program");
        }
        assert!(EXACT_FIRST_LANE.contains(&0x0e90_505e_ff27_4aa4), "the program that sorts the tiles of the decals");
        assert_eq!(lowering_of(0x65de_113e_23fa_4fdd), Lowering::default(), "CS_ShadowRenderTiledMisc keeps the shortcut");
        assert_eq!(rules_for(&[]), super::NO_RULES);
    }

    #[test]
    fn the_tile_and_ssr_programs_follow_their_switches() {
        let with = |meetings: bool, f: &dyn Fn() -> bool| {
            let tile = super::super::TEST_TILE_LDS_MEETINGS.replace(Some(meetings));
            let ssr = super::super::TEST_SSR_PREPASS_MEETINGS.replace(Some(meetings));
            let r = f();
            super::super::TEST_SSR_PREPASS_MEETINGS.set(ssr);
            super::super::TEST_TILE_LDS_MEETINGS.set(tile);
            r
        };
        assert_eq!(TILE_LDS.len(), 4);
        for &(h, pairs) in TILE_LDS {
            assert!(!IDLE_LDS_READS.contains(&h) && !WHOLE.iter().any(|e| e.0 == h), "{h:016x} in another table");
            assert!(with(false, &|| idle_lds_reads_of(h) && (rule_of(h) == Some(Rule::LanePairs)) == pairs), "{h:016x}");
            let wide = (h == super::MATERIAL_TILES_INITIAL && super::material_tiles_wide()).then_some(Rule::WaveWide);
            let named = || idle_lds_reads_of(h) || rule_of(h) != wide || stripped_gone_of(h) || lowering_of(h) != Lowering::default();
            assert!(with(true, &|| !named()), "{h:016x}, meetings: still named by a table");
        }
        assert_eq!(SSR_PREPASS.len(), 6);
        for &h in SSR_PREPASS {
            assert!(!WHOLE.iter().any(|e| e.0 == h), "{h:016x} in WHOLE");
            assert!(IDLE_LDS_READS.contains(&h) && STRIPPED_GONE.contains(&h), "{h:016x}: the fallback's tables");
            assert!(with(false, &|| rule_of(h) == Some(Rule::WaveWide)), "{h:016x}");
            let was = super::super::TEST_SSR_PREPASS_PAIRS.replace(Some(true));
            assert!(with(false, &|| rule_of(h) == Some(Rule::LanePairs)), "{h:016x}, pairs");
            super::super::TEST_SSR_PREPASS_PAIRS.set(was);
            assert!(with(true, &|| rule_of(h).is_none() && stripped_gone_of(h)), "{h:016x}, meetings");
        }
        for name in ["COROQ_TILE_LDS_FORM", "COROQ_SSR_PREPASS_FORM"] {
            assert!(crate::SWITCHES.contains(&name), "{name} out of the cache key");
        }
    }

    #[test]
    fn the_bounded_scalar_reads_name_the_decoration_blur_alone() {
        let with = |on: bool, h: u64| {
            let was = super::TEST_BOUNDED_SCALAR_READS_ON.replace(Some(on));
            let l = lowering_of(h);
            super::TEST_BOUNDED_SCALAR_READS_ON.set(was);
            l
        };
        assert_eq!(BOUNDED_SCALAR_READS, [0xfd67_a8f1_ed9d_bd52, 0x99c7_7b68_6a2d_332c]);
        for &h in BOUNDED_SCALAR_READS {
            assert_eq!(with(true, h), Lowering { bounded_scalar_reads: true, ..Lowering::default() }, "{h:016x}");
            assert_eq!(with(false, h), Lowering::default(), "{h:016x}, BREAK");
            assert!(rule_of(h).is_none() && !idle_lds_reads_of(h) && !stripped_gone_of(h), "{h:016x} in another table");
        }
        assert!(!with(true, 0xfd67_a8f1_ed9d_bd53).bounded_scalar_reads);
        assert!(!crate::SWITCHES.contains(&"COROQ_BOUNDED_SCALAR_READS"), "a switch that keys every translation");
    }

    #[test]
    fn the_fma_split_names_the_tiled_cascades_alpha_alone() {
        assert_eq!(FMA_SPLIT, [0xab54_55fc_6abb_804f]);
        assert!(fma_split_from(None) && fma_split_from(Some("1")) && !fma_split_from(Some(" 0 ")));
        assert!(!fma_split_of(0x922e_1d0e_e1e1_9a85) && !lowering_of(0x922e_1d0e_e1e1_9a85).fma_split);
        assert!(crate::SWITCHES.contains(&"COROQ_FMA_SPLIT"), "out of the cache key");
    }

    #[test]
    fn the_shadow_mask_programs_are_wave_wide() {
        for h in [0x0a5e_cfee_6b79_e13b, 0xbc76_c37f_9fa3_672b, 0x12b0_005a_30bc_18a9] {
            assert_eq!(rule_of(h), Some(Rule::WaveWide), "{h:016x}");
            assert!(IDLE_LDS_READS.contains(&h), "{h:016x}");
        }
    }

    #[test]
    fn the_cube_array_programs_reach_the_lowering() {
        assert_eq!(super::CUBE_ARRAYS.len(), 6);
        for (n, &(h, offset)) in super::CUBE_ARRAYS.iter().enumerate() {
            assert!(!super::CUBE_ARRAYS[..n].iter().any(|e| e.0 == h), "{h:016x} twice in CUBE_ARRAYS");
            assert_eq!(lowering_of(h).cube_array_sample, super::cube_arrays_on().then_some(offset), "{h:016x}");
        }
        assert_eq!(lowering_of(0).cube_array_sample, None);
    }

    #[test]
    fn the_local_wave_bodies_name_the_shadow_mask_programs() {
        assert_eq!(super::LOCAL_WAVE_BODY.len(), 5);
        for &(h, parts) in super::LOCAL_WAVE_BODY {
            assert!(parts.iter().all(|&(from, to)| from < to) && parts.is_sorted_by(|a, b| a.1 < b.0), "{h:016x}");
            assert_eq!(rule_of(h), Some(Rule::WaveWide), "{h:016x}");
        }
        assert!(lowering_of(0).local_wave_body.is_empty());
    }

    #[test]
    fn the_light_words_lie_in_the_local_wave_bodies() {
        assert_eq!(super::LIGHT_WORDS.len(), 4);
        for &(h, words) in super::LIGHT_WORDS {
            let body = super::LOCAL_WAVE_BODY.iter().find(|e| e.0 == h).expect("a program with a local wave body").1;
            for &(from, to) in words {
                assert!(from < to && body.iter().any(|&(a, b)| a <= from && to <= b), "{h:016x} {from:#x}");
            }
            let l = lowering_of(h);
            assert_eq!(l.light_words, if l.local_wave_body.is_empty() || !super::light_words_shared() { &[] } else { words });
        }
        assert!(lowering_of(0).light_words.is_empty());
    }

    #[test]
    fn the_relief_programs_have_their_three_numbers_and_no_other_program_has() {
        assert_eq!(super::SURFACE_RELIEF.len(), 35);
        for (n, &(h, relief)) in super::SURFACE_RELIEF.iter().enumerate() {
            assert!(!super::SURFACE_RELIEF[..n].iter().any(|e| e.0 == h), "{h:016x} twice in SURFACE_RELIEF");
            let [near, slope, most] = relief.sites;
            assert!(slope < near && near < most && relief.sites.iter().all(|at| at % 4 == 0), "{h:016x}");
            assert!((relief.search as usize) < super::super::TITLE_STEPS.len(), "{h:016x}");
            assert_eq!(lowering_of(h).relief, super::surface_relief_on().then_some(relief), "{h:016x}");
            assert_eq!(super::relief::without(|| lowering_of(h)).relief, None, "{h:016x}");
            assert_eq!(lowering_of(h ^ 1).relief, None, "{:016x}", h ^ 1);
        }
        let both = 0x433f_b2ae_ec8a_63f2;
        assert!(lowering_of(both).chosen_samplers && lowering_of(both).relief.is_some() == super::surface_relief_on());
    }

    #[test]
    fn the_hair_shadow_programs_take_branches_by_the_wave_but_on_older_intel_cards() {
        use super::super::{IntelProfile, Vendor, with_intel_profile};
        let was = super::super::profile::TEST_VENDOR.get();
        for (vendor, newer) in [(Vendor::Nvidia, false), (Vendor::Amd, false), (Vendor::Intel, false), (Vendor::Intel, true)] {
            super::super::profile::TEST_VENDOR.set(Some(vendor));
            let wide = super::hair_shadows_wide() && (vendor != Vendor::Intel || newer);
            with_intel_profile(IntelProfile::of(&[(IntelProfile::WIDE_FORMS, newer)]), || {
                for h in super::HAIR_SHADOWS {
                    let listed = WHOLE.iter().find(|e| e.0 == h).map(|e| e.1);
                    assert_eq!(rule_of(h), if wide { Some(Rule::WaveWide) } else { listed }, "{h:016x} {vendor:?}");
                    assert!(wide || lowering_of(h).local_wave_body.is_empty(), "{h:016x} {vendor:?}");
                }
            });
        }
        super::super::profile::TEST_VENDOR.set(was);
    }

    #[test]
    fn the_volume_and_sun_tile_rules_are_program_specific() {
        let volume = super::SUBMERGED_VOLUME_COLUMNS;
        assert_eq!(lowering_of(volume).submerged_volume_columns, super::submerged_volume_columns_on());
        assert!(!lowering_of(volume ^ 1).submerged_volume_columns);
        assert!(super::switch_from(None) && super::switch_from(Some("1")));
        assert!(!super::switch_from(Some(" 0 ")));
        assert_eq!(super::code_rules_for(7424, 0x7c6d_ae8c_1b0c_607b).count(), if super::sun_tile_pack() { 2 } else { 0 });
        assert_eq!(super::code_rules_for(7424, 0x7c6d_ae8c_1b0c_607a).count(), 0);
        for name in [
            "COROQ_CUBE_ARRAYS",
            "COROQ_EARLY_LEAF_KILLS",
            "COROQ_GI_LOW_HISTORY",
            "COROQ_HAIR_SHADOWS_WIDE",
            "COROQ_HALVES_MEET",
            "COROQ_LAMP_SHADOW_FENCE",
            "COROQ_LIGHT_WORDS_SHARED",
            "COROQ_LOCAL_WAVE_BODY",
            "COROQ_PLAIN_PRODUCTS",
            "COROQ_SUBMERGED_VOLUME_COLUMNS",
            "COROQ_SUN_TILE_PACK",
            "COROQ_SURFACE_RELIEF",
        ] {
            assert!(super::super::key::LATER_SWITCHES.contains(&name), "{name} out of the later switches");
            assert!(!crate::SWITCHES.contains(&name), "{name} keys every translation");
        }
    }

    #[test]
    fn the_low_illumination_detour_goes_out_and_comes_back() {
        let [there, detour] = super::GI_LOW_HISTORY else { panic!("one branch and its detour") };
        assert_eq!((there.len, there.fnv), (detour.len, detour.fnv));
        assert!(detour.to <= there.len && there.to - there.from == 4 && detour.to - detour.from == 16);
        let lands = |at: usize, word: u32| at.wrapping_add_signed(4 + 4 * isize::from(word as u16 as i16));
        assert_eq!(there.words[0] >> 16, 0xBF82);
        assert_eq!(lands(there.from, there.words[0]), detour.from);
        let &[test, skip, scale, back] = detour.words else { panic!("four words") };
        assert_eq!(test, 0xBF05_802A);
        assert_eq!((skip >> 16, back >> 16), (0xBF85, 0xBF82));
        assert_eq!(lands(detour.from + 4, skip), detour.from + 12);
        assert_eq!(scale >> 25, 0x07);
        assert_eq!(lands(detour.from + 12, back), there.to);
        assert_eq!(super::code_rules_for(there.len, there.fnv).count(), if super::gi_low_history() { 2 } else { 0 });
        assert_eq!(super::code_rules_for(there.len, there.fnv ^ 1).count(), 0);
    }

    #[test]
    fn an_early_kill_comes_back_and_writes_nothing_the_program_holds() {
        use crate::ir::{EXEC, M0, Reg};
        let (programs, rest) = super::EARLY_LEAF_KILLS.as_chunks::<3>();
        assert!((programs.len(), rest.len()) == (3, 0));
        let lands = |at: usize, word: u32| at.wrapping_add_signed(4 + 4 * isize::from(word as u16 as i16));
        for rules in programs {
            let [site, end, detour] = rules;
            assert!(rules.iter().all(|r| (r.len, r.fnv, r.every_host) == (site.len, site.fnv, true)));
            assert_eq!((site.to - site.from, site.words[0] >> 16, lands(site.from, site.words[0])), (8, 0xBF82, detour.from));
            assert_eq!((detour.from, detour.to - detour.from), (site.len, 4 * detour.words.len()));
            let branch = |op: u32| {
                let mut found = (0..detour.words.len()).filter(|&k| detour.words[k] >> 16 == op);
                let k = found.next().expect("a branch");
                assert!(found.next().is_none(), "one branch of the kind");
                (k, lands(detour.from + 4 * k, detour.words[k]))
            };
            assert_eq!(branch(0xBF82), (detour.words.len() - 1, site.to));
            let (kill, dead) = branch(0xBF84);
            let live = detour.words[kill - 1] >> 16 & 0x7F;
            assert_eq!(detour.words[kill - 1], 0x8A80_0000 | live << 16 | u32::from(EXEC) << 8 | live);
            assert_eq!(end.words, [0x8780_0000 | u32::from(EXEC) << 16 | live << 8 | u32::from(EXEC)]);
            assert!(site.to < end.from && end.to <= dead && dead < site.len);

            let mut code: Vec<u8> = std::iter::repeat_n(super::S_NOP, site.len / 4).flat_map(u32::to_le_bytes).collect();
            for at in [dead - 4, site.len - 4] {
                code[at..at + 4].copy_from_slice(&0xBF81_0000u32.to_le_bytes());
            }
            super::rewrite(&mut code, &rules.iter().collect::<Vec<_>>());
            assert_eq!(code.len(), detour.to);
            let p = crate::ir::build(&code, true, 32).expect("every word is an instruction");
            let live = live as u8;
            let held = |r: Reg| match r {
                Reg::V(v) => !(24..32).contains(&v),
                Reg::S(s) => !matches!(s, 0..4 | 20..24 | 28..36 | M0 | EXEC | 127) && !(live..live + 2).contains(&s),
                Reg::Scc => false,
            };
            let written = p.blocks.iter().filter(|b| b.offset >= site.len).flat_map(|b| &b.insts).flat_map(|i| &i.writes);
            let lost: Vec<Reg> = written.map(|w| w.0).filter(|&r| held(r)).collect();
            assert!(lost.is_empty(), "{lost:?}");
        }
    }

    #[test]
    fn a_kill_comes_early_only_where_a_whole_quad_leaves_together() {
        use super::super::{Vendor, profile::TEST_VENDOR};
        let first = &super::EARLY_LEAF_KILLS[0];
        let rules = || super::code_rules_for(first.len, first.fnv).count();
        let was = TEST_VENDOR.replace(Some(Vendor::Nvidia));
        let taken = if super::leaves_asked(std::env::var("COROQ_EARLY_LEAF_KILLS").ok().as_deref()) { 3 } else { 0 };
        assert_eq!(rules(), taken);
        assert_eq!(super::with_early_kills(rules), 3);
        assert_eq!(super::with_late_kills(rules), 0);
        assert_eq!(super::super::was::before(|| super::with_early_kills(rules)), 0, "a program kept as it was");
        assert_eq!(super::code_rules_for(first.len, first.fnv ^ 1).count(), 0);
        for vendor in [Vendor::Amd, Vendor::Intel] {
            TEST_VENDOR.set(Some(vendor));
            assert_eq!(super::with_early_kills(rules), 0, "{vendor:?}");
        }
        TEST_VENDOR.set(was);
    }

    #[test]
    fn whether_the_leaves_go_early_is_said_outside_the_key() {
        use super::super::key::{INPUTS, SOURCE_DIRS};
        let mut in_the_key = INPUTS.iter().chain(&SOURCE_DIRS);
        assert!(!in_the_key.any(|input| "early_leaf_kills.rs".starts_with(input)));
        let asked = [None, Some("0"), Some("1")].map(super::leaves_asked);
        assert_eq!(asked, [super::LEAVES_GO_EARLY, false, true]);
    }

    #[test]
    fn the_programs_of_plain_products_are_in_order_and_said_outside_the_key() {
        use super::super::key::{INPUTS, SOURCE_DIRS};
        assert!(super::PLAIN.programs.is_sorted_by(|a, b| a < b));
        let mut in_the_key = INPUTS.iter().chain(&SOURCE_DIRS);
        assert!(!in_the_key.any(|input| "plain_products.rs".starts_with(input)));
        use super::Asked::{Everywhere, Listed, Nowhere};
        let unset = if super::PLAIN.on { Listed } else { Nowhere };
        let asked = [None, Some(""), Some("0"), Some(" 1 "), Some("all")].map(super::plain_products_asked);
        assert_eq!(asked, [unset, unset, Nowhere, Listed, Everywhere]);
    }

    #[test]
    fn plain_products_are_for_the_programs_of_the_list_on_a_geforce() {
        use super::super::{Vendor, profile::TEST_VENDOR, tried::trying, was};
        let listed = super::PLAIN.programs[0];
        let other = (1..).map(|k| listed ^ k).find(|&h| !super::PLAIN.holds(h)).expect("a program out of the list");
        let was = TEST_VENDOR.get();
        for vendor in Vendor::ALL {
            TEST_VENDOR.set(Some(vendor));
            let of = |h| {
                let _entered = super::enter_hash(h);
                super::plain_products()
            };
            let geforce = vendor == Vendor::Nvidia;
            assert_eq!([listed, other].map(of), [geforce && super::PLAIN.on, false], "{vendor:?}");
            assert_eq!([listed, other].map(|h| trying(&[super::PLAIN_PRODUCTS], || of(h))), [geforce, false], "{vendor:?}");
            assert_eq!([listed, other].map(|h| super::with_plain_products(|| of(h))), [true; 2], "{vendor:?}");
            assert_eq!([listed, other].map(|h| super::with_ruled_products(|| of(h))), [false; 2], "{vendor:?}");
            assert!(!was::before(|| super::with_plain_products(|| of(listed))), "a program kept as it was");
        }
        TEST_VENDOR.set(was);
    }
}
