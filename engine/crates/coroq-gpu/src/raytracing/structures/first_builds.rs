// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{fmt, io};

use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use super::trace_preference::{
    self, ALLOW_COMPACTION, ALLOW_UPDATE, MINIMIZE_MEMORY, PERFORM_UPDATE, PREFER_FAST_BUILD, PREFER_FAST_TRACE,
};
use super::*;
use crate::host::vendor_profile::{self, Lever};

const TITLE_BOTTOMS: [u32; 7] = [
    ALLOW_UPDATE,
    ALLOW_UPDATE | PREFER_FAST_BUILD,
    ALLOW_UPDATE | ALLOW_COMPACTION | PREFER_FAST_BUILD,
    ALLOW_UPDATE | ALLOW_COMPACTION | PREFER_FAST_TRACE,
    ALLOW_COMPACTION | PREFER_FAST_BUILD,
    ALLOW_COMPACTION | PREFER_FAST_TRACE,
    PREFER_FAST_TRACE | MINIMIZE_MEMORY,
];
const TITLE_TOPS: [u32; 2] = [0, PREFER_FAST_TRACE];
const GRIDS: [[u32; 2]; 2] = [[3, 2], [128, 64]];
const INSTANCES: [u32; 3] = [0, 4, 4096];
const CARD_LIMIT: Duration = Duration::from_secs(60);
const NOTE: &str = "first-builds.txt";
const SLOW_MS: f64 = 20.0;
const MOST_SAID: usize = 12;

pub struct Ahead {
    pub switch: &'static str,
    note: Option<(PathBuf, String)>,
}

impl Ahead {
    pub(crate) fn of(folder: &Path, engine: &str) -> Option<Self> {
        let switch = Lever::PrepRtBuilds.switch();
        let value = std::env::var(switch).ok();
        let note = crate::host::adapter_identity()
            .zip(std::env::current_exe().ok())
            .map(|(card, program)| (folder.join(NOTE), note(&card, engine, &program)));
        let kept = note.as_ref().is_some_and(|(path, said)| std::fs::read_to_string(path).is_ok_and(|text| text == *said));
        let on = wanted_by(value.as_deref(), vendor_profile::vendor(), kept);
        (on && built_by_the_game(requested(), device_tier())).then_some(Self { switch, note })
    }

    pub fn done(&self) -> io::Result<()> {
        self.note.as_ref().map_or(Ok(()), |(path, said)| std::fs::write(path, said))
    }
}

fn note(card: &str, engine: &str, program: &Path) -> String {
    let mut rest = blake3::Hasher::new();
    rest.update(engine.as_bytes());
    rest.update(program.as_os_str().as_encoded_bytes());
    rest.update(format!("{:x?} {GRIDS:?} {INSTANCES:?}", flags_of_the_game()).as_bytes());
    format!("{card} {}\n", &rest.finalize().to_hex()[..32])
}

fn built_by_the_game(requested: bool, tier: Option<i32>) -> bool {
    requested && tier.is_none_or(|tier| tier >= D3D12_RAYTRACING_TIER_1_1.0)
}

fn wanted_by(value: Option<&str>, vendor: u32, kept: bool) -> bool {
    vendor_profile::state(Lever::PrepRtBuilds, value, vendor) == Some(true)
        && (!kept || vendor_profile::asked(value) == Some(true))
}

static RECORDED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(super) fn recorded(inputs: &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS, record: impl FnOnce()) {
    let top = inputs.Type == D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL;
    let flags = inputs.Flags.0 as u32;
    if !first_of(&RECORDED[usize::from(top)], flags) {
        return record();
    }
    let began = Instant::now();
    record();
    tracing::info!(
        "host ray tracing: the driver took {:.1} ms to record the first {} level with flags {flags:#04x}",
        began.elapsed().as_secs_f64() * 1000.0,
        if top { "top" } else { "bottom" }
    );
}

