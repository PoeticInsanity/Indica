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
pub mod resource;
#[path = "../../coroq-shader/src/shadow_atlas.rs"]
mod shadow_atlas;
pub mod spill;
pub mod structure;
pub mod wave_skip;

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
    "COROQ_BUFSIZE_HANDLE",
    "COROQ_EMIT_FIX",
    "COROQ_EXACT",
    "COROQ_EXECZ_WAVE_SKIP",
    "COROQ_FIRE_FIX",
    "COROQ_FIRSTLANE_OWN",
    "COROQ_FIRST_THREAD_LDS",
    "COROQ_FP32_DENORM",
    "COROQ_GROUP_LIMIT",
    "COROQ_HANDLE_INDEX_KIND",
    "COROQ_INT_IMAGE_LOADS",
    "COROQ_INTERP_HALVES",
    "COROQ_INTERP_ROWS",
    "COROQ_JOIN_EDGES",
    "COROQ_KILL_EXITS",
    "COROQ_LDS_BOUNDS",
    "COROQ_LDS_LOCKSTEP",
    "COROQ_LDS_NEGATED_ADD_CAS",
    "COROQ_LOOP_CAPS",
    "COROQ_LOOP_EXIT",
    "COROQ_LOOP_REPORT",
    "COROQ_MAD64_WORDS",
    "COROQ_MESH_EARLY_OUTPUTS",
    "COROQ_MESH_EDGE_FLAGS",
    "COROQ_MESH_EXACT_COUNTS",
    "COROQ_MIN_MAX_FORMS",
    "COROQ_PAIRS_BALLOT_REGION",
    "COROQ_PAIRS_LDS_SYNC",
    "COROQ_POINT_ROUND",
    "COROQ_RQ_BRANCH",
    "COROQ_RQ_TMIN",
    "COROQ_SCALAR_WAVE",
    "COROQ_SCALAR_WAVE_PIXEL",
    "COROQ_SELECT_MASK_LANES",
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
    "COROQ_SPLIT_JOINS",
    "COROQ_SSR_PREPASS_FORM",
    "COROQ_STAGE_LOOP_LIMITS",
    "COROQ_STALL_GUARD",
    "COROQ_THREAD_TICKET",
    "COROQ_TILE_LDS_FORM",
    "COROQ_UNIFORM_HEAP",
    "COROQ_USER_DATA_DYNAMIC_ROW",
    "COROQ_WAVE32_LANE_NUMBER",
    "COROQ_WAVE64_PAIRED",
    "COROQ_WAVE_LOCAL",
    "COROQ_WAVE_ZERO_MASK",
    "COROQ_WIDE_BARRIER_GUARD",
    "COROQ_ZERO_STRIDE_NULL",
];
