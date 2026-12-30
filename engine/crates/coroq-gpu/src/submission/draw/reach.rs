// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use coroq_shader::emit::{SLOT_SHIFTS, SLOT_TABLES, USER_VIEW_ADDRESS};
use coroq_shader::{ResourceType, RootType, UsedResource};
use windows::core::Interface;

use super::tables::LIST_MOST;
use super::{Root, State};
use crate::device::object::This;
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::host::compute_queue::constants_kept;
use crate::host::pass_order::{self, reads_placed};
use crate::pipeline::host::{HostPipeline, Named, Stage, TablePlan, title_root_view};
use crate::submission::descriptor::View;
use crate::submission::descriptor::host::buffer_range;
use crate::textures::resource::{alias_of, buffer_bytes, made_side, place_of};
use crate::textures::{events, mips};

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_REACH";
const OF_A_TEXTURE: u64 = 1 << 63;
const OF_A_PLACE: u64 = 1 << 62;
const BUFFER: u32 = 1;
const CONSTANTS_MOST: u64 = 1 << 16;
const STRUCTURE: u32 = 11;
const FRAMES_A_LINE: u64 = 900;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Touch {
    pub(crate) from: u64,
    pub(crate) to: u64,
    pub(crate) writes: bool,
}

impl Touch {
    pub(crate) fn bytes(from: u64, len: u64, writes: bool) -> Touch {
        Touch { from, to: from.saturating_add(len), writes }
    }

    pub(crate) fn texture(texture: &impl Interface, writes: bool) -> Touch {
        Touch::bytes(OF_A_TEXTURE | texture.as_raw() as u64, 1, writes)
    }

    fn place(at: u64, writes: bool) -> Option<Touch> {
        (at != 0 && !mips::is_handle(at)).then(|| Touch::bytes(OF_A_PLACE | at, 1, writes))
    }

