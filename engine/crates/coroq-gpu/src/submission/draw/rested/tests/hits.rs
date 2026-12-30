// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::raytracing::rested::{GATHERED, GATHERS, LAUNCHES, REFLECTED, REFLECTS, SORTED, SORTS, TILES};

const PROBES_SORTED: usize = PASSES.len();
const MIRRORS_SORTED: usize = PASSES.len() + 1;
const HAZE_SORTED: usize = PASSES.len() + 2;
const MIRRORS_PLACED: usize = PASSES.len() + 3;
const A_MATERIAL: u64 = 0x2bf9_1065_944b_cff4;
const RECORD: u64 = 12;
const EACH_SORT: u64 = 0x200;
const PROBES: [u64; 2] = [0x20, 0x1F4];
const MIRRORS: [u64; 2] = [0x220, 0x5F4];
const HAZE: u64 = 0x620;
const TILES_OF_THE_MIRRORS: u64 = 0x860;
const TILES_OF_THE_WATER: u64 = 0x8C0;

struct Scene {
    chain: Chain,
    at: u64,
    programs: [This; 3],
}

#[derive(Clone, Copy)]
enum Step {
    Sorts(usize),
    Gathers,
    Places(u64),
    Shades(u64),
}

const LANDS: [Step; 10] = [
    Step::Sorts(PROBES_SORTED),
    Step::Gathers,
    Step::Sorts(MIRRORS_SORTED),
    Step::Places(TILES_OF_THE_MIRRORS),
    Step::Sorts(HAZE_SORTED),
    Step::Shades(MIRRORS[0]),
    Step::Shades(MIRRORS[1]),
    Step::Shades(HAZE),
    Step::Shades(PROBES[0]),
    Step::Shades(PROBES[1]),
];
const WATERS: [Step; 4] =
    [Step::Sorts(MIRRORS_SORTED), Step::Places(TILES_OF_THE_WATER), Step::Shades(MIRRORS[0]), Step::Shades(MIRRORS[1])];

impl Scene {
    fn made() -> Scene {
        let chain = Chain::made();
        let memory = object(&buffer(BUFFER_BYTES));
        let at = crate::textures::resource::buffer_bytes(memory).expect("a buffer's bytes").0 as u64;
        let made = |program_of: u64| Shader::pipeline_for_test(vec![program(program_of)], None).expect("a pipeline");
        let scene = Scene { chain, at, programs: [SORTS, REFLECTS, A_MATERIAL].map(made) };
        let nothing = std::ptr::null();
        let read = |pass: usize, at: Place, first: u64, bytes: u64| {
            descriptor::create_srv(nothing, memory, &raw(bytes, first), scene.chain.place(pass, at));
        };
        let written = |pass: usize, at: Place, first: u64, bytes: u64| {
            descriptor::create_uav(nothing, memory, nothing, &raw_written(bytes, first), scene.chain.place(pass, at));
        };
        for (pass, first, sorts) in [(PROBES_SORTED, 0, 1), (MIRRORS_SORTED, 1, 2), (HAZE_SORTED, 3, 1)] {
            for n in 0..sorts {
                written(pass, LAUNCHES[n as usize], EACH_SORT * (first + n), EACH_SORT);
                written(pass, SORTED[1 - n as usize], 0x1000 * (1 + first + n), 0x400);
            }
        }
        read(scene.gathers(), GATHERED[0], 0x1000, 0x400);
        REFLECTED.into_iter().zip([0x3000, 0x2000]).for_each(|(at, first)| read(MIRRORS_PLACED, at, first, 0x400));
        written(scene.chain.of(Role::FirstGroupOnly), TILES, 0x800, 0x80);
        scene
    }

    fn gathers(&self) -> usize {
        PASSES.iter().position(|pass| pass.program == GATHERS).expect("the pass that gathers the light's rays")
    }

    fn lists(&self, counts: [u32; 2], lists: &[&[Step]]) -> Vec<Vec<u64>> {
        for (chain, count) in [&rested::LIGHT, &rested::MIRRORS].into_iter().zip(counts) {
            self.chain.says(chain.count_at(), count);
        }
        let new_list = || crate::host::made().expect("WARP").new_list().expect("a list");
        let first = new_list();
        crate::submission::list::copied(&first, self.chain.constants as *mut u8, self.chain.written as *mut u8, ROOM);
        self.chain.bound(self.chain.of(Role::FirstGroupOnly)).dispatch(&first, 1, 1, 1, false);
        drop(first.list.native_section());
        let ran = |steps: &&[Step]| {
            let (list, mut state) = (new_list(), State::default());
            state.set_heaps(&[self.chain.heap]);
            steps.iter().filter_map(|&step| self.step(&mut state, &list, step)).collect()
        };
        lists.iter().map(ran).collect()
    }

    fn step(&self, state: &mut State, list: &HostList, step: Step) -> Option<u64> {
        let [sorts, places, shades] = self.programs;
        let (pass, program, launch) = match step {
            Step::Sorts(pass) => (pass, sorts, None),
            Step::Gathers => (self.gathers(), self.chain.passes[self.gathers()].1, None),
            Step::Places(launch) => (MIRRORS_PLACED, places, Some(launch)),
            Step::Shades(launch) => (MIRRORS_PLACED, shades, Some(launch)),
        };
        (0..2).for_each(|slot| state.set_table(true, slot as u32, self.chain.place(pass, (slot, 0))));
        state.set_pipeline(program);
        match launch {
            Some(launch) => assert!(state.execute_indirect(list, (2, RECORD as u32, 1), self.at + launch, None, self.at)),
            None => state.dispatch(list, 1, 1, 1, false),
        }
        drop(list.list.native_section());
        let calls = calls::taken_of(list.list.lists_for_test()[0].expect("a list"));
        launch.filter(|_| calls.iter().any(|call| matches!(call, Call::Ran("indirect", _))))
    }
}

