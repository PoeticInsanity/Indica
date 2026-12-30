// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use crate::host::HostList;
use crate::host::middle::Class;

thread_local! {
    static NOW: Cell<Writer> = const { Cell::new(Writer::ANY) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Writer {
    pub(crate) stores: bool,
    pub(crate) once: bool,
    pub(crate) in_the_title_s_only: bool,
    pub(crate) begins: bool,
    pub(crate) program: u64,
    pub(crate) class: Class,
}

pub(super) struct Bound(());

impl Writer {
    const ANY: Writer = Writer {
        stores: true,
        once: false,
        in_the_title_s_only: false,
        begins: false,
        program: 0,
        class: Class::RUNS_AGAIN,
    };

    pub(crate) fn now() -> Writer {
        NOW.get()
    }

    pub(super) fn bound(list: &HostList, stores: bool, hash: &str) -> Option<Bound> {
        list.is_noted().then(|| {
            let program = crate::host::middle::hashed(hash).unwrap_or(0);
            let in_the_title_s_only = stores && crate::host::middle::runs_once(list, program);
            let once = stores && crate::host::middle::stores_alone(list, program);
            let begins = stores && crate::host::middle::begins_a_list_of_marks(program);
            let class = crate::host::middle::class_of(list, program);
            NOW.set(Writer { stores: stores && !in_the_title_s_only, once, in_the_title_s_only, begins, program, class });
            Bound(())
        })
    }
}

impl Drop for Bound {
    fn drop(&mut self) {
        NOW.set(Writer::ANY);
    }
}
