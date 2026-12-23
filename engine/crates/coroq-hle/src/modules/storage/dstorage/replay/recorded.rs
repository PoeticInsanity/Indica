// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use super::super::record::{BCPACK, FROM_MEMORY, Kind, MAGIC, Row, TEXTURE, ZLIB};
use super::super::{OPT_BCPACK, OPT_ZLIB, REALTIME_CLASS};
use super::load::{Ask, Load, Looks, Part, Wanted};
use super::machine::Taken;
use super::play::{Outcome, Progress, Served};

#[derive(Clone, Debug, Default)]
struct Told {
    lane: u64,
    sent: u64,
    polled: Option<u64>,
    written: Option<u64>,
    seen: Option<u64>,
    polls: u64,
    reads: Vec<usize>,
}

#[derive(Default)]
pub(super) struct Record {
    queues: Vec<(u64, i8, u16)>,
    classes: HashMap<u64, usize>,
    reads: Vec<Wanted>,
    served: Vec<Served>,
    asks: Vec<Told>,
    frames: Vec<u64>,
    waiting_most: usize,
}

struct Rows(std::io::BufReader<std::fs::File>);

impl Iterator for Rows {
    type Item = Row;

    fn next(&mut self) -> Option<Row> {
        let mut bytes = [0u8; size_of::<Row>()];
        self.0.read_exact(&mut bytes).ok()?;
        let mut row = [0; 6];
        for (word, bytes) in row.iter_mut().zip(bytes.chunks_exact(8)) {
            *word = u64::from_le_bytes(bytes.try_into().unwrap());
        }
        Some(row)
    }
}

fn halves(word: u64) -> (u64, u64) {
    (word & 0xffff_ffff, word >> 32)
}

impl Record {
    pub(super) fn open(path: &Path, from_us: u64, to_us: u64) -> std::io::Result<Record> {
        let mut rows = Rows(std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(path)?));
        assert_eq!(rows.next().map(|row| row[0]), Some(MAGIC));
        Ok(Record::of(rows, from_us, to_us))
    }

    fn of(rows: impl Iterator<Item = Row>, from_us: u64, to_us: u64) -> Record {
        let mut record = Record::default();
        let mut pending: HashMap<u64, Vec<usize>> = HashMap::new();
        let mut under_way: HashMap<u64, usize> = HashMap::new();
        let mut asked: HashMap<(u64, u64), usize> = HashMap::new();
        let (mut cycles, mut wall) = (0u64, 0u64);
        let (mut own, mut ticked) = (Vec::<u64>::new(), None::<u64>);
        for row in rows {
            let is = |kind: Kind| row[0] as u8 == kind as u8;
            let (at, lane, flags) = (row[1], row[0] >> 16 & 0xffff, (row[0] >> 8) as u8);
            if is(Kind::Queue) {
                record.queues.push((lane, (row[2] >> 16) as u8 as i8, row[2] as u16));
                record.classes.insert(lane, flags.into());
            } else if is(Kind::Started) {
                if let Some(&read) = under_way.get(&row[2]) {
                    record.served[read].started = at;
                }
            } else if is(Kind::Ended) {
                let Some(read) = under_way.remove(&row[2]) else { continue };
                let (served, wanted) = (&mut record.served[read], &mut record.reads[read]);
                let ((on_disk, ran), took) = (halves(row[3]), at - served.started);
                (served.ended, served.on_disk, own[read]) = (at, on_disk, row[4]);
                (cycles, wall) = (cycles + row[5], wall + took);
                wanted.disk_us = on_disk as u32;
                wanted.works_us = ran.saturating_sub(on_disk) as f32;
                wanted.lands_us = took.saturating_sub(ran) as f32;
            } else if is(Kind::Written) {
                if let Some(&ask) = asked.get(&(row[3], row[4])) {
                    record.asks[ask].written.get_or_insert(at);
                }
            } else if is(Kind::Polled) {
                if let Some(&ask) = asked.get(&(row[2], row[3])) {
                    record.asks[ask].polled.get_or_insert(at);
                }
            } else if is(Kind::Seen) {
                if let Some(ask) = asked.remove(&(row[2], row[3])) {
                    (record.asks[ask].seen, record.asks[ask].polls) = (Some(at), row[4]);
                }
            } else if !(from_us..to_us).contains(&at) {
                continue;
            } else if is(Kind::Tick) && flags != 0 {
                record.frames.extend(ticked.replace(at).map(|before| at - before));
            } else if is(Kind::Submit) {
                record.waiting_most = record.waiting_most.max((row[2] + row[3]) as usize);
            } else if is(Kind::Read) {
                let ((source, destination), read) = (halves(row[3]), record.reads.len());
                let options = [(ZLIB, OPT_ZLIB), (BCPACK, OPT_BCPACK)].into_iter().filter(|(flag, _)| flags & flag != 0);
                record.reads.push(Wanted {
                    options: options.map(|(_, option)| option).sum(),
                    source: source as u32,
                    destination: destination as u32,
                    intermediate: row[5] as u32,
                    from_memory: flags & FROM_MEMORY != 0,
                    texture: flags & TEXTURE != 0,
                    disk_us: 0,
                    works_us: 0.0,
                    lands_us: 0.0,
                });
                let class = record.classes.get(&lane).copied().unwrap_or(0);
                record.served.push(Served { class, read, sent: at, started: 0, on_disk: 0, ended: 0 });
                own.push(0);
                under_way.insert(row[2], read);
                pending.entry(lane).or_default().push(read);
            } else if is(Kind::Status) {
                let reads = pending.remove(&lane).unwrap_or_default();
                asked.insert((row[3], row[4]), record.asks.len());
                record.asks.push(Told { lane, sent: at, reads, ..Told::default() });
            }
        }
        let cycles_per_us = cycles as f64 / wall.max(1) as f64;
        for (wanted, own) in record.reads.iter_mut().zip(own) {
            let worked = (own as f64 / cycles_per_us) as f32;
            let share = (worked / (wanted.works_us + wanted.lands_us).max(1.0)).min(1.0);
            (wanted.works_us, wanted.lands_us) = (wanted.works_us * share, wanted.lands_us * share);
        }
        record
    }

    fn begins(&self) -> u64 {
        self.asks.first().map_or(0, |told| told.sent)
    }

    fn parts(&self) -> HashMap<u64, Part> {
        let mut rhythms: HashMap<u64, Vec<u64>> = HashMap::new();
        for told in self.asks.iter().filter(|told| self.classes.get(&told.lane) == Some(&REALTIME_CLASS)) {
            if told.seen.is_some() {
                rhythms.entry(told.lane).or_default().extend(told.rhythm());
            }
        }
        let part = |rhythms: &mut Vec<u64>| {
            rhythms.sort_unstable();
            let on_the_spot = rhythms.get(rhythms.len() / 2).is_some_and(|&every| every < ON_THE_SPOT_US);
            if on_the_spot { Part::Spot } else { Part::Ring }
        };
        rhythms.into_iter().map(|(lane, mut rhythms)| (lane, part(&mut rhythms))).collect()
    }

    pub(super) fn outcome(&self) -> Outcome {
        let begins = self.begins();
        let since = |at: u64| at.saturating_sub(begins);
        let served = self.served.iter().filter(|served| served.ended > 0).map(|served| Served {
            sent: since(served.sent),
            started: since(served.started),
            ended: since(served.ended),
            ..*served
        });
        let asks = self.asks.iter().map(|told| Progress {
            sent: Some(since(told.sent)),
            looked: told.polled.map(since),
            done: told.written.map(since),
            seen: told.seen.or(told.written).map(since),
        });
        Outcome {
            asks: asks.collect(),
            served: served.collect(),
            frames: self.frames.clone(),
            taken: Taken::default(),
            waiting_most: self.waiting_most,
        }
    }
}