fn launches(steps: &[Step]) -> Vec<u64> {
    let of = |step: &Step| if let Step::Places(launch) | Step::Shades(launch) = *step { Some(launch) } else { None };
    steps.iter().filter_map(of).collect()
}

#[test]
fn at_rest_what_the_rays_hit_is_not_shaded_and_what_does_not_rest_still_is() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "at_rest_what_the_rays_hit_is_not_shaded_and_what_does_not_rest_still_is",
            true,
        );
    }
    let scene = Scene::made();
    let (whole, rests) = (5, 21);
    let both = [&LANDS[..], &WATERS[..]];
    let in_one = [&LANDS[..], &WATERS[..]].concat();
    let all = both.map(launches);
    let without = |left_out: &[u64]| -> Vec<u64> { all[0].iter().copied().filter(|launch| !left_out.contains(launch)).collect() };
    let pictures = |light: u32, mirrors: u32| {
        rested::LIGHT.picture(light, light == rests);
        rested::MIRRORS.picture(mirrors, mirrors == rests);
    };
    pictures(rests, rests);
    assert_eq!(scene.lists([rests; 2], &both), all, "not asked");
    rested::SHADES.asks();
    for (light, mirrors, left_out) in [
        (whole, whole, vec![]),
        (rests, whole, PROBES.to_vec()),
        (whole, rests, MIRRORS.to_vec()),
        (rests, rests, [PROBES, MIRRORS].concat()),
        (whole, whole, vec![]),
    ] {
        let what = format!("the light at {light}, the mirrors at {mirrors}");
        pictures(light, mirrors);
        let lands = without(&left_out);
        assert_eq!(rested::SHADES.taken(), 0, "{what}");
        assert_eq!(scene.lists([light, mirrors], &both), [lands.clone(), all[1].clone()], "{what}");
        assert_eq!(rested::SHADES.taken(), left_out.len() as u64, "{what}");
        let in_one = scene.lists([light, mirrors], &[&in_one]);
        assert_eq!(in_one, [[lands, all[1].clone()].concat()], "{what}, the water on the same list");
        rested::SHADES.taken();
    }
    pictures(whole, rests);
    rested::MIRRORS.picture(rests + 1, false);
    assert_eq!(scene.lists([whole, rests], &both), all, "a number that is not the newest");
}

#[test]
fn at_rest_a_launch_goes_whole_only_where_no_shading_left_out_would_have_written() {
    const LISTS: u64 = 0x400;
    const BYTES: u64 = 0x80;
    const WRITTEN: Place = (1, 20);
    const TILES_COUNTED: [u64; 2] = [0x3932_709b_61f0_74d0, 0x5e7c_d6d3_557a_6c35];
    const LAUNCHED: [u64; 2] = [0x3499_2f2b_65a7_89a5, 0x3592_426e_3e91_42d8];
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "at_rest_a_launch_goes_whole_only_where_no_shading_left_out_would_have_written",
            true,
        );
    }
    CARD_FOR_TEST.set(u32::MAX).expect("set once");
    let mut scene = Scene::made();
    let numbers = object(&buffer(BUFFER_BYTES));
    let record = buffer_bytes(numbers).expect("a buffer's bytes").0 as u64 + LISTS;
    let used = UsedResource {
        kind: ResourceType::Uav,
        root: RootType::Table,
        table_offset_dwords: WRITTEN.1 as u32 * 8,
        lower_bound: 0,
        stride: 0,
        dwords: 8,
        user_data: 0,
        slot: WRITTEN.0 as u8,
    };
    let shades = program_that_uses(A_MATERIAL, "[numthreads(1, 1, 1)] void main() {}", Vec::new(), vec![used]);
    scene.programs[2] = Shader::pipeline_for_test(vec![shades], None).expect("a pipeline");
    let (whole, rests) = (5, 21);
    rested::LIGHT.picture(whole, false);
    rested::MIRRORS.picture(rests, true);
    rested::SHADES.asks();
    let left_out = |first: u64| {
        let nothing = std::ptr::null();
        descriptor::create_uav(nothing, numbers, nothing, &raw_written(BYTES, first), scene.chain.place(MIRRORS_PLACED, WRITTEN));
        rested::SHADES.taken();
        scene.lists([whole, rests], &[&LANDS]);
        assert_eq!(rested::SHADES.taken(), MIRRORS.len() as u64);
    };
    let counts = || {
        let lists = record..record + BYTES;
        TILES_COUNTED.into_iter().for_each(|pass| counted::ran(pass, |_| Some(lists.clone())));
    };
    let goes_whole = || {
        LAUNCHED.map(|number| {
            let mut state = State::default();
            state.set_pipeline(pipeline(number));
            !state.clamps_in_parts(2, 1, false, record)
        })
    };
    assert_eq!(goes_whole(), [true; 2], "nothing was left out yet");
    left_out(LISTS + BYTES);
    assert_eq!(goes_whole(), [false; 2], "before anything counted for them");
    counts();
    assert_eq!(goes_whole(), [true, false], "what the probes ask for may come from what was left out");
    left_out(LISTS + BYTES);
    assert_eq!(goes_whole(), [true, false], "a shading left out that writes beside the record");
    left_out(LISTS + 4 - BYTES);
    assert_eq!(goes_whole(), [false; 2], "a shading left out that writes over the record");
}
