// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::Block;
use super::super::camera::tests::{Memory, apply, view};
use super::*;
use crate::host::FastSet;

const VIEW: u64 = 0x1000;
const OBJECTS: u64 = 0x10_0000;
const HEAP: u64 = 0x4000_0000;
const RECORDS_OF: [u64; 2] = [0x2_0000, 0x4_0000];
const BLOCKS: [u64; 4] = [0x3_0000, 0x5_0000, 0x6_0000, 0x7_0000];
const EYE: [f32; 3] = [410.25, -96.5, 21.75];
const TILE: [f32; 3] = [26.25, 31.5, 21.75];
const SHIFT: [f32; 3] = [0.21, -0.13, 0.02];
const SIDEWAYS: [[f32; 3]; 3] = [[0.6, 0.0, 0.8], [-0.8, 0.0, 0.6], [0.0, -1.0, 0.0]];

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

fn turned(angle: f32, place: [f32; 3]) -> Pose {
    let (sine, cosine) = angle.sin_cos();
    let [x, y, z] = place;
    Pose::of(&floats(&[cosine, sine, 0.0, 0.0, -sine, cosine, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, y, z, 1.0]))
}

fn camera() -> Camera {
    let minus = EYE.map(|n| -n);
    Camera { minus, tile: TILE, shift: SHIFT, from: SIDEWAYS, now: SIDEWAYS, blocks: FastSet::from_iter([VIEW]), ..Camera::default() }
}

struct Title {
    memory: Memory,
    seen: Seen,
}

impl Title {
    fn of(objects: &[(Pose, Pose)]) -> Title {
        let mut view = vec![0u8; 480];
        view[0xC0..0xCC].copy_from_slice(&floats(&EYE.map(|n| -n)));
        let heap = vec![0u8; 0x10_0000];
        let mut title = Title { memory: Memory::from([(VIEW, view), (HEAP, heap)]), seen: Seen::default() };
        for (n, (now, before)) in objects.iter().enumerate() {
            let at = OBJECTS + 0x100 * n as u64;
            title.memory.insert(at, [now.bytes(), before.bytes()].concat());
            title.seen.objects.push((282, Block { at, len: 128 }, VIEW));
        }
        title.seen.lies_in(HEAP..HEAP + 0x10_0000);
        title
    }

    fn holds(&mut self, at: u64, bytes: &[u8]) {
        let heap = self.memory.get_mut(&HEAP).expect("the heap of the image");
        heap[at as usize..at as usize + bytes.len()].copy_from_slice(bytes);
    }

    fn culls(&mut self, block: u64, counts: [u32; 2], records: u64, tile: [f32; 3]) {
        counts.into_iter().zip(COUNTS).for_each(|(many, at)| self.holds(block - 0x60 + at as u64, &many.to_le_bytes()));
        self.holds(block + 0x04, &(records as u32).to_le_bytes());
        let view: Vec<f32> = SIDEWAYS.iter().flat_map(|&[x, y, z]| [x, y, z, 0.0]).chain([0.0, 0.0, 0.0, 1.0]).collect();
        self.holds(block + 0x0C, &floats(&view));
        self.holds(block + 0xCC, &floats(&tile));
        self.seen.views.push((CULL, Block { at: HEAP + block, len: 456 }, 0));
    }

    fn shown(&self, camera: &Camera) -> (Vec<Patch>, objects::Shown) {
        let mut out = Vec::new();
        let shown = view(&self.memory, &[], |image| objects::patches(image, &self.seen, 0.5, camera, None, &mut out)).expect("read");
        (out, shown)
    }

    fn goes_on(&self) -> Vec<Patch> {
        let (camera, mut out) = (camera(), Vec::new());
        let shown = self.shown(&camera).1;
        view(&self.memory, &[], |image| patches(image, &self.seen, &camera, &shown, &mut out)).expect("read");
        out
    }
}

fn cars() -> [(Pose, Pose); 3] {
    [
        (turned(0.31, [4.0, 9.0, -1.5]), turned(0.29, [3.1, 8.75, -1.5])),
        (turned(1.2, [-6.5, 14.0, -1.25]), turned(1.2, [-6.5, 14.0, -1.25])),
        (turned(-0.7, [0.5, 21.0, -1.75]), turned(-0.7, [0.5, 21.9, -1.75])),
    ]
}

#[test]
fn what_moves_is_culled_where_it_is_drawn_and_the_rest_where_it_stands() {
    let cars = cars();
    let mut title = Title::of(&cars);
    for (n, (now, _)) in cars.iter().enumerate() {
        title.holds(RECORDS_OF[0] + (n * ROWS) as u64, &now.axes());
        title.holds(RECORDS_OF[1] + (n * ROWS) as u64, &now.axes());
    }
    title.culls(BLOCKS[0], [1, 0], RECORDS_OF[0], TILE);
    title.culls(BLOCKS[1], [0, 1], RECORDS_OF[0], TILE);
    title.culls(BLOCKS[2], [3, 0], RECORDS_OF[1], [1.0, 2.0, 3.0]);
    title.culls(BLOCKS[3], [0, 0], RECORDS_OF[1], TILE);

    let place = |n: u64| HEAP + RECORDS_OF[0] + n * ROWS as u64;
    let out = title.goes_on();
    assert_eq!(out.iter().map(|patch| (patch.at, patch.now.len())).collect::<Vec<_>>(), [(place(0), ROWS)], "two are counted");

    title.holds(BLOCKS[1] - 0x40, &2u32.to_le_bytes());
    let out = title.goes_on();
    assert_eq!(out.iter().map(|patch| patch.at).collect::<Vec<_>>(), [place(0), place(2)], "the second one stands still");

    let camera = camera();
    let drawn = title.shown(&camera).0;
    for (n, culled) in [(0, &out[0]), (2, &out[1])] {
        let drawn = drawn.iter().find(|patch| patch.at == OBJECTS + 0x100 * n).expect("it is drawn further on");
        let (drawn, culled) = (Pose::of(&drawn.now), Pose::of_axes(&culled.now));
        let seen_from_the_middle = culled.pushed(SHIFT.map(|n| -f64::from(n)));
        let apart = |a: &[u8], b: &[u8]| {
            let at = |bytes: &[u8], n: usize| f32::from_le_bytes(*bytes[4 * n..].first_chunk().expect("a number"));
            (0..16).map(|n| (at(a, n) - at(b, n)).abs()).fold(0.0, f32::max)
        };
        assert!(apart(&seen_from_the_middle.bytes(), &drawn.bytes()) < 1e-5, "{n}: {seen_from_the_middle:?} is not {drawn:?}");
    }
    apply(&mut title.memory, &out);
}

#[test]
fn nothing_is_written_without_the_heap_of_the_image() {
    let cars = cars();
    let mut title = Title::of(&cars);
    title.holds(RECORDS_OF[0], &cars[0].0.axes());
    title.culls(BLOCKS[0], [1, 0], RECORDS_OF[0], TILE);
    assert_eq!(title.goes_on().len(), 1);
    title.seen.lies_in(0..0);
    assert_eq!(title.goes_on(), []);
    title.seen.lies_in(HEAP..HEAP + RECORDS_OF[0]);
    assert_eq!(title.goes_on(), [], "the block lies past the end");
}
