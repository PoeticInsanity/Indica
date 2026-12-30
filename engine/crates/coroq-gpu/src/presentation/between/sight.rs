// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Lens {
    pub(crate) scale: [f64; 2],
    pub(crate) off: [f64; 2],
    pub(crate) depth: [f64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Way {
    pub(crate) turned: [[f64; 3]; 3],
    pub(crate) moved: [f64; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sight {
    pub(crate) lens: Lens,
    pub(crate) to_title: Way,
    pub(crate) to_former: Way,
    pub(crate) title_scale: [f64; 2],
    pub(crate) former_scale: [f64; 2],
    pub(crate) axes: [[f64; 3]; 3],
}
