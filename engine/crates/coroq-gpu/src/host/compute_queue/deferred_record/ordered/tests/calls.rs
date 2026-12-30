// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

use crate::submission::barriers::GlobalBarrier;

type Table = ID3D12GraphicsCommandList7_Vtbl;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Call {
    Heaps,
    Root(usize),
    Program(usize),
    View(u32, u64),
    Words(u32, Vec<u32>),
    LeftOut(usize, u64),
    Launches(Option<(usize, u64)>),
    Apart,
    Waits(Vec<Entry>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) scope: GlobalBarrier,
    pub(super) change: Option<(usize, [i32; 2])>,
}

static REAL: OnceLock<Table> = OnceLock::new();
static MADE: Mutex<Vec<Call>> = Mutex::new(Vec::new());

fn all() -> &'static Table {
    REAL.get().expect("the list's own calls")
}

fn real() -> &'static ID3D12GraphicsCommandList_Vtbl {
    unsafe { &*std::ptr::from_ref(all()).cast() }
}

fn note(call: Call) {
    MADE.lock().expect("the calls").push(call);
}

fn noted(call: Call, real: impl FnOnce()) {
    thread_local! {
        static WITHIN: Cell<bool> = const { Cell::new(false) };
    }
    let within = WITHIN.replace(true);
    if !within {
        note(call);
    }
    real();
    WITHIN.set(within);
}

pub(super) fn apart() {
    note(Call::Apart);
}

pub(super) fn taken() -> Vec<Call> {
    std::mem::take(&mut *MADE.lock().expect("the calls"))
}

macro_rules! kept {
    ($($name:ident as $call:ident($($arg:ident: $kind:ty),*) $said:expr;)*) => {$(
        unsafe extern "system" fn $name(this: *mut c_void, $($arg: $kind),*) {
            noted($said, || unsafe { (real().$call)(this, $($arg),*) });
        }
    )*};
}

kept! {
    root as SetComputeRootSignature(root: *mut c_void) Call::Root(root as usize);
    program as SetPipelineState(program: *mut c_void) Call::Program(program as usize);
    table as SetComputeRootDescriptorTable(param: u32, at: D3D12_GPU_DESCRIPTOR_HANDLE) Call::View(param, at.ptr);
    written as SetComputeRootUnorderedAccessView(param: u32, at: u64) Call::View(param, at);
    word as SetComputeRoot32BitConstant(param: u32, value: u32, at: u32) words_of(param, at, vec![value]);
    words as SetComputeRoot32BitConstants(param: u32, count: u32, values: *const c_void, at: u32)
        words_of(param, at, unsafe { std::slice::from_raw_parts(values.cast::<u32>(), count as usize) }.to_vec());
    left_out as SetPredication(word: *mut c_void, at: u64, how: D3D12_PREDICATION_OP) Call::LeftOut(word as usize, at);
    launches as Dispatch(x: u32, y: u32, z: u32) Call::Launches(None);
    records as ExecuteIndirect(
        signature: *mut c_void, most: u32, records: *mut c_void, at: u64, count: *mut c_void, count_at: u64
    ) Call::Launches(Some((records as usize, at)));
    copies as CopyBufferRegion(to: *mut c_void, at: u64, from: *mut c_void, first: u64, bytes: u64) Call::Apart;
    heaps as SetDescriptorHeaps(count: u32, heaps: *const *mut c_void) Call::Heaps;
}

fn words_of(param: u32, at: u32, values: Vec<u32>) -> Call {
    assert_eq!(param, 0);
    Call::Words(at, values)
}

unsafe extern "system" fn waits(this: *mut c_void, count: u32, groups: *const D3D12_BARRIER_GROUP) {
    let mut entries = Vec::new();
    for group in unsafe { std::slice::from_raw_parts(groups, count as usize) } {
        let count = group.NumBarriers as usize;
        if group.Type == D3D12_BARRIER_TYPE_GLOBAL {
            let some = unsafe { std::slice::from_raw_parts(group.Anonymous.pGlobalBarriers, count) };
            entries.extend(some.iter().map(|b| Entry {
                scope: scope([b.SyncBefore, b.SyncAfter], [b.AccessBefore, b.AccessAfter]),
                change: None,
            }));
        } else {
            assert_eq!(group.Type, D3D12_BARRIER_TYPE_TEXTURE);
            let some = unsafe { std::slice::from_raw_parts(group.Anonymous.pTextureBarriers, count) };
            entries.extend(some.iter().map(|b| Entry {
                scope: scope([b.SyncBefore, b.SyncAfter], [b.AccessBefore, b.AccessAfter]),
                change: Some((unsafe { std::mem::transmute_copy(&b.pResource) }, [b.LayoutBefore.0, b.LayoutAfter.0])),
            }));
        }
    }
    noted(Call::Waits(entries), || unsafe { (all().Barrier)(this, count, groups) });
}

fn scope(sync: [D3D12_BARRIER_SYNC; 2], access: [D3D12_BARRIER_ACCESS; 2]) -> GlobalBarrier {
    GlobalBarrier { sync: sync.map(|sync| sync.0 as u32), access: access.map(|access| access.0 as u32) }
}

pub(super) fn keep(list: &ID3D12GraphicsCommandList7) {
    if REAL.get().is_some() {
        return;
    }
    unsafe {
        let calls = *list.as_raw().cast::<*mut Table>();
        assert!(REAL.set(calls.read()).is_ok());
        let (at, bytes, mut was) = (calls.cast(), size_of::<Table>(), 0);
        assert_ne!(VirtualProtect(at, bytes, PAGE_READWRITE, &mut was), 0);
        let first = calls.cast::<ID3D12GraphicsCommandList_Vtbl>();
        (*first).SetComputeRootSignature = root;
        (*first).SetPipelineState = program;
        (*first).SetComputeRootDescriptorTable = table;
        (*first).SetComputeRootUnorderedAccessView = written;
        (*first).SetComputeRoot32BitConstant = word;
        (*first).SetComputeRoot32BitConstants = words;
        (*first).SetPredication = left_out;
        (*first).Dispatch = launches;
        (*first).ExecuteIndirect = records;
        (*first).CopyBufferRegion = copies;
        (*first).SetDescriptorHeaps = heaps;
        (*calls).Barrier = waits;
        assert_ne!(VirtualProtect(at, bytes, was, &mut was), 0);
    }
}
