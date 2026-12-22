// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::device::object::This;
use crate::host::HostList;
use crate::pipeline::host::{HostPipeline, Named};
use crate::presentation::upscale::rr::{hit, water};
use crate::submission::descriptor::View;

use super::{Root, State};

impl State {
    pub(super) fn kept_for_reconstruction(&mut self, list: &HostList, p: &HostPipeline) -> bool {
        let kept = if p.dispatch.named.is(Named::REFLECTION_HITS) {
            self.reflection_hits(list)
        } else {
            water::asked()
                && p.stages.first().is_some_and(|stage| water::traces(&stage.shader.hash))
                && self.water_surface(list)
        };
        if kept {
            self.after_foreign(list);
        }
        kept
    }

    fn reflection_hits(&self, list: &HostList) -> bool {
        if !hit::asked() {
            return false;
        }
        let Some(View::Shader(texture, _)) = self.view_read(hit::VIEW) else {
            return false;
        };
        let size = match self.view_read(hit::SIZE_VIEW) {
            Some(View::Constant(at, len)) => hit::read_size(at, len),
            _ => None,
        };
        hit::snapshot(list, texture as This, size)
    }

    fn water_surface(&self, list: &HostList) -> bool {
        let texture = |at| {
            let view = self.view_read(at)?;
            match crate::submission::descriptor::host::placed_texture(&view).unwrap_or(view) {
                View::Shader(texture, _) => Some(texture as This),
                _ => None,
            }
        };
        texture(water::SURFACE_VIEW)
            .zip(texture(water::DEPTH_VIEW))
            .is_some_and(|(surface, depth)| water::keep(list, surface, depth))
    }

    fn view_read(&self, (slot, entry): (usize, u64)) -> Option<View> {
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
    }
}
