// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::sync::OnceLock;

use super::{FastSet, Reuse};

const SPARE_NAMES: usize = 64;

fn sorted_late() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_NAMES_SORTED_LATE").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "recording: the names of the pipelines a list binds are {} (COROQ_NAMES_SORTED_LATE{})",
            if on { "sorted when a report reads them" } else { "sorted at each first bind" },
            if on { "=0: at each first bind" } else { "=0" }
        );
        on
    })
}

#[derive(Default)]
pub(crate) struct PipelineNames {
    seen: FastSet<usize>,
    noted: Vec<String>,
    sorted: BTreeSet<String>,
    spare: Vec<String>,
}

impl PipelineNames {
    pub(super) fn add(&mut self, pso: usize, name: &str) {
        self.add_as(pso, name, sorted_late());
    }

    fn add_as(&mut self, pso: usize, name: &str, late: bool) {
        if pso != 0 && !self.seen.insert(pso) {
            return;
        }
        let late = late && pso != 0;
        if !late && self.sorted.contains(name) {
            return;
        }
        let owned = match self.spare.pop() {
            Some(mut kept) => {
                kept.clear();
                kept.push_str(name);
                kept
            }
            None => name.to_owned(),
        };
        if late {
            self.noted.push(owned);
        } else {
            self.sorted.insert(owned);
        }
    }

    pub(crate) fn all(&self) -> BTreeSet<String> {
        self.noted.iter().chain(&self.sorted).cloned().collect()
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.sorted.contains(name) || self.noted.iter().any(|n| n == name)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.noted.is_empty() && self.sorted.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.clear_keeping(crate::room::keep_room());
    }

    fn clear_keeping(&mut self, keep: bool) {
        self.seen.reuse();
        if keep && !self.is_empty() {
            let room = SPARE_NAMES.saturating_sub(self.spare.len());
            let sorted = std::mem::take(&mut self.sorted);
            self.spare.extend(self.noted.drain(..).chain(sorted).take(room));
        } else {
            self.noted.clear();
            self.sorted.clear();
        }
    }
}

impl std::fmt::Debug for PipelineNames {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.all().fmt(f)
    }
}

#[cfg(test)]
#[test]
fn names_sorted_late_read_like_names_sorted_at_each_bind() {
    let mut roll = 0x2545_F491_4F6C_DD1Du64;
    let mut below = |n: u64| {
        roll ^= roll << 13;
        roll ^= roll >> 7;
        roll ^= roll << 17;
        (roll >> 32) % n
    };
    let name = |k: u64| format!("pipeline {k:02}");
    let mut ways = [PipelineNames::default(), PipelineNames::default()];
    for _ in 0..20_000 {
        match below(40) {
            0 => {
                let keep = below(2) == 0;
                ways.iter_mut().for_each(|names| names.clear_keeping(keep));
            }
            1 | 2 => {
                let engine = name(below(4));
                ways.iter_mut().enumerate().for_each(|(late, names)| names.add_as(0, &engine, late == 1));
            }
            _ => {
                let pso = below(90);
                let named = name(pso / 2);
                ways.iter_mut().enumerate().for_each(|(late, names)| names.add_as(pso as usize + 1, &named, late == 1));
            }
        }
        let [old, new] = &ways;
        assert_eq!(old.all(), new.all());
        assert_eq!((old.is_empty(), format!("{old:?}")), (new.is_empty(), format!("{new:?}")));
        let asked = name(below(50));
        assert_eq!(old.contains(&asked), new.contains(&asked));
        assert!(old.noted.is_empty() && new.spare.len() <= SPARE_NAMES);
    }
}
