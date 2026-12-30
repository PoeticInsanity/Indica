// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use super::{Block, Image, Table, Why, blur, bones, bytes, camera, cloth, instances, lamps, objects, points, strands};
use crate::host::{FastMap, FastSet};
use crate::submission::descriptor::{bytes_in, place_in};
use crate::submission::tablefill::{self, CBV, Described, SRV};

const RECORD: usize = 32;
const BESIDE: usize = 4 * RECORD;
const MOST_SHAPES: usize = 4096;
const ALONE: u32 = u32::MAX;
const GROWS_BY: usize = 1 << 20;

pub(super) type Given = (u32, Block, u64);
pub(super) type Grown = ([Block; 2], Option<Block>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Seen {
    pub(super) constants: Vec<Given>,
    pub(super) views: Vec<Given>,
    pub(super) objects: Vec<Given>,
    pub(super) bodies: Vec<Given>,
    pub(super) strands: Vec<Given>,
    pub(super) grown: Vec<Grown>,
    pub(super) cloth: Vec<cloth::Worn>,
    pub(super) rings: Vec<([u64; 2], u32)>,
    pub(super) instances: Vec<Given>,
    pub(super) turns: Vec<Given>,
    pub(super) alone: Vec<Given>,
    pub(super) heap: Range<u64>,
    pub(super) hangs: cloth::Once,
}

impl Seen {
    pub(crate) fn joined<'a>(parts: impl IntoIterator<Item = &'a Seen>) -> Seen {
        let (mut all, mut once) = (Seen::default(), FastSet::<(u32, u32, u64)>::default());
        let mut worn_once = FastMap::<[u64; 2], usize>::default();
        for part in parts {
            let lists = [
                (CBV, &part.constants, &mut all.constants),
                (SRV, &part.views, &mut all.views),
                (SRV, &part.objects, &mut all.objects),
                (SRV, &part.bodies, &mut all.bodies),
                (SRV, &part.strands, &mut all.strands),
                (SRV, &part.instances, &mut all.instances),
                (SRV, &part.turns, &mut all.turns),
                (ALONE, &part.alone, &mut all.alone),
            ];
            for (class, from, to) in lists {
                to.extend(from.iter().filter(|(name, block, _)| once.insert((class, *name, block.at))));
            }
            for grown in &part.grown {
                if !all.grown.contains(grown) {
                    all.grown.push(*grown);
                }
            }
            for worn in &part.cloth {
                let known = *worn_once.entry([worn.card, worn.nodes]).or_insert(all.cloth.len());
                match all.cloth.get_mut(known) {
                    Some(known) if known.of == 0 => known.of = worn.of,
                    Some(_) => {}
                    None => all.cloth.push(*worn),
                }
            }
            part.rings.iter().for_each(|&(rings, many)| all.names(rings, many));
            if all.heap.is_empty() {
                all.heap.clone_from(&part.heap);
            }
        }
        all
    }

    pub(crate) fn weighs(&self) -> usize {
        let lists = [&self.constants, &self.views, &self.objects, &self.bodies, &self.strands, &self.instances, &self.turns, &self.alone];
        lists.into_iter().map(Vec::len).sum::<usize>() + self.cloth.len()
    }

    pub(crate) fn number_beside_the_camera(&self, part: &Range<u64>) -> Option<u32> {
        let meets = |(_, block, _): &&Given| block.at < part.end && part.start < block.at + u64::from(block.len);
        let cameras = self.constants.iter().filter(|(name, ..)| *name == camera::BLOCK);
        if cameras.chain(&self.objects).any(|given| meets(&given)) {
            return None;
        }
        let others = [&self.views, &self.bodies, &self.strands, &self.instances, &self.alone].into_iter().flatten();
        let known = self.constants.iter().chain(others).find(meets).map(|(name, ..)| *name);
        let cloth = || self.cloth.iter().any(|worn| worn.ring().start <= part.start && part.end <= worn.ring().end);
        known.or_else(|| cloth().then_some(cloth::NOW))
    }

    fn wears(&mut self, worn: cloth::Worn) {
        match self.cloth.iter_mut().find(|known| known.is_as(&worn)) {
            Some(known) if known.of == 0 => known.of = worn.of,
            Some(_) => {}
            None => self.cloth.push(worn),
        }
    }

    fn names(&mut self, rings: [u64; 2], many: u32) {
        match self.rings.iter_mut().find(|(known, _)| *known == rings) {
            Some((_, tables)) => *tables += many,
            None if rings[0] != rings[1] => self.rings.push((rings, many)),
            None => {}
        }
    }

    pub(crate) fn beside_and_staying(&self) -> Vec<Range<u64>> {
        let mut rings: Vec<Range<u64>> = Vec::new();
        for ring in self.cloth.iter().map(cloth::Worn::ring) {
            if !rings.contains(&ring) {
                rings.push(ring);
            }
        }
        rings
    }

    pub(crate) fn only_instances_in(&mut self, heap: impl Fn(u64, u64) -> bool) {
        self.instances.retain(|&(name, block, held)| {
            let len = block.len.into();
            heap(block.at, len) && (name == instances::BOTH || heap(held, len))
        });
        self.turns.retain(|(_, block, _)| heap(block.at, block.len.into()));
        self.alone.retain(|(_, block, _)| heap(block.at, block.len.into()));
    }

    pub(crate) fn lies_in(&mut self, heap: Range<u64>) {
        self.heap = heap;
    }

    pub(crate) fn beside_the_heap(&self) -> Vec<Range<u64>> {
        let of = |(name, block, _): &Given| {
            let (_, len) = camera::BESIDE_THE_HEAP.iter().find(|(known, _)| known == name)?;
            Some(block.at..block.at + len)
        };
        let mut blocks: Vec<_> = self.views.iter().filter_map(of).collect();
        blocks.sort_unstable_by_key(|block| (block.start, block.end));
        blocks.dedup();
        blocks
    }
}

