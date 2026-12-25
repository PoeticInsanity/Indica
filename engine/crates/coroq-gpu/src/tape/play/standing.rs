// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use anyhow::{Context, Result, ensure};

use super::super::card::{Giver, OBJECT, Part, STREAMED, TWIN, TWIN_PLANE};
use super::super::pack::{Chunk, Kind};
use super::super::record::{
    COPIES, FENCES, FINALS, HANDLES, HEAP, LAYER, LENT, PERSISTENT, PIECES, PLACED, RAYS, SHAPES, STRUCTURES, TEXTURES, VIEWS,
};
use super::memory::Heap;
use super::steps::Do;
use super::{Player, memory, touched, words};
use crate::device::object::{COMMAND_SIGNATURE, DESCRIPTOR_HEAP, PIPELINE, ROOT_SIGNATURE, This};
use crate::memory::shadow::recorded as copies;
use crate::memory::streamed::card_pieces::recorded as pieces;
use crate::raytracing::structures::recorded as structures;
use crate::submission::descriptor::recorded;
use crate::textures::events::recorded as streamed;
use crate::textures::mips::recorded as handles;
use crate::textures::resource::{self, recorded as placed};

const WAITING_MOST: usize = 64 << 20;
const LOOKED_AT_EVERY: Duration = Duration::from_millis(50);
const AFTER_THE_HOLD: Duration = Duration::from_millis(500);

pub(super) fn sent() -> Result<()> {
    let host = crate::host::host().context("no card")?;
    host.execute(&[]);
    ensure!(crate::host::idle(), "the card did not end its work");
    Ok(())
}

impl Player {
    pub(super) fn table(&self, table: u64, frame: u64) -> Result<Vec<u8>> {
        let chunk = self.reader.of(Kind::Tables).find(|c| (c.a, c.b) == (table, frame));
        self.reader.bytes(chunk.with_context(|| format!("no table {table} at frame {frame} in the recording"))?)
    }

    pub(super) fn rows(&self, table: u64, frame: u64) -> Result<Vec<u64>> {
        Ok(words(&self.table(table, frame)?))
    }

    pub(super) fn structures(&self, frame: u64) -> Result<Vec<structures::Row>> {
        let chunk = self.reader.of(Kind::Tables).find(|c| (c.a, c.b) == (STRUCTURES, frame));
        let bytes = chunk.map_or(Ok(Vec::new()), |chunk| self.reader.bytes(chunk))?;
        structures::Row::all(&words(&bytes)).context("the structures are damaged")
    }

    pub(super) fn stand(&mut self) -> Result<()> {
        self.made_device()?;
        self.rings_known();
        self.photographed_there()?;
        self.layer()?;
        let start = self.windows.first().map_or(0, |w| w.start);
        self.begun = self.program.begun(start);
        self.never_reset = self.program.never_reset(&self.begun, start);
        copies::hold_back(true);
        self.needed = self.program.needed(start, self.begun.first().copied().unwrap_or(start));
        for n in self.needed.clone() {
            self.run(n);
        }
        self.placed_again()?;
        copies::hold_back(false);
        self.buffers()?;
        for pair in self.facts(FENCES)?.as_chunks::<2>().0 {
            if let Some(fence) = self.program.live_at(pair[0]) {
                crate::device::fence::signal(fence as This, pair[1]);
            }
        }
        let structures = self.structures_built(|_| true)?;
        self.views()?;
        let made = self.objects_made();
        sent()?;
        let card = self.contents(0, |_| true)?;
        let buffers = self.copies_made(&self.rows(COPIES, 0)?, false)?;
        crate::tape::contents_dropped();
        let geometry = self.pieces_filled(None)?;
        sent()?;
        crate::tape::contents_dropped();
        crate::pipeline::wait_until_all_made();
        tracing::info!(
            objects_made = made,
            card_mb = card[0] >> 20,
            card_refused = card[1],
            ?buffers,
            ?geometry,
            ?structures,
            "frame replay: the memory and the card are as they were"
        );
        Ok(())
    }

    fn photographed_there(&self) -> Result<()> {
        if !crate::tape::nothing_sent() {
            memory::written(&self.reader, Kind::Memory, 0, |_| false)?;
            return Ok(());
        }
        touched::photographed_by(&self.reader);
        let rows = self.rows(COPIES, 0)?;
        let copied = rows.as_chunks::<{ copies::ROW }>().0.iter().map(|&[start, end, ..]| (start as usize, (end - start) as usize));
        touched::present(self.program.seen.iter().map(|seen| (seen.at, seen.bytes.len())).chain(copied))
    }

