// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};

use super::super::card::stand_ins::turned;
use super::super::card::{Giver, OBJECT, Part, STREAMED, Taker};
use super::title::{DEPTH, STORES, Shape, TARGET, committed, shaped};
use super::{a_card, played_by_a_process_of_its_own, role, without_a_fault};
use crate::submission::barriers::{LAYOUT_DEPTH_STENCIL_WRITE, LAYOUT_RENDER_TARGET, LAYOUT_UNORDERED_ACCESS};
use crate::textures::resource::{STAND_INS, assume_refused, host_copy, target_format};

const SMALL_ROOM: u64 = 64 << 10;
const READ_BY_SHADERS: u32 = 6;

const RGBA16F: u32 = 10;
const R32G8X24: u32 = 19;
const D32S8: u32 = 20;
const R11G11B10F: u32 = 26;
const R32: u32 = 39;
const D32: u32 = 40;
const R8: u32 = 61;
const BC1: u32 = 71;
const BC5: u32 = 83;
const BC7: u32 = 98;

type Held = BTreeMap<u32, (Part, Vec<u8>)>;

fn parts(device: &ID3D12Device, texture: &ID3D12Resource, class: u32, layout: u32) -> Held {
    let desc = unsafe { texture.GetDesc() };
    let slices = if desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { 1 } else { u32::from(desc.DepthOrArraySize) };
    let planes = if matches!(desc.Format.0 as u32, R32G8X24 | D32S8) { 2 } else { 1 };
    let part = |sub: u32| {
        let (mut footprint, mut rows, mut row) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0, 0u64);
        unsafe { device.GetCopyableFootprints(&desc, sub, 1, 0, Some(&mut footprint), Some(&mut rows), Some(&mut row), None) };
        let shape = footprint.Footprint;
        let part = Part {
            class,
            sub,
            layout,
            format: shape.Format.0 as u32,
            size: [shape.Width, shape.Height, shape.Depth],
            row: row as u32,
            rows,
            owner: 0,
        };
        let texel = |n: u32| (((n * 7 + sub * 131) % 1009) as f32 / 1009.0).to_le_bytes();
        let len = (row as u32 * rows * shape.Depth) as usize;
        let mut data: Vec<u8> = (0..len.div_ceil(4) as u32).flat_map(texel).collect();
        data.truncate(len);
        (sub, (part, data))
    };
    (0..u32::from(desc.MipLevels) * slices * planes).map(part).collect()
}

fn taken(take: impl FnOnce(&mut Taker) -> windows::core::Result<()>) -> Held {
    let read = Mutex::new(Held::new());
    let put = |_: &Part, _: u64, bytes: &[u8]| {
        let (part, data) = Part::read(bytes).expect("a part");
        read.lock().expect("the parts").insert(part.sub, (part, data.to_vec()));
    };
    let mut taker = Taker::new(crate::host::host().expect("a card"), SMALL_ROOM, &put).expect("room");
    take(&mut taker).expect("taken");
    assert_eq!(taker.finished().expect("read back")[2], 0, "nothing is left out");
    read.into_inner().expect("the parts")
}

fn objects_come_back() {
    let host = crate::host::host().expect("a card");
    let cases: [(Shape, u32); 12] = [
        (shaped([128, 128, 1], 1, 28, TARGET | STORES), LAYOUT_RENDER_TARGET),
        (shaped([130, 70, 1], 3, RGBA16F, TARGET), LAYOUT_RENDER_TARGET),
        (shaped([96, 64, 6], 7, R11G11B10F, STORES), LAYOUT_UNORDERED_ACCESS),
        (shaped([256, 128, 1], 1, D32, DEPTH), LAYOUT_DEPTH_STENCIL_WRITE),
        (shaped([256, 128, 1], 1, R32, DEPTH), READ_BY_SHADERS),
        (shaped([200, 120, 4], 1, D32S8, DEPTH), LAYOUT_DEPTH_STENCIL_WRITE),
        (shaped([200, 120, 1], 2, R32G8X24, DEPTH), LAYOUT_DEPTH_STENCIL_WRITE),
        (shaped([64, 64, 1], 7, BC1, 0), READ_BY_SHADERS),
        (shaped([256, 256, 6], 9, BC7, 0), READ_BY_SHADERS),
        (shaped([36, 20, 1], 1, BC5, 0), READ_BY_SHADERS),
        (shaped([512, 1, 1], 1, RGBA16F, STORES), LAYOUT_UNORDERED_ACCESS),
        (shaped([40, 40, 1], 1, R8, 0).in_depth(24, 3), READ_BY_SHADERS),
    ];
    for (n, (shape, layout)) in cases.into_iter().enumerate() {
        let texture = host_copy(committed(&shape)).unwrap_or_else(|| panic!("case {n} on the card"));
        let given = parts(&host.device, &texture.texture, OBJECT, layout);
        let mut giver = Giver::new(host).expect("room");
        for (part, data) in given.values() {
            giver.texture(&texture, part, data).expect("given");
        }
        assert_eq!(giver.finished().expect("sent"), [given.values().map(|(_, data)| data.len() as u64).sum(), 0], "case {n}");
        let back = taken(|taker| taker.texture(OBJECT, 7, &texture));
        println!("case {n}: {} parts of {:?}", given.len(), unsafe { texture.texture.GetDesc() }.Format);
        let layouts = given.values().map(|(part, _)| part.layout).collect::<Vec<_>>();
        let expected = if texture.rest().is_some() { back.values().map(|(part, _)| part.layout).collect() } else { layouts };
        for ((sub, (part, data)), layout) in given.iter().zip(expected) {
            let (part, read) = (Part { layout, ..*part }, &back[sub]);
            assert_eq!(read.0, part, "case {n}, part {sub}");
            assert!(read.1 == *data, "case {n}, part {sub}: the texels");
        }
        assert_eq!(back.len(), given.len(), "case {n}");
    }
}