struct Entry {
    at: usize,
    class: u32,
    name: u32,
}

type Key = (u8, u64);

struct Known {
    runs: [u32; 3],
    words: Vec<u8>,
    asks: u32,
    shape: Rc<Shape>,
}

thread_local! {
    static KNOWN: RefCell<FastMap<Key, Known>> = RefCell::new(FastMap::default());
}

struct Shape {
    entries: Vec<Entry>,
    runs: Vec<(usize, usize)>,
    len: usize,
    camera: Option<usize>,
    before: Option<usize>,
    wheels: Option<usize>,
    object: Option<usize>,
    grown: Option<([usize; 2], Option<usize>)>,
    worn: Option<[usize; 2]>,
    rings: Option<[usize; 2]>,
}

fn wanted(class: u32, name: u32) -> bool {
    match class {
        CBV => {
            [camera::NAMES, camera::OF_THE_LENS].into_iter().flatten().any(|&known| known == name)
                || name == blur::BLOCK
                || name == cloth::CARD && cloth::on()
        }
        SRV => {
            camera::wanted(name)
                || objects::NAMES.contains(&name)
                || bones::wanted(name)
                || [strands::NAME, points::GROUPS, points::POINTS].contains(&name)
                || instances::wanted(name)
                || name == instances::TURNS
                || name == lamps::TABLE && lamps::asked()
                || [cloth::NOW, cloth::BEFORE].contains(&name) && cloth::on()
        }
        _ => false,
    }
}

impl Shape {
    fn of(described: Described) -> Shape {
        let mut entries = Vec::new();
        tablefill::names(described, |entry, class, name| {
            if wanted(class, name) {
                entries.push(Entry { at: entry as usize * RECORD, class, name });
            }
        });
        let mut places: Vec<usize> = entries.iter().map(|entry| entry.at).collect();
        places.sort_unstable();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for at in places {
            match runs.last_mut() {
                Some((from, len)) if at <= *from + *len + BESIDE => *len = at + RECORD - *from,
                _ => runs.push((at, RECORD)),
            }
        }
        let place = |at: usize| {
            let (mut before, mut place) = (0, 0);
            for &(from, len) in runs.iter().take_while(|(from, _)| *from <= at) {
                place = before + at - from;
                before += len;
            }
            place
        };
        entries.iter_mut().for_each(|entry| entry.at = place(entry.at));
        let of = |known: (u32, u32)| entries.iter().find(|entry| (entry.class, entry.name) == known).map(|entry| entry.at);
        let [camera, before, wheels, object] =
            [(CBV, camera::BLOCK), (SRV, instances::BEFORE), (SRV, instances::BOTH), (SRV, objects::NAMES[0])].map(of);
        let grown = of((SRV, points::GROUPS)).zip(of((SRV, points::POINTS))).map(<[usize; 2]>::from);
        let grown = grown.map(|grown| (grown, of((SRV, strands::NAME))));
        let worn = of((CBV, cloth::CARD)).zip(of((SRV, cloth::NOW))).map(<[usize; 2]>::from);
        let rings = of((SRV, cloth::NOW)).zip(of((SRV, cloth::BEFORE))).map(<[usize; 2]>::from);
        let beside = [instances::BEFORE, points::GROUPS, points::POINTS, cloth::NOW, cloth::BEFORE].map(|name| (SRV, name));
        entries.retain(|entry| !beside.contains(&(entry.class, entry.name)) && (entry.class, entry.name) != (CBV, cloth::CARD));
        Shape { len: runs.iter().map(|(_, len)| len).sum(), entries, runs, camera, before, wheels, object, grown, worn, rings }
    }
}

