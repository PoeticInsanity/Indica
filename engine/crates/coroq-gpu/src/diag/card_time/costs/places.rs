// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use windows::core::PCSTR;

use super::*;

pub(super) const TILE: u64 = D3D12_TILED_RESOURCE_TILE_SIZE_IN_BYTES as u64;
const ONE_AFTER_THE_OTHER: u32 = 256;
const AT_ONCE: u32 = 32;

const SOURCE: &str = "
cbuffer Words : register(b0) { uint4 words[2]; };
ByteAddressBuffer far : register(t0);
RWByteAddressBuffer written : register(u0);
[numthreads(64, 1, 1)]
void anywhere(uint id : SV_DispatchThreadID) {
    uint at = (id + words[0].z) * 2654435761u + words[0].z;
    [loop] for (uint i = 0; i < words[0].y; i++) {
        at = at * 1664525u + 1013904223u;
        at += far.Load((at >> words[0].x) << 2);
    }
    written.Store((id & 1023u) * 4u, at);
}
[numthreads(64, 1, 1)]
void together(uint id : SV_DispatchThreadID, uint lane : SV_GroupIndex, uint group : SV_GroupID) {
    uint at = (group + words[0].z) * 2654435761u + words[0].z;
    uint sum = 0;
    [loop] for (uint i = 0; i < words[0].y; i++) {
        at = at * 1664525u + 1013904223u + (sum & 0x80000000u) * 2u;
        sum = far.Load(((at >> words[0].x) & ~63u) * 4u + lane * 4u);
    }
    written.Store((id & 1023u) * 4u, at + sum);
}
";

fn said(bytes: u64) -> String {
    if bytes < 1 << 20 { format!("{} KB", bytes >> 10) } else { format!("{} MB", bytes >> 20) }
}

pub(super) fn filled(place: &ID3D12Resource, bytes: u64) {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    unsafe {
        let mut mapped = std::ptr::null_mut();
        place.Map(0, None, Some(&mut mapped)).expect("mapped");
        for word in std::slice::from_raw_parts_mut(mapped.cast::<u64>(), bytes as usize / 8) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *word = seed;
        }
        place.Unmap(0, None);
    }
}

impl Bench {
    pub(super) fn tiled(
        &self,
        state: D3D12_RESOURCE_STATES,
        from: &[u32],
        piece: u32,
        at_once: usize,
        a_heap: u32,
    ) -> (ID3D12Resource, Vec<ID3D12Heap>) {
        let bytes = from.len() as u64 * TILE;
        let count = (from.len() as u32).div_ceil(a_heap);
        assert!(count == 1 || at_once == 1, "a call names one heap");
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let whole = D3D12_HEAP_DESC {
            SizeInBytes: u64::from(a_heap) * TILE,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
            ..Default::default()
        };
        let heaps: Vec<ID3D12Heap> = (0..count)
            .map(|_| {
                let mut heap: Option<ID3D12Heap> = None;
                unsafe { self.device.CreateHeap(&whole, &mut heap) }.expect("a heap");
                heap.expect("a heap")
            })
            .collect();
        let mut made: Option<ID3D12Resource> = None;
        unsafe { self.device.CreateReservedResource(&desc, state, None, &mut made) }.expect("a reserved buffer");
        let made = made.expect("a reserved buffer");
        let (first, inside): (Vec<u32>, Vec<u32>) = from.iter().step_by(piece as usize).map(|&at| (at, at % a_heap)).unzip();
        let place = |i| D3D12_TILED_RESOURCE_COORDINATE { X: i * piece, ..Default::default() };
        let at: Vec<_> = (0..first.len() as u32).map(place).collect();
        let one = vec![D3D12_TILE_REGION_SIZE { NumTiles: piece, ..Default::default() }; first.len()];
        let (flags, counts) = (vec![D3D12_TILE_RANGE_FLAG_NONE; first.len()], vec![piece; first.len()]);
        for ((at, first), inside) in at.chunks(at_once).zip(first.chunks(at_once)).zip(inside.chunks(at_once)) {
            unsafe {
                self.queue.UpdateTileMappings(
                    &made,
                    at.len() as u32,
                    Some(at.as_ptr()),
                    Some(one.as_ptr()),
                    &heaps[(first[0] / a_heap) as usize],
                    inside.len() as u32,
                    Some(flags.as_ptr()),
                    Some(inside.as_ptr()),
                    Some(counts.as_ptr()),
                    D3D12_TILE_MAPPING_FLAG_NONE,
                );
            }
        }
        (made, heaps)
    }

