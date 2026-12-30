// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(feature = "diagnostics")]
use std::sync::atomic::Ordering;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ID3D12Resource,
};

use crate::device::object::This;
use crate::diag::refresh_asks::{Ask, Who};
use crate::host::HostList;
use crate::host::compute_queue::{RootArguments, RootView as View};
use crate::submission::descriptor::DynamicRun;
use crate::submission::descriptor::host::HostHeap;

#[cfg(feature = "diagnostics")]
use super::UPLOAD_VIEWS;
use super::memo::{Asker, Memo, counted_once};
use super::{Root, State, UploadBlock};

#[cfg(test)]
mod tests;

pub(super) fn srv_key(heap: usize, address: u64, biased: bool) -> (usize, u64, u64) {
    (heap, address, 1 + u64::from(biased))
}

enum SrvBytes {
    Upload(ID3D12Resource),
    Copy(std::sync::Arc<crate::memory::shadow::Shadow>),
}

impl State {
    pub(crate) fn upload_block(&mut self, at: u64, len: u64) {
        if len > 0 {
            self.upload_blocks.push(UploadBlock { start: at, len, copy: None });
        }
    }

    fn upload_blocks_contain(&self, address: u64) -> bool {
        self.upload_blocks.iter().any(|b| b.start <= address && address - b.start < b.len)
    }

    pub(super) fn upload_view(&mut self, list: &HostList, address: u64) -> Option<(ID3D12Resource, u64, u64, u64)> {
        let block = self.upload_blocks.iter_mut().find(|b| b.start <= address && address - b.start < b.len)?;
        if block.copy.is_none() {
            let (buffer, offset, gpu, to) = list.scratch_view(block.len)?;
            list.defer_fill(to, block.start as *const u8, block.len as usize, crate::host::StepFrom::FillUpload);
            block.copy = Some((buffer.to_owned(), offset, gpu));
        }
        let (buffer, offset, gpu) = block.copy.as_ref()?;
        let into = address - block.start;
        #[cfg(feature = "diagnostics")]
        {
            UPLOAD_VIEWS[0].fetch_add(1, Ordering::Relaxed);
            UPLOAD_VIEWS[1].fetch_add(block.len - into, Ordering::Relaxed);
        }
        Some((buffer.clone(), offset + into, gpu + into, block.len - into))
    }

    fn root_slot(&mut self, heap: usize, host: &HostHeap) -> Option<u32> {
        if counted_once() {
            return self.single(heap, host);
        }
        let index = host.dynamic(1)?;
        self.dynamic.push(DynamicRun::new(heap, host, index, 1));
        Some(index)
    }

    pub(super) fn root_uav(&mut self, list: &HostList, address: Option<u64>, param: u32, compute: bool, writes: bool) -> bool {
        const UAV_ALLOWED: i32 = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0;
        let find = |a: u64| {
            if writes {
                crate::memory::buffer_objects::shader_writable(a as usize, 1);
            }
            let s = crate::memory::shadow::find(a, 1)?;
            let flags = s.host_shape().1;
            if flags.0 & UAV_ALLOWED == 0 {
                once!("root UAV: of a buffer whose host copy shaders cannot write");
                return None;
            }
            Some(s)
        };
        let ready = |a: u64, s: &std::sync::Arc<crate::memory::shadow::Shadow>| {
            let len = s.left(a);
            #[cfg(feature = "diagnostics")]
            crate::device::root_size::used(true, a, 0, len, s.left(a));
            s.refresh(list, a, len, Ask::sizeless(Who::RootUav));
            crate::memory::census_paths::bound(s, a, len);
            if writes {
                s.gpu_writes(list, a, len);
            }
        };
        let heap = match self.heaps[0] {
            0 => None,
            h => Some(crate::submission::descriptor::heap(h as This)),
        };
        let Some((heap, host)) = heap.and_then(|h| Some((h, h.host()?))) else {
            once!("draw: dropped, a root UAV without a bound view heap");
            return false;
        };
        let key = (std::ptr::from_ref(heap) as usize, address.unwrap_or(0), 0);
        if let Some((index, shadow)) = self.root_uav_slots.get(&key) {
            if let Some((a, s)) = address.zip(shadow.as_ref()) {
                ready(a, s);
            }
            unsafe { self.sent.set(list, compute, param, Arg::Table, host.gpu_handle(*index).ptr) };
            return true;
        }
        let shadow = address.and_then(|a| find(a).map(|s| (a, s)));
        let Some(index) = self.root_slot(key.0, host) else {
            return false;
        };
        #[cfg(feature = "diagnostics")]
        crate::submission::descriptor::host::drawstat::add(crate::submission::descriptor::host::drawstat::SLOTS_ROOT_UAVS, 1);
        if let Some((a, s)) = &shadow {
            let offset = s.offset(*a);
            let bias = offset & 15;
            let len = s.left(*a);
            self.raw_uav_by_register(host, index, &s.buffer, s.direct_lease(), offset - bias, len + bias);
        } else {
            host.null_raw_uav_at(index);
            #[cfg(feature = "diagnostics")]
            if let Some(a) = address {
                use crate::submission::descriptor::host::buffer_null as w;
                crate::diag::null_views::path(crate::diag::null_views::BUILT_AS_ROOT);
                crate::diag::null_views::count_null_buffer(if crate::memory::shadow::find(a, 1).is_some() { w::NOT_WRITABLE } else { w::NO_COPY });
            }
        }
        if let Some((a, s)) = &shadow {
            ready(*a, s);
        }
        self.root_uav_slots.insert(key, (index, shadow.map(|(_, s)| s)));
        unsafe { self.sent.set(list, compute, param, Arg::Table, host.gpu_handle(index).ptr) };
        true
    }

