// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::*;
use crate::host::arc::commands;

#[derive(Default)]
pub(crate) struct Spent(AtomicU64);

impl Spent {
    #[inline]
    pub(crate) fn add(&self, units: u64) {
        self.0.store(self.0.load(Relaxed).saturating_add(units), Relaxed);
    }

    pub(crate) fn units(&self) -> u64 {
        self.0.load(Relaxed)
    }

    pub(crate) fn clear(&self) {
        self.0.store(0, Relaxed);
    }
}

impl<T> Recording<T> {
    pub(crate) fn spent(&self) -> &Spent {
        &self.spent
    }

    #[inline]
    pub(crate) fn spend(&self, units: u64) {
        if commands::by_call() {
            self.spent.add(units);
        }
    }

    #[inline]
    pub(crate) fn spend_besides(&self, units: u64) {
        if commands::besides() {
            self.spent.add(units);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::rate::tests::{device, lists};
    use super::*;
    use crate::host::KeptByList;
    use crate::host::mesh_park;
    use crate::submission::barriers::GlobalBarrier;

    #[test]
    fn a_list_counts_what_its_calls_write_for_the_card() {
        let _alone = crate::host::software_device_alone();
        let device = device();
        let (root, pipeline) = mesh_park::make(&device).expect("a pipeline");
        let bound = || KeptByList::new(&pipeline);
        let wait = GlobalBarrier { sync: [2; 2], access: [16, 128] };
        mesh_park::TEST_ON.set(Some(true));
        for (count, deferred) in [(1, false), (1, true), (0, true), (2, true)] {
            commands::TEST_BY_CALL.set(Some(count == 1));
            commands::TEST_BESIDES.set(Some(count == 2));
            let l = lists(&device, deferred);
            let before = std::cell::Cell::new(0);
            let spent = |units: u64, besides: bool, what: &str| {
                let now = l.list.spent().units();
                let units = if count == 1 || count == 2 && besides { units } else { 0 };
                assert_eq!(now - before.replace(now), units, "{what}, deferred {deferred}, count {count}");
            };
            l.list.set_graphics_root(KeptByList::new(&root));
            l.list.graphics_pipeline(bound());
            spent(0, false, "what is counted with its draw");
            l.list.topology(1);
            l.list.stencil_ref(1);
            l.list.shading_rate(5);
            l.list.shading_rate(5);
            l.list.shading_rate(0);
            spent(4, false, "two states and two rates");
            l.list.draw(3, 1, 0, 0);
            l.list.draw_indexed(3, 1, 0, 0, 0);
            spent(8, false, "two draws");
            l.list.mesh_pipeline(bound());
            (0..3).for_each(|_| l.list.dispatch_mesh(0, 0, 0));
            spent(24, false, "a mesh pipeline and three draws with it");
            l.list.draw(3, 1, 0, 0);
            spent(4, false, "a draw, for which the mesh pipeline gives its place");
            l.list.dispatch_mesh(0, 0, 0);
            spent(16, false, "a mesh draw, whose pipeline is bound again");
            l.list.barriers(&[wait; 3], &[]);
            spent(3, false, "three barriers");
            l.list.barriers(&[wait; 100], &[]);
            spent(64, false, "a hundred barriers");
            drop(l.list.native_section());
            spent(16, true, "work of our own");
            l.list.spent().clear();
            assert_eq!(l.list.spent().units(), 0);
        }
    }
}
