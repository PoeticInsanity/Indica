// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::structures::{
    ALIGNED, Flags, KINDS, Mode, READ_BACK, REFIT, Shapes, WRITTEN_OUT, builds, bytes, patch, sized, structures, triangles,
};
use super::*;
use crate::submission::barriers::structure_chain;

const TEN: usize = 10;

struct Objects {
    _given: ID3D12Resource,
    geometries: Vec<Vec<D3D12_RAYTRACING_GEOMETRY_DESC>>,
    all: ID3D12Resource,
    scratch: ID3D12Resource,
    at: Vec<[u64; 2]>,
    flags: Flags,
}

struct Filed {
    bytes: ID3D12Resource,
    at: Vec<u64>,
}

fn alike(objects: usize, geometries: usize, side: u32) -> Vec<Vec<u32>> {
    vec![vec![side; geometries]; objects]
}

fn said(objects: &[Vec<u32>]) -> String {
    let one = |sides: &[u32]| {
        let each = 2 * sides[0] * sides[0];
        if let [_] = sides { format!("one geometry of {each} triangles") } else { format!("{} of {each}", sides.len()) }
    };
    let mut groups: Vec<(usize, &[u32])> = Vec::new();
    for sides in objects {
        match groups.last_mut() {
            Some((count, last)) if *last == &sides[..] => *count += 1,
            _ => groups.push((1, sides)),
        }
    }
    let groups: Vec<String> = groups.iter().map(|(count, sides)| format!("{count} of {}", one(sides))).collect();
    format!("objects: {}", groups.join(" and "))
}

fn at(buffer: &ID3D12Resource, offset: u64) -> u64 {
    unsafe { buffer.GetGPUVirtualAddress() + offset }
}

impl Objects {
    fn new(bench: &Bench, objects: &[Vec<u32>], flags: Flags) -> Self {
        let device: ID3D12Device5 = bench.device.cast().expect("a device that builds");
        let mut content: Vec<u8> = Vec::new();
        let mut put = |all: &[u8]| {
            content.resize(content.len().next_multiple_of(ALIGNED as usize), 0);
            let at = content.len() as u64;
            content.extend_from_slice(all);
            at
        };
        let mut placed = |&side: &u32| {
            let (points, indices) = patch(side);
            (put(bytes(&points)), put(bytes(&indices)), side)
        };
        let placed: Vec<Vec<_>> = objects.iter().map(|sides| sides.iter().map(&mut placed).collect()).collect();
        let given = buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, (content.len() as u64).next_multiple_of(ALIGNED));
        bench.sent_to(&given, 0, &content);
        let geometry = |&(points, indices, side): &(u64, u64, u32)| triangles(at(&given, points), at(&given, indices), side);
        let geometries: Vec<Vec<_>> = placed.iter().map(|one| one.iter().map(geometry).collect()).collect();
        let mut room = [0u64; 2];
        let places = geometries.iter().map(|one| {
            let [size, scratch] = sized(&device, &Shapes::bottom(one, flags));
            let next = [room[0] + size, room[1] + scratch];
            std::mem::replace(&mut room, next)
        });
        let places = places.collect();
        let all = structures(&bench.device, room[0]);
        let scratch = buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, room[1]);
        Self { geometries, all, scratch, at: places, flags, _given: given }
    }

    fn build(&self, l: &ID3D12GraphicsCommandList7, more: Flags, apart: bool) {
        for (one, &[place, scratch]) in self.geometries.iter().zip(&self.at) {
            let dest = at(&self.all, place);
            let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: dest,
                Inputs: Shapes::bottom(one, self.flags | more),
                SourceAccelerationStructureData: if more.contains(REFIT) { dest } else { 0 },
                ScratchAccelerationStructureData: at(&self.scratch, scratch),
            };
            unsafe { l.BuildRaytracingAccelerationStructure(&desc, None) };
            if apart {
                record_global(l, structure_chain::AFTER);
            }
        }
    }

    fn filed(&self, bench: &Bench) -> Filed {
        let sizes = buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, ALIGNED);
        let from: Vec<u64> = self.at.iter().map(|&[place, _]| at(&self.all, place)).collect();
        assert!(from.len() <= TEN, "{} objects", from.len());
        let asked = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC {
            DestBuffer: at(&sizes, 0),
            InfoType: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_SERIALIZATION,
        };
        bench.run(|l| unsafe { l.EmitRaytracingAccelerationStructurePostbuildInfo(&asked, &from) });
        bench.run(|l| unsafe { l.CopyBufferRegion(&bench.read, 0, &sizes, 0, (TEN * 16) as u64) });
        let answer: [u64; 2 * TEN] = bench.answer();
        let mut room = 0u64;
        let places = answer.iter().step_by(2).take(from.len()).map(|&bytes| {
            assert!(bytes > 0 && bytes < 64 << 20, "an object takes {bytes} bytes in a file");
            let next = room + bytes.next_multiple_of(ALIGNED);
            std::mem::replace(&mut room, next)
        });
        let places = places.collect();
        Filed { bytes: buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, room), at: places }
    }

    fn carry(&self, l: &ID3D12GraphicsCommandList7, filed: &Filed, mode: Mode) {
        for (&[place, _], &file) in self.at.iter().zip(&filed.at) {
            let (here, there) = (at(&self.all, place), at(&filed.bytes, file));
            let (to, from) = if mode == WRITTEN_OUT { (there, here) } else { (here, there) };
            unsafe { l.CopyRaytracingAccelerationStructure(to, from, mode) };
        }
    }
}