fn asks() -> u32 {
    let turned_on_and_off = [camera::VIEWS, bones::NAMES, &[lamps::TABLE, cloth::NOW]].into_iter().flatten();
    turned_on_and_off.fold(0, |all, &name| all << 1 | u32::from(wanted(SRV, name)))
}

fn shape_of(key: Key, described: Described, asks: u32) -> Rc<Shape> {
    let Some((runs, words)) = tablefill::entry_words(described) else { return Rc::new(Shape::of(described)) };
    KNOWN.with_borrow_mut(|known| {
        let same = |known: &&Known| known.asks == asks && known.runs == runs && known.words == words;
        if let Some(known) = known.get(&key).filter(same) {
            return known.shape.clone();
        }
        if known.len() >= MOST_SHAPES {
            known.clear();
        }
        let shape = Rc::new(Shape::of(described));
        known.insert(key, Known { runs, words: words.to_vec(), asks, shape: shape.clone() });
        shape
    })
}

fn record(table: &[u8], from: usize) -> [u32; 8] {
    std::array::from_fn(|n| u32::from_le_bytes(std::array::from_fn(|k| table[from + 4 * n + k])))
}

fn block(table: &[u8], from: usize) -> Option<Block> {
    place_in(&record(table, from)).filter(|&(at, _)| at != 0).map(|(at, len)| Block { at, len })
}

fn whole(table: &[u8], from: usize) -> Option<Block> {
    let (at, len) = bytes_in(&record(table, from)).filter(|&(at, _)| at != 0)?;
    Some(Block { at, len: len.try_into().ok()? })
}

pub(super) fn binds(table: Table, at: u64) -> Option<u32> {
    let mut found = None;
    tablefill::names(table.described, |entry, class, name| {
        let mut bytes = [0; RECORD];
        let there = table.at + u64::from(entry) * RECORD as u64;
        if found.is_some() || ![SRV, CBV].contains(&class) || !crate::host::read_title(there as *const u8, &mut bytes) {
            return;
        }
        let holds = |block: Block| block.at <= at && at < block.at + u64::from(block.len);
        found = whole(&bytes, 0).filter(|&block| holds(block)).map(|_| name);
    });
    found
}

