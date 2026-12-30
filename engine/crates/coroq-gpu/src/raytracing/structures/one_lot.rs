// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::{BuildPlan, Mirrors, Scratch, uav_barrier};
use crate::device::object::This;
use crate::diag::turns::Turns;
use crate::submission::barriers::structure_chain::{Access, Chain, Join};
use crate::submission::{barriers, list};

const SWITCH: &str = "COROQ_RT_ONE_LOT";
const PAST_GROUPS: &str = "COROQ_RT_ONE_LOT_GROUPS";
const MOST: usize = 96;
const NAME: u64 = 256;
pub(crate) const SIZE: u64 = 8;

static TURNS: Turns = Turns::of(SWITCH);

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let on = wanted(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "host ray tracing: the bottom-level calls that follow each other on a list are {} ({SWITCH}: on by default, 0 off)",
            if on {
                "recorded in one go, their passes first and then their builds side by side, and an image drawn a second time \
                 without its shapes leaves out those from the title's files too"
            } else {
                "recorded one by one, each behind its own barriers"
            }
        );
        on
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn on() -> bool {
    asked() && TURNS.on()
}

pub(crate) fn goes_on_past_groups() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(PAST_GROUPS);
    let on = *ON.get_or_init(|| {
        let on = wanted(std::env::var(PAST_GROUPS).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "host ray tracing: a barrier given in a group, to copy the sizes of the shapes just built, {} ({PAST_GROUPS}: on by \
             default, 0 off)",
            if on { "does not end their lot" } else { "ends their lot" }
        );
        on
    });
    on && TURNS.on()
}

pub(crate) struct Due {
    jobs: Vec<BuildPlan>,
    mirrors: Mirrors,
    memory: Chain,
    calls: u64,
    sizes: Vec<[*mut u8; 2]>,
    waits: bool,
    after_copies: bool,
    past_a_group: bool,
}

fn memory_of(jobs: &[BuildPlan], read: impl Iterator<Item = (u64, u64)>) -> Access {
    let mut access = Access::default();
    for job in jobs {
        access.write(job.dest, NAME);
        if let Some((Scratch::Guest { at, .. }, bytes)) = job.scratch {
            access.write(at, bytes);
        }
        job.posts.iter().for_each(|&size| access.write(size, SIZE));
    }
    read.for_each(|(at, bytes)| access.read(at, bytes));
    access
}

fn read_through(mirrors: &Mirrors) -> impl Iterator<Item = (u64, u64)> {
    mirrors.iter().map(|&(_, at, bytes)| (at, bytes))
}

impl Due {
    fn new(jobs: Vec<BuildPlan>, mirrors: Mirrors) -> Due {
        let memory = Chain::new(false, &memory_of(&jobs, read_through(&mirrors)));
        Due { jobs, mirrors, memory, calls: 1, sizes: Vec::new(), waits: false, after_copies: false, past_a_group: false }
    }

    fn takes(&mut self, jobs: &mut Vec<BuildPlan>, mirrors: &mut Mirrors) -> bool {
        let taken = self.jobs.len() + jobs.len() <= MOST
            && self.memory.join(false, &memory_of(jobs, read_through(mirrors))) == Join::Joined;
        if taken {
            self.jobs.append(jobs);
            self.mirrors.append(mirrors);
            self.calls += 1;
            PAST_A_GROUP.fetch_add(u64::from(std::mem::take(&mut self.past_a_group)), Relaxed);
        }
        taken
    }

    fn builds(&self, dest: u64) -> bool {
        self.jobs.iter().any(|job| job.dest == dest)
    }

    pub(crate) fn then_waits(&mut self) {
        self.waits = true;
    }

    pub(crate) fn then_waits_by_group(&mut self, after_copies: bool) {
        self.waits = true;
        self.past_a_group = true;
        self.after_copies |= after_copies;
    }

    pub(crate) fn then_copies(&mut self, to: *mut u8, size: *mut u8) -> bool {
        self.keeps_copy([to, size], |size| super::size_answered(size))
    }

    fn keeps_copy(&mut self, copy: [*mut u8; 2], answered: impl FnOnce(u64) -> bool) -> bool {
        let size = copy[1] as u64;
        let of_this_lot = self.jobs.iter().any(|job| job.posts.contains(&size));
        if !of_this_lot {
            if !answered(size) {
                return false;
            }
            let mut access = Access::default();
            access.read(size, SIZE);
            self.memory.add(&access);
        }
        self.sizes.push(copy);
        true
    }
}

