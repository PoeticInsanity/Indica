// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

pub(super) const SWITCH: &str = "COROQ_PRECOMPILE_MEASURED";

const FIRST_MB: u64 = 384;
const FIRST_MB_HEAVY: u64 = 2048;
const LEAST_MB: u64 = 32;
const MOST_MB: u64 = 2048;
const LOOK_EVERY: Duration = Duration::from_secs(2);

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| super::floor_switch(std::env::var(SWITCH).ok().as_deref()))
}

static PROCESSES: AtomicUsize = AtomicUsize::new(1);
static MAXIMUM: AtomicBool = AtomicBool::new(false);
static AT_REST_MB: AtomicU64 = AtomicU64::new(0);
static FOR_THE_PC_MB: AtomicU64 = AtomicU64::new(0);

pub fn shared_between(processes: usize) {
    PROCESSES.store(processes.max(1), Relaxed);
}

pub fn keep_for_the_pc(mb: u64) {
    FOR_THE_PC_MB.store(mb, Relaxed);
}

pub fn kept_for_the_pc() -> u64 {
    FOR_THE_PC_MB.load(Relaxed)
}

pub fn set_maximum(on: bool) {
    MAXIMUM.store(on, Relaxed);
}

pub fn maximum() -> bool {
    MAXIMUM.load(Relaxed) || super::thread_cap() == 0
}