impl Bench {
    fn objects(&self) -> Vec<(String, f64)> {
        let mut rows = Vec::new();
        let mut put = |what: String, ns: f64| {
            assert!(ns.is_finite() && ns >= 0.0, "{what}: {ns}");
            println!("{:10.1} us  {what}", ns / 1000.0);
            rows.push((what, ns));
        };
        let many = alike(TEN, 16, 9);
        let mut frame = alike(TEN - 1, 4, 9);
        frame.extend(alike(1, 18, 26));
        let shapes = [
            alike(TEN, 1, 37),
            alike(TEN, 4, 18),
            many.clone(),
            alike(TEN, 48, 5),
            alike(TEN, 16, 37),
            alike(1, 1, 108),
            alike(1, 18, 26),
            frame.clone(),
        ];
        let (fast_rays, updated, little) = (KINDS[1], KINDS[2], KINDS[3]);
        let none = Flags::default();
        for (kind, flags) in [little, fast_rays] {
            for shape in &shapes {
                let objects = Objects::new(self, shape, flags);
                put(format!("{}, {kind}", said(shape)), self.built(&|l| objects.build(l, none, false)));
            }
        }
        for shape in [&many, &frame] {
            let objects = Objects::new(self, shape, little.1);
            put(format!("{}, one after the other", said(shape)), self.built(&|l| objects.build(l, none, true)));
            self.run(|l| objects.build(l, none, false));
            let filed = objects.filed(self);
            self.run(|l| objects.carry(l, &filed, WRITTEN_OUT));
            put(format!("{}, taken back from a file", said(shape)), self.built(&|l| objects.carry(l, &filed, READ_BACK)));
            let objects = Objects::new(self, shape, updated.1);
            self.run(|l| objects.build(l, none, false));
            put(format!("{}, updated", said(shape)), self.built(&|l| objects.build(l, REFIT, false)));
        }
        rows
    }
}

#[test]
#[ignore = "builds objects of many geometries on the software card, run alone with --ignored --nocapture"]
fn every_object_of_many_geometries_is_built_on_the_software_card() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked();
    assert!(builds(&bench.device), "the software card builds no structure");
    let rows = bench.objects();
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{} errors: {:#?}", errors.len(), &errors[..errors.len().min(8)]);
    assert_eq!(rows.len(), 22, "{}", text(&rows));
}

#[test]
#[ignore = "times the card for a few seconds, run alone with --ignored --nocapture"]
fn what_objects_of_many_geometries_cost_the_card() {
    let device = device(Some(chosen()));
    if !builds(&device) {
        println!("this card builds no structure");
        return;
    }
    let bench = Bench::new(device, Size { items: 1024, lists: 4, runs: 9, warm: Duration::from_millis(150) });
    bench.objects();
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}
