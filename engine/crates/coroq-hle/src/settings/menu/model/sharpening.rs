// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::choices::{self, Look, listed};
use super::{Choices, launch, option, tr, word};
use crate::settings::{Pick, State, switches};
use coroq_gpu::presentation::upscale::sharpen::{self, Sharpener};

const STEPS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::settings::menu) enum Filter {
    Only,
    Dlss(Sharpener),
    Fsr(usize),
}

impl Filter {
    fn name(self) -> &'static str {
        match self {
            Filter::Only => "",
            Filter::Dlss(Sharpener::Nis) | Filter::Fsr(1) => "NIS ",
            Filter::Dlss(Sharpener::Cas) => "CAS ",
            Filter::Dlss(Sharpener::Rcas) | Filter::Fsr(_) => "RCAS ",
        }
    }
}

fn filters(s: &State) -> (Vec<Filter>, usize) {
    match word(s, "upscaler") {
        Some("dlss") => match sharpen::forced() {
            Some(only) => (vec![Filter::Dlss(only)], 0),
            None => (Sharpener::ALL.map(Filter::Dlss).to_vec(), sharpen::wanted().index()),
        },
        Some("fsr") => match fsr_switch() {
            Some(at) if switches::forced(at) => (vec![Filter::Fsr(usize::from(sharpen::fsr_takes_nis()))], 0),
            Some(at) => (vec![Filter::Fsr(0), Filter::Fsr(1)], usize::from(launch(s).switches[at])),
            None => (vec![Filter::Only], 0),
        },
        _ => (vec![Filter::Only], 0),
    }
}

pub(in crate::settings::menu) fn fsr_switch() -> Option<usize> {
    switches::of("fsr_sharpener")
}

pub(super) fn choices(s: &State) -> Choices {
    let (filters, filter) = filters(s);
    let mut names = vec![tr("off")];
    names.extend(filters.iter().flat_map(|filter| (1..=STEPS).map(|n| format!("{}{n}", filter.name()))));
    let strength = option(s, "upscaler_sharpening").and_then(|i| {
        let o = &s.opts[i];
        let value = choices::in_force(s, i).map(|k| o.def.choices[k].value).or(o.env.as_ref().map(|(_, value)| *value))?;
        Some((value * STEPS as f64).round() as usize)
    });
    let now = strength.map(|n| if n == 0 { 0 } else { filter * STEPS + n.min(STEPS) });
    listed(names, now, Look::Steps)
}

pub(in crate::settings::menu) fn picked(s: &State, k: usize) -> Option<(usize, Pick, Option<Filter>)> {
    let i = option(s, "upscaler_sharpening")?;
    let place = |n: usize| {
        s.opts[i].def.choices.iter().position(|c| (c.value * STEPS as f64).round() as usize == n)
    };
    if k == 0 {
        return Some((i, place(0), None));
    }
    let (filters, _) = filters(s);
    let filter = *filters.get((k - 1) / STEPS)?;
    Some((i, place((k - 1) % STEPS + 1), (filters.len() > 1).then_some(filter)))
}
