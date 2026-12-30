// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::s;

use crate::host::compute_queue::first_bind;
use crate::host::{HostList, host};

pub(crate) mod bins;
pub(crate) mod counted;
pub(crate) mod emulated;
pub(crate) mod group;
pub(crate) mod guard;
pub(crate) mod held;
pub(crate) mod lists;
pub(crate) mod numbers;
pub(crate) mod together;
pub(crate) mod unwritten;
pub(crate) mod whole;

const CLAMP_HLSL: &str = r#"
cbuffer Record : register(b0) {
    uint kind;
    uint stride;
    uint records;
    uint args_offset;
    uint has_count;
    uint count_offset;
};
StructuredBuffer<uint> src_args : register(t0);
StructuredBuffer<uint> count_buf : register(t1);
RWStructuredBuffer<uint> dst_args : register(u0);
RWStructuredBuffer<uint> budget : register(u1);
#ifdef HELD
RWStructuredBuffer<uint> past : register(u2);
#endif
static const uint BUDGET = 1u << 27;
static const uint GROUPS = 1u << 20;
static const uint SPLIT = 4;
groupshared uint costs[64];
groupshared uint fits[64];
groupshared uint largest_asked;
groupshared uint all_asked;
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID, uint gi : SV_GroupIndex) {
    uint eff_count = records;
    if ((has_count & 8u) != 0) {
        if (id.x == 0) {
            uint at = args_offset / 4u;
            uint3 given = uint3(src_args[at], src_args[at + 1u], src_args[at + 2u]);
            uint was;
            uint across = max(given.y, given.z);
            if (given.x > records || across > (records > 65535u ? 1u : 65535u)) {
                InterlockedAdd(budget[7], 1u, was);
                InterlockedMax(budget[9], count_offset, was);
            }
            InterlockedMax(budget[8], given.x, was);
        }
        eff_count = 0;
    }
    bool split = (has_count & 4u) != 0;
    bool asked_later = (has_count & 512u) != 0;
    uint how = has_count;
    if ((has_count & 1u) != 0) {
        eff_count = min(eff_count, count_buf[count_offset / 4u]);
    }
    bool active = id.x < eff_count;
    uint stride_words = stride / 4u;
    uint src_at = (args_offset / 4u) + id.x * stride_words;
    uint dst_at = id.x * stride_words;
    [branch]
    if (asked_later) {
        eff_count = min(eff_count, count_buf[0]);
        active = id.x < eff_count;
        src_at = count_buf[1u + 2u * id.x];
        how = count_buf[2u + 2u * id.x];
        dst_at = id.x * SPLIT * 3u;
    }
    uint rkind = kind;
    uint cost = 0;
    uint asked = 0;
    uint2 draw_counts = uint2(0, 0);
    uint3 groups = uint3(0, 0, 0);
    if (gi == 0) {
        largest_asked = 0;
        all_asked = 0;
    }
    if (active && rkind <= 1) {
        uint2 want = uint2(src_args[src_at], src_args[src_at + 1u]);
        if (want.x >= (1u << 23)) {
            want = uint2(0, 0);
        }
        uint count = want.x;
        uint instances = min(want.y, (1u << 26) / max(count, 1u));
        cost = count * instances;
        draw_counts = uint2(count, instances);
    } else if (active && rkind == 2) {
        uint3 given = uint3(src_args[src_at], src_args[src_at + 1u], src_args[src_at + 2u]);
#ifdef HELD
        uint3 g = min(given, (how & 1024u) != 0 ? OF_THE_PARTICLES : 65535u);
        if ((how & 2048u) != 0 && g.z <= 1u && g.y <= 1u && given.x <= GROUPS) {
            g.x = given.x;
        }
#else
        uint3 g = min(given, uint3(65535u, 65535u, 65535u));
        bool split_2d = (how & 256u) != 0;
        if (split && g.z <= 1u && (split_2d || g.y <= 1u) && given.x <= SPLIT * 65535u) {
            g.x = given.x;
        }
#endif
        if (g.z != 0 && g.y != 0 && g.x > (GROUPS / g.z) / g.y) {
            g = uint3(0, 0, 0);
        }
        cost = split ? 0u : g.x * g.y * g.z * 64u;
        groups = g;
    } else if (active) {
        uint3 g = uint3(src_args[src_at], src_args[src_at + 1u], src_args[src_at + 2u]);
        if ((has_count & 32u) != 0 && g.y == 0u && g.z == 0u) {
            g = g.x > 65535u ? uint3(0, 0, 0) : uint3(g.x, min(g.x, 1u), min(g.x, 1u));
        } else if ((has_count & 64u) == 0) {
            if (g.x > 65535u) {
                g = uint3(0, 0, 0);
            }
            g = uint3(g.x, min(g.y, 1u), min(g.z, 1u));
        }
        asked = g.x;
        cost = g.x * g.y * g.z * 128u;
        groups = g;
    }
    costs[gi] = (has_count & 16u) != 0 ? 0u : cost;
    GroupMemoryBarrierWithGroupSync();
    if (active && rkind > 2) {
        uint was;
        InterlockedMax(largest_asked, asked, was);
        InterlockedAdd(all_asked, min(asked, 1u << 24), was);
    }
    uint first = id.x - gi;
    uint n = eff_count > first ? min(64u, eff_count - first) : 0u;
    if (gi == 0 && n > 0) {
        uint before;
        InterlockedOr(budget[0], 0, before);
        while (before < BUDGET) {
            uint next = before;
            for (uint j = 0; j < n; j++) {
                uint c = costs[j];
                if (c > 0 && next < BUDGET) {
                    next = (BUDGET - next <= c) ? BUDGET : (next + c);
                }
            }
            if (next == before) break;
            uint prev;
            InterlockedCompareExchange(budget[0], before, next, prev);
            if (prev == before) break;
            before = prev;
        }
        uint at = before;
        for (uint k = 0; k < n; k++) {
            uint c = costs[k];
            uint fit = 1;
            if (c > 0) {
                fit = (at < BUDGET && BUDGET - at >= c) ? 1u : 0u;
                at = (at >= BUDGET || BUDGET - at <= c) ? BUDGET : (at + c);
            }
            fits[k] = fit;
        }
    }
    GroupMemoryBarrierWithGroupSync();
    if (gi == 0 && n > 0) {
        uint was;
        InterlockedMax(budget[1], largest_asked, was);
        InterlockedAdd(budget[2], all_asked, was);
    }
    if (!active) {
        return;
    }
    bool over = fits[gi] == 0;
    {
        bool changed;
        if (rkind <= 1) {
            uint2 out2 = over ? uint2(0, 0) : draw_counts;
            changed = out2.x != src_args[src_at] || out2.y != src_args[src_at + 1u];
        } else {
            uint3 out3 = over ? uint3(0, 0, 0) : groups;
            changed = out3.x != src_args[src_at] || out3.y != src_args[src_at + 1u] || out3.z != src_args[src_at + 2u];
        }
        uint noted;
        InterlockedAdd(budget[6], 1u, noted);
        if (changed) {
            InterlockedAdd(budget[5], 1u, noted);
        }
        uint watched = how >> 16;
        if (watched != 0) {
            uint3 given = uint3(src_args[src_at], src_args[src_at + 1u], rkind <= 1 ? 1u : src_args[src_at + 2u]);
#ifdef HELD
            uint side = max(given.x, max(given.y, given.z));
            if ((how & 4096u) != 0 && side > past[watched * 2u]) {
                InterlockedMax(past[watched * 2u], side, noted);
            }
            if (any(given > groups) && side > past[watched * 2u + 1u]) {
                InterlockedMax(past[watched * 2u + 1u], side, noted);
            }
#else
            uint3 kept = rkind <= 1 ? uint3(draw_counts, 1u) : groups;
            if (all(given != 0u) && (over || any(kept == 0u))) {
                InterlockedAdd(budget[watched], 1u, noted);
            }
#endif
        }
    }
    if (rkind <= 1) {
        if (over) {
            draw_counts = uint2(0, 0);
        }
        dst_args[dst_at] = draw_counts.x;
        dst_args[dst_at + 1u] = draw_counts.y;
        for (uint off = 2u; off < stride_words; off += 1u) {
            dst_args[dst_at + off] = src_args[src_at + off];
        }
    } else {
        if (over) {
            groups = uint3(0, 0, 0);
        }
        if (split) {
            for (uint part = 0; part < SPLIT; part++) {
                uint before = part * 65535u;
#ifdef HELD
                uint x = groups.x;
#else
                uint x = groups.x > before ? min(groups.x - before, 65535u) : 0u;
#endif
                dst_args[dst_at + part * 3u] = x;
                dst_args[dst_at + part * 3u + 1u] = groups.y;
                dst_args[dst_at + part * 3u + 2u] = groups.z;
            }
            return;
        }
        dst_args[dst_at] = groups.x;
        dst_args[dst_at + 1u] = groups.y;
        dst_args[dst_at + 2u] = groups.z;
        for (uint off = 3u; off < stride_words; off += 1u) {
            dst_args[dst_at + off] = src_args[src_at + off];
        }
    }
}
"#;

