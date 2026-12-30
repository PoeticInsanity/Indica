// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::camera::{CULL, CULL_END, Camera};
use super::objects::{self, Pose, ROWS, STILL};
use super::{Image, Lent, Patch, Seen, Why};

const COUNTS: [usize; 2] = [0x00, 0x20];
const BLOCK: usize = 0x60;
const RECORDS: usize = BLOCK + 0x04;
const HEAD: usize = BLOCK + CULL_END;
const MOST: usize = 1024;

static WENT_ON: AtomicU64 = AtomicU64::new(0);

pub(crate) fn taken() -> u64 {
    WENT_ON.swap(0, Relaxed)
}

fn word(bytes: &[u8], at: usize) -> u32 {
    bytes[at..].first_chunk().map_or(0, |word| u32::from_le_bytes(*word))
}

fn read(image: &Image<'_>, asked: &[(u64, usize)]) -> Result<Lent, Why> {
    image.bytes(asked).ok_or(Why::Unread)
}

pub(super) fn patches(image: &Image<'_>, seen: &Seen, camera: &Camera, objects: &objects::Shown, out: &mut Vec<Patch>) -> Result<(), Why> {
    if objects.is_empty() {
        return Ok(());
    }
    let within = |at: u64, len: usize| seen.heap.start <= at && at + len as u64 <= seen.heap.end;
    let blocks = seen.views.iter().filter(|(name, ..)| *name == CULL).filter_map(|(_, block, _)| block.at.checked_sub(BLOCK as u64));
    let blocks: Vec<(u64, usize)> = blocks.map(|at| (at, HEAD)).filter(|&(at, len)| within(at, len)).collect();
    let mut lots = BTreeMap::<u64, usize>::new();
    for head in read(image, &blocks)?.chunks_exact(HEAD).filter(|head| camera.culls_with(&head[BLOCK..])) {
        let many: usize = COUNTS.iter().map(|&at| word(head, at) as usize).sum();
        *lots.entry(seen.heap.start + u64::from(word(head, RECORDS))).or_default() += many;
    }
    let lots = lots.into_iter().map(|(at, many)| (at, ROWS * many.min(MOST)));
    let lots: Vec<(u64, usize)> = lots.filter(|&(at, len)| len != 0 && within(at, len)).collect();
    let (room, known, eye) = (read(image, &lots)?, out.len(), Some(camera.minus.map(f64::from)));
    let mut left = &room[..];
    for (at, len) in lots {
        let (records, rest) = left.split_at(len);
        left = rest;
        for (n, now) in records.as_chunks::<ROWS>().0.iter().enumerate() {
            let pose = Pose::of_axes(now);
            let Some(next) = objects.of(&pose, eye).map(|moved| moved.shown(&pose, STILL).axes()) else { continue };
            if next != *now {
                out.push(Patch { at: at + (n * ROWS) as u64, was: now.into(), now: next.into() });
            }
        }
    }
    WENT_ON.fetch_add((out.len() - known) as u64, Relaxed);
    Ok(())
}
