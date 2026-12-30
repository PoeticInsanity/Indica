// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use super::behind_flights::{CARD_COPIES, CARD_ORDER, MirrorCopy, PLANNED, Planned};
use super::compute_queue::{constant_rows, constants_kept};
use crate::presentation::between::{self, Block, Table};
use crate::submission::tablefill::Described;

mod fills;
mod sources;

#[cfg(test)]
pub(crate) use fills::done_together_for_test;
pub(super) use fills::line as fills_line;
pub(super) use sources::line as sources_line;

pub(crate) static PREPARING: [std::sync::atomic::AtomicU64; 2] = [
    std::sync::atomic::AtomicU64::new(0),
    std::sync::atomic::AtomicU64::new(0),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum StepFrom {
    CopyRegion,
    CopyResource,
    FillTable,
    FillRoot,
    FillUpload,
    FillFootprint,
}

impl StepFrom {
    #[cfg(feature = "diagnostics")]
    pub(crate) const N: usize = 6;
    #[cfg(feature = "diagnostics")]
    pub(crate) const ALL: [StepFrom; Self::N] =
        [Self::CopyRegion, Self::CopyResource, Self::FillTable, Self::FillRoot, Self::FillUpload, Self::FillFootprint];

    #[cfg(feature = "diagnostics")]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::CopyRegion => "title buffer-region copies",
            Self::CopyResource => "title whole-buffer copies",
            Self::FillTable => "fills for table constant views",
            Self::FillRoot => "fills for root constant views not on 256 bytes",
            Self::FillUpload => "fills of upload blocks",
            Self::FillFootprint => "fills of texture copy footprints",
        }
    }
}

pub(super) enum Step {
    Copy(usize, usize, usize, StepFrom),
    Fill(usize, usize, usize, StepFrom),
    Refresh(std::sync::Arc<crate::memory::shadow::Shadow>, usize, usize, Ask),
    Run(Box<dyn Fn() + Send>),
    Host(Box<dyn Fn() + Send>),
    HostRead(usize, usize, Box<dyn Fn() + Send>),
    GpuWrite(std::sync::Arc<crate::memory::shadow::Shadow>, usize, usize),
    Exact(std::sync::Arc<crate::memory::shadow::Shadow>, usize, usize, Ask),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IndexedViews {
    Reader(u64),
    Refresh(u64),
}

pub(super) struct HeapWrite {
    pub(super) copy: std::sync::Arc<crate::memory::shadow::Shadow>,
    pub(super) address: u64,
    pub(super) len: u64,
    pub(super) program: u64,
    pub(super) phase: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stored {
    pub(super) from: u64,
    pub(super) to: u64,
    pub(super) once: bool,
    pub(super) begins: bool,
    pub(super) sized: bool,
    pub(super) program: u64,
}

const FIRST_WORD: u64 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Filled {
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) len: usize,
}

#[derive(Default)]
pub(super) struct Deferred {
    pub(super) copies: Vec<Step>,
    pub(super) uploads: Vec<ID3D12Resource>,
    upload_bytes: u64,
    upload_held: u64,
    pub(super) kept: Vec<windows::core::IUnknown>,
    pub(super) kept_ids: FastSet<usize>,
    pub(super) copies_held: FastMap<usize, std::sync::Arc<crate::memory::shadow::Shadow>>,
    pub(super) copies_listed: Vec<std::sync::Arc<crate::memory::shadow::Listed>>,
    pub(super) held: Vec<Box<dyn std::any::Any + Send>>,
    pub(super) refreshed: FastSet<(usize, usize, usize)>,
    pub(super) textures: FastSet<usize>,
    pub(super) indexed: Option<IndexedViews>,
    pub(super) writes: Vec<(usize, crate::submission::queue::Written, usize)>,
    pub(super) backs: Vec<super::read_back_ring::Rows>,
    pub(super) wrote: FastMap<usize, std::sync::Arc<crate::textures::resource::HostTexture>>,
    pub(super) cut_readbacks: Option<(std::sync::Arc<crate::memory::copy_back::buffers::CutReadbacks>, bool)>,
    pub(super) texture_backs: Vec<crate::memory::copy_back::Back>,
    readbacks: Vec<(std::sync::Arc<crate::memory::shadow::Shadow>, crate::memory::copy_back::readbacks::Ranges)>,
    pub(super) readback_backs: Vec<crate::memory::copy_back::readbacks::Back>,
    pub(super) budget_zeroed: bool,
    pub(super) budget_unread: bool,
    pub(super) watched: Option<super::budget::Watched>,
    pub(super) indirect_used: u64,
    pub(super) indirect_inputs: Vec<indirect::Inputs>,
    pub(super) open_uses: Vec<std::sync::Arc<crate::memory::buffer_objects::Object>>,
    pub(super) at_close: crate::submission::fills_at_close::AtClose,
    #[cfg(feature = "diagnostics")]
    pub(super) heap_constants: crate::diag::heap_constants::HeapConstantSnapshot,
    pub(super) ends_at_write: bool,
    pub(super) gpu_written: Vec<(usize, usize)>,
    pub(super) heap_writes: Vec<HeapWrite>,
    pub(super) stored: Vec<Stored>,
    pub(super) goes_only_once: bool,
    pub(super) fills_shared_pages: bool,
    pub(super) holds_no_words: bool,
    pub(super) goes_in_the_first_image: bool,
    pub(super) tops: Vec<u64>,
    pub(super) tops_read: Vec<super::middle::Read>,
    pub(super) grows_hair: bool,
    pub(super) called_again: Option<super::middle::Noted>,
    pub(super) stores_anywhere: bool,
    pub(super) begun_anew: Vec<usize>,
    pub(super) alike: super::middle::Alike,
    pub(super) lamps: super::middle::LampNotes,
    pub(super) histories: Vec<std::sync::Arc<crate::textures::resource::HostTexture>>,
    pub(super) carried: super::middle::CarriedOver,
    pub(super) read_again: Vec<usize>,
    pub(super) taken_back: Vec<usize>,
    pub(super) followed: super::middle::Followed,
    pub(super) tables: Vec<Table>,
    pub(super) programs: Vec<(u64, u64)>,
    pub(super) seen: Option<between::Seen>,
    pub(super) read_aside: Option<super::middle::ReadAside>,
    pub(super) filled: Vec<Filled>,
    pub(super) copied: Vec<Block>,
    pub(super) views_of_their_own: Vec<super::middle::pieces::Own>,
}

fn upload_allocation(size: u64) -> u64 {
    size.max(1).next_multiple_of(64 << 10)
}

impl Deferred {
    pub(super) fn held_copies(&self) -> impl Iterator<Item = &std::sync::Arc<crate::memory::shadow::Shadow>> {
        self.copies_held.values().chain(self.copies_listed.iter().flat_map(|list| list.only_held()))
    }

