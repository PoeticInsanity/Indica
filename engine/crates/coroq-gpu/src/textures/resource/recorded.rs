// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use super::twin_pages::Entry;
use crate::submission::barriers::WHOLE;
use crate::textures::events::recorded::{paired, unpaired};

pub(crate) const ROW: usize = 9;

pub(crate) fn placed_rows() -> Vec<u64> {
    let map = PLACED_TEXTURES.read().unwrap_or_else(|e| e.into_inner());
    let mut words = Vec::new();
    for (&address, entries) in map.iter() {
        for (desc, entry) in entries {
            if let Some(this) = entry.get() {
                words.extend([address, this as u64]);
                words.extend(paired(desc));
            }
        }
    }
    words
}

pub(crate) fn placed_again(row: &[u64; ROW]) -> Option<u64> {
    texture_at(row[0], &unpaired(&row[2..])).map(|this| this as u64)
}

pub(crate) fn twin_opened(this: This) -> bool {
    let pages = made_side(this).and_then(|(_, twin)| twin?.pages().cloned());
    pages.is_some_and(|pages| {
        pages.moves(WHOLE, Entry::Into);
        true
    })
}

pub(crate) fn from_tracker(this: This) -> bool {
    matches!(resource(this).backing, Backing::Handle(_))
}
