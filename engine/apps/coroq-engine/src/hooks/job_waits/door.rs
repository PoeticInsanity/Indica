// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use coroq_hle::diag::turns::Turns;
use coroq_hle::platform::processors::{fast, usable};
use coroq_hle::platform::processors::rest::{Rest, rest};

use super::ROOM_FROM;
use super::policy::SLOT_POOL;

const SWITCH: &str = "COROQ_JOB_DOOR";
const POOL_NUMBER: usize = 0x10;
pub(super) const SLOT_BYTES: usize = 0x40;
const SLOTS: usize = 64;
const LONGEST_US: u64 = 50;
const LOOK_TICKS: u32 = 20_000;
const SAID_EVERY: u64 = 1 << 20;
const ROOM_TO_STAND_FROM: [usize; 2] = [ROOM_FROM, 24];

static DOOR: Door = Door::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rule {
    workers: u32,
    longest: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stood {
    pub(super) asked: u64,
    pub(super) in_vain: u64,
    pub(super) us: u64,
}

#[repr(align(128))]
pub(super) struct Door {
    standing: AtomicU64,
    asked: AtomicU64,
    in_vain: AtomicU64,
    ns: AtomicU64,
}

pub(super) fn rule_of(asked: &str) -> Option<Rule> {
    let (workers, us) = asked.trim().split_once(':').unwrap_or((asked.trim(), ""));
    let workers = workers.parse().ok().filter(|workers| (1..=8).contains(workers))?;
    let us = if us.is_empty() { LONGEST_US } else { us.parse().ok().filter(|us| (1..=1000).contains(us))? };
    Some(Rule { workers, longest: Duration::from_micros(us) })
}

fn usual(rest: Rest, lists_noted: bool, [fast, all]: [usize; 2]) -> &'static str {
    let room = fast >= ROOM_TO_STAND_FROM[0] && all >= ROOM_TO_STAND_FROM[1];
    match rest {
        Rest::Mwaitx | Rest::Umwait if lists_noted && room => "2",
        _ => "0",
    }
}

fn asked() -> Option<Rule> {
    static RULE: OnceLock<Option<Rule>> = OnceLock::new();
    *RULE.get_or_init(|| {
        let asked = std::env::var(SWITCH).unwrap_or_else(|_| {
            let lists_noted = coroq_hle::lists_noted::by_phase();
            usual(rest(), lists_noted, [fast(), usable()]).to_owned()
        });
        let rule = rule_of(&asked);
        tracing::info!(
            %asked,
            "SysDependency workers: {} ({SWITCH}=<workers>[:<microseconds>]; unset: 2 while other \
             threads record the lighting, COROQ_LISTS_NOTED, where the fast cores and all of them have \
             {ROOM_TO_STAND_FROM:?} logical processors or more and can rest until a word changes, none elsewhere; 0: none)",
            rule.map_or_else(
                || "one without a job lies down at once".to_owned(),
                |Rule { workers, longest }| format!(
                    "up to {workers} of the first pool stay up for {} us without a job ({:?}), and are asked first",
                    longest.as_micros(),
                    rest()
                )
            )
        );
        rule
    })
}

pub(super) fn rule() -> Option<Rule> {
    static TURNS: Turns = Turns::of(SWITCH);
    asked().filter(|_| TURNS.on())
}

pub(super) unsafe fn of(pool: usize) -> Option<&'static Door> {
    (pool != 0 && unsafe { ((pool + POOL_NUMBER) as *const u32).read_unaligned() } == 0).then_some(&DOOR)
}

impl Door {
    const fn new() -> Door {
        Door {
            standing: AtomicU64::new(0),
            asked: AtomicU64::new(0),
            in_vain: AtomicU64::new(0),
            ns: AtomicU64::new(0),
        }
    }

    pub(super) fn standing(&self) -> u64 {
        self.standing.load(Ordering::Acquire)
    }

    pub(super) fn stood(&self) -> Stood {
        Stood {
            asked: self.asked.load(Ordering::Relaxed),
            in_vain: self.in_vain.load(Ordering::Relaxed),
            us: self.ns.load(Ordering::Relaxed) / 1000,
        }
    }

    fn enter(&self, worker: u64, most: u32) -> bool {
        let mut standing = self.standing.load(Ordering::Relaxed);
        while standing.count_ones() < most {
            match self.standing.compare_exchange_weak(standing, standing | worker, Ordering::AcqRel, Ordering::Relaxed) {
                Ok(_) => return true,
                Err(now) => standing = now,
            }
        }
        false
    }