    pub(super) fn holds_copy(&self, copy: usize) -> bool {
        self.copies_held.contains_key(&copy)
            || self.copies_listed.iter().any(|list| list.only_held().any(|held| std::sync::Arc::as_ptr(held) as usize == copy))
    }

    pub(super) fn hold_upload(&mut self, buffer: ID3D12Resource, size: u64) {
        ALIVE[6].fetch_add(1, Ordering::Relaxed);
        ALIVE[7].fetch_add(size, Ordering::Relaxed);
        self.count_upload(size);
        self.uploads.push(buffer);
    }

    fn count_upload(&mut self, size: u64) {
        self.upload_bytes += size;
        self.upload_held = self.upload_held.saturating_add(upload_allocation(size));
    }

    fn take_uploads(&mut self) -> (Vec<ID3D12Resource>, u64) {
        if self.uploads.is_empty() && self.upload_held == 0 {
            return (Vec::new(), 0);
        }
        ALIVE[6].fetch_sub(self.uploads.len() as u64, Ordering::Relaxed);
        ALIVE[7].fetch_sub(std::mem::take(&mut self.upload_bytes), Ordering::Relaxed);
        let held = std::mem::take(&mut self.upload_held);
        (if self.uploads.is_empty() { Vec::new() } else { std::mem::take(&mut self.uploads) }, held)
    }
}

impl Deferred {
    pub(super) fn clear(&mut self) -> (Vec<ID3D12Resource>, u64) {
        let released = if super::objects::release::on() { self.take_uploads() } else { (Vec::new(), 0) };
        let Deferred {
            copies,
            uploads,
            upload_bytes,
            upload_held,
            kept,
            kept_ids,
            copies_held,
            copies_listed,
            held,
            refreshed,
            textures,
            indexed,
            writes,
            backs,
            wrote,
            cut_readbacks,
            texture_backs,
            readbacks,
            readback_backs,
            budget_zeroed,
            budget_unread,
            watched,
            indirect_used,
            indirect_inputs,
            open_uses,
            at_close,
            #[cfg(feature = "diagnostics")]
            heap_constants,
            ends_at_write,
            gpu_written,
            heap_writes,
            stored,
            goes_only_once,
            fills_shared_pages,
            holds_no_words,
            goes_in_the_first_image,
            tops,
            tops_read,
            grows_hair,
            called_again,
            stores_anywhere,
            begun_anew,
            alike,
            lamps,
            histories,
            carried,
            read_again,
            taken_back,
            followed,
            tables,
            programs,
            seen,
            read_aside,
            filled,
            copied,
            views_of_their_own,
        } = self;
        ALIVE[6].fetch_sub(uploads.len() as u64, Ordering::Relaxed);
        ALIVE[7].fetch_sub(*upload_bytes, Ordering::Relaxed);
        copies.reuse();
        uploads.reuse();
        *upload_bytes = 0;
        *upload_held = 0;
        kept.reuse();
        kept_ids.reuse();
        copies_held.reuse();
        copies_listed.reuse();
        held.reuse();
        refreshed.reuse();
        let reclaim =
            crate::overlay::bench::drain::texture_table(|| (textures.len(), textures.capacity()));
        textures.reuse();
        *indexed = None;
        if let Some(sequence) = reclaim {
            tracing::info!(sequence, "benchmark stage: texture table released");
        }
        writes.reuse();
        backs.reuse();
        wrote.reuse();
        *cut_readbacks = None;
        texture_backs.reuse();
        readbacks.reuse();
        readback_backs.reuse();
        *budget_zeroed = false;
        *budget_unread = false;
        *watched = None;
        *indirect_used = 0;
        indirect_inputs.reuse();
        open_uses.reuse();
        at_close.reuse();
        #[cfg(feature = "diagnostics")]
        heap_constants.reuse();
        *ends_at_write = false;
        gpu_written.reuse();
        heap_writes.reuse();
        stored.reuse();
        *goes_only_once = false;
        *fills_shared_pages = false;
        *holds_no_words = false;
        *goes_in_the_first_image = false;
        tops.reuse();
        tops_read.reuse();
        *grows_hair = false;
        *called_again = None;
        *stores_anywhere = false;
        begun_anew.reuse();
        *alike = Default::default();
        lamps.forget();
        histories.reuse();
        *carried = Default::default();
        read_again.reuse();
        taken_back.reuse();
        followed.clear();
        tables.reuse();
        programs.reuse();
        *seen = None;
        *read_aside = None;
        filled.reuse();
        copied.reuse();
        views_of_their_own.reuse();
        released
    }
}

impl Drop for Deferred {
    fn drop(&mut self) {
        let (uploads, held) = self.take_uploads();
        super::objects::release::release_later(uploads, held);
    }
}

impl HostList {
    pub(super) fn deferred(&self) -> std::sync::MutexGuard<'_, Deferred> {
        self.deferred.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn note_store(&self, copy: &std::sync::Arc<crate::memory::shadow::Shadow>, address: u64, len: u64) {
        self.follows_a_store(copy);
        let writer = crate::submission::draw::Writer::now();
        let fills_shared_pages = writer.in_the_title_s_only && super::middle::shares_the_memory_of_others(copy);
        if !(writer.stores || writer.once || writer.begins || fills_shared_pages) || !self.is_noted() {
            return;
        }
        let mut work = self.deferred();
        work.fills_shared_pages |= fills_shared_pages;
        if !(writer.stores || writer.once || writer.begins) {
            return;
        }
        let left = copy.left(address);
        let sized = len < left || !copy.fed();
        let to = address + if sized { len.min(left) } else { FIRST_WORD.min(left) };
        let stored = Stored { from: address, to, once: writer.once, begins: writer.begins, sized, program: writer.program };
        if !work.stored.iter().rev().take(16).any(|lately| *lately == stored) {
            work.stored.push(stored);
        }
        if writer.stores && copy.fed() {
            let lately = work.heap_writes.iter().rev().take(16);
            if !{ lately }.any(|write| write.address == address && write.len == len) {
                let phase = crate::diag::card_time::guest_phase();
                work.heap_writes.push(HeapWrite { copy: copy.clone(), address, len, program: writer.program, phase });
            }
        }
    }

