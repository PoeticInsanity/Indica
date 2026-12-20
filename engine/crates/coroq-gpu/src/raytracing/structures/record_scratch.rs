// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::{Arc, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::build_overlap::Build;
use super::{BlasKeepAlive, Range, TopTable};
use crate::memory::sparse::Span;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var("COROQ_RT_RECORD_SCRATCH")
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"));
        tracing::info!(
            on,
            "host ray tracing: the lists a build call records with {} (COROQ_RT_RECORD_SCRATCH)",
            if on { "are kept on its thread for the next call, emptied" } else { "are made anew every call" }
        );
        on
    })
}

pub(super) type Top = (u64, ID3D12Resource, u64, Option<Arc<Span>>, Option<Arc<BlasKeepAlive>>);

#[derive(Default)]
pub(super) struct Lists {
    pub(super) written: Vec<ID3D12Resource>,
    pub(super) tables: Vec<TopTable>,
    pub(super) descs: Vec<Build>,
    pub(super) writes: Vec<(usize, Arc<Range>)>,
    pub(super) tops: Vec<Top>,
}

thread_local! {
    static KEPT: RefCell<Lists> = RefCell::new(Lists::default());
}

pub(super) fn take() -> Lists {
    if !on() {
        return Lists::default();
    }
    KEPT.try_with(|k| k.try_borrow_mut().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default())
        .unwrap_or_default()
}

impl Lists {
    pub(super) fn give(mut self) {
        self.tops.clear();
        self.writes.clear();
        self.descs.clear();
        self.tables.clear();
        self.written.clear();
        if on() {
            let _ = KEPT.try_with(|k| {
                if let Ok(mut g) = k.try_borrow_mut() {
                    *g = self;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_come_back_empty_with_their_room() {
        let mut lists = take();
        lists.writes.reserve(64);
        let room = lists.writes.capacity();
        lists.give();
        let again = take();
        assert!(again.writes.is_empty() && again.descs.is_empty() && again.tops.is_empty());
        if on() {
            assert!(again.writes.capacity() >= room);
        }
        let nested = take();
        assert_eq!(nested.writes.capacity(), 0);
        again.give();
        nested.give();
    }
}
