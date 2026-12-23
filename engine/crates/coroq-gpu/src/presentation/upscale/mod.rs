// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod ahead;
pub(crate) mod change;
mod continuity;
pub mod dlss;
#[cfg(any(feature = "diagnostics", test))]
mod counts;
pub mod ffx;
pub(crate) mod first_picture;
pub mod fsr;
#[cfg(test)]
pub(crate) mod ngx_for_test;
pub(crate) mod ngx_lock;
pub(crate) mod ngx_memory;
pub mod nr;
pub(crate) mod raw_shadows;
pub(crate) mod recovery;
pub mod refusal;
pub mod regeneration;
pub mod reset;
pub mod rr;
#[cfg(test)]
mod scene;
mod settle;
pub mod sharpen;
pub mod spatial;
pub mod xess;

pub(crate) fn makes_features() -> bool {
    dlss::making() || xess::making() || fsr::makes_fsr4_ready()
}

pub fn stop_making(limit: std::time::Duration) -> (u64, u64) {
    ngx_lock::close(limit)
}
