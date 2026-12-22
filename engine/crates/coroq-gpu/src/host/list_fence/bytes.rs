// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-only

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_PROPERTIES, D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_RESOURCE_DIMENSION_TEXTURE3D,
    ID3D12Heap, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::*;

const PLACEMENT: u64 = 64 << 10;

fn block_of(format: DXGI_FORMAT) -> (u64, u64) {
    match format {
        DXGI_FORMAT_BC1_TYPELESS
        | DXGI_FORMAT_BC1_UNORM
        | DXGI_FORMAT_BC1_UNORM_SRGB
        | DXGI_FORMAT_BC4_TYPELESS
        | DXGI_FORMAT_BC4_UNORM
        | DXGI_FORMAT_BC4_SNORM => (4, 8),
        DXGI_FORMAT_BC2_TYPELESS
        | DXGI_FORMAT_BC2_UNORM
        | DXGI_FORMAT_BC2_UNORM_SRGB
        | DXGI_FORMAT_BC3_TYPELESS
        | DXGI_FORMAT_BC3_UNORM
        | DXGI_FORMAT_BC3_UNORM_SRGB
        | DXGI_FORMAT_BC5_TYPELESS
        | DXGI_FORMAT_BC5_UNORM
        | DXGI_FORMAT_BC5_SNORM
        | DXGI_FORMAT_BC6H_TYPELESS
        | DXGI_FORMAT_BC6H_UF16
        | DXGI_FORMAT_BC6H_SF16
        | DXGI_FORMAT_BC7_TYPELESS
        | DXGI_FORMAT_BC7_UNORM
        | DXGI_FORMAT_BC7_UNORM_SRGB => (4, 16),
        DXGI_FORMAT_R32G32B32A32_TYPELESS
        | DXGI_FORMAT_R32G32B32A32_FLOAT
        | DXGI_FORMAT_R32G32B32A32_UINT
        | DXGI_FORMAT_R32G32B32A32_SINT => (1, 16),
        DXGI_FORMAT_R32G32B32_TYPELESS
        | DXGI_FORMAT_R32G32B32_FLOAT
        | DXGI_FORMAT_R32G32B32_UINT
        | DXGI_FORMAT_R32G32B32_SINT => (1, 12),
        DXGI_FORMAT_R16G16B16A16_TYPELESS
        | DXGI_FORMAT_R16G16B16A16_FLOAT
        | DXGI_FORMAT_R16G16B16A16_UNORM
        | DXGI_FORMAT_R16G16B16A16_UINT
        | DXGI_FORMAT_R16G16B16A16_SNORM
        | DXGI_FORMAT_R16G16B16A16_SINT
        | DXGI_FORMAT_R32G32_TYPELESS
        | DXGI_FORMAT_R32G32_FLOAT
        | DXGI_FORMAT_R32G32_UINT
        | DXGI_FORMAT_R32G32_SINT
        | DXGI_FORMAT_R32G8X24_TYPELESS
        | DXGI_FORMAT_D32_FLOAT_S8X24_UINT
        | DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS
        | DXGI_FORMAT_X32_TYPELESS_G8X24_UINT => (1, 8),
        DXGI_FORMAT_R8G8_TYPELESS
        | DXGI_FORMAT_R8G8_UNORM
        | DXGI_FORMAT_R8G8_UINT
        | DXGI_FORMAT_R8G8_SNORM
        | DXGI_FORMAT_R8G8_SINT
        | DXGI_FORMAT_R16_TYPELESS
        | DXGI_FORMAT_R16_FLOAT
        | DXGI_FORMAT_D16_UNORM
        | DXGI_FORMAT_R16_UNORM
        | DXGI_FORMAT_R16_UINT
        | DXGI_FORMAT_R16_SNORM
        | DXGI_FORMAT_R16_SINT
        | DXGI_FORMAT_B5G6R5_UNORM
        | DXGI_FORMAT_B5G5R5A1_UNORM
        | DXGI_FORMAT_B4G4R4A4_UNORM => (1, 2),
        DXGI_FORMAT_R8_TYPELESS
        | DXGI_FORMAT_R8_UNORM
        | DXGI_FORMAT_R8_UINT
        | DXGI_FORMAT_R8_SNORM
        | DXGI_FORMAT_R8_SINT
        | DXGI_FORMAT_A8_UNORM => (1, 1),
        _ => (1, 4),
    }
}

fn full_chain(width: u64, height: u64, depth: u64) -> u32 {
    64 - width.max(height).max(depth).max(1).leading_zeros()
}

pub(super) fn texture_bytes(desc: &D3D12_RESOURCE_DESC) -> u64 {
    let (block, per_block) = block_of(desc.Format);
    let three_d = desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
    let (width, height) = (desc.Width.max(1), u64::from(desc.Height.max(1)));
    let (depth, layers) = if three_d {
        (u64::from(desc.DepthOrArraySize.max(1)), 1)
    } else {
        (1, u64::from(desc.DepthOrArraySize.max(1)))
    };
    let levels = match desc.MipLevels {
        0 => full_chain(width, height, depth),
        n => u32::from(n).min(full_chain(width, height, depth)),
    };
    let mut bytes = 0u64;
    for level in 0..levels {
        let w = (width >> level).max(1).div_ceil(block);
        let h = (height >> level).max(1).div_ceil(block);
        let d = (depth >> level).max(1);
        bytes = bytes.saturating_add(w.saturating_mul(h).saturating_mul(d).saturating_mul(per_block));
    }
    let samples = u64::from(desc.SampleDesc.Count.max(1));
    bytes.saturating_mul(layers).saturating_mul(samples).max(1).next_multiple_of(PLACEMENT)
}