pub(super) fn before_planning(title_list: This, builds: impl Iterator<Item = (u64, bool)>) {
    if !asked() {
        return;
    }
    let Some(Some(due)) = list::due(title_list) else { return };
    let (mut of_the_top, mut again) = (false, false);
    for (dest, top) in builds {
        of_the_top |= top;
        again |= due.builds(dest);
    }
    if again {
        APART.fetch_add(1, Relaxed);
    }
    if again || of_the_top {
        list::with_nothing_due(title_list);
    }
}

pub(super) fn kept_for_later(
    title_list: This,
    mut jobs: Vec<BuildPlan>,
    mut mirrors: Mirrors,
) -> Option<(Vec<BuildPlan>, Mirrors)> {
    if !on() || jobs.iter().any(|job| job.top) {
        return Some((jobs, mirrors));
    }
    let Some(due) = list::due(title_list) else { return Some((jobs, mirrors)) };
    if due.as_deref_mut().is_some_and(|due| due.takes(&mut jobs, &mut mirrors)) {
        return None;
    }
    if due.is_some() {
        APART.fetch_add(1, Relaxed);
        list::with_nothing_due(title_list);
    }
    let Some(due) = list::due(title_list) else { return Some((jobs, mirrors)) };
    *due = Some(Box::new(Due::new(jobs, mirrors)));
    None
}

pub(crate) fn recorded(title_list: This, due: Due) {
    CALLS.fetch_add(due.calls, Relaxed);
    LOTS.fetch_add(1, Relaxed);
    BUILDS.fetch_add(due.jobs.len() as u64, Relaxed);
    #[cfg(test)]
    let due = tests::in_another_order(due);
    super::record_lot(title_list, due.jobs, due.mirrors, true);
    if due.sizes.is_empty() && !due.waits {
        return;
    }
    let Some(host) = list::host_list(title_list) else { return };
    for [to, size] in due.sizes {
        list::copied(host, to, size, SIZE);
    }
    if due.after_copies {
        barriers::wait(host, barriers::Wait::CopyAfter);
    }
    if due.waits {
        host.list.resource_barriers(&[uav_barrier()]);
    }
}

static CALLS: AtomicU64 = AtomicU64::new(0);
static LOTS: AtomicU64 = AtomicU64::new(0);
static BUILDS: AtomicU64 = AtomicU64::new(0);
static APART: AtomicU64 = AtomicU64::new(0);
static PAST_A_GROUP: AtomicU64 = AtomicU64::new(0);

