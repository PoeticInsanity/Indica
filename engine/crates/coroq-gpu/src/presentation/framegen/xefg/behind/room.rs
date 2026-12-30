// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Dxgi::IDXGISwapChain3;
use windows::Win32::System::Threading::WaitForSingleObject;

use crate::presentation::framegen::runtime_middle::unless_off;

const SWITCH: &str = "COROQ_XEFG_MIDDLE_ROOM";
const LASTS: Duration = Duration::from_millis(500);
const WITHIN_MS: u32 = if cfg!(test) { 1000 } else { 100 };

pub(super) fn only_for_the_middle() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = unless_off(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "XeSS frame generation: the runtime keeps its own number of buffers and its own wait while no image in the middle \
             follows ({SWITCH}=0: more buffers and no wait from the start)"
        );
        on
    })
}

pub(super) struct Wait(OwnedHandle);

impl Wait {
    fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }

    fn takes_one(&self, within_ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.handle(), within_ms) == WAIT_OBJECT_0 }
    }
}

trait Places {
    fn now(&self) -> Option<u32>;
    fn lets(&self, latency: u32) -> bool;
    fn takes_one(&self) -> bool;
}

struct OfChain<'a>(&'a IDXGISwapChain3, &'a Wait);

impl Places for OfChain<'_> {
    fn now(&self) -> Option<u32> {
        unsafe { self.0.GetMaximumFrameLatency() }.ok()
    }

    fn lets(&self, latency: u32) -> bool {
        unsafe { self.0.SetMaximumFrameLatency(latency) }.is_ok()
    }

    fn takes_one(&self) -> bool {
        self.1.takes_one(0)
    }
}

fn gives_back(places: &impl Places, taken: u32) -> bool {
    let apart = |now| if now > taken { now - taken } else { now + taken };
    taken == 0 || places.now().is_some_and(|now| places.lets(apart(now)) && places.lets(now))
}

