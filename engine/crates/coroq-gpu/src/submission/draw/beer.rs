// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::device::object::This;
use crate::host::HostList;
use crate::host::middle::hashed;
use crate::pipeline::host::Named;
use crate::presentation::upscale::rr::beer::{self, Follows, Part, Place};
use crate::presentation::upscale::rr::hit;
use crate::submission::descriptor::View;

use super::State;
use super::middle_carried::copy_seen;

impl State {
    pub(super) fn beer_follows(&mut self, list: &HostList, program: &str, counted: bool) {
        if !beer::armed() {
            return;
        }
        let Some(follows) = hashed(program).and_then(beer::follows) else {
            return;
        };
        if !self.beer_draws(follows != Follows::DrawnTrace) {
            return;
        }
        beer::ran(follows);
        let recorded = match follows {
            _ if counted => Err("the card counts how often the title runs it"),
            Follows::Cull => self.rays_of_the_cull(list),
            Follows::WaterRays => self.surface_of_the_water(list),
            Follows::Resolve => self.ground_resolved(list),
            Follows::Glass | Follows::Water => self.layer_resolved(list, follows),
            Follows::Trace | Follows::DrawnTrace => self.trace_filtered(list, follows),
        };
        beer::followed(follows, recorded);
        self.after_foreign(list);
    }

    #[inline]
    pub(super) fn beer_follows_a_draw(&mut self, list: &HostList, counted: bool) {
        if beer::armed()
            && let Some(p) = crate::pipeline::host_pipeline(self.pipeline as This)
            && p.dispatch.named.is(Named::DRAWN_TRACE)
            && let Some(pixels) = p.stages.last()
        {
            self.beer_follows(list, &pixels.shader.hash, counted);
        }
    }

    pub(super) fn beer_draws(&self, compute: bool) -> bool {
        beer::armed()
            && beer::drawn_in(match self.view_at(compute, beer::FRAME) {
                Some(View::Constant(at, len)) => Some((at, len)),
                _ => None,
            })
    }

    fn there(&self, compute: bool, at: Place) -> Result<View, &'static str> {
        self.view_at(compute, at).ok_or("one of its views is not there")
    }

    fn picture(&self, at: Place) -> Option<View> {
        self.view_at(true, at).filter(|view| copy_seen(view).is_some())
    }

    fn reflected_size(&self, compute: bool, view: &View) -> Result<[u32; 2], &'static str> {
        let [width, height, _] = copy_seen(view).ok_or("one of its views is not of a texture")?.whole_size();
        let told = match self.view_at(compute, beer::FRAME) {
            Some(View::Constant(at, len)) => hit::read_size(at, len),
            _ => None,
        };
        beer::active_size([width, height], told).ok_or("the size of the reflections is not known")
    }

    fn outputs(&self, inputs: &[&View], outputs: [Place; 2]) -> Result<[Option<View>; 2], &'static str> {
        let views = outputs.map(|at| self.picture(at));
        let onto = views.each_ref().map(|view| view.as_ref().and_then(copy_seen));
        let read: Vec<_> = inputs.iter().filter_map(|view| copy_seen(view)).collect();
        if onto.iter().flatten().any(|output| read.iter().any(|input| Arc::ptr_eq(input, output))) {
            return Err("it writes over what it reads");
        }
        let [first, second] = views;
        let same = onto[0].as_ref().zip(onto[1].as_ref()).is_some_and(|(first, second)| Arc::ptr_eq(first, second));
        Ok([first, second.filter(|_| !same)])
    }

    fn rays_of_the_cull(&self, list: &HostList) -> Result<(), &'static str> {
        let words = self.there(true, beer::CULL_WORDS)?;
        let size = self.reflected_size(true, &words)?;
        beer::keep_rays(list, &words, size)
    }

    fn ground_resolved(&self, list: &HostList) -> Result<(), &'static str> {
        let at = beer::GROUND;
        self.say_the_tiles(at.tiles);
        let [samples, material, exposure] = [at.samples, at.material, at.exposure].map(|at| self.there(true, at));
        let (samples, material, exposure) = (samples?, material?, exposure?);
        let size = self.reflected_size(true, &samples)?;
        let outputs = self.outputs(&[&samples, &material], at.outputs)?;
        let eye_and_ray = if beer::averages() { Some(self.there(true, at.eye_and_ray)?) } else { None };
        let given = beer::Resolved {
            samples: &samples,
            averaged_by: eye_and_ray.as_ref(),
            material: &material,
            exposure: &exposure,
            scales: self.seen(list, true, at.scales, 8)?,
            frame: self.seen(list, true, beer::FRAME, beer::FRAME_BYTES)?,
            outputs: outputs.each_ref().map(Option::as_ref),
            size,
        };
        beer::resolve(list, &given)
    }

    fn layer_resolved(&self, list: &HostList, follows: Follows) -> Result<(), &'static str> {
        let at = beer::LAYER;
        let (samples, owners) = (self.there(true, at.samples)?, self.there(true, at.owners)?);
        let size = self.reflected_size(true, &samples)?;
        let outputs = self.outputs(&[&samples, &owners], at.outputs)?;
        let panes = if follows == Follows::Glass { Some(self.there(true, at.panes)?) } else { None };
        let distance = self.picture(at.distance);
        let given = beer::Layered {
            samples: &samples,
            owners: &owners,
            outputs: outputs.each_ref().map(Option::as_ref),
            distance: distance.as_ref(),
            panes: panes.as_ref(),
            size,
        };
        beer::layer(list, &given)
    }

    fn surface_of_the_water(&self, list: &HostList) -> Result<(), &'static str> {
        if !beer::does(Part::Guides) || !beer::does(Part::WaterGuides) {
            return Ok(());
        }
        let [surface, depth] = beer::WATER_SURFACE.map(|at| self.there(true, at));
        let (surface, depth) = (surface?, depth?);
        let size = self.reflected_size(true, &surface)?;
        let frame = self.seen(list, true, beer::FRAME, beer::FRAME_BYTES)?;
        beer::keep_water(list, [&surface, &depth], frame, size)
    }

    fn trace_filtered(&self, list: &HostList, follows: Follows) -> Result<(), &'static str> {
        if !beer::does(Part::Guides) {
            return Ok(());
        }
        let compute = follows == Follows::Trace;
        let at = if compute { beer::FILTERED } else { beer::FILTERED_DRAWN };
        let (distance, owners) = (self.there(compute, at.distance)?, self.there(compute, at.owners)?);
        let size = self.reflected_size(compute, &distance)?;
        let camera = self.seen(list, compute, at.camera, beer::CAMERA_BYTES)?;
        beer::keep_trace(list, [&distance, &owners], camera, size)
    }

    fn say_the_tiles(&self, tiles: [Place; 2]) {
        static SAID: AtomicBool = AtomicBool::new(false);
        if SAID.load(Ordering::Relaxed) || SAID.swap(true, Ordering::Relaxed) {
            return;
        }
        let bound = tiles.map(|at| match self.view_at(true, at) {
            None => "no view".to_owned(),
            Some(View::Unordered(0, ..)) => "a view of nothing".to_owned(),
            Some(view) => match crate::submission::descriptor::host::buffer_copy(&view) {
                Some((_, _, bytes)) => format!("a buffer of {bytes} bytes"),
                None => format!("a view of no known buffer: {view:?}"),
            },
        });
        tracing::info!(
            ?bound,
            "DLSS Ray Reconstruction: beer's reflections: where the title's resolve writes the tiles to blur, with the blur at 0 \
             (said once)"
        );
    }
}