    #[inline]
    pub(crate) fn meets(&self, other: &Touch) -> bool {
        (self.writes || other.writes) && self.from < other.to && other.from < self.to
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Unread {
    AnotherProgram,
    ByHand,
    ByAddress,
    Structures,
    OwnView,
    AnyEntry,
    NotStudied,
    PastTheList,
    FromTheHeap,
    NoTable,
    NoView,
    UnknownBytes,
    Placed,
    NotMade,
    SharedPages,
    Alias,
    WrittenAsRead,
    KeptInOrder,
}

const REASONS: [&str; 18] = [
    "another program bound",
    "written by hand",
    "memory by address",
    "structures",
    "a view of the engine's",
    "any entry of a table",
    "a program not studied yet",
    "past what a list holds",
    "picked from the heap",
    "no table",
    "an empty entry",
    "bytes of no buffer",
    "a texture by its address",
    "a texture not made",
    "a texture on shared pages",
    "a texture seen as another",
    "a place it writes that holds a view to read",
    "a program kept in the title's order",
];

static UNREAD: [AtomicU64; REASONS.len()] = [const { AtomicU64::new(0) }; REASONS.len()];
static READ: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static FURTHER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
#[repr(usize)]
enum Placed {
    Buffer,
    Streamed,
    NoObject,
}

const PLACED: [&str; 3] = ["buffers", "streamed textures", "textures of no object"];
static BY_ADDRESS: [AtomicU64; PLACED.len()] = [const { AtomicU64::new(0) }; PLACED.len()];

pub(crate) fn measured() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    *ON.get_or_init(|| std::env::var(SWITCH).is_ok_and(|v| v.trim() == "1")) && TURNS.on()
}

fn count(read: Result<usize, Unread>) {
    match read {
        Ok(touches) => {
            READ[0].fetch_add(1, Relaxed);
            READ[1].fetch_add(touches as u64, Relaxed);
        }
        Err(why) => {
            UNREAD[why as usize].fetch_add(1, Relaxed);
        }
    }
    static NEXT: AtomicU64 = AtomicU64::new(FRAMES_A_LINE);
    let (now, next) = (crate::submission::frame::current(), NEXT.load(Relaxed));
    if now >= next && NEXT.compare_exchange(next, now + FRAMES_A_LINE, Relaxed, Relaxed).is_ok() {
        tracing::info!("{}", line());
    }
}

pub(crate) fn line() -> String {
    let [read, touches] = [&READ[0], &READ[1]].map(|count| count.load(Relaxed));
    let mut unread: Vec<_> = UNREAD.iter().map(|count| count.load(Relaxed)).zip(REASONS).filter(|(n, _)| *n > 0).collect();
    unread.sort_unstable_by_key(|(n, _)| std::cmp::Reverse(*n));
    let unread: Vec<_> = unread.iter().map(|(n, why)| format!("{n} {why}")).collect();
    let (each, further) = (touches as f64 / read.max(1) as f64, FURTHER.load(Relaxed));
    let placed = BY_ADDRESS.iter().zip(PLACED).map(|(count, what)| format!("{} {what}", count.load(Relaxed)));
    let placed = placed.collect::<Vec<_>>().join(", ");
    format!(
        "what launches read and write: known for {read} ({each:.1} pieces each, {further} programs run with a view further down a table; views read by address: {placed}), unknown for: {}",
        unread.join(", ")
    )
}

impl State {
    pub(super) fn reaches(&mut self, list: &HostList, p: &HostPipeline, arguments: &[(u64, u64)]) {
        let kept = &list.list.notes().kept;
        let (wanted, open) = (list.list7.reach_wanted(), kept.is_open());
        if !wanted && !open {
            return;
        }
        let mut touches = std::mem::take(&mut self.scratch.reach);
        touches.clear();
        touches.extend(arguments.iter().map(|&(at, len)| Touch::bytes(at, len, false)));
        let waits = has_a_wait_of_its_own(p.dispatch.named);
        let every = |takes: fn(&str) -> bool| !waits && p.stages.iter().all(|stage| takes(&stage.shader.hash));
        let (taken, followed) = (wanted && every(pass_order::takes), open && every(constants_kept::follows));
        let read = if taken || followed { self.reach(p, &mut touches) } else { Err(Unread::KeptInOrder) };
        if open {
            kept.launch((followed && read.is_ok()).then_some(&touches));
        }
        if wanted {
            let read = if taken { read } else { Err(Unread::KeptInOrder) };
            if read.is_ok() {
                list.list7.reaches(&touches);
            }
            count(read.map(|()| touches.len()));
        }
        self.scratch.reach = touches;
    }

    pub(super) fn reach(&self, p: &HostPipeline, out: &mut Vec<Touch>) -> Result<(), Unread> {
        if self.host_pipeline != p.pso.as_raw() as usize {
            return Err(Unread::AnotherProgram);
        }
        p.stages.iter().try_for_each(|stage| self.reach_of(stage, p.compute, out))
    }

    fn reach_of(&self, stage: &Stage, compute: bool, out: &mut Vec<Touch>) -> Result<(), Unread> {
        let (t, plan) = (stage.translated(), &stage.plan);
        if t.replaced {
            return Err(Unread::ByHand);
        }
        if plan.structures || stage.heap_structures || stage.walks_listed {
            return Err(Unread::Structures);
        }
        if plan.memory || t.host.user_data.iter().any(|word| takes_an_address(word.root)) {
            return Err(Unread::ByAddress);
        }
        for &(slot, _) in &stage.root_cbvs {
            if !title_root_view(slot) {
                return Err(Unread::OwnView);
            }
            if let Some((at, _)) = self.root_view_at(compute, slot) {
                out.push(Touch::bytes(at, CONSTANTS_MOST, false));
            }
        }
        for (views, writes) in [(&stage.root_srvs, false), (&stage.root_uavs, true)] {
            for &(slot, _) in views {
                if !writes && (slot == SLOT_TABLES || slot == SLOT_SHIFTS) {
                    continue;
                }
                if !title_root_view(slot) {
                    return Err(Unread::OwnView);
                }
                if let Some((at, size)) = self.root_view_at(compute, slot) {
                    let (from, len) = crate::memory::shadow::registered_around(at, 1).ok_or(Unread::UnknownBytes)?;
                    let left = from.saturating_add(len).saturating_sub(at);
                    out.push(Touch::bytes(at, left.max(size), writes));
                }
            }
        }
        for table in &plan.tables {
            self.reach_of_table(table, compute, out)?;
        }
        self.blocks_read_past_their_end(&t.host.constant_reads, compute, out);
        if self.picked_views(stage, compute, |place, view| shown_at(place, view, out))? {
            FURTHER.fetch_add(1, Relaxed);
        }
        Ok(())
    }