fn first_of(seen: &AtomicU64, flags: u32) -> bool {
    let bit = 1u64 << (flags & 63);
    seen.load(Ordering::Relaxed) & bit == 0 && seen.fetch_or(bit, Ordering::Relaxed) & bit == 0
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Work {
    Bottom,
    Update,
    Compaction,
    Copy,
    Top,
}

impl Work {
    fn name(self) -> &'static str {
        match self {
            Self::Bottom => "a bottom level",
            Self::Update => "an update of a bottom level",
            Self::Compaction => "a compaction",
            Self::Copy => "a copy",
            Self::Top => "a top level",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Call {
    work: Work,
    flags: u32,
    items: u32,
    ms: f64,
}

impl fmt::Display for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} of {}, flags {:#04x}, {:.1} ms", self.work.name(), self.items, self.flags, self.ms)
    }
}

#[derive(Debug, Default)]
pub(crate) struct FirstBuilds {
    calls: Vec<Call>,
    sent_ms: f64,
    card_ms: f64,
    compacted: Vec<[u64; 2]>,
}

impl fmt::Display for FirstBuilds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let recorded: f64 = self.calls.iter().map(|c| c.ms).sum();
        write!(f, "{} structures built, updated, compacted and copied, recorded in {recorded:.0} ms", self.calls.len())?;
        let mut longest: Vec<&Call> = self.calls.iter().collect();
        longest.sort_by(|a, b| b.ms.total_cmp(&a.ms));
        let slow = longest.iter().filter(|c| c.ms >= SLOW_MS).count();
        let said: Vec<String> = longest.iter().take(slow.clamp(1, MOST_SAID)).map(|c| c.to_string()).collect();
        write!(f, " ({slow} of them took {SLOW_MS} ms or more; the longest: {})", said.join("; "))?;
        let [small, whole] = [0, 1].map(|n| self.compacted.iter().map(|sizes| sizes[n]).sum::<u64>() >> 10);
        write!(
            f,
            ", sent in {:.0} ms, ended by the card {:.0} ms later; {whole} KB compacted to {small} KB",
            self.sent_ms, self.card_ms
        )
    }
}

fn flags_of_the_game() -> [Vec<u32>; 2] {
    let host = |top: bool, title: u32| {
        arc_updates::host_flags(top, trace_preference::host_flags(top, title, trace_preference::Preference::get()))
    };
    let bottoms: BTreeSet<u32> = TITLE_BOTTOMS
        .iter()
        .flat_map(|&title| [false, true].map(|small| trace_preference::with_memory(false, host(false, title), small)))
        .collect();
    let tops: BTreeSet<u32> = TITLE_TOPS.iter().map(|&title| host(true, title)).chain([0]).collect();
    [bottoms, tops].map(|flags| flags.into_iter().collect())
}

struct Grid {
    points: Vec<[f32; 3]>,
    corners: Vec<u32>,
}

impl Grid {
    fn new([columns, rows]: [u32; 2]) -> Self {
        let points = (0..=rows)
            .flat_map(|y| (0..=columns).map(move |x| (x, y)))
            .map(|(x, y)| {
                let [x, y] = [x as f32 / columns as f32, y as f32 / rows as f32];
                [x, y, 0.25 * (x * 7.0).sin() * (y * 5.0).cos()]
            })
            .collect();
        let corners = (0..rows)
            .flat_map(|y| (0..columns).map(move |x| y * (columns + 1) + x))
            .flat_map(|a| [a, a + 1, a + columns + 1, a + 1, a + columns + 2, a + columns + 1])
            .collect();
        Self { points, corners }
    }

    fn triangles(&self) -> u32 {
        self.corners.len() as u32 / 3
    }
}

#[derive(Default)]
struct Inputs(Vec<u8>);

impl Inputs {
    fn put<const N: usize>(&mut self, values: impl IntoIterator<Item = [u8; N]>) -> u64 {
        self.0.resize(self.0.len().next_multiple_of(256), 0);
        let at = self.0.len() as u64;
        values.into_iter().for_each(|value| self.0.extend_from_slice(&value));
        at
    }