    pub(crate) fn note_stores_anywhere(&self) {
        self.deferred().stores_anywhere = true;
    }

    pub(crate) fn note_begun_anew(&self, texture: usize) {
        self.deferred().begun_anew.push(texture);
    }

    pub(super) fn notes_the_lamps(&self, note: impl FnOnce(&mut super::middle::LampNotes)) {
        note(&mut self.deferred().lamps);
    }

    pub(super) fn leaves_alike_out(&self) -> bool {
        self.deferred().alike.is_left_out()
    }

    pub(super) fn note_left_out_alike(&self, kind: usize) {
        self.deferred().alike.note(kind);
    }

    pub(super) fn note_alike_cut(&self) {
        self.deferred().alike.is_cut();
    }

    pub(super) fn note_history(&self, texture: std::sync::Arc<crate::textures::resource::HostTexture>) {
        self.deferred().histories.push(texture);
    }

    pub(super) fn note_carried(&self, carried: super::middle::CarriedOver) {
        let mut work = self.deferred();
        work.carried = work.carried.with(carried);
    }

    pub(super) fn note_read_again(&self, textures: &[usize]) {
        self.deferred().read_again.extend_from_slice(textures);
    }

    pub(crate) fn note_taken_back(&self, texture: usize) {
        self.deferred().taken_back.push(texture);
    }

    pub(crate) fn note_fills_shared_pages(&self) {
        self.deferred().fills_shared_pages = true;
    }

    #[cfg(test)]
    pub(crate) fn may_run_again_for_test(&self) -> bool {
        !self.deferred().holds_no_words
    }

    pub(super) fn note_holds_no_words(&self) {
        self.deferred().holds_no_words = true;
    }

    pub(crate) fn note_goes_only_once(&self) {
        if super::middle::asked() {
            self.deferred().goes_only_once = true;
        }
    }

    pub(crate) fn note_goes_in_the_first_image(&self) {
        self.deferred().goes_in_the_first_image = true;
    }

    pub(crate) fn note_builds_tops(&self, tops: Vec<u64>) {
        self.deferred().tops = tops;
    }

    pub(super) fn note_reads_a_top(&self, read: super::middle::Read) {
        let read_so_far = &mut self.deferred().tops_read;
        if !read_so_far.contains(&read) {
            read_so_far.push(read);
        }
    }

    pub(super) fn note_grows_hair(&self) {
        self.deferred().grows_hair = true;
    }

    pub(crate) fn note_called_again(&self, call: super::middle::Call) {
        let noted = super::middle::Noted::of(call);
        self.deferred().called_again = Some(noted);
    }

    pub(crate) fn note_table(&self, at: u64, described: Described) {
        if described != Described::None && self.is_noted() && super::middle::moves() {
            let table = Table { at, described };
            let tables = &mut self.deferred().tables;
            if tables.last() != Some(&table) {
                tables.push(table);
            }
        }
    }

    pub(crate) fn note_drawn_from(&self, hash: &str, tables: impl Iterator<Item = u64>) {
        if self.is_noted() && super::middle::reads_are_noted() {
            let by = u64::from_str_radix(hash, 16).unwrap_or(0);
            let programs = &mut self.deferred().programs;
            for of in tables.map(|table| (table, by)) {
                if programs.iter().rev().take(8).all(|known| *known != of) {
                    programs.push(of);
                }
            }
        }
    }

    pub(crate) fn note_view_of_its_own(&self, own: super::middle::pieces::Own) {
        self.deferred().views_of_their_own.push(own);
    }

    fn note_filled(&self, to: *mut u8, from: *const u8, len: usize) {
        if self.is_noted() && super::middle::moves() {
            self.deferred().filled.push(Filled { from: from as usize, to: to as usize, len });
            self.note_copied(from as u64, len as u64);
        }
    }

    pub(crate) fn note_copied(&self, from: u64, len: u64) {
        if self.is_noted() && super::middle::moves() && between::follows_the_copy_of(len) && crate::memory::fed_heap::holds(from, len) {
            self.deferred().copied.push(Block { at: from, len: len as u32 });
        }
    }

    pub(crate) fn begin_indexed_views(&self, table: u64) -> bool {
        let mut work = self.deferred();
        if work.indexed.is_some() {
            return false;
        }
        work.indexed = Some(IndexedViews::Reader(table));
        true
    }

    pub(crate) fn carries_indexed_refreshes(&self, table: u64) {
        self.deferred().indexed = Some(IndexedViews::Refresh(table));
    }

