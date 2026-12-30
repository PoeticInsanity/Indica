// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::diag::refresh_asks::{Ask, Who};
use crate::host::HostList;
use crate::memory::shadow::Shadow;
use crate::submission::descriptor::View;
use crate::submission::tablefill::{self, N};

use super::super::memo::Asker;
use super::super::{Root, State, off_256};
use super::{CachedCbv, CachedSrv};
use super::sources::{PromotedNull, PromotedSource, hold_fed, promoted_mirror_source};

pub(super) enum ConstantSource {
    Cpu,
    Copy(std::sync::Arc<Shadow>),
    Missing,
}

fn zeros() -> Option<u64> {
    crate::memory::shadow::zeros()
}

fn zeros_for(why: PromotedNull, steady_out: &mut bool) -> Option<(u64, u32)> {
    why.mark(steady_out);
    Some((zeros()?, 0))
}

pub(super) fn fixed_read_padding(read_end: u32, size: u32) -> Option<u64> {
    (read_end > size && read_end <= coroq_shader::emit::ROOT_CBV_BYTES).then(|| u64::from(read_end).next_multiple_of(256))
}

pub(super) fn bytes_read(max_bytes: u32) -> u64 {
    u64::from(max_bytes.max(16)).min(crate::memory::shadow::ZEROS_LEN)
}

impl State {
    pub(super) fn constant_source(&mut self, list: &HostList, address: u64, len: u64) -> ConstantSource {
        let source = if crate::memory::fed_heap::holds(address, len) {
            if !crate::memory::fed_heap::card_may_have_written(address, len) {
                return ConstantSource::Cpu;
            }
            PromotedSource::Card
        } else if crate::memory::streamed::card_pieces::holds(address, len)
            || crate::memory::regions::owned(address as usize, len as usize)
        {
            PromotedSource::Card
        } else {
            promoted_mirror_source(list, address, len)
        };
        match source.shadow(|| self.memo.find(address, len, Asker::Constants).cloned()) {
            Ok(Some(shadow)) => {
                shadow.refresh(list, address, len, Ask::sized(Who::TableCbv, len));
                ConstantSource::Copy(shadow)
            }
            Ok(None) => ConstantSource::Cpu,
            Err(()) => ConstantSource::Missing,
        }
    }

    fn cached_cbv(&self, range: (u64, u32)) -> Option<u64> {
        let p = &self.promoted;
        p.cbv_gpu_cache.get(&range).filter(|c| c.epoch == p.cbv_epoch).map(|c| c.gpu)
    }

    fn cache_cbv(&mut self, range: (u64, u32), gpu: u64) {
        if gpu != 0 {
            let epoch = self.promoted.cbv_epoch;
            self.promoted.cbv_gpu_cache.insert(range, CachedCbv { gpu, epoch });
        }
    }