    fn geometries(&mut self, grid: &Grid) -> impl Fn(u64) -> [D3D12_RAYTRACING_GEOMETRY_DESC; 2] + use<> {
        let floats = self.put(grid.points.iter().flatten().map(|v| v.to_le_bytes()));
        let shorts = self.put(
            grid.points
                .iter()
                .flat_map(|&[x, y, z]| [x, y, z, 1.0])
                .map(|v| ((v * 32767.0) as i16).to_le_bytes()),
        );
        let narrow = self.put(grid.corners.iter().map(|&n| (n as u16).to_le_bytes()));
        let wide = self.put(grid.corners.iter().map(|&n| n.to_le_bytes()));
        let [points, corners] = [grid.points.len(), grid.corners.len()].map(|n| n as u32);
        move |base| {
            [
                (DXGI_FORMAT_R32G32B32_FLOAT, floats, 12, DXGI_FORMAT_R16_UINT, narrow, D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE),
                (DXGI_FORMAT_R16G16B16A16_SNORM, shorts, 8, DXGI_FORMAT_R32_UINT, wide, D3D12_RAYTRACING_GEOMETRY_FLAG_NONE),
            ]
            .map(|(vertex, vertices, stride, index, indices, flags)| D3D12_RAYTRACING_GEOMETRY_DESC {
                Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
                Flags: flags,
                Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
                    Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                        Transform3x4: 0,
                        IndexFormat: index,
                        VertexFormat: vertex,
                        IndexCount: corners,
                        VertexCount: points,
                        IndexBuffer: base + indices,
                        VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE {
                            StartAddress: base + vertices,
                            StrideInBytes: stride,
                        },
                    },
                },
            })
        }
    }
}

fn bottom_inputs(
    flags: u32,
    geometries: &[D3D12_RAYTRACING_GEOMETRY_DESC],
) -> D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
        Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAGS(flags as i32),
        NumDescs: geometries.len() as u32,
        DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
        Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: geometries.as_ptr() },
    }
}

fn top_inputs(flags: u32, count: u32, instances: u64) -> D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
        Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAGS(flags as i32),
        NumDescs: count,
        DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
        Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 {
            InstanceDescs: if count == 0 { 0 } else { instances },
        },
    }
}

fn instance(n: u32, of: &[u64]) -> [u8; 64] {
    let [x, y] = [n % 64, n / 64].map(|at| at as f32 * 1.5);
    let rows = [[1.0, 0.0, 0.0, x], [0.0, 1.0, 0.0, y], [0.0, 0.0, 1.0, (n % 7) as f32]];
    let mut desc = [0u8; 64];
    for (at, value) in rows.into_iter().flatten().enumerate() {
        desc[at * 4..][..4].copy_from_slice(&value.to_le_bytes());
    }
    desc[48..52].copy_from_slice(&(n | 0xFF << 24).to_le_bytes());
    desc[56..].copy_from_slice(&of[n as usize % of.len()].to_le_bytes());
    desc
}

fn said(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{what}: {:#010x} {}", e.code().0 as u32, e.message())
}

struct Card<'a> {
    device: &'a ID3D12Device,
    rays: ID3D12Device5,
}

impl Card<'_> {
    fn buffer(&self, kind: D3D12_HEAP_TYPE, size: u64, state: D3D12_RESOURCE_STATES) -> Result<ID3D12Resource, String> {
        let on_card = kind == D3D12_HEAP_TYPE_DEFAULT;
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size.max(256).next_multiple_of(256),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: if on_card { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        unsafe { self.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }
            .map_err(said("a buffer"))?;
        made.ok_or_else(|| "a buffer: none".to_owned())
    }

    fn structure(&self, bytes: u64) -> Result<ID3D12Resource, String> {
        self.buffer(D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE)
    }

    fn sizes(&self, inputs: &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS) -> Result<[u64; 2], String> {
        let mut info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
        unsafe { self.rays.GetRaytracingAccelerationStructurePrebuildInfo(inputs, &mut info) };
        if info.ResultDataMaxSizeInBytes == 0 {
            return Err("the driver gives a structure no size".to_owned());
        }
        Ok([info.ResultDataMaxSizeInBytes, info.ScratchDataSizeInBytes.max(info.UpdateScratchDataSizeInBytes)])
    }
}

