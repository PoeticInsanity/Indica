// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_FLAG_NONE, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_CUSTOM, D3D12_HEAP_TYPE_DEFAULT, D3D12_MEMORY_POOL_L1,
    D3D12_RESIDENCY_PRIORITY_HIGH, D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATES, ID3D12Pageable, ID3D12Resource,
};
use windows::core::Interface;

use crate::memory::card_budget::features::{self, Feature};

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_NGX_HIGH").as_deref().map(str::trim) != Ok("0");
        tracing::info!(
            "NGX resources: {} (COROQ_NGX_HIGH)",
            if on {
                "made by the layer, committed, those on the card at the high residency priority, so that a full card \
                 moves the streamed textures before DLSS's and frame generation's memory"
            } else {
                "made by NGX itself, at the normal residency priority"
            }
        );
        on
    })
}

static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(crate) fn counts() -> [u64; 4] {
    std::array::from_fn(|i| COUNTS[i].load(Relaxed))
}

static LIVE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn live() -> [u64; 2] {
    std::array::from_fn(|i| LIVE[i].load(Relaxed))
}

fn note_live(live: &[AtomicU64; 2], bytes: u64, made: bool) {
    if made {
        live[0].fetch_add(1, Relaxed);
        live[1].fetch_add(bytes, Relaxed);
    } else {
        let less = |by: u64| move |v: u64| Some(v.saturating_sub(by));
        let _ = live[0].fetch_update(Relaxed, Relaxed, less(1));
        let _ = live[1].fetch_update(Relaxed, Relaxed, less(bytes));
    }
}

fn on_the_card() -> MutexGuard<'static, HashMap<usize, (ID3D12Resource, u64)>> {
    static HELD: LazyLock<Mutex<HashMap<usize, (ID3D12Resource, u64)>>> = LazyLock::new(Mutex::default);
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn living(all: &mut crate::memory::host_pools::Living) {
    for (resource, bytes) in on_the_card().values() {
        all.add_unless_told(resource, *bytes, Some(D3D12_RESIDENCY_PRIORITY_HIGH));
    }
}

fn size_of_desc(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device, desc: &D3D12_RESOURCE_DESC) -> u64 {
    unsafe { device.GetResourceAllocationInfo(0, &[*desc]).SizeInBytes }
}

type Allocate = extern "C" fn(*mut D3D12_RESOURCE_DESC, i32, *mut D3D12_HEAP_PROPERTIES, *mut *mut c_void);
type Release = extern "C" fn(*mut c_void);

const SUPER_RESOLUTION: usize = Feature::SuperResolution as usize;
const RECONSTRUCTION: usize = Feature::Reconstruction as usize;
const FRAME_GENERATION: usize = Feature::FrameGeneration as usize;

fn callbacks(feature: Feature) -> Option<(Allocate, Release)> {
    match feature {
        Feature::SuperResolution => Some((allocate::<SUPER_RESOLUTION>, release::<SUPER_RESOLUTION>)),
        Feature::Reconstruction => Some((allocate::<RECONSTRUCTION>, release::<RECONSTRUCTION>)),
        Feature::FrameGeneration => Some((allocate::<FRAME_GENERATION>, release::<FRAME_GENERATION>)),
        Feature::FrameWarp | Feature::Neural => None,
    }
}

const fn owner(feature: usize) -> Feature {
    match feature {
        SUPER_RESOLUTION => Feature::SuperResolution,
        RECONSTRUCTION => Feature::Reconstruction,
        _ => Feature::FrameGeneration,
    }
}

pub(crate) fn give(map: &crate::presentation::upscale::dlss::Map, feature: Feature) {
    if !on() {
        return;
    }
    let Some((allocate, release)) = callbacks(feature) else { return };
    map.set_pointer(c"ResourceAllocCallback", allocate as *const c_void);
    map.set_pointer(c"ResourceReleaseCallback", release as *const c_void);
}

fn on_card(heap: &D3D12_HEAP_PROPERTIES) -> bool {
    heap.Type == D3D12_HEAP_TYPE_DEFAULT
        || (heap.Type == D3D12_HEAP_TYPE_CUSTOM && heap.MemoryPoolPreference == D3D12_MEMORY_POOL_L1)
}

