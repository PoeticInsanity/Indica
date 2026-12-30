// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY;
use windows::core::BOOL;
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

use super::*;

type Calls = ID3D12GraphicsCommandList7_Vtbl;

static REAL: OnceLock<Calls> = OnceLock::new();
static NOTED: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());

thread_local! {
    static WITHIN: Cell<bool> = const { Cell::new(false) };
}

fn noted_call(list: *mut c_void, say: impl FnOnce() -> String, call: impl FnOnce()) {
    if WITHIN.get() {
        return call();
    }
    NOTED.lock().unwrap().push((list as usize, say()));
    WITHIN.set(true);
    call();
    WITHIN.set(false);
}

pub(in crate::submission) fn noted() -> Vec<Vec<String>> {
    let mut lists: Vec<(usize, Vec<String>)> = Vec::new();
    for (list, call) in std::mem::take(&mut *NOTED.lock().unwrap()) {
        match lists.iter_mut().find(|(of, _)| *of == list) {
            Some((_, calls)) => calls.push(call),
            None => lists.push((list, vec![call])),
        }
    }
    lists.into_iter().map(|(_, calls)| calls).collect()
}

fn real() -> &'static ID3D12GraphicsCommandList_Vtbl {
    let real: *const Calls = REAL.get().expect("the lists' own calls");
    unsafe { &*real.cast() }
}

unsafe fn all<'a, T>(first: *const T, count: u32) -> &'a [T] {
    if count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(first, count as usize) } }
}

unsafe fn side(at: *const D3D12_TEXTURE_COPY_LOCATION) -> String {
    let at = unsafe { &*at };
    let resource = at.pResource.as_ref().map_or(0, |resource| resource.as_raw() as usize);
    let part = unsafe {
        match at.Type {
            D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX => format!("{}", at.Anonymous.SubresourceIndex),
            _ => format!("{:?}", at.Anonymous.PlacedFootprint),
        }
    };
    format!("{resource:#x} {part}")
}

unsafe fn state(barrier: &D3D12_RESOURCE_BARRIER) -> String {
    unsafe {
        if barrier.Type != D3D12_RESOURCE_BARRIER_TYPE_TRANSITION {
            return format!("{:?} {:?}", barrier.Type, barrier.Flags);
        }
        let turn = &barrier.Anonymous.Transition;
        let resource = turn.pResource.as_ref().map_or(0, |resource| resource.as_raw() as usize);
        format!("{resource:#x} {} {:#x} to {:#x}", turn.Subresource as i32, turn.StateBefore.0, turn.StateAfter.0)
    }
}

unsafe fn group(group: &D3D12_BARRIER_GROUP) -> String {
    unsafe {
        match group.Type {
            D3D12_BARRIER_TYPE_TEXTURE => all(group.Anonymous.pTextureBarriers, group.NumBarriers)
                .iter()
                .map(|b| {
                    let resource = b.pResource.as_ref().map_or(0, |resource| resource.as_raw() as usize);
                    let bits = [b.SyncBefore.0, b.SyncAfter.0, b.AccessBefore.0, b.AccessAfter.0, b.LayoutBefore.0, b.LayoutAfter.0, b.Flags.0];
                    format!("{resource:#x} {bits:x?} {:?}", b.Subresources)
                })
                .collect::<Vec<_>>()
                .join("; "),
            _ => all(group.Anonymous.pGlobalBarriers, group.NumBarriers)
                .iter()
                .map(|b| format!("all {:x?}", [b.SyncBefore.0, b.SyncAfter.0, b.AccessBefore.0, b.AccessAfter.0]))
                .collect::<Vec<_>>()
                .join("; "),
        }
    }
}

macro_rules! noted_calls {
    ($($name:ident $call:ident ($($arg:ident: $kind:ty),*) $said:expr;)*) => {
        $(unsafe extern "system" fn $name(this: *mut c_void, $($arg: $kind),*) {
            noted_call(this, || $said, || unsafe { (real().$call)(this, $($arg),*) });
        })*

        unsafe fn note_those(calls: *mut ID3D12GraphicsCommandList_Vtbl) {
            unsafe { $((*calls).$call = $name;)* }
        }
    };
}