    pub(super) fn promoted_cbv_gpu(
        &mut self,
        list: &HostList,
        compute: bool,
        (table_slot, entry, read_end): (u8, u32, u32),
        steady_out: &mut bool,
    ) -> Option<u64> {
        let Some(&Root::Table(table)) = self.roots_ref(compute).get(usize::from(table_slot)) else {
            return zeros();
        };
        let handle = table.wrapping_add(u64::from(entry) * 32);
        let Some(View::Constant(address, size)) = crate::submission::descriptor::view(handle) else {
            return zeros();
        };
        if address == 0 || size == 0 {
            return zeros();
        }
        let range = (address, size);
        let len = u64::from(size);
        let bounded = coroq_shader::emit::promoted_cbv_bounds();
        let need = len.next_multiple_of(256);
        let room = if bounded { need } else { len };
        let pad_tail = |to: *mut u8| {
            let tail = (room as usize).saturating_sub(size as usize);
            if tail > 0 {
                unsafe { std::ptr::write_bytes(to.add(size as usize), 0, tail) };
            }
        };
        let card_constants = |shadow: &crate::memory::shadow::Shadow| {
            bounded
                .then(|| list.card_srv_padded(shadow, address, len, need))
                .flatten()
                .or_else(|| list.card_constants(shadow, address, len))
        };
        if bounded && let Some(read_room) = fixed_read_padding(read_end, size) {
            return self.promoted_cbv_past_view(list, (address, size), read_room, steady_out);
        }
        if let Some(shadow) = crate::memory::fed_heap::copy_holding(address, len) {
            hold_fed(list, shadow, address, len, Who::TableCbv);
            let gpu = shadow.gpu(address);
            if gpu.is_multiple_of(256) && shadow.room(address) >= need {
                self.promoted.cbv_gpu_cache.remove(&range);
                return Some(gpu);
            }
            if crate::memory::fed_heap::card_may_have_written(address, len) {
                self.promoted.cbv_gpu_cache.remove(&range);
                *steady_out = false;
                return card_constants(&**shadow).or_else(zeros);
            }
            if let Some(gpu) = self.cached_cbv(range) {
                return Some(gpu);
            }
            if let Some((_, _, sg, to)) = list.scratch_view(room) {
                off_256::in_heap(shadow.offset(address));
                list.defer_fill(to, address as *const u8, size as usize, crate::host::StepFrom::FillTable);
                pad_tail(to);
                self.cache_cbv(range, sg);
                return Some(sg);
            }
            PromotedNull::Missed.mark(steady_out);
            return zeros();
        }
        if let Some(gpu) = self.cached_cbv(range) {
            return Some(gpu);
        }
        if self.upload_blocks.iter().any(|b| b.start <= address && address - b.start < b.len)
            && let Some((_, _, gpu, _)) = self.upload_view(list, address)
            && gpu.is_multiple_of(256)
        {
            self.cache_cbv(range, gpu);
            return Some(gpu);
        }
        match self.constant_source(list, address, len) {
            ConstantSource::Copy(shadow) => {
                let gpu = shadow.gpu(address);
                if gpu.is_multiple_of(256) && shadow.room(address) >= need {
                    self.cache_cbv(range, gpu);
                    return Some(gpu);
                }
                if shadow.pieces_buffer()
                    && let Some(from) = crate::memory::streamed::card_pieces::readable_unwritten(
                        address,
                        len,
                        crate::memory::streamed::card_pieces::Reader::Constants,
                    )
                    && let Some((_, _, sg, to)) = list.scratch_view(room)
                {
                    let into = unsafe { std::slice::from_raw_parts_mut(to, size as usize) };
                    if crate::host::read_title(from as *const u8, into) {
                        pad_tail(to);
                        self.cache_cbv(range, sg);
                        return Some(sg);
                    }
                }
                *steady_out = false;
                card_constants(&*shadow).or_else(|| {
                    PromotedNull::Missed.mark(steady_out);
                    zeros()
                })
            }
            ConstantSource::Missing => {
                PromotedNull::Missed.mark(steady_out);
                zeros()
            }
            ConstantSource::Cpu => {
                if crate::memory::regions::touches_owned(address as usize, size as usize) {
                    crate::memory::regions::refused(
                        crate::memory::regions::Refused::Constants,
                        address as usize,
                        size as usize,
                    );
                }
                if let Some((_, _, sg, to)) = list.scratch_view(room) {
                    off_256::outside();
                    list.defer_fill(to, address as *const u8, size as usize, crate::host::StepFrom::FillTable);
                    pad_tail(to);
                    self.cache_cbv(range, sg);
                    return Some(sg);
                }
                PromotedNull::Missed.mark(steady_out);
                zeros()
            }
        }
    }

