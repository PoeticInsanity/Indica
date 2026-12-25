// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

static IDLE: Mutex<[Vec<ScratchBlock>; 2]> = Mutex::new([const { Vec::new() }; 2]);

fn idle() -> std::sync::MutexGuard<'static, [Vec<ScratchBlock>; 2]> {
    IDLE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn take(size: u64) -> Option<ScratchBlock> {
    let block = tables::lends_blocks().then(|| idle()[usize::from(size == BLOCK_BYTES)].pop()).flatten()?;
    tables::lent_again(size);
    ALIVE[3].fetch_sub(1, Ordering::Relaxed);
    ALIVE[4].fetch_sub(size, Ordering::Relaxed);
    ALIVE[5].fetch_add(1, Ordering::Relaxed);
    Some(block)
}

pub(super) fn keep(chunks: &mut Vec<(ScratchBlock, u64)>) {
    if !tables::in_window() {
        return;
    }
    let mut idle = idle();
    for (block, size) in chunks.extract_if(.., |(block, _)| block.window) {
        ALIVE[3].fetch_add(1, Ordering::Relaxed);
        ALIVE[4].fetch_add(size, Ordering::Relaxed);
        idle[usize::from(size == BLOCK_BYTES)].push(block);
    }
}
