// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod abi;
mod alike;
#[cfg(test)]
mod alike_tests;
#[cfg(test)]
mod bench;
#[cfg(test)]
mod bounded_reads_tests;
#[cfg(test)]
mod direct_tests;
#[cfg(test)]
mod sim_host;
#[cfg(test)]
mod made_tests;
#[cfg(test)]
mod made_scalar_tests;
#[cfg(test)]
mod user_kinds_tests;
#[cfg(test)]
mod user_rows_tests;
#[cfg(test)]
mod counted_tests;
#[cfg(test)]
mod wave64_exact_tests;
#[cfg(test)]
mod wave64_tests;
#[cfg(test)]
mod wave_pin_tests;
#[cfg(test)]
mod valu_tests;
#[cfg(test)]
mod compare_tests;
#[cfg(test)]
mod f16_tests;
#[cfg(test)]
mod fp16_exports_tests;
#[cfg(test)]
mod early_outputs_tests;
#[cfg(test)]
mod exec_loops_tests;
mod bitcode;
#[cfg(test)]
mod threads_tests;
pub(crate) mod by_hash;
pub use by_hash::{code_key, rules_for};
pub mod sites;
mod color_slots;
#[cfg(test)]
mod color_slots_tests;
mod container;
mod counted;
pub mod emulated;
pub mod exact;
pub mod exact_check;
pub mod mesh_fold;
#[cfg(feature = "test-kernels")]
pub mod reduction_probe;
#[cfg(test)]
mod exact_check_tests;
#[cfg(test)]
mod float_mode_tests;
#[cfg(test)]
mod flow_bench_tests;
#[cfg(test)]
mod fmac_tests;
#[cfg(test)]
mod group_limit_tests;
#[cfg(test)]
mod bufsize_tests;
#[cfg(test)]
mod join_edges_tests;
#[cfg(test)]
mod loop_exit_tests;
#[cfg(feature = "host")]
pub mod host;
pub mod key;
#[cfg(test)]
mod lane_select_tests;
mod lower;
mod made;
#[cfg(test)]
mod mesh_counts_tests;
mod mesh_prune;
#[cfg(test)]
mod mesh_prune_tests;
mod out_rows;
#[cfg(test)]
mod out_rows_tests;
mod own_bits;
mod amd;
mod half_native;
pub use amd::{
    AmdProfile, Generation, Kills, amd_profile, amd_sources, lane_bits_stay, listed_kills, places_values,
    set_amd_profile, whole_waves, with_drops_masked,
};
pub use lower::intel::{
    IntelProfile, VIEW_INT32, VIEW_INTEGER, VIEW_SIGNED, intel_profile, intel_sources, set_intel_profile,
    with_intel_profile,
};
mod profile;
#[cfg(test)]
mod host_profile_tests;
#[cfg(test)]
mod kill_exits_tests;
mod rect;
mod rr_strip;
pub use rr_strip::{RT_OPAQUE, RrRtBlend, RrStrip, parse_rr_rt_blend, rr_rt_blend, rr_strip, with_rr_strip};
#[cfg(test)]
mod point_round_tests;
#[cfg(test)]
mod ray_id_reads_tests;
#[cfg(test)]
mod rq_branch_tests;
mod sampler;
#[cfg(test)]
mod scalar_wave_tests;
#[cfg(test)]
mod wave_skip_tests;
mod shader;
#[cfg(test)]
mod shadow_tiled_tests;
#[cfg(test)]
mod simt_tests;
#[cfg(test)]
mod slot_address_tests;
mod threading;
mod zero_order;
#[cfg(test)]
mod lane_slots_tests;
#[cfg(test)]
mod lds_bounds_tests;
#[cfg(test)]
mod lds_lockstep_tests;
#[cfg(test)]
mod tile_lds_tests;
#[cfg(test)]
mod tiles_tests;
#[cfg(test)]
mod uav_fence_tests;
#[cfg(test)]
mod uniform_heap_tests;
#[cfg(test)]
mod unused_descriptor_tests;
pub mod validator;
mod wave;
mod wave32_lane;
mod wave_split;
pub mod wide_tiles_check;
#[cfg(test)]
mod wide_tiles_check_tests;
#[cfg(test)]
mod wave32_lane_tests;
#[cfg(test)]
mod mask_data_tests;
#[cfg(test)]
mod select_mask_tests;
#[cfg(test)]
mod wave_forms_tests;
#[cfg(test)]
mod zero_stride_tests;

use crate::dxbc::{Container, FourCC};
use crate::native::{HwStage, NativeProgram, RootType};
use crate::{ShaderError, io, ir, resource, structure};

pub use mesh_prune::{
    MESH_OUTPUT_PRUNE, OutputPrune, inputs_unlinked, mesh_output_limit, mesh_output_prune, mesh_output_size, rows_differ,
    unread_outputs, with_pruned_outputs,
};
pub use sampler::{StaticSampler, UNBIASED_SAMPLERS};
pub use half_native::probe as half_probe;
pub use zero_order::{
    WORDS as ZERO_PROBE_WORDS, apart as zeros_apart, host_zeros_ordered, probe as zero_probe, set_host_zeros_ordered,
};
pub use lower::{
    d16_integer_views, host_doubles, host_native_half, host_uses_wave32, reciprocal_census, set_host_doubles, set_host_max_wave,
    set_host_native_half, with_fp16_exports, with_host_wave,
};
pub use profile::{HostProfile, Vendor, host_profile, host_vendor, set_host_vendor};
pub use rect::rect_list_gs;
pub use shader::{pinned_wave, with_wave_unpinned};
pub use shader::{
    BYTES_IN_HEAP, CONSTANTS_IN_HEAP, CONSTANTS_REACH, DIRECT_CBV_SPACE, DIRECT_CBVS,
    DIRECT_ROWS_MAX, MEMORY_FAULTS, MEMORY_PAGES, PROMOTED_CBV_BASE, PROMOTED_SRV_BASE,
    PROMOTED_TABLE_SRV_SPACE, ROOT_CBV_BYTES, ROOT_CBV_SPACE, SAMPLER_SPACE, SHIFT_PACK_SHIFT, SLOT_FAULTS,
    UnboundedRootCbv,
    SLOT_MEMORY, SLOT_SHIFTS, SLOT_STRIDES, SLOT_STRIDES_COUNT, SLOT_TABLES, SLOT_VIEW_ADDRESSES,
    TABLE_SLOT_MASK, USER_DATA_SPACE, USER_DIRECT_ROWS, USER_GROUP_BASE, USER_MEMORY_BASE,
    USER_PROMOTED_SRV_SHIFTS, USER_QUAD_MASK, USER_VIEW_ADDRESS, USER_VIEW_BIAS, ZERO_WORD_SPACE,
    heap_view_slot, set_view_heap_limit,
    set_view_title_limit, slot_addresses, view_heap_limit, view_title_limit,
};
pub use shader::{
    LOOP_REPORT_COUNT, LOOP_REPORT_DWORDS, LOOP_REPORT_ENTRIES, LOOP_REPORT_PLACE, LoopStage, loop_report_read, loop_report_slot,
};

pub const DEFAULT_LOOP_LIMIT: u32 = lower::LOOP_LIMIT;

static HOST_QUERIES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn set_host_queries(on: bool) {
    HOST_QUERIES.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn host_queries() -> bool {
    HOST_QUERIES.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn differs_without_queries(container: &[u8]) -> bool {
    if host_queries() {
        return false;
    }
    let Ok(c) = Container::parse(container) else { return false };
    if sites::listed(by_hash::hash(&c)) {
        return true;
    }
    let Ok(native) = translated_program(&c) else { return false };
    crate::gfx10::decode(&native.code)
        .is_ok_and(|code| code.iter().any(|i| i.name().is_some_and(|n| n.starts_with("image_bvh"))))
}

pub fn loop_limit() -> u32 {
    static LIMIT: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *LIMIT.get_or_init(|| {
        if cfg!(feature = "diagnostics") {
            parse_loop_limit(std::env::var("COROQ_SHADER_LOOP_LIMIT").ok().as_deref())
        } else {
            lower::LOOP_LIMIT
        }
    })
}

pub fn wave_loop_cap() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_WAVE_LOOP_CAP").map_or(true, |v| v.trim() != "0"))
}

pub fn loop_report() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        cfg!(feature = "diagnostics") && std::env::var_os("COROQ_LOOP_REPORT").is_some_and(|v| v != "0")
            || loop_caps()
    })
}
thread_local! {
    static FIRED: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[allow(dead_code)]
pub(crate) fn fired(tag: &'static str) {
    FIRED.with_borrow_mut(|f| {
        if !f.contains(&tag) {
            f.push(tag);
        }
    });
}

pub fn take_fired() -> Vec<&'static str> {
    FIRED.take()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LocalWaves {
    Off,
    Idiom,
    Approximate,
}

pub(crate) fn local_waves() -> LocalWaves {
    #[cfg(test)]
    if let Some(mode) = TEST_LOCAL.get() {
        return mode;
    }
    static MODE: std::sync::OnceLock<LocalWaves> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("COROQ_WAVE_LOCAL").as_deref().map(str::trim) {
        Ok("idiom") => LocalWaves::Idiom,
        Ok("approx") => LocalWaves::Approximate,
        _ => LocalWaves::Off,
    })
}

pub(crate) fn lane_slots() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_LANE_SLOTS.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| lane_slots_from(std::env::var("COROQ_LANE_SLOTS").ok().as_deref()))
}

fn lane_slots_from(v: Option<&str>) -> bool {
    v.is_none_or(|v| v.trim() != "0")
}

fn paired_on() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_PAIRED.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_WAVE64_PAIRED").is_none_or(|v| v != "0"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ShadowTiledForm {
    AlphaOnNvidia,
    Cascades,
    Pairs,
    General,
}

pub(super) fn shadow_tiled_form() -> ShadowTiledForm {
    #[cfg(test)]
    if let Some(on) = TEST_SHADOW_TILED_PAIRS.get() {
        return if on { ShadowTiledForm::Pairs } else { ShadowTiledForm::General };
    }
    static FORM: std::sync::OnceLock<ShadowTiledForm> = std::sync::OnceLock::new();
    *FORM.get_or_init(|| shadow_tiled_form_of(std::env::var("COROQ_SHADOW_TILED_FORM").ok().as_deref()))
}

pub(super) fn shadow_tiled_form_of(value: Option<&str>) -> ShadowTiledForm {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("pairs") => ShadowTiledForm::Pairs,
        Some("cascades") => ShadowTiledForm::Cascades,
        Some("alpha" | "nvidia") => ShadowTiledForm::AlphaOnNvidia,
        _ => ShadowTiledForm::General,
    }
}

fn paired_shadows_asked() -> Option<bool> {
    static ASKED: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| paired_shadows_asked_of(std::env::var("COROQ_PAIRED_SHADOWS").ok().as_deref()))
}

fn paired_shadows_asked_of(value: Option<&str>) -> Option<bool> {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true") => Some(true),
        Some("0" | "off" | "false") => Some(false),
        _ => None,
    }
}

pub(super) fn paired_shadows() -> bool {
    paired_shadows_asked() == Some(true)
}

pub(super) fn paired_cascades() -> bool {
    paired_shadows_asked() != Some(false)
}

pub(super) fn ssr_prepass_pairs() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_SSR_PREPASS_PAIRS.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_SSR_PREPASS_FORM").is_ok_and(|v| v.trim() == "pairs"))
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_SSR_PREPASS_PAIRS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub(super) fn tiled_shadows_stripped() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_TILED_SHADOWS").is_ok_and(|v| v.trim().eq_ignore_ascii_case("stripped")))
}

pub(super) fn tile_lds_meetings() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_TILE_LDS_MEETINGS.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_TILE_LDS_FORM").is_ok_and(|v| v.trim() == "meetings"))
}

pub(super) fn ssr_prepass_meetings() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_SSR_PREPASS_MEETINGS.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_SSR_PREPASS_FORM").is_ok_and(|v| v.trim() == "meetings"))
}

pub(crate) fn scalar_wave() -> bool {
    scalar_wave_mode() != 0
}

pub(crate) fn scalar_wave_mode() -> u8 {
    #[cfg(test)]
    if let Some(mode) = TEST_SCALAR_WAVE.get() {
        return mode;
    }
    static MODE: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| parse_scalar_wave(std::env::var("COROQ_SCALAR_WAVE").ok().as_deref()))
}

fn parse_scalar_wave(value: Option<&str>) -> u8 {
    match value.map(str::trim) {
        Some("0") => 0,
        Some("2") => 2,
        Some("3") => 3,
        _ => 1,
    }
}

pub(crate) fn scalar_wave_pixel() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_SCALAR_WAVE_PIXEL.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_SCALAR_WAVE_PIXEL").is_some_and(|v| v == "1"))
}

thread_local! {
    static SCALAR_WAVE_FORM: std::cell::RefCell<Option<structure::Structured>> = const { std::cell::RefCell::new(None) };
    static SCALAR_WAVE_EMITTED: std::cell::RefCell<Vec<([u8; 16], bool)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn scalar_wave_emitted(shader: &HostShader, taken: bool) {
    if let Some(digest) = shader.dxil.get(4..20).and_then(|d| <[u8; 16]>::try_from(d).ok()) {
        SCALAR_WAVE_EMITTED.with_borrow_mut(|e| e.push((digest, taken)));
    }
}

fn scalar_wave_census(r: &Result<HostShader, ShaderError>) {
    let emitted = SCALAR_WAVE_EMITTED.take();
    let Ok(shader) = r else { return };
    let digest = shader.dxil.get(4..20);
    if let Some(&(_, taken)) = emitted.iter().rev().find(|(d, _)| digest == Some(&d[..])) {
        fired(if taken { "ALU-3" } else { "ALU-3-KEPT" });
    }
}

fn group_limit_on() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_GROUP_LIMIT.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_GROUP_LIMIT").is_none_or(|v| v.to_str().map(str::trim) != Some("0")))
}

thread_local! {
    static GROUP_OVER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_GROUP_LIMIT: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

fn pairs_last_off() -> bool {
    #[cfg(test)]
    if TEST_NO_PAIRS_LAST.get() {
        return true;
    }
    false
}

fn net_on() -> bool {
    #[cfg(test)]
    if TEST_NO_NET.get() {
        return false;
    }
    true
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_NO_NET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static TEST_NO_PAIRS_LAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_LOCAL: std::cell::Cell<Option<LocalWaves>> = const { std::cell::Cell::new(None) };
    pub(crate) static TEST_LANE_SLOTS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    pub(crate) static TEST_PAIRED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    pub(crate) static TEST_SHADOW_TILED_PAIRS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    pub(crate) static TEST_TILE_LDS_MEETINGS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    pub(crate) static TEST_SSR_PREPASS_MEETINGS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    pub(crate) static TEST_SCALAR_WAVE: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
    pub(crate) static TEST_SCALAR_WAVE_PIXEL: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    pub(crate) static LAST_SCALAR_WAVE: std::cell::Cell<Option<Result<u32, &'static str>>> = const { std::cell::Cell::new(None) };
}

fn scalar_wave_said(_answer: Result<u32, &'static str>) {
    #[cfg(test)]
    LAST_SCALAR_WAVE.set(Some(_answer));
}

pub fn loop_caps() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_LOOP_CAPS").is_some_and(|v| !v.is_empty() && v != "0"))
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_FAST_FP: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn fast_fp() -> bool {
    if SOUND_FLOATS.get() {
        return false;
    }
    #[cfg(test)]
    if let Some(on) = TEST_FAST_FP.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| on_by_default(std::env::var("COROQ_FAST_FP").ok().as_deref()))
}

thread_local! {
    static SOUND_FLOATS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn sound_floats_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| on_by_default(std::env::var("COROQ_SOUND_FLOATS").ok().as_deref()))
}

struct RestoreSound(bool);

impl Drop for RestoreSound {
    fn drop(&mut self) {
        SOUND_FLOATS.set(self.0);
    }
}

fn with_sound_floats<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let _restore = RestoreSound(SOUND_FLOATS.replace(on || SOUND_FLOATS.get()));
    f()
}

fn on_by_default(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "" | "0" | "off" | "false" | "no"))
}

