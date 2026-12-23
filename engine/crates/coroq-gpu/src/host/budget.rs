// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use super::deferred::{Deferred, Step};

pub(super) static MESH_GROUPS: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

pub(super) static BUDGET_SPENT: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

const WATCHED: std::ops::Range<usize> = 10..64;

pub(super) type Watched = Vec<(String, &'static str)>;

fn place_of(watched: &mut Watched, program: &str, phase: &'static str) -> u32 {
    let known = watched.iter().position(|(of, within)| of == program && *within == phase);
    let place = known.unwrap_or(watched.len()).min(WATCHED.len() - 1);
    if place == watched.len() {
        let last = place + 1 == WATCHED.len();
        watched.push(if last { ("others".to_owned(), "the same list") } else { (program.to_owned(), phase) });
    }
    (WATCHED.start + place) as u32
}

pub(super) static CLAMP_NOTES: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

impl HostList {
    pub(crate) fn budget(&self) -> Option<u64> {
        let (buffer, data) = self
            .budget
            .get_or_init(|| {
                let (b, d) = host()?.shared_buffer(Pool::Bind, 256)?;
                Some((b, d as usize))
            })
            .as_ref()?;
        let card = self.card_budget.get_or_init(|| self.make_card_budget()).as_ref();
        let mut deferred = self.deferred();
        if !deferred.budget_zeroed {
            deferred.budget_zeroed = true;
            let at = *data;
            deferred.copies.push(Step::Host(Box::new(move || unsafe {
                let words = at as *mut u32;
                let (largest, all) = (words.add(1).read_volatile(), words.add(2).read_volatile());
                MESH_GROUPS[0].fetch_max(u64::from(largest), Ordering::Relaxed);
                MESH_GROUPS[1].fetch_add(u64::from(all), Ordering::Relaxed);
                let spent = u64::from(words.read_volatile());
                BUDGET_SPENT[0].fetch_max(spent, Ordering::Relaxed);
                if spent >= 1 << 27 {
                    BUDGET_SPENT[1].fetch_add(1, Ordering::Relaxed);
                }
                for (k, note) in CLAMP_NOTES.iter().enumerate() {
                    note.fetch_add(u64::from(words.add(5 + k).read_volatile()), Ordering::Relaxed);
                }
                #[cfg(feature = "diagnostics")]
                {
                    let asked = &crate::submission::indirect::EXEMPT_ASKED;
                    asked[0].fetch_add(u64::from(words.add(7).read_volatile()), Ordering::Relaxed);
                    asked[1].fetch_max(u64::from(words.add(8).read_volatile()), Ordering::Relaxed);
                    asked[2].fetch_max(u64::from(words.add(9).read_volatile()), Ordering::Relaxed);
                }
                for k in 0..10 {
                    words.add(k).write_volatile(0);
                }
            })));
            drop(deferred);
            if let Some(card) = card {
                self.zero_card_budget(card);
            }
        }
        Some(unsafe { card.unwrap_or(buffer).GetGPUVirtualAddress() })
    }

    pub(crate) fn watched_place(&self, program: &str, phase: &'static str) -> Option<u32> {
        self.budget()?;
        let (_, mapped) = self.budget.get()?.as_ref()?;
        let mut deferred = self.deferred();
        if let Some(watched) = &mut deferred.watched {
            return Some(place_of(watched, program, phase));
        }
        let place = place_of(deferred.watched.insert(Watched::new()), program, phase);
        drop(deferred);
        if let Some(Some(card)) = self.card_budget.get() {
            self.zero_words(card, WATCHED, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        } else {
            unsafe { (*mapped as *mut u32).add(WATCHED.start).write_bytes(0, WATCHED.len()) };
        }
        Some(place)
    }

    pub(super) fn watched_landed(&self) {
        let Some(watched) = self.deferred().watched.take() else { return };
        let Some(Some((_, mapped))) = self.budget.get() else { return };
        for (at, (program, phase)) in WATCHED.zip(&watched) {
            let empty = unsafe { (*mapped as *const u32).add(at).read_volatile() };
            crate::submission::indirect::unwritten::ran_empty(program, phase, empty);
        }
    }

    fn make_card_budget(&self) -> Option<ID3D12Resource> {
        let buffer = host()?.uav_buffer(Pool::Bind, 256)?;
        name(&buffer, || "indirect budget".to_owned());
        Some(buffer)
    }

    fn zero_card_budget(&self, card: &ID3D12Resource) {
        self.zero_words(card, 0..WATCHED.start, D3D12_RESOURCE_STATE_COMMON);
    }

    fn zero_words(&self, card: &ID3D12Resource, words: std::ops::Range<usize>, before: D3D12_RESOURCE_STATES) {
        let at = unsafe { card.GetGPUVirtualAddress() };
        let zeros: Vec<D3D12_WRITEBUFFERIMMEDIATE_PARAMETER> =
            words.map(|word| D3D12_WRITEBUFFERIMMEDIATE_PARAMETER { Dest: at + word as u64 * 4, Value: 0 }).collect();
        let card = card.clone();
        self.list.call(move |l| unsafe {
            l.ResourceBarrier(&[transition(&card, before, D3D12_RESOURCE_STATE_COPY_DEST)]);
            l.WriteBufferImmediate(zeros.len() as u32, zeros.as_ptr(), None);
            l.ResourceBarrier(&[transition(&card, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
        });
    }

    pub(super) fn card_budget_out(&self) {
        let words = match &*self.deferred() {
            Deferred { budget_zeroed: false, .. } => return,
            Deferred { watched: Some(_), .. } => WATCHED.end,
            _ => WATCHED.start,
        };
        let (Some(Some(card)), Some(Some((mapped, _)))) =
            (self.card_budget.get(), self.budget.get())
        else {
            return;
        };
        let (card, mapped) = (card.clone(), mapped.clone());
        self.list.call(move |l| unsafe {
            l.ResourceBarrier(&[transition(&card, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            l.CopyBufferRegion(&mapped, 0, &card, 0, words as u64 * 4);
            l.ResourceBarrier(&[transition(&card, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON)]);
        });
    }

    pub(crate) fn indirect_scratch(&self, size: u64) -> Option<ID3D12Resource> {
        let needed = size.max(64 << 10);
        let mut slot = self.indirect_args.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((buffer, cap)) = &*slot
            && *cap >= needed
        {
            return Some(buffer.clone());
        }
        let prev = slot.as_ref().map_or(0, |(_, cap)| *cap);
        let alloc = prev
            .saturating_mul(2)
            .max(needed)
            .next_multiple_of(64 << 10);
        let host = host()?;
        let buffer = crate::memory::heaps::buffer(
            &host.device,
            crate::memory::heaps::Kind::Card,
            Pool::Bind,
            alloc,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        )
        .or_else(|| host.uav_buffer(Pool::Bind, alloc))?;
        name(&buffer, || format!("indirect arguments {alloc:#x}"));
        let old = slot.replace((buffer.clone(), alloc));
        drop(slot);
        if let Some((old_buf, _)) = old {
            self.keep(&old_buf);
        }
        Some(buffer)
    }

    pub(crate) fn indirect_bytes(&self) -> u64 {
        self.indirect_args.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |(_, cap)| *cap)
    }

    pub(crate) fn take_oversized_indirect(&self, keep_max: u64) -> Option<(ID3D12Resource, u64)> {
        let mut slot = self.indirect_args.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref()?.1 > keep_max { slot.take() } else { None }
    }

    pub(crate) fn indirect_slot(&self, size: u64) -> Option<(ID3D12Resource, u64)> {
        let at = self.deferred().indirect_used;
        let buffer = self.indirect_scratch(at.checked_add(size)?)?;
        self.deferred().indirect_used = at + size;
        Some((buffer, at))
    }
}
