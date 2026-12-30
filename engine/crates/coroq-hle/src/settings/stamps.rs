// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, SystemTime};

use coroq_base::disk_stands::{self, Place};

const EVERY: Duration = Duration::from_secs(1);

type Date = Option<SystemTime>;

fn enabled(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn aside() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = enabled(std::env::var("COROQ_SETTINGS_DATES_ASIDE").ok().as_deref());
        tracing::info!(
            on,
            "settings: the dates of their files are read once a second by a thread of their own, not by the one that asks \
             for the settings (COROQ_SETTINGS_DATES_ASIDE=0: by the latter, as before)"
        );
        on
    })
}

struct Kept {
    asked: u64,
    date: Option<Date>,
}

pub(super) struct Stamp {
    read: fn() -> Date,
    kept: Mutex<Kept>,
    followed: OnceLock<bool>,
}

impl Stamp {
    pub(super) const fn of(read: fn() -> Date) -> Self {
        Self { read, kept: Mutex::new(Kept { asked: 0, date: None }), followed: OnceLock::new() }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn now(&self) -> Date {
        disk_stands::here(Place::Settings);
        let date = (self.read)();
        let mut kept = self.kept();
        kept.asked += 1;
        kept.date = Some(date);
        date
    }

    pub(super) fn last(&'static self) -> Date {
        if !aside() || !self.is_followed() {
            return self.now();
        }
        let kept = self.kept().date;
        kept.unwrap_or_else(|| self.now())
    }

    fn is_followed(&'static self) -> bool {
        *self.followed.get_or_init(|| {
            let follow = move || {
                loop {
                    std::thread::sleep(EVERY);
                    self.look();
                }
            };
            std::thread::Builder::new().name("coroq-settings-date".to_owned()).spawn(follow).is_ok()
        })
    }

    fn look(&self) {
        let asked = self.kept().asked;
        disk_stands::here(Place::Settings);
        let date = (self.read)();
        let mut kept = self.kept();
        if kept.asked == asked {
            kept.date = Some(date);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::Instant;

    use super::*;

    fn date(seconds: u64) -> Date {
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
    }

    #[test]
    fn who_asks_never_waits_for_a_disk_that_stands() {
        static DISK: Mutex<u64> = Mutex::new(5);
        static FILE: Stamp = Stamp::of(|| date(*DISK.lock().unwrap_or_else(PoisonError::into_inner)));
        assert_eq!(FILE.last(), date(5));
        let mut disk = DISK.lock().unwrap();
        *disk = 6;
        let stands = Instant::now();
        while stands.elapsed() < EVERY * 2 {
            assert_eq!(FILE.last(), date(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(disk);
        let until = Instant::now() + Duration::from_secs(20);
        while FILE.last() != date(6) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(FILE.last(), date(6));
    }

    #[test]
    fn a_look_begun_before_our_own_writing_is_forgotten() {
        static ON_DISK: AtomicU64 = AtomicU64::new(1);
        static OURS: Stamp = Stamp::of(|| {
            let seen = ON_DISK.load(Relaxed);
            if seen == 1 && LATE.swap(0, Relaxed) == 1 {
                ON_DISK.store(2, Relaxed);
                assert_eq!(OURS.now(), date(2));
            }
            date(seen)
        });
        static LATE: AtomicU64 = AtomicU64::new(0);
        assert_eq!(OURS.now(), date(1));
        LATE.store(1, Relaxed);
        OURS.look();
        assert_eq!(OURS.kept().date, Some(date(2)));
        OURS.look();
        assert_eq!(OURS.kept().date, Some(date(2)));
    }

    #[test]
    fn a_file_that_comes_or_goes_is_seen() {
        static THERE: AtomicU64 = AtomicU64::new(0);
        static FILE: Stamp = Stamp::of(|| (THERE.load(Relaxed) != 0).then_some(SystemTime::UNIX_EPOCH));
        assert_eq!(FILE.now(), None);
        THERE.store(1, Relaxed);
        FILE.look();
        assert_eq!(FILE.kept().date, Some(date(0)));
        THERE.store(0, Relaxed);
        FILE.look();
        assert_eq!(FILE.kept().date, Some(None));
    }

    #[test]
    fn only_a_zero_puts_it_back() {
        assert!(enabled(None) && enabled(Some("1")) && !enabled(Some(" 0")));
    }
}
