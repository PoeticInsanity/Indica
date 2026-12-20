// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, OnceLock};

use crate::host::HostList;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_RT_KEEP_REPLACED_TOP").ok().as_deref());
        tracing::info!(
            on,
            "host ray tracing: {} (COROQ_RT_KEEP_REPLACED_TOP)",
            if on {
                "a top level rebuilt or replaced keeps its bottom levels and its memory span until the list of the \
                 build or copy over it, and every submission before it, has run"
            } else {
                "a top level rebuilt or replaced lets go of its bottom levels and its memory span when the build or \
                 copy over it is recorded"
            }
        );
        on
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

pub(super) fn unless_same<T>(old: &Option<Arc<T>>, new: &Option<Arc<T>>) -> Option<Arc<T>> {
    old.clone().filter(|o| !new.as_ref().is_some_and(|n| Arc::ptr_eq(o, n)))
}

pub(super) fn keep_until_run<T: Clone + Send + 'static>(l: &HostList, kept: T) {
    l.defer_host(move || crate::host::retire(kept.clone()));
}

pub(super) fn let_go<T: Clone + Send + 'static>(l: &HostList, kept: T) {
    if on() {
        keep_until_run(l, kept);
    } else {
        crate::host::retire(kept);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!(wanted(None) && wanted(Some("1")) && wanted(Some("")));
        assert!(!wanted(Some(" 0 ")) && !wanted(Some("OFF")) && !wanted(Some("no")));
    }

    #[test]
    fn only_what_the_new_record_does_not_hold_is_kept() {
        let a = Some(Arc::new(1u32));
        let b = Some(Arc::new(1u32));
        assert!(unless_same(&a, &a.clone()).is_none());
        assert!(unless_same(&a, &b).is_some_and(|k| Arc::ptr_eq(&k, a.as_ref().unwrap())));
        assert!(unless_same(&a, &None).is_some());
        assert!(unless_same::<u32>(&None, &b).is_none());
    }
}
