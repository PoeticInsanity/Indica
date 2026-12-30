// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{FieldRead, GuestCall, GuestFunction};
use crate::weather::Pin;

#[derive(Debug, Clone, Copy)]
pub struct PadSpeaker {
    pub group: SpeakerGroup,
    pub route: SpeakerRoute,
    pub lines: SpeakerLines,
    pub taps: SpeakerTaps,
    pub pins: &'static [Pin],
    pub reads: &'static [FieldRead],
}

#[derive(Debug, Clone, Copy)]
pub struct SpeakerGroup {
    pub call: GuestCall,
    pub next: GuestFunction,
    pub make: GuestFunction,
    pub keep: GuestFunction,
    pub room_at: usize,
    pub most_made: u32,
    pub still_to_make: u32,
    pub kept_list_at: usize,
    pub kept_at: usize,
}

impl SpeakerGroup {
    pub const fn most_kept(&self) -> u32 {
        ((self.kept_at - self.kept_list_at) / size_of::<usize>()) as u32
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SpeakerRoute {
    pub call: GuestCall,
    pub route: GuestFunction,
    pub send: GuestFunction,
    pub own_at: usize,
    pub gain_at: usize,
    pub flags_at: usize,
    pub scaled: u8,
    pub scale_at: usize,
    pub sends_at: usize,
    pub rows_at: usize,
    pub most_sends: u32,
    pub pad: u8,
    pub instead_of_pad: u32,
    pub headset: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct SpeakerLines {
    pub call: GuestCall,
    pub give: GuestFunction,
    pub owner_at: usize,
    pub route_at: usize,
    pub by_phone: &'static [u32],
    pub buses: usize,
    pub list_at: usize,
    pub count_at: usize,
    pub bus_size: usize,
    pub bus_group_at: usize,
    pub bus_used_at: usize,
    pub bus_owner_at: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct SpeakerTaps {
    pub scanner: usize,
    pub frame_at: usize,
    pub domain_at: usize,
    pub settles_at: usize,
}

const SCANNER: usize = 0xAA3_6930;
const BUSES: usize = 0xAA3_68E8;

pub(super) const SITES: PadSpeaker = PadSpeaker {
    group: SpeakerGroup {
        call: GuestCall { rva: 0x1D2_DD9D, bytes: [0xE8, 0x2E, 0x52, 0xF8, 0x03] },
        next: GuestFunction {
            rva: 0x5CB_2FD0,
            entry: &[
                0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x48, 0x8B, 0x0D, 0xAB, 0x10, 0xC7, 0x04, 0x48, 0x8D, 0x15, 0x3D, 0x98,
                0xAC, 0x00, 0x41, 0xB8, 0x02, 0x00, 0x00, 0x00, 0x41, 0xB1, 0x01,
            ],
            rip_relative: &[],
        },
        make: GuestFunction {
            rva: 0x180_E380,
            entry: &[
                0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38, 0x44, 0x89, 0xC7, 0x44, 0x8B, 0x41,
                0x14, 0x48, 0x89, 0xD6, 0x48, 0x8B, 0x51, 0x18,
            ],
            rip_relative: &[],
        },
        keep: GuestFunction {
            rva: 0x58F_BAA0,
            entry: &[
                0x48, 0x63, 0x81, 0xD0, 0x12, 0x00, 0x00, 0x44, 0x8D, 0x40, 0x01, 0x44, 0x89, 0x81, 0xD0, 0x12, 0x00, 0x00,
                0x48, 0x89, 0x94, 0xC1, 0x40, 0x12, 0x00, 0x00, 0xC6, 0x81, 0x58, 0x15, 0x00, 0x00, 0x01, 0xC3,
            ],
            rip_relative: &[],
        },
        room_at: 0x10,
        most_made: 132,
        still_to_make: 2,
        kept_list_at: 0x1240,
        kept_at: 0x12D0,
    },
    route: SpeakerRoute {
        call: GuestCall { rva: 0x4DE_67FD, bytes: [0xE8, 0x1E, 0x02, 0x00, 0x00] },
        route: GuestFunction {
            rva: 0x4DE_6A20,
            entry: &[
                0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x38, 0x01, 0x00,
                0x00,
            ],
            rip_relative: &[],
        },
        send: GuestFunction {
            rva: 0x4DE_7800,
            entry: &[0x48, 0x83, 0xEC, 0x48, 0x83, 0xF9, 0xFF, 0x74, 0x43, 0xC5, 0xF8, 0x57, 0xC0, 0x44, 0x89, 0xC8],
            rip_relative: &[],
        },
        own_at: 0x52E,
        gain_at: 0x124,
        flags_at: 0x5CC,
        scaled: 0x20,
        scale_at: 0x3D0,
        sends_at: 0x4,
        rows_at: 0x54,
        most_sends: 15,
        pad: 6,
        instead_of_pad: 2,
        headset: 0x5A,
    },
    lines: SpeakerLines {
        call: GuestCall { rva: 0x2A9_C171, bytes: [0xE8, 0x6A, 0x01, 0x00, 0x00] },
        give: GuestFunction {
            rva: 0x2A9_C2E0,
            entry: &[
                0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xD0, 0x00, 0x00, 0x00, 0x48, 0x89, 0xCB, 0x48,
                0x8D, 0xB1, 0x68, 0x0F, 0x00, 0x00,
            ],
            rip_relative: &[],
        },
        owner_at: 0xA30,
        route_at: 0xA90,
        by_phone: &[0x8_77B9, 0x8_5456],
        buses: BUSES,
        list_at: 0x20,
        count_at: 0x28,
        bus_size: 0x28,
        bus_group_at: 0,
        bus_used_at: 0x1E,
        bus_owner_at: 0x20,
    },
    taps: SpeakerTaps { scanner: SCANNER, frame_at: 0x1548, domain_at: 0x7FC, settles_at: 0x800 },
    pins: &[
        Pin { rva: 0x5CB_288F, bytes: &[0x66, 0x89, 0x05, 0x9A, 0x40, 0xD8, 0x04], disp_at: 3, names: SCANNER },
        Pin { rva: 0x2A9_C374, bytes: &[0x48, 0x8D, 0x0D, 0x6D, 0xA5, 0xF9, 0x07], disp_at: 3, names: BUSES },
    ],
    reads: &[
        FieldRead { rva: 0x43A_645B, bytes: &[0x81, 0x79, 0x10, 0x83, 0x00, 0x00, 0x00], at: 0x10 },
        FieldRead { rva: 0x6D_9128, bytes: &[0xFF, 0x86, 0x48, 0x15, 0x00, 0x00], at: 0x1548 },
        FieldRead { rva: 0x4E5_9B4A, bytes: &[0x8B, 0x96, 0xFC, 0x07, 0x00, 0x00], at: 0x7FC },
        FieldRead { rva: 0x4E5_9B0A, bytes: &[0x80, 0xBE, 0x00, 0x08, 0x00, 0x00, 0x00], at: 0x800 },
        FieldRead { rva: 0x4DE_6766, bytes: &[0x0F, 0xBE, 0xBE, 0x2E, 0x05, 0x00, 0x00], at: 0x52E },
        FieldRead { rva: 0x4DE_6F3C, bytes: &[0xC4, 0xC1, 0x4A, 0x59, 0x8C, 0x24, 0x24, 0x01, 0x00, 0x00], at: 0x124 },
        FieldRead { rva: 0x4DE_6F46, bytes: &[0xF6, 0x83, 0xCC, 0x05, 0x00, 0x00, 0x20], at: 0x5CC },
        FieldRead { rva: 0x4DE_6F4F, bytes: &[0xC5, 0xF2, 0x59, 0x8B, 0xD0, 0x03, 0x00, 0x00], at: 0x3D0 },
        FieldRead { rva: 0x4DE_7854, bytes: &[0x41, 0x8B, 0x40, 0x04], at: 0x4 },
        FieldRead { rva: 0x4DE_7864, bytes: &[0x41, 0x8B, 0x40, 0x54], at: 0x54 },
        FieldRead { rva: 0x2A9_C36E, bytes: &[0x8B, 0x93, 0x30, 0x0A, 0x00, 0x00], at: 0xA30 },
        FieldRead { rva: 0xC2_4FBE, bytes: &[0x48, 0x8D, 0xBE, 0x90, 0x0A, 0x00, 0x00], at: 0xA90 },
        FieldRead { rva: 0x84_0AB9, bytes: &[0x48, 0x8B, 0x71, 0x20], at: 0x20 },
        FieldRead { rva: 0x84_0AB0, bytes: &[0x0F, 0xB7, 0x41, 0x28], at: 0x28 },
        FieldRead { rva: 0x84_0AD1, bytes: &[0x48, 0x83, 0xC6, 0x28], at: 0x28 },
        FieldRead { rva: 0x84_0ABD, bytes: &[0x80, 0x7E, 0x1E, 0x01], at: 0x1E },
        FieldRead { rva: 0x84_0AC3, bytes: &[0x39, 0x5E, 0x20], at: 0x20 },
    ],
};

const _: () = assert!(SITES.group.most_kept() == 18);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_recorded_names_what_it_is_recorded_for() {
        let PadSpeaker { group, route, lines, taps, pins, reads } = SITES;
        for pin in pins {
            assert_eq!(pin.resolves(), Some(pin.names), "title+{:#x}", pin.rva);
        }
        for place in [taps.scanner, lines.buses] {
            assert!(pins.iter().any(|pin| pin.names == place), "title+{place:#x} is named nowhere");
        }
        for read in reads {
            let width = if read.at < 0x80 { 1 } else { 4 };
            let named = read.bytes.windows(width).any(|at| *at == read.at.to_le_bytes()[..width]);
            assert!(named, "title+{:#x}", read.rva);
        }
        let fields = [
            group.room_at,
            route.own_at,
            route.gain_at,
            route.flags_at,
            route.scale_at,
            route.sends_at,
            route.rows_at,
            lines.owner_at,
            lines.route_at,
            lines.list_at,
            lines.count_at,
            lines.bus_size,
            lines.bus_used_at,
            lines.bus_owner_at,
            taps.frame_at,
            taps.domain_at,
            taps.settles_at,
        ];
        for at in fields {
            assert!(reads.iter().any(|read| read.at == at), "{at:#x} is read nowhere");
        }
        for at in [group.kept_at, group.kept_list_at] {
            assert!(group.keep.entry.windows(4).any(|disp| *disp == at.to_le_bytes()[..4]), "{at:#x}");
        }
    }

    #[test]
    fn each_call_goes_to_the_function_it_is_said_to_call() {
        let PadSpeaker { group, route, lines, .. } = SITES;
        for (call, function) in [(group.call, group.next), (route.call, route.route), (lines.call, lines.give)] {
            let [0xE8, distance @ ..] = call.bytes else { panic!("not a call: {call:x?}") };
            assert_eq!((call.rva + 5).wrapping_add_signed(i32::from_le_bytes(distance) as isize), function.rva);
        }
    }
}
