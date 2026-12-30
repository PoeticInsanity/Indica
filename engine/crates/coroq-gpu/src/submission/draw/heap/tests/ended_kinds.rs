// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Weak;

use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::*;
use crate::submission::descriptor::View;
use crate::submission::descriptor::host::HostHeap;
use crate::submission::descriptor::host::shown_kinds::emptied_as_for_test;

const SWITCH: &str = "COROQ_NULL_SLOT_AS_SHOWN";

enum Reads {
    Srv(D3D12_SHADER_RESOURCE_VIEW_DESC),
    Uav(D3D12_UNORDERED_ACCESS_VIEW_DESC),
}

fn buffer_read(stride: u32) -> Reads {
    let flags = if stride == 0 { D3D12_BUFFER_SRV_FLAG_RAW } else { D3D12_BUFFER_SRV_FLAG_NONE };
    Reads::Srv(D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: if stride == 0 { DXGI_FORMAT_R32_TYPELESS } else { DXGI_FORMAT_UNKNOWN },
        ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_SRV { NumElements: 256, StructureByteStride: stride, Flags: flags, ..Default::default() },
        },
    })
}

fn buffer_written(format: DXGI_FORMAT) -> Reads {
    let raw = format == DXGI_FORMAT_R32_TYPELESS;
    Reads::Uav(D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_UAV {
                NumElements: 256,
                Flags: if raw { D3D12_BUFFER_UAV_FLAG_RAW } else { D3D12_BUFFER_UAV_FLAG_NONE },
                ..Default::default()
            },
        },
    })
}

fn volume_written() -> Reads {
    Reads::Uav(D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE3D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture3D: D3D12_TEX3D_UAV { WSize: 8, ..Default::default() } },
    })
}

fn volume() -> This {
    let shape = texture(D3D12_RESOURCE_DIMENSION_TEXTURE3D, 32, 8, 1);
    object(&D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..shape })
}

fn shown_then_ended(heap: This, host: &HostHeap, slot: u32, target: This, reads: &Reads) -> u64 {
    let at = title::heap(heap).end() - u64::from(SLOTS - slot) * 32;
    match reads {
        Reads::Srv(desc) => title::create_srv(NOTHING, target, &words(desc), at),
        Reads::Uav(desc) => title::create_uav(NOTHING, target, std::ptr::null(), &words(desc), at),
    }
    assert!(host.mirror(slot, at, true).is_some() && host.keeps(slot));
    release(target);
    assert!(title::view(at).is_none(), "the view ends with its object");
    assert_eq!(emptied_as_for_test(), None, "slot {slot} still shows it");
    at
}

fn read_as(dimension: D3D12_SRV_DIMENSION) -> Option<View> {
    let mut words = [0; 10];
    words[1] = dimension.0 as u32;
    Some(View::Shader(0, Some(words)))
}

fn written_as(dimension: D3D12_UAV_DIMENSION, format: DXGI_FORMAT) -> Option<View> {
    let mut words = [0; 10];
    (words[0], words[1]) = (format.0 as u32, dimension.0 as u32);
    Some(View::Unordered(0, 0, Some(words)))
}

fn emptied_slots(as_shown: bool) {
    crate::host::install_warp();
    let heap = view_heap(SLOTS, true);
    let host = title::heap(heap).host().expect("a host heap");
    begun_for_test(9);
    let emptied = |expected: Option<View>| if as_shown { expected } else { None };
    let (read, by_byte) = (read_as(D3D12_SRV_DIMENSION_BUFFER), written_as(D3D12_UAV_DIMENSION_BUFFER, DXGI_FORMAT_UNKNOWN));
    let by_format = written_as(D3D12_UAV_DIMENSION_BUFFER, DXGI_FORMAT_R32_FLOAT);
    let cases = [
        (buffer_read(0), read.clone()),
        (buffer_read(16), read),
        (buffer_written(DXGI_FORMAT_R32_TYPELESS), by_byte),
        (buffer_written(DXGI_FORMAT_R32_FLOAT), by_format),
    ];
    for (slot, (reads, expected)) in (0..).zip(cases) {
        let at = shown_then_ended(heap, host, slot, object(&buffer(BUFFER_BYTES)), &reads);
        assert!(host.mirror(slot, at, true).is_none() && !host.keeps(slot));
        assert_eq!(emptied_as_for_test(), emptied(expected), "slot {slot}");
    }
    let (slot, target) = (4, volume());
    let copy = crate::textures::resource::host_copy(target).expect("its host side").texture.as_raw() as usize;
    shown_then_ended(heap, host, slot, target, &volume_written());
    title::let_go_now(&[(copy, title::LetGo { bytes: 0, lists: Weak::new() })].into_iter().collect());
    assert!(!host.keeps(slot), "the card has nothing to finish");
    assert_eq!(emptied_as_for_test(), emptied(written_as(D3D12_UAV_DIMENSION_TEXTURE3D, DXGI_FORMAT_R32_FLOAT)));

    host.make_null_for(slot, &read_as(D3D12_SRV_DIMENSION_RAYTRACING_ACCELERATION_STRUCTURE).expect("a structure's view"));
    unsafe { crate::host::made().expect("a device").device.GetDeviceRemovedReason() }.expect("the card goes on");
}

#[test]
fn a_slot_is_emptied_as_what_it_showed() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_slot_is_emptied_as_what_it_showed", true);
    }
    emptied_slots(true);
}

#[test]
fn without_the_switch_an_ended_slot_is_a_null_texture() {
    if !is_the_child() {
        let name = "without_the_switch_an_ended_slot_is_a_null_texture";
        return in_a_process_with(module_path!(), name, true, &[(SWITCH, "0")]);
    }
    emptied_slots(false);
}
