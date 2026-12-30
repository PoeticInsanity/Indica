// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::{PCSTR, s};

use super::{Sky, night, tinted};
use crate::diag::turns::{self, Turns};
use crate::host::HostList;
use crate::host::compute_queue::first_bind;
use crate::submission::barriers::{ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_COMPUTE_SHADING, record_global};

const PROGRAM: &str = "b48d48f8304e5bd3";
const SOURCE: &str = include_str!("scene.hlsl");

const SWITCH: &str = "COROQ_RT_ABSENT_LIGHT_SCENE";
const LEAST_SWITCH: &str = "COROQ_RT_ABSENT_LIGHT_SCENE_LEAST";
static TURNS: Turns = Turns::of(SWITCH);

const LEAST: f32 = 0.25;
const OUTSIDE: f32 = 0.6;
const NARROWEST: f32 = 0.3;
const MEAN_SETTLES_S: f32 = 0.4;
const SKY_SETTLES_S: f32 = 1.5;
const FORGOTTEN_S: f32 = 1.0;
const FULL_DAY: f32 = 0.999;
const RECENT_FRAMES: u32 = 8;
const NEVER: u64 = u64::MAX;

const RAYS: u64 = 128;
const HEAD_BYTES: u64 = 12;
const OF_PROBES: u64 = 32;
const PROBE_BYTES: u64 = 16;
const MOST: u32 = 65_536;
const LANES: u32 = 64;
const WORDS: usize = 11;

const ORDER: GlobalBarrier = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS; 2] };

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Places {
    pub(crate) read: [u64; 5],
    pub(crate) lights: u64,
    pub(crate) probes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Now {
    begins: bool,
    follows: [f32; 2],
    day: f32,
    room: f32,
    least: [f32; 3],
}

struct Pass {
    root: ID3D12RootSignature,
    gathers: ID3D12PipelineState,
    settles: ID3D12PipelineState,
    answers: ID3D12PipelineState,
    kept: ID3D12Resource,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

static ANSWERED: AtomicU64 = AtomicU64::new(NEVER);
static RECORDED: AtomicU64 = AtomicU64::new(0);
static LEFT: AtomicU64 = AtomicU64::new(0);

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = std::env::var(SWITCH).is_ok_and(|v| v.trim() == "1") || TURNS.takes_turns();
        if asked {
            tracing::info!(
                least = least(),
                "uniform light: a ray that finds nothing on the screen brings back the light of what the others found, and \
                 the sky as far as the view is open ({SWITCH}); in a room, at least this part of noon's level ({LEAST_SWITCH})"
            );
        }
        asked
    })
}

fn least() -> f32 {
    static PART: OnceLock<f32> = OnceLock::new();
    *PART.get_or_init(|| least_from(std::env::var(LEAST_SWITCH).ok().as_deref()))
}

fn least_from(value: Option<&str>) -> f32 {
    value.and_then(|v| v.trim().parse().ok()).filter(|part| (0.0..=1.0).contains(part)).unwrap_or(LEAST)
}

fn on() -> bool {
    asked() && super::INDOORS.get().is_some() && super::keeps_own_light() && super::walks_left_out() && !super::failed() && TURNS.on()
}

pub(crate) fn follows(hash: &str) -> bool {
    asked() && hash.eq_ignore_ascii_case(PROGRAM) && on()
}

pub(super) fn stands() -> bool {
    asked() && answered_lately(ANSWERED.load(Relaxed), turns::frame()) && on()
}

fn answered_lately(last: u64, frame: u32) -> bool {
    u32::try_from(last).is_ok_and(|last| frame.wrapping_sub(last) <= RECENT_FRAMES)
}

fn answered() {
    ANSWERED.store(u64::from(turns::frame()), Relaxed);
}

pub(super) fn share_of_the_floor(sky: f32, room: f32) -> f32 {
    if as_before(sky, room) { sky } else { sky * sky * (1.0 - room) }
}

pub(super) fn share_of_the_room(sky: f32, room: f32) -> f32 {
    night::share(sky * least(), Some(room))
}

pub(crate) fn now() -> Option<Now> {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let level = super::light_level()?;
    let (sky, room) = (super::sky_share(Sky::Slowly), super::uniform_part());
    if as_before(sky, room) {
        answered();
        return None;
    }
    let now = Instant::now();
    let since = LAST.lock().unwrap_or_else(|e| e.into_inner()).replace(now).map(|last| (now - last).as_secs_f32());
    Some(at(level, sky, room, since))
}

fn as_before(sky: f32, room: f32) -> bool {
    room <= 0.0 && sky >= FULL_DAY
}