    pub fn pipelines_only(&mut self) -> Result<[usize; 2]> {
        self.made_device()?;
        self.alike()?;
        let start = self.windows.first().map_or(0, |w| w.start);
        self.begun = self.program.begun(start);
        let mut made = [0; 2];
        for n in self.program.needed(start, self.begun.first().copied().unwrap_or(start)) {
            let Do::Call(method) = self.program.steps[n].what else { continue };
            let kind = match method.made() {
                Some((_, PIPELINE)) => 0,
                Some((_, ROOT_SIGNATURE | COMMAND_SIGNATURE)) => 1,
                _ => continue,
            };
            made[kind] += usize::from(self.run(n));
        }
        crate::pipeline::wait_until_all_made();
        while crate::pipeline::holding_input() {
            std::thread::sleep(LOOKED_AT_EVERY);
        }
        std::thread::sleep(AFTER_THE_HOLD);
        crate::pipeline::wait_until_all_made();
        crate::pipeline::save_pipeline_cache();
        Ok(made)
    }

    fn alike(&mut self) -> Result<()> {
        use crate::device::console::{self, Console};
        let [.., output, stage, centred, flags] = self.facts(LAYER)?[..] else {
            anyhow::bail!("the layer's facts are not those of this program: recorded by another version");
        };
        console::set(if flags & 2 != 0 { Console::SeriesS } else { Console::SeriesX });
        crate::raytracing::bvh::hooked_again();
        crate::raytracing::reflections::full_at_every_tier(self.facts(RAYS).is_ok_and(|facts| facts == [1]));
        crate::presentation::display::stand([output, stage, centred]);
        if flags & 1 != 0 {
            crate::device::root_size::hooked();
        }
        Ok(())
    }

    fn layer(&mut self) -> Result<()> {
        self.alike()?;
        let [base, len, placed, vertex, from, to, limit, .., flags] = self.facts(LAYER)?[..] else {
            anyhow::bail!("the layer's facts are not those of this program: recorded by another version");
        };
        pieces::opened([base, len, placed, vertex]);
        crate::memory::pager::ranged([from, to, limit]);
        if flags & 4 != 0 {
            crate::memory::card_budget::set_share_setting(Some(flags & 8 != 0));
        }
        let tables = crate::submission::tablefill::recorded::stand(&self.table(PERSISTENT, 0)?);
        for row in self.rows(FINALS, 0)?.as_chunks::<4>().0 {
            crate::memory::finals::made_again(*row);
        }
        let (tracked, handed) = (self.rows(TEXTURES, 0)?, self.rows(HANDLES, 0)?);
        let lost = streamed::textures(&tracked, &mut self.streamed) + handles::textures(&handed, &mut self.streamed);
        let entries = streamed::stand(&tracked, &self.streamed);
        let slots = handles::stand(&handed, &self.streamed);
        tracing::info!(
            persistent_tables = tables,
            streamed_textures = self.streamed.len(),
            streamed_textures_lost = lost,
            ?entries,
            handles = ?slots,
            "frame replay: the streamed textures stand"
        );
        Ok(())
    }

    fn placed_again(&mut self) -> Result<()> {
        for row in self.rows(PLACED, 0)?.as_chunks::<{ placed::ROW }>().0 {
            if let Some(live) = placed::placed_again(row) {
                self.placed.insert(row[1], live);
            }
        }
        Ok(())
    }

    fn buffers(&mut self) -> Result<()> {
        for &[start, end, taken] in self.rows(LENT, 0)?.as_chunks::<3>().0 {
            if taken != 0 {
                crate::memory::regions::take(start as usize, (end - start) as usize);
            }
        }
        crate::memory::fed_heap::recorded::stand(&self.rows(HEAP, 0)?);
        let stood = copies::stand(&self.rows(COPIES, 0)?, |address| self.program.live_at(address));
        let geometry = pieces::stand(&self.rows(PIECES, 0)?);
        tracing::info!(
            registered = stood[0],
            of_lost_buffers = stood[1],
            pieces = geometry[0],
            pieces_refused = geometry[1],
            "frame replay: the title's buffers are registered"
        );
        Ok(())
    }

    fn views(&mut self) -> Result<()> {
        let last = self.orders.len() as u64 - 1;
        ensure!(recorded::shapes_in(&self.table(SHAPES, last)?), "the shapes of the placed views do not fit");
        let read = recorded::views_in(&self.table(VIEWS, 0)?, |address| self.program.live_at(address));
        let read = read.context("the views are damaged")?;
        let [mut shown, mut targets] = [[0; 2]; 2];
        let mut heaps = Vec::new();
        for heap in self.program.live_of(DESCRIPTOR_HEAP) {
            let [again, left] = recorded::heap_shown_again(heap as This);
            let [given, lost] = recorded::targets_given(heap as This, |address| self.program.live_at(address));
            shown = [shown[0] + again, shown[1] + left];
            targets = [targets[0] + given, targets[1] + lost];
            let [start, len, step] = recorded::heap_memory(heap as This);
            heaps.push(Heap { start, end: start + len, step, live: heap });
        }
        heaps.sort_unstable_by_key(|heap| (heap.start, heap.end));
        self.heaps = heaps;
        tracing::info!(
            views = read.views,
            views_of_lost_objects = read.lost,
            slots = shown[0],
            slots_of_ended_views = shown[1],
            targets = targets[0],
            targets_of_lost_objects = targets[1],
            views_moved = recorded::put_elsewhere(),
            "frame replay: the views stand"
        );
        Ok(())
    }