#[cfg(test)]
#[test]
fn on_by_default_is_on_unless_turned_off() {
    assert!(on_by_default(None));
    for on in ["1", " 1 ", "on", "ON", "true", "yes"] {
        assert!(on_by_default(Some(on)), "{on:?}");
    }
    for off in ["0", " 0 ", "0\r", "off", " OFF ", "false", "no", ""] {
        assert!(!on_by_default(Some(off)), "{off:?}");
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_SMEM_VEC: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub fn smem_vec() -> bool {
    #[cfg(test)]
    if let Some(v) = TEST_SMEM_VEC.get() {
        return v;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| on_by_default(std::env::var("COROQ_SMEM_VEC").ok().as_deref()))
}

pub fn lighting_gates() -> [bool; 4] {
    bitcode::opt::lighting_gates()
}

pub fn shader_opt() -> u32 {
    #[cfg(test)]
    if let Some(passes) = TEST_SHADER_OPT.get() {
        return passes;
    }
    static PASSES: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let all = *PASSES.get_or_init(|| {
        let asked = parse_shader_opt(std::env::var("COROQ_SHADER_OPT").ok().as_deref());
        if opt_more_on(std::env::var("COROQ_OPT_MORE").ok().as_deref()) {
            asked | bitcode::opt::MORE
        } else {
            asked
        }
    });
    if OPT_MORE_HELD.contains(&by_hash::current_hash()) { all & !bitcode::opt::MORE } else { all }
}

const OPT_MORE_HELD: [u64; 2] = [0xf0c9_1b4d_2578_f5bf, 0xc1ee_e35d_bc50_a9ef];

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_SHADER_OPT: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

fn opt_more_on(value: Option<&str>) -> bool {
    on_by_default(value)
}

#[cfg(test)]
#[test]
fn the_extra_passes_are_on_unless_turned_off() {
    assert!(opt_more_on(None));
    assert!(opt_more_on(Some(" 1 ")));
    assert!(!opt_more_on(Some("0")));
    assert!(!opt_more_on(Some("off")));
    assert_eq!(parse_shader_opt(None) & bitcode::opt::MORE, 0);
    assert_eq!(parse_shader_opt(None), bitcode::opt::DEFAULT);
    assert_eq!(parse_shader_opt(Some("65536")), bitcode::opt::WATERFALL);
    assert_eq!(parse_shader_opt(Some("0x4000000")), bitcode::opt::BARRIERS);
    assert_eq!(bitcode::opt::MORE & 0xFFFF, 0);
}

pub fn shader_flow() -> u32 {
    if FLOW_OFF.get() {
        return 0;
    }
    #[cfg(test)]
    if let Some(on) = TEST_SHADER_FLOW.get() {
        return if on { bitcode::opt::FLOW } else { 0 };
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = *ON.get_or_init(|| parse_shader_flow(std::env::var("COROQ_SHADER_FLOW").ok().as_deref()));
    if on { bitcode::opt::FLOW } else { 0 }
}

fn parse_shader_flow(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

thread_local! {
    static FLOW_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_SHADER_FLOW: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn without_flow<T>(f: impl FnOnce() -> T) -> T {
    let was = FLOW_OFF.replace(true);
    let r = f();
    FLOW_OFF.set(was);
    r
}

pub fn mesh_early_outputs() -> bool {
    if EARLY_OFF.get() {
        return false;
    }
    #[cfg(test)]
    if let Some(on) = TEST_MESH_EARLY_OUTPUTS.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| parse_mesh_early_outputs(std::env::var("COROQ_MESH_EARLY_OUTPUTS").ok().as_deref()))
}

fn parse_mesh_early_outputs(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

thread_local! {
    static EARLY_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_MESH_EARLY_OUTPUTS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub fn without_mesh_early_outputs<T>(f: impl FnOnce() -> T) -> T {
    let was = EARLY_OFF.replace(true);
    let r = f();
    EARLY_OFF.set(was);
    r
}

pub fn take_mesh_early_tally() -> Option<[u32; 2]> {
    lower::take_early_tally()
}

fn parse_shader_opt(value: Option<&str>) -> u32 {
    let parsed = value
        .map(str::trim)
        .and_then(|v| match v.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => v.parse().ok(),
        });
    parsed.map_or(bitcode::opt::DEFAULT, |n| n & bitcode::opt::ALL)
}

fn parse_loop_limit(value: Option<&str>) -> u32 {
    let parsed = value
        .map(str::trim)
        .and_then(|v| match v.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => v.parse().ok(),
        });
    match parsed {
        Some(n) if n > 0 => n,
        _ => lower::LOOP_LIMIT,
    }
}

pub fn container_digest(container: &[u8]) -> [u8; 16] {
    container::hash(container.get(20..).unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostShader {
    pub stage: HwStage,
    pub dxil: Vec<u8>,
    pub user_data: Vec<UserData>,
    pub samplers: Vec<[u32; 4]>,
    pub static_samplers: Vec<StaticSampler>,
    pub root_cbvs: Vec<u8>,
    pub root_srvs: Vec<u8>,
    pub root_uavs: Vec<u8>,
    pub root_indexed_views: Vec<crate::resource::RootIndexedView>,
    pub half_views: Vec<(u8, u32)>,
    pub half_accesses: u32,
    pub lds_meetings: [u32; 2],
    pub constant_reads: Vec<(u8, u32, u32, u32)>,
    pub slot_views: Vec<(u8, u32)>,
    pub direct_cbvs: Vec<(u8, u32, u32)>,
    pub promoted_cbvs: Vec<(u8, u8, u32)>,
    pub promoted_srvs: Vec<(u8, u8, u32, u32)>,
    pub promoted_table_srvs: Vec<(u8, u8, u32, u8)>,
    pub promoted_bundle: u8,
    pub promoted_samplers: Vec<(u8, u8, u32, u8)>,
    pub promoted_table_uavs: Vec<(u8, u8, u32, u8)>,
    pub raw_uav_shift_base: u8,
    pub packed_shifts: bool,
}

pub const EVERY_ENTRY: u32 = u32::MAX;

pub const ROOT_SIGNATURE_DWORDS: u32 = 64;

pub fn stage_root_cap(stage: HwStage) -> u32 {
    match stage {
        HwStage::Cs => ROOT_SIGNATURE_DWORDS,
        HwStage::Ps => 36,
        _ => 28,
    }
}

pub fn root_dwords_of(user_dwords: u32, root_cbvs: &[u8], root_srvs: &[u8], root_uavs: &[u8], tables: u32) -> u32 {
    let srvs: u32 = root_srvs.iter().map(|&s| if s == SLOT_TABLES { 1 } else { 2 }).sum();
    let uavs: u32 = root_uavs.iter().map(|&s| if s < 64 { 1 } else { 2 }).sum();
    user_dwords + 2 * root_cbvs.len() as u32 + srvs + uavs + tables
}

pub fn bundle_len(n: usize, bundle: u8) -> usize {
    let b = usize::from(bundle).min(n);
    if b >= 2 { b } else { 0 }
}

pub fn promoted_tables_of(table_srvs: usize, bundle: u8, samplers: usize, table_uavs: usize) -> u32 {
    let bundled = bundle_len(table_srvs, bundle);
    (table_srvs - bundled + usize::from(bundled != 0) + samplers + usize::from(table_uavs != 0)) as u32
}

impl HostShader {
    pub fn user_data_dwords(&self) -> u32 {
        let n = self
            .user_data
            .iter()
            .map(|u| u.index + 1)
            .max()
            .unwrap_or(0);
        n.next_multiple_of(4)
    }

    pub fn root_dwords(&self) -> u32 {
        root_dwords_of(
            self.user_data_dwords(),
            &self.root_cbvs,
            &self.root_srvs,
            &self.root_uavs,
            promoted_tables_of(
                self.promoted_table_srvs.len(),
                self.promoted_bundle,
                self.promoted_samplers.len(),
                self.promoted_table_uavs.len(),
            ),
        )
    }

    pub fn table_srv_split(&self) -> (&[(u8, u8, u32, u8)], &[(u8, u8, u32, u8)]) {
        let n = self.promoted_table_srvs.len();
        let bundled = bundle_len(n, self.promoted_bundle);
        self.promoted_table_srvs.split_at(n - bundled)
    }

    pub fn bundle_range(&self) -> Option<(u8, u8)> {
        let (_, bundled) = self.table_srv_split();
        let (first, last) = (bundled.first()?.0, bundled.last()?.0);
        Some((first, last.checked_sub(first)?.checked_add(1)?))
    }

    pub fn has_promotions(&self) -> bool {
        !(self.promoted_cbvs.is_empty()
            && self.promoted_srvs.is_empty()
            && self.promoted_table_srvs.is_empty()
            && self.promoted_samplers.is_empty()
            && self.promoted_table_uavs.is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserData {
    pub index: u32,
    pub slot: u8,
    pub root: RootType,
    pub dword: u32,
}

pub fn translate(container: &[u8]) -> Result<HostShader, ShaderError> {
    let first = translate_for_host(container);
    if matches!(first, Err(ShaderError::Unsupported { .. }))
        && lower::host_runs_wave64()
        && !host_uses_wave32()
        && let Ok(shader) = lower::with_host_wave(32, || translate_for_host(container))
    {
        return Ok(shader);
    }
    first
}

const INTEL_LANE_PAIRS: u64 = 0x804b_342c_b4b9_d1e9;

fn intel_pairs_slow(rule: Option<by_hash::Rule>, hash: u64) -> bool {
    host_vendor() == Vendor::Intel && rule == Some(by_hash::Rule::LanePairs) && hash != INTEL_LANE_PAIRS
}

fn intel_skips_wide(hash: u64, exact_only: bool) -> bool {
    host_vendor() == Vendor::Intel && skips_wide_on_intel(hash, exact_only)
}

fn skips_wide_on_intel(hash: u64, exact_only: bool) -> bool {
    hash == 0x6f22_5b64_1c5b_0708
        || (!exact_only
            && matches!(
                hash,
                0x0a5e_cfee_6b79_e13b
                    | 0xa53a_7977_fe76_2268
                    | 0xb795_3a05_b189_dfc1
                    | 0xbe14_e72d_8636_2031
                    | 0xbc76_c37f_9fa3_672b
                    | 0x12b0_005a_30bc_18a9
                    | 0xf8f7_1293_0c60_6707
                    | 0x294e_7cdd_91eb_d1f1
                    | 0xb271_1644_ca55_66cc
                    | 0x0903_8027_4598_5664
                    | 0xa893_b565_f109_94b2
            ))
}

fn intel_too_deep(dxil_bytes: usize, skips_left_out: usize) -> bool {
    host_vendor() == Vendor::Intel && too_deep_on_intel(dxil_bytes, skips_left_out)
}

fn too_deep_on_intel(dxil_bytes: usize, skips_left_out: usize) -> bool {
    dxil_bytes > 135_000 || skips_left_out >= 100
}

#[test]
fn intel_keeps_named_programs_off_slow_forms() {
    assert!(skips_wide_on_intel(0x6f22_5b64_1c5b_0708, true));
    assert!(skips_wide_on_intel(0xa53a_7977_fe76_2268, false));
    assert!(!skips_wide_on_intel(0xa53a_7977_fe76_2268, true));
    assert!(!skips_wide_on_intel(INTEL_LANE_PAIRS, false));
    assert!(!too_deep_on_intel(135_000, 99));
    assert!(too_deep_on_intel(135_001, 0));
    assert!(too_deep_on_intel(0, 100));
}

fn every_lane_forms(c: &Container, native: &NativeProgram, p: &ir::Program) -> Option<HostShader> {
    let forms = [ir::without_early_outs(p), ir::without_skips(p, false), ir::without_skips(p, true)];
    forms.into_iter().flatten().find_map(|p| {
        let st = structure::structure(&p).ok()?;
        let marks: Vec<usize> = if ir::gone_on() { ir::left(&p).iter().map(|l| l.block).collect() } else { Vec::new() };
        if !lower::exec_clear_loops(&p, &st, &marks).is_empty() {
            return None;
        }
        let io = io::raise(&p, native).ok()?;
        let res = resource::track(&p, &native.layout, native.stage, Some(&st)).ok()?;
        emit_program(c, native, &p, &st, &io, &res).ok().map(|(shader, _)| shader)
    })
}

fn translate_for_host(container: &[u8]) -> Result<HostShader, ShaderError> {
    let _zone = coroq_telemetry::zone!("shader: translate");
    let c = Container::parse(container)?;
    with_sound_floats(by_hash::sound_floats(&c), || translate_parsed(&c))
}

fn translate_parsed(c: &Container) -> Result<HostShader, ShaderError> {
    let native = translated_program(c)?;
    let p = crate::spill::build(&native)?;
    if host_queries()
        && let Some(q) = sites::substituted(c, &native, &p)
    {
        match translate_built(c, &native, &q) {
            Ok(shader) => return Ok(shader),
            Err(e) => sites::note(by_hash::hash(c), &format!("translated with its walks: {e}")),
        }
    }
    translate_built(c, &native, &p)
}

pub fn translate_quad_masked(container: &[u8]) -> Result<HostShader, ShaderError> {
    lower::with_quad_mask(|| translate(container))
}

pub fn translate_rr_stripped(container: &[u8], blend: RrRtBlend) -> Result<HostShader, ShaderError> {
    with_rr_strip(blend, || translate(container))
}

pub fn rules_for_rr_stripped(container: &[u8], blend: RrRtBlend) -> [u8; 32] {
    with_rr_strip(blend, || rules_for(container))
}

pub fn quad_mask_ps(first: &[u8]) -> Result<HostShader, ShaderError> {
    let c = Container::parse(first)?;
    let outputs = match c.part(FourCC::OSG1) {
        Some(part) => signature(part.data)?,
        None => Vec::new(),
    };
    let mut position = outputs
        .into_iter()
        .find(|e| e.kind == 3)
        .ok_or(ShaderError::Malformed("a first stage that writes no position"))?;
    position.interp = 4;
    position.usage = 0;
    let mut s = shader::Shader::new(true);
    s.inputs = vec![position];
    let b = s.entry;
    let h = s.user_data_handle();
    s.user_data = 1;
    let mut row = s.m.i32(0);
    if user_data_dynamic_row() {
        let z = s.zero_word_handle();
        let at = s.m.i32(0);
        let r = s.op(b, "cbufferLoadLegacy.i32", bitcode::Attr::ReadOnly, s.t.cbuf_ret, 59, &[z, at]);
        let zero = s.m.extract(b, r, 0);
        row = s.m.bin(b, bitcode::Bin::Add, row, zero);
    }
    let r = s.op(b, "cbufferLoadLegacy.i32", bitcode::Attr::ReadOnly, s.t.cbuf_ret, 59, &[h, row]);
    let mask = s.m.extract(b, r, 0);
    s.kill_by_quad_mask(b, 0, mask);
    s.m.terminate(b, bitcode::Term::Ret);
    Ok(HostShader {
        stage: HwStage::Ps,
        dxil: s.finish(),
        user_data: vec![UserData { index: 0, slot: 0, root: RootType::Other(USER_QUAD_MASK), dword: 0 }],
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        constant_reads: Vec::new(),
        slot_views: Vec::new(),
        direct_cbvs: Vec::new(),
        promoted_cbvs: Vec::new(),
        promoted_srvs: Vec::new(),
        promoted_table_srvs: Vec::new(),
        promoted_bundle: 0,
        promoted_samplers: Vec::new(),
        promoted_table_uavs: Vec::new(),
        raw_uav_shift_base: 0,
        packed_shifts: false,
        lds_meetings: [0; 2],
    })
}

fn translated_program(c: &Container) -> Result<NativeProgram, ShaderError> {
    translated(c).map(|d| d.program)
}

fn translated(c: &Container) -> Result<crate::native::Decoded, ShaderError> {
    let dxil = c
        .part(FourCC::DXIL)
        .ok_or(ShaderError::Malformed("no DXIL part"))?;
    crate::native::decode(dxil.data)?
        .into_iter()
        .find(|d| {
            matches!(
                d.program.stage,
                HwStage::Vs | HwStage::Ps | HwStage::Cs | HwStage::Ms
            )
        })
        .ok_or(ShaderError::Unsupported {
            offset: 0,
            what: "a container without a vertex, pixel, compute or mesh program",
        })
}

fn color_target_mask(c: &Container) -> u32 {
    if !color_slots::compact_exports() {
        return 0;
    }
    match translated(c) {
        Ok(d) if d.program.stage == HwStage::Ps => d.cb_shader_mask,
        _ => 0,
    }
}

pub fn differs_by_diagnostics(container: &[u8]) -> bool {
    sites::counted() && Container::parse(container).is_ok_and(|c| sites::has_bodies(by_hash::hash(&c)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KillExits {
    Auto,
    Off,
    On,
    GoOn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KillForm {
    Console,
    Leave,
    GoOn,
}

impl KillExits {
    fn parse(value: Option<&str>) -> KillExits {
        match value.map(str::trim) {
            Some("0") => KillExits::Off,
            Some("1") => KillExits::On,
            Some("go-on") => KillExits::GoOn,
            _ => KillExits::Auto,
        }
    }

    fn form(self, vendor: Vendor) -> KillForm {
        match (self, vendor) {
            (KillExits::Auto, Vendor::Amd) if amd_profile().leave() => KillForm::Leave,
            (KillExits::Off, _) => KillForm::Console,
            (KillExits::On, _) => KillForm::Leave,
            (KillExits::GoOn, _) | (KillExits::Auto, Vendor::Amd | Vendor::Intel) => KillForm::GoOn,
            (KillExits::Auto, _) => KillForm::Console,
        }
    }

    fn takes(self, vendor: Vendor) -> bool {
        self.form(vendor) == KillForm::Leave
    }
}

fn kill_exits_mode() -> KillExits {
    #[cfg(test)]
    if let Some(mode) = TEST_KILL_EXITS.get() {
        return mode;
    }
    static MODE: std::sync::OnceLock<KillExits> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| KillExits::parse(std::env::var("COROQ_KILL_EXITS").ok().as_deref()))
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_KILL_EXITS: std::cell::Cell<Option<KillExits>> = const { std::cell::Cell::new(None) };
}

pub fn kill_exits() -> bool {
    kill_exits_mode().takes(host_vendor())
}

pub fn kills_go_on() -> bool {
    kill_exits_mode().form(host_vendor()) == KillForm::GoOn
}

fn helper_at_entry_of(value: Option<&str>, vendor: Vendor, rdna3: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "no") => false,
        Some("1" | "on" | "true" | "yes") => true,
        _ => vendor == Vendor::Amd && rdna3,
    }
}

pub fn helper_at_entry() -> bool {
    helper_at_entry_in(by_hash::current_hash())
}

fn helper_at_entry_in(hash: u64) -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_HELPER_AT_ENTRY.get() {
        return on;
    }
    static ASKED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let asked = ASKED.get_or_init(|| std::env::var("COROQ_HELPER_AT_ENTRY").ok());
    helper_at_entry_of(asked.as_deref(), host_vendor(), amd_profile().rdna3() || amd::asks_at_entry(hash))
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_HELPER_AT_ENTRY: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[test]
fn helpers_are_asked_at_the_entry_on_rdna3_unless_switched() {
    assert!(helper_at_entry_of(None, Vendor::Amd, true));
    assert!(!helper_at_entry_of(None, Vendor::Amd, false));
    assert!(!helper_at_entry_of(None, Vendor::Nvidia, true));
    assert!(!helper_at_entry_of(Some(" 0 "), Vendor::Amd, true));
    assert!(helper_at_entry_of(Some("1"), Vendor::Nvidia, false));
    assert!(helper_at_entry_of(Some("x"), Vendor::Amd, true));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DynamicRow {
    Auto,
    Off,
    On,
}

impl DynamicRow {
    fn parse(value: Option<&str>) -> DynamicRow {
        match value.map(str::trim) {
            Some("0") => DynamicRow::Off,
            Some("1") => DynamicRow::On,
            _ => DynamicRow::Auto,
        }
    }

    fn takes(self, vendor: Vendor) -> bool {
        match self {
            DynamicRow::Off => false,
            DynamicRow::On => true,
            DynamicRow::Auto => vendor == Vendor::Nvidia,
        }
    }
}

fn dynamic_row_mode() -> DynamicRow {
    #[cfg(test)]
    if let Some(mode) = TEST_DYNAMIC_ROW.get() {
        return mode;
    }
    static MODE: std::sync::OnceLock<DynamicRow> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| DynamicRow::parse(std::env::var("COROQ_USER_DATA_DYNAMIC_ROW").ok().as_deref()))
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_DYNAMIC_ROW: std::cell::Cell<Option<DynamicRow>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    static FIXED_ROWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn with_fixed_rows<R>(f: impl FnOnce() -> R) -> R {
    let was = FIXED_ROWS.replace(true);
    let r = f();
    FIXED_ROWS.set(was);
    r
}

pub fn fixed_rows_asked() -> bool {
    FIXED_ROWS.get()
}

pub fn direct_bindings() -> bool {
    #[cfg(test)]
    let on = TEST_DIRECT_BINDINGS.get().unwrap_or(false);
    #[cfg(not(test))]
    let on = {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var_os("COROQ_DIRECT_BINDINGS").is_none_or(|v| v.to_str().map(str::trim) != Some("0")))
    };
    on && !FIXED_ROWS.get() && !LISTS_ONLY.get()
}

thread_local! {
    static LISTS_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn with_lists_only<R>(f: impl FnOnce() -> R) -> R {
    let was = LISTS_ONLY.replace(true);
    let r = f();
    LISTS_ONLY.set(was);
    r
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_DIRECT_BINDINGS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

fn env_on(name: &str) -> bool {
    std::env::var(name).map_or(true, |v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

thread_local! {
    static PROMOTIONS_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn global_promote_bindings_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| match std::env::var("COROQ_PROMOTE_BINDINGS") {
        Ok(v) => env_on_value(&v),
        Err(_) => system_ram_gib().is_none_or(|gib| gib >= PROMOTE_RAM_GIB),
    })
}

pub const PROMOTE_RAM_GIB: u64 = 24;

fn env_on_value(v: &str) -> bool {
    !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
}

fn system_ram_gib() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..unsafe { std::mem::zeroed() } };
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return None;
    }
    Some((status.ullTotalPhys + (1 << 29)) >> 30)
}

pub fn promote_bindings_enabled() -> bool {
    global_promote_bindings_enabled() && !PROMOTIONS_OFF.get() && !FIXED_ROWS.get() && !LISTS_ONLY.get()
}

pub fn with_promotions_off<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            PROMOTIONS_OFF.set(self.0);
        }
    }
    let _restore = Restore(PROMOTIONS_OFF.replace(true));
    f()
}

pub fn root_budget_guard() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| env_on("COROQ_ROOT_BUDGET_GUARD"))
}

pub const PROMOTED_CBV_BOUNDS_ENV: &str = "COROQ_PROMOTED_CBV_BOUNDS";

pub fn promoted_cbv_bounds() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| env_on(PROMOTED_CBV_BOUNDS_ENV))
}

pub fn user_data_dynamic_row() -> bool {
    !FIXED_ROWS.get() && dynamic_row_mode().takes(host_vendor())
}

fn intel_kill_leave() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_INTEL_KILL_LEAVE").map_or(true, |v| v.trim() != "0"))
}

fn ps_needs_live_quads(p: &ir::Program, sources: &std::collections::HashSet<ir::Value>) -> bool {
    let is_quad_reader = |inst: &ir::Inst| -> bool {
        let name = inst.name();
        if (name.starts_with("image_sample") && !name.contains("_l") && !name.contains("_d"))
            || name.starts_with("image_get_lod")
            || name.starts_with("v_permlane")
            || name.starts_with("v_readlane")
            || name.starts_with("v_readfirstlane")
            || name.starts_with("s_bcnt1")
            || name.starts_with("s_ff1")
            || name.starts_with("s_flbit")
        {
            return true;
        }
        match &inst.fields {
            crate::gfx10::Fields::Ds { .. } => true,
            crate::gfx10::Fields::Valu(v) => v.dpp.is_some(),
            _ => false,
        }
    };
    let mut visited = vec![false; p.blocks.len()];
    let mut work: Vec<usize> = Vec::new();
    let push_succs = |b: usize, visited: &mut [bool], work: &mut Vec<usize>| match p.blocks[b].exit {
        ir::Exit::Jump(t) => {
            if t < visited.len() && !std::mem::replace(&mut visited[t], true) {
                work.push(t);
            }
        }
        ir::Exit::Branch { taken, not_taken } => {
            for t in [taken, not_taken] {
                if t < visited.len() && !std::mem::replace(&mut visited[t], true) {
                    work.push(t);
                }
            }
        }
        ir::Exit::End | ir::Exit::Indirect => {}
    };
    for (b, blk) in p.blocks.iter().enumerate() {
        for (i, inst) in blk.insts.iter().enumerate() {
            if inst.writes.iter().any(|&(r, v)| matches!(r, ir::Reg::S(_)) && sources.contains(&v)) {
                if blk.insts[i + 1..].iter().any(is_quad_reader) {
                    return true;
                }
                push_succs(b, &mut visited, &mut work);
                break;
            }
        }
    }
    while let Some(b) = work.pop() {
        if p.blocks[b].insts.iter().any(is_quad_reader) {
            return true;
        }
        push_succs(b, &mut visited, &mut work);
    }
    false
}

fn translate_built(c: &Container, native: &NativeProgram, p: &ir::Program) -> Result<HostShader, ShaderError> {
    FELL_BACK.with(|f| f.set(None));
    if native.stage != HwStage::Ps {
        return structure::without_live_quads(|| translate_structured(c, native, p));
    }
    if kill_exits() && !structure::live_quad_sources(p).is_empty() {
        fired("MV-KILL-EXITS");
        return structure::without_live_quads(|| translate_structured(c, native, p));
    }
    let apart = amd::kills_apart(by_hash::hash(c));
    let stays = apart.is_some();
    if apart == Some(amd::Kills::Leave) && !structure::live_quad_sources(p).is_empty() {
        fired("AMD-KILLS-LEAVE");
        return structure::without_live_quads(|| translate_structured(c, native, p));
    }
    if kills_go_on() && host_vendor() == Vendor::Intel && intel_kill_leave() {
        let sources = structure::live_quad_sources(p);
        if !sources.is_empty() && !ps_needs_live_quads(p, &sources) {
            fired("MV-INTEL-KILL-LEAVE");
            return structure::without_live_quads(|| translate_structured(c, native, p));
        }
    }
    if kills_go_on() && !stays && !structure::live_quad_sources(p).is_empty() {
        fired("MV-KILLS-GO-ON");
        return match lower::with_kills_going_on(|| translate_structured(c, native, p)) {
            Err(e) => {
                FELL_BACK.with(|f| f.set(Some(e)));
                structure::without_live_quads(|| translate_structured(c, native, p))
            }
            r => r,
        };
    }
    match translate_structured(c, native, p) {
        Err(e) if !structure::live_quad_sources(p).is_empty() => {
            FELL_BACK.with(|f| f.set(Some(e)));
            structure::without_live_quads(|| translate_structured(c, native, p))
        }
        r => r,
    }
}

thread_local! {
    static FELL_BACK: std::cell::Cell<Option<ShaderError>> = const { std::cell::Cell::new(None) };
}

pub fn live_quads_fell_back() -> Option<ShaderError> {
    FELL_BACK.take()
}

pub fn live_quads_lowered() -> [u32; 2] {
    lower::take_live_quads()
}

pub fn live_quad_kills(container: &[u8]) -> usize {
    let Ok(c) = Container::parse(container) else { return 0 };
    let Ok(native) = translated_program(&c) else { return 0 };
    if native.stage != HwStage::Ps {
        return 0;
    }
    let Ok(p) = crate::spill::build(&native) else { return 0 };
    let sources = structure::live_quad_sources(&p);
    let read: std::collections::HashSet<_> = p
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| i.name().starts_with("s_cbranch_scc"))
        .filter_map(|i| i.read(ir::Reg::Scc))
        .collect();
    p.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| i.write(ir::Reg::Scc).is_some_and(|s| read.contains(&s)))
        .filter(|i| i.writes.iter().any(|&(r, v)| matches!(r, ir::Reg::S(_)) && sources.contains(&v)))
        .count()
}

