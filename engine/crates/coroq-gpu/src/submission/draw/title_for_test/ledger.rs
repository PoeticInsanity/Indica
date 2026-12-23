// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering::AcqRel, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::E_NOINTERFACE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

const NUMBER: GUID = GUID::from_u128(0x5b1f_38a2_77c4_4d0e_9a53_2f6e_81b0_c94d);
const END: GUID = GUID::from_u128(0x5b1f_38a2_77c4_4d0e_9a53_2f6e_81b0_c94e);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::submission::draw) enum Written {
    Constant(u64, u32),
    Read(u64, Option<[u32; 10]>),
    Write(u64, u64, Option<[u32; 10]>),
}

static WRITTEN: Mutex<BTreeMap<usize, Written>> = Mutex::new(BTreeMap::new());
static GONE: Mutex<BTreeSet<u64>> = Mutex::new(BTreeSet::new());
static OBJECTS: Mutex<Option<HashMap<u64, usize>>> = Mutex::new(None);
static REAL: OnceLock<(ID3D12Device_Vtbl, usize)> = OnceLock::new();

impl Written {
    fn objects(self) -> [u64; 2] {
        match self {
            Written::Constant(..) => [0; 2],
            Written::Read(object, _) => [object, 0],
            Written::Write(object, counter, _) => [object, counter],
        }
    }

    pub(in crate::submission::draw) fn stands(self) -> bool {
        let gone = GONE.lock().unwrap();
        self.objects().iter().all(|object| !gone.contains(object))
    }
}

#[repr(C)]
struct End {
    calls: &'static IUnknown_Vtbl,
    held: AtomicU32,
    number: u64,
}

static END_CALLS: IUnknown_Vtbl = IUnknown_Vtbl { QueryInterface: End::query, AddRef: End::add, Release: End::release };

impl End {
    fn of(number: u64) -> IUnknown {
        let end = Box::into_raw(Box::new(End { calls: &END_CALLS, held: AtomicU32::new(1), number }));
        unsafe { IUnknown::from_raw(end.cast()) }
    }

    unsafe extern "system" fn query(_: *mut c_void, _: *const GUID, out: *mut *mut c_void) -> HRESULT {
        unsafe { out.write(std::ptr::null_mut()) };
        E_NOINTERFACE
    }

    unsafe extern "system" fn add(this: *mut c_void) -> u32 {
        unsafe { &*this.cast::<End>() }.held.fetch_add(1, Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let left = unsafe { &*this.cast::<End>() }.held.fetch_sub(1, AcqRel) - 1;
        if left == 0 {
            let end = unsafe { Box::from_raw(this.cast::<End>()) };
            debug_assert!(std::ptr::eq(end.calls, &END_CALLS));
            GONE.lock().unwrap().insert(end.number);
        }
        left
    }
}

pub(super) fn number(this: *mut c_void) -> u64 {
    static NEXT: Mutex<u64> = Mutex::new(1);
    let Some(object) = (unsafe { ID3D12Object::from_raw_borrowed(&this) }) else { return 0 };
    let mut next = NEXT.lock().unwrap();
    let mut held = 0u64;
    let mut size = size_of::<u64>() as u32;
    unsafe {
        if object.GetPrivateData(&NUMBER, &mut size, Some((&raw mut held).cast())).is_err() {
            held = *next;
            *next += 1;
            object.SetPrivateData(&NUMBER, size_of::<u64>() as u32, Some((&raw const held).cast())).expect("numbered");
            object.SetPrivateDataInterface(&END, &End::of(held)).expect("its end is noted");
            OBJECTS.lock().unwrap().get_or_insert_default().insert(held, this as usize);
        }
    }
    held
}

pub(in crate::submission::draw) fn is_there(object: u64) -> bool {
    !GONE.lock().unwrap().contains(&object)
}

pub(in crate::submission::draw) fn object(number: u64) -> usize {
    assert!(is_there(number), "an object that is gone");
    OBJECTS.lock().unwrap().as_ref().and_then(|all| all.get(&number).copied()).expect("an object with a number")
}

pub(in crate::submission::draw) fn ended() -> usize {
    GONE.lock().unwrap().len()
}

fn meaning(words: [u32; 10], used: usize) -> [u32; 10] {
    std::array::from_fn(|k| if k < used { words[k] } else { 0 })
}

unsafe fn read(desc: *const D3D12_SHADER_RESOURCE_VIEW_DESC) -> Option<[u32; 10]> {
    let desc = unsafe { desc.as_ref() }?;
    let used = match desc.ViewDimension {
        D3D12_SRV_DIMENSION_BUFFER => 5,
        D3D12_SRV_DIMENSION_TEXTURE1D | D3D12_SRV_DIMENSION_TEXTURE3D | D3D12_SRV_DIMENSION_TEXTURECUBE => 3,
        D3D12_SRV_DIMENSION_TEXTURE1DARRAY | D3D12_SRV_DIMENSION_TEXTURECUBEARRAY => 5,
        D3D12_SRV_DIMENSION_TEXTURE2D => 4,
        D3D12_SRV_DIMENSION_TEXTURE2DARRAY => 6,
        D3D12_SRV_DIMENSION_TEXTURE2DMSARRAY | D3D12_SRV_DIMENSION_RAYTRACING_ACCELERATION_STRUCTURE => 2,
        _ => 0,
    };
    let mut words: [u32; 10] = super::words(desc);
    words[3] = 0;
    Some(meaning(words, 4 + used))
}

unsafe fn write(desc: *const D3D12_UNORDERED_ACCESS_VIEW_DESC) -> Option<[u32; 10]> {
    let desc = unsafe { desc.as_ref() }?;
    let used = match desc.ViewDimension {
        D3D12_UAV_DIMENSION_BUFFER => 7,
        D3D12_UAV_DIMENSION_TEXTURE1D => 1,
        D3D12_UAV_DIMENSION_TEXTURE1DARRAY | D3D12_UAV_DIMENSION_TEXTURE3D => 3,
        D3D12_UAV_DIMENSION_TEXTURE2D => 2,
        D3D12_UAV_DIMENSION_TEXTURE2DARRAY => 4,
        _ => 0,
    };
    Some(meaning(super::words(desc), 2 + used))
}

fn wrote(at: D3D12_CPU_DESCRIPTOR_HANDLE, what: Written) {
    WRITTEN.lock().unwrap().insert(at.ptr, what);
}

fn copied(to: usize, from: usize, count: u32) {
    let step = step();
    let mut written = WRITTEN.lock().unwrap();
    for k in 0..count as usize {
        match written.get(&(from + k * step)).copied() {
            Some(what) => written.insert(to + k * step, what),
            None => written.remove(&(to + k * step)),
        };
    }
}

fn real() -> &'static ID3D12Device_Vtbl {
    &REAL.get().expect("the device's own calls").0
}

