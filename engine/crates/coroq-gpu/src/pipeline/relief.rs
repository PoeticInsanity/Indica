// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use coroq_shader::emit::TITLE_STEPS;

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_SURFACE_RELIEF";
const NAMES: [&str; 4] = ["low", "medium", "high", "ultra"];
const TITLE: usize = 1;

const STEPS: [[[f32; 3]; 3]; NAMES.len()] = [
    [[4.0, -3.0, 8.0], [4.0, -3.0, 8.0], [8.0, -7.0, 14.0]],
    TITLE_STEPS,
    [[12.0, -11.0, 23.0], [12.0, -11.0, 24.0], [22.0, -21.0, 35.0]],
    [[16.0, -15.0, 30.0], [16.0, -15.0, 32.0], [30.0, -29.0, 35.0]],
];

static LEVEL: AtomicUsize = AtomicUsize::new(TITLE);
static DRAWS: AtomicU64 = AtomicU64::new(0);

pub fn choose(level: Option<usize>) {
    let level = level.map_or(TITLE, |level| level.min(STEPS.len() - 1));
    if LEVEL.swap(level, Relaxed) != level {
        tracing::info!("relief of the surfaces: {}, from the next draw on ({SWITCH}=0: always as the title has it)", NAMES[level]);
    }
}

fn step(level: usize, dword: u32) -> u32 {
    let steps = STEPS[level].as_flattened();
    steps[dword as usize % steps.len()].to_bits()
}

pub(crate) fn word(dword: u32) -> u32 {
    let level = LEVEL.load(Relaxed);
    if level != TITLE && dword.is_multiple_of(3) {
        DRAWS.fetch_add(1, Relaxed);
    }
    step(level, dword)
}

pub(crate) fn report() {
    let draws = DRAWS.swap(0, Relaxed);
    let level = LEVEL.load(Relaxed);
    if level != TITLE || draws != 0 {
        tracing::info!("relief of the surfaces: {}, {draws} draws with it since the last line", NAMES[level]);
    }
}
