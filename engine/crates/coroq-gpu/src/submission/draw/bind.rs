// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::RootType;
use windows::core::Interface;

use crate::device::object::This;
use crate::host::HostList;
use crate::pipeline::host::{HostPipeline, Stage};
use crate::pipeline::zones::Lease;

use super::memo::Asker;
use super::roots::{Arg, heap_table_zeros, root_at, root_view, view_bias};
use super::sheet::{self, Sheet, StageReads};
use super::tables::{Way, lists_as_read_now, lists_in_one_pass_now};
use super::{CAST_USE, CastUse, Root, STORES, State, depth_again, depth_first, lists};

mod table_offsets;

const OTHER_FORM: u64 = 0x4d45_5348_4f54_4852;

fn epoch_by_stores() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_EPOCH_BY_STORES").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        tracing::info!(
            on,
            "list caches: {} (COROQ_EPOCH_BY_STORES)",
            if on {
                "only programs that store to buffers or stand in for the title's refresh the list's buffer caches"
            } else {
                "every dispatch and every storing draw refreshes the list's buffer caches"
            }
        );
        on
    })
}

fn walks_ready(list: &HostList, stage: &Stage, compute: bool) -> bool {
    let plan = &stage.plan;
    #[cfg(feature = "diagnostics")]
    if plan.memory || plan.structures {
        crate::raytracing::bvh::walker_bound(&stage.shader.hash);
    }
    if stage.walks_listed {
        crate::raytracing::structures::walks_bound(&stage.shader.hash);
    }
    if stage.heap_structures && !crate::raytracing::structures::heap_structures(list, &stage.shader.hash) {
        return false;
    }
    if plan.memory && !plan.structures {
        let heap = stage.heap_structures;
        if crate::raytracing::structures::walks_unbuilt(&stage.shader.hash, heap) {
            return false;
        }
        if crate::raytracing::bvh::skip_binning(
            &stage.shader.hash, compute, plan.memory, plan.structures, stage.heap_structures,
            crate::pipeline::amd::skip_walk(),
        ) {
            return false;
        }
    }
    true
}

impl State {
    fn bind_heaps<T>(&mut self, mut resolve: impl FnMut(usize) -> Option<T>, bind: impl FnOnce(&[Option<T>])) -> bool {
        if self.host_heaps == self.heaps {
            return true;
        }
        let mut heaps = [None, None];
        let mut count = 0;
        for h in self.heaps.into_iter().filter(|&h| h != 0) {
            let Some(heap) = resolve(h) else { return false };
            heaps[count] = Some(heap);
            count += 1;
        }
        bind(&heaps[..count]);
        self.host_heaps = self.heaps;
        self.host_roots = [0; 2];
        true
    }

    pub(super) fn heaps_set(&mut self, list: &HostList) -> bool {
        self.bind_heaps(
            |h| Some(crate::submission::descriptor::heap(h as This).host()?.heap.clone()),
            |heaps| {
                heaps.iter().flatten().for_each(|h| list.keep(h));
                list.list.set_heaps(heaps, crate::submission::tablefill::plan::enabled());
            },
        )
    }

    pub(crate) fn bind(&mut self, list: &HostList, p: &Lease<'_>, compute: bool) -> bool {
        let _zone = coroq_telemetry::zone_fine!("draw: bind (pipeline, roots, tables)");
        let sheet = sheet::of(p);
        super::program_memory::bound(self.pipeline, p, sheet);
        let bound = self.bind_all(list, (p, sheet), compute);
        self.sent.record_held(list, compute);
        bound
    }

    pub(super) fn bind_twin(&mut self, list: &HostList, p: &HostPipeline) -> bool {
        let bound = self.bind_all(list, (p, None), false);
        self.sent.record_held(list, false);
        bound
    }

