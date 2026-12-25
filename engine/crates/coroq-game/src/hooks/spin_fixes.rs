// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::GuestFunction;

#[derive(Debug, Clone, Copy)]
pub struct SpinFixes {
    pub critical_lock: GuestFunction,
    pub critical_lock_next: &'static [u8],
    pub critical_slow_wait: usize,
    pub get_current_tid: usize,
    pub tls_tid_at: usize,
    pub mpmc_pop: GuestFunction,
    pub frameheap_alloc: GuestFunction,
    pub frameheap_align_table: usize,
    pub frameheap_bias: usize,
    pub frameheap_base: usize,
    pub frameheap_buffers: usize,
    pub frameheap_buffer_stride: usize,
    pub frameheap_state: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct JobWaits {
    pub wake: GuestFunction,
    pub sleep_rva: usize,
    pub sleep: &'static [u8],
    pub event_wait: usize,
    pub run_rva: usize,
    pub run: &'static [u8],
    pub steps: &'static [JobStep],
    pub system_step: usize,
    pub loop_piece: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct JobStep {
    pub rva: usize,
    pub arguments: &'static [u8],
    pub call: &'static [u8],
}

pub(super) const SPIN_FIXES: SpinFixes = SpinFixes {
    critical_lock: GuestFunction {
        rva: 0x4B40,
        entry: &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28],
        rip_relative: &[],
    },
    critical_lock_next: &[0x8B, 0x69, 0x1C, 0x48, 0x8B, 0x19],
    critical_slow_wait: 0xA7_C330,
    get_current_tid: 0x10D_65A0,
    tls_tid_at: 0x1454,
    mpmc_pop: GuestFunction {
        rva: 0x4D9_DA60,
        entry: &[0x8B, 0x41, 0x04, 0x41, 0x89, 0xC0, 0x89, 0xC2],
        rip_relative: &[],
    },
    frameheap_alloc: GuestFunction {
        rva: 0x3_1E30,
        entry: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38],
        rip_relative: &[],
    },
    frameheap_align_table: 0x620_85C0,
    frameheap_bias: 0x77A_E2A0,
    frameheap_base: 0x77A_E310,
    frameheap_buffers: 0x77A_E1D0,
    frameheap_buffer_stride: 0x18,
    frameheap_state: 0x77A_E340,
};

pub(super) const JOB_WAITS: JobWaits = JobWaits {
    wake: GuestFunction {
        rva: 0x4DA_4240,
        entry: &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x71, 0x14, 0x48, 0x85, 0xF6],
        rip_relative: &[],
    },
    sleep_rva: 0x221_C3B9,
    sleep: &[0x48, 0x8B, 0x4E, 0x18, 0xE8, 0x0E, 0xC1, 0xF5, 0xFD],
    event_wait: 0x17_84D0,
    run_rva: 0x221_C297,
    run: &[0x48, 0x89, 0xD9, 0xFF, 0x13],
    steps: &[
        JobStep {
            rva: 0x6_3E6A,
            arguments: &[0x48, 0x8D, 0x4B, 0x0F, 0x48, 0x89, 0xDA, 0x48, 0x83, 0xE1, 0xF0],
            call: &[0xFF, 0x53, 0x50],
        },
        JobStep {
            rva: 0x257_0350,
            arguments: &[0x48, 0x8D, 0x4E, 0x0F, 0x48, 0x89, 0xFA, 0x48, 0x83, 0xE1, 0xF0],
            call: &[0xFF, 0x56, 0x30],
        },
        JobStep { rva: 0x256_FB75, arguments: LOOP_ARGUMENTS, call: LOOP_CALL },
        JobStep { rva: 0x256_FBD1, arguments: LOOP_ARGUMENTS, call: LOOP_CALL },
    ],
    system_step: 1,
    loop_piece: 0x512_9810,
};

const LOOP_ARGUMENTS: &[u8] = &[0x48, 0x8D, 0x4E, 0x2F, 0x48, 0x83, 0xE1, 0xF0];
const LOOP_CALL: &[u8] = &[0xFF, 0x96, 0xB0, 0x00, 0x00, 0x00];
