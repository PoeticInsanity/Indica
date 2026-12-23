// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use crate::host::HostList;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_RT_TRACE_SUBMITTED").ok().as_deref());
        tracing::info!(
            on,
            "host ray tracing: {} (COROQ_RT_TRACE_SUBMITTED)",
            if on {
                "a trace binds a top level built on another list only once that list is submitted, and until then \
                 the top level submitted before it"
            } else {
                "a trace binds the latest top level recorded, on any list"
            }
        );
        on
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn whole_lists() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_RT_LIST_PARTS").ok().as_deref());
        tracing::info!(
            on,
            "host ray tracing: the parts of a title list that the layer cuts {} (COROQ_RT_LIST_PARTS)",
            if on { "see the structures built in each other" } else { "count as lists of their own" }
        );
        on
    })
}

pub(super) fn list_of(l: &HostList) -> u64 {
    if whole_lists() { l.recording() } else { l.id() }
}

#[derive(Clone)]
pub(super) struct Pending {
    list: u64,
    submitted: Arc<AtomicBool>,
}

impl Pending {
    pub(super) fn recorded_on(l: &HostList) -> Option<Pending> {
        on().then(|| Pending::on_list(list_of(l)))
    }

    pub(super) fn on_list(list: u64) -> Pending {
        Pending { list, submitted: Arc::new(AtomicBool::new(false)) }
    }

    pub(super) fn submit_with(&self, l: &HostList) {
        let own = self.clone();
        l.defer_host(move || own.sent());
    }

    pub(super) fn sent(&self) {
        self.submitted.store(true, Ordering::Release);
    }

    pub(super) fn seen_by(&self, list: u64) -> bool {
        self.list == list || self.done()
    }

    fn done(&self) -> bool {
        self.submitted.load(Ordering::Acquire)
    }
}

pub(super) fn submitted(pending: Option<&Pending>) -> bool {
    pending.is_none_or(Pending::done)
}

pub(super) fn visible(pending: &mut Option<Pending>, list: u64) -> bool {
    match pending {
        None => true,
        Some(p) if p.done() => {
            *pending = None;
            true
        }
        Some(p) => p.list == list,
    }
}

static EARLIER: AtomicU64 = AtomicU64::new(0);
static UNSEEN: AtomicU64 = AtomicU64::new(0);

pub(super) fn bound_earlier() {
    EARLIER.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn none_seen() {
    UNSEEN.fetch_add(1, Ordering::Relaxed);
}

#[cfg(feature = "diagnostics")]
pub(super) fn taken() -> [u64; 2] {
    [EARLIER.swap(0, Ordering::Relaxed), UNSEEN.swap(0, Ordering::Relaxed)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(list: u64) -> Option<Pending> {
        Some(Pending { list, submitted: Arc::new(AtomicBool::new(false)) })
    }

    #[test]
    fn a_foreign_list_sees_a_top_level_only_once_it_is_submitted() {
        let mut p = pending(10);
        assert!(!visible(&mut p, 20));
        assert!(visible(&mut p, 10));
        assert!(p.is_some() && !submitted(p.as_ref()));
        p.as_ref().unwrap().submitted.store(true, Ordering::Release);
        assert!(submitted(p.as_ref()));
        assert!(visible(&mut p, 20));
        assert!(p.is_none());
        assert!(visible(&mut None, 30) && submitted(None));
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!(wanted(None) && wanted(Some("1")));
        assert!(!wanted(Some(" 0 ")) && !wanted(Some("off")));
    }
}
