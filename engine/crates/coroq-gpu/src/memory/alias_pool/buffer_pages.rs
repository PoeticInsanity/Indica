// SPDX-License-Identifier: GPL-3.0-or-later

use super::blocks::{self, Block};
use super::{Console, D3D12_RESOURCE_DIMENSION_BUFFER, One, PAGE};

pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_from(std::env::var("COROQ_ALIAS_BUFFER_PAGES").ok().as_deref());
        tracing::info!(on, "alias pool buffer page matching");
        on
    })
}

fn on_from(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

#[allow(clippy::too_many_arguments)]
pub(super) fn guard(
    on: bool,
    ones: &[One],
    pages: &[Console],
    shares: &[Vec<bool>],
    room: Option<&[Vec<u64>]>,
    most: u64,
    offsets: Vec<u64>,
    placed: Vec<Block>,
) -> (Vec<u64>, Vec<Block>) {
    if on {
        protect(ones, pages, shares, room, most, offsets, placed)
    } else {
        (offsets, placed)
    }
}

fn linear(one: &One) -> bool {
    one.desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER
}

fn complete(one: &One, span: &Console) -> bool {
    let head = one.address % PAGE;
    span.bytes != 0
        && span.on_pages.len() == (head + span.bytes as usize).div_ceil(PAGE)
        && span.on_pages.first().is_some_and(|p| p.1 == head)
}

fn matches(ones: &[One], pages: &[Console], (i, a): (usize, u64), (j, b): (usize, u64)) -> bool {
    let (x, y) = (&ones[i], &ones[j]);
    if !linear(x) && !linear(y) {
        return true;
    }
    let (left, right) = (&pages[i], &pages[j]);
    if !complete(x, left) || !complete(y, right) {
        return false;
    }
    if !linear(x) || !linear(y) {
        return a == b && left.on_pages == right.on_pages;
    }
    let head = x.address % PAGE;
    if head != y.address % PAGE {
        return false;
    }
    let low = a.max(b);
    let high = (a + left.bytes).min(b + right.bytes);
    if high <= low {
        return false;
    }
    let count = (head + (high - low) as usize).div_ceil(PAGE);
    let p = (low - a) as usize / PAGE;
    let q = (low - b) as usize / PAGE;
    left.on_pages[p..p + count]
        .iter()
        .zip(&right.on_pages[q..q + count])
        .all(|(l, r)| l.0 == r.0)
}

pub(super) fn protect(
    ones: &[One],
    pages: &[Console],
    shares: &[Vec<bool>],
    room: Option<&[Vec<u64>]>,
    most: u64,
    mut offsets: Vec<u64>,
    mut placed: Vec<Block>,
) -> (Vec<u64>, Vec<Block>) {
    let mut move_buffer = vec![false; ones.len()];
    let bytes = |placed: &[Block]| placed.iter().map(|b| super::heap_bytes(ones, &b.there).0).sum::<u64>();
    let before = bytes(&placed);
    let mut pending = Vec::new();
    for block in &mut placed {
        for (n, &(a, end, i)) in block.there.iter().enumerate() {
            for &(b, stop, j) in &block.there[..n] {
                if end <= b || stop <= a || move_buffer[j] || matches(ones, pages, (i, a), (j, b)) {
                    continue;
                }
                if linear(&ones[i]) {
                    move_buffer[i] = true;
                    break;
                }
                move_buffer[j] = true;
            }
        }
        block.there.retain(|&(_, _, i)| {
            if move_buffer[i] {
                pending.push(i);
            }
            !move_buffer[i]
        });
    }
    let moved = pending.len();
    for i in pending {
        let found = blocks::find(&placed, ones[i].heap, ones[i].size, most, |_, there| {
            let mut candidates = vec![0];
            for &(from, to, j) in there {
                candidates.push(to);
                if shares[i][j] && linear(&ones[j]) {
                    for (k, &(page, _, _)) in pages[j].on_pages.iter().enumerate() {
                        if pages[i].on_pages.first().is_some_and(|p| p.0 == page) {
                            candidates.push(from + (k * PAGE) as u64);
                        }
                    }
                }
            }
            candidates.sort_unstable();
            candidates.dedup();
            candidates
                .into_iter()
                .map(|at| at.next_multiple_of(ones[i].alignment))
                .find(|&at| {
                    there.iter().all(|&(from, to, j)| {
                        let low = at.max(from);
                        let high = (at + ones[i].size).min(to);
                        high <= low
                            || (shares[i][j]
                                && room.is_none_or(|limit| high - low <= limit[i][j])
                                && matches(ones, pages, (i, at), (j, from)))
                    })
                })
        });
        let (block, at) = found.unwrap_or((placed.len(), 0));
        blocks::put(&mut placed, (block, at), ones[i].heap, ones[i].size, i);
        offsets[i] = at;
    }
    placed.retain(|b| !b.there.is_empty());
    tracing::info!(moved, before, after = bytes(&placed), "alias pool buffer placements (bytes)");
    (offsets, placed)
}