pub fn lane_reads(container: &[u8]) -> [usize; 3] {
    let Ok(c) = Container::parse(container) else { return [0; 3] };
    let Ok(native) = translated_program(&c) else { return [0; 3] };
    let Ok(p) = crate::spill::build(&native) else { return [0; 3] };
    lower::lane_reads(&p, native.stage, native.wave64)
}

fn translate_structured(c: &Container, native: &NativeProgram, p: &ir::Program) -> Result<HostShader, ShaderError> {
    let st = structure::structure(p);
    let res = resource::track(p, &native.layout, native.stage, st.as_ref().ok())?;
    let io = io::raise(p, native)?;
    let st = st?;
    emit(c, native, p, &st, &io, &res)
}

pub fn emit(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
) -> Result<HostShader, ShaderError> {
    let _zone = coroq_telemetry::zone!("shader: emit");
    SCALAR_WAVE_EMITTED.take();
    let guarded = by_hash::shadow_tiled_guarded(c);
    let r = ir::with_gone(by_hash::stripped_gone(c), || {
        ir::with_lane_loop_skips(guarded, || match emit_forms(c, native, p, st, io, res) {
            Err(ShaderError::Unsupported { what, .. }) if what == lower::ONLY_DATA => {
                lower::with_measured_descriptors(|| emit_forms(c, native, p, st, io, res))
            }
            r => r,
        })
    });
    scalar_wave_census(&r);
    if let Ok(s) = &r
        && pinned_wave(&s.dxil) == Some(64)
    {
        fired("WAVEPIN-64");
    }
    r
}

fn emit_forms(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
) -> Result<HostShader, ShaderError> {
    wave_split::forget();
    let chosen = choose_form(c, native, p, st, io, res)?;
    let pairs_off = !paired_on() || intel_pairs_slow(by_hash::rule(c), by_hash::hash(c));
    wave_split::settle(c, chosen, pairs_off, || lane_pairs(c, native, p))
}

