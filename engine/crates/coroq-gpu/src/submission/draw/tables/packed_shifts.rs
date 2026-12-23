// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use coroq_shader::emit::{BYTES_IN_HEAP, SHIFT_PACK_SHIFT, TABLE_SLOT_MASK};

use super::TEXTURE;
use crate::submission::descriptor::host::HostHeap;
use crate::submission::tablefill::{self, INDEX, N};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Shifts {
    #[default]
    None,
    Apart,
    Packed,
}

impl Shifts {
    pub(super) fn suit(self, packed: bool) -> bool {
        match self {
            Shifts::None => true,
            Shifts::Apart => !packed,
            Shifts::Packed => packed,
        }
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static READ_AT_A_BIND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn kept() -> bool {
    #[cfg(test)]
    if READ_AT_A_BIND.get() {
        return false;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_TABLE_SHIFTS_KEPT").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            "table lists: the shifts of a list's raw views are {} (COROQ_TABLE_SHIFTS_KEPT{})",
            if on { "written with it, once" } else { "read again at every bind" },
            if on { "=0: read again at every bind, as before" } else { "=0" }
        );
        on
    })
}

pub(super) fn packed(host: &HostHeap, word: u32) -> u32 {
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

pub(super) fn of(host: &HostHeap, entries: &[u32], words: &[u32], packs: Option<bool>) -> Shifts {
    let Some(packs) = packs else { return Shifts::None };
    let shifted = entries.iter().any(|&e| e & TEXTURE == 0 && packed(host, words[(e & INDEX) as usize]) != 0);
    tablefill::add(N::Shifted, u64::from(shifted));
    match (shifted, packs) {
        (false, _) => Shifts::None,
        (true, true) => Shifts::Packed,
        (true, false) => Shifts::Apart,
    }
}

pub(super) unsafe fn write(host: &HostHeap, words: &[u32], to: *mut u32, shifts: Shifts) {
    if shifts != Shifts::Packed {
        unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), to, words.len()) };
        return;
    }
    for (k, &word) in words.iter().enumerate() {
        unsafe { to.add(k).write(word | packed(host, word)) };
    }
}