pub(super) fn processes() -> usize {
    PROCESSES.load(Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Kept {
    pub(super) all_mb: u64,
    pub(super) half_mb: u64,
}

impl Kept {
    fn of(maximum: bool, total_mb: u64) -> Self {
        if maximum {
            Self { all_mb: super::FLOOR_FREE_MB, half_mb: 1536 }
        } else {
            Self { all_mb: super::kept_free(total_mb), half_mb: super::FLOOR_FREE_MB }
        }
    }

    fn at_least(self, mb: u64) -> Self {
        Self { all_mb: self.all_mb.max(mb), half_mb: self.half_mb.max(mb / 4 * 3) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rule {
    pub(super) kept: Kept,
    pub(super) processes: usize,
    most: usize,
}

impl Rule {
    pub(super) fn now(most: usize) -> Self {
        let kept = Kept::of(maximum(), super::total_mb()).at_least(kept_for_the_pc());
        Self { kept, processes: processes(), most: most.max(1) }
    }

    fn half(&self) -> usize {
        (self.most / 2).max(1)
    }

    fn fits(&self, free_mb: u64, kept_mb: u64, each_mb: u64) -> usize {
        (free_mb.saturating_sub(kept_mb) / (self.processes as u64 * each_mb)) as usize
    }
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    free_mb: u64,
    taken_mb: u64,
    busy: usize,
}

#[derive(Debug)]
struct Threads {
    all: usize,
    half: usize,
    each_mb: u64,
    measured: bool,
    ended: usize,
    share_mb: Option<u64>,
}

impl Threads {
    fn first(free_mb: u64, each_mb: u64, rule: Rule) -> Self {
        let fits = |kept_mb, most| rule.fits(free_mb, kept_mb, each_mb).clamp(1, most);
        Self {
            all: fits(rule.kept.all_mb, rule.most),
            half: fits(rule.kept.half_mb, rule.half()),
            each_mb,
            measured: false,
            ended: 0,
            share_mb: None,
        }
    }

    fn now(&self) -> usize {
        self.all.max(self.half)
    }

    fn ended(&mut self, busy: usize, taken_mb: u64) -> bool {
        if busy >= self.now() {
            self.share_mb = self.share_mb.max(Some(taken_mb / busy as u64));
        }
        self.ended += 1;
        if self.ended < self.now().max(2) {
            return false;
        }
        self.ended = 0;
        let Some(share_mb) = self.share_mb.take() else { return false };
        self.each_mb = share_mb.clamp(LEAST_MB, MOST_MB);
        !std::mem::replace(&mut self.measured, true)
    }

    fn look(&mut self, seen: Seen, rule: Rule) {
        let now = self.now();
        self.all = self.step(seen, rule, rule.kept.all_mb, now.min(rule.most), rule.most);
        self.half = self.step(seen, rule, rule.kept.half_mb, now.min(rule.half()), rule.half());
    }

    fn step(&self, seen: Seen, rule: Rule, kept_mb: u64, now: usize, most: usize) -> usize {
        let processes = rule.processes as u64;
        let one_mb = processes * self.each_mb;
        let given_back_mb = one_mb * seen.busy.saturating_sub(now) as u64;
        if let Some(short_mb) = kept_mb.checked_sub(seen.free_mb + given_back_mb).filter(|&mb| mb > 0) {
            return now.saturating_sub(short_mb.div_ceil(one_mb) as usize).max(1);
        }
        let to_come_mb = processes * (now as u64 * self.each_mb).saturating_sub(seen.taken_mb);
        let more = rule.fits(seen.free_mb, kept_mb + to_come_mb, self.each_mb);
        (now + more.div_ceil(2)).min(most)
    }
}

struct State {
    looked: Instant,
    free_mb: u64,
    threads: Threads,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Look {
    pub(super) all: usize,
    pub(super) half: usize,
    pub(super) free_mb: u64,
    pub(super) each_mb: u64,
    pub(super) measured: bool,
}

pub(super) fn first_mb() -> u64 {
    if super::most_compiles_on_the_pc().is_some() { FIRST_MB_HEAVY } else { FIRST_MB }
}

pub(super) fn at_first(free_mb: u64) -> usize {
    Threads::first(free_mb, first_mb(), Rule::now(super::MAX_THREADS)).now()
}

pub(super) fn look(rule: Rule, busy: usize) -> Look {
    let mut state = state();
    let state = state.get_or_insert_with(|| {
        let free_mb = super::free_mb();
        State { looked: Instant::now(), free_mb, threads: Threads::first(free_mb, first_mb(), rule) }
    });
    if state.looked.elapsed() >= LOOK_EVERY {
        let before = state.threads.now();
        state.free_mb = super::free_or_trimmed_mb(rule.kept.all_mb);
        state.threads.look(Seen { free_mb: state.free_mb, taken_mb: taken_mb(), busy }, rule);
        state.looked = Instant::now();
        super::say_changed(before, state.threads.now(), state.free_mb);
    }
    let State { free_mb, threads, .. } = &*state;
    Look {
        all: threads.all,
        half: threads.half,
        free_mb: *free_mb,
        each_mb: threads.each_mb,
        measured: threads.measured,
    }
}

pub(super) fn begins() {
    if on() {
        let _ = AT_REST_MB.compare_exchange(0, super::private_mb().max(1), Relaxed, Relaxed);
    }
}

fn taken_mb() -> u64 {
    match AT_REST_MB.load(Relaxed) {
        0 => 0,
        at_rest => super::private_mb().saturating_sub(at_rest),
    }
}

pub(super) fn ended(busy: usize) {
    if !on() || busy == 0 {
        return;
    }
    let taken_mb = taken_mb();
    if let Some(state) = state().as_mut()
        && state.threads.ended(busy, taken_mb)
        && let Some(due) = Instant::now().checked_sub(LOOK_EVERY)
    {
        state.looked = due;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL_PC_MB: u64 = 16_235;

    fn rule(maximum: bool, most: usize) -> Rule {
        Rule { kept: Kept::of(maximum, SMALL_PC_MB), processes: 2, most }
    }

    fn at(now: usize, each_mb: u64) -> Threads {
        Threads { all: now, half: 1, each_mb, measured: true, ended: 0, share_mb: None }
    }

    #[test]
    fn maximum_leaves_two_gigabytes_and_a_count_what_it_always_left() {
        for total_mb in [SMALL_PC_MB, 32_600, 62_884] {
            assert_eq!(Kept::of(true, total_mb), Kept { all_mb: 2048, half_mb: 1536 });
        }
        assert_eq!(Kept::of(false, SMALL_PC_MB), Kept { all_mb: 3072, half_mb: 2048 });
        assert_eq!(Kept::of(false, 32_600), Kept { all_mb: 4096, half_mb: 2048 });
    }

    #[test]
    fn the_memory_holds_the_preparation_back_where_a_quarter_of_its_threads_wait_for_it() {
        let held = |memory, floor, started, cap| {
            let w = super::super::at_work_of(memory, floor, 3_000, started, cap);
            super::super::three_quarters_at_most(w.allowed, super::super::working(cap, started))
        };
        assert_eq!([(8, 4), (7, 4), (6, 4), (1, 4), (1, 1)].map(|(m, f)| held(m, f, 8, 0)), [false, false, true, true, true]);
        assert!(!held(2, 1, 31, 2) && held(1, 1, 31, 2) && !held(1, 1, 31, 1));
    }

    #[test]
    fn what_the_start_keeps_for_the_pc_is_kept_all_along() {
        assert_eq!(Kept::of(true, 32_600).at_least(4_000), Kept { all_mb: 4_000, half_mb: 3_000 });
        assert_eq!(Kept::of(false, 32_600).at_least(4_000), Kept { all_mb: 4_096, half_mb: 3_000 });
        for total_mb in [SMALL_PC_MB, 32_600] {
            for maximum in [true, false] {
                let kept = Kept::of(maximum, total_mb);
                assert_eq!((kept.at_least(0), kept.at_least(2_048)), (kept, kept));
            }
        }
    }

    #[test]
    fn the_first_compiles_are_few_where_little_is_free_and_as_many_as_asked_elsewhere() {
        let first = |free_mb, each_mb, rule| Threads::first(free_mb, each_mb, rule).now();
        assert_eq!(first(4_400, FIRST_MB, rule(true, 8)), 3);
        assert_eq!(first(8_200, FIRST_MB, rule(true, 8)), 8);
        assert_eq!(first(4_400, FIRST_MB, rule(false, 7)), 3);
        assert_eq!(first(4_400, FIRST_MB, rule(false, 4)), 2);
        assert_eq!(first(900, FIRST_MB, rule(true, 8)), 1);
        assert_eq!(first(4_400, FIRST_MB_HEAVY, Rule { processes: 1, ..rule(true, 3) }), 1);
        assert_eq!(first(20_000, FIRST_MB, Rule { processes: 8, ..rule(true, 4) }), 4);
    }

    #[test]
    fn a_compile_counts_for_the_most_it_took_while_every_thread_worked() {
        let mut threads = Threads::first(4_400, FIRST_MB, rule(true, 8));
        assert!(!threads.ended(3, 300));
        assert!(!threads.ended(3, 360));
        assert_eq!((threads.each_mb, threads.measured), (FIRST_MB, false));
        assert!(threads.ended(3, 240), "the first measure");
        assert_eq!((threads.each_mb, threads.measured), (120, true));
        for (busy, taken_mb) in [(1, 300), (2, 300), (2, 300)] {
            assert!(!threads.ended(busy, taken_mb), "two threads of three: not a measure");
        }
        assert_eq!(threads.each_mb, 120);
        for taken_mb in [30, 0, 60] {
            assert!(!threads.ended(3, taken_mb), "not the first one any more");
        }
        assert_eq!(threads.each_mb, LEAST_MB);
        for _ in 0..3 {
            threads.ended(3, 30_000);
        }
        assert_eq!(threads.each_mb, MOST_MB);
    }

    #[test]
    fn the_threads_come_by_halves_of_what_fits_and_leave_at_once() {
        let looked = |now, free_mb, taken_mb, busy| {
            let mut threads = at(now, 120);
            threads.look(Seen { free_mb, taken_mb, busy }, rule(true, 8));
            threads.now()
        };
        assert_eq!(looked(4, 3_300, 480, 4), 7, "five more fit, three come");
        assert_eq!(looked(4, 3_300, 120, 4), 5, "720 MB of it are for the compiles that have just begun");
        assert_eq!(looked(4, 2_287, 480, 4), 4, "a compile for each process does not fit");
        assert_eq!(looked(4, 2_288, 480, 4), 5);
        assert_eq!(looked(8, 9_000, 960, 8), 8, "never more than asked");
        assert_eq!(looked(8, 2_047, 960, 8), 7);
        assert_eq!(looked(8, 1_700, 960, 8), 6);
        assert_eq!(looked(6, 1_700, 960, 8), 6, "the two that end give it back");
        assert_eq!(looked(8, 1_200, 960, 8), 4);
        assert_eq!(looked(4, 1_600, 480, 4), 4, "half of them stay while 1,536 MB are free");
        assert_eq!(looked(4, 1_400, 480, 4), 3);
        assert_eq!(looked(4, 500, 480, 4), 1, "one at least");
    }

    #[test]
    fn a_count_and_discreet_stay_the_most_and_half_of_them_work_down_to_two_gigabytes() {
        let looked = |now, most, free_mb| {
            let mut threads = at(now, 120);
            threads.look(Seen { free_mb, taken_mb: now as u64 * 120, busy: now }, rule(false, most));
            threads.now()
        };
        for most in [1, 4, 7] {
            assert_eq!(looked(8, most, 12_000), most, "the launcher's count, or half of the processor when discreet");
        }
        assert_eq!(looked(4, 4, 3_072), 4);
        assert_eq!(looked(4, 4, 2_900), 3);
        assert_eq!(looked(2, 4, 2_100), 2);
        assert_eq!(looked(2, 4, 1_900), 1);
    }

    struct Played {
        threads: f64,
        least_free_mb: u64,
        under_a_gigabyte_s: f64,
    }

    struct Compile {
        done: f64,
        takes_s: f64,
    }

    fn free_beside_the_preparation(minute: f64) -> f64 {
        const SEEN: [f64; 10] =
            [5_100.0, 5_200.0, 5_100.0, 4_400.0, 4_400.0, 4_200.0, 4_000.0, 4_100.0, 4_300.0, 4_100.0];
        let at = (minute / 2.0).min(8.999);
        let (from, to) = (SEEN[at as usize], SEEN[at as usize + 1]);
        from + (to - from) * at.fract()
    }

    struct Pc {
        free: fn(f64) -> f64,
        cores: usize,
        first_process_mb: f64,
        at_rest_mb: f64,
        held_after: f64,
        rule: Rule,
    }

    fn sixteen_gigabytes() -> Pc {
        let free = free_beside_the_preparation;
        Pc { free, cores: 8, first_process_mb: 0.0, at_rest_mb: 320.0, held_after: 0.0, rule: rule(true, 8) }
    }

    fn played(
        compile_mb: f64,
        taken_by_others: impl Fn(f64) -> f64,
        threads: impl Fn(&mut Threads, Option<Seen>) -> usize,
    ) -> Played {
        played_on(&sixteen_gigabytes(), compile_mb, taken_by_others, threads)
    }

    fn played_on(
        pc: &Pc,
        compile_mb: f64,
        taken_by_others: impl Fn(f64) -> f64,
        threads: impl Fn(&mut Threads, Option<Seen>) -> usize,
    ) -> Played {
        const STEP_S: f64 = 0.25;
        let at_rest_mb = pc.first_process_mb + pc.rule.processes as f64 * pc.at_rest_mb;
        let free = |minute: f64, held: f64| ((pc.free)(minute) - taken_by_others(minute) - held).max(0.0) as u64;
        let holds = |c: &Compile| 25.0 + (compile_mb - 25.0) * ((c.done - 0.45) / 0.55).max(0.0);
        let first = |_| (Threads::first(free(0.0, at_rest_mb), FIRST_MB, pc.rule), Vec::new());
        let mut processes: Vec<(Threads, Vec<Compile>)> = (0..pc.rule.processes).map(first).collect();
        let mut most_taken = vec![0.0_f64; pc.rule.processes];
        let mut played = Played { threads: 0.0, least_free_mb: u64::MAX, under_a_gigabyte_s: 0.0 };
        let (mut begun, steps) = (0, (18.0 * 60.0 / STEP_S) as u32);
        for step in 0..steps {
            let mut taken: Vec<f64> = processes.iter().map(|(_, compiles)| compiles.iter().map(holds).sum()).collect();
            for (taken, most) in taken.iter_mut().zip(&mut most_taken) {
                *most = most.max(*taken);
                *taken = taken.max(*most * pc.held_after);
            }
            let free_mb = free(f64::from(step) * STEP_S / 60.0, taken.iter().sum::<f64>() + at_rest_mb);
            played.least_free_mb = played.least_free_mb.min(free_mb);
            played.under_a_gigabyte_s += if free_mb < 1_024 { STEP_S } else { 0.0 };
            let at_work: usize = processes.iter().map(|(_, compiles)| compiles.len()).sum();
            played.threads += at_work as f64 / f64::from(steps);
            let beyond = at_work.saturating_sub(pc.cores) as f64;
            let speed = if beyond > 0.0 { (pc.cores as f64 + 0.3 * beyond) / at_work as f64 } else { 1.0 };
            for ((state, compiles), taken_mb) in processes.iter_mut().zip(taken) {
                compiles.iter_mut().for_each(|c| c.done += STEP_S * speed / c.takes_s);
                while let Some(ended) = compiles.iter().position(|c| c.done >= 1.0) {
                    state.ended(compiles.len(), taken_mb as u64);
                    compiles.remove(ended);
                }
                let seen = Seen { free_mb, taken_mb: taken_mb as u64, busy: compiles.len() };
                let allowed = threads(state, (step % 8 == 7).then_some(seen));
                while compiles.len() < allowed {
                    begun = (begun * 5 + 3) % 16;
                    compiles.push(Compile { done: 0.0, takes_s: 5.0 + f64::from(begun) / 2.0 });
                }
            }
        }
        played
    }

    fn by_measure(state: &mut Threads, seen: Option<Seen>) -> usize {
        if let Some(seen) = seen {
            state.look(seen, rule(true, 8));
        }
        state.now()
    }

    fn thirty_two_gigabytes(processes: usize, kept_mb: u64) -> Pc {
        Pc {
            free: |_| 18_300.0,
            cores: 16,
            first_process_mb: 1_500.0,
            at_rest_mb: 870.0,
            held_after: 0.7,
            rule: Rule { kept: Kept::of(true, 32_368).at_least(kept_mb), processes, most: 32_usize.div_ceil(processes) },
        }
    }

    fn all_along(pc: &Pc, compile_mb: f64, taken_by_others: impl Fn(f64) -> f64) -> Played {
        played_on(pc, compile_mb, taken_by_others, |state, seen| {
            if let Some(seen) = seen {
                state.look(seen, pc.rule);
            }
            state.now()
        })
    }

    #[test]
    fn thirty_two_gigabytes_with_eighteen_free_keep_three_of_them() {
        for compile_mb in [200.0, 260.0, 320.0, 390.0] {
            let before = all_along(&thirty_two_gigabytes(8, 0), compile_mb, |_| 0.0);
            let now = all_along(&thirty_two_gigabytes(5, 4_046), compile_mb, |_| 0.0);
            println!(
                "{compile_mb} MB a compile: {:.1} threads, {} MB free at least; before {:.1} and {}",
                now.threads, now.least_free_mb, before.threads, before.least_free_mb
            );
            assert!(now.least_free_mb >= 2_800, "{compile_mb} MB a compile: {} MB free", now.least_free_mb);
            assert!(now.threads >= before.threads * 0.85, "{} threads for {}", now.threads, before.threads);
        }
    }

    #[test]
    fn a_pc_whose_memory_fills_during_the_preparation_is_no_longer_short_of_it_than_before() {
        let others = |minute: f64| if minute >= 4.0 { 7_000.0 } else { 0.0 };
        for compile_mb in [200.0, 260.0, 320.0, 390.0] {
            let before = all_along(&thirty_two_gigabytes(8, 0), compile_mb, others);
            let now = all_along(&thirty_two_gigabytes(5, 4_046), compile_mb, others);
            println!(
                "{compile_mb} MB a compile, 7 GB taken at once: {:.1} threads, {} MB free at least, {} s under 1 GB; \
                 before {:.1}, {} and {}",
                now.threads,
                now.least_free_mb,
                now.under_a_gigabyte_s,
                before.threads,
                before.least_free_mb,
                before.under_a_gigabyte_s
            );
            assert!(now.under_a_gigabyte_s <= before.under_a_gigabyte_s);
        }
    }

    fn by_512_mb_beside_3_gb(state: &mut Threads, seen: Option<Seen>) -> usize {
        if let Some(seen) = seen {
            state.all = ((seen.free_mb.saturating_sub(3_072) / 512) as usize).clamp(1, 8);
        }
        state.all.min(8)
    }

    #[test]
    fn sixteen_gigabytes_with_four_free_work_with_the_whole_processor_and_keep_windows_its_memory() {
        for (compile_mb, least_threads, least_free_mb) in
            [(60.0, 15.0, 2_400), (120.0, 15.0, 2_000), (200.0, 14.0, 1_700), (300.0, 10.0, 1_500), (500.0, 6.0, 800)]
        {
            let before = played(compile_mb, |_| 0.0, by_512_mb_beside_3_gb);
            let now = played(compile_mb, |_| 0.0, by_measure);
            println!(
                "{compile_mb} MB a compile: {:.1} threads, {} MB free at least; before {:.1} and {}",
                now.threads, now.least_free_mb, before.threads, before.least_free_mb
            );
            assert!(before.threads < 4.0, "{} threads before", before.threads);
            assert!(now.threads >= least_threads, "{compile_mb} MB a compile: {} threads", now.threads);
            assert!(now.least_free_mb >= least_free_mb, "{compile_mb} MB a compile: {} MB free", now.least_free_mb);
        }
    }

    #[test]
    fn another_program_that_takes_a_gigabyte_and_a_half_at_once_gets_it() {
        let others = |minute: f64| if (4.0..8.0).contains(&minute) { 1_500.0 } else { 0.0 };
        for compile_mb in [60.0, 120.0, 200.0, 300.0] {
            let (alone, beside) = (played(compile_mb, |_| 0.0, by_measure), played(compile_mb, others, by_measure));
            println!(
                "{compile_mb} MB a compile: {:.1} threads alone, {:.1} beside it, {} MB free at least, {} s under 1 GB",
                alone.threads, beside.threads, beside.least_free_mb, beside.under_a_gigabyte_s
            );
            assert!(beside.least_free_mb >= 600, "{} MB free", beside.least_free_mb);
            assert!(beside.under_a_gigabyte_s <= 5.0, "{} s", beside.under_a_gigabyte_s);
            assert!(beside.threads >= alone.threads * 0.7, "{} threads", beside.threads);
        }
    }
}