    pub(super) fn root_srv_table(
        &mut self,
        list: &HostList,
        address: Option<u64>,
        size: u64,
        param: u32,
        compute: bool,
        biased: bool,
    ) -> bool {
        let heap = match self.heaps[0] {
            0 => None,
            h => Some(crate::submission::descriptor::heap(h as This)),
        };
        let Some((heap, host)) = heap.and_then(|h| Some((h, h.host()?))) else {
            once!("draw: dropped, a root SRV without a bound view heap");
            return false;
        };
        let key = srv_key(
            std::ptr::from_ref(heap) as usize,
            address.unwrap_or(0),
            biased,
        );
        let shows = |a: u64, s: &std::sync::Arc<crate::memory::shadow::Shadow>, index: u32| {
            refresh_srv_mirror(list, s, a, size, s.left(a));
            if !compute && let Some(trace) = &list.mesh_trace {
                trace.bound(list, host, (key.0, index), s, || {
                    let (first, len) = raw_window(s.offset(a), s.left(a), biased)?;
                    Some((s.gpu(a).checked_sub(s.offset(a) - first)?, len))
                });
            }
        };
        if let Some((index, shadow)) = self.root_uav_slots.get(&key) {
            if let Some((a, s)) = address.zip(shadow.as_ref()) {
                shows(a, s, *index);
            }
            unsafe { self.sent.set(list, compute, param, Arg::Table, host.gpu_handle(*index).ptr) };
            return true;
        }
        let Some(index) = self.root_slot(key.0, host) else {
            return false;
        };
        let shadow = match address.and_then(|a| self.root_srv_bytes(list, a, biased)) {
            Some((SrvBytes::Copy(shadow), first, len)) => {
                self.raw_by_register(host, index, &shadow.buffer, shadow.direct_lease(), first, len).map(|()| shadow)
            }
            Some((SrvBytes::Upload(buffer), first, len)) => {
                self.raw_by_register(host, index, &buffer, None, first, len);
                None
            }
            None => {
                host.null_raw_at(index);
                None
            }
        };
        if let Some((a, s)) = address.zip(shadow.as_ref()) {
            shows(a, s, index);
        }
        self.root_uav_slots.insert(key, (index, shadow));
        unsafe { self.sent.set(list, compute, param, Arg::Table, host.gpu_handle(index).ptr) };
        true
    }

    fn root_srv_bytes(
        &mut self,
        list: &HostList,
        address: u64,
        biased: bool,
    ) -> Option<(SrvBytes, u64, u64)> {
        #[cfg(feature = "diagnostics")]
        let null = |why: u8| {
            crate::diag::null_views::path(crate::diag::null_views::BUILT_AS_ROOT);
            crate::diag::null_views::count_null_buffer(why);
        };
        #[cfg(feature = "diagnostics")]
        use crate::submission::descriptor::host::buffer_null;
        if crate::memory::shadow::in_null_page(address) {
            return None;
        }
        let (bytes, offset, len) = if self.upload_blocks_contain(address) {
            let Some((buffer, offset, _, len)) = self.upload_view(list, address) else {
                #[cfg(feature = "diagnostics")]
                null(buffer_null::NO_COPY);
                return None;
            };
            (SrvBytes::Upload(buffer), offset, len)
        } else {
            let Some(s) = self.memo.find(address, 1, Asker::RootSrv) else {
                #[cfg(feature = "diagnostics")]
                null(buffer_null::NO_COPY);
                return None;
            };
            let (offset, len) = (s.offset(address), s.left(address));
            (SrvBytes::Copy(s.clone()), offset, len)
        };
        let Some((first, len)) = raw_window(offset, len, biased) else {
            once!(address = format_args!("{address:#x}"), "root SRV: not on 16 bytes, it reads zeros");
            #[cfg(feature = "diagnostics")]
            null(buffer_null::ROOT_OFF_16);
            return None;
        };
        Some((bytes, first, len))
    }

