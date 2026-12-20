// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::device::object::This;
use crate::host::HostList;
use crate::pipeline::host::HostPipeline;
use crate::presentation::upscale::rr::hit;
use crate::submission::descriptor::View;

use super::{Root, State};

impl State {
    pub(super) fn reflection_hits(&mut self, list: &HostList, p: &HostPipeline) -> bool {
        if !p.stages.first().is_some_and(|stage| stage.shader.hash == hit::RESOLVE) || !hit::asked() {
            return false;
        }
        let entry = |(slot, entry): (usize, u64)| -> Option<View> {
            let Some(&Root::Table(table)) = self.roots_ref(true).get(slot) else {
                return None;
            };
            let at = table.checked_add(entry * hit::ENTRY_BYTES)?;
            let heap = self.heap_of(table)?;
            heap.index(at)?;
            if at.checked_add(hit::ENTRY_BYTES)? > heap.end() {
                return None;
            }
            crate::submission::descriptor::view(at)
        };
        let Some(View::Shader(texture, _)) = entry(hit::VIEW) else {
            return false;
        };
        let size = match entry(hit::SIZE_VIEW) {
            Some(View::Constant(at, len)) => hit::read_size(at, len),
            _ => None,
        };
        if !hit::snapshot(list, texture as This, size) {
            return false;
        }
        self.after_foreign(list);
        true
    }
}
