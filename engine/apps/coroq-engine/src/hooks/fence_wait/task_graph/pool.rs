use super::Mode;
use std::sync::atomic::{AtomicU32, Ordering};

pub(super) const STRIDE: usize = 0x40;
const RING_BYTES: usize = 0x6008;
const CAPACITY: u32 = 2048;
const POOLS: usize = 4;
const MOST_WORKERS: u32 = 64;
const LINK: usize = 0x28;

#[derive(Default, Clone, Copy)]
pub(super) struct Pool {
    workers: u32,
    busy: u32,
    ready: u32,
}

#[derive(Default)]
pub(super) struct Sample {
    pub queued: bool,
    pub stranded: bool,
    pub asked: u32,
    pub additional: u32,
}

impl Pool {
    fn stranded(self) -> bool {
        self.ready != 0 && self.busy < self.workers
    }

    fn excess(self) -> u32 {
        (self.busy + self.ready).saturating_sub(self.workers)
    }

    fn target(self, mode: Mode, spill: u32) -> u32 {
        match mode {
            Mode::Report => 0,
            Mode::Demand => (self.busy + self.ready.max(spill)).min(self.workers),
            Mode::All => self.workers,
        }
    }
}

pub(super) fn review(
    mode: Mode,
    spill: bool,
    unfinished: impl Fn() -> bool,
    read: impl Fn(usize, bool, Option<u32>) -> Pool,
    link: impl Fn() -> Option<usize>,
    mut signal: impl FnMut(usize, u32),
) -> Sample {
    if !unfinished() {
        return Sample::default();
    }
    let all = mode == Mode::All;
    let spills = spill && mode == Mode::Demand;
    let first = read(0, all, Some(if spills { MOST_WORKERS } else { 0 }));
    let over = first.excess();
    let linked = if spills && over != 0 { link() } else { None };
    let spill_to = |index: usize| if linked == Some(index) { over } else { 0 };
    let second = read(1, all || spill_to(1) != 0, Some(0));
    let pools = [first, second];
    let mut sample = Sample {
        queued: pools.iter().any(|pool| pool.ready > 0),
        stranded: pools.iter().any(|pool| pool.stranded()),
        ..Sample::default()
    };
    if mode == Mode::Report {
        return sample;
    }
    let mut wake = |index: usize, pool: Pool, target: u32, sample: &mut Sample| {
        if target > pool.busy && unfinished() {
            signal(index, target);
            sample.asked += target;
            sample.additional += target - pool.busy;
        }
    };
    for (index, pool) in pools.into_iter().enumerate() {
        let extra = spill_to(index);
        if sample.stranded || extra != 0 {
            wake(index, pool, pool.target(mode, extra), &mut sample);
        }
    }
    if let Some(index) = linked.filter(|&index| index >= 2) {
        let pool = read(index, true, None);
        wake(index, pool, pool.target(mode, over), &mut sample);
    }
    sample
}

pub(super) unsafe fn linked(base: usize) -> Option<usize> {
    let link = unsafe { ((base + LINK) as *const usize).read_volatile() };
    (link != 0)
        .then(|| (1..POOLS).find(|&index| base + index * STRIDE == link))
        .flatten()
}

pub(super) unsafe fn snapshot(base: usize, index: usize, busy_wanted: bool, beyond: Option<u32>) -> Pool {
    let descriptor = base + index * STRIDE;
    let word = |at: usize| unsafe { AtomicU32::from_ptr(at as *mut u32) }.load(Ordering::Acquire);
    let pointer = |at: usize| unsafe { (at as *const usize).read_volatile() };
    let workers = word(descriptor + 0x14);
    let last = word(descriptor + 0x18);
    let flags = pointer(descriptor);
    let queues = pointer(descriptor + 8);
    if word(descriptor + 0x20) != 1
        || word(descriptor + 0x10) != index as u32
        || !(1..=MOST_WORKERS).contains(&workers)
        || last > 6
        || flags == 0
        || queues == 0
        || (flags | queues) & 3 != 0
    {
        return Pool::default();
    }
    let mut ready = 0;
    if let Some(beyond) = beyond {
        let limit = workers + beyond.min(MOST_WORKERS);
        for level in 0..=last as usize {
            let queue = queues + level * RING_BYTES;
            let head = word(queue + 4);
            let count = word(queue).wrapping_sub(head);
            if count > CAPACITY {
                continue;
            }
            for offset in 0..count.min(limit - ready) {
                let ticket = head.wrapping_add(offset);
                let slot = (ticket % CAPACITY) as usize;
                if word(queue + 8 + slot * 4) != ticket.wrapping_add(1) {
                    break;
                }
                ready += 1;
            }
            if ready == limit {
                break;
            }
        }
    }
    let mut busy = 0;
    if busy_wanted || ready != 0 {
        for worker in 0..workers as usize {
            match word(flags + worker * 0x40 + 0x10) {
                0 => (),
                1 => busy += 1,
                _ => return Pool::default(),
            }
        }
    }
    Pool {
        workers,
        busy,
        ready,
    }
}