struct Level {
    flags: u32,
    triangles: u32,
    geometries: [D3D12_RAYTRACING_GEOMETRY_DESC; 2],
    bytes: u64,
    built: ID3D12Resource,
    compacted: Option<ID3D12Resource>,
}

struct Recorder<'a> {
    list: &'a ID3D12GraphicsCommandList4,
    scratch: u64,
    calls: Vec<Call>,
}

impl Recorder<'_> {
    fn call(&mut self, work: Work, flags: u32, items: u32, record: impl FnOnce(&ID3D12GraphicsCommandList4)) {
        let began = Instant::now();
        record(self.list);
        self.calls.push(Call { work, flags, items, ms: began.elapsed().as_secs_f64() * 1000.0 });
        unsafe { self.list.ResourceBarrier(&[uav_barrier()]) };
    }

    fn build(
        &mut self,
        (work, items): (Work, u32),
        inputs: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS,
        (to, from): (&ID3D12Resource, u64),
        size_at: Option<u64>,
    ) {
        let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            DestAccelerationStructureData: unsafe { to.GetGPUVirtualAddress() },
            Inputs: inputs,
            SourceAccelerationStructureData: from,
            ScratchAccelerationStructureData: self.scratch,
        };
        let size = size_at.map(|at| D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC {
            DestBuffer: at,
            InfoType: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_COMPACTED_SIZE,
        });
        self.call(work, inputs.Flags.0 as u32, items, |list| unsafe {
            list.BuildRaytracingAccelerationStructure(&desc, size.as_ref().map(std::slice::from_ref));
        });
    }

    fn copy(&mut self, work: Work, level: &Level, to: &ID3D12Resource) {
        let mode = if work == Work::Compaction {
            D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_COMPACT
        } else {
            D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_CLONE
        };
        self.call(work, level.flags, level.triangles, |list| unsafe {
            list.CopyRaytracingAccelerationStructure(to.GetGPUVirtualAddress(), level.built.GetGPUVirtualAddress(), mode);
        });
    }
}

fn ended(fence: &ID3D12Fence) -> Result<(), String> {
    let event = unsafe { CreateEventW(None, true, false, None) }.map_err(said("an event"))?;
    let waited = unsafe { fence.SetEventOnCompletion(1, event) }
        .map_err(said("the wait for the card"))
        .map(|()| unsafe { WaitForSingleObject(event, CARD_LIMIT.as_millis() as u32) });
    let _ = unsafe { CloseHandle(event) };
    match waited? {
        WAIT_OBJECT_0 => Ok(()),
        _ => Err(format!("the card did not end them in {} s", CARD_LIMIT.as_secs())),
    }
}