pub(super) fn resource_bytes(desc: &D3D12_RESOURCE_DESC, reserved: bool) -> u64 {
    if reserved {
        return 0;
    }
    if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
        return desc.Width;
    }
    texture_bytes(desc)
}

fn one_resource(resource: &ID3D12Resource) -> u64 {
    if crate::host::references(resource) > 1 {
        return 0;
    }
    let (desc, reserved) = unsafe {
        let mut heap = D3D12_HEAP_PROPERTIES::default();
        (resource.GetDesc(), resource.GetHeapProperties(Some(&mut heap), None).is_err())
    };
    resource_bytes(&desc, reserved)
}

pub(super) fn held_bytes(object: &dyn std::any::Any) -> u64 {
    if let Some(resource) = object.downcast_ref::<ID3D12Resource>() {
        return one_resource(resource);
    }
    if let Some(resources) = object.downcast_ref::<Vec<ID3D12Resource>>() {
        return resources.iter().map(one_resource).fold(0u64, u64::saturating_add);
    }
    if let Some(heap) = object.downcast_ref::<ID3D12Heap>() {
        return if crate::host::references(heap) > 1 { 0 } else { unsafe { heap.GetDesc() }.SizeInBytes };
    }
    crate::memory::heaps::released_heap_bytes(object).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DIMENSION_TEXTURE2D;

    fn tex(width: u64, height: u32, layers: u16, levels: u16, format: DXGI_FORMAT) -> D3D12_RESOURCE_DESC {
        D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width,
            Height: height,
            DepthOrArraySize: layers,
            MipLevels: levels,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        }
    }

    #[test]
    fn should_count_block_compressed_textures_by_their_blocks() {
        let bc1 = tex(2048, 2048, 1, 12, DXGI_FORMAT_BC1_UNORM);
        let level0 = 512 * 512 * 8;
        let bytes = texture_bytes(&bc1);
        assert!(bytes >= level0 * 4 / 3 && bytes < level0 * 4 / 3 + (128 << 10), "{bytes}");
        let bc7 = tex(1024, 1024, 1, 1, DXGI_FORMAT_BC7_UNORM_SRGB);
        assert_eq!(texture_bytes(&bc7), 1 << 20);
    }

    #[test]
    fn should_round_small_textures_up_to_their_placement() {
        assert_eq!(texture_bytes(&tex(16, 16, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM)), 64 << 10);
        assert_eq!(texture_bytes(&tex(4, 4, 1, 1, DXGI_FORMAT_BC1_UNORM)), 64 << 10);
    }

    #[test]
    fn should_count_layers_samples_and_a_3d_chain() {
        let mut target = tex(1968, 1104, 1, 1, DXGI_FORMAT_R16G16B16A16_FLOAT);
        let one = 1968u64 * 1104 * 8;
        assert_eq!(texture_bytes(&target), one.next_multiple_of(64 << 10));
        target.SampleDesc.Count = 4;
        assert_eq!(texture_bytes(&target), (one * 4).next_multiple_of(64 << 10));
        let cube = tex(512, 512, 6, 1, DXGI_FORMAT_R8G8B8A8_UNORM);
        assert_eq!(texture_bytes(&cube), 6 * 512 * 512 * 4);
        let volume = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE3D,
            ..tex(64, 64, 64, 2, DXGI_FORMAT_R8_UNORM)
        };
        assert_eq!(texture_bytes(&volume), (64 * 64 * 64 + 32 * 32 * 32u64).next_multiple_of(64 << 10));
        let full = tex(256, 256, 1, 0, DXGI_FORMAT_R8G8B8A8_UNORM);
        assert_eq!(texture_bytes(&full), texture_bytes(&tex(256, 256, 1, 20, DXGI_FORMAT_R8G8B8A8_UNORM)));
        assert_eq!(texture_bytes(&full), (87381u64 * 4).next_multiple_of(64 << 10));
    }

    #[test]
    fn should_count_an_object_only_for_its_last_holder() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::*;

        let device = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
            device.expect("WARP device")
        };
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: 4 << 20,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
            ..Default::default()
        };
        let mut heap: Option<ID3D12Heap> = None;
        unsafe { device.CreateHeap(&desc, &mut heap) }.expect("a heap");
        let heap = heap.expect("a heap");
        let buffer = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 1 << 20,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut resource: Option<ID3D12Resource> = None;
        unsafe { device.CreatePlacedResource(&heap, 0, &buffer, D3D12_RESOURCE_STATE_COMMON, None, &mut resource) }
            .expect("a buffer");
        let resource = resource.expect("a buffer");
        let other = resource.clone();
        assert_eq!(held_bytes(&resource), 0, "another holder keeps it");
        assert_eq!(held_bytes(&vec![resource.clone()]), 0);
        drop(other);
        assert_eq!(held_bytes(&resource), 1 << 20);
        drop(resource);
        let other = heap.clone();
        assert_eq!(held_bytes(&heap), 0, "another holder keeps it");
        drop(other);
        assert_eq!(held_bytes(&heap), 4 << 20);
    }

    #[test]
    fn should_count_a_buffer_by_its_width_and_a_reserved_resource_as_nothing() {
        let buffer = D3D12_RESOURCE_DESC { Dimension: D3D12_RESOURCE_DIMENSION_BUFFER, Width: 3 << 20, ..Default::default() };
        assert_eq!(resource_bytes(&buffer, false), 3 << 20);
        assert_eq!(resource_bytes(&buffer, true), 0);
    }
}
