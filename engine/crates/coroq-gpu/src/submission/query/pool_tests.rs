// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use super::{ChunkPool, MAX_POOLED_CHUNKS};

#[test]
fn chunks_reuse_only_after_reset_and_allocate_unlocked() {
    let pool = ChunkPool::new();
    let mut chunks = vec![
        pool.acquire(|| {
            assert!(pool.idle.try_lock().is_ok());
            Some(7)
        })
        .unwrap(),
    ];
    assert_eq!(pool.acquire(|| None), None);
    pool.release(&mut chunks);
    assert!(chunks.is_empty());
    assert_eq!(pool.acquire(|| panic!("expected reuse")), Some(7));
}

#[test]
fn prewarm_and_release_bound_idle_chunks() {
    let pool = ChunkPool::new();
    let mut made = 0;
    pool.prewarm(usize::MAX, || {
        assert!(pool.idle.try_lock().is_ok());
        made += 1;
        Some(made)
    });
    assert_eq!(made, MAX_POOLED_CHUNKS);
    pool.prewarm(8, || panic!("already warm"));
    let mut burst = vec![pool.acquire(|| None).unwrap(), 0, 0];
    pool.release(&mut burst);
    assert!(burst.is_empty());
    assert_eq!(pool.idle.lock().unwrap().len(), MAX_POOLED_CHUNKS);
}

#[test]
fn failed_warmup_can_retry_and_excess_drops_unlocked() {
    struct CheckDrop(std::sync::Weak<ChunkPool<CheckDrop>>);
    impl Drop for CheckDrop {
        fn drop(&mut self) {
            if let Some(pool) = self.0.upgrade() {
                assert!(pool.idle.try_lock().is_ok());
            }
        }
    }
    let pool = Arc::new(ChunkPool::new());
    pool.prewarm(8, || None);
    assert!(pool.idle.lock().unwrap().is_empty());
    pool.prewarm(MAX_POOLED_CHUNKS, || Some(CheckDrop(Arc::downgrade(&pool))));
    pool.release(&mut vec![CheckDrop(Arc::downgrade(&pool))]);
    assert_eq!(pool.idle.lock().unwrap().len(), MAX_POOLED_CHUNKS);
}

#[test]
fn empty_reset_skips_lock_and_unreset_drop_does_not_recycle() {
    let pool = ChunkPool::new();
    let chunk = Arc::new(());
    let unreset = vec![pool.acquire(|| Some(chunk.clone())).unwrap()];
    drop(unreset);
    assert_eq!(Arc::strong_count(&chunk), 1);
    let idle = pool.idle.lock().unwrap();
    pool.release(&mut Vec::new());
    assert!(idle.is_empty());
}
