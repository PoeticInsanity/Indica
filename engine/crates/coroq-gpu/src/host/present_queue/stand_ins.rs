// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::*;
use super::PresentQueue;
use crate::overlay::bench::drain::{self, Work};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const STAND_INS: usize = 3;
const SWITCH: &str = "COROQ_STAND_INS_IN_PC";
const IN_VAIN_AT_LEAST: u32 = 30;
const IN_VAIN_FOR: Duration = Duration::from_secs(1);
const CARD_AGAIN: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 10_000 });

fn does_with_fewer() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var(SWITCH).ok().is_none_or(|v| v.trim() != "0"))
}

pub(in crate::host) fn nothing_to_draw_in(device: &ID3D12Device) -> bool {
    does_with_fewer() && unsafe { device.GetDeviceRemovedReason() }.is_ok()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    Card,
    Pc,
}

impl Place {
    fn heap(self) -> D3D12_HEAP_PROPERTIES {
        match self {
            Place::Card => D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Place::Pc => D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_CUSTOM,
                CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE,
                MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
                ..Default::default()
            },
        }
    }
}

struct StandIn {
    texture: ID3D12Resource,
    place: Place,
    read_at: u64,
}

struct CopyList {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    sent: u64,
}

#[derive(Default)]
pub(in crate::host) struct StandIns {
    slots: Vec<StandIn>,
    made_for: Option<([u32; 2], DXGI_FORMAT)>,
    refused: Option<([u32; 2], DXGI_FORMAT)>,
    in_vain: Option<(u32, Instant)>,
    turn: usize,
    lists: Vec<CopyList>,
    last_copy: Option<u64>,
    generated_run: u8,
    card_again: Option<Instant>,
}

impl StandIns {
    pub(in crate::host) fn take(
        &mut self,
        device: &ID3D12Device,
        queue: &PresentQueue,
        size: [u32; 2],
        format: DXGI_FORMAT,
    ) -> Option<(usize, ID3D12Resource)> {
        self.generated_run = 0;
        self.last_copy = None;
        if self.made_for != Some((size, format)) {
            if self.refused == Some((size, format)) {
                return None;
            }
            if !self.lets_go(queue) && super::waits_for_what_is_read() {
                return None;
            }
            self.made_for = None;
            let made = make(device, size, format);
            #[cfg(test)]
            let made = made.filter(|_| !super::elsewhere::tests::without_stand_ins());
            match made {
                Some(slots) => (self.slots, self.in_vain) = (slots, None),
                None => {
                    self.refused = (!does_with_fewer()).then_some((size, format));
                    super::elsewhere::has_no_stand_ins();
                    let (before, since) = self.in_vain.unwrap_or_else(|| (0, Instant::now()));
                    self.in_vain = Some((before + 1, since));
                    if does_with_fewer() && before + 1 >= IN_VAIN_AT_LEAST && since.elapsed() >= IN_VAIN_FOR {
                        super::elsewhere::has_no_room(before + 1);
                    }
                    return None;
                }
            }
            self.made_for = Some((size, format));
            self.card_again = again(&self.slots);
        } else if self.card_again.is_some_and(|at| at <= Instant::now()) {
            if let (slots, None) = made_in(Place::Card, device, size, format)
                && self.lets_go(queue)
            {
                self.slots = slots;
                all_on_the_card(size, format);
            }
            self.card_again = again(&self.slots);
        }
        self.turn = (self.turn + 1) % self.slots.len();
        Some((self.turn, self.slots[self.turn].texture.clone()))
    }

    fn lets_go(&mut self, queue: &PresentQueue) -> bool {
        let idle = self.slots.is_empty() || queue.idle();
        if idle || !super::waits_for_what_is_read() {
            for slot in self.slots.drain(..) {
                drain::retire(Work::Replacement, slot.texture);
            }
        }
        idle
    }

    pub(in crate::host) fn release_unused(&mut self, queue: &PresentQueue) -> bool {
        let Some(last) = self.last_copy else {
            return false;
        };
        self.generated_run = self.generated_run.saturating_add(1);
        if self.generated_run < 60 {
            return false;
        }
        let completed = queue.completed();
        if completed == u64::MAX || completed < last {
            return false;
        }
        let bench = drain::replacement();
        self.slots.clear();
        if let Some(ticket) = bench {
            ticket.confirm();
        }
        self.made_for = None;
        self.last_copy = None;
        true
    }