struct ClampPipeline {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    told: Option<u64>,
}

unsafe impl Send for ClampPipeline {}
unsafe impl Sync for ClampPipeline {}

fn clamp() -> Option<&'static ClampPipeline> {
    clamp_for(SPLIT)
}

pub(crate) fn warm_clamp() -> bool {
    let (within, _) = parts_mode().counts();
    held::warm();
    clamp().is_some() && clamp_for(within).is_some()
}

fn clamp_for(parts: u32) -> Option<&'static ClampPipeline> {
    static CLAMP_PIPELINES: [std::sync::OnceLock<Option<ClampPipeline>>; PART_COUNTS.len()] =
        [const { std::sync::OnceLock::new() }; PART_COUNTS.len()];
    let slot = &CLAMP_PIPELINES[PART_COUNTS.iter().position(|&p| p == parts)?];
    slot.get_or_init(|| match build_clamp(parts) {
        Ok(c) => Some(c),
        Err(e) => {
            tracing::warn!(error = %e, parts, "no argument clamp: indirect execution dropped");
            None
        }
    })
    .as_ref()
}

fn build_clamp(parts: u32) -> windows::core::Result<ClampPipeline> {
    let device = &host().ok_or_else(windows::core::Error::empty)?.device;
    build_clamp_on(device, parts)
}

fn build_clamp_on(device: &ID3D12Device, parts: u32) -> windows::core::Result<ClampPipeline> {
    let told = if parts == held::PARTS { Some(held::told().ok_or_else(windows::core::Error::empty)?) } else { None };
    compile_clamp(device, &clamp_source(parts), told)
}

fn clamp_source(parts: u32) -> std::borrow::Cow<'static, str> {
    if parts == SPLIT {
        return std::borrow::Cow::Borrowed(CLAMP_HLSL);
    }
    let source = CLAMP_HLSL.replacen(
        CLAMP_SPLIT_LINE,
        &format!("static const uint SPLIT = {parts};"),
        1,
    );
    std::borrow::Cow::Owned(if parts == held::PARTS { held::defines() + &source } else { source })
}

const CLAMP_SPLIT_LINE: &str = "static const uint SPLIT = 4;";

fn compile_clamp(device: &ID3D12Device, source: &str, told: Option<u64>) -> windows::core::Result<ClampPipeline> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    let compiled = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            s!("clamp"),
            None,
            None,
            s!("main"),
            s!("cs_5_1"),
            0,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if let Err(e) = compiled {
        if let Some(errors) = errors {
            let text = unsafe {
                std::slice::from_raw_parts(
                    errors.GetBufferPointer().cast::<u8>(),
                    errors.GetBufferSize(),
                )
            };
            tracing::warn!("argument clamp: its shader did not compile: {}", String::from_utf8_lossy(text));
        }
        return Err(e);
    }
    let code = code.ok_or_else(windows::core::Error::empty)?;
    let root = clamp_root_signature(device, told.is_some())?;
    unsafe {
        let bytes =
            std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize());
        let pso = crate::diag::start_memory::watch(crate::diag::start_memory::Made::Own, || "the indirect draws' clamp pipeline".to_owned(), || device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: bytes.as_ptr().cast(),
                BytecodeLength: bytes.len(),
            },
            ..Default::default()
        }))?;
        Ok(ClampPipeline { root, pso: first_bind::born(pso), told })
    }
}

