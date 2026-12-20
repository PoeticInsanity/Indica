// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::{BYTES_IN_HEAP, SHIFT_PACK_SHIFT, TABLE_SLOT_MASK};

use crate::submission::descriptor::host::HostHeap;

fn packed(host: &HostHeap, word: u32) -> u32 {
    if word & BYTES_IN_HEAP != 0 {
        return 0;
    }
    let shift = host.slot_shift(word & TABLE_SLOT_MASK);
    if shift != 0 && shift < 16 { u32::from(shift >> 2) << SHIFT_PACK_SHIFT } else { 0 }
}

pub(super) fn any(host: &HostHeap, words: &[u32]) -> bool {
    words.iter().any(|&w| packed(host, w) != 0)
}

pub(super) fn pack(host: &HostHeap, words: &mut [u32]) {
    for w in words {
        *w |= packed(host, *w);
    }
}
