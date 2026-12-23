// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::_rdtsc;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::AcqRel, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4};
use windows::core::{GUID, HRESULT, Interface};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

const CALLS: usize = 160;

#[repr(transparent)]
pub(super) struct Calls(pub(super) [*const (); CALLS]);

unsafe impl Sync for Calls {}

#[repr(C, align(64))]
struct Blank {
    calls: &'static Calls,
    held: AtomicU32,
}

pub(super) const fn blank() -> [*const (); CALLS] {
    let mut calls = [nothing as *const (); CALLS];
    calls[0] = Blank::query as *const ();
    calls[1] = Blank::add as *const ();
    calls[2] = Blank::release as *const ();
    calls
}

macro_rules! counting {
    ($($slot:literal $name:literal),* $(,)?) => {
        const NAMES: &[(usize, &str)] = &[$(($slot, $name)),*];

        static COUNTING: Calls = {
            let mut calls = blank();
            $(calls[$slot] = counted::<$slot> as *const ();)*
            Calls(calls)
        };
    };
}

counting! {
    12 "draws",
    13 "indexed draws",
    14 "dispatches",
    59 "indirect draws",
    79 "mesh draws",
    15 "copies of a buffer",
    25 "pipelines",
    26 "older barriers",
    80 "barriers",
    28 "heaps",
    29 "compute roots",
    30 "graphics roots",
    31 "compute tables",
    32 "graphics tables",
    35 "compute constants",
    36 "graphics constants",
    37 "compute blocks",
    38 "graphics blocks",
    39 "compute reads",
    40 "graphics reads",
    41 "compute writes",
    42 "graphics writes",
}

const VIEWS: [&str; 5] = ["buffer and texture views", "writable views", "constant views", "samplers", "views copied"];

static BLANK: Calls = Calls(blank());
static COPYING: Calls = {
    let mut calls = blank();
    calls[15] = copied_aside as *const ();
    Calls(calls)
};
static COPIED_ASIDE: AtomicU64 = AtomicU64::new(0);
static WORKED: Calls = Calls(slowly());
static DRIVER_TICKS: AtomicU64 = AtomicU64::new(0);
static VIEWS_ASKED: [AtomicU64; VIEWS.len()] = [const { AtomicU64::new(0) }; VIEWS.len()];
static COUNTED: [AtomicU64; CALLS] = [const { AtomicU64::new(0) }; CALLS];
static SHOWN: OnceLock<&'static Calls> = OnceLock::new();

extern "system" fn nothing() -> usize {
    0
}

const DRIVER_LINES: usize = 1 << 14;

const fn slowly() -> [*const (); CALLS] {
    let mut calls = blank();
    let mut slot = 3;
    while slot < CALLS {
        calls[slot] = worked as *const ();
        slot += 1;
    }
    calls
}

extern "system" fn worked() -> usize {
    thread_local! {
        static WRITTEN: RefCell<(Vec<[u64; 8]>, usize)> = RefCell::new((vec![[0; 8]; DRIVER_LINES], 0));
    }
    let _ = WRITTEN.try_with(|written| {
        let (lines, at) = &mut *written.borrow_mut();
        let from = unsafe { _rdtsc() };
        let mut mixed = from;
        loop {
            for _ in 0..6 {
                mixed = (mixed ^ mixed >> 29).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            }
            *at = (*at + 1) % DRIVER_LINES;
            lines[*at][0] = mixed;
            if unsafe { _rdtsc() } - from >= DRIVER_TICKS.load(Relaxed) {
                break;
            }
        }
    });
    0
}

extern "system" fn counted<const SLOT: usize>() -> usize {
    COUNTED[SLOT].fetch_add(1, Relaxed);
    0
}

extern "system" fn copied_aside() -> usize {
    COPIED_ASIDE.fetch_add(1, Relaxed);
    0
}

unsafe extern "system" fn viewed<const KIND: usize>() {
    VIEWS_ASKED[KIND].fetch_add(1, Relaxed);
}

