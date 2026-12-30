// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{PCSTR, s};

use crate::host::HostList;
use crate::host::compute_queue::first_bind;
use crate::memory::host_pools::Pool;
use crate::submission::barriers::{
    ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_COMPUTE_SHADING, record_global,
};

const PROGRAM: &str = "b957ea3d24638c72";

const RECORD: u64 = 56;

const GROUP: u32 = 32;

const WORDS: u32 = 8;

const MULTIPLE: f32 = 3.0;

const WORLD: f32 = 32.0;

const MOST: f32 = 65_000.0;

const ORDER: GlobalBarrier = GlobalBarrier {
    sync: [SYNC_COMPUTE_SHADING; 2],
    access: [ACCESS_UNORDERED_ACCESS; 2],
};

const ORDER_WITH_THE_EXPOSURE: GlobalBarrier = GlobalBarrier {
    sync: [SYNC_COMPUTE_SHADING; 2],
    access: [ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS | ACCESS_SHADER_RESOURCE],
};

const SOURCE: &str = r"
cbuffer Floor : register(b0) { float3 even; uint places; float3 open; float world; };
ByteAddressBuffer exposure : register(t0);
RWByteAddressBuffer records : register(u0);
RWByteAddressBuffer heard : register(u1);
void lift(uint place, float3 least)
{
    const uint at = place * 56;
    const uint2 words = records.Load2(at);
    const float3 mean = f16tof32(uint3(words.x, words.x >> 16, words.y));
    const uint3 raised = f32tof16(max(mean, least));
    records.Store2(at, uint2(raised.x | raised.y << 16, raised.z | (words.y & 0xffff0000)));
}
[numthreads(32, 1, 1)]
void main(uint place : SV_DispatchThreadID)
{
    if (place >= places)
        return;
    lift(place, even);
}
[numthreads(32, 1, 1)]
void open_air(uint place : SV_DispatchThreadID)
{
    if (place >= places)
        return;
    const float4 kept = asfloat(exposure.Load4(0));
    const bool known = kept.x > 0 && kept.z > 0 && abs(kept.x * kept.y - 1) < 0.01 && abs(kept.z * kept.w - 1) < 0.01;
    const float ratio = known ? min(kept.x * kept.w, world) : 0;
    if (place == 0)
        heard.Store4(0, asuint(float4(kept.x, kept.z, ratio, 1)));
    lift(place, max(even, min(open * ratio, 65000)));
}
";

struct Pass {
    root: ID3D12RootSignature,
    even: ID3D12PipelineState,
    open_air: ID3D12PipelineState,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

static RAISED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LEFT: AtomicU64 = AtomicU64::new(0);
static UNKNOWN: AtomicU64 = AtomicU64::new(0);
static HEARD: AtomicU64 = AtomicU64::new(0);

const HEARD_WORDS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Told {
    kept: [f32; 2],
    ratio: f32,
}

struct Ear {
    buffer: ID3D12Resource,
    words: *const AtomicU32,
}

unsafe impl Send for Ear {}
unsafe impl Sync for Ear {}

impl Ear {
    fn address(&self) -> u64 {
        unsafe { self.buffer.GetGPUVirtualAddress() }
    }

    fn told(&self) -> Option<Told> {
        let words = unsafe { std::slice::from_raw_parts(self.words, HEARD_WORDS) };
        told_by(std::array::from_fn(|w| words[w].load(Ordering::Acquire)))
    }
}

fn told_by(words: [u32; HEARD_WORDS]) -> Option<Told> {
    let [x, z, ratio, written] = words.map(f32::from_bits);
    (written == 1.0).then_some(Told { kept: [x, z], ratio })
}

fn ear() -> Option<&'static Ear> {
    static EAR: OnceLock<Option<Ear>> = OnceLock::new();
    EAR.get_or_init(|| {
        let (buffer, words) = crate::host::host()?.shared_buffer(Pool::Diagnostics, size_of::<[u32; HEARD_WORDS]>() as u64)?;
        unsafe { words.write_bytes(0, size_of::<[u32; HEARD_WORDS]>()) };
        Some(Ear { buffer, words: words.cast() })
    })
    .as_ref()
}

