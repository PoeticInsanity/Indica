// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use super::super::host::{HostPipeline, Named};
use super::super::shader_code::Slot;
use super::super::{Shader, Translated, rr_strip, translate};
use super::Pending;
use crate::diag::turns::Turns;
use crate::host::vendor_profile::{self, NVIDIA};
use crate::raytracing::reflections::full_resolution;
use crate::submission::draw::keeps_translation;
use lists::Lists;

mod lists;
#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_BY_HAND";

static TURNS: Turns = Turns::of(SWITCH);

static SUN: Lot = Lot::of("COROQ_BY_HAND_SUN");

static SORTS: Lot = Lot::of("COROQ_BY_HAND_SORTS");

static LOTS: [&Lot; 2] = [&SUN, &SORTS];

const SUN_SHADOWS: &str = "191ecaed66eea3b1";

struct Lot {
    switch: &'static str,
    turns: Turns,
    wanted: OnceLock<bool>,
}

impl Lot {
    const fn of(switch: &'static str) -> Lot {
        Lot { switch, turns: Turns::of(switch), wanted: OnceLock::new() }
    }

    fn wanted(&self) -> bool {
        *self.wanted.get_or_init(|| std::env::var(self.switch).map_or(true, |value| value.trim() != "0"))
    }
}

struct Program {
    hash: &'static str,
    code: &'static [u8],
    lists: [&'static str; 4],
    lot: Option<&'static Lot>,
}

macro_rules! program {
    ($hash:literal) => {
        program!($hash, None)
    };
    ($hash:literal, $lot:expr) => {
        Program {
            hash: $hash,
            code: include_bytes!(concat!("../../../../../shaders/by-hand/", $hash, ".compute.dxil")),
            lists: [
                include_str!(concat!("../../../../../shaders/by-hand/", $hash, ".compute.cbvs")),
                include_str!(concat!("../../../../../shaders/by-hand/", $hash, ".compute.srvs")),
                include_str!(concat!("../../../../../shaders/by-hand/", $hash, ".compute.tsrvs")),
                include_str!(concat!("../../../../../shaders/by-hand/", $hash, ".compute.tuavs")),
            ],
            lot: $lot,
        }
    };
}

static PROGRAMS: [Program; 11] = [
    program!("2dc364df5d3278b8"),
    program!("940c2635dc1312f4"),
    program!("34fb51b8a0312e82"),
    program!("f0c91b4d2578f5bf"),
    program!("8cb27ccf2d50c606"),
    program!("cf7a9d328289d2a8"),
    program!("71883e40620a567a"),
    program!("191ecaed66eea3b1", Some(&SUN)),
    program!("3b471c122be79b3e", Some(&SORTS)),
    program!("4fb416369fc50b6e", Some(&SORTS)),
    program!("764ca63daec9c616", Some(&SORTS)),
];

fn chosen(value: Option<&str>, vendor: u32, mesh_shaders: bool, lost: bool) -> bool {
    match value {
        Some(value) => value.trim() != "0",
        None => vendor == NVIDIA && mesh_shaders && !lost,
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let mesh_shaders = crate::host::host().is_some_and(|host| host.mesh_shaders());
        let bound = coroq_shader::emit::global_promote_bindings_enabled()
            || std::env::var_os("COROQ_PROMOTE_BINDINGS").is_none();
        let lost = crate::host::diagnostics_after_trouble();
        let on = bound && chosen(std::env::var(SWITCH).ok().as_deref(), vendor_profile::vendor(), mesh_shaders, lost);
        tracing::info!(
            on,
            lost,
            programs = PROGRAMS.len(),
            "pipelines: {} ({SWITCH}: when not set, on a GeForce RTX or GTX 16 but not in the sessions after a lost card; \
             1 on every card, 0 on none; {}=0 leaves the sun's shadows to the title's, {}=0 the sorts of the pieces of objects)",
            if on { "programs of our own run in place of some of the title's" } else { "the title's own programs run" },
            SUN.switch,
            SORTS.switch
        );
        on
    })
}

fn of(shader: &Shader) -> Option<&'static Program> {
    let plain = shader.stage == "compute" && shader.prune.is_none() && shader.fp16 == 0 && !shader.fixed_rows;
    PROGRAMS.iter().find(|program| plain && program.hash == shader.hash)
}