    fn bind_all(&mut self, list: &HostList, (p, sheet): (&HostPipeline, Option<&Sheet>), compute: bool) -> bool {
        if list.pass_state_left() {
            self.set_again(list);
        }
        if crate::diag::gpu_markers::on() {
            crate::diag::gpu_markers::phase(list);
        }
        if crate::diag::card_time::read_profile_mode().is_some() {
            let other = crate::diag::turns::other_form();
            let form = if other { OTHER_FORM } else { 0 };
            crate::diag::card_time::mark_pass(
                list,
                p.pso.as_raw() as u64 ^ form,
                self.targets_key ^ form,
                compute,
                || super::indirect::card_name(p),
                || if other { self.targets_name() + crate::diag::card_time::OTHER_FORM } else { self.targets_name() },
            );
        } else if compute || crate::diag::card_time::splits_draws_by_pipeline() {
            crate::diag::card_time::mark(list, p.pso.as_raw() as u64, || super::indirect::card_name(p));
        } else {
            crate::diag::card_time::mark(list, self.targets_key | 2, || self.targets_name());
        }
        if depth_again::on() {
            self.depth_map.worked();
        }
        let twins = if !compute && depth_first::on() { self.depth_first(list, p) } else { None };
        let l = &list.list;
        CAST_USE.with_borrow_mut(CastUse::clear);
        #[cfg(feature = "diagnostics")]
        self.watch_picks(p, compute);
        if !self.heaps_set(list) {
            once!("draw: dropped, a descriptor heap it binds has no host heap yet");
            return false;
        }
        let raw_shadow = if compute && crate::presentation::upscale::raw_shadows::armed() {
            self.raw_chains.bind_pipeline(p)
        } else {
            crate::presentation::upscale::raw_shadows::Bound::default()
        };
        let pso = raw_shadow.pso.as_ref().map_or_else(|| p.bound_pso_in(|| self.beer_draws(compute)), |made| &made.pso);
        let as_translated = raw_shadow.pso.is_none() && p.rr_strip.is_none();
        let way = Way { as_read: as_translated && lists_as_read_now(), one_pass: as_translated && lists_in_one_pass_now() };
        let (raw_pso, raw_root) = (pso.as_raw() as usize, p.root.as_raw() as usize);
        let new_root = self.host_roots[usize::from(compute)] != raw_root;
        let new_pipeline = self.host_pipeline != raw_pso;
        if new_root || new_pipeline {
            let (pso, root) = list.keep_pipeline(pso, &p.root, &p.name);
            if new_root {
                if compute {
                    l.set_compute_root(root);
                } else {
                    l.set_graphics_root(root);
                    if let Some(param) = p.zero_word {
                        l.set_graphics_word(param, 0, 0);
                    }
                }
                self.host_roots[usize::from(compute)] = raw_root;
                self.sent.begin(compute);
            }
            if new_pipeline {
                if let Some(twins) = twins {
                    l.twins(twins);
                }
                if compute {
                    l.compute_pipeline(pso);
                } else if p.mesh && p.emulated.is_none() {
                    l.mesh_pipeline(pso);
                } else {
                    l.graphics_pipeline(pso);
                }
                self.host_pipeline = raw_pso;
            }
        }
        let (mut stores, mut stands_in) = (false, false);
        for k in 0..p.stages.len() {
            let stage = StageReads::of(p, sheet, k);
            if stage.walks() && !walks_ready(list, stage.stage(), compute) {
                return false;
            }
            let writes = stage.stores();
            stores |= writes;
            stands_in |= stage.stands_in();
            STORES.set(writes);
            let writer = super::Writer::bound(list, writes, &stage.stage().shader.hash);
            if writer.is_some() && crate::host::middle::reads_are_noted() {
                let roots = if compute { &self.compute } else { &self.graphics };
                let tables = |root: &Root| if let Root::Table(table) = root { Some(*table) } else { None };
                list.note_drawn_from(&stage.stage().shader.hash, roots.iter().filter_map(tables));
            }
            #[cfg(feature = "diagnostics")]
            crate::diag::null_views::begin_stage_bind();
            let mut made = std::mem::take(&mut self.scratch.made);
            made.clear();
            let list_view = if stage.lists() {
                match self.table_lists(list, stage, compute, way, &mut made) {
                    Some(view) => Some(view),
                    None => {
                        made.clear();
                        made.push((0, u32::MAX));
                        None
                    }
                }
            } else {
                #[cfg(feature = "diagnostics")]
                if !stage.table_used().is_empty() {
                    crate::submission::descriptor::host::drawstat::add(crate::submission::descriptor::host::drawstat::LIST_NONE, 1);
                }
                self.sampler_tables(list, stage.table_used(), compute);
                None
            };
            #[cfg(feature = "diagnostics")]
            crate::diag::null_views::end(stage.stage().shader.stage, &stage.stage().shader.hash);
            STORES.set(true);
            if made.iter().any(|m| m.1 == u32::MAX) {
                once!(
                    "draw: dropped, its tables' lists could not be made (a table nothing described, no scratch memory or \
                     no free slot)"
                );
                return false;
            }
            for (register, &param) in stage.direct_cbvs().iter().enumerate() {
                let gpu = match self.scratch.direct.get(register).copied().unwrap_or(0) {
                    super::tables::direct::UNMADE => None,
                    0 => crate::memory::shadow::zeros(),
                    gpu => Some(gpu),
                };
                let Some(gpu) = gpu else {
                    once!("draw: dropped, a constant view of its tables read directly found no scratch memory for its copy");
                    return false;
                };
                unsafe { self.sent.set(list, compute, param, Arg::Cbv, gpu) };
            }
            if !self.bind_promoted(list, stage, compute) {
                return false;
            }
            let memory = if stage.memory() {
                let writes = writes && stage.stores_by_address();
                let Some(ready) = self.memory_ready(list, compute, writes) else {
                    once!("draw: dropped, its shader reads title memory by address and no view heap holds its views");
                    return false;
                };
                if writes
                    && list.is_noted()
                    && super::Writer::now().stores
                    && crate::host::middle::stores_by_address(&stage.stage().shader)
                {
                    list.note_stores_anywhere();
                }
                Some(ready)
            } else {
                None
            };
            if let Some((param, dwords)) = stage.user_data() {
                let mut values = std::mem::take(&mut self.scratch.values);
                values.clear();
                values.resize(dwords as usize, 0);
                let indexed = table_offsets::enabled();
                for u in stage.user_words() {
                    if let Some(word) = self.launch_runs.word(u.index) {
                        values[u.index as usize] = word;
                        continue;
                    }
                    if u.root == RootType::Other(coroq_shader::emit::USER_VIEW_BIAS) {
                        let roots = if compute { &self.compute } else { &self.graphics };
                        values[u.index as usize] = view_bias(roots, &self.upload_blocks, u.slot, |a| {
                            self.memo.find(a, 1, Asker::ViewBias).map(|s| s.offset(a))
                        });
                        continue;
                    }
                    if let RootType::Other(kind) = u.root {
                        values[u.index as usize] =
                            self.host_word(compute, kind, u.slot, u.dword, memory.as_ref());
                        continue;
                    }
                    let listed =
                        table_offsets::lookup(&made, u.slot, u.root == RootType::Table, indexed);
                    values[u.index as usize] = match listed {
                        Some(offset) => offset,
                        None => self.user_value(compute, u.slot, u.root, u.dword),
                    };
                }
                if raw_shadow.leaf && !values.is_empty() {
                    values[0] = u32::from(crate::presentation::upscale::raw_shadows::sun_leaf_shadows());
                }
                unsafe { self.sent.constants(list, compute, param, &values) };
                if k == 0 && !compute && lists::on() {
                    self.scratch.first.0 = list_view.map_or(0, |view| view.ptr);
                    self.scratch.first.1.clone_from(&values);
                }
                self.scratch.values = values;
            }
            self.scratch.made = made;
            let mut arrays = [None; coroq_shader::emit::sites::RTAS_VIEWS as usize];
            let tabled_srv =
                |slot: u8| crate::pipeline::host::tabled_root_view(false, slot, crate::pipeline::host::bounded_root_srvs());
            for (views, srv) in [(stage.root_cbvs(), false), (stage.root_srvs(), true)] {
                for &(slot, param) in views {
                    if super::promoted::is_promoted_root(srv, slot) {
                        continue;
                    }
                    if srv && slot == super::launch_runs::SLOT {
                        let Some(gpu) = self.launch_runs.table() else { return false };
                        unsafe { self.sent.set(list, compute, param, Arg::Srv, gpu) };
                        continue;
                    }
                    if srv && slot == coroq_shader::emit::SLOT_MEMORY {
                        if let Some(m) = &memory {
                            unsafe { self.sent.set(list, compute, param, Arg::Srv, m.directory) };
                        }
                        continue;
                    }
                    if srv && coroq_shader::emit::sites::is_rtas_slot(slot) {
                        let k = u32::from(slot - coroq_shader::emit::sites::SLOT_RTAS);
                        let title = stage.stage().plan.structure_user[k as usize]
                            .and_then(|(slot, dword)| self.resolve_structure_address(compute, slot, dword));
                        let Some((gpu, array)) = crate::raytracing::structures::structure(list, title, &stage.stage().shader.hash, k)
                        else {
                            return false;
                        };
                        arrays[k as usize] = Some(array);
                        unsafe { self.sent.set(list, compute, param, Arg::Srv, gpu) };
                        continue;
                    }
                    if srv && slot == coroq_shader::emit::SLOT_TABLES {
                        if let Some(handle) = list_view {
                            unsafe { self.sent.set(list, compute, param, Arg::Table, handle.ptr) };
                        }
                        continue;
                    }
                    if srv && slot == coroq_shader::emit::SLOT_STRIDES {
                        let gpu = self.heap_buffers(list).or_else(|| {
                            once!("view heap: a shader picks buffers from one that is not set: zeros bound");
                            heap_table_zeros()
                        });
                        let Some(gpu) = gpu else {
                            return false;
                        };
                        unsafe { self.sent.set(list, compute, param, Arg::Srv, gpu) };
                        continue;
                    }
                    if srv && slot == coroq_shader::emit::SLOT_VIEW_ADDRESSES {
                        let gpu = self.view_addresses(list).or_else(|| {
                            once!("view heap: a shader takes view addresses from one that is not set: zeros bound");
                            heap_table_zeros()
                        });
                        let Some(gpu) = gpu else {
                            return false;
                        };
                        unsafe { self.sent.set(list, compute, param, Arg::Srv, gpu) };
                        continue;
                    }
                    if srv && slot == coroq_shader::emit::SLOT_SHIFTS {
                        let gpu = self.view_shifts(list).or_else(|| {
                            once!("view heap: a shader reads buffers through one that is not set: zeros bound");
                            heap_table_zeros()
                        });
                        let Some(gpu) = gpu else {
                            return false;
                        };
                        unsafe { self.sent.set(list, compute, param, Arg::Srv, gpu) };
                        continue;
                    }
                    let Some(&Root::View(address, size)) = self.roots_ref(compute).get(usize::from(slot))
                    else {
                        once!(slot, "root view: a shader reads one the title did not set");
                        let bound = if !srv {
                            root_at(&mut self.sent, list, Arg::Cbv, None, param, compute)
                        } else if tabled_srv(slot) {
                            self.root_srv_table(list, None, 0, param, compute, false)
                        } else {
                            root_at(&mut self.sent, list, Arg::Srv, None, param, compute)
                        };
                        if !bound {
                            return false;
                        }
                        continue;
                    };
                    if srv {
                        #[cfg(feature = "diagnostics")]
                        crate::diag::null_views::clear();
                        let biased = stage.biased(slot);
                        let bound = if tabled_srv(slot) {
                            self.root_srv_table(list, Some(address), size, param, compute, biased)
                        } else {
                            let gpu = self.root_srv(list, address, size, biased);
                            root_at(&mut self.sent, list, Arg::Srv, gpu, param, compute)
                        };
                        if !bound {
                            return false;
                        }
                        #[cfg(feature = "diagnostics")]
                        crate::diag::null_views::count_null_root(stage.stage().shader.stage, &stage.stage().shader.hash);
                        continue;
                    }
                    let block = self
                        .upload_view(list, address)
                        .map(|(_, _, gpu, _)| gpu)
                        .filter(|gpu| gpu % 256 == 0);
                    let gpu = block.or_else(|| root_view(list, &mut self.memo, address, size));
                    if gpu.is_none() {
                        once!(slot, "root view: a constant buffer view reads memory with no host copy: zeros bound");
                    }
                    if !root_at(&mut self.sent, list, Arg::Cbv, gpu, param, compute) {
                        return false;
                    }
                }
            }
            for &(slot, param) in stage.root_uavs() {
                if crate::raytracing::structures::is_positions_slot(slot) {
                    let gpu = match crate::raytracing::structures::instances_view(slot) {
                        Some(k) => arrays[k],
                        None => crate::raytracing::structures::pool(),
                    };
                    let Some(gpu) = gpu else {
                        once!(slot, "dispatch: dropped, its shader reads positions the host side does not have (or its structure view is not bound)");
                        return false;
                    };
                    unsafe { self.sent.set(list, compute, param, Arg::Uav, gpu) };
                    continue;
                }
                if slot == coroq_shader::emit::sites::SLOT_RT_COUNTS {
                    let Some(gpu) = crate::raytracing::structures::counters() else { return false };
                    unsafe { self.sent.set(list, compute, param, Arg::Uav, gpu) };
                    continue;
                }
                if slot == coroq_shader::emit::SLOT_FAULTS {
                    if let Some(m) = &memory {
                        unsafe { self.sent.set(list, compute, param, Arg::Uav, m.faults) };
                    }
                    continue;
                }
                let address = match self.roots_ref(compute).get(usize::from(slot)) {
                    Some(&Root::View(address, _)) => Some(address),
                    _ => {
                        once!(slot, "root view: a shader writes through one the title did not set");
                        None
                    }
                };
                #[cfg(feature = "diagnostics")]
                crate::diag::null_views::clear();
                if !self.root_uav(list, address, param, compute, writes) {
                    return false;
                }
                #[cfg(feature = "diagnostics")]
                crate::diag::null_views::count_null_root(stage.stage().shader.stage, &stage.stage().shader.hash);
            }
            #[cfg(feature = "diagnostics")]
            if stage.lists() {
                self.trace_diffuse(list, stage.stage(), compute);
            }
        }
        #[cfg(feature = "diagnostics")]
        if CAST_USE.with_borrow(|c| c.both) {
            crate::textures::views::format::both_ways(&p.name);
        }
        let moves_epoch = if epoch_by_stores() { stands_in } else { compute };
        if stores || moves_epoch {
            list.bump_indirect_epoch();
        }
        true
    }

