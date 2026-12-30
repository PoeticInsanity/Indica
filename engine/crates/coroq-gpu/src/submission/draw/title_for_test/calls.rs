// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{E_NOINTERFACE, E_NOTIMPL, S_OK};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, IUnknown_Vtbl, Interface, PCWSTR};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

#[derive(Clone, Debug, PartialEq)]
pub(in crate::submission::draw) enum Call {
    Heaps(Vec<usize>),
    Root(bool, usize),
    Pipeline(usize),
    View(bool, &'static str, u32, u64),
    Words(bool, u32, u32, Vec<u32>),
    Ran(&'static str, [u64; 6]),
    Order(Vec<[u32; 4]>),
    Closed,
}

static MADE: Mutex<Option<HashMap<usize, Vec<Call>>>> = Mutex::new(None);
static REAL: OnceLock<Vec<(usize, ID3D12GraphicsCommandList_Vtbl)>> = OnceLock::new();
static QUIET: AtomicBool = AtomicBool::new(false);
static TURNED: Mutex<Vec<(usize, [u64; 3])>> = Mutex::new(Vec::new());

pub(in crate::submission::draw) fn note_nothing() {
    QUIET.store(true, Relaxed);
}

fn note(this: *mut c_void, call: Call) {
    if QUIET.load(Relaxed) {
        return;
    }
    MADE.lock().unwrap().get_or_insert_default().entry(this as usize).or_default().push(call);
}

pub(in crate::submission::draw) fn taken() -> HashMap<usize, Vec<Call>> {
    MADE.lock().unwrap().take().unwrap_or_default()
}

pub(in crate::submission::draw) fn taken_of(list: usize) -> Vec<Call> {
    MADE.lock().unwrap().as_mut().and_then(|made| made.remove(&list)).unwrap_or_default()
}

macro_rules! views {
    ($($name:ident $compute:literal $kind:literal;)*) => {$(
        unsafe extern "system" fn $name(this: *mut c_void, param: u32, value: u64) {
            note(this, Call::View($compute, $kind, param, value));
        }
    )*};
}

views! {
    compute_constants_at true "constants";
    graphics_constants_at false "constants";
    compute_read true "read";
    graphics_read false "read";
    compute_write true "write";
    graphics_write false "write";
}

unsafe extern "system" fn compute_table(this: *mut c_void, param: u32, table: D3D12_GPU_DESCRIPTOR_HANDLE) {
    note(this, Call::View(true, "table", param, table.ptr));
}

unsafe extern "system" fn graphics_table(this: *mut c_void, param: u32, table: D3D12_GPU_DESCRIPTOR_HANDLE) {
    note(this, Call::View(false, "table", param, table.ptr));
}

unsafe fn words(count: u32, values: *const c_void) -> Vec<u32> {
    unsafe { std::slice::from_raw_parts(values.cast::<u32>(), count as usize) }.to_vec()
}

unsafe extern "system" fn compute_words(this: *mut c_void, param: u32, count: u32, values: *const c_void, at: u32) {
    note(this, Call::Words(true, param, at, unsafe { words(count, values) }));
}

unsafe extern "system" fn graphics_words(this: *mut c_void, param: u32, count: u32, values: *const c_void, at: u32) {
    note(this, Call::Words(false, param, at, unsafe { words(count, values) }));
}

unsafe extern "system" fn compute_word(this: *mut c_void, param: u32, value: u32, at: u32) {
    note(this, Call::Words(true, param, at, vec![value]));
}

unsafe extern "system" fn graphics_word(this: *mut c_void, param: u32, value: u32, at: u32) {
    note(this, Call::Words(false, param, at, vec![value]));
}

unsafe extern "system" fn compute_root(this: *mut c_void, root: *mut c_void) {
    note(this, Call::Root(true, root as usize));
}

unsafe extern "system" fn graphics_root(this: *mut c_void, root: *mut c_void) {
    note(this, Call::Root(false, root as usize));
}

unsafe extern "system" fn pipeline(this: *mut c_void, pso: *mut c_void) {
    note(this, Call::Pipeline(pso as usize));
}

unsafe extern "system" fn heaps(this: *mut c_void, count: u32, heaps: *const *mut c_void) {
    let heaps = unsafe { std::slice::from_raw_parts(heaps, count as usize) };
    note(this, Call::Heaps(heaps.iter().map(|heap| *heap as usize).collect()));
}

unsafe extern "system" fn draw(this: *mut c_void, count: u32, instances: u32, first: u32, first_instance: u32) {
    note(this, Call::Ran("draw", [count, instances, first, first_instance, 0, 0].map(u64::from)));
}

unsafe extern "system" fn dispatch(this: *mut c_void, x: u32, y: u32, z: u32) {
    note(this, Call::Ran("dispatch", [x, y, z, 0, 0, 0].map(u64::from)));
}

unsafe extern "system" fn copy(this: *mut c_void, to: *mut c_void, at: u64, from: *mut c_void, first: u64, bytes: u64) {
    note(this, Call::Ran("copy", [to as u64, at, from as u64, first, bytes, 0]));
}

unsafe extern "system" fn copy_texture(
    this: *mut c_void,
    to: *const D3D12_TEXTURE_COPY_LOCATION,
    x: u32,
    y: u32,
    _: u32,
    from: *const D3D12_TEXTURE_COPY_LOCATION,
    _: *const D3D12_BOX,
) {
    let of = |place: *const D3D12_TEXTURE_COPY_LOCATION| {
        let place = unsafe { &*place };
        let whole = place.Type == D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        let part = if whole { unsafe { place.Anonymous.SubresourceIndex } } else { u32::MAX };
        [place.pResource.as_ref().map_or(0, |texture| texture.as_raw() as u64), part.into()]
    };
    let ([to, part], [from, of_part]) = (of(to), of(from));
    note(this, Call::Ran("copy of a texture", [to, part, from, of_part, x.into(), y.into()]));
}

unsafe extern "system" fn indirect(
    this: *mut c_void,
    signature: *mut c_void,
    most: u32,
    records: *mut c_void,
    at: u64,
    count: *mut c_void,
    count_at: u64,
) {
    if !QUIET.load(Relaxed) {
        let [records, count] = [records, count].map(super::ledger::number);
        note(this, Call::Ran("indirect", [signature as u64, most.into(), records, at, count, count_at]));
    }
}

unsafe extern "system" fn order(this: *mut c_void, count: u32, groups: *const D3D12_BARRIER_GROUP) {
    let groups = unsafe { std::slice::from_raw_parts(groups, count as usize) };
    let globals = groups.iter().filter(|group| group.Type == D3D12_BARRIER_TYPE_GLOBAL).flat_map(|group| unsafe {
        std::slice::from_raw_parts(group.Anonymous.pGlobalBarriers, group.NumBarriers as usize)
    });
    let orders = globals.map(|b| [b.SyncBefore.0, b.SyncAfter.0, b.AccessBefore.0, b.AccessAfter.0].map(|bits| bits as u32));
    note(this, Call::Order(orders.collect()));
    let textures = groups.iter().filter(|group| group.Type == D3D12_BARRIER_TYPE_TEXTURE).flat_map(|group| unsafe {
        std::slice::from_raw_parts(group.Anonymous.pTextureBarriers, group.NumBarriers as usize)
    });
    let named = |b: &D3D12_TEXTURE_BARRIER| b.pResource.as_ref().map_or(0, |texture| texture.as_raw() as u64);
    let turned = textures.map(|b| (this as usize, [named(b), b.LayoutBefore.0 as u64, b.LayoutAfter.0 as u64]));
    TURNED.lock().unwrap().extend(turned);
}

pub(in crate::submission::draw) fn turned_in(list: usize) -> Vec<[u64; 3]> {
    let mut turned = TURNED.lock().unwrap();
    let (its, others) = turned.drain(..).partition::<Vec<_>, _>(|(of, _)| *of == list);
    *turned = others;
    its.into_iter().map(|(_, turned)| turned).collect()
}

unsafe extern "system" fn close(this: *mut c_void) -> HRESULT {
    note(this, Call::Closed);
    let calls = unsafe { *this.cast::<usize>() };
    let real = REAL.get().expect("the lists' own calls").iter().find(|(at, _)| *at == calls).expect("a list whose calls are kept");
    unsafe { (real.1.Close)(this) }
}

pub(in crate::submission::draw) fn keep() {
    let device = &crate::host::made().expect("WARP").device;
    let mut real = Vec::new();
    for kind in [D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_LIST_TYPE_COMPUTE] {
        let calls = unsafe {
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList7 = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            *list.as_raw().cast::<*mut ID3D12GraphicsCommandList7_Vtbl>()
        };
        if real.iter().all(|(at, _)| *at != calls as usize) {
            real.push((calls as usize, unsafe { calls.cast::<ID3D12GraphicsCommandList_Vtbl>().read() }));
            unsafe { keep_those(calls) };
        }
    }
    assert!(REAL.set(real).is_ok());
}

unsafe fn keep_those(calls: *mut ID3D12GraphicsCommandList7_Vtbl) {
    unsafe {
        let first = calls.cast::<ID3D12GraphicsCommandList_Vtbl>();
        let (at, bytes, mut was) = (calls.cast(), size_of::<ID3D12GraphicsCommandList7_Vtbl>(), 0);
        assert_ne!(VirtualProtect(at, bytes, PAGE_READWRITE, &mut was), 0);
        (*first).Close = close;
        (*first).DrawInstanced = draw;
        (*first).Dispatch = dispatch;
        (*first).CopyBufferRegion = copy;
        (*first).CopyTextureRegion = copy_texture;
        (*first).ExecuteIndirect = indirect;
        (*first).SetPipelineState = pipeline;
        (*first).SetDescriptorHeaps = heaps;
        (*first).SetComputeRootSignature = compute_root;
        (*first).SetGraphicsRootSignature = graphics_root;
        (*first).SetComputeRootDescriptorTable = compute_table;
        (*first).SetGraphicsRootDescriptorTable = graphics_table;
        (*first).SetComputeRoot32BitConstant = compute_word;
        (*first).SetGraphicsRoot32BitConstant = graphics_word;
        (*first).SetComputeRoot32BitConstants = compute_words;
        (*first).SetGraphicsRoot32BitConstants = graphics_words;
        (*first).SetComputeRootConstantBufferView = compute_constants_at;
        (*first).SetGraphicsRootConstantBufferView = graphics_constants_at;
        (*first).SetComputeRootShaderResourceView = compute_read;
        (*first).SetGraphicsRootShaderResourceView = graphics_read;
        (*first).SetComputeRootUnorderedAccessView = compute_write;
        (*first).SetGraphicsRootUnorderedAccessView = graphics_write;
        (*calls).Barrier = order;
        assert_ne!(VirtualProtect(at, bytes, was, &mut was), 0);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::submission::draw) struct Shown {
    pub(in crate::submission::draw) ran: Option<Call>,
    pub(in crate::submission::draw) heaps: Vec<usize>,
    pub(in crate::submission::draw) pipeline: usize,
    pub(in crate::submission::draw) root: usize,
    pub(in crate::submission::draw) views: BTreeMap<u32, (&'static str, u64)>,
    pub(in crate::submission::draw) words: BTreeMap<(u32, u32), u32>,
}

#[derive(Default)]
pub(in crate::submission::draw) struct Follow([Shown; 2]);

impl Follow {
    pub(in crate::submission::draw) fn shown(&mut self, calls: &[Call]) -> Vec<Shown> {
        let now = &mut self.0;
        let mut all = Vec::new();
        for call in calls {
            match call {
                Call::Heaps(heaps) => now.iter_mut().for_each(|side| side.heaps.clone_from(heaps)),
                Call::Root(compute, root) => {
                    let side = &mut now[usize::from(*compute)];
                    let heaps = std::mem::take(&mut side.heaps);
                    *side = Shown { root: *root, pipeline: side.pipeline, heaps, ..Default::default() };
                }
                Call::Pipeline(pso) => now.iter_mut().for_each(|side| side.pipeline = *pso),
                Call::View(compute, kind, param, value) => {
                    now[usize::from(*compute)].views.insert(*param, (kind, *value));
                }
                Call::Words(compute, param, at, words) => {
                    let side = &mut now[usize::from(*compute)];
                    side.words.extend((*at..).zip(words).map(|(k, word)| ((*param, k), *word)));
                }
                Call::Ran(what, _) => {
                    let side = &now[usize::from(*what == "dispatch")];
                    all.push(Shown { ran: Some(call.clone()), ..side.clone() });
                }
                Call::Order(_) | Call::Closed => {}
            }
        }
        all
    }
}

pub(in crate::submission::draw) fn shown(calls: &[Call]) -> Vec<Shown> {
    Follow::default().shown(calls)
}

#[repr(C)]
struct Thing {
    calls: &'static ID3D12PipelineState_Vtbl,
    held: AtomicU32,
}

static THING_CALLS: ID3D12PipelineState_Vtbl = ID3D12PipelineState_Vtbl {
    base__: ID3D12Pageable_Vtbl {
        base__: ID3D12DeviceChild_Vtbl {
            base__: ID3D12Object_Vtbl {
                base__: IUnknown_Vtbl { QueryInterface: Thing::query, AddRef: Thing::add, Release: Thing::release },
                GetPrivateData: Thing::told,
                SetPrivateData: Thing::tell,
                SetPrivateDataInterface: Thing::tell_of,
                SetName: Thing::name,
            },
            GetDevice: Thing::query,
        },
    },
    GetCachedBlob: Thing::kept,
};

impl Thing {
    unsafe extern "system" fn query(_: *mut c_void, _: *const GUID, out: *mut *mut c_void) -> HRESULT {
        unsafe { out.write(std::ptr::null_mut()) };
        E_NOINTERFACE
    }

    unsafe extern "system" fn add(this: *mut c_void) -> u32 {
        unsafe { &*this.cast::<Thing>() }.held.fetch_add(1, Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        unsafe { &*this.cast::<Thing>() }.held.fetch_sub(1, Relaxed) - 1
    }

    unsafe extern "system" fn told(_: *mut c_void, _: *const GUID, bytes: *mut u32, out: *mut c_void) -> HRESULT {
        unsafe {
            assert_eq!(bytes.read(), size_of::<u32>() as u32);
            out.cast::<u32>().write(1);
        }
        S_OK
    }

    unsafe extern "system" fn tell(_: *mut c_void, _: *const GUID, _: u32, _: *const c_void) -> HRESULT {
        E_NOTIMPL
    }

    unsafe extern "system" fn tell_of(_: *mut c_void, _: *const GUID, _: *mut c_void) -> HRESULT {
        E_NOTIMPL
    }

    unsafe extern "system" fn name(_: *mut c_void, _: PCWSTR) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn kept(_: *mut c_void, _: *mut *mut c_void) -> HRESULT {
        E_NOTIMPL
    }
}

unsafe fn a_pipeline(out: *mut *mut c_void) -> HRESULT {
    unsafe { out.write(a_thing::<ID3D12PipelineState>().into_raw()) };
    S_OK
}

unsafe extern "system" fn graphics_pipeline(
    _: *mut c_void,
    _: *const D3D12_GRAPHICS_PIPELINE_STATE_DESC,
    _: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { a_pipeline(out) }
}

unsafe extern "system" fn compute_pipeline(
    _: *mut c_void,
    _: *const D3D12_COMPUTE_PIPELINE_STATE_DESC,
    _: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe { a_pipeline(out) }
}

pub(in crate::submission::draw) fn make_any_pipeline() {
    let device = &crate::host::made().expect("WARP").device;
    unsafe {
        let calls = *device.as_raw().cast::<*mut ID3D12Device_Vtbl>();
        let mut was = 0;
        assert_ne!(VirtualProtect(calls.cast(), size_of::<ID3D12Device_Vtbl>(), PAGE_READWRITE, &mut was), 0);
        (*calls).CreateGraphicsPipelineState = graphics_pipeline;
        (*calls).CreateComputePipelineState = compute_pipeline;
        assert_ne!(VirtualProtect(calls.cast(), size_of::<ID3D12Device_Vtbl>(), was, &mut was), 0);
    }
}

pub(in crate::submission::draw) fn a_thing<T: Interface>() -> T {
    let thing = Box::leak(Box::new(Thing { calls: &THING_CALLS, held: AtomicU32::new(1) }));
    debug_assert!(std::ptr::eq(thing.calls, &THING_CALLS));
    unsafe { T::from_raw(std::ptr::from_mut(thing).cast()) }
}
