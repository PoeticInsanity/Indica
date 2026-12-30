// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::super::title::{CLOSE, Scene};
use super::super::{Has, a_card, played_by_a_process_of_its_own, role, the_card_traces, without_a_fault};
use super::*;
use structures::unsent_bottoms;

const GUARD: &str = "COROQ_RT_BOTTOMS_SUBMITTED";
const COUNT: &str = "COROQ_RT_BOTTOMS_COUNTED";
const NO_POSITIONS: &str = "COROQ_RT_NO_POSITIONS";
const GUARDED: &str = "run a top level before the list of its bottom levels";
const AS_IT_IS: &str = "run a top level before the list of its bottom levels, with no guard";

pub(in super::super) fn switched(child: &mut std::process::Command, role: &str) {
    if [GUARDED, AS_IT_IS].contains(&role) {
        child.env(GUARD, if role == GUARDED { "1" } else { "0" }).env(COUNT, "1").env(NO_POSITIONS, "0");
    }
}

const SHAPES: usize = 6;
const SHAPE: usize = 0x800;
const PLACES: usize = 0x6000;
const NO_COPY: u32 = u32::MAX;
const FRAMES_LATE: u64 = 3;

pub(super) struct Shapes {
    pub(super) scene: Scene,
    inputs: Buffer,
    scratch: Buffer,
    pub(super) at: [u64; SHAPES],
    pub(super) top: u64,
    tracer: Tracer,
    sent: Cell<u64>,
}

fn waits(list: This) {
    call(list, 26, [1, at(&[2u64, 0, 0, 0])]);
}

impl Shapes {
    pub(super) fn new() -> Shapes {
        Shapes::under(block)
    }

    pub(super) fn under(name: impl Fn() -> u64) -> Shapes {
        crate::raytracing::bvh::now_hooked(0);
        let scene = Scene::new(Has::Nothing);
        scene.filled();
        assert!(crate::host::idle());
        let (memory, _) = reserved(INPUTS + SCRATCH, WRITE_COMBINED);
        let shapes = Shapes {
            scene,
            inputs: Buffer::made(memory, 0, INPUTS, VERTICES, false),
            scratch: Buffer::made(memory, INPUTS, SCRATCH, STORED, true),
            at: std::array::from_fn(|_| name()),
            top: block(),
            tracer: Tracer::new(ACROSS),
            sent: Cell::new(100),
        };
        let mut bytes = vec![0u8; INPUTS as usize];
        for n in 0..SHAPES {
            put(&mut bytes, n * SHAPE, &sheet(n as u64));
        }
        let place = |n: usize| {
            let (x, y) = ((n % 3) as f32 * 0.8 - 0.8, (n / 3) as f32 - 0.5);
            let transform = [[0.7, 0.0, 0.0, x], [0.0, 0.9, 0.0, y], [0.0, 0.0, 1.0, 0.75]];
            Instance { transform, id: n as u32 | 0xff << 24, flags: 0, at: shapes.at[n] }
        };
        put(&mut bytes, PLACES, &std::array::from_fn::<_, SHAPES, _>(place));
        shapes.inputs.written(&bytes);
        shapes
    }

    pub(super) fn built(&self, list: This, shape: usize, times: usize) {
        self.built_as(list, shape, shape, times, TRACED_FAST);
    }

    pub(super) fn built_as(&self, list: This, name: usize, shape: usize, times: usize, flags: u32) {
        let vertex_at = self.inputs.at() + (shape * SHAPE) as u64;
        let sheet = Geometry {
            flags: 1,
            vertex_format: FLOATS3,
            vertices: CORNERS as u32,
            vertex_at,
            stride: POINT as u64,
            ..Default::default()
        };
        let geometries = vec![sheet; times];
        let inputs = Inputs { kind: BOTTOM, flags, count: times as u32, layout: 0, at: at(&geometries[..]) };
        let scratch = self.scratch.at() + name as u64 * SCRATCH_EACH / 2;
        let build = Build { dest: self.at[name], inputs, scratch, ..Default::default() };
        structures::build_structures(list as usize, 1, at(&build) as *const u8);
    }

    pub(super) fn placed(&self, list: This, count: usize) {
        waits(list);
        let inputs =
            Inputs { kind: TOP, flags: TRACED_FAST, count: count as u32, layout: 0, at: self.inputs.at() + PLACES as u64 };
        let top = Build { dest: self.top, inputs, scratch: self.scratch.at() + 3 * SCRATCH_EACH, ..Default::default() };
        structures::build_structures(list as usize, 1, at(&top) as *const u8);
        waits(list);
    }

    pub(super) fn sent(&self, lists: &[This]) {
        call(self.scene.queue, 10, [lists.len() as u64, at(lists)]);
        self.sent.set(self.sent.get() + 1);
        self.scene.ended(self.sent.get());
        assert!(crate::host::idle());
    }