thread_local! {
    static ROOM: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

struct Room {
    bytes: Vec<u8>,
    kept: bool,
}

impl Room {
    fn of(len: usize, kept: bool) -> Room {
        let mut room = Room { bytes: if kept { ROOM.take() } else { vec![0; len] }, kept };
        if room.bytes.len() < len {
            room.bytes = vec![0; len.next_multiple_of(GROWS_BY)];
        }
        room
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        if self.kept {
            ROOM.set(std::mem::take(&mut self.bytes));
        }
    }
}

impl Image<'_> {
    pub(crate) fn seen(&self) -> Result<Seen, Why> {
        let (mut shapes, mut known, asks) = (Vec::<Rc<Shape>>::new(), FastMap::<Key, usize>::default(), asks());
        let (together, mut last) = (bytes::together(), None);
        let mut tables = FastSet::<u64>::default();
        tables.reserve(if together { self.tables.len() } else { 0 });
        let (mut asked, mut of) = (Vec::with_capacity(self.tables.len()), Vec::with_capacity(self.tables.len()));
        for table in self.tables {
            let key = match table.described {
                Described::None => continue,
                Described::Transient(layout) => (0, layout),
                Described::Persistent(index) => (1, index.into()),
            };
            let n = match last {
                Some((before, n)) if before == key => n,
                _ => *known.entry(key).or_insert_with(|| {
                    shapes.push(shape_of(key, table.described, asks));
                    shapes.len() - 1
                }),
            };
            last = Some((key, n));
            let shape = &shapes[n];
            if !shape.runs.is_empty() && tables.insert(table.at) {
                asked.extend(shape.runs.iter().map(|&(from, len)| (table.at + from as u64, len)));
                of.push(n);
            }
        }
        let len = of.iter().map(|&n| shapes[n].len).sum();
        let mut room = Room::of(len, together);
        let read = &mut room.bytes[..len];
        if !(self.read_tables)(&asked, read) {
            return Err(Why::Unread);
        }
        let (mut seen, mut once, mut left) = (Seen::default(), FastSet::<(u32, u32, u64)>::default(), &*read);
        let mut lasts: Vec<Option<&[u8]>> = vec![None; shapes.len()];
        for n in of {
            let shape = &shapes[n];
            let (table, after) = left.split_at(shape.len);
            left = after;
            let (before, mut camera) = (lasts[n].replace(table), None);
            let alike = |at: usize| before.is_some_and(|before| before[at..at + RECORD] == table[at..at + RECORD]);
            if let Some(([groups, points], worn)) = shape.grown
                && !(alike(groups) && alike(points))
                && let Some(grown) = whole(table, groups).zip(whole(table, points)).map(<[Block; 2]>::from)
                && let grown = (grown, worn.and_then(|worn| whole(table, worn)))
                && !seen.grown.contains(&grown)
            {
                seen.grown.push(grown);
            }
            if let Some([card, nodes]) = shape.worn
                && !(alike(card) && alike(nodes))
                && let Some((card, nodes)) = block(table, card).zip(block(table, nodes))
                && let of = shape.object.and_then(|of| block(table, of)).map_or(0, |of| of.at)
            {
                seen.wears(cloth::Worn { card: card.at, nodes: nodes.at, of });
            }
            if let Some([now, before]) = shape.rings.map(|at| at.map(|at| block(table, at)))
                && let Some(rings) = now.zip(before).map(|(now, before)| [now.at, before.at])
            {
                seen.names(rings, 1);
            }
            for &Entry { at, class, name } in &shape.entries {
                let [of_a_lot, of_wheels] = [instances::NOW, instances::TURNS].map(|known| (class, name) == (SRV, known));
                let with = if of_wheels { shape.wheels } else { shape.before.filter(|_| of_a_lot) };
                if alike(at) && with.is_none_or(alike) {
                    continue;
                }
                let Some(found) = block(table, at).map(|found| camera::sized(name, found)) else { continue };
                let there = |from: Option<usize>| from.and_then(|from| block(table, from));
                if of_wheels {
                    if let Some(wheels) = there(shape.wheels).filter(|_| once.insert((class, name, found.at))) {
                        seen.turns.push((name, found, wheels.at));
                    }
                    continue;
                }
                let held = there(shape.before).filter(|&held| of_a_lot && instances::apart(found, held));
                if of_a_lot && held.is_none() {
                    if instances::few(found) && once.insert((ALONE, name, found.at)) {
                        seen.alone.push((name, found, 0));
                    }
                    continue;
                }
                if once.insert((class, name, found.at)) {
                    let camera = || *camera.get_or_insert_with(|| there(shape.camera).map_or(0, |camera| camera.at));
                    let beside = match (class, name) {
                        (SRV, bones::BODY) => there(shape.object).map_or(0, |object| object.at),
                        _ => held.map_or_else(camera, |held| held.at),
                    };
                    let of = match class {
                        CBV => &mut seen.constants,
                        _ if camera::VIEWS.contains(&name) || name == lamps::TABLE => &mut seen.views,
                        _ if bones::NAMES.contains(&name) => &mut seen.bodies,
                        _ if name == strands::NAME => &mut seen.strands,
                        _ if instances::wanted(name) => &mut seen.instances,
                        _ => &mut seen.objects,
                    };
                    of.push((name, found, beside));
                }
            }
        }
        Ok(seen)
    }
}