noted_calls! {
    copy_whole CopyResource (to: *mut c_void, from: *mut c_void) format!("copy {to:p} from {from:p}");
    copy_part CopyTextureRegion (to: *const D3D12_TEXTURE_COPY_LOCATION, x: u32, y: u32, z: u32, from: *const D3D12_TEXTURE_COPY_LOCATION, area: *const D3D12_BOX)
        unsafe { format!("copy {} at {x} {y} {z} from {}, all of it {}", side(to), side(from), area.is_null()) };
    copy_bytes CopyBufferRegion (to: *mut c_void, at: u64, from: *mut c_void, first: u64, bytes: u64) format!("copy {to:p} {at} from {from:p} {first}, {bytes} bytes");
    states ResourceBarrier (count: u32, barriers: *const D3D12_RESOURCE_BARRIER)
        unsafe { all(barriers, count).iter().map(|b| state(b)).collect::<Vec<_>>().join("; ") };
    heaps SetDescriptorHeaps (count: u32, heaps: *const *mut c_void) unsafe { format!("heaps {:?}", all(heaps, count)) };
    root SetGraphicsRootSignature (root: *mut c_void) format!("root {root:p}");
    pipeline SetPipelineState (pso: *mut c_void) format!("pipeline {pso:p}");
    table SetGraphicsRootDescriptorTable (at: u32, _table: D3D12_GPU_DESCRIPTOR_HANDLE) format!("table {at}");
    topology IASetPrimitiveTopology (topology: D3D_PRIMITIVE_TOPOLOGY) format!("topology {}", topology.0);
    targets OMSetRenderTargets (count: u32, colours: *const D3D12_CPU_DESCRIPTOR_HANDLE, one: BOOL, depth: *const D3D12_CPU_DESCRIPTOR_HANDLE)
        format!("targets {count}, {}, a depth {}", colours.is_null() && !one.as_bool(), !depth.is_null());
    clear ClearRenderTargetView (_target: D3D12_CPU_DESCRIPTOR_HANDLE, colour: *const f32, count: u32, rects: *const RECT)
        unsafe { format!("clear to {:?}, {:?}", all(colour, 4), all(rects, count)) };
    viewports RSSetViewports (count: u32, viewports: *const D3D12_VIEWPORT) unsafe { format!("{:?}", all(viewports, count)) };
    scissors RSSetScissorRects (count: u32, rects: *const RECT) unsafe { format!("{:?}", all(rects, count)) };
    dispatch Dispatch (x: u32, y: u32, z: u32) format!("dispatch {x} {y} {z}");
    draw DrawInstanced (count: u32, instances: u32, first: u32, first_instance: u32) format!("draw {count} {instances} {first} {first_instance}");
}

unsafe extern "system" fn barriers(this: *mut c_void, count: u32, groups: *const D3D12_BARRIER_GROUP) {
    let say = || unsafe { all(groups, count).iter().map(|g| group(g)).collect::<Vec<_>>().join(" | ") };
    noted_call(this, say, || unsafe { (REAL.get().expect("the lists' own calls").Barrier)(this, count, groups) });
}

pub(in crate::submission) fn note_the_calls_of_lists(device: &ID3D12Device) {
    unsafe {
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
        let list: ID3D12GraphicsCommandList7 =
            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("a list");
        let calls: *mut Calls = *list.as_raw().cast::<*mut Calls>();
        assert!(REAL.set(calls.read()).is_ok());
        let mut was = 0;
        assert_ne!(VirtualProtect(calls.cast(), size_of::<Calls>(), PAGE_READWRITE, &mut was), 0);
        note_those(calls.cast());
        (*calls).Barrier = barriers;
        assert_ne!(VirtualProtect(calls.cast(), size_of::<Calls>(), was, &mut was), 0);
        list.Close().expect("closed");
    }
}

pub(in crate::submission) fn one_barrier_at_a_time(lists: &[Vec<String>]) -> Vec<Vec<String>> {
    let alone = |call: &String| call.split(" | ").flat_map(|group| group.split("; ")).map(str::to_owned).collect::<Vec<_>>();
    lists.iter().map(|calls| calls.iter().flat_map(alone).collect()).collect()
}

fn shortest_first(lists: &[Vec<String>]) -> Vec<&Vec<String>> {
    let mut lists: Vec<_> = lists.iter().collect();
    lists.sort_by(|a, b| (a.len(), a).cmp(&(b.len(), b)));
    lists
}

pub(super) fn the_same_calls(before: &[Vec<String>], now: &[Vec<String>]) {
    assert_eq!(before.len(), now.len(), "lists of the driver");
    for (before, now) in shortest_first(before).into_iter().zip(shortest_first(now)) {
        let other = before.iter().zip(now).position(|(a, b)| a != b);
        assert!(
            other.is_none() && before.len() == now.len(),
            "call {other:?} of {} and {}: {:?} then {:?}",
            before.len(),
            now.len(),
            other.map(|n| &before[n]),
            other.map(|n| &now[n])
        );
    }
}

fn lists<const N: usize>(calls: [&[&str]; N]) -> Vec<Vec<String>> {
    calls.iter().map(|calls| calls.iter().map(|&call| call.to_owned()).collect()).collect()
}

#[test]
fn lists_that_two_threads_record_are_the_same_whichever_began_first() {
    the_same_calls(&lists([&["clear", "draw"], &["copy"]]), &lists([&["copy"], &["clear", "draw"]]));
}

#[test]
#[should_panic(expected = "call Some(1) of 2 and 2")]
fn a_call_that_is_not_the_same_is_told() {
    the_same_calls(&lists([&["clear", "draw"], &["copy"]]), &lists([&["copy"], &["clear", "copy"]]));
}
