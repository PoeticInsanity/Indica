// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, PoisonError, RwLock};

use anyhow::{Result, anyhow};

use super::super::pack::{Chunk, Kind, Reader, workers};
use super::super::pages::{self, BLOCK};
use super::memory::as_read;

struct Photograph {
    reader: Reader,
    chunks: BTreeMap<usize, Chunk>,
}

static OPENED: RwLock<Option<Arc<Photograph>>> = RwLock::new(None);

pub(super) struct Contents(Vec<Vec<u8>>);

impl Contents {
    pub(super) const NONE: Contents = Contents(Vec::new());

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn has_some(&self, from: usize, to: usize) -> bool {
        self.0.iter().flat_map(|run| pages::pages(run)).any(|(at, _)| (from..to).contains(&at))
    }

    pub(super) fn put(&self, from: usize, to: usize) {
        for (at, page) in self.0.iter().flat_map(|run| pages::pages(run)).filter(|(at, _)| (from..to).contains(at)) {
            unsafe { std::ptr::copy_nonoverlapping(page.as_ptr(), at as *mut u8, page.len()) };
        }
    }
}

impl Photograph {
    fn of(&self, block: usize) -> Result<Contents> {
        let runs = self.chunks.range(block..block + BLOCK).map(|(_, chunk)| Ok(as_read(self.reader.bytes(chunk)?)));
        runs.collect::<Result<_>>().map(Contents)
    }
}

pub(super) fn opened(reader: &Reader) {
    let chunks = reader.of(Kind::Memory).map(|chunk| (chunk.a as usize, *chunk)).collect();
    let photograph = Photograph { reader: reader.without_its_chunks(), chunks };
    *OPENED.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(photograph));
}

fn photograph() -> Option<Arc<Photograph>> {
    OPENED.read().unwrap_or_else(PoisonError::into_inner).clone()
}

pub(super) fn of(block: usize) -> Result<Contents> {
    photograph().map_or(Ok(Contents::NONE), |photograph| photograph.of(block))
}

pub(super) fn of_each<T: Sync>(blocks: &[(usize, T)], put: impl Fn(&T, &Contents) -> Result<()> + Sync) -> Result<()> {
    let next = AtomicUsize::new(0);
    let read = || {
        while let Some((block, wanted)) = blocks.get(next.fetch_add(1, Relaxed)) {
            put(wanted, &of(*block)?)?;
        }
        Ok(())
    };
    if blocks.len() < 2 {
        return read();
    }
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..workers().min(blocks.len())).map(|_| scope.spawn(read)).collect();
        threads.into_iter().try_for_each(|thread| thread.join().unwrap_or_else(|_| Err(anyhow!("a reader stopped"))))
    })
}
