// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::core::Interface;

use super::calls::{Call, Entry};
use super::{Machine, Step, What};
use crate::submission::barriers::GlobalBarrier;
use crate::submission::draw::reach::Touch;

const COMPUTE: u32 = 0x80;
const RECORDS: u32 = 0x800;
const DISPATCHED: Reached = Reached { stages: COMPUTE, access: 0x10 };
const WRITERS: [Reached; 4] = [
    DISPATCHED,
    Reached { stages: 0x10, access: 0x10 },
    Reached { stages: 0x40, access: 0x8 },
    Reached { stages: 0x200, access: 0x400 },
];

#[derive(Clone, Copy, Default)]
struct Ran {
    at: isize,
    root: usize,
    program: usize,
    values: [u32; 4],
    views: [Option<(u64, isize)>; 4],
    left_out: Option<(usize, u64)>,
    records: Option<(usize, u64)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Reached {
    stages: u32,
    access: u32,
}

fn stages(sync: u32) -> u32 {
    const PARTS: [(u32, u32); 4] = [(0x1, !0), (0x2, 0x7e), (0x1000, 0x98), (0x2000, 0x88)];
    PARTS.iter().filter(|(all, _)| sync & all != 0).fold(sync, |stages, (_, parts)| stages | parts)
}

fn accesses(access: u32) -> u32 {
    if access == 0 { !0 } else { access }
}

impl Reached {
    fn side(entry: &Entry, side: usize) -> Reached {
        let GlobalBarrier { sync, access } = entry.scope;
        Reached { stages: stages(sync[side]), access: accesses(access[side]) }
    }

    fn meets(self, other: Reached) -> bool {
        self.stages & other.stages != 0
    }

    fn holds(self, other: Reached) -> bool {
        self.stages & other.stages == other.stages && self.access & other.access == other.access
    }

    fn within(self, stages: u32) -> Reached {
        let stages = self.stages & stages;
        Reached { stages, access: if stages == 0 { 0 } else { self.access } }
    }

    fn then(self, entries: &[(isize, Entry)], texture: Option<usize>) -> Reached {
        let (mut reached, mut landed) = (Reached::default(), false);
        for (_, entry) in entries {
            let names = entry.change.is_none_or(|change| Some(change.0) == texture);
            let from = Reached { stages: self.stages | reached.stages, access: 0 };
            if !names || !Reached::side(entry, 0).meets(from) {
                continue;
            }
            let after = Reached::side(entry, 1);
            reached.stages |= after.stages;
            landed |= Reached::side(entry, 0).access & self.access != 0;
            if landed {
                reached.access |= after.access;
            }
        }
        reached
    }
}

struct Read {
    launches: Vec<Ran>,
    apart: Vec<isize>,
    waits: Vec<(isize, Entry)>,
}

impl Read {
    fn of(calls: &[Call], own: usize) -> Read {
        let mut now = Ran::default();
        let mut read = Read { launches: Vec::new(), apart: vec![-1], waits: Vec::new() };
        for (at, call) in (0..).zip(calls) {
            match call {
                Call::Heaps => (now.views[2], now.views[3]) = (None, None),
                Call::Root(root) if *root == now.root => {}
                Call::Root(root) => {
                    now = Ran { root: *root, program: now.program, left_out: now.left_out, ..Ran::default() };
                }
                Call::Program(program) => now.program = *program,
                Call::View(param, value) => now.views[*param as usize] = Some((*value, at)),
                Call::Words(from, values) => now.values[*from as usize..][..values.len()].copy_from_slice(values),
                Call::LeftOut(word, offset) => now.left_out = (*word != 0).then_some((*word, *offset)),
                Call::Launches(_) if now.root == own => read.apart.push(at),
                Call::Launches(records) => read.launches.push(Ran { at, records: *records, ..now }),
                Call::Apart => read.apart.push(at),
                Call::Waits(entries) => read.waits.extend(entries.iter().map(|entry| (at, *entry))),
            }
        }
        read.apart.push(calls.len() as isize);
        read
    }

    fn between(&self, from: isize, to: isize) -> &[(isize, Entry)] {
        let first = self.waits.partition_point(|(at, _)| *at < from);
        let last = self.waits.partition_point(|(at, _)| *at < to);
        &self.waits[first..last.max(first)]
    }