    pub(super) fn root_srv(&mut self, list: &HostList, address: u64, size: u64, biased: bool) -> Option<u64> {
        #[cfg(feature = "diagnostics")]
        let null = |why: u8| {
            crate::diag::null_views::path(crate::diag::null_views::BUILT_AS_ROOT);
            crate::diag::null_views::count_null_buffer(why);
        };
        #[cfg(feature = "diagnostics")]
        use crate::submission::descriptor::host::buffer_null;
        if crate::memory::shadow::in_null_page(address) {
            return None;
        }
        let (gpu, offset) = if self.upload_blocks_contain(address) {
            let Some((_, offset, gpu, _)) = self.upload_view(list, address) else {
                #[cfg(feature = "diagnostics")]
                null(buffer_null::NO_COPY);
                return None;
            };
            (gpu, offset)
        } else {
            let Some(s) = self.memo.find(address, 1, Asker::RootSrv) else {
                #[cfg(feature = "diagnostics")]
                null(buffer_null::NO_COPY);
                return None;
            };
            refresh_srv_mirror(list, s, address, size, s.left(address));
            (s.gpu(address), s.offset(address))
        };
        match (biased, offset & 15) {
            (true, bias) => Some(gpu - bias),
            (false, 0) => Some(gpu),
            (false, _) => {
                once!(address = format_args!("{address:#x}"), "root SRV: not on 16 bytes, it reads zeros");
                #[cfg(feature = "diagnostics")]
                null(buffer_null::ROOT_OFF_16);
                None
            }
        }
    }
}

pub(super) fn raw_window(offset: u64, len: u64, biased: bool) -> Option<(u64, u64)> {
    let bias = offset & 15;
    match (biased, bias) {
        (true, _) => Some((offset - bias, len + bias)),
        (false, 0) => Some((offset, len)),
        (false, _) => None,
    }
}

pub(super) fn root_view(list: &HostList, memo: &mut Memo, address: u64, size: u64) -> Option<u64> {
    if crate::memory::shadow::in_null_page(address) {
        return crate::memory::shadow::zeros();
    }
    let shadow = memo.find(address, 1, Asker::RootCbv)?;
    let len = shadow.left(address).min(1 << 16);
    let gpu = shadow.gpu(address);
    let ask = if size != 0 { Ask::sized(Who::RootCbv, size) } else { Ask::sizeless(Who::RootCbv) };
    if gpu % 256 == 0 {
        crate::memory::census_paths::root(shadow, address, size, len);
        shadow.refresh(list, address, len, ask);
        return Some(gpu);
    }
    if shadow.owned() {
        shadow.refresh(list, address, len, ask);
        if let Some(gpu) = list.card_constants(shadow, address, len) {
            crate::host::CARD_CONSTANTS.add(6, 1);
            return Some(gpu);
        }
        crate::memory::regions::refused(crate::memory::regions::Refused::Constants, address as usize, len as usize);
    }
    let (gpu, to) = list.scratch(len)?;
    list.defer_fill(to, address as *const u8, len as usize, crate::host::StepFrom::FillRoot);
    Some(gpu)
}

pub(super) fn view_bias(
    roots: &[Root],
    blocks: &[UploadBlock],
    slot: u8,
    offset_of: impl FnOnce(u64) -> Option<u64>,
) -> u32 {
    let Some(&Root::View(address, _)) = roots.get(usize::from(slot)) else {
        return 0;
    };
    if blocks.iter().any(|b| b.start <= address && address - b.start < b.len) {
        return (address & 15) as u32;
    }
    offset_of(address).map_or(0, |offset| (offset & 15) as u32)
}

