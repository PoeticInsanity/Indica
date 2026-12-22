// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::PAGE;
use super::blocks::{self, Block, Span};

#[derive(Clone, Copy, Debug)]
pub(super) struct Packed {
    pub(super) size: u64,
    pub(super) alignment: u64,
    pub(super) heap: usize,
    pub(super) address: usize,
}

const SMALL_POOL: usize = 256;
const LARGE_POOL: usize = 1024;

pub(super) fn wanted(members: usize) -> Option<bool> {
    static PACK: OnceLock<bool> = OnceLock::new();
    static LARGE: OnceLock<bool> = OnceLock::new();
    let pack = *PACK.get_or_init(|| {
        let on = std::env::var("COROQ_POOL_PACK").is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            on,
            "alias pool packing: {} (COROQ_POOL_PACK)",
            if on {
                "the layout tried in several orders, the one with the fewest heap bytes kept"
            } else {
                "off by default, the largest members first (1 turns the search on)"
            }
        );
        on
    });
    if !pack {
        return None;
    }
    let large = *LARGE.get_or_init(|| std::env::var("COROQ_UHD_PACK").map_or(true, |v| v.trim() != "0"));
    if members <= SMALL_POOL {
        Some(false)
    } else if large && members <= LARGE_POOL {
        Some(true)
    } else {
        None
    }
}

fn heap_dimensions(members: impl Iterator<Item = (u64, u64)>) -> (u64, u64) {
    let page = PAGE as u64;
    let (top, alignment) = members.fold((page, page), |(top, align), (end, a)| (top.max(end), align.max(a)));
    (top.next_multiple_of(page).next_multiple_of(alignment), alignment)
}

fn heaps_bytes(ones: &[Packed], placed: &[Block]) -> u64 {
    placed
        .iter()
        .map(|b| heap_dimensions(b.there.iter().map(|&(_, end, i)| (end, ones[i].alignment))).0)
        .sum()
}

