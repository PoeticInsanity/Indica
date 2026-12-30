// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

struct Views {
    views: BTreeMap<usize, (usize, usize, u64)>,
    by_bytes: BTreeMap<(usize, u64), BTreeSet<usize>>,
}

static VIEWS: Mutex<Views> = Mutex::new(Views { views: BTreeMap::new(), by_bytes: BTreeMap::new() });

const ALIAS_BLOCK: usize = 64 << 10;

impl Views {
    fn index(&mut self, at: usize, (len, section, offset): (usize, usize, u64), add: bool) {
        if at % ALIAS_BLOCK != 0 || offset % ALIAS_BLOCK as u64 != 0 {
            return;
        }
        for i in 0..len / ALIAS_BLOCK {
            let key = (section, offset + (i * ALIAS_BLOCK) as u64);
            let address = at + i * ALIAS_BLOCK;
            if add {
                self.by_bytes.entry(key).or_default().insert(address);
            } else if let Some(set) = self.by_bytes.get_mut(&key) {
                set.remove(&address);
                if set.is_empty() {
                    self.by_bytes.remove(&key);
                }
            }
        }
    }
}

pub(crate) fn aliases_of_block(block: usize, under: usize) -> Option<Vec<usize>> {
    let v = views();
    let shown = v.views.range(..=block).next_back().filter(|(b, w)| **b + w.0 > block);
    let set = shown.and_then(|(base, &(_, section, offset))| v.by_bytes.get(&(section, offset + (block - base) as u64)));
    let Some(set) = set else { return Some(Vec::new()) };
    let others = set.len() - usize::from(set.contains(&block));
    (others < under).then(|| set.iter().copied().filter(|&a| a != block).collect())
}

fn views() -> std::sync::MutexGuard<'static, Views> {
    VIEWS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn one_section(at: usize, len: usize) -> Option<(usize, u64)> {
    let v = views();
    let (&base, &(_, section, offset)) = v.views.range(..=at).next_back()?;
    let first = offset + (at - base) as u64;
    let mut reached = at;
    for (&from, &(bytes, of, there)) in v.views.range(base..at + len) {
        let follows = of == section && there + reached.saturating_sub(from) as u64 == first + (reached - at) as u64;
        if from > reached || from + bytes <= reached || !follows {
            return None;
        }
        reached = from + bytes;
    }
    (reached >= at + len).then_some((section, first))
}

pub fn title_memory_view(at: usize, len: usize, section: usize, offset: u64) {
    crate::memory::fed_heap::view_mapped(at, len, section, offset);
    {
        let mut v = views();
        if let Some(old) = v.views.insert(at, (len, section, offset)) {
            v.index(at, old, false);
        }
        v.index(at, (len, section, offset), true);
    }
    crate::memory::watch::views_mapped(at, len);
}

pub(crate) fn views_gone(at: usize, len: usize) {
    let mut v = views();
    if v.views.is_empty() {
        return;
    }
    let end = at.saturating_add(len);
    let first = v.views.range(..=at).next_back().filter(|(base, view)| *base + view.0 > at).map(|(base, _)| *base);
    let gone: Vec<usize> = first.into_iter().chain(v.views.range(at.saturating_add(1)..end).map(|(base, _)| *base)).collect();
    for base in gone {
        if let Some(view) = v.views.remove(&base) {
            v.index(base, view, false);
        }
    }
}

pub(crate) fn view_holding(at: usize, len: usize) -> Option<(usize, usize)> {
    let end = at + len.max(1);
    if crate::tape::replaying() {
        return Some((at / ALIAS_BLOCK * ALIAS_BLOCK, end.next_multiple_of(ALIAS_BLOCK)));
    }
    let v = views();
    let (&base, &(bytes, ..)) = v.views.range(..=at).next_back()?;
    (end <= base + bytes).then_some((base, base + bytes))
}

pub(crate) fn shown(at: usize, len: usize) -> bool {
    if crate::tape::replaying() {
        return true;
    }
    let v = views();
    let end = at + len.max(1);
    let Some((&base, &(bytes, ..))) = v.views.range(..=at).next_back().filter(|(base, view)| *base + view.0 > at) else {
        return false;
    };
    let mut reached = base + bytes;
    while reached < end {
        let Some(&(bytes, ..)) = v.views.get(&reached) else {
            return false;
        };
        reached += bytes;
    }
    true
}

#[cfg(test)]
mod tests;
