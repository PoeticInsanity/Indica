// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn a_chunk_never_ends_between_two_barriers_that_go_together() {
    let waits = |access: [u32; 2]| GlobalBarrier { sync: [2; 2], access };
    let most = record_workers::chunk();
    let mut chunk = Chunk::default();
    chunk.commands.extend((1..most).map(|_| Command::Dispatch(1, 1, 1)));
    assert!(!chunk.ends());
    chunk.commands.push(Command::Global(waits([16, 128])));
    assert!(chunk.calls() == most && !chunk.ends());
    assert!(chunk.merge_barriers(&[waits([16, 64])], &[]));
    assert!(matches!(chunk.commands.last(), Some(Command::Barriers(_))) && chunk.calls() == most && !chunk.ends());
    chunk.commands.push(Command::Dispatch(1, 1, 1));
    assert!(chunk.ends());
}
