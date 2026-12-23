// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

use super::gates::Memory;
use super::said::{list, or_unread};

const FRAME: usize = 0xA94_37AC;
const ASKS: usize = 0x98D_26A0;
const JOB_LISTS: [usize; 3] = [0x9C3_D808, 0x9C3_D818, 0x9C3_D828];
const JOBS: usize = 64;
const RECORDS_USED: usize = 0x9C3_E118;
const RECORDS_MOST: usize = 0x9C3_E11C;
const SENT: usize = 0x9C3_E0A8;
const DONE: usize = 0x9C3_E0A0;
const ON_THEIR_WAY: usize = 0x9C3_E0C0;
const JOB_MOST: usize = 0x9C3_E1C0;
const POOL_USED: usize = 0x98D_26D8;
const POOL_BUDGET: usize = 0x9C3_E060;
const POOL_STARVED: usize = 0x98D_26D0;

const LOADER: usize = 0x7BC_7F80;
const LOADER_REQUESTS: u32 = 0x800;
const LOADER_FREE: usize = 0x11_E308;
const LOADER_ASKED: usize = 0x11_E330;
const LOADER_QUEUES: [usize; 2] = [0x12_2354, 0x12_4364];

pub(super) struct Flow<'a, M> {
    pub(super) memory: &'a M,
    pub(super) base: usize,
}

impl<M: Memory> Flow<'_, M> {
    fn at(&self, rva: usize) -> usize {
        self.base + rva
    }

    fn asks(&self) -> Option<(u32, u32)> {
        let pool = self.memory.object(self.at(ASKS))?;
        Some((self.memory.u32(pool + 0x10)?, self.memory.u32(pool + 0xC)?))
    }

    fn jobs_in(&self, rva: usize) -> Option<usize> {
        let mut job = self.memory.u64(self.at(rva))? as usize;
        let mut count = 0;
        while job != 0 && count < JOBS {
            count += 1;
            job = self.memory.u64(job)? as usize;
        }
        Some(count)
    }

    fn ring(&self, at: usize) -> Option<u32> {
        Some(self.memory.u32(at + 8)?.wrapping_sub(self.memory.u32(at + 4)?))
    }

    fn loader(&self) -> Option<[u32; 4]> {
        let loader = self.memory.object(self.at(LOADER))?;
        let free = self.ring(loader + LOADER_FREE)?;
        let [first, second] = LOADER_QUEUES.map(|queue| self.memory.u32(loader + queue));
        Some([LOADER_REQUESTS.wrapping_sub(free), self.ring(loader + LOADER_ASKED)?, first?, second?])
    }

    pub(super) fn job_most(&self) -> Option<[u32; 3]> {
        let [first, reads, blocks] = [0, 4, 8].map(|k| self.memory.u32(self.at(JOB_MOST) + k));
        Some([first?, reads?, blocks?])
    }
}

impl<M: Memory> fmt::Display for Flow<'_, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let m = self.memory;
        let mb = |rva| or_unread(m.u64(self.at(rva)).map(|bytes| bytes >> 20));
        let (asks, asks_most) = self.asks().unzip();
        write!(
            f,
            "frame={} pool_mb={}/{} starved={} mip_asks={}/{} mip_jobs={} mip_batches={} mip_sent={} mip_done={} \
             mip_records={}/{} loader={}",
            or_unread(m.u32(self.at(FRAME))),
            mb(POOL_USED),
            mb(POOL_BUDGET),
            or_unread(m.u8(self.at(POOL_STARVED))),
            or_unread(asks),
            or_unread(asks_most),
            list(JOB_LISTS.map(|rva| or_unread(self.jobs_in(rva)))),
            or_unread(m.u8(self.at(ON_THEIR_WAY))),
            or_unread(m.u64(self.at(SENT))),
            or_unread(m.u64(self.at(DONE))),
            or_unread(m.u32(self.at(RECORDS_USED))),
            or_unread(m.u32(self.at(RECORDS_MOST))),
            or_unread(self.loader().map(|counts| list(counts.map(|count| count.to_string())))),
        )
    }
}

#[cfg(test)]
mod tests;