    pub(in crate::host) fn before_drawing(&self, index: usize, queue: &PresentQueue) -> windows::core::Result<()> {
        queue.graphics_after(&queue.fence, self.slots[index].read_at)
    }

    pub(in crate::host) fn copy_in(
        &mut self,
        device: &ID3D12Device,
        queue: &PresentQueue,
        index: usize,
        back: &ID3D12Resource,
        drawn: (&ID3D12Fence, u64),
    ) -> windows::core::Result<u64> {
        let finished = queue.completed();
        let at = match self.lists.iter().position(|l| l.sent <= finished) {
            Some(i) => i,
            None => {
                let made = unsafe {
                    let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
                    let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
                    list.Close()?;
                    CopyList { allocator, list, sent: 0 }
                };
                self.lists.push(made);
                self.lists.len() - 1
            }
        };
        let own = &mut self.lists[at];
        let texture = &self.slots[index].texture;
        let value = unsafe {
            own.allocator.Reset()?;
            own.list.Reset(&own.allocator, None)?;
            let list = &own.list;
            list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_COPY_DEST)]);
            list.CopyResource(back, texture);
            list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PRESENT)]);
            list.Close()?;
            queue.run(&[drawn], list, None)?
        };
        own.sent = value;
        self.slots[index].read_at = value;
        self.last_copy = Some(value);
        Ok(value)
    }
}

fn again(slots: &[StandIn]) -> Option<Instant> {
    let whole = slots.len() == STAND_INS && slots.iter().all(|slot| slot.place == Place::Card);
    (!whole).then(|| Instant::now() + CARD_AGAIN)
}

fn made_in(place: Place, device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> (Vec<StandIn>, Option<windows::core::Error>) {
    let desc = super::super::present::picture_desc(size, format, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
    let mut slots = Vec::with_capacity(STAND_INS);
    for _ in 0..STAND_INS {
        #[cfg(test)]
        if tests::refuses(place, slots.len()) {
            return (slots, Some(windows::Win32::Foundation::E_OUTOFMEMORY.into()));
        }
        let mut made: Option<ID3D12Resource> = None;
        let result = unsafe {
            device.CreateCommittedResource(&place.heap(), D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_SOURCE, None, &mut made)
        };
        match (result, made) {
            (Ok(()), Some(texture)) => slots.push(StandIn { texture, place, read_at: 0 }),
            (result, _) => return (slots, Some(result.err().unwrap_or_else(windows::core::Error::empty))),
        }
    }
    (slots, None)
}

fn all_on_the_card(size: [u32; 2], format: DXGI_FORMAT) {
    let bytes = if format == DXGI_FORMAT_R16G16B16A16_FLOAT { 8.0 } else { 4.0 };
    let mb = STAND_INS as f64 * f64::from(size[0]) * f64::from(size[1]) * bytes / 1048576.0;
    tracing::info!(
        target: "coroq_gpu::host",
        width = size[0],
        height = size[1],
        format = format.0,
        "present queue: {STAND_INS} stand-ins for the swap chain's buffers, {mb:.0} MB on the card"
    );
}

fn make(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> Option<Vec<StandIn>> {
    static SHORT: AtomicU64 = AtomicU64::new(0);
    let (mut slots, refused) = made_in(Place::Card, device, size, format);
    let Some(error) = refused else {
        all_on_the_card(size, format);
        return Some(slots);
    };
    if !does_with_fewer() {
        tracing::warn!(
            target: "coroq_gpu::host",
            %error,
            width = size[0],
            height = size[1],
            "present queue: no stand-ins for the swap chain's buffers; the plain present writes the buffer from the \
             graphics queue at this size"
        );
        return None;
    }
    if slots.is_empty() {
        slots = made_in(Place::Pc, device, size, format).0;
    }
    let count = SHORT.fetch_add(1, Relaxed) + 1;
    if count.is_power_of_two() {
        tracing::warn!(
            target: "coroq_gpu::host",
            %error,
            width = size[0],
            height = size[1],
            count,
            "present queue: the card refuses the {STAND_INS} stand-ins for the swap chain's buffers: {} ({SWITCH}=0: as before; \
             said at each power of two)",
            match slots.first().map(|slot| slot.place) {
                Some(Place::Card) => format!("it goes on with {}", slots.len()),
                Some(Place::Pc) => format!("{} are made in the PC's memory until it has room", slots.len()),
                None => "nor has the PC's memory room for one, the image is not shown and the next one tries again".to_owned(),
            }
        );
    }
    (!slots.is_empty()).then_some(slots)
}

#[cfg(test)]
mod tests;
