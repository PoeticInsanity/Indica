// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::FourCC;
use coroq_shader::emit::{rules_for, was};

use super::super::feed_context;
use super::*;
use crate::pipeline::amd::pictures::{container, part};

const EXTRAS: [(Option<u32>, bool); 4] = [(None, false), (Some(900), false), (None, true), (Some(900), true)];

fn mesh_program(threads: u8) -> Vec<u8> {
    const TRIANGLES: u8 = 2;
    const ABSENT: u64 = 0xDEAD_BEEF_DEAD_BEEF;
    const END_OF_PROGRAM: u32 = 0xBF81_0000;
    const RECORD: usize = 0x68;
    const INFO: usize = RECORD + 0x54 + 0x448;
    const CODE: usize = INFO + 8;
    let mut payload = vec![0u8; CODE + 4];
    let mut put = |at: usize, bytes: &[u8]| payload[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, &6u64.to_le_bytes());
    for slot in [0x08, 0x10, 0x18, 0x20, 0x28, 0x30, 0x60] {
        put(slot, &ABSENT.to_le_bytes());
    }
    put(0x48, &(RECORD as u64).to_le_bytes());
    put(RECORD, &(CODE as u64).to_le_bytes());
    put(RECORD + 8, &4u64.to_le_bytes());
    put(INFO, &[threads, 0, threads, 0, threads, 0, 0, TRIANGLES]);
    put(CODE, &END_OF_PROGRAM.to_le_bytes());
    let programs = [&b"FSSM"[..], &0x101u32.to_le_bytes(), &(payload.len() as u64).to_le_bytes(), &payload].concat();
    let mut room = vec![0u8; zlib_rs::compress_bound(programs.len())];
    let (packed, done) = zlib_rs::compress_slice(&mut room, &programs, zlib_rs::DeflateConfig::new(6));
    assert_eq!(done, zlib_rs::ReturnCode::Ok);
    let sizes = [packed.len() as u64, programs.len() as u64].map(u64::to_le_bytes).concat();
    let native = [&b"XBCH"[..], &3u32.to_le_bytes(), &sizes, packed].concat();
    let table = [1, 0x24, 0x0d, 0x30, native.len() as u32].map(u32::to_le_bytes).concat();
    let code = [&[0; 0x18][..], b"XDAT", &table, &native].concat();
    container([(FourCC::DXIL, code), (FourCC::OSG1, part(&[]))])
}

fn keys(lanes: u32, threads: u8) -> [[[u8; 32]; 2]; 4] {
    let program = mesh_program(threads);
    let key = || {
        let mut prepared = blake3::Hasher::new();
        feed_context(&mut prepared);
        [rules_for(&program), *prepared.finalize().as_bytes()]
    };
    probe::with_waves(lanes, || EXTRAS.map(|(least, levels)| probe::keeping(least, || probe::with_levels(levels, key))))
}

#[test]
fn what_a_folded_mesh_program_does_besides_is_in_its_key_and_in_the_one_of_the_preparation() {
    let folded = keys(32, 128);
    for (n, [rules, prepared]) in folded.iter().enumerate() {
        for (other, [its_rules, its_prepared]) in folded.iter().enumerate().skip(n + 1) {
            assert_ne!(rules, its_rules, "{:?} and {:?} share a program", EXTRAS[n], EXTRAS[other]);
            assert_ne!(prepared, its_prepared, "{:?} and {:?} share a preparation", EXTRAS[n], EXTRAS[other]);
        }
    }
    for (what, same) in [
        ("a program kept as it was", was::as_it_was(|| keys(32, 128))),
        ("a program for waves of 64 lanes", keys(64, 128)),
        ("a group that is one wave already", keys(32, 32).map(|[rules, _]| [rules; 2])),
    ] {
        assert_eq!(same, [same[0]; 4], "{what} takes none of them");
    }
}
