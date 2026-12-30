// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub(super) const SWITCH: &str = "COROQ_PREP_STUCK_S";
pub(super) const REST_S: u64 = 300;
pub(super) const TIMES_AT_WORK: u32 = 6;
const PART_BEFORE_A_STOP: u32 = 5;
const LOOK_EVERY: Duration = Duration::from_secs(1);
const LOOK_COUNTS: Duration = Duration::from_millis(1_250);
const SPARED: Duration = Duration::from_millis(500);

fn rest_of(value: Option<&str>) -> Option<Duration> {
    let seconds = value.and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(REST_S);
    (seconds > 0).then(|| Duration::from_secs(seconds))
}

pub(super) fn rest() -> Option<Duration> {
    static REST: OnceLock<Option<Duration>> = OnceLock::new();
    *REST.get_or_init(|| rest_of(std::env::var(SWITCH).ok().as_deref()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stuck {
    pub(super) name: String,
    pub(super) why: String,
}

struct Oldest {
    began: u64,
    name: String,
    seen: Duration,
}

pub(super) struct Watch {
    rest: Option<Duration>,
    looked: Instant,
    awake: Duration,
    oldest: Option<Oldest>,
    quiet: (Duration, Duration),
}

impl Watch {
    pub(super) fn new(rest: Option<Duration>) -> Watch {
        Watch {
            rest,
            looked: Instant::now(),
            awake: Duration::ZERO,
            oldest: None,
            quiet: (Duration::ZERO, processor_time()),
        }
    }

    pub(super) fn look(&mut self) -> Option<Stuck> {
        self.rest?;
        let since = self.looked.elapsed();
        if since < LOOK_EVERY {
            return None;
        }
        self.looked = Instant::now();
        self.step(since, processor_time(), super::blobs::oldest_call())
    }

    fn step(&mut self, since: Duration, processor: Duration, call: Option<(u64, String)>) -> Option<Stuck> {
        self.awake += since.min(LOOK_COUNTS);
        let quiet = self.awake - self.quiet.0;
        if processor.saturating_sub(self.quiet.1) > quiet / 100 + SPARED {
            self.quiet = (self.awake, processor);
        }
        self.oldest = match (call, self.oldest.take()) {
            (Some((began, name)), Some(old)) if old.began == began && old.name == name => Some(old),
            (Some((began, name)), _) => Some(Oldest { began, name, seen: self.awake }),
            (None, _) => None,
        };
        let rest = self.rest?;
        let stuck = self.at_rest(rest).or_else(|| {
            let (oldest, most) = (self.oldest.as_ref()?, rest * TIMES_AT_WORK);
            (self.awake - oldest.seen >= most).then(|| Stuck {
                name: oldest.name.clone(),
                why: format!("not made in {} s", most.as_secs()),
            })
        })?;
        self.rest = None;
        Some(stuck)
    }

    fn at_rest(&self, least: Duration) -> Option<Stuck> {
        let oldest = self.oldest.as_ref()?;
        let rested = self.awake - oldest.seen.max(self.quiet.0);
        (rested >= least).then(|| Stuck {
            name: oldest.name.clone(),
            why: format!("the processor at rest for {} s", rested.as_secs()),
        })
    }

    pub(super) fn before_a_stop(&self) -> Option<Stuck> {
        self.at_rest(self.rest? / PART_BEFORE_A_STOP)
    }
}

fn processor_time() -> Duration {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut made, mut ended, mut kernel, mut user) = (zero, zero, zero, zero);
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut made, &mut ended, &mut kernel, &mut user) } != 0;
    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    if ok { Duration::from_nanos((ticks(kernel) + ticks(user)) * 100) } else { Duration::ZERO }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: Duration = Duration::from_secs(300);
    const SECOND: Duration = Duration::from_secs(1);

    struct Told {
        watch: Watch,
        processor: Duration,
        seconds: u64,
    }

    impl Told {
        fn new() -> Told {
            let mut watch = Watch::new(Some(REST));
            watch.quiet.1 = Duration::ZERO;
            Told { watch, processor: Duration::ZERO, seconds: 0 }
        }

        fn goes(&mut self, seconds: u64, each: Duration, busy: Duration, call: Option<(u64, &str)>) -> Option<Stuck> {
            (0..seconds).find_map(|_| {
                self.seconds += 1;
                self.processor += busy;
                self.watch.step(each, self.processor, call.map(|(began, name)| (began, name.to_owned())))
            })
        }
    }

    #[test]
    fn a_making_that_works_no_more_is_found_after_five_minutes() {
        let mut told = Told::new();
        assert_eq!(told.goes(900, SECOND, SECOND * 7, Some((1, "slow"))), None);
        let stuck = told.goes(400, SECOND, Duration::from_micros(300), Some((1, "slow"))).expect("never found");
        assert_eq!((stuck.name.as_str(), stuck.why.as_str()), ("slow", "the processor at rest for 300 s"));
        assert_eq!(told.seconds, 1_200);
        assert_eq!(told.goes(4_000, SECOND, Duration::ZERO, Some((1, "slow"))), None, "said twice");
    }

    #[test]
    fn a_long_making_that_works_is_given_half_an_hour() {
        let mut told = Told::new();
        let stuck = told.goes(4_000, SECOND, SECOND, Some((1, "loop"))).expect("never found");
        assert_eq!((stuck.why.as_str(), told.seconds), ("not made in 1800 s", 1_801));
    }

    #[test]
    fn what_goes_on_is_never_taken_for_stuck() {
        let mut told = Told::new();
        for n in 0..40 {
            assert_eq!(told.goes(280, SECOND, Duration::ZERO, Some((n, "each in turn"))), None);
        }
        let mut told = Told::new();
        assert_eq!(told.goes(20_000, SECOND, Duration::ZERO, None), None, "nothing is being made");
        for n in 0..10 {
            assert_eq!(told.goes(290, SECOND, Duration::ZERO, Some((9, "by fits"))), None, "{n}");
            assert_eq!(told.goes(1, SECOND, SECOND * 5, Some((n, "by fits"))), None, "{n}");
        }
    }

    #[test]
    fn a_pc_that_sleeps_or_starves_us_counts_for_little() {
        let mut told = Told::new();
        assert_eq!(told.goes(200, SECOND * 3_600, Duration::ZERO, Some((1, "asleep"))), None);
        assert_eq!(told.watch.awake, LOOK_COUNTS * 200);
    }

    #[test]
    fn a_stop_names_what_has_not_moved_for_a_minute() {
        let mut told = Told::new();
        assert_eq!(told.goes(59, SECOND, Duration::ZERO, Some((1, "still"))), None);
        assert_eq!(told.watch.before_a_stop(), None);
        told.goes(2, SECOND, Duration::ZERO, Some((1, "still")));
        assert_eq!(told.watch.before_a_stop().expect("not named").name, "still");
        told.goes(1, SECOND, SECOND, Some((1, "still")));
        assert!(told.watch.before_a_stop().is_some(), "one second in 62 is still rest");
        told.goes(1, SECOND, SECOND, Some((1, "still")));
        assert_eq!(told.watch.before_a_stop(), None, "it works again");
        assert_eq!(Watch::new(None).before_a_stop(), None);
    }

    #[test]
    fn five_minutes_unless_told() {
        assert_eq!([None, Some(""), Some("x"), Some("300")].map(rest_of), [Some(REST); 4]);
        assert_eq!([Some("0"), Some(" 9 ")].map(rest_of), [None, Some(SECOND * 9)]);
    }

    #[test]
    fn the_time_of_the_processor_is_read() {
        let before = processor_time();
        let until = Instant::now() + Duration::from_millis(200);
        while Instant::now() < until {
            std::hint::spin_loop();
        }
        assert!(processor_time() > before);
    }
}
