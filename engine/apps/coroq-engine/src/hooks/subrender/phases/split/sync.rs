// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use coroq_hle::diag::frame_chain::{self, key};

use super::waits::{self, For};
use super::{LIGHT_PART_TIER, Part, Wait, switches};

struct Light {
    epoch: u64,
    past_46: bool,
    past_47: bool,
    a_done: bool,
    b_done: bool,
    a1_done: bool,
    a1_started: bool,
}

impl Light {
    fn synced(&self, mode: Wait) -> bool {
        match mode {
            Wait::None | Wait::Past46 => self.past_46,
            Wait::Past47 => self.past_47,
            Wait::Full => self.a_done && self.b_done,
        }
    }
}

static LIGHT: (Mutex<Light>, Condvar) = (
    Mutex::new(Light {
        epoch: 0,
        past_46: true,
        past_47: true,
        a_done: true,
        b_done: true,
        a1_done: true,
        a1_started: false,
    }),
    Condvar::new(),
);
static EPOCH: AtomicU64 = AtomicU64::new(0);
static PAST_46: AtomicBool = AtomicBool::new(true);
static PAST_47: AtomicBool = AtomicBool::new(true);
static A_DONE: AtomicBool = AtomicBool::new(true);
static B_DONE: AtomicBool = AtomicBool::new(true);
static A1_DONE: AtomicBool = AtomicBool::new(true);
static A1_UNSTARTED_TIMEOUTS: AtomicU64 = AtomicU64::new(0);

const UNSTARTED_MOST: Duration = Duration::from_millis(100);

static P11: (Mutex<(u64, bool)>, Condvar) = (Mutex::new((0, true)), Condvar::new());
static P11_EPOCH: AtomicU64 = AtomicU64::new(0);
static P11_READY: AtomicBool = AtomicBool::new(true);
pub(super) static P11_EARLIER: Earlier = Earlier::new();
static P11_EARLIER_TIMEOUTS: AtomicU64 = AtomicU64::new(0);

pub(super) static PROFILE_FRAMES: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_A_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_A2_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_A_WAIT_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_A2_WAIT_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_B_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_C_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_B_WAIT_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_C_WAIT_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_P11_FRAMES: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_P11_A_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_P11_B_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_P11_B_WAIT_US: AtomicU64 = AtomicU64::new(0);

