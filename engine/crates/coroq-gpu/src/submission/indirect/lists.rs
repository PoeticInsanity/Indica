// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;

use crate::diag::turns::Turns;
use crate::host::compute_queue::first_bind;
use crate::host::{HostList, host, root_param_constants, root_param_descriptor};
use crate::memory::host_pools::Pool;
use crate::pipeline::translator;
use crate::submission::barriers::{
    ACCESS_COPY_DEST, ACCESS_INDEX_BUFFER, ACCESS_INDIRECT_ARGUMENT, ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS,
    GlobalBarrier, SYNC_COMPUTE_SHADING, SYNC_COPY, SYNC_EXECUTE_INDIRECT, SYNC_INDEX_INPUT, record_global, stages,
};
use crate::submission::draw::find_signature;

pub(crate) mod how {
    pub(crate) const FLOATS: u32 = 0x409;
    pub(crate) const NUMBERS: u32 = 0x105;
    pub(crate) const NAMES_AS_NUMBERS: u32 = 1;
    pub(crate) const NAMES_AS_FLOATS: u32 = 2;
    pub(crate) const NAMES_IN_THE_HEAP: u32 = 4;
    pub(crate) const BELOW_ZERO_TOO: u32 = 8;
    pub(crate) const WRAPS: u32 = 16;
    pub(crate) const LIST_IN_CONSTANTS: u32 = 32;
    pub(crate) const TOLD: u32 = 256;
}

pub(crate) const INDEXED: u32 = 1;
pub(crate) const INDEXED_STRIDE: u32 = 20;
pub(crate) const AT_ONCE: u32 = 256;
pub(crate) const LONG: u32 = 1024;
pub(crate) const LONG_SWITCH: &str = "COROQ_TRIANGLE_LISTS_LONG";
const DISPATCH: u32 = 2;
const DISPATCH_STRIDE: u32 = 12;
const REACH: u64 = 256 << 20;
pub(crate) const ROOM_BYTES: u64 = 4 * 384;
const LIST_BYTES: u64 = 64 << 20;
const WORDS_OF_A_DRAW: u64 = 12;
const WORDS: usize = 5;
pub(crate) const ROOMS: u64 = LIST_BYTES / ROOM_BYTES - 1;
pub(crate) const ROOM_SWITCH: &str = "COROQ_TRIANGLE_LISTS_ROOM";
const PASSES: [[&[u8]; 2]; 2] = [
    [include_bytes!("lists/place.dxil"), include_bytes!("lists/write.dxil")],
    [include_bytes!("lists/place_long.dxil"), include_bytes!("lists/write_long.dxil")],
];

const BEFORE: GlobalBarrier = GlobalBarrier {
    sync: [
        SYNC_COMPUTE_SHADING | SYNC_COPY | SYNC_EXECUTE_INDIRECT | SYNC_INDEX_INPUT,
        SYNC_COMPUTE_SHADING,
    ],
    access: [
        ACCESS_UNORDERED_ACCESS | ACCESS_COPY_DEST | ACCESS_INDIRECT_ARGUMENT | ACCESS_INDEX_BUFFER,
        ACCESS_UNORDERED_ACCESS | ACCESS_SHADER_RESOURCE,
    ],
};
const BETWEEN: GlobalBarrier = GlobalBarrier {
    sync: [SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING | SYNC_EXECUTE_INDIRECT],
    access: [ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS | ACCESS_INDIRECT_ARGUMENT],
};
const AFTER: GlobalBarrier = GlobalBarrier {
    sync: [SYNC_COMPUTE_SHADING, SYNC_EXECUTE_INDIRECT | SYNC_INDEX_INPUT],
    access: [ACCESS_UNORDERED_ACCESS, ACCESS_INDIRECT_ARGUMENT | ACCESS_INDEX_BUFFER],
};

pub(crate) static TAKEN: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static LONG_TURNS: Turns = Turns::of(LONG_SWITCH);
static STOPPED: AtomicBool = AtomicBool::new(false);
static LINE: AtomicU32 = AtomicU32::new(0);
static SERIES: Counted = Counted::new();

struct Card {
    root: ID3D12RootSignature,
    passes: [ID3D12PipelineState; 2],
    long: Option<[ID3D12PipelineState; 2]>,
    list: ID3D12Resource,
    held: ID3D12Resource,
    told: ID3D12Resource,
    words: usize,
}

