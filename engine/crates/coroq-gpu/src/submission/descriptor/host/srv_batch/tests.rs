// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::D3D12_CPU_DESCRIPTOR_HANDLE;

use super::{CachedSrv, SrvKey, write_batch_srv};

fn cpu(ptr: usize) -> D3D12_CPU_DESCRIPTOR_HANDLE {
    D3D12_CPU_DESCRIPTOR_HANDLE { ptr }
}

#[test]
fn remake_batch_dedups_identical_texture_views() {
    let owner = Arc::new(0u32);
    let mut entries: crate::host::FastMap<SrvKey, CachedSrv<Arc<u32>>> = Default::default();
    let words = [28, 5, 5768, 0, 1, 4, 0, 2, 0, 0];
    let key = (17, words);
    let slots = [const { Cell::new(None) }; 64];
    let creates = Cell::new(0);
    let hits = Cell::new(0);
    let mut write = |dst, key| {
        write_batch_srv(
            &mut entries,
            key,
            &owner,
            cpu(dst),
            |i| Some(cpu(32 + i as usize)),
            |at| {
                creates.set(creates.get() + 1);
                slots[at.ptr].set(Some(key));
                Some(())
            },
            |dst, src, hit| {
                assert!(src.ptr >= 32);
                hits.set(hits.get() + usize::from(hit));
                slots[dst.ptr].set(slots[src.ptr].get());
            },
        )
    };
    for i in 0..10 {
        assert_eq!(write(i, key), Some(()));
        assert_eq!(slots[i].get(), Some(key));
    }
    assert_eq!((creates.get(), hits.get()), (1, 9));
    slots[0].set(None);
    assert_eq!(write(1, key), Some(()));
    assert_eq!(slots[1].get(), Some(key));
    assert_eq!(write(0, (18, words)), Some(()));
    for i in 0..10 {
        let mut changed = words;
        changed[i] ^= 1;
        assert_eq!(write(0, (17, changed)), Some(()));
        assert_eq!(slots[0].get(), Some((17, changed)));
    }
    assert_eq!(write(0, key), Some(()));
    assert_eq!(slots[0].get(), Some(key));
    assert_eq!(creates.get(), 12);
    assert_eq!(Arc::strong_count(&owner), 13);
    drop(entries);
    assert_eq!(Arc::strong_count(&owner), 1);
}

#[test]
fn a_refused_view_or_a_missing_private_heap_does_not_seed_the_batch() {
    let mut entries: crate::host::FastMap<SrvKey, CachedSrv<Arc<u32>>> = Default::default();
    let owner = Arc::new(0u32);
    let dst = cpu(1);
    let scratch = cpu(2);
    for target in [Some(scratch), None] {
        let made = write_batch_srv(
            &mut entries,
            (17, [0; 10]),
            &owner,
            dst,
            |_| target,
            |at| {
                assert_eq!(at, target.unwrap_or(dst));
                (at == dst).then_some(())
            },
            |_, _, _| panic!("no copy from a refused view"),
        );
        assert_eq!(made, target.is_none().then_some(()));
        assert!(entries.is_empty());
    }
}

#[test]
fn a_batch_of_one_has_no_private_heap_and_a_spare_cache_comes_back_empty() {
    assert!(super::RemakeBatch::new(1).cache.is_none());
    assert!(super::RemakeBatch::new(10).cache.as_ref().unwrap().entries.is_empty());
}
