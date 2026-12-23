// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::network::card_of;
use super::places::{TILE, filled};
use super::*;

const ALONE: u64 = 256;
const CROWD: u64 = 32;
const WAYS: [&str; 3] = ["no decision", "a decision with one meeting", "a decision with two meetings"];

const SOURCE: &str = "
cbuffer Words : register(b0) { uint4 words[2]; };
ByteAddressBuffer far : register(t0);
RWByteAddressBuffer written : register(u0);
groupshared uint said[4];
uint step(uint at) { return at * 1664525u + 1013904223u; }
uint work(uint at) {
    at = step(at);
    [loop] for (uint i = 0; i < words[0].w; i++) { at = step(at) + far.Load((at >> words[0].x) << 2); }
    return at;
}
[numthreads(64, 1, 1)]
void none(uint id : SV_DispatchThreadID, uint lane : SV_GroupIndex) {
    uint at = step(id + words[0].z), same = (lane >> 5) + words[0].z;
    [loop] for (uint i = 0; i < words[0].y; i++) { at = work(at); same = step(same) + (same >> 31); }
    written.Store((id & 1023u) * 4u, at + same);
}
[numthreads(64, 1, 1)]
void one(uint id : SV_DispatchThreadID, uint lane : SV_GroupIndex) {
    uint at = step(id + words[0].z), same = (lane >> 5) + words[0].z;
    [loop] for (uint i = 0; i < words[0].y; i++) {
        at = work(at);
        same = step(same);
        uint slot = (i & 1u) << 1;
        said[slot + (lane >> 5)] = same >> 31;
        GroupMemoryBarrierWithGroupSync();
        same += said[slot] | said[slot + 1];
    }
    written.Store((id & 1023u) * 4u, at + same);
}
[numthreads(64, 1, 1)]
void two(uint id : SV_DispatchThreadID, uint lane : SV_GroupIndex) {
    uint at = step(id + words[0].z), same = (lane >> 5) + words[0].z;
    [loop] for (uint i = 0; i < words[0].y; i++) {
        at = work(at);
        same = step(same);
        said[lane >> 5] = same >> 31;
        GroupMemoryBarrierWithGroupSync();
        same += said[0] | said[1];
        GroupMemoryBarrierWithGroupSync();
    }
    written.Store((id & 1023u) * 4u, at + same);
}
";

impl Bench {
    fn meetings(&self) -> Vec<(String, f64)> {
        let bytes = u64::from(self.size.items) * TILE;
        let [noise, place] = [D3D12_HEAP_TYPE_UPLOAD, D3D12_HEAP_TYPE_DEFAULT].map(|kind| buffer(&self.device, kind, bytes));
        filled(&noise, bytes);
        self.run(|l| unsafe { l.CopyBufferRegion(&place, 0, &noise, 0, bytes) });
        let programs = [s!("none"), s!("one"), s!("two")].map(|entry| self.made_of(SOURCE, entry));
        let (seed, crowd) = (Cell::new(0), u64::from(2 * self.size.items));
        let mut rows = Vec::new();
        for reads in [0, 1, 4] {
            for (way, program) in WAYS.iter().zip(&programs) {
                self.warm();
                let alone = self.reads(program, &place, [bytes / 4, 1, ALONE, reads], &seed);
                self.warm();
                let full = self.reads(program, &place, [bytes / 4, crowd, CROWD, reads], &seed);
                rows.push((format!("{reads} reads then {way}, one group of two halves"), alone / ALONE as f64));
                let thousands = (crowd * CROWD) as f64 / 1000.0;
                rows.push((format!("a thousand times {reads} reads then {way}, {crowd} groups"), full / thousands));
            }
        }
        rows
    }
}

#[test]
#[ignore = "two halves of a group that meet on the software card, run alone with --ignored --nocapture"]
fn two_halves_of_a_group_meet_on_the_software_card() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked();
    let table = text(&bench.meetings());
    println!("{table}");
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{} errors: {:#?}", errors.len(), &errors[..errors.len().min(8)]);
    assert_eq!(table.lines().count(), 18, "{table}");
}

#[test]
#[ignore = "times the card for a few seconds, run alone with --ignored --nocapture"]
fn what_a_meeting_of_two_halves_costs_the_card() {
    let bench = Bench::new(device(Some(chosen())), Size { items: 1024, lists: 4, runs: 9, warm: Duration::from_millis(100) });
    let table = text(&bench.meetings());
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("{}\n{table}", card_of(&bench.device));
    println!("right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}