    pub(super) fn user_value(&self, compute: bool, slot: u8, root: RootType, dword: u32) -> u32 {
        match (self.roots_ref(compute).get(usize::from(slot)), root) {
            (Some(Root::Table(handle)), RootType::Table) => match self.heap_of(*handle) {
                Some(heap) => (handle - heap.start) as u32,
                None => {
                    once!(
                        handle = format_args!("{handle:#x}"),
                        "descriptor table: outside the bound heaps, read as 0"
                    );
                    0
                }
            },
            (Some(Root::Constants(c)), RootType::Constants) => {
                c.get(dword as usize).copied().unwrap_or(0)
            }
            (_, RootType::Other(_)) => 0,
            _ => {
                once!(
                    slot,
                    ?root,
                    "root argument: a shader reads one the title did not set, it reads 0"
                );
                0
            }
        }
    }

    fn resolve_structure_address(&self, compute: bool, slot: u8, dword: u32) -> Option<u64> {
        let Some(&Root::Table(table)) = self.roots_ref(compute).get(usize::from(slot)) else {
            return None;
        };
        crate::submission::descriptor::view(table + u64::from(dword) * 4).as_ref().and_then(crate::raytracing::bvh::structure_view)
    }

    pub(super) fn host_word(
        &self,
        compute: bool,
        kind: u32,
        slot: u8,
        dword: u32,
        memory: Option<&crate::memory::by_address::Ready>,
    ) -> u32 {
        use coroq_shader::emit::{
            USER_DIRECT_ROWS, USER_GROUP_BASE, USER_MEMORY_BASE, USER_PROMOTED_SRV_SHIFTS, USER_QUAD_MASK,
            USER_RELIEF_STEPS, USER_VIEW_ADDRESS, USER_VIEW_BIAS,
        };
        if kind == USER_GROUP_BASE {
            return 0;
        }
        if kind == USER_PROMOTED_SRV_SHIFTS {
            return self.promoted.shifts();
        }
        if kind == USER_DIRECT_ROWS {
            return self.direct_rows();
        }
        if kind == USER_QUAD_MASK {
            return self.quad_bits;
        }
        if kind == USER_RELIEF_STEPS {
            return crate::pipeline::relief::word(dword);
        }
        if kind == USER_MEMORY_BASE {
            return memory.map_or(0, |m| m.base);
        }
        if kind == USER_VIEW_BIAS {
            return view_bias(self.roots_ref(compute), &self.upload_blocks, slot, |a| crate::memory::shadow::find(a, 1).map(|s| s.offset(a)));
        }
        if kind.wrapping_sub(coroq_shader::emit::sites::USER_RTAS) < u32::from(coroq_shader::emit::sites::RTAS_VIEWS) {
            return 0;
        }
        if kind != USER_VIEW_ADDRESS && kind != USER_VIEW_ADDRESS + 1 {
            once!(kind, "host value: a shader reads one this build does not know, it reads 0");
            return 0;
        }
        let view = match self.roots_ref(compute).get(usize::from(slot)) {
            Some(&Root::Table(table)) => crate::submission::descriptor::view(table + u64::from(dword) * 4),
            _ => None,
        };
        let address = view
            .as_ref()
            .and_then(|view| {
                crate::submission::descriptor::host::buffer_range(view)
                    .map(|range| range.0)
                    .or_else(|| crate::raytracing::bvh::structure_read_by_a_program(view))
            })
            .unwrap_or(0);
        if address == 0 {
            once!(slot, dword, view = ?view, "buffer view address: a shader takes it of a view that is not there, it reads 0");
        }
        if kind == USER_VIEW_ADDRESS {
            address as u32
        } else {
            (address >> 32) as u32
        }
    }