thread_local! {
    pub(super) static MY_EPOCH: Cell<u64> = const { Cell::new(0) };
    pub(super) static BLOCKED_US: Cell<u64> = const { Cell::new(0) };
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn now_us() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

pub(super) fn epoch() -> u64 {
    EPOCH.load(Ordering::Acquire)
}

pub(super) fn light_reset(wait_for_a1: bool) -> u64 {
    let mut g = locked(&LIGHT.0);
    g.epoch = g.epoch.wrapping_add(1);
    g.past_46 = false;
    g.past_47 = false;
    g.a_done = false;
    g.b_done = false;
    g.a1_done = !wait_for_a1;
    g.a1_started = false;
    let epoch = g.epoch;
    EPOCH.store(epoch, Ordering::Release);
    PAST_46.store(false, Ordering::Release);
    PAST_47.store(false, Ordering::Release);
    A_DONE.store(false, Ordering::Release);
    B_DONE.store(false, Ordering::Release);
    A1_DONE.store(!wait_for_a1, Ordering::Release);
    drop(g);
    LIGHT.1.notify_all();
    epoch
}

pub(super) fn past_46() {
    if PAST_46.swap(true, Ordering::AcqRel) {
        return;
    }
    locked(&LIGHT.0).past_46 = true;
    lighting_moved();
}

pub(super) fn past_47() {
    PAST_46.store(true, Ordering::Release);
    if PAST_47.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut g = locked(&LIGHT.0);
    let missed_46 = !g.past_46;
    g.past_46 = true;
    g.past_47 = true;
    drop(g);
    if missed_46 || switches().sync == Wait::Past47 {
        lighting_moved();
    }
}

pub(super) fn a_done() {
    PAST_46.store(true, Ordering::Release);
    PAST_47.store(true, Ordering::Release);
    if A_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut g = locked(&LIGHT.0);
    g.past_46 = true;
    g.past_47 = true;
    g.a_done = true;
    drop(g);
    lighting_moved();
}

pub(super) fn a1_started() {
    if A1_DONE.load(Ordering::Acquire) {
        return;
    }
    locked(&LIGHT.0).a1_started = true;
}

pub(super) fn a1_done() {
    if A1_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    locked(&LIGHT.0).a1_done = true;
    lighting_moved();
}

pub(super) fn b_done() {
    if B_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut g = locked(&LIGHT.0);
    g.b_done = true;
    let both = g.a_done;
    drop(g);
    if both && switches().sync == Wait::Full {
        lighting_moved();
    }
}

fn lighting_moved() {
    frame_chain::wakes(key::LIGHTING);
    LIGHT.1.notify_all();
}

fn wait_light(ready: impl Fn(&Light) -> bool, profile: &AtomicU64, on: For) {
    let start = now_us();
    let chained = frame_chain::mark();
    let mine = MY_EPOCH.with(Cell::get);
    let mut g = locked(&LIGHT.0);
    while g.epoch == mine && !ready(&g) {
        g = LIGHT.1.wait(g).unwrap_or_else(|e| e.into_inner());
    }
    drop(g);
    frame_chain::waited(chained, key::LIGHTING);
    blocked(start, profile, on);
}

pub(super) fn blocked(start: u64, profile: &AtomicU64, on: For) {
    let waited = now_us().saturating_sub(start);
    BLOCKED_US.with(|b| b.set(b.get().saturating_add(waited)));
    if switches().profile {
        profile.fetch_add(waited, Ordering::Relaxed);
        waits::note(on, waited);
    }
}

pub(super) fn wait_past_46() {
    if !PAST_46.load(Ordering::Acquire) {
        wait_light(|g| g.past_46, &PROFILE_B_WAIT_US, For::Writes);
    }
}

fn unstarted_most() -> Duration {
    if switches().fallback { super::order::UNSTARTED_MOST } else { UNSTARTED_MOST }
}

pub(super) fn wait_for_c() {
    wait_for_c_within(switches().sync, unstarted_most());
}

fn wait_for_c_within(mode: Wait, unstarted: Duration) -> bool {
    let synced = match mode {
        Wait::None | Wait::Past46 => PAST_46.load(Ordering::Acquire),
        Wait::Past47 => PAST_47.load(Ordering::Acquire),
        Wait::Full => A_DONE.load(Ordering::Acquire) && B_DONE.load(Ordering::Acquire),
    };
    if synced && A1_DONE.load(Ordering::Acquire) {
        return true;
    }
    let start = now_us();
    let chained = frame_chain::mark();
    let mine = MY_EPOCH.with(Cell::get);
    let mut deadline = None;
    let mut timed_out = false;
    let mut on = For::Exit;
    let mut g = locked(&LIGHT.0);
    while g.epoch == mine {
        if !g.synced(mode) || (g.a1_started && !g.a1_done) {
            on = if g.synced(mode) { For::Exit } else { For::Writes };
            g = LIGHT.1.wait(g).unwrap_or_else(|e| e.into_inner());
        } else if g.a1_done {
            break;
        } else {
            let now = Instant::now();
            let until = *deadline.get_or_insert(now + unstarted);
            if now >= until {
                timed_out = true;
                break;
            }
            on = For::Exit;
            g = LIGHT.1.wait_timeout(g, until - now).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
    drop(g);
    if timed_out {
        super::order::went_on(
            &super::order::LIGHTING_WHOLE,
            &A1_UNSTARTED_TIMEOUTS,
            "lighting part C went on, no recording thread had started part A1,",
            unstarted,
        );
    }
    frame_chain::waited(chained, key::LIGHTING);
    blocked(start, &PROFILE_C_WAIT_US, on);
    !timed_out
}

pub(super) fn c_mirrors_ready() -> bool {
    c_mirrors_ready_in(switches().sync)
}

fn c_mirrors_ready_in(mode: Wait) -> bool {
    let synced = match mode {
        Wait::None | Wait::Past46 => true,
        Wait::Past47 => PAST_47.load(Ordering::Acquire),
        Wait::Full => A_DONE.load(Ordering::Acquire) && B_DONE.load(Ordering::Acquire),
    };
    synced
        && PAST_46.load(Ordering::Acquire)
        && A1_DONE.load(Ordering::Acquire)
        && EPOCH.load(Ordering::Acquire) == MY_EPOCH.with(Cell::get)
}

fn last_of_a(tier: u8) -> Part {
    if tier == 4 { Part::LightA2 } else { Part::LightA }
}

pub(super) fn wait_a_done() {
    if !A_DONE.load(Ordering::Acquire) {
        let last = last_of_a(LIGHT_PART_TIER.with(Cell::get));
        wait_light(|g| g.a_done, &PROFILE_B_WAIT_US, For::End(last));
    }
}

pub(super) fn p11_reset(ready: bool) {
    let mut g = locked(&P11.0);
    g.0 = g.0.wrapping_add(1);
    g.1 = ready;
    P11_EPOCH.store(g.0, Ordering::Release);
    P11_READY.store(ready, Ordering::Release);
    drop(g);
    P11.1.notify_all();
}

pub(super) fn p11_ready() -> bool {
    P11_READY.load(Ordering::Acquire)
}

pub(super) fn p11_signal() {
    if P11_READY.swap(true, Ordering::AcqRel) {
        return;
    }
    locked(&P11.0).1 = true;
    frame_chain::wakes(key::PHASE_11);
    P11.1.notify_all();
}

pub(super) fn p11_wait() {
    if P11_READY.load(Ordering::Acquire) {
        return;
    }
    let mine = P11_EPOCH.load(Ordering::Acquire);
    let chained = frame_chain::mark();
    let mut g = locked(&P11.0);
    while g.0 == mine && !g.1 {
        g = P11.1.wait(g).unwrap_or_else(|e| e.into_inner());
    }
    drop(g);
    frame_chain::waited(chained, key::PHASE_11);
}

pub(super) struct Earlier {
    phases: [AtomicUsize; 2],
    queued: AtomicU32,
    running: AtomicU32,
    lock: Mutex<()>,
    ended: Condvar,
}

impl Earlier {
    const fn new() -> Self {
        Self {
            phases: [const { AtomicUsize::new(0) }; 2],
            queued: AtomicU32::new(0),
            running: AtomicU32::new(0),
            lock: Mutex::new(()),
            ended: Condvar::new(),
        }
    }

    pub(super) fn set(&self, phases: impl Iterator<Item = usize>) -> bool {
        let mut n = 0;
        for phase in phases {
            let Some(slot) = self.phases.get(n) else {
                return false;
            };
            slot.store(phase, Ordering::Relaxed);
            n += 1;
        }
        self.running.store((1 << n) - 1, Ordering::Release);
        self.queued.store((1 << n) - 1, Ordering::Release);
        true
    }

    fn take(&self, left: &AtomicU32, phase: usize) -> bool {
        if left.load(Ordering::Acquire) == 0 {
            return false;
        }
        let Some(k) = self.phases.iter().position(|p| p.load(Ordering::Relaxed) == phase) else {
            return false;
        };
        left.fetch_and(!(1 << k), Ordering::AcqRel) == 1 << k
    }

    pub(super) fn began(&self, phase: usize) {
        self.take(&self.queued, phase);
    }

    pub(super) fn all_began(&self) -> bool {
        self.queued.load(Ordering::Acquire) == 0
    }

    pub(super) fn ended(&self, phase: usize) {
        if self.take(&self.running, phase) {
            drop(locked(&self.lock));
            frame_chain::wakes(key::PHASE_11);
            self.ended.notify_all();
        }
    }

    fn wait_within(&self, most: Duration) -> bool {
        if self.running.load(Ordering::Acquire) == 0 {
            return true;
        }
        let start = now_us();
        let chained = frame_chain::mark();
        let limit = self
            .ended
            .wait_timeout_while(locked(&self.lock), most, |()| self.running.load(Ordering::Acquire) != 0)
            .unwrap_or_else(|e| e.into_inner())
            .1;
        frame_chain::waited(chained, key::PHASE_11);
        blocked(start, &PROFILE_P11_B_WAIT_US, For::Earlier);
        !limit.timed_out()
    }
}

pub(super) fn wait_for_earlier() {
    let most = unstarted_most();
    if !P11_EARLIER.wait_within(most) {
        super::order::went_on(
            &super::order::P11_WHOLE,
            &P11_EARLIER_TIMEOUTS,
            "phase 11 part B went on, a phase queued before it had not ended,",
            most,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;

    use super::*;

    static SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn part_c(epoch: u64, most: Duration) -> (Arc<AtomicBool>, thread::JoinHandle<bool>) {
        let released = Arc::new(AtomicBool::new(false));
        let seen = released.clone();
        let c = thread::spawn(move || {
            MY_EPOCH.with(|e| e.set(epoch));
            let in_time = wait_for_c_within(Wait::Past46, most);
            seen.store(true, Ordering::Release);
            in_time
        });
        (released, c)
    }

    #[test]
    fn a_part_waits_for_the_earlier_phases_it_was_given_and_for_no_other() {
        let earlier = Earlier::new();
        let still = Duration::from_millis(1);
        assert!(earlier.all_began() && earlier.wait_within(Duration::ZERO));
        assert!(earlier.set([0x10, 0x20].into_iter()));
        earlier.began(0x10);
        earlier.began(0x30);
        assert!(!earlier.all_began());
        earlier.began(0x20);
        assert!(earlier.all_began());
        earlier.ended(0x30);
        earlier.ended(0x10);
        earlier.ended(0x10);
        assert!(!earlier.wait_within(still));
        earlier.ended(0x20);
        assert!(earlier.wait_within(Duration::ZERO));
        assert!(earlier.set([0x40].into_iter()));
        earlier.ended(0x20);
        assert!(!earlier.wait_within(still));
        earlier.ended(0x40);
        assert!(earlier.wait_within(Duration::ZERO));
        assert!(!earlier.set([0x10, 0x20, 0x30].into_iter()));
    }

    #[test]
    fn the_end_of_an_earlier_phase_wakes_the_part() {
        static EARLIER: Earlier = Earlier::new();
        assert!(EARLIER.set([0x10].into_iter()));
        let part = thread::spawn(|| EARLIER.wait_within(Duration::from_secs(20)));
        thread::sleep(Duration::from_millis(20));
        assert!(!part.is_finished());
        EARLIER.ended(0x10);
        assert!(part.join().unwrap());
    }

    #[test]
    fn part_b_goes_on_at_the_handoff_of_its_own_set() {
        let _serial = serial();
        let part_b = |epoch: u64| {
            thread::spawn(move || {
                MY_EPOCH.with(|e| e.set(epoch));
                wait_past_46();
            })
        };
        let next_set = || {
            light_reset(false);
        };
        let ends: [&dyn Fn(); 4] = [&past_46, &past_47, &a_done, &next_set];
        for end in ends {
            let b = part_b(light_reset(false));
            thread::sleep(Duration::from_millis(20));
            assert!(!b.is_finished());
            end();
            b.join().unwrap();
        }
        past_46();
        part_b(epoch()).join().unwrap();
    }

    #[test]
    fn the_wait_for_the_first_half_names_the_part_that_ends_it() {
        assert_eq!([2, 3, 4].map(last_of_a), [Part::LightA, Part::LightA, Part::LightA2]);
    }

    #[test]
    fn part_c_waits_for_a1_and_the_sync_point_in_either_order() {
        let _serial = serial();
        let pause = Duration::from_millis(20);
        let orders: [[fn(); 2]; 2] = [[a1_done, past_46], [past_46, a1_done]];
        for [first, second] in orders {
            let epoch = light_reset(true);
            a1_started();
            let (released, c) = part_c(epoch, Duration::from_secs(60));
            thread::sleep(pause);
            assert!(!released.load(Ordering::Acquire));
            first();
            thread::sleep(pause);
            assert!(!released.load(Ordering::Acquire), "one signal alone let part C go");
            second();
            assert!(c.join().unwrap());
            assert!(released.load(Ordering::Acquire));
        }
    }

    #[test]
    fn a_started_a1_is_waited_for_past_any_limit() {
        let _serial = serial();
        let pause = Duration::from_millis(20);
        let is_waited_for = |started_first: bool, most: Duration| {
            let timeouts = A1_UNSTARTED_TIMEOUTS.load(Ordering::Relaxed);
            let epoch = light_reset(true);
            past_46();
            if started_first {
                a1_started();
            }
            let began = Instant::now();
            let (released, c) = part_c(epoch, most);
            if !started_first {
                thread::sleep(pause);
                a1_started();
                if began.elapsed() >= most {
                    a1_done();
                    c.join().unwrap();
                    return false;
                }
            }
            thread::sleep(most + pause * 5);
            assert!(!released.load(Ordering::Acquire), "part C went on under a running part A1");
            a1_done();
            assert!(c.join().unwrap(), "a wait that A1's exit ended is no timeout");
            assert_eq!(A1_UNSTARTED_TIMEOUTS.load(Ordering::Relaxed), timeouts);
            true
        };
        assert!(is_waited_for(true, pause));
        assert!((1..=5).any(|n| is_waited_for(false, pause * 10 * n)), "part A1 never started before the limit");
    }

    #[test]
    fn only_an_unstarted_a1_ends_the_wait_at_its_limit() {
        let _serial = serial();
        let epoch = light_reset(true);
        MY_EPOCH.with(|e| e.set(epoch));
        past_46();
        let timeouts = A1_UNSTARTED_TIMEOUTS.load(Ordering::Relaxed);
        let most = Duration::from_millis(30);
        let began = Instant::now();
        assert!(!wait_for_c_within(Wait::Past46, most));
        assert!(began.elapsed() >= most);
        assert_eq!(A1_UNSTARTED_TIMEOUTS.load(Ordering::Relaxed), timeouts + 1);
        a1_done();
        assert!(wait_for_c_within(Wait::Past46, Duration::ZERO));
        assert_eq!(A1_UNSTARTED_TIMEOUTS.load(Ordering::Relaxed), timeouts + 1);
    }

    #[test]
    fn sets_without_a1_never_wait_for_it() {
        let _serial = serial();
        let cases: [(Wait, &[fn()]); 3] =
            [(Wait::Past46, &[past_46]), (Wait::Past47, &[past_47]), (Wait::Full, &[a_done, b_done])];
        for (mode, signals) in cases {
            let epoch = light_reset(false);
            MY_EPOCH.with(|e| e.set(epoch));
            assert!(A1_DONE.load(Ordering::Acquire));
            for signal in signals {
                signal();
            }
            assert!(wait_for_c_within(mode, Duration::ZERO), "{mode:?}");
        }
    }

    #[test]
    fn part_c_reads_the_mirror_state_only_after_the_whole_handoff_of_its_set() {
        let _serial = serial();
        let cases: [(Wait, &[fn()]); 3] =
            [(Wait::Past46, &[past_46]), (Wait::Past47, &[past_47]), (Wait::Full, &[a_done, b_done])];
        for (mode, signals) in cases {
            let epoch = light_reset(true);
            MY_EPOCH.with(|e| e.set(epoch));
            assert!(!c_mirrors_ready_in(mode), "{mode:?}");
            for signal in signals {
                signal();
            }
            assert!(!c_mirrors_ready_in(mode), "{mode:?}: A1 still owns the set");
            a1_done();
            assert!(c_mirrors_ready_in(mode), "{mode:?}");
            MY_EPOCH.with(|e| e.set(epoch.wrapping_add(1)));
            assert!(!c_mirrors_ready_in(mode), "{mode:?}: another set");
        }
        let epoch = light_reset(false);
        MY_EPOCH.with(|e| e.set(epoch));
        assert!(!c_mirrors_ready_in(Wait::Past46));
        past_46();
        assert!(c_mirrors_ready_in(Wait::Past46));
        assert!(!c_mirrors_ready_in(Wait::Past47));
    }

    #[test]
    fn a1_marks_are_once_and_the_next_set_rearms_them() {
        let _serial = serial();
        let a1 = || {
            let g = locked(&LIGHT.0);
            (A1_DONE.load(Ordering::Acquire), g.a1_done, g.a1_started)
        };
        light_reset(false);
        a1_started();
        assert_eq!(a1(), (true, true, false), "a set that does not wait for A1 marks no start");
        let epoch = light_reset(true);
        assert_eq!(a1(), (false, false, false));
        a1_started();
        assert_eq!(a1(), (false, false, true));
        a1_done();
        a1_done();
        assert_eq!(a1(), (true, true, true));
        let g = locked(&LIGHT.0);
        assert_eq!((g.epoch, g.past_46, g.past_47, g.a_done, g.b_done), (epoch, false, false, false, false));
        drop(g);
        assert_eq!(light_reset(true), epoch.wrapping_add(1));
        assert_eq!(a1(), (false, false, false), "the next set's A1 has not started");
        light_reset(false);
        assert_eq!(a1(), (true, true, false));
    }
}