fn choose_form(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
) -> Result<HostShader, ShaderError> {
    if group_limit_on() && native.stage == HwStage::Cs && !lower::group_limit() {
        let notes = FIRED.with_borrow(Vec::clone);
        GROUP_OVER.set(false);
        match lower::with_group_limit(true, || emit_forms(c, native, p, st, io, res)) {
            Err(_) if GROUP_OVER.take() => {
                FIRED.set(notes);
                fired("TGSM-OVER");
            }
            r => return r,
        }
    }
    lower::take_needs();
    lower::take_live_quads();
    lower::forget_rounds();
    lower::take_first_refused();
    lower::take_first_forced();
    let _rules = by_hash::enter(by_hash::rules(c));
    let _hash = by_hash::enter_hash(by_hash::hash(c));
    let _lowering = by_hash::enter_lowering(by_hash::lowering(c));
    let split = native.stage == HwStage::Cs && native.wave64 && host_uses_wave32();
    let rtn = split && returning_atomics(p);
    let kept = |form: &'static str, local: bool| {
        if split {
            note_form(form, lower::hazards(), local, rtn);
        }
    };
    if by_hash::rule(c) == Some(by_hash::Rule::LocalWaves)
        && native.stage == HwStage::Cs
        && native.wave64
        && host_uses_wave32()
        && lower::wave_local(p, st).is_ok()
    {
        if lane_slots() {
            let own = lower::with_lane_slots(|| emit_program(c, native, p, st, io, res));
            if matches!(&own, Ok((_, wave)) if *wave != Some(64)) {
                kept("TILES-FORM-LANE-SLOTS", true);
                return own.map(|(shader, _)| shader);
            }
        }
        let local = lower::with_local_waves(|| emit_program(c, native, p, st, io, res));
        if matches!(&local, Ok((_, wave)) if *wave != Some(64)) {
            kept("TILES-FORM-LOCAL-RULE", true);
            return local.map(|(shader, _)| shader);
        }
    }
    let pairs_refused = by_hash::pairs_refused(c) || intel_pairs_slow(by_hash::rule(c), by_hash::hash(c));
    let mut paired_tried = false;
    if native.stage == HwStage::Cs
        && native.wave64
        && host_uses_wave32()
        && host_vendor() != Vendor::Intel
        && by_hash::pairs_first(c)
        && paired_on()
        && !pairs_refused
    {
        paired_tried = true;
        let paired = lane_pairs(c, native, p);
        if matches!(&paired, Ok((_, wave)) if *wave != Some(64)) {
            kept("TILES-FORM-PAIRS", false);
            return paired.map(|(shader, _)| shader);
        }
        lower::take_needs();
    }
    if scalar_wave()
        && native.stage == HwStage::Cs
        && native.wave64
        && host_uses_wave32()
        && by_hash::rule(c).is_none()
        && paired_on()
        && !pairs_refused
        && !lower::lane_varying(p, st, &res.waterfall).wanted(scalar_wave_mode()).is_empty()
        && lower::lane_regions(st).is_some_and(|r| r.iter().all(|(b, _)| st.wave_any.get(*b).copied().flatten().is_some()))
    {
        paired_tried = true;
        if let Ok((shader, Some(32))) = lane_pairs(c, native, p) {
            kept("TILES-FORM-PAIRS", false);
            scalar_wave_emitted(&shader, true);
            scalar_wave_said(Ok(0));
            return Ok(shader);
        }
        lower::take_needs();
    }
    let original = emit_program(c, native, p, st, io, res);
    let original = match original {
        Err(e)
            if matches!(&e, ShaderError::Unsupported { what, .. } if *what == lower::EXEC_TRAP)
                && !(native.wave64 && host_uses_wave32()) =>
        {
            widen(c, native, p, false).map_err(|_| e)
        }
        r => r,
    };
    if !host_uses_wave32()
        && native.stage == HwStage::Cs
        && native.wave64
        && matches!(&original, Err(ShaderError::Unsupported { what, .. }) if lower::needs_every_lane(what))
        && let Some(again) = every_lane_forms(c, native, p)
    {
        fired("WAVE64-FORMS");
        return Ok(again);
    }
    let mut first_hazards = lower::hazards();
    let mut first_form = "TILES-FORM-FIRST";
    let stuck = match &original {
        Ok((_, wave)) => *wave == Some(64),
        Err(ShaderError::Unsupported { what, .. }) => {
            lower::needs_every_lane(what) || *what == lower::EXEC_TRAP || *what == lower::GROUP_MEMORY
        }
        Err(_) => false,
    };
    let exact_only = matches!(&original, Err(ShaderError::Unsupported { what, .. }) if *what == lower::MASK_ELSEWHERE);
    let mut paired_err: Option<(usize, &'static str)> = None;
    if stuck && native.stage == HwStage::Cs && native.wave64 && host_uses_wave32() {
        let done = |r: &Result<(HostShader, Option<u32>), ShaderError>| matches!(r, Ok((_, wave)) if *wave != Some(64));
        if by_hash::rule(c) == Some(by_hash::Rule::LanePairs) && paired_on() && !pairs_refused {
            paired_tried = true;
            let paired = lane_pairs(c, native, p);
            if done(&paired) {
                kept("TILES-FORM-PAIRS", false);
                return paired.map(|(shader, _)| shader);
            }
            paired_err = lane_pair_data_refusal(&paired);
        }
        let idiom = |p: &ir::Program, st: &structure::Structured| match lower::wave_local(p, st) {
            Ok(()) => true,
            Err(_) => false,
        };
        let form = |p: Option<ir::Program>| {
            p.and_then(|p| {
                let st = structure::structure(&p).ok()?;
                let marks: Vec<usize> = if ir::gone_on() { ir::left(&p).iter().map(|l| l.block).collect() } else { Vec::new() };
                if !lower::exec_clear_loops(&p, &st, &marks).is_empty() {
                    fired("ALU-1");
                    return None;
                }
                let io = io::raise(&p, native).ok()?;
                let res = resource::track(&p, &native.layout, native.stage, Some(&st)).ok()?;
                Some((p, st, io, res))
            })
        };
        let skip_wide = intel_skips_wide(by_hash::hash(c), exact_only);
        if !skip_wide && by_hash::rule(c) == Some(by_hash::Rule::WaveWide) {
            let again = widen(c, native, p, false);
            if done(&again) {
                kept("TILES-FORM-WIDE", false);
                return again.map(|(shader, _)| shader);
            }
        }
        if !skip_wide && by_hash::rule(c) == Some(by_hash::Rule::WaveWideMade) {
            let again = lower::with_made(|| widen(c, native, p, false));
            if done(&again) {
                kept("TILES-FORM-WIDE-MADE", false);
                return again.map(|(shader, _)| shader);
            }
        }
        let forms = [form(ir::without_early_outs(p)), form(ir::without_skips(p, false))];
        let names = ["TILES-FORM-NO-EARLY-OUTS", "TILES-FORM-NO-SKIPS"];
        for (f, name) in forms.iter().zip(names) {
            if let Some((p, st, io, res)) = f {
                let again = emit_program(c, native, p, st, io, res);
                if done(&again) {
                    kept(name, false);
                    return again.map(|(shader, _)| shader);
                }
            }
        }
        let local = local_waves();
        let local_forms = || std::iter::once(Some((p, st, io, res))).chain(forms.iter().map(|f| f.as_ref().map(|(p, st, io, res)| (p, st, io, res))));
        let mut idiom_form = None;
        if !exact_only {
            for (p, st, io, res) in local_forms().flatten() {
                if idiom(p, st) {
                    let again = lower::with_local_waves(|| emit_program(c, native, p, st, io, res));
                    if done(&again) {
                        idiom_form = Some((again, lower::hazards(), "TILES-FORM-LOCAL"));
                        break;
                    }
                }
            }
        }
        let mut approximate = idiom_form.is_some();
        let deep = form(ir::without_skips(p, true));
        if let Some((p, st, io, res)) = &deep {
            let again = emit_program(c, native, p, st, io, res);
            let heavy = idiom_form.is_some()
                && !exact_only
                && matches!(&again, Ok((shader, _)) if intel_too_deep(shader.dxil.len(), ir::left(p).len()));
            if done(&again) && !heavy {
                if approximate {
                    fired("ALU-2");
                }
                kept("TILES-FORM-DEEP", false);
                return again.map(|(shader, _)| shader);
            }
        }
        if by_hash::rule(c) == Some(by_hash::Rule::ConsoleBranches) {
            let again = lower::with_console_branches(|| widen(c, native, p, true));
            if done(&again) {
                if approximate {
                    fired("ALU-2");
                }
                kept("TILES-FORM-CONSOLE-BRANCHES", false);
                return again.map(|(shader, _)| shader);
            }
        }
        if paired_on() && !paired_tried && !pairs_refused {
            let paired = lane_pairs(c, native, p);
            if done(&paired) {
                fired("ALU-2");
                kept("TILES-FORM-PAIRS", false);
                return paired.map(|(shader, _)| shader);
            }
        }
        if lower::rounds_refused() {
            let bases = [
                Some(p),
                deep.as_ref().map(|f| &f.0),
                forms[1].as_ref().map(|f| &f.0),
                forms[0].as_ref().map(|f| &f.0),
            ];
            for base in bases.into_iter().flatten() {
                let again = widen(c, native, base, false);
                if done(&again) {
                    if approximate {
                        fired("ALU-2");
                    }
                    kept("TILES-FORM-WIDEN", false);
                    return again.map(|(shader, _)| shader);
                }
            }
        }
        if local != LocalWaves::Off
            && let Some((again, hazards, name)) = idiom_form.take()
        {
            if split {
                note_form(name, hazards, true, rtn);
            }
            return again.map(|(shader, _)| shader);
        }
        let mut approx_form = idiom_form;
        if !exact_only && !approximate {
            let tiers = local_forms()
                .flatten()
                .filter(|(p, st, ..)| !idiom(p, st))
                .map(|f| (false, f))
                .chain(forms.iter().flatten().map(|(p, st, io, res)| (true, (p, st, io, res))))
                .chain(std::iter::once((true, (p, st, io, res))));
            for (any, (p, st, io, res)) in tiers {
                let again = if any {
                    lower::with_local_waves_any(|| emit_program(c, native, p, st, io, res))
                } else {
                    lower::with_local_waves(|| emit_program(c, native, p, st, io, res))
                };
                if done(&again) {
                    let name = if any { "TILES-FORM-LOCAL-ANY" } else { "TILES-FORM-LOCAL-APPROX" };
                    if local == LocalWaves::Approximate {
                        kept(name, true);
                        return again.map(|(shader, _)| shader);
                    }
                    approximate = true;
                    approx_form = Some((again, lower::hazards(), name));
                    break;
                }
            }
        }
        if !approximate {
            let bases = [
                deep.as_ref().map(|f| &f.0),
                forms[1].as_ref().map(|f| &f.0),
                forms[0].as_ref().map(|f| &f.0),
                Some(p),
            ];
            if let Some(base) = bases.into_iter().flatten().next() {
                let again = widen(c, native, base, false);
                if done(&again) {
                    kept("TILES-FORM-WIDEN", false);
                    return again.map(|(shader, _)| shader);
                }
            }
        }
        if net_on() {
            if lower::take_first_forced() {
                let before = lower::without_first_lane(|| emit_program(c, native, p, st, io, res));
                if done(&before) {
                    fired("ALU-2-FALLBACK");
                    fired("FIRSTLANE-FALLBACK");
                    kept("TILES-FORM-FIRST", false);
                    return before.map(|(shader, _)| shader);
                }
            }
            if lower::take_first_refused() {
                let before = lower::with_first_lane_own(|| -> Option<(Result<(HostShader, Option<u32>), ShaderError>, &'static str, bool)> {
                    let first = emit_program(c, native, p, st, io, res);
                    if done(&first) {
                        return Some((first, "TILES-FORM-FIRST", false));
                    }
                    for (f, name) in forms.iter().zip(names) {
                        if let Some((p, st, io, res)) = f {
                            let again = emit_program(c, native, p, st, io, res);
                            if done(&again) {
                                return Some((again, name, false));
                            }
                        }
                    }
                    if !exact_only {
                        for (p, st, io, res) in local_forms().flatten().filter(|(p, st, ..)| idiom(p, st)) {
                            let again = lower::with_local_waves(|| emit_program(c, native, p, st, io, res));
                            if done(&again) {
                                return Some((again, "TILES-FORM-LOCAL", true));
                            }
                        }
                    }
                    if let Some((p, st, io, res)) = &deep {
                        let again = emit_program(c, native, p, st, io, res);
                        if done(&again) {
                            return Some((again, "TILES-FORM-DEEP", false));
                        }
                    }
                    if by_hash::rule(c) == Some(by_hash::Rule::ConsoleBranches) {
                        let again = lower::with_console_branches(|| widen(c, native, p, true));
                        if done(&again) {
                            return Some((again, "TILES-FORM-CONSOLE-BRANCHES", false));
                        }
                    }
                    if !exact_only {
                        let tiers = local_forms()
                            .flatten()
                            .filter(|(p, st, ..)| !idiom(p, st))
                            .map(|f| (false, f))
                            .chain(forms.iter().flatten().map(|(p, st, io, res)| (true, (p, st, io, res))))
                            .chain(std::iter::once((true, (p, st, io, res))));
                        for (any, (p, st, io, res)) in tiers {
                            let again = if any {
                                lower::with_local_waves_any(|| emit_program(c, native, p, st, io, res))
                            } else {
                                lower::with_local_waves(|| emit_program(c, native, p, st, io, res))
                            };
                            if done(&again) {
                                return Some((again, if any { "TILES-FORM-LOCAL-ANY" } else { "TILES-FORM-LOCAL-APPROX" }, true));
                            }
                        }
                    }
                    let bases = [deep.as_ref().map(|f| &f.0), forms[1].as_ref().map(|f| &f.0), forms[0].as_ref().map(|f| &f.0), Some(p)];
                    let base = bases.into_iter().flatten().next()?;
                    let again = widen(c, native, base, false);
                    done(&again).then_some((again, "TILES-FORM-WIDEN", false))
                });
                if let Some((again, name, local_form)) = before {
                    fired("ALU-2-FALLBACK");
                    kept(name, local_form);
                    return again.map(|(shader, _)| shader);
                }
            }
            if let Some((again, hazards, name)) = approx_form {
                fired("ALU-2-FALLBACK");
                if split {
                    note_form(name, hazards, true, rtn);
                }
                return again.map(|(shader, _)| shader);
            }
        }
        if approximate {
            fired("ALU-2");
        }
        if matches!(&original, Ok((_, Some(64)))) && ir::stall_guard_on() && !ir::lane_loop_skips() {
            if ir::stall_guard_off() {
                ir::note_still_wide();
            } else {
                let (again, wide) = ir::without_stall_guard(|| emit_forms(c, native, p, st, io, res));
                if again.is_ok() && !wide {
                    fired("STALL-GUARD-RETRY");
                    return again;
                }
            }
        }
        if pairs_refused && paired_on() && !pairs_last_off() {
            let paired = lane_pairs(c, native, p);
            if done(&paired) {
                fired("TILES-PAIRS-LAST");
                kept("TILES-FORM-PAIRS", false);
                return paired.map(|(shader, _)| shader);
            }
        }
    }
    let mut deferred_split_joins = false;
    let original = match original {
        Err(ShaderError::Unsupported { what, .. })
            if native.stage == HwStage::Cs && what == lower::LANE_MASK =>
        {
            let again = widen(c, native, p, false);
            let again = match again {
                Ok(_) => {
                    first_form = "TILES-FORM-LANE-MASK-WIDEN";
                    again
                }
                Err(ShaderError::Unsupported { what: w, .. })
                    if w != lower::LANE_MASK && !threading::constant_edges(p, st).is_empty() =>
                {
                    deferred_split_joins = true;
                    again
                }
                Err(_) => lower::with_split_joins(|| emit_program(c, native, p, st, io, res)),
            };
            first_hazards = lower::hazards();
            again
        }
        other => other,
    };
    if split && let Ok((_, wave)) = &original {
        let form = if *wave == Some(64) { "TILES-FORM-STILL-64" } else { first_form };
        note_form(form, first_hazards, false, rtn);
    }
    let original = original.map(|(shader, _)| shader);
    if !matches!(original, Err(ShaderError::Unsupported { .. })) {
        return settled(original, paired_err);
    }
    let edges = threading::constant_edges(p, st);
    if edges.is_empty() {
        return settled(original, paired_err);
    }
    let threaded = (|| -> Result<(HostShader, Option<u32>), ShaderError> {
        let tp = ir::thread_edges(p, &edges)?;
        let tst = structure::structure(&tp)?;
        let tio = io::raise(&tp, native)?;
        let tres = resource::track(&tp, &native.layout, native.stage, Some(&tst))?;
        lower::take_needs();
        match emit_program(c, native, &tp, &tst, &tio, &tres) {
            Err(ShaderError::Unsupported { what, .. }) if what == lower::LANE_MASK => {
                let widened = if native.stage == HwStage::Cs {
                    widen(c, native, &tp, false)
                } else {
                    Err(ShaderError::Unsupported { offset: 0, what })
                };
                widened.or_else(|_| {
                    lower::take_needs();
                    lower::with_split_joins(|| emit_program(c, native, &tp, &tst, &tio, &tres))
                })
            }
            r => r,
        }
    })();
    if threaded.is_err() && deferred_split_joins {
        lower::take_needs();
        let split = lower::with_split_joins(|| emit_program(c, native, p, st, io, res)).map(|(shader, _)| shader);
        return settled(split, paired_err);
    }
    if let Ok((_, wave)) = &threaded {
        kept(if *wave == Some(64) { "TILES-FORM-STILL-64" } else { "TILES-FORM-THREADED" }, false);
    }
    settled(threaded.map(|(shader, _)| shader), paired_err)
}

fn lane_pair_data_refusal(paired: &Result<(HostShader, Option<u32>), ShaderError>) -> Option<(usize, &'static str)> {
    match paired {
        Err(ShaderError::Unsupported { offset, what }) if *what == lower::ONLY_DATA => Some((*offset, *what)),
        _ => None,
    }
}