    fn memory_ready(
        &mut self,
        list: &HostList,
        compute: bool,
        writes: bool,
    ) -> Option<crate::memory::by_address::Ready> {
        let heap = match self.heaps[0] {
            0 => None,
            h => crate::submission::descriptor::heap(h as This).host(),
        }?;
        let mut addresses = std::mem::take(&mut self.scratch.addresses);
        let mut constants = std::mem::take(&mut self.scratch.constants);
        addresses.clear();
        constants.clear();
        for root in self.roots_ref(compute) {
            match root {
                Root::View(address, _) => addresses.push(*address),
                Root::Constants(values) => constants.extend_from_slice(values),
                _ => {}
            }
        }
        let ready = crate::memory::by_address::ready(list, heap, &addresses, &constants, writes);
        self.scratch.addresses = addresses;
        self.scratch.constants = constants;
        ready
    }
}

#[cfg(test)]
mod tests {
    use super::State;

    #[test]
    fn an_incomplete_heap_bind_is_not_kept() {
        let mut state = State::default();
        state.host_heaps = [1, 2];
        state.host_roots = [3, 4];
        state.heaps = [5, 6];
        for missing in [5, 6] {
            assert!(!state.bind_heaps(|h| (h != missing).then_some(h), |_| panic!("a partial bind")));
            assert_eq!(state.host_heaps, [1, 2]);
            assert_eq!(state.host_roots, [3, 4]);
        }
        assert!(state.bind_heaps(Some, |heaps| assert_eq!(heaps, &[Some(5), Some(6)])));
        assert_eq!(state.host_heaps, [5, 6]);
        assert_eq!(state.host_roots, [0; 2]);
        state.host_roots = [7, 8];
        assert!(state.bind_heaps::<usize>(|_| panic!("already bound"), |_| panic!("a repeated bind")));
        assert_eq!(state.host_roots, [7, 8]);
        state.heaps = [0, 6];
        assert!(state.bind_heaps(Some, |heaps| assert_eq!(heaps, &[Some(6)])));
        state.heaps = [0, 0];
        assert!(state.bind_heaps(Some, |heaps| assert!(heaps.is_empty())));
    }
}
