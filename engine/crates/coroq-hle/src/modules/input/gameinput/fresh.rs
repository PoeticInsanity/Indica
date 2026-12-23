// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

use coroq_gpu::platform::processors::rest::rest;

pub const MOST_WAIT: Duration = Duration::from_millis(2);
const STAND: Duration = Duration::from_micros(200);
const REST_TICKS: u32 = 10_000;

#[derive(Default)]
struct Turns {
    asked: u64,
    served: u64,
}

pub struct Fresh {
    turns: Mutex<Turns>,
    wake: Condvar,
    done: Condvar,
    last: AtomicU32,
}

impl Fresh {
    pub const fn new() -> Fresh {
        Fresh {
            turns: Mutex::new(Turns { asked: 0, served: 0 }),
            wake: Condvar::new(),
            done: Condvar::new(),
            last: AtomicU32::new(0),
        }
    }

    fn turns(&self) -> MutexGuard<'_, Turns> {
        self.turns.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn next_turn(&self, period: Duration) -> u64 {
        let turns = self.turns();
        let turns = if turns.asked == turns.served {
            self.wake.wait_timeout_while(turns, period, |t| t.asked == t.served).unwrap_or_else(PoisonError::into_inner).0
        } else {
            turns
        };
        turns.asked
    }

    pub fn served(&self, turn: u64) {
        let mut turns = self.turns();
        turns.served = turns.served.max(turn);
        self.last.store(turns.served as u32, Release);
        drop(turns);
        self.done.notify_all();
    }

    pub fn wake(&self) {
        self.turns().asked += 1;
        self.wake.notify_one();
    }

    pub fn ask(&self, stand: Duration, most: Duration) -> bool {
        let began = Instant::now();
        let mine = {
            let mut turns = self.turns();
            turns.asked += 1;
            turns.asked
        };
        self.wake.notify_one();
        while began.elapsed() < stand {
            let last = self.last.load(Acquire);
            if last.wrapping_sub(mine as u32) as i32 >= 0 {
                return true;
            }
            rest().while_it_is(&self.last, last, REST_TICKS);
        }
        let left = most.saturating_sub(began.elapsed());
        let turns = self.done.wait_timeout_while(self.turns(), left, |t| t.served < mine);
        turns.unwrap_or_else(PoisonError::into_inner).0.served >= mine
    }
}

impl Default for Fresh {
    fn default() -> Fresh {
        Fresh::new()
    }
}

pub static FRESH: Fresh = Fresh::new();

pub static POLLING: AtomicBool = AtomicBool::new(false);

static ASKED: AtomicU64 = AtomicU64::new(0);
static IN_TIME: AtomicU64 = AtomicU64::new(0);
static WAITED_US: AtomicU64 = AtomicU64::new(0);

pub fn wanted_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted_by(std::env::var("COROQ_INPUT_POLL_AT_TICK").ok().as_deref());
        if on {
            tracing::info!(
                "input: a reading of the pads and the keyboard is taken right before each game tick, after the \
                 latency sleep (COROQ_INPUT_POLL_AT_TICK=0: the 8 ms cadence alone)"
            );
        } else {
            tracing::info!("input: readings from the 8 ms cadence alone (COROQ_INPUT_POLL_AT_TICK=0)");
        }
        on
    })
}

fn at_once() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted_by(std::env::var("COROQ_INPUT_AT_ONCE").ok().as_deref());
        tracing::info!(
            on,
            "input: the thread that reads the pads and the keyboard goes before the game's tasks, and a tick that waits \
             for it stays up (COROQ_INPUT_AT_ONCE=0: in its turn, and the tick sleeps)"
        );
        on
    })
}

pub(super) fn go_first() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    if at_once() {
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    }
}

pub fn before_tick() {
    if !POLLING.load(Relaxed) || !on() {
        return;
    }
    let _zone = coroq_telemetry::zone!("input: a fresh reading before the game tick");
    let began = Instant::now();
    let stand = if at_once() { STAND } else { Duration::ZERO };
    let came = FRESH.ask(stand, MOST_WAIT);
    ASKED.fetch_add(1, Relaxed);
    IN_TIME.fetch_add(u64::from(came), Relaxed);
    WAITED_US.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
}