    pub(crate) fn defer_copy(&self, dst: *mut u8, src: *const u8, len: usize, from: StepFrom) {
        let mut deferred = self.deferred();
        deferred
            .copies
            .push(Step::Copy(dst as usize, src as usize, len, from));
        deferred.refreshed.clear();
        self.refresh_epoch.fetch_add(1, Ordering::Relaxed);
        self.title_writes.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn write_mark(&self) -> (usize, u64) {
        let deferred = self.deferred();
        (deferred.copies.len(), self.title_writes.load(Ordering::Relaxed))
    }

    pub(crate) fn title_writes(&self) -> u64 {
        self.title_writes.load(Ordering::Relaxed)
    }

    pub(crate) fn writes_since(
        &self,
        from: usize,
        ranges: &[(usize, usize)],
    ) -> Option<(usize, u64)> {
        let deferred = self.deferred();
        let meets = |at: usize, len: usize| {
            ranges
                .iter()
                .any(|&(r, n)| at < r.saturating_add(n) && r < at.saturating_add(len))
        };
        let since = deferred.copies.get(from..)?;
        let written = since.iter().any(|step| match step {
            Step::Copy(dst, _, len, _) => meets(*dst, *len),
            Step::GpuWrite(_, at, len) => meets(*at, *len),
            Step::Run(_) => true,
            _ => false,
        });
        (!written).then(|| (deferred.copies.len(), self.title_writes.load(Ordering::Relaxed)))
    }

    pub(crate) fn card_constants(&self, shadow: &crate::memory::shadow::Shadow, address: u64, len: u64) -> Option<u64> {
        let (buffer, at) = self.card_constants_at(shadow, address, len)?;
        Some(unsafe { buffer.GetGPUVirtualAddress() } + at)
    }

    pub(crate) fn card_constants_at(
        &self,
        shadow: &crate::memory::shadow::Shadow,
        address: u64,
        len: u64,
    ) -> Option<(ID3D12Resource, u64)> {
        self.card_constants_reaching(shadow, address, len, len)
    }

    pub(crate) fn card_constants_reaching(
        &self,
        shadow: &crate::memory::shadow::Shadow,
        address: u64,
        len: u64,
        reach: u64,
    ) -> Option<(ID3D12Resource, u64)> {
        let host = host()?;
        let offset = shadow.offset_in(address)?;
        if len == 0 || shadow.left(address) < len {
            return None;
        }
        let tail = reach.saturating_sub(len);
        let zeros = if tail == 0 {
            None
        } else if tail <= crate::memory::shadow::ZEROS_LEN {
            Some(crate::memory::shadow::zeros_buffer()?.clone())
        } else {
            return None;
        };
        let read = constants_kept::on().then(|| constants_kept::Read {
            buffer: shadow.buffer.as_raw() as usize,
            offset,
            address,
            bytes: len,
            reach,
            refresh: self.refresh_key().1,
        });
        if let Some(copy) = read.as_ref().and_then(|read| self.list.notes().kept.found(read)) {
            return Some(copy);
        }
        let kept = self.list.notes().kept.set_aside();
        let room = (len + tail).next_multiple_of(256);
        self.touch(super::lists::touched::CARD_CONSTANTS);
        let mut c = self.card_constants.lock().unwrap_or_else(|e| e.into_inner());
        let (buffer, at, was_readable) = c.alloc(host, room)?;
        let buffer = buffer.clone();
        let constants = D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER
            | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE
            | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
        let (to, from) = (buffer.clone(), shadow.buffer.clone());
        let scoped = self.list.on_compute() || crate::submission::barriers::card_copy::scoped();
        if scoped && constant_rows::on() {
            let zeros = zeros.map(|zeros| (zeros, tail));
            let copied = constant_rows::Copied { to: (to, at), from: (from, offset), bytes: len, zeros };
            self.list.copies_constants((address, len), was_readable, copied);
        } else {
            self.list.call(move |l| unsafe {
                use crate::submission::barriers::card_copy;
                let sides =
                    scoped.then(|| (card_copy::on_compute(l), Some(from.as_raw()), to.as_raw()));
                if let Some((compute, source, slab)) = sides {
                    card_copy::record(
                        l,
                        &card_copy::before_copy(compute, source, slab, was_readable),
                    );
                } else {
                    if was_readable {
                        l.ResourceBarrier(&[transition(
                            &to,
                            constants,
                            D3D12_RESOURCE_STATE_COPY_DEST,
                        )]);
                    }
                    l.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                        ..Default::default()
                    }]);
                }
                l.CopyBufferRegion(&to, at, &from, offset, len);
                if let Some(zeros) = &zeros {
                    l.CopyBufferRegion(&to, at + len, zeros, 0, tail);
                }
                if let Some((compute, source, slab)) = sides {
                    card_copy::record(l, &card_copy::after_copy(compute, source, slab));
                } else {
                    l.ResourceBarrier(&[transition(&to, D3D12_RESOURCE_STATE_COPY_DEST, constants)]);
                }
            });
        }
        c.readable = true;
        drop(c);
        if let Some(read) = read {
            self.list.keeps_constants(kept, read, (buffer.clone(), at));
        }
        self.touch(super::lists::touched::CARD_READS);
        self.card_reads.lock().unwrap_or_else(|e| e.into_inner()).push((
            std::ptr::from_ref(shadow) as usize,
            address as usize,
            (address + len) as usize,
        ));
        Some((buffer, at))
    }

    fn queue_mirror_copy(
        &self,
        source: &std::sync::Arc<crate::memory::shadow::Shadow>,
        dest: &std::sync::Arc<crate::memory::shadow::Shadow>,
        dst: usize,
        src: usize,
        len: usize,
        batch: &mut Batch,
    ) {
        let (Some(from), Some(to)) = (source.offset_in(src as u64), dest.offset_in(dst as u64)) else {
            return;
        };
        batch.add(source, src, len, Ask::sized(Who::Fill, len as u64));
        batch.add(dest, dst, len, Ask::sized(Who::Fill, len as u64));
        batch.flush_one(dest);
        {
            let _phase = crate::diag::vm_calls::enter_phase(crate::diag::vm_calls::SubmissionPhase::Declare);
            dest.writing(dst, len);
        }
        self.card_declared.lock().unwrap_or_else(|e| e.into_inner()).push((dest.clone(), dst, len));
        CARD_COPIES.with(|c| {
            c.borrow_mut().push(MirrorCopy {
                src: source.clone(),
                from,
                dst: dest.clone(),
                to,
                len: len as u64,
            })
        });
    }

    pub(crate) fn defer_fill(&self, dst: *mut u8, src: *const u8, len: usize, from: StepFrom) {
        self.note_filled(dst, src, len);
        let src = crate::memory::streamed::card_pieces::readable(src as u64, len as u64, crate::memory::streamed::card_pieces::Reader::Fill) as *const u8;
        let mut deferred = self.deferred();
        if deferred.at_close.hold(dst as usize, src as usize, len, from) {
            return;
        }
        deferred.copies.push(Step::Fill(dst as usize, src as usize, len, from));
    }

    pub(crate) fn fill_now(&self, dst: *mut u8, src: *const u8, len: usize, from: StepFrom) {
        self.note_filled(dst, src, len);
        let src = crate::memory::streamed::card_pieces::readable(src as u64, len as u64, crate::memory::streamed::card_pieces::Reader::Fill) as *const u8;
        let read = crate::memory::safe_copy::step();
        copy_mapped(dst, src, len, false);
        crate::host::fill_way(crate::host::FILL_ON_CPU);
        #[cfg(feature = "diagnostics")]
        crate::memory::safe_copy::count_step(from, read.how(), len);
        #[cfg(not(feature = "diagnostics"))]
        let _ = from;
        drop(read);
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn heap_constants(&self, address: u64, size: u32, pipeline: usize) {
        self.deferred().heap_constants.record_constant_range(address, size, pipeline);
    }

    pub(crate) fn defer_refresh(
        &self,
        shadow: &std::sync::Arc<crate::memory::shadow::Shadow>,
        address: usize,
        len: usize,
        ask: Ask,
    ) {
        let mut deferred = self.deferred();
        let key = (std::sync::Arc::as_ptr(shadow) as usize, address, len);
        if deferred.refreshed.insert(key) {
            deferred
                .copies
                .push(Step::Refresh(shadow.clone(), address, len, ask));
        }
    }

    pub(crate) fn defer_exact(
        &self,
        shadow: &std::sync::Arc<crate::memory::shadow::Shadow>,
        address: usize,
        len: usize,
        ask: Ask,
    ) {
        let mut deferred = self.deferred();
        let key = (std::sync::Arc::as_ptr(shadow) as usize, address, len | 1 << 63);
        if deferred.refreshed.insert(key) {
            deferred.copies.push(Step::Exact(shadow.clone(), address, len, ask));
        }
    }

    pub(crate) fn defer_gpu_write(
        &self,
        shadow: &std::sync::Arc<crate::memory::shadow::Shadow>,
        address: usize,
        len: usize,
    ) {
        let mut deferred = self.deferred();
        deferred.copies.push(Step::GpuWrite(shadow.clone(), address, len));
        deferred.gpu_written.push((address, address.saturating_add(len)));
        self.title_writes.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn defer_read_back(&self, rows: super::read_back_ring::Rows) {
        self.deferred().backs.push(rows);
    }

    pub(crate) fn defer_texture_backs(&self, backs: Vec<crate::memory::copy_back::Back>) {
        self.deferred().texture_backs.extend(backs);
    }

    pub(crate) fn note_readback(&self, shadow: &std::sync::Arc<crate::memory::shadow::Shadow>, address: usize, len: usize) {
        use crate::memory::copy_back::readbacks::{Ranges, apart};
        let end = address.saturating_add(len);
        let mut d = self.deferred();
        match d.readbacks.iter_mut().find(|(s, _)| std::sync::Arc::ptr_eq(s, shadow)) {
            Some((_, ranges)) => ranges.add(address, end, apart()),
            None => {
                let mut ranges = Ranges::default();
                ranges.add(address, end, apart());
                d.readbacks.push((shadow.clone(), ranges));
            }
        }
    }

    pub(crate) fn readback_writes(&self) -> Vec<(std::sync::Arc<crate::memory::shadow::Shadow>, crate::memory::copy_back::readbacks::Ranges)> {
        self.deferred().readbacks.clone()
    }

    pub(crate) fn defer_readback_backs(&self, backs: Vec<crate::memory::copy_back::readbacks::Back>) {
        self.deferred().readback_backs.extend(backs);
    }

    pub(crate) fn defer_write(&self, dst: *mut u8, what: crate::submission::queue::Written, bytes: usize) {
        self.deferred().writes.push((dst as usize, what, bytes));
    }

    pub(crate) fn defer(&self, work: impl Fn() + Send + 'static) {
        let mut deferred = self.deferred();
        deferred.copies.push(Step::Run(Box::new(work)));
        deferred.refreshed.clear();
        self.refresh_epoch.fetch_add(1, Ordering::Relaxed);
        self.title_writes.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn defer_host(&self, work: impl Fn() + Send + 'static) {
        self.deferred().copies.push(Step::Host(Box::new(work)));
    }

    pub(crate) fn defer_host_read(&self, src: *const u8, len: usize, work: impl Fn() + Send + 'static) {
        self.deferred()
            .copies
            .push(Step::HostRead(src as usize, len, Box::new(work)));
    }

    pub(super) fn run_deferred(&self, batch: &mut Batch) {
        #[cfg(feature = "diagnostics")]
        use crate::diag::copy_counts::{C, add};
        let _zone = coroq_telemetry::zone!("steps of a list");
        #[cfg(feature = "diagnostics")]
        crate::diag::texture_faults::stamp_list_binds(std::ptr::from_ref(self) as usize, started());
        {
            let mut deferred = self.deferred();
            deferred.at_close.run(false);
            #[cfg(feature = "diagnostics")]
            deferred.at_close.check();
            #[cfg(feature = "diagnostics")]
            deferred.heap_constants.take();
        }
        #[cfg(feature = "diagnostics")]
        crate::diag::pass_recorder::stamp_submitted_list(self);
        self.card_declared.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.card_closed.lock().unwrap_or_else(|e| e.into_inner()).clear();
        for step in &self.deferred().copies {
            if batch.fills.is_some() || !matches!(step, Step::Copy(..) | Step::Fill(..) | Step::Refresh(..) | Step::Exact(..)) {
                batch.told.lot_ends();
            }
            if batch.fills.as_mut().is_some_and(|fills| fills.hold(step)) {
                if let &Step::Fill(_, _, len, made) = step {
                    batch.told.add(made.source(), len);
                }
                continue;
            }
            let _zone = if coroq_telemetry::fine() {
                use coroq_telemetry::location as at;
                coroq_telemetry::Zone::at(match step {
                    Step::Copy(..) => at!("step: title buffer copy"),
                    Step::Fill(..) => at!("step: fill of upload memory"),
                    Step::Refresh(..) => at!("step: refresh"),
                    Step::Exact(..) => at!("step: exact refresh"),
                    Step::Run(_) => at!("step: work that may write title memory"),
                    Step::Host(_) | Step::HostRead(..) => at!("step: host work"),
                    Step::GpuWrite(..) => at!("step: shader writes declared"),
                })
            } else {
                coroq_telemetry::Zone::off()
            };
            let (copied, made) = match step {
                &Step::Copy(dst, src, len, made) => {
                    #[cfg(feature = "diagnostics")]
                    {
                        add(C::Copies, 1);
                        add(C::CopyBytes, len as u64);
                    }
                    if let Some((source, dest, extra)) = PLANNED.with(|p| match p.borrow().get(&(step as *const Step as usize)) {
                        Some(Planned::Copy(a, b, _, _, extra)) => Some((a.clone(), b.clone(), extra.clone())),
                        _ => None,
                    }) {
                        batch.told.lot_ends();
                        self.queue_mirror_copy(&source, &dest, dst, src, len, batch);
                        CARD_ORDER[0].fetch_add(1, Ordering::Relaxed);
                        CARD_ORDER[1].fetch_add(len as u64, Ordering::Relaxed);
                        for (other, a, b) in &extra {
                            self.queue_mirror_copy(&source, other, *a, src + (a - dst), b - a, batch);
                            CARD_ORDER[8].fetch_add(1, Ordering::Relaxed);
                        }
                        #[cfg(feature = "diagnostics")]
                        crate::memory::safe_copy::count_step(made, crate::memory::safe_copy::how::CARD, len);
                        continue;
                    }
                    if !batch.refreshes.is_empty() {
                        batch.told.lot_ends();
                    }
                    batch.flush_before_guest_write();
                    batch.told.lot_begins();
                    let _phase = crate::diag::vm_calls::enter_phase(crate::diag::vm_calls::SubmissionPhase::Steps);
                    let read = crate::memory::safe_copy::step();
                    copy_mapped(dst as *mut u8, src as *const u8, len, true);
                    #[cfg(feature = "diagnostics")]
                    crate::memory::safe_copy::count_step(made, read.how(), len);
                    drop(read);
                    crate::memory::watch::wrote(dst, len);
                    (len, made)
                }
                &Step::Fill(dst, src, len, made) => {
                    #[cfg(feature = "diagnostics")]
                    {
                        add(C::Copies, 1);
                        add(C::CopyBytes, len as u64);
                    }
                    batch.told.lot_begins();
                    let _phase = crate::diag::vm_calls::enter_phase(crate::diag::vm_calls::SubmissionPhase::Steps);
                    let read = crate::memory::safe_copy::step();
                    copy_mapped(dst as *mut u8, src as *const u8, len, false);
                    batch.told.filled();
                    #[cfg(feature = "diagnostics")]
                    crate::memory::safe_copy::count_step(made, read.how(), len);
                    drop(read);
                    (len, made)
                }
                Step::Refresh(shadow, address, len, ask) => {
                    #[cfg(feature = "diagnostics")]
                    {
                        add(C::Refreshes, 1);
                        add(C::RefreshBytes, *len as u64);
                    }
                    PLANNED.with(|p| {
                        if let Some(Planned::Refresh(pieces)) = p.borrow().get(&(step as *const Step as usize)) {
                            for (source, a, b) in pieces {
                                if let (Some(from), Some(to)) = (source.offset_in(*a as u64), shadow.offset_in(*a as u64)) {
                                    {
                                        let _phase = crate::diag::vm_calls::enter_phase(crate::diag::vm_calls::SubmissionPhase::Declare);
                                        shadow.closing(*a, b - a);
                                    }
                                    self.card_closed.lock().unwrap_or_else(|e| e.into_inner()).push((
                                        shadow.clone(),
                                        *a,
                                        b - a,
                                        source.clone(),
                                    ));
                                    CARD_COPIES.with(|c| {
                                        c.borrow_mut().push(MirrorCopy {
                                            src: source.clone(),
                                            from,
                                            dst: shadow.clone(),
                                            to,
                                            len: (b - a) as u64,
                                        })
                                    });
                                    CARD_ORDER[4].fetch_add((b - a) as u64, Ordering::Relaxed);
                                }
                            }
                            CARD_ORDER[3].fetch_add(1, Ordering::Relaxed);
                            if !shadow.carded() {
                                CARD_ORDER[9].fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    });
                    batch.add(shadow, *address, *len, *ask);
                    continue;
                }
                Step::Exact(shadow, address, len, ask) => {
                    #[cfg(feature = "diagnostics")]
                    {
                        add(C::Refreshes, 1);
                        add(C::RefreshBytes, *len as u64);
                    }
                    batch.gather_exact(shadow, *address, *len, *ask);
                    continue;
                }
                Step::Run(work) | Step::Host(work) | Step::HostRead(_, _, work) => {
                    #[cfg(feature = "diagnostics")]
                    let started = std::time::Instant::now();
                    if matches!(step, Step::Run(_)) {
                        batch.flush_before_guest_write();
                    }
                    let phase = crate::diag::vm_calls::enter_phase(crate::diag::vm_calls::SubmissionPhase::Steps);
                    work();
                    drop(phase);
                    if matches!(step, Step::Run(_)) {
                        crate::memory::watch::ask_once_end();
                    }
                    #[cfg(feature = "diagnostics")]
                    {
                        add(C::Runs, 1);
                        add(C::RunUs, started.elapsed().as_micros() as u64);
                    }
                    continue;
                }
                Step::GpuWrite(shadow, address, len) => {
                    if batch.has(shadow) {
                        let _phase = crate::diag::vm_calls::enter_phase(crate::diag::vm_calls::SubmissionPhase::RefreshOne);
                        batch.flush_one(shadow);
                    }
                    #[cfg(feature = "diagnostics")]
                    let snapshot = std::time::Instant::now();
                    let _phase = crate::diag::vm_calls::enter_phase(crate::diag::vm_calls::SubmissionPhase::Declare);
                    shadow.writing(*address, *len);
                    #[cfg(feature = "diagnostics")]
                    {
                        add(C::GpuWrites, 1);
                        add(C::SnapshotUs, snapshot.elapsed().as_micros() as u64);
                    }
                    continue;
                }
            };
            batch.told.copied(made, copied);
        }
        batch.told.lot_ends();
    }
}

const PARALLEL_FLUSH_MIRRORS: usize = 4;

pub(super) static PARALLEL_FLUSH_COUNTERS: [std::sync::atomic::AtomicU64; 6] = [const { std::sync::atomic::AtomicU64::new(0) }; 6];

#[derive(Default)]
pub(super) struct Batch {
    refreshes: Vec<MirrorRefresh>,
    index: FastMap<usize, usize>,
    fills: Option<fills::Fills>,
    told: sources::Told,
}

struct MirrorRefresh {
    shadow: std::sync::Arc<crate::memory::shadow::Shadow>,
    from: usize,
    to: usize,
    exact: Vec<(usize, usize)>,
    #[cfg(feature = "diagnostics")]
    members: Vec<(usize, usize, Ask)>,
    #[cfg(feature = "diagnostics")]
    exact_members: Vec<(usize, usize, Ask)>,
}

impl Batch {
    pub(super) fn of_a_submission() -> Batch {
        let fills = fills::on().then(fills::Fills::of_a_submission);
        Batch { fills, told: sources::Told::of_a_submission(), ..Batch::default() }
    }

    fn entry(&mut self, shadow: &std::sync::Arc<crate::memory::shadow::Shadow>) -> &mut MirrorRefresh {
        let key = std::sync::Arc::as_ptr(shadow) as usize;
        let at = match self.index.get(&key) {
            Some(&at) => at,
            None => {
                self.index.insert(key, self.refreshes.len());
                self.refreshes.push(MirrorRefresh {
                    shadow: shadow.clone(),
                    from: usize::MAX,
                    to: 0,
                    exact: Vec::new(),
                    #[cfg(feature = "diagnostics")]
                    members: Vec::new(),
                    #[cfg(feature = "diagnostics")]
                    exact_members: Vec::new(),
                });
                self.refreshes.len() - 1
            }
        };
        &mut self.refreshes[at]
    }

    fn add(&mut self, shadow: &std::sync::Arc<crate::memory::shadow::Shadow>, address: usize, len: usize, ask: Ask) {
        let end = address + len;
        let r = self.entry(shadow);
        (r.from, r.to) = (r.from.min(address), r.to.max(end));
        #[cfg(feature = "diagnostics")]
        if crate::diag::refresh_asks::on() {
            r.members.push((address, len, ask));
        }
        #[cfg(not(feature = "diagnostics"))]
        let _ = ask;
    }

    fn gather_exact(&mut self, shadow: &std::sync::Arc<crate::memory::shadow::Shadow>, address: usize, len: usize, ask: Ask) {
        let r = self.entry(shadow);
        r.exact.push((address, address + len));
        #[cfg(feature = "diagnostics")]
        if crate::diag::refresh_asks::on() {
            r.exact_members.push((address, len, ask));
        }
        #[cfg(not(feature = "diagnostics"))]
        let _ = ask;
    }

    fn has(&self, shadow: &std::sync::Arc<crate::memory::shadow::Shadow>) -> bool {
        self.index.contains_key(&(std::sync::Arc::as_ptr(shadow) as usize))
    }

    fn flush_one(&mut self, shadow: &std::sync::Arc<crate::memory::shadow::Shadow>) {
        let Some(at) = self.index.remove(&(std::sync::Arc::as_ptr(shadow) as usize)) else {
            return;
        };
        let gathered = self.refreshes.swap_remove(at);
        if let Some(moved) = self.refreshes.get(at) {
            self.index.insert(std::sync::Arc::as_ptr(&moved.shadow) as usize, at);
        }
        self.told.buffer(Self::update(gathered));
    }

    fn update(gathered: MirrorRefresh) -> [usize; 2] {
        let MirrorRefresh { shadow, from, to, .. } = &gathered;
        let mut bytes = [0; 2];
        if from <= to {
            #[cfg(feature = "diagnostics")]
            let why = !gathered.members.is_empty();
            #[cfg(feature = "diagnostics")]
            if why {
                crate::diag::refresh_asks::open_unit();
            }
            let started = std::time::Instant::now();
            let copied = shadow.update(*from, to - from);
            let took = started.elapsed();
            #[cfg(feature = "diagnostics")]
            if why {
                crate::diag::refresh_asks::end(shadow, *from, *to, &gathered.members, crate::diag::refresh_asks::RefreshPath::Update);
            }
            #[cfg(feature = "diagnostics")]
            crate::diag::copy_counts::record_refresh_span(*from, to - from, took.as_micros() as u64, 0);
            PREPARING[0].fetch_add(took.as_nanos() as u64, Ordering::Relaxed);
            bytes[0] = copied;
        }
        if !gathered.exact.is_empty() {
            let started = std::time::Instant::now();
            let (ranges, copied, busy) = shadow.take_exact(&gathered.exact);
            let took = started.elapsed();
            #[cfg(feature = "diagnostics")]
            crate::device::root_size::taken_exact(ranges, copied as u64, busy as u64, took.as_micros() as u64);
            #[cfg(not(feature = "diagnostics"))]
            let _ = (ranges, busy);
            #[cfg(feature = "diagnostics")]
            if !gathered.exact_members.is_empty() {
                let low = gathered.exact.iter().map(|r| r.0).min().unwrap_or(0);
                let high = gathered.exact.iter().map(|r| r.1).max().unwrap_or(0);
                crate::diag::refresh_asks::end(shadow, low, high, &gathered.exact_members, crate::diag::refresh_asks::RefreshPath::Exact);
            }
            PREPARING[0].fetch_add(took.as_nanos() as u64, Ordering::Relaxed);
            bytes[1] = copied;
        }
        bytes
    }

    fn flush_before_guest_write(&mut self) {
        self.flush();
    }

    pub(super) fn fills_done(&mut self) {
        if let Some(fills) = &mut self.fills {
            fills.run();
        }
    }

    pub(super) fn flush(&mut self) {
        self.fills_done();
        let _zone = coroq_telemetry::zone!("flush: refreshes");
        self.index.clear();
        let _phase = crate::diag::vm_calls::enter_phase(if self.refreshes.len() >= PARALLEL_FLUSH_MIRRORS {
            crate::diag::vm_calls::SubmissionPhase::RefreshWide
        } else {
            crate::diag::vm_calls::SubmissionPhase::RefreshSmall
        });
        let ahead = self.refreshes.len() > 1;
        if ahead {
            let started = std::time::Instant::now();
            let ranges: Vec<(usize, usize)> = self
                .refreshes
                .iter()
                .filter(|r| r.from <= r.to && !r.shadow.unwatched())
                .map(|r| (r.from, r.to))
                .collect();
            crate::memory::watch::ask_ahead(&ranges);
            PREPARING[0].fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }
        if self.refreshes.len() >= PARALLEL_FLUSH_MIRRORS {
            let started = std::time::Instant::now();
            let before = PREPARING[0].load(Ordering::Relaxed);
            let me = std::thread::current().id();
            let times = std::sync::Arc::new([const { std::sync::atomic::AtomicU64::new(0) }; 3]);
            let n = self.refreshes.len() as u64;
            let copied: std::sync::Arc<[[std::sync::atomic::AtomicU64; 2]]> = self.refreshes.iter().map(|_| Default::default()).collect();
            let jobs: Vec<Box<dyn FnOnce() + Send>> = self
                .refreshes
                .drain(..)
                .enumerate()
                .map(|(which, gathered)| {
                    let (times, copied) = (times.clone(), copied.clone());
                    Box::new(move || {
                        let at = std::time::Instant::now();
                        for (to, bytes) in copied[which].iter().zip(Self::update(gathered)) {
                            to.store(bytes as u64, Ordering::Relaxed);
                        }
                        let us = at.elapsed().as_micros() as u64;
                        times[0].fetch_add(us, Ordering::Relaxed);
                        times[1].fetch_max(us, Ordering::Relaxed);
                        if std::thread::current().id() == me {
                            times[2].fetch_add(us, Ordering::Relaxed);
                        }
                    }) as Box<dyn FnOnce() + Send>
                })
                .collect();
            crate::memory::shadow::wide_run(jobs);
            for bytes in copied.iter() {
                self.told.buffer(bytes.each_ref().map(|n| n.load(Ordering::Relaxed) as usize));
            }
            let wall = started.elapsed().as_micros() as u64;
            for (i, v) in [1, wall, n, times[0].load(Ordering::Relaxed), times[1].load(Ordering::Relaxed), times[2].load(Ordering::Relaxed)]
                .into_iter()
                .enumerate()
            {
                PARALLEL_FLUSH_COUNTERS[i].fetch_add(v, Ordering::Relaxed);
            }
            let summed = PREPARING[0].load(Ordering::Relaxed).saturating_sub(before);
            PREPARING[0].fetch_sub(summed.saturating_sub(started.elapsed().as_nanos() as u64), Ordering::Relaxed);
        } else {
            for gathered in self.refreshes.drain(..) {
                self.told.buffer(Self::update(gathered));
            }
        }
        if ahead {
            crate::memory::watch::ask_ahead_done();
        }
    }
}

#[cfg(test)]
mod upload_tests {
    use super::*;

    #[test]
    fn small_uploads_are_counted_by_the_allocations_they_hold() {
        assert_eq!(upload_allocation(0), 64 << 10);
        assert_eq!(upload_allocation(1), 64 << 10);
        assert_eq!(upload_allocation(64 << 10), 64 << 10);
        assert_eq!(upload_allocation((64 << 10) + 1), 128 << 10);
        assert_eq!(upload_allocation(5 << 20), 5 << 20);
        let mut deferred = Deferred::default();
        for _ in 0..2048 {
            deferred.count_upload(4 << 10);
        }
        assert_eq!((deferred.upload_bytes, deferred.upload_held), (8 << 20, 128 << 20));
        ALIVE[7].fetch_add(deferred.upload_bytes, Ordering::Relaxed);
        let (uploads, held) = deferred.take_uploads();
        assert!(uploads.is_empty());
        assert_eq!(held, 128 << 20);
        assert_eq!((deferred.upload_bytes, deferred.upload_held), (0, 0));
        deferred.count_upload(4 << 10);
        ALIVE[7].fetch_add(deferred.upload_bytes, Ordering::Relaxed);
        let (uploads, _) = deferred.clear();
        assert!(uploads.is_empty());
        assert_eq!((deferred.upload_bytes, deferred.upload_held), (0, 0));
    }
}
