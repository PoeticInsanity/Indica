// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use windows::core::Interface;

use crate::host::{FastMap, HostList};
use crate::submission::barriers::{LAYOUT_UNDEFINED, TextureBarrier};
use crate::submission::keep_contents::{moves, onto};
use crate::textures::resource::HostTexture;

struct Before {
    copy: Arc<HostTexture>,
    layouts: Vec<([u32; 6], u32)>,
}

#[derive(Default)]
pub(super) struct Layouts(FastMap<usize, Before>);

impl Layouts {
    pub(super) fn note(&mut self, list: &HostList) {
        list.each_texture_stated(|copy| {
            self.0
                .entry(Arc::as_ptr(copy) as usize)
                .or_insert_with(|| Before { copy: copy.clone(), layouts: copy.layouts() });
        });
    }

    pub(super) fn began(&self, copy: &Arc<HostTexture>) -> Vec<([u32; 6], u32)> {
        self.0.get(&(Arc::as_ptr(copy) as usize)).map_or_else(|| copy.layouts(), |before| before.layouts.clone())
    }

    pub(super) fn back(&self) -> Vec<TextureBarrier> {
        let mut barriers = Vec::new();
        for Before { copy, layouts } in self.0.values() {
            let now = copy.layouts();
            for &(sub, to) in layouts.iter().filter(|(_, to)| *to != LAYOUT_UNDEFINED) {
                let texture = copy.texture.as_raw();
                barriers.extend(moves(copy.shape(), sub, &now, to).into_iter().map(|(range, from)| onto(texture, range, from, to, 0)));
            }
        }
        barriers
    }
}
