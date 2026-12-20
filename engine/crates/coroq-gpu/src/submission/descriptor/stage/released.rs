// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn let_go(i: u32, generation: u32) -> Option<Ended> {
    let e = entry_made(i)?;
    let mut held = e.kept.lock().unwrap_or_else(|e| e.into_inner());
    if !answers(held.as_ref()?.key, generation) {
        return None;
    }
    clear_answer(Some(e), generation);
    e.used.store(0, Relaxed);
    e.view.store(std::ptr::null_mut(), Release);
    let kept = held.take()?;
    if kept.range.is_some()
        && let Some(ranged) = RANGED.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
    {
        ranged.remove(i);
    }
    drop(held);
    Some(Ended::Kept(kept))
}

pub(crate) fn retire_released(entries: &[(u32, u32)]) {
    if entries.is_empty() {
        return;
    }
    retire_all(entries.iter().filter_map(|&(i, generation)| let_go(i, generation)).collect::<Vec<_>>());
}