fn lets_more_in(places: &impl Places, own: u32, most: u32) -> u32 {
    let Some(now) = places.now().filter(|now| *now < most) else { return 0 };
    let more = most - now;
    if !(places.lets(most) && places.lets(now) && places.lets(most)) {
        return 0;
    }
    let there = (0..more * 2).take_while(|_| places.takes_one()).count() as u32;
    let gives_twice = there + 1 >= more * 2;
    if !gives_twice {
        places.lets(most + there);
    }
    if gives_twice && gives_back(places, there - more) { most - own.min(now) } else { 0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asks {
    More,
    Back(u32),
    One,
}

pub(super) struct Asked {
    asks: Asks,
    wait: Arc<Wait>,
    own: u32,
    most: u32,
}

impl Asked {
    pub(super) fn is_done(self, chain: &IDXGISwapChain3) -> (Asks, u32) {
        let went = match self.asks {
            Asks::More => lets_more_in(&OfChain(chain, &self.wait), self.own, self.most),
            Asks::Back(taken) => u32::from(gives_back(&OfChain(chain, &self.wait), taken)) * taken,
            Asks::One => u32::from(self.wait.takes_one(WITHIN_MS)),
        };
        if self.asks == Asks::More {
            tracing::info!(
                target: "coroq_gpu::host",
                most = self.most,
                more = went,
                "XeSS frame generation: an image in the middle follows, more pictures may wait for the screen; {}",
                if went > 0 { "that room is taken back once none follows" } else { "Windows did not say so, nothing is taken back" }
            );
        }
        (self.asks, went)
    }
}

pub(super) struct Room {
    wait: Arc<Wait>,
    door: Door,
    own: u32,
    most: u32,
    buffers: u32,
    asked: bool,
    refused: bool,
}

#[derive(Default)]
struct Door {
    given: Option<u32>,
    taken: u32,
    busy: bool,
    followed: Option<Instant>,
    again: Option<Instant>,
}

impl Door {
    fn begins(&mut self, asks: Option<Asks>) -> Option<Asks> {
        let asks = asks.filter(|_| !self.busy);
        self.busy |= asks.is_some();
        asks
    }

    fn opens(&mut self, now: Instant) -> Option<Asks> {
        self.followed = Some(now);
        let asks = match self.given {
            None => Some(Asks::More),
            Some(_) => (self.taken > 0).then_some(Asks::Back(self.taken)),
        };
        self.begins(asks)
    }

    fn closes(&mut self, now: Instant) -> Option<Asks> {
        let rests = self.is_used(now) || self.again.is_some_and(|at| now < at);
        self.begins((self.given.is_some_and(|more| self.taken < more) && !rests).then_some(Asks::One))
    }

    fn done(&mut self, asks: Asks, went: u32, now: Instant) {
        self.busy = false;
        match asks {
            Asks::More => self.given = Some(went),
            Asks::Back(_) => self.taken -= went,
            Asks::One => {
                self.taken += went;
                self.again = (went == 0).then(|| now + LASTS);
            }
        }
    }

    fn is_used(&self, now: Instant) -> bool {
        self.followed.is_some_and(|at| now.saturating_duration_since(at) < LASTS)
    }
}

impl Room {
    pub(super) fn of(chain: &IDXGISwapChain3, asked: u32, most: impl FnOnce(u32) -> u32) -> Option<Room> {
        let (usual, buffers, wait) = unsafe {
            let usual = chain.GetMaximumFrameLatency().ok().filter(|usual| *usual > 0)?;
            (usual, chain.GetDesc1().ok()?.BufferCount, chain.GetFrameLatencyWaitableObject())
        };
        if wait.is_invalid() {
            return None;
        }
        let wait = Arc::new(Wait(unsafe { OwnedHandle::from_raw_handle(wait.0) }));
        let most = most(buffers).max(usual);
        let own = asked.saturating_sub(1).max(1);
        tracing::info!(
            target: "coroq_gpu::host",
            usual,
            own,
            most,
            buffers,
            "XeSS frame generation: how many pictures may wait for the screen as the chain is made, and at the most with an image in \
             the middle"
        );
        Some(Room { wait, door: Door::default(), own, most, buffers, asked: false, refused: false })
    }

    fn asked(&self, asks: Asks) -> Asked {
        Asked { asks, wait: self.wait.clone(), own: self.own, most: self.most }
    }

    pub(super) fn opens(&mut self, now: Instant) -> Option<Asked> {
        self.door.opens(now).map(|asks| self.asked(asks))
    }

    pub(super) fn closes(&mut self, now: Instant) -> Option<Asked> {
        self.door.closes(now).map(|asks| self.asked(asks))
    }

    pub(super) fn done(&mut self, (asks, went): (Asks, u32), now: Instant) {
        self.door.done(asks, went, now);
    }

    fn is_used(&self, now: Instant) -> bool {
        self.door.is_used(now)
    }

    pub(super) fn lacks_buffers(&self, now: Instant) -> bool {
        !self.refused && self.buffers < self.most && self.is_used(now)
    }

    pub(super) fn takes_more_buffers(&self, now: Instant) -> bool {
        self.asked || self.is_used(now)
    }

    pub(super) fn asks_for_buffers(&mut self) {
        self.asked = true;
    }

    pub(super) fn has(&mut self, buffers: u32) {
        (self.buffers, self.refused) = (buffers, false);
    }

    pub(super) fn were_asked_for(&mut self) {
        (self.asked, self.refused) = (false, self.buffers < self.most);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Lower {
        TakesNothing,
        TakesWhatIsFree,
        IsOwed,
    }

    struct Windows {
        lower: Lower,
        latency: Cell<u32>,
        free: Cell<i32>,
    }

    impl Places for Windows {
        fn now(&self) -> Option<u32> {
            Some(self.latency.get())
        }

        fn lets(&self, latency: u32) -> bool {
            let more = latency as i32 - self.latency.replace(latency) as i32;
            self.free.set(match self.lower {
                Lower::TakesNothing if more < 0 => self.free.get(),
                Lower::TakesWhatIsFree => (self.free.get() + more).max(0),
                _ => self.free.get() + more,
            });
            true
        }

        fn takes_one(&self) -> bool {
            let free = self.free.get();
            self.free.set(free - i32::from(free > 0));
            free > 0
        }
    }

    #[test]
    fn more_are_let_in_once_from_the_latency_of_the_moment_and_kept_where_a_lower_one_takes_places_away() {
        for own in [1, 2, 3] {
            for free in 0..=own as i32 {
                let after = |lower| {
                    let windows = Windows { lower, latency: Cell::new(own), free: Cell::new(free) };
                    let went = lets_more_in(&windows, 2, 8);
                    (went, windows.free.get())
                };
                let more = 8 - own;
                let as_the_buffers = (0, free + more as i32);
                assert_eq!(after(Lower::TakesNothing), (8 - own.min(2), free + more as i32), "{own} of its own, {free} free");
                assert_eq!([Lower::TakesWhatIsFree, Lower::IsOwed].map(after), [as_the_buffers; 2], "{own} of its own, {free} free");
            }
        }
        let windows = Windows { lower: Lower::TakesNothing, latency: Cell::new(8), free: Cell::new(1) };
        assert_eq!((lets_more_in(&windows, 2, 8), windows.latency.get(), windows.free.get()), (0, 8, 1), "none where it has as many");
        for (latency, taken) in [(8, 5), (3, 5), (8, 7), (1, 7)] {
            windows.latency.set(latency);
            windows.free.set(2);
            assert!(gives_back(&windows, taken));
            assert_eq!((windows.latency.get(), windows.free.get()), (latency, 2 + taken as i32), "{latency}, {taken}");
        }
    }

    fn does(door: &mut Door, asks: Asks, free: &mut u32, now: Instant) {
        let went = match asks {
            Asks::More => 7,
            Asks::Back(taken) => taken,
            Asks::One => 1,
        };
        *free = if asks == Asks::One { *free - went } else { *free + went };
        door.done(asks, went, now);
    }

    #[test]
    fn more_may_wait_only_while_an_image_in_the_middle_follows() {
        let (mut free, mut door, mut now) = (1, Door::default(), Instant::now());
        assert!(door.closes(now).is_none() && !door.is_used(now), "none has followed yet");
        for turn in 0..3 {
            for _ in 0..4 {
                if let Some(asks) = door.opens(now) {
                    does(&mut door, asks, &mut free, now);
                }
                assert_eq!((free, door.taken), (8, 0), "turn {turn}");
            }
            now += LASTS / 2;
            assert!(door.closes(now).is_none(), "one image without another behind it changes nothing");
            now += LASTS / 2;
            while let Some(asks) = door.closes(now) {
                assert!(door.closes(now).is_none(), "one at a time, whichever thread presents");
                does(&mut door, asks, &mut free, now);
            }
            assert_eq!((free, door.taken), (1, 7), "turn {turn}");
        }
    }

    #[test]
    fn what_is_taken_as_an_image_in_the_middle_comes_is_given_back_with_the_next() {
        let (mut door, now) = (Door::default(), Instant::now());
        assert_eq!(door.opens(now), Some(Asks::More));
        assert_eq!(door.opens(now), None, "asked once");
        door.done(Asks::More, 7, now);
        assert_eq!(door.closes(now + LASTS), Some(Asks::One));
        assert_eq!(door.opens(now + LASTS), None, "another thread still takes one");
        door.done(Asks::One, 1, now + LASTS);
        assert_eq!(door.opens(now + LASTS), Some(Asks::Back(1)));
        door.done(Asks::Back(1), 0, now + LASTS);
        assert_eq!((door.taken, door.opens(now + LASTS)), (1, Some(Asks::Back(1))), "what did not go back is still counted");
        door.done(Asks::Back(1), 1, now + LASTS);
        assert_eq!((door.taken, door.opens(now + LASTS)), (0, None));
    }

    #[test]
    fn a_wait_that_does_not_come_is_not_asked_for_at_each_picture() {
        let (mut door, now) = (Door::default(), Instant::now());
        let asks = door.opens(now).expect("more");
        door.done(asks, 7, now);
        let later = now + LASTS;
        assert_eq!(door.closes(later), Some(Asks::One));
        door.done(Asks::One, 0, later);
        assert!(!door.is_used(later) && door.taken == 0);
        assert_eq!([later, later + LASTS].map(|at| door.closes(at)), [None, Some(Asks::One)]);
    }

    #[test]
    fn nothing_is_taken_where_windows_is_not_known_to_have_given_more() {
        let (mut door, now) = (Door::default(), Instant::now());
        let asks = door.opens(now).expect("more");
        door.done(asks, 0, now);
        assert_eq!([door.closes(now + LASTS), door.opens(now + LASTS), door.closes(now + LASTS * 2)], [None; 3]);
    }
}
