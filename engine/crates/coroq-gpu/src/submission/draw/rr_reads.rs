// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::device::object::This;
use crate::host::HostList;
use crate::pipeline::host::HostPipeline;
use crate::presentation::upscale::rr::{hit, water};
use crate::submission::descriptor::View;

use super::{Root, State};

impl State {
    pub(super) fn kept_for_reconstruction(&mut self, list: &HostList, p: &HostPipeline) -> bool {
        let Some(program) = p.stages.first().map(|stage| stage.shader.hash.as_str()) else {
            return false;
        };
        let kept = match hit::view(program) {
            Some(distance) => self.reflection_hits(list, distance),
            None if !water::asked() => false,
            None => match hit::water_views(program) {
                Some(views) => hit::asked_on_water() && self.water_hits(list, views),
                None => water::traces(program) && self.water_surface(list),
            },
        };
        if kept {
            self.after_foreign(list);
        }
        kept
    }

    fn reflection_hits(&self, list: &HostList, distance: (usize, u64)) -> bool {
        if !hit::asked() {
            return false;
        }
        let Some(View::Shader(texture, _)) = self.view_read(distance) else {
            return false;
        };
        hit::snapshot(list, texture as This, self.size_read(0))
    }

    fn water_hits(&self, list: &HostList, views: [(usize, u64); 2]) -> bool {
        hit::snapshot_of_the_water(list, views.map(|at| self.texture_read(at)), self.size_read(hit::WATER_SIZE_AT))
    }

    fn water_surface(&self, list: &HostList) -> bool {
        self.texture_read(water::SURFACE_VIEW)
            .zip(self.texture_read(water::DEPTH_VIEW))
            .is_some_and(|(surface, depth)| water::keep(list, surface, depth))
    }

    fn size_read(&self, from: u64) -> Option<[f32; 2]> {
        match self.view_read(hit::SIZE_VIEW)? {
            View::Constant(at, len) => hit::read_size(at, len, from),
            _ => None,
        }
    }

    fn texture_read(&self, at: (usize, u64)) -> Option<This> {
        let view = self.view_read(at)?;
        match crate::submission::descriptor::host::placed_texture(&view).unwrap_or(view) {
            View::Shader(texture, _) => Some(texture as This),
            _ => None,
        }
    }

    fn view_read(&self, (slot, entry): (usize, u64)) -> Option<View> {
        let Some(&Root::Table(table)) = self.roots_ref(true).get(slot) else {
            return None;
        };
        let at = table.checked_add(entry * hit::ENTRY_BYTES)?;
        let heap = self.heap_of(table)?;
        heap.index(at)?;
        if at.checked_add(hit::ENTRY_BYTES)? > heap.end() {
            return None;
        }
        crate::submission::descriptor::view(at)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    use super::super::title_for_test::calls::{self, Call, Shown};
    use super::super::title_for_test::*;
    use super::*;
    use crate::pipeline::Shader;
    use crate::presentation::upscale::{dlss, rr};
    use crate::submission::descriptor;
    use crate::submission::list::missing_tests::program;

    const GROUND: u64 = 0x7188_3e40_620a_567a;
    const WATER: u64 = 0x9a33_a94e_2820_9a2f;
    const TRACE: u64 = 0x0494_59e0_c78e_0d50;
    const ANOTHER: u64 = 0x0123_4567_89ab_cdef;
    const TRACED: [u32; 2] = [40, 24];
    const KEEPS: [u64; 3] = [5, 3, 1];
    const RESOLVES: [u64; 3] = [7, 6, 2];

    fn picture(format: DXGI_FORMAT) -> This {
        let made = object(&D3D12_RESOURCE_DESC {
            Width: TRACED[0].into(),
            Height: TRACED[1],
            Format: format,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..texture(PLANE, 64, 1, 1)
        });
        assert!(crate::textures::resource::host_copy(made).is_some());
        made
    }

    fn read_as(format: DXGI_FORMAT) -> [u32; 10] {
        words(&D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
        })
    }

    struct Reflections {
        heap: This,
        tables: [u64; 2],
        pipelines: Vec<(u64, This)>,
    }