pub fn line() {
    let asked = ASKED.swap(0, Relaxed);
    if asked == 0 {
        return;
    }
    tracing::debug!(
        "input: fresh readings before a game tick: {} asked, {} in time, {:.2} ms waited on average",
        asked,
        IN_TIME.swap(0, Relaxed),
        WAITED_US.swap(0, Relaxed) as f64 / 1e3 / asked as f64,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_key_asks_for_a_reading_and_waits_for_none() {
        let fresh = Fresh::new();
        assert_eq!(fresh.next_turn(Duration::ZERO), 0);
        fresh.wake();
        let began = Instant::now();
        assert_eq!(fresh.next_turn(Duration::from_secs(20)), 1);
        assert!(began.elapsed() < Duration::from_secs(10));
        fresh.served(1);
        assert_eq!(fresh.next_turn(Duration::ZERO), 1);
    }

    #[test]
    fn a_tick_gets_its_reading_standing_or_asleep_and_goes_on_without_one() {
        for start in [0, u64::from(u32::MAX) - 100] {
            let turns = Mutex::new(Turns { asked: start, served: start });
            let fresh = Fresh { turns, last: AtomicU32::new(start as u32), ..Fresh::new() };
            let (ends, began) = (AtomicBool::new(false), Instant::now());
            std::thread::scope(|all| {
                all.spawn(|| {
                    while !ends.load(Relaxed) && began.elapsed() < Duration::from_secs(60) {
                        fresh.served(fresh.next_turn(Duration::from_millis(1)));
                    }
                });
                for stand in [Duration::ZERO, Duration::from_secs(20)] {
                    let got = (0..200).all(|_| {
                        let before = fresh.turns().served;
                        fresh.ask(stand, Duration::from_secs(20)) && fresh.turns().served > before
                    });
                    assert!(got);
                }
                ends.store(true, Relaxed);
            });
            assert!(!fresh.ask(Duration::from_millis(1), Duration::from_millis(2)));
            assert!(!fresh.ask(Duration::ZERO, Duration::from_millis(2)));
        }
    }

    #[test]
    #[ignore = "a measure that fills eight processors for half a minute: --ignored --nocapture, alone"]
    fn what_a_tick_waits_for_in_a_crowd() {
        use std::sync::atomic::AtomicUsize;
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcess, GetCurrentThread, GetProcessAffinityMask, SetThreadAffinityMask, SetThreadPriority,
        };
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

        const WAYS: [(&str, i32, i32, u64); 6] = [
            ("every key", 244, 0, 0),
            ("20 keys", 20, 0, 0),
            ("20 keys, highest", 20, 2, 0),
            ("20 keys, above all", 20, 15, 0),
            ("20 keys, highest, the tick stands", 20, 2, 200),
            ("20 keys, above all, the tick stands", 20, 15, 200),
        ];
        const TURN: usize = 12;
        const TICKS: usize = 200;

        fn eight() -> usize {
            let (mut own, mut all) = (0, 0);
            assert_ne!(unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut own, &mut all) }, 0);
            (0..usize::BITS).map(|n| own & 1 << n).filter(|&one| one != 0).take(8).sum()
        }
        fn sit(priority: i32) {
            unsafe {
                assert_ne!(SetThreadAffinityMask(GetCurrentThread(), eight()), 0);
                assert_ne!(SetThreadPriority(GetCurrentThread(), priority), 0);
            }
        }
        fn work(us: u64) {
            let began = Instant::now();
            while began.elapsed() < Duration::from_micros(us) {
                std::hint::spin_loop();
            }
        }

        for tasks in [7, 10] {
            let (fresh, way, ends) = (Fresh::new(), AtomicUsize::new(0), AtomicBool::new(false));
            let (left, bell) = (Mutex::new(tasks), Condvar::new());
            let mut waits: [Vec<u128>; WAYS.len()] = Default::default();
            std::thread::scope(|all| {
                for seed in 0..13_u64 {
                    let (left, bell, ends) = (&left, &bell, &ends);
                    all.spawn(move || {
                        sit(if seed < 4 { 2 } else { 0 });
                        let mut at = seed * 7_919 + 1;
                        while !ends.load(Relaxed) {
                            let mut free = left.lock().unwrap();
                            while *free == 0 {
                                free = bell.wait(free).unwrap();
                            }
                            *free -= 1;
                            drop(free);
                            at = at.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                            work(50 + (at >> 33) % 250);
                            *left.lock().unwrap() += 1;
                            bell.notify_one();
                        }
                        *left.lock().unwrap() += 13;
                        bell.notify_all();
                    });
                }
                all.spawn(|| {
                    let mut seated = 0;
                    sit(0);
                    while !ends.load(Relaxed) {
                        let turn = fresh.next_turn(Duration::from_millis(8));
                        let (_, keys, priority, _) = WAYS[way.load(Relaxed)];
                        if seated != priority {
                            sit(priority);
                            seated = priority;
                        }
                        let down = (8..8 + keys).filter(|&vk| unsafe { GetAsyncKeyState(vk) } < 0).count();
                        std::hint::black_box(down);
                        work(30);
                        fresh.served(turn);
                    }
                });
                sit(0);
                for tick in 0..TICKS * WAYS.len() {
                    let now = tick / TURN % WAYS.len();
                    way.store(now, Relaxed);
                    std::thread::sleep(Duration::from_millis(14));
                    let began = Instant::now();
                    fresh.ask(Duration::from_micros(WAYS[now].3), MOST_WAIT);
                    if tick % TURN > 1 {
                        waits[now].push(began.elapsed().as_micros());
                    }
                }
                ends.store(true, Relaxed);
            });
            for ((name, ..), took) in WAYS.iter().zip(&mut waits) {
                took.sort_unstable();
                let at = |part: usize| took[took.len() * part / 100];
                let mean = took.iter().sum::<u128>() / took.len() as u128;
                println!(
                    "{tasks} tasks on 8 processors, {name}: {mean} us on average, middle {}, 9th decile {}, 99th {}",
                    at(50),
                    at(90),
                    at(99)
                );
            }
        }
    }
}
