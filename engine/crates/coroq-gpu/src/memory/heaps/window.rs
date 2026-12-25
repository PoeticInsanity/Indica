// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;

use super::{Kind, Pool, place_buffer, pools};
use crate::memory::host_pools::{self, Place, Pool as Use};

pub(crate) fn opened(heap: ID3D12Heap, bytes: u64) {
    crate::memory::card_budget::required_heap(bytes);
    host_pools::heap_of_pieces(Place::Card, bytes);
    host_pools::prioritize(&heap, Place::Card);
    crate::host::name(&heap, || "heap of constants and tables in the card's window".into());
    pools()[Kind::CardWindow as usize].install_empty(0, heap, bytes, crate::host::now_ms());
}

pub(crate) fn buffer(device: &ID3D12Device, pool: Use, size: u64, kept: u64) -> Option<(ID3D12Resource, *mut u8)> {
    let none = D3D12_RESOURCE_FLAG_NONE;
    let buffer = place_buffer(device, pool, size, D3D12_RESOURCE_STATE_COMMON, none, |len| {
        let (heap, number, at) = cut(&mut pools()[Kind::CardWindow as usize], len, kept, crate::host::now_ms)?;
        Some((heap, number, at, Kind::CardWindow))
    })?;
    let mut data = std::ptr::null_mut();
    unsafe { buffer.Map(0, Some(&D3D12_RANGE::default()), Some(&mut data)) }.ok()?;
    (!data.is_null()).then_some((buffer, data.cast()))
}

fn cut<H: Clone>(pool: &mut Pool<H>, len: u64, kept: u64, now: impl FnOnce() -> u64) -> Option<(H, usize, u64)> {
    let (heap, number, at) = pool.cut(len, true)?;
    if pool.widest() < kept {
        pool.put_keeping(number, at, len, now, 1);
        return None;
    }
    Some((heap, number, at))
}

pub(crate) fn held() -> [u64; 2] {
    let (_, bytes, _, free) = pools()[Kind::CardWindow as usize].held();
    [bytes, free]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_leaves_whole_the_place_that_is_kept() {
        let mut pool = Pool::<u8>::EMPTY;
        pool.install_empty(0, 7, 120, 0);
        let mut taken = Vec::new();
        while let Some((_, 0, at)) = cut(&mut pool, 4, 56, || 0) {
            taken.push(at);
        }
        assert_eq!(taken, (0..16).map(|n| n * 4).collect::<Vec<u64>>());
        assert_eq!((pool.held(), pool.widest()), ((1, 120, 0, 56), 56), "what is refused is put back");
        assert!(pool.put_keeping(0, 8, 4, || 0, 1).is_none());
        assert_eq!(cut(&mut pool, 4, 56, || 0), Some((7, 0, 8)), "a hole is filled first");
        for (len, at) in [(16, 64), (8, 80), (16, 88), (16, 104)] {
            assert_eq!(cut(&mut pool, len, 0, || 0), Some((7, 0, at)));
        }
        assert_eq!((pool.held(), pool.widest(), cut(&mut pool, 4, 0, || 0)), ((1, 120, 0, 0), 0, None));
        for (at, len) in [(0, 64), (64, 56)] {
            assert!(pool.put_keeping(0, at, len, || 0, 1).is_none(), "the heap stays when it is empty");
        }
        assert_eq!((pool.held(), pool.widest()), ((1, 120, 1, 120), 120));
    }
}