fn settled(r: Result<HostShader, ShaderError>, paired_err: Option<(usize, &'static str)>) -> Result<HostShader, ShaderError> {
    match (r, paired_err) {
        (Err(ShaderError::Unsupported { .. }), Some((offset, what))) => Err(ShaderError::Unsupported { offset, what }),
        (r, _) => r,
    }
}

fn note_form(form: &'static str, hazards: u8, local: bool, rtn: bool) {
    fired(form);
    wave_split::note(hazards);
    if hazards & lower::LOOP_MEET != 0 {
        fired("TILES-LOOP-MEET");
    }
    if hazards & lower::FIRST_OWN != 0 {
        fired("TILES-FIRST-OWN");
    }
    if rtn {
        fired("TILES-RTN-ATOMIC");
        if local {
            fired("TILES-HALF-RESERVE");
        }
    }
}

fn returning_atomics(p: &ir::Program) -> bool {
    p.blocks.iter().flat_map(|b| &b.insts).any(|i| {
        let name = i.name();
        (name.contains("_atomic_") || name.starts_with("ds_") && name.contains("_rtn"))
            && i.writes.iter().any(|w| matches!(w.0, ir::Reg::V(_)))
    })
}

const WIDE_BARRIER: &str = "a group barrier in a branch taken wave-wide, in a group of several waves";

fn wide_barrier_guard() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_WIDE_BARRIER_GUARD.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_WIDE_BARRIER_GUARD").is_none_or(|v| v.to_str().map(str::trim) != Some("0")))
}

#[cfg(test)]
thread_local! {
    static TEST_WIDE_BARRIER_GUARD: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

fn wide_barrier_refused(native: &NativeProgram, p: &ir::Program, st: &structure::Structured, wide: &std::collections::HashSet<usize>) -> bool {
    let several = match native.io {
        crate::native::StageIo::Cs(cs) => cs.threads.iter().product::<u32>() > if native.wave64 { 64 } else { 32 },
        _ => false,
    };
    several && wide_barrier_guard() && barrier_in_wide(p, st, wide)
}

fn barrier_in_wide(p: &ir::Program, st: &structure::Structured, wide: &std::collections::HashSet<usize>) -> bool {
    let barrier = |b: usize| p.blocks.get(b).is_some_and(|block| block.insts.iter().any(|i| i.name() == "s_barrier"));
    match lower::with_console_branches(|| lower::branch_regions(st, true)) {
        Some(regions) => regions
            .iter()
            .filter(|(d, _)| wide.contains(d))
            .any(|(_, region)| region.iter().enumerate().any(|(b, &inside)| inside && barrier(b))),
        None => (0..p.blocks.len()).any(barrier),
    }
}

const SCALAR_TEST_ROUNDS: usize = 8;

pub(crate) fn wave_scalar_tests() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_WAVE_SCALAR_TESTS.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_WAVE_SCALAR_TESTS").is_none_or(|v| v.to_str().map(str::trim) != Some("0")))
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_WAVE_SCALAR_TESTS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

fn widen(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    per_lane_resources: bool,
) -> Result<(HostShader, Option<u32>), ShaderError> {
    const NOT: ShaderError = ShaderError::Unsupported {
        offset: 0,
        what: "wave-wide branches in a thread group of several console waves",
    };
    match native.io {
        crate::native::StageIo::Cs(_) if !(native.wave64 && host_uses_wave32()) => {}
        crate::native::StageIo::Cs(cs) if cs.threads.iter().product::<u32>() == 64 => {}
        _ => return Err(NOT),
    }
    let mut wide = std::collections::HashSet::new();
    let per_lane = if per_lane_resources {
        let st = structure::structure(p)?;
        Some(resource::track(p, &native.layout, native.stage, Some(&st))?)
    } else {
        None
    };
    let mut tests = std::collections::HashSet::new();
    let mut test_rounds = 0usize;
    loop {
        let st = if tests.is_empty() {
            structure::structure_wide(p, &wide)?
        } else {
            structure::structure_wide_tests(p, &wide, &tests)?
        };
        let loops: Vec<usize> = lower::exec_clear_loops(p, &st, &[]).into_iter().filter(|b| !wide.contains(b)).collect();
        if !loops.is_empty() {
            fired("ALU-1");
            if loops.iter().any(|&b| st.wave_any.get(b).copied().flatten().is_none()) {
                return Err(ShaderError::Unsupported {
                    offset: 0,
                    what: "a loop lanes outside EXEC cannot leave, without a whole-wave decision",
                });
            }
            wide.extend(loops);
            continue;
        }
        if wide_barrier_refused(native, p, &st, &wide) {
            fired("WIDE-BARRIER-REFUSED");
            return Err(ShaderError::Unsupported { offset: 0, what: WIDE_BARRIER });
        }
        if lower::made_on() && wave_scalar_tests() && test_rounds <= SCALAR_TEST_ROUNDS {
            let found = lower::scalar_tests(p, &st);
            if found != tests {
                test_rounds += 1;
                tests = if test_rounds > SCALAR_TEST_ROUNDS { Default::default() } else { found };
                if !tests.is_empty() {
                    fired("WAVE-SCALAR-TESTS");
                }
                continue;
            }
        }
        let io = io::raise(p, native)?;
        let tracked;
        let res = match &per_lane {
            Some(res) => res,
            None => {
                tracked = resource::track(p, &native.layout, native.stage, Some(&st))?;
                &tracked
            }
        };
        lower::take_needs();
        let r = emit_program(c, native, p, &st, &io, res);
        let needs = lower::take_needs();
        let stuck = matches!(&r, Err(ShaderError::Unsupported { what, .. })
                if lower::needs_every_lane(what) || *what == lower::LANE_MASK && !needs.is_empty())
            || matches!(&r, Ok((_, Some(64)))) && !needs.is_empty();
        if !stuck {
            if lower::made_on() && r.is_ok() {
                let escapes = SCALAR_WAVE_FORM.with_borrow(|form| lower::scalar_escapes(p, form.as_ref().unwrap_or(&st)));
                if escapes.is_none_or(|e| !e.is_empty()) {
                    return Err(ShaderError::Unsupported {
                        offset: 0,
                        what: "a scalar written where some lanes run, read where the others run",
                    });
                }
            }
            return r;
        }
        let more: Vec<usize> = lower::branches_around_of(p, &st, res, &needs)
            .unwrap_or_default()
            .into_iter()
            .filter(|b| !wide.contains(b))
            .collect();
        if more.is_empty() {
            return r;
        }
        wide.extend(more);
    }
}

fn corner_index_mask() -> u32 {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("COROQ_MESH_EDGE_FLAGS").is_some_and(|v| v == "1")) {
        0x1FF
    } else {
        0x3FF
    }
}

fn lane_pairs(c: &Container, native: &NativeProgram, p: &ir::Program) -> Result<(HostShader, Option<u32>), ShaderError> {
    let per_lane = structure::structure(p)?;
    let wide: std::collections::HashSet<usize> =
        (0..p.blocks.len()).filter(|&b| per_lane.wave_any.get(b).copied().flatten().is_some()).collect();
    let st = structure::structure_wide(p, &wide)?;
    let io = io::raise(p, native)?;
    let res = resource::track(p, &native.layout, native.stage, Some(&st))?;
    lower::take_needs();
    let r = lower::with_lane_pairs(|| emit_program(c, native, p, &st, &io, &res));
    lower::take_needs();
    r
}

fn emit_program(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
) -> Result<(HostShader, Option<u32>), ShaderError> {
    SCALAR_WAVE_FORM.set(None);
    if !scalar_wave() {
        return emit_program_as(c, native, p, st, io, res);
    }
    match scalars_for_the_wave(native, p, st, res) {
        Ok(None) => return emit_program_as(c, native, p, st, io, res),
        Err(why) => scalar_wave_said(Err(why)),
        Ok(Some((wide, tracked, n))) => {
            let before = lower::take_needs();
            let r = emit_program_as(c, native, p, &wide, io, &tracked);
            let why = match &r {
                Ok((_, Some(64))) if native.wave64 && host_uses_wave32() => Some("the wave-wide form asks for 64 lanes"),
                Ok(_) => None,
                Err(_) => Some("the wave-wide form does not translate"),
            };
            match why {
                None => {
                    let mut needs = before;
                    for b in lower::take_needs() {
                        if !needs.contains(&b) {
                            needs.push(b);
                        }
                    }
                    lower::set_needs(needs);
                    if let Ok((shader, _)) = &r {
                        scalar_wave_emitted(shader, true);
                    }
                    scalar_wave_said(Ok(n));
                    SCALAR_WAVE_FORM.set(Some(wide));
                    return r;
                }
                Some(why) => {
                    lower::set_needs(before);
                    scalar_wave_said(Err(why));
                }
            }
        }
    }
    let r = emit_program_as(c, native, p, st, io, res);
    if let Ok((shader, _)) = &r {
        scalar_wave_emitted(shader, false);
    }
    r
}

fn scalars_for_the_wave(
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    res: &resource::Resources,
) -> Result<Option<(structure::Structured, resource::Resources, u32)>, &'static str> {
    let mode = scalar_wave_mode();
    let mut branches = lower::lane_varying(p, st, &res.waterfall).wanted(mode);
    if branches.is_empty() {
        return Ok(None);
    }
    match (native.stage, &native.io) {
        (HwStage::Cs, crate::native::StageIo::Cs(cs)) => {
            if native.wave64 && host_uses_wave32() && cs.threads.iter().product::<u32>() != 64 {
                return Err("wave-wide branches in a thread group of several console waves");
            }
        }
        (HwStage::Ps, _) if scalar_wave_pixel() => {}
        (HwStage::Ps, _) => return Err("pixel scalars apart (COROQ_SCALAR_WAVE_PIXEL off)"),
        _ => return Err("scalars apart outside compute and pixel"),
    }
    let mut wide: std::collections::HashSet<usize> = st.wide.clone();
    let mut cur = st.clone();
    let mut traced = None;
    for _ in 0..64 {
        let new: Vec<usize> = branches.iter().copied().filter(|b| !wide.contains(b)).collect();
        if new.is_empty() {
            break;
        }
        if new.iter().any(|&b| cur.wave_any.get(b).copied().flatten().is_none()) {
            return Err("a branch whose wave-wide meaning is not known");
        }
        wide.extend(new);
        loop {
            cur = structure::structure_wide(p, &wide).map_err(|_| "no wave-wide structure")?;
            let loops: Vec<usize> = lower::exec_clear_loops(p, &cur, &[]).into_iter().filter(|b| !wide.contains(b)).collect();
            if loops.is_empty() {
                break;
            }
            fired("ALU-1");
            if loops.iter().any(|&b| cur.wave_any.get(b).copied().flatten().is_none()) {
                return Err("a loop lanes outside EXEC cannot leave, without a whole-wave decision");
            }
            wide.extend(loops);
        }
        let t = resource::track(p, &native.layout, native.stage, Some(&cur)).map_err(|_| "resources not traced through the wave-wide structure")?;
        branches = lower::lane_varying(p, &cur, &t.waterfall).wanted(mode);
        traced = Some(t);
    }
    if branches.iter().any(|b| !wide.contains(b)) {
        return Err("scalars still apart after 64 rounds");
    }
    let traced = traced.ok_or("no wave-wide structure")?;
    Ok(Some((cur, traced, (wide.len() - st.wide.len()) as u32)))
}

fn emit_program_as(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
) -> Result<(HostShader, Option<u32>), ShaderError> {
    let sig = |fourcc| -> Result<Vec<container::SigElement>, ShaderError> {
        match c.part(fourcc) {
            Some(part) => signature(part.data),
            None => Ok(Vec::new()),
        }
    };
    let pixel = native.stage == HwStage::Ps;
    let mut inputs = sig(FourCC::ISG1)?;
    let mut outputs = sig(FourCC::OSG1)?;
    let psv_modes = c
        .part(FourCC::PSV0)
        .and_then(|p| psv_interps(p.data, pixel));
    let interpolated = if pixel { &mut inputs } else { &mut outputs };
    for e in interpolated {
        let from_psv = psv_modes.as_ref().and_then(|m| {
            let key = match e.row {
                Some(r) => (true, r, e.col, 0),
                None => (false, 0, 0, e.kind),
            };
            m.get(&key).copied().filter(|&mode| mode != 0)
        });
        e.interp = from_psv.unwrap_or(match (e.kind, e.comp) {
            (3, _) => 4,
            (13, _) => 1,
            (28, _) => 2,
            (0 | 6 | 7, 9) => 2,
            (0, _) => 1,
            _ => 0,
        });
    }
    if pixel && outputs.iter().any(|e| matches!(e.kind, 18 | 19)) {
        for e in inputs.iter_mut().filter(|e| e.kind == 3) {
            if !matches!(e.interp, 5 | 7) {
                e.interp = 5;
            }
        }
    }
    let mut prims = sig(FourCC::PSG1)?;
    prims.retain(|e| !matches!(e.kind, 10 | 30));
    for e in &mut prims {
        e.interp = 1;
    }
    if !pixel && out_rows::interp_rows() && out_rows::one_mode_per_row(&mut outputs) > 0 {
        fired("OUT-2");
    }
    let mesh_stride = match &native.io {
        crate::native::StageIo::Ms(ms) => {
            let psv = c.part(FourCC::PSV0).map(|p| p.data);
            let threads = psv
                .filter(|d| crate::dxbc::u32_at(d, 0).is_ok_and(|n| n >= 48))
                .and_then(|d| crate::dxbc::u32_at(d, 4 + 36).ok());
            threads.map_or(ms.threads, |t| {
                t.max(ms.max_vertices).max(ms.max_primitives)
            })
        }
        _ => 0,
    };
    let cb_shader_mask = if pixel { color_target_mask(c) } else { 0 };
    let parts = lower::Parts {
        native,
        p,
        st,
        io,
        res,
        inputs,
        outputs,
        prims,
        mesh_stride,
        cb_shader_mask,
    };
    emulated::of_waves(native.wave64);
    let lowering = || lower::with_idle_lds_reads(by_hash::idle_lds_reads(c), || lower::lower(&parts));
    let (l, forced) = lower::noting_first_forced(lowering);
    let mut l = l?;
    if native.stage == HwStage::Cs && lower::group_limit() && l.group_dwords > shader::HOST_GROUP_DWORDS {
        let before = forced.then(|| lower::without_first_lane(lowering));
        match before {
            Some(Ok(b)) if b.group_dwords <= shader::HOST_GROUP_DWORDS => {
                fired("TGSM-FIRSTLANE");
                fired("FIRSTLANE-FALLBACK");
                l = b;
            }
            _ => {
                GROUP_OVER.set(true);
                return Err(ShaderError::Unsupported { offset: 0, what: lower::GROUP_MEMORY });
            }
        }
    }
    let wave_size = l.wave_size;
    let shader = HostShader {
        stage: native.stage,
        dxil: l.dxil,
        user_data: l.user_data,
        static_samplers: l
            .samplers
            .iter()
            .enumerate()
            .map(|(n, &w)| StaticSampler::from_words_for(w, l.cmp_samplers >> n & 1 != 0))
            .collect(),
        samplers: l.samplers,
        root_cbvs: l.root_cbvs,
        root_srvs: l.root_srvs,
        root_uavs: l.root_uavs,
        root_indexed_views: res.root_indexed_views.clone(),
        half_views: l.half_views,
        half_accesses: l.half_accesses,
        lds_meetings: l.lds_meetings,
        constant_reads: l.constant_reads,
        slot_views: l.slot_views,
        direct_cbvs: l.direct_cbvs,
        promoted_cbvs: l.promoted_cbvs,
        promoted_srvs: l.promoted_srvs,
        promoted_table_srvs: l.promoted_table_srvs,
        promoted_bundle: l.promoted_bundle,
        promoted_samplers: l.promoted_samplers,
        promoted_table_uavs: l.promoted_table_uavs,
        raw_uav_shift_base: l.raw_uav_shift_base,
        packed_shifts: l.packed_shifts,
    };
    Ok((shader, wave_size))
}

