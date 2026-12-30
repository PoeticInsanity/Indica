// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

const IID_DEVICE15: GUID = GUID::from_u128(0x76cff76f_1e9b_4450_8cdc_34f1af788e5b);
const FEATURE_OPTIONS22: D3D12_FEATURE = D3D12_FEATURE(65);
const SRV_DIMENSION_BYTE_OFFSET: D3D12_SRV_DIMENSION = D3D12_SRV_DIMENSION(12);
const BY_ELEMENT_LIMIT: u64 = 0xFFFF_FFC0;

fn view_end(first: u64, count: u32, element: u64) -> u64 {
    first.saturating_add(u64::from(count)).saturating_mul(element)
}

#[repr(C)]
struct ByteOffsetViewDesc {
    format: DXGI_FORMAT,
    dimension: D3D12_SRV_DIMENSION,
    mapping: u32,
    offset: u64,
    size: u64,
    stride: u32,
    flags: D3D12_BUFFER_SRV_FLAGS,
}
const _: () = assert!(size_of::<ByteOffsetViewDesc>() == size_of::<D3D12_SHADER_RESOURCE_VIEW_DESC>());

type TryCreateViewFn =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *const ByteOffsetViewDesc, D3D12_CPU_DESCRIPTOR_HANDLE) -> HRESULT;

struct ByteOffsetViews {
    device: IUnknown,
    create: TryCreateViewFn,
}
unsafe impl Send for ByteOffsetViews {}
unsafe impl Sync for ByteOffsetViews {}

pub(crate) struct Options22 {
    views: bool,
    pub(crate) most_groups: u32,
}

pub(crate) fn options22(device: &ID3D12Device) -> windows::core::Result<Options22> {
    let mut options = [0u32; 4];
    unsafe { device.CheckFeatureSupport(FEATURE_OPTIONS22, options.as_mut_ptr().cast(), size_of_val(&options) as u32) }?;
    let [_, views, most_groups, _] = options;
    Ok(Options22 { views: views != 0, most_groups })
}

fn query_byte_offset_views(device: &ID3D12Device) -> Option<&'static ByteOffsetViews> {
    static BYTE_OFFSET_SUPPORT: OnceLock<Option<ByteOffsetViews>> = OnceLock::new();
    BYTE_OFFSET_SUPPORT
        .get_or_init(|| {
            let asked = options22(device);
            let supported = asked.as_ref().is_ok_and(|options| options.views);
            let mut raw: *mut c_void = std::ptr::null_mut();
            let device15 = unsafe { device.query(&IID_DEVICE15, &mut raw) }
                .ok()
                .ok()
                .filter(|()| !raw.is_null())
                .map(|()| unsafe { IUnknown::from_raw(raw) });
            tracing::info!(
                device15 = device15.is_some(),
                asked = ?asked.as_ref().err(),
                supported,
                "buffer views by byte offset (ID3D12Device15, D3D12_OPTIONS22): without them a view ending past a \
                 buffer's first 4 GiB is refused by Microsoft's runtime, which removes the device"
            );
            let device = device15.filter(|_| supported)?;
            let index = size_of::<ID3D12Device14_Vtbl>() / size_of::<usize>() + 2;
            let create = unsafe { *(*device.as_raw().cast::<*const TryCreateViewFn>()).add(index) };
            Some(ByteOffsetViews { device, create })
        })
        .as_ref()
}

pub(crate) fn available(device: &ID3D12Device) -> bool {
    query_byte_offset_views(device).is_some()
}

pub(crate) fn srv(
    device: &ID3D12Device,
    buffer: &ID3D12Resource,
    desc: &D3D12_SHADER_RESOURCE_VIEW_DESC,
    element: u64,
    at: D3D12_CPU_DESCRIPTOR_HANDLE,
) -> bool {
    let Some(by_offset) = query_byte_offset_views(device).filter(|_| element > 0) else {
        let view = unsafe { desc.Anonymous.Buffer };
        let end = view_end(view.FirstElement, view.NumElements, element);
        if element > 0 && end > BY_ELEMENT_LIMIT {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    end = format_args!("{end:#x}"),
                    first = view.FirstElement,
                    count = view.NumElements,
                    element,
                    "buffer view by element ending past 4 GiB (no byte offset views on this device): made null (said once)"
                );
            });
            crate::submission::descriptor::host::null_buffer_view(at);
            return false;
        }
        unsafe { device.CreateShaderResourceView(buffer, Some(desc), at) };
        crate::diag::view_targets::record_descriptor_write(at, Some(buffer), "as a buffer view");
        return true;
    };
    let view = unsafe { desc.Anonymous.Buffer };
    let by_bytes = ByteOffsetViewDesc {
        format: desc.Format,
        dimension: SRV_DIMENSION_BYTE_OFFSET,
        mapping: desc.Shader4ComponentMapping,
        offset: view.FirstElement * element,
        size: u64::from(view.NumElements) * element,
        stride: view.StructureByteStride,
        flags: view.Flags,
    };
    let made = unsafe { (by_offset.create)(by_offset.device.as_raw(), buffer.as_raw(), &by_bytes, at) };
    if made.is_ok() {
        crate::diag::view_targets::record_descriptor_write(at, Some(buffer), "as a buffer view");
        return true;
    }
    crate::submission::descriptor::host::null_buffer_view(at);
    {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                error = %windows::core::Error::from(made),
                format = desc.Format.0,
                offset = format_args!("{:#x}", by_bytes.offset),
                size = format_args!("{:#x}", by_bytes.size),
                stride = by_bytes.stride,
                flags = by_bytes.flags.0,
                "buffer view by byte offset: refused, made null (said once)"
            );
        });
    }
    false
}
