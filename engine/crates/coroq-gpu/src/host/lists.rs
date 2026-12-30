// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use super::deferred::Deferred;
use super::depth_twins::HeldTwin;
use super::scratch::{ListScratch, recycle_blocks};
use super::states::TEXTURE_WRITE_MASK;
#[cfg(feature = "diagnostics")]
use super::submit::timing;
#[cfg(feature = "diagnostics")]
use super::video_memory::private_bytes;

pub(in crate::host) mod finish;
mod kept_lately;
pub(crate) mod late_open;
mod markers;
mod pipeline_names;
pub(in crate::host) mod touched;
mod used_lately;

use crate::memory::alias_pool::seats::Said;
use crate::submission::keep_contents::Earlier;
use kept_lately::keep_lately;
pub(crate) use kept_lately::KeptByList;
pub(super) use kept_lately::Lent;
pub(super) use markers::{MarkerNotes, notes_of};
use pipeline_names::PipelineNames;

pub(crate) fn issue_id() -> u64 {
    static ID_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    ID_COUNTER.fetch_add(1, Ordering::Relaxed)
}

pub(crate) static ALIVE: [std::sync::atomic::AtomicU64; 8] = [const { std::sync::atomic::AtomicU64::new(0) }; 8];

pub(crate) static LISTS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];


pub(crate) struct HostList {
    pub(crate) hair_trace: crate::diag::hair_trace::ListTrace,
    pub(crate) list: super::compute_queue::Recording<ID3D12GraphicsCommandList>,
    pub(crate) list7: super::compute_queue::Recording<ID3D12GraphicsCommandList7>,
    pub(super) deferred: Mutex<Deferred>,
    noted: std::sync::atomic::AtomicBool,
    held_lately: [used_lately::HeldSet; used_lately::SETS],
    pub(super) scratch: Mutex<ListScratch>,
    pub(super) named: Mutex<FastMap<usize, ListTexture>>,
    used_lately: used_lately::UsedLately,
    entries: Mutex<Vec<(std::sync::Arc<crate::textures::resource::HostTexture>, [u32; 6], u32, Said)>>,
    starts: Mutex<Vec<(std::sync::Arc<crate::textures::resource::HostTexture>, [u32; 6], u32, u32)>>,
    away: Mutex<Vec<(std::sync::Arc<crate::textures::resource::HostTexture>, u32)>>,
    pub(super) twins: Mutex<FastMap<usize, HeldTwin>>,
    pub(super) twin_entries: Mutex<Vec<super::depth_twins::TwinEntry>>,
    pub(super) twin_proofs: Mutex<crate::submission::barriers::twin_scope::Proofs>,
    pub(crate) twin_held: crate::submission::barriers::twin_scope::Held,
    pub(super) pass_state: std::sync::atomic::AtomicBool,
    close_failed: std::sync::atomic::AtomicBool,
    uses_changed: std::sync::atomic::AtomicU64,
    texture_writes: std::sync::atomic::AtomicU64,
    behind: [OnceLock<Option<ID3D12GraphicsCommandList>>; 2],
    leases: late_open::Shared,
    pub(super) pipelines: Mutex<PipelineNames>,
    pipelines_lately: kept_lately::KeptLately,
    pub(super) budget: OnceLock<Option<(ID3D12Resource, usize)>>,
    pub(super) card_budget: OnceLock<Option<ID3D12Resource>>,
    pub(super) indirect_args: Mutex<Option<(ID3D12Resource, u64)>>,
    pub(super) card_constants: Mutex<super::card_constants::CardConstants>,
    pub(super) card_reads: Mutex<Vec<(usize, usize, usize)>>,
    pub(super) copied_into: Mutex<Vec<usize>>,
    pub(super) structures: Mutex<super::structure_access::StructureAccess>,
    repeat: std::sync::atomic::AtomicU8,
    pub(super) card_declared: Mutex<Vec<(std::sync::Arc<crate::memory::shadow::Shadow>, usize, usize)>>,
    pub(super) card_closed: Mutex<Vec<(std::sync::Arc<crate::memory::shadow::Shadow>, usize, usize, std::sync::Arc<crate::memory::shadow::Shadow>)>>,
    id: std::sync::atomic::AtomicU64,
    recording: std::sync::atomic::AtomicU64,
    fixed_key: std::sync::atomic::AtomicU64,
    pub(super) refresh_epoch: std::sync::atomic::AtomicU64,
    pub(super) title_writes: std::sync::atomic::AtomicU64,
    pub(super) indirect_epoch: std::sync::atomic::AtomicU64,
    heap_pass_due: std::sync::atomic::AtomicU64,
    heap_pass_relied: std::sync::atomic::AtomicU64,
    heap_pass_ran: std::sync::atomic::AtomicU64,
    gather_recovery: std::sync::atomic::AtomicBool,
    touched: std::sync::atomic::AtomicU16,
    _alive: LiveListGuard,
    queries: crate::submission::query::OnList,
    pub(crate) zones: crate::diag::card_time::ListTiming,
    pub(crate) markers: crate::diag::gpu_markers::ListMarkers,
    pub(super) notes: std::sync::Arc<Mutex<MarkerNotes>>,
    pub(crate) mesh_trace: Option<std::sync::Arc<super::mesh_lifetime::Trace>>,
    fence_number: super::list_fence::FenceNumber,
    #[cfg(feature = "diagnostics")]
    stamps: OnceLock<Option<(ID3D12QueryHeap, ID3D12Resource)>>,
    #[cfg(feature = "diagnostics")]
    barrier_marks: Mutex<crate::submission::barriers::Marks>,
}

pub(super) type Prelude = (ID3D12CommandAllocator, ID3D12GraphicsCommandList);

const LEASE_OWN: usize = 0;
const LEASE_READBACK: usize = 1;

#[cfg(feature = "diagnostics")]
pub(crate) const STAMPS: u32 = 4096;

#[derive(Clone, Copy, Default)]
pub(crate) struct Repeat {
    pub(crate) syncs: bool,
    pub(crate) again: bool,
    pub(crate) worked: bool,
}

pub(super) struct ListTexture {
    copy: std::sync::Arc<crate::textures::resource::HostTexture>,
    last: u32,
    seen: u32,
    pub(super) write: bool,
    writes: u64,
    written_as: usize,
    copied_from: (usize, u64),
}

impl ListTexture {
    pub(super) fn of(copy: &std::sync::Arc<crate::textures::resource::HostTexture>) -> ListTexture {
        ListTexture {
            copy: copy.clone(),
            last: 0,
            seen: 0,
            write: false,
            writes: 0,
            written_as: 0,
            copied_from: (0, 0),
        }
    }

    fn written_as_another(&mut self, resource: usize) -> bool {
        std::mem::replace(&mut self.written_as, resource) != resource
    }