fn refresh_srv_mirror(list: &HostList, shadow: &std::sync::Arc<crate::memory::shadow::Shadow>, address: u64, size: u64, len: u64) {
    crate::memory::census_paths::root(shadow, address, size, len);
    let left = shadow.left(address);
    if size != 0 {
        let len = size.min(left);
        #[cfg(feature = "diagnostics")]
        {
            crate::device::root_size::used(false, address, size, len, left);
            crate::memory::finals::view_bound(address as usize, len as usize);
        }
        shadow.refresh_exact(list, address, len, Ask::sized(Who::RootSrvSized, size));
        return;
    }
    #[cfg(feature = "diagnostics")]
    crate::device::root_size::used(false, address, size, len, left);
    shadow.refresh(list, address, len, Ask::sizeless(Who::RootSrv));
}

pub(super) fn root_at(sent: &mut Sent, list: &HostList, kind: Arg, gpu: Option<u64>, param: u32, compute: bool) -> bool {
    let Some(gpu) = gpu.or_else(crate::memory::shadow::zeros) else {
        return false;
    };
    unsafe { sent.set(list, compute, param, kind, gpu) };
    true
}

const HEAP_TABLE_BYTES: u64 = coroq_shader::emit::SLOT_STRIDES_COUNT as u64 * 8;

