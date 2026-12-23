// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use anyhow::{Context, Result};

use super::super::card::{Part, ROOM, Run, STREAMED, Taker, left_by_the_card, of_a_texture, stand_ins};
use super::super::pack::{Chunk, Kind};
use super::super::pages;
use super::super::picture::{Far, Picture};
use super::super::record::COPIES;
use super::compared::Compared;
use super::{Player, memory};
use crate::device::object::{RESOURCE, This};
use crate::memory::shadow::recorded as copies;
use crate::textures::resource;

const EXAMPLES: usize = 40;
const FAR_SHOWN: f64 = 0.02;

static NONE: memory::Pages = memory::Pages::new();

static SCRATCH: Mutex<BTreeMap<u64, u64>> = Mutex::new(BTreeMap::new());

pub(in crate::tape) fn scratched(at: u64, len: u64) {
    let mut known = locked(&SCRATCH);
    let end = known.entry(at).or_default();
    *end = (*end).max(at + len);
}

pub(super) fn scratch_as_it_was() {
    locked(&SCRATCH).clear();
}

fn but_scratch<'a>(scratch: &BTreeMap<u64, u64>, at: u64, bytes: &'a [u8]) -> Cow<'a, [u8]> {
    let (end, mut left) = (at + bytes.len() as u64, Cow::Borrowed(bytes));
    for (&from, &to) in scratch.range(..end).filter(|(_, to)| **to > at) {
        left.to_mut()[(from.max(at) - at) as usize..(to.min(end) - at) as usize].fill(0);
    }
    left
}

#[derive(Default)]
struct Gap {
    what: String,
    parts: usize,
    bytes: usize,
    of: usize,
    first: usize,
    far: Far,
}

impl Gap {
    fn told(&self, name: u64) -> String {
        let Gap { what, parts, bytes, of, first, far } = self;
        let told = format!("{name:#x} {what}: {bytes} of {of} bytes in {parts} parts, the first at {first:#x}");
        if far.texels == 0 {
            return told;
        }
        format!("{told}; {:.2} % of {} texels far from the recorded ones, {} lost", far.share() * 100.0, far.texels, far.lost)
    }
}

#[derive(Default)]
struct Found {
    compared: Compared,
    gaps: BTreeMap<u64, Gap>,
    failed: Option<anyhow::Error>,
    list: Option<PathBuf>,
}

fn locked<T>(found: &Mutex<T>) -> MutexGuard<'_, T> {
    found.lock().unwrap_or_else(|e| e.into_inner())
}

fn apart(then: &[u8], now: &[u8]) -> Option<(usize, usize)> {
    let unlike = || then.iter().zip(now).enumerate().filter(|(_, (then, now))| then != now).map(|(at, _)| at);
    let first = if then.len() == now.len() { unlike().next()? } else { return Some((0, then.len().max(now.len()))) };
    Some((first, unlike().count()))
}

impl Found {
    fn part(&mut self, name: u64, what: impl FnOnce() -> String, at: usize, of: usize, gap: Option<(usize, usize)>) {
        self.part_far(name, what, at, of, gap, Far::default());
    }

    fn part_far(&mut self, name: u64, what: impl FnOnce() -> String, at: usize, of: usize, gap: Option<(usize, usize)>, far: Far) {
        let Some((first, bytes)) = gap else {
            self.compared.same += 1;
            return;
        };
        self.compared.different += 1;
        let known = self.gaps.entry(name).or_insert_with(|| Gap { what: what(), first: at + first, ..Gap::default() });
        known.parts += 1;
        known.bytes += bytes;
        known.of += of;
        known.first = known.first.min(at + first);
        known.far = known.far.and(far);
    }