    fn still_reads(&self, wanted: u32) -> bool {
        self.copy.rest().is_none() && used_lately::still_reads(self.last, self.seen, wanted)
    }
}

#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AskedOfList {
    pub(crate) textures: std::collections::BTreeMap<usize, (u32, u32, bool)>,
    pub(crate) refreshed: std::collections::BTreeSet<(usize, usize, usize)>,
    pub(crate) held: std::collections::BTreeSet<usize>,
    pub(crate) open: std::collections::BTreeSet<usize>,
    pub(crate) written: std::collections::BTreeSet<(usize, usize)>,
}

struct LiveListGuard {
    fresh: std::sync::atomic::AtomicBool,
}

impl LiveListGuard {
    fn new() -> LiveListGuard {
        ALIVE[0].fetch_add(1, Ordering::Relaxed);
        LISTS[3].fetch_add(1, Ordering::Relaxed);
        LiveListGuard {
            fresh: std::sync::atomic::AtomicBool::new(true),
        }
    }

    fn used(&self) {
        if self.fresh.swap(false, Ordering::Relaxed) {
            LISTS[3].fetch_sub(1, Ordering::Relaxed);
        }
    }
}

impl Drop for LiveListGuard {
    fn drop(&mut self) {
        ALIVE[0].fetch_sub(1, Ordering::Relaxed);
        self.used();
    }
}

pub(crate) const REUSE_CAP_BYTES: usize = 256 << 10;

pub(crate) type KeyHashBuilder = std::hash::BuildHasherDefault<crate::submission::descriptor::stage::KeyHasher>;
pub(crate) type FastMap<K, V> = std::collections::HashMap<K, V, KeyHashBuilder>;
pub(crate) type FastSet<K> = std::collections::HashSet<K, KeyHashBuilder>;

fn reset_clears_card_notes() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_RESET_CARD_NOTES").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "recording: a list's reset {} (COROQ_RESET_CARD_NOTES=0: kept until its next submission)",
            if on {
                "lets go of the host copies its last submission declared written on the card"
            } else {
                "keeps the host copies its last submission declared written on the card"
            }
        );
        on
    })
}

fn carries_card_writes() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PART_WRITES").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "command lists: a list that goes on in another host list {} (COROQ_PART_WRITES=0: each part knows its own)",
            if on { "takes along what the card writes in the parts before" } else { "forgets what the card writes in the parts before" }
        );
        on
    })
}

pub(crate) fn record_lean() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_RECORD_LEAN").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "recording: a pipeline a list already binds is found by its object, with no name compared or copied \
             (COROQ_RECORD_LEAN=0: by its name, as before)"
        );
        on
    })
}

pub(crate) trait Reuse {
    fn reuse(&mut self);
}

impl<T> Reuse for Vec<T> {
    fn reuse(&mut self) {
        if self.capacity().saturating_mul(std::mem::size_of::<T>()) > REUSE_CAP_BYTES {
            *self = Vec::new();
        } else {
            self.clear();
        }
    }
}

impl<K, V, S: Default> Reuse for std::collections::HashMap<K, V, S> {
    fn reuse(&mut self) {
        if self.capacity().saturating_mul(std::mem::size_of::<(K, V)>()) > REUSE_CAP_BYTES {
            *self = Self::default();
        } else {
            self.clear();
        }
    }
}

impl<K, S: Default> Reuse for std::collections::HashSet<K, S> {
    fn reuse(&mut self) {
        if self.capacity().saturating_mul(std::mem::size_of::<K>()) > REUSE_CAP_BYTES {
            *self = Self::default();
        } else {
            self.clear();
        }
    }
}

impl Host {
    #[track_caller]
    pub(crate) fn new_list(&self) -> windows::core::Result<HostList> {
        self.create_host_list(true, false)
    }

    #[cfg(feature = "diagnostics")]
    #[track_caller]
    pub(crate) fn new_closed_list(&self) -> windows::core::Result<HostList> {
        self.create_host_list(false, false)
    }

    #[track_caller]
    pub(crate) fn new_title_list(&self, open: bool, compute: bool) -> windows::core::Result<HostList> {
        self.create_host_list(open, compute)
    }

    #[track_caller]
    fn create_host_list(&self, open: bool, compute: bool) -> windows::core::Result<HostList> {
        crate::diag::objects_made::at("host list", 0);
        #[cfg(feature = "diagnostics")]
        let started = std::time::Instant::now();
        #[cfg(feature = "diagnostics")]
        let before = private_bytes();
        let list = self.build_host_list(open, compute);
        LISTS[0].fetch_add(1, Ordering::Relaxed);
        #[cfg(feature = "diagnostics")]
        LISTS[2].fetch_add(private_bytes().wrapping_sub(before), Ordering::Relaxed);
        #[cfg(feature = "diagnostics")]
        {
            use crate::diag::copy_counts::{C, add};
            add(C::HostLists, 1);
            add(C::HostListNs, started.elapsed().as_nanos() as u64);
        }
        list
    }

    #[track_caller]
    pub(super) fn own_pair(&self) -> Option<Prelude> {
        self.own_pair_of(D3D12_COMMAND_LIST_TYPE_DIRECT)
    }

