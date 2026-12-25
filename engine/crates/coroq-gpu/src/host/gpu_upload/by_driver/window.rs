// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{D3D12_HEAP_DESC, ID3D12Device, ID3D12Heap};
use windows::Win32::Graphics::Dxgi::IDXGIAdapter3;
use windows::core::{GUID, Interface};

use crate::host::card_as;
use crate::host::vendor_profile::NVIDIA;

const CREATE_HEAP: (u32, &str) = (0x924B_E9D6, "NvAPI_D3D12_CreateHeap2");
const QUERY_VISIBLE: (u32, &str) = (0x2632_2BC3, "NvAPI_D3D12_QueryCpuVisibleVidmem");

#[repr(C)]
struct Params {
    version: u32,
    flags: u32,
}

const SEEN_BY_THE_CPU: Params = Params { version: size_of::<Params>() as u32 | 1 << 16, flags: 1 };

type Query = unsafe extern "C" fn(*mut c_void, *mut u64, *mut u64) -> i32;
type Create =
    unsafe extern "C" fn(*mut c_void, *const D3D12_HEAP_DESC, *const Params, *const GUID, *mut *mut c_void) -> i32;

pub(super) struct Calls {
    create: Create,
    query: Query,
}

fn load() -> Result<Calls, String> {
    let [create, query] = crate::presentation::reflex::nvapi_functions([CREATE_HEAP, QUERY_VISIBLE])?;
    Ok(unsafe {
        Calls {
            create: std::mem::transmute::<*mut c_void, Create>(create),
            query: std::mem::transmute::<*mut c_void, Query>(query),
        }
    })
}

pub(super) fn calls(adapter: &IDXGIAdapter3) -> Result<&'static Calls, String> {
    static CALLS: OnceLock<Result<Calls, String>> = OnceLock::new();
    let vendor = unsafe { adapter.GetDesc1() }.map_or(0, |desc| desc.VendorId);
    if vendor != NVIDIA || !card_as::nvidia_tools() {
        return Err("only NVIDIA's driver has a call for it".to_owned());
    }
    CALLS.get_or_init(load).as_ref().map_err(Clone::clone)
}

fn told(status: i32, (_, name): (u32, &str)) -> Result<(), String> {
    if status == 0 { Ok(()) } else { Err(format!("{name}: status {status}")) }
}

impl Calls {
    pub(super) fn room(&self, device: &ID3D12Device) -> Result<[u64; 2], String> {
        let [mut total, mut free] = [0; 2];
        told(unsafe { (self.query)(device.as_raw(), &mut total, &mut free) }, QUERY_VISIBLE)?;
        Ok([total, free])
    }

    pub(super) fn heap(&self, device: &ID3D12Device, desc: &D3D12_HEAP_DESC) -> Result<ID3D12Heap, String> {
        let mut heap = std::ptr::null_mut();
        let made = unsafe { (self.create)(device.as_raw(), desc, &SEEN_BY_THE_CPU, &ID3D12Heap::IID, &mut heap) };
        told(made, CREATE_HEAP)?;
        if heap.is_null() {
            return Err(format!("{}: no heap came back", CREATE_HEAP.1));
        }
        Ok(unsafe { ID3D12Heap::from_raw(heap) })
    }
}

const _: () = assert!(size_of::<Params>() == 8 && SEEN_BY_THE_CPU.version == 0x0001_0008);