    fn never_sent(&self, guarded: bool) {
        let early = self.scene.opened(0);
        self.built(early, 4, 1);
        self.built(early, 5, 1);
        self.placed(early, SHAPES);
        call(early, CLOSE, []);
        self.sent(&[early]);
        let sent = self.copies(SHAPES);
        assert!(!sent.contains(&NO_COPY), "{sent:x?}");
        let given_up = self.scene.opened(0);
        self.built(given_up, 4, 2);
        self.built(given_up, 5, 2);
        call(given_up, CLOSE, []);
        let stood = structures::recorded::place_of(self.at[4]);
        let again = self.scene.opened(1);
        self.built(again, 4, 2);
        call(again, CLOSE, []);
        assert_eq!(structures::recorded::place_of(self.at[4]), stood, "built again in the same place");
        self.sent(&[again]);
        let list = self.scene.opened(2);
        self.placed(list, SHAPES);
        call(list, CLOSE, []);
        self.sent(&[list]);
        let named = self.copies(SHAPES);
        assert!(named[4] != sent[4], "built by the list that was sent: {named:x?} after {sent:x?}");
        assert_eq!(named[5] == sent[5], guarded, "built again by none that was sent: {named:x?} after {sent:x?}");
        if guarded {
            assert_eq!(self.met(), [0, 1, 2, 3, 4, 5]);
        }
    }

    fn copies(&self, count: usize) -> Vec<u32> {
        let (pool, at) = structures::recorded::copies_of(self.top).expect("the top level stands");
        let bytes = read_back(&pool, at, (count as u64 * 4).next_multiple_of(16));
        bytes.as_chunks::<4>().0[..count].iter().map(|word| u32::from_le_bytes(*word)).collect()
    }

    pub(super) fn met(&self) -> Vec<u32> {
        let ends = self.tracer.traced(self.top);
        let met: BTreeSet<u32> =
            ends.as_chunks::<RAY_BYTES>().0.iter().map(End::read).filter(|end| end.hit).map(|end| end.instance).collect();
        met.into_iter().collect()
    }
}

fn played(guarded: bool) {
    a_card();
    crate::submission::frame::pass_for_test(1);
    let shapes = Shapes::new();
    let list = shapes.scene.opened(0);
    shapes.built(list, 0, 1);
    shapes.built(list, 1, 1);
    shapes.built(list, 2, 1);
    shapes.placed(list, 3);
    call(list, CLOSE, []);
    shapes.sent(&[list]);
    let first = shapes.copies(3);
    assert!(first.iter().collect::<BTreeSet<_>>().len() == 3 && !first.contains(&NO_COPY), "{first:x?}");
    assert_eq!(shapes.met(), [0, 1, 2]);
    assert_eq!(unsent_bottoms::counted_for_test(), [1, 0, 0, 0, 0, 0, 0]);

    unsent_bottoms::renderer_made_again();
    let last = shapes.scene.opened(0);
    shapes.built(last, 2, 2);
    shapes.built(last, 0, 3);
    call(last, CLOSE, []);
    let sooner = shapes.scene.opened(1);
    shapes.placed(sooner, 3);
    call(sooner, CLOSE, []);
    shapes.sent(&[sooner]);
    let ahead = shapes.copies(3);
    crate::submission::frame::pass_for_test(FRAMES_LATE);
    assert_eq!(unsent_bottoms::counted_for_test(), [2, 1, 2, 2, 0, 0, u64::from(guarded)]);
    if guarded {
        assert_eq!(ahead, first, "the shapes sent before");
        assert_eq!(shapes.met(), [0, 1, 2]);
    } else {
        assert!(ahead[0] != first[0] && ahead[2] != first[2], "with no guard it names what is not built yet: {ahead:x?}");
    }
    shapes.sent(&[last]);
    assert_eq!(unsent_bottoms::counted_for_test()[4..6], [1, FRAMES_LATE]);

    let list = shapes.scene.opened(1);
    shapes.placed(list, 3);
    call(list, CLOSE, []);
    shapes.sent(&[list]);
    let built = shapes.copies(3);
    assert!(built[0] != first[0] && built[1] == first[1] && built[2] != first[2], "{built:x?}");
    assert_eq!(shapes.met(), [0, 1, 2]);

    let before = shapes.scene.opened(0);
    shapes.built(before, 3, 1);
    call(before, CLOSE, []);
    let after = shapes.scene.opened(1);
    shapes.placed(after, 4);
    call(after, CLOSE, []);
    shapes.sent(&[before, after]);
    let whole = shapes.copies(4);
    assert!(whole[..3] == built[..] && whole[3] != NO_COPY, "sent in the title's order, nothing is left out: {whole:x?}");
    assert_eq!(shapes.met(), [0, 1, 2, 3]);
    assert_eq!(unsent_bottoms::counted_for_test(), [4, 1, 2, 2, 1, FRAMES_LATE, 2 * u64::from(guarded)]);

    shapes.never_sent(guarded);

    crate::submission::frame::pass_for_test(60);
    let list = shapes.scene.opened(0);
    shapes.placed(list, 4);
    call(list, CLOSE, []);
    shapes.sent(&[list]);
    assert_eq!(shapes.met(), [0, 1, 2, 3]);
    crate::host::host().expect("a card").log_messages();
}

#[test]
fn a_top_level_run_before_the_list_of_its_bottom_levels_names_none_that_is_not_built() {
    const TEST: &str = "rays::two_lists::a_top_level_run_before_the_list_of_its_bottom_levels_names_none_that_is_not_built";
    if let Some((role, _)) = role() {
        return played(role == GUARDED);
    }
    if !the_card_traces() {
        return;
    }
    let folder = std::env::temp_dir().join(format!("coroq-two-lists-{}", std::process::id()));
    for role in [GUARDED, AS_IT_IS] {
        let text = played_by_a_process_of_its_own(TEST, role, &folder);
        without_a_fault(&text);
        assert!(text.contains("frames after the reset of the title's renderer"), "one line for the reset");
    }
    std::fs::remove_dir_all(&folder).expect("the test's own folder");
}