    #[track_caller]
    pub(super) fn own_pair_of(&self, kind: D3D12_COMMAND_LIST_TYPE) -> Option<Prelude> {
        crate::diag::objects_made::at("allocator and list", 0);
        let made: windows::core::Result<Prelude> = crate::submission::allocators::oom::again_on_oom(|| unsafe {
            (|| {
                let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind)?;
                let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, kind, &allocator, None)?;
                list.Close()?;
                Ok((allocator, list))
            })()
        });
        match made {
            Ok(pair) => Some(pair),
            Err(e) => {
                tracing::warn!(target: "coroq_gpu::host", error = %e, "copies in the card's memory: no allocator and list");
                None
            }
        }
    }

    #[track_caller]
    pub(super) fn closed_list(&self, kind: usize) -> Option<ID3D12GraphicsCommandList> {
        crate::diag::objects_made::at(if kind == crate::submission::allocators::COPY { "copy list" } else { "list" }, 0);
        match crate::submission::allocators::closed_list(kind, &self.device) {
            Ok(list) => Some(list),
            Err(e) => {
                tracing::warn!(target: "coroq_gpu::host", error = %e, "host lists: no list of our own");
                None
            }
        }
    }

    #[track_caller]
    pub(super) fn behind_list(&self, compute: bool) -> Option<ID3D12GraphicsCommandList> {
        LISTS[1].fetch_add(1, Ordering::Relaxed);
        self.closed_list(crate::submission::allocators::kind_for(compute))
    }

    fn build_host_list(&self, open: bool, compute: bool) -> windows::core::Result<HostList> {
        let _zone = coroq_telemetry::zone!("host list made");
        let id = issue_id();
        let kind = crate::submission::allocators::kind_for(compute);
        let (lease, list) = if open {
            let (lease, list) = crate::submission::allocators::create(kind, &self.device)?;
            (Some(lease), list)
        } else {
            (None, crate::submission::allocators::closed_list(kind, &self.device)?)
        };
        {
            #[cfg(feature = "diagnostics")]
            crate::passes::watch(&list);
            let list7 = list.cast::<ID3D12GraphicsCommandList7>()?;
            let twice = self.compute_queue.as_ref().filter(|_| !super::compute_queue::asynchronous());
            let (list, list7) = super::compute_queue::Recording::pair(list, list7, twice.map(|_| &self.device));
            let notes = markers::notes_for(list.breadcrumb_id());
            let built = HostList {
                hair_trace: Default::default(),
                list,
                list7,
                deferred: Mutex::default(),
                noted: std::sync::atomic::AtomicBool::new(super::middle::notes_are_taken()),
                held_lately: std::array::from_fn(|_| used_lately::HeldSet::default()),
                scratch: Mutex::default(),
                named: Mutex::default(),
                used_lately: Default::default(),
                entries: Mutex::default(),
                starts: Mutex::default(),
                away: Mutex::default(),
                twins: Mutex::default(),
                twin_entries: Mutex::default(),
                twin_proofs: Mutex::default(),
                twin_held: Default::default(),
                pass_state: std::sync::atomic::AtomicBool::new(false),
                close_failed: std::sync::atomic::AtomicBool::new(false),
                uses_changed: std::sync::atomic::AtomicU64::new(0),
                texture_writes: std::sync::atomic::AtomicU64::new(0),
                behind: Default::default(),
                leases: late_open::shared(lease),
                pipelines: Mutex::default(),
                pipelines_lately: kept_lately::KeptLately::default(),
                budget: OnceLock::new(),
                card_budget: OnceLock::new(),
                indirect_args: Mutex::default(),
                card_constants: Mutex::default(),
                card_reads: Mutex::default(),
                copied_into: Mutex::default(),
                structures: Mutex::default(),
                repeat: std::sync::atomic::AtomicU8::new(0),
                card_declared: Mutex::default(),
                card_closed: Mutex::default(),
                id: std::sync::atomic::AtomicU64::new(id),
                recording: std::sync::atomic::AtomicU64::new(id),
                fixed_key: std::sync::atomic::AtomicU64::new(issue_id()),
                refresh_epoch: std::sync::atomic::AtomicU64::new(0),
                title_writes: std::sync::atomic::AtomicU64::new(0),
                indirect_epoch: std::sync::atomic::AtomicU64::new(0),
                heap_pass_due: std::sync::atomic::AtomicU64::new(0),
                heap_pass_relied: std::sync::atomic::AtomicU64::new(0),
                heap_pass_ran: std::sync::atomic::AtomicU64::new(0),
                gather_recovery: std::sync::atomic::AtomicBool::new(false),
                touched: std::sync::atomic::AtomicU16::new(0),
                _alive: LiveListGuard::new(),
                queries: crate::submission::query::OnList::default(),
                zones: crate::diag::card_time::ListTiming::default(),
                markers: crate::diag::gpu_markers::ListMarkers::default(),
                notes,
                mesh_trace: super::mesh_lifetime::enabled(self).then(Default::default),
                fence_number: Default::default(),
                #[cfg(feature = "diagnostics")]
                stamps: OnceLock::new(),
                #[cfg(feature = "diagnostics")]
                barrier_marks: Mutex::default(),
            };
            if open {
                built.markers_opened();
            }
            Ok(built)
        }
    }
}

