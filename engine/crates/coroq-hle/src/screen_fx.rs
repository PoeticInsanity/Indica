// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fx {
    FilmGrain,
    LensFlares,
}

impl Fx {
    pub const ALL: [Fx; 2] = [Fx::FilmGrain, Fx::LensFlares];

    pub const fn key(self) -> &'static str {
        match self {
            Fx::FilmGrain => "film_grain",
            Fx::LensFlares => "lens_flares",
        }
    }

    pub const fn switch_name(self) -> &'static str {
        match self {
            Fx::FilmGrain => "COROQ_FILM_GRAIN",
            Fx::LensFlares => "COROQ_LENS_FLARES",
        }
    }
}

static OFF: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
static HOOKED: AtomicBool = AtomicBool::new(false);

pub fn set_hooked() {
    HOOKED.store(true, Ordering::Release);
}

pub fn hooked() -> bool {
    HOOKED.load(Ordering::Acquire)
}

pub fn set(fx: Fx, off: bool) {
    if OFF[fx as usize].swap(off, Ordering::AcqRel) != off {
        tracing::info!(effect = fx.key(), off, "screen effects: the title's post-processing value");
    }
}

pub fn is_off(fx: Fx) -> bool {
    OFF[fx as usize].load(Ordering::Acquire)
}

pub fn any_off() -> bool {
    Fx::ALL.into_iter().any(is_off)
}