fn psv_interps(
    d: &[u8],
    inputs: bool,
) -> Option<std::collections::HashMap<(bool, u32, u8, u8), u8>> {
    use crate::dxbc::u32_at;
    let info_sz = u32_at(d, 0).ok()? as usize;
    if info_sz < 36 || 4 + info_sz > d.len() {
        return None;
    }
    let in_el = usize::from(*d.get(4 + 28)?);
    let out_el = usize::from(*d.get(4 + 29)?);
    let mut pos = 4 + info_sz;
    let res_cnt = u32_at(d, pos).ok()? as usize;
    pos += 4;
    if res_cnt > 0 {
        let res_sz = u32_at(d, pos).ok()? as usize;
        pos = pos.checked_add(4)?.checked_add(res_cnt.checked_mul(res_sz)?)?;
    }
    let str_len = u32_at(d, pos).ok()? as usize;
    pos = pos.checked_add(4)?.checked_add(str_len)?;
    let idx_cnt = u32_at(d, pos).ok()? as usize;
    pos = pos.checked_add(4)?.checked_add(idx_cnt.checked_mul(4)?)?;
    if pos >= d.len() {
        return Some(std::collections::HashMap::new());
    }
    let el_sz = u32_at(d, pos).ok()? as usize;
    pos += 4;
    if el_sz < 14 {
        return None;
    }
    let (start, count) = if inputs { (0, in_el) } else { (in_el, out_el) };
    let end = start.checked_add(count)?;
    if pos.checked_add(end.checked_mul(el_sz)?)? > d.len() {
        return None;
    }
    let mut out = std::collections::HashMap::with_capacity(count);
    for k in start..end {
        let e = &d[pos + k * el_sz..pos + (k + 1) * el_sz];
        let alloc = e[10] >> 6 & 1 != 0;
        let key = if alloc {
            (true, u32::from(e[9]), (e[10] >> 4) & 3, 0)
        } else {
            (false, 0, 0, e[11])
        };
        out.insert(key, e[13]);
    }
    Some(out)
}