fn root_signature(device: &ID3D12Device) -> windows::core::Result<ID3D12RootSignature> {
    let of = [D3D12_ROOT_PARAMETER_TYPE_SRV, D3D12_ROOT_PARAMETER_TYPE_UAV];
    let views = [(0, 3), (1, 5)].into_iter().flat_map(|(kind, n)| (0..n).map(move |register| root_param_descriptor(of[kind], register)));
    let params: Vec<_> = std::iter::once(root_param_constants(0, WORDS as u32)).chain(views).collect();
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: params.len() as u32,
        pParameters: params.as_ptr(),
        Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED,
        ..Default::default()
    };
    unsafe {
        let mut blob: Option<ID3DBlob> = None;
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
        let blob = blob.ok_or_else(windows::core::Error::empty)?;
        device.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()))
    }
}

fn pipeline(device: &ID3D12Device, root: &ID3D12RootSignature, code: &[u8]) -> windows::core::Result<ID3D12PipelineState> {
    let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: unsafe { std::mem::transmute_copy(root) },
        CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
        ..Default::default()
    };
    unsafe { device.CreateComputePipelineState(&desc) }.map(first_bind::born)
}

pub(crate) fn rooms() -> u64 {
    static GIVEN: OnceLock<u64> = OnceLock::new();
    *GIVEN.get_or_init(|| given(std::env::var(ROOM_SWITCH).ok().as_deref()))
}

fn given(value: Option<&str>) -> u64 {
    value.and_then(|value| value.trim().parse().ok()).map_or(ROOMS, |groups: u64| groups.min(ROOMS))
}

fn asks_for_long() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| LONG_TURNS.takes_turns() || std::env::var(LONG_SWITCH).map_or(true, |v| v.trim() != "0"))
}

impl Card {
    fn passes(&self, long: bool) -> (u32, &[ID3D12PipelineState; 2]) {
        match &self.long {
            Some(passes) if long && LONG_TURNS.on() => (LONG, passes),
            _ => (AT_ONCE, &self.passes),
        }
    }
}

const fn bytes_of(draws: u32) -> [u64; 3] {
    let draws = draws as u64;
    [draws * INDEXED_STRIDE as u64, 4 * (4 + draws * (1 + WORDS_OF_A_DRAW)), 16 * (1 + 2 * draws)]
}

fn made() -> Result<Card, String> {
    if rooms() == 0 {
        return Err(format!("no room for them ({ROOM_SWITCH}=0)"));
    }
    let host = host().ok_or("no device")?;
    let device = &host.device;
    let refused = |what: &str, e: windows::core::Error| format!("{what}: {e}");
    let root = root_signature(device).map_err(|e| refused("the root signature", e))?;
    let passes = |[place, write]: [&[u8]; 2]| {
        let place = pipeline(device, &root, place).map_err(|e| refused("the pass that places the draws", e))?;
        Ok::<_, String>([place, pipeline(device, &root, write).map_err(|e| refused("the pass that writes the lists", e))?])
    };
    let [short, long] = PASSES;
    let long = match asks_for_long().then(|| passes(long)) {
        Some(Err(error)) => {
            tracing::warn!(%error, "triangle lists: a series stays at {AT_ONCE} draws ({LONG_SWITCH})");
            None
        }
        made => made.and_then(Result::ok),
    };
    let passes = passes(short)?;
    let list = host.uav_buffer(Pool::Bind, LIST_BYTES).ok_or("no memory for the lists")?;
    let held = host.uav_buffer(Pool::Bind, 256).ok_or("no memory for what the lists take")?;
    let (told, words) = host.shared_buffer(Pool::Bind, 256).ok_or("no memory for what the passes tell")?;
    unsafe { words.cast::<[u32; 8]>().write_volatile([0; 8]) };
    Ok(Card { root, passes, long, list, held, told, words: words as usize })
}

static CARD: OnceLock<Option<Card>> = OnceLock::new();

pub(crate) fn opened() -> bool {
    CARD.get().is_some()
}

fn card() -> Option<&'static Card> {
    let made = || made().inspect_err(|error| tracing::warn!(%error, "triangle lists: none, every draw stays as it is")).ok();
    CARD.get_or_init(made).as_ref()
}

pub(crate) fn told() -> Option<[u32; 4]> {
    card().map(|card| unsafe { (card.words as *const [u32; 4]).read_volatile() })
}