    fn blocks_read_past_their_end(&self, reads: &[(u8, u32, u32, u32)], compute: bool, out: &mut Vec<Touch>) {
        for &(slot, dword, end, worked_out) in reads {
            let Some(&Root::Table(table)) = self.roots_ref(compute).get(usize::from(slot)) else { continue };
            if let Some(View::Constant(at, bytes)) = crate::submission::descriptor::view(table + u64::from(dword / 8) * 32) {
                let reached = u64::from(end).max(if worked_out == 0 { 0 } else { CONSTANTS_MOST });
                if reached > bytes.into() {
                    out.push(Touch::bytes(at, reached, false));
                }
            }
        }
    }

    fn root_view_at(&self, compute: bool, slot: u8) -> Option<(u64, u64)> {
        match self.roots_ref(compute).get(usize::from(slot)) {
            Some(&Root::View(at, size)) if !crate::memory::shadow::in_null_page(at) => Some((at, size)),
            _ => None,
        }
    }

    fn reach_of_table(&self, plan: &TablePlan, compute: bool, out: &mut Vec<Touch>) -> Result<(), Unread> {
        let Some(&Root::Table(table)) = self.roots_ref(compute).get(usize::from(plan.slot)) else {
            return Err(Unread::NoTable);
        };
        let of_views = self.heaps[0] != 0 && crate::submission::descriptor::heap(self.heaps[0] as This).index(table).is_some();
        if !of_views {
            let samplers = !plan.used.is_empty() && plan.used.iter().all(|used| used.kind == ResourceType::Sampler);
            return if samplers { Ok(()) } else { Err(Unread::NoTable) };
        }
        if plan.every_slot {
            return Err(Unread::AnyEntry);
        }
        let mut entry = |k: u32| {
            if k >= LIST_MOST {
                return Err(Unread::PastTheList);
            }
            let sampler = matches!(plan.named.get(k as usize), Some(Some(ResourceType::Sampler)));
            if sampler {
                return Ok(());
            }
            let place = table + u64::from(k) * 32;
            let view = crate::submission::descriptor::view(place).ok_or(Unread::NoView)?;
            let written = |used: &UsedResource| used.kind == ResourceType::Uav && used.table_offset_dwords / 8 == k;
            if !takes_writes(&view) && plan.used.iter().any(written) {
                return Err(Unread::WrittenAsRead);
            }
            shown_at(place, &view, out)
        };
        let words = plan.named_bits.len().max(plan.slot_bits.len());
        for word in 0..words {
            let of = |bits: &[u64]| bits.get(word).copied().unwrap_or(0);
            let mut bits = of(&plan.named_bits) | of(&plan.slot_bits);
            while bits != 0 {
                entry(word as u32 * 64 + bits.trailing_zeros())?;
                bits &= bits - 1;
            }
        }
        plan.halves.iter().try_for_each(|&k| entry(k))?;
        plan.direct.iter().try_for_each(|&(k, ..)| entry(k))?;
        plan.indexed.iter().try_for_each(|index| {
            let constant = self.user_value(compute, index.constant_slot, RootType::Constants, index.constant_dword);
            entry(index.byte_offset.wrapping_add(constant << index.shift) / 32)
        })
    }
}

fn has_a_wait_of_its_own(program: Named) -> bool {
    [Named::WINDOW_CULL, Named::EXPOSURE, Named::ARC_ORDER, Named::FAR_GATHER].into_iter().any(|named| program.is(named))
}

pub(super) fn takes_writes(view: &View) -> bool {
    matches!(view, View::Unordered(..) | View::Placed(true, ..))
}

fn takes_an_address(root: RootType) -> bool {
    root == RootType::Other(USER_VIEW_ADDRESS) || root == RootType::Other(USER_VIEW_ADDRESS + 1)
}

fn shown_at(place: u64, view: &View, out: &mut Vec<Touch>) -> Result<(), Unread> {
    let record = crate::submission::descriptor::staged_record(place);
    if let Some((at, len)) = record.and_then(|record| crate::submission::descriptor::stage::carried_bytes(&record)) {
        out.push(Touch::bytes(at, u64::from(len) + CONSTANTS_MOST, false));
    }
    touch(view, false, out)
}

fn touch(view: &View, writes: bool, out: &mut Vec<Touch>) -> Result<(), Unread> {
    match view {
        &View::Constant(at, bytes) => out.push(Touch::bytes(at, bytes.into(), false)),
        View::Sampler(_) | View::ConsoleSampler(_) => {}
        View::Shader(_, Some(desc)) if desc[1] == STRUCTURE => return Err(Unread::Structures),
        &View::Shader(resource, _) => shown(resource, view, writes, out)?,
        &View::Unordered(resource, counter, _) => {
            shown(resource, view, true, out)?;
            if resource != 0 && reads_placed() && buffer_bytes(resource as This).is_none() {
                out.extend(Touch::place(place_of(resource as This), true));
            }
            if counter != 0 {
                let (at, len) = buffer_bytes(counter as This).ok_or(Unread::UnknownBytes)?;
                out.push(Touch::bytes(at as u64, len, true));
            }
        }
        View::Placed(..) if !reads_placed() => return Err(Unread::Placed),
        View::Placed(unordered, resource, desc) => placed(view, *unordered, resource[0], desc, out)?,
    }
    Ok(())
}

fn placed(view: &View, unordered: bool, dimension: u32, desc: &[u32; 16], out: &mut Vec<Touch>) -> Result<(), Unread> {
    if !unordered && desc[1] == STRUCTURE {
        return Err(Unread::Structures);
    }
    let kind = if dimension == BUFFER {
        let (at, len) = buffer_range(view).filter(|&(_, len)| len != 0).ok_or(Unread::UnknownBytes)?;
        out.push(Touch::bytes(at, len, unordered));
        Placed::Buffer
    } else {
        if unordered || !events::takes(view) {
            return Err(Unread::Placed);
        }
        let at = u64::from(desc[10]) | u64::from(desc[11]) << 32;
        out.extend(Touch::place(at, false));
        let (hosted, _) = events::lookup(view).map_err(|_| Unread::NotMade)?;
        out.push(Touch::texture(hosted.made().ok_or(Unread::NotMade)?, false));
        if mips::is_handle(at) { Placed::Streamed } else { Placed::NoObject }
    };
    BY_ADDRESS[kind as usize].fetch_add(1, Relaxed);
    Ok(())
}

fn shown(resource: usize, view: &View, writes: bool, out: &mut Vec<Touch>) -> Result<(), Unread> {
    let this = resource as This;
    if resource == 0 {
        return Ok(());
    }
    if let Some((at, len)) = buffer_bytes(this) {
        let (at, len) = buffer_range(view).filter(|&(_, len)| len != 0).unwrap_or((at as u64, len));
        out.push(Touch::bytes(at, len, writes));
        return Ok(());
    }
    let (copy, twin) = made_side(this).ok_or(Unread::NotMade)?;
    if copy.shared() || copy.reads_through() || copy.rest().is_some() {
        return Err(Unread::SharedPages);
    }
    if alias_of(this).is_some() {
        return Err(Unread::Alias);
    }
    out.push(Touch::texture(&copy.texture, writes));
    if let Some(twin) = twin {
        out.push(Touch::texture(&twin.colour.texture, writes));
        out.extend(twin.plane_if_made().map(|plane| Touch::texture(&plane.texture, writes)));
        out.extend(twin.through.as_ref().map(|through| Touch::texture(through, writes)));
    }
    Ok(())
}