unsafe extern "system" fn copied(_: *mut c_void, count: u32) {
    VIEWS_ASKED[VIEWS.len() - 1].fetch_add(count.into(), Relaxed);
}

unsafe extern "system" fn copied_from(_: *mut c_void, _: u32, _: *const c_void, _: *const u32, count: u32) {
    VIEWS_ASKED[VIEWS.len() - 1].fetch_add(count.into(), Relaxed);
}

pub(super) fn counts(frames: f64) -> String {
    let calls = NAMES.iter().map(|&(slot, name)| (name, &COUNTED[slot]));
    let aside = std::iter::once(("copies on the copy queues", &COPIED_ASIDE));
    let each = calls.chain(VIEWS.into_iter().zip(&VIEWS_ASKED)).chain(aside);
    each.map(|(name, count)| format!("{name} {:.0}", count.swap(0, Relaxed) as f64 / frames)).collect::<Vec<_>>().join(", ")
}

impl Blank {
    unsafe fn hand_out(out: *mut *mut c_void) -> HRESULT {
        unsafe { Blank::show(SHOWN.get_or_init(|| &BLANK), out) }
    }

    unsafe fn list(kind: D3D12_COMMAND_LIST_TYPE, out: *mut *mut c_void) -> HRESULT {
        let shown = *SHOWN.get_or_init(|| &BLANK);
        let aside = kind == D3D12_COMMAND_LIST_TYPE_COPY && std::ptr::eq(shown, &COUNTING);
        unsafe { Blank::show(if aside { &COPYING } else { shown }, out) }
    }

    unsafe fn show(calls: &'static Calls, out: *mut *mut c_void) -> HRESULT {
        if !out.is_null() {
            unsafe { out.write(Box::into_raw(Box::new(Blank { calls, held: AtomicU32::new(1) })).cast()) };
        }
        HRESULT(0)
    }

    unsafe extern "system" fn query(this: *mut c_void, _: *const GUID, out: *mut *mut c_void) -> HRESULT {
        unsafe {
            Blank::add(this);
            out.write(this);
        }
        HRESULT(0)
    }