pub(super) fn heap_table_zeros() -> Option<u64> {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static ZEROS: std::sync::OnceLock<(ID3D12Resource, u64)> = std::sync::OnceLock::new();
    static FAILED_IN: AtomicU64 = AtomicU64::new(u64::MAX);
    static MAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    if let Some(made) = ZEROS.get() {
        return Some(made.1);
    }
    let frame = crate::submission::frame::current();
    if FAILED_IN.load(Relaxed) == frame {
        return None;
    }
    let _making = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(made) = ZEROS.get() {
        return Some(made.1);
    }
    let made = crate::host::host().and_then(|host| {
        let named = "zeros for the tables of a view heap that is not set";
        host.shared_zeros(crate::memory::host_pools::Pool::Bind, HEAP_TABLE_BYTES, named)
    });
    let Some(made) = made else {
        FAILED_IN.store(frame, Relaxed);
        return None;
    };
    Some(ZEROS.get_or_init(|| made).1)
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Arg {
    Srv = 1,
    Cbv,
    Uav,
    Table,
    Constants,
}

const SENT_PARAMS: usize = 64;

#[derive(Clone, Copy, Default)]
struct SentSlot {
    value: u64,
    under: u32,
    kind: u8,
}

pub(super) struct Sent {
    slots: [[SentSlot; SENT_PARAMS]; 2],
    valid: [u64; 2],
    words: [Vec<Vec<u32>>; 2],
    held: RootArguments,
    together: bool,
}

impl Default for Sent {
    fn default() -> Self {
        Self {
            slots: [[SentSlot::default(); SENT_PARAMS]; 2],
            valid: [0; 2],
            words: Default::default(),
            held: RootArguments::default(),
            together: together(),
        }
    }
}

impl Sent {
    pub(super) fn begin(&mut self, compute: bool) {
        debug_assert!(self.held.is_empty(), "the arguments of the root signature before were not recorded");
        self.valid[usize::from(compute)] = 0;
    }

    pub(super) fn record_held(&mut self, list: &HostList, compute: bool) {
        if !self.held.is_empty() {
            list.list.root_arguments(compute, &self.held);
            self.held.clear();
        }
    }

    pub(super) fn forget(&mut self, compute: bool, param: u32) {
        if (param as usize) < SENT_PARAMS {
            self.valid[usize::from(compute)] &= !(1u64 << param);
        }
    }

    #[inline]
    pub(super) fn fixed_under(&mut self, compute: bool, param: u32, number: u32) {
        let side = usize::from(compute);
        if let Some(slot) = self.slots[side].get_mut(param as usize)
            && std::mem::replace(&mut slot.under, number) != number
        {
            self.valid[side] &= !(1u64 << param);
        }
    }

    #[inline]
    fn known(&self, compute: bool, param: u32) -> Option<SentSlot> {
        let side = usize::from(compute);
        ((param as usize) < SENT_PARAMS && self.valid[side] & (1u64 << param) != 0)
            .then(|| self.slots[side][param as usize])
    }

    #[inline]
    fn note(&mut self, compute: bool, param: u32, kind: Arg, value: u64) {
        let side = usize::from(compute);
        if (param as usize) < SENT_PARAMS {
            let slot = &mut self.slots[side][param as usize];
            (slot.value, slot.kind) = (value, kind as u8);
            self.valid[side] |= 1u64 << param;
        }
    }

    fn words_at(&mut self, compute: bool, param: u32) -> &mut Vec<u32> {
        let words = &mut self.words[usize::from(compute)];
        if words.len() <= param as usize {
            words.resize_with(param as usize + 1, Vec::new);
        }
        &mut words[param as usize]
    }

    pub(super) fn word_changed(&mut self, compute: bool, param: u32, at: u32, value: u32) {
        if let Some(word) = self.words_at(compute, param).get_mut(at as usize) {
            *word = value;
        }
    }

    pub(super) unsafe fn set(&mut self, list: &HostList, compute: bool, param: u32, kind: Arg, value: u64) {
        use crate::submission::tablefill::{N, add};
        let table = kind == Arg::Table;
        if self.known(compute, param).is_some_and(|had| (had.kind, had.value) == (kind as u8, value)) {
            add(if table { N::RootTablesSame } else { N::RootViewsSame }, 1);
            return;
        }
        self.note(compute, param, kind, value);
        add(if table { N::RootTables } else { N::RootViews }, 1);
        if self.together {
            let kind = match kind {
                Arg::Srv => View::Srv,
                Arg::Cbv => View::Cbv,
                Arg::Uav => View::Uav,
                Arg::Table => View::Table,
                Arg::Constants => unreachable!("constants are set whole (Sent::constants)"),
            };
            self.held.view(kind, param, value);
            return;
        }
        let l = &list.list;
        match (kind, compute) {
            (Arg::Srv, false) => l.set_graphics_view(View::Srv, param, value),
            (Arg::Srv, true) => l.set_compute_srv(param, value),
            (Arg::Cbv, false) => l.set_graphics_view(View::Cbv, param, value),
            (Arg::Cbv, true) => l.set_compute_cbv(param, value),
            (Arg::Uav, false) => l.set_graphics_view(View::Uav, param, value),
            (Arg::Uav, true) => l.set_compute_uav(param, value),
            (Arg::Table, false) => l.set_graphics_view(View::Table, param, value),
            (Arg::Table, true) => l.set_compute_table(param, value),
            (Arg::Constants, _) => unreachable!("constants are set whole (Sent::constants)"),
        }
    }

    pub(super) unsafe fn constants(&mut self, list: &HostList, compute: bool, param: u32, values: &[u32]) {
        if self.together {
            let mut held = std::mem::take(&mut self.held);
            self.constants_into(compute, param, values, constants_span(), |words, at| held.constants(param, words, at));
            self.held = held;
            return;
        }
        let l = &list.list;
        self.constants_into(compute, param, values, constants_span(), |words, at| {
            if compute {
                l.set_compute_constants(param, words, at);
            } else {
                l.set_graphics_constants(param, words, at);
            }
        });
    }

    pub(super) fn constants_into(&mut self, compute: bool, param: u32, values: &[u32], span: bool, send: impl FnOnce(&[u32], u32)) {
        use crate::submission::tablefill::{N, add};
        let constants = self.known(compute, param).is_some_and(|had| had.kind == Arg::Constants as u8);
        self.note(compute, param, Arg::Constants, 0);
        let words = self.words_at(compute, param);
        let known = constants && words.len() == values.len();
        if known && words.as_slice() == values {
            add(N::RootConstantsSame, 1);
            return;
        }
        let (first, end) = if span && known { changed_span(words, values) } else { (0, values.len()) };
        words.clear();
        words.extend_from_slice(values);
        add(N::RootConstants, 1);
        send(&values[first..end], first as u32);
    }
}

fn changed_span(before: &[u32], now: &[u32]) -> (usize, usize) {
    let first = before.iter().zip(now).position(|(b, n)| b != n).unwrap_or(0);
    let end = before.iter().zip(now).rposition(|(b, n)| b != n).map_or(now.len(), |last| last + 1);
    (first, end)
}

fn together() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_ROOT_ARGUMENTS_TOGETHER").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::submission",
            on,
            "draws: the root arguments of a bind are recorded {} (COROQ_ROOT_ARGUMENTS_TOGETHER{})",
            if on { "in one go, at its end" } else { "one by one" },
            if on { "=0: one by one, as before" } else { "=0" }
        );
        on
    })
}

fn constants_span() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_ROOT_CONSTANTS_SPAN").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::submission",
            on,
            "draws: root constants the list already holds are set again {} (COROQ_ROOT_CONSTANTS_SPAN{})",
            if on { "only from the first word that changed to the last" } else { "whole" },
            if on { "=0: whole, as before" } else { "=0" }
        );
        on
    })
}