    pub(super) fn texture_of(&self, name: u64) -> Option<This> {
        self.program.live_at(name).or_else(|| self.placed.get(&name).copied()).map(|at| at as This)
    }

    fn objects_made(&self) -> usize {
        let names: BTreeSet<u64> = self.reader.of(Kind::Card).filter(|c| c.b == 0).map(|c| c.a).collect();
        let made = names.into_iter().filter_map(|name| self.texture_of(name)).filter(|&this| resource::host_copy(this).is_some());
        made.count()
    }

    pub(super) fn contents(&mut self, frame: u64, wanted: impl Fn(u64) -> bool) -> Result<[u64; 2]> {
        if crate::tape::nothing_sent() {
            return Ok([0; 2]);
        }
        let host = crate::host::host().context("no card")?;
        let mut giver = Giver::new(host).context("no room for what the card held")?;
        let wanted = |c: &&Chunk| c.b == frame && wanted(c.a) && (!self.filled.contains(&c.a) || self.over.contains(&c.a));
        let chunks: Vec<Chunk> = self.reader.of(Kind::Card).filter(wanted).copied().collect();
        let names: BTreeSet<u64> = chunks.iter().map(|chunk| chunk.a).collect();
        if names.into_iter().filter_map(|name| self.texture_of(name)).filter(|&this| placed::twin_opened(this)).count() > 0 {
            sent()?;
        }
        let mut filled = Vec::new();
        self.reader.in_order(&chunks, |chunk, bytes| {
            let (part, data) = Part::read(&bytes).context("a content is damaged")?;
            let refused = giver.refused;
            self.content_given(&mut giver, chunk.a, &part, data)?;
            if giver.refused != refused {
                tracing::warn!(
                    name = format_args!("{:#x}", chunk.a),
                    frame,
                    ?part,
                    "frame replay: a content has no texture of its shape to go to"
                );
            } else if part.class == STREAMED {
                filled.push(chunk.a);
            }
            Ok(())
        })?;
        for name in filled {
            self.over.remove(&name);
            self.filled.insert(name);
        }
        Ok(giver.finished()?)
    }

    fn content_given(&self, giver: &mut Giver, name: u64, part: &Part, data: &[u8]) -> Result<()> {
        if part.class == STREAMED {
            match self.streamed.get(&name).and_then(|hosted| Some((hosted, hosted.made()?))) {
                Some((hosted, texture)) => {
                    let made = windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATE_COPY_DEST;
                    let now = if self.filled.contains(&name) { hosted.rest() } else { made };
                    giver.resting(texture, [now, hosted.rest()], part, data, hosted.clone())?;
                }
                None => giver.refused += 1,
            }
            return Ok(());
        }
        let made = self.texture_of(name).and_then(|this| {
            if part.class == TWIN_PLANE {
                resource::make_twin_plane(this);
            }
            let (texture, twin) = resource::made_side(this)?;
            match part.class {
                OBJECT => Some(texture),
                TWIN => twin.map(|twin| twin.colour.clone()),
                TWIN_PLANE => twin?.plane_if_made().cloned(),
                _ => None,
            }
        });
        match made {
            Some(texture) => giver.texture(&texture, part, data)?,
            None => giver.refused += 1,
        }
        Ok(())
    }

    pub(super) fn copies_made(&self, rows: &[u64], again: bool) -> Result<copies::Made> {
        let mut making = copies::Making::new(rows, again);
        let mut chunks: Vec<Chunk> = self.reader.of(Kind::Held).filter(|chunk| making.of_these((chunk.b >> 16) as u32)).copied().collect();
        chunks.sort_unstable_by_key(|chunk| (chunk.b, chunk.a));
        self.reader.in_order(&chunks, |chunk, bytes| {
            let (part, data) = Part::read(&bytes).context("a content is damaged")?;
            let (at, end) = (chunk.a as usize, chunk.a as usize + data.len());
            if memory::committed((at, end)) {
                making.part(part.owner, chunk.a, data.to_vec());
            }
            Ok(())
        })?;
        Ok(making.finished())
    }

