// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU8, AtomicU64, AtomicUsize, Ordering};

use super::names::{Name, Role};

pub(super) const ROOM: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum What {
    #[default]
    Ran,
    Waited,
    Woke,
    Queued,
    Sent,
    Holds,
    Card,
    Job,
    Step,
    Worked,
}

impl What {
    pub(super) fn only_in_the_file(self) -> bool {
        matches!(self, What::Job | What::Step | What::Worked)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Event {
    pub what: What,
    pub name: Name,
    pub from: i64,
    pub to: i64,
    pub key: u64,
}

pub(super) struct Track {
    events: Box<[UnsafeCell<Event>]>,
    put: AtomicUsize,
    taken: AtomicUsize,
    lost: AtomicU64,
    role: AtomicU8,
    thread: u32,
}

unsafe impl Send for Track {}
unsafe impl Sync for Track {}

impl Track {
    pub(super) fn new() -> Track {
        Track {
            events: (0..ROOM).map(|_| UnsafeCell::new(Event::default())).collect(),
            put: AtomicUsize::new(0),
            taken: AtomicUsize::new(0),
            lost: AtomicU64::new(0),
            role: AtomicU8::new(0),
            thread: unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() },
        }
    }

    pub(super) fn put(&self, event: Event) {
        let put = self.put.load(Ordering::Relaxed);
        if put - self.taken.load(Ordering::Acquire) >= ROOM {
            self.lost.fetch_add(1, Ordering::Relaxed);
            return;
        }
        unsafe { *self.events[put % ROOM].get() = event };
        self.put.store(put + 1, Ordering::Release);
    }

    pub(super) fn take(&self, mut each: impl FnMut(Event)) {
        let put = self.put.load(Ordering::Acquire);
        for at in self.taken.load(Ordering::Relaxed)..put {
            each(unsafe { *self.events[at % ROOM].get() });
        }
        self.taken.store(put, Ordering::Release);
    }

    pub(super) fn lost(&self) -> u64 {
        self.lost.swap(0, Ordering::Relaxed)
    }

    pub(super) fn plays(&self, role: Role) {
        if self.role.load(Ordering::Relaxed) < role as u8 {
            self.role.store(role as u8, Ordering::Relaxed);
        }
    }

    pub(super) fn role(&self) -> Role {
        Role::read(self.role.load(Ordering::Relaxed))
    }

    pub(super) fn thread(&self) -> u32 {
        self.thread
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(from: i64) -> Event {
        Event { from, to: from, ..Event::default() }
    }

    fn taken(track: &Track) -> Vec<i64> {
        let mut out = Vec::new();
        track.take(|e| out.push(e.from));
        out
    }

    #[test]
    fn events_come_out_once_in_the_order_they_were_put() {
        let track = Track::new();
        (0..3).for_each(|n| track.put(at(n)));
        assert_eq!(taken(&track), [0, 1, 2]);
        assert!(taken(&track).is_empty());
        track.put(at(9));
        assert_eq!(taken(&track), [9]);
        assert_eq!(track.lost(), 0);
    }

    #[test]
    fn a_full_track_counts_what_it_drops_and_goes_on_once_read() {
        let track = Track::new();
        (0..ROOM as i64 + 5).for_each(|n| track.put(at(n)));
        assert_eq!(track.lost(), 5);
        assert_eq!(track.lost(), 0);
        assert_eq!(taken(&track).len(), ROOM);
        track.put(at(-1));
        assert_eq!(taken(&track), [-1]);
    }

    #[test]
    fn a_reader_sees_whole_events_while_another_thread_puts_them() {
        const EVENTS: i64 = 200_000;
        let track = Track::new();
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut n = 0;
                while n < EVENTS {
                    if track.put.load(Ordering::Relaxed) - track.taken.load(Ordering::Acquire) < ROOM {
                        track.put(Event { from: n, to: n * 3, key: n as u64 * 7, ..Event::default() });
                        n += 1;
                    }
                }
            });
            let mut next = 0;
            while next < EVENTS {
                track.take(|e| {
                    assert_eq!((e.from, e.to, e.key), (next, next * 3, next as u64 * 7));
                    next += 1;
                });
            }
        });
        assert_eq!(track.lost(), 0);
    }

    #[test]
    fn a_thread_keeps_the_most_telling_of_the_roles_it_plays() {
        let track = Track::new();
        assert_eq!(track.role(), Role::Other);
        track.plays(Role::Submitting);
        track.plays(Role::Job);
        assert_eq!(track.role(), Role::Submitting);
        track.plays(Role::Update);
        assert_eq!(track.role(), Role::Update);
    }
}
