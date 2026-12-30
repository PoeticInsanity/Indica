// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::OsString;
use std::sync::OnceLock;

use super::{HwStage, Vendor};

#[path = "../../translation_format.rs"]
pub mod translation_format;
pub use translation_format::*;

pub const SOURCES_DIGEST: &str = env!("COROQ_SHADER_SOURCES_DIGEST");

#[cfg(feature = "test-kernels")]
pub const TOLD: &str = include_str!(concat!(env!("OUT_DIR"), "/sources-told.txt"));

pub const MAKERS: [&str; 3] = ["nvidia", "amd", "intel"];

pub fn lists(vendor: Vendor) -> &'static [u8; 32] {
    const LISTS: [[u8; 32]; 4] = include!(concat!(env!("OUT_DIR"), "/lists.rs"));
    &LISTS[vendor as usize]
}

pub fn release_build() -> bool {
    env!("COROQ_SHADER_RELEASE") == "1" && !cfg!(debug_assertions)
}

pub fn program_id(container: &[u8]) -> u64 {
    short(blake3::hash(container).as_bytes())
}

pub fn manifest() -> Option<&'static Manifest> {
    static TABLE: OnceLock<Option<Manifest>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            Manifest::parse(
                include_str!(concat!(env!("OUT_DIR"), "/translation-manifest.txt")),
                include_bytes!(concat!(env!("OUT_DIR"), "/translation-digests.bin")),
                include_bytes!(concat!(env!("OUT_DIR"), "/translation-ids.bin")),
            )
            .ok()
        })
        .as_ref()
}

pub const LATER_SWITCHES: &[&str] = &[
    "COROQ_BOUNDED_SCALAR_READS",
    "COROQ_COMPACT_EXPORTS",
    "COROQ_CUBE_ARRAYS",
    "COROQ_EARLY_LEAF_KILLS",
    "COROQ_GI_LOW_HISTORY",
    "COROQ_HAIR_SHADOWS_WIDE",
    "COROQ_HALVES_MEET",
    "COROQ_LAMP_SHADOW_FENCE",
    "COROQ_LANE_SLOTS",
    "COROQ_LIGHT_WORDS_SHARED",
    "COROQ_LOCAL_WAVE_BODY",
    "COROQ_MESH_FOLD",
    "COROQ_MESH_FOLD_FORKS",
    "COROQ_MESH_KEEP",
    "COROQ_PLAIN_PRODUCTS",
    "COROQ_RAY_ID_READS",
    "COROQ_SHADOW_ATLAS_ORDER",
    "COROQ_SUBMERGED_VOLUME_COLUMNS",
    "COROQ_SUN_TILE_PACK",
    "COROQ_SURFACE_RELIEF",
    "COROQ_WHOLE_WIRES",
    "COROQ_WIDE_TILES",
];

pub fn makers_switches() -> impl Iterator<Item = &'static str> {
    use super::{amd, bitcode::opt::own_lights, lower::intel};
    [own_lights::OWN_SWITCHES, amd::OWN_SWITCHES, intel::OWN_SWITCHES].into_iter().flatten().copied()
}

