// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Resource};

use super::{CountsMemory, make_counts};
use crate::memory::host_pools::{self, Pool};

const SWITCH: &str = "COROQ_RT_UNHELD_BOTTOMS";
const WHAT: &str = "ray tracing instances without a structure";
const MEMORY: CountsMemory = CountsMemory::Shared;
const BYTES: u64 = 4;

pub(super) struct UnheldBottoms {
    count: ID3D12Resource,
    data: usize,
}

impl UnheldBottoms {
    pub(super) fn from_env(device: &ID3D12Device) -> Option<Self> {
        if std::env::var_os(SWITCH).is_some_and(|v| v == "0") {
            tracing::info!("host ray tracing: instances that name a structure the layer does not hold are not counted ({SWITCH}=0)");
            return None;
        }
        let made = Self::new(device)
            .inspect_err(|e| tracing::warn!(error = %e, "host ray tracing: instances without a structure are not counted"))
            .ok()?;
        host_pools::committed(Pool::RayTracing, &MEMORY.heap(), &made.count);
        crate::host::note_buffer(WHAT, &made.count, BYTES);
        crate::host::name(&made.count, || "host ray tracing: instances without a structure".into());
        Some(made)
    }

    fn new(device: &ID3D12Device) -> windows::core::Result<Self> {
        let (count, data) = make_counts(device, MEMORY, BYTES)?;
        Ok(Self { count, data: data as usize })
    }

    pub(super) fn buffer(&self) -> &ID3D12Resource {
        &self.count
    }

    fn now(&self) -> u32 {
        unsafe { (self.data as *const u32).read_volatile() }
    }

    pub(super) fn tell(&self) {
        static SAID: AtomicU32 = AtomicU32::new(0);
        let (now, said) = (self.now(), SAID.load(Ordering::Relaxed));
        if due(now, said) && SAID.compare_exchange(said, now, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            tracing::info!(
                instances = now,
                "host ray tracing: instances of the title's top levels name a bottom level the layer does not hold; no \
                 ray meets them (counted since the start, said again at twice as many; {SWITCH}=0: not counted)"
            );
        }
    }

    #[cfg(feature = "diagnostics")]
    pub(super) fn since_last(&self) -> u32 {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let now = self.now();
        now.wrapping_sub(LAST.swap(now, Ordering::Relaxed))
    }
}

fn due(now: u32, said: u32) -> bool {
    now != 0 && now >= said.saturating_mul(2)
}

#[cfg(test)]
mod tests {
    use super::super::{INSTANCES, INSTANCES_LAYOUT, compile_kernel, transition};
    use super::*;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4};

    const NAMES: [[u32; 2]; 3] = [[0x0002_0000, 0x8000], [0x0003_0000, 0x8000], [0, 0]];
    const HELD: [u32; 4] = [0x0002_0000, 0x8000, 0x1234_0000, 0x0000_0007];
    const TABLE_AT: usize = 1024;
    const COPIES_AT: usize = 2048;
    const ROOM: usize = 4096;

    #[test]
    fn it_is_said_at_once_then_at_twice_as_many() {
        assert!(!due(0, 0) && due(1, 0) && !due(1, 1) && due(2, 1));
        assert!(!due(1999, 1000) && due(2000, 1000) && !due(5, u32::MAX / 2 + 2));
    }

    fn buffer(device: &ID3D12Device, heap: D3D12_HEAP_TYPE) -> ID3D12Resource {
        let (flags, state) = match heap {
            D3D12_HEAP_TYPE_UPLOAD => (D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ),
            D3D12_HEAP_TYPE_READBACK => (D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST),
            _ => (D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON),
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: ROOM as u64,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: flags,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }
            .expect("a buffer");
        made.expect("a buffer")
    }

    #[test]
    fn an_instance_whose_structure_is_not_held_is_left_out_and_counted() {
        let _alone = crate::host::software_device_alone();
        let device = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
            device.expect("WARP device")
        };
        let pass = compile_kernel(&device, "instances", INSTANCES, &INSTANCES_LAYOUT).expect("the pass");
        let unheld = UnheldBottoms::new(&device).expect("the count");
        let from = buffer(&device, D3D12_HEAP_TYPE_UPLOAD);
        let [out, array] = [(); 2].map(|()| buffer(&device, D3D12_HEAP_TYPE_DEFAULT));
        let back = buffer(&device, D3D12_HEAP_TYPE_READBACK);
        let mut words = vec![0u32; ROOM / 4];
        for (n, name) in NAMES.iter().enumerate() {
            let at = n * 16;
            for diagonal in [0, 5, 10] {
                words[at + diagonal] = 1.0f32.to_bits();
            }
            words[at + 12] = 0xFF00_0000 | n as u32;
            words[at + 14..at + 16].copy_from_slice(name);
        }
        words[TABLE_AT / 4..TABLE_AT / 4 + 4].copy_from_slice(&HELD);
        words[COPIES_AT / 4] = 40;
        let written = unsafe {
            let mut data = std::ptr::null_mut();
            from.Map(0, None, Some(&mut data)).expect("mapped");
            std::ptr::copy_nonoverlapping(words.as_ptr(), data.cast::<u32>(), words.len());
            from.Unmap(0, None);
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue");
            let memory: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &memory, None).expect("a list");
            pass.bind_on(&list);
            let constants = [NAMES.len() as u32, 1, 0, 0];
            let source = from.GetGPUVirtualAddress();
            list.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
            for (slot, at) in [(1, 0), (2, TABLE_AT), (3, COPIES_AT)] {
                list.SetComputeRootShaderResourceView(slot, source + at as u64);
            }
            for (slot, into) in [(4, &out), (5, unheld.buffer()), (6, &array)] {
                list.SetComputeRootUnorderedAccessView(slot, into.GetGPUVirtualAddress());
            }
            list.Dispatch(1, 1, 1);
            list.ResourceBarrier(&[transition(&out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.CopyResource(&back, &out);
            list.Close().expect("closed");
            queue.ExecuteCommandLists(&[Some(list.into())]);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, HANDLE::default()).expect("done");
            let mut data = std::ptr::null_mut();
            back.Map(0, None, Some(&mut data)).expect("mapped");
            let written = std::slice::from_raw_parts(data.cast::<[u32; 16]>(), NAMES.len()).to_vec();
            back.Unmap(0, None);
            written
        };
        assert_eq!(written[0][12..], [0xFF00_0000, 0, HELD[2], HELD[3]], "the structure's place on the card");
        assert_eq!(written[1][12..], [1, 0, 0, 0], "no structure: no ray meets it");
        assert_eq!(written[2][12..], [0xFF00_0002, 0, 0, 0], "none was asked for: as the title wrote it");
        assert_eq!(unheld.now(), 1);
    }
}