    fn promoted_cbv_past_view(
        &mut self,
        list: &HostList,
        (address, size): (u64, u32),
        room: u64,
        steady_out: &mut bool,
    ) -> Option<u64> {
        let len = u64::from(size);
        let fed = crate::memory::fed_heap::copy_holding(address, len);
        if let Some(shadow) = fed {
            hold_fed(list, shadow, address, len, Who::TableCbv);
        }
        let card_wrote = fed.is_some() && crate::memory::fed_heap::card_may_have_written(address, len);
        let key = (address, size, room as u32, card_wrote);
        if let Some(&gpu) = self.promoted.cbv_pad_gpu_cache.get(&key) {
            return Some(gpu);
        }
        let source = match fed {
            Some(shadow) if card_wrote => ConstantSource::Copy(shadow.clone()),
            Some(_) => ConstantSource::Cpu,
            None => self.constant_source(list, address, len),
        };
        let gpu = match source {
            ConstantSource::Copy(shadow) => list.card_srv_padded(&shadow, address, len, room),
            ConstantSource::Missing => None,
            ConstantSource::Cpu => {
                if fed.is_none() && crate::memory::regions::touches_owned(address as usize, size as usize) {
                    crate::memory::regions::refused(
                        crate::memory::regions::Refused::Constants,
                        address as usize,
                        size as usize,
                    );
                }
                list.scratch_view(room).map(|(_, _, gpu, to)| {
                    off_256::read_past();
                    unsafe { std::ptr::write_bytes(to.add(size as usize), 0, (room - len) as usize) };
                    list.defer_fill(to, address as *const u8, size as usize, crate::host::StepFrom::FillTable);
                    gpu
                })
            }
        };
        let Some(gpu) = gpu.filter(|&gpu| gpu != 0) else {
            PromotedNull::Missed.mark(steady_out);
            return zeros();
        };
        self.promoted.cbv_pad_gpu_cache.insert(key, gpu);
        Some(gpu)
    }

    pub(super) fn cached_srv(&self, key: (u32, u32, u32)) -> Option<(u64, u32)> {
        let p = &self.promoted;
        let found = p.srv_gpu_cache.get(&key).or_else(|| p.srv_pad_gpu_cache.get(&key))?;
        found.object_asked.is_none_or(|asked| asked == self.seen.objects_emptied).then_some((found.gpu, found.bias))
    }

    fn bind_srv_snapshot(
        &mut self,
        key: (u32, u32, u32),
        gpu: Option<u64>,
        object_asked: Option<u64>,
        steady_out: &mut bool,
    ) -> Option<(u64, u32)> {
        match gpu {
            Some(va) if va != 0 => {
                self.promoted.srv_pad_gpu_cache.insert(key, CachedSrv { gpu: va, bias: 0, object_asked });
                Some((va, 0))
            }
            _ => {
                PromotedNull::Missed.mark(steady_out);
                Some((zeros()?, 0))
            }
        }
    }

    fn srv_over_constants(
        &mut self,
        list: &HostList,
        compute: bool,
        (table_slot, entry): (u8, u32),
        (address, size): (u64, u32),
        need: u64,
        steady_out: &mut bool,
    ) -> Option<(u64, u32)> {
        if address == 0 || size == 0 || !address.is_multiple_of(4) {
            return zeros_for(PromotedNull::Described, steady_out);
        }
        if u64::from(size) >= need {
            let buffers = crate::submission::descriptor::stage::buffer_seq();
            self.prepare_cbv_cache(list.refresh_key(), list.indirect_epoch(), buffers);
            return Some((self.promoted_cbv_gpu(list, compute, (table_slot, entry, 0), steady_out)?, 0));
        }
        match self.constant_source(list, address, u64::from(size)) {
            ConstantSource::Copy(shadow) => {
                *steady_out = false;
                match list.card_srv_padded(&shadow, address, u64::from(size), need) {
                    Some(gpu) => Some((gpu, 0)),
                    None => zeros_for(PromotedNull::Missed, steady_out),
                }
            }
            ConstantSource::Missing => zeros_for(PromotedNull::Missed, steady_out),
            ConstantSource::Cpu => match list.scratch_view(need) {
                Some((_, _, sg, to)) => {
                    let copy_len = size as usize;
                    unsafe { std::ptr::write_bytes(to.add(copy_len), 0, need as usize - copy_len) };
                    list.defer_fill(to, address as *const u8, copy_len, crate::host::StepFrom::FillTable);
                    *steady_out = false;
                    Some((sg, 0))
                }
                None => zeros_for(PromotedNull::Missed, steady_out),
            },
        }
    }

