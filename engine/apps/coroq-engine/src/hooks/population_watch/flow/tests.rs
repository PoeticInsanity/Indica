// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::fake::{BASE, Fake};
use super::super::super::title_image::assert_aims;
use super::*;

const JOB_ENTRY: usize = 0x98;

fn jobs(title: &mut Fake, list: usize, count: usize) -> usize {
    let first = title.add_object(list, 0x40 * JOB_ENTRY);
    for k in 1..count {
        title.put(first + (k - 1) * JOB_ENTRY, ((first + k * JOB_ENTRY) as u64).to_le_bytes());
    }
    first
}

#[test]
fn the_line_counts_what_is_on_its_way() {
    let mut title = Fake::title();
    title.set(FRAME, 4_321u32.to_le_bytes());
    title.set(POOL_USED, (3_000u64 << 20).to_le_bytes());
    title.set(POOL_BUDGET, (8_192u64 << 20).to_le_bytes());
    let asks = title.add_object(ASKS, 0x38);
    title.put(asks + 0xC, 4_096u32.to_le_bytes());
    title.put(asks + 0x10, 37u32.to_le_bytes());
    jobs(&mut title, JOB_LISTS[1], 5);
    let first = jobs(&mut title, JOB_LISTS[2], 2);
    title.put(first + JOB_ENTRY, (first as u64).to_le_bytes());
    title.set(ON_THEIR_WAY, [6]);
    title.set(SENT, 1_010u64.to_le_bytes());
    title.set(DONE, 1_004u64.to_le_bytes());
    title.set(RECORDS_USED, 9_000u32.to_le_bytes());
    title.set(RECORDS_MOST, 10_000u32.to_le_bytes());
    let loader = title.add_object(LOADER, 0x12_5000);
    title.put(loader + LOADER_FREE + 4, 0xFFFF_FFF0u32.to_le_bytes());
    title.put(loader + LOADER_FREE + 8, 0x0000_07E0u32.to_le_bytes());
    title.put(loader + LOADER_ASKED + 4, 100u32.to_le_bytes());
    title.put(loader + LOADER_ASKED + 8, 103u32.to_le_bytes());
    title.put(loader + LOADER_QUEUES[0], 11u32.to_le_bytes());
    title.put(loader + LOADER_QUEUES[1], 2u32.to_le_bytes());
    assert_eq!(
        Flow { memory: &title, base: BASE }.to_string(),
        "frame=4321 pool_mb=3000/8192 starved=0 mip_asks=37/4096 mip_jobs=0/5/64 mip_batches=6 mip_sent=1010 mip_done=1004 \
         mip_records=9000/10000 loader=16/3/11/2"
    );
    title.free(loader);
    assert!(Flow { memory: &title, base: BASE }.to_string().ends_with(" loader=?"));
}

#[test]
fn every_address_is_one_the_title_reads_itself() {
    assert_aims(&[
        (FRAME, 0x4FD_2323, 0),
        (ASKS, 0x507_4262, 0),
        (JOB_LISTS[0], 0x4FD_22FD, 0),
        (JOB_LISTS[1], 0x4FD_25AD, 0),
        (JOB_LISTS[2], 0x4FD_2412, 0),
        (RECORDS_USED, 0x516_B706, 0),
        (RECORDS_MOST, 0x43C_5127, 0),
        (SENT, 0x4F8_ECFA, 0),
        (DONE, 0x65F7, 0),
        (ON_THEIR_WAY, 0x28C_B8CA, 1),
        (JOB_MOST, 0xF_CF7F, 0),
        (JOB_MOST + 4, 0xF_CF8C, 0),
        (JOB_MOST + 8, 0xF_CF99, 0),
        (POOL_USED, 0x14_C6CE, 0),
        (POOL_BUDGET, 0x14_C6D5, 0),
        (POOL_STARVED, 0x14_C6DD, 1),
        (LOADER, 0x2A8_B22F, 0),
    ]);
}