fn clamp_root_signature(device: &ID3D12Device, told: bool) -> windows::core::Result<ID3D12RootSignature> {
    let params = [
        crate::host::root_param_constants(0, 6),
        crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
        crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 1),
        crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
        crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 1),
        crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 2),
    ];
    crate::host::root_signature_from_params(device, &params[..if told { 6 } else { 5 }])
}

pub(crate) fn stride_floor(kind: u32) -> Option<u32> {
    match kind {
        0 => Some(16),
        1 => Some(20),
        2 | 10 => Some(12),
        _ => None,
    }
}

pub(crate) fn check_record_layout(
    (kind, stride, records): (u32, u32, u32),
    src_offset: u64,
    count_offset: Option<u64>,
) -> Option<u64> {
    let min = stride_floor(kind)?;
    if stride < min || !stride.is_multiple_of(4) || !src_offset.is_multiple_of(4) {
        return None;
    }
    if count_offset.is_some_and(|off| !off.is_multiple_of(4)) {
        return None;
    }
    let bytes = u64::from(stride).checked_mul(u64::from(records))?;
    (bytes <= u64::from(u32::MAX)).then_some(bytes)
}

pub(crate) const SPLIT: u32 = 4;
pub(crate) const GROUPS_PER_PART: u32 = 65_535;
pub(crate) const PART_STRIDE: u64 = 12;
pub(crate) const MOST_TILES: u32 = tiles_in(SPLIT);
pub(crate) const SPLIT_SIX: u32 = 6;
pub(crate) const SPLIT_WIDE: u32 = 8;
pub(crate) const MOST_TILES_WIDE: u32 = tiles_in(SPLIT_WIDE);
const PART_COUNTS: [u32; 4] = [held::PARTS, SPLIT, SPLIT_SIX, SPLIT_WIDE];

pub(crate) const fn tiles_in(parts: u32) -> u32 {
    parts * GROUPS_PER_PART / 8
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Parts {
    Auto,
    Fixed(u32),
}

impl Parts {
    pub(crate) const fn counts(self) -> (u32, u32) {
        match self {
            Self::Auto => (SPLIT, SPLIT_WIDE),
            Self::Fixed(parts) => (parts, parts),
        }
    }

    pub(crate) const fn most_tiles(self) -> u32 {
        match self {
            Self::Auto => MOST_TILES_WIDE,
            Self::Fixed(parts) => tiles_in(parts),
        }
    }
}

pub(crate) fn parts_from(split8: Option<&str>, asked: Option<&str>) -> Parts {
    if split8.map(str::trim) == Some("0") {
        return Parts::Fixed(SPLIT);
    }
    match asked.map(str::trim) {
        Some("4" | "0") => Parts::Fixed(SPLIT),
        Some("6") => Parts::Fixed(SPLIT_SIX),
        Some("8") => Parts::Fixed(SPLIT_WIDE),
        _ => Parts::Auto,
    }
}

pub(crate) fn parts_mode() -> Parts {
    static MODE: std::sync::OnceLock<Parts> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let var = |name| std::env::var(name).ok();
        let mode = parts_from(
            var("COROQ_SPLIT8").as_deref(),
            var("COROQ_INDIRECT_PARTS").as_deref(),
        );
        let (within, past) = mode.counts();
        tracing::info!(
            "indirect: a dispatch past 65,535 groups runs in {within} parts, {past} past an output of \
             {MOST_TILES} tiles; the render size is held at {} tiles (COROQ_INDIRECT_PARTS, \
             COROQ_SPLIT8)",
            mode.most_tiles(),
        );
        mode
    })
}

pub(crate) fn most_tiles() -> u32 {
    parts_mode().most_tiles()
}

fn output_tiles([w, h]: [u32; 2]) -> u64 {
    u64::from(w.div_ceil(16)) * u64::from(h.div_ceil(16))
}

fn wide_output(mode: Parts, size: [u32; 2]) -> bool {
    let (within, past) = mode.counts();
    past > within && output_tiles(size) > u64::from(MOST_TILES)
}

static WIDE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn note_output(size: [u32; 2]) {
    if wide_output(parts_mode(), size) && !WIDE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        tracing::info!(
            "indirect: the output {}x{} holds more than {MOST_TILES} tiles: dispatches run in {SPLIT_WIDE} parts \
             (COROQ_INDIRECT_PARTS, COROQ_SPLIT8)",
            size[0],
            size[1]
        );
    }
}

pub(crate) fn parts() -> u32 {
    let (within, past) = parts_mode().counts();
    if WIDE.load(std::sync::atomic::Ordering::Relaxed) {
        past
    } else {
        within
    }
}

pub(crate) fn clamp_into_parts(
    list: &HostList,
    (src, address): ((&ID3D12Resource, u64), u64),
    parts: u32,
    (flags, program): (u32, &str),
    watched: Option<u32>,
    read_by: &dyn Fn(&HostList),
) -> Option<(ID3D12Resource, u64, bool)> {
    let spec = (2, 12, 1);
    let flags = flags | watched.unwrap_or(0) << WATCHED_BIT;
    check_record_layout(spec, src.1, None)?;
    let run = together::bound(list, &together::Launch { records: src, address, parts, how: flags, program });
    if let together::Bounded::Together { records, at, first } = run {
        return Some((records, at, first));
    }
    let c = clamp_for(parts)?;
    let bytes = u64::from(parts) * PART_STRIDE;
    if let Some(before) = group::prelude(list)
        && let Some(budget) = budget_of(before, flags)
        && let Some((dst, at)) = list.indirect_slot(bytes)
    {
        read_by(before);
        let unwatched = if parts == held::PARTS { flags } else { flags & ((1 << WATCHED_BIT) - 1) };
        let recorded = encode_clamp(c, before, (&dst, at), budget, src, None, spec, unwatched);
        if recorded {
            group::clamped(list);
        }
        return recorded.then_some((dst, at, true));
    }
    let budget = budget_of(list, flags)?;
    let (dst, at) = list.indirect_slot(bytes)?;
    let recorded = clamp_with_barrier(list, c, (&dst, at), budget, src, None, spec, flags);
    if recorded && matches!(run, together::Bounded::AloneInARun) {
        together::goes_on(list);
    }
    recorded.then_some((dst, at, true))
}

fn budget_of(list: &HostList, flags: u32) -> Option<u64> {
    let read = flags & FLAG_IN_PARTS == 0 || flags >> WATCHED_BIT != 0;
    if read { list.budget() } else { list.budget_nobody_reads() }
}