impl HostList {
    #[cfg(feature = "diagnostics")]
    fn stamps(&self) -> Option<&(ID3D12QueryHeap, ID3D12Resource)> {
        if !timing() {
            return None;
        }
        self.stamps
            .get_or_init(|| {
                let device = &host()?.device;
                let mut heap: Option<ID3D12QueryHeap> = None;
                let mut back: Option<ID3D12Resource> = None;
                let readback = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
                let desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: u64::from(STAMPS) * 8,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    ..Default::default()
                };
                unsafe {
                    device
                        .CreateQueryHeap(
                            &D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: STAMPS, NodeMask: 0 },
                            &mut heap,
                        )
                        .ok()?;
                    device
                        .CreateCommittedResource(
                            &readback,
                            D3D12_HEAP_FLAG_NONE,
                            &desc,
                            D3D12_RESOURCE_STATE_COPY_DEST,
                            None,
                            &mut back,
                        )
                        .ok()?;
                }
                crate::memory::host_pools::committed(Pool::Diagnostics, &readback, back.as_ref()?);
                crate::memory::host_pools::query_heap(heap.as_ref()?, STAMPS);
                Some((heap?, back?))
            })
            .as_ref()
    }

    #[cfg(feature = "diagnostics")]
    pub(super) fn slowest(&self, frequency: u64, n: usize) -> Vec<(f64, String)> {
        let notes = self.notes.lock().unwrap_or_else(|e| e.into_inner());
        let (Some((_, back)), count) = (self.stamps(), notes.len().min(STAMPS as usize - 1)) else {
            return Vec::new();
        };
        let mut data = std::ptr::null_mut();
        let range = D3D12_RANGE { Begin: 0, End: (count + 1) * 8 };
        let stamps: Vec<u64> = unsafe {
            if back.Map(0, Some(&range), Some(&mut data)).is_err() {
                return Vec::new();
            }
            let s = std::slice::from_raw_parts(data.cast::<u64>(), count + 1).to_vec();
            back.Unmap(0, None);
            s
        };
        let mut times: Vec<(f64, String)> = (0..count)
            .map(|i| {
                let ticks = stamps[i + 1].saturating_sub(stamps[i]);
                let full = &notes[i].0;
                let mut text: String = full.chars().take(300).collect();
                if text.len() < full.len()
                    && let Some(at) = full.rfind(" {mem ")
                {
                    text.push_str(&full[at..]);
                }
                (ticks as f64 * 1e3 / frequency.max(1) as f64, text)
            })
            .collect();
        times.sort_by(|a, b| b.0.total_cmp(&a.0));
        times.truncate(n);
        times
    }

    pub(crate) fn close(&self) {
        self.closes(false);
    }

    pub(crate) fn close_to_be_sent(&self) {
        self.closes(true);
    }

    fn closes(&self, to_be_sent: bool) {
        if let Err(refusal) = self.close_with(to_be_sent, || self.list.close()) {
            fail_hr(refusal.code(), format_args!("{refusal}"));
        }
    }

    fn close_with(
        &self,
        to_be_sent: bool,
        close: impl FnOnce() -> windows::core::Result<()>,
    ) -> Result<(), finish::Refusal> {
        if crate::submission::indirect::group::on() {
            crate::submission::indirect::group::close(self);
        }
        if let Some(trace) = &self.list.finish {
            trace.epilogue();
        }
        self.list.park_mesh();
        crate::submission::query::close(self);
        self.card_budget_out();
        super::arc::commands::closed(self.list.spent().units());
        self.deferred().at_close.run(true);
        super::middle::closes(self);
        self.rest_owned_textures();
        self.list.marked(|| crate::diag::card_time::close(self));
        #[cfg(feature = "diagnostics")]
        if let Some((heap, back)) = self.stamps() {
            let count = (self.notes.lock().unwrap_or_else(|e| e.into_inner()).len() as u32).min(STAMPS - 1);
            unsafe {
                self.list.EndQuery(heap, D3D12_QUERY_TYPE_TIMESTAMP, count);
                self.list.ResolveQueryData(heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, count + 1, back, 0);
            }
        }
        if crate::diag::gpu_markers::on() {
            self.list.marked(|| self.markers.closing(&self.list7));
        }
        crate::diag::frame_chain::list_closed(|| self.list.natives());
        if self.list.close_deferred(late_open::closer(&self.leases), to_be_sent) {
            return Ok(());
        }
        if let Err(e) = close() {
            if !super::close_refused(&e, "a host command list") {
                return Err(finish::Refusal::new(self, e));
            }
            self.close_failed.store(true, Ordering::Relaxed);
        }
        self.closed_side(LEASE_OWN);
        Ok(())
    }

    pub(crate) fn given_up(&self) -> bool {
        self.close_failed.load(Ordering::Relaxed) || self.list.deferred_close_failed()
    }

    pub(super) fn waiting_commands(&self) -> usize {
        self.list.waiting_commands()
    }

    pub(super) fn help_recording(&self) {
        self.list.help();
    }

    pub(super) fn recording_tag(&self) -> Option<usize> {
        self.list.recording_tag()
    }

    pub(super) fn join_recording(&self) {
        if self.list.join() { self.closed_side(LEASE_OWN); }
    }

    pub(super) fn join_left_out(&self) {
        if !self.list.unopened() {
            self.join_recording();
        }
    }

    pub(crate) fn reset(&self) {
        #[cfg(feature = "diagnostics")]
        let started = std::time::Instant::now();
        let _releases = super::objects::release::ReleaseScope::enter();
        self.clear(false);
        self.open_where_written();
        #[cfg(feature = "diagnostics")]
        crate::diag::copy_counts::add(crate::diag::copy_counts::C::ResetNs, started.elapsed().as_nanos() as u64);
    }

    pub(crate) fn open_where_written(&self) {
        if !(late_open::on() && self.open_late()) {
            self.open();
        }
    }

    pub(crate) fn open(&self) {
        self.notes_are_opened();
        self.list.settle();
        self.list.spent().clear();
        self.fixed_state_lost();
        if let Err(e) = self.open_side(LEASE_OWN, self.list.lifecycle()) {
            fail_hr(e.code(), format_args!("a host command list did not reset ({e})"));
        }
        self.markers_opened();
    }

    fn open_late(&self) -> bool {
        if crate::diag::gpu_markers::on() || super::arc::traces::title_records() || !self.list.deferred() {
            return false;
        }
        self.notes_are_opened();
        self.list.settle();
        self.list.spent().clear();
        self.fixed_state_lost();
        let list = self.list.lifecycle().clone();
        crate::diag::frame_chain::list_opened(&list);
        late_open::lock(&self.leases).owe();
        self.list.open_late(late_open::opening(std::sync::Arc::clone(&self.leases), list));
        self.markers_opened();
        true
    }

    pub(crate) fn release(&self) {
        super::list_fence::title_list_discarded(self);
        let _releases = super::objects::release::ReleaseScope::enter();
        self.clear(true);
        *late_open::lock(&self.leases) = Default::default();
    }

    pub(crate) fn fence_number(&self) -> &super::list_fence::FenceNumber {
        &self.fence_number
    }

    pub(crate) fn released(&self) -> bool {
        late_open::lock(&self.leases).none()
    }

    pub(super) fn open_side(&self, side: usize, list: &ID3D12GraphicsCommandList) -> windows::core::Result<()> {
        crate::diag::submit_zones::time_engine_call(|| late_open::lock(&self.leases).open(side, list))?;
        crate::diag::frame_chain::list_opened(list);
        Ok(())
    }

    pub(crate) fn is_noted(&self) -> bool {
        self.noted.load(Ordering::Relaxed)
    }

    fn notes_are_opened(&self) {
        self.noted.store(super::middle::notes_are_taken(), Ordering::Relaxed);
    }

    fn markers_opened(&self) {
        if crate::diag::gpu_markers::on() {
            self.list.marked(|| self.markers.opened(&self.list7));
        } else {
            self.markers.cleared();
        }
    }

    pub(super) fn recorded_in(&self) -> smallvec::SmallVec<[crate::submission::allocators::Memory; 2]> {
        late_open::lock(&self.leases).memory().collect()
    }

    pub(super) fn closed_side(&self, side: usize) {
        late_open::lock(&self.leases).closed(side);
    }

    pub(in crate::host) fn touch(&self, bits: u16) {
        touched::mark(&self.touched, bits);
    }

    pub(in crate::host) fn may_hold(&self, bit: u16) -> bool {
        !touched::lean().mask || self.touched.load(Ordering::Relaxed) & bit != 0
    }

    fn clear(&self, recycled: bool) {
        let [marked, emptied] = self.clear_with(touched::lean().mask);
        touched::count(recycled, marked, emptied);
    }

    fn clear_with(&self, lean: bool) -> [u16; 2] {
        if let Some(trace) = super::batch_lifetime::active() {
            trace.clearing(self.id());
        }
        self.list.clear();
        self.close_failed.store(false, Ordering::Relaxed);
        self._alive.used();
        let id = issue_id();
        self.id.store(id, Ordering::Relaxed);
        self.recording.store(id, Ordering::Relaxed);
        self.hair_trace.reset();
        self.heap_pass_due.store(0, Ordering::Relaxed);
        self.heap_pass_relied.store(0, Ordering::Relaxed);
        self.heap_pass_ran.store(0, Ordering::Relaxed);
        self.gather_recovery.store(false, Ordering::Relaxed);
        if reset_clears_card_notes() {
            self.card_declared.lock().unwrap_or_else(|e| e.into_inner()).clear();
            self.card_closed.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
        let marked = self.touched.swap(0, Ordering::Relaxed);
        let empty = touched::to_empty(marked, lean);
        let (uploads, bytes) = {
            let mut deferred = self.deferred();
            let wipe = !lean || !deferred.copies_held.is_empty();
            let released = deferred.clear();
            if wipe {
                for held in &self.held_lately {
                    held.clear();
                }
            }
            released
        };
        super::objects::release::release_later(uploads, bytes);
        #[cfg(feature = "diagnostics")]
        crate::diag::texture_faults::reset(std::ptr::from_ref(self) as usize);
        crate::submission::query::reset(self);
        self.zones.reset();
        if empty & touched::NAMED != 0 {
            touched::lock(&self.named).clear();
            self.used_lately.forget();
        }
        if empty & touched::ENTRIES != 0 {
            touched::lock(&self.entries).clear();
        }
        if empty & touched::STARTS != 0 {
            touched::lock(&self.starts).clear();
        }
        if empty & touched::AWAY != 0 {
            touched::lock(&self.away).clear();
        }
        if empty & touched::TWINS != 0 {
            touched::lock(&self.twins).clear();
            touched::lock(&self.twin_entries).clear();
        }
        self.twin_held.clear();
        self.pass_state.store(false, Ordering::Relaxed);
        if empty & touched::PIPELINES != 0 {
            touched::lock(&self.pipelines).clear();
        }
        if empty & touched::CARD_READS != 0 {
            touched::lock(&self.card_reads).clear();
        }
        if empty & touched::COPIED_INTO != 0 {
            touched::lock(&self.copied_into).clear();
        }
        if empty & touched::STRUCTURES != 0 {
            self.structures().clear();
        }
        self.repeat.store(0, Ordering::Relaxed);
        if empty & touched::CARD_CONSTANTS != 0 {
            super::card_constants::return_card_constants(&self.card_constants);
        }
        if empty & touched::NOTES != 0 {
            touched::lock(&self.notes).clear();
        }
        if let Some(trace) = &self.mesh_trace {
            trace.clear();
        }
        if empty & touched::SCRATCH != 0 {
            let mut scratch = touched::lock(&self.scratch);
            (scratch.current, scratch.used) = (0, 0);
            recycle_blocks(std::mem::take(&mut scratch.chunks));
        }
        [marked, empty]
    }

    #[cfg_attr(feature = "diagnostics", track_caller)]
    pub(crate) fn uses(&self, resource: crate::device::object::This, copy: &std::sync::Arc<crate::textures::resource::HostTexture>, wanted: u32) -> bool {
        let legal = legal_for(copy.flags(), wanted);
        let address = std::sync::Arc::as_ptr(copy) as usize;
        self.follows_a_use(copy, wanted, wanted & TEXTURE_WRITE_MASK != 0);
        let kept_back = crate::memory::copy_back::writes(legal);
        let cacheable = copy.rest().is_none() && !kept_back;
        if cacheable && self.used_lately.holds(address, wanted) {
            return false;
        }
        crate::diag::card_time::unread::used(self, copy, wanted);
        if copy.rest().is_some() {
            self.own_use(copy, wanted);
        }
        #[cfg(feature = "diagnostics")]
        if kept_back {
            copy.note_list_write();
        }
        let write = wanted & TEXTURE_WRITE_MASK != 0;
        if write && let Some(trace) = &copy.hair_trace {
            trace.write_use(self.id());
        }
        let class = use_class(wanted);
        let ((before, _new), first_write) = {
            self.touch(touched::NAMED);
            let mut named = self.named.lock().unwrap_or_else(|e| e.into_inner());
            let n = named.entry(address).or_insert_with(|| ListTexture::of(copy));
            if write {
                n.writes = n.writes.wrapping_add(1);
            }
            let noted = used_lately::note_use(&mut n.last, &mut n.seen, &mut n.write, wanted, write, class);
            self.used_lately.note(address, wanted, cacheable);
            (noted, kept_back && n.written_as_another(resource as usize))
        };
        if first_write {
            self.deferred().wrote.entry(resource as usize).or_insert_with(|| copy.clone());
        }
        #[cfg(feature = "diagnostics")]
        if _new && copy.rest().is_none() {
            const UNORDERED_ACCESS: u32 = 0x8;
            let needed = if wanted == UNORDERED_ACCESS { wanted } else { legal };
            crate::submission::barriers::used(self, resource as usize, needed, std::panic::Location::caller());
        }
        if before == class {
            return false;
        }
        self.uses_changed.fetch_add(1, Ordering::Relaxed);
        if write && before != 0 {
            self.texture_writes.fetch_add(1, Ordering::Relaxed);
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn asked_for_test(&self) -> AskedOfList {
        let named = self.named.lock().unwrap_or_else(|e| e.into_inner());
        let deferred = self.deferred();
        AskedOfList {
            textures: named.iter().map(|(&at, n)| (at, (n.last, n.seen, n.write))).collect(),
            refreshed: deferred.refreshed.iter().copied().collect(),
            held: deferred.held_copies().map(|copy| std::sync::Arc::as_ptr(copy) as usize).collect(),
            open: deferred.open_uses.iter().map(|object| std::sync::Arc::as_ptr(object) as usize).collect(),
            written: deferred.gpu_written.iter().copied().collect(),
        }
    }

    #[cfg(test)]
    pub(crate) fn last_use_for_test(&self, texture: usize) -> Option<u32> {
        let named = self.named.lock().unwrap_or_else(|e| e.into_inner());
        named.values().find(|n| n.copy.texture.as_raw() as usize == texture).map(|n| n.last)
    }

    pub(crate) fn texture_writes(&self) -> u64 {
        self.texture_writes.load(Ordering::Relaxed)
    }

    pub(crate) fn still_reads(&self, copy: usize, wanted: u32) -> bool {
        self.used_lately.holds(copy, wanted)
            || self.named.lock().unwrap_or_else(|e| e.into_inner()).get(&copy).is_some_and(|n| n.still_reads(wanted))
    }

    pub(crate) fn last_use(&self, copy: &std::sync::Arc<crate::textures::resource::HostTexture>) -> Option<u32> {
        let named = self.named.lock().unwrap_or_else(|e| e.into_inner());
        named.get(&(std::sync::Arc::as_ptr(copy) as usize)).map(|n| n.last).filter(|&last| last != 0)
    }

    pub(crate) fn uses_key(&self) -> (u64, u64) {
        (self.id(), self.uses_changed.load(Ordering::Relaxed))
    }

    pub(crate) fn stated(&self, copy: &std::sync::Arc<crate::textures::resource::HostTexture>, sub: [u32; 6], layout: u32, said: Said) {
        self.touch(touched::NAMED | touched::ENTRIES);
        if !said.written {
            super::middle::a_lamp_is_read(self, copy);
        }
        {
            let mut named = self.named.lock().unwrap_or_else(|e| e.into_inner());
            let n = named.entry(std::sync::Arc::as_ptr(copy) as usize).or_insert_with(|| ListTexture::of(copy));
            n.write |= said.written;
            if said.written {
                n.writes = n.writes.wrapping_add(1);
            }
        }
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).push((copy.clone(), sub, layout, said));
    }

    pub(crate) fn layout_here(&self, copy: &std::sync::Arc<crate::textures::resource::HostTexture>, index: u32) -> u32 {
        let shape = copy.shape();
        let submitted = copy
            .layouts()
            .into_iter()
            .find(|&(sub, _)| range_names(sub, shape, index))
            .map_or(crate::submission::barriers::LAYOUT_COMMON, |(_, layout)| layout);
        if !self.may_hold(touched::ENTRIES) {
            return submitted;
        }
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let own = entries.iter().filter(|(c, ..)| std::sync::Arc::ptr_eq(c, copy)).map(|&(_, sub, layout, _)| (sub, layout));
        layout_after(submitted, own, shape, index)
    }

    pub(crate) fn layout_for_copy(&self, copy: &std::sync::Arc<crate::textures::resource::HostTexture>, index: u32) -> u32 {
        use crate::submission::barriers::{
            LAYOUT_COPY_DEST, LAYOUT_DEPTH_STENCIL_WRITE, LAYOUT_RENDER_TARGET, LAYOUT_RESOLVE_DEST, LAYOUT_UNORDERED_ACCESS,
        };
        const UNTOUCHED: u32 = u32::MAX - 1;
        const DEPTH: u32 = 0x2;
        let shape = copy.shape();
        if self.may_hold(touched::ENTRIES) {
            let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            let own = entries.iter().filter(|(c, ..)| std::sync::Arc::ptr_eq(c, copy)).map(|&(_, sub, layout, _)| (sub, layout));
            let resolved = layout_after(UNTOUCHED, own, shape, index);
            if resolved != UNTOUCHED {
                return resolved;
            }
        }
        let inferred = match self.last_use(copy) {
            Some(0x4) => Some(LAYOUT_RENDER_TARGET),
            Some(0x8) if copy.flags() & DEPTH == 0 => Some(LAYOUT_UNORDERED_ACCESS),
            Some(0x10) => Some(LAYOUT_DEPTH_STENCIL_WRITE),
            Some(0x400) => Some(LAYOUT_COPY_DEST),
            Some(0x1000) => Some(LAYOUT_RESOLVE_DEST),
            _ => None,
        };
        inferred.unwrap_or_else(|| {
            copy.layouts()
                .into_iter()
                .find(|&(sub, _)| range_names(sub, shape, index))
                .map_or(crate::submission::barriers::LAYOUT_COMMON, |(_, layout)| layout)
        })
    }

    pub(crate) fn earlier<'a>(&self, copy: &'a std::sync::Arc<crate::textures::resource::HostTexture>) -> Earlier<'a> {
        let mut earlier = Earlier::of(copy);
        if self.may_hold(touched::ENTRIES) {
            for (other, sub, layout, said) in self.entries.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                earlier.add(other, *sub, *layout, *said);
            }
        }
        earlier
    }

    pub(crate) fn stated_of(&self, copy: &std::sync::Arc<crate::textures::resource::HostTexture>) -> Vec<([u32; 6], u32)> {
        self.earlier(copy).stated()
    }

    pub(crate) fn used(&self, copy: &std::sync::Arc<crate::textures::resource::HostTexture>) -> bool {
        let named = self.named.lock().unwrap_or_else(|e| e.into_inner());
        named.get(&(std::sync::Arc::as_ptr(copy) as usize)).is_some_and(|n| n.last != 0)
    }

    pub(crate) fn copy_behind(
        &self,
        view: &std::sync::Arc<crate::textures::resource::HostTexture>,
        source: &std::sync::Arc<crate::textures::resource::HostTexture>,
    ) -> (bool, u64) {
        let source_key = std::sync::Arc::as_ptr(source) as usize;
        self.touch(touched::NAMED);
        let mut named = self.named.lock().unwrap_or_else(|e| e.into_inner());
        let writes = named.get(&source_key).map_or(0, |n| n.writes);
        let view = named.entry(std::sync::Arc::as_ptr(view) as usize).or_insert_with(|| ListTexture::of(view));
        (view.copied_from != (source_key, writes), writes)
    }

    pub(crate) fn copy_recorded(
        &self,
        view: &std::sync::Arc<crate::textures::resource::HostTexture>,
        source: &std::sync::Arc<crate::textures::resource::HostTexture>,
        writes: u64,
    ) {
        let source_key = std::sync::Arc::as_ptr(source) as usize;
        self.touch(touched::NAMED);
        let mut named = self.named.lock().unwrap_or_else(|e| e.into_inner());
        named.entry(std::sync::Arc::as_ptr(view) as usize).or_insert_with(|| ListTexture::of(view)).copied_from =
            (source_key, writes);
    }

    pub(crate) fn written(&self, copy: &std::sync::Arc<crate::textures::resource::HostTexture>) -> bool {
        let named = self.named.lock().unwrap_or_else(|e| e.into_inner());
        named.get(&(std::sync::Arc::as_ptr(copy) as usize)).is_some_and(|n| n.write)
    }

    pub(crate) fn kept_from_start(
        &self,
        copy: &std::sync::Arc<crate::textures::resource::HostTexture>,
        sub: [u32; 6],
        layout: u32,
        flags: u32,
    ) {
        self.touch(touched::STARTS);
        self.starts.lock().unwrap_or_else(|e| e.into_inner()).push((copy.clone(), sub, layout, flags));
    }

    pub(super) fn starts(&self) -> Vec<(std::sync::Arc<crate::textures::resource::HostTexture>, [u32; 6], u32, u32)> {
        if !self.may_hold(touched::STARTS) {
            return Vec::new();
        }
        self.starts.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(super) fn each_texture_stated(&self, mut each: impl FnMut(&std::sync::Arc<crate::textures::resource::HostTexture>)) {
        if self.may_hold(touched::STARTS) {
            touched::lock(&self.starts).iter().for_each(|(copy, ..)| each(copy));
        }
        if self.may_hold(touched::ENTRIES) {
            touched::lock(&self.entries).iter().for_each(|(copy, ..)| each(copy));
        }
    }

    pub(super) fn twins_submitted(&self) {
        if !self.may_hold(touched::TWINS) {
            return;
        }
        for (pages, sub, entry) in touched::lock(&self.twin_entries).iter() {
            pages.moves(*sub, *entry);
        }
    }

    pub(super) fn layouts_submitted(&self, submission: u64) {
        if !self.may_hold(touched::ENTRIES) {
            return;
        }
        for (copy, sub, layout, said) in self.entries.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            match copy.seat() {
                Some(seat) => seat.submitted(copy, *sub, *layout, *said),
                None => copy.stated(*sub, *layout),
            }
            copy.note_named(submission);
        }
    }

    pub(super) fn own_use(&self, copy: &std::sync::Arc<crate::textures::resource::HostTexture>, wanted: u32) {
        let Some(rest) = copy.rest() else { return };
        let wanted = legal_for(copy.flags(), wanted);
        let to = if wanted & !rest == 0 {
            rest
        } else if self.list.on_compute() {
            compute_state(wanted)
        } else {
            wanted
        };
        let from = {
            self.touch(touched::AWAY);
            let mut away = self.away.lock().unwrap_or_else(|e| e.into_inner());
            let at = away.iter().position(|(c, _)| std::sync::Arc::ptr_eq(c, copy));
            let from = at.map_or(rest, |at| away[at].1);
            match at {
                _ if from == to => return,
                Some(at) if to == rest => drop(away.swap_remove(at)),
                Some(at) => away[at].1 = to,
                None => away.push((copy.clone(), to)),
            }
            from
        };
        self.list.transition(&copy.texture, D3D12_RESOURCE_STATES(from as i32), D3D12_RESOURCE_STATES(to as i32));
    }

    fn rest_owned_textures(&self) {
        let away = if self.may_hold(touched::AWAY) {
            std::mem::take(&mut *touched::lock(&self.away))
        } else {
            Vec::new()
        };
        let barriers: Vec<D3D12_RESOURCE_BARRIER> = away
            .iter()
            .filter_map(|(copy, state)| {
                let rest = copy.rest()?;
                Some(transition(&copy.texture, D3D12_RESOURCE_STATES(*state as i32), D3D12_RESOURCE_STATES(rest as i32)))
            })
            .collect();
        if let Some(trace) = &self.list.finish {
            trace.restoring(away.len(), barriers.len());
        }
        self.list.resource_barriers(&barriers);
    }

    pub(crate) fn mark(&self, repeat: Repeat) {
        let bits = u8::from(repeat.syncs) | (u8::from(repeat.again) << 1) | (u8::from(repeat.worked) << 2);
        self.repeat.store(bits, Ordering::Relaxed);
    }

    pub(super) fn repeat(&self) -> Repeat {
        let bits = self.repeat.load(Ordering::Relaxed);
        Repeat { syncs: bits & 1 != 0, again: bits & 2 != 0, worked: bits & 4 != 0 }
    }

    pub(crate) fn untouched(&self) -> bool {
        {
            let deferred = self.deferred();
            if !(deferred.copies.is_empty()
                && deferred.uploads.is_empty()
                && deferred.kept.is_empty()
                && deferred.copies_held.is_empty()
                && deferred.copies_listed.is_empty()
                && deferred.held.is_empty()
                && deferred.textures.is_empty()
                && deferred.indexed.is_none()
                && deferred.writes.is_empty()
                && deferred.backs.is_empty()
                && deferred.at_close.is_empty())
            {
                return false;
            }
        }
        !self.may_hold(touched::NAMED) || touched::lock(&self.named).is_empty()
    }

    pub(super) fn facts(&self) -> super::list_census::Facts {
        super::list_census::Facts {
            work: self.list.work_bits(),
            traces: !self.untouched(),
            ends_at_write: self.ends_at_write(),
            pipeline: !self.pipelines.lock().unwrap_or_else(|e| e.into_inner()).is_empty(),
        }
    }

    pub(crate) fn used_pipeline(&self, name: &str) {
        self.touch(touched::PIPELINES);
        self.pipelines.lock().unwrap_or_else(|e| e.into_inner()).add(0, name);
    }

    pub(crate) fn used_pipeline_state(&self, pso: usize, name: &str) {
        let pso = if record_lean() { pso } else { 0 };
        self.touch(touched::PIPELINES);
        self.pipelines.lock().unwrap_or_else(|e| e.into_inner()).add(pso, name);
    }

    pub(crate) fn keep_pipeline<'a>(
        &self,
        pso: &'a ID3D12PipelineState,
        root: &'a ID3D12RootSignature,
        name: &str,
    ) -> (KeptByList<'a, ID3D12PipelineState>, KeptByList<'a, ID3D12RootSignature>) {
        let raw = pso.as_raw() as usize;
        if keep_lately() && record_lean() {
            let id = self.id() as usize;
            kept_lately::keep_pipeline_in(&self.deferred, &self.pipelines_lately, id, pso, root, || {
                self.used_pipeline_state(raw, name);
            });
        } else {
            self.used_pipeline_state(raw, name);
            self.keep(pso);
            self.keep(root);
        }
        (KeptByList::new(pso), KeptByList::new(root))
    }

    pub(crate) fn wrote(&self) -> Vec<(usize, std::sync::Arc<crate::textures::resource::HostTexture>)> {
        self.deferred().wrote.iter().map(|(&k, c)| (k, c.clone())).collect()
    }

    pub(crate) fn mark_cut_readbacks(&self, cut: &std::sync::Arc<crate::memory::copy_back::buffers::CutReadbacks>, last: bool) {
        self.deferred().cut_readbacks = Some((cut.clone(), last));
    }

    pub(crate) fn cut_readbacks(&self) -> Option<(std::sync::Arc<crate::memory::copy_back::buffers::CutReadbacks>, bool)> {
        self.deferred().cut_readbacks.clone()
    }

    pub(crate) fn record_behind(&self, graphics: bool, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> Option<ID3D12CommandList> {
        let compute = !graphics && self.list.on_compute();
        let list = self.behind[usize::from(compute)].get_or_init(|| host().and_then(|h| h.behind_list(compute))).as_ref()?;
        let recorded = unsafe {
            self.open_side(LEASE_READBACK, list).and_then(|()| {
                crate::diag::card_time::open_engine_list_timing(list, false, "layer: copies back behind the lists");
                record(list);
                crate::diag::card_time::close_engine_list_timing(list);
                list.Close()
            })
        };
        if let Err(e) = recorded {
            fail_hr(e.code(), format_args!("a host list of texture copies back did not record ({e})"));
        }
        self.closed_side(LEASE_READBACK);
        list.cast().ok()
    }

    pub(crate) fn end_at_write(&self) {
        self.deferred().ends_at_write = true;
    }

    pub(crate) fn ends_at_write(&self) -> bool {
        self.deferred().ends_at_write
    }

    pub(crate) fn note_open_use(&self, object: &std::sync::Arc<crate::memory::buffer_objects::Object>) -> bool {
        let mut d = self.deferred();
        if d.open_uses.iter().any(|o| std::sync::Arc::ptr_eq(o, object)) {
            return false;
        }
        d.open_uses.push(object.clone());
        drop(d);
        #[cfg(feature = "diagnostics")]
        crate::memory::buffer_objects::used_open(object);
        true
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn noted_open_use(&self, object: &std::sync::Arc<crate::memory::buffer_objects::Object>) -> bool {
        self.deferred().open_uses.iter().any(|o| std::sync::Arc::ptr_eq(o, object))
    }

    pub(crate) fn claim_open_uses(&self) -> Vec<std::sync::Arc<crate::memory::buffer_objects::Object>> {
        std::mem::take(&mut self.deferred().open_uses)
    }

    pub(crate) fn refresh_key(&self) -> (u64, u64) {
        (self.id(), self.refresh_epoch.load(Ordering::Relaxed))
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn refresh_asked(&self, shadow: &std::sync::Arc<crate::memory::shadow::Shadow>, address: usize, len: usize) -> bool {
        self.deferred().refreshed.contains(&(std::sync::Arc::as_ptr(shadow) as usize, address, len))
    }

    pub(crate) fn copies_into(&self, buffer: &ID3D12Resource) {
        let raw = buffer.as_raw() as usize;
        self.touch(touched::COPIED_INTO);
        let mut into = self.copied_into.lock().unwrap_or_else(|e| e.into_inner());
        if !into.contains(&raw) {
            into.push(raw);
        }
    }

    pub(super) fn structures(
        &self,
    ) -> std::sync::MutexGuard<'_, super::structure_access::StructureAccess> {
        self.structures.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn structure_read(&self, at: u64, len: u64) {
        if super::structure_access::ordered() {
            self.touch(touched::STRUCTURES);
            self.structures().read(at, len);
        }
    }

    pub(crate) fn structure_write(&self, at: u64, len: u64) {
        if super::structure_access::ordered() {
            self.touch(touched::STRUCTURES);
            self.structures().write(at, len);
        }
    }

    pub(crate) fn structure_reach(&self, under: &super::structure_access::Underlying) {
        if super::structure_access::ordered() {
            self.touch(touched::STRUCTURES);
            self.structures().reach(under);
        }
    }

    pub(crate) fn hold_listed(&self, copies: &std::sync::Arc<crate::memory::shadow::Listed>) {
        if copies.all.is_empty() {
            return;
        }
        self.follows_reads_at_any_time(&copies.all);
        let mut deferred = self.deferred();
        if !deferred.copies_listed.iter().any(|held| std::sync::Arc::ptr_eq(held, copies)) {
            deferred.copies_listed.push(copies.clone());
        }
    }

    pub(crate) fn hold_copy(&self, shadow: &std::sync::Arc<crate::memory::shadow::Shadow>) -> bool {
        self.follows_a_hold(shadow);
        let copy = std::sync::Arc::as_ptr(shadow) as usize;
        let lately = &self.held_lately[used_lately::set_of(copy)];
        let first = if lately.contains(copy) {
            false
        } else {
            let mut deferred = self.deferred();
            let first = match deferred.copies_held.entry(copy) {
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(shadow.clone());
                    true
                }
                std::collections::hash_map::Entry::Occupied(_) => false,
            };
            lately.remember(copy);
            first
        };
        #[cfg(feature = "diagnostics")]
        {
            use crate::submission::descriptor::host::drawstat;
            drawstat::add(if first { drawstat::COPIES_HELD } else { drawstat::COPIES_HELD_AGAIN }, 1);
        }
        first
    }

    #[cfg(any(test, feature = "diagnostics"))]
    pub(crate) fn holds_copy(&self, shadow: &std::sync::Arc<crate::memory::shadow::Shadow>) -> bool {
        self.deferred().holds_copy(std::sync::Arc::as_ptr(shadow) as usize)
    }

    pub(crate) fn keep(&self, object: &impl Interface) {
        let mut deferred = self.deferred();
        if deferred.kept_ids.insert(object.as_raw() as usize)
            && let Ok(object) = object.cast::<windows::core::IUnknown>()
        {
            deferred.kept.push(object);
        }
    }

    pub(crate) fn first(&self, id: usize) -> bool {
        self.deferred().kept_ids.insert(id)
    }

    pub(crate) fn hold(&self, thing: Box<dyn std::any::Any + Send>) {
        self.deferred().held.push(thing);
    }

    pub(crate) fn queries(&self) -> &crate::submission::query::OnList {
        &self.queries
    }

    pub(crate) fn id(&self) -> u64 {
        self.id.load(Ordering::Relaxed)
    }

    pub(crate) fn recording(&self) -> u64 {
        self.recording.load(Ordering::Relaxed)
    }

    pub(crate) fn counts_as_part_of(&self, list: &HostList) {
        self.recording.store(list.recording(), Ordering::Relaxed);
    }

    pub(crate) fn goes_on_from(&self, before: &HostList) {
        self.counts_as_part_of(before);
        if carries_card_writes() {
            let written = before.deferred().gpu_written.clone();
            self.deferred().gpu_written.extend(written);
        }
    }

    pub(crate) fn fixed_key(&self) -> u64 {
        self.fixed_key.load(Ordering::Relaxed)
    }

    pub(crate) fn fixed_state_lost(&self) {
        self.fixed_key.store(issue_id(), Ordering::Relaxed);
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn barrier_marks(&self) -> std::sync::MutexGuard<'_, crate::submission::barriers::Marks> {
        self.barrier_marks.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn heap_pass_due(&self, stamp: u64) {
        self.heap_pass_due.fetch_max(stamp, Ordering::Relaxed);
    }

    pub(crate) fn heap_pass_due_stamp(&self) -> u64 {
        self.heap_pass_due.load(Ordering::Relaxed)
    }

    pub(crate) fn heap_pass_relied(&self, stamp: u64) {
        self.heap_pass_relied.fetch_max(stamp, Ordering::Relaxed);
    }

    pub(crate) fn heap_pass_relied_stamp(&self) -> u64 {
        self.heap_pass_relied.load(Ordering::Relaxed)
    }

    pub(crate) fn heap_pass_ran(&self, stamp: u64) {
        self.heap_pass_ran.fetch_max(stamp, Ordering::Relaxed);
    }

    pub(crate) fn heap_pass_ran_stamp(&self) -> u64 {
        self.heap_pass_ran.load(Ordering::Relaxed)
    }

    pub(crate) fn fresh(&self) -> bool {
        !self.released() && !self.repeat().again
    }

    pub(crate) fn require_gather_recovery(&self) {
        self.gather_recovery.store(true, Ordering::Relaxed);
    }

    pub(super) fn needs_gather_recovery(&self) -> bool {
        self.gather_recovery.load(Ordering::Relaxed)
    }

    pub(crate) fn first_use(&self, key: usize) -> bool {
        self.deferred().textures.insert(key)
    }
}

pub(crate) fn range_names(sub: [u32; 6], shape: [u32; 3], index: u32) -> bool {
    if sub[1] == 0 {
        return sub[0] == u32::MAX || sub[0] == index;
    }
    let (mips, slices) = (shape[0].max(1), shape[1].max(1));
    let (mip, slice, plane) = (index % mips, index / mips % slices, index / (mips * slices));
    let within = |at: u32, start: u32, count: u32| at >= start && at - start < count;
    within(mip, sub[0], sub[1]) && within(slice, sub[2], sub[3]) && within(plane, sub[4], sub[5])
}

fn layout_after(start: u32, entries: impl IntoIterator<Item = ([u32; 6], u32)>, shape: [u32; 3], index: u32) -> u32 {
    entries.into_iter().filter(|&(sub, _)| range_names(sub, shape, index)).last().map_or(start, |(_, layout)| layout)
}
