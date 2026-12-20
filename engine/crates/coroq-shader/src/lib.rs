// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod bvh;
pub mod dxbc;
pub mod dxil;
pub mod emit;
pub mod gfx10;
pub mod io;
pub mod ir;
pub mod native;
pub mod shadow_atlas;
pub mod resource;
pub mod spill;
pub mod structure;
pub mod wave_skip;
pub mod wide_tiles;

pub use dxbc::{Container, FourCC, Part};
pub use dxil::{DxilProgram, ShaderKind, XboxExtras};
pub use native::{
    HwStage, NativeProgram, ResourceType, RootParam, RootType, UsedResource, native_programs,
};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ShaderError {
    #[error("not a DXBC container")]
    NotDxbc,
    #[error("malformed shader: {0}")]
    Malformed(&'static str),
    #[error("GFX10 code at {offset:#x}: {reason}")]
    Isa { offset: usize, reason: &'static str },
    #[error("GFX10 code at {offset:#x}: {what} is not supported")]
    Unsupported { offset: usize, what: &'static str },
}

pub fn sources() -> &'static [u8; 32] {
    const SOURCES: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/sources.rs"));
    &SOURCES
}

pub const SWITCHES: &[&str] = &[
    "COROQ_AMD_KEEP_FIRST_LANE",
    "COROQ_AMD_KEEP_HEAP_MARKS",
    "COROQ_AMD_PLAIN_BRANCHES",
    "COROQ_AMD_WAVE32",
    "COROQ_BOUNDED_ROOT_BYTES",
    "COROQ_BUFSIZE_HANDLE",
    "COROQ_BUNDLE_TABLE_SRVS",
    "COROQ_D16_INTEGER_VIEWS",
    "COROQ_CLASSIFIER_UINT",
    "COROQ_DIRECT_BINDINGS",
    "COROQ_EXACT",
    "COROQ_EXECZ_WAVE_SKIP",
    "COROQ_F1_FAST_SCAN",
    "COROQ_FAST_FP",
    "COROQ_FIRE_FIX",
    "COROQ_FIRSTLANE_OWN",
    "COROQ_FIRST_THREAD_LDS",
    "COROQ_FIXED_LDS_STORES",
    "COROQ_FMA_SPLIT",
    "COROQ_FP32_DENORM",
    "COROQ_GI_ULTRA_PROBE_FIX",
    "COROQ_GROUP_LIMIT",
    "COROQ_HANDLE_INDEX_KIND",
    "COROQ_HEAP_NONUNIFORM",
    "COROQ_HELPER_OWN_VALUES",
    "COROQ_INT_IMAGE_LOADS",
    "COROQ_INTEL_KILL_LEAVE",
    "COROQ_INTERP_HALVES",
    "COROQ_INTERP_ROWS",
    "COROQ_JOIN_EDGES",
    "COROQ_KILL_EXITS",
    "COROQ_LDS_BOUNDS",
    "COROQ_LDS_LOCKSTEP",
    "COROQ_LDS_NEGATED_ADD_CAS",
    "COROQ_LDS_WAVE_FENCE",
    "COROQ_LIGHTING_GATES",
    "COROQ_LOOP_CAPS",
    "COROQ_LOOP_EXIT",
    "COROQ_LOOP_FOLD",
    "COROQ_LOOP_LIGHTING_GATES",
    "COROQ_LOOP_REPORT",
    "COROQ_LOOP_TAILS",
    "COROQ_MAD64_WORDS",
    "COROQ_MATERIAL_TILES_WIDE",
    "COROQ_MESH_EARLY_OUTPUTS",
    "COROQ_MESH_EDGE_FLAGS",
    "COROQ_MESH_EXACT_COUNTS",
    "COROQ_MIN_MAX_FORMS",
    "COROQ_NATIVE_MAX_MIN_EXACT",
    "COROQ_OPT_MORE",
    "COROQ_PACKED_SHIFTS",
    "COROQ_PAIRED_SHADOWS",
    "COROQ_PAIRS_BALLOT_REGION",
    "COROQ_PAIRS_LDS_SYNC",
    "COROQ_PIXEL_WAVE_SKIP",
    "COROQ_POINT_ROUND",
    "COROQ_PROMOTED_CBV_BOUNDS",
    "COROQ_PROMOTED_CBV_SHIFT",
    "COROQ_PROMOTE_BINDINGS",
    "COROQ_PROMOTE_CBVS",
    "COROQ_PROMOTE_SAMPLERS",
    "COROQ_PROMOTE_SRVS",
    "COROQ_PROMOTE_TABLE_SRVS",
    "COROQ_PROMOTE_TABLE_UAVS",
    "COROQ_RDNA_FLOAT",
    "COROQ_REFLECTION_CACHE_FIX",
    "COROQ_REFLECTION_CACHE_SIBLINGS",
    "COROQ_REFLECTION_RECORDS",
    "COROQ_RESOLVE_VOLUMETRICS_WIDE",
    "COROQ_ROOT_BUDGET_GUARD",
    "COROQ_RQ_BRANCH",
    "COROQ_RQ_TMIN",
    "COROQ_SCALAR_WAVE",
    "COROQ_SCALAR_WAVE_PIXEL",
    "COROQ_SELECT_MASK_LANES",
    "COROQ_SHADER_D2",
    "COROQ_SHADER_FLOW",
    "COROQ_SHADER_GUARDED_VALUES",
    "COROQ_SHADER_HEAP_SIGN",
    "COROQ_SHADER_LOOP_LIMIT",
    "COROQ_SHADER_NATIVE_FLOAT",
    "COROQ_SHADER_NONUNIFORM_HELPER",
    "COROQ_SHADER_OPT",
    "COROQ_SHADER_TABLE_BASE",
    "COROQ_SHADER_WIDE_READS",
    "COROQ_SHADOW_TILED_FORM",
    "COROQ_SLOT_ADDRESSES",
    "COROQ_SMEM_VEC",
    "COROQ_SOUND_FLOATS",
    "COROQ_SPLIT_JOINS",
    "COROQ_SSR_PREPASS_FORM",
    "COROQ_STAGE_LOOP_LIMITS",
    "COROQ_STAGE_WEIGHTS",
    "COROQ_STALL_GUARD",
    "COROQ_TABLE_SLOT_SHIFTS",
    "COROQ_THREAD_TICKET",
    "COROQ_TILED_SHADOWS",
    "COROQ_TILE_LDS_FORM",
    "COROQ_UNIFIED_ABI_PLANNER",
    "COROQ_UNIFORM_FIRST_LANE",
    "COROQ_UNIFORM_HEAP",
    "COROQ_USER_DATA_DYNAMIC_ROW",
    "COROQ_WAVE32_LANE_NUMBER",
    "COROQ_WAVE64_PAIRED",
    "COROQ_WAVE_FAST_SKIP",
    "COROQ_WAVE_LOCAL",
    "COROQ_WAVE_LOOP_CAP",
    "COROQ_WAVE_SCALAR_TESTS",
    "COROQ_WAVE_SPLIT_GUARD",
    "COROQ_WAVE_ZERO_MASK",
    "COROQ_WIDE_BARRIER_GUARD",
    "COROQ_WRITE_ONLY_LDS_STRIP",
    "COROQ_ZERO_STRIDE_NULL",
];
