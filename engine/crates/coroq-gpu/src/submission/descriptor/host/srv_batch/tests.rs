// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::D3D12_CPU_DESCRIPTOR_HANDLE;

use super::super::kept_slots::KeptResource;
use super::{CachedSrv, GONE_TOGETHER, RemakeBatch, SrvKey, write_batch_srv};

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
    assert!(RemakeBatch::new(1).cache.is_none());
    assert!(RemakeBatch::new(10).cache.as_ref().unwrap().entries.is_empty());
}

#[test]
fn what_the_slots_showed_goes_by_groups_once_no_list_reads_it() {
    use crate::host::list_fence::{title_list_discarded, title_list_opened};
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
    use std::time::{Duration, Instant};
    const NAME: &str = "what_the_slots_showed_goes_by_groups_once_no_list_reads_it";
    const SHOWN: usize = GONE_TOGETHER + 8;
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &[]);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a device");
    let texture = |_| host.uav_buffer(crate::memory::host_pools::Pool::Textures, 64 << 10).expect("a buffer");
    let shown: Vec<_> = (0..SHOWN).map(texture).collect();
    let kept = |place: usize| Some(KeptResource::new(shown[place].clone(), None));
    let held = || shown.iter().filter(|one| crate::host::references(*one) > 1).count();

    let mut alone = RemakeBatch::of(SHOWN, false);
    alone.let_go(kept(0));
    assert_eq!((held(), alone.gone.len()), (0, 0), "without groups, each goes at once");
    drop(alone);

    let mut batch = RemakeBatch::of(SHOWN, true);
    (1..GONE_TOGETHER).for_each(|place| batch.let_go(kept(place)));
    batch.let_go(None);
    assert_eq!(held(), GONE_TOGETHER - 1);
    batch.let_go(kept(0));
    assert_eq!(held(), 0, "a whole group that nothing reads");

    let list = host.new_title_list(true, false).expect("a list of the title");
    title_list_opened(&list, false);
    (0..SHOWN).for_each(|place| batch.let_go(kept(place)));
    drop(batch);
    RemakeBatch::new(1).let_go(kept(0));
    for _ in 0..8 {
        host.execute(&[]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(held(), SHOWN, "the open list may read them all");
    title_list_discarded(&list);
    let began = Instant::now();
    while held() != 0 {
        assert!(began.elapsed() < Duration::from_secs(60), "{} of {SHOWN} are still held", held());
        host.execute(&[]);
        std::thread::sleep(Duration::from_millis(1));
    }
}