pub(crate) fn play(device: &ID3D12Device) -> Result<FirstBuilds, String> {
    let tier = query_rt_tier(device);
    if tier < D3D12_RAYTRACING_TIER_1_1.0 {
        return Err(format!("the card traces no rays inline (tier {}.{})", tier / 10, tier % 10));
    }
    let card = Card { device, rays: device.cast().map_err(said("the device"))? };
    let [bottoms, tops] = flags_of_the_game();
    let grids = GRIDS.map(Grid::new);
    let mut inputs = Inputs::default();
    let geometries = grids.each_ref().map(|grid| inputs.geometries(grid));
    let instances_at = inputs.put::<64>([]);
    let most_instances = INSTANCES[INSTANCES.len() - 1];
    let upload = card.buffer(
        D3D12_HEAP_TYPE_UPLOAD,
        instances_at + u64::from(most_instances) * 64,
        D3D12_RESOURCE_STATE_GENERIC_READ,
    )?;
    let base = unsafe { upload.GetGPUVirtualAddress() };
    let mut most_scratch = 0;
    let mut levels = Vec::new();
    for (grid, geometries) in grids.iter().zip(&geometries) {
        for &flags in &bottoms {
            let geometries = geometries(base);
            let [bytes, scratch] = card.sizes(&bottom_inputs(flags, &geometries))?;
            most_scratch = scratch.max(most_scratch);
            levels.push(Level {
                flags,
                triangles: grid.triangles() * geometries.len() as u32,
                geometries,
                bytes,
                built: card.structure(bytes)?,
                compacted: if flags & ALLOW_COMPACTION != 0 { Some(card.structure(bytes)?) } else { None },
            });
        }
    }
    let of: Vec<u64> = levels.iter().map(|l| unsafe { l.built.GetGPUVirtualAddress() }).collect();
    (0..most_instances).for_each(|n| inputs.0.extend_from_slice(&instance(n, &of)));
    unsafe {
        let mut at = std::ptr::null_mut();
        upload.Map(0, None, Some(&mut at)).map_err(said("the shapes"))?;
        std::ptr::copy_nonoverlapping(inputs.0.as_ptr(), at.cast::<u8>(), inputs.0.len());
        upload.Unmap(0, None);
    }
    let mut worlds = Vec::new();
    for &flags in &tops {
        for count in INSTANCES {
            let inputs = top_inputs(flags, count, base + instances_at);
            let [bytes, scratch] = card.sizes(&inputs)?;
            most_scratch = scratch.max(most_scratch);
            worlds.push((inputs, card.structure(bytes)?));
        }
    }
    let clones = [&levels[0], &levels[levels.len() - 1]];
    let clones_to = [card.structure(clones[0].bytes)?, card.structure(clones[1].bytes)?];
    let scratch = card.buffer(D3D12_HEAP_TYPE_DEFAULT, most_scratch, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
    let size_bytes = 8 * levels.len() as u64;
    let sizes = card.buffer(D3D12_HEAP_TYPE_DEFAULT, size_bytes, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
    let back = card.buffer(D3D12_HEAP_TYPE_READBACK, size_bytes, D3D12_RESOURCE_STATE_COPY_DEST)?;
    let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
    let (queue, allocator, list, fence) = unsafe {
        let queue: ID3D12CommandQueue =
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() })
                .map_err(said("a queue"))?;
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).map_err(said("an allocator"))?;
        let list: ID3D12GraphicsCommandList4 =
            device.CreateCommandList(0, kind, &allocator, None).map_err(said("a command list"))?;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(said("a fence"))?;
        (queue, allocator, list, fence)
    };
    let mut recorder = Recorder { list: &list, scratch: unsafe { scratch.GetGPUVirtualAddress() }, calls: Vec::new() };
    let size_of = |n: usize| unsafe { sizes.GetGPUVirtualAddress() } + 8 * n as u64;
    for (n, level) in levels.iter().enumerate() {
        let inputs = bottom_inputs(level.flags, &level.geometries);
        let size_at = level.compacted.is_some().then(|| size_of(n));
        recorder.build((Work::Bottom, level.triangles), inputs, (&level.built, 0), size_at);
    }
    for level in levels.iter().filter(|l| l.flags & ALLOW_UPDATE != 0) {
        let inputs = bottom_inputs(level.flags | PERFORM_UPDATE, &level.geometries);
        let from = unsafe { level.built.GetGPUVirtualAddress() };
        recorder.build((Work::Update, level.triangles), inputs, (&level.built, from), None);
    }
    for level in &levels {
        if let Some(to) = &level.compacted {
            recorder.copy(Work::Compaction, level, to);
        }
    }
    for (level, to) in clones.into_iter().zip(&clones_to) {
        recorder.copy(Work::Copy, level, to);
    }
    for (inputs, world) in &worlds {
        recorder.build((Work::Top, inputs.NumDescs), *inputs, (world, 0), None);
    }
    let calls = recorder.calls;
    let closing = Instant::now();
    unsafe {
        list.ResourceBarrier(&[transition(
            &sizes,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        list.CopyBufferRegion(&back, 0, &sizes, 0, size_bytes);
        list.Close().map_err(said("the end of the command list"))?;
        queue.ExecuteCommandLists(&[Some(list.cast().map_err(said("the command list"))?)]);
        queue.Signal(&fence, 1).map_err(said("a signal"))?;
    }
    let sent = Instant::now();
    let done = ended(&fence);
    unsafe { device.GetDeviceRemovedReason() }.map_err(said("the device was lost"))?;
    done?;
    let read: Vec<u64> = unsafe {
        let mut at = std::ptr::null_mut();
        back.Map(0, None, Some(&mut at)).map_err(said("the sizes"))?;
        std::slice::from_raw_parts(at.cast::<u64>(), levels.len()).to_vec()
    };
    let card_ms = sent.elapsed().as_secs_f64() * 1000.0;
    let compacted: Vec<[u64; 2]> = levels
        .iter()
        .zip(read)
        .filter(|(level, _)| level.compacted.is_some())
        .map(|(level, size)| [size, level.bytes])
        .collect();
    if let Some([size, whole]) = compacted.iter().find(|[size, whole]| *size == 0 || size > whole) {
        return Err(format!("the card gives {size} bytes for a compacted structure of {whole}"));
    }
    drop((allocator, scratch, upload, worlds, clones_to));
    Ok(FirstBuilds { calls, sent_ms: (sent - closing).as_secs_f64() * 1000.0, card_ms, compacted })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    #[test]
    fn they_are_done_once_on_an_amd_card() {
        use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};
        for (vendor, on) in [(AMD, true), (INTEL, false), (NVIDIA, false)] {
            assert_eq!(wanted_by(None, vendor, false), on, "{vendor:#x}");
            assert!(!wanted_by(None, vendor, true) && !wanted_by(Some("0"), vendor, false), "{vendor:#x}");
            assert!(wanted_by(Some("1"), vendor, true) && wanted_by(Some("1"), vendor, false), "{vendor:#x}");
        }
    }

    #[test]
    fn none_is_built_ahead_where_the_game_builds_none() {
        assert!(built_by_the_game(true, None) && built_by_the_game(true, Some(D3D12_RAYTRACING_TIER_1_1.0)));
        assert!(!built_by_the_game(true, Some(D3D12_RAYTRACING_TIER_1_0.0)) && !built_by_the_game(true, Some(0)));
        assert!(!built_by_the_game(false, None) && !built_by_the_game(false, Some(D3D12_RAYTRACING_TIER_1_1.0)));
    }

    #[test]
    fn a_new_driver_card_engine_or_place_has_them_done_again() {
        let (card, engine) = ("1002-13c0-0-c1-200000056940400", "1.5.0 aaaa");
        let program = Path::new("C:/Coroq/native/coroq-engine.exe");
        let kept = note(card, engine, program);
        assert_eq!(kept, note(card, engine, program));
        assert!(kept.starts_with(card), "{kept}");
        for other in [
            note("1002-13c0-0-c1-200000056940401", engine, program),
            note("1002-744c-0-c8-200000056940400", engine, program),
            note(card, "1.5.0 bbbb", program),
            note(card, engine, Path::new("D:/Coroq/native/coroq-engine.exe")),
        ] {
            assert_ne!(kept, other);
        }
    }

    #[test]
    fn the_flags_are_those_the_game_builds_with() {
        let [bottoms, tops] = flags_of_the_game();
        for title in TITLE_BOTTOMS {
            let host = trace_preference::host_flags(false, title, trace_preference::Preference::get());
            assert!(bottoms.contains(&arc_updates::host_flags(false, host)), "{title:#x}");
        }
        assert!(bottoms.iter().all(|flags| flags & PERFORM_UPDATE == 0));
        assert!(bottoms.iter().any(|flags| flags & MINIMIZE_MEMORY != 0 && flags & ALLOW_UPDATE != 0));
        assert!(tops.contains(&0) && tops.len() > 1, "{tops:x?}");
    }

    #[test]
    fn the_calls_that_last_are_said_the_longest_first() {
        let call = |work, flags, ms| Call { work, flags, items: 24, ms };
        let of = |calls: Vec<Call>| FirstBuilds { calls, ..FirstBuilds::default() }.to_string();
        let said = of(vec![call(Work::Bottom, 6, 0.1), call(Work::Top, 8, 1316.5), call(Work::Bottom, 1, 1400.7)]);
        assert!(said.contains("(2 of them took 20 ms or more; the longest: a bottom level of 24, flags 0x01, 1400.7 ms;"), "{said}");
        assert!(said.contains("; a top level of 24, flags 0x08, 1316.5 ms)"), "{said}");
        assert!(!said.contains("0x06"), "{said}");
        let quick = of(vec![call(Work::Copy, 1, 0.1), call(Work::Update, 1, 0.4)]);
        assert!(quick.contains("(0 of them took 20 ms or more; the longest: an update of a bottom level of 24, "), "{quick}");
        let many = of((0..40).map(|n| call(Work::Bottom, n, 30.0)).collect());
        assert_eq!(many.matches("a bottom level").count(), MOST_SAID, "{many}");
    }

    #[test]
    fn each_kind_of_flags_is_first_once() {
        let seen = AtomicU64::new(0);
        assert!([0, 1, 0x29, 0x3f].into_iter().all(|flags| first_of(&seen, flags)));
        assert!([0, 1, 0x29, 0x3f].into_iter().all(|flags| !first_of(&seen, flags)));
        assert!(first_of(&seen, 2));
    }

    #[test]
    fn a_grid_is_whole() {
        for shape in GRIDS {
            let grid = Grid::new(shape);
            assert_eq!(grid.triangles(), 2 * shape[0] * shape[1]);
            assert!(grid.points.len() <= usize::from(u16::MAX));
            assert!(grid.corners.iter().all(|&n| (n as usize) < grid.points.len()));
            assert!(grid.points.iter().flatten().all(|v| v.abs() <= 1.0));
        }
    }

    #[test]
    fn the_first_builds_reach_their_end_on_the_software_card() {
        const NAME: &str = "the_first_builds_reach_their_end_on_the_software_card";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        let made = play(&host.device);
        if query_rt_tier(&host.device) < D3D12_RAYTRACING_TIER_1_1.0 {
            return assert!(made.expect_err("no rays").contains("traces no rays"));
        }
        let made = made.expect("the builds");
        println!("{made}");
        let count = |work: Work| made.calls.iter().filter(|c| c.work == work).count();
        let [bottoms, tops] = flags_of_the_game();
        let with = |flag: u32| GRIDS.len() * bottoms.iter().filter(|&flags| flags & flag != 0).count();
        assert_eq!(count(Work::Bottom), GRIDS.len() * bottoms.len());
        assert_eq!(count(Work::Update), with(ALLOW_UPDATE));
        assert_eq!(count(Work::Compaction), with(ALLOW_COMPACTION));
        assert_eq!(count(Work::Copy), 2);
        assert_eq!(count(Work::Top), INSTANCES.len() * tops.len());
        assert_eq!(made.compacted.len(), with(ALLOW_COMPACTION));
        let again = play(&host.device).expect("a second time");
        assert_eq!(again.compacted, made.compacted);
        assert_eq!(host.log_messages(), None, "what Direct3D's own checks say");
    }
}