extern "C" fn allocate<const FEATURE: usize>(
    desc: *mut D3D12_RESOURCE_DESC,
    state: i32,
    heap: *mut D3D12_HEAP_PROPERTIES,
    out: *mut *mut c_void,
) {
    if out.is_null() {
        return;
    }
    unsafe { *out = std::ptr::null_mut() };
    let Some(host) = crate::host::host() else { return };
    let (Some(desc), Some(heap)) = (unsafe { desc.as_ref() }, unsafe { heap.as_ref() }) else { return };
    let on_card = on_card(heap);
    let make = |flags| {
        let (state, mut made) = (D3D12_RESOURCE_STATES(state), None::<ID3D12Resource>);
        unsafe { host.device.CreateCommittedResource(heap, flags, desc, state, None, &mut made) }.map(|()| made)
    };
    let later = on_card.then(|| crate::memory::heaps::later::part(host, |flags| make(flags).ok().flatten())).flatten();
    let result = later.map_or_else(|| make(D3D12_HEAP_FLAG_NONE), |made| Ok(Some(made)));
    let resource = match result {
        Ok(Some(resource)) => resource,
        result => {
            if COUNTS[3].fetch_add(1, Relaxed) == 0 {
                tracing::warn!(error = ?result.err(), desc = ?desc, "NGX resources: the host refused one (said once; counted)");
            }
            return;
        }
    };
    COUNTS[0].fetch_add(1, Relaxed);
    let bytes = size_of_desc(&host.device, desc);
    COUNTS[1].fetch_add(bytes, Relaxed);
    note_live(&LIVE, bytes, true);
    if on_card {
        features::add(owner(FEATURE), bytes);
    }
    if on_card
        && let (Some(device), Ok(pageable)) = (crate::memory::host_pools::device1(), resource.cast::<ID3D12Pageable>())
    {
        let objects = [Some(pageable)];
        let priorities = [D3D12_RESIDENCY_PRIORITY_HIGH];
        if unsafe { device.SetResidencyPriority(1, objects.as_ptr(), priorities.as_ptr()) }.is_ok() {
            COUNTS[2].fetch_add(1, Relaxed);
            on_the_card().insert(resource.as_raw() as usize, (resource.clone(), bytes));
        }
    }
    crate::host::name(&resource, || format!("NGX's own {}x{}", desc.Width, desc.Height));
    unsafe { *out = resource.into_raw() };
}

extern "C" fn release<const FEATURE: usize>(resource: *mut c_void) {
    if resource.is_null() || crate::host::leaves() {
        return;
    }
    let unknown = unsafe { windows::core::IUnknown::from_raw(resource) };
    if let (Some(host), Ok(made)) = (crate::host::host(), unknown.cast::<ID3D12Resource>()) {
        on_the_card().remove(&(made.as_raw() as usize));
        let desc = unsafe { made.GetDesc() };
        let bytes = size_of_desc(&host.device, &desc);
        note_live(&LIVE, bytes, false);
        let mut heap = D3D12_HEAP_PROPERTIES::default();
        if unsafe { made.GetHeapProperties(Some(&mut heap), None) }.is_ok() && on_card(&heap) {
            features::less(owner(FEATURE), bytes);
        }
    }
    if super::reset::quick() {
        crate::host::retire_apart(unknown);
    } else {
        crate::host::retire(unknown);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicPtr;

    use windows::Win32::Graphics::Direct3D12::{
        D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON,
    };
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};

    use super::*;
    use crate::memory::alias_pool::tiles::tests::{Card, every_word};
    use crate::submission::draw::title_for_test::{a_process_for, in_a_process_of_its_own, is_the_child};

    fn a_target() -> (D3D12_HEAP_PROPERTIES, D3D12_RESOURCE_DESC) {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 128,
            Height: 72,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        (heap, desc)
    }

    #[test]
    fn what_a_part_asks_for_holds_what_the_card_writes_in_it() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "what_a_part_asks_for_holds_what_the_card_writes_in_it", true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        let card = Card::new(host);
        let common = D3D12_RESOURCE_STATE_COMMON;
        let (mut heap, mut desc) = a_target();
        for (word, ahead) in [(1, false), (2, true), (3, true), (4, false)] {
            let mut out = std::ptr::null_mut();
            let mut ask = || allocate::<FRAME_GENERATION>(&mut desc, common.0, &mut heap, &mut out);
            if ahead { crate::memory::heaps::later::parts(ask) } else { ask() }
            let made = unsafe { ID3D12Resource::from_raw_borrowed(&out) }.expect("what it asked for").clone();
            assert_eq!(live()[0], 1);
            card.filled_in(host, (&made, 0), common, word);
            assert!(every_word(&card.read_in(host, (&made, 0), common), word));
            drop(made);
            release::<FRAME_GENERATION>(out);
            assert_eq!(live(), [0; 2], "given back");
        }
    }

    static GIVEN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    const LEFT_AS_IT_WAS: i32 = 5;

    fn gives_it_back_too_late() -> ! {
        let given = GIVEN.load(Relaxed);
        let holders = || crate::host::references(unsafe { ID3D12Resource::from_raw_borrowed(&given) }.unwrap());
        let before = holders();
        release::<SUPER_RESOLUTION>(given);
        std::process::exit(if live()[0] == 1 && holders() == before { LEFT_AS_IT_WAS } else { 1 })
    }

    #[test]
    fn what_comes_back_while_the_process_ends_is_left_to_windows() {
        let test = "what_comes_back_while_the_process_ends_is_left_to_windows";
        if !is_the_child() {
            let told = a_process_for(module_path!(), test, true).output().unwrap();
            assert_eq!(told.status.code(), Some(LEFT_AS_IT_WAS), "{}", String::from_utf8_lossy(&told.stderr));
            return;
        }
        crate::host::install_warp();
        let ((mut heap, mut desc), mut out) = (a_target(), std::ptr::null_mut());
        allocate::<SUPER_RESOLUTION>(&mut desc, D3D12_RESOURCE_STATE_COMMON.0, &mut heap, &mut out);
        GIVEN.store(out, Relaxed);
        crate::host::exit_with_gpu_idle(gives_it_back_too_late)
    }
}
