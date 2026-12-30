// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::host::{middle, present_queue};
use crate::presentation::{display, framegen, framewarp};

pub(super) fn told() -> String {
    let output = display::title_output().map_or_else(|| "the title's own size".to_owned(), |[width, height]| format!("{width}x{height}"));
    format!(
        "output: {output}; frame generation: {}; Frame Warp: {}; the image in the middle: {}; the present queue: {}",
        framegen::stood(),
        framewarp::stood(),
        middle::stood(),
        present_queue::stood()
    )
}

#[cfg(test)]
mod tests;
