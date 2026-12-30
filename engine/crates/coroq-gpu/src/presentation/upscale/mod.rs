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
pub mod int8;
pub(crate) mod middle_motion;
#[cfg(test)]
pub(crate) mod ngx_for_test;
pub(crate) mod ngx_lock;
pub(crate) mod ngx_memory;
pub mod nr;
mod own_texture;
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

use std::sync::{Mutex, MutexGuard, TryLockError};

pub(in crate::presentation) use ahead::goes_on_in_play;
#[cfg(test)]
pub(crate) use continuity::clock_stopped_for_test;

fn lock_if_free<T>(mutex: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match mutex.try_lock() {
        Ok(free) => Some(free),
        Err(TryLockError::Poisoned(free)) => Some(free.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

pub(crate) fn makes_features() -> bool {
    dlss::making() || xess::making() || fsr::makes_fsr4_ready()
}

pub fn stop_making(limit: std::time::Duration) -> (u64, u64) {
    ngx_lock::close(limit)
}
