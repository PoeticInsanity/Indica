// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{CallSite, GuestFunction};

#[derive(Debug, Clone, Copy)]
pub struct LateSticks {
    pub dead_zone: GuestFunction,
    pub taken: [CallSite; 2],
    pub looks: [(CallSite, GuestFunction); 2],
    pub first_source: u32,
}

const LOOK: &[u8] = &[
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x50, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x40,
];

pub(super) const SITES: LateSticks = LateSticks {
    dead_zone: GuestFunction {
        rva: 0x1F_ED50,
        entry: &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0xC5, 0xFA, 0x10, 0x44, 0x24, 0x70],
        rip_relative: &[],
    },
    taken: [
        CallSite { rva: 0x1F_ECFF, bytes: [0xE8, 0x4C, 0x00, 0x00, 0x00] },
        CallSite { rva: 0x20C_D31F, bytes: [0xE8, 0x2C, 0x1A, 0x13, 0xFE] },
    ],
    looks: [
        (
            CallSite { rva: 0x98_A711, bytes: [0xE8, 0x2A, 0x04, 0x00, 0x00] },
            GuestFunction { rva: 0x98_AB40, entry: LOOK, rip_relative: &[] },
        ),
        (
            CallSite { rva: 0x423_2CE1, bytes: [0xE8, 0x1A, 0x02, 0x00, 0x00] },
            GuestFunction { rva: 0x423_2F00, entry: LOOK, rip_relative: &[] },
        ),
    ],
    first_source: 0x3010,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_call_goes_to_the_function_it_is_said_to_call() {
        let aim = |site: &CallSite| {
            let [0xE8, distance @ ..] = site.bytes else { panic!("not a call: {site:x?}") };
            (site.rva + 5).wrapping_add_signed(i32::from_le_bytes(distance) as isize)
        };
        assert_eq!(SITES.taken.each_ref().map(aim), [SITES.dead_zone.rva; 2]);
        for (site, look) in &SITES.looks {
            assert_eq!(aim(site), look.rva);
        }
    }
}