fn at(level: f32, sky: f32, room: f32, since: Option<f32>) -> Now {
    let since = since.filter(|&since| since < FORGOTTEN_S);
    let follows = [MEAN_SETTLES_S, SKY_SETTLES_S].map(|settles| since.map_or(1.0, |since| 1.0 - (-since / settles).exp()));
    let least = tinted(level * share_of_the_room(sky, room) * room);
    Now { begins: since.is_none(), follows, day: sky, room, least }
}

#[cfg(test)]
pub(crate) fn now_for_test(sky: f32, room: f32) -> Now {
    at(super::LIGHT_LEVEL, sky, room, None)
}

pub(crate) fn probes(requests: u64, lights: u64, heads: u64) -> u32 {
    let rays = requests.min(lights) / (RAYS * 4);
    u32::try_from(rays.min(heads / HEAD_BYTES)).unwrap_or(u32::MAX).min(MOST)
}

pub(crate) fn left(why: &'static str) {
    ANSWERED.store(NEVER, Relaxed);
    super::told::refused(why);
    if LEFT.fetch_add(1, Relaxed) == 0 {
        tracing::warn!(why, "uniform light: the rays that find nothing bring back the sky, as before (said once)");
    }
}

fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        make(&crate::host::host()?.device)
            .inspect_err(|e| tracing::warn!(error = %e, "uniform light: no pass for the rays that find nothing"))
            .ok()
    })
    .as_ref()
}

fn make(device: &ID3D12Device) -> windows::core::Result<Pass> {
    let read = |register| crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, register);
    let written = |register| crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, register);
    let constants = crate::host::root_param_constants(0, WORDS as u32);
    let root =
        crate::host::root_signature_from_params(device, &[constants, read(0), read(1), read(2), read(3), read(4), written(0), written(1)])?;
    let program = |entry: PCSTR| -> windows::core::Result<ID3D12PipelineState> {
        let code = crate::host::compile(SOURCE, entry, s!("cs_5_1"))?;
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        Ok(first_bind::born(unsafe { device.CreateComputePipelineState(&desc) }?))
    };
    let [gathers, settles, answers] = [program(s!("gathers"))?, program(s!("settles"))?, program(s!("answers"))?];
    let kept = buffer(device, OF_PROBES + u64::from(MOST) * PROBE_BYTES)?;
    Ok(Pass { root, gathers, settles, answers, kept })
}

fn buffer(device: &ID3D12Device, bytes: u64) -> windows::core::Result<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)? };
    made.ok_or_else(windows::core::Error::empty)
}

pub(crate) fn record(list: &HostList, places: Places, now: Now) -> bool {
    if places.probes == 0 {
        left("no probe is in what the title's program reads");
        return false;
    }
    let Some(pass) = pass() else {
        left("no pass for the rays that find nothing");
        return false;
    };
    list.keep(&pass.kept);
    list.list.call(move |l| {
        record_global(l, ORDER);
        encode(l, pass, places, now, || record_global(l, ORDER));
        record_global(l, ORDER);
    });
    answered();
    super::told::placed();
    if RECORDED.fetch_add(1, Relaxed) == 0 {
        tracing::info!(probes = places.probes, ?now, "uniform light: first pass over the rays that find nothing recorded");
    }
    true
}

fn words(places: Places, now: Now) -> [u32; WORDS] {
    let Now { begins, follows: [mean, sky], day, room, least: [r, g, b] } = now;
    let [mean, sky, day, room, outside, narrowest, r, g, b] = [mean, sky, day, room, OUTSIDE, NARROWEST, r, g, b].map(f32::to_bits);
    [places.probes, u32::from(begins), mean, sky, day, room, outside, narrowest, r, g, b]
}

fn encode(l: &ID3D12GraphicsCommandList, pass: &Pass, places: Places, now: Now, order: impl Fn()) {
    let words = words(places, now);
    let by_probe = places.probes.div_ceil(LANES);
    unsafe {
        l.SetComputeRootSignature(&pass.root);
        l.SetComputeRoot32BitConstants(0, WORDS as u32, words.as_ptr().cast(), 0);
        for (parameter, at) in (1..).zip(places.read) {
            l.SetComputeRootShaderResourceView(parameter, at);
        }
        l.SetComputeRootUnorderedAccessView(6, places.lights);
        l.SetComputeRootUnorderedAccessView(7, pass.kept.GetGPUVirtualAddress());
        for (program, groups) in [(&pass.gathers, by_probe), (&pass.settles, 1), (&pass.answers, by_probe)] {
            first_bind::set(l, program);
            l.Dispatch(groups, 1, 1);
            order();
        }
    }
}

#[cfg(test)]
mod tests;
