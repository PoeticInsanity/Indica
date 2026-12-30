// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashSet};

use super::super::abi::{self, Candidate, Kind};
use super::super::shader::{PROMOTED_CBV_BASE, PROMOTED_SRV_BASE, SLOT_TABLES, USER_PROMOTED_SRV_SHIFTS};
use super::{
    ABI_SHRINK, Bin, Fields, HwStage, Inst, Lower, MEMORY, NULL, Operand, ResourceType, RootType, Source, V,
    env_switch_on, use_weight_at,
};

pub(super) struct Promoted {
    pub(super) cbvs: Vec<(u8, u8, u32)>,
    pub(super) srvs: Vec<(u8, u8, u32, u32)>,
    pub(super) table_srvs: Vec<(u8, u8, u32, u8)>,
    pub(super) bundle: u8,
    pub(super) samplers: Vec<(u8, u8, u32, u8)>,
    pub(super) table_uavs: Vec<(u8, u8, u32, u8)>,
    pub(super) packed_shifts: bool,
}

enum Mode {
    Off,
    All,
    RawOnly,
    TexOnly,
    Cs,
    Ps,
    Hashes(Vec<u64>),
}

fn mode_of(name: &str, kinds: bool) -> Mode {
    let Ok(raw) = std::env::var(name) else {
        return Mode::All;
    };
    let s = raw.trim();
    if s.is_empty() || s == "1" || s.eq_ignore_ascii_case("all") {
        Mode::All
    } else if s == "0" || s.eq_ignore_ascii_case("off") {
        Mode::Off
    } else if kinds && s.eq_ignore_ascii_case("raw") {
        Mode::RawOnly
    } else if kinds && s.eq_ignore_ascii_case("tex") {
        Mode::TexOnly
    } else if s.eq_ignore_ascii_case("cs") {
        Mode::Cs
    } else if s.eq_ignore_ascii_case("ps") {
        Mode::Ps
    } else {
        let hashes: Vec<u64> = s
            .split(',')
            .filter_map(|p| u64::from_str_radix(p.trim().trim_start_matches("0x"), 16).ok())
            .collect();
        if hashes.is_empty() { Mode::Off } else { Mode::Hashes(hashes) }
    }
}

fn stage_promoted(mode: &Mode, stage: HwStage) -> bool {
    match mode {
        Mode::Off => false,
        Mode::All | Mode::RawOnly | Mode::TexOnly => {
            matches!(stage, HwStage::Cs | HwStage::Ps | HwStage::Vs | HwStage::Ms)
        }
        Mode::Cs => stage == HwStage::Cs,
        Mode::Ps => stage == HwStage::Ps,
        Mode::Hashes(hs) => hs.contains(&super::super::by_hash::current_hash()),
    }
}