pub(super) fn layout_respects(
    ones: &[Packed],
    offsets: &[u64],
    placed: &[Block],
    shares: &[Vec<bool>],
    allow: impl Fn(usize, usize) -> u64,
    most: u64,
) -> bool {
    let mut times = vec![0u8; ones.len()];
    for &(_, _, i) in placed.iter().flat_map(|b| &b.there) {
        times[i] = times[i].saturating_add(1);
    }
    times.iter().all(|&n| n == 1)
        && placed.iter().all(|b| {
            b.within(most)
                && b.there.iter().enumerate().all(|(k, &(a0, a1, i))| {
                    offsets[i] == a0
                        && a1 == a0 + ones[i].size
                        && ones[i].heap == b.class
                        && a0 % ones[i].alignment.max(1) == 0
                        && b.there[k + 1..].iter().all(|&(b0, b1, j)| {
                            let overlap = a1.min(b1).saturating_sub(a0.max(b0));
                            overlap == 0 || (shares[i][j] && shares[j][i] && overlap <= allow(i, j).min(allow(j, i)))
                        })
                })
        })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn multi_order_pack(
    ones: &[Packed],
    most: u64,
    by_size: &[usize],
    phys_hint: &[u64],
    expanded: &[bool],
    shares: &[Vec<bool>],
    allow: impl Fn(usize, usize) -> u64,
    large: bool,
    fallback: (Vec<u64>, Vec<Block>),
) -> (Vec<u64>, Vec<Block>) {
    let n = ones.len();
    let mut candidates = Vec::new();
    let mut run = |order: &[usize], hinted: bool| -> (Vec<u64>, Vec<Block>) {
        let mut placed: Vec<Block> = Vec::new();
        let mut offsets = vec![0u64; n];
        for &i in order {
            let one = &ones[i];
            let up = phys_hint[i].next_multiple_of(one.alignment.max(1));
            let hint = (hinted && up.saturating_add(one.size) <= most).then(|| phys_hint[i]);
            let found = blocks::find(&placed, one.heap, one.size, most, |_, there| {
                Some(pack_offset(one.size, one.alignment, hint, there, &mut candidates, |j| shares[i][j], |j| allow(i, j)))
            });
            let (block, at) = found.unwrap_or((placed.len(), hint.map_or(0, |_| up)));
            blocks::put(&mut placed, (block, at), one.heap, one.size, i);
            offsets[i] = at;
        }
        (offsets, placed)
    };
    let mut trials: Vec<((Vec<u64>, Vec<Block>), &'static str)> = Vec::new();
    trials.push((run(by_size, false), "size"));
    let mut by_phys: Vec<usize> = (0..n).collect();
    by_phys.sort_by_key(|&i| (expanded[i], phys_hint[i], std::cmp::Reverse(ones[i].size), ones[i].address));
    trials.push((run(&by_phys, true), "physical"));
    by_phys.sort_by_key(|&i| (expanded[i], std::cmp::Reverse(ones[i].size), phys_hint[i], ones[i].address));
    trials.push((run(&by_phys, true), "physical, largest first"));
    let mut order = by_size.to_vec();
    order.sort_by_key(|&i| std::cmp::Reverse(ones[i].alignment));
    let strategies = if large && n > SMALL_POOL { 7 } else { 3 };
    for strategy in 0..strategies {
        match strategy {
            1 => order.sort_by_cached_key(|&i| shares[i].iter().filter(|&&b| b).count()),
            2 => order.sort_by_key(|&i| phys_hint[i]),
            3 => order.sort_by_key(|&i| std::cmp::Reverse(phys_hint[i])),
            4 => order.sort_by_key(|&i| ones[i].address),
            5 => order.sort_by_key(|&i| std::cmp::Reverse(ones[i].address)),
            6 => order.sort_by_cached_key(|&i| {
                let others = shares[i].iter().filter(|&&b| b).count() as u64;
                std::cmp::Reverse((ones[i].size / (1 + others), ones[i].size))
            }),
            _ => {}
        }
        trials.push((run(&order, false), "alignment/sharing"));
    }
    let before = heaps_bytes(ones, &fallback.1);
    let mut best = fallback;
    let mut best_total = before;
    let mut kind = "size (greedy)";
    for (trial, name) in trials {
        let bytes = heaps_bytes(ones, &trial.1);
        if bytes < best_total {
            if layout_respects(ones, &trial.0, &trial.1, shares, &allow, most) {
                best = trial;
                best_total = bytes;
                kind = name;
            } else {
                tracing::warn!(order = name, "alias pool packing: a candidate broke the overlap limits; not used");
            }
        }
    }
    tracing::info!(members = n, before, best_total, saved = before - best_total, order = kind, "alias pool packing");
    best
}

fn pack_offset(
    size: u64,
    alignment: u64,
    phys_hint: Option<u64>,
    there: &[Span],
    candidates: &mut Vec<(u64, u64)>,
    shares: impl Fn(usize) -> bool,
    allow: impl Fn(usize) -> u64,
) -> u64 {
    let align = alignment.max(1);
    let fits = |at: u64| {
        there.iter().all(|&(from, to, j)| {
            to <= at || from >= at + size || (shares(j) && to.min(at + size) - from.max(at) <= allow(j))
        })
    };
    if let Some(hint) = phys_hint {
        let up = hint.next_multiple_of(align);
        if fits(up) {
            return up;
        }
        let down = (hint / align) * align;
        if down != up && fits(down) {
            return down;
        }
    }
    candidates.clear();
    for &(from, to, j) in there {
        let a = if shares(j) { allow(j) } else { 0 };
        if a < size && a < to - from {
            candidates.push(((from + a + 1).saturating_sub(size), to - a));
        }
    }
    candidates.sort_unstable();
    let mut at = 0;
    for &(start, end) in candidates.iter() {
        if at < start {
            break;
        }
        if at < end {
            at = end.next_multiple_of(align);
        }
    }
    debug_assert!(fits(at));
    at
}
