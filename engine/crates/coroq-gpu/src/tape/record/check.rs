// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::super::pack::{Chunk, Kind, Reader};
use super::super::pages;
use super::{FILE, Session, Taken, copies, placed, recorded, resource, structures};
use crate::memory::host_pools::{self, Place};

struct Pages {
    read_again: u64,
    wrong: u64,
    changed_since: u64,
}

#[derive(Debug, Default)]
struct Unknown {
    textures: usize,
    buffers: usize,
    viewed: usize,
}

impl Session {
    pub(super) fn checked(&self, saved: &pages::Saved, taken: &Taken) {
        let began = std::time::Instant::now();
        let pages = self.pages_again().map(|p| {
            let missing = saved.pages.saturating_sub(p.read_again) + saved.unreadable;
            (missing + p.wrong, format!("{} read again, {missing} missing, {} wrong, {} changed since", p.read_again, p.wrong, p.changed_since))
        });
        let unknown = self.unknown();
        let without_memory = without_memory();
        let without_triangles = structures::without_triangles();
        let right = pages.as_ref().is_ok_and(|p| p.0 == 0)
            && unknown.textures + unknown.buffers + unknown.viewed + without_memory + without_triangles == 0
            && taken.failed + taken.left_out == 0;
        let card: Vec<String> =
            host_pools::now().largest(Place::Card).into_iter().map(|(pool, bytes)| format!("{} {} MB", pool.name(), bytes >> 20)).collect();
        tracing::info!(
            verdict = if right { "everything is there" } else { "SOMETHING IS MISSING" },
            pages = pages.map_or_else(|e| e, |p| p.1),
            objects_never_seen_made = ?unknown,
            buffers_without_memory = without_memory,
            structures_without_triangles = without_triangles,
            textures_left_out = taken.left_out,
            taken = taken.text(),
            card = card.join(", "),
            seconds = began.elapsed().as_secs_f32(),
            "frame recording: check of the file against the memory and the card"
        );
    }

    fn pages_again(&self) -> Result<Pages, String> {
        let reader = Reader::open(&self.folder.join(FILE)).map_err(|e| e.to_string())?;
        let chunks: Vec<Chunk> = reader.of(Kind::Memory).copied().collect();
        let counts = [const { AtomicU64::new(0) }; 3];
        let read = reader.each(&chunks, |chunk, bytes| {
            let marks = self.pages.marks(chunk.a as usize);
            let mut now = [0; pages::PAGE];
            let mut found = [0; 3];
            for (address, page) in pages::pages(&bytes) {
                let mark = pages::mark(page);
                found[0] += 1;
                found[1] += u64::from(pages::kept(&marks, address) != mark);
                found[2] += u64::from(!pages::read(address, &mut now) || pages::mark(&now) != mark);
            }
            for (count, n) in counts.iter().zip(found) {
                count.fetch_add(n, Relaxed);
            }
            Ok(())
        });
        read.map_err(|e| e.to_string())?;
        let [read_again, wrong, changed_since] = counts.map(AtomicU64::into_inner);
        Ok(Pages { read_again, wrong, changed_since })
    }

    fn unknown(&self) -> Unknown {
        let (rows, _) = copies::rows();
        let made_for_views = placed::placed_rows();
        let ours: BTreeSet<u64> = made_for_views.as_chunks::<{ placed::ROW }>().0.iter().map(|row| row[1]).collect();
        let live = self.live();
        let missing = |object: &u64| *object != 0 && !live.contains_key(object) && !ours.contains(object);
        Unknown {
            textures: resource::every_texture().into_iter().filter(|&at| missing(&(at as u64))).count(),
            buffers: rows.as_chunks::<{ copies::ROW }>().0.iter().filter(|row| missing(&row[2])).count(),
            viewed: recorded::viewed().into_iter().filter(|&at| missing(&(at as u64))).count(),
        }
    }
}

fn without_memory() -> usize {
    let (rows, _) = copies::rows();
    let saved = pages::committed(&super::super::areas());
    let mirrored = |row: &&[u64; copies::ROW]| row[7] as u16 == copies::MIRRORED as u16;
    let there = |row: &[u64; copies::ROW]| pages::committed(&[(row[0] as usize, (row[1] - row[0]) as usize)]);
    rows.as_chunks::<{ copies::ROW }>().0.iter().filter(mirrored).filter(|row| !all_within(&there(row), &saved)).count()
}

fn all_within(ranges: &[(usize, usize)], saved: &[(usize, usize)]) -> bool {
    ranges.iter().all(|&(from, len)| {
        let after = saved.partition_point(|&(start, _)| start <= from);
        after.checked_sub(1).is_some_and(|at| saved[at].0 + saved[at].1 >= from + len)
    })
}

#[cfg(test)]
mod tests {
    use super::all_within;

    #[test]
    fn memory_the_title_never_had_is_not_missed() {
        let saved = [(0x1000, 0x3000), (0x6000, 0x2000)];
        assert!(all_within(&[(0x2000, 0x2000), (0x6000, 0x1000)], &saved));
        assert!(all_within(&[], &saved));
        assert!(!all_within(&[(0x2000, 0x3000)], &saved));
        assert!(!all_within(&[(0x4000, 0x1000)], &saved));
        assert!(!all_within(&[(0x1000, 0x1000)], &[]));
    }
}
