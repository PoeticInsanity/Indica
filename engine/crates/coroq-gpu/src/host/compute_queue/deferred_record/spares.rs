// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard};

use super::Chunk;

const MOST: usize = 512;

struct Emptied(Chunk);

unsafe impl Send for Emptied {}

impl Emptied {
    fn of(mut chunk: Chunk) -> Self {
        chunk.clear();
        Emptied(chunk)
    }
}

struct Spares(Mutex<Vec<Emptied>>);

impl Spares {
    const fn new() -> Self {
        Spares(Mutex::new(Vec::new()))
    }

    fn held(&self) -> MutexGuard<'_, Vec<Emptied>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn give(&self, chunks: &mut Vec<Chunk>) {
        if chunks.is_empty() {
            return;
        }
        let mut held = self.held();
        let room = MOST.saturating_sub(held.len()).min(chunks.len());
        held.extend(chunks.drain(..room).map(Emptied::of));
    }

    fn take(&self) -> Option<Chunk> {
        self.held().pop().map(|Emptied(chunk)| chunk)
    }
}

static SPARES: Spares = Spares::new();

pub(super) fn give(chunks: &mut Vec<Chunk>) {
    SPARES.give(chunks);
}

pub(super) fn take() -> Option<Chunk> {
    SPARES.take()
}

#[cfg(test)]
mod tests {
    use super::super::{Chunk, Command};
    use super::{MOST, Spares};

    #[test]
    fn a_chunk_comes_back_empty_with_the_room_it_had_and_only_so_many_wait() {
        let spares = Spares::new();
        assert!(spares.take().is_none());
        let mut chunk = Chunk::default();
        chunk.commands.push(Command::Dispatch(1, 2, 3));
        chunk.stash(&[7u64; 100]);
        let mut chunks = vec![chunk];
        spares.give(&mut chunks);
        assert!(chunks.is_empty());
        let chunk = spares.take().expect("the chunk given");
        assert!(chunk.commands.is_empty() && chunk.data.is_empty());
        assert!(chunk.commands.capacity() > 0 && chunk.data.capacity() >= 100);
        let mut chunks: Vec<Chunk> = (0..MOST + 3).map(|_| Chunk::default()).collect();
        spares.give(&mut chunks);
        assert_eq!(chunks.len(), 3);
    }
}