fn reads_what_is_written(program: &Program) -> bool {
    program.hash != SUN_SHADOWS || coroq_shader::wide_tiles::enabled()
}

fn replaced_by(title: &Shader) -> Option<&'static Program> {
    of(title).filter(|program| {
        on()
            && program.lot.is_none_or(Lot::wanted)
            && reads_what_is_written(program)
            && !keeps_translation(program.hash)
            && rr_strip::strip_of(title).is_none()
    })
}

fn written(title: &Arc<Shader>, program: &Program, mut translated: Translated) -> Result<Shader, String> {
    Lists::read(program.lists).ok_or("its lists do not read")?.bind(&mut translated.host)?;
    translated.host.dxil = program.code.to_vec();
    Ok(Shader {
        stage: title.stage,
        hash: title.hash.clone(),
        container: title.container.clone(),
        prune: None,
        fp16: 0,
        fixed_rows: true,
        effects: title.effects,
        carries: OnceLock::new(),
        translated: OnceLock::from(Some(Translated { replaced: true, code: Slot::InPlace(None), ..translated }.sealed())),
        original: OnceLock::from(title.clone()),
        quad: OnceLock::new(),
        lean: Default::default(),
    })
}

pub(in crate::pipeline) fn in_place_of(shaders: &[Arc<Shader>]) -> Option<[Arc<Shader>; 1]> {
    let [title] = shaders else { return None };
    let program = replaced_by(title)?;
    let ours = translate(&title.container, false, None, 0, true).and_then(|lists_form| written(title, program, lists_form));
    match ours {
        Ok(ours) => Some([Arc::new(ours)]),
        Err(why) => {
            tracing::warn!(hash = program.hash, %why, "pipelines: our own program is left out, the title's runs");
            None
        }
    }
}

fn title_of(ours: &Shader) -> Option<&Arc<Shader>> {
    ours.original.get().filter(|title| ours.fixed_rows && of(title).is_some())
}

pub(in crate::pipeline) fn among(shaders: &[Arc<Shader>]) -> bool {
    shaders.iter().any(|shader| title_of(shader).is_some())
}

pub(in crate::pipeline) fn runs(made: &HostPipeline) -> bool {
    matches!(made.stages.as_slice(), [stage] if title_of(&stage.shader).is_some() && stage.translated().replaced)
}

fn titles(made: &HostPipeline) -> Option<Box<HostPipeline>> {
    let [stage] = made.stages.as_slice() else { return None };
    let title = title_of(&stage.shader)?;
    HostPipeline::of_stages(std::slice::from_ref(title), None, false).ok().map(Box::new)
}

pub(super) fn was_made(p: &Pending, made: &HostPipeline, took: Duration) {
    let [stage] = made.stages.as_slice() else { return };
    let ours = runs(made);
    if !ours && (of(&stage.shader).is_none() || !on()) {
        return;
    }
    tracing::info!(
        hash = %stage.shader.hash,
        ours,
        ms = took.as_millis() as u64,
        world_shown = crate::diag::capture::world_shown(),
        "pipelines: {}",
        if ours { "a program of our own is ready" } else { "the title's program runs in the place of ours" }
    );
    of_this_turn(p, made);
}

fn lot_in_turns(made: &HostPipeline) -> Option<&'static Lot> {
    static ANY: OnceLock<bool> = OnceLock::new();
    if !*ANY.get_or_init(|| LOTS.iter().any(|lot| lot.turns.takes_turns())) {
        return None;
    }
    let [stage] = made.stages.as_slice() else { return None };
    title_of(&stage.shader).and_then(|title| of(title)?.lot).filter(|lot| lot.turns.takes_turns())
}

pub(super) fn of_this_turn<'a>(p: &'a Pending, made: &'a HostPipeline) -> &'a HostPipeline {
    let of_smaller_reflections = made.dispatch.named.is(Named::REFLECTION_HITS);
    let lot = if made.compute { lot_in_turns(made) } else { None };
    if !made.compute || !(of_smaller_reflections || TURNS.takes_turns() || lot.is_some()) {
        return made;
    }
    let titles = p.titles.get_or_init(|| titles(made));
    let ours = TURNS.on() && lot.is_none_or(|lot| lot.turns.on()) && !(of_smaller_reflections && full_resolution());
    if ours { made } else { titles.as_deref().unwrap_or(made) }
}