pub(crate) fn second(frames: f64) {
    const LINE_EVERY: u64 = 5;
    static SECONDS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !asked() {
        return;
    }
    FRAMES.fetch_add(frames as u64, Relaxed);
    if !(SECONDS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        return;
    }
    let frames = FRAMES.swap(0, Relaxed).max(1) as f64;
    let [calls, lots, builds, apart, past] = [&CALLS, &LOTS, &BUILDS, &APART, &PAST_A_GROUP].map(|n| n.swap(0, Relaxed) as f64 / frames);
    tracing::info!(
        target: "coroq_gpu::host",
        "ray tracing shapes in one go, per frame: {calls:.2} bottom-level calls of {builds:.1} builds recorded in {lots:.2} lots, \
         {apart:.2} calls left to the next lot because of their memory or their number ({SWITCH}), {past:.2} lots not begun anew \
         after barriers given in a group ({PAST_GROUPS})"
    );
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const BACKWARDS: &str = "COROQ_TEST_ONE_LOT_BACKWARDS";

    pub(crate) fn counted() -> [u64; 5] {
        [&CALLS, &LOTS, &BUILDS, &APART, &PAST_A_GROUP].map(|n| n.load(Relaxed))
    }

    pub(super) fn in_another_order(mut due: Due) -> Due {
        if std::env::var_os(BACKWARDS).is_some() {
            due.jobs.reverse();
        }
        due
    }

    fn job(dest: u64, scratch: u64) -> BuildPlan {
        let mut job = BuildPlan::new(dest, false, 0, 1);
        job.scratch = Some((Scratch::Guest { at: scratch, gpu: scratch }, 0x1000));
        job.posts = vec![dest + 8];
        job
    }

    #[test]
    fn calls_of_their_own_memory_are_one_lot() {
        let mut due = Due::new(vec![job(0x10_0000, 0x1000), job(0x10_0100, 0x2000)], Vec::new());
        let mut next = vec![job(0x10_0200, 0x3000), BuildPlan::new(0x10_0300, false, 0, 1)];
        assert!(due.takes(&mut next, &mut Vec::new()) && next.is_empty());
        assert_eq!((due.jobs.len(), due.calls), (4, 2));
        assert!(due.builds(0x10_0300) && !due.builds(0x10_0400));
    }

    #[test]
    fn a_call_that_meets_the_memory_of_the_lot_is_left_to_the_next() {
        let lot = || Due::new(vec![job(0x10_0000, 0x1000)], Vec::new());
        let same_size = |mut next: BuildPlan| {
            next.posts = vec![0x10_0008];
            next
        };
        let meets = [(0x10_0000, 0x2000), (0x20_0000, 0x1000), (0x20_0000, 0x1f00), (0x1100, 0x8000)].map(|(dest, at)| job(dest, at));
        for next in meets.into_iter().chain([same_size(job(0x20_0000, 0x2000))]) {
            let (mut due, what) = (lot(), format!("{:#x}, {:#x?}", next.dest, next.posts));
            let mut next = vec![next];
            assert!(!due.takes(&mut next, &mut Vec::new()), "{what}");
            assert_eq!((due.jobs.len(), due.calls, next.len()), (1, 1, 1));
        }
        let read = |at| memory_of(&[job(0x20_0000, 0x2000)], [(at, 0x100)].into_iter());
        assert_eq!([0x10_0000, 0x1f80, 0x9000].map(|at| lot().memory.join(false, &read(at))), [Join::Meets, Join::Meets, Join::Joined]);
        let written = memory_of(&[job(0x20_0000, 0x9000)], std::iter::empty());
        assert_eq!(Chain::new(false, &read(0x9000)).join(false, &written), Join::Meets);
    }

    #[test]
    fn a_lot_stays_within_its_number() {
        let jobs = |from: u64, n: usize| (0..n as u64).map(|n| BuildPlan::new(0x100 * (from + n), false, 0, 1)).collect::<Vec<_>>();
        let mut due = Due::new(jobs(1, MOST - 1), Vec::new());
        assert!(!due.takes(&mut jobs(1000, 2), &mut Vec::new()));
        assert!(due.takes(&mut jobs(1000, 1), &mut Vec::new()));
        assert_eq!(due.jobs.len(), MOST);
    }

    #[test]
    fn sizes_known_or_asked_for_wait_for_the_lot_and_no_other_copy() {
        let mut due = Due::new(vec![job(0x10_0000, 0x1000)], Vec::new());
        let [to, own, known, other] = [0x5000, 0x10_0008, 0x20_0008, 0x20_0010].map(|at: usize| at as *mut u8);
        assert!(due.keeps_copy([to, own], |_| unreachable!("asked for in this lot")));
        assert!(due.keeps_copy([to, known], |size| size == known as u64));
        assert!(!due.keeps_copy([to, other], |_| false));
        assert_eq!(due.sizes, [[to, own], [to, known]]);
        assert!(!due.takes(&mut vec![job(0x20_0000, 0x2000)], &mut Vec::new()), "its size goes over one still to be copied");
        assert!(due.takes(&mut vec![job(0x30_0000, 0x2000)], &mut Vec::new()));
    }

    #[test]
    fn a_lot_past_a_group_is_counted_once_a_call_joins_it() {
        let mut due = Due::new(vec![job(0x10_0000, 0x1000)], Vec::new());
        due.then_waits_by_group(false);
        due.then_waits_by_group(false);
        assert!(due.waits && due.past_a_group && !due.after_copies);
        assert!(!due.takes(&mut vec![job(0x10_0000, 0x3000)], &mut Vec::new()) && due.past_a_group);
        assert!(due.takes(&mut vec![job(0x20_0000, 0x3000)], &mut Vec::new()) && !due.past_a_group);
        assert!(due.waits, "what the title waits for is still waited for");
    }

    #[test]
    fn a_lot_that_copies_came_before_waits_for_them_whatever_joins_it() {
        let mut due = Due::new(vec![job(0x10_0000, 0x1000)], Vec::new());
        due.then_waits_by_group(false);
        assert!(due.waits && !due.after_copies);
        due.then_waits_by_group(true);
        due.then_waits_by_group(false);
        assert!(due.takes(&mut vec![job(0x20_0000, 0x3000)], &mut Vec::new()));
        assert!(due.waits && due.after_copies);
    }

    #[test]
    fn the_switch_is_on_unless_told_otherwise() {
        assert!([None, Some(""), Some("1"), Some(" on "), Some("True")].into_iter().all(wanted));
        assert!([Some("0"), Some(" off "), Some("False"), Some("no")].into_iter().all(|value| !wanted(value)));
    }
}