fn what_a_stand_in_held_comes_back() {
    let host = crate::host::host().expect("a card");
    let held = |shape: &Shape, refused: u8| {
        assume_refused(Some(refused));
        host_copy(committed(shape)).expect("a texture")
    };
    for (own, stand_in) in STAND_INS {
        if target_format(own) != own {
            println!("format {own}: not drawn to by this card");
            continue;
        }
        let shape = shaped([130, 70, 1], 2, own, TARGET);
        let [wide, narrow] = [0b111, 0].map(|refused| held(&shape, refused));
        assume_refused(None);
        let mut told = parts(&host.device, &wide.texture, OBJECT, LAYOUT_RENDER_TARGET);
        for (formats, texture) in [([stand_in, own], &narrow), ([own, stand_in], &wide)] {
            let mut giver = Giver::new(host).expect("room");
            for (part, data) in told.values() {
                giver.texture(texture, part, data).expect("given");
            }
            assert_eq!(giver.finished().expect("sent")[1], 0, "{formats:?}");
            let back = taken(|taker| taker.texture(OBJECT, 7, texture));
            assert_eq!(back.len(), told.len(), "{formats:?}");
            for (sub, (part, data)) in &back {
                assert_eq!(part.format, formats[1]);
                assert!(*data == turned(formats, &told[sub].1).expect("turned"), "{formats:?}, part {sub}");
            }
            told = back;
        }
        println!("format {own}: turned from {stand_in} and back");
    }
}

fn streamed_ones_come_back() {
    let host = crate::host::host().expect("a card");
    let read = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: 256,
        Height: 64,
        DepthOrArraySize: 2,
        MipLevels: 9,
        Format: DXGI_FORMAT(BC7 as i32),
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    let properties = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe {
        let state = D3D12_RESOURCE_STATE_COPY_DEST;
        host.device.CreateCommittedResource(&properties, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).expect("a texture");
    }
    let texture = made.expect("a texture");
    let given = parts(&host.device, &texture, STREAMED, read.0 as u32);
    let mut giver = Giver::new(host).expect("room");
    for (part, data) in given.values() {
        giver.resting(&texture, [D3D12_RESOURCE_STATE_COPY_DEST, read], part, data, Arc::new(())).expect("given");
    }
    assert_eq!(giver.finished().expect("sent")[1], 0);
    for _ in 0..2 {
        assert!(taken(|taker| taker.resting(STREAMED, 7, &texture, read, Arc::new(()))) == given);
    }
}

#[test]
fn what_the_card_holds_comes_back_whatever_the_texture() {
    if role().is_some() {
        a_card();
        objects_come_back();
        what_a_stand_in_held_comes_back();
        streamed_ones_come_back();
        crate::host::host().expect("a card").log_messages();
        return;
    }
    let folder = std::env::temp_dir().join(format!("coroq-tape-held-{}", std::process::id()));
    let told = played_by_a_process_of_its_own("held::what_the_card_holds_comes_back_whatever_the_texture", "held", &folder);
    without_a_fault(&told);
    std::fs::remove_dir_all(&folder).expect("the test's folder");
}
