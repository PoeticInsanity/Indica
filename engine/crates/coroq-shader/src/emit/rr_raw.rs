// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::by_hash::Feed;

pub const OPAQUE: u64 = 0xfd83_93c7_f4e0_e3da;
pub const WATER: u64 = 0x0494_59e0_c78e_0d50;
pub const WATER_SCREEN: u64 = 0x1127_6d0c_8bbe_180a;
pub const CULL: u64 = 0x03e3_e267_83a5_799b;
pub const RR_RAW: [u64; 4] = [OPAQUE, WATER, WATER_SCREEN, CULL];

const TAG: u64 = 0x5252_5f52_4157_0001;
const EVERY_RAY: u32 = 0x444;

pub fn rr_raw(hash: u64) -> bool {
    RR_RAW.contains(&hash)
}

thread_local! {
    static SCOPE: Cell<bool> = const { Cell::new(false) };
}

struct Restore(bool);

impl Drop for Restore {
    fn drop(&mut self) {
        SCOPE.set(self.0);
    }
}

pub fn with_rr_raw<R>(f: impl FnOnce() -> R) -> R {
    let _restore = Restore(SCOPE.replace(true));
    f()
}

pub(super) fn scoped(hash: u64) -> bool {
    SCOPE.get() && rr_raw(hash)
}

pub(super) fn feed(hash: u64, f: &mut Feed) -> bool {
    if !scoped(hash) {
        return false;
    }
    f.u64(TAG);
    if hash == CULL {
        f.u32(EVERY_RAY);
    }
    true
}

#[derive(Clone, Copy)]
pub(super) struct Prepass {
    pub(super) frame: (usize, u8),
    pub(super) constants: usize,
    pub(super) table: usize,
    pub(super) bytes: [usize; 2],
}

pub(super) fn prepass(hash: u64) -> Option<Prepass> {
    Some(match hash {
        OPAQUE => Prepass { frame: (0x19dc, 56), constants: 0x1960, table: 0x1aac, bytes: [0x1abc, 0x1ab8] },
        WATER => Prepass { frame: (0x654, 4), constants: 0x5c8, table: 0x6dc, bytes: [0x6e8, 0x6ec] },
        WATER_SCREEN => Prepass { frame: (0x7b0, 26), constants: 0x74c, table: 0x80c, bytes: [0x818, 0x81c] },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{CULL, OPAQUE, RR_RAW, SCOPE, WATER, WATER_SCREEN, prepass, rr_raw, scoped, with_rr_raw};

    #[test]
    fn the_raw_programs_are_edited_only_when_asked() {
        for hash in RR_RAW {
            assert!(rr_raw(hash) && !scoped(hash), "{hash:016x}");
            assert!(with_rr_raw(|| scoped(hash)) && !with_rr_raw(|| scoped(hash ^ 1)), "{hash:016x}");
        }
        assert!(!SCOPE.get());
    }

    #[test]
    fn the_scope_ends_with_a_failure_too() {
        with_rr_raw(|| {
            assert!(std::panic::catch_unwind(|| with_rr_raw(|| panic!("a translation that fails"))).is_err());
            assert!(scoped(CULL));
        });
        assert!(!scoped(CULL));
    }

    #[test]
    fn only_the_prepasses_draw_their_rays_anew() {
        assert!([OPAQUE, WATER, WATER_SCREEN].into_iter().all(|hash| prepass(hash).is_some()));
        assert!(prepass(CULL).is_none());
    }
}