    unsafe extern "system" fn add(this: *mut c_void) -> u32 {
        unsafe { &*this.cast::<Blank>() }.held.fetch_add(1, Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let left = unsafe { &*this.cast::<Blank>() }.held.fetch_sub(1, AcqRel) - 1;
        if left == 0 {
            let gone = unsafe { Box::from_raw(this.cast::<Blank>()) };
            debug_assert_eq!(gone.calls.0[1], Blank::add as *const ());
        }
        left
    }
}

const MAPPED: D3D12_HEAP_PROPERTIES = D3D12_HEAP_PROPERTIES {
    Type: D3D12_HEAP_TYPE_CUSTOM,
    CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE,
    MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
    CreationNodeMask: 0,
    VisibleNodeMask: 0,
};

type Committed = unsafe extern "system" fn(
    *mut c_void,
    *const D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_FLAGS,
    *const D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_STATES,
    *const D3D12_CLEAR_VALUE,
    *const GUID,
    *mut *mut c_void,
) -> HRESULT;
type CommittedAsBarriers = unsafe extern "system" fn(
    *mut c_void,
    *const D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_FLAGS,
    *const D3D12_RESOURCE_DESC1,
    D3D12_BARRIER_LAYOUT,
    *const D3D12_CLEAR_VALUE,
    *mut c_void,
    u32,
    *const DXGI_FORMAT,
    *const GUID,
    *mut *mut c_void,
) -> HRESULT;
type Properties =
    unsafe extern "system" fn(*mut c_void, *mut D3D12_HEAP_PROPERTIES, u32, D3D12_HEAP_TYPE) -> *mut D3D12_HEAP_PROPERTIES;

type Root = unsafe extern "system" fn(*mut c_void, u32, *const c_void, usize, *const GUID, *mut *mut c_void) -> HRESULT;

type Signal = unsafe extern "system" fn(*mut c_void, *mut c_void, u64) -> HRESULT;

static BEHIND: AtomicUsize = AtomicUsize::new(0);
static LATE: Mutex<VecDeque<(ID3D12Fence, u64)>> = Mutex::new(VecDeque::new());
static SIGNAL: OnceLock<Signal> = OnceLock::new();
static ROOT: OnceLock<Root> = OnceLock::new();
static ROOTS: Mutex<Option<HashMap<usize, usize>>> = Mutex::new(None);
static COMMITTED: OnceLock<Committed> = OnceLock::new();
static COMMITTED_AS_BARRIERS: OnceLock<CommittedAsBarriers> = OnceLock::new();
static PROPERTIES: OnceLock<Properties> = OnceLock::new();
static HEAP: OnceLock<unsafe extern "system" fn(*mut c_void, *const D3D12_HEAP_DESC, *const GUID, *mut *mut c_void) -> HRESULT> =
    OnceLock::new();
static FEATURE: OnceLock<unsafe extern "system" fn(*mut c_void, D3D12_FEATURE, *mut c_void, u32) -> HRESULT> = OnceLock::new();

unsafe extern "system" fn allocator(_: *mut c_void, _: D3D12_COMMAND_LIST_TYPE, _: *const GUID, out: *mut *mut c_void) -> HRESULT {
    unsafe { Blank::hand_out(out) }
}

unsafe extern "system" fn list(
    _: *mut c_void,
    _: u32,
    kind: D3D12_COMMAND_LIST_TYPE,
    _: *mut c_void,
    _: *mut c_void,
    _: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { Blank::list(kind, out) }
}

unsafe extern "system" fn closed_list(
    _: *mut c_void,
    _: u32,
    kind: D3D12_COMMAND_LIST_TYPE,
    _: D3D12_COMMAND_LIST_FLAGS,
    _: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { Blank::list(kind, out) }
}

unsafe extern "system" fn root(
    this: *mut c_void,
    nodes: u32,
    blob: *const c_void,
    len: usize,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    let mut real = std::ptr::null_mut();
    unsafe {
        let made = ROOT.get().expect("the device's own call")(this, nodes, blob, len, iid, &mut real);
        assert!(made.is_ok(), "a root signature the device refuses: {made:?}");
        let mut roots = ROOTS.lock().unwrap();
        let shown = roots.get_or_insert_with(HashMap::new).entry(real as usize).or_insert_with(|| {
            let mut blank = std::ptr::null_mut();
            let _ = Blank::hand_out(&mut blank);
            blank as usize
        });
        Blank::add(*shown as *mut c_void);
        out.write(*shown as *mut c_void);
    }
    HRESULT(0)
}

pub(super) fn roots() -> usize {
    ROOTS.lock().unwrap().as_ref().map_or(0, HashMap::len)
}

unsafe extern "system" fn graphics(
    _: *mut c_void,
    _: *const D3D12_GRAPHICS_PIPELINE_STATE_DESC,
    _: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { Blank::hand_out(out) }
}

unsafe extern "system" fn compute(
    _: *mut c_void,
    _: *const D3D12_COMPUTE_PIPELINE_STATE_DESC,
    _: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { Blank::hand_out(out) }
}

unsafe extern "system" fn stream(
    _: *mut c_void,
    _: *const D3D12_PIPELINE_STATE_STREAM_DESC,
    _: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { Blank::hand_out(out) }
}

unsafe extern "system" fn run(this: *mut c_void, count: u32, lists: *const *mut c_void) {
    if std::ptr::eq(*SHOWN.get().expect("the lists' calls"), &super::heard::HEARD) {
        super::heard::ran(this, unsafe { std::slice::from_raw_parts(lists, count as usize) });
    }
}

unsafe extern "system" fn signal(this: *mut c_void, fence: *mut c_void, value: u64) -> HRESULT {
    let queue = unsafe { ID3D12CommandQueue::from_raw_borrowed(&this) }.expect("a queue");
    if BEHIND.load(Relaxed) == 0 || unsafe { queue.GetDesc() }.Type != D3D12_COMMAND_LIST_TYPE_DIRECT {
        return unsafe { SIGNAL.get().expect("the queue's own call")(this, fence, value) };
    }
    let fence = unsafe { ID3D12Fence::from_raw_borrowed(&fence) }.expect("a fence").clone();
    LATE.lock().unwrap().push_back((fence, value));
    finished(BEHIND.load(Relaxed));
    HRESULT(0)
}

fn finished(behind: usize) {
    let mut late = LATE.lock().unwrap();
    while late.len() > behind {
        let (fence, value) = late.pop_front().expect("a signal");
        unsafe { fence.Signal(value) }.expect("the fence");
    }
}

pub(super) fn stays_behind(submissions: usize) {
    BEHIND.store(submissions, Relaxed);
    finished(submissions);
}

unsafe extern "system" fn heap(
    this: *mut c_void,
    desc: *const D3D12_HEAP_DESC,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    let real = HEAP.get().expect("the device's own call");
    let mut desc = unsafe { desc.read() };
    if desc.Properties.Type == D3D12_HEAP_TYPE_GPU_UPLOAD {
        desc.Properties = MAPPED;
    }
    unsafe { real(this, &desc, iid, out) }
}

unsafe extern "system" fn committed(
    this: *mut c_void,
    heap: *const D3D12_HEAP_PROPERTIES,
    flags: D3D12_HEAP_FLAGS,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
    clear: *const D3D12_CLEAR_VALUE,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    let real = COMMITTED.get().expect("the device's own call");
    unsafe {
        let mapped = (*heap).Type == D3D12_HEAP_TYPE_GPU_UPLOAD;
        real(this, if mapped { &MAPPED } else { heap }, flags, desc, state, clear, iid, out)
    }
}

unsafe extern "system" fn committed_as_barriers(
    this: *mut c_void,
    heap: *const D3D12_HEAP_PROPERTIES,
    flags: D3D12_HEAP_FLAGS,
    desc: *const D3D12_RESOURCE_DESC1,
    layout: D3D12_BARRIER_LAYOUT,
    clear: *const D3D12_CLEAR_VALUE,
    session: *mut c_void,
    count: u32,
    formats: *const DXGI_FORMAT,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    let real = COMMITTED_AS_BARRIERS.get().expect("the device's own call");
    unsafe {
        let mapped = (*heap).Type == D3D12_HEAP_TYPE_GPU_UPLOAD;
        real(this, if mapped { &MAPPED } else { heap }, flags, desc, layout, clear, session, count, formats, iid, out)
    }
}

unsafe extern "system" fn properties(
    this: *mut c_void,
    out: *mut D3D12_HEAP_PROPERTIES,
    node: u32,
    kind: D3D12_HEAP_TYPE,
) -> *mut D3D12_HEAP_PROPERTIES {
    unsafe {
        if kind == D3D12_HEAP_TYPE_GPU_UPLOAD {
            out.write(D3D12_HEAP_PROPERTIES { MemoryPoolPreference: D3D12_MEMORY_POOL_L1, ..MAPPED });
            out
        } else {
            PROPERTIES.get().expect("the device's own call")(this, out, node, kind)
        }
    }
}

unsafe extern "system" fn feature(this: *mut c_void, what: D3D12_FEATURE, data: *mut c_void, size: u32) -> HRESULT {
    let real = FEATURE.get().expect("the device's own call");
    let answer = unsafe { real(this, what, data, size) };
    if what == D3D12_FEATURE_D3D12_OPTIONS16 && size as usize == size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS16>() {
        unsafe { (*data.cast::<D3D12_FEATURE_DATA_D3D12_OPTIONS16>()).GPUUploadHeapSupported = true.into() };
        return HRESULT(0);
    }
    answer
}

pub(super) unsafe fn change<T>(object: *mut c_void, with: impl FnOnce(&mut T)) {
    unsafe {
        let calls = *object.cast::<*mut T>();
        let mut was = 0;
        assert_ne!(VirtualProtect(calls.cast(), size_of::<T>(), PAGE_READWRITE, &mut was), 0);
        with(&mut *calls);
        assert_ne!(VirtualProtect(calls.cast(), size_of::<T>(), was, &mut was), 0);
    }
}

pub(super) fn empty(counting: bool) {
    let nanos = super::number("COROQ_TEST_CITY_DRIVER", 0) as f64;
    DRIVER_TICKS.store((nanos * super::record::cycles_per_ms() / 1e6) as u64, Relaxed);
    empty_of(if counting { &COUNTING } else if nanos > 0.0 { &WORKED } else { &BLANK }, counting);
}

pub(super) fn empty_of(shown: &'static Calls, counting: bool) {
    assert!(SHOWN.set(shown).is_ok());
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
        let device = device.expect("a device");
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
            .expect("a queue");
        change::<ID3D12Device_Vtbl>(device.as_raw(), |calls| {
            assert!(HEAP.set(calls.CreateHeap).is_ok() && FEATURE.set(calls.CheckFeatureSupport).is_ok());
            assert!(ROOT.set(calls.CreateRootSignature).is_ok());
            assert!(COMMITTED.set(std::mem::transmute::<*const (), Committed>(calls.CreateCommittedResource as *const ())).is_ok());
            assert!(
                PROPERTIES.set(std::mem::transmute::<*const (), Properties>(calls.GetCustomHeapProperties as *const ())).is_ok()
            );
            calls.CreateCommandAllocator = allocator;
            calls.CreateCommandList = list;
            calls.CreateRootSignature = root;
            calls.CreateGraphicsPipelineState = graphics;
            calls.CreateComputePipelineState = compute;
            calls.CreateHeap = heap;
            calls.CheckFeatureSupport = feature;
            calls.CreateCommittedResource = std::mem::transmute::<*const (), _>(committed as *const ());
            let view = |counts: *const ()| if counting { counts } else { nothing as *const () };
            calls.CreateShaderResourceView = std::mem::transmute::<*const (), _>(view(viewed::<0> as *const ()));
            calls.CreateUnorderedAccessView = std::mem::transmute::<*const (), _>(view(viewed::<1> as *const ()));
            calls.CreateConstantBufferView = std::mem::transmute::<*const (), _>(view(viewed::<2> as *const ()));
            calls.CreateSampler = std::mem::transmute::<*const (), _>(view(viewed::<3> as *const ()));
            calls.CopyDescriptorsSimple = std::mem::transmute::<*const (), _>(view(copied as *const ()));
            calls.CopyDescriptors = std::mem::transmute::<*const (), _>(view(copied_from as *const ()));
            calls.GetCustomHeapProperties = std::mem::transmute::<*const (), _>(properties as *const ());
        });
        let newer: ID3D12Device2 = device.cast().expect("a device that takes a pipeline as a stream");
        change::<ID3D12Device2_Vtbl>(newer.as_raw(), |calls| calls.CreatePipelineState = stream);
        let newer: ID3D12Device4 = device.cast().expect("a device that makes closed lists");
        change::<ID3D12Device4_Vtbl>(newer.as_raw(), |calls| calls.CreateCommandList1 = closed_list);
        if let Ok(newest) = device.cast::<ID3D12Device10>() {
            change::<ID3D12Device10_Vtbl>(newest.as_raw(), |calls| {
                let real = std::mem::transmute::<*const (), CommittedAsBarriers>(calls.CreateCommittedResource3 as *const ());
                assert!(COMMITTED_AS_BARRIERS.set(real).is_ok());
                calls.CreateCommittedResource3 = std::mem::transmute::<*const (), _>(committed_as_barriers as *const ());
            });
        }
        change::<ID3D12CommandQueue_Vtbl>(queue.as_raw(), |calls| {
            assert!(SIGNAL.set(calls.Signal).is_ok());
            calls.ExecuteCommandLists = run;
            calls.Signal = signal;
        });
        std::mem::forget(device);
    }
}
