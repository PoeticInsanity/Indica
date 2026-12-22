// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, OnceLock};

use crate::memory::shadow::{Copied, Listed};

pub(super) type Published<T> = Arc<Listed<T>>;
type Range = (u64, u64);

pub(super) fn bounds_kept() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_HEAP_BOUNDS_KEPT").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            "buffer views picked by index: what they read of each copy is {} (COROQ_HEAP_BOUNDS_KEPT{})",
            if on { "kept beside it, and a view that changes touches what differs" } else { "looked up in two trees" },
            if on { "=0: looked up in two trees" } else { "=0" }
        );
        on
    })
}

struct Ends {
    from: BTreeMap<u64, u32>,
    to: BTreeMap<u64, u32>,
    kept: Option<Range>,
}

fn one_less(ends: &mut BTreeMap<u64, u32>, at: u64) -> bool {
    let Some(views) = ends.get_mut(&at) else { return false };
    *views -= 1;
    let last = *views == 0;
    if last {
        ends.remove(&at);
    }
    last
}

impl Ends {
    fn of(views: &[(Range, u32)], keep: bool) -> Self {
        let mut ends = Ends { from: BTreeMap::new(), to: BTreeMap::new(), kept: None };
        for &((from, to), n) in views {
            *ends.from.entry(from).or_default() += n;
            *ends.to.entry(to).or_default() += n;
        }
        ends.kept = keep.then(|| ends.widest());
        ends
    }

    fn widest(&self) -> Range {
        let first = self.from.first_key_value().map_or(0, |(&at, _)| at);
        (first, self.to.last_key_value().map_or(0, |(&at, _)| at))
    }

    fn range(&self) -> Range {
        self.kept.unwrap_or_else(|| self.widest())
    }

    fn add(&mut self, (from, to): Range) {
        *self.from.entry(from).or_default() += 1;
        *self.to.entry(to).or_default() += 1;
        if let Some(kept) = &mut self.kept {
            *kept = (kept.0.min(from), kept.1.max(to));
        }
    }

    fn remove(&mut self, (from, to): Range) {
        let last = (one_less(&mut self.from, from), one_less(&mut self.to, to));
        if let Some(kept) = self.kept
            && (last.0 && kept.0 == from || last.1 && kept.1 == to)
        {
            self.kept = Some(self.widest());
        }
    }
}

enum Reads {
    Alike(Range, u32),
    Apart(Box<Ends>),
}

impl Reads {
    fn first(range: Range, keep: bool) -> Self {
        if keep { Reads::Alike(range, 1) } else { Reads::Apart(Box::new(Ends::of(&[(range, 1)], false))) }
    }

    fn range(&self) -> Range {
        match self {
            Reads::Alike(range, _) => *range,
            Reads::Apart(ends) => ends.range(),
        }
    }

    fn add(&mut self, range: Range) {
        match self {
            Reads::Alike(all, views) if *all == range => *views += 1,
            Reads::Alike(all, views) => *self = Reads::Apart(Box::new(Ends::of(&[(*all, *views), (range, 1)], true))),
            Reads::Apart(ends) => ends.add(range),
        }
    }

    fn remove(&mut self, range: Range) -> bool {
        match self {
            Reads::Alike(_, views) => {
                *views -= 1;
                *views != 0
            }
            Reads::Apart(ends) => {
                ends.remove(range);
                !ends.from.is_empty()
            }
        }
    }

    fn replace(&mut self, was: Range, now: Range) {
        if let Reads::Alike(all, 1) = self {
            *all = now;
        } else {
            self.add(now);
            self.remove(was);
        }
    }
}

struct Span<T> {
    shadow: Arc<T>,
    reads: Reads,
    asks: bool,
}

pub(super) struct Spans<T> {
    copies: crate::host::FastMap<usize, Span<T>>,
    views: u32,
    published: Option<Published<T>>,
    asks: fn(&T) -> bool,
    pub(super) keep: bool,
}

fn key_of<T>(copy: &Copied<T>) -> usize {
    Arc::as_ptr(&copy.0) as usize
}

impl<T> Spans<T> {
    pub(super) fn new(keep: bool, asks: fn(&T) -> bool) -> Self {
        Spans { copies: Default::default(), views: 0, published: None, asks, keep }
    }

    pub(super) fn len(&self) -> usize {
        self.copies.len()
    }

    pub(super) fn views(&self) -> u32 {
        self.views
    }

    pub(super) fn add(&mut self, copy: &Copied<T>) {
        let range = (copy.1, copy.2);
        let changed = match self.copies.entry(key_of(copy)) {
            Entry::Vacant(at) => {
                at.insert(Span { shadow: copy.0.clone(), reads: Reads::first(range, self.keep), asks: (self.asks)(&copy.0) });
                true
            }
            Entry::Occupied(at) => {
                let reads = &mut at.into_mut().reads;
                let was = reads.range();
                reads.add(range);
                reads.range() != was
            }
        };
        self.views += 1;
        if changed {
            self.published = None;
        }
    }

    pub(super) fn remove(&mut self, copy: &Copied<T>) {
        let key = key_of(copy);
        let Some(span) = self.copies.get_mut(&key) else { return };
        let was = span.reads.range();
        let left = span.reads.remove((copy.1, copy.2));
        let changed = !left || span.reads.range() != was;
        if !left {
            self.copies.remove(&key);
        }
        self.views -= 1;
        if changed {
            self.published = None;
        }
    }

    pub(super) fn change(&mut self, was: Option<&Copied<T>>, now: Option<&Copied<T>>) {
        match (was, now) {
            (Some(was), Some(now)) if Arc::ptr_eq(&was.0, &now.0) => {
                let (before, after) = ((was.1, was.2), (now.1, now.2));
                if before == after {
                    return;
                }
                let Some(span) = self.copies.get_mut(&key_of(now)) else { return };
                let covered = span.reads.range();
                span.reads.replace(before, after);
                if span.reads.range() != covered {
                    self.published = None;
                }
            }
            _ => {
                if let Some(was) = was {
                    self.remove(was);
                }
                if let Some(now) = now {
                    self.add(now);
                }
            }
        }
    }

    pub(super) fn published(&mut self) -> (Published<T>, bool) {
        if let Some(kept) = &self.published {
            return (kept.clone(), false);
        }
        let made = self.list();
        self.published = Some(made.clone());
        (made, true)
    }

    pub(super) fn list(&self) -> Published<T> {
        let mut all = Vec::with_capacity(if self.keep { self.copies.len() } else { 0 });
        let mut asking = Vec::new();
        for span in self.copies.values() {
            if span.asks {
                asking.push(all.len() as u32);
            }
            let (from, to) = span.reads.range();
            all.push((span.shadow.clone(), from, to));
        }
        Arc::new(Listed { all, asking })
    }
}

#[cfg(test)]
mod tests;