pub const EMULATION: &[&str] = &[
    "COROQ_VIEW_LIMIT",
    "COROQ_HOST_MAX_WAVE",
    "COROQ_HOST_VENDOR",
    "COROQ_VENDOR_AS",
    "COROQ_WARP",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectiveSettings {
    pub diagnostics: bool,
    pub max_wave: u32,
    pub wave32: bool,
    pub vendor: Vendor,
    pub amd: u8,
    pub intel: u8,
    pub doubles: bool,
    pub native_half: bool,
    pub zeros_ordered: bool,
    pub view_heap: u32,
    pub view_title: u32,
    pub loop_limit: u32,
    pub loop_report: bool,
    pub loop_caps: bool,
    pub shader_opt: u32,
    pub kill_exits: bool,
    pub kills_go_on: bool,
    pub dynamic_row: bool,
    pub promote_bindings: bool,
    pub root_budget_guard: bool,
    pub switches: Vec<(&'static str, Option<OsString>)>,
    pub later: Vec<(&'static str, OsString)>,
}

pub fn effective_settings() -> EffectiveSettings {
    effective_settings_with(super::global_promote_bindings_enabled())
}

pub fn effective_settings_with(promote_bindings: bool) -> EffectiveSettings {
    let max_wave = super::lower::host_max_wave();
    let vendor = super::host_vendor();
    EffectiveSettings {
        diagnostics: cfg!(feature = "diagnostics"),
        max_wave,
        wave32: max_wave == 32,
        vendor,
        amd: super::amd_profile().key(),
        intel: super::intel_profile().key(),
        doubles: super::host_doubles(),
        native_half: super::host_native_half(),
        zeros_ordered: super::host_zeros_ordered(),
        view_heap: super::view_heap_limit(),
        view_title: super::view_title_limit(),
        loop_limit: super::loop_limit(),
        loop_report: super::loop_report(),
        loop_caps: super::loop_caps(),
        shader_opt: super::shader_opt(),
        kill_exits: super::kill_exits(),
        kills_go_on: super::kills_go_on(),
        dynamic_row: super::dynamic_row_mode().takes(vendor),
        promote_bindings,
        root_budget_guard: super::root_budget_guard(),
        switches: crate::SWITCHES.iter().map(|&name| (name, std::env::var_os(name))).collect(),
        later: LATER_SWITCHES
            .iter()
            .copied()
            .chain(makers_switches())
            .filter_map(|name| std::env::var_os(name).map(|v| (name, v)))
            .collect(),
    }
}

fn bytes(out: &mut Vec<u8>, v: &[u8]) {
    out.extend((v.len() as u64).to_le_bytes());
    out.extend(v);
}

impl EffectiveSettings {
    pub fn custom(&self) -> bool {
        self.switches.iter().any(|(_, v)| v.is_some())
            || !self.later.is_empty()
            || EMULATION.iter().any(|name| std::env::var_os(name).is_some())
    }

    pub fn encode(&self) -> Vec<u8> {
        let Self {
            diagnostics,
            max_wave,
            wave32,
            vendor,
            amd,
            intel,
            doubles,
            native_half,
            zeros_ordered,
            view_heap,
            view_title,
            loop_limit,
            loop_report,
            loop_caps,
            shader_opt,
            kill_exits,
            kills_go_on,
            dynamic_row,
            promote_bindings,
            root_budget_guard,
            switches,
            later,
        } = self;
        let mut out = 1u32.to_le_bytes().to_vec();
        out.push(u8::from(*diagnostics));
        out.extend(max_wave.to_le_bytes());
        out.push(u8::from(*wave32));
        out.extend([*vendor as u8, *amd, *intel]);
        out.extend([doubles, native_half, zeros_ordered].map(|v| u8::from(*v)));
        for n in [view_heap, view_title, loop_limit, shader_opt] {
            out.extend(n.to_le_bytes());
        }
        out.extend(
            [loop_report, loop_caps, kill_exits, kills_go_on, dynamic_row, promote_bindings, root_budget_guard]
                .map(|v| u8::from(*v)),
        );
        out.extend((switches.len() as u64).to_le_bytes());
        for (name, value) in switches {
            bytes(&mut out, name.as_bytes());
            out.push(u8::from(value.is_some()));
            if let Some(v) = value {
                bytes(&mut out, v.as_encoded_bytes());
            }
        }
        out.extend((later.len() as u64).to_le_bytes());
        for (name, v) in later {
            bytes(&mut out, name.as_bytes());
            bytes(&mut out, v.as_encoded_bytes());
        }
        out
    }

    pub fn text(&self) -> String {
        format!("settings=1 data={}", hex(&self.encode()))
    }
}

pub fn settings_hash(s: &EffectiveSettings) -> [u8; 32] {
    hash_text(&s.text())
}

pub fn signature_of(s: &EffectiveSettings) -> [u8; 16] {
    settings_hash(s)[..16].try_into().unwrap()
}

pub fn translation_stage(container: &[u8]) -> Option<HwStage> {
    let c = crate::Container::parse(container).ok()?;
    super::translated_program(&c).ok().map(|p| p.stage)
}

pub fn translation_scoped() -> bool {
    super::FIXED_ROWS.get()
        || super::LISTS_ONLY.get()
        || super::PROMOTIONS_OFF.get()
        || super::emulated::scoped()
        || super::mesh_fold::held()
        || super::host_uses_wave32() != (super::lower::host_max_wave() == 32)
}
