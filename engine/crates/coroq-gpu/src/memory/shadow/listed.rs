// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, OnceLock};

use super::Shadow;
use crate::diag::refresh_asks::{Ask, Who};
use crate::host::HostList;

pub(crate) type Copied<T = Shadow> = (Arc<T>, u64, u64);

pub(crate) struct Listed<T = Shadow> {
    pub(crate) all: Vec<Copied<T>>,
    pub(crate) asking: Vec<u32>,
}

#[cfg(test)]
thread_local! {
    pub(crate) static ONE_BY_ONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn held_whole() -> bool {
    #[cfg(test)]
    if ONE_BY_ONE.get() {
        return false;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_HEAP_HOLD_WHOLE").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            "heap pass refreshes: a list holds the copies the heap's views read {} (COROQ_HEAP_HOLD_WHOLE{})",
            if on { "as one" } else { "one by one" },
            if on { "=0: one by one" } else { "=0" }
        );
        on
    })
}

impl Listed {
    pub(crate) fn only_held(&self) -> impl Iterator<Item = &Arc<Shadow>> {
        self.all.iter().map(|(copy, ..)| copy).filter(|copy| copy.only_held())
    }

    pub(crate) fn refresh(self: &Arc<Self>, list: &HostList, mut moved: impl FnMut(&Shadow, u64)) {
        let whole = held_whole();
        let mut ask = |(copy, from, to): &Copied| {
            let len = to - from;
            let ask = Ask::sized(Who::HeapViews, len);
            if whole && copy.only_held() {
                copy.asked_while_held(list, *from, len, ask);
            } else {
                copy.refresh(list, *from, len, ask);
            }
            if !copy.only_held() {
                moved(copy, len);
            }
        };
        if whole {
            list.hold_listed(self);
            self.asking.iter().for_each(|&k| ask(&self.all[k as usize]));
        } else {
            self.all.iter().for_each(ask);
        }
    }
}