    impl Reflections {
        fn new() -> Self {
            unsafe { std::env::set_var("COROQ_DEFERRED_RECORD", "0") };
            on_warp();
            calls::keep();
            let heap = view_heap(192, true);
            let tables = [0, 160].map(|slot| descriptor::heap(heap).handle(slot).expect("a place of the heap"));
            let entry = |(slot, entry): (usize, u64)| tables[slot] + entry * hit::ENTRY_BYTES;
            let sizes = Box::leak(Box::new([0.0f32; 64]));
            for at in [0, hit::WATER_SIZE_AT as usize / 4] {
                sizes[at..at + 2].copy_from_slice(&TRACED.map(|side| side as f32));
            }
            let from = sizes.as_ptr() as u64;
            let nothing = std::ptr::null();
            descriptor::create_cbv(nothing, &[from as u32, (from >> 32) as u32, 256, 0], entry(hit::SIZE_VIEW));
            let views = hit::water_views(&format!("{WATER:016x}")).expect("the views of the water");
            for (at, format) in views.into_iter().zip([DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32_UINT]) {
                descriptor::create_srv(nothing, picture(format), &read_as(format), entry(at));
            }
            let pipelines = [GROUND, WATER, TRACE, ANOTHER]
                .map(|number| (number, Shader::pipeline_for_test(vec![program(number)], None).expect("a pipeline")));
            Reflections { heap, tables, pipelines: pipelines.into() }
        }

        fn run(&self, number: u64) -> Vec<Call> {
            let &(_, pipeline) = self.pipelines.iter().find(|made| made.0 == number).expect("a pipeline");
            let list = crate::host::made().expect("WARP").new_list().expect("a list");
            let mut state = State::default();
            state.set_heaps(&[self.heap]);
            (0..).zip(self.tables).for_each(|(slot, table)| state.set_table(true, slot, table));
            state.set_pipeline(pipeline);
            let [x, y, z] = RESOLVES.map(|groups| groups as u32);
            state.dispatch(&list, x, y, z, false);
            calls::taken_of(list.list.lists_for_test()[0].expect("a list"))
        }

        fn run_once_made(&self, number: u64) -> Vec<Call> {
            let since = Instant::now();
            loop {
                let made = self.run(number);
                if dispatches(&made).len() > 1 {
                    return made;
                }
                assert!(since.elapsed() < Duration::from_secs(60), "{number:016x}: nothing kept");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn the_card_traces() -> bool {
        use crate::raytracing::structures::{Standing, standing};
        let below = matches!(standing(), Standing::BelowTier11(_));
        if below {
            println!("nothing to try: a card without inline ray tracing has no Ray Reconstruction");
        }
        !below
    }

    fn reconstruction_on() {
        rr::probed(&rr::Probe { available: Some(1), model: true, ..Default::default() });
        rr::set_setting(true);
        dlss::taken_for_test(dlss::DLSS);
        assert!(hit::asked() && water::asked(), "{:?}", crate::raytracing::structures::standing());
    }

    fn dispatches(calls: &[Call]) -> Vec<[u64; 3]> {
        calls.iter().filter_map(|call| if let Call::Ran("dispatch", [x, y, z, ..]) = call { Some([*x, *y, *z]) } else { None }).collect()
    }

    fn of_any_program(mut calls: Vec<Call>) -> Vec<Call> {
        for call in &mut calls {
            if let Call::Pipeline(program) = call {
                *program = 0;
            }
        }
        calls
    }

    fn resolve(calls: &[Call]) -> Shown {
        calls::shown(calls).pop().expect("a dispatch")
    }

    #[test]
    fn only_reconstruction_adds_a_pass_before_the_resolves_of_the_reflections() {
        if !is_the_child() {
            return in_a_process_of_its_own(
                module_path!(),
                "only_reconstruction_adds_a_pass_before_the_resolves_of_the_reflections",
                true,
            );
        }
        unsafe { std::env::set_var("COROQ_RR_HIT_WATER", "1") };
        let title = Reflections::new();
        if !the_card_traces() {
            return;
        }
        let plain = title.run(ANOTHER);
        assert_eq!(dispatches(&plain), [RESOLVES]);
        let off = [GROUND, WATER, TRACE].map(|number| title.run(number));
        for calls in &off {
            assert_eq!(of_any_program(calls.clone()), of_any_program(plain.clone()));
        }
        reconstruction_on();
        for (number, off) in [GROUND, WATER].into_iter().zip(&off) {
            let on = title.run_once_made(number);
            assert_eq!(dispatches(&on), [KEEPS, RESOLVES], "{number:016x}");
            assert_eq!(resolve(&on), resolve(off), "{number:016x}: the title's own program, tables and words");
        }
        assert_eq!(title.run(ANOTHER), plain);
    }

    #[test]
    fn without_its_switch_nothing_is_added_before_the_resolve_of_the_water() {
        if !is_the_child() {
            return in_a_process_of_its_own(
                module_path!(),
                "without_its_switch_nothing_is_added_before_the_resolve_of_the_water",
                true,
            );
        }
        unsafe { std::env::remove_var("COROQ_RR_HIT_WATER") };
        let title = Reflections::new();
        if !the_card_traces() {
            return;
        }
        let off = title.run(WATER);
        reconstruction_on();
        assert_eq!(dispatches(&title.run_once_made(GROUND)), [KEEPS, RESOLVES]);
        assert_eq!(title.run(WATER), off);
    }
}