    fn ended(mut self) -> Result<Compared> {
        if let Some(failed) = self.failed {
            return Err(failed);
        }
        let mut gaps: Vec<(u64, Gap)> = self.gaps.into_iter().collect();
        gaps.sort_by(|(_, a), (_, b)| b.far.share().total_cmp(&a.far.share()).then(b.bytes.cmp(&a.bytes)));
        let mut told = gaps.iter().map(|(name, gap)| gap.told(*name));
        if let Some(list) = &self.list {
            let lines: String = told.clone().map(|line| line + "\n").collect();
            std::fs::write(list, lines).with_context(|| list.display().to_string())?;
        }
        self.compared.examples.extend(told.by_ref().take(EXAMPLES));
        Ok(self.compared)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnTheCard(BTreeMap<(u64, u64), (String, String)>);

impl OnTheCard {
    pub fn text(&self) -> String {
        self.0.iter().map(|((name, key), (mark, what))| format!("{name:x} {key:x} {mark} {what}\n")).collect()
    }

    pub fn from_text(text: &str) -> Option<OnTheCard> {
        let line = |line: &str| {
            let mut words = line.splitn(4, ' ');
            let mut number = || u64::from_str_radix(words.next()?, 16).ok();
            let name = (number()?, number()?);
            Some((name, (words.next()?.to_owned(), words.next()?.to_owned())))
        };
        text.lines().map(line).collect::<Option<_>>().map(OnTheCard)
    }

    pub fn against(&self, earlier: &OnTheCard) -> Compared {
        let mut found = Compared { table: "what only the card holds", ..Compared::default() };
        let mut unlike: BTreeMap<(u64, &str), usize> = BTreeMap::new();
        for (name, (mark, what)) in &self.0 {
            match earlier.0.get(name) {
                None => found.added += 1,
                Some((before, _)) if before == mark => found.same += 1,
                Some(_) => {
                    found.different += 1;
                    *unlike.entry((name.0, what)).or_default() += 1;
                }
            }
        }
        found.missing = earlier.0.keys().filter(|name| !self.0.contains_key(name)).count();
        let told = unlike.iter().take(EXAMPLES).map(|((name, what), parts)| format!("{name:#x} {what}: {parts} parts differ"));
        found.examples.extend(told);
        found
    }
}

fn of_the_frame(chunk: &Chunk, frame: u64) -> bool {
    chunk.b & 0xffff == frame
}

fn said(part: &Part) -> String {
    let [width, height, depth] = part.size;
    format!("{width}x{height}x{depth}, format {}, kind {}, part {}", part.format, part.class, part.sub)
}

impl Player {
    pub fn on_the_card(&self) -> Result<OnTheCard> {
        let (held, scratch) = (Mutex::new(OnTheCard::default()), locked(&SCRATCH).clone());
        let put = |part: &Part, name: u64, bytes: &[u8]| {
            let texture = of_a_texture(part.key(0));
            let bytes = match Part::read(bytes).filter(|_| !texture) {
                Some((_, bytes)) => but_scratch(&scratch, name, bytes),
                None => Cow::Borrowed(bytes),
            };
            let mark = blake3::hash(&bytes).to_hex()[..32].to_owned();
            let what = if texture { said(part) } else { format!("a buffer, kind {}", part.class) };
            let key = Part { owner: 0, ..*part }.key(0);
            locked(&held).0.insert((name, key), (mark, what));
        };
        let host = crate::host::host().context("no card")?;
        let mut taker = Taker::new(host, ROOM, &put).context("no room to read the card's memory back")?;
        let placed = self.placed.iter().map(|(&name, &live)| [name, live]);
        for [name, live] in self.program.named(RESOURCE).chain(placed) {
            if let Some(made) = resource::made_side(live as This).filter(|made| left_by_the_card(&made.0)) {
                taker.made(name, &made)?;
            }
        }
        for (&name, hosted) in self.streamed.iter().filter(|(name, _)| self.filled.contains(name)) {
            if let Some(texture) = hosted.made() {
                taker.resting(STREAMED, name, texture, hosted.rest(), hosted.clone())?;
            }
        }
        for run in copies::rows().1.into_iter().filter(Run::more_than_a_copy) {
            taker.run(&Run { owner: 0, unlike: false, ..run })?;
        }
        taker.finished()?;
        Ok(held.into_inner().unwrap_or_else(|e| e.into_inner()))
    }

    pub(super) fn memory_after(&self, frame: u64) -> Result<Compared> {
        let mut found = Found { compared: Compared { table: "the title's memory", ..Compared::default() }, ..Found::default() };
        let heaps = self.heap_ranges();
        let compared = |at: usize, page: &[u8]| {
            let mut now = [0; pages::PAGE];
            let read = pages::read(at, &mut now);
            let parts = memory::outside(&heaps, at, page.len()).into_iter().map(|(from, to)| (from - at, to - at));
            let gaps: Vec<_> = parts.filter_map(|(from, to)| apart(&page[from..to], &now[from..to]).map(|(first, n)| (from + first, n))).collect();
            let gap = gaps.first().map(|&(first, _)| (first, gaps.iter().map(|gap| gap.1).sum()));
            (at, if read { gap } else { Some((0, page.len())) })
        };
        let kept = if frame == 0 { self.photographed.as_ref().unwrap_or(&NONE) } else { &self.landed };
        let changed = memory::as_changed(&self.reader, frame, compared)?;
        let told = |at: usize| !self.beside.iter().any(|&(start, end)| start < at + pages::PAGE && at < end);
        let kept = kept.iter().filter(|(at, _)| told(**at));
        for (at, gap) in changed.into_iter().chain(kept.map(|(&at, page)| compared(at, page))) {
            let owner = copies::range_at(at as u64);
            let [start, end] = owner.unwrap_or([at as u64 / (1 << 20) * (1 << 20); 2]);
            let what = || if owner.is_some() { format!("a buffer of {} bytes", end - start) } else { "no buffer's".to_owned() };
            found.part(start, what, at - start as usize, pages::PAGE, gap);
        }
        found.ended()
    }

    pub fn textures_to(&mut self, folder: Option<PathBuf>) {
        self.textures_to = folder;
    }

    fn texture_apart(&self, name: u64, part: &Part, then: &[u8], now: &[u8]) -> Result<Far> {
        let Some((then, now)) = Picture::read(then).zip(Picture::read(now)) else { return Ok(Far::default()) };
        let far = then.far(&now).unwrap_or_default();
        let folder = self.textures_to.as_ref().filter(|_| far.share() >= FAR_SHOWN);
        if let Some((folder, png)) = folder.and_then(|folder| Some((folder, then.beside_png(&now)?))) {
            let path = folder.join(format!("texture-{name:x}-{}-{}.png", part.class, part.sub));
            std::fs::write(&path, png).with_context(|| path.display().to_string())?;
        }
        Ok(far)
    }

    pub(super) fn textures_after(&self, frame: u64) -> Result<Compared> {
        let mut found = Found { compared: Compared { table: "textures on the card", ..Compared::default() }, ..Found::default() };
        found.list = self.textures_to.as_ref().map(|folder| folder.join(format!("textures-{frame}.txt")));
        let left = self.reader.of(Kind::After).filter(|chunk| of_the_frame(chunk, frame) && of_a_texture(chunk.b));
        let left: HashMap<(u64, u64), Chunk> = left.map(|chunk| ((chunk.a, chunk.b), *chunk)).collect();
        if left.is_empty() {
            return found.ended();
        }
        let names: BTreeSet<u64> = left.keys().map(|key| key.0).collect();
        let (left, found) = (Mutex::new(left), Mutex::new(found));
        let put = |part: &Part, name: u64, bytes: &[u8]| {
            let chunk = locked(&left).remove(&(name, part.key(frame)));
            let Some(chunk) = chunk else {
                locked(&found).compared.added += 1;
                return;
            };
            let compared = self.reader.bytes(&chunk).and_then(|then| {
                let then = stand_ins::as_held(then, part);
                let gap = apart(&then, bytes);
                Ok((gap, if gap.is_some() { self.texture_apart(name, part, &then, bytes)? } else { Far::default() }))
            });
            match compared {
                Ok((gap, far)) => locked(&found).part_far(name, || said(part), 0, bytes.len(), gap, far),
                Err(e) => drop(locked(&found).failed.get_or_insert(e)),
            }
        };
        let host = crate::host::host().context("no card")?;
        let mut taker = Taker::new(host, ROOM, &put).context("no room to read the card's memory back")?;
        for name in names {
            if let Some(made) = self.texture_of(name).and_then(resource::made_side) {
                taker.made(name, &made)?;
            }
        }
        taker.finished()?;
        let mut found = found.into_inner().unwrap_or_else(|e| e.into_inner());
        let left = left.into_inner().unwrap_or_else(|e| e.into_inner());
        found.compared.missing = left.len();
        found.compared.examples = left.keys().take(EXAMPLES).map(|(name, _)| format!("missing {name:#x}")).collect();
        found.ended()
    }

    pub(super) fn buffers_after(&self, frame: u64) -> Result<Compared> {
        let mut found = Found { compared: Compared { table: "buffers on the card", ..Compared::default() }, ..Found::default() };
        let left = self.reader.of(Kind::After).filter(|chunk| of_the_frame(chunk, frame));
        let left: BTreeMap<(u64, u64), Chunk> = left.map(|chunk| ((chunk.b, chunk.a), *chunk)).collect();
        if left.is_empty() {
            return found.ended();
        }
        let mut now: HashMap<(u64, u64, u32), Run> = HashMap::new();
        for run in copies::rows().1 {
            now.insert((run.at, run.len, run.class), run);
        }
        let mut runs = Vec::new();
        for (owner, copy) in copies::owners(&self.rows(COPIES, frame)?).into_iter().filter(|(_, copy)| copy.told()) {
            match now.remove(&(copy.start, copy.end - copy.start, copy.class)) {
                Some(run) => runs.push(Run { owner, unlike: false, ..run }),
                None => {
                    found.compared.missing += 1;
                    if found.compared.examples.len() < EXAMPLES {
                        found.compared.examples.push(format!("missing {:#x} to {:#x}, kind {}", copy.start, copy.end, copy.class));
                    }
                }
            }
        }
        let (found, scratch) = (Mutex::new(found), locked(&SCRATCH).clone());
        let starts: HashMap<u32, (u64, u64)> = runs.iter().map(|run| (run.owner, (run.at, run.len))).collect();
        let put = |part: &Part, at: u64, bytes: &[u8]| {
            let Some((_, bytes)) = Part::read(bytes) else { return };
            let mut then = vec![0; bytes.len()];
            let known = pages::read(at as usize, &mut then);
            let key = part.key(frame);
            let mut covered = 0;
            for (&(_, from), chunk) in left.range((key, at)..(key, at + bytes.len() as u64)) {
                match self.reader.bytes(chunk) {
                    Ok(kept) => {
                        if let Some((_, kept)) = Part::read(&kept) {
                            let from = (from - at) as usize;
                            then[from..from + kept.len()].copy_from_slice(kept);
                            covered += kept.len();
                        }
                    }
                    Err(e) => drop(locked(&found).failed.get_or_insert(e)),
                }
            }
            let (start, len) = starts.get(&part.owner).copied().unwrap_or_default();
            let gap = if known || covered == bytes.len() {
                apart(&but_scratch(&scratch, at, &then), &but_scratch(&scratch, at, bytes))
            } else {
                Some((0, bytes.len()))
            };
            let what = || format!("a buffer of {len} bytes, kind {}", part.class);
            locked(&found).part(start, what, (at - start) as usize, bytes.len(), gap);
        };
        let host = crate::host::host().context("no card")?;
        let mut taker = Taker::new(host, ROOM, &put).context("no room to read the card's memory back")?;
        for run in &runs {
            taker.run(run)?;
        }
        taker.finished()?;
        found.into_inner().unwrap_or_else(|e| e.into_inner()).ended()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_builders_leave_in_their_scratch_is_not_compared() {
        let scratch = BTreeMap::from([(0x10, 0x14), (0x18, 0x40), (0x40, 0x48)]);
        assert_eq!(*but_scratch(&scratch, 0x12, &[1; 8]), [0, 0, 1, 1, 1, 1, 0, 0]);
        assert_eq!(*but_scratch(&scratch, 0x46, &[1; 4]), [0, 0, 1, 1]);
        assert!(matches!(but_scratch(&scratch, 0x14, &[1; 4]), Cow::Borrowed([1, 1, 1, 1])));
    }

    #[test]
    fn a_gap_is_told_by_its_first_byte_and_its_size() {
        assert_eq!(apart(&[1, 2, 3, 4], &[1, 2, 3, 4]), None);
        assert_eq!(apart(&[1, 2, 3, 4], &[1, 0, 3, 0]), Some((1, 2)));
        assert_eq!(apart(&[1, 2, 3, 4], &[1, 2]), Some((0, 4)));
        let mut found = Found::default();
        found.part(0x10, || "a buffer".to_owned(), 0, 8, None);
        found.part(0x20, || "a buffer".to_owned(), 64, 8, Some((3, 1)));
        found.part(0x20, || "not said again".to_owned(), 8, 8, Some((7, 2)));
        found.part(0x30, || "a texture".to_owned(), 0, 8, Some((1, 8)));
        let told = found.ended().expect("nothing failed");
        assert_eq!((told.same, told.different), (1, 3));
        assert_eq!(
            told.examples,
            [
                "0x30 a texture: 8 of 8 bytes in 1 parts, the first at 0x1",
                "0x20 a buffer: 3 of 16 bytes in 2 parts, the first at 0xf",
            ]
        );
    }
}