fn hear(ear: &Ear, least: Least) {
    match ear.told() {
        Some(Told { ratio, .. }) if ratio == 0.0 => exposure_unknown("its four numbers do not agree with each other"),
        Some(Told { kept, ratio }) if HEARD.fetch_add(1, Ordering::Relaxed) == 0 => tracing::info!(
            ?kept,
            ratio,
            least = ?least.open.map(|c| c * ratio),
            "uniform light: the title's exposure read on the card, the light it measures outdoors is raised to the open air's"
        ),
        _ => {}
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Floor {
    Uniform(f32),
    OpenAir,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Least {
    even: [f32; 3],
    open: [f32; 3],
}

impl Least {
    pub(crate) fn of_the_open_air(&self) -> bool {
        self.open.iter().any(|c| *c > 0.0)
    }

    #[cfg(test)]
    pub(crate) fn for_test(even: f32, open: f32) -> Self {
        Self { even: [even; 3], open: [open; 3] }
    }
}

fn floor() -> Option<Floor> {
    static FLOOR: OnceLock<Option<Floor>> = OnceLock::new();
    *FLOOR.get_or_init(|| {
        let floor = floor_from(std::env::var("COROQ_RT_ABSENT_LIGHT_RECORDS").ok().as_deref());
        tracing::info!(
            multiple = match floor {
                Some(Floor::Uniform(multiple)) => multiple,
                Some(Floor::OpenAir) => MULTIPLE,
                None => 0.0,
            },
            "uniform light: the light the title measures at a few places, for its phone's screen among others, {} \
             (COROQ_RT_ABSENT_LIGHT_RECORDS)",
            match floor {
                Some(Floor::Uniform(_)) => "is at least this many times the uniform light",
                Some(Floor::OpenAir) => "is at least the open air's outdoors, this many times the uniform light in a room",
                None => "stays as the title finds it",
            }
        );
        floor
    })
}

fn floor_from(value: Option<&str>) -> Option<Floor> {
    match value.map(str::trim) {
        Some("0" | "off") => None,
        value => Some(
            value
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|multiple| (0.05..=16.0).contains(multiple))
                .map_or(Floor::OpenAir, Floor::Uniform),
        ),
    }
}

pub(crate) fn follows(hash: &str) -> bool {
    hash.eq_ignore_ascii_case(PROGRAM) && super::rays_never_come() && floor().is_some()
}

pub(crate) fn least() -> Option<Least> {
    let floor = floor()?;
    let level = super::level_alone()?;
    let share = super::sky_share(super::Sky::Slowly);
    let room = if floor == Floor::OpenAir { super::uniform_part() } else { 1.0 };
    let least = least_at(floor, super::tinted(level * share), share, room);
    (least.of_the_open_air() || least.even.iter().any(|c| *c > 0.0)).then_some(least)
}

fn least_at(floor: Floor, uniform: [f32; 3], share: f32, room: f32) -> Least {
    match floor {
        Floor::Uniform(multiple) => Least { even: least_of(uniform, multiple), open: [0.0; 3] },
        Floor::OpenAir => Least { even: least_of(uniform, MULTIPLE), open: least_of(super::OPEN_AIR, share * (1.0 - room)) },
    }
}

fn least_of(colour: [f32; 3], multiple: f32) -> [f32; 3] {
    let mean = 2.0 * std::f32::consts::PI.sqrt() * multiple;
    colour.map(|c| (c * mean).min(MOST))
}

pub(crate) fn places(filled: u32, bytes: u64) -> u32 {
    filled.min(u32::try_from(bytes / RECORD).unwrap_or(u32::MAX))
}

pub(crate) fn left(why: &str) {
    if LEFT.fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::warn!(why, "uniform light: the light the title measures at a few places left as it was (said once)");
    }
}

pub(crate) fn exposure_unknown(why: &str) {
    if UNKNOWN.fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::warn!(why, "uniform light: the light the title measures outdoors is raised as in a room (said once)");
    }
}

#[cfg(test)]
pub(crate) fn ratio_heard() -> Option<f32> {
    ear()?.told().map(|told| told.ratio)
}

fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        make(&crate::host::host()?.device)
            .inspect_err(|e| tracing::warn!(error = %e, "uniform light: no pass for the light the title measures"))
            .ok()
    })
    .as_ref()
}

fn make(device: &ID3D12Device) -> windows::core::Result<Pass> {
    let root = crate::host::root_signature_from_params(
        device,
        &[
            crate::host::root_param_constants(0, WORDS),
            crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
            crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
            crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 1),
        ],
    )?;
    let program = |entry: PCSTR| -> windows::core::Result<ID3D12PipelineState> {
        let code = crate::host::compile(SOURCE, entry, s!("cs_5_1"))?;
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        Ok(first_bind::born(unsafe { device.CreateComputePipelineState(&desc) }?))
    };
    let [even, open_air] = [program(s!("main"))?, program(s!("open_air"))?];
    Ok(Pass { root, even, open_air })
}

pub(crate) fn raise(list: &HostList, records: u64, places: u32, least: Least, exposure: Option<u64>) -> bool {
    if places == 0 {
        return false;
    }
    let Some(pass) = pass() else {
        left("no pass");
        return false;
    };
    let open = exposure.filter(|_| least.of_the_open_air()).and_then(|exposure| {
        let ear = ear();
        if ear.is_none() {
            exposure_unknown("no memory to hear from the card what it read");
        }
        ear.map(|ear| (exposure, ear))
    });
    if let Some((_, ear)) = open {
        hear(ear, least);
    }
    let exposure = open.map(|(exposure, ear)| Exposure { kept: exposure, heard: ear.address() });
    list.list.call(move |l| {
        record_global(l, if exposure.is_some() { ORDER_WITH_THE_EXPOSURE } else { ORDER });
        encode(l, pass, records, places, least, exposure);
        record_global(l, ORDER);
    });
    let open = exposure.is_some();
    if RAISED[usize::from(open)].fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::info!(
            places,
            ?least,
            "uniform light: the light the title measures at a few places raised for the first time{}",
            if open { ", the open air's asked for" } else { "" }
        );
    }
    true
}

#[derive(Clone, Copy)]
struct Exposure {
    kept: u64,
    heard: u64,
}