    pub(super) fn made_of(&self, source: &str, entry: PCSTR) -> ID3D12PipelineState {
        let code = compile(source, entry, s!("cs_5_1")).expect("a shader");
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&self.root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        unsafe { self.device.CreateComputePipelineState::<ID3D12PipelineState>(&desc) }.expect("a pipeline")
    }

    pub(super) fn reads(
        &self,
        program: &ID3D12PipelineState,
        place: &ID3D12Resource,
        [words, groups, steps, each]: [u64; 4],
        seed: &Cell<u32>,
    ) -> f64 {
        self.median(|| {
            seed.set(seed.get().wrapping_add(0x9e37_79b9));
            let given = [32 - words.trailing_zeros(), steps as u32, seed.get(), each as u32];
            self.run(|l| {
                self.ready(l, true);
                unsafe {
                    l.SetComputeRoot32BitConstants(0, 4, given.as_ptr().cast(), 0);
                    l.SetComputeRootShaderResourceView(2, place.GetGPUVirtualAddress());
                    l.SetPipelineState(program);
                }
                self.mark(l, 0);
                unsafe { l.Dispatch(groups as u32, 1, 1) };
                self.mark(l, 1);
            });
            self.ns()
        })
    }

    fn places(&self) -> Vec<(String, f64)> {
        let bytes = u64::from(self.size.items) * TILE;
        let program = |entry| self.made_of(SOURCE, entry);
        let programs = [("anywhere", program(s!("anywhere"))), ("in the same 256 bytes", program(s!("together")))];
        let noise = buffer(&self.device, D3D12_HEAP_TYPE_UPLOAD, bytes);
        filled(&noise, bytes);
        let seed = Cell::new(0);
        let mut rows = Vec::new();
        type Make<'a> = &'a dyn Fn() -> (ID3D12Resource, Vec<ID3D12Heap>);
        let given = |kind| (buffer(&self.device, kind, bytes), Vec::new());
        let tiled = |shuffled| {
            let moved = |i: u32| if shuffled { i.wrapping_mul(40_503) & (self.size.items - 1) } else { i };
            let from: Vec<u32> = (0..self.size.items).map(moved).collect();
            self.tiled(D3D12_RESOURCE_STATE_COMMON, &from, 1, from.len(), self.size.items)
        };
        let places: [(&str, Make<'_>); 5] = [
            ("the card's memory", &|| given(D3D12_HEAP_TYPE_DEFAULT)),
            ("the card's memory the processor writes", &|| given(D3D12_HEAP_TYPE_GPU_UPLOAD)),
            ("the PC's memory", &|| (noise.clone(), Vec::new())),
            ("a reserved buffer, tiles in order", &|| tiled(false)),
            ("a reserved buffer, tiles in disorder", &|| tiled(true)),
        ];
        for (name, make) in places {
            let (place, _heap) = make();
            if place != noise {
                self.run(|l| unsafe { l.CopyBufferRegion(&place, 0, &noise, 0, bytes) });
            }
            for window in [bytes / 512, bytes / 8, bytes] {
                for (how, program) in &programs {
                    let crowd = u64::from(self.size.items / 4);
                    self.warm();
                    let alone = self.reads(program, &place, [window / 4, 1, u64::from(ONE_AFTER_THE_OTHER), 0], &seed);
                    self.warm();
                    let full = self.reads(program, &place, [window / 4, crowd, u64::from(AT_ONCE), 0], &seed);
                    let at = format!("{how} in {} of {name}", said(window));
                    rows.push((format!("a read behind another, one group, {at}"), alone / f64::from(ONE_AFTER_THE_OTHER)));
                    let thousands = (crowd * 64) as f64 * f64::from(AT_ONCE) / 1000.0;
                    rows.push((format!("a thousand reads, {crowd} groups, {at}"), full / thousands));
                }
            }
        }
        rows
    }
}

#[test]
#[ignore = "reads from every place on the software card, run alone with --ignored --nocapture"]
fn every_place_is_read_on_the_software_card() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked();
    let table = text(&bench.places());
    println!("{table}");
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{} errors: {:#?}", errors.len(), &errors[..errors.len().min(8)]);
    assert_eq!(table.lines().count(), 60, "{table}");
}

#[test]
#[ignore = "times the card for a few seconds, run alone with --ignored --nocapture"]
fn what_a_read_costs_the_card_by_place() {
    let bench = Bench::new(device(Some(chosen())), Size { items: 8192, lists: 4, runs: 9, warm: Duration::from_millis(100) });
    let table = text(&bench.places());
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("{table}right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}