pub(crate) fn split_flags(hash: &str) -> u32 {
    if SPLIT_2D_PROGRAMS.contains(&hash) && split_2d() { FLAG_IN_PARTS | FLAG_SPLIT_2D } else { FLAG_IN_PARTS }
}

const SPLIT_2D_PROGRAMS: [&str; 1] = ["2561af9577c47289"];

fn split_2d_wanted(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim(), "0" | "off"))
}

fn split_2d() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = split_2d_wanted(std::env::var("COROQ_LIGHT_ATLAS_SPLIT").ok().as_deref());
        tracing::info!(
            on,
            "indirect: {} (COROQ_LIGHT_ATLAS_SPLIT)",
            if on {
                "the 2D light atlas sprites run in parts of x, each part given its first group, whatever their rows"
            } else {
                "the 2D light atlas sprites run as the title made them, at most 65,535 groups in x"
            }
        );
        on
    })
}

const FLAG_IN_PARTS: u32 = 4;
const FLAG_SPLIT_2D: u32 = 256;
const FLAG_GUARDED: u32 = 16;
const FLAG_ONE_D: u32 = 32;
const FLAG_AS_MADE: u32 = 64;
const FLAG_ASKED_LATER: u32 = 512;
const WATCHED_BIT: u32 = 16;
const FLAG_RANGE_CHECK: u32 = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Bound {
    Cpu = 0,
    Writer = 1,
    Screen = 2,
    Unread = 3,
    HalfReflections = 4,
    ScreenTiles = 5,
}

impl Bound {
    #[cfg(any(test, feature = "diagnostics"))]
    pub(crate) const KINDS: usize = 6;

    pub(crate) fn holds(self) -> bool {
        match self {
            Self::HalfReflections => !reflections_past_the_limit(),
            Self::ScreenTiles => !tiles_past_the_limit(),
            _ => true,
        }
    }
}

fn tiles_past_the_limit() -> bool {
    if !tile_forms_split() {
        return false;
    }
    let (_, render) = crate::presentation::upscale::dlss::render_now();
    let past = past_the_limit(render);
    if past {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::info!(
                render = format_args!("{}x{}", render[0], render[1]),
                "indirect: the title's diffuse light and hair may ask more than 65,535 groups at this render size: the \
                 {} forms not already in parts run so too (COROQ_INDIRECT_SPLIT_TILE_FORMS; said once)",
                TILE_FORMS.len()
            );
        });
    }
    past
}

fn reflections_past_the_limit() -> bool {
    if !crate::raytracing::reflections::some_in_full() || !uhd_split() {
        return false;
    }
    let (_, render) = crate::presentation::upscale::dlss::render_now();
    let past = past_the_limit(render);
    if past {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::info!(
                render = format_args!("{}x{}", render[0], render[1]),
                "indirect: reflections at their full size may ask more than 65,535 groups at this render size: their \
                 {} programs run in parts (COROQ_INDIRECT_SPLIT_UHD; said once)",
                REFLECTIONS.len()
            );
        });
    }
    past
}

fn past_the_limit(render: [u32; 2]) -> bool {
    output_tiles(render) > u64::from(tiles_in(1))
}

const OVER: &[&str] = &[
    "03e3e26783a5799b",
    "0ea6fac38d096770",
    "0f303afc7d91c03a",
    "1a90e86251be0059",
    "1f1fbd86759b3da2",
    "2dc364df5d3278b8",
    "34992f2b65a789a5",
    "559d9f0184e15fe3",
    "6d7fe7745ab9c6d8",
    "7168dd781ca7efb9",
    "71883e40620a567a",
    "731a39171b568298",
    "940c2635dc1312f4",
    "b96880482a17f632",
    "c4183d3cbee28e8e",
    "cad2edef5ecea3ba",
    "d2b169b82f67ec5b",
    "dd411d22d78b3625",
    "e4a9f58e3acfcf7b",
    "f22a76fcb967ee59",
];

const OVER_UHD: &[&str] = &[
    "0873f80dd84a3c5c",
    "09a73f5bcb3ee2e8",
    "0b66319d2ec8ee68",
    "27eda70a9b51b1b7",
    "2fe078146e7045ff",
    "3592426e3e9142d8",
    "4031c6c05fa7ec48",
    "4a1a6cda9de2974b",
    "cfd83392ec9ae408",
    "f41afb810c1e29c6",
];

const RAY_FORMS: &[&str] = &[
    "08e50a381bf0a55d",
    "0f9382de73901605",
    "0fa0a1fcb90a8d21",
    "306e8053bb5c7b83",
    "381ef16494cc782d",
    "3adb6fc86da11a5b",
    "41d9434155880e8a",
    "8e5d070d8d4793ea",
    "9ac4b1d124bf5473",
    "ca91c1392fd098a4",
    "d5f6125b52723fc9",
    "f76abe011ea678b3",
];

pub(crate) const LAMP_FORMS: &[&str] = &[
    "002e93a6cc2aa355",
    "04e36794ef6fdf63",
    "07c93bfb77fecebb",
    "0e64f14fae060d04",
    "1963cfb471a3cf19",
    "4e816e1ef600ddcf",
    "96ccb14ef981fd85",
    "a7ea75e2653e54d1",
    "b1eb5db361c10621",
    "c07823591d4c66c0",
    "dbdbf36298727135",
    "e6ac855a4cddb16d",
    "eb9a057a81d18c42",
];

pub(crate) const TILE_FORMS: &[&str] = &[
    "0c0380d9ec648626",
    "0ccc14877cbec21e",
    "1990de5f0da40d2e",
    "1c8165626a581de4",
    "20b29129b7ef19a1",
    "280ca1bc1c661b09",
    "4ffbe3ba14ce55f2",
    "50d8d611c254e5ed",
    "54bcc8478432ba15",
    "6a6ba6d64dfab671",
    "6f2179fb967ad15a",
    "6f6258015564a908",
    "738350c1a01b713a",
    "743d27046a4314fb",
    "a83a0864ccef9b67",
    "c940b98b5601d7a8",
    "d0e2a82c01b3fdf1",
    "d19c3febe49c9d35",
    "d240837d597ce9d1",
    "dcfecfae48dceed5",
    "f7fecc64e2b98ed5",
    "fbfcd5cf080a1ed0",
];