fn encode(l: &ID3D12GraphicsCommandList, pass: &Pass, records: u64, places: u32, least: Least, exposure: Option<Exposure>) {
    let ([r, g, b], [x, y, z]) = (least.even.map(f32::to_bits), least.open.map(f32::to_bits));
    let words = [r, g, b, places, x, y, z, WORLD.to_bits()];
    unsafe {
        l.SetComputeRootSignature(&pass.root);
        first_bind::set(l, if exposure.is_some() { &pass.open_air } else { &pass.even });
        l.SetComputeRoot32BitConstants(0, WORDS, words.as_ptr().cast(), 0);
        l.SetComputeRootUnorderedAccessView(1, records);
        if let Some(Exposure { kept, heard }) = exposure {
            l.SetComputeRootShaderResourceView(2, kept);
            l.SetComputeRootUnorderedAccessView(3, heard);
        }
        l.Dispatch(places.div_ceil(GROUP), 1, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::primitive::{decode_half, encode_half};
    use crate::raytracing::absent::{LIGHT_LEVEL, LIGHT_TINT, OPEN_AIR, set_clock_source, set_indoors_source};
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    use windows::core::Interface;

    const RECORD_WORDS: usize = RECORD as usize / 4;
    const DAY: [f32; 4] = [256.0, 1.0 / 256.0, 8.0, 0.125];

    #[test]
    fn the_switch_is_off_a_multiple_or_the_open_air() {
        assert_eq!(floor_from(None), Some(Floor::OpenAir));
        assert_eq!(floor_from(Some(" 0 ")), None);
        assert_eq!(floor_from(Some("off")), None);
        for (asked, multiple) in [("1.5", 1.5), (" 3 ", MULTIPLE), ("16", 16.0)] {
            assert_eq!(floor_from(Some(asked)), Some(Floor::Uniform(multiple)), "{asked}");
        }
        for wrong in ["", "-1", "0.01", "17", "nan", "inf", "more"] {
            assert_eq!(floor_from(Some(wrong)), Some(Floor::OpenAir), "{wrong}");
        }
    }

    #[test]
    fn the_open_air_is_only_asked_for_outdoors_and_the_rest_is_what_it_was() {
        let at = |floor, share: f32, room| least_at(floor, LIGHT_TINT.map(|c| c * (LIGHT_LEVEL * share)), share, room);
        for step in 0..=100u8 {
            let share = f32::from(step) / 100.0;
            let was = at(Floor::Uniform(MULTIPLE), share, 0.0);
            assert!(!was.of_the_open_air(), "a multiple asked for is the same everywhere");
            assert_eq!(at(Floor::OpenAir, share, 1.0), was, "{share}: a room");
            let mut before = [f32::MAX; 3];
            for room in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let now = at(Floor::OpenAir, share, room);
                assert_eq!(now.even, was.even, "{share} {room}");
                assert_eq!(now.of_the_open_air(), share > 0.0 && room < 1.0, "{share} {room}");
                assert!((0..3).all(|c| now.open[c] <= before[c]), "{share} {room}");
                before = now.open;
            }
        }
        assert_eq!(at(Floor::OpenAir, 0.0, 0.0), Least::for_test(0.0, 0.0), "at night");
    }

    #[test]
    fn the_open_air_is_told_from_a_room_and_a_multiple_keeps_what_was() {
        const PLACE: &str = "COROQ_TEST_RECORDS_AT_NOON";
        if !is_the_child() {
            for (place, asked) in
                [("street", ""), ("street", "3"), ("street", "0"), ("room", ""), ("room", "3"), ("unknown", ""), ("own", "")]
            {
                let own = if place == "own" { "0" } else { "1" };
                in_a_process_with(
                    module_path!(),
                    "the_open_air_is_told_from_a_room_and_a_multiple_keeps_what_was",
                    false,
                    &[(PLACE, place), ("COROQ_RT_ABSENT_LIGHT_RECORDS", asked), ("COROQ_RT_ABSENT_LIGHT_OWN", own)],
                );
            }
            return;
        }
        crate::raytracing::structures::configure(false);
        let place = std::env::var(PLACE).expect("the place");
        let asked = std::env::var("COROQ_RT_ABSENT_LIGHT_RECORDS").expect("the switch");
        match place.as_str() {
            "street" | "own" => set_indoors_source(|| 0.0),
            "room" => set_indoors_source(|| 1.0),
            _ => {}
        }
        set_clock_source(|| {
            let mut clock = [0u8; 32];
            (clock[0x4], clock[0x8], clock[0x10]) = (8, 5, 12);
            Some(clock)
        });
        let was = Least { even: least_of(LIGHT_TINT.map(|c| c * LIGHT_LEVEL), MULTIPLE), open: [0.0; 3] };
        let wanted = match (place.as_str(), asked.as_str()) {
            (_, "0") => None,
            ("street", "") => Some(Least { open: least_of(OPEN_AIR, 1.0), ..was }),
            _ => Some(was),
        };
        assert_eq!(follows(PROGRAM), wanted.is_some(), "{place} {asked}");
        for _ in 0..3 {
            assert_eq!(least(), wanted, "{place} {asked}");
        }
    }

    #[test]
    fn the_least_is_the_mean_of_a_light_that_comes_from_everywhere() {
        let steps = 2_000;
        let turn = std::f64::consts::PI / f64::from(steps);
        let whole: f64 = (0..steps).map(|i| ((f64::from(i) + 0.5) * turn).sin() * turn * std::f64::consts::TAU).sum();
        let first = 0.5 / std::f64::consts::PI.sqrt();
        let [r, g, b] = least_of([1.0, 0.5, 0.0], 1.0);
        assert!((f64::from(r) - whole * first).abs() < 1e-4, "{r}");
        assert!((r - g * 2.0).abs() < 1e-6 && b == 0.0, "{g} {b}");
        assert_eq!(least_of([1.0; 3], 3.0), [r * 3.0; 3]);
        assert_eq!(least_of([1e6; 3], 3.0), [MOST; 3]);
    }

    #[test]
    fn no_place_past_the_view_is_raised() {
        assert_eq!(places(3, 10 * RECORD), 3);
        assert_eq!(places(12, 10 * RECORD), 10);
        assert_eq!(places(12, RECORD - 1), 0);
        assert_eq!(places(0, 10 * RECORD), 0);
        assert_eq!(places(u32::MAX, u64::MAX), u32::MAX);
    }

    const DARK: [u16; 3] = [0; 3];
    const BRIGHT: [u16; 3] = [0x4900; 3];
    const MIXED: [u16; 3] = [0x7e00, 0x4900, 0xc900];

    fn records_of(means: &[[u16; 3]]) -> Vec<u32> {
        let mut records: Vec<u32> = (0..means.len() * RECORD_WORDS).map(|word| 0x1234_0000 + word as u32).collect();
        for (record, mean) in records.chunks_mut(RECORD_WORDS).zip(means) {
            record[0] = u32::from(mean[0]) | u32::from(mean[1]) << 16;
            record[1] = u32::from(mean[2]) | 0x5678_0000;
        }
        records
    }

    #[test]
    fn only_dark_means_are_raised_and_nothing_else_moves() {
        let least = Least { even: [2.0, 1.0, 0.5], open: [0.0; 3] };
        let (raised, told) = on_warp(&records_of(&[DARK, BRIGHT, MIXED, DARK, DARK]), 4, least, None);
        assert_eq!(told, None, "the former pass says nothing");
        let expected = [[0x4000, 0x3c00, 0x3800], BRIGHT, [0x4000, 0x4900, 0x3800], [0x4000, 0x3c00, 0x3800], DARK];
        assert_eq!(raised, records_of(&expected));
    }

    #[test]
    fn the_open_air_is_as_bright_as_the_titles_exposure_says_and_never_darker_than_a_room() {
        let half = encode_half;
        let least = Least { even: [2.0, 1.0, 0.5], open: [4.0, 8.0, 3072.0] };
        let even = least.even.map(half);
        let cases = [
            (DAY, [128.0, 256.0, 65_000.0].map(half)),
            ([6.5, 1.0 / 6.5, 8.0, 0.125], [3.25, 6.5, 2496.0].map(half)),
            ([1.0, 1.0, 8.0, 0.125], [2.0, 1.0, 384.0].map(half)),
            ([4096.0, 1.0 / 4096.0, 8.0, 0.125], [128.0, 256.0, 65_000.0].map(half)),
            ([0.0; 4], even),
            ([256.0, 8.0, 8.0, 0.125], even),
            ([256.0, 1.0 / 256.0, 8.0, 0.25], even),
            ([f32::NAN; 4], even),
            ([f32::INFINITY, 0.0, 8.0, 0.125], even),
            ([-256.0, -1.0 / 256.0, 8.0, 0.125], even),
        ];
        for (exposure, dark) in cases {
            let (raised, told) = on_warp(&records_of(&[DARK, [0x7bff; 3], DARK]), 2, least, Some(exposure));
            let told = told.expect("the card says what it read");
            assert_eq!(told.ratio == 0.0, dark == even, "{exposure:?}: {told:?}");
            assert!(told.ratio == 0.0 || told.kept == [exposure[0], exposure[2]], "{exposure:?}: {told:?}");
            assert_eq!(raised, records_of(&[dark, [0x7bff; 3], DARK]), "{exposure:?}");
        }
    }

    #[test]
    fn outdoors_by_day_lies_between_the_titles_sky_and_what_its_rays_bring() {
        const SKY_OF_THE_TITLE: [f32; 3] = [651.0, 924.0, 1276.0];
        const BROUGHT_BY_RAYS: [f32; 3] = [3246.0, 3152.0, 3338.0];
        let light = |c: [f32; 3]| c[0] * 0.2126 + c[1] * 0.7154 + c[2] * 0.0721;
        let noon = least_at(Floor::OpenAir, LIGHT_TINT.map(|c| c * LIGHT_LEVEL), 1.0, 0.0);
        let (raised, told) = on_warp(&records_of(&[DARK]), 1, noon, Some(DAY));
        assert_eq!(told, Some(Told { kept: [256.0, 8.0], ratio: WORLD }));
        let mean = [raised[0] as u16, (raised[0] >> 16) as u16, raised[1] as u16].map(decode_half);
        assert!(light(mean) > light(SKY_OF_THE_TITLE) && light(mean) < light(BROUGHT_BY_RAYS) / 2.0, "{mean:?}");
        assert!(light(mean) > 70.0 * light(noon.even), "{mean:?}");
    }

    fn on_warp(records: &[u32], places: u32, least: Least, exposure: Option<[f32; 4]>) -> (Vec<u32>, Option<Told>) {
        let bytes = size_of_val(records) as u64;
        unsafe {
            let device = crate::host::software_device();
            let pass = make(&device).expect("the pass");
            let buffer = |heap, flags, state, bytes: u64| -> ID3D12Resource {
                let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
                let desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: bytes,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    Flags: flags,
                    ..Default::default()
                };
                let mut made: Option<ID3D12Resource> = None;
                device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).expect("a buffer");
                made.expect("a buffer")
            };
            let none = D3D12_RESOURCE_FLAG_NONE;
            let upload = buffer(D3D12_HEAP_TYPE_UPLOAD, none, D3D12_RESOURCE_STATE_GENERIC_READ, bytes);
            let back = buffer(D3D12_HEAP_TYPE_READBACK, none, D3D12_RESOURCE_STATE_COPY_DEST, bytes);
            let on_card = buffer(D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON, bytes);
            let mut to = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut to)).expect("mapped");
            to.cast::<u32>().copy_from_nonoverlapping(records.as_ptr(), records.len());
            upload.Unmap(0, None);
            let kept = buffer(D3D12_HEAP_TYPE_UPLOAD, none, D3D12_RESOURCE_STATE_GENERIC_READ, 16);
            if let Some(exposure) = exposure {
                let mut to = std::ptr::null_mut();
                kept.Map(0, None, Some(&mut to)).expect("mapped");
                to.cast::<[f32; 4]>().write(exposure);
                kept.Unmap(0, None);
            }
            let back_of_heard = buffer(D3D12_HEAP_TYPE_READBACK, none, D3D12_RESOURCE_STATE_COPY_DEST, 16);
            let heard = buffer(D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON, 16);
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("list");
            let turn = |before, after| {
                list.ResourceBarrier(&[&on_card, &heard].map(|buffer| crate::host::transition(buffer, before, after)));
            };
            let [kept_at, heard_at] = [&kept, &heard].map(|buffer| buffer.GetGPUVirtualAddress());
            let zeros = buffer(D3D12_HEAP_TYPE_UPLOAD, none, D3D12_RESOURCE_STATE_GENERIC_READ, 16);
            list.CopyBufferRegion(&on_card, 0, &upload, 0, bytes);
            list.CopyBufferRegion(&heard, 0, &zeros, 0, 16);
            turn(D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            let exposure = exposure.map(|_| Exposure { kept: kept_at, heard: heard_at });
            encode(&list, &pass, on_card.GetGPUVirtualAddress(), places, least, exposure);
            turn(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list.CopyBufferRegion(&back, 0, &on_card, 0, bytes);
            list.CopyBufferRegion(&back_of_heard, 0, &heard, 0, 16);
            list.Close().expect("closed");
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("queue");
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
            queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            queue.Signal(&fence, 1).expect("signal");
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
            device.GetDeviceRemovedReason().expect("the device is still there");
            let mut from = std::ptr::null_mut();
            back.Map(0, None, Some(&mut from)).expect("mapped");
            let raised = std::slice::from_raw_parts(from.cast::<u32>(), records.len()).to_vec();
            back.Unmap(0, None);
            let mut from = std::ptr::null_mut();
            back_of_heard.Map(0, None, Some(&mut from)).expect("mapped");
            let told = told_by(from.cast::<[u32; HEARD_WORDS]>().read());
            back_of_heard.Unmap(0, None);
            (raised, told)
        }
    }
}