    pub(super) fn structures_built(&self, wanted: impl Fn(&structures::Row) -> bool) -> Result<structures::Built> {
        let rows = self.structures(0)?;
        if rows.is_empty() {
            return Ok(structures::Built::default());
        }
        ensure!(structures::ready(), "the recording has ray tracing, and it does not run here");
        let mut building = structures::Building::new(rows, wanted);
        let of_these = |chunk: &&Chunk| building.of_these((chunk.b >> 16) as u32);
        let mut chunks: Vec<Chunk> = self.reader.of(Kind::Positions).filter(of_these).copied().collect();
        chunks.sort_unstable_by_key(|chunk| (chunk.b, chunk.a));
        self.reader.in_order(&chunks, |_, bytes| {
            let (part, data) = Part::read(&bytes).context("a content is damaged")?;
            building.part(part.owner, data);
            Ok(())
        })?;
        let built = building.finished();
        ensure!(
            built.refused == 0,
            "{} of the title's structures cannot be built again: the recording lacks their triangles, or the card has no room for them",
            built.refused
        );
        structures::stood();
        Ok(built)
    }

    pub(super) fn pieces_filled(&self, only: Option<&BTreeSet<(u64, u32)>>) -> Result<BTreeMap<&'static str, u64>> {
        let mut filled = BTreeMap::new();
        let mut waiting = 0;
        let there = |address: u64| only.is_none_or(|these| these.range((address, 0)..=(address, u32::MAX)).next().is_some());
        let chunks: Vec<Chunk> = self.reader.of(Kind::Pieces).filter(|chunk| there(chunk.a)).copied().collect();
        self.reader.in_order(&chunks, |chunk, bytes| {
            let (part, data) = Part::read(&bytes).context("a content is damaged")?;
            if only.is_some_and(|these| !these.contains(&(chunk.a, part.owner))) {
                return Ok(());
            }
            if waiting + data.len() > WAITING_MOST {
                sent()?;
                waiting = 0;
            }
            waiting += data.len();
            let what = if pieces::filled_again(chunk.a, part.owner.into(), data) { "bytes" } else { "bytes of no piece" };
            *filled.entry(what).or_default() += data.len() as u64;
            Ok(())
        })?;
        Ok(filled)
    }

    pub(super) fn window_begun(&mut self, frame: u64) -> Result<()> {
        let written = self.memory_told(frame)?;
        self.waiting = written.held;
        self.waiting.retain(|&at, page| self.heaps.iter().any(|heap| heap.meets(at, page.len())));
        self.touched.extend(written.seen);
        let [used_again, used_again_bytes, waits_for_the_card] = self.turns.size();
        let (tracked, handed) = (self.rows(TEXTURES, frame)?, self.rows(HANDLES, frame)?);
        let lost = streamed::textures(&tracked, &mut self.streamed) + handles::textures(&handed, &mut self.streamed);
        let [_, slots, _] = handles::stand(&handed, &self.streamed);
        let before = self.rows(TEXTURES, frame - 1)?;
        let [_, late, unknown] = streamed::stand(&before, &self.streamed);
        let left = streamed::left(&before);
        let card = self.contents(frame, |_| true)?;
        sent()?;
        let stood = streamed::names(&before, &self.rows(HANDLES, frame - 1)?);
        let arriving = streamed::names(&tracked, &handed).into_iter().filter(|name| !stood.contains(name));
        self.arriving = arriving.filter_map(|name| self.streamed.get(&name).cloned()).collect();
        self.arriving.iter().for_each(|hosted| streamed::ready_again(hosted, false));
        tracing::info!(
            frame,
            new_textures = self.arriving.len(),
            new_textures_mb = card[0] >> 20,
            new_textures_lost = lost,
            new_handles = slots,
            entries_put_right = late,
            entries_unknown = unknown,
            entries_taken_out = left,
            used_again,
            used_again_kb = used_again_bytes >> 10,
            waits_for_the_card,
            read_alone = touched::read_alone(),
            "frame replay: a frame begins"
        );
        Ok(())
    }

    pub(super) fn window_ended(&mut self, frame: u64) -> Result<[usize; 2]> {
        std::mem::take(&mut self.arriving).iter().for_each(|hosted| streamed::ready_again(hosted, true));
        handles::left(&self.rows(HANDLES, frame)?);
        let waiting = std::mem::take(&mut self.waiting);
        Ok(self.slots_as_in(&waiting))
    }

    pub(super) fn slots_as_in(&self, pages: &memory::Pages) -> [usize; 2] {
        let mut slots = [0; 2];
        for (&at, page) in pages {
            for heap in self.heaps.iter().filter(|heap| heap.meets(at, page.len())) {
                let live = |address| self.program.live_at(address);
                let [compared, different] = recorded::page_compared(heap.live as This, at, page, live);
                slots = [slots[0] + compared, slots[1] + different];
            }
        }
        slots
    }
}