const REFLECTIONS: &[&str] = &[
    "049459e0c78e0d50",
    "06bb6e728c7c99bf",
    "0ffd3b911e35e7d0",
    "1069ceb574bc92ca",
    "11276d0c8bbe180a",
    "130d3d04172e5456",
    "2d16a9b30ad8b6bb",
    "3257f01e42c55983",
    "381b0f5373ee35d4",
    "3b91b8b7fbd36f87",
    "441c0b3940ddfa2d",
    "63381c3250b287fa",
    "6547aeeef562cc81",
    "6fad2980c2774c90",
    "8673201660135e58",
    "88def822f75bd744",
    "89ed0b981f99573c",
    "a6478bc7f3711c07",
    "b7953a05b189dfc1",
    "bb85ae39b74872a7",
    "cdaa46da629ca631",
    "dce085c07b9414b6",
    "edb8e66237fc38e6",
    "fd8393c7f4e0e3da",
    "ff6fdf23ce0b9048",
];

fn uhd_split_wanted(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim(), "0" | "off"))
}

fn uhd_split() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = uhd_split_wanted(std::env::var("COROQ_INDIRECT_SPLIT_UHD").ok().as_deref());
        tracing::info!(
            on,
            "indirect: {} (COROQ_INDIRECT_SPLIT_UHD)",
            if on {
                "ten more lighting, probe and ray budget programs whose records pass 65,535 groups at 2160p run in \
                 parts, each part given its first group"
            } else {
                "the lighting, probe and ray budget programs added for 2160p run as the title made them"
            }
        );
        on
    })
}

fn ray_forms_split() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = uhd_split_wanted(std::env::var("COROQ_INDIRECT_SPLIT_RAY_FORMS").ok().as_deref());
        tracing::info!(
            on,
            "indirect: {} (COROQ_INDIRECT_SPLIT_RAY_FORMS)",
            if on {
                "the other forms of the title's light and reflection rays, unsorted or over one structure, run in parts \
                 like the two forms Series X traces with"
            } else {
                "only the two forms of the title's light and reflection rays seen in Series X run in parts"
            }
        );
        on
    })
}

fn tile_forms_split() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = uhd_split_wanted(std::env::var("COROQ_INDIRECT_SPLIT_TILE_FORMS").ok().as_deref());
        tracing::info!(
            on,
            "indirect: {} (COROQ_INDIRECT_SPLIT_TILE_FORMS)",
            if on {
                "every form of the title's lamp shadows runs in parts, and every form of its diffuse light and hair at \
                 a render size where it may pass 65,535 groups"
            } else {
                "only two forms of the title's lamp shadows and two of its diffuse light run in parts"
            }
        );
        on
    })
}

const BOUNDED: &[(&str, Bound)] = &[
    ("0184869d6e47e5fa", Bound::Writer),
    ("037ba4fa5aecbf89", Bound::Writer),
    ("06796b9a23b4a7b1", Bound::Writer),
    ("0a4eca09cad151c0", Bound::Writer),
    ("0d6e8ac93ccea91b", Bound::Writer),
    ("13f18b271bfdaca6", Bound::Writer),
    ("1ac5f63486c4698b", Bound::Writer),
    ("20ab5ea44cad8dca", Bound::Writer),
    ("24da8a76ee9d2bda", Bound::Writer),
    ("26cf79a814c4a7c8", Bound::Writer),
    ("2854b7f2e22168ed", Bound::Screen),
    ("2862e80ae0bfbd1f", Bound::Writer),
    ("29cb081b31c4db70", Bound::Writer),
    ("2d1a812e23c2b70f", Bound::Writer),
    ("2dc1a06791036e46", Bound::Writer),
    ("321cc098721d9ca3", Bound::Writer),
    ("36f04a4ed0ad1d9b", Bound::Writer),
    ("374e035a642e7955", Bound::Screen),
    ("38c735dff962d023", Bound::Writer),
    ("3b471c122be79b3e", Bound::Cpu),
    ("481d8caa494c661c", Bound::Writer),
    ("4a88a9732b2f30c4", Bound::Writer),
    ("4c97c2ac777ebc3c", Bound::Writer),
    ("4c9cd93d98b9347f", Bound::Writer),
    ("4fed4bf6248dbea2", Bound::Writer),
    ("542917a7b1af4dcd", Bound::Writer),
    ("5b919f378a79b1a1", Bound::Writer),
    ("5d31643ffcd84085", Bound::Writer),
    ("5d6ccbb896943e8f", Bound::Screen),
    ("5dc3b25986622949", Bound::Screen),
    ("5e197ce95da2d6ad", Bound::Writer),
    ("6697dff15287e544", Bound::Writer),
    ("6f225b641c5b0708", Bound::Screen),
    ("6f47c21364591991", Bound::Screen),
    ("7398df71d31fc190", Bound::Writer),
    ("756fa3f4e4b4e935", Bound::Writer),
    ("764ca63daec9c616", Bound::Cpu),
    ("776d835da5ffa646", Bound::Writer),
    ("782e8e19cfa21ce1", Bound::Writer),
    ("78c04f8d197a2904", Bound::Writer),
    ("7a071f906f98311b", Bound::Writer),
    ("7c1419b5888b6d38", Bound::Writer),
    ("7cd148448c6f5f5e", Bound::Screen),
    ("84eafa50504bc9ef", Bound::Writer),
    ("85f8e9aba7fde2a6", Bound::Writer),
    ("87df99711607dd60", Bound::Writer),
    ("8a7b68076089f7a8", Bound::Writer),
    ("8bbcbda6008eaa37", Bound::Writer),
    ("8d0899ce5fcf72a7", Bound::Writer),
    ("90f66a7ce8cd6085", Bound::Writer),
    ("9146291b38ea9ce1", Bound::Cpu),
    ("915ed81ea580a276", Bound::Writer),
    ("919bafe017d59512", Bound::Writer),
    ("95233550c259a69e", Bound::Writer),
    ("962a7cfc5520cf4f", Bound::Writer),
    ("982f3cccd5c04294", Bound::Writer),
    ("9a33a94e28209a2f", Bound::Screen),
    ("9c15f00bc28065f6", Bound::Writer),
    ("9c6637ef8c1f1d96", Bound::Writer),
    ("a76402b7158613cf", Bound::Writer),
    ("a9983f75e1e974a1", Bound::Writer),
    ("aa1b3f9d32f16240", Bound::Screen),
    ("ab8bd5a9904baf76", Bound::Writer),
    ("b3077d23eaff71b8", Bound::Writer),
    ("b461734931c923ed", Bound::Writer),
    ("b4939788e50c1ed7", Bound::Writer),
    ("b90ad53ea8b086b0", Bound::Writer),
    ("bba90b2f0ff2eada", Bound::Writer),
    ("bc6ca78d5425c179", Bound::Writer),
    ("c33149466b5352ed", Bound::Writer),
    ("c5c4a7e31b5aa399", Bound::Writer),
    ("c7fd991b910dc7fe", Bound::Screen),
    ("c7feccae4e01e454", Bound::Writer),
    ("ce30cb330ef34306", Bound::Writer),
    ("d1934235b4c1a802", Bound::Writer),
    ("d6328cc01ebc6026", Bound::Screen),
    ("d650520811a54b13", Bound::Screen),
    ("d9978c76c746d809", Bound::Writer),
    ("dafaedf3b3cf3c09", Bound::Writer),
    ("db18772fff8e2c62", Bound::Writer),
    ("dd1a1a8167ae636e", Bound::Writer),
    ("df3aef23e6df0b24", Bound::Writer),
    ("e1efefa86dc88889", Bound::Writer),
    ("e24dff38794241ab", Bound::Writer),
    ("e5008781a83e9e6d", Bound::Writer),
    ("e510f34f4e2abadb", Bound::Writer),
    ("e71c92f2a86c8760", Bound::Writer),
    ("e8dae012dd07a9ba", Bound::Cpu),
    ("ede59e0c382bd4d9", Bound::Writer),
    ("f607780aa8e502d0", Bound::Writer),
    ("fb251bdc3c450bd3", Bound::Writer),
    ("fc5e66f8f873d3bb", Bound::Cpu),
];

