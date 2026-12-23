// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use crate::host::vendor_profile::{self, Lever};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub(super) enum Written {
    AsRead = 0,
    NotANumber = 1,
    OnePoint = 2,
}

impl Written {
    pub(super) fn now(checked: bool) -> Self {
        Self::of(as_points(), checked)
    }

    fn of(as_points: bool, checked: bool) -> Self {
        match (as_points, checked) {
            (true, _) => Self::OnePoint,
            (false, true) => Self::NotANumber,
            (false, false) => Self::AsRead,
        }
    }
}

fn as_points_on(value: Option<&str>, card: (u32, u32)) -> bool {
    vendor_profile::state_on(Lever::RtBrokenPoints, value, card) == Some(true)
}

fn as_points() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let switch = Lever::RtBrokenPoints.switch();
        let on = as_points_on(std::env::var(switch).ok().as_deref(), vendor_profile::card());
        tracing::info!(
            on,
            "host ray tracing: a packed shape whose header is not loaded yet {} ({switch}: 1 on, 0 off; AMD cards by \
             default)",
            if on {
                "has all its corners at one point: its triangles stay active, as an update of the shape needs"
            } else {
                "keeps the numbers it gives"
            }
        );
        on
    })
}

#[cfg(test)]
mod tests {
    use super::super::{DECODE_LAYOUT, Kernel, POSITIONS, compile_kernel};
    use super::*;
    use crate::host::transition;
    use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4};

    const QUIET: u32 = 0x7FC0_0000;
    const VERTICES: usize = 3;
    const PACKED: [[u32; 3]; VERTICES] = [[7, 0, 1], [0x00FF_FFFF, 5, 0xFFFF], [0x0001_0203, 0x00A0_B0C0, 0x1234]];

    #[test]
    fn a_broken_shape_is_a_point_on_amd_and_as_before_elsewhere() {
        for card in [(AMD, 0x73bf), (AMD, 0x744c), (AMD, 0x7550), (INTEL, 0xe20b), (NVIDIA, 0x2c02), (0x1414, 0x8c)] {
            assert_eq!(as_points_on(None, card), card.0 == AMD, "{card:x?}");
            assert!(!as_points_on(Some("0"), card), "{card:x?}");
            assert!(as_points_on(Some(" 1 "), card), "{card:x?}");
        }
        assert_eq!(Written::of(false, false), Written::AsRead);
        assert_eq!(Written::of(false, true), Written::NotANumber);
        assert_eq!(Written::of(true, false), Written::OnePoint);
        assert_eq!(Written::of(true, true), Written::OnePoint);
    }

    fn shape(offset: [f32; 3], scale: [f32; 3], order: u32) -> Vec<u32> {
        let mut words: Vec<u32> = offset.map(f32::to_bits).to_vec();
        words.push(order);
        words.extend(scale.map(f32::to_bits));
        words.push(0);
        for [a, b, c] in PACKED {
            words.push((a << 8) | (b & 0xFF));
            words.push((b >> 8) | (c << 16));
        }
        words
    }

    fn read(offset: [f32; 3], scale: [f32; 3], order: u32) -> Vec<[f32; 3]> {
        PACKED
            .iter()
            .map(|q| {
                let p: [f32; 3] = std::array::from_fn(|i| q[i] as f32 * scale[i] + offset[i]);
                match order {
                    0 => [p[2], p[1], p[0]],
                    1 => [p[1], p[2], p[0]],
                    _ => p,
                }
            })
            .collect()
    }

    struct Bench {
        device: ID3D12Device,
        pass: Kernel,
    }

    impl Bench {
        fn new() -> Self {
            let device = unsafe {
                let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
                let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
                let mut device: Option<ID3D12Device> = None;
                D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
                device.expect("WARP device")
            };
            let pass = compile_kernel(&device, "quantised positions", POSITIONS, &DECODE_LAYOUT).expect("the pass");
            Bench { device, pass }
        }

        fn buffer(&self, heap: D3D12_HEAP_TYPE, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: 256,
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
            unsafe { self.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }
                .expect("a buffer");
            made.expect("a buffer")
        }

        fn corners(&self, shape: &[u32], written: Written) -> Vec<[u32; 3]> {
            unsafe {
                let from = self.buffer(D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
                let to = self.buffer(
                    D3D12_HEAP_TYPE_DEFAULT,
                    D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                    D3D12_RESOURCE_STATE_COMMON,
                );
                let back = self.buffer(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
                let mut data = std::ptr::null_mut();
                from.Map(0, None, Some(&mut data)).expect("mapped");
                std::ptr::copy_nonoverlapping(shape.as_ptr(), data.cast::<u32>(), shape.len());
                from.Unmap(0, None);

                let queue: ID3D12CommandQueue =
                    self.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue");
                let memory: ID3D12CommandAllocator =
                    self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
                let list: ID3D12GraphicsCommandList =
                    self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &memory, None).expect("a list");
                self.pass.bind_on(&list);
                let constants = [VERTICES as u32, 8, 0, written as u32];
                list.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
                list.SetComputeRootShaderResourceView(1, from.GetGPUVirtualAddress());
                list.SetComputeRootUnorderedAccessView(2, to.GetGPUVirtualAddress());
                list.Dispatch(1, 1, 1);
                list.ResourceBarrier(&[transition(
                    &to,
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
                list.CopyResource(&back, &to);
                list.Close().expect("closed");
                queue.ExecuteCommandLists(&[Some(list.into())]);
                let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
                queue.Signal(&fence, 1).expect("a signal");
                fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
                let mut data = std::ptr::null_mut();
                back.Map(0, None, Some(&mut data)).expect("mapped");
                let corners = std::slice::from_raw_parts(data.cast::<[u32; 3]>(), VERTICES).to_vec();
                back.Unmap(0, None);
                corners
            }
        }
    }

    #[test]
    fn the_pass_writes_broken_corners_as_asked_and_sound_ones_as_they_are() {
        let _alone = crate::host::software_device_alone();
        let bench = Bench::new();
        let all = [Written::AsRead, Written::NotANumber, Written::OnePoint];
        for order in 0..3 {
            let (offset, scale) = ([-12.5, 40.0, 3.25], [0.001, 0.5, 2.0]);
            let sound: Vec<[u32; 3]> = read(offset, scale, order).iter().map(|p| p.map(f32::to_bits)).collect();
            for written in all {
                let corners = bench.corners(&shape(offset, scale, order), written);
                for (corner, expected) in corners.iter().zip(&sound) {
                    for (a, b) in corner.iter().zip(expected) {
                        let (a, b) = (f32::from_bits(*a), f32::from_bits(*b));
                        assert!((a - b).abs() <= b.abs() * 1e-6, "{written:?}, order {order}: {a} and {b}");
                    }
                }
            }
        }

        let nan = f32::NAN;
        let broken = [
            ([nan, 0.0, 0.0], [1.0; 3]),
            ([0.0, 0.0, nan], [1.0; 3]),
            ([0.0, f32::INFINITY, 0.0], [1.0; 3]),
            ([0.0, 0.0, -2.0e10], [1.0; 3]),
            ([0.0; 3], [nan; 3]),
            ([nan; 3], [f32::NEG_INFINITY; 3]),
        ];
        for (offset, scale) in broken {
            let shape = shape(offset, scale, 2);
            assert_eq!(bench.corners(&shape, Written::OnePoint), [[0; 3]; VERTICES], "{offset:?} {scale:?}");
            assert_eq!(bench.corners(&shape, Written::NotANumber), [[QUIET; 3]; VERTICES], "{offset:?} {scale:?}");
            let sound = |corner: &[u32; 3]| corner.iter().all(|&bits| f32::from_bits(bits).abs() <= 1.0e10);
            assert!(!bench.corners(&shape, Written::AsRead).iter().any(sound), "{offset:?} {scale:?}");
        }
    }
}