fn signature(part: &[u8]) -> Result<Vec<container::SigElement>, ShaderError> {
    use crate::dxbc::u32_at;
    let count = u32_at(part, 0)? as usize;
    let base = u32_at(part, 4)? as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let at = base + 32 * i;
        let name_at = u32_at(part, at + 4)? as usize;
        let name = part
            .get(name_at..)
            .and_then(|s| s.split(|&b| b == 0).next())
            .ok_or(ShaderError::Malformed("signature name out of bounds"))?;
        let mask = *part
            .get(at + 24)
            .ok_or(ShaderError::Malformed("truncated"))?;
        if u32_at(part, at + 28)? != 0 {
            return Err(ShaderError::Unsupported {
                offset: 0,
                what: "a minimum-precision signature element",
            });
        }
        if u32_at(part, at)? != 0 {
            return Err(ShaderError::Unsupported {
                offset: 0,
                what: "a signature element of another stream",
            });
        }
        let kind = match u32_at(part, at + 12)? {
            0 => 0,
            1 => 3,
            2 => 6,
            3 => 7,
            4 => 4,
            5 => 5,
            6 => 1,
            7 => 10,
            8 => 2,
            9 => 13,
            10 => 12,
            64 => 16,
            65 => 17,
            66 => 14,
            67 => 19,
            68 => 18,
            69 => 20,
            70 => 15,
            23 => 28,
            25 => 30,
            _ => {
                return Err(ShaderError::Unsupported {
                    offset: 0,
                    what: "a system value in the signature",
                });
            }
        };
        let raw = u32_at(part, at + 16)?;
        let comp = match (kind, raw) {
            (13, _) => 5,
            (_, 1 | 4) => 5,
            (_, 2 | 5) => 4,
            (_, 3 | 6) => 9,
            (_, c) => {
                return Err(ShaderError::Unsupported {
                    offset: 0,
                    what: match c {
                        0 => "a signature element of unknown type",
                        _ => "a 64-bit signature element",
                    },
                });
            }
        };
        let register = u32_at(part, at + 20)?;
        out.push(container::SigElement {
            name: String::from_utf8_lossy(name).into_owned(),
            index: u32_at(part, at + 8)?,
            kind,
            comp,
            interp: 0,
            row: (register != u32::MAX).then_some(register),
            col: mask.trailing_zeros().min(3) as u8,
            cols: mask.count_ones().max(1) as u8,
            usage: 0,
            half: (4..=6).contains(&raw),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::lower::LOOP_LIMIT;
    use super::parse_loop_limit;

    #[test]
    fn the_clean_up_switch_parses_or_runs_every_pass() {
        let all = super::bitcode::opt::ALL;
        assert_eq!(parse_shader_opt(None), all);
        assert_eq!(parse_shader_opt(Some("0")), 0);
        assert_eq!(parse_shader_opt(Some(" 1 ")), 1);
        assert_eq!(parse_shader_opt(Some("0x1")), 1);
        assert_eq!(parse_shader_opt(Some("0xffffffff")), all);
        assert_eq!(parse_shader_opt(Some("on")), all);
        assert_eq!(all & super::bitcode::opt::FLOW, 0, "the passes over the branches have their own switch");
    }

    #[test]
    fn the_branch_switch_is_on_unless_0_and_part_of_the_translation() {
        assert!(parse_shader_flow(None));
        assert!(parse_shader_flow(Some("1")));
        assert!(parse_shader_flow(Some("")));
        assert!(!parse_shader_flow(Some("0")));
        assert!(!parse_shader_flow(Some(" 0 ")));
        assert!(crate::SWITCHES.contains(&"COROQ_SHADER_FLOW"));
        let was = TEST_SHADER_FLOW.replace(Some(true));
        assert_eq!(shader_flow(), super::bitcode::opt::FLOW);
        assert_eq!(without_flow(shader_flow), 0);
        assert_eq!(shader_flow(), super::bitcode::opt::FLOW, "on again after");
        TEST_SHADER_FLOW.set(Some(false));
        assert_eq!(shader_flow(), 0);
        TEST_SHADER_FLOW.set(was);
    }

    #[test]
    fn the_loop_limit_switch_parses_or_falls_back() {
        assert_eq!(parse_loop_limit(None), LOOP_LIMIT);
        assert_eq!(parse_loop_limit(Some("4096")), 4096);
        assert_eq!(parse_loop_limit(Some(" 0x1000 ")), 4096);
        assert_eq!(parse_loop_limit(Some("1")), 1);
        for bad in ["", "0", "-5", "lots", "0x", "4294967296"] {
            assert_eq!(parse_loop_limit(Some(bad)), LOOP_LIMIT, "{bad:?}");
        }
    }
    use super::container::SigElement;
    use super::*;
    use crate::native::{ComputeIo, StageIo};

    #[test]
    fn a_stencil_export_declares_the_stencil_ref_feature() {
        let words = [
            0x7E00_02F2u32,
            0x7E02_0285,
            0xF800_1883,
            0x0000_0100,
            0xBF81_0000,
        ];
        let native = NativeProgram {
            stage: HwStage::Ps,
            wave64: false,
            vgprs: 2,
            layout: vec![],
            used: vec![],
            io: StageIo::Ps {
                inputs: vec![],
                input_addr: 0,
                db_shader_control: 0,
                patches: vec![],
            },
            code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
        };
        let el = |name: &str, kind, comp| SigElement {
            name: name.into(),
            index: 0,
            kind,
            comp,
            interp: 0,
            row: None,
            col: 0,
            cols: 1,
            usage: 1,
            half: false,
        };
        let osg1 =
            container::signature(&[el("SV_Depth", 17, 9), el("SV_StencilRef", 20, 5)], false);
        let bytes = crate::dxbc::build(&[(FourCC::OSG1, &osg1)]);
        let c = Container::parse(&bytes).unwrap();
        let p = ir::build(&native.patched_code(), native.wave64, native.vgprs).unwrap();
        let st = structure::structure(&p).unwrap();
        let res = resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
        let io = io::raise(&p, &native).unwrap();
        let out = emit(&c, &native, &p, &st, &io, &res).unwrap();
        if let Ok(mut v) = super::validator::Validator::load(
            super::validator::Validator::default_path().as_deref(),
        ) {
            v.validate(&mut out.dxil.clone()).unwrap();
        }
        let host = Container::parse(&out.dxil).unwrap();
        let sfi0 = host.part(FourCC::SFI0).unwrap().data;
        let features = u64::from_le_bytes(sfi0.try_into().unwrap());
        assert_ne!(features & 0x200, 0, "SFI0 {features:#x}: no StencilRef");
    }

    fn bare(stage: HwStage, io: StageIo, wave64: bool, words: &[u32]) -> HostShader {
        let native = NativeProgram {
            stage,
            wave64,
            vgprs: 8,
            layout: vec![],
            used: vec![],
            io,
            code: words.iter().chain(&[0xBF81_0000]).flat_map(|w| w.to_le_bytes()).collect(),
        };
        let container = crate::dxbc::build(&[]);
        let c = Container::parse(&container).unwrap();
        let p = ir::build(&native.code, native.wave64, native.vgprs).unwrap();
        let st = structure::structure(&p).unwrap();
        let res = resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
        let io = io::raise(&p, &native).unwrap();
        let out = emit(&c, &native, &p, &st, &io, &res).unwrap();
        if let Ok(mut v) = super::validator::Validator::load(super::validator::Validator::default_path().as_deref()) {
            v.validate(&mut out.dxil.clone()).unwrap();
        }
        out
    }

    #[test]
    fn barycentrics_of_one_perspective_share_an_element() {
        const PERSPECTIVE: [u32; 3] = [0, 1, 2];
        const FLAT: [u32; 3] = [4, 5, 6];
        for (a, b) in [0u32, 1, 2, 4, 5, 6].into_iter().flat_map(|a| [1u32, 2, 4, 5, 6].map(|b| (a, b))).filter(|(a, b)| a < b) {
            let io = StageIo::Ps { inputs: vec![], input_addr: 1 << a | 1 << b, db_shader_control: 0, patches: vec![] };
            let host = bare(HwStage::Ps, io, true, &[0x7C2C_0500]);
            let parts = Container::parse(&host.dxil).unwrap();
            let inputs = signature(parts.part(FourCC::ISG1).unwrap().data).unwrap();
            let elements = inputs.iter().filter(|e| e.name == "SV_Barycentrics").count();
            let alike = PERSPECTIVE.contains(&a) && PERSPECTIVE.contains(&b) || FLAT.contains(&a) && FLAT.contains(&b);
            assert_eq!(elements, if alike { 1 } else { 2 }, "bits {a} and {b}");
        }
    }

    #[test]
    fn a_mesh_program_declares_the_group_memory_it_uses() {
        for (words, bytes) in [(&[][..], 0), (&[0xD834_0000, 0x0000_0100][..], 512)] {
            let io = StageIo::Ms(crate::native::MeshIo {
                outputs: vec![],
                clip_cntl: 0,
                threads: 64,
                max_vertices: 64,
                max_primitives: 64,
                topology: 2,
                lds_bytes: 512,
            });
            let host = bare(HwStage::Ms, io, true, words);
            let parts = Container::parse(&host.dxil).unwrap();
            assert_eq!(parts.part(FourCC::PSV0).unwrap().data[4..8], u32::to_le_bytes(bytes));
        }
    }

    #[test]
    fn a_latch_going_back_to_two_loops_counts_both() {
        let io = StageIo::Cs(ComputeIo { rsrc2: 0, threads: [1, 1, 1] });
        let (host, kept) = exact_check::capture(|| bare(HwStage::Cs, io, false, &[0xBF82_0001, 0xBF89_FFFF, 0xBF82_FFFE]));
        let [_, conditions, _] = exact_check::module_of(kept, &host.dxil).unwrap().shape();
        assert_eq!(conditions, 2, "a limit for each loop");
    }

    #[derive(Clone, Copy)]
    enum Asm {
        W(u32),
        At(u8),
        To(u8),
        Unless(u8),
        If(u8),
        WhileLanes(u8),
    }

    fn assembled(asm: &[Asm]) -> Vec<u32> {
        let place = |at: u8| {
            let mut n = 0;
            for a in asm {
                match a {
                    Asm::At(l) if *l == at => return n,
                    Asm::At(_) => {}
                    _ => n += 1,
                }
            }
            panic!("no label {at}")
        };
        let mut words: Vec<u32> = Vec::new();
        for a in asm {
            let (op, to) = match *a {
                Asm::W(w) => {
                    words.push(w);
                    continue;
                }
                Asm::At(_) => continue,
                Asm::To(l) => (0xBF82_0000, l),
                Asm::Unless(l) => (0xBF84_0000, l),
                Asm::If(l) => (0xBF85_0000, l),
                Asm::WhileLanes(l) => (0xBF89_0000, l),
            };
            words.push(op | (place(to) as i32 - words.len() as i32 - 1) as u32 & 0xFFFF);
        }
        words
    }

    struct NestRun {
        end: super::bitcode::interp::End,
        rounds: Option<[u64; 2]>,
    }

    fn nest(asm: &[Asm], barrier: bool, stuck: bool, nests: bool) -> (Vec<u8>, super::bitcode::Module) {
        use Asm::W;
        let bound: &[Asm] = if stuck { &[W(0x8806_FF00), W(0x0010_0000)] } else { &[W(0x8806_8004)] };
        let mut all = vec![W(0x8704_8300), W(0x8004_8204), W(0xBE82_0380), W(0xBE85_0380), W(0xBE88_0380)];
        all.extend_from_slice(bound);
        all.extend(barrier.then_some(W(0xBF8A_0000)));
        all.extend_from_slice(asm);
        all.extend([W(0x7E00_0280), W(0x7E02_0205), W(0xD834_0000), W(0x100), W(0x7E04_0202), W(0xD834_0004), W(0x200)]);
        let io = StageIo::Cs(ComputeIo { rsrc2: 1 << 7 | 1 << 15, threads: [1, 1, 1] });
        let was = super::lower::TEST_LOOP_LIMIT_NESTS.replace(Some(nests));
        let strip = super::bitcode::opt::TEST_WRITE_ONLY_LDS_STRIP.replace(Some(false));
        let (host, kept) = exact_check::capture(|| bare(HwStage::Cs, io, false, &assembled(&all)));
        super::bitcode::opt::TEST_WRITE_ONLY_LDS_STRIP.set(strip);
        super::lower::TEST_LOOP_LIMIT_NESTS.set(was);
        let m = exact_check::module_of(kept, &host.dxil).unwrap();
        (host.dxil, m)
    }

    fn run_nest(asm: &[Asm], barrier: bool, stuck: bool, nests: bool, seed: u64) -> NestRun {
        let trace = super::bitcode::interp::run(&nest(asm, barrier, stuck, nests).1, seed);
        let written: Vec<u64> = trace
            .events
            .iter()
            .filter_map(|e| match e {
                super::bitcode::interp::Event::Shared { value, .. } => Some(*value),
                super::bitcode::interp::Event::Call { .. } => None,
            })
            .collect();
        NestRun { end: trace.end, rounds: <[u64; 2]>::try_from(written).ok() }
    }

    fn nests() -> Vec<(&'static str, Vec<Asm>)> {
        use Asm::{At, If, To, W};
        const NOP: Asm = W(0xBF80_0000);
        const ENTER_INNER: Asm = W(0xBE83_0380);
        const INNER_ROUND: [Asm; 2] = [W(0x8003_8103), W(0x8005_8105)];
        const INNER_GOES_ON: Asm = W(0xBF0A_0603);
        const INNER_ENDS: Asm = W(0xBF09_0603);
        const OUTER_ROUND: Asm = W(0x8002_8102);
        const OUTER_GOES_ON: Asm = W(0xBF0A_0402);
        const OUTER_ENDS: Asm = W(0xBF09_0402);
        const ODD: Asm = W(0x8707_8103);
        let [round, total] = INNER_ROUND;
        vec![
            (
                "each loop ends on its own branch back",
                vec![At(0), ENTER_INNER, At(1), round, total, INNER_GOES_ON, If(1), OUTER_ROUND, OUTER_GOES_ON, If(0)],
            ),
            (
                "each loop goes back from a block behind its way out",
                vec![
                    At(0), ENTER_INNER, At(1), round, total, INNER_ENDS, If(2), NOP, To(1), At(2), OUTER_ROUND, OUTER_ENDS, If(3),
                    NOP, To(0), At(3),
                ],
            ),
            (
                "each loop is tested at its top",
                vec![
                    At(0), OUTER_ENDS, If(3), OUTER_ROUND, ENTER_INNER, At(1), INNER_ENDS, If(2), round, total, To(1), At(2), NOP,
                    To(0), At(3),
                ],
            ),
            (
                "the inner loop leaves to the outer loop's top",
                vec![
                    At(0), OUTER_ENDS, If(3), OUTER_ROUND, ENTER_INNER, At(1), round, total, INNER_ENDS, If(0), NOP, To(1), At(3),
                ],
            ),
            (
                "the inner loop goes back from two places",
                vec![
                    At(0), ENTER_INNER, At(1), round, total, INNER_ENDS, If(2), ODD, If(1), NOP, To(1), At(2), OUTER_ROUND,
                    OUTER_GOES_ON, If(0),
                ],
            ),
            (
                "the inner loop goes back from a join",
                vec![
                    At(0), ENTER_INNER, At(1), INNER_ENDS, If(2), round, total, ODD, If(4), NOP, At(4), NOP, To(1), At(2),
                    OUTER_ROUND, OUTER_GOES_ON, If(0),
                ],
            ),
            (
                "the inner loop goes back from a join and leaves to the outer loop's top",
                vec![
                    At(0), OUTER_ENDS, If(3), OUTER_ROUND, ENTER_INNER, At(1), INNER_ENDS, If(0), round, total, ODD, If(4), NOP,
                    At(4), NOP, To(1), At(3),
                ],
            ),
            (
                "a loop between the two is left by a branch of its own",
                vec![
                    At(0), W(0xBE87_0380), At(5), ENTER_INNER, At(1), round, total, INNER_GOES_ON, If(1), W(0x8007_8107),
                    W(0xBF09_8107), If(6), W(0xBF0A_0407), If(5), At(6), OUTER_ROUND, OUTER_GOES_ON, If(0),
                ],
            ),
        ]
    }

    #[test]
    fn a_lane_an_inner_loop_stopped_leaves_the_loops_around() {
        let cap = u64::from(LOOP_LIMIT.min(1 << 12));
        for (name, asm) in nests() {
            for barrier in [false, true] {
                let off = run_nest(&asm, barrier, true, false, 0);
                let again = off.rounds.is_none_or(|[inner, _]| inner > cap + 1);
                assert!(again, "{name}, barrier {barrier}, before: {} {:?}", off.end, off.rounds);
                for seed in 0..8 {
                    let on = run_nest(&asm, barrier, true, true, seed);
                    let what = format!("{name}, barrier {barrier}, seed {seed}: {} {:?}", on.end, on.rounds);
                    assert_eq!(on.end, super::bitcode::interp::End::Ret, "{what}");
                    let [inner, outer] = on.rounds.expect(&what);
                    assert!(inner <= cap + 1 && outer <= 2, "{what}");
                }
            }
        }
    }

    #[test]
    fn a_loop_around_a_barrier_is_left_by_its_own_limit_alone() {
        for (name, asm) in nests() {
            let asm = [&asm[..1], &[Asm::W(0xBF8A_0000)], &asm[1..]].concat();
            for seed in 0..8 {
                let [off, on] = [false, true].map(|nests| run_nest(&asm, false, true, nests, seed));
                let what = format!("{name}, seed {seed}: {} {:?}, {} {:?}", off.end, off.rounds, on.end, on.rounds);
                assert_eq!(on.end, super::bitcode::interp::End::Ret, "{what}");
                let [_, outer] = on.rounds.expect(&what);
                assert!((2..=5).contains(&outer) && off.rounds.is_none_or(|was| Some(was) == on.rounds), "{what}");
            }
        }
    }

    fn upper_half_stopped(middle: bool, nests: bool) -> super::bitcode::Module {
        use Asm::{At, If, W, WhileLanes};
        const READ_THE_FIRST_LANE: [Asm; 2] = [W(0x7E10_0501), W(0x4A08_0808)];
        const ENDLESS_FOR_THE_UPPER_HALF: [Asm; 2] = [W(0x2C06_0085), W(0x3406_0694)];
        const LANES_ROUND: [Asm; 4] = [W(0x4A04_0481), W(0x4A02_0281), W(0x7D82_0702), W(0x87FE_6A7E)];
        let mut asm = vec![W(0x8704_8300), W(0x8004_8204), W(0xBE82_0380), W(0x7E02_0280), W(0x7E08_0280)];
        asm.extend(ENDLESS_FOR_THE_UPPER_HALF);
        asm.push(At(0));
        asm.extend(READ_THE_FIRST_LANE);
        asm.extend([W(0xBE87_0380), At(2), W(0x7E04_0280), W(0xBE8A_047E), At(1)]);
        asm.extend(LANES_ROUND);
        asm.extend([WhileLanes(1), W(0xBEFE_040A)]);
        if middle {
            asm.extend([W(0x8007_8107), W(0xBF0A_0407), If(2)]);
        }
        asm.extend([W(0x8002_8102), W(0xBF0A_0402), If(0), W(0x3400_0082), W(0x7E04_0202)]);
        asm.extend([W(0xD834_0000), W(0x100), W(0xD834_0100), W(0x200), W(0xD834_0200), W(0x400)]);
        let io = StageIo::Cs(ComputeIo { rsrc2: 1 << 7 | 2 << 15, threads: [64, 1, 1] });
        let lanes = super::lower::TEST_HOST_WAVE.replace(Some(32));
        let was = super::lower::TEST_LOOP_LIMIT_NESTS.replace(Some(nests));
        let strip = super::bitcode::opt::TEST_WRITE_ONLY_LDS_STRIP.replace(Some(false));
        let (host, kept) = exact_check::capture(|| bare(HwStage::Cs, io, true, &assembled(&asm)));
        super::bitcode::opt::TEST_WRITE_ONLY_LDS_STRIP.set(strip);
        super::lower::TEST_LOOP_LIMIT_NESTS.set(was);
        super::lower::TEST_HOST_WAVE.set(lanes);
        exact_check::module_of(kept, &host.dxil).unwrap()
    }

    #[test]
    fn the_halves_of_a_wave_still_meet_after_a_limit_stops_one() {
        use super::bitcode::interp::{End, Event, run};
        let cap = u64::from(LOOP_LIMIT.min(1 << 12));
        for middle in [false, true] {
            let [off, on] = [false, true].map(|nests| upper_half_stopped(middle, nests));
            for (m, nests) in [(&off, false), (&on, true)] {
                let met = m.meetings(64);
                assert!(met.syncs != 0 && met.apart.is_empty(), "middle {middle}, nests {nests}: {met:?}");
            }
            for seed in 0..8 {
                let trace = run(&on, seed);
                let waits = trace.events.iter().filter(|e| matches!(e, Event::Call { name, .. } if name == "dx.op.barrier")).count();
                let written: Vec<u64> =
                    trace.events.iter().filter_map(|e| if let Event::Shared { value, .. } = e { Some(*value) } else { None }).collect();
                let what = format!("middle {middle}, seed {seed}: {}, {waits} waits, {written:?}", trace.end);
                assert_eq!(trace.end, End::Ret, "{what}");
                let &[.., rounds, turns, _] = &written[..] else { panic!("{what}") };
                assert!((2..=5).contains(&turns) && waits as u64 >= turns && rounds <= turns * (cap + 1), "{what}");
            }
        }
    }

    #[test]
    fn a_nest_no_limit_stops_runs_as_before() {
        for (name, asm) in nests() {
            for barrier in [false, true] {
                for seed in 0..8 {
                    let [off, on] = [false, true].map(|nests| run_nest(&asm, barrier, false, nests, seed));
                    let what = format!("{name}, barrier {barrier}, seed {seed}: {} {:?}, {} {:?}", off.end, off.rounds, on.end, on.rounds);
                    assert!(on.end == super::bitcode::interp::End::Ret && off.end == on.end, "{what}");
                    assert!(on.rounds.is_some() && off.rounds == on.rounds, "{what}");
                }
            }
        }
    }

    #[test]
    fn a_card_that_orders_the_zeros_is_left_a_maximum_and_a_minimum_as_they_are() {
        const WORDS: [u32; 16] = [
            0xD8D8_0000, 0x0100_0000, 0xD8D8_0004, 0x0200_0000, 0x2006_0501, 0x1E08_0501, 0x200A_0280, 0x1E0C_0280,
            0xD834_0008, 0x0000_0300, 0xD834_000C, 0x0000_0400, 0xD834_0010, 0x0000_0500, 0xD834_0014, 0x0000_0600,
        ];
        let translated = |ordered| {
            move || {
                let io = StageIo::Cs(ComputeIo { rsrc2: 1 << 15, threads: [32, 1, 1] });
                Ok(zero_order::with(ordered, || bare(HwStage::Cs, io, false, &WORDS)))
            }
        };
        let was = profile::TEST_VENDOR.get();
        for vendor in Vendor::ALL {
            profile::TEST_VENDOR.set(Some(vendor));
            exact_check::take_shapes();
            let verdict = exact_check::compare(translated(false), translated(true), 256);
            let [[_, _, helped], [_, _, alone]] = exact_check::take_shapes();
            if vendor == Vendor::Nvidia {
                assert!(matches!(verdict, exact_check::Verdict::Equal { .. }), "{verdict:?}");
                assert!(alone < helped, "{alone} and {helped} operations");
            } else {
                assert!(matches!(verdict, exact_check::Verdict::Same), "{vendor:?}: {verdict:?}");
            }
        }
        profile::TEST_VENDOR.set(was);
    }

    #[test]
    fn an_exec_high_write_does_not_overflow_the_stack() {
        let words = [0xBEFF_0380u32, 0x7E02_0300, 0xBF81_0000];
        let native = NativeProgram {
            stage: HwStage::Cs,
            wave64: true,
            vgprs: 2,
            layout: vec![],
            used: vec![],
            io: StageIo::Cs(ComputeIo {
                rsrc2: 0,
                threads: [64, 1, 1],
            }),
            code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
        };
        let p = ir::build(&native.patched_code(), native.wave64, native.vgprs).unwrap();
        let st = structure::structure(&p).unwrap();
        let res = resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
        let io = io::raise(&p, &native).unwrap();
        let container = crate::dxbc::build(&[]);
        let c = Container::parse(&container).unwrap();
        if let Err(e) = emit(&c, &native, &p, &st, &io, &res) {
            assert!(e.to_string().contains("its own value"), "{e}");
        }
    }

    fn stores_v1(body: &[u32]) -> Result<(), ShaderError> {
        use crate::native::RootParam;
        use crate::{ResourceType, RootType, UsedResource};
        let mut words = vec![0xBE81_0380, 0xF408_0200, 0xFA00_0000];
        words.extend_from_slice(body);
        words.extend_from_slice(&[0x3406_0082, 0xE070_1000, 0x8002_0103, 0xBF81_0000]);
        let native = NativeProgram {
            stage: HwStage::Cs,
            wave64: true,
            vgprs: 4,
            layout: vec![RootParam {
                root: RootType::Table,
                table_offset_dwords: 0,
                sgprs: 1,
                base_register: 0,
                user_data: 0,
                slot: 0,
            }],
            used: vec![UsedResource {
                kind: ResourceType::Uav,
                root: RootType::Table,
                table_offset_dwords: 0,
                lower_bound: 0,
                stride: 0,
                dwords: 4,
                user_data: 0,
                slot: 0,
            }],
            io: StageIo::Cs(ComputeIo {
                rsrc2: 2,
                threads: [64, 1, 1],
            }),
            code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
        };
        let p = ir::build(&native.patched_code(), native.wave64, native.vgprs).unwrap();
        let res = resource::track(&p, &native.layout, native.stage, None).unwrap();
        let io = io::raise(&p, &native).unwrap();
        let st = structure::structure(&p).unwrap();
        let container = crate::dxbc::build(&[]);
        let c = Container::parse(&container).unwrap();
        emit(&c, &native, &p, &st, &io, &res).map(|_| ())
    }

    #[test]
    fn a_mask_whose_high_dword_is_rewritten_is_refused() {
        let select = [0x7D84_0080, 0x7E04_028B, 0x0202_0480];
        let carry = [0x7D84_0080, 0x7E04_028B, 0x5002_0480];
        let mov = [0x7E02_0287];
        for body in [&select[..], &carry, &mov] {
            stores_v1(body).unwrap();
        }
        let select_hi = [0x7D84_0080, 0xBEEB_0380, 0x7E04_028B, 0x0202_0480];
        let carry_hi = [0x7D84_0080, 0xBEEB_0380, 0x7E04_028B, 0x5002_0480];
        let exec_hi = [0xBEFF_0380, 0x7E02_0287];
        let exec_hi_saved = [0xBE82_047E, 0xBEFF_0380, 0x7E02_0287];
        for body in [&select_hi[..], &carry_hi, &exec_hi, &exec_hi_saved] {
            assert!(stores_v1(body).is_err(), "{body:x?}");
        }
    }

    #[test]
    fn a_backward_permute_reads_the_lane_its_address_names() {
        stores_v1(&[0x7E04_028B, 0xDACC_0000, 0x0100_0200]).unwrap();
    }

    #[test]
    fn a_carry_in_from_a_divergent_join_is_refused() {
        let body = [
            0x7E04_028B,
            0x7D84_0080,
            0xBE82_376A,
            0xBF88_0001,
            0x7D84_0081,
            0x88FE_027E,
            0x5002_0480,
        ];
        let e = stores_v1(&body).unwrap_err().to_string();
        assert!(e.contains("a carry-in from an untracked mask"), "{e}");
    }

    #[test]
    fn sample_interpolated_inputs_set_psv_sample_frequency() {
        let words = [
            0xC808_0000u32,
            0xC809_0001,
            0xF800_180F,
            0x0202_0202,
            0xBF81_0000,
        ];
        let psv_of = |input_addr: u32| {
            let native = super::NativeProgram {
                stage: super::HwStage::Ps,
                wave64: false,
                vgprs: 4,
                layout: vec![],
                used: vec![],
                io: crate::native::StageIo::Ps {
                    inputs: vec![crate::native::PsInput {
                        usage: crate::native::Usage::Generic,
                        row: 0,
                        mask: 0b1111,
                        attr: 0,
                        flat: false,
                        fp16: false,
                        pack2: false,
                        row2: 0,
                    }],
                    input_addr,
                    db_shader_control: 0,
                    patches: vec![],
                },
                code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
            };
            let el = |name: &str, kind, usage| SigElement {
                name: name.into(),
                index: 0,
                kind,
                comp: 9,
                interp: 0,
                row: Some(0),
                col: 0,
                cols: 4,
                usage,
                half: false,
            };
            let isg1 = super::container::signature(&[el("TEXCOORD", 0, 0)], true);
            let osg1 = super::container::signature(&[el("SV_Target", 16, 15)], false);
            let bytes =
                crate::dxbc::build(&[(super::FourCC::ISG1, &isg1), (super::FourCC::OSG1, &osg1)]);
            let c = super::Container::parse(&bytes).unwrap();
            let p = crate::ir::build(&native.patched_code(), native.wave64, native.vgprs).unwrap();
            let st = crate::structure::structure(&p).unwrap();
            let res =
                crate::resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
            let io = crate::io::raise(&p, &native).unwrap();
            let out = super::emit(&c, &native, &p, &st, &io, &res).unwrap();
            if let Ok(mut v) = super::validator::Validator::load(
                super::validator::Validator::default_path().as_deref(),
            ) {
                v.validate(&mut out.dxil.clone()).unwrap();
            }
            let host = super::Container::parse(&out.dxil).unwrap();
            host.part(super::FourCC::PSV0).unwrap().data.to_vec()
        };
        let center = psv_of(1 << 1);
        assert_eq!(center[4 + 1], 0, "center interpolation is per pixel");
        let sample = psv_of(1 << 0);
        assert_eq!(sample[4 + 1], 1, "PSInfo.SampleFrequency");
    }

    #[test]
    fn reading_a_channel_below_an_input_element_does_not_underflow() {
        let words = [0xC80E_0202u32, 0xBF81_0000];
        let native = super::NativeProgram {
            stage: super::HwStage::Ps,
            wave64: false,
            vgprs: 4,
            layout: vec![],
            used: vec![],
            io: crate::native::StageIo::Ps {
                inputs: vec![crate::native::PsInput {
                    usage: crate::native::Usage::Generic,
                    row: 0,
                    mask: 0b1000,
                    attr: 0,
                    flat: false,
                    fp16: false,
                    pack2: false,
                    row2: 0,
                }],
                input_addr: 0,
                db_shader_control: 0,
                patches: vec![],
            },
            code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
        };
        let w_only = SigElement {
            name: "TEXCOORD".into(),
            index: 0,
            kind: 0,
            comp: 9,
            interp: 0,
            row: Some(0),
            col: 3,
            cols: 1,
            usage: 0,
            half: false,
        };
        let isg1 = super::container::signature(&[w_only], true);
        let bytes = crate::dxbc::build(&[(super::FourCC::ISG1, &isg1)]);
        let c = super::Container::parse(&bytes).unwrap();
        let p = crate::ir::build(&native.patched_code(), native.wave64, native.vgprs).unwrap();
        let st = crate::structure::structure(&p).unwrap();
        let res = crate::resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
        let io = crate::io::raise(&p, &native).unwrap();
        let _ = super::emit(&c, &native, &p, &st, &io, &res);
    }

    #[test]
    fn valu_div_f32_sequence_executes_on_gpu() {
        let words: &[u32] = &[
            0xBE85_0380,
            0xF408_0202,
            0xFA00_0000,
            0xF408_0302,
            0xFA00_0020,
            0x340E_0083,
            0xE034_1000,
            0x8002_0107,
            0xD56D_6A03,
            0x0406_0502,
            0xD56D_1008,
            0x0406_0501,
            0x7E08_5503,
            0xD54B_0005,
            0x23CA_0903,
            0xD54B_0004,
            0x0412_0905,
            0x100A_0908,
            0xD54B_0006,
            0x2422_0B03,
            0xD56F_0004,
            0x0416_0906,
            0xD55F_0001,
            0x0406_0504,
            0x340E_0082,
            0xE070_1000,
            0x8003_0107,
            0xBF81_0000,
        ];
        let native = super::NativeProgram {
            stage: super::HwStage::Cs,
            wave64: false,
            vgprs: 9,
            layout: vec![
                crate::RootParam {
                    root: crate::RootType::Constants,
                    table_offset_dwords: 0,
                    sgprs: 4,
                    base_register: 0,
                    user_data: 0,
                    slot: 0,
                },
                crate::RootParam {
                    root: crate::RootType::Table,
                    table_offset_dwords: 0,
                    sgprs: 1,
                    base_register: 0,
                    user_data: 4,
                    slot: 1,
                },
            ],
            used: vec![
                crate::UsedResource {
                    kind: crate::ResourceType::Srv,
                    root: crate::RootType::Table,
                    table_offset_dwords: 0,
                    lower_bound: 0,
                    stride: 4,
                    dwords: 4,
                    user_data: 4,
                    slot: 1,
                },
                crate::UsedResource {
                    kind: crate::ResourceType::Uav,
                    root: crate::RootType::Table,
                    table_offset_dwords: 8,
                    lower_bound: 0,
                    stride: 4,
                    dwords: 4,
                    user_data: 4,
                    slot: 1,
                },
            ],
            io: crate::native::StageIo::Cs(crate::native::ComputeIo {
                rsrc2: 5 << 1,
                threads: [7, 1, 1],
            }),
            code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
        };
        let p = crate::ir::build(&native.code, native.wave64, native.vgprs).unwrap();
        let res = crate::resource::track(&p, &native.layout, native.stage, None).unwrap();
        let io = crate::io::raise(&p, &native).unwrap();
        let st = crate::structure::structure(&p).unwrap();
        let cs = super::sim_host::made(|| {
            super::lower::lower(&super::lower::Parts {
                native: &native,
                p: &p,
                st: &st,
                io: &io,
                res: &res,
                inputs: Vec::new(),
                outputs: Vec::new(),
                prims: Vec::new(),
                mesh_stride: 0,
                cb_shader_mask: 0,
            })
            .map(|l| super::sim_host::shader_of(super::HwStage::Cs, l))
        })
        .unwrap();
        if let Ok(mut v) = super::validator::Validator::load(
            super::validator::Validator::default_path().as_deref(),
        ) {
            v.validate(&mut cs.dxil.clone()).unwrap();
        }
        for warp in [false, true] {
            let host = super::sim_host::Host::new(warp).unwrap();
            let (root, pso) = host.compute_pipeline(&cs).unwrap();
            let inputs: Vec<u32> = [
                7.0f32, 3.0, -1.0, 1e-40, 1.0, 1e35, 1e-35, 1e-36, 0.0, 0.0, -1.0, 0.0, -1e35, 1e35,
            ]
            .into_iter()
            .map(f32::to_bits)
            .collect();
            let out = host
                .dispatch(
                    &root,
                    &pso,
                    &super::sim_host::Dispatch {
                        roots: vec![(0, super::sim_host::Root::Constants(vec![0, 0, 0, 0, 0]))],
                        views: &[
                            super::sim_host::View::Buffer {
                                data: &inputs,
                                stride: super::sim_host::Stride::Raw,
                            },
                            super::sim_host::View::RawUav(64),
                        ],
                        samplers: &[],
                        groups: [1, 1, 1],
                    },
                )
                .unwrap();
            let got: Vec<f32> = out[0][..7].iter().copied().map(f32::from_bits).collect();
            assert!((got[0] - (7.0f32 / 3.0)).abs() < 1e-6, "got {:?}", got);
            assert_eq!(out[0][1], (-1.0f32 / 1e-40).to_bits());
            assert!(
                (got[2] - 1e-35).abs() <= 1e-40,
                "lane 2 got {:?} ({:#x})",
                got[2],
                out[0][2]
            );
            assert!(
                (got[3] - 10.0).abs() < 1e-5,
                "lane 3 got {:?} ({:#x})",
                got[3],
                out[0][3]
            );
            assert_eq!(out[0][4], 0xFFC0_0000);
            assert_eq!(out[0][5], (-1.0f32 / 0.0).to_bits());
            assert!(
                (got[6] - (-1.0)).abs() < 1e-6,
                "lane 6 got {:?} ({:#x})",
                got[6],
                out[0][6]
            );
        }
    }
}

#[cfg(test)]
mod atomic_tests {
    use super::*;
    use crate::native::{ComputeIo, RootParam, StageIo};

    #[test]
    fn heap_texture_atomic_widths() {
        for (opcode, mask, wide) in [
            (16u32, 3, false),
            (16, 15, true),
            (17, 1, false),
            (17, 3, true),
        ] {
            let words = [
                0xBE81_0380,
                0xF40C_0200,
                0xFA00_0000,
                0x7E00_0280,
                0x7E02_0280,
                0x7E04_0281,
                0x7E06_0282,
                0x7E08_0283,
                0x7E0A_0284,
                0xF000_2008 | opcode << 18 | mask << 8,
                0x0002_0200,
                0xF044_0008 | (if wide { 3 } else { 1 }) << 8,
                0x0002_0200,
                0xBF81_0000,
            ];
            let native = NativeProgram {
                stage: HwStage::Cs,
                wave64: false,
                vgprs: 6,
                layout: vec![RootParam {
                    root: RootType::Table,
                    table_offset_dwords: 0,
                    sgprs: 1,
                    base_register: 0,
                    user_data: 0,
                    slot: 0,
                }],
                used: vec![],
                io: StageIo::Cs(ComputeIo {
                    rsrc2: 2,
                    threads: [32, 1, 1],
                }),
                code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
            };
            let p = ir::build(&native.code, false, native.vgprs).unwrap();
            let bytes = crate::dxbc::build(&[]);
            let shader = emit(
                &Container::parse(&bytes).unwrap(),
                &native,
                &p,
                &structure::structure(&p).unwrap(),
                &io::raise(&p, &native).unwrap(),
                &resource::track(&p, &native.layout, native.stage, None).unwrap(),
            )
            .unwrap();
            let container = Container::parse(&shader.dxil).unwrap();
            let features = u64::from_le_bytes(
                container
                    .part(FourCC::SFI0)
                    .unwrap()
                    .data
                    .try_into()
                    .unwrap(),
            );
            let required = 0x1040_8000;
            assert_eq!(features & required, if wide { required } else { 0 });
            if let Ok(mut v) =
                validator::Validator::load(validator::Validator::default_path().as_deref())
            {
                v.validate(&mut shader.dxil.clone()).unwrap();
            }
        }
    }
}

#[cfg(test)]
mod barycentric_tests {
    use super::container::SigElement;
    use super::*;
    use crate::native::{PsInput, StageIo, Usage};

    const PERSP_CENTER: u32 = 1 << 1;
    const LINEAR_CENTER: u32 = 1 << 5;

    fn exp_mrt0(r: u32) -> [u32; 2] {
        [0xF800_180F, r * 0x0101_0101]
    }

    fn v_add_f32(dst: u32, a: u32, b: u32) -> u32 {
        3 << 25 | dst << 17 | b << 9 | (256 + a)
    }

    fn element(name: &str, kind: u8, row: u32) -> SigElement {
        SigElement {
            name: name.into(),
            index: 0,
            kind,
            comp: 9,
            interp: 0,
            row: Some(row),
            col: 0,
            cols: 4,
            usage: 0,
            half: false,
        }
    }

    fn pixel(words: &[u32], input_addr: u32) -> Result<HostShader, ShaderError> {
        let native = NativeProgram {
            stage: HwStage::Ps,
            wave64: false,
            vgprs: 8,
            layout: vec![],
            used: vec![],
            io: StageIo::Ps {
                inputs: vec![PsInput {
                    usage: Usage::Generic,
                    row: 0,
                    mask: 0b1111,
                    attr: 0,
                    flat: false,
                    fp16: false,
                    pack2: false,
                    row2: 0,
                }],
                input_addr,
                db_shader_control: 0,
                patches: vec![],
            },
            code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
        };
        let mut target = element("SV_Target", 16, 0);
        target.usage = 15;
        let isg1 = container::signature(&[element("TEXCOORD", 0, 0)], true);
        let osg1 = container::signature(&[target], false);
        let bytes = crate::dxbc::build(&[(FourCC::ISG1, &isg1), (FourCC::OSG1, &osg1)]);
        let c = Container::parse(&bytes).unwrap();
        let p = ir::build(&native.patched_code(), native.wave64, native.vgprs)?;
        let res = resource::track(&p, &native.layout, native.stage, None)?;
        let io = io::raise(&p, &native)?;
        let st = structure::structure(&p)?;
        emit(&c, &native, &p, &st, &io, &res)
    }

    fn parts(shader: &HostShader) -> (u64, Vec<SigElement>) {
        let c = Container::parse(&shader.dxil).unwrap();
        let sfi0 = c.part(FourCC::SFI0).unwrap().data.try_into().unwrap();
        (
            u64::from_le_bytes(sfi0),
            signature(c.part(FourCC::ISG1).unwrap().data).unwrap(),
        )
    }

    fn validate(shader: &HostShader) {
        if let Ok(mut v) =
            validator::Validator::load(validator::Validator::default_path().as_deref())
        {
            v.validate(&mut shader.dxil.clone()).unwrap();
        }
        let _ = shader;
    }

    #[test]
    fn barycentrics_read_as_values_are_sv_barycentrics() {
        let [e0, e1] = exp_mrt0(2);
        let words = [v_add_f32(2, 0, 1), e0, e1, 0xBF81_0000];
        let shader = pixel(&words, PERSP_CENTER).unwrap();
        let (features, inputs) = parts(&shader);
        assert_ne!(features & 0x2_0000, 0, "no Barycentrics feature");
        let bary: Vec<_> = inputs.iter().filter(|e| e.kind == 28).collect();
        assert_eq!(bary.len(), 1, "{inputs:?}");
        assert_eq!((bary[0].index, bary[0].col, bary[0].cols), (0, 0, 3));
        assert_eq!(bary[0].row, None);
        let isg1 = Container::parse(&shader.dxil).unwrap();
        let isg1 = isg1.part(FourCC::ISG1).unwrap().data;
        let rw: Vec<u8> = (0..2).map(|k| isg1[8 + 32 * k + 25]).collect();
        assert!(rw.contains(&0b110), "{rw:?}");
        validate(&shader);
    }

    #[test]
    fn two_barycentric_modes_get_two_elements() {
        let [e0, e1] = exp_mrt0(4);
        let words = [v_add_f32(4, 0, 3), e0, e1, 0xBF81_0000];
        let shader = pixel(&words, PERSP_CENTER | LINEAR_CENTER).unwrap();
        let (_, inputs) = parts(&shader);
        let mut indices: Vec<u32> = inputs
            .iter()
            .filter(|e| e.kind == 28)
            .map(|e| e.index)
            .collect();
        indices.sort();
        assert_eq!(indices, [0, 1], "{inputs:?}");
        validate(&shader);
    }

    #[test]
    fn interpolation_alone_declares_no_barycentrics() {
        let [e0, e1] = exp_mrt0(2);
        let words = [
            0xC808_0000,
            0xC809_0001,
            e0,
            e1,
            0xBF81_0000,
        ];
        let shader = pixel(&words, PERSP_CENTER).unwrap();
        let (features, inputs) = parts(&shader);
        assert_eq!(features & 0x2_0000, 0);
        assert!(inputs.iter().all(|e| e.kind != 28), "{inputs:?}");
        validate(&shader);
    }

    #[test]
    fn interpolation_and_a_barycentric_value_together() {
        let [e0, e1] = exp_mrt0(3);
        let words = [
            0xC808_0000,
            0xC809_0001,
            v_add_f32(3, 2, 1),
            e0,
            e1,
            0xBF81_0000,
        ];
        let shader = pixel(&words, PERSP_CENTER).unwrap();
        let (features, inputs) = parts(&shader);
        assert_ne!(features & 0x2_0000, 0);
        assert_eq!(inputs.iter().filter(|e| e.kind == 28).count(), 1);
        validate(&shader);
    }
    fn texcoord_mode(shader: &HostShader) -> u8 {
        let c = Container::parse(&shader.dxil).unwrap();
        let psv = c.part(FourCC::PSV0).unwrap().data;
        let row = [1, 0, 0x44, 0, 3];
        let at = psv.windows(5).position(|w| w == row).unwrap();
        psv[at + 5]
    }

    const S_ENDPGM: u32 = 0xBF81_0000;

    #[test]
    fn computed_barycentrics_read_the_vertices() {
        let [e0, e1] = exp_mrt0(2);
        let words = [
            0x1006_00F0,
            0xC808_0003,
            0xC809_0001,
            e0,
            e1,
            S_ENDPGM,
        ];
        let shader = pixel(&words, PERSP_CENTER).unwrap();
        let (features, inputs) = parts(&shader);
        assert_ne!(features & 0x2_0000, 0, "no Barycentrics feature");
        assert_eq!(inputs.iter().filter(|e| e.kind == 28).count(), 1);
        assert_eq!(texcoord_mode(&shader), 1);
        validate(&shader);
    }

    #[test]
    fn constant_weights_need_no_barycentrics() {
        let [e0, e1] = exp_mrt0(2);
        let words = [
            0x7E06_02F0,
            0xC808_0003,
            0xC809_0003,
            e0,
            e1,
            S_ENDPGM,
        ];
        let shader = pixel(&words, PERSP_CENTER).unwrap();
        let (features, inputs) = parts(&shader);
        assert_ne!(features & 0x2_0000, 0, "no Barycentrics feature");
        assert!(inputs.iter().all(|e| e.kind != 28), "{inputs:?}");
        assert_eq!(texcoord_mode(&shader), 1);
        validate(&shader);
    }

    #[test]
    fn computed_and_loaded_barycentrics_on_one_attribute() {
        let [e0, e1] = exp_mrt0(2);
        let words = [
            0xC810_0100,
            0xC811_0101,
            0x1006_02F0,
            0xC808_0000,
            0xC809_0003,
            v_add_f32(2, 2, 4),
            e0,
            e1,
            S_ENDPGM,
        ];
        let shader = pixel(&words, PERSP_CENTER).unwrap();
        let (_, inputs) = parts(&shader);
        assert_eq!(inputs.iter().filter(|e| e.kind == 28).count(), 1);
        assert_eq!(texcoord_mode(&shader), 1);
        validate(&shader);
    }

    #[test]
    fn p10_of_an_interpolated_attribute() {
        let [e0, e1] = exp_mrt0(2);
        let words = [
            0xC808_0000,
            0xC809_0001,
            0xC812_0000,
            v_add_f32(2, 2, 4),
            e0,
            e1,
            S_ENDPGM,
        ];
        let shader = pixel(&words, PERSP_CENTER).unwrap();
        assert_eq!(texcoord_mode(&shader), 1);
        validate(&shader);
        let [e0, e1] = exp_mrt0(4);
        let words = [0xC812_0000, e0, e1, S_ENDPGM];
        assert!(pixel(&words, PERSP_CENTER).is_err());
    }
}
