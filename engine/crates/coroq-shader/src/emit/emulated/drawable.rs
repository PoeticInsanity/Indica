// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};

use super::super::shader::{Shader, flags};
use super::super::{HostShader, translate as native};
use super::{Form, corners_gs, elements, samples, translate, wants_corners};
use crate::dxbc::FourCC;

const TARGET: u8 = 16;
const KEPT_FLAGS: u64 =
    flags::BARYCENTRICS | flags::WAVE_OPS | flags::EARLY_DEPTH | flags::STENCIL_REF | flags::DOUBLES | flags::INT64;

thread_local! {
    static ALONE: Cell<bool> = const { Cell::new(false) };
    static REFUSED: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub(super) fn settle(s: &mut Shader) {
    if !s.pixel || !ALONE.get() {
        return;
    }
    let done = s.m.answer_by_itself();
    s.m.drop_unneeded();
    s.m.forget_the_dropped();
    (s.user_data, s.zero_word, s.samplers, s.cmp_samplers) = (0, false, 0, 0);
    s.root_cbvs.clear();
    s.root_srvs.clear();
    s.root_uavs.clear();
    s.direct_cbvs.clear();
    s.table_srvs.clear();
    s.table_samplers.clear();
    s.table_uavs.clear();
    s.flags &= KEPT_FLAGS;
    REFUSED.set(done.err());
}

struct Alone;

impl Alone {
    fn begun() -> Self {
        ALONE.set(true);
        REFUSED.set(None);
        Alone
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        ALONE.set(false);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    Floats,
    Words,
    Numbers,
}

pub struct Drawable {
    pub dxil: Vec<u8>,
    pub targets: Vec<(u32, Written)>,
    pub depth: bool,
}

pub fn pixel(container: &[u8], without_weights: bool) -> Result<Drawable, String> {
    let _alone = Alone::begun();
    let made = if without_weights { translate(container, Form::Weights) } else { native(container) };
    let dxil = made.map_err(|e| e.to_string())?.dxil;
    if let Some(why) = REFUSED.take() {
        return Err(why);
    }
    let outputs = elements(&dxil, FourCC::OSG1).map_err(|e| e.to_string())?;
    let targets = outputs
        .iter()
        .filter(|e| e.kind == TARGET)
        .filter_map(|e| {
            let written = match e.comp {
                5 => Written::Words,
                4 => Written::Numbers,
                _ => Written::Floats,
            };
            e.row.map(|row| (row, written))
        })
        .collect();
    Ok(Drawable { targets, depth: outputs.iter().any(|e| (17..=19).contains(&e.kind)), dxil })
}

pub struct Ahead {
    pub vertex: HostShader,
    pub geometry: Option<Vec<u8>>,
}

pub fn ahead_of(native: &Drawable, drawn: &Drawable, seed: u32, sloped: bool) -> Result<Ahead, String> {
    let inputs = elements(&native.dxil, FourCC::ISG1).map_err(|e| e.to_string())?;
    let vertex = samples::ahead_of(&inputs, seed, sloped);
    let geometry = wants_corners(&drawn.dxil).then(|| corners_gs(&vertex.dxil, &drawn.dxil)).transpose();
    Ok(Ahead { geometry: geometry.map_err(|e| e.to_string())?, vertex })
}