pub(crate) fn bounded(hash: &str) -> Option<Bound> {
    if OVER.binary_search(&hash).is_ok() || (OVER_UHD.binary_search(&hash).is_ok() && uhd_split()) {
        return None;
    }
    if RAY_FORMS.binary_search(&hash).is_ok() && ray_forms_split() {
        return None;
    }
    if LAMP_FORMS.binary_search(&hash).is_ok() && tile_forms_split() {
        return None;
    }
    if SPLIT_2D_PROGRAMS.contains(&hash) && split_2d() {
        return None;
    }
    if REFLECTIONS.binary_search(&hash).is_ok() {
        return Some(Bound::HalfReflections);
    }
    if TILE_FORMS.binary_search(&hash).is_ok() {
        return Some(Bound::ScreenTiles);
    }
    Some(BOUNDED.binary_search_by(|(h, _)| (*h).cmp(hash)).map_or(Bound::Unread, |i| BOUNDED[i].1))
}

pub(crate) fn record_check(
    list: &HostList,
    (src, src_offset): (&ID3D12Resource, u64),
    budget: u64,
    most: u32,
    tag: u32,
) -> bool {
    let Some(bytes) = check_record_layout((2, 12, 1), src_offset, None) else { return false };
    let Some(c) = clamp() else { return false };
    let base = unsafe { src.GetGPUVirtualAddress() };
    let (src_gpu, args_offset) = match src_offset.checked_add(bytes).filter(|&end| end <= u64::from(u32::MAX)) {
        Some(_) => (base, src_offset as u32),
        None => (base + src_offset, 0),
    };
    if !src_gpu.is_multiple_of(4) || !budget.is_multiple_of(4) {
        return false;
    }
    #[cfg(feature = "diagnostics")]
    list.note_op(|| "check (ours, the group counts of a record executed as made by its count's bound)".to_owned());
    let constants = [2u32, 12, most, args_offset, FLAG_RANGE_CHECK, tag];
    unsafe {
        let l = &list.list;
        l.SetComputeRootSignature(&c.root);
        first_bind::set(l, &c.pso);
        l.SetComputeRootUnorderedAccessView(4, budget);
        l.SetComputeRoot32BitConstants(0, 6, constants.as_ptr().cast(), 0);
        l.SetComputeRootShaderResourceView(1, src_gpu);
        l.SetComputeRootShaderResourceView(2, src_gpu);
        l.SetComputeRootUnorderedAccessView(3, budget);
        l.Dispatch(1, 1, 1);
    }
    true
}

#[cfg(feature = "diagnostics")]
pub(crate) static EXEMPT_ASKED: [std::sync::atomic::AtomicU64; 3] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 3];

#[allow(clippy::too_many_arguments)]
fn clamp_with_barrier(
    list: &HostList,
    c: &ClampPipeline,
    (dst, at): (&ID3D12Resource, u64),
    budget: u64,
    src: (&ID3D12Resource, u64),
    count: Option<(&ID3D12Resource, u64)>,
    spec: (u32, u32, u32),
    how: u32,
) -> bool {
    let recorded = encode_clamp(c, list, (dst, at), budget, src, count, spec, how);
    if recorded {
        crate::submission::barriers::wait(list, crate::submission::barriers::Wait::ClampAfter);
    }
    recorded
}

#[allow(clippy::too_many_arguments)]
fn encode_clamp(
    c: &ClampPipeline,
    l: &HostList,
    (dst, dst_at): (&ID3D12Resource, u64),
    budget: u64,
    (src, src_offset): (&ID3D12Resource, u64),
    count: Option<(&ID3D12Resource, u64)>,
    (kind, stride, records): (u32, u32, u32),
    how: u32,
) -> bool {
    let Some(bytes) = check_record_layout(
        (kind, stride, records),
        src_offset,
        count.map(|(_, off)| off),
    ) else {
        return false;
    };
    let (src_base, dst_gpu) = unsafe { (src.GetGPUVirtualAddress(), dst.GetGPUVirtualAddress() + dst_at) };
    if !src_base.is_multiple_of(4) || !dst_gpu.is_multiple_of(4) || !budget.is_multiple_of(4) {
        return false;
    }
    let (src_gpu, args_offset) = match src_offset
        .checked_add(bytes)
        .filter(|&end| end <= u64::from(u32::MAX))
    {
        Some(_) => (src_base, src_offset as u32),
        None => {
            let Some(rebased) = src_base.checked_add(src_offset) else {
                return false;
            };
            (rebased, 0)
        }
    };
    let (count_gpu, has_count, count_offset) = match count {
        Some((buf, off)) => {
            let base = unsafe { buf.GetGPUVirtualAddress() };
            if !base.is_multiple_of(4) {
                return false;
            }
            match off.checked_add(4).filter(|&end| end <= u64::from(u32::MAX)) {
                Some(_) => (base, 1u32, off as u32),
                None => {
                    let Some(rebased) = base.checked_add(off) else {
                        return false;
                    };
                    (rebased, 1u32, 0u32)
                }
            }
        }
        None => (src_gpu, 0u32, 0u32),
    };
    let constants = [kind, stride, records, args_offset, has_count | how, count_offset];
    encode_clamp_dispatches(c, l, budget, &[(src_gpu, count_gpu, dst_gpu, constants, records)]);
    true
}