    pub(super) fn promoted_srv_gpu(
        &mut self,
        list: &HostList,
        compute: bool,
        table_slot: u8,
        entry: u32,
        max_bytes: u32,
        steady_out: &mut bool,
    ) -> Option<(u64, u32)> {
        let need = bytes_read(max_bytes);
        let Some(&Root::Table(table)) = self.roots_ref(compute).get(usize::from(table_slot)) else {
            return zeros_for(PromotedNull::Described, steady_out);
        };
        let handle = table.wrapping_add(u64::from(entry) * 32);
        let Some(r) = crate::submission::descriptor::staged_record(handle) else {
            let Some(View::Constant(address, size)) = crate::submission::descriptor::view(handle) else {
                return zeros_for(PromotedNull::Described, steady_out);
            };
            return self.srv_over_constants(list, compute, (table_slot, entry), (address, size), need, steady_out);
        };
        if let Some((at, len)) = crate::submission::descriptor::stage::carried_bytes(&r) {
            if len == 0 || !at.is_multiple_of(4) {
                return zeros_for(PromotedNull::Described, steady_out);
            }
            let view_len = u64::from(len);
            if view_len >= need
                && let Some(copy) = crate::memory::fed_heap::copy_holding(at, need)
            {
                let offset = copy.offset(at);
                let gpu = copy.gpu(at);
                let bias = (offset & 15) as u32;
                if offset >= u64::from(bias) && gpu >= u64::from(bias) && copy.left(at) >= need {
                    hold_fed(list, copy, at, need, Who::TableSrv);
                    return Some((gpu - u64::from(bias), bias));
                }
            }
            if crate::memory::fed_heap::holds(at, view_len) {
                let copy_len = view_len.min(need);
                let pad_key = (at, len, max_bytes);
                if !crate::memory::fed_heap::card_may_have_written(at, copy_len) {
                    if let Some(&sg) = self.promoted.fed_srv_pad_cache.get(&pad_key) {
                        return Some((sg, 0));
                    }
                    if let Some((_, _, sg, to)) = list.scratch_view(need) {
                        let copy_len = copy_len as usize;
                        unsafe { std::ptr::write_bytes(to.add(copy_len), 0, need as usize - copy_len) };
                        list.defer_fill(to, at as *const u8, copy_len, crate::host::StepFrom::FillTable);
                        self.promoted.fed_srv_pad_cache.insert(pad_key, sg);
                        return Some((sg, 0));
                    }
                    return zeros_for(PromotedNull::Missed, steady_out);
                }
                if let Some(&sg) = self.promoted.fed_pad_gpu_cache.get(&pad_key) {
                    return Some((sg, 0));
                }
                if let Some(copy) = crate::memory::fed_heap::copy_holding(at, copy_len) {
                    hold_fed(list, copy, at, copy_len, Who::TableSrv);
                    let Some(va) = list.card_srv_padded(copy, at, copy_len, need).filter(|&va| va != 0) else {
                        return zeros_for(PromotedNull::Missed, steady_out);
                    };
                    self.promoted.fed_pad_gpu_cache.insert(pad_key, va);
                    return Some((va, 0));
                }
                return zeros_for(PromotedNull::Missed, steady_out);
            }
        }
        let cache_key = (r.i, r.generation, max_bytes);
        if let Some(cached) = self.cached_srv(cache_key) {
            return Some(cached);
        }
        let Some(view) = crate::submission::descriptor::view(handle) else {
            return zeros_for(PromotedNull::Missed, steady_out);
        };
        if let View::Constant(address, size) = view
            && super::views::long_constants()
        {
            tablefill::add(N::LongConstants, 1);
            return self.srv_over_constants(list, compute, (table_slot, entry), (address, size), need, steady_out);
        }
        if let Some((address, len)) = crate::submission::descriptor::host::buffer_range(&view)
            && len > 0
            && address.is_multiple_of(4)
            && self.upload_blocks.iter().any(|b| b.start <= address && address - b.start < b.len)
            && let Some((_, offset, gpu, block_left)) = self.upload_view(list, address)
        {
            let bias = (offset & 15) as u32;
            if len >= need && block_left >= need && offset >= u64::from(bias) && gpu >= u64::from(bias) {
                let gpu = gpu - u64::from(bias);
                self.promoted.srv_gpu_cache.insert(cache_key, CachedSrv { gpu, bias, object_asked: None });
                return Some((gpu, bias));
            }
            let copy_len = len.min(block_left).min(need) as usize;
            if copy_len > 0
                && let Some((_, _, sg, to)) = list.scratch_view(need)
            {
                unsafe { std::ptr::write_bytes(to.add(copy_len), 0, need as usize - copy_len) };
                list.defer_fill(to, address as *const u8, copy_len, crate::host::StepFrom::FillUpload);
                *steady_out = false;
                return Some((sg, 0));
            }
            return zeros_for(PromotedNull::Missed, steady_out);
        }
        if let Some((shadow, address, len)) = crate::submission::descriptor::host::buffer_copy(&view) {
            if len == 0 || !address.is_multiple_of(4) || crate::memory::shadow::in_null_page(address) {
                return zeros_for(PromotedNull::Described, steady_out);
            }
            let left = shadow.left(address);
            let refresh_len = len.min(left);
            if refresh_len == 0 {
                return zeros_for(PromotedNull::Missed, steady_out);
            }
            let gpu = shadow.gpu(address);
            let offset = shadow.offset(address);
            let bias = (offset & 15) as u32;
            let direct = len >= need && left >= need && offset >= u64::from(bias) && gpu >= u64::from(bias);
            let copy_len = refresh_len.min(need);
            if !direct
                && !shadow.only_held()
                && !crate::memory::regions::owned(address as usize, copy_len as usize)
                && !crate::memory::streamed::card_pieces::holds(address, copy_len)
                && promoted_mirror_source(list, address, copy_len) == PromotedSource::Cpu
                && let Some((_, _, sg, to)) = list.scratch_view(need)
            {
                let copy_len = copy_len as usize;
                unsafe { std::ptr::write_bytes(to.add(copy_len), 0, need as usize - copy_len) };
                list.defer_fill(to, address as *const u8, copy_len, crate::host::StepFrom::FillTable);
                return self.bind_srv_snapshot(cache_key, Some(sg), None, steady_out);
            }
            if !direct
                && shadow.pieces_buffer()
                && let Some(from) = crate::memory::streamed::card_pieces::readable_unwritten(
                    address,
                    copy_len,
                    crate::memory::streamed::card_pieces::Reader::Constants,
                )
                && let Some((_, _, sg, to)) = list.scratch_view(need)
            {
                let scratch = unsafe { std::slice::from_raw_parts_mut(to, need as usize) };
                let (bytes, padding) = scratch.split_at_mut(copy_len as usize);
                if crate::host::read_title(from as *const u8, bytes) {
                    padding.fill(0);
                    return self.bind_srv_snapshot(cache_key, Some(sg), None, steady_out);
                }
            }
            if shadow.only_held() {
                shadow.owned_use(list, address, refresh_len, Ask::sized(Who::TableSrv, refresh_len));
            } else {
                shadow.refresh(list, address, refresh_len, Ask::sized(Who::TableSrv, refresh_len));
            }
            let object_asked = shadow.uploaded().then_some(self.seen.objects_emptied);
            list.follows_a_read(&shadow);
            if direct {
                let gpu = gpu - u64::from(bias);
                if !crate::host::middle::asks_each_time(shadow.is_filled_once()) {
                    self.promoted.srv_gpu_cache.insert(cache_key, CachedSrv { gpu, bias, object_asked });
                }
                return Some((gpu, bias));
            }
            list.follows_a_copy_of(&shadow);
            let gpu = list.card_srv_padded(&shadow, address, copy_len, need);
            return self.bind_srv_snapshot(cache_key, gpu, object_asked, steady_out);
        }
        let why = match crate::submission::descriptor::host::buffer_range(&view) {
            Some((at, len)) if len != 0 && at.is_multiple_of(4) && !crate::memory::shadow::in_null_page(at) => {
                PromotedNull::Missed
            }
            _ => PromotedNull::Described,
        };
        zeros_for(why, steady_out)
    }
}