fn step() -> usize {
    REAL.get().expect("the size of a view").1
}

unsafe extern "system" fn constant_view(this: *mut c_void, desc: *const D3D12_CONSTANT_BUFFER_VIEW_DESC, at: D3D12_CPU_DESCRIPTOR_HANDLE) {
    let (address, size) = unsafe { desc.as_ref() }.map_or((0, 0), |d| (d.BufferLocation, d.SizeInBytes));
    wrote(at, Written::Constant(address, size));
    unsafe { (real().CreateConstantBufferView)(this, desc, at) }
}

unsafe extern "system" fn read_view(
    this: *mut c_void,
    resource: *mut c_void,
    desc: *const D3D12_SHADER_RESOURCE_VIEW_DESC,
    at: D3D12_CPU_DESCRIPTOR_HANDLE,
) {
    wrote(at, Written::Read(number(resource), unsafe { read(desc) }));
    unsafe { (real().CreateShaderResourceView)(this, resource, desc, at) }
}

unsafe extern "system" fn write_view(
    this: *mut c_void,
    resource: *mut c_void,
    counter: *mut c_void,
    desc: *const D3D12_UNORDERED_ACCESS_VIEW_DESC,
    at: D3D12_CPU_DESCRIPTOR_HANDLE,
) {
    wrote(at, Written::Write(number(resource), number(counter), unsafe { write(desc) }));
    unsafe { (real().CreateUnorderedAccessView)(this, resource, counter, desc, at) }
}

unsafe extern "system" fn copy(
    this: *mut c_void,
    tos: u32,
    to: *const D3D12_CPU_DESCRIPTOR_HANDLE,
    to_sizes: *const u32,
    froms: u32,
    from: *const D3D12_CPU_DESCRIPTOR_HANDLE,
    from_sizes: *const u32,
    kind: D3D12_DESCRIPTOR_HEAP_TYPE,
) {
    if kind == D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV {
        let step = step();
        let each = |count: u32, starts: *const D3D12_CPU_DESCRIPTOR_HANDLE, sizes: *const u32| -> Vec<usize> {
            (0..count as usize)
                .flat_map(|k| {
                    let start = unsafe { starts.add(k).read() }.ptr;
                    let size = if sizes.is_null() { 1 } else { unsafe { sizes.add(k).read() } };
                    (0..size as usize).map(move |n| start + n * step)
                })
                .collect()
        };
        let (to, from) = (each(tos, to, to_sizes), each(froms, from, from_sizes));
        assert_eq!(to.len(), from.len());
        to.into_iter().zip(from).for_each(|(to, from)| copied(to, from, 1));
    }
    unsafe { (real().CopyDescriptors)(this, tos, to, to_sizes, froms, from, from_sizes, kind) }
}

unsafe extern "system" fn copy_simple(
    this: *mut c_void,
    count: u32,
    to: D3D12_CPU_DESCRIPTOR_HANDLE,
    from: D3D12_CPU_DESCRIPTOR_HANDLE,
    kind: D3D12_DESCRIPTOR_HEAP_TYPE,
) {
    if kind == D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV {
        copied(to.ptr, from.ptr, count);
    }
    unsafe { (real().CopyDescriptorsSimple)(this, count, to, from, kind) }
}

pub(in crate::submission::draw) fn keep() {
    let device = &crate::host::made().expect("WARP").device;
    unsafe {
        let calls = *device.as_raw().cast::<*mut ID3D12Device_Vtbl>();
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
        assert!(REAL.set((calls.read(), step)).is_ok());
        let mut was = 0;
        assert_ne!(VirtualProtect(calls.cast(), size_of::<ID3D12Device_Vtbl>(), PAGE_READWRITE, &mut was), 0);
        (*calls).CreateConstantBufferView = constant_view;
        (*calls).CreateShaderResourceView = read_view;
        (*calls).CreateUnorderedAccessView = write_view;
        (*calls).CopyDescriptors = copy;
        (*calls).CopyDescriptorsSimple = copy_simple;
        assert_ne!(VirtualProtect(calls.cast(), size_of::<ID3D12Device_Vtbl>(), was, &mut was), 0);
    }
}

pub(in crate::submission::draw) fn written(at: usize) -> Option<Written> {
    WRITTEN.lock().unwrap().get(&at).copied()
}