type ClampDispatch = (u64, u64, u64, [u32; 6], u32);

fn encode_clamp_dispatches(c: &ClampPipeline, list: &HostList, budget: u64, passes: &[ClampDispatch]) {
    #[cfg(feature = "diagnostics")]
    crate::diag::copy_counts::add(crate::diag::copy_counts::C::IndirectBounded, 1);
    let passes: Vec<ClampDispatch> = passes.iter().copied().filter(|pass| pass.4 != 0).collect();
    if passes.is_empty() {
        return;
    }
    let (root, pso, told) = (c.root.clone(), c.pso.clone(), c.told);
    crate::diag::card_time::own(list, crate::diag::card_time::CLAMPS);
    list.list.notes().next_call(crate::submission::barriers::stages::DISPATCHED);
    list.list.call(move |l| unsafe {
        l.SetComputeRootSignature(&root);
        first_bind::set(l, &pso);
        l.SetComputeRootUnorderedAccessView(4, budget);
        if let Some(told) = told {
            l.SetComputeRootUnorderedAccessView(5, told);
        }
        for &(src_gpu, count_gpu, dst_gpu, constants, records) in &passes {
            l.SetComputeRoot32BitConstants(0, 6, constants.as_ptr().cast(), 0);
            l.SetComputeRootShaderResourceView(1, src_gpu);
            l.SetComputeRootShaderResourceView(2, count_gpu);
            l.SetComputeRootUnorderedAccessView(3, dst_gpu);
            l.Dispatch(records.div_ceil(64), 1, 1);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_lists_are_sorted_and_apart() {
        assert!(OVER.windows(2).all(|w| w[0] < w[1]));
        assert!(OVER_UHD.windows(2).all(|w| w[0] < w[1]));
        assert!(BOUNDED.windows(2).all(|w| w[0].0 < w[1].0));
        for &h in OVER_UHD {
            assert_eq!(h.len(), 16, "{h}");
            assert!(OVER.binary_search(&h).is_err(), "{h}");
            assert!(BOUNDED.binary_search_by(|(b, _)| (*b).cmp(h)).is_err(), "{h}");
        }
        assert!(RAY_FORMS.windows(2).all(|w| w[0] < w[1]));
        for &h in RAY_FORMS {
            assert_eq!(h.len(), 16, "{h}");
            assert!(OVER.binary_search(&h).is_err() && OVER_UHD.binary_search(&h).is_err(), "{h}");
            assert!(REFLECTIONS.binary_search(&h).is_err(), "{h}");
            assert!(BOUNDED.binary_search_by(|(b, _)| (*b).cmp(h)).is_err(), "{h}");
        }
        for forms in [LAMP_FORMS, TILE_FORMS] {
            assert!(forms.windows(2).all(|w| w[0] < w[1]));
            for &h in forms {
                assert_eq!(h.len(), 16, "{h}");
                assert!(OVER.binary_search(&h).is_err() && OVER_UHD.binary_search(&h).is_err(), "{h}");
                assert!(RAY_FORMS.binary_search(&h).is_err() && REFLECTIONS.binary_search(&h).is_err(), "{h}");
                assert!(BOUNDED.binary_search_by(|(b, _)| (*b).cmp(h)).is_err(), "{h}");
            }
        }
        assert!(LAMP_FORMS.iter().all(|h| TILE_FORMS.binary_search(h).is_err()));
        assert!(REFLECTIONS.windows(2).all(|w| w[0] < w[1]));
        for &h in REFLECTIONS {
            assert_eq!(h.len(), 16, "{h}");
            assert!(OVER.binary_search(&h).is_err() && OVER_UHD.binary_search(&h).is_err(), "{h}");
            assert!(BOUNDED.binary_search_by(|(b, _)| (*b).cmp(h)).is_err(), "{h}");
        }
    }

    #[test]
    fn the_rays_run_in_parts_whichever_form_a_console_traces_with() {
        const LIGHT: [(&str, &str); 8] = [
            ("f22a76fcb967ee59", "RayBinning_BVH_Mixed_ShaderBinning_WithFar"),
            ("9ac4b1d124bf5473", "RayBinning_BVH_Mixed_ShaderBinning"),
            ("306e8053bb5c7b83", "RayBinning_BVH_Shared_ShaderBinning_WithFar"),
            ("3adb6fc86da11a5b", "RayBinning_BVH_Shared_ShaderBinning"),
            ("d5f6125b52723fc9", "BVH_Mixed_ShaderBinning_WithFar"),
            ("f76abe011ea678b3", "BVH_Mixed_ShaderBinning"),
            ("ca91c1392fd098a4", "BVH_Shared_ShaderBinning_WithFar"),
            ("0f9382de73901605", "BVH_Shared_ShaderBinning"),
        ];
        const REFLECTED: [(&str, &str); 6] = [
            ("6d7fe7745ab9c6d8", "RayBinning_ShaderBinning_Mixed_WithFar"),
            ("41d9434155880e8a", "RayBinning_ShaderBinning_Mixed"),
            ("8e5d070d8d4793ea", "RayBinning_ShaderBinning_Shared_WithFar"),
            ("08e50a381bf0a55d", "RayBinning_ShaderBinning_Shared"),
            ("381ef16494cc782d", "ShaderBinning_WithFar"),
            ("0fa0a1fcb90a8d21", "ShaderBinning"),
        ];
        for (hash, form) in LIGHT.iter().chain(&REFLECTED) {
            assert_eq!(bounded(hash), None, "{form}");
            assert_eq!(split_flags(hash), FLAG_IN_PARTS, "{form}");
        }
        assert_eq!(RAY_FORMS.len() + 2, LIGHT.len() + REFLECTED.len());
    }

    #[test]
    fn the_light_the_lamp_shadows_and_the_hair_run_in_parts_whichever_form_the_title_takes() {
        const LIGHT: [(&str, &str); 16] = [
            ("280ca1bc1c661b09", "0_0_0_0"),
            ("4ffbe3ba14ce55f2", "0_0_0_1"),
            ("6f2179fb967ad15a", "0_0_1_0"),
            ("6a6ba6d64dfab671", "0_0_1_1"),
            ("50d8d611c254e5ed", "0_1_0_0"),
            ("d0e2a82c01b3fdf1", "0_1_0_1"),
            ("2dc364df5d3278b8", "0_1_1_0"),
            ("d19c3febe49c9d35", "0_1_1_1"),
            ("fbfcd5cf080a1ed0", "1_0_0_0"),
            ("dcfecfae48dceed5", "1_0_0_1"),
            ("6f6258015564a908", "1_0_1_0"),
            ("743d27046a4314fb", "1_0_1_1"),
            ("1990de5f0da40d2e", "1_1_0_0"),
            ("c940b98b5601d7a8", "1_1_0_1"),
            ("940c2635dc1312f4", "1_1_1_0"),
            ("20b29129b7ef19a1", "1_1_1_1"),
        ];
        const LAMPS: [(&str, &str); 15] = [
            ("04e36794ef6fdf63", "DenoiseShadowMask"),
            ("a7ea75e2653e54d1", "DenoiseShadowMaskLDS"),
            ("0ea6fac38d096770", "DenoiseShadowMaskLDSPacked"),
            ("1963cfb471a3cf19", "DenoiseShadowMaskPacked"),
            ("b1eb5db361c10621", "DenoiseShadowMaskPoissonDisc"),
            ("c07823591d4c66c0", "DenoiseShadowMaskPoissonDiscPacked"),
            ("559d9f0184e15fe3", "TraceShadowRays_Checkerboard"),
            ("96ccb14ef981fd85", "TraceShadowRays_Eighth"),
            ("07c93bfb77fecebb", "TraceShadowRays_Full"),
            ("dbdbf36298727135", "TraceShadowRays_FullAdaptive"),
            ("4e816e1ef600ddcf", "TraceShadowRays_Fullres"),
            ("002e93a6cc2aa355", "TraceShadowRays_Half"),
            ("0e64f14fae060d04", "TraceShadowRays_Quarter"),
            ("e6ac855a4cddb16d", "TraceShadowRays_ScreenSpaceOnlyCheckerboard"),
            ("eb9a057a81d18c42", "TraceShadowRays_ScreenSpaceOnlyFullRes"),
        ];
        const HAIR: [(&str, &str); 8] = [
            ("1c8165626a581de4", "ResolveToGBufferTiled_0"),
            ("0ccc14877cbec21e", "ResolveToGBufferTiled_1"),
            ("a83a0864ccef9b67", "ResolveToGBufferTiled_2"),
            ("738350c1a01b713a", "ResolveToGBufferTiled_3"),
            ("d240837d597ce9d1", "ResolveToGBufferTiled_4"),
            ("f7fecc64e2b98ed5", "ResolveToGBufferTiled_5"),
            ("0c0380d9ec648626", "ResolveToGBufferTiled_6"),
            ("54bcc8478432ba15", "ResolveToGBufferTiled_7"),
        ];
        for (hash, form) in LAMPS {
            assert_eq!(bounded(hash), None, "{form}");
        }
        for (hash, form) in LIGHT.iter().chain(&HAIR) {
            let bound = if OVER.contains(hash) { None } else { Some(Bound::ScreenTiles) };
            assert_eq!(bounded(hash), bound, "{form}");
        }
        for (hash, form) in LIGHT.iter().chain(&LAMPS).chain(&HAIR) {
            assert_eq!(split_flags(hash), FLAG_IN_PARTS, "{form}");
        }
        assert_eq!(LAMP_FORMS.len() + 2, LAMPS.len());
        assert_eq!(TILE_FORMS.len() + 2, LIGHT.len() + HAIR.len());
    }

    #[test]
    fn a_program_runs_in_parts_only_when_its_records_may_pass_the_limit() {
        for &hash in OVER.iter().chain(OVER_UHD).chain(RAY_FORMS).chain(LAMP_FORMS).chain(&SPLIT_2D_PROGRAMS) {
            assert_eq!(bounded(hash), None, "{hash}");
        }
        for &(hash, bound) in BOUNDED {
            assert_eq!(bounded(hash), Some(bound), "{hash}");
            assert_eq!(split_flags(hash), FLAG_IN_PARTS, "{hash}");
        }
        for hash in ["", "unknown", "a1f6cdf8874960a9"] {
            assert_eq!(bounded(hash), Some(Bound::Unread), "{hash}");
        }
        assert_eq!(split_flags(SPLIT_2D_PROGRAMS[0]), FLAG_IN_PARTS | FLAG_SPLIT_2D);
        assert_eq!(split_flags(OVER[0]), FLAG_IN_PARTS);
    }

    #[test]
    fn the_reflections_the_light_and_the_hair_run_in_parts_only_past_1080p() {
        for &hash in REFLECTIONS {
            assert_eq!(bounded(hash), Some(Bound::HalfReflections), "{hash}");
        }
        for render in [[1920, 1080], [1706, 960], [1280, 720], [2560, 720]] {
            assert!(!past_the_limit(render), "{render:?}");
        }
        for render in [[2560, 1440], [3440, 1440], [3840, 2160], [2288, 960], [2272, 960], [3408, 960]] {
            assert!(past_the_limit(render), "{render:?}");
        }
        assert!([Bound::Cpu, Bound::Writer, Bound::Screen, Bound::Unread].iter().all(|bound| bound.holds()));
        assert_eq!(Bound::ScreenTiles as usize + 1, Bound::KINDS);
    }

    #[test]
    fn the_uhd_split_is_on_unless_turned_off() {
        assert!(uhd_split_wanted(None));
        assert!(uhd_split_wanted(Some("1")));
        assert!(!uhd_split_wanted(Some("0")));
        assert!(!uhd_split_wanted(Some(" off ")));
    }
}