pub(crate) fn most_since_the_last_line() -> [u64; 2] {
    let series = SERIES.most.swap(0, Relaxed);
    let Some(card) = card() else { return [0, series] };
    let line = LINE.load(Relaxed);
    let of = |line: u32| unsafe { (card.words as *mut u32).add(4 + (line & 3) as usize) };
    let groups = unsafe { of(line).read_volatile() };
    unsafe { of(line.wrapping_add(1)).write_volatile(0) };
    LINE.store(line.wrapping_add(1), Relaxed);
    [groups.into(), series]
}

struct Counted {
    images: [AtomicU64; 4],
    most: AtomicU64,
}

impl Counted {
    const fn new() -> Counted {
        Counted { images: [const { AtomicU64::new(0) }; 4], most: AtomicU64::new(0) }
    }

    fn one_in(&self, frame: u64) {
        let more = |n: u64| Some(if n >> 16 == frame { n + 1 } else { frame << 16 | 1 });
        let before = self.images[frame as usize & 3].fetch_update(Relaxed, Relaxed, more);
        let now = before.ok().and_then(more).unwrap_or(0) & 0xffff;
        self.most.fetch_max(now, Relaxed);
    }
}

pub(crate) fn runs() -> bool {
    if STOPPED.load(Relaxed) {
        return false;
    }
    let Some([most, unlisted, wrong, _]) = told() else { return false };
    if wrong != 0 && !STOPPED.swap(true, Relaxed) {
        tracing::warn!(
            most,
            unlisted,
            wrong,
            rooms = rooms(),
            "triangle lists: they stop and every draw is as before: a record asked for more than 65,535 groups, or for groups in \
             more than one direction"
        );
    }
    wrong == 0
}

#[cfg(test)]
pub(crate) fn at_once() -> u32 {
    card().expect("the lists").passes(true).0
}

#[cfg(test)]
pub(crate) fn written() -> &'static ID3D12Resource {
    &card().expect("the lists").list
}

pub(crate) fn index_view() -> Option<D3D12_INDEX_BUFFER_VIEW> {
    let card = card()?;
    Some(D3D12_INDEX_BUFFER_VIEW {
        BufferLocation: unsafe { card.list.GetGPUVirtualAddress() },
        SizeInBytes: LIST_BYTES as u32,
        Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_UINT,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) word: u32,
    pub(crate) lists: u32,
    pub(crate) mesh: u32,
    pub(crate) names: u32,
    pub(crate) words: u32,
    pub(crate) list: u32,
    pub(crate) how: u32,
}

struct Series {
    source: u64,
    heap: usize,
    asked: usize,
    draws: ID3D12Resource,
    at: u64,
    used: u32,
    most: u32,
}

static LAST: Mutex<Option<(ID3D12Resource, u64)>> = Mutex::new(None);

#[derive(Clone, Copy)]
pub(crate) enum Groups<'a> {
    Written(&'a ID3D12Resource, u64),
    Told(u32),
}

impl Groups<'_> {
    fn source(self) -> Option<u64> {
        match self {
            Groups::Written(from, at) => Some(near(from, at).0),
            Groups::Told(_) => None,
        }
    }

    pub(crate) fn can_open(self) -> bool {
        matches!(self, Groups::Written(..)) || LAST.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }
}

impl Series {
    fn takes(&self, source: Option<u64>, heap: usize) -> bool {
        source.is_none_or(|source| self.source == source) && self.heap == heap && self.used < self.most
    }
}

fn records_of(list: &HostList, groups: Groups) -> Option<u64> {
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let Groups::Written(from, at) = groups else {
        let (from, source) = last.as_ref()?;
        list.keep(from);
        return Some(*source);
    };
    let source = near(from, at).0;
    if last.as_ref().is_none_or(|last| last.1 != source || last.0 != *from) {
        *last = Some((from.clone(), source));
    }
    Some(source)
}

#[derive(Default)]
pub(crate) struct Lists {
    open: AtomicBool,
    held: Mutex<Vec<Series>>,
}

impl Lists {
    #[inline]
    pub(crate) fn is_open(&self) -> bool {
        self.open.load(Relaxed)
    }

    #[inline]
    pub(crate) fn after(&self, work: u32) {
        if self.is_open() && work & !(stages::DRAWN | stages::INDIRECT) != 0 {
            self.close();
        }
    }

    pub(crate) fn close(&self) {
        self.open.store(false, Relaxed);
    }

    pub(crate) fn forget(&self) {
        self.close();
        self.held().clear();
    }

