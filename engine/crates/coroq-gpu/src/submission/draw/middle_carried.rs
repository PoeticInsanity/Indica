// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use crate::host::HostList;
use crate::host::middle::carried::{Launched, Place, Places, Views};
use crate::host::middle::light::Traced;
use crate::host::middle::{carries_over, far, fog, hashed, light, panes, smears};
use crate::memory::shadow;
use crate::presentation::upscale::rr::hit;
use crate::submission::descriptor::View;
use crate::submission::descriptor::host::buffer_copy;
use crate::textures::resource::{HostTexture, host_copy_made};

use super::State;

impl State {
    pub(super) fn carries_over(&mut self, list: &HostList, program: &str, launched: Option<Launched<'_>>) {
        let for_the_middle = list.is_noted() && (carries_over() || smears::asked());
        let Some(program) = (for_the_middle || fog::rests::followed()).then(|| hashed(program)).flatten() else {
            return;
        };
        let recorded = if let Some(launch) = fog::rests::launch(program) {
            let recorded = self.views_of(list, &launch.places).and_then(|views| fog::rests::records(list, launch, &views));
            recorded.map_err(fog::rests::not_followed)
        } else if !for_the_middle {
            return;
        } else if let Some(launch) = light::launch(program) {
            let traced = |at, hit| self.traced(at, hit);
            let recorded = self.views_of(list, &launch.places).and_then(|views| light::records(list, launch, &views, traced));
            recorded.map_err(light::not_followed)
        } else if let Some(launch) = fog::launch(program) {
            let recorded = self.views_of(list, &launch.places).and_then(|views| fog::records(list, launch, &views));
            recorded.map_err(fog::not_followed)
        } else if smears::follows(program) {
            let recorded = self.views_of(list, &smears::PLACES).and_then(|views| smears::records(list, &views));
            recorded.map_err(smears::not_followed)
        } else if let Some(follows) = far::follows(program) {
            match follows {
                far::Follows::Before(n) => return far::notes_before(list, n),
                far::Follows::End(launch) => {
                    let recorded = self.views_of(list, &launch.places).and_then(|views| far::records(list, launch, &views));
                    recorded.map_err(far::not_followed)
                }
            }
        } else {
            match panes::follows(program) {
                Some(panes::Follows::End(launch)) => {
                    let recorded = self.views_of(list, &launch.places).and_then(|views| panes::records(list, launch, &views, launched));
                    recorded.map_err(panes::not_followed)
                }
                Some(panes::Follows::Tiles(of)) => return panes::notes_tiles(list, of),
                None => return,
            }
        };
        if recorded.is_ok() {
            self.after_foreign(list);
        }
    }

    fn views_of(&self, list: &HostList, places: &Places) -> Result<Views, &'static str> {
        let views = |places: &[Place]| places.iter().map(|&at| self.view_read(at)).collect::<Option<Vec<View>>>();
        let (reads, writes) = views(places.reads).zip(views(places.writes)).ok_or("one of its views is not there")?;
        let copies = |views: &[View]| views.iter().map(copy_seen).collect::<Option<Vec<_>>>();
        let (read, written) = copies(&reads).zip(copies(&writes)).ok_or("one of its views is not of a texture")?;
        let onto = written.iter().map(|copy| Arc::as_ptr(copy) as usize).collect();
        let formats = writes.iter().zip(&written).map(|(view, copy)| format_seen(view, copy)).collect();
        let [read, written] = [read, written].map(|copies| copies.iter().map(|copy| copy.whole_size()).collect());
        let seen = places.seen.iter().map(|&(at, least)| self.seen(list, true, at, least)).collect::<Result<_, _>>()?;
        Ok(Views { seen, reads, writes, read, written, formats, onto })
    }

    pub(super) fn seen(&self, list: &HostList, compute: bool, at: Place, least: u64) -> Result<u64, &'static str> {
        let found = |view: View| match view {
            View::Constant(address, bytes) => Some((shadow::found(address, bytes.into())?, address, bytes.into())),
            view => buffer_copy(&view),
        };
        let (copy, address, bytes) = self.view_at(compute, at).and_then(found).ok_or("what it sees through is not there")?;
        if bytes < least || !copy.gpu(address).is_multiple_of(4) {
            return Err("what it sees through is not where it can be read");
        }
        list.hold_copy(&copy);
        Ok(copy.gpu(address))
    }

    fn traced(&self, Traced { told, from, every_point }: Traced, hit: [u32; 2]) -> Option<[u32; 2]> {
        let constants = match self.view_read(told) {
            Some(View::Constant(at, len)) => hit::read_size(at + from, len.saturating_sub(from as u32)),
            _ => None,
        };
        hit::active_size(hit, constants, every_point || crate::raytracing::reflections::full_resolution())
    }
}

fn format_seen(view: &View, copy: &HostTexture) -> u32 {
    let told = match view {
        View::Shader(_, Some(desc)) | View::Unordered(_, _, Some(desc)) => desc[0],
        View::Placed(_, _, desc) => desc[0],
        _ => 0,
    };
    if told != 0 { told } else { unsafe { copy.texture.GetDesc() }.Format.0 as u32 }
}

pub(super) fn copy_seen(view: &View) -> Option<Arc<HostTexture>> {
    let placed = crate::submission::descriptor::host::placed_texture(view);
    let (View::Shader(texture, _) | View::Unordered(texture, ..)) = placed.as_ref().unwrap_or(view) else {
        return None;
    };
    host_copy_made(*texture as crate::device::object::This)
}
