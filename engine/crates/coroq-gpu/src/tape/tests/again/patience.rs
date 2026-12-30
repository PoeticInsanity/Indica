// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

pub(super) const TOO_LONG: Duration = Duration::from_secs(60);
const LEAST_WORK: Duration = Duration::from_secs(1);
const AT_MOST: Duration = Duration::from_secs(600);

pub(super) struct Patience {
    begun: Instant,
    since: Instant,
    worked: Duration,
}

impl Patience {
    pub(super) fn begins() -> Patience {
        Patience { begun: Instant::now(), since: Instant::now(), worked: worked() }
    }

    pub(super) fn is_lost(&mut self) -> bool {
        lasts(self.begun.elapsed()) || self.since.elapsed() >= TOO_LONG && self.is_lost_once_this_has_worked(worked())
    }

    fn is_lost_once_this_has_worked(&mut self, worked: Duration) -> bool {
        let lately = worked.saturating_sub(self.worked);
        if lately < LEAST_WORK {
            return true;
        }
        println!("not finished: the PC is slow, and this has worked {lately:.1?} in the last {:.0?}", self.since.elapsed());
        (self.since, self.worked) = (Instant::now(), worked);
        false
    }
}

fn lasts(since_it_began: Duration) -> bool {
    since_it_began >= AT_MOST
}

fn worked() -> Duration {
    let none = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut made, mut ended, mut kernel, mut user) = (none, none, none, none);
    let is_told = unsafe { GetProcessTimes(GetCurrentProcess(), &mut made, &mut ended, &mut kernel, &mut user) } != 0;
    assert!(is_told, "how long this process has worked");
    let of = |time: FILETIME| Duration::from_nanos(100 * (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)));
    of(kernel) + of(user)
}

#[test]
fn a_slow_pc_is_waited_for_and_what_stands_still_is_not() {
    let mut patience = Patience { worked: Duration::from_secs(5), ..Patience::begins() };
    assert!(!patience.is_lost(), "it has only begun");
    assert!(!patience.is_lost_once_this_has_worked(Duration::from_secs(9)), "still at work");
    assert!(!patience.is_lost_once_this_has_worked(Duration::from_secs(11)), "still at work, more slowly");
    assert!(patience.is_lost_once_this_has_worked(Duration::from_millis(11_400)), "nothing works any more");
    assert!(!lasts(Duration::from_secs(599)) && lasts(AT_MOST), "at work or not, it ends one day");
    let before = worked();
    let since = Instant::now();
    while worked() == before {
        assert!(since.elapsed() < TOO_LONG, "work that counts for nothing");
    }
}
