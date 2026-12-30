// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

#[cfg(not(test))]
#[allow(unused_macros)]
macro_rules! println {
    () => {
        ::coroq_base::out::stdout(format_args!(""))
    };
    ($($line:tt)*) => {
        ::coroq_base::out::stdout(format_args!($($line)*))
    };
}
#[cfg(not(test))]
#[allow(unused_macros)]
macro_rules! eprintln {
    () => {
        ::coroq_base::out::stderr(format_args!(""))
    };
    ($($line:tt)*) => {
        ::coroq_base::out::stderr(format_args!($($line)*))
    };
}

pub mod achievements_capture;
pub mod body_shape;
mod candyfx;
pub mod camera_fov;
pub mod first_person;
pub mod guards;
mod host;
pub mod modules;
pub mod opening_movies;
pub mod population;
pub mod screen_fx;
mod registry;
pub mod rain_fix;
pub mod rainrange;
pub mod rt_tuning;
pub mod runtime;
pub mod settings;

pub use host::HostPolicy;
pub use registry::{HleExport, HleModule, registry};
pub use coroq_gpu::raytracing::{absent, bvh, reflections, rested, structures};
pub use coroq_gpu::{
    RELEASE,
    Stance, TitleBody, TitleLamp, TitleLimb, depth_first_by_phase, depth_map_by_phase, device, diag, dispatch_overlap,
    fresh_camera_will_turn, heap, memory, middle_image_moves_lamps, middle_image_stays_within, middle_image_takes_the_next_body, middle_image_takes_the_next_cloth, platform,
    pieces_sorted_since_the_last_line, plays_on_the_other_screen,
    tape, textures,
    the_eye_goes_round, title_chose_its_camera, title_clock_moved, triangle_lists_by_phase,
    title_drew_halos, title_drew_its_body, title_looks_at_most, title_looks_beyond, title_looks_from, title_posed_its_body, title_took_its_lamps, title_will_draw_its_body,
    title_writes_cloth, title_wrote_cloth,
};
pub use coroq_gpu::presentation::upscale::{dlss, nr, refusal};
pub use coroq_gpu::presentation::upscale::rr::beer as rr_beer;
pub use coroq_gpu::presentation::upscale::rr::denoising as rr_denoising;
pub use coroq_gpu::presentation::framegen::dlssfg;
pub use coroq_gpu::presentation::framewarp;
pub use coroq_gpu::overlay::hides_the_world;
pub use coroq_gpu::presentation::middle_image;
pub use coroq_gpu::pipeline::skip as skip_shaders;
pub use coroq_gpu::pipeline::relief as surface_relief;
pub use coroq_gpu::presentation::framegen::unlocker as mfg_unlocker;
pub use coroq_gpu::presentation::upscale::ffx;
pub use coroq_gpu::presentation::upscale::fsr;
pub use coroq_gpu::presentation::upscale::sharpen;
pub use coroq_gpu::presentation::upscale::xess;
pub use coroq_gpu::submission::descriptor::translate_as_host;
pub use coroq_gpu::presentation::antilag;
pub use coroq_gpu::fog_rests;
pub use coroq_gpu::submission::clear_part;
pub use coroq_gpu::submission::list::notes as lists_noted;
pub use coroq_gpu::submission::record_lean;
pub use coroq_gpu::presentation::reflex;
pub use coroq_gpu::presentation::lead as frame_lead;
pub use coroq_gpu::presentation::{display, hdr};
#[cfg(feature = "overlay-shot")]
pub use coroq_gpu::overlay::shot as overlay_shot;
pub use modules::system::xmem::alias_pool_pages;
pub use coroq_gpu::title_wc_heap;
pub use coroq_gpu::submission::descriptor::view_slot_freed;
pub use coroq_gpu::submission::descriptor::view_slot_freeing;
pub use coroq_gpu::submission::slotfree;
pub use coroq_gpu::submission::split_proof;
pub use coroq_gpu::submission::table_binds;
pub use coroq_gpu::submission::tablefill;

use coroq_loader::{ImportResolver, Provenance, Resolution};
use coroq_image::ImportRef as ImportSymbol;

#[derive(Debug, Default)]
pub struct HleResolver {
    pub host: HostPolicy,
}

impl HleResolver {
    pub fn new(host: HostPolicy) -> Self {
        HleResolver { host }
    }

    pub fn classify(&self, dll: &str, symbol: &ImportSymbol) -> Option<Provenance> {
        match self.resolve(dll, symbol) {
            Resolution::Found { provenance, .. } => Some(provenance),
            Resolution::Missing => None,
        }
    }
}

impl ImportResolver for HleResolver {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution {
        if let Some(address) = registry::find_export(dll, &symbol.to_string()) {
            return Resolution::Found {
                address,
                provenance: Provenance::Hle,
            };
        }
        match self.host.resolve(dll, symbol) {
            Some(address) => Resolution::Found {
                address: modules::system::waits::spin_floor::enter_override(dll, symbol)
                    .or_else(|| modules::system::own_checks::named(symbol))
                    .or_else(|| match symbol {
                        ImportSymbol::Name { name, .. } => tape::counter_for(name),
                        ImportSymbol::Ordinal(_) => None,
                    })
                    .unwrap_or(address),
                provenance: Provenance::Host,
            },
            None => Resolution::Missing,
        }
    }
}