impl Lower<'_> {
    pub(super) fn promoted_bindings(&self, root_cbvs: &[u8], root_srvs: &[u8]) -> Promoted {
        let mut cbvs: Vec<(u8, u8, u32)> = self
            .promoted_cbvs
            .iter()
            .filter(|&(_, b_reg)| root_cbvs.contains(b_reg))
            .map(|(&(slot, entry), &b_reg)| (b_reg, slot, entry))
            .collect();
        cbvs.sort_unstable_by_key(|&(b_reg, _, _)| b_reg);
        let mut srvs: Vec<(u8, u8, u32, u32)> = self
            .promoted_srvs
            .iter()
            .filter(|&(_, &(t_reg, _))| root_srvs.contains(&t_reg))
            .map(|(&(slot, entry), &(t_reg, max_bytes))| (t_reg, slot, entry, max_bytes))
            .collect();
        srvs.sort_unstable_by_key(|&(t_reg, _, _, _)| t_reg);
        let emitted_table_srvs: HashSet<u8> = self.s.table_srvs.iter().map(|r| r.0).collect();
        let mut table_srvs: Vec<(u8, u8, u32, u8)> = self
            .promoted_table_srvs
            .iter()
            .filter(|&(_, &(t_reg, _, _))| emitted_table_srvs.contains(&t_reg))
            .map(|(&(slot, entry), &(t_reg, encoded_shape, _))| (t_reg, slot, entry, encoded_shape))
            .collect();
        table_srvs.sort_unstable_by_key(|&(t_reg, _, _, _)| t_reg);
        let bundle = self
            .bundle_first
            .map_or(0, |first| table_srvs.iter().filter(|e| e.0 >= first).count().min(255) as u8);
        let samplers: Vec<(u8, u8, u32, u8)> = self
            .promoted_sampler_tables
            .iter()
            .copied()
            .filter(|&(first, _, _, count)| {
                self.s
                    .table_samplers
                    .iter()
                    .any(|r| r.0 >= first && u32::from(r.0) < u32::from(first) + u32::from(count))
            })
            .collect();
        let emitted_table_uavs: HashSet<u8> = self.s.table_uavs.iter().map(|r| r.0).collect();
        let mut table_uavs: Vec<(u8, u8, u32, u8)> = self
            .promoted_table_uavs
            .iter()
            .filter(|&(_, &(u_reg, _, _))| emitted_table_uavs.contains(&u_reg))
            .map(|(&(slot, entry), &(u_reg, encoded_shape, _))| (u_reg, slot, entry, encoded_shape))
            .collect();
        table_uavs.sort_unstable_by_key(|&(u_reg, _, _, _)| u_reg);
        Promoted {
            cbvs,
            srvs,
            table_srvs,
            bundle,
            samplers,
            table_uavs,
            packed_shifts: self.packed_shifts && root_srvs.contains(&SLOT_TABLES),
        }
    }

    pub(super) fn promoted_handle(&mut self, src: &Source, sampler: bool, props: (u32, u32)) -> Option<V> {
        if sampler {
            if self.promoted_samplers.is_empty() {
                return None;
            }
            let cmp = props.0 & 0x8000 != 0;
            let place = self.sampler_place(src)?;
            let &(s_reg, as_cmp) = self.promoted_samplers.get(&place)?;
            if let (u8::MAX, slot) = place {
                self.s.m.bind_sampler(s_reg, slot);
            }
            return (as_cmp == cmp).then(|| self.s.table_sampler_handle(s_reg, cmp));
        }
        if props.0 & 0x1000 != 0
            && let Some((u_reg, shape, props1)) = self.promoted_table_uav_info(src)
            && props == (u32::from(shape) | 0x1000, props1)
        {
            return Some(self.s.table_uav_handle(u_reg, props));
        }
        if props == (11, 0)
            && let Some(t_reg) = self.promoted_srv_reg(src)
        {
            return Some(self.s.root_srv_handle(t_reg));
        }
        if let Some((t_reg, shape, props1)) = self.promoted_table_srv_info(src)
            && props == (u32::from(shape), props1)
        {
            return Some(self.s.table_srv_handle(t_reg, props));
        }
        None
    }

    pub(super) fn promoted_shift_field(&self, src: &Source) -> Option<u32> {
        if let Some(t_reg) = self.promoted_srv_reg(src) {
            Some(u32::from(t_reg - PROMOTED_SRV_BASE))
        } else if let Some((t_reg, 11, 0)) = self.promoted_table_srv_info(src) {
            Some(u32::from(15u8.saturating_sub(t_reg)))
        } else if let Some((u_reg, 11, 0)) = self.promoted_table_uav_info(src) {
            Some(u32::from(15u8.saturating_sub(self.raw_uav_shift_base).saturating_sub(u_reg)))
        } else {
            None
        }
    }

    pub(super) fn promoted_shift(&mut self, k: u32) -> V {
        let packed = self.host_word(RootType::Other(USER_PROMOTED_SRV_SHIFTS), 0, 0);
        let c = self.cur;
        if k == 0 {
            let m3 = self.s.m.i32(3);
            let two = self.s.m.i32(2);
            let lo = self.s.m.bin(c, Bin::And, packed, m3);
            self.s.m.bin(c, Bin::Shl, lo, two)
        } else if k == 1 {
            let m12 = self.s.m.i32(12);
            self.s.m.bin(c, Bin::And, packed, m12)
        } else {
            let s = self.s.m.i32(2 * k - 2);
            let m12 = self.s.m.i32(12);
            let r = self.s.m.bin(c, Bin::LShr, packed, s);
            self.s.m.bin(c, Bin::And, r, m12)
        }
    }

    pub(super) fn promoted_srv_reg(&self, src: &Source) -> Option<u8> {
        let place = self.promoted_place(src)?;
        self.promoted_srvs.get(&place).map(|&(t_reg, _)| t_reg)
    }

    pub(super) fn promoted_table_srv_info(&self, src: &Source) -> Option<(u8, u8, u32)> {
        let place = self.promoted_place(src)?;
        self.promoted_table_srvs
            .get(&place)
            .map(|&(t_reg, encoded_shape, props1)| (t_reg, encoded_shape & 0x7F, props1))
    }

    pub(super) fn promoted_table_uav_info(&self, src: &Source) -> Option<(u8, u8, u32)> {
        if self.promoted_table_uavs.is_empty() {
            return None;
        }
        let place = self.promoted_place(src)?;
        self.promoted_table_uavs
            .get(&place)
            .map(|&(u_reg, encoded_shape, props1)| (u_reg, encoded_shape & 0x7F, props1))
    }

    pub(super) fn promoted_cbv_reg(&self, src: &Source) -> Option<u8> {
        let place = self.promoted_place(src)?;
        self.promoted_cbvs.get(&place).copied()
    }

    fn promoted_place(&self, src: &Source) -> Option<(u8, u32)> {
        let Source::Loaded { load, .. } = src else {
            return None;
        };
        if self.x.res.waterfall.loads.contains(load) {
            return None;
        }
        let (slot, dword) = self.table_place(src)?;
        (dword % 8 == 0).then_some((slot, dword / 8))
    }

    fn sampler_place(&self, src: &Source) -> Option<(u8, u32)> {
        let Source::Loaded { load, first } = src else {
            return None;
        };
        if self.x.res.waterfall.loads.contains(load) {
            return None;
        }
        let li: &Inst = &self.x.p.blocks[load.0].insts[load.1];
        let Fields::Smem { soffset, .. } = &li.fields else {
            return None;
        };
        if let Some((slot, dword)) = self.table_place(src) {
            if !matches!(soffset, Operand::Scalar { code: NULL, .. }) {
                return None;
            }
            return (dword % 4 == 0).then_some((slot, dword / 4));
        }
        let a = self.scalar.get(load)?;
        if a.dynamic.is_none() && self.x.native.layout.get(a.param).map(|p| p.root) == Some(RootType::SamplerHeap) {
            let byte_off = a.offset.wrapping_add(4 * u32::from(*first));
            if byte_off.is_multiple_of(16) && byte_off < 0x8000 {
                return Some((u8::MAX, byte_off / 16));
            }
        }
        None
    }

    fn places_read_as_numbers(&self, banned: &mut HashSet<(u8, u32)>) {
        for &load_site in self.scalar.keys() {
            let load_inst = &self.x.p.blocks[load_site.0].insts[load_site.1];
            if self.read_as_numbers(load_site, load_inst) {
                for first in (0u8..16).step_by(4) {
                    let probe = Source::Loaded { load: load_site, first };
                    if let Some((slot, dword)) = self.table_place(&probe)
                        && dword % 8 == 0
                    {
                        banned.insert((slot, dword / 8));
                    }
                }
            }
        }
    }

    fn ban_leaves(&self, src: &Source, banned: &mut HashSet<(u8, u32)>) {
        for leaf in src.leaves() {
            if let Some((slot, dword)) = self.table_place(leaf)
                && dword % 8 == 0
            {
                banned.insert((slot, dword / 8));
            }
        }
    }

    fn sampler_candidates(&self, depth: Option<&[u32]>) -> BTreeMap<u8, BTreeMap<u32, (u64, Option<bool>)>> {
        let mut tables: BTreeMap<u8, BTreeMap<u32, (u64, Option<bool>)>> = BTreeMap::new();
        for (b, block) in self.x.p.blocks.iter().enumerate() {
            for (i, inst) in block.insts.iter().enumerate() {
                let Some(&src) = self.descriptors.get(&((b, i), true)) else {
                    continue;
                };
                let Some((slot, k)) = self.sampler_place(src) else {
                    continue;
                };
                let cmp = matches!(inst.name(), "image_sample_c" | "image_sample_c_cl" | "image_sample_c_lz");
                let e = tables.entry(slot).or_default().entry(k).or_insert((0, Some(cmp)));
                e.0 = e.0.saturating_add(use_weight_at(depth, b));
                if e.1 != Some(cmp) {
                    e.1 = None;
                }
            }
        }
        tables
    }

    fn table_uav_candidates(&self, depth: Option<&[u32]>, allow_raw: bool) -> Vec<((u8, u32), (u64, (u8, u32)))> {
        let mut stats: BTreeMap<(u8, u32), (u64, (u8, u32))> = BTreeMap::new();
        let mut banned: HashSet<(u8, u32)> = HashSet::new();
        for &(slot, dword) in &self.halves_only {
            if dword % 8 == 0 {
                banned.insert((slot, dword / 8));
            }
        }
        self.places_read_as_numbers(&mut banned);
        let typed_atomics = super::intel::intel_profile().table_atomics();
        for (b, block) in self.x.p.blocks.iter().enumerate() {
            for (i, inst) in block.insts.iter().enumerate() {
                let Some(&src) = self.descriptors.get(&((b, i), false)) else {
                    continue;
                };
                let name = inst.name();
                let cand: Option<(u8, u32)> = match &inst.fields {
                    Fields::Image { dim, tfe, lwe, dmask, .. } if !*tfe && !*lwe && !name.starts_with("image_atomic_") => {
                        let store = name == "image_store";
                        let uav = store || self.used_kind(src).is_some_and(|u| u.kind == ResourceType::Uav);
                        let shape = match dim {
                            0 => Some(1u8),
                            1 => Some(2u8),
                            2 => Some(4u8),
                            4 => Some(6u8),
                            5 => Some(7u8),
                            _ => None,
                        };
                        let load = matches!(name, "image_load" | "image_load_mip");
                        match shape {
                            Some(shape) if uav && store && *dmask == 0xF => Some((shape, 0x409)),
                            Some(shape) if uav && load => Some((shape, 0x409)),
                            Some(shape) if uav && name == "image_get_resinfo" => Some((shape, 0x409)),
                            _ => None,
                        }
                    }
                    Fields::Buffer {
                        offen,
                        idxen,
                        offset,
                        format,
                        lds,
                        tfe,
                        ..
                    } if !*lds && !*tfe => {
                        let store = name.starts_with("buffer_store_");
                        let atomic = name.starts_with("buffer_atomic_");
                        let is_load = name.starts_with("buffer_load_")
                            || (format.is_some() && name.starts_with("tbuffer_load_format_"));
                        let used = self.used_kind(src);
                        let is_cbv = used.is_some_and(|u| u.kind == ResourceType::Cbv);
                        let uav = !is_cbv && (store || atomic || used.is_some_and(|u| u.kind == ResourceType::Uav));
                        if !uav {
                            None
                        } else {
                            let typed = name.contains("_format_") && format.is_none();
                            if !typed || format.is_some() {
                                let stride_ok = !*idxen
                                    || (format.is_none()
                                        && used.is_some_and(|u| {
                                            u.stride == 1 || (u.stride >= 4 && u.stride.is_multiple_of(4))
                                        }));
                                (allow_raw && (store || (atomic && !typed_atomics) || is_load) && stride_ok)
                                    .then_some((11u8, 0u32))
                            } else if format.is_none() && !*offen && *offset == 0 && !atomic {
                                let d16 = name.contains("_format_d16_");
                                let scalar_uint = !d16
                                    && used.is_some_and(|u| {
                                        u.kind == ResourceType::Uav
                                            && super::super::by_hash::current_lowering().uint_buffer
                                                == Some((u.user_data, u.table_offset_dwords))
                                            && self
                                                .table_place(src)
                                                .is_some_and(|(_, dword)| dword == u.table_offset_dwords)
                                    });
                                if (store || is_load) && !d16 && !scalar_uint && self.half_place(src, inst).is_none() {
                                    Some((10u8, 0x409))
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        }
                    }
                    _ => None,
                };
                if let Some(kind) = cand
                    && let Source::Loaded { load, .. } = src
                    && !self.x.res.waterfall.loads.contains(load)
                    && let Some((slot, dword)) = self.table_place(src)
                    && dword % 8 == 0
                {
                    let key = (slot, dword / 8);
                    let weight = use_weight_at(depth, b);
                    match stats.get_mut(&key) {
                        Some((score, existing)) => {
                            if *existing != kind {
                                banned.insert(key);
                            } else {
                                *score = score.saturating_add(weight);
                            }
                        }
                        None => {
                            stats.insert(key, (weight, kind));
                        }
                    }
                } else {
                    self.ban_leaves(src, &mut banned);
                }
            }
        }
        stats.into_iter().filter(|(k, _)| !banned.contains(k)).collect()
    }

    pub(super) fn plan_unified(&mut self) {
        if !super::super::promote_bindings_enabled() {
            return;
        }
        let stage = self.x.native.stage;
        let cap = match stage {
            HwStage::Cs => super::super::stage_root_cap(stage) - 4,
            HwStage::Ps | HwStage::Vs | HwStage::Ms => super::super::stage_root_cap(stage),
            _ => return,
        };
        let budget = cap.saturating_sub(self.abi_fixed_dwords());
        if budget == 0 {
            return;
        }
        let depth = abi::loop_depths(&self.x.p.blocks);
        let depth = Some(&depth[..]);
        let bounded = super::super::by_hash::current_lowering().bounded_scalar_reads;
        let (allow_raw, allow_tex) = self.table_srv_promotion().unwrap_or((false, false));
        let allow_raw = allow_raw && !bounded;
        let mut candidates: Vec<Candidate> = Vec::new();
        if self.cbv_promotion_on() {
            for (place, uses) in self.cbv_candidates(depth) {
                candidates.push(Candidate { place, kind: Kind::Cbv, weight: uses.saturating_mul(4) });
            }
        }
        let mut taken: HashSet<(u8, u32)> = candidates.iter().map(|c| c.place).collect();
        if self.srv_promotion_on() {
            for (place, (uses, max_bytes)) in self.const_srv_candidates(taken.clone(), depth) {
                static LIMIT: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
                let threshold = *LIMIT.get_or_init(|| {
                    std::env::var("COROQ_BOUNDED_ROOT_BYTES").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0)
                });
                let kind = if allow_raw && threshold > 0 && max_bytes >= threshold {
                    Kind::Raw
                } else {
                    Kind::ConstRaw { max_bytes }
                };
                candidates.push(Candidate { place, kind, weight: uses.saturating_mul(3) });
                taken.insert(place);
            }
        }
        if allow_raw || allow_tex {
            for (place, (weight, (shape, props1))) in self.table_srv_candidates(HashSet::new(), depth) {
                if taken.contains(&place) {
                    continue;
                }
                if shape == 11 {
                    if allow_raw {
                        candidates.push(Candidate { place, kind: Kind::Raw, weight });
                    }
                } else if allow_tex {
                    candidates.push(Candidate { place, kind: Kind::View { shape, props1 }, weight });
                }
            }
        }
        let root_descriptors = self.x.native.layout.iter().filter(|e| e.root == RootType::Descriptor).count();
        let uavs = if abi::promote_table_uavs() && matches!(stage, HwStage::Cs | HwStage::Ps) && !self.s.ordered_views {
            abi::MOST_UAVS.saturating_sub(root_descriptors)
        } else {
            0
        };
        if uavs > 0 {
            for (place, (weight, (shape, props1))) in self.table_uav_candidates(depth, allow_raw) {
                let w = if shape == 11 { weight.saturating_mul(2) } else { weight };
                candidates.push(Candidate { place, kind: Kind::Uav { shape, props1 }, weight: w });
            }
        }
        let sampler_tables = if abi::promote_samplers() { self.sampler_candidates(depth) } else { BTreeMap::new() };
        for (&slot, samplers) in &sampler_tables {
            let kept: Vec<(u32, u64)> = samplers.iter().filter(|(_, v)| v.1.is_some()).map(|(&k, v)| (k, v.0)).collect();
            let (Some(&(first, _)), Some(&(last, _))) = (kept.first(), kept.last()) else {
                continue;
            };
            let count = last - first + 1;
            if count > 64 {
                continue;
            }
            let weight = kept.iter().fold(0u64, |a, k| a.saturating_add(k.1));
            candidates.push(Candidate { place: (slot, first), kind: Kind::Samplers { count: count as u8 }, weight });
        }
        static WEIGHTS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *WEIGHTS.get_or_init(|| env_switch_on("COROQ_STAGE_WEIGHTS")) {
            for candidate in &mut candidates {
                candidate.weight = candidate.weight.saturating_mul(abi::stage_weight(stage, candidate.kind));
            }
        }
        let plan = abi::plan(
            &candidates,
            abi::Limits {
                budget,
                bundle: abi::bundle_mode(),
                raw_views: if bounded { 0 } else { abi::RAW_VIEWS },
                raw_tables: allow_raw,
                allow_bundle_raw: matches!(stage, HwStage::Ps | HwStage::Cs),
                uavs,
            },
        );
        debug_assert!(plan.dwords() <= budget);
        for (idx, &place) in plan.cbvs.iter().enumerate() {
            self.promoted_cbvs.insert(place, PROMOTED_CBV_BASE + idx as u8);
        }
        for (idx, &(place, max_bytes)) in plan.root_srvs.iter().enumerate() {
            self.promoted_srvs.insert(place, (PROMOTED_SRV_BASE + idx as u8, max_bytes.max(16)));
        }
        let mut reg = 0u8;
        if plan.bundle_raw {
            self.bundle_first = Some(0);
        }
        self.raw_uav_shift_base = plan.raw_tables.len() as u8;
        for &place in &plan.raw_tables {
            self.promoted_table_srvs.insert(place, (reg, 11, 0));
            reg += 1;
        }
        let encoded = |shape: u8, props1: u32| shape | if props1 == 0x405 { 0x80 } else { 0 };
        for &(place, shape, props1) in &plan.views {
            self.promoted_table_srvs.insert(place, (reg, encoded(shape, props1), props1));
            reg += 1;
        }
        if !plan.bundled.is_empty() {
            if !plan.bundle_raw {
                self.bundle_first = Some(reg);
            }
            for &(place, shape, props1) in &plan.bundled {
                self.promoted_table_srvs.insert(place, (reg, encoded(shape, props1), props1));
                reg += 1;
            }
        }
        for (idx, &(place, shape, props1)) in plan.uavs.iter().enumerate() {
            let enc = if shape == 11 { 11 } else { encoded(shape, props1) };
            self.promoted_table_uavs.insert(place, (idx as u8, enc, props1));
        }
        let mut s_reg = 0u8;
        for &((slot, first), count) in &plan.samplers {
            if u32::from(s_reg) + u32::from(count) > 128 {
                break;
            }
            for (&k, &(_, cmp)) in &sampler_tables[&slot] {
                if let Some(cmp) = cmp
                    && k >= first
                    && k - first < u32::from(count)
                {
                    self.promoted_samplers.insert((slot, k), (s_reg + (k - first) as u8, cmp));
                }
            }
            self.promoted_sampler_tables.push((s_reg, slot, first, count));
            s_reg += count;
        }
    }

    pub(super) fn plan_promoted_table_srvs(&self) -> BTreeMap<(u8, u32), (u8, u8, u32)> {
        let Some((allow_raw, allow_tex)) = self.table_srv_promotion() else {
            return BTreeMap::new();
        };
        let stage = self.x.native.stage;
        let base_dw =
            self.abi_fixed_dwords() + (self.promoted_cbvs.len() as u32) * 2 + (self.promoted_srvs.len() as u32) * 2;
        let max_promoted = match stage {
            HwStage::Cs => 20.min(58u32.saturating_sub(base_dw)) as usize,
            HwStage::Ps => 12.min(34u32.saturating_sub(base_dw)) as usize,
            HwStage::Vs | HwStage::Ms => 6.min(24u32.saturating_sub(base_dw)) as usize,
            _ => 0,
        };
        if max_promoted == 0 {
            return BTreeMap::new();
        }
        let max_raw_promoted = if allow_raw && !super::super::by_hash::current_lowering().bounded_scalar_reads {
            16usize.saturating_sub(self.promoted_srvs.len())
        } else {
            0
        };
        let banned: HashSet<(u8, u32)> = self.promoted_cbvs.keys().chain(self.promoted_srvs.keys()).copied().collect();
        let mut ranked: Vec<((u8, u32), (u64, (u8, u32)))> = self
            .table_srv_candidates(banned, None)
            .into_iter()
            .filter(|(_, (_, (shape, _)))| (*shape == 11 && max_raw_promoted > 0) || (*shape != 11 && allow_tex))
            .collect();
        ranked.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.0.cmp(&b.0)));
        let mut picked_raw: Vec<((u8, u32), u8, u32)> = Vec::new();
        let mut picked_tex: Vec<((u8, u32), u8, u32)> = Vec::new();
        for (place, (_, (shape, props1))) in ranked {
            if picked_raw.len() + picked_tex.len() >= max_promoted {
                break;
            }
            if shape == 11 {
                if picked_raw.len() >= max_raw_promoted {
                    continue;
                }
                picked_raw.push((place, shape, props1));
            } else {
                picked_tex.push((place, shape, props1));
            }
        }
        let mut out = BTreeMap::new();
        let mut next_reg = 0u8;
        for (place, shape, props1) in picked_raw.into_iter().chain(picked_tex) {
            let encoded_shape = shape | if props1 == 0x405 { 0x80 } else { 0 };
            out.insert(place, (next_reg, encoded_shape, props1));
            next_reg += 1;
        }
        out
    }

    fn abi_fixed_dwords(&self) -> u32 {
        let first = self.user_first();
        let ud_raw = self
            .x
            .native
            .layout
            .iter()
            .map(|e| u32::from(e.user_data) + e.sgprs)
            .max()
            .unwrap_or(0)
            .saturating_sub(first);
        let ud_with_host = (ud_raw + 1).next_multiple_of(4).min(32);
        let zero_dw = u32::from(self.dynamic_rows);
        let root_desc_dw = self
            .x
            .native
            .layout
            .iter()
            .enumerate()
            .filter(|&(param, e)| {
                e.root == RootType::Descriptor
                    && (self.x.native.used.iter().any(|u| u.root == RootType::Descriptor && u.user_data == e.user_data)
                        || self.descriptors.values().any(|s| {
                            s.leaves()
                                .into_iter()
                                .any(|l| matches!(l, Source::Built { address, .. } if address.param == param))
                        }))
            })
            .count() as u32
            * 2;
        let uses_heap_buf = self.x.p.blocks.iter().enumerate().any(|(b, block)| {
            block.insts.iter().enumerate().any(|(i, inst)| {
                matches!(&inst.fields, Fields::Smem { .. } | Fields::Buffer { .. })
                    && self.descriptors.get(&((b, i), false)).is_some_and(|src| {
                        src.leaves().into_iter().any(|l| {
                            matches!(l, Source::Fetched { .. } | Source::Lanes { .. } | Source::LanePhi { .. })
                        })
                    })
            })
        });
        let sys_dw = if self.packed_shifts && !uses_heap_buf {
            1
        } else if self.packed_shifts || !uses_heap_buf {
            3
        } else {
            5
        };
        let has_mem = self.scalar.values().any(|a| a.param == MEMORY);
        let mem_dw = if has_mem { 4 } else { 0 };
        let rt_dw = if super::super::sites::listed(super::super::by_hash::current_hash()) { 6 } else { 0 };
        ud_with_host + zero_dw + root_desc_dw + sys_dw + mem_dw + rt_dw + ABI_SHRINK.get()
    }

    fn table_srv_promotion(&self) -> Option<(bool, bool)> {
        static MODE: std::sync::OnceLock<Mode> = std::sync::OnceLock::new();
        let mode = MODE.get_or_init(|| mode_of("COROQ_PROMOTE_TABLE_SRVS", true));
        if !super::super::promote_bindings_enabled() || !stage_promoted(mode, self.x.native.stage) {
            return None;
        }
        Some(match mode {
            Mode::RawOnly => (true, false),
            Mode::TexOnly => (false, true),
            _ => (true, true),
        })
    }

    fn table_srv_candidates(
        &self,
        mut banned: HashSet<(u8, u32)>,
        depth: Option<&[u32]>,
    ) -> Vec<((u8, u32), (u64, (u8, u32)))> {
        let mut stats: BTreeMap<(u8, u32), (u64, (u8, u32))> = BTreeMap::new();
        for &(slot, dword) in &self.halves_only {
            if dword % 8 == 0 {
                banned.insert((slot, dword / 8));
            }
        }
        self.places_read_as_numbers(&mut banned);
        for (b, block) in self.x.p.blocks.iter().enumerate() {
            for (i, inst) in block.insts.iter().enumerate() {
                let Some(&src) = self.descriptors.get(&((b, i), false)) else {
                    continue;
                };
                let used = self.used_kind(src);
                let name = inst.name();
                let cand: Option<(u8, u32, u64)> = match &inst.fields {
                    Fields::Smem { .. }
                        if name.starts_with("s_buffer_load_dword")
                            && used.is_some_and(|u| u.kind == ResourceType::Srv) =>
                    {
                        Some((11, 0, 2))
                    }
                    Fields::Buffer {
                        offset,
                        offen,
                        idxen,
                        format,
                        lds,
                        tfe,
                        ..
                    } if !*lds && !*tfe && used.is_some_and(|u| u.kind == ResourceType::Srv) => {
                        let store = name.starts_with("buffer_store_");
                        let atomic = name.starts_with("buffer_atomic_");
                        let d16 = name.starts_with("buffer_") && name.contains("_format_d16_");
                        let typed = name.contains("_format_") && format.is_none();
                        let is_load = name.starts_with("buffer_load_")
                            || (format.is_some() && name.starts_with("tbuffer_load_format_"));
                        match used {
                            Some(u) if !store && !atomic && is_load => {
                                if !typed || format.is_some() {
                                    let stride_ok = !*idxen
                                        || (format.is_none()
                                            && (u.stride == 1 || (u.stride >= 4 && u.stride.is_multiple_of(4))));
                                    stride_ok.then_some((11, 0, 2))
                                } else if !d16 && !*offen && *offset == 0 {
                                    Some((10, 0x409, 1))
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        }
                    }
                    Fields::Image { dim, tfe, lwe, .. }
                        if !*tfe
                            && !*lwe
                            && !name.starts_with("image_store")
                            && !name.starts_with("image_atomic_")
                            && used.is_some_and(|u| u.kind == ResourceType::Srv) =>
                    {
                        let shape = match dim {
                            0 => Some(1u8),
                            1 => Some(2u8),
                            2 => Some(4u8),
                            3 if name.starts_with("image_sample")
                                || name.starts_with("image_gather")
                                || name == "image_get_resinfo" =>
                            {
                                Some(5u8)
                            }
                            4 => Some(6u8),
                            5 => Some(super::array_kind(name, inst.machine.offset)),
                            _ => None,
                        };
                        let sample = matches!(
                            name,
                            "image_sample"
                                | "image_sample_o"
                                | "image_sample_cl"
                                | "image_sample_lz"
                                | "image_sample_l"
                                | "image_sample_lz_o"
                                | "image_sample_b"
                                | "image_sample_b_cl"
                                | "image_sample_c_lz"
                                | "image_sample_d"
                                | "image_sample_d_cl"
                                | "image_get_lod"
                                | "image_sample_c"
                                | "image_sample_c_cl"
                                | "image_gather4"
                                | "image_gather4_lz"
                                | "image_gather4_lz_o"
                                | "image_gather4_l"
                                | "image_gather4_l_o"
                        );
                        let valid_op = sample || matches!(name, "image_load" | "image_load_mip" | "image_get_resinfo");
                        match shape {
                            Some(shape) if valid_op => Some((shape, 0x409, 1)),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if let Some((shape, props1, weight)) = cand
                    && let Source::Loaded { load, .. } = src
                    && !self.x.res.waterfall.loads.contains(load)
                    && let Some((slot, dword)) = self.table_place(src)
                    && dword % 8 == 0
                {
                    let key = (slot, dword / 8);
                    let weight = weight.saturating_mul(use_weight_at(depth, b));
                    match stats.get_mut(&key) {
                        Some((score, existing)) => {
                            if *existing != (shape, props1) {
                                banned.insert(key);
                            } else {
                                *score = score.saturating_add(weight);
                            }
                        }
                        None => {
                            stats.insert(key, (weight, (shape, props1)));
                        }
                    }
                } else {
                    self.ban_leaves(src, &mut banned);
                }
            }
        }
        stats.into_iter().filter(|(k, _)| !banned.contains(k)).collect()
    }

    pub(super) fn plan_promoted_srvs(&self) -> BTreeMap<(u8, u32), (u8, u32)> {
        if !self.srv_promotion_on() {
            return BTreeMap::new();
        }
        let stage = self.x.native.stage;
        let base_dw = self.legacy_base_dwords(true) + (self.promoted_cbvs.len() as u32) * 2;
        let max_promoted = match stage {
            HwStage::Cs => 12.min((60u32.saturating_sub(base_dw)) / 2) as usize,
            HwStage::Ps => 6.min((36u32.saturating_sub(base_dw)) / 2) as usize,
            HwStage::Vs | HwStage::Ms => 3.min((28u32.saturating_sub(base_dw)) / 2) as usize,
            _ => 0,
        };
        if max_promoted == 0 {
            return BTreeMap::new();
        }
        let mut ranked = self.const_srv_candidates(self.promoted_cbvs.keys().copied().collect(), None);
        ranked.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.0.cmp(&b.0)));
        ranked.truncate(max_promoted);
        ranked
            .into_iter()
            .enumerate()
            .map(|(idx, (place, (_, max_bytes)))| (place, (PROMOTED_SRV_BASE + idx as u8, max_bytes.max(16))))
            .collect()
    }

    fn legacy_base_dwords(&self, shifts: bool) -> u32 {
        let stage = self.x.native.stage;
        let ud_est = self
            .x
            .native
            .layout
            .iter()
            .map(|e| u32::from(e.user_data) + e.sgprs)
            .max()
            .unwrap_or(0)
            .min(24)
            .next_multiple_of(4);
        let ud = if shifts { (ud_est + 4).min(28) } else { ud_est };
        let root_desc_dw = self.x.native.layout.iter().filter(|e| e.root == RootType::Descriptor).count() as u32 * 2;
        let has_heap = self.x.native.layout.iter().any(|e| e.root == RootType::ResourceHeap);
        let sys_dw = if self.packed_shifts && !has_heap { 1 } else { 3 };
        ud + root_desc_dw + sys_dw + if stage == HwStage::Cs { 0 } else { 1 } + ABI_SHRINK.get()
    }

    fn srv_promotion_on(&self) -> bool {
        static MODE: std::sync::OnceLock<Mode> = std::sync::OnceLock::new();
        let mode = MODE.get_or_init(|| mode_of("COROQ_PROMOTE_SRVS", false));
        super::super::promote_bindings_enabled()
            && !super::super::by_hash::current_lowering().bounded_scalar_reads
            && stage_promoted(mode, self.x.native.stage)
    }

    fn const_srv_candidates(&self, mut banned: HashSet<(u8, u32)>, depth: Option<&[u32]>) -> Vec<((u8, u32), (u64, u32))> {
        const MAX_CONST_SRV_BYTES: u32 = 0x1_0000;
        let mut stats: BTreeMap<(u8, u32), (u64, u32)> = BTreeMap::new();
        for &(slot, dword) in &self.halves_only {
            if dword % 8 == 0 {
                banned.insert((slot, dword / 8));
            }
        }
        self.places_read_as_numbers(&mut banned);
        for (b, block) in self.x.p.blocks.iter().enumerate() {
            for (i, inst) in block.insts.iter().enumerate() {
                let Some(&src) = self.descriptors.get(&((b, i), false)) else {
                    continue;
                };
                let const_srv_end = match &inst.fields {
                    Fields::Smem { offset, soffset, .. }
                        if matches!(soffset, Operand::Scalar { code: NULL, .. })
                            && *offset >= 0
                            && (*offset as u32).is_multiple_of(4)
                            && self.used_kind(src).is_some_and(|u| u.kind == ResourceType::Srv) =>
                    {
                        let count = match inst.name().strip_prefix("s_buffer_load_dword") {
                            Some("") => Some(1u32),
                            Some("x2") => Some(2),
                            Some("x4") => Some(4),
                            Some("x8") => Some(8),
                            Some("x16") => Some(16),
                            _ => None,
                        };
                        count
                            .and_then(|c| (*offset as u32).checked_add(4 * c))
                            .filter(|&end| end > 0 && end <= MAX_CONST_SRV_BYTES)
                    }
                    Fields::Buffer {
                        soffset,
                        offset,
                        offen: false,
                        idxen: false,
                        format: None,
                        lds: false,
                        tfe: false,
                        ..
                    } if matches!(soffset, Operand::Scalar { code: NULL, .. } | Operand::Const(128))
                        && u32::from(*offset).is_multiple_of(4)
                        && self.used_kind(src).is_some_and(|u| u.kind == ResourceType::Srv) =>
                    {
                        let count = match inst.name().strip_prefix("buffer_load_dword") {
                            Some("") => Some(1u32),
                            Some("x2") => Some(2),
                            Some("x3") => Some(3),
                            Some("x4") => Some(4),
                            _ => None,
                        };
                        count
                            .and_then(|c| u32::from(*offset).checked_add(4 * c))
                            .filter(|&end| end > 0 && end <= MAX_CONST_SRV_BYTES)
                    }
                    _ => None,
                };
                if let Some(end) = const_srv_end
                    && let Source::Loaded { load, .. } = src
                    && !self.x.res.waterfall.loads.contains(load)
                    && let Some((slot, dword)) = self.table_place(src)
                    && dword % 8 == 0
                {
                    let e = stats.entry((slot, dword / 8)).or_insert((0, 0));
                    e.0 += use_weight_at(depth, b);
                    e.1 = e.1.max(end);
                } else {
                    self.ban_leaves(src, &mut banned);
                }
            }
        }
        stats.into_iter().filter(|(k, _)| !banned.contains(k)).collect()
    }

    pub(super) fn packed_shifts_enabled() -> bool {
        if !super::super::promote_bindings_enabled() && !super::shifts_in_every_list() {
            return false;
        }
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| env_switch_on("COROQ_PACKED_SHIFTS"))
    }

    pub(super) fn plan_promoted_cbvs(&self) -> BTreeMap<(u8, u32), u8> {
        if !self.cbv_promotion_on() {
            return BTreeMap::new();
        }
        let stage = self.x.native.stage;
        let base_dw = self.legacy_base_dwords(false);
        let max_promoted = match stage {
            HwStage::Cs => 14.min((60u32.saturating_sub(base_dw)) / 2) as usize,
            HwStage::Ps => 8.min((36u32.saturating_sub(base_dw)) / 2) as usize,
            HwStage::Vs | HwStage::Ms => 3.min((28u32.saturating_sub(base_dw)) / 2) as usize,
            _ => 0,
        };
        if max_promoted == 0 {
            return BTreeMap::new();
        }
        let mut ranked = self.cbv_candidates(None);
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranked.truncate(max_promoted);
        ranked.into_iter().enumerate().map(|(idx, (place, _))| (place, PROMOTED_CBV_BASE + idx as u8)).collect()
    }

    fn cbv_promotion_on(&self) -> bool {
        static MODE: std::sync::OnceLock<Mode> = std::sync::OnceLock::new();
        let mode = MODE.get_or_init(|| mode_of("COROQ_PROMOTE_CBVS", false));
        super::super::promote_bindings_enabled() && stage_promoted(mode, self.x.native.stage)
    }

    fn cbv_candidates(&self, depth: Option<&[u32]>) -> Vec<((u8, u32), u64)> {
        let mut counts: BTreeMap<(u8, u32), u64> = BTreeMap::new();
        let mut banned: HashSet<(u8, u32)> = HashSet::new();
        let bounded = super::super::promoted_cbv_bounds();
        for (b, block) in self.x.p.blocks.iter().enumerate() {
            for (i, inst) in block.insts.iter().enumerate() {
                let Some(&src) = self.descriptors.get(&((b, i), false)) else {
                    continue;
                };
                let cbv_read = match &inst.fields {
                    Fields::Smem { soffset, .. } => {
                        (!bounded || matches!(soffset, Operand::Scalar { code: NULL, .. }))
                            && self.used_kind(src).is_some_and(|u| u.kind == ResourceType::Cbv)
                    }
                    Fields::Buffer { .. } if bounded => false,
                    Fields::Buffer { .. } => {
                        let name = inst.name();
                        let typed = name.contains("_format_");
                        let is_load = name.contains("_load_");
                        !typed && is_load && self.used_kind(src).is_some_and(|u| u.kind == ResourceType::Cbv)
                    }
                    _ => false,
                };
                if cbv_read
                    && let Source::Loaded { load, .. } = src
                    && !self.x.res.waterfall.loads.contains(load)
                    && let Some((slot, dword)) = self.table_place(src)
                    && dword % 8 == 0
                {
                    *counts.entry((slot, dword / 8)).or_insert(0) += use_weight_at(depth, b);
                } else {
                    self.ban_leaves(src, &mut banned);
                }
            }
        }
        counts.into_iter().filter(|(k, _)| !banned.contains(k)).collect()
    }
}