    fn held(&self) -> MutexGuard<'_, Vec<Series>> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn near(from: &ID3D12Resource, at: u64) -> (u64, u64) {
    let near = at % REACH;
    (unsafe { from.GetGPUVirtualAddress() } + (at - near), near)
}

pub(crate) fn takes(list: &HostList, groups: Groups, heap: usize) -> bool {
    let lists = &list.list.notes().lists;
    let source = groups.source();
    lists.is_open() && lists.held().iter().any(|s| s.takes(source, heap))
}

pub(crate) fn opens(
    list: &HostList,
    groups: Groups,
    (heap, shifts): (usize, u64),
    long: bool,
) -> Option<()> {
    let card = card()?;
    let source = records_of(list, groups)?;
    let signature = find_signature(DISPATCH, DISPATCH_STRIDE)?;
    let (most, [place, write]) = card.passes(long);
    let [draws_bytes, work_bytes, asked_bytes] = bytes_of(most);
    let (asked, table) = list.scratch(asked_bytes)?;
    unsafe { table.cast::<[u32; 4]>().write([0; 4]) };
    let (draws, at_draws) = list.indirect_slot((draws_bytes + work_bytes).next_multiple_of(256))?;
    let (list_at, held, told) =
        unsafe { (card.list.GetGPUVirtualAddress(), card.held.GetGPUVirtualAddress(), card.told.GetGPUVirtualAddress()) };
    let to = unsafe { draws.GetGPUVirtualAddress() } + at_draws;
    let translator = translator::chosen();
    let lists = &list.list.notes().lists;
    let anew = !lists.is_open();
    let words: [u32; WORDS] = [
        rooms() as u32,
        translator.heap_view_slot(),
        translator.view_heap_limit(),
        u32::from(anew),
        LINE.load(Relaxed),
    ];
    let (root, place, write, records) = (card.root.clone(), place.clone(), write.clone(), draws.clone());
    crate::diag::card_time::lists_of_triangles(list);
    if anew {
        lists.held().clear();
    }
    list.list.notes().next_call(stages::DISPATCHED);
    list.list.call(move |l| unsafe {
        record_global(l, BEFORE);
        l.SetComputeRootSignature(&root);
        first_bind::set(l, &place);
        l.SetComputeRoot32BitConstants(0, WORDS as u32, words.as_ptr().cast(), 0);
        for (param, view) in [(1, source), (2, asked), (3, shifts)] {
            l.SetComputeRootShaderResourceView(param, view);
        }
        for (param, view) in [(4, to), (5, to + draws_bytes), (6, list_at), (7, held), (8, told)] {
            l.SetComputeRootUnorderedAccessView(param, view);
        }
        l.Dispatch(1, 1, 1);
        record_global(l, BETWEEN);
        first_bind::set(l, &write);
        l.ExecuteIndirect(signature, 1, &records, at_draws + draws_bytes, None, 0);
        record_global(l, AFTER);
    });
    lists.held().push(Series { source, heap, asked: table as usize, draws, at: at_draws, used: 0, most });
    lists.open.store(true, Relaxed);
    TAKEN[1].fetch_add(1, Relaxed);
    TAKEN[2].fetch_add(u64::from(most == LONG), Relaxed);
    SERIES.one_in(crate::submission::frame::current());
    Some(())
}

pub(crate) fn asks(list: &HostList, groups: Groups, heap: usize, asked: Asked) -> Option<(ID3D12Resource, u64)> {
    let (first, told) = match groups {
        Groups::Written(from, at) => ((near(from, at).1 / 4) as u32, 0),
        Groups::Told(groups) => (groups, how::TOLD),
    };
    let all = &list.list.notes().lists;
    if !all.is_open() {
        return None;
    }
    let mut held = all.held();
    let series = held.iter_mut().find(|s| s.takes(groups.source(), heap))?;
    let table = series.asked as *mut [u32; 4];
    let n = series.used as usize;
    let Asked { word, lists, mesh, names, words, list, how } = asked;
    unsafe {
        table.add(1 + 2 * n).write([first, word, lists, mesh]);
        table.add(2 + 2 * n).write([names, words, list, how | told]);
    }
    series.used += 1;
    unsafe { table.cast::<u32>().write(series.used) };
    TAKEN[0].fetch_add(1, Relaxed);
    Some((series.draws.clone(), series.at + n as u64 * u64::from(INDEXED_STRIDE)))
}

#[cfg(test)]
mod tests;