    fn changes(&self, texture: usize) -> impl Iterator<Item = (usize, isize, [i32; 2])> {
        let all = self.waits.iter().enumerate().filter_map(|(n, (at, entry))| Some((n, *at, entry.change?)));
        all.filter(move |(_, _, change)| change.0 == texture).map(|(n, at, change)| (n, at, change.1))
    }

    fn last_change(&self, texture: usize, to: isize) -> Option<(usize, Reached)> {
        let changes: Vec<usize> = self.changes(texture).filter(|change| change.1 < to).map(|(n, ..)| n).collect();
        let (change, end) = (*changes.last()?, self.waits.partition_point(|(wait, _)| *wait < to));
        let after = Reached::side(&self.waits[change].1, 1);
        let then = after.then(&self.waits[change + 1..end], Some(texture));
        Some((changes.len(), Reached { stages: after.stages | then.stages, access: after.access | then.access }))
    }

    fn next_change_waits_for(&self, writer: Reached, texture: usize, from: isize) -> bool {
        let first = self.waits.partition_point(|(wait, _)| *wait < from);
        let change = self.changes(texture).find(|change| change.1 > from);
        change.is_none_or(|(n, ..)| {
            let before = Reached::side(&self.waits[n].1, 0);
            before.meets(writer) || before.meets(writer.then(&self.waits[first..n], Some(texture)))
        })
    }

