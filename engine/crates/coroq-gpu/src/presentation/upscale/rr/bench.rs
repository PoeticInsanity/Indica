// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

const SHADER_RESOURCE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(0x40);

pub(crate) struct Bench {
    pub(in crate::presentation::upscale) device: ID3D12Device,
    pub(crate) list: ID3D12GraphicsCommandList,
    _allocator: ID3D12CommandAllocator,
    held: Vec<ID3D12Resource>,
    _alone: std::sync::MutexGuard<'static, ()>,
}

impl Bench {
    pub(in crate::presentation::upscale) fn new() -> Bench {
        let alone = crate::host::software_device_alone();
        let device = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
            device.expect("WARP device")
        };
        Bench::with(device, alone)
    }

    pub(crate) fn on(device: ID3D12Device) -> Bench {
        Bench::with(device, crate::host::software_device_alone())
    }

    fn with(device: ID3D12Device, alone: std::sync::MutexGuard<'static, ()>) -> Bench {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        unsafe {
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("allocator");
            let list = device.CreateCommandList(0, kind, &allocator, None).expect("list");
            Bench { device, list, _allocator: allocator, held: Vec::new(), _alone: alone }
        }
    }

    pub(crate) fn picture<T: Copy>(&mut self, format: DXGI_FORMAT, size: [u32; 2], texel: impl Fn(u32, u32) -> T) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size[0]),
            Height: size[1],
            Format: format,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..one_of_each()
        };
        let picture = self.made(D3D12_HEAP_TYPE_DEFAULT, &desc, D3D12_RESOURCE_STATE_COPY_DEST);
        let rows = rows::<T>(format, size);
        let upload = self.made(D3D12_HEAP_TYPE_UPLOAD, &buffer(&rows), D3D12_RESOURCE_STATE_GENERIC_READ);
        unsafe {
            let mut at = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut at)).expect("mapped");
            for (x, y) in (0..size[1]).flat_map(|y| (0..size[0]).map(move |x| (x, y))) {
                at.byte_add((y * rows.RowPitch) as usize).cast::<T>().add(x as usize).write_unaligned(texel(x, y));
            }
            upload.Unmap(0, None);
            self.list.CopyTextureRegion(&whole(&picture), 0, 0, 0, &placed(&upload, rows), None);
            self.list.ResourceBarrier(&[crate::host::transition(&picture, D3D12_RESOURCE_STATE_COPY_DEST, SHADER_RESOURCE)]);
        }
        self.held.extend([picture.clone(), upload]);
        picture
    }

    pub(crate) fn read<T: Copy>(self, pictures: &[&ID3D12Resource]) -> Vec<Vec<T>> {
        let copies: Vec<_> = pictures
            .iter()
            .map(|picture| {
                let desc = unsafe { picture.GetDesc() };
                let size = [desc.Width as u32, desc.Height];
                let rows = rows::<T>(desc.Format, size);
                let copy = self.made(D3D12_HEAP_TYPE_READBACK, &buffer(&rows), D3D12_RESOURCE_STATE_COPY_DEST);
                unsafe {
                    self.list.ResourceBarrier(&[crate::host::transition(picture, SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                    self.list.CopyTextureRegion(&placed(&copy, rows), 0, 0, 0, &whole(picture), None);
                    self.list.ResourceBarrier(&[crate::host::transition(picture, D3D12_RESOURCE_STATE_COPY_SOURCE, SHADER_RESOURCE)]);
                }
                (copy, rows)
            })
            .collect();
        unsafe {
            self.list.Close().expect("closed");
            let queue: ID3D12CommandQueue = self.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("queue");
            let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
            queue.ExecuteCommandLists(&[Some(self.list.cast().expect("a list"))]);
            queue.Signal(&fence, 1).expect("signal");
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
            self.device.GetDeviceRemovedReason().expect("the device is still there");
            copies
                .iter()
                .map(|(copy, rows)| {
                    let mut at = std::ptr::null_mut();
                    copy.Map(0, None, Some(&mut at)).expect("mapped");
                    let texels = (0..rows.Height)
                        .flat_map(|y| (0..rows.Width).map(move |x| (x, y)))
                        .map(|(x, y)| at.byte_add((y * rows.RowPitch) as usize).cast::<T>().add(x as usize).read_unaligned())
                        .collect();
                    copy.Unmap(0, None);
                    texels
                })
                .collect()
        }
    }

    fn made(&self, heap: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        unsafe { self.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.expect("resource");
        made.expect("resource")
    }
}

fn one_of_each() -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    }
}

fn buffer(rows: &D3D12_SUBRESOURCE_FOOTPRINT) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: u64::from(rows.RowPitch * rows.Height),
        Height: 1,
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..one_of_each()
    }
}

fn rows<T>(format: DXGI_FORMAT, [width, height]: [u32; 2]) -> D3D12_SUBRESOURCE_FOOTPRINT {
    D3D12_SUBRESOURCE_FOOTPRINT {
        Format: format,
        Width: width,
        Height: height,
        Depth: 1,
        RowPitch: (width * size_of::<T>() as u32).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT),
    }
}

fn whole(picture: &ID3D12Resource) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(picture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    }
}

fn placed(buffer: &ID3D12Resource, rows: D3D12_SUBRESOURCE_FOOTPRINT) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(buffer) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: 0, Footprint: rows },
        },
    }
}

pub(super) fn half(bits: u16) -> f32 {
    let (exponent, fraction) = (i32::from(bits >> 10 & 31), f32::from(bits & 1023) / 1024.0);
    let size = if exponent == 0 { fraction * 2f32.powi(-14) } else { (1.0 + fraction) * 2f32.powi(exponent - 15) };
    if bits >> 15 == 0 { size } else { -size }
}