const AT_ONCE_US: u64 = 2_000;
const ON_THE_SPOT_US: u64 = 500;
const RHYTHM_US: u64 = 5_000;

impl Told {
    fn rhythm(&self) -> Option<u64> {
        Some((self.seen? - self.polled?) / self.polls.max(2).saturating_sub(1))
    }
}

fn slots(ring: impl Iterator<Item = (u64, u64)> + Clone) -> usize {
    let mut under_way = ring.clone();
    let mut oldest = under_way.next();
    let (mut finished, mut most) = (0, 0);
    for (number, (sent, _)) in ring.enumerate() {
        while oldest.is_some_and(|(_, seen)| seen <= sent) && finished < number {
            (oldest, finished) = (under_way.next(), finished + 1);
        }
        most = most.max(number + 1 - finished);
    }
    most
}

impl From<Record> for Load {
    fn from(record: Record) -> Load {
        let (begins, parts) = (record.begins(), record.parts());
        let Record { queues, reads, asks, .. } = record;
        let mut load = Load { queues, ..Load::default() };
        let part_of = |told: &Told| parts.get(&told.lane).copied().filter(|_| told.seen.is_some()).unwrap_or(Part::Unwatched);
        let slots = slots(asks.iter().filter(|told| part_of(told) == Part::Ring).filter_map(|told| Some((told.sent, told.seen?))));
        let (mut last_on, mut ring) = (HashMap::new(), Vec::<usize>::new());
        for (number, told) in asks.iter().enumerate() {
            let (part, last_in_ring) = (part_of(told), ring.last().copied());
            let on_the_queue = last_on.insert(told.lane, number);
            let before = match part {
                Part::Ring => ring.len().checked_sub(slots).map(|slot| ring[slot]),
                Part::Spot | Part::Unwatched => on_the_queue,
            };
            let after = before.and_then(|other| Some((other, told.sent.checked_sub(asks[other].seen?)?)));
            let since = if part == Part::Ring { last_in_ring } else { before };
            let waited = after.is_some_and(|(_, gap)| gap < AT_ONCE_US);
            let due = since.filter(|_| waited).map_or(told.sent - begins, |other| load.asks[other].due);
            let behind = last_in_ring.filter(|_| part == Part::Ring);
            let looks = told.polled.or(told.seen).filter(|_| part != Part::Unwatched).map(|first| {
                let from = behind.and_then(|other| asks[other].seen).unwrap_or(0).max(told.sent);
                let every = if part == Part::Spot { 0 } else { told.rhythm().unwrap_or(RHYTHM_US) };
                Looks { first: first.saturating_sub(from), every, behind }
            });
            let first = load.reads.len();
            load.reads.extend(told.reads.iter().map(|&read| reads[read]));
            load.asks.push(Ask {
                lane: told.lane,
                due,
                after: after.map(|(other, gap)| (other, if waited { gap } else { 0 })),
                reads: first..load.reads.len(),
                looks,
                part,
            });
            if part == Part::Ring {
                ring.push(number);
            }
        }
        load
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    fn written_down(load: &Load, played: &Outcome) -> Vec<Row> {
        let head = |kind: Kind, flags: u8, lane: u64| kind as u64 | u64::from(flags) << 8 | lane << 16;
        let two = |low: u64, high: u64| low | high << 32;
        let mut rows: Vec<Row> = Vec::new();
        for &(lane, priority, capacity) in &load.queues {
            let told = u64::from(capacity) | u64::from(priority as u8) << 16;
            rows.push([head(Kind::Queue, (priority + 1) as u8, lane), 1, told, 0, 0, 0]);
        }
        let mut order: Vec<usize> = (0..load.asks.len()).collect();
        order.sort_by_key(|&number| played.asks[number].sent);
        let (mut next, mut seq_of) = (0, vec![0; load.reads.len()]);
        for number in order {
            let (ask, told) = (&load.asks[number], played.asks[number]);
            let (sent, array, index) = (1 + told.sent.unwrap(), 7, number as u64);
            rows.push([head(Kind::Submit, 0, ask.lane), sent, ask.reads.len() as u64 + 1, 0, 0, 0]);
            for read in ask.reads.clone() {
                let wanted = &load.reads[read];
                let flags = [(OPT_ZLIB, ZLIB), (OPT_BCPACK, BCPACK)].map(|(option, flag)| if wanted.options & option != 0 { flag } else { 0 });
                let flags = flags[0] | flags[1] | if wanted.texture { TEXTURE } else { 0 };
                let sizes = two(wanted.source.into(), wanted.destination.into());
                rows.push([head(Kind::Read, flags, ask.lane), sent, next, sizes, 0, wanted.intermediate.into()]);
                seq_of[read] = next;
                next += 1;
            }
            rows.push([head(Kind::Status, 0, ask.lane), sent, next, array, index, 0]);
            rows.push([head(Kind::Written, 0, 0), 1 + told.done.unwrap(), next, array, index, 0]);
            next += 1;
            let (looked, seen) = (told.looked.map(|at| at + 1), 1 + told.seen.unwrap());
            rows.extend(looked.map(|at| [head(Kind::Polled, 0, 0), at, array, index, 0, 0]));
            if let Some(looks) = ask.looks {
                let polls = 1 + looked.map_or(0, |at| (seen - at) / looks.every.max(5));
                rows.push([head(Kind::Seen, 0, 0), seen, array, index, polls, 0]);
            }
        }
        for served in &played.served {
            let (wanted, seq) = (&load.reads[served.read], seq_of[served.read]);
            let (took, own) = (served.ended - served.started, wanted.works_us + wanted.lands_us);
            rows.push([head(Kind::Started, 0, 0), 1 + served.started, seq, 0, 0, 0]);
            rows.push([head(Kind::Ended, 0, 0), 1 + served.ended, seq, two(served.on_disk, took), own as u64, took]);
        }
        rows.sort_by_key(|row| row[1]);
        rows
    }

    #[test]
    fn a_ring_has_as_many_slots_as_it_ever_held_at_once() {
        let sent_and_seen = [(0, 10), (1, 12), (2, 20), (10, 25), (12, 30), (40, 50)];
        assert_eq!(slots(sent_and_seen.into_iter()), 3);
        assert_eq!(slots([(0, 1), (1, 2), (5, 9)].into_iter()), 1);
        assert_eq!(slots(std::iter::empty()), 0);
    }

    #[test]
    fn a_drive_written_down_and_read_back_waits_as_long() {
        let load = Load::made_up(1, 3);
        let pc = pc("", 6, 1.0, 16);
        let (_, played) = play(&load, pc, TODAY);
        let record = Record::of(written_down(&load, &played).into_iter(), 0, u64::MAX);
        let told = record.outcome();
        assert_eq!((told.asks.len(), told.served.len()), (played.asks.len(), played.served.len()));
        assert_eq!(longest_wait(&told), longest_wait(&played));
        let back = Load::from(record);
        let parts = |load: &Load| [Part::Ring, Part::Spot, Part::Unwatched].map(|part| load.asks.iter().filter(|ask| ask.part == part).count());
        assert_eq!(parts(&back), parts(&load));
        let (_, again) = play(&back, Pc { disk: RECORDED, ..pc }, TODAY);
        let apart = longest_wait(&again).abs_diff(longest_wait(&played));
        assert!(10 * apart < longest_wait(&played), "{} {}", longest_wait(&again), longest_wait(&played));
    }
}