    fn stand(&self, worker: u64, rule: Rule, awake: &AtomicU32) -> bool {
        if !self.enter(worker, rule.workers) {
            return false;
        }
        let (rest, began) = (rest(), Instant::now());
        let asked = loop {
            if awake.load(Ordering::Acquire) != 0 {
                break true;
            }
            if began.elapsed() >= rule.longest {
                break false;
            }
            rest.while_it_is(awake, 0, LOOK_TICKS);
        };
        self.standing.fetch_and(!worker, Ordering::Release);
        self.ns.fetch_add(began.elapsed().as_nanos() as u64, Ordering::Relaxed);
        if !asked {
            self.in_vain.fetch_add(1, Ordering::Relaxed);
        } else if self.asked.fetch_add(1, Ordering::Relaxed) % SAID_EVERY == SAID_EVERY - 1 {
            tracing::info!(stood = ?self.stood(), "SysDependency workers: asked while still up ({SWITCH})");
        }
        asked
    }
}

pub(super) unsafe fn wait(slot: usize, rule: Rule, awake: &AtomicU32) -> bool {
    let pool = unsafe { ((slot + SLOT_POOL) as *const usize).read() };
    let Some(door) = (unsafe { of(pool) }) else {
        return false;
    };
    let slots = unsafe { (pool as *const usize).read() };
    let index = slot.wrapping_sub(slots) / SLOT_BYTES;
    index < SLOTS && door.stand(1 << index, rule, awake)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAITS_LONG: Rule = Rule { workers: 2, longest: Duration::from_secs(30) };

    #[test]
    fn the_rule_is_read_from_the_switch() {
        let rule = |workers, us| Some(Rule { workers, longest: Duration::from_micros(us) });
        assert_eq!(["2", " 1:20 ", "8:1000"].map(rule_of), [rule(2, 50), rule(1, 20), rule(8, 1000)]);
        assert_eq!(["", "0", "off", "9", "2:", "2:0", "2:1001", "2:long", "-1"].map(rule_of), [
            None,
            None,
            None,
            None,
            rule(2, 50),
            None,
            None,
            None,
            None
        ]);
    }

    #[test]
    fn two_stand_by_default_while_other_threads_record_the_lighting_and_only_where_they_can_rest() {
        let two = Some(Rule { workers: 2, longest: Duration::from_micros(LONGEST_US) });
        let usual = |noted| {
            [Rest::Mwaitx, Rest::Umwait, Rest::Pause].map(|rest| rule_of(usual(rest, noted, ROOM_TO_STAND_FROM)))
        };
        assert_eq!([true, false].map(usual), [[two, two, None], [None; 3]]);
    }

    #[test]
    fn nobody_stands_by_default_on_eight_cores_that_the_game_fills() {
        let stand = |processors| rule_of(usual(Rest::Mwaitx, true, processors)).is_some();
        assert_eq!([[12, 12], [12, 20], [16, 16], [16, 20]].map(stand), [false; 4]);
        assert_eq!([[16, 24], [16, 32], [24, 24], [32, 32]].map(stand), [true; 4]);
    }

    #[test]
    fn a_worker_that_nobody_asks_leaves_when_its_time_is_over() {
        let (door, awake) = (Door::new(), AtomicU32::new(0));
        let rule = Rule { workers: 1, longest: Duration::from_millis(2) };
        let began = Instant::now();
        assert!(!door.stand(1 << 3, rule, &awake));
        assert!(began.elapsed() >= rule.longest);
        let stood = door.stood();
        assert_eq!((door.standing(), stood.asked, stood.in_vain), (0, 0, 1));
        assert!(stood.us >= 2000);
        awake.store(1, Ordering::SeqCst);
        assert!(door.stand(1 << 3, rule, &awake));
        assert_eq!((door.standing(), door.stood().asked, door.stood().in_vain), (0, 1, 1));
    }

    #[test]
    fn no_more_stand_at_the_door_than_it_holds_and_each_one_asked_leaves_it() {
        let door = Door::new();
        let awake = [const { AtomicU32::new(0) }; 3];
        std::thread::scope(|threads| {
            let first = [0, 1].map(|n| {
                let (door, awake) = (&door, &awake);
                threads.spawn(move || door.stand(1 << n, WAITS_LONG, &awake[n]))
            });
            while door.standing().count_ones() < 2 {
                std::thread::yield_now();
            }
            assert_eq!(door.standing(), 0b11);
            assert!(!door.stand(1 << 2, WAITS_LONG, &awake[2]));
            awake[1].store(1, Ordering::SeqCst);
            while door.standing() != 0b01 {
                std::thread::yield_now();
            }
            awake[2].store(1, Ordering::SeqCst);
            assert!(door.stand(1 << 2, WAITS_LONG, &awake[2]));
            awake[0].store(1, Ordering::SeqCst);
            assert!(first.into_iter().all(|one| one.join().unwrap()));
        });
        assert_eq!((door.standing(), door.stood().asked, door.stood().in_vain), (0, 3, 0));
    }
}