    fn changed_in_time(&self, texture: usize, at: isize) -> bool {
        let last = self.changes(texture).filter(|change| change.1 < at).last();
        let next = self.changes(texture).find(|change| change.1 > at);
        let first = self.waits.partition_point(|(wait, _)| *wait < at);
        let seen = last.is_none_or(|(n, ..)| {
            let change = Reached::side(&self.waits[n].1, 1);
            change.stages & COMPUTE != 0 || change.then(&self.waits[n + 1..first], Some(texture)).stages & COMPUTE != 0
        });
        let done = next.is_none_or(|(n, ..)| {
            let change = Reached::side(&self.waits[n].1, 0);
            change.meets(DISPATCHED) || change.meets(DISPATCHED.then(&self.waits[first..n], Some(texture)))
        });
        seen && done
    }
}

fn meet(a: &[Touch], b: &[Touch]) -> bool {
    a.iter().any(|a| b.iter().any(|b| a.meets(b)))
}

impl Machine {
    pub(super) fn holds(&self, story: &[Step], title: &[Call], played: &[Call]) -> Result<(), String> {
        let launches = story.iter().filter_map(|step| match step {
            Step::Launch { what, values, records, known, .. } => Some((*what, *values, *records, *known)),
            _ => None,
        });
        let launches: Vec<(What, [u32; 4], Option<usize>, bool)> = launches.collect();
        let own = self.own.0.as_raw() as usize;
        let (before, after) = (Read::of(title, own), Read::of(played, own));
        if before.launches.len() != launches.len() || after.launches.len() != launches.len() || before.apart.len() != after.apart.len() {
            return Err(format!("{} launches, {} for the title", after.launches.len(), before.launches.len()));
        }
        let was = &before.launches;
        let of = |one: &Ran| after.launches.iter().find(|other| other.values[3] == one.values[3]).copied();
        let now: Vec<Ran> = was.iter().map(of).collect::<Option<_>>().ok_or("a launch left out")?;
        let touches: Vec<Vec<Touch>> =
            launches.iter().map(|&(what, values, records, _)| self.touches(what, values, records)).collect();
        let images: Vec<usize> = self.images.iter().map(|image| image.as_raw() as usize).collect();
        let name = |texture: usize| [Touch::bytes(1 << 63 | texture as u64, 1, true)];
        for (n, &(what, values, ..)) in launches.iter().enumerate() {
            let used = match what {
                What::Mixes | What::Turns | What::Asks => [1, 1],
                What::Paints(_) => [1, 2],
                What::Looks(_) => [1, 3],
            };
            let views = |ran: &Ran| used.map(|p| ran.views[p].map(|view| view.0));
            let shown = |ran: &Ran| (ran.root, ran.program, ran.values, ran.left_out, ran.records, views(ran));
            if was[n].values != values || shown(&was[n]) != shown(&now[n]) {
                return Err(format!("launch {n} has another state"));
            }
            for p in used {
                let set = now[n].views[p].ok_or("a view that is not set")?.1;
                let mut held = (0..now.len()).filter(|&m| set < now[m].at && now[m].at < now[n].at);
                if held.any(|m| was[m].views[p].map(|v| v.1) != was[n].views[p].map(|v| v.1)) {
                    return Err(format!("launch {n} keeps view {p} from before a launch the title sets it after"));
                }
            }
            for m in (0..n).filter(|&m| meet(&touches[m], &touches[n])) {
                if now[m].at > now[n].at {
                    return Err(format!("launch {n} goes before {m}, and they share something"));
                }
                let (there, here) = (before.between(was[m].at, was[n].at), after.between(now[m].at, now[n].at));
                let same = there.iter().map(|wait| wait.1).eq(here.iter().map(|wait| wait.1));
                let all = Reached { stages: COMPUTE | RECORDS, access: 0x290 };
                let records = Reached { stages: RECORDS, access: 0 }.then(here, None);
                if !there.is_empty() && !same && (!DISPATCHED.then(here, None).holds(all) || records.stages & COMPUTE == 0) {
                    return Err(format!("nothing waits between launches {m} and {n}"));
                }
            }
        }
        let unknown = launches.iter().enumerate().filter(|(_, launch)| !launch.3).map(|(n, _)| (was[n].at, now[n].at));
        let mut apart: Vec<(isize, isize)> = before.apart.iter().copied().zip(after.apart.iter().copied()).chain(unknown).collect();
        apart.sort_unstable();
        let things = || [None].into_iter().chain(images.iter().copied().map(Some));
        for (k, &(there, here)) in apart.iter().enumerate() {
            for n in (0..launches.len()).filter(|&n| was[n].at != there) {
                let first = was[n].at < there;
                if first != (now[n].at < here) {
                    return Err(format!("launch {n} is on the other side of what is not in a run"));
                }
                for thing in things().filter(|thing| thing.is_none_or(|texture| meet(&touches[n], &name(texture)))) {
                    let lost = if first {
                        let title = DISPATCHED.then(before.between(was[n].at, there), thing);
                        !DISPATCHED.then(after.between(now[n].at, here), thing).holds(title)
                    } else {
                        WRITERS.into_iter().any(|writer| {
                            let title = writer.then(before.between(there, was[n].at), thing).within(COMPUTE | RECORDS);
                            !writer.then(after.between(here, now[n].at), thing).holds(title)
                        })
                    };
                    if lost {
                        return Err(format!("a wait is lost between launch {n} and what is not in a run"));
                    }
                }
            }
            for &texture in &images {
                let kept = match (before.last_change(texture, there), after.last_change(texture, here)) {
                    (Some((title, was)), Some((ours, now))) => title == ours && now.holds(was),
                    (title, ours) => title == ours,
                };
                let waits = |read: &Read, at, writer| read.next_change_waits_for(writer, texture, at);
                if !kept || WRITERS.into_iter().any(|writer| waits(&before, there, writer) && !waits(&after, here, writer)) {
                    return Err("a change of layout may meet what is not in a run".to_owned());
                }
            }
            if let Some(&(to_there, to_here)) = apart.get(k + 1) {
                for (thing, writer) in things().flat_map(|thing| WRITERS.map(|writer| (thing, writer))) {
                    let title = writer.then(before.between(there, to_there), thing);
                    if !writer.then(after.between(here, to_here), thing).holds(title) {
                        return Err("a wait is lost between what goes before a run and what goes behind it".to_owned());
                    }
                }
            }
        }
        for &texture in &images {
            if before.changes(texture).map(|change| change.2).ne(after.changes(texture).map(|change| change.2)) {
                return Err("the layouts of a texture change another way".to_owned());
            }
            for n in (0..launches.len()).filter(|&n| meet(&touches[n], &name(texture))) {
                let changed = |read: &Read, at: isize| read.changes(texture).filter(|change| change.1 < at).count();
                if changed(&before, was[n].at) != changed(&after, now[n].at) {
                    return Err(format!("launch {n} finds a texture in another layout"));
                }
                if before.changed_in_time(texture, was[n].at) && !after.changed_in_time(texture, now[n].at) {
                    return Err(format!("launch {n} may meet a change of layout"));
                }
            }
        }
        Ok(())
    }
}
